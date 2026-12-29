//! Clean-room Matroska and WebM muxer.

use crate::ebml::{
    encode_vint_size, id_to_minimal_bytes, patch_vint_size_8, write_bytes_element,
    write_element_id, write_float64_element, write_master_element, write_str_element,
    write_uint_element, write_vint_size, write_vint_size_fixed,
};
use crate::error::MkvError;
use crate::ids;
use crate::types::{DocType, Packet, Track, TrackType};

/// Configuration for creating a Matroska or WebM file.
#[derive(Debug, Clone)]
pub struct MuxerConfig {
    /// Target document type (`DocType::Matroska` or `DocType::WebM`).
    pub doc_type: DocType,
    /// Timestamp scale in nanoseconds (default `1_000_000` = 1 ms).
    pub timecode_scale: u64,
    /// `MuxingApp` metadata string.
    pub muxing_app: String,
    /// `WritingApp` metadata string.
    pub writing_app: String,
    /// Optional segment title (written for Matroska only).
    pub title: Option<String>,
    /// Whether to append a `Cues` index table.
    pub write_cues: bool,
    /// Maximum cluster duration in milliseconds before starting a new cluster.
    pub max_cluster_duration_ms: u64,
}

impl Default for MuxerConfig {
    fn default() -> Self {
        Self {
            doc_type: DocType::Matroska,
            timecode_scale: 1_000_000,
            muxing_app: "mkvrs".to_owned(),
            writing_app: "mkvrs".to_owned(),
            title: None,
            write_cues: true,
            max_cluster_duration_ms: 5_000,
        }
    }
}

impl MuxerConfig {
    /// Default configuration for WebM output.
    pub fn webm() -> Self {
        Self {
            doc_type: DocType::WebM,
            title: None,
            ..Self::default()
        }
    }
}

/// In-memory Matroska / WebM muxer.
#[derive(Debug, Clone)]
pub struct Muxer {
    config: MuxerConfig,
    tracks: Vec<Track>,
    packets: Vec<Packet>,
}

impl Muxer {
    /// Creates a new muxer with the given configuration.
    pub fn new(config: MuxerConfig) -> Self {
        Self {
            config,
            tracks: Vec::new(),
            packets: Vec::new(),
        }
    }

    /// Registers a track definition. Returns its track number.
    pub fn add_track(&mut self, mut track: Track) -> Result<u64, MkvError> {
        if track.number == 0 {
            track.number = (self.tracks.len() as u64) + 1;
        }
        if self.tracks.iter().any(|t| t.number == track.number) {
            return Err(MkvError::InvalidTrack);
        }
        if track.codec_id.is_empty() {
            return Err(MkvError::InvalidTrack);
        }
        if track.uid.is_none() {
            track.uid = Some(track.number);
        }
        let num = track.number;
        self.tracks.push(track);
        Ok(num)
    }

    /// Appends a packet (single frame) to be muxed.
    pub fn add_packet(&mut self, packet: Packet) -> Result<(), MkvError> {
        if !self.tracks.iter().any(|t| t.number == packet.track_number) {
            return Err(MkvError::InvalidTrack);
        }
        self.packets.push(packet);
        Ok(())
    }

    /// Finalizes and serializes the complete Matroska or WebM byte stream.
    pub fn finish(self) -> Result<Vec<u8>, MkvError> {
        if self.config.timecode_scale == 0 {
            return Err(MkvError::InvalidTimestamp);
        }
        if self.tracks.is_empty() {
            return Err(MkvError::InvalidTrack);
        }
        let is_webm = matches!(self.config.doc_type, DocType::WebM);

        let mut out = Vec::with_capacity(4096);
        write_ebml_header(&mut out, &self.config.doc_type)?;

        // Segment header with 8-byte patchable size.
        write_element_id(&mut out, ids::SEGMENT)?;
        let seg_size_pos = out.len();
        write_vint_size_fixed(&mut out, 0, 8)?;
        let seg_payload_start = out.len();

        // Build Info payload (compute duration from packet timestamps).
        let duration_ticks = compute_duration_ticks(&self.packets, self.config.timecode_scale);
        let info_elem = build_info_element(&self.config, duration_ticks, is_webm)?;

        // Build Tracks payload.
        let tracks_elem = build_tracks_element(&self.tracks, is_webm)?;

        // Build Clusters and Cues metadata.
        let first_video_track = self
            .tracks
            .iter()
            .find(|t| t.track_type == TrackType::Video)
            .map(|t| t.number);
        let cue_track = first_video_track.unwrap_or(self.tracks[0].number);

        let mut packets = self.packets;
        let already_sorted = packets.windows(2).all(|w| {
            (w[0].timestamp_ns, w[0].track_number) <= (w[1].timestamp_ns, w[1].track_number)
        });
        if !already_sorted {
            packets.sort_by_key(|p| (p.timestamp_ns, p.track_number));
        }

        let total_payload_bytes: usize = packets.iter().map(|p| p.data.len()).sum();
        let estimated_clusters = total_payload_bytes
            .saturating_add(packets.len().saturating_mul(12))
            .saturating_add(64);

        let scale = i128::from(self.config.timecode_scale);
        let max_cluster_ticks = ((u128::from(self.config.max_cluster_duration_ms) * 1_000_000)
            / u128::from(self.config.timecode_scale))
        .max(1) as u64;

        let mut clusters_buf = Vec::with_capacity(estimated_clusters);
        let mut cluster_payload = Vec::with_capacity(estimated_clusters.min(256 * 1024));
        let mut cue_entries: Vec<(u64, u64, u64)> = Vec::new(); // (time_ticks, track, rel_cluster_pos)

        let mut i = 0usize;
        while i < packets.len() {
            let cluster_start_tick = packet_tick(&packets[i], scale);
            let cluster_rel_offset = clusters_buf.len() as u64;

            cluster_payload.clear();
            write_uint_element(&mut cluster_payload, ids::TIMESTAMP, cluster_start_tick)?;

            let mut recorded_cue = false;
            while i < packets.len() {
                let pkt = &packets[i];
                let tick = packet_tick(pkt, scale);
                let rel = (tick as i128) - (cluster_start_tick as i128);

                let over_duration = tick.saturating_sub(cluster_start_tick) >= max_cluster_ticks;
                let keyframe_split = pkt.track_number == cue_track
                    && pkt.is_keyframe
                    && !cluster_payload.is_empty()
                    && tick > cluster_start_tick;
                let rel_overflow = rel < i128::from(i16::MIN) || rel > i128::from(i16::MAX);

                if (over_duration && pkt.is_keyframe)
                    || rel_overflow
                    || (keyframe_split && i > 0 && tick.saturating_sub(cluster_start_tick) >= 1000)
                {
                    break;
                }

                let rel_i16 = rel as i16;
                write_simple_block(&mut cluster_payload, pkt, rel_i16)?;

                if self.config.write_cues
                    && !recorded_cue
                    && pkt.track_number == cue_track
                    && pkt.is_keyframe
                {
                    cue_entries.push((tick, pkt.track_number, cluster_rel_offset));
                    recorded_cue = true;
                }
                i += 1;
            }

            write_master_element(&mut clusters_buf, ids::CLUSTER, &cluster_payload)?;
        }

        let cues_elem = if self.config.write_cues && !cue_entries.is_empty() {
            // Compute exact SeekHead size first? Actually we reserve fixed layout for SeekHead
            // with 8-byte SeekPosition values so offsets are deterministic and exact.
            Some(cue_entries)
        } else {
            None
        };

        // Write fixed-size SeekHead placeholders for Info, Tracks, and optional Cues.
        let seek_head_entries = if cues_elem.is_some() { 3usize } else { 2usize };
        let seek_head_start = out.len();
        let seek_head_placeholder = build_seek_head_element(
            &[(ids::INFO, 0), (ids::TRACKS, 0), (ids::CUES, 0)][..seek_head_entries],
        )?;
        let seek_head_len = seek_head_placeholder.len();

        let info_pos = seek_head_len as u64;
        let tracks_pos = info_pos + info_elem.len() as u64;
        let clusters_pos = tracks_pos + tracks_elem.len() as u64;
        let cues_pos = clusters_pos + clusters_buf.len() as u64;

        let final_seek_head = if cues_elem.is_some() {
            build_seek_head_element(&[
                (ids::INFO, info_pos),
                (ids::TRACKS, tracks_pos),
                (ids::CUES, cues_pos),
            ])?
        } else {
            build_seek_head_element(&[(ids::INFO, info_pos), (ids::TRACKS, tracks_pos)])?
        };
        debug_assert_eq!(final_seek_head.len(), seek_head_len);

        out.reserve(
            final_seek_head.len() + info_elem.len() + tracks_elem.len() + clusters_buf.len() + 256,
        );
        out.extend_from_slice(&final_seek_head);
        let _ = seek_head_start;
        out.extend_from_slice(&info_elem);
        out.extend_from_slice(&tracks_elem);
        out.extend_from_slice(&clusters_buf);

        if let Some(entries) = cues_elem {
            let mut cues_payload = Vec::new();
            for (time_ticks, track, rel_cluster_off) in entries {
                let abs_cluster_pos = clusters_pos + rel_cluster_off;
                let mut ctp = Vec::new();
                write_uint_element(&mut ctp, ids::CUE_TRACK, track)?;
                write_uint_element(&mut ctp, ids::CUE_CLUSTER_POSITION, abs_cluster_pos)?;
                let mut cp = Vec::new();
                write_uint_element(&mut cp, ids::CUE_TIME, time_ticks)?;
                write_master_element(&mut cp, ids::CUE_TRACK_POSITIONS, &ctp)?;
                write_master_element(&mut cues_payload, ids::CUE_POINT, &cp)?;
            }
            write_master_element(&mut out, ids::CUES, &cues_payload)?;
        }

        let seg_payload_len = (out.len() - seg_payload_start) as u64;
        patch_vint_size_8(&mut out, seg_size_pos, seg_payload_len)?;
        Ok(out)
    }
}

fn packet_tick(pkt: &Packet, scale: i128) -> u64 {
    let raw = i128::from(pkt.timestamp_ns) / scale;
    if raw < 0 {
        0
    } else {
        raw as u64
    }
}

fn compute_duration_ticks(packets: &[Packet], timecode_scale: u64) -> Option<f64> {
    if packets.is_empty() {
        return None;
    }
    let scale = i128::from(timecode_scale);
    let mut max_end_ns = i128::MIN;
    for (idx, p) in packets.iter().enumerate() {
        let end_ns = match p.duration_ns {
            Some(dur) => i128::from(p.timestamp_ns) + i128::from(dur),
            None => {
                // Fall back to the previous packet's timestamp delta on the same track.
                let fallback_dur = packets[..idx]
                    .iter()
                    .rev()
                    .find(|prev| {
                        prev.track_number == p.track_number && prev.timestamp_ns < p.timestamp_ns
                    })
                    .map(|prev| i128::from(p.timestamp_ns) - i128::from(prev.timestamp_ns))
                    .unwrap_or(0);
                i128::from(p.timestamp_ns) + fallback_dur
            }
        };
        if end_ns > max_end_ns {
            max_end_ns = end_ns;
        }
    }
    if max_end_ns <= 0 {
        return Some(0.0);
    }
    Some((max_end_ns as f64) / (scale as f64))
}

fn write_ebml_header(out: &mut Vec<u8>, doc_type: &DocType) -> Result<(), MkvError> {
    let mut payload = Vec::new();
    write_uint_element(&mut payload, ids::EBML_VERSION, 1)?;
    write_uint_element(&mut payload, ids::EBML_READ_VERSION, 1)?;
    write_uint_element(&mut payload, ids::EBML_MAX_ID_LENGTH, 4)?;
    write_uint_element(&mut payload, ids::EBML_MAX_SIZE_LENGTH, 8)?;
    write_str_element(&mut payload, ids::DOC_TYPE, doc_type.as_str())?;
    write_uint_element(&mut payload, ids::DOC_TYPE_VERSION, 4)?;
    write_uint_element(&mut payload, ids::DOC_TYPE_READ_VERSION, 2)?;
    write_master_element(out, ids::EBML, &payload)
}

fn build_seek_head_element(entries: &[(u64, u64)]) -> Result<Vec<u8>, MkvError> {
    let mut payload = Vec::new();
    for &(id, position) in entries {
        let mut seek_payload = Vec::new();
        let id_bytes = id_to_minimal_bytes(id)?;
        write_bytes_element(&mut seek_payload, ids::SEEK_ID, &id_bytes)?;
        // Always encode SeekPosition as 8-byte fixed uint so SeekHead size is invariant.
        write_element_id(&mut seek_payload, ids::SEEK_POSITION)?;
        write_vint_size(&mut seek_payload, 8)?;
        seek_payload.extend_from_slice(&position.to_be_bytes());
        write_master_element(&mut payload, ids::SEEK, &seek_payload)?;
    }
    let mut out = Vec::new();
    write_master_element(&mut out, ids::SEEK_HEAD, &payload)?;
    Ok(out)
}

fn build_info_element(
    config: &MuxerConfig,
    duration_ticks: Option<f64>,
    is_webm: bool,
) -> Result<Vec<u8>, MkvError> {
    let mut payload = Vec::new();
    write_uint_element(&mut payload, ids::TIMECODE_SCALE, config.timecode_scale)?;
    write_str_element(&mut payload, ids::MUXING_APP, &config.muxing_app)?;
    write_str_element(&mut payload, ids::WRITING_APP, &config.writing_app)?;
    if !is_webm {
        if let Some(ref title) = config.title {
            write_str_element(&mut payload, ids::TITLE, title)?;
        }
    }
    if let Some(dur) = duration_ticks {
        write_float64_element(&mut payload, ids::DURATION, dur)?;
    }
    let mut out = Vec::new();
    write_master_element(&mut out, ids::INFO, &payload)?;
    Ok(out)
}

fn build_tracks_element(tracks: &[Track], is_webm: bool) -> Result<Vec<u8>, MkvError> {
    let mut payload = Vec::new();
    for track in tracks {
        let mut entry = Vec::new();
        write_uint_element(&mut entry, ids::TRACK_NUMBER, track.number)?;
        write_uint_element(
            &mut entry,
            ids::TRACK_UID,
            track.uid.unwrap_or(track.number),
        )?;
        write_uint_element(&mut entry, ids::FLAG_LACING, u64::from(track.flag_lacing))?;
        if let Some(ref lang) = track.language {
            write_str_element(&mut entry, ids::LANGUAGE, lang)?;
        }
        write_str_element(&mut entry, ids::CODEC_ID, &track.codec_id)?;
        write_uint_element(&mut entry, ids::TRACK_TYPE, track.track_type.as_u64())?;
        if !is_webm {
            if let Some(ref name) = track.name {
                write_str_element(&mut entry, ids::NAME, name)?;
            }
            if let Some(ref codec_name) = track.codec_name {
                write_str_element(&mut entry, ids::CODEC_NAME, codec_name)?;
            }
        }
        if let Some(dd) = track.default_duration {
            write_uint_element(&mut entry, ids::DEFAULT_DURATION, dd)?;
        }
        if let Some(delay) = track.codec_delay {
            write_uint_element(&mut entry, ids::CODEC_DELAY, delay)?;
        }
        if let Some(spr) = track.seek_pre_roll {
            write_uint_element(&mut entry, ids::SEEK_PRE_ROLL, spr)?;
        }
        if !track.codec_private.is_empty() {
            write_bytes_element(&mut entry, ids::CODEC_PRIVATE, &track.codec_private)?;
        }
        if let Some(ref v) = track.video {
            let mut vbuf = Vec::new();
            write_uint_element(&mut vbuf, ids::PIXEL_WIDTH, v.pixel_width)?;
            write_uint_element(&mut vbuf, ids::PIXEL_HEIGHT, v.pixel_height)?;
            if let Some(dw) = v.display_width {
                write_uint_element(&mut vbuf, ids::DISPLAY_WIDTH, dw)?;
            }
            if let Some(dh) = v.display_height {
                write_uint_element(&mut vbuf, ids::DISPLAY_HEIGHT, dh)?;
            }
            if let Some(am) = v.alpha_mode {
                write_uint_element(&mut vbuf, ids::ALPHA_MODE, am)?;
            }
            write_master_element(&mut entry, ids::VIDEO, &vbuf)?;
        }
        if let Some(ref a) = track.audio {
            let mut abuf = Vec::new();
            write_float64_element(&mut abuf, ids::SAMPLING_FREQUENCY, a.sampling_frequency)?;
            if let Some(osf) = a.output_sampling_frequency {
                write_float64_element(&mut abuf, ids::OUTPUT_SAMPLING_FREQUENCY, osf)?;
            }
            write_uint_element(&mut abuf, ids::CHANNELS, a.channels)?;
            if let Some(bd) = a.bit_depth {
                write_uint_element(&mut abuf, ids::BIT_DEPTH, bd)?;
            }
            write_master_element(&mut entry, ids::AUDIO, &abuf)?;
        }
        write_master_element(&mut payload, ids::TRACK_ENTRY, &entry)?;
    }
    let mut out = Vec::new();
    write_master_element(&mut out, ids::TRACKS, &payload)?;
    Ok(out)
}

#[inline]
fn write_simple_block(out: &mut Vec<u8>, pkt: &Packet, rel_ts: i16) -> Result<(), MkvError> {
    let mut track_buf = [0u8; 8];
    let track_len = encode_vint_size(pkt.track_number, &mut track_buf)?;
    let body_len = track_len + 3 + pkt.data.len();

    let mut flags: u8 = 0;
    if pkt.is_keyframe {
        flags |= 0x80;
    }
    if pkt.is_invisible {
        flags |= 0x08;
    }
    if pkt.is_discardable {
        flags |= 0x01;
    }

    let mut size_buf = [0u8; 8];
    let size_len = encode_vint_size(body_len as u64, &mut size_buf)?;

    out.reserve(1 + size_len + body_len);
    out.push(ids::SIMPLE_BLOCK as u8);
    out.extend_from_slice(&size_buf[..size_len]);
    out.extend_from_slice(&track_buf[..track_len]);
    out.extend_from_slice(&rel_ts.to_be_bytes());
    out.push(flags);
    out.extend_from_slice(&pkt.data);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demux::demux;
    use crate::types::{Lacing, TrackType, VideoInfo};

    #[test]
    fn no_cue_for_non_keyframe_cluster_and_duration_uses_last_delta() {
        let mut muxer = Muxer::new(MuxerConfig::webm());
        let mut vtrack = Track::new(1, TrackType::Video, "V_VP9");
        vtrack.video = Some(VideoInfo {
            pixel_width: 64,
            pixel_height: 64,
            display_width: None,
            display_height: None,
            alpha_mode: None,
        });
        muxer.add_track(vtrack).unwrap();
        // Deliberately non-keyframe packets with missing duration_ns.
        for ts_ms in [0_i64, 40, 110] {
            muxer
                .add_packet(Packet {
                    track_number: 1,
                    timestamp_ns: ts_ms * 1_000_000,
                    relative_timestamp: 0,
                    duration_ns: None,
                    is_keyframe: false,
                    is_invisible: false,
                    is_discardable: false,
                    lacing: Lacing::None,
                    data: vec![0x80, 0x00, 0x00, 0x00],
                })
                .unwrap();
        }
        let bytes = muxer.finish().unwrap();
        let parsed = demux(&bytes).unwrap();
        assert!(
            parsed.cues.is_empty(),
            "non-keyframe cluster must not emit a cue entry"
        );
        // Last delta = 110 - 40 = 70 ms -> duration = 110 + 70 = 180 ms.
        let dur = parsed.info.duration.expect("duration should be present");
        assert!(
            (dur - 180.0).abs() < 1e-6,
            "expected duration 180.0 ms, got {dur}"
        );
    }
}

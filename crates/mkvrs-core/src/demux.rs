//! Hardened Matroska and WebM demuxer and EBML structure inspector.

use crate::ebml::{
    read_ascii, read_element_header, read_float, read_sint, read_uint, read_utf8, read_vint_sint,
    read_vint_uint, ElementHeader,
};
use crate::error::MkvError;
use crate::ids;
use crate::types::{
    AudioInfo, CuePoint, CueTrackPosition, DemuxLimits, DocType, EbmlHeader, EbmlNode, Lacing,
    MatroskaFile, Packet, SeekEntry, SegmentInfo, SimpleTag, Tag, Track, TrackType, VideoInfo,
};

/// Demuxes a Matroska or WebM container using default safety limits.
pub fn demux(data: &[u8]) -> Result<MatroskaFile, MkvError> {
    demux_with_limits(data, &DemuxLimits::default())
}

/// Demuxes a Matroska or WebM container with caller-specified safety limits.
pub fn demux_with_limits(data: &[u8], limits: &DemuxLimits) -> Result<MatroskaFile, MkvError> {
    if data.is_empty() {
        return Err(MkvError::InvalidHeader);
    }

    let mut pos = 0usize;
    let mut elements_seen = 0usize;

    // 1. Read required EBML header.
    let ebml_hdr = read_element_header(data, pos, data.len())?;
    bump_elements(&mut elements_seen, limits)?;
    if ebml_hdr.id != ids::EBML {
        return Err(MkvError::InvalidHeader);
    }
    let ebml_end = checked_payload_end(&ebml_hdr, data.len(), limits)?;
    let header = parse_ebml_header(
        data,
        ebml_hdr.payload_start()?,
        ebml_end,
        limits,
        &mut elements_seen,
    )?;
    pos = ebml_end;

    // 2. Skip any leading Void/CRC32 before Segment.
    let seg_hdr = loop {
        if pos >= data.len() {
            return Err(MkvError::InvalidHeader);
        }
        let h = read_element_header(data, pos, data.len())?;
        bump_elements(&mut elements_seen, limits)?;
        if h.id == ids::SEGMENT {
            break h;
        }
        if h.id == ids::VOID || h.id == ids::CRC32 {
            pos = checked_payload_end(&h, data.len(), limits)?;
            continue;
        }
        return Err(MkvError::InvalidHeader);
    };

    let seg_start = seg_hdr.payload_start()?;
    let seg_end = match seg_hdr.size {
        Some(sz) => {
            if sz > limits.max_element_size {
                return Err(MkvError::ElementTooLarge);
            }
            let sz_usize = usize::try_from(sz).map_err(|_| MkvError::ElementTooLarge)?;
            let end = seg_start
                .checked_add(sz_usize)
                .ok_or(MkvError::ElementTooLarge)?;
            if end > data.len() {
                return Err(MkvError::UnexpectedEof);
            }
            end
        }
        None => data.len(),
    };

    let mut seek_head = Vec::new();
    let mut info = SegmentInfo::default();
    let mut tracks = Vec::new();
    let estimated_packets = (data.len() / 512).min(limits.max_packets).min(4096);
    let mut packets = Vec::with_capacity(estimated_packets);
    let mut cues = Vec::new();
    let mut tags = Vec::new();

    pos = seg_start;
    while pos < seg_end {
        let h = match read_element_header(data, pos, seg_end) {
            Ok(h) => h,
            Err(MkvError::UnexpectedEof) if seg_hdr.size.is_none() => break,
            Err(e) => return Err(e),
        };
        bump_elements(&mut elements_seen, limits)?;
        let p_start = h.payload_start()?;

        if h.id == ids::CLUSTER {
            let cluster_end = match h.size {
                Some(sz) => checked_size_end(p_start, sz, seg_end, limits)?,
                None => seg_end,
            };
            let next_pos = parse_cluster(
                data,
                p_start,
                cluster_end,
                h.size.is_none(),
                info.timecode_scale,
                &mut packets,
                limits,
                &mut elements_seen,
            )?;
            if next_pos <= pos {
                return Err(MkvError::MalformedData(
                    "parser failed to advance in Cluster".to_owned(),
                ));
            }
            pos = next_pos;
            continue;
        }

        let p_end = match h.size {
            Some(sz) => checked_size_end(p_start, sz, seg_end, limits)?,
            None => return Err(MkvError::InvalidVint),
        };

        match h.id {
            ids::SEEK_HEAD => {
                parse_seek_head(
                    data,
                    p_start,
                    p_end,
                    &mut seek_head,
                    limits,
                    &mut elements_seen,
                )?;
            }
            ids::INFO => {
                parse_info(data, p_start, p_end, &mut info, limits, &mut elements_seen)?;
            }
            ids::TRACKS => {
                parse_tracks(
                    data,
                    p_start,
                    p_end,
                    &mut tracks,
                    limits,
                    &mut elements_seen,
                )?;
            }
            ids::CUES => {
                parse_cues(data, p_start, p_end, &mut cues, limits, &mut elements_seen)?;
            }
            ids::TAGS => {
                parse_tags(data, p_start, p_end, &mut tags, limits, &mut elements_seen)?;
            }
            _ => {
                // Unknown / Void / CRC32 / Attachments / Chapters safely skipped.
            }
        }

        if p_end <= pos {
            return Err(MkvError::MalformedData(
                "parser failed to advance in Segment".to_owned(),
            ));
        }
        pos = p_end;
    }

    Ok(MatroskaFile {
        header,
        seek_head,
        info,
        tracks,
        packets,
        cues,
        tags,
    })
}

/// Walks the EBML element structure and returns a bounded flat list of nodes.
pub fn inspect_ebml(data: &[u8], max_nodes: usize) -> Result<Vec<EbmlNode>, MkvError> {
    let limits = DemuxLimits::default();
    let mut nodes = Vec::new();
    let mut elements_seen = 0usize;
    inspect_range(
        data,
        0,
        data.len(),
        0,
        max_nodes,
        &limits,
        &mut elements_seen,
        &mut nodes,
    )?;
    Ok(nodes)
}

#[allow(clippy::too_many_arguments)]
fn inspect_range(
    data: &[u8],
    start: usize,
    end: usize,
    depth: usize,
    max_nodes: usize,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
    out: &mut Vec<EbmlNode>,
) -> Result<(), MkvError> {
    if depth > limits.max_depth {
        return Err(MkvError::MaxDepthExceeded);
    }
    let mut pos = start;
    while pos < end && out.len() < max_nodes {
        let h = match read_element_header(data, pos, end) {
            Ok(h) => h,
            Err(_) => break,
        };
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = match h.size {
            Some(sz) => {
                let sz_usize = usize::try_from(sz).unwrap_or(end.saturating_sub(p_start));
                p_start.saturating_add(sz_usize).min(end)
            }
            None => end,
        };
        out.push(EbmlNode {
            depth,
            offset: h.offset,
            id: h.id,
            name: ids::element_name(h.id),
            size: h.size,
            header_len: h.header_len,
        });
        if is_master_for_inspect(h.id) && p_start < p_end && depth < limits.max_depth {
            inspect_range(
                data,
                p_start,
                p_end,
                depth + 1,
                max_nodes,
                limits,
                elements_seen,
                out,
            )?;
        }
        if p_end <= pos {
            break;
        }
        pos = p_end;
    }
    Ok(())
}

fn is_master_for_inspect(id: u64) -> bool {
    matches!(
        id,
        ids::EBML
            | ids::SEGMENT
            | ids::SEEK_HEAD
            | ids::SEEK
            | ids::INFO
            | ids::TRACKS
            | ids::TRACK_ENTRY
            | ids::VIDEO
            | ids::AUDIO
            | ids::CLUSTER
            | ids::BLOCK_GROUP
            | ids::CUES
            | ids::CUE_POINT
            | ids::CUE_TRACK_POSITIONS
            | ids::TAGS
            | ids::TAG
            | ids::TARGETS
            | ids::SIMPLE_TAG
    )
}

#[inline]
fn bump_elements(counter: &mut usize, limits: &DemuxLimits) -> Result<(), MkvError> {
    *counter = counter.checked_add(1).ok_or(MkvError::LimitExceeded)?;
    if *counter > limits.max_elements {
        return Err(MkvError::LimitExceeded);
    }
    Ok(())
}

fn checked_size_end(
    payload_start: usize,
    size: u64,
    limit_end: usize,
    limits: &DemuxLimits,
) -> Result<usize, MkvError> {
    if size > limits.max_element_size {
        return Err(MkvError::ElementTooLarge);
    }
    let sz_usize = usize::try_from(size).map_err(|_| MkvError::ElementTooLarge)?;
    let end = payload_start
        .checked_add(sz_usize)
        .ok_or(MkvError::ElementTooLarge)?;
    if end > limit_end {
        return Err(MkvError::UnexpectedEof);
    }
    Ok(end)
}

fn checked_payload_end(
    hdr: &ElementHeader,
    limit_end: usize,
    limits: &DemuxLimits,
) -> Result<usize, MkvError> {
    let p_start = hdr.payload_start()?;
    let sz = hdr.size.ok_or(MkvError::InvalidVint)?;
    checked_size_end(p_start, sz, limit_end, limits)
}

fn parse_ebml_header(
    data: &[u8],
    start: usize,
    end: usize,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<EbmlHeader, MkvError> {
    let mut hdr = EbmlHeader::default();
    let mut saw_doc_type = false;
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];
        match h.id {
            ids::EBML_VERSION => hdr.ebml_version = read_uint(payload)?,
            ids::EBML_READ_VERSION => hdr.ebml_read_version = read_uint(payload)?,
            ids::EBML_MAX_ID_LENGTH => hdr.max_id_length = read_uint(payload)?,
            ids::EBML_MAX_SIZE_LENGTH => hdr.max_size_length = read_uint(payload)?,
            ids::DOC_TYPE => {
                let name = read_ascii(payload)?;
                hdr.doc_type = DocType::from_name(&name);
                saw_doc_type = true;
            }
            ids::DOC_TYPE_VERSION => hdr.doc_type_version = read_uint(payload)?,
            ids::DOC_TYPE_READ_VERSION => hdr.doc_type_read_version = read_uint(payload)?,
            _ => {}
        }
        pos = p_end;
    }
    if !saw_doc_type {
        return Err(MkvError::InvalidHeader);
    }
    Ok(hdr)
}

fn parse_seek_head(
    data: &[u8],
    start: usize,
    end: usize,
    out: &mut Vec<SeekEntry>,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<(), MkvError> {
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        if h.id == ids::SEEK {
            let mut seek_id: Option<u64> = None;
            let mut seek_pos: Option<u64> = None;
            let mut inner = p_start;
            while inner < p_end {
                let ih = read_element_header(data, inner, p_end)?;
                bump_elements(elements_seen, limits)?;
                let ip_start = ih.payload_start()?;
                let ip_end = checked_payload_end(&ih, p_end, limits)?;
                let payload = &data[ip_start..ip_end];
                match ih.id {
                    ids::SEEK_ID => {
                        seek_id = Some(read_uint(payload)?);
                    }
                    ids::SEEK_POSITION => {
                        seek_pos = Some(read_uint(payload)?);
                    }
                    _ => {}
                }
                inner = ip_end;
            }
            if let (Some(id), Some(position)) = (seek_id, seek_pos) {
                out.push(SeekEntry { id, position });
            }
        }
        pos = p_end;
    }
    Ok(())
}

fn parse_info(
    data: &[u8],
    start: usize,
    end: usize,
    info: &mut SegmentInfo,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<(), MkvError> {
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];
        match h.id {
            ids::TIMECODE_SCALE => {
                let scale = read_uint(payload)?;
                if scale == 0 {
                    return Err(MkvError::InvalidTimestamp);
                }
                info.timecode_scale = scale;
            }
            ids::DURATION => info.duration = Some(read_float(payload)?),
            ids::TITLE => info.title = Some(read_utf8(payload)?),
            ids::MUXING_APP => info.muxing_app = Some(read_utf8(payload)?),
            ids::WRITING_APP => info.writing_app = Some(read_utf8(payload)?),
            ids::DATE_UTC => info.date_utc = Some(read_sint(payload)?),
            ids::SEGMENT_UID => info.segment_uid = Some(payload.to_vec()),
            _ => {}
        }
        pos = p_end;
    }
    Ok(())
}

fn parse_tracks(
    data: &[u8],
    start: usize,
    end: usize,
    tracks: &mut Vec<Track>,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<(), MkvError> {
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        if h.id == ids::TRACK_ENTRY {
            if tracks.len() >= limits.max_tracks {
                return Err(MkvError::LimitExceeded);
            }
            let track = parse_track_entry(data, p_start, p_end, limits, elements_seen)?;
            tracks.push(track);
        }
        pos = p_end;
    }
    Ok(())
}

fn parse_track_entry(
    data: &[u8],
    start: usize,
    end: usize,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<Track, MkvError> {
    let mut track = Track::new(0, TrackType::Other(0), "");
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];
        match h.id {
            ids::TRACK_NUMBER => track.number = read_uint(payload)?,
            ids::TRACK_UID => track.uid = Some(read_uint(payload)?),
            ids::TRACK_TYPE => track.track_type = TrackType::from_u64(read_uint(payload)?),
            ids::FLAG_ENABLED => track.flag_enabled = read_uint(payload)? != 0,
            ids::FLAG_DEFAULT => track.flag_default = read_uint(payload)? != 0,
            ids::FLAG_FORCED => track.flag_forced = read_uint(payload)? != 0,
            ids::FLAG_LACING => track.flag_lacing = read_uint(payload)? != 0,
            ids::DEFAULT_DURATION => track.default_duration = Some(read_uint(payload)?),
            ids::NAME => track.name = Some(read_utf8(payload)?),
            ids::LANGUAGE => track.language = Some(read_ascii(payload)?),
            ids::CODEC_ID => track.codec_id = read_ascii(payload)?,
            ids::CODEC_PRIVATE => track.codec_private = payload.to_vec(),
            ids::CODEC_NAME => track.codec_name = Some(read_utf8(payload)?),
            ids::CODEC_DELAY => track.codec_delay = Some(read_uint(payload)?),
            ids::SEEK_PRE_ROLL => track.seek_pre_roll = Some(read_uint(payload)?),
            ids::VIDEO => {
                track.video = Some(parse_video_info(
                    data,
                    p_start,
                    p_end,
                    limits,
                    elements_seen,
                )?);
            }
            ids::AUDIO => {
                track.audio = Some(parse_audio_info(
                    data,
                    p_start,
                    p_end,
                    limits,
                    elements_seen,
                )?);
            }
            _ => {}
        }
        pos = p_end;
    }
    if track.number == 0 {
        return Err(MkvError::InvalidTrack);
    }
    Ok(track)
}

fn parse_video_info(
    data: &[u8],
    start: usize,
    end: usize,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<VideoInfo, MkvError> {
    let mut info = VideoInfo {
        pixel_width: 0,
        pixel_height: 0,
        display_width: None,
        display_height: None,
        alpha_mode: None,
    };
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];
        match h.id {
            ids::PIXEL_WIDTH => info.pixel_width = read_uint(payload)?,
            ids::PIXEL_HEIGHT => info.pixel_height = read_uint(payload)?,
            ids::DISPLAY_WIDTH => info.display_width = Some(read_uint(payload)?),
            ids::DISPLAY_HEIGHT => info.display_height = Some(read_uint(payload)?),
            ids::ALPHA_MODE => info.alpha_mode = Some(read_uint(payload)?),
            _ => {}
        }
        pos = p_end;
    }
    Ok(info)
}

fn parse_audio_info(
    data: &[u8],
    start: usize,
    end: usize,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<AudioInfo, MkvError> {
    let mut info = AudioInfo::default();
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];
        match h.id {
            ids::SAMPLING_FREQUENCY => info.sampling_frequency = read_float(payload)?,
            ids::OUTPUT_SAMPLING_FREQUENCY => {
                info.output_sampling_frequency = Some(read_float(payload)?);
            }
            ids::CHANNELS => info.channels = read_uint(payload)?,
            ids::BIT_DEPTH => info.bit_depth = Some(read_uint(payload)?),
            _ => {}
        }
        pos = p_end;
    }
    Ok(info)
}

#[allow(clippy::too_many_arguments)]
fn parse_cluster(
    data: &[u8],
    start: usize,
    end: usize,
    unknown_size: bool,
    timecode_scale: u64,
    packets: &mut Vec<Packet>,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<usize, MkvError> {
    let mut cluster_ts: u64 = 0;
    let mut pos = start;

    while pos < end {
        let h = match read_element_header(data, pos, end) {
            Ok(h) => h,
            Err(MkvError::UnexpectedEof) if unknown_size => return Ok(pos),
            Err(e) => return Err(e),
        };
        if unknown_size && ids::is_segment_child(h.id) {
            // Do not consume the header of the next Segment child.
            return Ok(pos);
        }
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];

        match h.id {
            ids::TIMESTAMP => {
                cluster_ts = read_uint(payload)?;
            }
            ids::SIMPLE_BLOCK => {
                decode_block(
                    payload,
                    true,
                    cluster_ts,
                    timecode_scale,
                    None,
                    None,
                    packets,
                    limits,
                )?;
            }
            ids::BLOCK_GROUP => {
                parse_block_group(
                    data,
                    p_start,
                    p_end,
                    cluster_ts,
                    timecode_scale,
                    packets,
                    limits,
                    elements_seen,
                )?;
            }
            _ => {}
        }

        if p_end <= pos {
            return Err(MkvError::MalformedData(
                "parser failed to advance in Cluster".to_owned(),
            ));
        }
        pos = p_end;
    }
    Ok(pos)
}

#[allow(clippy::too_many_arguments)]
fn parse_block_group(
    data: &[u8],
    start: usize,
    end: usize,
    cluster_ts: u64,
    timecode_scale: u64,
    packets: &mut Vec<Packet>,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<(), MkvError> {
    let mut block_payload: Option<&[u8]> = None;
    let mut block_duration: Option<u64> = None;
    let mut has_reference = false;
    let mut pos = start;

    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];
        match h.id {
            ids::BLOCK => block_payload = Some(payload),
            ids::BLOCK_DURATION => block_duration = Some(read_uint(payload)?),
            ids::REFERENCE_BLOCK => has_reference = true,
            _ => {}
        }
        pos = p_end;
    }

    if let Some(bp) = block_payload {
        let duration_ns = block_duration.and_then(|d| d.checked_mul(timecode_scale));
        decode_block(
            bp,
            false,
            cluster_ts,
            timecode_scale,
            duration_ns,
            Some(!has_reference),
            packets,
            limits,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn decode_block(
    payload: &[u8],
    is_simple: bool,
    cluster_ts: u64,
    timecode_scale: u64,
    duration_ns: Option<u64>,
    keyframe_override: Option<bool>,
    packets: &mut Vec<Packet>,
    limits: &DemuxLimits,
) -> Result<(), MkvError> {
    let (track_number, track_len) = read_vint_uint(payload, 0)?;
    if track_number == 0 {
        return Err(MkvError::InvalidTrack);
    }
    let header_end = track_len.checked_add(3).ok_or(MkvError::ElementTooLarge)?;
    if header_end > payload.len() {
        return Err(MkvError::UnexpectedEof);
    }
    let rel_ts = i16::from_be_bytes([payload[track_len], payload[track_len + 1]]);
    let flags = payload[track_len + 2];

    let is_keyframe = keyframe_override.unwrap_or(is_simple && (flags & 0x80 != 0));
    let is_invisible = flags & 0x08 != 0;
    let is_discardable = is_simple && (flags & 0x01 != 0);
    let lacing_bits = (flags >> 1) & 0x03;

    let abs_ticks = i128::from(cluster_ts) + i128::from(rel_ts);
    let abs_ns_128 = abs_ticks
        .checked_mul(i128::from(timecode_scale))
        .ok_or(MkvError::InvalidTimestamp)?;
    let timestamp_ns = i64::try_from(abs_ns_128).map_err(|_| MkvError::InvalidTimestamp)?;

    let body = &payload[header_end..];
    match lacing_bits {
        0 => {
            if packets.len() >= limits.max_packets {
                return Err(MkvError::LimitExceeded);
            }
            packets.push(Packet {
                track_number,
                timestamp_ns,
                relative_timestamp: rel_ts,
                duration_ns,
                is_keyframe,
                is_discardable,
                is_invisible,
                lacing: Lacing::None,
                data: body.to_vec(),
            });
        }
        1 => {
            let frame_slices = decode_xiph_lacing(body, limits)?;
            push_laced_packets(
                packets,
                limits,
                track_number,
                timestamp_ns,
                rel_ts,
                duration_ns,
                is_keyframe,
                is_discardable,
                is_invisible,
                Lacing::Xiph,
                frame_slices,
            )?;
        }
        2 => {
            if body.is_empty() {
                return Err(MkvError::InvalidLacing);
            }
            let frame_count = usize::from(body[0]) + 1;
            if frame_count > limits.max_laced_frames {
                return Err(MkvError::InvalidLacing);
            }
            let data = &body[1..];
            if !data.len().is_multiple_of(frame_count) {
                return Err(MkvError::InvalidLacing);
            }
            let frame_sz = data.len() / frame_count;
            let mut offset = 0usize;
            for _ in 0..frame_count {
                if packets.len() >= limits.max_packets {
                    return Err(MkvError::LimitExceeded);
                }
                let end = offset + frame_sz;
                packets.push(Packet {
                    track_number,
                    timestamp_ns,
                    relative_timestamp: rel_ts,
                    duration_ns,
                    is_keyframe,
                    is_discardable,
                    is_invisible,
                    lacing: Lacing::Fixed,
                    data: data[offset..end].to_vec(),
                });
                offset = end;
            }
        }
        3 => {
            let frame_slices = decode_ebml_lacing(body, limits)?;
            push_laced_packets(
                packets,
                limits,
                track_number,
                timestamp_ns,
                rel_ts,
                duration_ns,
                is_keyframe,
                is_discardable,
                is_invisible,
                Lacing::Ebml,
                frame_slices,
            )?;
        }
        _ => return Err(MkvError::InvalidLacing),
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn push_laced_packets(
    packets: &mut Vec<Packet>,
    limits: &DemuxLimits,
    track_number: u64,
    timestamp_ns: i64,
    relative_timestamp: i16,
    duration_ns: Option<u64>,
    is_keyframe: bool,
    is_discardable: bool,
    is_invisible: bool,
    lacing: Lacing,
    frame_slices: Vec<&[u8]>,
) -> Result<(), MkvError> {
    if packets.len().saturating_add(frame_slices.len()) > limits.max_packets {
        return Err(MkvError::LimitExceeded);
    }
    for slice in frame_slices {
        packets.push(Packet {
            track_number,
            timestamp_ns,
            relative_timestamp,
            duration_ns,
            is_keyframe,
            is_discardable,
            is_invisible,
            lacing,
            data: slice.to_vec(),
        });
    }
    Ok(())
}

fn decode_xiph_lacing<'a>(body: &'a [u8], limits: &DemuxLimits) -> Result<Vec<&'a [u8]>, MkvError> {
    if body.is_empty() {
        return Err(MkvError::InvalidLacing);
    }
    let frame_count = usize::from(body[0]) + 1;
    if frame_count > limits.max_laced_frames {
        return Err(MkvError::InvalidLacing);
    }
    let mut pos = 1usize;
    let mut sizes = Vec::with_capacity(frame_count);
    let mut total = 0usize;
    for _ in 0..frame_count - 1 {
        let mut sz = 0usize;
        loop {
            let b = *body.get(pos).ok_or(MkvError::InvalidLacing)?;
            pos += 1;
            sz = sz
                .checked_add(usize::from(b))
                .ok_or(MkvError::InvalidLacing)?;
            if b < 0xFF {
                break;
            }
        }
        total = total.checked_add(sz).ok_or(MkvError::InvalidLacing)?;
        sizes.push(sz);
    }
    let data_start = pos;
    let remaining = body
        .len()
        .checked_sub(data_start)
        .ok_or(MkvError::InvalidLacing)?;
    if total > remaining {
        return Err(MkvError::InvalidLacing);
    }
    sizes.push(remaining - total);
    slice_frames(&body[data_start..], &sizes)
}

fn decode_ebml_lacing<'a>(body: &'a [u8], limits: &DemuxLimits) -> Result<Vec<&'a [u8]>, MkvError> {
    if body.is_empty() {
        return Err(MkvError::InvalidLacing);
    }
    let frame_count = usize::from(body[0]) + 1;
    if frame_count > limits.max_laced_frames {
        return Err(MkvError::InvalidLacing);
    }
    if frame_count == 1 {
        return Ok(vec![&body[1..]]);
    }
    let mut pos = 1usize;
    let mut sizes = Vec::with_capacity(frame_count);
    let mut total = 0usize;

    let (first_sz, len) = read_vint_uint(body, pos)?;
    pos += len;
    let mut cur_sz = usize::try_from(first_sz).map_err(|_| MkvError::InvalidLacing)?;
    total = total.checked_add(cur_sz).ok_or(MkvError::InvalidLacing)?;
    sizes.push(cur_sz);

    for _ in 1..frame_count - 1 {
        let (delta, dlen) = read_vint_sint(body, pos)?;
        pos += dlen;
        let next_i128 = (cur_sz as i128) + i128::from(delta);
        if next_i128 < 0 {
            return Err(MkvError::InvalidLacing);
        }
        cur_sz = usize::try_from(next_i128).map_err(|_| MkvError::InvalidLacing)?;
        total = total.checked_add(cur_sz).ok_or(MkvError::InvalidLacing)?;
        sizes.push(cur_sz);
    }

    let data_start = pos;
    let remaining = body
        .len()
        .checked_sub(data_start)
        .ok_or(MkvError::InvalidLacing)?;
    if total > remaining {
        return Err(MkvError::InvalidLacing);
    }
    sizes.push(remaining - total);
    slice_frames(&body[data_start..], &sizes)
}

fn slice_frames<'a>(data: &'a [u8], sizes: &[usize]) -> Result<Vec<&'a [u8]>, MkvError> {
    let mut out = Vec::with_capacity(sizes.len());
    let mut offset = 0usize;
    for &sz in sizes {
        let end = offset.checked_add(sz).ok_or(MkvError::InvalidLacing)?;
        if end > data.len() {
            return Err(MkvError::InvalidLacing);
        }
        out.push(&data[offset..end]);
        offset = end;
    }
    Ok(out)
}

fn parse_cues(
    data: &[u8],
    start: usize,
    end: usize,
    cues: &mut Vec<CuePoint>,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<(), MkvError> {
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        if h.id == ids::CUE_POINT {
            let mut time: Option<u64> = None;
            let mut track_positions = Vec::new();
            let mut inner = p_start;
            while inner < p_end {
                let ih = read_element_header(data, inner, p_end)?;
                bump_elements(elements_seen, limits)?;
                let ip_start = ih.payload_start()?;
                let ip_end = checked_payload_end(&ih, p_end, limits)?;
                match ih.id {
                    ids::CUE_TIME => time = Some(read_uint(&data[ip_start..ip_end])?),
                    ids::CUE_TRACK_POSITIONS => {
                        if let Some(ctp) =
                            parse_cue_track_pos(data, ip_start, ip_end, limits, elements_seen)?
                        {
                            track_positions.push(ctp);
                        }
                    }
                    _ => {}
                }
                inner = ip_end;
            }
            if let Some(t) = time {
                cues.push(CuePoint {
                    time: t,
                    track_positions,
                });
            }
        }
        pos = p_end;
    }
    Ok(())
}

fn parse_cue_track_pos(
    data: &[u8],
    start: usize,
    end: usize,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<Option<CueTrackPosition>, MkvError> {
    let mut track: Option<u64> = None;
    let mut cluster_position: Option<u64> = None;
    let mut relative_position: Option<u64> = None;
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];
        match h.id {
            ids::CUE_TRACK => track = Some(read_uint(payload)?),
            ids::CUE_CLUSTER_POSITION => cluster_position = Some(read_uint(payload)?),
            ids::CUE_RELATIVE_POSITION => relative_position = Some(read_uint(payload)?),
            _ => {}
        }
        pos = p_end;
    }
    match (track, cluster_position) {
        (Some(track), Some(cluster_position)) => Ok(Some(CueTrackPosition {
            track,
            cluster_position,
            relative_position,
        })),
        _ => Ok(None),
    }
}

fn parse_tags(
    data: &[u8],
    start: usize,
    end: usize,
    tags: &mut Vec<Tag>,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<(), MkvError> {
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        if h.id == ids::TAG {
            let mut tag = Tag {
                target_type_value: None,
                target_type: None,
                entries: Vec::new(),
            };
            let mut inner = p_start;
            while inner < p_end {
                let ih = read_element_header(data, inner, p_end)?;
                bump_elements(elements_seen, limits)?;
                let ip_start = ih.payload_start()?;
                let ip_end = checked_payload_end(&ih, p_end, limits)?;
                match ih.id {
                    ids::TARGETS => {
                        let mut tp = ip_start;
                        while tp < ip_end {
                            let th = read_element_header(data, tp, ip_end)?;
                            bump_elements(elements_seen, limits)?;
                            let tps = th.payload_start()?;
                            let tpe = checked_payload_end(&th, ip_end, limits)?;
                            match th.id {
                                ids::TARGET_TYPE_VALUE => {
                                    tag.target_type_value = Some(read_uint(&data[tps..tpe])?);
                                }
                                ids::TARGET_TYPE => {
                                    tag.target_type = Some(read_ascii(&data[tps..tpe])?);
                                }
                                _ => {}
                            }
                            tp = tpe;
                        }
                    }
                    ids::SIMPLE_TAG => {
                        if let Some(st) =
                            parse_simple_tag(data, ip_start, ip_end, limits, elements_seen)?
                        {
                            tag.entries.push(st);
                        }
                    }
                    _ => {}
                }
                inner = ip_end;
            }
            tags.push(tag);
        }
        pos = p_end;
    }
    Ok(())
}

fn parse_simple_tag(
    data: &[u8],
    start: usize,
    end: usize,
    limits: &DemuxLimits,
    elements_seen: &mut usize,
) -> Result<Option<SimpleTag>, MkvError> {
    let mut name: Option<String> = None;
    let mut value: Option<String> = None;
    let mut language: Option<String> = None;
    let mut pos = start;
    while pos < end {
        let h = read_element_header(data, pos, end)?;
        bump_elements(elements_seen, limits)?;
        let p_start = h.payload_start()?;
        let p_end = checked_payload_end(&h, end, limits)?;
        let payload = &data[p_start..p_end];
        match h.id {
            ids::TAG_NAME => name = Some(read_utf8(payload)?),
            ids::TAG_STRING => value = Some(read_utf8(payload)?),
            ids::TAG_LANGUAGE => language = Some(read_ascii(payload)?),
            _ => {}
        }
        pos = p_end;
    }
    match (name, value) {
        (Some(name), Some(value)) => Ok(Some(SimpleTag {
            name,
            value,
            language,
        })),
        _ => Ok(None),
    }
}

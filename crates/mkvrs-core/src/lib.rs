//! Zero-dependency pure-Rust EBML, Matroska, and WebM demuxer and muxer core.

#![forbid(unsafe_code)]

pub mod demux;
pub mod ebml;
pub mod error;
pub mod ids;
pub mod mux;
pub mod types;

pub use demux::{demux, demux_with_limits, inspect_ebml};
pub use error::MkvError;
pub use mux::{Muxer, MuxerConfig};
pub use types::{
    AudioInfo, CuePoint, CueTrackPosition, DemuxLimits, DocType, EbmlHeader, EbmlNode, Lacing,
    MatroskaFile, Packet, SeekEntry, SegmentInfo, SimpleTag, Tag, Track, TrackType, VideoInfo,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ebml::{
        read_element_id, read_vint_sint, read_vint_size, read_vint_uint, write_element_id,
        write_master_element, write_str_element, write_uint_element, write_unknown_size,
        write_vint_size,
    };

    #[test]
    fn vint_roundtrip_and_unknown_size() {
        for &val in &[0u64, 1, 126, 127, 16_382, 16_383, 1_000_000, 1 << 40] {
            let mut buf = Vec::new();
            write_vint_size(&mut buf, val).unwrap();
            let (decoded, len) = read_vint_size(&buf, 0).unwrap();
            assert_eq!(decoded, Some(val));
            assert_eq!(len, buf.len());
        }
        let mut unk = Vec::new();
        write_unknown_size(&mut unk);
        assert_eq!(read_vint_size(&unk, 0).unwrap(), (None, 8));

        // 0x00 leading byte is invalid VINT
        assert_eq!(read_vint_size(&[0x00], 0), Err(MkvError::InvalidVint));
        assert_eq!(read_element_id(&[0xFF], 0), Err(MkvError::InvalidElementId));
    }

    #[test]
    fn lacing_xiph_fixed_ebml() {
        // Xiph lacing: 3 frames of lengths 3, 260, 2
        let mut xiph_block = Vec::new();
        write_vint_size(&mut xiph_block, 1).unwrap(); // track 1
        xiph_block.extend_from_slice(&0i16.to_be_bytes());
        xiph_block.push(0x80 | (1 << 1)); // keyframe + Xiph
        xiph_block.push(2); // frame_count - 1
        xiph_block.push(3); // frame 0: 3 bytes
        xiph_block.extend_from_slice(&[0xFF, 5]); // frame 1: 260 bytes
        xiph_block.extend_from_slice(&[0xAA; 3]);
        xiph_block.extend_from_slice(&[0xBB; 260]);
        xiph_block.extend_from_slice(&[0xCC; 2]);

        let mut cluster_payload = Vec::new();
        write_uint_element(&mut cluster_payload, ids::TIMESTAMP, 100).unwrap();
        let mut sb = Vec::new();
        write_element_id(&mut sb, ids::SIMPLE_BLOCK).unwrap();
        write_vint_size(&mut sb, xiph_block.len() as u64).unwrap();
        sb.extend_from_slice(&xiph_block);
        cluster_payload.extend_from_slice(&sb);

        // Fixed lacing: 3 frames of 4 bytes
        let mut fixed_block = Vec::new();
        write_vint_size(&mut fixed_block, 1).unwrap();
        fixed_block.extend_from_slice(&10i16.to_be_bytes());
        fixed_block.push(2 << 1); // Fixed
        fixed_block.push(2);
        fixed_block.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        write_element_id(&mut cluster_payload, ids::SIMPLE_BLOCK).unwrap();
        write_vint_size(&mut cluster_payload, fixed_block.len() as u64).unwrap();
        cluster_payload.extend_from_slice(&fixed_block);

        // EBML lacing: 3 frames of 4, 6, 3 (delta +2)
        let mut ebml_block = Vec::new();
        write_vint_size(&mut ebml_block, 1).unwrap();
        ebml_block.extend_from_slice(&20i16.to_be_bytes());
        ebml_block.push(3 << 1); // EBML
        ebml_block.push(2);
        ebml_block.push(0x84); // first size = 4 (1-byte VINT)
        ebml_block.push(0x80 | (63 + 2)); // delta = +2 (1-byte signed VINT, bias 63)
        ebml_block.extend_from_slice(&[0x11; 4]);
        ebml_block.extend_from_slice(&[0x22; 6]);
        ebml_block.extend_from_slice(&[0x33; 3]);
        write_element_id(&mut cluster_payload, ids::SIMPLE_BLOCK).unwrap();
        write_vint_size(&mut cluster_payload, ebml_block.len() as u64).unwrap();
        cluster_payload.extend_from_slice(&ebml_block);

        // Verify raw signed/unsigned VINT helpers directly
        assert_eq!(read_vint_uint(&[0x84], 0).unwrap(), (4, 1));
        assert_eq!(read_vint_sint(&[0x80 | 65], 0).unwrap(), (2, 1));

        // Wrap in minimal MKV
        let mut ebml_hdr = Vec::new();
        write_str_element(&mut ebml_hdr, ids::DOC_TYPE, "matroska").unwrap();
        let mut file = Vec::new();
        write_master_element(&mut file, ids::EBML, &ebml_hdr).unwrap();
        let mut seg = Vec::new();
        write_master_element(&mut seg, ids::CLUSTER, &cluster_payload).unwrap();
        write_master_element(&mut file, ids::SEGMENT, &seg).unwrap();

        let parsed = demux(&file).unwrap();
        assert_eq!(parsed.packets.len(), 9);
        assert_eq!(parsed.packets[0].lacing, Lacing::Xiph);
        assert_eq!(parsed.packets[0].data.len(), 3);
        assert_eq!(parsed.packets[1].data.len(), 260);
        assert_eq!(parsed.packets[2].data.len(), 2);
        assert_eq!(parsed.packets[3].lacing, Lacing::Fixed);
        assert_eq!(parsed.packets[3].data, vec![1, 2, 3, 4]);
        assert_eq!(parsed.packets[5].data, vec![9, 10, 11, 12]);
        assert_eq!(parsed.packets[6].lacing, Lacing::Ebml);
        assert_eq!(parsed.packets[6].data.len(), 4);
        assert_eq!(parsed.packets[7].data.len(), 6);
        assert_eq!(parsed.packets[8].data.len(), 3);
    }

    #[test]
    fn mux_demux_roundtrip() {
        let mut muxer = Muxer::new(MuxerConfig {
            title: Some("Roundtrip".to_owned()),
            ..MuxerConfig::default()
        });
        let mut vtrack = Track::new(1, TrackType::Video, "V_MPEG4/ISO/AVC");
        vtrack.video = Some(VideoInfo {
            pixel_width: 320,
            pixel_height: 240,
            display_width: None,
            display_height: None,
            alpha_mode: None,
        });
        muxer.add_track(vtrack).unwrap();
        for i in 0..5i64 {
            muxer
                .add_packet(Packet {
                    track_number: 1,
                    timestamp_ns: i * 40_000_000,
                    relative_timestamp: 0,
                    duration_ns: Some(40_000_000),
                    is_keyframe: i == 0 || i == 4,
                    is_discardable: false,
                    is_invisible: false,
                    lacing: Lacing::None,
                    data: vec![i as u8; 16],
                })
                .unwrap();
        }
        let bytes = muxer.finish().unwrap();
        let parsed = demux(&bytes).unwrap();
        assert_eq!(parsed.header.doc_type, DocType::Matroska);
        assert_eq!(parsed.info.title.as_deref(), Some("Roundtrip"));
        assert_eq!(parsed.tracks.len(), 1);
        assert_eq!(parsed.packets.len(), 5);
        assert_eq!(parsed.packets[4].timestamp_ns, 160_000_000);
        assert!(!parsed.cues.is_empty());
        assert_eq!(parsed.seek_head.len(), 3);
    }

    #[test]
    fn fuzz_malformed_inputs_zero_panics() {
        let mut seed: u64 = 0xDEAD_BEEF_CAFE_BABEu64;
        let next = |s: &mut u64| -> u64 {
            *s ^= *s << 13;
            *s ^= *s >> 7;
            *s ^= *s << 17;
            *s
        };

        let limits = DemuxLimits {
            max_elements: 2000,
            max_packets: 1000,
            max_element_size: 1024 * 1024,
            ..DemuxLimits::default()
        };

        // 40,000 malformed fuzz iterations including truncated headers, absurd VINTs, 0-size loops.
        let mut buf = Vec::with_capacity(128);
        for iter in 0..40_000u32 {
            buf.clear();
            let mode = iter % 5;
            match mode {
                0 => {
                    let len = (next(&mut seed) % 96) as usize;
                    for _ in 0..len {
                        buf.push(next(&mut seed) as u8);
                    }
                }
                1 => {
                    // Valid EBML prefix + corrupted body
                    buf.extend_from_slice(&[0x1A, 0x45, 0xDF, 0xA3, 0x8B, 0x42, 0x82, 0x88]);
                    buf.extend_from_slice(b"matroska");
                    buf.extend_from_slice(&[
                        0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
                    ]);
                    let extra = (next(&mut seed) % 64) as usize;
                    for _ in 0..extra {
                        buf.push(next(&mut seed) as u8);
                    }
                }
                2 => {
                    // Repeated 0-size Void elements (infinite-loop guard test)
                    buf.extend_from_slice(&[0x1A, 0x45, 0xDF, 0xA3, 0x8B, 0x42, 0x82, 0x88]);
                    buf.extend_from_slice(b"matroska");
                    buf.extend_from_slice(&[
                        0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
                    ]);
                    for _ in 0..20 {
                        buf.extend_from_slice(&[0xEC, 0x80]);
                    }
                }
                3 => {
                    // Absurd VINT sizes (all-1s / huge 8-byte sizes)
                    buf.extend_from_slice(&[
                        0x1A, 0x45, 0xDF, 0xA3, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE,
                    ]);
                }
                _ => {
                    // Cluster with malformed SimpleBlock lacing
                    buf.extend_from_slice(&[0x1A, 0x45, 0xDF, 0xA3, 0x8B, 0x42, 0x82, 0x88]);
                    buf.extend_from_slice(b"matroska");
                    buf.extend_from_slice(&[
                        0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
                    ]);
                    buf.extend_from_slice(&[
                        0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
                    ]);
                    buf.extend_from_slice(&[0xA3, 0x88, 0x81, 0x00, 0x00]);
                    buf.push(((next(&mut seed) % 4) << 1) as u8);
                    for _ in 0..4 {
                        buf.push(next(&mut seed) as u8);
                    }
                }
            }
            let _ = demux_with_limits(&buf, &limits);
        }
    }

    #[test]
    fn edge_case_unknown_size_segment_and_cluster() {
        let mut file = Vec::new();
        // EBML header with DocType = "matroska"
        let mut ebml_hdr = Vec::new();
        write_str_element(&mut ebml_hdr, ids::DOC_TYPE, "matroska").unwrap();
        write_master_element(&mut file, ids::EBML, &ebml_hdr).unwrap();

        // Unknown-size Segment
        write_element_id(&mut file, ids::SEGMENT).unwrap();
        write_unknown_size(&mut file);

        // Unknown-size Cluster
        write_element_id(&mut file, ids::CLUSTER).unwrap();
        write_unknown_size(&mut file);
        write_uint_element(&mut file, ids::TIMESTAMP, 1000).unwrap();

        // One SimpleBlock inside unknown-size Cluster
        let mut sb = Vec::new();
        write_vint_size(&mut sb, 1).unwrap();
        sb.extend_from_slice(&0i16.to_be_bytes());
        sb.push(0x80);
        sb.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
        write_element_id(&mut file, ids::SIMPLE_BLOCK).unwrap();
        write_vint_size(&mut file, sb.len() as u64).unwrap();
        file.extend_from_slice(&sb);

        // Terminated cleanly by a Cues element (Segment child)
        let mut cues = Vec::new();
        write_uint_element(&mut cues, ids::CUE_TIME, 1000).unwrap();
        let mut cue_point = Vec::new();
        write_master_element(&mut cue_point, ids::CUE_POINT, &cues).unwrap();
        write_master_element(&mut file, ids::CUES, &cue_point).unwrap();

        let parsed = demux(&file).unwrap();
        assert_eq!(parsed.packets.len(), 1);
        assert_eq!(parsed.packets[0].timestamp_ns, 1_000_000_000);
        assert_eq!(parsed.packets[0].data, vec![0xDE, 0xAD, 0xBE, 0xEF]);
    }

    #[test]
    fn edge_case_zero_size_elements() {
        let mut file = Vec::new();
        let mut ebml_hdr = Vec::new();
        write_str_element(&mut ebml_hdr, ids::DOC_TYPE, "matroska").unwrap();
        write_master_element(&mut file, ids::EBML, &ebml_hdr).unwrap();

        let mut seg = Vec::new();
        // 0-size Void, Info, Tracks, Cluster, Cues, Tags
        for &id in &[
            ids::VOID,
            ids::INFO,
            ids::TRACKS,
            ids::CLUSTER,
            ids::CUES,
            ids::TAGS,
        ] {
            write_element_id(&mut seg, id).unwrap();
            seg.push(0x80); // size 0
        }
        write_master_element(&mut file, ids::SEGMENT, &seg).unwrap();

        let parsed = demux(&file).unwrap();
        assert!(parsed.tracks.is_empty());
        assert!(parsed.packets.is_empty());
    }

    #[test]
    fn edge_case_truncated_block_group_and_simple_block() {
        let mut ebml_hdr = Vec::new();
        write_str_element(&mut ebml_hdr, ids::DOC_TYPE, "matroska").unwrap();

        // Truncated SimpleBlock (only 2 bytes after track VINT)
        let mut file1 = Vec::new();
        write_master_element(&mut file1, ids::EBML, &ebml_hdr).unwrap();
        let mut cluster1 = Vec::new();
        write_element_id(&mut cluster1, ids::SIMPLE_BLOCK).unwrap();
        write_vint_size(&mut cluster1, 3).unwrap();
        cluster1.extend_from_slice(&[0x81, 0x00, 0x01]);
        let mut seg1 = Vec::new();
        write_master_element(&mut seg1, ids::CLUSTER, &cluster1).unwrap();
        write_master_element(&mut file1, ids::SEGMENT, &seg1).unwrap();
        assert_eq!(demux(&file1), Err(MkvError::UnexpectedEof));

        // Truncated BlockGroup (size claims 10 bytes, only 4 present)
        let mut file2 = Vec::new();
        write_master_element(&mut file2, ids::EBML, &ebml_hdr).unwrap();
        let mut cluster2 = Vec::new();
        write_element_id(&mut cluster2, ids::BLOCK_GROUP).unwrap();
        write_vint_size(&mut cluster2, 10).unwrap();
        cluster2.extend_from_slice(&[0xA1, 0x84, 0x81, 0x00]);
        let mut seg2 = Vec::new();
        write_master_element(&mut seg2, ids::CLUSTER, &cluster2).unwrap();
        write_master_element(&mut file2, ids::SEGMENT, &seg2).unwrap();
        assert_eq!(demux(&file2), Err(MkvError::UnexpectedEof));
    }

    #[test]
    fn edge_case_timecode_scale_zero() {
        let mut ebml_hdr = Vec::new();
        write_str_element(&mut ebml_hdr, ids::DOC_TYPE, "matroska").unwrap();
        let mut info = Vec::new();
        write_uint_element(&mut info, ids::TIMECODE_SCALE, 0).unwrap();
        let mut seg = Vec::new();
        write_master_element(&mut seg, ids::INFO, &info).unwrap();
        let mut file = Vec::new();
        write_master_element(&mut file, ids::EBML, &ebml_hdr).unwrap();
        write_master_element(&mut file, ids::SEGMENT, &seg).unwrap();
        assert_eq!(demux(&file), Err(MkvError::InvalidTimestamp));

        let mut muxer = Muxer::new(MuxerConfig {
            timecode_scale: 0,
            ..MuxerConfig::default()
        });
        muxer
            .add_track(Track::new(1, TrackType::Video, "V_VP9"))
            .unwrap();
        assert_eq!(muxer.finish(), Err(MkvError::InvalidTimestamp));
    }

    #[test]
    fn edge_case_absurd_vint_sizes() {
        // Huge 8-byte EBML element size (0x01FF_FFFF_FFFF_FFFE)
        let huge = [
            0x1A, 0x45, 0xDF, 0xA3, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE,
        ];
        assert_eq!(demux(&huge), Err(MkvError::ElementTooLarge));

        // write_vint_size rejects u64::MAX without panicking
        let mut out = Vec::new();
        assert_eq!(
            write_vint_size(&mut out, u64::MAX),
            Err(MkvError::ElementTooLarge)
        );
    }

    #[test]
    fn edge_case_nested_depth_over_16() {
        // Wrap 24 nested Segment master elements (exceeds default max_depth = 16).
        let mut nested = Vec::new();
        write_uint_element(&mut nested, ids::TIMESTAMP, 42).unwrap();
        for _ in 0..24 {
            let mut outer = Vec::new();
            write_master_element(&mut outer, ids::SEGMENT, &nested).unwrap();
            nested = outer;
        }
        let nodes = inspect_ebml(&nested, 1000).unwrap();
        assert!(!nodes.is_empty());
        assert!(nodes.iter().all(|n| n.depth <= 16));
    }

    #[test]
    fn edge_case_negative_relative_timestamp() {
        let mut ebml_hdr = Vec::new();
        write_str_element(&mut ebml_hdr, ids::DOC_TYPE, "matroska").unwrap();

        let mut cluster = Vec::new();
        write_uint_element(&mut cluster, ids::TIMESTAMP, 100).unwrap();
        let mut sb = Vec::new();
        write_vint_size(&mut sb, 1).unwrap();
        sb.extend_from_slice(&(-25i16).to_be_bytes());
        sb.push(0x00);
        sb.extend_from_slice(&[0xAA, 0xBB]);
        write_element_id(&mut cluster, ids::SIMPLE_BLOCK).unwrap();
        write_vint_size(&mut cluster, sb.len() as u64).unwrap();
        cluster.extend_from_slice(&sb);

        let mut seg = Vec::new();
        write_master_element(&mut seg, ids::CLUSTER, &cluster).unwrap();
        let mut file = Vec::new();
        write_master_element(&mut file, ids::EBML, &ebml_hdr).unwrap();
        write_master_element(&mut file, ids::SEGMENT, &seg).unwrap();

        let parsed = demux(&file).unwrap();
        assert_eq!(parsed.packets.len(), 1);
        assert_eq!(parsed.packets[0].relative_timestamp, -25);
        assert_eq!(parsed.packets[0].timestamp_ns, 75_000_000);
    }

    #[test]
    fn edge_case_ebml_lacing_single_frame() {
        let mut ebml_hdr = Vec::new();
        write_str_element(&mut ebml_hdr, ids::DOC_TYPE, "matroska").unwrap();

        let mut cluster = Vec::new();
        write_uint_element(&mut cluster, ids::TIMESTAMP, 0).unwrap();
        let mut sb = Vec::new();
        write_vint_size(&mut sb, 1).unwrap();
        sb.extend_from_slice(&0i16.to_be_bytes());
        sb.push(3 << 1); // EBML lacing
        sb.push(0); // frame_count - 1 == 0 => 1 frame (no lace sizes)
        sb.extend_from_slice(&[1, 2, 3, 4, 5]);
        write_element_id(&mut cluster, ids::SIMPLE_BLOCK).unwrap();
        write_vint_size(&mut cluster, sb.len() as u64).unwrap();
        cluster.extend_from_slice(&sb);

        let mut seg = Vec::new();
        write_master_element(&mut seg, ids::CLUSTER, &cluster).unwrap();
        let mut file = Vec::new();
        write_master_element(&mut file, ids::EBML, &ebml_hdr).unwrap();
        write_master_element(&mut file, ids::SEGMENT, &seg).unwrap();

        let parsed = demux(&file).unwrap();
        assert_eq!(parsed.packets.len(), 1);
        assert_eq!(parsed.packets[0].lacing, Lacing::Ebml);
        assert_eq!(parsed.packets[0].data, vec![1, 2, 3, 4, 5]);
    }
}

//! Safe, zero-dependency pure-Rust Matroska and WebM (EBML) muxer and demuxer.

#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

pub use mkvrs_core::{
    demux, demux_with_limits, inspect_ebml, AudioInfo, CuePoint, CueTrackPosition, DemuxLimits,
    DocType, EbmlHeader, EbmlNode, Lacing, MatroskaFile, MkvError, Muxer, MuxerConfig, Packet,
    SeekEntry, SegmentInfo, SimpleTag, Tag, Track, TrackType, VideoInfo,
};

/// Reads and demuxes a Matroska or WebM file from disk.
pub fn open_file(path: impl AsRef<Path>) -> Result<MatroskaFile, Box<dyn std::error::Error>> {
    let bytes = fs::read(path)?;
    let parsed = demux(&bytes)?;
    Ok(parsed)
}

/// Writes a serialized Matroska or WebM buffer to disk.
pub fn write_file(path: impl AsRef<Path>, bytes: &[u8]) -> std::io::Result<()> {
    fs::write(path, bytes)
}

/// Re-muxes a parsed `MatroskaFile` into a clean Matroska or WebM byte buffer.
pub fn remux(file: &MatroskaFile, config: MuxerConfig) -> Result<Vec<u8>, MkvError> {
    let mut muxer = Muxer::new(config);
    for track in &file.tracks {
        muxer.add_track(track.clone())?;
    }
    for pkt in &file.packets {
        muxer.add_packet(pkt.clone())?;
    }
    muxer.finish()
}

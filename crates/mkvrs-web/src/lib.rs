//! Minimal WebAssembly Matroska/WebM EBML inspector.

#![allow(missing_docs, clippy::not_unsafe_ptr_arg_deref)]

use core::fmt::Write;
use core::slice;
use std::cell::RefCell;

use mkvrs_core::{demux, inspect_ebml, TrackType};

thread_local! {
    static REPORT_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let ptr = v.as_mut_ptr();
    core::mem::forget(v);
    ptr
}

#[no_mangle]
pub extern "C" fn dealloc(ptr: *mut u8, cap: usize) {
    if !ptr.is_null() {
        unsafe {
            drop(Vec::from_raw_parts(ptr, 0, cap));
        }
    }
}

#[no_mangle]
pub extern "C" fn inspect_ptr() -> *const u8 {
    REPORT_BUF.with(|buf| buf.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn inspect_len() -> usize {
    REPORT_BUF.with(|buf| buf.borrow().len())
}

/// Inspects a Matroska/WebM byte buffer and writes a plain-text report into `REPORT_BUF`.
/// Returns 0 on success, -1 on null input, or -2 on parse error.
#[no_mangle]
pub extern "C" fn inspect_mkv(ptr: *const u8, len: usize) -> i32 {
    if ptr.is_null() || len == 0 {
        return -1;
    }
    let data = unsafe { slice::from_raw_parts(ptr, len) };
    let mut out = String::with_capacity(2048);

    match demux(data) {
        Ok(file) => {
            let _ = writeln!(out, "DocType: {}", file.header.doc_type.as_str());
            let _ = writeln!(out, "EBML Version: {}", file.header.ebml_version);
            let _ = writeln!(out, "TimestampScale: {} ns", file.info.timecode_scale);
            if let Some(dur_ns) = file.info.duration_ns() {
                let _ = writeln!(out, "Duration: {:.3} s", dur_ns / 1_000_000_000.0);
            }
            if let Some(ref app) = file.info.muxing_app {
                let _ = writeln!(out, "MuxingApp: {app}");
            }
            let _ = writeln!(
                out,
                "Tracks: {} | Packets: {} | Cues: {} | Tags: {}",
                file.tracks.len(),
                file.packets.len(),
                file.cues.len(),
                file.tags.len()
            );
            let _ = writeln!(out, "\n--- Tracks ---");
            for t in &file.tracks {
                let kind = match t.track_type {
                    TrackType::Video => "video",
                    TrackType::Audio => "audio",
                    TrackType::Subtitle => "subtitle",
                    _ => "other",
                };
                let _ = write!(out, "#{} [{}] {}", t.number, kind, t.codec_id);
                if let Some(ref v) = t.video {
                    let _ = write!(out, " {}x{}", v.pixel_width, v.pixel_height);
                }
                if let Some(ref a) = t.audio {
                    let _ = write!(out, " {}Hz {}ch", a.sampling_frequency, a.channels);
                }
                let _ = writeln!(out, " (private {}B)", t.codec_private.len());
            }
        }
        Err(e) => {
            let _ = writeln!(out, "Error: {e}");
            REPORT_BUF.with(|buf| {
                let mut b = buf.borrow_mut();
                b.clear();
                b.extend_from_slice(out.as_bytes());
            });
            return -2;
        }
    }

    if let Ok(nodes) = inspect_ebml(data, 128) {
        let _ = writeln!(out, "\n--- EBML Tree (first {} nodes) ---", nodes.len());
        for n in nodes {
            for _ in 0..n.depth {
                out.push_str("  ");
            }
            match n.size {
                Some(sz) => {
                    let _ = writeln!(out, "@{} 0x{:X} {} ({} bytes)", n.offset, n.id, n.name, sz);
                }
                None => {
                    let _ = writeln!(out, "@{} 0x{:X} {} (unknown size)", n.offset, n.id, n.name);
                }
            }
        }
    }

    REPORT_BUF.with(|buf| {
        let mut b = buf.borrow_mut();
        b.clear();
        b.extend_from_slice(out.as_bytes());
    });
    0
}

//! C ABI bindings for `mkvrs`.
//!
//! All exported symbols are prefixed with `mkvrs_`, validate pointers for null,
//! and trap panics across the FFI boundary via `std::panic::catch_unwind`.

#![allow(missing_docs, clippy::not_unsafe_ptr_arg_deref)]

use core::ffi::{c_char, c_int};
use core::panic::AssertUnwindSafe;
use core::ptr;
use core::slice;
use std::ffi::CStr;
use std::panic::catch_unwind;

use mkvrs_core::{
    demux, AudioInfo, DocType, Lacing, MatroskaFile, MkvError, Muxer, MuxerConfig, Packet, Track,
    TrackType, VideoInfo,
};

/// Return status codes for `mkvrs_*` C ABI functions.
pub const MKVRS_OK: c_int = 0;
pub const MKVRS_ERR_NULL: c_int = -1;
pub const MKVRS_ERR_PARSE: c_int = -2;
pub const MKVRS_ERR_BOUNDS: c_int = -3;
pub const MKVRS_ERR_INVALID_ARG: c_int = -4;
pub const MKVRS_ERR_PANIC: c_int = -99;

static VERSION_CSTR: &[u8] = b"0.1.0\0";

/// Opaque demuxed Matroska/WebM handle.
pub struct MkvrsHandle {
    file: MatroskaFile,
}

/// Opaque Matroska/WebM muxer handle.
pub struct MkvrsMuxer {
    muxer: Option<Muxer>,
}

/// C-compatible track summary.
#[repr(C)]
pub struct MkvrsTrackInfo {
    pub number: u64,
    pub track_type: u64,
    pub pixel_width: u64,
    pub pixel_height: u64,
    pub sampling_frequency: f64,
    pub channels: u64,
    pub codec_id_len: usize,
    pub codec_private_len: usize,
}

/// C-compatible packet metadata.
#[repr(C)]
pub struct MkvrsPacketInfo {
    pub track_number: u64,
    pub timestamp_ns: i64,
    pub duration_ns: i64,
    pub is_keyframe: u8,
    pub is_discardable: u8,
    pub is_invisible: u8,
    pub data_len: usize,
}

fn error_code(_err: &MkvError) -> c_int {
    MKVRS_ERR_PARSE
}

#[no_mangle]
pub extern "C" fn mkvrs_version() -> *const c_char {
    VERSION_CSTR.as_ptr().cast::<c_char>()
}

#[no_mangle]
pub extern "C" fn mkvrs_open(data: *const u8, len: usize, out_err: *mut c_int) -> *mut MkvrsHandle {
    let res = catch_unwind(AssertUnwindSafe(|| {
        if data.is_null() || len == 0 {
            if !out_err.is_null() {
                unsafe { *out_err = MKVRS_ERR_NULL };
            }
            return ptr::null_mut();
        }
        let slice = unsafe { slice::from_raw_parts(data, len) };
        match demux(slice) {
            Ok(file) => {
                if !out_err.is_null() {
                    unsafe { *out_err = MKVRS_OK };
                }
                Box::into_raw(Box::new(MkvrsHandle { file }))
            }
            Err(e) => {
                if !out_err.is_null() {
                    unsafe { *out_err = error_code(&e) };
                }
                ptr::null_mut()
            }
        }
    }));
    res.unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn mkvrs_close(handle: *mut MkvrsHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !handle.is_null() {
            unsafe {
                drop(Box::from_raw(handle));
            }
        }
    }));
}

#[no_mangle]
pub extern "C" fn mkvrs_doc_type(handle: *const MkvrsHandle) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return MKVRS_ERR_NULL;
        }
        let h = unsafe { &*handle };
        match h.file.header.doc_type {
            DocType::Matroska => 1,
            DocType::WebM => 2,
            DocType::Other(_) => 3,
        }
    }))
    .unwrap_or(MKVRS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn mkvrs_timecode_scale(handle: *const MkvrsHandle) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        unsafe { (*handle).file.info.timecode_scale }
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mkvrs_duration_ns(handle: *const MkvrsHandle) -> f64 {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return -1.0;
        }
        unsafe { (*handle).file.info.duration_ns().unwrap_or(-1.0) }
    }))
    .unwrap_or(-1.0)
}

#[no_mangle]
pub extern "C" fn mkvrs_track_count(handle: *const MkvrsHandle) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        unsafe { (*handle).file.tracks.len() }
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mkvrs_track_info(
    handle: *const MkvrsHandle,
    index: usize,
    out_info: *mut MkvrsTrackInfo,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || out_info.is_null() {
            return MKVRS_ERR_NULL;
        }
        let h = unsafe { &*handle };
        let Some(t) = h.file.tracks.get(index) else {
            return MKVRS_ERR_BOUNDS;
        };
        let (pw, ph) = t
            .video
            .as_ref()
            .map(|v| (v.pixel_width, v.pixel_height))
            .unwrap_or((0, 0));
        let (sr, ch) = t
            .audio
            .as_ref()
            .map(|a| (a.sampling_frequency, a.channels))
            .unwrap_or((0.0, 0));
        unsafe {
            *out_info = MkvrsTrackInfo {
                number: t.number,
                track_type: t.track_type.as_u64(),
                pixel_width: pw,
                pixel_height: ph,
                sampling_frequency: sr,
                channels: ch,
                codec_id_len: t.codec_id.len(),
                codec_private_len: t.codec_private.len(),
            };
        }
        MKVRS_OK
    }))
    .unwrap_or(MKVRS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn mkvrs_packet_count(handle: *const MkvrsHandle) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        unsafe { (*handle).file.packets.len() }
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mkvrs_packet_info(
    handle: *const MkvrsHandle,
    index: usize,
    out_info: *mut MkvrsPacketInfo,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || out_info.is_null() {
            return MKVRS_ERR_NULL;
        }
        let h = unsafe { &*handle };
        let Some(p) = h.file.packets.get(index) else {
            return MKVRS_ERR_BOUNDS;
        };
        unsafe {
            *out_info = MkvrsPacketInfo {
                track_number: p.track_number,
                timestamp_ns: p.timestamp_ns,
                duration_ns: p.duration_ns.map(|d| d as i64).unwrap_or(-1),
                is_keyframe: u8::from(p.is_keyframe),
                is_discardable: u8::from(p.is_discardable),
                is_invisible: u8::from(p.is_invisible),
                data_len: p.data.len(),
            };
        }
        MKVRS_OK
    }))
    .unwrap_or(MKVRS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn mkvrs_packet_copy_data(
    handle: *const MkvrsHandle,
    index: usize,
    out_buf: *mut u8,
    buf_len: usize,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() || out_buf.is_null() {
            return MKVRS_ERR_NULL;
        }
        let h = unsafe { &*handle };
        let Some(p) = h.file.packets.get(index) else {
            return MKVRS_ERR_BOUNDS;
        };
        if buf_len < p.data.len() {
            return MKVRS_ERR_BOUNDS;
        }
        unsafe {
            ptr::copy_nonoverlapping(p.data.as_ptr(), out_buf, p.data.len());
        }
        MKVRS_OK
    }))
    .unwrap_or(MKVRS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn mkvrs_cue_count(handle: *const MkvrsHandle) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        unsafe { (*handle).file.cues.len() }
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mkvrs_tag_count(handle: *const MkvrsHandle) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return 0;
        }
        unsafe { (*handle).file.tags.len() }
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mkvrs_mux_new(is_webm: u8) -> *mut MkvrsMuxer {
    catch_unwind(AssertUnwindSafe(|| {
        let cfg = if is_webm != 0 {
            MuxerConfig::webm()
        } else {
            MuxerConfig::default()
        };
        Box::into_raw(Box::new(MkvrsMuxer {
            muxer: Some(Muxer::new(cfg)),
        }))
    }))
    .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn mkvrs_mux_add_track(
    muxer: *mut MkvrsMuxer,
    number: u64,
    track_type: u64,
    codec_id: *const c_char,
    pixel_width: u64,
    pixel_height: u64,
    sampling_frequency: f64,
    channels: u64,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if muxer.is_null() || codec_id.is_null() {
            return MKVRS_ERR_NULL;
        }
        let m = unsafe { &mut *muxer };
        let Some(ref mut inner) = m.muxer else {
            return MKVRS_ERR_INVALID_ARG;
        };
        let Ok(codec_str) = unsafe { CStr::from_ptr(codec_id) }.to_str() else {
            return MKVRS_ERR_INVALID_ARG;
        };
        let tt = TrackType::from_u64(track_type);
        let mut track = Track::new(number, tt, codec_str);
        if tt == TrackType::Video {
            track.video = Some(VideoInfo {
                pixel_width,
                pixel_height,
                display_width: None,
                display_height: None,
                alpha_mode: None,
            });
        } else if tt == TrackType::Audio {
            track.audio = Some(AudioInfo {
                sampling_frequency,
                output_sampling_frequency: None,
                channels,
                bit_depth: None,
            });
        }
        match inner.add_track(track) {
            Ok(_) => MKVRS_OK,
            Err(e) => error_code(&e),
        }
    }))
    .unwrap_or(MKVRS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn mkvrs_mux_add_packet(
    muxer: *mut MkvrsMuxer,
    track_number: u64,
    timestamp_ns: i64,
    is_keyframe: u8,
    data: *const u8,
    len: usize,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if muxer.is_null() || (data.is_null() && len > 0) {
            return MKVRS_ERR_NULL;
        }
        let m = unsafe { &mut *muxer };
        let Some(ref mut inner) = m.muxer else {
            return MKVRS_ERR_INVALID_ARG;
        };
        let payload = if len == 0 {
            Vec::new()
        } else {
            unsafe { slice::from_raw_parts(data, len) }.to_vec()
        };
        let pkt = Packet {
            track_number,
            timestamp_ns,
            relative_timestamp: 0,
            duration_ns: None,
            is_keyframe: is_keyframe != 0,
            is_discardable: false,
            is_invisible: false,
            lacing: Lacing::None,
            data: payload,
        };
        match inner.add_packet(pkt) {
            Ok(()) => MKVRS_OK,
            Err(e) => error_code(&e),
        }
    }))
    .unwrap_or(MKVRS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn mkvrs_mux_finish(
    muxer: *mut MkvrsMuxer,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if muxer.is_null() || out_ptr.is_null() || out_len.is_null() {
            return MKVRS_ERR_NULL;
        }
        let m = unsafe { &mut *muxer };
        let Some(inner) = m.muxer.take() else {
            return MKVRS_ERR_INVALID_ARG;
        };
        match inner.finish() {
            Ok(bytes) => {
                let mut boxed = bytes.into_boxed_slice();
                let ptr = boxed.as_mut_ptr();
                let len = boxed.len();
                core::mem::forget(boxed);
                unsafe {
                    *out_ptr = ptr;
                    *out_len = len;
                }
                MKVRS_OK
            }
            Err(e) => error_code(&e),
        }
    }))
    .unwrap_or(MKVRS_ERR_PANIC)
}

#[no_mangle]
pub extern "C" fn mkvrs_mux_free(muxer: *mut MkvrsMuxer) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !muxer.is_null() {
            unsafe {
                drop(Box::from_raw(muxer));
            }
        }
    }));
}

#[no_mangle]
pub extern "C" fn mkvrs_buffer_free(ptr: *mut u8, len: usize) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !ptr.is_null() && len > 0 {
            unsafe {
                let slice = slice::from_raw_parts_mut(ptr, len);
                drop(Box::from_raw(slice));
            }
        }
    }));
}

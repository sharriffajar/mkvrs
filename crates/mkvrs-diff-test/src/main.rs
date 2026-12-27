//! Differential parity harness comparing `mkvrs` against local `ffmpeg` / `ffprobe`.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use mkvrs::{demux, remux, DocType, MuxerConfig, TrackType};

const MKV_PATH: &str = "/tmp/mkvrs_parity_h264_aac.mkv";
const MKV_REMUX_PATH: &str = "/tmp/mkvrs_parity_h264_aac_remux.mkv";
const MKV_BF_PATH: &str = "/tmp/mkvrs_parity_h264_bf2_aac.mkv";
const MKV_BF_REMUX_PATH: &str = "/tmp/mkvrs_parity_h264_bf2_aac_remux.mkv";
const MKV_HEVC_PATH: &str = "/tmp/mkvrs_parity_hevc_ac3.mkv";
const MKV_HEVC_REMUX_PATH: &str = "/tmp/mkvrs_parity_hevc_ac3_remux.mkv";
const WEBM_PATH: &str = "/tmp/mkvrs_parity_vp9_opus.webm";
const WEBM_REMUX_PATH: &str = "/tmp/mkvrs_parity_vp9_opus_remux.webm";
const WEBM_AV1_PATH: &str = "/tmp/mkvrs_parity_av1_opus.webm";
const WEBM_AV1_REMUX_PATH: &str = "/tmp/mkvrs_parity_av1_opus_remux.webm";

fn run_cmd(prog: &str, args: &[&str]) -> String {
    let out = Command::new(prog)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("failed to run {prog}: {e}"));
    if !out.status.success() {
        panic!(
            "{prog} {:?} failed:\nstdout: {}\nstderr: {}",
            args,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if stdout.is_empty() {
        stderr
    } else {
        stdout
    }
}

fn ffprobe_warnings(path: &str) -> String {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "warning",
            "-show_format",
            "-show_streams",
            "-show_packets",
            path,
        ])
        .output()
        .expect("ffprobe failed");
    assert!(
        out.status.success(),
        "ffprobe failed on {path}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stderr).trim().to_owned()
}

fn ffprobe_stream_count(path: &str) -> usize {
    let s = run_cmd(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "stream=index",
            "-of",
            "csv=p=0",
            path,
        ],
    );
    s.lines().filter(|l| !l.trim().is_empty()).count()
}

fn ffprobe_packet_count(path: &str) -> usize {
    let s = run_cmd(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "packet=pts_time",
            "-of",
            "csv=p=0",
            path,
        ],
    );
    s.lines().filter(|l| !l.trim().is_empty()).count()
}

fn cleanup() {
    for p in [
        MKV_PATH,
        MKV_REMUX_PATH,
        MKV_BF_PATH,
        MKV_BF_REMUX_PATH,
        MKV_HEVC_PATH,
        MKV_HEVC_REMUX_PATH,
        WEBM_PATH,
        WEBM_REMUX_PATH,
        WEBM_AV1_PATH,
        WEBM_AV1_REMUX_PATH,
    ] {
        if Path::new(p).exists() {
            let _ = fs::remove_file(p);
        }
    }
}

fn test_container(
    label: &str,
    src_path: &str,
    remux_path: &str,
    expected_doc: DocType,
    expected_codecs: &[&str],
) -> (usize, f64, f64) {
    let raw = fs::read(src_path).expect("read generated file");
    let size = raw.len();

    // Demux benchmark (warmup + timed iterations)
    let _ = demux(&raw).expect("warmup demux failed");
    let iters = 200usize;
    let t0 = Instant::now();
    let mut parsed = None;
    for _ in 0..iters {
        parsed = Some(demux(&raw).expect("demux failed"));
    }
    let demux_secs = t0.elapsed().as_secs_f64();
    let demux_mb_s = ((size * iters) as f64 / (1024.0 * 1024.0)) / demux_secs;
    let file = parsed.unwrap();

    assert_eq!(
        file.header.doc_type, expected_doc,
        "{label} DocType mismatch"
    );

    let ff_streams = ffprobe_stream_count(src_path);
    let ff_packets = ffprobe_packet_count(src_path);
    assert_eq!(
        file.tracks.len(),
        ff_streams,
        "{label} track count mismatch: mkvrs={} ffprobe={}",
        file.tracks.len(),
        ff_streams
    );
    assert_eq!(
        file.packets.len(),
        ff_packets,
        "{label} packet count mismatch: mkvrs={} ffprobe={}",
        file.packets.len(),
        ff_packets
    );

    for (i, expected_codec) in expected_codecs.iter().enumerate() {
        assert_eq!(
            file.tracks[i].codec_id, *expected_codec,
            "{label} track {i} codec mismatch"
        );
    }

    let video_track = file
        .tracks
        .iter()
        .find(|t| t.track_type == TrackType::Video)
        .expect("missing video track");
    let vi = video_track.video.as_ref().expect("missing video info");
    assert_eq!((vi.pixel_width, vi.pixel_height), (160, 120));

    let audio_track = file
        .tracks
        .iter()
        .find(|t| t.track_type == TrackType::Audio)
        .expect("missing audio track");
    let ai = audio_track.audio.as_ref().expect("missing audio info");
    assert_eq!(ai.channels, 2);

    // Remux benchmark + round-trip verification
    let cfg = match expected_doc {
        DocType::WebM => MuxerConfig::webm(),
        _ => MuxerConfig::default(),
    };
    let t1 = Instant::now();
    let mut remuxed = Vec::new();
    for _ in 0..iters {
        remuxed = remux(&file, cfg.clone()).expect("remux failed");
    }
    let mux_secs = t1.elapsed().as_secs_f64();
    let mux_mb_s = ((remuxed.len() * iters) as f64 / (1024.0 * 1024.0)) / mux_secs;

    fs::write(remux_path, &remuxed).expect("write remuxed file");
    let warnings = ffprobe_warnings(remux_path);
    assert!(
        warnings.is_empty(),
        "{label} remux produced ffprobe warnings:\n{warnings}"
    );

    let rt = demux(&remuxed).expect("roundtrip demux failed");
    assert_eq!(rt.tracks.len(), file.tracks.len());
    assert_eq!(rt.packets.len(), file.packets.len());
    assert_eq!(rt.header.doc_type, expected_doc);

    let rt_ff_packets = ffprobe_packet_count(remux_path);
    assert_eq!(
        rt_ff_packets, ff_packets,
        "{label} remux packet count mismatch"
    );

    println!(
        "[PASS] {label}: size={}B tracks={} packets={} ffprobe_warnings=0 demux={:.1} MB/s mux={:.1} MB/s",
        size,
        file.tracks.len(),
        file.packets.len(),
        demux_mb_s,
        mux_mb_s
    );
    (size, demux_mb_s, mux_mb_s)
}

fn main() {
    cleanup();

    // Generate real H.264 + AAC MKV
    run_cmd(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=160x120:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2:sample_rate=48000",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-ac",
            "2",
            "-b:a",
            "64k",
            MKV_PATH,
        ],
    );

    // Generate real VP9 + Opus WebM
    run_cmd(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=160x120:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2:sample_rate=48000",
            "-c:v",
            "libvpx-vp9",
            "-deadline",
            "realtime",
            "-cpu-used",
            "8",
            "-b:v",
            "100k",
            "-c:a",
            "libopus",
            "-ac",
            "2",
            "-b:a",
            "48k",
            WEBM_PATH,
        ],
    );

    // Generate real 4s H.264 with B-frames (-bf 2) + AAC MKV
    run_cmd(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=4:size=160x120:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=4:sample_rate=48000",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-bf",
            "2",
            "-g",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-ac",
            "2",
            "-b:a",
            "64k",
            MKV_BF_PATH,
        ],
    );

    // Generate real 4s HEVC + AC-3 MKV
    run_cmd(
        "ffmpeg",
        &[
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=4:size=160x120:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=4:sample_rate=48000",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-x265-params",
            "log-level=error",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "ac3",
            "-ac",
            "2",
            "-b:a",
            "96k",
            MKV_HEVC_PATH,
        ],
    );

    // Generate real 3s AV1 + Opus WebM if libsvtav1 is available
    let encoders = run_cmd("ffmpeg", &["-hide_banner", "-encoders"]);
    let has_svtav1 = encoders.contains("libsvtav1");
    if has_svtav1 {
        run_cmd(
            "ffmpeg",
            &[
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=3:size=160x120:rate=15",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=3:sample_rate=48000",
                "-c:v",
                "libsvtav1",
                "-preset",
                "12",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "libopus",
                "-ac",
                "2",
                "-b:a",
                "48k",
                WEBM_AV1_PATH,
            ],
        );
    }

    let res = std::panic::catch_unwind(|| {
        test_container(
            "MKV (H.264 + AAC, 2s)",
            MKV_PATH,
            MKV_REMUX_PATH,
            DocType::Matroska,
            &["V_MPEG4/ISO/AVC", "A_AAC"],
        );
        test_container(
            "MKV (H.264 B-frames -bf 2 + AAC, 4s)",
            MKV_BF_PATH,
            MKV_BF_REMUX_PATH,
            DocType::Matroska,
            &["V_MPEG4/ISO/AVC", "A_AAC"],
        );
        test_container(
            "MKV (HEVC + AC-3, 4s)",
            MKV_HEVC_PATH,
            MKV_HEVC_REMUX_PATH,
            DocType::Matroska,
            &["V_MPEGH/ISO/HEVC", "A_AC3"],
        );
        test_container(
            "WebM (VP9 + Opus, 2s)",
            WEBM_PATH,
            WEBM_REMUX_PATH,
            DocType::WebM,
            &["V_VP9", "A_OPUS"],
        );
        if has_svtav1 {
            test_container(
                "WebM (AV1 + Opus, 3s)",
                WEBM_AV1_PATH,
                WEBM_AV1_REMUX_PATH,
                DocType::WebM,
                &["V_AV1", "A_OPUS"],
            );
        }
    });

    cleanup();
    if let Err(payload) = res {
        std::panic::resume_unwind(payload);
    }
    println!("[PASS] All real-corpus FFmpeg/ffprobe parity checks passed and /tmp cleaned.");
}

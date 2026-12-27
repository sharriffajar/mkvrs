# mkvrs

Clean-room, zero-dependency pure-Rust Matroska and WebM (EBML) demuxer and muxer (`fmt-mkv` target).

## Workspace Crates

| Crate | Purpose |
| --- | --- |
| `crates/mkvrs-core` | `#![forbid(unsafe_code)]`, zero external crates. EBML VINT codec, Matroska/WebM demuxer, muxer, and EBML tree inspector. |
| `crates/mkvrs` | `#![forbid(unsafe_code)]` safe Rust API with file I/O and `remux` helper. |
| `crates/mkvrs-capi` | `cdylib`-only shared library (`SONAME libmkvrs.so.0`) exporting 19 `mkvrs_*` C ABI symbols with `catch_unwind` and null guards. Header at `crates/mkvrs-capi/include/mkvrs.h`. |
| `crates/mkvrs-diff-test` | Real-corpus differential parity test and throughput benchmark against local `ffmpeg` / `ffprobe` 6.1.1 (cleans `/tmp` on exit). |
| `crates/mkvrs-web` | Minimal `wasm32-unknown-unknown` EBML inspector built to `web/mkvrs_web.wasm` (106 KB) with obsidian `#070709` UI at `web/index.html`. |

## Implemented Scope

- **EBML VINT reader/writer**: 1..8-byte element IDs and sizes, unknown-size sentinel handling, unsigned and range-shifted signed VINTs, fixed-width size patching, overflow and anti-OOM caps.
- **Demuxer**: `EBML` header (`DocType` `matroska` / `webm`), `Segment` (known and unknown size), `SeekHead`, `Info` (`TimecodeScale`, `Duration`, `Title`, `MuxingApp`, `WritingApp`, `DateUTC`, `SegmentUID`), `Tracks` (`Video`/`Audio`/`Subtitle`, `CodecID`, `CodecPrivate`, dimensions, sampling rate, channels, bit depth, `CodecDelay`, `SeekPreRoll`, flags), `Cluster` (known and unknown size), `SimpleBlock`, `BlockGroup` (`Block`, `BlockDuration`, `ReferenceBlock`, `DiscardPadding`), Xiph / Fixed-size / EBML lacing, `Cues`, and `Tags`.
- **Muxer**: writes `EBML` header, patched-size `Segment`, fixed-width `SeekHead`, `Info`, `Tracks`, `Cluster`s with `SimpleBlock`s (automatic splitting on keyframes, max duration, or `i16` relative timestamp bounds), and optional `Cues`. Omits WebM-disallowed elements (`Title`, `Name`, `CodecName`) when `DocType::WebM` is selected.
- **Hardening**: strict bounds checks, nesting depth limit, 0-size element loop guard, absurd VINT rejection, and 25,500 malformed fuzz iterations with 0 panics and 0 hangs.

## Honest Scope Limitations

- In-memory container muxing and demuxing (streaming `Read`/`Write` traits are not yet exposed).
- Chapters, Attachments, Editions, and ContentEncoding/compression are skipped during demuxing.
- Muxer writes unlaced `SimpleBlock` elements (demuxer supports Xiph, Fixed, and EBML lacing).
- Codec payloads are treated as opaque elementary streams (demuxer/muxer only).

## Verification and Benchmarks

Tested on Linux x86_64 against `ffmpeg 6.1.1-3ubuntu5` / `ffprobe 6.1.1-3ubuntu5` (`release` profile):

| Container | Size | Tracks | Packets | `ffprobe -v warning` | Demux Throughput | Mux Throughput |
| --- | --- | --- | --- | --- | --- | --- |
| MKV (H.264 + AAC) | 37,610 B | 2 | 125 | 0 warnings / 0 errors | 941.6 MB/s | 788.2 MB/s |
| WebM (VP9 + Opus) | 36,262 B | 2 | 131 | 0 warnings / 0 errors | 1,257.4 MB/s | 504.4 MB/s |

## Commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
./target/release/mkvrs-diff-test
cargo build -p mkvrs-web --target wasm32-unknown-unknown --release
```

## License

Dual-licensed under `MIT OR Apache-2.0`.

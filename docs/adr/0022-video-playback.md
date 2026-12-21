# ADR 0022: Video playback

Status: accepted and implemented (2026-12-21). The benchmark gate chose (A) `rusty_vp9`
(Consequences); decision D1 is not needed.

Behaviour: `docs/specs/video-playback.md`. This ADR covers the libraries, threads, GPU
work, memory and packaging.

## Context

The 1.15.40.0 install has five WebM videos (measured with `ffprobe` and the `trace_headers`
bitstream filter of `ffmpeg`, both used only as local investigation tools):

| File | Video | Audio | Length | Bit rate | VP9 tiles |
|---|---|---|---|---|---|
| `Content/SplashScreens/Splash_UTG.webm` | VP8 1280×720, 60 fps | Opus 48 kHz stereo | 11.6 s | 2.6 Mbit/s | – |
| `Content/SplashScreens/Splash_FF.webm` | VP9 profile 0, 1920×1080, 29.97 fps | Opus 48 kHz stereo | 5.1 s | 1.6 Mbit/s | 4 columns |
| `Content/SplashScreens/Splash_Daedalic.webm` | VP9 profile 0, 1920×1080, 30 fps | Opus 48 kHz stereo | 15.1 s | 6.0 Mbit/s | 4 columns |
| `Content/SplashScreens/Ending.webm` | VP9 profile 0, 1920×1080, 30 fps | Opus 48 kHz stereo | 14.7 s | 5.6 Mbit/s | 4 columns |
| `DLC/Home & Harbor/Content/Video/DLC_end_video.webm` | VP9 profile 0, 1920×1080, 60 fps, with an alpha side stream (`ALPHA_MODE=1`, BlockAdditional) | none | 10.1 s | 3.1 Mbit/s | 4 columns |

All VP9 streams are 8-bit 4:2:0, studio range, colour space "unknown" (treated as BT.601),
`frame_parallel_decoding_mode = 1`. `Ending.webm` and the `.mp4` copies in
`Content/SplashScreens/Original/` are not used by the original (spec §2).

The original plays them through its own native library `webm_mem_playback` (BSD-3, FakeFish;
bundles libwebm, libvpx and libopus, all BSD-3): libvpx decoding with **one** thread, a CPU
YUV→RGBA conversion, a texture upload per frame, and an OpenAL stream in the `video` sound
category.

Constraints: no `unsafe` in our code and safe crates preferred (AGENTS §3); licences
compatible with GPL-3.0-or-later (AGENTS §2.2); heavy per-frame visual work on the GPU,
never block the main thread, channels instead of locks (AGENTS §4, ARCHITECTURE §3);
packaging is a Linux AppImage and a portable Windows zip (ARCHITECTURE §17).

The target machine class is the user's: AMD Ryzen 5 5500U (Zen 2 laptop CPU, 6 cores /
12 threads, AVX2), RTX 3050, 14 GB RAM.

## Options considered

1. **Pure-Rust demuxer and decoders** (chosen, below).
2. **libvpx + libopus through FFI crates** (`env-libvpx-sys`, `libvpx-native-sys`,
   `shiguredo_libvpx`; `opus`/`opusic-sys`, `audiopus`). Mature and fast (SIMD, row and
   tile threads), BSD-3 native code. Costs: a native build (libvpx's `configure` + make and
   NASM/YASM; on Windows MSYS2, or `shiguredo_libvpx`'s default of downloading prebuilt
   binaries from GitHub at build time), bindgen, raw bindings or young safe wrappers, and an
   FFI layer that AGENTS §3 allows only when no safe alternative exists. Kept as the
   fallback of decision D1.
3. **FFmpeg** (`ffmpeg-next`/`ffmpeg-sys-next`): a very large native dependency (LGPL or
   GPL builds) for two codecs; same packaging costs, worse. Rejected.
4. **GStreamer or system codec libraries**: runtime system dependencies the AppImage
   cannot rely on; differ per distribution and on Windows. Rejected.
5. **Loading the install's `webm_mem_playback_x64` library at runtime** (in the style of
   ADR 0019): needs `unsafe` FFI with C callbacks into our code, an architecture/OS match
   (the user's install is a Windows build on Linux, so it would not even load), and a new
   user decision under AGENTS §2.1. Rejected.
6. **Hardware decoding** (Vulkan Video VP9, NVDEC, VA-API, D3D11): not exposed by wgpu;
   would need `wgpu-hal`/raw Vulkan `unsafe`, and support differs per GPU and driver.
   Rejected; not needed for five short videos.

## Decision

### Crates

| Role | Crate | Licence | Safety | Notes |
|---|---|---|---|---|
| WebM/Matroska demuxing | `matroska-demuxer` 0.8.3 | MIT OR Apache-2.0 OR Zlib | `#![forbid(unsafe_code)]`, no dependencies | Since 2021, 13 releases, last 2026-12-20. Reads `SimpleBlock` and `BlockGroup`, laced blocks, `CodecPrivate`, `CodecDelay`; skips `BlockAdditions` (the DLC video's alpha stream is ignored, as in the original). Needs `Read + Seek`. |
| VP9 decoding (A) | `rusty_vp9` 0.4.0 | Apache-2.0 | safe API; `unsafe` only in its runtime-selected AVX2/NEON kernels; no build script, no dependencies | First release 2026-07, 8 releases. Claims bit-exactness on all 314 libvpx test vectors and fuzzing of malformed streams. Single-threaded decoder; published speed 18.0 ms per 1080p frame (6.5 ms at low bit rate) on one i7-14650HX core, 0.84× FFmpeg's native decoder. |
| VP9 decoding (B) | `vp9-mt` 0.1.1 | Apache-2.0 (with `NOTICE`) | no `unsafe` in its threading code, Miri-checked; no build script, no dependencies | Fork of `rusty_vp9` 0.1.1 with tile-column and per-plane loop-filter worker threads, output bit-identical at every thread count. Older engine than (A); 2 releases. Planes come out as `u16` samples. |
| VP8 decoding | `vp8-decoder` 0.1.3 | (MIT OR Apache-2.0) AND BSD-3-Clause | `deny(unsafe_code)` except its SSE2/NEON loop-filter kernels | Bit-exact on the WebM project's 59 VP8 vectors; 270 fps at 720p on one Xeon E-2288G core. Input is one raw frame, which is what a WebM block holds. |
| Opus decoding | `opus-pure` 0.2.6 | BSD-3-Clause | pure Rust, no `build.rs`, no dependencies | Decodes raw packets (`OpusDecoder`), 8–48 kHz, mono/stereo; claims byte-exactness with libopus 1.6.1 where the format allows and 0.84–1.02× libopus decode speed. |

Rejected alternatives: `symphonia-format-mkv` (MPL-2.0, part of an audio library), `webm`
and `webm-sys` (libwebm FFI), `webm-iterable` (EBML tag level only); `oxideav-vp8`/`-vp9`
(self-described scaffolds), `fabric_vp9`, `filmcraft-vp9`, `vp9dec`, `zvidlib-vp9-decoder`
(newer still, little use); `opus-decoder` (`forbid(unsafe_code)` but two releases, none
since 2026-03, no SIMD), `rusty-opus` (its published README carries advertising: a
supply-chain hygiene concern), `opus`/`audiopus` (libopus FFI; `audiopus` unmaintained
since 2021).

**Honest risk**: every pure-Rust codec crate above is young (first releases in 2026) and
maintained by small teams; conformance and speed figures are their own claims. Mitigations,
all mandatory:

- exact version pins (`=x.y.z`) and a reviewed diff on every update;
- the install parity test of §Testing (every decoded frame of every vanilla video compared
  with `ffmpeg -f framemd5`; FFmpeg's VP8/VP9 decoders are bit-exact with libvpx, which is
  what the original uses);
- robustness tests with truncated and bit-flipped copies of our own fixtures: no panic, no
  hang;
- every decoder runs inside `std::panic::catch_unwind` on its own thread; a panic in a codec
  crate ends that video as a decode error (spec §11) and never reaches the game;
- `cargo deny check licenses` (once set up) must list the licences above.

### Benchmark gate (first implementation step)

Decode-only benchmark, `#[ignore]`, reading `ABYSSAL_GAME_DIR`, release build, on the user's
machine: every vanilla video decoded start to end, mean and 99th-percentile milliseconds per
frame, for (A) and for (B) with 1, 2 and 4 threads. Requirement per file: **mean ≤ 0.6 × the
frame interval and p99 ≤ 1.5 × the frame interval** (the 4-frame queue absorbs single slow
frames; keyframes are up to 470 KB in `Ending.webm`). Choice:

- (A) if it meets the requirement for every vanilla file;
- else (B) with `threads = min(tile columns, 4)`, if it meets it;
- else decision D1.

The measured numbers go into this ADR (Consequences) and the commit message (AGENTS §4).

Estimate (not a measurement): scaling the published single-core numbers to a Zen 2 laptop
core (≈1.6–1.8× slower) gives about 20–30 ms per frame for the 1080p30 splashes (budget 33 ms)
and 11–15 ms for the 1080p60 DLC video (budget 16.7 ms): (A) is marginal; (B) has headroom
because every vanilla VP9 file has 4 tile columns. VP8 720p60 and Opus are far below budget.
Even below the gate playback stays correct: late frames are dropped against the clock, as
the original itself drops frames when it falls behind (spec §4.3); audio never waits.

### Where the code lives

- New crate **`abyssal-video`** (client only): file access through the `abyssal-platform`
  resolver, demuxing, decoder threads, the playback clock, frame recycling. Depends on
  `abyssal-core`, `abyssal-platform`, `crossbeam-channel`, `thiserror`, `tracing` and the
  codec crates. It does **not** depend on `abyssal-audio`: decoded audio leaves as a
  `crossbeam` receiver of interleaved `f32` blocks that the binary wraps into
  `abyssal_audio::StreamSource` (its fields are public).
- **`abyssal-render`** depends on `abyssal-video` for the frame type only; it owns the
  Y/U/V and RGBA textures and the conversion pass.
- **`abyssal-ui`** names a video in its draw list by id (`TextureKey::Video(u64)`) and owns
  the screen logic (intro sequence, skip rules, DLC ending screen, tutorial panel), using
  `abyssal-video`'s `VideoHandle` for state and size.
- **`abyssal`** (binary) wires the handle to the audio engine and to the render thread.
- `abyssal-sim`, `abyssal-ai`, `abyssal-world` and the dedicated server never see it.

Dependency direction (ARCHITECTURE §4): `abyssal-ui → abyssal-render → abyssal-video →
abyssal-platform → abyssal-core`; `abyssal → abyssal-audio`, `abyssal-video`.

### Threads and data flow

```
 worker (rayon)          video-decode thread            render thread
 open + demux  ──────►   VP8/VP9 decode → YuvFrame ──►  pick due frame, upload Y/U/V,
 (packets in RAM)        (bounded queue, 4 frames)       "video-yuv" pass → RGBA texture,
       │                 ◄── recycled frame buffers ──   UI quad samples it
       │
       └────────────►    video-audio thread  ──────────► mixer (audio thread): Source::Stream,
                         Opus → f32 blocks (4 queued)     counts played frames → clock
 client thread: VideoHandle (state, size), skip/close, emits DrawCmd with TextureKey::Video
```

- **Open** runs on a worker (never on the main, client or render thread): the file is read
  through the resolver, the header and tracks are checked (spec §3), and all packets are
  demuxed into memory (compressed; vanilla ≤ 11 MB). Files over **256 MiB** are refused
  (Abyssal limit, spec §11) so a broken or hostile mod cannot exhaust memory. Pictures
  larger than 4096 × 4096 are refused for the same reason.
- **video-decode** (one named thread per playing video): decodes video packets in order and
  sends `YuvFrame { index, show_time, size, y, u, v }` (8-bit planes, tight strides; (B)'s
  `u16` samples are narrowed here) through a bounded channel of **4** frames; frame buffers
  come back through a return channel, so steady state allocates nothing. When the playback
  clock is more than one frame ahead it decodes without copying planes out (the reference
  frames still need decoding).
- **video-audio** (only when there is a usable audio track): decodes Opus packets into
  ~100 ms interleaved `f32` blocks, sent through a bounded channel of 4 blocks that is the
  mixer's `Source::Stream`, category `Video`, with the caller's gain.
- **render thread**: receives `RenderMsg::VideoStarted { id, frames, clock }` and
  `VideoStopped { id }`. Each frame it takes every queued frame whose show time ≤ clock,
  keeps the newest, returns the others unuploaded, writes the kept planes into three
  `R8Unorm` textures (`queue.write_texture`) and runs the **video-yuv** pass (declared in the
  render pass order before the UI pass, run only when a new picture arrived): a
  full-screen-triangle draw into an `Rgba8Unorm` texture of the picture size that applies
  the original's integer BT.601 studio-range formula with nearest chroma (spec §5) using
  `textureLoad` and integer maths in WGSL, so the result is bit-exact with the original's
  CPU conversion. The UI quad then samples that texture like any other UI texture (linear
  filtering, as the original). Until the first picture the texture is opaque black.
- **client thread**: owns the `VideoHandle`s (state `Opening | Playing | Finished | Failed`,
  display size), applies the screen rules of the spec, and drops a handle to stop: the
  channels disconnect, both threads end, the audio voice is stopped. The main thread is not
  involved.
- Dedicated threads, not rayon, because both loops block on channels for the whole video
  (same pattern as the music stream threads of ADR 0009). (B), if chosen, adds at most 4
  tile workers of its own. Only one video plays at a time in every vanilla flow.
- No `Mutex` anywhere on these paths: channels and atomics only.

### Clock and A/V sync

- The mixer gets an optional played-frames counter per stream voice
  (`StreamSource::played: Option<Arc<AtomicU64>>`, incremented by the source frames it
  consumes). With audio, **video time = played frames ÷ the track's sample rate** (the audio
  is the master clock).
- Without an audio track, or while the audio voice is refused (voice pool full), not yet
  started, or finished, the clock is a monotonic wall clock that continues from the last
  audio time; the clock never goes backwards.
- Frames are shown by the spec's schedule (§4.2) against this clock; late frames are
  dropped; the decoder never blocks audio and audio never waits for video. A video is
  finished when the clock passes its end time (spec §4.2) and the decoder has delivered its
  last frame, or when decoding stops with an error.
- This is tighter than the original (no sync at all: the video thread sleeps on wall time
  and the audio is decoded ahead and played by OpenAL; spec §6.3). The visible result is the
  same; the difference is recorded in the spec.

### Memory budget (1080p, one video)

| Item | Size |
|---|---|
| Compressed packets | file size (vanilla ≤ 11 MB; hard limit 256 MiB) |
| Decoder reference frames (VP9: 8 slots + current) | ≈ 30 MB |
| Decoded queue (4) + 2 recycled buffers, 3.1 MB each | ≈ 19 MB |
| GPU: Y/U/V textures + RGBA texture | 3.1 MB + 8.3 MB |
| Audio: 4 blocks of 100 ms, 48 kHz stereo `f32` | ≈ 154 KB |
| **Total** | **≈ 60–70 MB**, freed when the video is dropped |

### Errors

Missing file, unreadable container, no video track, unsupported video codec, oversize: the
open fails and the caller applies the spec's per-flow rule (§11: intros are switched off for
the session, the DLC ending goes straight to its slideshow, the tutorial panel stays empty).
An unsupported or broken audio track plays the video silently. A corrupt video frame is
skipped and decoding waits for the next keyframe; a panic in a codec crate ends the video.
Every error is reported once to the log and the debug console with our own Fluent message
(spec §11.2).

### Packaging

- All chosen crates are pure Rust with no build scripts and no native libraries (to be
  confirmed for `vp8-decoder` when it is added): nothing is bundled in the AppImage or the
  Windows zip, no C toolchain, NASM or MSYS2 is needed, and CI only compiles more Rust.
- `THIRD_PARTY_NOTICES.md` gets entries for the BSD-3-Clause parts (`vp8-decoder`'s
  libvpx-derived code, `opus-pure`) with their copyright lines and licence text, and, if (B)
  is chosen, `vp9-mt`'s Apache-2.0 `NOTICE`.
- Native licences for the record (relevant only under D1): libvpx BSD-3-Clause plus Google's
  additional patent grant (`PATENTS`); libopus BSD-3-Clause; libwebm BSD-3-Clause;
  `webm_mem_playback` BSD-3-Clause. All are GPL-3.0-or-later compatible; D1 would link
  libvpx statically (built from source on the AppImage's old-glibc base image, MSVC or MinGW
  build on Windows).

### Testing

- Unit tests (`abyssal-video`): fixtures are our own tiny WebM files (64 × 36, a few frames
  of a synthetic pattern and a sine tone, VP8+Opus, VP9+Opus, VP9 without audio, VP9 with a
  BlockAdditional stream) generated once by a documented `ffmpeg` command line from its
  `testsrc2`/`sine` generators and committed under `crates/abyssal-video/tests/fixtures/`;
  plus hand-built broken copies (truncated, bad EBML, unknown codec id, Opus with 6
  channels). Schedule maths (spec §4.2), clock switching, frame dropping and recycling are
  tested without decoding.
- GPU: the WGSL conversion against a CPU reference of spec §5 on all 256 × 256 × 256 inputs
  of a test pattern (readback, exact bytes).
- Install (`#[ignore]`, `ABYSSAL_GAME_DIR`): every vanilla video decodes start to end; frame
  count and per-frame MD5 of the I420 output equal `ffmpeg -i <file> -f framemd5` output when
  `ffmpeg` is on `PATH` (skipped otherwise; nothing derived from the install is committed);
  the benchmark above.

## Consequences

- Video playback adds no native dependency and no `unsafe` to Abyssal's own code.
- `ARCHITECTURE.md` §4 gains `abyssal-video`; §5's video row points here.
- `abyssal-audio`'s `StreamSource` gains the optional played-frames counter (also useful
  for music positions later).
- `opus-pure` makes `audiopus` (ARCHITECTURE §5, planned for voice chat) unnecessary for
  decoding; the voice-chat ADR should consider it for encoding too and drop the libopus plan
  if it holds up.
- Benchmark results (2026-12-21, release build, Ryzen 5 5500U, one decode thread, another
  agent's two-job build running at the same time; decode plus plane copy, ms per frame,
  mean / p99 / max against the budget):

  | File | Interval | (A) `rusty_vp9` / `vp8-decoder` | (B) `vp9-mt` ×1 | ×2 | ×4 |
  |---|---|---|---|---|---|
  | `Splash_UTG` (VP8 720p60) | 16.67 | 2.7 / 5.7 / 7.3 | – | – | – |
  | `Splash_FF` | 33.37 | 8.3 / 12.7 / 12.7 | 13.1 / 20.5 | 11.1 / 16.6 | 9.8 / 20.8 |
  | `Splash_Daedalic` | 33.33 | 10.8 / 25.4 / 37.1 | 17.8 / 38.1 | 14.0 / 26.2 | 10.7 / 18.2 |
  | `Ending` (unused) | 33.33 | 12.3 / 44.7 / 69.6 | 18.6 / 67.6 | 14.8 / 44.8 | 12.1 / 34.4 |
  | `DLC_end_video` (1080p60) | 16.67 | 7.5 / 12.4 / 16.5 | 12.4 / 20.8 | 10.7 / 15.5 | 9.5 / 12.9 |

  (A) meets the gate for every file (mean ≤ 0.6 ×, p99 ≤ 1.5 × the interval), so **(A)
  `rusty_vp9` 0.4.0** is used and `vp9-mt` is not a dependency. Its 0.4 engine is faster
  than `vp9-mt`'s single-threaded 0.1 base, which needs 4 threads to match it. Opus decodes
  at about 450–530 × real time. Every decoded frame of all five files is bit-exact with
  FFmpeg's I420 output (`tests/install.rs`), and the GPU conversion equals the CPU
  reference on all 2²⁴ inputs (`abyssal-render/tests/video_gpu.rs`). D1 is not needed.
- Implementation differences from the plan above: `abyssal-render` and `abyssal-ui` do not
  depend on `abyssal-video` (the pass takes plane slices; the screens use a `ScreenVideo`
  trait the binary implements); pictures reach the render thread as `Arc<VideoSource>`s in
  the frame's `videos` list instead of `VideoStarted`/`VideoStopped` messages (a video
  missing from the list is released, its GUI sprite slot reused); VP9 frames move the
  decoder's own plane buffers when they are tight (only VP8 copies into recycled buffers);
  the decode thread stops on the handle's stop flag (the render side may still hold the
  source for a frame). The clock interpolates between mixer updates with wall time and
  falls back to wall time when the mixer count stops, which also covers refused voices
  and a device without output. The test fixtures are generated by
  `crates/abyssal-video/tests/fixtures/generate.sh` (FFmpeg `testsrc2`/`sine`).

## Decisions for the user

- **D1** (only if the benchmark gate fails for some vanilla file with both (A) and (B)):
  (a) switch VP9 decoding to libvpx through an FFI crate (native build, NASM, a wrapper over
  `unsafe` bindings, static linking in both packages), or (b) keep pure Rust and accept
  dropped frames on slower machines (the original also drops frames when late).


**Decided 2026-12-21 (coordinator, design questions delegated by the user).** D2: intros on by
default, as in the original. D3: yes, the launcher gets a "play intro videos" switch bound to
`enablesplashscreen` (an Abyssal convenience; the original has no menu control). D1 only if the
benchmark gate fails; then it goes back to the user.
# ADR 0023: Texture pipeline — lazy loading, streamed uploads, BC7 cache

Status: accepted (2026-12-21). Abyssal's own engineering (performance pass,
user decisions 2026-12-20 and 2026-12-21); no original behaviour changes except
the compression format of the `compresstextures` setting (§4).

## Context

Before this change the world renderer decoded every texture the scene
registers (static sprites, lights, but also every particle, decal, turret and
backdrop sheet) in parallel, kept all decoded images in memory, then uploaded
them as RGBA8 in one go. For Humpback (`play --sub Humpback --reactor-on`,
1600×900, RTX 3050 Laptop 4 GB) that is 81 files, 605 MiB of RGBA8; the peak
resident memory was ~1.9–2.0 GiB, the process used ~1055 MiB of GPU memory and
the scene upload took 357–719 ms.

The original has a `compresstextures` setting (default on, `settings.md` §3):
textures whose sides are multiples of 4 are DXT5-compressed in memory. Abyssal
read and wrote the setting but ignored it.

## Decision

### 1. Streamed uploads, no CPU copies after upload

- Texture files are decoded on the worker pool **a chunk at a time** (chunk =
  worker threads), uploaded on the render thread in index order, the decoded
  texels dropped, and the queue submitted and polled so wgpu frees the staging
  memory before the next chunk. Nothing keeps texels after the upload.
- The GUI renderer keys run-time images by id only, so its texture map keeps
  no copy of their pixels. Nothing in Abyssal reads texels of uploaded
  textures (picking and the status-monitor blueprints decode their own files on
  the client side), so no CPU copy is needed.

### 2. Lazy loading with background prefetch (`world/texture_slots.rs`)

- When a scene arrives, only the textures its **static parts** draw are loaded:
  the five sprite lists, the lights, the wall damage stencil, the water bump
  map and the LOS penumbra (43 of 81 for Humpback).
- Every frame, the textures its per-frame parts draw (particle lists, decals,
  backdrop, glows, discharge arcs, per-frame lights) that are not loaded yet are
  loaded **before the frame is recorded**, ascending by scene index. So which
  textures are loaded never depends on timing in a way that shows: a drawn
  texture is always there, and the image is identical to loading everything
  up front (§6).
- After the first frame, a background thread (`texture prefetch`) reads the
  scene's remaining textures in index order and hands them over through a
  queue of 2; the render thread uploads at most 2 per frame. Later first uses
  then normally find the texture loaded (no hitch). A dedicated thread is used
  rather than the worker pool because its bounded queue blocks it, and a
  blocked pool thread would stall per-frame pool work.
- Character textures and screen overlays were already loaded on first use;
  they now go through the same loader (BC7, §3).

- **Between rounds** (added 2026-12-23): the textures drawn per frame (characters, items, labels) are kept by path, so
  a new round finds those it shares with the last one. 1200 frames after a new scene arrived, those the new round has not
  asked for are let go (`CharacterPass::new_round`); the level renderer drops the last level's textures as soon as another
  level is uploaded.

- **One copy on the card** (added 2026-12-23, `shared.rs`): the scene, the characters and the interface each keep their
  own list of textures, and an item's sheet is often in all three. `GpuContext::textures` knows who holds which file (it
  holds none itself), and whoever needs it next takes that texture instead of loading the file again: at an outpost with
  RGBA8 textures 222 MiB less. The world shares only exactly the same kind (format, mipmaps), so the picture never depends
  on who came first. The interface, which draws the pixels of the file, also takes an RGBA8 texture with mipmaps and
  looks at its largest level only (a view of one level), also when the world loads it later (looked up every 120 frames
  after something new was shared); with compression on, a compressed one too (§4).
- **Memory blocks of 32 MiB** (added 2026-12-23, `gpu.rs`): the allocator's default takes 128 to 256 MiB at once. At an
  outpost 697 MiB were used and 1088 reserved. Measured on the card: default 1061 MiB, 64-128 805, 32 789, 16 808, 8-64
  829; frames the same. `RUST_LOG=abyssal::gpu_memory=debug` with `--screenshot` lists what is in it.

### 3. BC7 through Abyssal's cache (`texture_load.rs`)

- Encoder: the `texture-compressor` crate (MIT OR Apache-2.0, pure Rust,
  deterministic; pinned `=0.2.4`), BC7, `Effort::Balanced`, straight alpha
  (colour error counted on every texel, including transparent ones, because
  linear filtering of straight-alpha textures shows them).
- Cache folder: `<user cache>/abyssal/textures/` (Linux `~/.cache/abyssal/textures`),
  never the install. Entry name: MD5 of the encoder text (`BC7_ENCODER`: crate,
  version, format, effort, alpha rule, file version) followed by the file's
  bytes, so a changed file or a changed encoder misses. Entry: magic, width,
  height, blocks; written to a temporary file and renamed. Anything unreadable
  (truncated, wrong magic, sizes not in whole blocks) is a miss and gets
  rewritten.
- A miss uploads the file's RGBA8 this time and queues it for the **encoder
  thread** (`texture encoder`, its own 2-thread pool, one file at a time in
  request order, deduplicated). Encoding never delays loading or a frame; the
  next load finds the entry. Measured: the 95 Humpback textures (incl.
  characters) took 24.6 s of encoder time once.
- Hits refresh the entry's modification time. A sweep at start-up (background
  thread) removes temporary files older than an hour and, past
  `CACHE_CAP_BYTES` (1 GiB), deletes the least recently used entries down to
  90 %. Humpback's entries take 155 MiB.
- No mip levels: the renderer samples level 0 only (the original also drops
  mipmaps of compressed textures).
- **Clearing:** delete the folder; it is rebuilt as textures are used.

### 4. The setting

- The original's `compresstextures` (`EnableTextureCompression` in the
  settings menu and the launcher's Graphics tab, the original's own texts)
  switches BC7 on and off; default on. Abyssal deviation: BC7 instead of DXT5
  (visually lossless instead of visibly lossy; user decision 2026-12-20). As in
  the original, only sides that are multiples of 4 are compressed, and a
  change applies to textures loaded afterwards (`RenderMsg::TextureCompression`).
- Without `TEXTURE_COMPRESSION_BC` on the adapter (requested at device creation
  when present) everything stays RGBA8.
- GUI textures follow the setting too (changed 2026-12-23, user: only if the difference does not catch the eye). They were
  exact before, as the style sheets carry `compress="false"` on 28 sprites; that is made for DXT. Measured on the 93
  pictures of a round (236 MiB as RGBA8): on average 1.7 % of the visible pixels are off by more than 12 of 255; the worst
  places, side by side four times enlarged, look the same. GUI parity tests load without compression.
- Alpha and premultiplication are unchanged: BC7 holds straight alpha like the
  RGBA8 path; the shaders premultiply after sampling.

### 5. Not done, with the measurements that decided it

- **Atlases / one vertex buffer for sprite batches.** Particles already share
  one buffer; the static lists are 1359 sprites in 185 texture runs, and the
  whole world frame records in 0.21–0.38 ms of CPU (mean). Atlases cannot
  guarantee an identical image (normalised coordinates change, so bilinear
  sample positions can round differently, and atlas borders replace clamping),
  and the gain is a fraction of 0.2 ms. Merging runs without changing sampling
  would need bindless texture arrays (ARCHITECTURE §9.3); revisit when draw
  counts grow (levels).
- **A stat-based index** (path + size + mtime → cache entry) to skip reading
  and hashing the PNG on a hit: reading and hashing all 85 files takes 31 ms in
  parallel (105 ms on one thread), the start set about half. Not worth a key
  that can go stale.
- **An RGBA8 cache when BC7 is off:** decoding the 85 files takes 173 ms in
  parallel; reading the same data raw (569 MB instead of 57 MB) 96 ms from the
  page cache, and more from disk. Dropped.
- **wgpu `PipelineCache`:** world renderer pipelines take 247–320 ms with the
  driver's shader cache cold (`__GL_SHADER_DISK_CACHE=0`, or a new binary) and
  16 ms warm, GUI pipelines 21–31 ms vs 8 ms: the NVIDIA driver (and Mesa) keep
  their own on-disk pipeline cache, so a wgpu cache would save at most the
  first run after a driver or shader change. `Device::create_pipeline_cache` is
  an `unsafe fn`; not added (decision for the user if wanted on drivers without
  a cache).

### 6. Checks

- `cargo test -p abyssal-render --test texture_pipeline_gpu -- --ignored`
  (needs a Vulkan GPU): a hand-made scene drawn offscreen by the reference
  pipeline and by lazy/streamed variants must be identical; BC7 ≥ 38 dB.
- `ABYSSAL_RENDER_CHECK=1 abyssal play … --screenshot F`: the screenshot's world
  frame is drawn offscreen by fresh renderers (reference, current without
  compression, current) and the differences are logged; also the GUI draw
  commands of the frame before the screenshot against the screenshot's.
  Humpback: current without compression vs reference **identical** (1 440 000
  pixels); with BC7 116 323 pixels differ, max 22, **PSNR 61.2 dB**.
- `ABYSSAL_TEXTURES=reference` runs the old pipeline (for measurements).
- Unit tests: cache hit/miss/invalidation/corruption, sweep, background encode,
  fallback without BC support, setting or whole blocks, load order; ignored
  install test: BC7 PSNR on install textures (≥ 35 dB each, measured 41.9 dB
  worst, mean ≥ 45 dB).

## Measurements (Humpback, 1600×900, vsync off, 3000 frames, warm OS file cache)

| | before (reference) | lazy + streamed, BC7 off | BC7 on, cold cache | BC7 on, warm cache |
|---|---|---|---|---|
| scene textures at start | 81, 605 MiB, 357–719 ms | 43, 310 MiB, 182 ms | 43, 310 MiB, 187 ms | 43, 77.5 MiB, 53–95 ms |
| first world frame after process start | 2.93–3.69 s (old binary 4.4 s) | 1.95 s | 2.07 s | 1.82–2.13 s |
| world textures resident at the screenshot | 674 MiB | 674 MiB (prefetched) | 674 MiB | 171.5 MiB |
| process GPU memory (nvidia-smi max) | 1055–1311 MiB | 1055 MiB | 1055 MiB | 543 MiB |
| peak resident memory (sampled) | 1.94–2.0 GiB | 1.47–1.52 GiB | 1.50 GiB | 1.38–1.44 GiB |
| world frame time mean / p95 | 1.61–1.64 / 2.62–2.65 ms | 1.62–1.73 / 2.74–2.88 ms | 2.08 / 4.35 ms (encoder busy) | 1.06–1.10 / 1.82–1.97 ms |

Start-up breakdown (warm): GPU opened 0.4–0.7 s (render thread, in parallel with
content), content loaded at ~0.75–0.98 s, Humpback built at ~1.2 s, client view
setup ~0.5 s, world pipelines 16 ms, start textures 53 ms. Main menu: first frame
1.13–1.22 s (cold driver cache 1.22 s, warm 1.13–1.19 s), 223 MiB GPU.

## Consequences

- A second launch with compression on uploads a quarter of the bytes and uses
  about half the GPU memory; frames are faster (less texture bandwidth).
- The first session with a new install or mod set spends about half a minute of
  two background threads encoding (frame time rises while it runs).
- The image changes only through BC7 (switchable); with it off, the pipeline
  draws exactly what it drew before.

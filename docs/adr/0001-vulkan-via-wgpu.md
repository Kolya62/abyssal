# ADR 0001: Vulkan through wgpu (Vulkan backend only)

Status: accepted (2026-12-20). Replaces the first draft that chose `vulkano`.

## Context

The renderer must use Vulkan (`docs/ARCHITECTURE.md` §9), and the project
avoids `unsafe` wherever a safe alternative exists (`AGENTS.md` §3).

- `ash`: every Vulkan call is `unsafe`.
- `vulkano` 0.35: resource management is safe, but **draw and dispatch calls
  are `unsafe`** (vulkano cannot prove shaders stay in bounds), so every
  renderer would need `unsafe` blocks.
- `wgpu` 30: a fully safe API with its own validation; on Linux and Windows it
  runs on Vulkan. Restricting it to `Backends::VULKAN` means the game renders
  only through Vulkan (no OpenGL/DX12 fallback). Device and queue are
  `Send + Sync`; command encoders and render bundles can be recorded on many
  threads and submitted together; compute shaders, storage buffers, texture
  arrays and push constants are available.

The developer machine is a hybrid laptop (NVIDIA RTX 3050 + AMD RADV), so GPU
selection matters.

## Decision

- Use `wgpu` 30 with `Backends::VULKAN` only. (30, not 31, because
  `egui-wgpu` 0.38 uses 30; we keep one wgpu in the build.)
- Device choice: the user's choice (by adapter name) from the launcher;
  otherwise the first discrete GPU, then integrated, then any.
- Validation: wgpu's own validation is always on; Vulkan validation layers are
  added when the launcher's "Vulkan validation" setting is on (missing layers
  are a warning).
- If a Vulkan feature is ever needed that wgpu does not expose, it goes
  through `wgpu-hal` in an isolated module with `#[allow(unsafe_code)]` and
  `// SAFETY:` comments, after an ADR.

## Consequences

- No `unsafe` in renderer code.
- Some abstraction cost versus raw Vulkan; fine for a 2D game, and recording
  stays parallel.
- Vulkan is required at runtime; machines without Vulkan get a clear error in
  the launcher.

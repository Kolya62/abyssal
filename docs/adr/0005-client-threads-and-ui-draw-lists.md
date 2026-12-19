# ADR 0005: Client threads and UI draw lists

Status: accepted (2026-12-20)

## Context

`docs/ARCHITECTURE.md` §3 puts the game on three client threads: the main
thread only pumps window events, the simulation thread owns game state, and the
render thread talks to Vulkan. The phase 1 game window did everything on the
main thread. Phase 2 adds the original's GUI (`abyssal-ui`), which needs input,
layout, text measuring and drawing every frame.

The original updates its GUI from its fixed-step update loop (60 Hz) and draws
it in the draw call. Layout needs text metrics (wrapping, auto-scaling), so the
thread that lays out text must be able to measure it.

## Decision

- **Main thread**: winit event loop. It creates the window, forwards input
  events to the client thread and size changes to the render thread over
  `crossbeam-channel`, and handles window commands sent back through the event
  loop proxy (exit, fullscreen changes).
- **Client thread**: owns the GUI tree and updates it at the **display's
  refresh rate** (e.g. 144 Hz; with vsync off, the frame limit), so menus and
  fades are as smooth as the monitor allows. GUI timing only affects visuals
  (fades use the elapsed time), so this does not change behaviour. The
  **simulation keeps the original's fixed 60 Hz step** (physics, networking and
  saves depend on it): it runs inside this loop with a time accumulator, and the
  renderer interpolates between the last two simulation states. After each
  update the client thread builds a `UiDrawList` — plain data: textured quads with texture *paths*,
  text runs with a resolved font, clip changes — and publishes it through a
  triple buffer (`triple_buffer` crate), so neither side waits.
- **Render thread**: owns the GPU context, surface, textures and glyph atlases.
  It draws the newest draw list each frame (vsync or frame limiter paces it),
  loads textures on first use and rasterises glyphs.
- Text is measured on the client thread with its own FreeType instance and the
  same rasteriser code, so metrics are identical on both threads. Glyph bitmaps
  are produced twice; this costs memory, not frame time, and avoids sharing
  FreeType handles (not thread-safe) across threads.

## Consequences

- No `Mutex` on the frame path: input and resize messages go through channels,
  frames through the triple buffer.
- The GUI reaches the GPU only through `UiDrawList`, so it can be tested
  without a GPU (layout and draw-list tests).
- Input latency is at most one GUI update plus one frame; on a high refresh
  rate monitor that is lower than the original's fixed 60 Hz loop.
- The original updates its GUI from the 60 Hz loop. Anything in the GUI that
  counts ticks instead of time would run faster here; such cases must be
  converted to time when they are ported (note it in the spec).
- New dependencies: `crossbeam-channel` (MIT/Apache-2.0) and `triple_buffer`
  (MPL-2.0), both already named in `docs/ARCHITECTURE.md` §3.

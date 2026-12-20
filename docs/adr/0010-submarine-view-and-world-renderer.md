# ADR 0010: Submarine view and world renderer

Status: accepted (2026-12-20)

## Context

Phase 3 draws a loaded submarine with lighting, line of sight and water
(`docs/specs/submarine-format.md`, `map-entity-prefabs.md`,
`world-rendering.md`). The original builds light volumes and LOS shadows on the
CPU every frame or on a background thread; `ARCHITECTURE.md` §9 moves heavy
visual work to the GPU. The specs left decisions to us (world-rendering §14,
prefabs §9 item 7); the user delegated them for this phase.

## Decision

### Data flow

- `abyssal-sim` loads submarines into plain entity records with the original's
  ids (`EntityIds`, `IdRemap`). The ECS world of phase 4 is filled from these
  records; the id logic does not depend on the ECS.
- `abyssal-content` holds the structure and item prefab registries (the parts
  needed for drawing first).
- The client builds a **static scene** once per load: every sprite quad of every
  entity (world space, depth key, texture, colour, flips, rotation) and the
  shadow casters. The render thread uploads it into GPU buffers once. Per frame
  only the camera, light parameters and water levels change, so a resting
  submarine costs almost no CPU per frame.
- The frame sent to the render thread carries an `Arc` of the scene (re-uploaded
  only when its generation changes), the camera, lights, hull water and the GUI
  draw list.

### Draw order

- Sprites are sorted once on the CPU, back to front by depth key, with a
  **stable** sort and a deterministic tie-break: the original's tie-break uses a
  global texture creation counter and an unstable sort that we cannot
  reproduce. Ours: depth + (texture index mod 100) × 1e-6 + (entity id mod 100)
  × 1e-7, where the texture index is the order in which textures are first
  referenced while the scene is built in entity order.

### Lighting (world-rendering §4)

- Light map at `lightmapscale`, RGBA8 (8-bit saturation as in the original),
  cleared to ambient; hulls filled with their ambient (black by default); walls
  blacked out; light sprites, then lights added; multiplied over the scene as
  `2 × light × scene`.
- **Shadows on the GPU, cached like the original** (superseded by ADR 0016:
  CPU light volumes drawn at light-map resolution): each shadow-casting light
  owns a tile in a shadow-mask atlas, in light-local world space (tile size
  min(2 × range × zoom, 512) pixels, smaller when many lights). A pass renders
  every light-facing occluder edge extruded away from the light into its tile
  with max blending; the fragment shader writes the light's darkness with a
  25-unit soft rim behind the edge (the original's mesh leaks light 25 units into
  walls, fading quadratically). Masks are redrawn only when a light or an
  occluder changes, the same triggers as the original's recalculation (§10).
  Then one instanced pass draws all lights, each multiplying its texture by
  (1 − mask). The original's five-per-frame budget and one-frame delay are not
  reproduced (world-rendering Q2): masks are always current.
- Lights without shadows are plain additive sprites, as in the original.

### Water, LOS, post-processing

- Water: the full-view water quad, indoor water columns and hull air regions
  are built on the GPU from per-hull surface heights. Without a level the wave
  offset is static (world-rendering §6.5).
- LOS needs a view target. The submarine view has none, like the original's
  free camera; a debug eye (placed with a key) draws the LOS shadows
  extruded in a vertex shader.
- Post-processing: chromatic aberration (on by default); blur and distortion
  come with characters.

### Level-less background (world-rendering Q1, Q3, Q4)

- No random biome: the view uses the default biome colours (ambient
  `27,30,36`, clear `20,40,50`) until levels exist; then a fixed, selectable
  biome. *Superseded by ADR 0017 (random vanilla biome with a `--biome`
  override).*
- Where the Windows and Linux builds of the original differ (half-pixel offset,
  water UV phase), match the Windows build.
- The sub editor (phase 8) starts with lighting off, like the original.

## Consequences

- A resting submarine is one static instanced draw plus the light passes; the
  CPU work per frame does not grow with the entity count.
- Sprite order can differ from the original only where the original's own order
  is not deterministic (equal depths).
- Shadow masks have a resolution limit per light (512 pixels across the light's
  square); very large lights have softer shadow edges than the original.

# ADR 0016: Light volumes built on the CPU, drawn at light-map resolution

Status: accepted (2026-12-20). Supersedes the shadow part of ADR 0010
("Shadows on the GPU, cached like the original").

## Context

ADR 0010 drew each shadow-casting light's shadows into a tile of a shared
mask atlas, in light-local world space, and multiplied the light's texture by
the mask. Tile resolution is the atlas size divided by the number of tiles, so a
large lamp got several world units per mask texel: shadow edges showed stair
steps when zoomed in (8192² atlas as a stop-gap, still visible on long ranges).
The mask also gave a hard radial shadow boundary and put the 25-unit fade only
behind occluder edges, while the original fades along every boundary.

The original builds a visibility polygon per light on the CPU and draws it as a
mesh (fan plus a soft rim pushed 25 units outward, transparent on the outside)
straight into the light map (`world-rendering.md` §4.4). The mesh is rasterised
at light-map resolution, so edges are as sharp as the screen allows at any zoom,
and the rim makes every boundary a 25-unit gradient.

## Decision

- Reproduce the original's light volumes: `abyssal-render/src/world/light_volume.rs`
  computes the visibility polygon from the rules of §4.4 (square bounding edges,
  light-facing hull edges, splitting at crossings, ±6-unit ray pairs, merging
  within 6 units) and the fan + mitred rim mesh. The GPU draws the meshes
  additively into the light map (`light.wgsl` `vs_volume`/`fs_volume`): light
  texture around the light × vertex alpha × colour × brightness (corrected 2026-12-22:
  the first version squared the vertex value, which made every edge fade too fast).
- The shadow-mask atlas, the edge pass and the per-pixel wedge test are removed.
  Lights without shadows and background lights stay plain additive sprites.
- Caching (§10): static lights' polygons are built once when the scene is
  uploaded (in parallel with rayon, results in light order) and rebuilt only for
  the lights a moving door reaches (door moved more than 5 units or reached
  fully open/closed). Per-frame lights (fires) are rebuilt every frame, like the
  original's flashlights. The original's budget of five recalculations per frame
  and its one-frame delay are still not reproduced (ADR 0010, Q2): volumes are
  always current. Measured cost (Humpback, 14 shadowed lights, 71 hulls):
  0.4–0.6 ms for all static volumes, 0.2–0.5 ms per frame while doors move,
  53 µs per light single-threaded (0.43 ms for a 2048-range light).
- Heavy per-frame visual work stays on the GPU (ARCHITECTURE §9): only the
  polygon is CPU work, and it is cached; rasterisation, texturing and blending
  are GPU work. This is the original's own split and the only way to get its
  exact polygon (ray pairs, merging), which a pure GPU mask cannot reproduce.

## Consequences

- Shadow edges are smooth at every zoom and soft over 25 units, as in the
  original; light leaks up to 25 units into walls, as in the original.
- No fixed atlas memory (64 MiB at 8192²) and no per-light mask redraws.
- A visibility polygon is a straight-line approximation: shadow boundaries
  start beside occluder corners by the ray offset, as in the original: 6 units at the far
  end of the ray, less near the corner (corrected 2026-12-22).
- Moving hulls (other submarines, docking) will need the remaining §10 triggers
  when they exist; the code path (rebuild the affected lights) is the same.

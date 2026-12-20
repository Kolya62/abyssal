# ADR 0015: Character draw lists, frame textures and deformation on the GPU

Status: accepted (2026-12-20)

## Context

`docs/specs/character-rendering.md` describes how the original draws characters:
limb sprites placed from the (interpolated) limb bodies, depths from a per-character
layer, the threshold tint through a tint mask, deformable sprite meshes, the human head
and its attachments, the split between the shared back-to-front batch and a deferred
batch, and silhouettes in the light map. The world renderer (ADR 0010) draws a static
`WorldScene` uploaded once per content change plus small per-frame inputs. Characters
appear, move and disappear every frame, and their textures (`Human_male.png`,
`crawler.png`, …) are not known when the scene is built.

## Decision

- **Client builds, renderer draws.** `crates/abyssal/src/view/characters.rs` keeps the
  per-character visual state (layer and limb order fixed when the character is first
  seen, head choice, random colours, deformation instances, dead colour timers), updates
  it once per simulation tick and turns `SimSnapshot::characters` into a
  `WorldFrame::characters: CharacterFrame` each frame. The renderer never sees the
  simulation.
- **Frame textures.** A `CharacterFrame` names its texture files; texture ids at or
  above `FRAME_TEXTURE_BASE` index that list. The client keeps the list append-only for
  the session, so ids are stable. The renderer (`world/character_pass.rs`) caches
  decoded textures **by path**, across frames and scene uploads, and loads new paths the
  first frame they appear (decoded in parallel). The scene upload is untouched. Each
  frame texture gets a linear-clamp bind group (base texture) and a linear-wrap one
  (tint masks, `character-rendering.md` §5.4 sampling).
- **Interleaving with items.** The scene records the batch depth of every below-water
  sprite (`SceneLists::back_depths`). The scene pass draws the static list in ranges and
  inserts each run of character sprites where its depth falls (static sprites win
  ties), reproducing the shared back-to-front batch without sorting static sprites per
  frame. The deferred batch follows: its meshes first in call order, then its queued
  sprites (§3.1).
- **Deformation.** Grids (at most 15×15 points per limb) are computed on the CPU once
  per tick, as the original does; the vertex shader builds each mesh from the vertex
  index and interpolates the grid bilinearly from a storage buffer, so meshes need no
  vertex buffers.
- **Silhouettes** are the same draw lists with an override colour and a "solid" shading
  mode, drawn into the light map after the light sprites (§10.1), only at zoom > 0.5.
- **Random choices** (head preset, attachments, colours, random limb colours,
  deformation phases) use a Mersenne Twister seeded from the character id, standing in
  for the unsynced stream until character info exists; the draw order matches the
  spec.

## Consequences

- Characters cost one small instance buffer per frame plus one grid buffer; no scene
  re-upload when characters spawn.
- Frame textures stay loaded for the session (bounded by the species seen).
- Worn and held items will join the same lists (their textures as frame textures).
- The CPU builds the draw lists; per-frame work is proportional to visible limbs.

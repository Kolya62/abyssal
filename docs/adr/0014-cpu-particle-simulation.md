# ADR 0014: Particles are simulated on the CPU and drawn as instanced quads

Status: accepted (2026-12-20)

## Context

`docs/ARCHITECTURE.md` §9.3 plans particles as a GPU compute simulation with an
instanced draw, and `AGENTS.md` §4 puts heavy per-frame visual work on the GPU.
`docs/specs/particles.md` §11 leaves the choice open but requires §4–§8 to be
reproduced exactly, quirks included: a fixed pool whose limit, priority
replacement and swap removal decide *which* particles exist; a per-tick update at
tick step 6 whose removal skips the particle swapped into the freed slot; creation
culling against the camera; collision against hull rectangles and connected gap
lists in mixed coordinate frames; and callers (gap emission, `gap-particles.md`)
that read the live count for their density multiplier, keep the returned particle,
remove it at once when it got no hull and change its size. All random draws come
from one unsynced stream in a fixed order.

These rules are sequential and branchy, and their callers need the result of each
creation immediately. A compute pass would need a CPU mirror of the pool for the
callers anyway. The pool is small (`particlelimit` ≤ 1500 by default); one tick of
the update is a few microseconds of CPU work.

## Decision

- The particle pool, emitters, update and collision run on the **CPU**, on the client
  thread (`crates/abyssal/src/view/particles/`), once per simulation tick: the update
  before the simulation tick (step 6), gap emission after it from what each gap's run
  left (`abyssal_sim::sim::water::flow_view`, step 13).
- Each frame the client interpolates positions (§8.1), applies the draw filter of §8.4
  and hands the renderer eight instance lists (`WorldFrame::particles`), one per draw
  call; the renderer uploads them into one growable vertex buffer and draws them as
  instanced quads in the passes of `world-rendering.md` §3.2 and §4.5.
- The unsynced particle stream is a seeded `MtRandom` owned by the pool (any generator
  is allowed, `random.md` §8); tests seed it.
- Particles live outside the ECS world: they are client-only and never affect the
  simulation (`particles.md` §10), so the dedicated server never builds them.

## Consequences

- The GPU-compute plan of `ARCHITECTURE.md` §9.3 is replaced for particles by this ADR;
  only the drawing is GPU work. If profiling ever shows the update matters, the
  per-particle motion (§6.1–§6.9, independent per particle) can move to `rayon` or a
  compute pass, keeping pool, creation and removal on the CPU.
- Particle textures join `WorldScene::textures` when the scene is built.
- The interleaving of particle update, simulation tick and gap emission must be kept
  when the simulation moves to its own thread: gap emission then needs the per-tick
  flow view of every tick, not only the latest snapshot.

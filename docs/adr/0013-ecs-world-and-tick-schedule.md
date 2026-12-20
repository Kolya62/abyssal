# ADR 0013: ECS world and tick schedule

Status: accepted (2026-12-20)

## Context

Phase 3 loads submarines into plain records (`abyssal-sim` `World`, `MapEntity`) and
steps a `PhysicsScene` directly from the viewer. Phase 4 adds per-tick systems
(water, oxygen, power, items, characters) that must run in the original's order
(ADR 0011) and later be driven from the network and scripting stages.
`ARCHITECTURE.md` §8.1 names `bevy_ecs` as the ECS; `AGENTS.md` §4 says only the
simulation thread mutates the world and parallelism comes from the scheduler and
`rayon`.

## Decision

- `bevy_ecs` 0.20 (MIT OR Apache-2.0) in `abyssal-sim`, without default features
  (no reflection, no async executor, no extra thread pool).
- `abyssal_sim::sim::Simulation` owns a `bevy_ecs` `World` and one `Schedule`
  that runs with the **single-threaded executor**. The schedule is a chain of
  system sets (`TickSet`) in the order of ADR 0011. Systems inside a set are
  chained too, so the order is always explicit. Work that the spec shows to be
  independent (per hull, per power grid, physics islands) is parallelised inside a
  system with `rayon` and merged in list order; the scheduler never reorders game
  logic.
- The phase 3 records stay the loading format. `Simulation::new` turns them into
  ECS entities: each map entity gets a `bevy_ecs` entity with `GameId` (the
  original's 16-bit id), `SubIndex`, `LocalRect` and a kind component (`Hull`,
  `Gap`, `Structure`, `Item`, …). Records are not kept in sync afterwards.
- The original iterates lists in creation order (`game-loop.md` §3). ECS query order
  is not creation order, so ordered lists are resources (`EntityOrder`: hulls,
  gaps, items, …) holding `bevy_ecs` entities in the original's order; systems that
  depend on order walk those lists. `EntityIndex` maps a `GameId` to its entity.
- Resources also hold the physics scene (`Physics`, the phase 3 `PhysicsScene`,
  stepped by the physics set), the tick counter and the random streams. The
  unsynced stream is a seeded `MtRandom` (any generator is allowed, `game-loop.md`
  §8.1); a fixed seed keeps tests and debugging reproducible.
- A `FixedClock` reproduces the original's frame accumulator (`game-loop.md` §1.2:
  step 1/60 s, a backlog above 0.25 s collapses to one step, interpolation factor
  α). The caller (the viewer today, the simulation thread later) feeds it real time.
- Renderers and UI never see the ECS `World`: `Simulation` exposes read-only
  extraction (`SimSnapshot`), which the client turns into render data.

## Consequences

- One more dependency tree (`bevy_ecs`, `bevy_ptr`, `bevy_utils`, `bevy_platform`,
  `bevy_tasks`, …), all MIT OR Apache-2.0.
- Every new system has to be placed in a `TickSet` explicitly; adding a system to the
  wrong set is a parity bug, so specs name the set.
- The phase 3 `PhysicsScene` keeps its own `EntityId`-keyed maps for now; moving body
  handles into ECS components is left for when characters and item interaction need
  them.

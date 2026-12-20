# ADR 0011: Simulation tick order follows the original

Status: accepted (2026-12-20)

## Context

`ARCHITECTURE.md` §8.2 planned a tick of parallel phases (AI → items → power →
physics → water → afflictions → spawn). `docs/specs/game-loop.md` (§11) shows that
the original's order differs in ways that change results: water and power run
before items, AI runs inside each character's update, status effects run before
map entities, spawning happens before physics, and several "independent" systems
(gaps, relays across grids, AI) read and write shared state in list order.
Multiplayer with original clients and the "physics must behave like the original"
rule (`AGENTS.md` §5) need the same order of effects.

## Decision

- The tick is the original's sequence (game-loop.md §11, "Suggested order"):
  network apply and scripting pre-hooks → body correction smoothing → session
  (round timer, events, game mode, missions) → level → characters in list order
  (health, control, AI decision each) → delayed, then duration status effects →
  previous-transform capture → map entities (hulls → structures → gaps shuffled
  and throttled → power solve → items in list order with synchronous signals →
  spawn/remove queue) → animation, ragdolls, submarine bodies → one physics step
  → post-step animation → network write (wall-clock rate), deferred work,
  scripting post-hooks, extract.
- Parallelism is allowed only where the spec shows no shared writes: per-hull
  work that touches one hull, independent power grids without shared components,
  physics islands (physics spec), and read-only extraction. Everything else runs
  sequentially in the original's list order. Parallel work merges its results in
  that order.
- The unsynced random stream may use any generator; synced streams reproduce the
  original's Mersenne Twister and draw order (`game-loop.md` §8).

## Consequences

- Less parallelism inside the tick than planned; the simulation thread does most
  work in order, the worker pool helps with per-hull, per-grid and physics island
  work and with extraction.
- `ARCHITECTURE.md` §8.2 is rewritten to match.

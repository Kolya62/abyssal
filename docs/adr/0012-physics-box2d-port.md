# ADR 0012: Physics solver: a port of Box2D 2.3.1 with the Farseer fork's differences

Status: accepted (2026-12-20)

## Context

The original simulates with a modified Farseer Physics 3.5, a C# port of Box2D 2.x
(`docs/specs/physics.md`). `AGENTS.md` §5.3 requires the same behaviour; Farseer is
Ms-PL and may only be read as a reference (§2.2). Box2D 2.3.1 is zlib-licensed and
may be ported closely with attribution. The spec lists 35 differences (D1–D35)
between the fork and Box2D 2.3 and recommends 2.3.1 as the base (§4.9).

## Decision

- New crate `abyssal-physics`: a close Rust port of Box2D 2.3.1 (source kept outside
  the repository in `~/src/box2d-v2.3.1`), with the differences D1, D3–D9, D11–D14,
  D17, D19, D23–D35 of `physics.md` §4 applied. Continuous collision (TOI) is not
  ported while the game keeps it off; the sweep bookkeeping stays.
- Single-precision floats and the same expression shapes as the original, so
  results can match closely; exact bit parity is a goal checked by parity scenes,
  not a promise (JIT and `sin`/`cos` differences, spec §5).
- Every ported file keeps the zlib notice and says it is altered;
  `THIRD_PARTY_NOTICES.md` holds the full notice. No `unsafe`: bodies, fixtures,
  contacts and joints live in arenas addressed by handles instead of pointers.
- The solver is sequential at first. Islands may later run on the worker pool
  only if a parity test shows identical results (ADR 0011).
- Implementation is done from `physics.md` and the Box2D source only, by an agent
  that does not read the original game's or Farseer's code (`AGENTS.md` §8.1).

## Consequences

- The game-specific parts (categories, bodies the game creates, buoyancy, impacts)
  are separate layers on top, specified in `physics.md` §2–§3, §6.
- If parity scenes show differences that the listed D-items do not explain, the spec
  is extended first, then the port.

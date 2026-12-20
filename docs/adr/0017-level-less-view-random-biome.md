# ADR 0017: Level-less view picks a random vanilla biome, with a `--biome` override

Status: accepted (2026-12-20). Supersedes the "no random biome" bullet of ADR 0010
(world-rendering Q1).

## Context

ADR 0010 gave the level-less view (test mode, `abyssal play --sub`) the default
level generation colours: ambient `27,30,36`, clear colour `20,40,50`. A review of the
original (`docs/specs/world-rendering.md` §3.5, §5.4) showed that no vanilla level
generation entry uses these defaults: vanilla ambients are 4–32 per channel and
background colours 0–16. The original's test mode is therefore much darker than ours:
the ocean is near black and LOS-hidden rooms are practically black, while ours show the
walls and background panels of hidden rooms in dim grey. The user compared both games
and confirmed the original is darker.

The original picks the biome uniformly at random from the loaded level generation
entries that are not end-zone entries, with a process-local RNG, so its test view is not
reproducible between starts.

## Decision

- The level-less view picks one level generation entry the way the original does
  (`world-rendering.md` §3.5): uniformly among the loaded entries whose biome list does
  not contain `endzone`, ordered by identifier hash. Any local, non-deterministic RNG is
  acceptable; the pick does not touch the simulation RNG streams.
- `--biome <identifier>` selects the entry by its identifier (case-insensitive, e.g.
  `greatseabasic`), for reproducible screenshots and parity tests. It may name any
  loaded entry, end-zone entries included. An unknown identifier is a reported error
  that lists the valid identifiers (message in `i18n/`).
- The chosen identifier is logged at `info` level so a random start can be repeated
  with `--biome`.
- The entry supplies everything §3.5 lists: ambient (set once, no depth darkening),
  clear colour, `Background`/`BackgroundTop` sprites tinted `BackgroundTextureColor`, and
  water particles (texture, colour, scale, velocity).
- The defaults `27,30,36` / `20,40,50` remain only as the fallback when no level
  generation entry is loaded (broken or stripped content).

## Consequences

- The level-less view matches the original's brightness: ambient-lit areas, the ocean
  and LOS-hidden areas get darker together, and hidden rooms look black as in the
  original.
- Screenshots differ between starts unless `--biome` is given; parity tests must pass
  `--biome`.
- Biome background sprites and water particles (listed as "not yet" in
  `world-rendering.md` §15) become required for the level-less view.

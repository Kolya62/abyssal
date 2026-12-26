# ADR 0024: Build optimizations (allocator, LTO, PGO, Tracy)

Status: accepted (2026-12-21)

## Context

The user decided on 2026-12-20 that the performance pass (allocator, LTO, PGO, a profiler,
baseline CPU target) belongs to phase 9 and pulled it forward on 2026-12-21. Part of it was
already in place: `mimalloc` as the global allocator of the `abyssal` binary, `release` with
thin LTO and one codegen unit, a `dist` profile with fat LTO, no CPU-specific flags.

## Decision

- **CPU target:** **x86-64-v2** for every x86-64 build, Linux and Windows (user decision
  2026-12-21, replacing the 2026-12-20 "baseline x86-64"): `.cargo/config.toml` sets
  `-C target-cpu=x86-64-v2` for `cfg(target_arch = "x86_64")`. v2 = SSE3, SSSE3, SSE4.1,
  SSE4.2, POPCNT, CMPXCHG16B (Intel Nehalem / AMD Bulldozer and newer). Not v3: its FMA lets
  the compiler fuse multiply-adds, which changes float results and would break parity with
  the original. `cargo xtask dist` gives more switches with `--config`, which Cargo adds to
  those of the file.
- **Allocator:** `mimalloc` (MIT) stays the global allocator of the binary only (libraries
  and tests use the system allocator). It changes no results. **Freed memory goes back at once**
  (2026-12-23, `abyssal/src/memory.rs`): built without transparent huge pages (feature `no_thp`), purge
  delay 0, and `mi_collect` on the workers after the content was loaded and 300 ticks into a round. By
  default mimalloc kept what sleeping workers had freed: the game held 2.1 GiB of it. Purge delay and
  collecting exist only as C functions, so this module has the program's one `unsafe` exception.
- **Profiles:** `release` (thin LTO, 1 CGU) for day-to-day work; `dist` (fat LTO) for builds
  given to players.
- **PGO** (rewritten 2026-12-26): only the Linux x86-64 package is built with a profile. GitHub has no game to train with, so:
  1. the workflow `pgo.yml` (by hand) builds the counting program with `cargo xtask pgo program`, and the same without it to compare;
  2. `cargo xtask pgo train <program> <profile>` plays three scenes with it where the game is (a fight in a level, an outpost, a quiet
     level; without sound and Steam, with settings and folders of its own) and merges the counts;
  3. the profile is committed as `packaging/pgo/linux-x86_64.profdata`: names of functions and numbers, nothing of the game;
  4. `release.yml` gives it to `cargo xtask dist --profile`.

  The names of functions contain a number that Cargo makes of its own profile, the target and the compiler. The first form of this tool
  counted with `release` and used the counts in `dist`, where none of them fitted. Now both are built the same way, and the version of
  the compiler lies beside the profile: `dist` refuses one of another version. Other targets have other numbers, so each would need a
  training on its own system. Functions that changed since the training are built as without a profile: take it anew before a release
  with large changes.
- **Profiler:** the cargo feature `tracy` (`--features abyssal/tracy`) adds a
  `tracing-tracy` layer (MIT/Apache-2.0; the bundled Tracy client is BSD-3-Clause), so every
  `tracing` span appears as a Tracy zone. Off by default; it needs a C++ compiler at build time
  only when enabled.

## Consequences

- Player builds: `cargo xtask dist`, for Linux x86-64 with `--profile`.
- Measurements for every later optimization use the same training scene; numbers go into
  the commit message (AGENTS.md §4).
- `THIRD_PARTY_NOTICES.md` lists the Tracy client licence for builds with the feature.
- Texture pipeline: ADR 0023. No wgpu `PipelineCache`: creating one is an `unsafe fn` and the
  driver's own shader disk cache already gives the warm-start gain (world pipelines 247–320 ms
  cold → 16 ms warm on NVIDIA).
- Not yet done: incremental
  light/shadow updates, deterministic parallel simulation and removing per-frame allocations.

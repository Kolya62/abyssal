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
  the original. `cargo xtask pgo` passes flags through `CARGO_ENCODED_RUSTFLAGS` (which
  replaces the config's rustflags), so it adds the same CPU flag itself.
- **Allocator:** `mimalloc` (MIT) stays the global allocator of the binary only (libraries
  and tests use the system allocator). It changes no results. **Freed memory goes back at once**
  (2026-12-23, `abyssal/src/memory.rs`): built without transparent huge pages (feature `no_thp`), purge
  delay 0, and `mi_collect` on the workers after the content was loaded and 300 ticks into a round. By
  default mimalloc kept what sleeping workers had freed: the game held 2.1 GiB of it. Purge delay and
  collecting exist only as C functions, so this module has the program's one `unsafe` exception.
- **Profiles:** `release` (thin LTO, 1 CGU) for day-to-day work; `dist` (fat LTO) for builds
  given to players.
- **PGO:** `cargo xtask pgo` builds an instrumented `release` binary into
  `target/pgo/gen-target`, runs a scripted training scene (Humpback, reactor on, 1800 frames,
  throwaway settings file under `target/pgo/`), merges the raw profiles with `llvm-profdata`
  (rustup `llvm-tools` first, else the system LLVM of the same major version) and builds `dist`
  with `-Cprofile-use` into `target/pgo/dist-target/dist/abyssal` (own target folders, so the
  normal `target/` lock is never held). It needs `ABYSSAL_GAME_DIR` and a GPU; it is run by hand or by the
  release job, never by the normal CI checks. The training scene is extended when campaign
  rounds and levels exist (a level round with AI, water and lights covers more hot code).
- **Profiler:** the cargo feature `tracy` (`--features abyssal/tracy`) adds a
  `tracing-tracy` layer (MIT/Apache-2.0; the bundled Tracy client is BSD-3-Clause), so every
  `tracing` span appears as a Tracy zone. Off by default; it needs a C++ compiler at build time
  only when enabled.

## Consequences

- Player builds: `cargo xtask pgo` (or `cargo build --profile dist` without PGO).
- Measurements for every later optimization use the same training scene; numbers go into
  the commit message (AGENTS.md §4).
- `THIRD_PARTY_NOTICES.md` lists the Tracy client licence for builds with the feature.
- Texture pipeline: ADR 0023. No wgpu `PipelineCache`: creating one is an `unsafe fn` and the
  driver's own shader disk cache already gives the warm-start gain (world pipelines 247–320 ms
  cold → 16 ms warm on NVIDIA).
- Not yet done: incremental
  light/shadow updates, deterministic parallel simulation and removing per-frame allocations.

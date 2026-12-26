# ADR 0007: Rust mods as WebAssembly modules

Status: accepted (2026-12-20, decided with the user); implementation later,
together with the simulation's mod API (`abyssal-modding`)

## Context

Abyssal runs the original's mods: content packages (XML), C# plugins and Lua
scripts (`docs/ARCHITECTURE.md` §7.4). The user also wants mods written in Rust.
Such mods are an Abyssal-only feature: the original cannot run them.

Options considered:

- **Native libraries** (`.so`/`.dll` loaded at runtime). Rust has no stable
  ABI, so every mod would have to be rebuilt for every Abyssal and compiler
  version and for each platform. Loading needs `unsafe` (`AGENTS.md` §3), and a
  native mod runs with full user rights: a downloaded mod could harm the
  system.
- **Compiling mods into Abyssal** (forks). Not a mod system.
- **WebAssembly modules** run by an embedded engine. Mods are written in Rust
  (or any language that targets WebAssembly) and compiled to one `.wasm` file.

## Decision

- Rust mods are **WebAssembly components** (`wasm32-wasip2`, component model)
  run by **wasmtime** (Apache-2.0 WITH LLVM-exception, compatible with
  GPL-3.0-or-later), embedded in `abyssal-modding`.
- **Sandbox**: a module sees only the API Abyssal gives it (a versioned WIT
  interface, `abyssal:modding`): hooks, read access to prefabs and the ECS through
  handles, commands to change the world, logging and a private data folder of its
  own. No file system or network access beyond that. A crash or trap in a module
  disables that mod and is reported; it never takes the game down. Execution is
  bounded (fuel or epoch interruption) so a stuck mod cannot freeze a tick.
- **No `unsafe` in Abyssal** for this: wasmtime's safe API is enough.
- **Same hook points as C# and Lua**: modules run in the scripting stage of the
  tick (`docs/ARCHITECTURE.md` §8.2), single-threaded and in a deterministic
  order (load order), so results do not depend on thread timing.
- **Packaging**: a module and its manifest (`abyssal-mod.toml`: name, version,
  API version, side `server`/`client`/`both`, synced or not) sit in the content
  package folder **outside** `filelist.xml`. The original reads only
  `filelist.xml` and ignores other files, so a package that also has XML content
  still loads in the original (without the Rust part). A Rust-only package is
  marked "Abyssal only" in the launcher.
- **Multiplayer**: the protocol does not change (`AGENTS.md` §5.2). Server-only
  and client-cosmetic modules work with original clients. A module that changes
  synced state needs every player on Abyssal with the same module (checked by
  its hash); the launcher and the server browser say so, and such a server warns
  original clients through the existing server message, not a new message type.
- One build of a module runs on Linux and Windows.

## Consequences

- A new dependency (wasmtime) when `abyssal-modding` is built; its size and
  startup cost are paid only when an enabled package has a module.
- The WIT interface becomes a public API with its own versioning; breaking
  changes need a new major API version, and Abyssal keeps the previous one for a
  while.
- Mod authors get a template crate (`abyssal-mod-api`, bindings generated from
  the WIT file) and documentation; both are written with the API.
- Performance is slightly below native code, enough for mod logic; heavy
  per-entity work stays in Abyssal's own systems.
- Nothing is implemented before the simulation (ECS, scripting stage, hook
  registry) exists; `docs/ARCHITECTURE.md` §7.5 records the plan.

## Addendum (2026-12-21, user decision): multithreaded Rust mods

The user decided that Rust mods must be able to use several cores the way the engine does. The
single-threaded scripting stage above stays for **hooks** (the C#/Lua-compatible hook points),
and Rust mods get a second way to run: **mod systems** scheduled together with the engine's own
systems.

- **Mod systems**: a module declares systems in its manifest/WIT registration: the tick stage
  they run in (before/after a named engine stage), and the data they **read** and **write**
  (engine component kinds, prefab data, the mod's own components and resources). The host
  scheduler runs a mod system in parallel with engine systems and other mod systems whose
  access does not conflict, exactly like the engine's `bevy_ecs` scheduling. Undeclared access
  is refused by the API (a trap disables the mod and is reported).
- **Parallel iteration**: a mod system can ask for a parallel query over entities. The host
  splits the entities into chunks in the original's list order and calls the module's chunk
  function on several workers.
- **Instances per worker**: WebAssembly instances are single-threaded, so the host keeps a pool
  of instances of each module (one per worker that runs it), all from the same compiled module.
  Instance memory is scratch space: state that must survive between calls or be shared lives in
  host-managed mod components and resources, reached through handles, so every instance sees the
  same state.
- **Determinism** (AGENTS.md §4): mods never create OS threads. World changes from parallel code
  go into per-chunk command buffers that the host applies in entity/list order after the
  system; reductions (sums, min/max, collected lists) are merged in chunk order. Results never
  depend on thread timing, so multiplayer and saves stay consistent.
- **Jobs**: a mod may also submit pure jobs (input data → output data, no world access) that the
  host runs on the worker pool and returns in submission order, for heavy computation
  (pathfinding variants, generation, simulation of the mod's own data).
- **Core budget**: mod systems use the engine's worker pool; the core reserved for the
  simulation thread when code mods are enabled (ARCHITECTURE §7.4) is used by the serial parts.
- WebAssembly threads with shared memory (`wasi-threads`) are not used: the component model
  does not support them and they would let thread timing leak into results. Revisit if both
  change.
- Fuel/epoch limits apply per call; a parallel chunk that traps or runs out disables the mod
  for the rest of the round and discards that system's command buffers for the tick.

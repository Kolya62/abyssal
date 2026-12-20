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
  interface, `abyssal:mod`): hooks, read access to prefabs and the ECS through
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

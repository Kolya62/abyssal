# ADR 0036: How Rust mods run

Status: accepted (2026-12-26); fills in ADR 0007

## Context

ADR 0007 decided on WebAssembly components run by wasmtime, in a sandbox, on the same hook points as Lua
mods, with a way to use several cores. This records how that is done without `unsafe` and without results
that depend on thread timing.

## Decision

- **The interface** is `crates/abyssal-modding/wit/abyssal-mod.wit`, version 0.1.0: `game` (what a mod can ask and do) and
  `events` (what it is asked). It speaks of the same events, methods and properties as Lua mods.
- **A module** is a core WebAssembly module for `wasm32-unknown-unknown` with the interface's description in it, as
  `wit-bindgen` makes it, or a finished component. Abyssal turns the former into a component when it loads it. ADR 0007
  named `wasm32-wasip2`: with that target, Rust's standard library asks the host for clocks, files and an
  environment, which a mod must not have. The other target asks for nothing, and needs no tool besides
  `cargo build`.
- **During a call the world stands still.** The simulation's `World` is moved into an `Arc` that the
  module's store holds for the time of the call, and is moved back afterwards. What the mod changes goes into a
  list of commands, which is carried out after the call. So:
  - no `unsafe` is needed to let the functions of the host see the world;
  - a mod can never be called while it is running: what its changes set off comes after its call;
  - work on several cores is the same thing with more than one store.
- **Several cores**: `game.spread` shares things among copies of the module, one for each core. Each copy sees the same
  world and has a list of commands of its own; the lists are carried out in the order of the things. Copies keep nothing
  between calls, because which copy gets which part is chance.
- **A mod cannot hold up the game**: every call may take a fixed amount of fuel, which wasmtime counts by
  instructions, the same on every machine. A mod that runs out of it, traps, or uses more than 256 MB is ended for the
  rest of the round, and the console says so. What it has asked for in that call is not done.
- **Commands that set off events** which set off commands are carried out up to 16 deep; deeper ones are dropped and
  reported.
- **Several languages at once**: the simulation has one `ModHost`. `abyssal-modding` gives it one that asks the Lua mods
  first and the Rust mods then; the last answer counts, as between two Lua mods.
- **The manifest** `abyssal-mod.toml` beside `filelist.xml`: `name`, `version`, `api` (`"0.1"`), `module` (the file), `side`
  (`"both"`, `"server"`, `"client"`), `synced` (it changes what all players see: then every player needs it).
- **Off by default**, with the same switch as Lua mods; the code of downloaded mods never runs.

## Consequences

- New dependencies: `wasmtime` (Apache-2.0 WITH LLVM-exception) without its features for files, caches and
  profiling, and `wit-component` (the same licence). They are only built into the binary; nothing runs unless a mod with a
  module is switched on.
- A mod sees its own changes only in the next call. That is said in the interface and in the example.
- Mods for `wasm32-wasip2` do not load; the message says which target to use.
- The mod systems with declared access of ADR 0007's addendum are not built: `game.spread` covers work on many things.
  Running beside the engine's own systems needs the tick's schedule to know mods; that can be added to the
  interface without breaking it.

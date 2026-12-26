# ADR 0037: How C# mods run

Status: accepted (2026-12-26); fills in ADR 0019 and `docs/ARCHITECTURE.md` §7.4

## Context

C# mods of LuaCs are finished libraries. They refer to the game's assemblies by name (`Barotrauma` or `DedicatedServer`,
`BarotraumaCore`, `XNATypes`, `Farseer.NetStandard`, `MonoGame.Framework.*.NetStandard`, `LuaCsForBarotraumaPluginClient` or `…Server`), call their
members with exact signatures, read and write public **fields**, and change methods with Harmony. `compat/tools/ApiUsage` lists what a mod
refers to and which methods it patches; it reads only the tables of its metadata.

| Mod | Types | Members | Patched methods |
|---|---|---|---|
| Neurotrauma CS (client) | 129 | 353 | 17 by attributes, more by name |
| Soundproof Walls 2.0 (client) | 155 | 638 | by hand, most of them in the original's sound engine |

## Decision

- **Neurotrauma CS first**, then Soundproof Walls (the order of the plan was the other way round). Neurotrauma asks for what the Lua layer
  already has. Soundproof Walls works on the original's sound engine itself, buffers and OpenAL sources, which Abyssal does not
  have; whether it is served through a stand-in or rebuilt as a feature of our own is decided after Neurotrauma.
- **Our assemblies** are in `compat/`, one project for each name a mod refers to. They contain types, names and signatures that mods
  need (interoperability facts, from what mods refer to and the public source) and our own code. What a mod asks for and is missing
  is found before it runs: `ApiUsage <mod> --against <folder>` in tests, and at run time a missing member ends only the mod.
- **Objects are stand-ins.** A `Character` or `Item` in C# holds the number of a thing of the simulation; there is one object for each thing as
  long as it lives, so that comparing and storing them works. Properties and methods ask the simulation.
- **Fields cannot ask.** Those that mods read directly (`Character.CurrentHull`, `Item.condition`, …) are filled in before mods are called, for
  the things whose values have changed, and what mods have written into them is taken back afterwards. Only fields that some mod uses exist.
  What was written comes back with the answer of the call: after most calls only the items the mod was given in it are looked through, all of
  them once a tick (there are thousands of items and dozens of calls). `RUST_LOG=abyssal::pace=debug` tells what each kind of call costs.
- **The bridge**: `abyssal-dotnet` starts the runtime itself (`coreclr_initialize`: `hostfxr` wants files that describe an application, and the
  original's own runtime beside its program has none) and calls one function of our C# side, which gets one function back. Both pass a
  block of bytes with a name and values (`Abyssal.Bridge/Wire.cs`, `abyssal-modding/src/csharp/wire.rs`). This is the one place with `unsafe` (AGENTS.md §3), small and on its own.
- **Harmony**: mods use the real Harmony (MIT). It patches our stand-in methods, which nobody in the simulation calls. So when mods have
  loaded, our side asks Harmony which methods are patched and tells the hook registry. At such a point the simulation calls us, and
  we call the prefixes and postfixes with the arguments they name (`__instance`, `__result`, …). A patch of a method without such a point
  is reported once, with the mod's name.
- **The same registry as Lua and Rust** (`hosts.rs`): C# is the third language. New hook points serve Lua mods too.
- **Same switch, same limits**: off by default; code of downloaded mods never runs. Unlike Lua and Rust mods, C# mods have the full
  rights of the program, as in the original; the launcher says so where it is switched on.
- **The runtime**: ADR 0019, addendum. It cannot be ended and started again in one program: it stays loaded, and mods are ended and
  started for each round in a load context of their own.

## Consequences

- Building `compat/` needs a .NET 8 SDK; Abyssal itself does not. Without the built assemblies C# mods are reported as not available.
- `cargo xtask compat-build <folder>` builds the assemblies; the game looks for the folder `compat` beside the program, or where
  `ABYSSAL_COMPAT_DIR` says.
- Every mod may need more members; coverage grows by what mods ask for.
- Drawing by mods (`SpriteBatch`) is not possible at first: the calls do nothing.

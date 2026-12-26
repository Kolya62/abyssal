# ADR 0035: Lua mods run in Rust, on one registry of hooks

Status: accepted (2026-12-26). Changes `docs/ARCHITECTURE.md` §7.4, which ran Lua inside .NET.

## Context

Lua mods are written against LuaCs, itself a C# plugin with MoonSharp (a Lua 5.2 dialect) inside. The plan
was to host .NET, reproduce the game's C# interface there, and run MoonSharp on top. Looking at the mods the
user named (Real Sonar, Neurotrauma) and a third popular one (Enhanced Immersion) shows what scripts really use:

- hooks by name (`Hook.Add`; some are called by the content itself through `<LuaHook name="…"/>` in status effects);
- patches of about twenty methods by name (`Hook.Patch("Barotrauma.Item", "Use", …)`, before or after);
- members of items, characters, their inventories, afflictions, limbs and prefabs, by name;
- timers, a few files of their own, messages between server and client, and small windows made of the game's
  own controls (`GUI.*`).

All of it is looked up by name while the script runs. No script needs a real C# assembly.

## Decision

1. **An interpreter of our own**, `abyssal-lua`: Lua 5.2 with what MoonSharp adds. Scripts rely on loops over tables going in the order
   in which the keys came (menus, effects that build on one another). The usual interpreters go in the order of hashes, a different
   one in every run; none offers the other. It is written in safe Rust, needs neither .NET nor C, knows nothing of files or the
   network, and stops scripts that do not end. MoonSharp's code was not used.
2. **One registry of hooks for all languages** (`abyssal-modding`). The simulation knows a trait, not a language
   (`abyssal-sim/src/sim/scripting.rs`): it asks whether anybody listens to a hook, and only then calls. With no code mod
   enabled this costs a look for a resource at each hook point.
3. **The world is lent, not shared.** A script gets the `World` for the time of a call and holds numbers of things, never references.
   While the simulation works for a script, the machine lies in the world, so that hooks inside hooks work. No `unsafe`.
4. **What a script asks for and we do not have is said once**, with the mod's name, the line, the type and the member. It is never
   silently `nil`. The same list drives what is written next.
5. **C# comes later and separately** (hosted .NET, as planned) and uses the same registry.
6. **Files**: a script reads the folders of enabled packages; what it writes goes to a folder of ours. No programs, no network.
   (LuaCs is looser; what a mod misses is reported by rule 4.)
7. **The player's switch** (`docs/ARCHITECTURE.md` §7.5) is `mod_code` in the settings: off unless the player turns it on in the launcher.
   Code from `PackageOrigin::Downloaded` never runs, whatever the settings say.

## Consequences

- Members are written twice for mods in both languages: once for Lua (Rust), once for C# later. In return Lua mods
  start in milliseconds and work where there is no .NET.
- We maintain an interpreter (about 6 700 lines). Measured: 10 million rounds of a counting loop with a sum take 1.1 s,
  1.3 million calls 0.5 s. MoonSharp was not measured.

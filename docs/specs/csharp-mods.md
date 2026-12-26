# C# mods

What a mod for LuaCs that is a built library gets, and how it differs from the original. Decisions: ADR 0019 (the runtime) and ADR 0037. What
C# shares with Lua (events, hook points, files, networking, timers) is in `lua-mods.md`; this file has what is its own.

## Sources

- What mods refer to: `compat/tools/ApiUsage`, run on Neurotrauma CS (Workshop 3744761298) and Soundproof Walls 2.0 (3153737715).
- `BarotraumaShared/SharedSource/Characters/Character.cs`, `Characters/Health/CharacterHealth.cs`, `Characters/Health/Afflictions/*.cs`, `Items/Item.cs`,
  `Items/Components/ItemComponent.cs` (names, parameters and meaning of members).
- LuaCs for Barotrauma (Workshop 2559634234): names and shapes of its services, from the metadata of its assemblies. It has no licence: nothing of it is
  copied, and its "publicized" assemblies are not used.

## 1. Which libraries

- `ModConfig.xml` in the package: every `<Assembly File="…" Target="Client,Server" Platform="Windows,Linux,OSX"/>` whose target and platform fit; one that is
  left out fits all. `%ModDir%` is the package; files outside it are not loaded.
- Without the file: all `.dll` files in `bin/<Client|Server>/<Windows|Linux|OSX>`, by name.
- The BSDs take the libraries for Linux.
- A server loads the libraries for servers, everyone else those for clients.

Only packages the player has switched on in the launcher; never one that was downloaded from a server.

## 2. Life of a mod

At the beginning of a round, in the order of the packages: load the libraries; make one object of every public class that is an
`IAssemblyPlugin`; `PreInitPatching` for all, then `Initialize` for all, then `OnLoadCompleted` for all. Then our side asks Harmony which methods are
patched. At the end of the round `Dispose`, and everything the mod has patched, added or registered is taken back. An error in one mod
is written to the console with its name and ends only that call.

LuaCs loads plugins once for a session; here they live for one round, like scripts.

## 3. Things

- `Character`, `Item`, `Hull`, `Submarine`, `Limb` and components: one object for each thing as long as it lives. Properties and methods ask the simulation.
- **Fields** are filled in before mods are called: at the beginning of a tick for everything that has changed, and at a hook point for the things it is about. So a mod
  that reads the field of another thing at a hook point sees it as it was at the beginning of the tick. What mods write into
  `Item.condition` is taken over after every call.
- `Affliction` objects belong to a health or stand alone. Writing the strength of one that belongs to a health changes the health at once.

## 4. Patches

At a hook point the prefixes run from the highest priority down, then the method, then postfixes and finalizers. A parameter gets by its name:
`__instance`, `__result`, `__state`, `___field`, or the argument of that name; `ref` parameters go back into the call. A
list of afflictions (`afflictions`, `attackResult`) that a mod has written into counts as changed, without `ref` too. A prefix that returns `false` leaves the method
out; the other prefixes still run, as with Harmony. Transpilers and reverse patches are not possible: there is no code of the original.

A patch of a method that is no hook point is reported in the console by type and name, and does nothing.

## 5. The interface

Controls made with `GUIFrame`, `GUIButton` and the others are shown in the pause menu (`lua-mods.md` §11). Elsewhere (the health window, the store, slots of an
inventory) they are not shown. Drawing with `SpriteBatch` does nothing.

## 6. Test plan

- `abyssal-content/src/libraries.rs`: which libraries are chosen, with files of our own.
- `abyssal-dotnet/tests/runtime.rs`: the runtime starts, answers, and survives errors on both sides.
- `ApiUsage --against`: nothing a mod refers to is missing.
- `abyssal-modding/tests/csharp_install.rs` with the real mod: it starts without an error, and a shot into the chest leaves wounds of its own
  (internal bleeding, organ damage) that go on in the seconds after it.

## 7. Known limits (2026-12-26)

- Neurotrauma CS: prices from its settings and its filter in the store, its window with surgery buttons beside the health window (the items work as usual), dark
  slots and tooltips for prosthetics on a limb that is still there, and its check of the slot itself (the original's own rules for prosthetics hold).
- Soundproof Walls 2.0 does not run: it works inside the original's sound engine (ADR 0037).
- Not told apart yet: characters of outposts, items stuck in the hand, whether an item fits, which health window is open.

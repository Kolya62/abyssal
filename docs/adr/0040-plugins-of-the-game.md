# ADR 0040: Plugins of the game's own system

Status: accepted (2026-12-26); extends ADR 0037

## Context

Since 1.15 the game runs C# code of mods itself (`docs/specs/plugins.md`), without LuaCs. Submarines on the Workshop bring components of their own
that way: consoles, engines, shields, missiles. Abyssal ran only libraries for LuaCs. The user asked for one mod (Astraveil) and then for all of
them: **code of modded submarines is to work in general**.

What there is already (ADR 0037): the runtime in the program, our assemblies under the game's names, objects that stand for things of the
simulation, Harmony, a check of what a mod asks for (`ApiUsage`).

## Decision

- **The system, not a mod.** Every service of `plugins.md` §3 exists. Members of the game's types are added by what the most plugins ask for, and
  whatever is missing is told by name. No name of a mod, an item or a component of a mod appears in our code.
- **Components of plugins are real components.** The simulation has one more kind of item part, "of a mod", in the item's own order. It gets its turn, its
  signals, and its place in saves like all others. The simulation knows only `ModHost`: which language answers is not its business, so Rust mods can
  have components later.
- **C# keeps the state** of its components; the simulation keeps whether they are active, so that a resting component costs nothing. Properties are read back when
  the game is saved.
- **Calls are few**: only active components are called, each in the turn of its item. What does not change in a round (the level's rock) is asked for once and
  kept by C#. (What single questions cost has been seen: HANDOFF, "With mods the game lags".)
- **One assembly has the drawing types**; the names mods for other systems use lead to it. With a copy for each name a mod for Windows and the game would not
  mean the same by `SpriteBatch`.
- **Drawing is recorded.** `SpriteBatch`, `GUI.Draw…` and `ShapeExtensions` write commands into a list that goes back with the answer; the renderer draws
  them like its own sprites. Mods never touch the graphics card. What is drawn into a render target is recorded in it. Shaders do nothing.
- **Assemblies for another system** are taken when there is none for ours (`plugins.md` §8).
- **An error ends as little as possible**: a component that throws is reported once with its item and rests; the others go on.
- **Same switch, same rights** as for LuaCs mods: off by default, and the launcher says that such code may do on the computer what the player may, the network
  included.

## Consequences

- Not every plugin will work at once: the game has thousands of public members. The list of what is missing makes the next step plain.
- Patches of methods Abyssal has no point for stay without effect (ADR 0037), and are reported.
- The rest of LuaCs' API gains too: both use the same types.

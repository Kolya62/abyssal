# ADR 0025: Licence exceptions for Barotrauma mods and Abyssal mods

Status: accepted (2026-12-21, user decision)

## Context

Abyssal is GPL-3.0-or-later with a Steamworks SDK exception. Phase 7 will load mods made for
the original game: XML content packages, C# plugins (assemblies or sources compiled at run
time) that call the game's API and patch it with Harmony/MonoMod, and LuaCs scripts. Those mods
are written by third parties under many licences, often proprietary or with no licence at all.
Loaded into Abyssal's process, compiled against our GPL compatibility assemblies
(`compat/Barotrauma.Compat`) and patching our code, they could be argued to form a combined work
with Abyssal, which would make running and conveying such combinations a GPL question for mod
authors and players.

## Decision

The user decided on 2026-12-21 to add a second additional permission (GPL-3.0 section 7) to
`LICENSE-EXCEPTIONS.md`: the **Barotrauma mods exception**. Mods made for the original game's
mod interface (client or dedicated server; content, C#, Lua, the libraries they ship) may be
linked or combined with Abyssal, loaded, compiled against the compatibility assemblies and allowed
to patch Abyssal's code, and the combination may be conveyed without the mods having to be GPL.

Not covered by it: Abyssal's own code (copied into a mod or modified, it stays GPL); the original
game's files (no rights granted; not distributed).

**Addendum (user decision, same day):** a third permission, the **Abyssal mods exception**, covers
Abyssal-only Rust/WebAssembly mods (ADR 0007): they may be combined with Abyssal whatever their
licence, and the mod interface material (WIT files, generated bindings, the mod SDK crates and
templates marked as such) may be built into a mod and conveyed under the mod's own terms, in the
spirit of the GCC runtime library exception. The interface material's own source and modified
versions of it stay GPL. When the mod SDK crates exist, their README and `Cargo.toml` description
say that this exception applies.

The SPDX identifier stays `GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception`; the
file it names now holds both permissions. Renaming it would touch every source header for no
legal gain.

## Consequences

- Players can use any Workshop mod with Abyssal; mod authors need not change their licences.
- Contributions are made under the licence with both permissions (the source headers already
  name the exception file). Third-party GPL code without this exception must not be added to the
  parts mods combine with; check this together with the dependency licence rule (AGENTS.md §2.3).
- README, AGENTS.md §2.3 and ARCHITECTURE §7.4 mention the exception.

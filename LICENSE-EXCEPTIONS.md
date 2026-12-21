# Additional permissions

Abyssal is licensed under the GNU General Public License, version 3 or (at
your option) any later version (`COPYING`). The copyright holders of Abyssal
grant the following additional permissions under section 7 of the GNU General
Public License, version 3.

## Steamworks SDK exception

If you modify this Program, or any covered work, by linking or combining it
with the Steamworks SDK by Valve Corporation (or a modified version of that
library), containing parts covered by the terms of the Steamworks SDK Access
Agreement, the licensors of this Program grant you additional permission to
convey the resulting work. Corresponding Source for a non-source form of such
a combination shall not include the source code for the parts of the
Steamworks SDK used, as well as that of the covered work.

This permission applies only to the Steamworks SDK. It does not apply to any
other library, and it does not change the licence of Abyssal's own code.

## Barotrauma mods exception

A "Barotrauma mod" is a content package or plugin made for the original game
Barotrauma (its client or its dedicated server) and installed through the
game's mod system, for example from the Steam Workshop or a local mods folder:
its content files and assets, its C# sources and compiled assemblies, its Lua
scripts, and the libraries it ships with it, under whatever licence its
authors chose. A mod counts as a Barotrauma mod whether it was compiled
against the original game's assemblies or against Abyssal's compatibility
assemblies, as long as it is written for the original game's mod interface
(content packages, C# plugins, Harmony/MonoMod patches, LuaCs scripts).

If you modify this Program, or any covered work, by linking or combining it
with Barotrauma mods, including loading them at run time, compiling their
sources against Abyssal's compatibility assemblies, calling into them, or
letting them patch or hook Abyssal's code the way they patch the original
game, the licensors of this Program grant you additional permission to convey
the resulting work. The Barotrauma mods in such a combination are not
required to be licensed under the GNU General Public License, and
Corresponding Source for a non-source form of such a combination shall not
include the source code of those mods.

This permission does not cover:
- any part of Abyssal itself: code copied from Abyssal into a mod, and
  modified versions of Abyssal, stay under the GNU General Public License;
- the original game's own files (its executables, assemblies, content and
  other data): this exception grants no rights to them, and Abyssal does not
  distribute them;
- mods written for Abyssal's own mod interface (Rust/WebAssembly mods): see
  the Abyssal mods exception below.

## Abyssal mods exception

An "Abyssal mod" is a mod written for Abyssal's own mod interface
(`docs/adr/0007-rust-mods-webassembly.md`): a WebAssembly module or component,
usually written in Rust, that runs in Abyssal's sandbox and talks to the game
only through the published mod interface (the `abyssal:mod` WIT world and its
later versions), together with the content files, assets and libraries it
ships, under whatever licence its authors chose.

"Mod interface material" means the parts of Abyssal published for building
Abyssal mods: the WIT interface files, the code generated from them, and the
mod SDK crates and templates that Abyssal marks as such.

1. If you modify this Program, or any covered work, by linking or combining it
   with Abyssal mods, including loading and running them, calling into them and
   letting them use the hook points of the mod interface, the licensors of
   this Program grant you additional permission to convey the resulting work.
   The Abyssal mods in such a combination are not required to be licensed
   under the GNU General Public License, and Corresponding Source for a
   non-source form of such a combination shall not include the source code of
   those mods.
2. You may build an Abyssal mod with the mod interface material, include the
   parts of it that the build puts into the mod (for example generated
   bindings and the SDK code linked into the WebAssembly module), and convey
   the resulting mod under terms of your choice, without the mod becoming
   subject to the GNU General Public License because of that material.

This permission does not cover modified versions of Abyssal or of the mod
interface material themselves: their source stays under the GNU General
Public License (with these permissions), and a mod that copies other parts of
Abyssal's code stays subject to the GNU General Public License for those parts.

## Removing these permissions

You may remove any of these additional permissions from your copy, or from any part
of it, when you convey a modified version (GPL-3.0 section 7).

SPDX identifier used in source headers and `Cargo.toml`:
`GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception`. Despite its
name, this identifier refers to this whole file, that is, to all the permissions
above (the Steamworks SDK, Barotrauma mods and Abyssal mods exceptions).

Abyssal is a from-scratch reimplementation of the Barotrauma engine. **It is not a game by itself**: you need your own installed
copy of Barotrauma, version 1.15.41.0 or 1.15.40.0. This is an early version, and much of it has only been checked by tests and short
runs. Keep copies of saves you care about.

## What is in it

- The single-player campaign, missions, outposts, crew and enemies; saves work in both directions.
- Multiplayer with original clients and servers of the same game version; hosting from the game or with `abyssal server`.
- The submarine editor and, new and simpler than the original's, the character editor.
- Mods: content packages, Lua and C# mods made for LuaCs, Rust mods of Abyssal's own. Code of mods is off until you switch it on.
- Popular mods of the Steam Workshop in the Mods tab, where your copy of the game has a Steam library for your system.

## Which file

| System | File |
|---|---|
| Linux, usual computers | `Abyssal-…-x86_64.AppImage` |
| Linux, ARM64 | `Abyssal-…-aarch64.AppImage` |
| Windows, usual computers | `Abyssal-…-windows-x86_64.zip` |
| Windows, ARM64 | `Abyssal-…-windows-aarch64.zip` |
| macOS, FreeBSD | the archives with these names |

- **Linux**: make the file executable (`chmod +x`) and start it. The launcher finds the game in your Steam library, or you choose its
  folder. You need a graphics card with Vulkan and a system of 2022 or newer (glibc 2.35, e.g. Ubuntu 22.04).
- **Windows**: unpack the zip and start `abyssal.exe`. The program is not signed, so Windows may ask whether you trust it. You need a
  graphics card with Vulkan. This package has been tried under Wine only (launcher and server), not on a real Windows yet.
- **macOS, FreeBSD, ARM64**: built, but nobody has tried them. Reports are welcome.

`SHA256SUMS` has the checksums. The licences are inside every package.

## Known gaps

- Soundproof Walls 2.0 does not run, Enhanced Immersion only in part.
- No publishing to the Workshop, no achievements.
- The original has not opened files of the two editors yet. Tell us if it refuses one.

Bugs: please open an issue with the steps to repeat it and the log (launcher, Diagnostics, logs folder).

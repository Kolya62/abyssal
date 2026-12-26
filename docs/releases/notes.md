Abyssal is a from-scratch reimplementation of the Barotrauma engine. **It is not a game by itself**: you need your own installed
copy of Barotrauma, version 1.15.41.0 or 1.15.40.0. This is an early version, and much of it has only been checked by tests and short
runs. Keep copies of saves you care about.

The name of a release: first the version of the game it is made for, then Abyssal's own.

## New since 1.15.41.0-0.2.3

- The crosshair of a turret goes away when the periscope is left, also on submarines whose circuits go on sending signals to the turrets.
- The view goes along with a drone that is steered by radio, as in the original.
- C# plugins made for the game itself run now, not only those for LuaCs: submarines such as Astraveil bring their own consoles, engines and shields this
  way. Plugins built only for Windows run on every system. Switch the code of a mod on in the launcher. In multiplayer such components do not yet tell the
  other players what they do.

## New in 1.15.41.0-0.2.3

- Mods with C# code, such as Neurotrauma CS, cost far less time: with many mods the game could fall to a few pictures a second.
- The submarine editor no longer stutters when the mouse goes over the submarine or something is dragged.
- The plus and arrow buttons in the campaign's settings are no longer cut off by the scroll bar.

## New in 1.15.41.0-0.2.2

- The launcher's Audio tab lets you choose the output device and the microphone.
- The submarine editor shows the mouse cursor, and the tooltips of its buttons.
- The cursor no longer waits for the mouse to move, or stands in a corner, after a shop, the map, the pause menu, the choice of a language
  or the lobby has opened. While aiming it comes back over votes, questions and hints.
- In the upgrade shop the tabs can be clicked while the list on the left has been rolled on.

## New in 1.15.41.0-0.2.1

- The Home & Harbor expansion has its place in the settings' tab "Extra Content", with its cover, and is no longer among the mods. The
  tab works without Steam too; with Steam it knows whether you have the expansion.
- The launcher lists the game and its expansions apart from the mods, and no longer says that the expansion's C# code does not run: what it
  does is part of Abyssal. Mods with files for the expansion, such as Dynamic Europa, get no warning for them when it is installed.
- The AppImage for x86-64 is built with a profile taken in the game (PGO).

## New in 1.15.41.0-0.2.0

- Steam achievements, with the numbers Steam keeps (kills, kilometres, hours in the submarine editor), alone and on servers. One has
  been earned with a real account, the others are only tested: tell us if one does not come.
- Because of them **Steam now starts together with the game**, and your friends see that you are playing. To avoid that, switch off
  "Steam achievements" in the game settings (tab Gameplay); "Use Steam" above it switches Steam off altogether.
- In a campaign the console's cheats need `enablecheats` first, as in the original. They end achievements until the game is restarted, and
  the save remembers them.
- On Linux with the Windows version of the game, Steam can be used too: put `libsteam_api64.so` from the Linux version of the game into
  `~/.local/share/abyssal/steam`.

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
- No publishing to the Workshop.
- The original has not opened files of the two editors yet. Tell us if it refuses one.

Bugs: please open an issue with the steps to repeat it and the log (launcher, Diagnostics, logs folder).

<div align="center">

# Abyssal

**A from-scratch reimplementation of the Barotrauma engine in Rust**

Multithreaded · GPU-rendered with Vulkan · Compatible with the original's content, saves and mods

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![macOS](https://img.shields.io/badge/platform-macOS-lightgrey?logo=apple&logoColor=white)
![FreeBSD](https://img.shields.io/badge/platform-FreeBSD-lightgrey?logo=freebsd&logoColor=white)
![Status](https://img.shields.io/badge/status-in%20development-yellow)

**English** ·
[Deutsch](docs/translate/README.de.md) ·
[Español (España)](docs/translate/README.es-ES.md) ·
[Español (Latinoamérica)](docs/translate/README.es-419.md) ·
[Français](docs/translate/README.fr.md) ·
[日本語](docs/translate/README.ja.md) ·
[한국어](docs/translate/README.ko.md) ·
[Polski](docs/translate/README.pl.md) ·
[Português (Brasil)](docs/translate/README.pt-BR.md) ·
[Русский](docs/translate/README.ru.md) ·
[Türkçe](docs/translate/README.tr.md) ·
[简体中文](docs/translate/README.zh-Hans.md) ·
[繁體中文](docs/translate/README.zh-Hant.md)

</div>

---

> [!IMPORTANT]
> **Abyssal is not a game by itself.** It contains no code, art, sound, text or data
> from the original game. You need your own installed copy of **Barotrauma**
> (version 1.15.41.0 or 1.15.40.0); Abyssal loads all content from it.

## ✨ Goals

| | |
|---|---|
| 🎮 **Same game** | Behaves and looks like the original: physics, AI, UI and sounds. |
| ⚡ **Fast** | Multithreaded simulation and GPU rendering (wgpu / Vulkan). |
| 💾 **Saves both ways** | Saves from the original load in Abyssal, and the other way round. |
| 🌐 **Multiplayer** | Speaks the original's network protocol, so it can play with original clients. |
| 🧩 **Mods** | Content packages, Lua and C# mods made for LuaCs, C# plugins of the game itself, and Rust mods of Abyssal's own. |
| 🌍 **All languages** | The 13 languages the original supports. |

## 🚧 Status

Abyssal is **in development**, and packages for Linux, Windows, macOS and FreeBSD are on the
[releases page](https://github.com/Kolya62/abyssal/releases). Most of the game is
there, but much of it has only been checked by tests and short runs, not by long play.

**What works**

- The single-player campaign from start to end: levels, missions, outposts, the crew and
  enemy AI, talents, and saves in both directions.
- The Home & Harbor DLC, if your installation has it. Nobody has played it through yet.
- Multiplayer with original clients and servers of the same game version: sandbox, missions
  and the campaign. You can host from the game, start a server in the launcher or run one
  without a window.
- Mods: content packages, Lua and C# mods made for LuaCs, C# plugins of the game itself, and Rust mods of Abyssal's own.
  Real Sonar and Neurotrauma are among those tried.
- The submarine editor, a character editor that is simpler than the original's, and the popular
  mods of the Workshop if your copy of the game has a Steam library for your system.
- Steam achievements, alone and on servers, if there is a Steam library for your system. One
  has been earned with a real account, the others are only tested. The settings can switch them off.

**What is missing**

- In the character editor: making a character from nothing, and setting animations with the mouse.
  Publishing to the Workshop.
- Some mods: Soundproof Walls 2.0 does not run, Enhanced Immersion only in part.
- The packages for macOS, FreeBSD and ARM64 are built, but nobody has tried them.

Mods with code are off until you switch them on in the launcher. A C# mod can do everything
on your computer that you can, so switch on only those whose authors you trust.

The detailed state is in [`HANDOFF.md`](HANDOFF.md) and the design in
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## 🛠️ Building and running

**You need:** the stable [Rust](https://rustup.rs) toolchain, version 1.100.1 or newer (`rust-toolchain.toml` keeps it on the latest stable), a Vulkan-capable GPU,
Linux or Windows, and your own Barotrauma installation.

On Linux the build needs a C compiler and the headers of ALSA and zlib (Debian and Ubuntu:
`sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`), on Windows the C++ tools of
Visual Studio.

```bash
cargo build --release
```

```bash
# The launcher (finds the game in your Steam library, or set ABYSSAL_GAME_DIR)
./target/release/abyssal

# The game without the launcher
./target/release/abyssal play

# Open a submarine in test mode, with the reactor running
./target/release/abyssal play --sub Humpback --reactor-on

# Check your installation and all content packages
./target/release/abyssal check-install

# A server without a window
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

Use `--game-dir <DIR>` or the `ABYSSAL_GAME_DIR` environment variable to point
Abyssal to your game folder.

The Windows version of the game has no Steam library for Linux. To use Steam on Linux with it, put
`libsteam_api64.so` from the Linux version of the game into `~/.local/share/abyssal/steam`.

C# mods also need the .NET 8 runtime and Abyssal's own assemblies for them. This builds the
assemblies and needs the .NET 8 SDK:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 Contributing

Contributions are welcome. Please read [`CONTRIBUTING.md`](CONTRIBUTING.md)
(requirements, how to work, checks, how to report bugs) and [`AGENTS.md`](AGENTS.md)
(the rules, including the legal rules for working with the original). Bug reports
must include steps to reproduce.

## ⚖️ Disclaimer

Abyssal is an unofficial fan project. It is not made, approved or supported by
FakeFish, Undertow Games or Daedalic Entertainment. Barotrauma is a trademark of its
respective owners. All original game content belongs to its owners and is used only
from the user's own installation.

## 📄 Licence

Abyssal is free software: you can redistribute it and/or modify it under the terms of
the GNU General Public License as published by the Free Software Foundation, either
version 3 of the License, or (at your option) any later version. See [`COPYING`](COPYING)
(text from https://www.gnu.org/licenses/gpl-3.0.txt).

As additional permissions, Abyssal may be combined with the Steamworks SDK, with mods
made for the original game (content packages, C# plugins, Lua scripts) and with Abyssal's
own Rust/WebAssembly mods, whatever the mods' licence (see [`LICENSE-EXCEPTIONS.md`](LICENSE-EXCEPTIONS.md)).

## 👥 Authors

See [`AUTHORS.md`](AUTHORS.md).

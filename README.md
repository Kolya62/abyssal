<div align="center">

# Abyssal

**A from-scratch reimplementation of the Barotrauma engine in Rust**

Multithreaded · GPU-rendered with Vulkan · Compatible with the original's content, saves and mods

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![Status](https://img.shields.io/badge/status-early%20development-yellow)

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
| 🧩 **Mods** | XML content packages, plus C# and Lua code mods. |
| 🌍 **All languages** | The 13 languages the original supports. |

## 🚧 Status

Abyssal is in **early development**. Today you can open a submarine in test mode
and play in it:

- physics, water, oxygen and pressure, fire, power grids and machines;
- characters with animation, health, afflictions and inventory;
- weapons, turrets, repair tools, machine interfaces, fabricators, sonar;
- the crew with orders, the chat, the crew AI, wiring and circuit boxes;
- the debug console (F3) and the loading screen.

Levels, the campaign, multiplayer and code mods come later. The detailed state is in
[`HANDOFF.md`](HANDOFF.md) and the design in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## 🛠️ Building and running

**You need:** the stable [Rust](https://rustup.rs) toolchain, version 1.100.1 or newer (`rust-toolchain.toml` keeps it on the latest stable), a Vulkan-capable GPU,
Linux or Windows, and your own Barotrauma installation.

```bash
cargo build --release
```

```bash
# The launcher (finds the game in your Steam library, or set ABYSSAL_GAME_DIR)
./target/release/abyssal

# Open a submarine in test mode, with the reactor running
./target/release/abyssal play --sub Humpback --reactor-on

# Check your installation and all content packages
./target/release/abyssal check-install
```

Use `--game-dir <DIR>` or the `ABYSSAL_GAME_DIR` environment variable to point
Abyssal to your game folder.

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

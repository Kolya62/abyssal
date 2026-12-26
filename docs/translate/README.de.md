<div align="center">

# Abyssal

**Eine Neuimplementierung der Barotrauma-Engine in Rust, von Grund auf**

Multithreading · GPU-Rendering mit Vulkan · Kompatibel mit Inhalten, Spielständen und Mods des Originals

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![macOS](https://img.shields.io/badge/platform-macOS-lightgrey?logo=apple&logoColor=white)
![FreeBSD](https://img.shields.io/badge/platform-FreeBSD-lightgrey?logo=freebsd&logoColor=white)
![Status](https://img.shields.io/badge/status-in%20development-yellow)

[English](../../README.md) ·
**Deutsch** ·
[Español (España)](README.es-ES.md) ·
[Español (Latinoamérica)](README.es-419.md) ·
[Français](README.fr.md) ·
[日本語](README.ja.md) ·
[한국어](README.ko.md) ·
[Polski](README.pl.md) ·
[Português (Brasil)](README.pt-BR.md) ·
[Русский](README.ru.md) ·
[Türkçe](README.tr.md) ·
[简体中文](README.zh-Hans.md) ·
[繁體中文](README.zh-Hant.md)

</div>

---

> [!NOTE]
> Dies ist eine Übersetzung. Maßgeblich ist die [englische README](../../README.md).

> [!IMPORTANT]
> **Abyssal ist kein eigenständiges Spiel.** Es enthält keinen Code, keine Grafik, keine Sounds, Texte oder Daten des Originalspiels. Du brauchst deine eigene installierte Kopie von **Barotrauma** (Version 1.15.41.0 oder 1.15.40.0); Abyssal lädt alle Inhalte daraus.

## ✨ Ziele

| | |
|---|---|
| 🎮 **Dasselbe Spiel** | Verhält sich und sieht aus wie das Original: Physik, KI, Oberfläche und Sounds. |
| ⚡ **Schnell** | Mehrthreadige Simulation und GPU-Rendering (wgpu / Vulkan). |
| 💾 **Spielstände in beide Richtungen** | Spielstände des Originals laden in Abyssal und umgekehrt. |
| 🌐 **Mehrspieler** | Spricht das Netzwerkprotokoll des Originals und kann so mit Original-Clients spielen. |
| 🧩 **Mods** | Inhaltspakete, Lua- und C#-Mods für LuaCs sowie eigene Rust-Mods von Abyssal. |
| 🌍 **Alle Sprachen** | Die 13 Sprachen, die das Original unterstützt. |

## 🚧 Stand

Abyssal ist **in Entwicklung**, Pakete für Linux, Windows, macOS und FreeBSD liegen auf der [Seite der Releases](https://github.com/Kolya62/abyssal/releases). Der größte Teil des Spiels ist vorhanden, vieles wurde aber nur durch Tests und kurze Läufe geprüft, nicht durch langes Spielen.

**Was funktioniert**

- Die Einzelspielerkampagne von Anfang bis Ende: Level, Missionen, Außenposten, KI von Crew und Gegnern, Talente und Spielstände in beide Richtungen.
- Der DLC Home & Harbor, falls deine Installation ihn hat. Ganz durchgespielt hat ihn noch niemand.
- Mehrspieler mit originalen Clients und Servern derselben Spielversion: Sandbox, Missionen und Kampagne. Du kannst aus dem Spiel heraus hosten, einen Server im Launcher starten oder ihn ohne Fenster laufen lassen.
- Mods: Inhaltspakete, Lua- und C#-Mods für LuaCs sowie eigene Rust-Mods von Abyssal. Ausprobiert wurden unter anderem Real Sonar und Neurotrauma.
- Der U-Boot-Editor und ein Charaktereditor, der einfacher ist als der des Originals, sowie beliebte Mods aus dem Workshop, wenn deine Kopie des Spiels eine Steam-Bibliothek für dein System hat.
- Steam-Errungenschaften, allein und auf Servern, wenn es eine Steam-Bibliothek für dein System gibt. Eine wurde mit einem echten Konto erhalten, die übrigen sind nur getestet. In den Einstellungen lassen sie sich ausschalten.

**Was fehlt**

- Im Charaktereditor: einen Charakter von Grund auf anlegen und Animationen mit der Maus einstellen. Veröffentlichen im Workshop.
- Einige Mods: Soundproof Walls 2.0 läuft nicht, Enhanced Immersion nur zum Teil.
- Pakete für macOS, FreeBSD und ARM64 werden gebaut, aber noch niemand hat sie ausprobiert.

Mods mit Code sind aus, bis du sie im Launcher einschaltest. Eine C#-Mod kann auf deinem Computer alles, was du auch kannst. Schalte also nur solche ein, deren Autoren du vertraust.

Den genauen Stand findest du in [`HANDOFF.md`](../../HANDOFF.md), das Design in [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Bauen und starten

**Du brauchst:** die stabile [Rust](https://rustup.rs) 1.100.1+-Toolchain, eine Vulkan-fähige Grafikkarte, Linux oder Windows und deine eigene Barotrauma-Installation.

Unter Linux braucht der Build einen C-Compiler und die Header von ALSA und zlib (Debian und Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`), unter Windows die C++-Werkzeuge von Visual Studio.

```bash
cargo build --release
```

```bash
# Der Launcher (findet das Spiel in deiner Steam-Bibliothek, oder setze ABYSSAL_GAME_DIR)
./target/release/abyssal

# Das Spiel ohne Launcher
./target/release/abyssal play

# Ein U-Boot im Testmodus mit laufendem Reaktor öffnen
./target/release/abyssal play --sub Humpback --reactor-on

# Installation und alle Inhaltspakete prüfen
./target/release/abyssal check-install

# Ein Server ohne Fenster
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

Mit `--game-dir <DIR>` oder der Umgebungsvariable `ABYSSAL_GAME_DIR` zeigst du Abyssal deinen Spielordner.

Die Windows-Version des Spiels enthält keine Steam-Bibliothek für Linux. Um damit unter Linux Steam zu nutzen, lege `libsteam_api64.so` aus der Linux-Version des Spiels in `~/.local/share/abyssal/steam`.

C#-Mods brauchen außerdem die .NET-8-Laufzeit und die Assemblies von Abyssal dafür. Dieser Befehl baut sie und braucht das .NET 8 SDK:

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 Mitmachen

Beiträge sind willkommen. Bitte lies [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (Voraussetzungen, Arbeitsweise, Prüfungen, Fehlermeldungen) und [`AGENTS.md`](../../AGENTS.md) (die Regeln, einschließlich der rechtlichen Regeln für die Arbeit mit dem Original). Fehlerberichte müssen Schritte zur Reproduktion enthalten.

## ⚖️ Haftungsausschluss

Abyssal ist ein inoffizielles Fanprojekt. Es wird nicht von FakeFish, Undertow Games oder Daedalic Entertainment erstellt, genehmigt oder unterstützt. Barotrauma ist eine Marke der jeweiligen Inhaber. Alle Inhalte des Originalspiels gehören ihren Inhabern und werden nur aus der eigenen Installation des Nutzers verwendet.

## 📄 Lizenz

Abyssal ist freie Software: Du kannst sie unter den Bedingungen der GNU General Public License, wie von der Free Software Foundation veröffentlicht, weitergeben und/oder verändern, entweder gemäß Version 3 der Lizenz oder (nach deiner Wahl) jeder späteren Version. Siehe `COPYING` (Text von https://www.gnu.org/licenses/gpl-3.0.txt). Rechtlich gilt der englische Lizenztext.

Als zusätzliche Erlaubnis darf Abyssal mit dem Steamworks SDK kombiniert werden (siehe [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Autoren

Siehe [`AUTHORS.md`](../../AUTHORS.md).

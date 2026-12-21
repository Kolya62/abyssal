<div align="center">

# Abyssal

**Eine Neuimplementierung der Barotrauma-Engine in Rust, von Grund auf**

Multithreading · GPU-Rendering mit Vulkan · Kompatibel mit Inhalten, Spielständen und Mods des Originals

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Languages: Rust · WGSL · Fluent](https://img.shields.io/badge/languages-Rust%20%C2%B7%20WGSL%20%C2%B7%20Fluent-informational)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![Status](https://img.shields.io/badge/status-early%20development-yellow)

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
> **Abyssal ist kein eigenständiges Spiel.** Es enthält keinen Code, keine Grafik, keine Sounds, Texte oder Daten des Originalspiels. Du brauchst deine eigene installierte Kopie von **Barotrauma** (Version 1.15.40.0); Abyssal lädt alle Inhalte daraus.

## ✨ Ziele

| | |
|---|---|
| 🎮 **Dasselbe Spiel** | Verhält sich und sieht aus wie das Original: Physik, KI, Oberfläche und Sounds. |
| ⚡ **Schnell** | Mehrthreadige Simulation und GPU-Rendering (wgpu / Vulkan). |
| 💾 **Spielstände in beide Richtungen** | Spielstände des Originals laden in Abyssal und umgekehrt. |
| 🌐 **Mehrspieler** | Spricht das Netzwerkprotokoll des Originals und kann so mit Original-Clients spielen. |
| 🧩 **Mods** | XML-Inhaltspakete sowie Code-Mods in C# und Lua. |
| 🌍 **Alle Sprachen** | Die 13 Sprachen, die das Original unterstützt. |

## 🚧 Stand

Abyssal befindet sich in **früher Entwicklung**. Heute kannst du ein U-Boot im Testmodus öffnen und darin spielen:

- Physik, Wasser, Sauerstoff und Druck, Feuer, Stromnetze und Maschinen;
- Figuren mit Animation, Gesundheit, Leiden und Inventar;
- Waffen, Geschütztürme, Reparaturwerkzeuge, Maschinenoberflächen, Fabrikatoren, Sonar;
- die Crew mit Befehlen, der Chat, die Crew-KI, Verkabelung und Schaltkästen;
- die Debug-Konsole (F3) und der Ladebildschirm.

Level, Kampagne, Mehrspieler und Code-Mods folgen später. Den genauen Stand findest du in [`HANDOFF.md`](../../HANDOFF.md), das Design in [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Bauen und starten

**Du brauchst:** die stabile [Rust](https://rustup.rs) 1.100.1+-Toolchain, eine Vulkan-fähige Grafikkarte, Linux oder Windows und deine eigene Barotrauma-Installation.

```bash
cargo build --release
```

```bash
# Der Launcher (findet das Spiel in deiner Steam-Bibliothek, oder setze ABYSSAL_GAME_DIR)
./target/release/abyssal

# Ein U-Boot im Testmodus mit laufendem Reaktor öffnen
./target/release/abyssal play --sub Humpback --reactor-on

# Installation und alle Inhaltspakete prüfen
./target/release/abyssal check-install
```

Mit `--game-dir <DIR>` oder der Umgebungsvariable `ABYSSAL_GAME_DIR` zeigst du Abyssal deinen Spielordner.

## 🤝 Mitmachen

Beiträge sind willkommen. Bitte lies [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (Voraussetzungen, Arbeitsweise, Prüfungen, Fehlermeldungen) und [`AGENTS.md`](../../AGENTS.md) (die Regeln, einschließlich der rechtlichen Regeln für die Arbeit mit dem Original). Fehlerberichte müssen Schritte zur Reproduktion enthalten.

## ⚖️ Haftungsausschluss

Abyssal ist ein inoffizielles Fanprojekt. Es wird nicht von FakeFish, Undertow Games oder Daedalic Entertainment erstellt, genehmigt oder unterstützt. Barotrauma ist eine Marke der jeweiligen Inhaber. Alle Inhalte des Originalspiels gehören ihren Inhabern und werden nur aus der eigenen Installation des Nutzers verwendet.

## 📄 Lizenz

Abyssal ist freie Software: Du kannst sie unter den Bedingungen der GNU General Public License, wie von der Free Software Foundation veröffentlicht, weitergeben und/oder verändern, entweder gemäß Version 3 der Lizenz oder (nach deiner Wahl) jeder späteren Version. Siehe `COPYING` (Text von https://www.gnu.org/licenses/gpl-3.0.txt). Rechtlich gilt der englische Lizenztext.

Als zusätzliche Erlaubnis darf Abyssal mit dem Steamworks SDK kombiniert werden (siehe [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Autoren

Siehe [`AUTHORS.md`](../../AUTHORS.md).

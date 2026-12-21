<div align="center">

# Abyssal

**Une réimplémentation du moteur de Barotrauma en Rust, écrite de zéro**

Multithread · Rendu GPU avec Vulkan · Compatible avec le contenu, les sauvegardes et les mods de l'original

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Languages: Rust · WGSL · Fluent](https://img.shields.io/badge/languages-Rust%20%C2%B7%20WGSL%20%C2%B7%20Fluent-informational)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![Status](https://img.shields.io/badge/status-early%20development-yellow)

[English](../../README.md) ·
[Deutsch](README.de.md) ·
[Español (España)](README.es-ES.md) ·
[Español (Latinoamérica)](README.es-419.md) ·
**Français** ·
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
> Ceci est une traduction. La version de référence est le [README en anglais](../../README.md).

> [!IMPORTANT]
> **Abyssal n'est pas un jeu à lui seul.** Il ne contient aucun code, graphisme, son, texte ni donnée du jeu original. Il vous faut votre propre copie installée de **Barotrauma** (version 1.15.40.0) ; Abyssal y charge tout le contenu.

## ✨ Objectifs

| | |
|---|---|
| 🎮 **Le même jeu** | Se comporte et s'affiche comme l'original : physique, IA, interface et sons. |
| ⚡ **Rapide** | Simulation multithread et rendu sur GPU (wgpu / Vulkan). |
| 💾 **Sauvegardes dans les deux sens** | Les sauvegardes de l'original se chargent dans Abyssal, et inversement. |
| 🌐 **Multijoueur** | Parle le protocole réseau de l'original, et peut donc jouer avec les clients originaux. |
| 🧩 **Mods** | Paquets de contenu XML, ainsi que mods de code en C# et Lua. |
| 🌍 **Toutes les langues** | Les 13 langues prises en charge par l'original. |

## 🚧 État

Abyssal est en **début de développement**. Aujourd'hui, vous pouvez ouvrir un sous-marin en mode test et y jouer :

- physique, eau, oxygène et pression, feu, réseaux électriques et machines ;
- personnages avec animation, santé, afflictions et inventaire ;
- armes, tourelles, outils de réparation, interfaces des machines, fabricateurs, sonar ;
- l'équipage avec les ordres, le chat, l'IA de l'équipage, le câblage et les boîtiers de circuits ;
- la console de débogage (F3) et l'écran de chargement.

Les niveaux, la campagne, le multijoueur et les mods de code viendront plus tard. L'état détaillé est dans [`HANDOFF.md`](../../HANDOFF.md) et la conception dans [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Compilation et lancement

**Il vous faut :** la chaîne d'outils [Rust](https://rustup.rs) 1.100.1+ stable, un GPU compatible Vulkan, Linux ou Windows, et votre propre installation de Barotrauma.

```bash
cargo build --release
```

```bash
# Le lanceur (trouve le jeu dans votre bibliothèque Steam, ou définissez ABYSSAL_GAME_DIR)
./target/release/abyssal

# Ouvrir un sous-marin en mode test, réacteur en marche
./target/release/abyssal play --sub Humpback --reactor-on

# Vérifier votre installation et tous les paquets de contenu
./target/release/abyssal check-install
```

Utilisez `--game-dir <DIR>` ou la variable d'environnement `ABYSSAL_GAME_DIR` pour indiquer à Abyssal le dossier du jeu.

## 🤝 Contribuer

Les contributions sont les bienvenues. Lisez [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (prérequis, façon de travailler, vérifications, signaler un bug) et [`AGENTS.md`](../../AGENTS.md) (les règles, y compris les règles juridiques pour travailler avec l'original). Les rapports de bug doivent indiquer comment reproduire le problème.

## ⚖️ Avertissement

Abyssal est un projet de fans non officiel. Il n'est ni créé, ni approuvé, ni soutenu par FakeFish, Undertow Games ou Daedalic Entertainment. Barotrauma est une marque de ses propriétaires respectifs. Tout le contenu du jeu original appartient à ses propriétaires et n'est utilisé qu'à partir de l'installation de l'utilisateur.

## 📄 Licence

Abyssal est un logiciel libre : vous pouvez le redistribuer et/ou le modifier selon les termes de la GNU General Public License publiée par la Free Software Foundation, soit la version 3 de la licence, soit (à votre choix) toute version ultérieure. Voir `COPYING` (texte de https://www.gnu.org/licenses/gpl-3.0.txt). Seul le texte anglais de la licence fait foi.

À titre de permission supplémentaire, Abyssal peut être combiné avec le SDK Steamworks (voir [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Auteurs

Voir [`AUTHORS.md`](../../AUTHORS.md).

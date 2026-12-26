<div align="center">

# Abyssal

**Une réimplémentation du moteur de Barotrauma en Rust, écrite de zéro**

Multithread · Rendu GPU avec Vulkan · Compatible avec le contenu, les sauvegardes et les mods de l'original

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue?logo=gnu&logoColor=white)](../../COPYING)
![Rust 1.100.1+](https://img.shields.io/badge/rust-1.100.1%2B-orange?logo=rust&logoColor=white)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey?logo=linux&logoColor=white)
![Windows](https://img.shields.io/badge/platform-Windows-lightgrey?logo=data:image/svg%2Bxml;base64,PHN2ZyB4bWxucz0naHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmcnIHZpZXdCb3g9JzAgMCAyNCAyNCc+PHBhdGggZmlsbD0nd2hpdGUnIGQ9J00wIDBoMTEuNHYxMS40SDB6TTEyLjYgMEgyNHYxMS40SDEyLjZ6TTAgMTIuNmgxMS40VjI0SDB6TTEyLjYgMTIuNkgyNFYyNEgxMi42eicvPjwvc3ZnPg==)
![macOS](https://img.shields.io/badge/platform-macOS-lightgrey?logo=apple&logoColor=white)
![FreeBSD](https://img.shields.io/badge/platform-FreeBSD-lightgrey?logo=freebsd&logoColor=white)
![Status](https://img.shields.io/badge/status-in%20development-yellow)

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
> **Abyssal n'est pas un jeu à lui seul.** Il ne contient aucun code, graphisme, son, texte ni donnée du jeu original. Il vous faut votre propre copie installée de **Barotrauma** (version 1.15.41.0 ou 1.15.40.0) ; Abyssal y charge tout le contenu.

## ✨ Objectifs

| | |
|---|---|
| 🎮 **Le même jeu** | Se comporte et s'affiche comme l'original : physique, IA, interface et sons. |
| ⚡ **Rapide** | Simulation multithread et rendu sur GPU (wgpu / Vulkan). |
| 💾 **Sauvegardes dans les deux sens** | Les sauvegardes de l'original se chargent dans Abyssal, et inversement. |
| 🌐 **Multijoueur** | Parle le protocole réseau de l'original, et peut donc jouer avec les clients originaux. |
| 🧩 **Mods** | Paquets de contenu, mods Lua et C# faits pour LuaCs, et mods Rust propres à Abyssal. |
| 🌍 **Toutes les langues** | Les 13 langues prises en charge par l'original. |

## 🚧 État

Abyssal est **en développement** et les paquets pour Linux, Windows, macOS et FreeBSD se trouvent sur la [page des versions](https://github.com/Kolya62/abyssal/releases). La plus grande partie du jeu est là, mais beaucoup de choses n'ont été vérifiées que par des tests et de courtes parties, pas en jouant longtemps.

**Ce qui fonctionne**

- La campagne solo du début à la fin : niveaux, missions, avant-postes, IA de l'équipage et des ennemis, talents et sauvegardes dans les deux sens.
- Le DLC Home & Harbor, si votre installation le contient. Personne ne l'a encore terminé.
- Le multijoueur avec des clients et serveurs originaux de la même version du jeu : bac à sable, missions et campagne. Vous pouvez héberger depuis le jeu, démarrer un serveur dans le lanceur ou le lancer sans fenêtre.
- Les mods : paquets de contenu, mods Lua et C# faits pour LuaCs, et mods Rust propres à Abyssal. Real Sonar et Neurotrauma font partie de ceux essayés.
- L'éditeur de sous-marins et un éditeur de personnages plus simple que celui de l'original, ainsi que les mods populaires du Workshop si votre copie du jeu a une bibliothèque Steam pour votre système.
- Les succès Steam, en solo et sur les serveurs, s'il existe une bibliothèque Steam pour votre système. Un succès a été obtenu avec un vrai compte, les autres n'ont été vérifiés que par des tests. On peut les désactiver dans les paramètres.

**Ce qui manque**

- Dans l'éditeur de personnages : créer un personnage à partir de rien et régler les animations à la souris. Publier sur le Workshop.
- Certains mods : Soundproof Walls 2.0 ne fonctionne pas, Enhanced Immersion seulement en partie.
- Les paquets pour macOS, FreeBSD et ARM64 sont compilés, mais personne ne les a essayés.

Les mods avec du code sont désactivés tant que vous ne les activez pas dans le lanceur. Un mod C# peut faire sur votre ordinateur tout ce que vous pouvez faire : n'activez que ceux dont vous connaissez et croyez les auteurs.

L'état détaillé est dans [`HANDOFF.md`](../../HANDOFF.md) et la conception dans [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md).

## 🛠️ Compilation et lancement

**Il vous faut :** la chaîne d'outils [Rust](https://rustup.rs) 1.100.1+ stable, un GPU compatible Vulkan, Linux ou Windows, et votre propre installation de Barotrauma.

Sous Linux, la compilation demande un compilateur C et les en-têtes d'ALSA et de zlib (Debian et Ubuntu : `sudo apt install build-essential pkg-config libasound2-dev zlib1g-dev`) ; sous Windows, les outils C++ de Visual Studio.

```bash
cargo build --release
```

```bash
# Le lanceur (trouve le jeu dans votre bibliothèque Steam, ou définissez ABYSSAL_GAME_DIR)
./target/release/abyssal

# Le jeu sans le lanceur
./target/release/abyssal play

# Ouvrir un sous-marin en mode test, réacteur en marche
./target/release/abyssal play --sub Humpback --reactor-on

# Vérifier votre installation et tous les paquets de contenu
./target/release/abyssal check-install

# Un serveur sans fenêtre
./target/release/abyssal server --port 27015 --name "Test" --sub Dugong
```

Utilisez `--game-dir <DIR>` ou la variable d'environnement `ABYSSAL_GAME_DIR` pour indiquer à Abyssal le dossier du jeu.

La version Windows du jeu ne contient pas de bibliothèque Steam pour Linux. Pour utiliser Steam sous Linux avec elle, placez `libsteam_api64.so` de la version Linux du jeu dans `~/.local/share/abyssal/steam`.

Les mods C# ont aussi besoin de l'environnement d'exécution .NET 8 et des assemblies d'Abyssal. Cette commande les compile et demande le SDK .NET 8 :

```bash
cargo xtask compat-build target/release/compat
```

## 🤝 Contribuer

Les contributions sont les bienvenues. Lisez [`CONTRIBUTING.md`](../../CONTRIBUTING.md) (prérequis, façon de travailler, vérifications, signaler un bug) et [`AGENTS.md`](../../AGENTS.md) (les règles, y compris les règles juridiques pour travailler avec l'original). Les rapports de bug doivent indiquer comment reproduire le problème.

## ⚖️ Avertissement

Abyssal est un projet de fans non officiel. Il n'est ni créé, ni approuvé, ni soutenu par FakeFish, Undertow Games ou Daedalic Entertainment. Barotrauma est une marque de ses propriétaires respectifs. Tout le contenu du jeu original appartient à ses propriétaires et n'est utilisé qu'à partir de l'installation de l'utilisateur.

## 📄 Licence

Abyssal est un logiciel libre : vous pouvez le redistribuer et/ou le modifier selon les termes de la GNU General Public License publiée par la Free Software Foundation, soit la version 3 de la licence, soit (à votre choix) toute version ultérieure. Voir `COPYING` (texte de https://www.gnu.org/licenses/gpl-3.0.txt). Seul le texte anglais de la licence fait foi.

À titre de permission supplémentaire, Abyssal peut être combiné avec le SDK Steamworks (voir [`LICENSE-EXCEPTIONS.md`](../../LICENSE-EXCEPTIONS.md)).

## 👥 Auteurs

Voir [`AUTHORS.md`](../../AUTHORS.md).

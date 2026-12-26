# Abyssal — Architecture

Abyssal is a from-scratch engine reimplementation, written in Rust, of the game
Barotrauma (by FakeFish / Undertow Games, published by Daedalic Entertainment).
It ships **no** original game code, assets, data or text: everything is loaded
at runtime from the user's own installed copy of the game.

Status: **plan**. Nothing described here is implemented yet; see `HANDOFF.md`
for the current state. Items marked *(ADR)* are decisions that still need an
Architecture Decision Record in `docs/adr/` before code depends on them.

---

## 1. Goals and non-goals

### Goals

1. **Behavioural parity** with the original game version we target
   (pinned: **1.15.41.0**, §1.1). Same content, same rules, same UI.
2. **Multithreading everywhere it pays off**: simulation systems run in
   parallel, asset loading and decoding are parallel, rendering command
   recording is parallel.
3. **GPU offload**: lighting, shadows, line-of-sight, water surface, particles,
   post-processing and sprite batching run on the GPU via **Vulkan**.
4. **Mod compatibility** with original content packages (XML mods, `filelist.xml`,
   overrides, variants, Workshop folder layout).
5. **All languages** of the original: game texts come from the install; our own
   strings (launcher, new settings, errors) are translated into the same set.
6. **Original UI**: layouts, styles, fonts and atlases are read from the
   original data (`Content/UI/*.xml`) and look the same.
7. A **launcher** with settings (install path, language, graphics, mods,
   diagnostics) that starts the game or a dedicated server.
8. Platforms: **Linux** (distributed only as `.AppImage`) and **Windows**, each for x86-64 and ARM64; **macOS** and
   **FreeBSD** are built too, but nobody has tried them yet.
9. **Code mods**: C# mods (the original's plugin system, Harmony patches) and
   Lua mods (LuaCs API) run through a compatibility layer (§7.4).
10. **Original saves work both ways**: Abyssal loads saves made by the original,
    and the original loads saves made by Abyssal (§6.2).
11. **Multiplayer with original clients**: an original client can join an Abyssal
    server, and an Abyssal client can join an original server, when both run the
    same game version (§12).
12. **Physics close to the original**: a Farseer/Box2D-2.x-style solver, not a
    different engine tuned to look similar (§8.5).

### Non-goals (for now)

- Cross-version play: compatibility is only with the exact pinned game version.
- Epic Online Services crossplay (the install we target uses Steam only).
- Consoles, mobile.
- Shipping or redistributing any original file.

### 1.1 Target version, and stepping to a new one

The target is `TARGET_GAME_VERSION` in `abyssal-core`; `SUPPORTED_GAME_VERSIONS` lists what can be
played with. Saves are stamped with the target. In multiplayer we name the version of the
installed game, because both sides need the same version and the same files.

A step to a new version: compare the reference source at both commits and the `Content/` of both
installs, correct specs, code and tests, change the constants, run every test against the new
install, and add a line here. The header of a spec names the version it was written from; it holds
for later versions unless this list says otherwise.

| Version | Reference commit | What changed for us |
|---|---|---|
| 1.15.40.0 | `0ff1b79` | first target |
| 1.15.41.0 | `acc7321` | bots inside a submarine look for a safe room (`ai-human.md` §14.4); `Content/` differs only in the version number, so the hash of the core package does too; the DLC (1.29.6.0) changes numbers and one event, in forms already supported |

---

## 2. Source of truth and porting model

Porting follows a ledger-driven model (inspired by the Horizon project):

```
 original data (install)  ─┐
 original source (GitHub,  ├─► spec / understanding ─► own Rust design ─► parity test vs original
  pinned tag, reference)   │                                  │
 decompiled binaries       ┘                                  ▼
  (interop only, §AGENTS)                              port ledger entry updated
```

- **Reference source**: the public `FakeFishGames/Barotrauma` repository,
  checked out at the tag matching the target game version, **outside** this
  repository (path in env `ABYSSAL_REFERENCE_SRC`). It is read as a behaviour
  reference only; see `AGENTS.md` §Legal for what that means.
- **Port ledger** (`ledger/*.toml`): one entry per original type/member that
  carries behaviour, with status, Rust location and parity test. Generated and
  kept in sync by `cargo xtask ledger sync`. Format in §12.
- **Parity harness** (`crates/abyssal-parity` + `tools/parity-probe`): runs the
  original game's logic on the developer machine, dumps results as JSON, and
  compares them with ours. Format in §11.
- **Version porting**: when the game updates, both the reference source and the
  install's `Content/` are compared between the versions (§1.1).

---

## 3. Process and thread model

One executable, `abyssal`, with subcommands:

| Command | What it does |
|---|---|
| `abyssal` / `abyssal launcher` | Launcher window (default) |
| `abyssal play [--sub X] [--save Y]` | Starts the game client directly |
| `abyssal server [--config F]` | Headless dedicated server (no GPU, no window) |
| `abyssal check-install` | Validates install + mods, prints a report (CI and support) |
| `abyssal parity ...` | Dev only: run parity comparisons |

The AppImage entry point runs `abyssal`, so the launcher, the game and the
dedicated server all ship in one AppImage.

### Threads in the client

```
┌──────────────┐  input events   ┌──────────────────────┐  RenderSnapshot  ┌────────────────────┐
│ Main thread  │ ──────────────► │ Simulation thread    │ ───────────────► │ Render thread      │
│ winit loop,  │                 │ fixed tick (60 Hz),  │  (triple buffer) │ Vulkan: build      │
│ window, OS   │ ◄────────────── │ ECS schedule runs    │                  │ frame graph, record│
│ integration  │  window cmds    │ systems in parallel  │                  │ cmd buffers in     │
└──────────────┘                 │ on the task pool     │                  │ parallel, submit,  │
                                 └─────────┬────────────┘                  │ present            │
                                           │ sound events                  └────────────────────┘
                                           ▼
 ┌──────────────────┐   ┌───────────────────────────┐   ┌───────────────────────────┐
 │ Audio thread     │   │ Asset workers (task pool) │   │ Network thread (tokio)    │
 │ cpal callback +  │   │ XML parse, PNG/OGG decode,│   │ Lidgren UDP + Steam P2P,  │
 │ mixer, DSP       │   │ GPU uploads via transfer  │   │ talks to sim via channels │
 └──────────────────┘   │ queue                     │   └───────────────────────────┘
                        └───────────────────────────┘
```

Rules:

- The **main thread** only pumps OS events (a winit requirement) and forwards
  them. It never blocks on simulation or GPU work.
- The **simulation** owns the ECS `World`. Nothing else mutates it. Systems are
  scheduled by `bevy_ecs` (used standalone) and run in parallel when their
  component access does not conflict. Data-parallel loops inside a system use
  `rayon` (e.g. per hull, per character, per power grid).
  One exception (`docs/adr/0021-round-flow-state-machine.md`): the next round is
  built by a background **round-build** job in a separate *staging* `World` that
  only that job touches; it is handed to the simulation by move and never shares
  state with the live `World`. Saves are captured on the simulation thread and
  written by a background **save-writer** job.
- The **round flow** (session state machine: menu, loading, running, transition,
  summary, game over, campaign end) runs on the thread that owns the live
  simulation (ADR 0021).
- Rendering never reads the `World`. At the end of each tick an **extract**
  step copies what is visible into a `RenderSnapshot`. Snapshots are exchanged
  through a triple buffer, so the sim and the renderer never wait for each
  other. Without a frame limit there are two signals beside it (`play/frames.rs`):
  the client begins a frame when the last one was taken, the renderer draws when
  a new one is there. After a tick the view reads the items on three threads of
  its own (`view/items`), not on the worker pool, where a picture being decoded
  could hold up a frame. On the same threads the sounds of a tick are made beside
  the particles (ADR 0031). The renderer interpolates between the last two snapshots.
- Cross-thread communication uses channels (`crossbeam-channel`) or the triple
  buffer. No shared `Mutex` on hot paths.
- The worker pool (`rayon`) uses **every logical core** by default (minimum 2);
  the count is configurable in the launcher. The main, client and render
  threads mostly wait (events, next update, vsync), so they do not need cores
  reserved for them. Everything heavy — content loading, texture and sound
  decoding, data-parallel systems, later parallel command recording — runs on
  this pool.

### Server

There is no window, renderer or audio. The simulation thread plus the network
thread are the same code as in the client: the simulation crate does not depend
on rendering.

---

## 4. Workspace layout

```
abyssal/
├── AGENTS.md  CLAUDE.md  HANDOFF.md  README.md  COPYING  LICENSE-EXCEPTIONS.md
├── Cargo.toml                 # workspace, shared lints and profiles
├── rust-toolchain.toml
├── crates/
│   ├── abyssal/               # bin: CLI entry, subcommands, thread orchestration
│   ├── abyssal-core/          # math, ids, time, logging (tracing), errors, task pool
│   ├── abyssal-platform/      # install discovery, user dirs, case-insensitive FS, Steam (opt)
│   ├── abyssal-xml/           # XML DOM, lenient attribute parsing, %ModDir%, overrides
│   ├── abyssal-formats/       # .sub, .save, config_player.xml, other binary/compressed formats
│   ├── abyssal-content/       # content packages, load order, prefab registries, variants
│   ├── abyssal-config/        # Abyssal's own settings (config.toml)
│   ├── abyssal-l10n/          # game infotexts + Fluent bundles for our own strings
│   ├── abyssal-assets/        # textures, sprites, sounds, fonts; async loading + caches
│   ├── abyssal-physics/       # physics wrapper, ragdolls, collision categories
│   ├── abyssal-sim/           # ECS world: hulls, gaps, structures, items, components,
│   │                          #   characters, afflictions, status effects, wiring/signals
│   ├── abyssal-ai/            # character AI, objectives, pathfinding, enemy/monster AI
│   ├── abyssal-world/         # level gen, caves/ruins/wrecks, campaign map, outposts,
│   │                          #   missions, event-set selection, economy, game session, round flow (ADR 0021);
│   │                          #   the event engine (actions, runner, manager) lives in
│   │                          #   abyssal-sim (events.md §16: actions need sim internals)
│   ├── abyssal-render/        # Vulkan renderer (wgpu, Vulkan backend), frame graph, passes, shaders
│   ├── abyssal-font/          # font slots, per-language font choice, FreeType atlases, wrapping
│   ├── abyssal-ui/            # GUI framework reproducing the original GUI + game screens
│   ├── abyssal-audio/         # mixer, spatial audio, muffling, music, voice (Opus)
│   ├── abyssal-video/         # WebM demuxing, VP8/VP9 + Opus decoding, playback clock (ADR 0022)
│   ├── abyssal-net/           # protocol, replication, server/client sessions
│   ├── abyssal-launcher/      # launcher window and settings
│   ├── abyssal-steam/         # Steamworks: auth tickets, P2P, Workshop, achievements
│   ├── abyssal-lua/           # interpreter for the scripts of mods (ADR 0035)
│   ├── abyssal-modding/       # mod hook registry, scripting stage, mod API (Rust side)
│   ├── abyssal-dotnet/        # hosts the .NET runtime (CoreCLR) for C# mods; on its own, the only `unsafe` for it
│   ├── abyssal-editor/        # documents of the editors and what can be done to them (ADR 0038, 0039)
│   ├── abyssal-web/           # reads files over HTTPS: pictures of the Workshop, the list of our releases
│   └── abyssal-parity/        # parity comparisons against original dumps
├── compat/                    # C# side for mods (GPL-3.0-or-later, `cargo xtask compat-build`): one project for
│                              #   each assembly mods name (ADR 0037, §7.4), tools/ApiUsage
├── mods/                      # Rust/WebAssembly mods: examples, template (phase 7)
├── shaders/                   # GLSL sources → SPIR-V at build time
├── i18n/                      # Fluent files for OUR strings, one folder per language
├── ledger/                    # port ledger (TOML)
├── tools/parity-probe/        # dev-only helper that runs original logic and dumps JSON
├── xtask/                     # cargo xtask: ledger, i18n check, licence check, licences, dist, compat-build, checks of the network
├── packaging/                 # desktop file and icons for the AppImage
└── docs/
    ├── ARCHITECTURE.md        # this file
    ├── adr/                   # architecture decision records
    └── specs/                 # behaviour notes written in our own words
```

### Dependency direction (no cycles, lower never depends on higher)

```
abyssal (bin)
 ├─ abyssal-launcher ─┐
 ├─ abyssal-ui ───────┼─► abyssal-render ─┐
 ├─ abyssal-audio     │                   │
 ├─ abyssal-net       │                   ├─► abyssal-assets ─► abyssal-content ─► abyssal-xml
 ├─ abyssal-world ─► abyssal-ai ─► abyssal-sim ─► abyssal-physics │         │
 │                                         │                      │         ├─► abyssal-formats
 │                                         └──────────────────────┘         └─► abyssal-l10n
 └────────────────────────────── all ─► abyssal-platform ─► abyssal-core
```

Also: `abyssal-net` → `abyssal-steam`, `abyssal-world`; `abyssal-modding` →
`abyssal-sim`, `abyssal-lua`, and `abyssal-net` for the messages of scripts (the network
itself only knows the trait `RoundScripts`, which the binary implements); `abyssal-dotnet` depends on no other crate of ours: the binary connects
it with `abyssal-modding` (trait `csharp::Dotnet`) when a C# mod is switched on. `abyssal-editor` → `abyssal-sim` (the loader's records, never a
running simulation), `abyssal-content`, `abyssal-formats`; the living character of the character editor is the binary's
(`abyssal-world::round::studio`). `abyssal-web` depends on no other crate of ours; the binary and the launcher use it. `abyssal-launcher` → `abyssal-audio`, only for the
names of the sound devices. `abyssal-video` → `abyssal-platform`;
it depends on neither `abyssal-audio` nor `abyssal-render` nor `abyssal-ui`: the binary
connects its audio blocks to the mixer, hands its pictures to `abyssal-render`'s
`video-yuv` pass as plane slices, and implements `abyssal-ui`'s `ScreenVideo` trait for the
screen logic (ADR 0022).

`abyssal-sim`, `abyssal-ai` and `abyssal-world` must never depend on
`abyssal-render`, `abyssal-audio` or `abyssal-ui`, because the dedicated server
links them without a GPU. Presentation data (sprites, sounds) is referenced by
**handles** that the client resolves.

---

## 5. Technology choices

| Area | Choice | Notes |
|---|---|---|
| Language | newest stable Rust, newest stable edition (2024 today) | `rust-toolchain.toml`: `channel = "stable"`; `rust-version` follows the current stable |
| ECS / scheduling | `bevy_ecs` standalone + `rayon` | parallel system scheduling; not the Bevy engine |
| Windowing / input | `winit`, `gilrs` (gamepads) | |
| Graphics API | Vulkan via `wgpu` 30 restricted to `Backends::VULKAN` (safe API) | no `unsafe` in renderer code; parallel recording with encoders/render bundles; `docs/adr/0001-vulkan-via-wgpu.md` |
| Shaders | WGSL, compiled by naga (pure Rust) | validated in unit tests; `docs/adr/0002-shaders-wgsl.md` |
| Physics | own `abyssal-physics`: Box2D-2.x-style sequential-impulse solver matching Farseer 3.5 | islands solved in parallel; see §8.5 |
| XML | `roxmltree` for parsing → own owned tree | needs case-insensitive names, overrides |
| Images | `image` / `png`, decoded on workers | BC7 compression at load *(later, optional)* |
| Audio | `cpal` + own mixer; `lewton`/`symphonia` for OGG; `opus-pure` for voice | low-pass muffling, reverb as in the original |
| Fonts / text | `swash` + `rustybuzz`, GPU glyph atlas | CJK, line breaking rules for JA/KO/ZH |
| Video | pure Rust: `matroska-demuxer`, `rusty_vp9` (chosen by the benchmark gate), `vp8-decoder`, `opus-pure`; YUV→RGB in a WGSL pass | intro videos, Home & Harbor ending, obsolete tutorial panel; `docs/adr/0022-video-playback.md`, `docs/specs/video-playback.md` |
| Networking | own Rust implementation of the Lidgren 2012 wire protocol (UDP) + Steam P2P | must interoperate with original clients/servers; see §12 |
| Code mods | Lua: `abyssal-lua`, our own; C#: .NET 8, started by `abyssal-dotnet` through CoreCLR's own interface; HarmonyX (MIT), MoonSharp (BSD-3) | loaded only when a code mod is enabled; see §7.4 |
| Localization | game: original `Content/Texts`; ours: `fluent-bundle` | |
| Launcher UI | `egui` 0.38 with `egui-winit` + `egui-wgpu` on our surface code | the launcher is our own UI, not the original's |
| Steam | the flat C interface through `libloading` in `abyssal-steam` (ADR 0019; no crate, no SDK); allowed by the Steamworks exception (`LICENSE-EXCEPTIONS.md`) | auth tickets and P2P are required for multiplayer with original clients; Workshop; DLC ownership |
| Errors / logs | `thiserror` (libs), `anyhow` (bin), `tracing` | |
| Serialization | `serde`, `toml` (our configs), `serde_json` (parity dumps) | |

---

## 6. Game install, user data, files

### 6.1 Install discovery (`abyssal-platform`)

The install is located in this order:
1. CLI flag `--game-dir`, then env `ABYSSAL_GAME_DIR`.
2. Path saved by the launcher in our config.
3. Steam libraries (`libraryfolders.vdf`; Linux: `~/.local/share/Steam`,
   `~/.steam/steam`, Flatpak path; Windows: registry `SteamPath`), app id **602960**,
   folder `steamapps/common/Barotrauma`.
4. Ask the user in the launcher.

Validation: `Barotrauma.dll` or `Barotrauma.exe` exists, `Content/ContentPackages/Vanilla.xml`
parses, and its `gameversion` is read and compared with the versions we support
(a warning, not a hard error, when the version differs).

The install is **read-only** for us. We never write into it.

### 6.2 User data

We read the original user data folder so that saves and Workshop mods carry over:

- Linux: `~/.local/share/Daedalic Entertainment GmbH/Barotrauma/`
- Windows: `%LocalAppData%\Daedalic Entertainment GmbH\Barotrauma\`
- Contents: `*.save`, `WorkshopMods/Installed/<id>/`, `temp/`.
- `LocalMods/` lives inside the install folder.

Our own config, logs and caches live in a separate folder (`directories` crate):
Linux `~/.config/abyssal`, `~/.local/share/abyssal`, `~/.cache/abyssal`; Windows
`%AppData%\abyssal`. Caches are safe to delete and rebuilt on use: `textures/`
(BC7 blocks, 1 GiB cap, least recently used dropped; ADR 0023), `sub-previews/`.

**Saves are shared with the original**, in the original's folder and format:

- Reading: the `.save` archive (gzip), the `gamesession.xml`, the campaign map,
  crew, inventories, the owned submarines (`.sub` inside the archive), and
  everything else the archive holds.
- Writing: produces a `.save` that the original loads without errors or
  differences. Elements and attributes that Abyssal does not understand yet are
  kept and written back unchanged (lossless round trip), so a save never loses
  data by passing through Abyssal.
- Saves record the `gameversion` and the content packages; loading a save made
  with a different mod set warns like the original does.
- Parity tests: (1) load original saves and compare the resulting world state
  with the probe's dump; (2) write a save with Abyssal and load it in the
  original through the probe without errors; (3) read→write with no changes must
  produce semantically identical XML.
- Before overwriting a save, Abyssal keeps a backup copy (the original does the
  same with `.bk` files).

### 6.3 Case-insensitive paths

Content and mods reference files with inconsistent case (they were authored on
Windows). On Linux every content path goes through a **case-insensitive
resolver** with a per-directory cache: exact match first, then a case-folded
lookup. A case mismatch is logged once as a warning, never as an error.

### 6.4 Formats observed in 1.15.40.0

| Format | Where | Notes |
|---|---|---|
| XML (UTF-8, often with BOM) | everything under `Content/` | element/attribute names compared case-insensitively |
| `.sub` | submarines, outposts, wrecks, ruins | gzip-compressed XML |
| `.save` | user data folder | gzip-compressed archive of files (game session XML + sub files) |
| `.png` | textures, atlases | |
| `.ogg` | sounds and music | ~1150 files |
| `.ttf`/`.otf` | fonts | including Noto for CJK |
| `.xnb` | `Content/Effects` | compiled MonoGame shaders. **Not used**: we write our own shaders that reproduce the effect |
| `.webm` | five videos (intros, unused `Ending.webm`, Home & Harbor ending) | VP8/VP9 + Opus, `docs/specs/video-playback.md` §2; the `.mp4` copies are unused |

---

## 7. Content system (`abyssal-xml`, `abyssal-content`)

### 7.1 Content packages

- The core package is `Content/ContentPackages/Vanilla.xml` (`corepackage="true"`).
- Mods are `filelist.xml` packages in `LocalMods/*/` and `WorkshopMods/Installed/*/`.
  DLC is a package in `DLC/<name>/filelist.xml`.
- A package is a list of typed file entries (`<Item file=…/>`, `<Character …/>`,
  `<Text …/>`, `<UIStyle …/>`, `<Submarine …/>`…, about 45 types in vanilla).
  Each type maps to a `ContentFile` kind with its own loader.
- `%ModDir%` (and `%ModDir:<name>%` for cross-mod references) is expanded at
  load time.
- Exactly one core package is active; regular packages are applied in the user's
  load order (saved by the launcher/mod manager in the same format the original uses).

### 7.2 Prefab registries

Each content kind loads into a typed registry (`ItemPrefab`, `CharacterPrefab`,
`AfflictionPrefab`, `TalentPrefab`, `MissionPrefab`, …). Registries support:

- **Overrides**: `<Override>` wrappers replace earlier prefabs with the same identifier.
- **Variants**: `variantof="<id>"` and `inherit` merge XML with a parent prefab
  before parsing. Merging happens on the XML tree, so the parser only sees the
  final element.
- **Load order**: the last package wins; conflicts are reported in the launcher.
- **Errors**: broken mod content never panics. Errors are collected per package
  and shown in the launcher and in the in-game console, as the original does.

Loading is parallel: files are parsed on the task pool, then registries are
filled in a deterministic order (package order, then file order), so results do
not depend on thread timing.

### 7.2.1 Content hashes

Multiplayer and saves identify content packages by hash. The hash of every
package must be computed exactly like the original computes it, or original
clients will refuse to join. This is covered by a parity test over vanilla, the
DLC and sample mods.

### 7.3 Typed parsing

Prefabs are parsed from XML into plain Rust structs. The original reads
attributes leniently (case-insensitive names, defaults, enum names in any case,
comma-separated vectors and colours). `abyssal-xml` provides one set of helper
parsers with the same leniency, and every helper has parity tests against the
original's behaviour.

### 7.4 Code mods: C# and Lua (`abyssal-modding`, `abyssal-dotnet`, `compat/`)

The original runs C# mods natively: since 1.x it ships HarmonyX, MonoMod and
Roslyn, loads plugin assemblies declared in a package's `PluginInfo.xml`
(`<MainAssemblyInfo assemblypath=… platforms=… targets=Client|Server/>`), and
can compile C# sources from mods. Lua mods use the community LuaCs API, which
exposes the game's C# types to Lua (MoonSharp) and lets scripts hook and patch
game methods. Both kinds of mod are written against the original's **C# API**.
Abyssal therefore provides one compatibility surface for both.

```
 mod.dll / mod .cs / mod .lua
          │  compiled against "Barotrauma" API
          ▼
 compat/  (our assemblies, under the names the mods
          │                 reference; same namespaces, types, signatures)
          │  thin proxies: objects hold entity ids, members call into Rust
          ▼
 abyssal-dotnet  (CoreCLR hosted in-process; function-pointer bridge,
          │        [UnmanagedCallersOnly] exports both ways)
          ▼
 abyssal-modding (hook registry, scripting stage) ─► ECS World
```

- **Facade**: `compat/src/Game` is our own C# code (GPL-3.0-or-later). It reproduces the
  public API shape that mods use (type and member names and signatures are
  interface facts needed for binary compatibility). Its member bodies forward to
  Rust. Coverage grows by demand: `cargo xtask mod-api-usage <mods dir>` scans
  mod assemblies and Lua scripts and ranks the most used API members, and the
  ranking drives what to implement first.
- **Harmony patches**: mods patch methods of the facade. A facade method that a
  mod patches becomes a **hook point**: on patch, the bridge tells
  `abyssal-modding`, and the Rust system that implements that behaviour calls
  into .NET at that point (prefix may skip the original, postfix sees the
  result). Only methods we mark as hookable can be patched; patching any other
  method is reported to the user as an unsupported patch, with the mod name.
- **Lua** (ADR 0035): runs in Rust, without .NET: the interpreter `abyssal-lua` and the LuaCs API in `abyssal-modding`
  (`docs/specs/lua-mods.md`). The diagram above is for C#; both languages use the same hook registry.
- **Threading**: mod code is single-threaded, like the original. Hooks run in
  an exclusive **scripting stage** of the tick (§8.2). A system whose behaviour
  has an active hook runs in serial mode for that tick; systems without hooks
  stay parallel. Mods never see the render or audio threads.
- **Runtime**: the .NET 8 runtime (MIT) is loaded only when an enabled package
  has code. Linux: bundled in the AppImage or a system `dotnet`; Windows:
  bundled. HarmonyX and MonoMod (MIT) are bundled for the facade.
- **Core budget for mods** (user request 2026-12-21): while at least one enabled package
  has code (C#, Lua or Rust/Wasm), the simulation thread, which runs the scripting
  stage, keeps a core to itself: the rayon worker pool and the background pools
  (texture encoder/prefetch, round building, save writing, audio decoding) get
  `cores − 1` threads (at least 1), the simulation thread asks the OS for a higher
  priority and the background pools for a lower one (a safe crate; failure to set
  them is ignored). Parallel sim stages still use all workers, since the scripting
  stage never overlaps them inside a tick; the reserved core keeps the
  serial parts of the tick (scripting, hooked systems running serially) from
  competing with render, audio and background threads. Results do not change: only
  thread counts and priorities do. Without code mods every core is used as before.
  Measured with a mod-heavy scene before it becomes the default (AGENTS.md §4).
- **Licence**: Barotrauma mods may be combined with Abyssal whatever their licence
  (the Barotrauma mods exception in `LICENSE-EXCEPTIONS.md`, ADR 0025); the facade
  itself stays GPL.
- **Security**: code mods run with full user rights, as in the original. The
  launcher shows which enabled mods contain code and asks once per mod version.
- **Limits** (stated honestly in the launcher): mods that reflect over private
  members of the original, or patch internals that have no hook point yet, will
  not work until the facade covers them.

### 7.5 Rust mods (Abyssal only, `abyssal-modding`)

Decided in `docs/adr/0007-rust-mods-webassembly.md`; how they run is in
`docs/adr/0036-how-rust-mods-run.md`, how one is written in `mods/README.md`. Mods written in Rust are
WebAssembly components run by wasmtime in a sandbox, through a versioned WIT
API (`abyssal:modding`) with the same hook points as C# and Lua, in the scripting
stage. Modules live in the package folder outside `filelist.xml`, so the
original still loads the package's other content. Modules that change synced
state need Abyssal on every machine; the protocol never changes. Built together
with the simulation's hook registry, in phase 7 (§18 roadmap; the user asked on
2026-12-21 to keep Rust mods in the plan). Licence: the Abyssal mods exception
(`LICENSE-EXCEPTIONS.md`, ADR 0025): mods may use any licence, and the mod SDK and
bindings built into them do not make them GPL.

Rust mods can use several cores (user decision 2026-12-21, ADR 0007 addendum). **Built**: `game.spread` shares
things among copies of the module (ADR 0036). **Not built yet**: besides single-threaded hooks, a module declares **mod systems** with their
stage and read/write access; the scheduler runs them in parallel with non-conflicting
engine and mod systems, parallel queries run the module's chunk function on a pool of
instances (one per worker), and world changes go through per-chunk command buffers
applied in list order, so results never depend on thread timing. Mods never create
threads; pure jobs run on the worker pool and return in submission order.

**Switched on by the player** (user decision 2026-12-22; the same for Lua and C# mods,
§7.4): the launcher lists the code mods it finds, with their language, and turns each one
on or off. A mod is **off by default**, also after it was
installed together with an enabled content package: the package's XML content loads, its
code does not run until the player allows it.

---

## 8. Simulation (`abyssal-sim`, `abyssal-physics`, `abyssal-ai`, `abyssal-world`)

### 8.1 ECS model

The original is object-oriented (`Item` with a list of `ItemComponent`s,
`Character`, `Hull`, `Gap`, `Structure`…). We do **not** mirror its classes. We
map the behaviour onto ECS:

- Entities: items, characters, limbs, hulls, gaps, structures, wires, projectiles.
- Item components (`Powered`, `Pump`, `Reactor`, `Door`, `Turret`, `Holdable`,
  `Wearable`, `ItemContainer`, signal components…) become ECS components, each
  with its own systems.
- `StatusEffect` and `PropertyConditional` (the data-driven rules engine used by
  almost all content) are compiled at load time into an internal representation
  that systems evaluate. This is the most important piece for mod compatibility.

### 8.2 Tick

- Fixed tick, 1/60 s; at most 0.25 s of backlog, the rest is dropped
  (`docs/specs/game-loop.md` §1). Rendering interpolates between the last two
  ticks.
- The order inside a tick is the original's (ADR 0011, `game-loop.md` §11):
  network apply and scripting pre-hooks → body correction smoothing → session,
  events, game mode, missions → level → characters in list order (health,
  control, AI decision) → delayed, then duration status effects → previous
  transform capture → map entities: hulls → structures → gaps (shuffled,
  throttled) → power solve → items in list order with synchronous signals →
  spawn/remove queue → animation, ragdolls, submarine bodies → physics step →
  post-step animation → network write (wall-clock rate), deferred work,
  scripting post-hooks, extract.
- Parallelism only where nothing shared is written: per-hull work touching one
  hull, independent power grids, physics islands, extraction. Results merge in
  the original's list order.

### 8.3 Determinism and identity

The original's multiplayer is server-authoritative with client-side prediction,
not lockstep. Bit-exact determinism of the whole simulation is not needed, but
network and save compatibility require these to match the original **exactly**:

- **Entity ids** (16-bit) — the order in which entities get ids when a sub,
  level, outpost or save is loaded, and how ids are reused.
- **RNG** — the original's random algorithms and seeding for level, cave,
  outpost, map, event and loot generation, and any synchronized random values.
- **Content order** — prefab order and the content hash (§7.2.1).
- Values that clients predict (character movement, item interactions) must stay
  close enough that original clients do not desync; checked with recorded
  multiplayer sessions (§12).

### 8.4 DLC

Home & Harbor ships C# plugin assemblies (`DLC/Home & Harbor/<OS>/net8.0/*.dll`)
next to its XML content. The XML loads like any package. The plugin behaviour is
reimplemented natively in Rust (understood from its public source,
`DLC/Home & Harbor/` in the reference repo, see `AGENTS.md`); running the DLC assemblies through the code
mod layer (§7.4) is the fallback while the native version is incomplete. The DLC
is enabled only if it is present in the install. Its ownership check
(`checksteamappownership`) is respected, never bypassed.

### 8.5 Physics (`abyssal-physics`)

The original uses Farseer Physics 3.5 (a C# port of Box2D 2.x, modified for the
game; source in the reference repo under `Libraries/`). To behave the same,
Abyssal has its **own** solver of the same family, not `rapier` or Box2D v3:

- Same model: rigid bodies, fixtures with collision categories and masks,
  polygon/circle/edge/chain shapes, broad phase with a dynamic tree, contact
  manifolds, sequential-impulse solver with warm starting, the same velocity and
  position iteration counts, joints used by ragdolls (revolute, weld, prismatic,
  distance, rope, mouse/fixed), CCD for bullets/projectiles, sleeping.
- Same units and constants (the original's display-to-sim scale, linear slop,
  max translation per step, …) taken from the reference and recorded in the ledger.
- **Parallelism**: Box2D-style islands are independent, so islands are solved
  on the task pool in parallel. Within an island, contact and joint order follow
  the original so results match the sequential solver. Broad-phase pair finding
  and narrow-phase manifolds are computed in parallel, then sorted into the
  original order.
- Parity tests: scripted scenes (falling boxes, ragdoll drop, sub hitting a
  wall, projectiles) stepped in both engines, comparing positions and velocities
  per step with tolerances.
- Farseer is licensed separately from the game (check the licence in the
  reference repo). It is read as a reference like everything else; its code is
  not copied.

---

## 9. Rendering (`abyssal-render`)

### 9.1 Vulkan setup

- `wgpu` with the Vulkan backend only; no `unsafe` in renderer code.

- Requirements are wgpu's Vulkan requirements; features we rely on (texture
  arrays, push constants, timestamps) are checked per adapter and shown in the launcher.
- wgpu's memory allocator. A dedicated transfer queue is used for uploads when
  the GPU has one.
- Textures: loaded when first drawn (static scene parts up front, the rest
  prefetched in the background), uploaded in chunks without keeping CPU copies,
  BC7 from Abyssal's cache when `compresstextures` is on (ADR 0023). GUI
  textures and font faces the interfaces use are loaded and rasterised in the
  background ahead of use; the GUI layout measures text without rasterising;
  `RUST_LOG=abyssal::hitch=info` reports slow frames by stage (ADR 0027).
- Validation layers on in debug builds.
- Frames in flight: 2 (configurable).

### 9.2 Frame graph

A small frame graph declares passes and their resources, then derives barriers
and the order automatically. Command buffers for independent passes are
recorded in parallel on worker threads (one command pool per thread per frame).

### 9.3 Passes (each reproduces an original visual)

| Pass | Where | Replaces in the original |
|---|---|---|
| Background, level walls, caves | GPU, instanced | CPU sprite batches |
| Sprite batching (structures, items, characters) | GPU, bindless, instanced, depth-sorted | SpriteBatch |
| Deformable sprites (limbs, monsters) | vertex shader | CPU deformation |
| **Lighting + shadows** | light map on the GPU; light-volume polygons on the CPU like the original, cached per light and rebuilt only on change, meshes rasterised on the GPU (ADR 0016) | CPU shadow mesh generation (the original's main CPU cost; recalculated every few frames there) |
| **Line of sight** | compute / fragment | CPU LOS polygons + `losshader` |
| Water surface and distortion | fragment, compute for the height field | `watershader` |
| Particles | **compute** simulation + instanced draw | CPU particles |
| Damage, blur, grain, post-process | fragment | `damageshader`, `blurshader`, `grainshader`, `postprocess` |
| UI | own batch, last pass | SpriteBatch |

The original's `.xnb` effects are used only as visual references, and our
shaders must look the same in screenshot comparisons.

### 9.4 Resolution independence

The UI uses the same scaling rules as the original (reference resolution and
UI scale settings). Window modes: windowed, borderless, fullscreen; VSync; FPS
cap. MSAA is not needed for 2D sprites.

---

## 10. UI (`abyssal-ui`)

- Reproduces the original GUI framework: anchored rectangles with pivots,
  relative/absolute offsets, min/max sizes, layout groups, list boxes, text
  blocks, buttons, scroll bars, drag-and-drop for inventories, tooltips.
- Styles come from `UIStyle` files (`Content/UI/style.xml` and others), and fonts
  and atlases from the install. Layouts defined in data (e.g. `MenuContent.xml`)
  are loaded from data. Layouts the original builds in code are reproduced using
  the reference source, and verified with screenshot comparisons.
- All game texts go through `abyssal-l10n` lookups with the original's
  fallback rules (missing key → English → key).
- Screens: main menu, settings, single-player campaign setup, server browser,
  lobby, in-game HUD (inventory, health, crew, chat, command), campaign map,
  stores/upgrades, editors (later).

---

## 11. Audio (`abyssal-audio`)

- `cpal` output stream; a mixer thread fills ring buffers.
- OGG decoding on workers. Short sounds are cached decoded; music streams.
- 2D spatialization with distance attenuation and a low-pass "muffle" filter when
  the listener and the source are in different hulls or underwater, as in the
  original (which uses no reverb or other effects, `docs/specs/audio.md` §7.6).
- Mixing currently runs inside the `cpal` callback on the audio thread; music is
  decoded by one streaming thread per track (`docs/adr/0009-audio-engine.md`).
- Voice chat (`docs/specs/net-voice.md`): a thread records, converts to 48 kHz and encodes
  (`voice-in`), another decodes, filters and feeds one stream per speaker to the mixer
  (`voice-out`). They exchange packets and knobs with the client thread through channels, once per
  frame; the crate knows neither the protocol nor the round.

---

## 12. Networking (`abyssal-net`)

**Requirement**: original clients and Abyssal clients play together on either
an original server or an Abyssal server, as long as everyone runs the same game
version (1.15.41.0) and the same content packages. This means Abyssal speaks the
original's protocol bit for bit; there is no protocol of our own.

### 12.1 Layers

```
 game messages   ── packet headers, entity events, position updates, chat, votes,
 (abyssal-net)      campaign sync, file transfer, voice ── bit-level read/write
        │
 Barotrauma      ── connection initiation, auth, content package list + hashes,
 connection layer   version check, disconnect reasons
        │
 transports      ── (a) Lidgren 2012 wire protocol over UDP (direct IP / dedicated)
                    (b) Steam P2P (SteamNetworkingSockets / Messages via abyssal-steam)
```

- **Bit streams**: the original packs fields at bit level (bools as 1 bit,
  ranged ints/floats with a given bit count, variable-length ints, strings).
  `abyssal-net` has a `ReadBits`/`WriteBits` stream with the same encodings and a
  derive macro so each message is declared once and used for both directions.
- **Lidgren transport**: own Rust implementation of the Lidgren.Network 2012 wire
  format: message types, reliable/unreliable/sequenced channels, acks, resends,
  fragmentation, MTU expansion, connect handshake, heartbeats. Lidgren is MIT
  licensed (verify in the reference repo), so close porting with attribution is
  allowed; record it in `THIRD_PARTY_NOTICES.md`.
- **Steam transport**: for Steam-hosted games and friends joining through
  Steam. It goes through whatever Steam library the install provides, loaded by
  file name without a genuine-Valve or emulator check (ADR 0019). On a genuine
  copy with the Steam client running, full P2P and friend joins work; with a
  Steam emulator, only what that emulator offers works (typically LAN lobbies and
  P2P between copies of the same emulator). When Steam P2P is unavailable, direct
  IP over the Lidgren transport is the fallback and needs no Steam.
- **Steam authentication**: original servers can validate a Steam auth ticket,
  and original clients send one. Abyssal creates and validates the ticket through
  the install's Steam library exactly as that library returns it — genuine or
  emulated (ADR 0019, phase-6 ADR) — and does not inspect whether the library is
  Valve's. With an emulator the ticket is the emulator's and is accepted by a
  server running a matching emulator. Abyssal never forges a ticket for genuine
  Steam and never turns off a server's own authentication; a server with
  `RequireAuthentication` off accepts connections with no ticket, which is how
  direct-IP play works without Steam.
- **Server listing**: published the same way the original publishes servers
  (Steam game server / lobby data with the same keys). The official master
  server browser needs genuine Steam, so on a genuine copy Abyssal servers appear
  in the original's browser and vice versa; with an emulator only direct-IP
  connections and the emulator's own LAN/lobby discovery are available.

### 12.2 Replication

- Server-authoritative, same as the original: the server writes per-entity
  state and event messages exactly in the original's format and order
  (each item component, character, hull, gap, structure, submarine has its own
  serializer). Each serializer is a ledger entry with a byte-level parity test.
- Client-side prediction and reconciliation follow the original's rules so an
  original server accepts an Abyssal client's inputs.
- Voice: Opus frames in the original's packet format (the original uses
  Concentus, a C# port of libopus; the bitstream is standard Opus).
- File transfer: subs, mods and campaign saves are sent the way the original
  sends them (needed for joining with missing mods/subs). A client plays with the
  server's packages in the server's order; the content is built anew for the session
  and again for the player's own selection afterwards. Downloaded mods are not trusted:
  limits, hash, no code (`docs/specs/net-mods.md`).
- Listen server: when a player hosts from the client, the original starts its
  dedicated server as a child process. Abyssal starts `abyssal server` the same
  way, so an Abyssal host can be joined by original clients.

### 12.3 Verification

- **Byte parity**: every message type has a test that serializes a known
  state and compares bytes with the original's serializer (via the probe).
- **Recorded sessions**: `abyssal-net` can record raw traffic (opt-in) from a
  session between original clients and an original server. Replaying it
  against Abyssal (as client or server) must parse every message without
  errors and produce the same world state.
- **Mixed sessions**: manual and scripted test matrix — original server +
  Abyssal client, Abyssal server + original client, mixed clients. The original
  runs under Wine/Proton on Linux.

### 12.4 Configuration

The dedicated server reads the original's server settings XML
(`serversettings.xml` and friends) so existing server configs work. Extra
abyssal-only settings live in `abyssal-server.toml`.

---

## 13. Localization (`abyssal-l10n`)

Two sources:

1. **Game texts** — loaded from the install (`<Text>` entries of the active
   packages, `Content/Texts/<Language>/*.xml`) and from mods. They are never
   copied into this repository.
2. **Our own strings** — launcher, new settings, errors, diagnostics — in
   `i18n/<lang>/*.ftl` (Fluent). English is the source language.

Supported languages = the UI languages of the original (1.15.41.0), i.e. the
text languages its Vanilla package loads: English, Russian, German, French,
Polish, Turkish, Japanese, Korean, Simplified Chinese, Traditional Chinese,
Brazilian Portuguese, Castilian Spanish, Latin American Spanish (13). The list
lives in `i18n/languages.toml`. `cargo xtask i18n-check` fails CI if a
key is missing in any of them. Machine-drafted translations are allowed only if
marked with a `# review` comment until a human checks them. Extra languages
provided by mods work automatically for game texts.

---

## 14. Launcher (`abyssal-launcher`)

The default window when `abyssal` starts. It is our own UI (`egui` on our Vulkan
backend, Phosphor icons, Noto Sans + Noto Sans CJK from the install) and is fully
translated. The UI language follows the system language unless the user picks
one (English if the system language is not supported). The launcher window is
sized relative to the monitor; the game window defaults to the monitor's size
(`width`/`height` = 0, like the original's "desktop size").

Look (`theme.rs`): the inside of a submarine compartment. One wall of pale green
enamel with dark lettering; the selected tab or line is a black engraved plate;
the only red thing is the key that starts the game, in the same place on every
tab; the Play tab has a window to dark water with the boat of the project's own
icon. Sections are a title over a rule and lines of a ledger: no cards, badges,
gradients, spinners or decorative icons (an icon only marks an error, a warning
or a good state). Plates and titles use Oswald, everything else Noto Sans, both
read from the install; what it does not give comes from the system's fonts
(`system_fonts.rs`), so a launcher that has not found the game can still say so. Tests in
`theme.rs` hold every text colour to a contrast of 4.5:1, and tests in `ui.rs`
lay out every tab at three window sizes in English, Russian and German and fail
when a text leaves its area.

Tabs:

| Tab | Settings / actions |
|---|---|
| **Play** | Start game, start dedicated server, continue last save, news/changelog of Abyssal |
| **Game install** | Detected path, browse, validation report, game version vs supported versions, DLC detected |
| **Mods** | Enable/disable packages, load order (drag and drop), conflicts, load errors per mod, open mod folder |
| **Graphics** | GPU selection (lists Vulkan devices), resolution, window mode, VSync, FPS cap, frames in flight, UI scale, lighting quality, particle limit, texture compression |
| **Performance** | Worker thread count, simulation thread priority, asset cache size, async loading on/off |
| **Audio** | Output device, volumes, voice chat device, VAD |
| **Language** | UI language (all supported), affects both the launcher and the game |
| **Diagnostics** | Open logs folder, copy system report, `check-install` output, enable Vulkan validation, crash reports |
| **About** | Version, licence (GPL-3.0-or-later), source link, disclaimer |

Settings are stored in `abyssal/config.toml`. Settings that also exist in the
original (language, key bindings, audio volumes) are imported once from
`config_player.xml` on first run.

Updates: the About tab has a button that asks GitHub for the newest release (`updates.rs`), never by itself;
a newer version is named with a link to its page. The AppImage embeds update information (zsync) for tools
such as AppImageUpdate.

---

## 15. Parity harness (`abyssal-parity`, `tools/parity-probe`)

- `tools/parity-probe` is a dev-only program that loads the original game
  assemblies from the user's install and runs one scenario (e.g. "load all
  content", "generate level with seed S", "apply affliction A for N ticks",
  "run power grid of sub X for N ticks"), then writes JSON. It is never shipped
  and never linked into Abyssal.
- `abyssal-parity` runs the same scenario in our engine and compares, with
  tolerances per field.
- Visual parity: screenshots of the same scene from both, compared with a
  perceptual diff threshold.
- Parity tests need the install, so they are `#[ignore]` by default and run with
  `cargo test -- --ignored` when `ABYSSAL_GAME_DIR` is set.
- The target install is a Windows build. On Linux the probe runs under
  Wine/Proton, or as a .NET 8 program that loads the managed assemblies directly
  when the scenario does not touch native Windows libraries (content loading,
  generation, serializers). `ABYSSAL_PROBE_RUNNER=dotnet|wine|proton` selects it.
- Multiplayer parity uses the original client and dedicated server under
  Wine/Proton (§12.3).

---

## 16. Port ledger

`ledger/<subsystem>.toml`, generated by `cargo xtask ledger sync` from the
reference source:

```toml
[[entry]]
original = "BarotraumaShared/SharedSource/Items/Components/Machines/Pump.cs::Pump.Update"
status   = "parity"        # todo | studying | implemented | parity | wontfix
rust     = "crates/abyssal-sim/src/items/pump.rs::pump_system"
parity   = ["pump_flow_basic", "pump_powered_off"]
notes    = ""
source   = "reference"     # reference | decompiled (+ reason) | data
```

The ledger is the single place to see what is done. Every change that ports
behaviour updates its entries.

---

## 17. Packaging

`cargo xtask dist <folder>` builds the program (`--profile dist`) and puts it together with what belongs to it: the licence, the
notices, the licences of every crate that is linked into it (`cargo xtask licences`), the libraries for C# mods
(`cargo xtask compat-build`, needs a .NET 8 SDK) and, where it is given one, a .NET 8 runtime. It refuses to make a package with a
file of the game or of Steam in it.

- **Linux**: only `.AppImage` (`--appimage <appimagetool>`), for x86-64 and ARM64, built on the oldest Ubuntu GitHub offers, because
  a program runs on systems as new as the one it was built on, not on older ones. The Vulkan loader, ALSA and zlib are the system's. A
  .NET 8 runtime is bundled, for an install of the Windows version has none for Linux. `packaging/linux/` holds the desktop entry
  and the icon theme folders; the windows carry its name (`abyssal`), so desktops find the icon. Icons up to 32 px are a crop of the
  picture without the gear ring. The one for x86-64 is built with a profile taken in the game (ADR 0024).
- **Windows**: a zip for x86-64 and ARM64, without an installer and without .NET: the install brings its own (ADR 0019). Visual C++'s
  library is linked into the program. For ARM64 the C parts are compiled with Clang, which can read libpng's assembly.
- **macOS** (ARM64, x86-64) and **FreeBSD** (x86-64): an archive with the program. They are built so that they keep building; nobody has
  run them. macOS has no Vulkan: there `wgpu` uses Metal. The programs are not signed.
- **Names** (user decision 2026-12-26): the version of the game, a dash, Abyssal's own version: `1.15.41.0-0.2.0`; the tag has a `v` before
  it. Both are in `Cargo.toml` (`game-version`, `version`). The launcher takes the release with the higher own version for the newer
  one, and between equal ones that for the newer game.
- `.github/workflows/release.yml` builds all of them. A tag `v*` makes a draft of a release with the packages and `SHA256SUMS`; it
  is published by hand, after the packages have been tried.
- No package contains an original file, and none bundles the Steamworks library: it is loaded from the game install at runtime.

---

## 18. Roadmap (phases)

| Phase | Result you can see |
|---|---|
| 0. Foundation | workspace, CI, `abyssal check-install` lists packages, mods, languages, counts of every prefab type; all vanilla XML loads with zero errors; content hashes match the original |
| 1. Launcher + renderer bootstrap | launcher with install detection and settings; Vulkan window draws a textured sprite; text rendering in all languages |
| 2. UI + main menu | main menu and settings screen look like the original, language switch works |
| 3. Submarine view | load any `.sub`, render structures, items, hulls, lighting, LOS, water; free camera; entity ids match the original |
| 4. Physics + core simulation | Farseer-compatible physics with parity scenes; characters, ragdolls, inventory, items and components, power, signals, water and gas, afflictions — "test sub" mode |
| 5. Levels, campaign, saves | level generation by seed (parity), missions, events, AI, outposts; original saves load, and saves written by Abyssal load in the original |
| 5a. Optimization pass | the simulation tick stays inside 16.7 ms in the heaviest rounds; graphics card timed per pass; memory and loading; same results and pixels as before (user decision 2026-12-22: before the DLC) |
| 5b. Home & Harbor | the DLC's plugin mechanics natively in single player (§8.4): outposts of the player, resources, technologies, dwellers, its items and event actions; its story can be played to the end (user decision 2026-12-22: before multiplayer) |
| 6. Multiplayer | bit stream + Lidgren transport, Steam auth and P2P, all serializers with byte parity; Abyssal client joins an original server, original client joins an Abyssal server; voice; server listing |
| 7. Code mods | .NET hosting, `Barotrauma.Compat` facade, hook points for Harmony patches, LuaCs-compatible Lua; top Workshop mods from the `mod-api-usage` ranking work; Abyssal-only Rust mods (WebAssembly components on wasmtime, versioned WIT API `abyssal:modding`, same hook points; ADR 0007, §7.5) with a template crate and an example mod |
| 8. Editors and extras | sub editor, character editor, Workshop browser/publishing |
| 9. Release | AppImage and Windows packages, performance passes, update channel; ARM64 builds for every platform, macOS and BSD builds (user, 2026-12-22) |

**Order inside phase 7** (user decision 2026-12-22):

1. Content mods without code: every popular one loads and plays.
2. One registry of hooks and commands, shared by all languages.
3. Lua (LuaCs-compatible) on top of it.
4. Rust mods (WebAssembly, §7.5) on top of it.
5. C# last, for a chosen list of popular mods, not as a promise of full compatibility.
   A mod that is not supported is named as such in the launcher.

Every code mod, whatever its language, has a switch in the launcher and is off by default
(§7.5).

Before step 3, scan the popular Workshop mods with `cargo xtask mod-api-usage`; the scan
decides the API coverage and the C# list.

Every phase ends with parity tests for what it delivered.

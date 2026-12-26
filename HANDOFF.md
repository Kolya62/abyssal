# HANDOFF

Read `AGENTS.md` first, then this file, then `docs/ARCHITECTURE.md`.
Update this file at the end of every session (rules in `AGENTS.md` §8). Finished things move to
[`docs/handoff-archive/`](docs/handoff-archive/README.md); marks such as `0-t` or `P6` below are entries there.

_Last updated: 2026-12-26._

---

## State

- **Phases 0 to 5 are done in code**: content and mods, launcher, menus and settings, submarine view, simulation, crew and enemy
  AI, the single-player campaign from its first screen to its end, tutorials' interface, saves in both directions.
- **The Home & Harbor DLC is done in code**; nobody has played it yet.
- **Optimization passes are done** (numbers: `docs/MEASUREMENTS.md`, ADR 0026, 0027, 0029 to 0031). The AppImage for x86-64 is built with PGO, the other packages are not (ADR 0024): for every release, after its version was raised, run the workflow `pgo.yml`, then `cargo xtask pgo train` here, and commit `packaging/pgo/`. GitHub had rustc 1.101.0 on 2026-12-26, this computer still 1.100.1.
- **Phase 6 (multiplayer) is done in code**, see below. **Phase 7 (code mods)** is done as far as the test mods need it: Lua (ADR 0035), Rust
  as WebAssembly (ADR 0036), C# (ADR 0019, 0037). Mods are found in our folder, the original's own folder and Steam's Workshop folder.
- **Phase 8 (editors)** is done but for the parts named in the specs' "Status": the submarine editor (ADR 0038), the character editor (ADR 0039), and
  popular mods of the Workshop in the Mods tab (`docs/specs/workshop-menu.md` §16; the list has been seen with the real Steam).
- **Phase 9 (release)**: 0.1.0, 1.15.41.0-0.2.0, 1.15.41.0-0.2.1, 1.15.41.0-0.2.2 and 1.15.41.0-0.2.3 (2026-12-26; the game's version first, then ours), with packages for Linux, Windows, macOS and FreeBSD. `cargo xtask dist` makes them,
  `.github/workflows/release.yml` builds them for a tag `v*` and drafts the release (ARCHITECTURE §17); it takes about 40 minutes. The
  launcher looks for a newer version when it is asked to. The AppImage has been tried here (launcher, game, menu); the Windows zip only under
  Wine: launcher window, and a server that loads the whole game. The game's window needs a monitor with a refresh rate there, which `Xvfb` has not
  (`winit` stops with an assertion), so the Windows game itself is unseen.
- **Steam achievements** are done in code (`docs/specs/achievements.md`), since 0.2.0: alone and on servers, with the
  numbers (kills, kilometres, hours in the editor, launches). `abyssal-sim` `sim/feats.rs` collects, `abyssal-world` `campaign/feats.rs` has the
  start and the end of a round, `abyssal-net` `server_session/honours.rs` tells the clients, `play/honours.rs` tells Steam. Read-only with the
  real Steam: the 76 names and the kinds of the numbers fit, and `discovercoldcaverns` was given on the user's account on 2026-12-26, with their word. Steam now starts with the game
  unless "Steam achievements" is off in the settings; **a game started for a check needs `[online] use_steam = false`**, or the launch counts.
  Checked: clippy, all ordinary tests, a campaign round in the game with Steam off, and of the tests that need the game those of traitors,
  new campaigns, the campaign's end and the settings page. The other network, world, simulation and interface tests with the game were not
  run through again (the user wants only the needed ones), also not before 0.2.0.
- Cheats in the console of a campaign need `enablecheats` now, as in the original; they mark the save and end achievements for the run.
- **Expansions** (user reports of 2026-12-26 on 0.2.0): Home & Harbor stands in the tab "Extra Content" with cover and switch, never among the
  mods, and the launcher has the game and its expansions apart (`settings-menu.md` §10, `play/dlc.rs`, `screens/dlc_page.rs`). Steam is asked
  whether the player has it; it may say no although the files are there, for they come with the game. An expansion that is enabled but not owned stays
  enabled: the user's decision ("Не выключай"), unlike the original. Tests never see the library in `~/.local/share/abyssal/steam` (`play/steam.rs`, `own_folder`).
- **The mouse** (user report of 2026-12-26: no cursor in the submarine editor; not in 0.2.1). The system's cursor is hidden, so whoever draws a
  frame draws ours last: both editors do it in `editor/stage.rs` `picture`. A new interface must learn where the mouse rests
  (`InputQueue::pointer`); in a round it does whenever a menu opens or closes (`viewer.rs`, `menus`). `Ui::mouse_problems` (part of
  `text_problems`, so of every layout test) finds controls that a click cannot reach; a part that opens over its page is marked with
  `set_own_page`. Neighbours that hang directly on the canvas count as windows and are not compared.
- **"The turret's crosshair stays after leaving the periscope"** (user report of 2026-12-26, on Astraveil; not in 0.2.3). The crosshair and the
  eye of the line of sight followed the turret's user, and there circuits send the turrets signals in the name of whoever used them. Both now
  follow the turret whose HUD is shown (`TurretViews::aim`), as in the original.
- **"The remote control of Astraveil's shuttle does not work, the camera does not follow it"** (user report of 2026-12-26; not in 0.2.3). The
  shuttle flew, but the view stayed at the console: we looked for what a controller aims at along its wires only, the original at all the aim
  signal has reached, by radio too (`controller.rs` `reached_target`, `signals.md` §8.2). Tried in the game: out of the hangar and back at the console.
- **Plugins of the game's own system** (user reports of 2026-12-26: "the C# code of Astraveil does not work", then "the C# code of other modded
  submarines is to work too, universally"; not in 0.2.3). `docs/specs/plugins.md`, ADR 0040. Plugins (`PluginInfo`) run like LuaCs' libraries, with the same
  switch in the launcher; one built for Windows alone runs everywhere. Item components of plugins are real components (`abyssal-sim`
  `sim/mod_components.rs`: turn, signals, use, select, pick, equip, break, removal, state in saves), with power, bodies of their own
  (`sim/mod_bodies.rs`), the level (`sim/level_map.rs`), submarines, orders, chat, windows and drawing (`view/mod_hud.rs`, `csharp/drawing.rs`).
  Astraveil runs without an error. Seen in the game: its navigation map, the button and the page of its settings in the pause menu, Escape. Tried in a round
  without a screen: a click on the map plans a way, the leap engine then moves the submarine; the shield makes its body and draws charge from the
  supercapacitor (only in the second and the third "OC mode": the submarine's own circuit keeps it off in the first one, by its author's design). **Not tried: whether the
  shield stops shots, and the homing missiles.**
  Tests that need .NET: `own_plugin_install` (our own plugin, `compat/tests/OwnPlugin`) and `plugins_install` (all installed ones).
  What a mod still lacks: `compat/tools/ApiUsage <dll> --against <compat folder>`; it also finds classes that have to be structures.
  **Not there yet**: events of components between server and clients, `AddItemComponentToItem`, status effects, event actions, content types and
  objectives of plugins (asking for them is answered with a warning), a page for their settings, `GUICustomComponent` and `Sprite`. Patches reach
  only the methods in `scripting::METHODS`. The game's own components are there for mods (`compat/src/Game/GameComponents.cs`) with the properties
  content can set; what machines do while they run stands in `Components.cs`, as far as it has been asked for.
- **"With mods the game lags wildly"** (user report of 2026-12-26, 0.2.2 with Neurotrauma CS, Real Sonar, LuaCs, Barotraumatic, Dynamic Europa and
  Astraveil on). Found with a copy of their save: a tick took 10 ms with the code of mods and 4 without, for some seconds 19, and a game whose
  ticks take longer than 16.7 ms makes up to 14 of them for one picture. It was our bridge to C#, not the mods: `Controller.Update` was patched
  for all 53 chairs and consoles instead of the few in use, after each of 133 calls every item was looked through, and news of items copied
  their tags. Now on a level the code of these mods costs next to nothing. `RUST_LOG=abyssal::pace=debug` lists the calls (`abyssal-modding/src/pace.rs`).
- **"The submarine editor lags when the mouse is over an object"** (user report of 2026-12-26). Every change of what is lit up made a new scene, and the
  renderer read all its textures from the disk again; the same for every step of dragging something. A new scene now keeps what is loaded
  (`texture_slots.rs` `carried`): Humpback, 1280×720: reading all of them about 340 ms, a frame with the mouse moving over things now 3 ms.
- **Cut off buttons in the campaign's settings** (user report of 2026-12-26, with a picture): the rows kept the width they had before the scroll bar
  came (`campaign_settings.rs` `settle`).
- **"The game does not see the submarine Astraveil"** (user report of 2026-12-26, with 0.2.2). Not a fault of the lists: the mod was downloaded
  but not enabled, and with it enabled the submarine is there (9000; struck through with the medium balance of 8500, as in the original). What
  misled: the launcher's Mods tab shows every accepted mod with a green mark and "OK", says nothing of one that is off, and has only a switch
  for a mod's code; mods are enabled in the game's own Mods menu alone. Open: let the launcher switch mods on and off, or at least say so.
- **Open, seen 2026-12-26**: Steam's Workshop downloads are not found where the original has never run (no user data folder): `discover` looks
  for them only when it is given that folder.
- **Open, seen 2026-12-26**: the regex component (`sim/signals/logic.rs`) matches only literal expressions; submarines whose circuits use real
  ones do not work as in the original. The engine for .NET's dialect is still to be chosen (`signal-components.md` §16, needs an ADR).
- **The launcher's Audio tab** (user report of 2026-12-26: it still said that the choice of devices comes with the audio engine) has the real
  choice of output device and microphone, with a button that looks for them again (`app.rs` `SoundDevices`, `ui.rs` `device`). Not in 0.2.1.
- The launcher's Play tab starts and stops the dedicated server (`crates/abyssal-launcher/src/server.rs`); the server ends with the launcher.
- Much has been accepted by tests and test pictures only: see "To see in the game window".

### How to run

```bash
cargo run --release -p abyssal                          # launcher (default)
cargo run --release -p abyssal -- play                  # the game; F3 opens the console, `help` lists commands
cargo run --release -p abyssal -- play --sub Humpback --reactor-on        # test mode; --dev adds debug keys
cargo run --release -p abyssal -- play --screenshot out.png --config <file> --click 262,224 --step wait:20 --step key:l
cargo run --release -p abyssal -- check-install --mods-dir ~/src/abyssal-test-mods
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cargo xtask i18n-check && cargo xtask license-check
ABYSSAL_GAME_DIR="<install>" ABYSSAL_TEST_MODS_DIR=~/src/abyssal-test-mods cargo test --workspace -- --ignored
```

The debug keys of `play --dev` and more examples are in the archive (`phases-0-4.md`, "State").

## Phase 6 (multiplayer): done in code, 2026-12-26

Original clients on an Abyssal server and Abyssal clients on an original server play sandbox, missions, campaign and PvP together;
Steam's relay, tickets, lobbies and lists of servers are there. Decisions: ADR 0032 (crates, transports, emulator), ADR 0033 ("As
built": codecs, comparison instead of calls, roles, host thread), ADR 0034 (campaign). What was seen working, and with whom:
[`phase-6.md`](docs/handoff-archive/phase-6.md).

```bash
abyssal play                                   # Host Server / Server list in the main menu
abyssal play --skip-intro --join 127.0.0.1:27015
abyssal server --port 27015 --name "Test" --sub Dugong --max-players 8 [--start-when-ready]
cargo xtask net-play --server 127.0.0.1:27015 --name X --seconds 48   # headless player, compares and reports
cargo xtask net-relay / net-decode / net-round --round N              # record, read and rebuild a real session
ABYSSAL_GAME_DIR=… cargo test -p abyssal-net --test session_round_install -- --ignored --nocapture
```

**Open in what is there**: buying from a Home & Harbor catalog as a client; swappable prostheses; cursors of
others in the circuit box window; `HighlightAction` is not told; nobody has looked at the circuit box window and the voice
icons in the running game; `xtask net-play` does not compare packages, so it fails the level
check on a server with mods; a server ended with Ctrl+C leaves its packed mods behind (`<data>/server/packed-mods-*`, removed by a
later start once a day old).

**Steam** (`net-steam.md`, `abyssal-steam`; all `unsafe` of it is in `src/flat/`): connections over the relay, tickets, bans, rights and
campaign characters by account, lobbies, both lists of servers, the switch "use Steam". Tested with a stand-in; with the user's real
Steam (`xtask steam-check`) starting, a ticket, the search and the end were seen on 2026-12-26. Not seen: joining over the relay, tickets
checked by a server, our own entries (public: ask first). Not built: friends window, presence, invitations, `+connect_lobby`,
extra filters. Two decisions are with the user: a server that wants accounts lets everybody in while Steam does not
run (the original nobody), and a hosting player's UDP port stays open beside the relay (the original has only the relay); both stay
like this unless the user says otherwise.

**Open in the campaign**: the button for a new character in the tab menu during a round; the camera's last look at the submarine
at a round's end on clients; outside campaigns nobody gets their old character back after reconnecting; nobody comes back with a
diving suit in water; what is answered in the question after death reaches the settings file only with the next change in the
lobby. Seen in our own
window (2026-12-25): setting up a campaign, its introduction, the outpost, wallets and salaries, the ready check, the map, travelling,
the summary with reputations, the lobby with the kept character. Nobody has seen there: stores, hiring and the clinic online, the
question after death with its music, the end scene. Not
tried: an original client whose character dies on our server, a campaign saved by our server and loaded by the original's, ironman
and giving up a character on an original server.

**Open in PvP**: a turret perk for a submarine without a mount does not look in what is docked to it, as the original does; `ExtraCargo`
is not delivered in the first round of a campaign; seen in our own window: teams, the page of perks, the score, both crews; no
original client has fought on our server (it would hear of exchanged turrets with ids around 65000).

**Not tried with an original client on our server**: dying and coming back, buying, being a traitor or accusing one, bans, a PvP
fight; nobody has listened to the voice.

**Versions** (2026-12-26): the target is 1.15.41.0 (`docs/ARCHITECTURE.md` §1.1 says what changed); 1.15.40.0 is played too, each
with players of the same version. The user has the licensed game, Windows version 1.15.41.0 under Proton in
`~/.local/share/Steam/steamapps/common/Barotrauma`. Steam checks with their account are allowed, publications are not (server entry,
lobby, invitations, achievements: ask each time). On Linux Abyssal needs `libsteam_api64.so`, which the Windows version does not have;
a copy of the Linux version with it is in `~/.cache/abyssal-parity/linuxgame`; it also lies in `~/.local/share/abyssal/steam` now, so that Steam
works with the Windows version too. All recordings of the original are of 1.15.40.0.

**Checked on 1.15.41.0** (2026-12-26): clippy, the unit tests, the 15 suites of multiplayer rounds and the tests that need the game, without
a failure; only `multiplayer_saves_install` (needs `ABYSSAL_MP_SAVE_DIR`) was not run again on this version, it passed on 1.15.40.0.

**Gotchas**
- The original client can be driven without the user's screen: `Xvfb :77`, `PROTON_USE_WINED3D=1` (Vulkan does not work there),
  `umu-run Barotrauma.exe -connect <name> 127.0.0.1:<port> -username X -skipintro` (`-connect` must come first), then one key
  press for "press any key". The user has allowed these runs (2026-12-25).
- Events must be told in the order in which the original can use them: characters, containers, contents. Ours forgives more.
- An event whose entity has no layout is sent empty without a word; things that are neither item nor character (the respawn
  manager) need a key of their own in `server_watch.rs`.
- One original server for tests runs from `~/.cache/abyssal-parity/bsrv` via `umu-run` (how: "How the capture was run" in
  [`phase-6-foundation.md`](docs/handoff-archive/phase-6-foundation.md));
  recordings lie beside it and are never committed.
- **Memory is shared with another session of the user**: one heavy command at a time, `systemd-run --user --scope -p
  MemoryMax=5G … choom -n 900`, wait for 5 GB available. The machine has killed the app once.
- `net_role` Client makes nothing by itself: `spawn_*` refuses without an id from the server (`NotTold`); tests let the client
  do what the server would have told by switching the role to `Alone` for the call.
- A player's character is frozen on the server until the first input arrives, so a client sends inputs from the start.
- Nobody respawns in the first minute of a round; a late joiner gets a character through the same rule.
- Order prefabs and conversations come with `CrewContent` now; a simulation built without `set_crew_content` has no orders.
- `now` is monotonic seconds and never exactly 0 (the reliable channel takes 0 for "not sent").

## Decisions made with the user

| Decision | Value |
|---|---|
| Project name | Abyssal (crates, binary and paths stay `abyssal`) |
| Licence | GPL-3.0-or-later + Steamworks exception (`COPYING` downloaded from gnu.org); header in every source file |
| Porting model | like the Horizon project (Minecraft in Rust): read the original as a reference, write our own implementation, port ledger, parity tests against the original |
| Submarine view start | `play --sub` spawns the test-mode crew (captain, engineer, mechanic) and controls the captain, like the original's editor test (`character-info.md`, 2026-12-20); H stays as `spawn human` |
| Circuit box (`circuit-box.md` §17) | "Filter" label gets an Abyssal i18n key in all languages; a wire that the full wire container (320) cannot take is not created (2026-12-20) |
| Camera (`camera.md`) | no wheel zoom while controlling a character (free camera only via a `freecam` equivalent; the viewer's debug toggle behind a dev flag); a non-positive `camerashakerange` = no shake; shake toggle console-only (2026-12-20) |
| Level-less view (ADR 0017) | random vanilla biome per run as in the original's test mode, `--biome <id>` to fix it (2026-12-20) |
| Initial supplies (`initial-supplies.md` §16) | `play --sub` runs the placer by default (non-campaign rules, like the test mode), `--no-supplies`, `--supplies-seed <n>`, `--supplies=campaign`; the outpost seed stays language-dependent (2026-12-20) |
| Loading screen readout strings (`loading-screen.md` D1) | the five original strings are read at runtime from the player's `Barotrauma.dll` `#US` heap by SHA-256 hash, never stored in the repo; fallback random characters (ADR 0018, 2026-12-20) |
| Windows build, .NET and Steam API | one `abyssal.exe` (static CRT); C# mods use the install's .NET runtime via its `hostfxr`, Steam uses the install's `steam_api64.dll`/`libsteam_api.so` found by file name (no hash list); loaded as-is without Authenticode or emulator checks — Steam emulators are accepted (ADR 0019, updated 2026-12-20) |
| Ropes in multiplayer (`ropes.md` decisions) | clients play the snap sound when the event flips the flag, and reset the snap timer on the event (fixes of the original's client bugs, no protocol change; phase 6) (2026-12-21) |
| Contributions (`CONTRIBUTING.md`) | DCO sign-off (`git commit -s`) required on every commit (no legal-copy requirement, user 2026-12-21); AGENTS.md legal rules; bug reports must include steps to reproduce (issue forms in `.github/`) (2026-12-21) |
| Info tab menu (`tab-menu.md` D1–D4) | no health line; no Reputation tab in `play --sub`; talents area from game data, all locked; sub preview click does nothing (2026-12-21, recommended options under the user's standing instruction) |
| Debug key H (`crew-and-orders.md`) | spawns a human at the cursor and adds it to the crew, no control switch; switch with the crew list / Z / X (2026-12-20) |
| Objectives HUD in `play --sub` (`objectives-hud.md`) | empty as in the original; implemented now, tested with console `objective add|complete|fail|remove <id>` (2026-12-20) |
| CPU target | **x86-64-v2** for every x86-64 build (user decision 2026-12-21, replaces "baseline x86-64"; no v3 because FMA would change float results), `.cargo/config.toml`, ADR 0024 |
| Performance pass (phase 9, user decision 2026-12-20) | deferred to phase 9 "Release": PGO, mimalloc, fat LTO for release builds, FPS/frame-time counter + Tracy first; free CPU texture copies after upload, atlases/one vertex buffer, load only needed textures, incremental light/shadow updates (later on GPU), deterministic parallel sim (islands, subs, particles, pathfinding), no per-frame allocations; BC7 texture compression allowed by the user (2026-12-20): on by default with a setting to turn it off; textures encoded once and cached in Abyssal's own cache folder (never in the install), encoder crate must be GPL-compatible (e.g. MIT). Nothing that changes the image. Target CPU: x86-64-v2 since 2026-12-21 (see the CPU target row). |
| More platforms (phase 9, user 2026-12-22) | ARM64 builds for all platforms, macOS and BSD builds. To settle then: macOS renders through Metal (check every shader and wgpu feature we use); on ARM64 the simulation's float results must equal x86-64's (parity tests, multiplayer); C# mods and Steam load libraries from the install, which exist only for x86-64 Linux and Windows (macOS: check), so they may be missing elsewhere; BSD: sound, windowing and .NET. Without real devices such builds are only compiled, not tried in the game. An ADR when the work starts |
| Debug console (`debug-console.md` §18) | viewer debug keys only behind `--dev` and mapped to console commands; own commands prefixed `abyssal.`; own English help, verbatim short status/error lines, no cosmetic original bugs; ERROR opens the console and pauses SP, WARN yellow, DEBUG/TRACE only with `verboselogging`; debug-build commands only behind `--dev`; Steam cloud/analytics/translation tools and the achievement commands not implemented; console log file per the original's settings (2026-12-20) |
| Decompilation | allowed for interoperability when the info is not in the public source (user is in Sweden; EU Directive 2009/24/EC art. 6). See `AGENTS.md` §2.1 |
| Copying original code / line-by-line translation | forbidden (`AGENTS.md` §2.2) |
| Renderer | Vulkan via `wgpu` 30, Vulkan backend only (vulkano rejected: its draw calls are `unsafe`) |
| Launcher look | icons (Phosphor), cards, dark theme; language from the system; sizes from the monitor |
| Settings | match the original's settings (names, defaults, ranges, labels from game texts) |
| Language | follows the system language unless chosen; English if unsupported |
| Commits | only when the user asks; after a commit, HANDOFF.md must allow a context compaction |
| Main technical goals | multithreading and GPU usage |
| Platforms | Linux (AppImage only) and Windows |
| Mods | content packages, **C# mods** (vanilla `PluginInfo.xml` plugins, Harmony patches) and **Lua mods** (LuaCs API) — via a .NET compat facade (`docs/ARCHITECTURE.md` §7.4) |
| Saves | original saves must work **both ways** (Abyssal reads and writes the original format) |
| Multiplayer | must work **with original clients** and original servers, same game version (original protocol: Lidgren UDP + Steam P2P, Steam auth) |
| Physics | as close to the original as possible: own Farseer/Box2D-2.x-style solver, parallel by island |
| Repository | public: https://github.com/Kolya62/abyssal (`origin`) |
| Wine / Proton | available on the user's machine (for running the original in parity tests) |
| Languages | all UI languages of the original (13, `i18n/languages.toml`) |
| UI | same as the original |
| Launcher | yes, with settings (`docs/ARCHITECTURE.md` §14) |
| Repo language | English for code, comments and docs; talk to the user in Russian |
| Rust | always the newest stable toolchain and edition (`channel = "stable"`, edition 2024 today, `rust-version` = current stable) |
| Steamworks | the licence grants an additional permission to combine with the Steamworks SDK (`LICENSE-EXCEPTIONS.md`) |
| `unsafe` | avoid; only where no safe alternative exists, isolated (`AGENTS.md` §3) |
| Spec first | every ported behaviour gets a spec in `docs/specs/` before code (`AGENTS.md` §8.1) |
| Sub editor | built into the game, stays in phase 8 as planned (asked 2026-12-20; a basic editor right after phase 3 was offered and declined) |
| Broken mods | refused as a whole like the original by default; a lenient mode may exist |
| Night of 2026-12-20 | the user let Claude work alone and decide; decisions below were made then |
| Phase 4 decisions (night of 2026-12-20) | tick order = the original's (ADR 0011); physics = Box2D 2.3.1 port + Farseer differences (ADR 0012); submarine forces off in the level-less view; items outside hulls move to world space only with levels |
| Inventory swap leftovers (2026-12-20) | leftovers of a whole-stack swap go back to their source slot with a log line instead of vanishing (`inventory.md` §19.1 D1) |
| Status effects (2026-12-20) | broken spawn counts abort the application like the original + load warning (D1); `ReachCursor` unsupported with a log line (D2); `SteamTimelineEvent` ignored until a Steam layer exists (D3) (`status-effects.md` §19) |
| Sprite-tag files (2026-12-20) | when several tagged texture files match, sort by file name case-insensitively and take the first (`character-rendering.md` §19 D1) |
| Sub-pixel water (2026-12-20) | water thinner than one screen pixel is drawn as air (removes floor flicker; `world-rendering.md` §15) |
| Phase 3 decisions (ADR 0010) | level-less view uses the default biome colours (no random biome); light shadows recomputed on the GPU without the original's 5-per-frame budget; match the Windows build where builds differ; sub editor lighting off by default; deterministic draw-order tie-break (texture index by first use); switched-on lights drawn as powered in the view |

## Environment

- OS: CachyOS (Arch-based) Linux, shell fish. `rustc 1.100.1`, `cargo` in `/usr/bin`.
- Machine-specific paths (project folder, game install, how to launch the game for the
  user) are in `LOCAL.md` in the repository root. It is not committed (`.gitignore`):
  read it before running anything that needs the install.
- **Game install**: the licensed **1.15.41.0** (see "Versions" above), with the Home & Harbor DLC. Use it as `ABYSSAL_GAME_DIR`.
  An older Windows build, 1.15.40.0, is where `LOCAL.md` says.
- Original user data folder (saves, Workshop mods):
  `~/.local/share/Daedalic Entertainment GmbH/Barotrauma/` — contains one save
  and an empty `WorkshopMods/Installed`.
- Test mods (outside the repo, never commit them): `~/src/abyssal-test-mods/`
  — DynamicEuropa (Workshop 2532991202), downloaded with
  `steamcmd +login anonymous +workshop_download_item 602960 <id>` (anonymous
  Workshop downloads work for this game). steamcmd is in `~/src/steamcmd` with a home folder
  of its own (`HOME=~/src/steamcmd/home`). After moving a mod out of its `items` folder delete `appworkshop_602960.acf` there, or
  the next download fails with "Failure".
- Reference source: `~/src/barotrauma-reference`, commit `acc7321` = 1.15.41.0 (before: `0ff1b79` = 1.15.40.0). The repo has no tags for
  them, so pin by commit. → `ABYSSAL_REFERENCE_SRC`.

## Facts found in the install (1.15.40.0, still true for 1.15.41.0)

- `Content/ContentPackages/Vanilla.xml`: core package, ~45 content file types
  (`Item`, `Character`, `Text`, `UIStyle`, `OutpostModule`, `Submarine`, …).
- `.sub` and `.save` are gzip-compressed (sub = XML, save = archive of files).
- XML files start with a UTF-8 BOM. Boolean attributes appear as `true`, `True`
  and `False`: parsing must be case-insensitive.
- Mod features used by vanilla itself: `variantof=` (26 files), `inherit=`
  (15 files), `<Override>` (21 files).
- Shaders are compiled MonoGame `.xnb` (`Content/Effects`): not usable, we write
  our own.
- UI languages (loaded by Vanilla.xml): English, Russian, German, French, Polish,
  Turkish, Japanese, Korean, Simplified Chinese, Traditional Chinese, Brazilian
  Portuguese, Castilian Spanish, Latin American Spanish. `FinnishVanilla.xml`
  ships but is not referenced. `Data/languageoptions.xml` is the *server*
  language list, not the UI list.
- DLC `DLC/Home & Harbor/filelist.xml` has `checksteamappownership="true"`
  (app id 3714450) and C# plugin assemblies per OS (`PluginInfo.xml`).
- Game Steam app id: 602960.

## Next steps

1. **The user plays**: phase 5, the DLC, multiplayer and the editors in the window (list below). Every report goes into this file at once.
2. **The original opens our files**: a submarine saved by our editor, and a copy of a species, in the original's own editors
   (`docs/specs/sub-editor/README.md` and `docs/specs/character-editor/README.md`, "Status"). Nobody has done it yet.
3. **What the editors do not have yet**, in the order in which it hurts: opening containers and circuit boxes in the submarine editor; the wizard
   for a new character, handles for animations, saving a ragdoll or an animation under another name in the character editor.
4. **Code mods**: the limits are in "Known limits" of `lua-mods.md` and `csharp-mods.md`; Enhanced Immersion wants hooks on the camera; Soundproof
   Walls 2.0 needs a decision of the user (below).
5. **Steam**: friends, invitations, publishing, the timeline.
6. **Packages** for macOS, FreeBSD and ARM64 are built by GitHub and tried by nobody; the Windows one needs a try on a real Windows.

What phases 7 to 9 were and how they came about: [`phases-7-9.md`](docs/handoff-archive/phases-7-9.md).

### Open points

Collected on 2026-12-25 from the old handoff. `[code: …]`: confirmed in the code or spec named there that it is still missing.
`[unchecked]`: taken over as it was written, not looked up. The mark in brackets at the end is the entry in the archive.

**Simulation**
- a shuttle inside a shuttle keeps its place in the file; attach limits missing (no vanilla item uses them) [unchecked] (6b)
- paint lies under sprites of depth 0.8 to 1 (deviation) [unchecked] (7a)
- `triggerPets` missing [code: no hit] (7a)
- flying rounds pass cave crystals. Level objects with wall damage have no solid body [code: `level-objects.md` 1109] (7d)
- pins of `AutoOperate` turrets; non-human shooters aim like humans; interface elements linked to a property [unchecked; second also in `ai-enemy.md` 2194 ff.] (7d)
- `OnUse` of motion sensors (`clown.xml`) [no hit in `abyssal-sim/src/sim`] (S1)
- manual steering ignores the helm skill [code: `machines/steering.rs` `adjust_speed` is set only to 1.0 or 0.2] (0-h)
- autopilot stops at ice spires (seeds 2, 4, 7); seed 5 dithers below the start outpost and stalls (0-h)
- autopilot bumps outposts at 1-3 m/s. Not compared: engine force and ballast while braking, sub contact, owner of the last path nodes, full-size campaign outpost (0-h)
- own autopilot mode that goes round ice spires; needs an ADR [code: only the warning exists] (0-l)
- discharger §9.4 single-precision note [unchecked] (0x)
- ballast flora: talent multiplier is 0 [unchecked]; console command `showballastflorasprite` [code: `toggle_infected_sprites` has no caller] (P6)
- ruin component flip; level-object grid [grid: code, `level-objects.md` 1109; flip unchecked] (P6)
- level branch "the other body is a Structure"; crushing impacts [unchecked] (P6)
- `gloopshotgun` does not fire, cause never looked at (P6)
- Farseer solver never compared (sub impacts and pets were done later) (S3)
- rows `[~]` of `docs/audits/2026-12-22-parity-submarine.md` have no test of their own (0-n, 7d)
- specs to correct (audit section 15): `ragdoll.md` §12.1, `animation.md`, `ai-enemy.md`, test `warm_up_scene` [unchecked] (0-n)
- `power.md` §16 Q1-Q10 unanswered (wanted: a trace of the original) [code: still listed] (1.)
- `clean_hull_section` has no caller [code] (0-j)

**AI, NPCs**
- bots' loading ignores tag conditions [code: `ai/objectives/loading.rs` header] (P1)
- bot sonar report [code: `ai/objectives/operate.rs` 546] (0-h)
- CPR exemption for attack reactions [code: `ai/reactions.rs` 510, still a hook]; no test through a real wrench swing; karma (0z)
- `friendly` step 2 (targeting-disabled timer) and prisoners [code: `ai/hulls.rs`; steps 3, 4, 6, 9 are done] (P6)
- speaker's forced follow order and facing [code: `events/conversation.rs` header] (P6)
- low-reputation lines (`dialoglowrepcampaigninteraction`) [code: `npc-interactions.md` 990] (P6)
- custom `<Character>` elements of NPCs, so also talents of `jacovsubra` [code: `world/round/npcs.rs` header] (P6)
- outpost commander (§18.5) [code: same header] (P6)
- enemy commander does not speak its orders [no hit in `sim/ship_command`] (Wave 2)
- AI §8.2/§8.3/§3.3 level node rules [partly done: audit N31; rest unchecked] (P6)
- `ai-objectives.md` §17 cleanup skips not applied [unchecked] (P6)
- bot (Lola) staying in the ballast after a leak repair: not reproduced (P6)

**World, campaign, saves**
- **tutorials cannot be started**: mode with loader, end and death flow missing [code: `screens/main_menu.rs` 689]
- clinic's exception for who started a fight [unchecked] (Wave 2)
- DLC ownership (`checksteamappownership`) is asked for the tab "Extra Content" only; a server does not check it, and an expansion that is
  enabled is loaded before Steam has answered (0-t)
- `showsonarmarker` of location types [code: `sonar-level-content.md` status; vanilla uses it only in `EndLocation`] (0-h)
- one window for all campaign tabs, the store is a screen of its own [code: `npc-interactions.md` 990]; right-click close [unchecked] (P6)
- skills and personality rolled only at round start in New Game [unchecked] (P6)
- some tormsdale outposts lack `TurretModuleBottom` (side note, not looked into) (P6)
- level generation compared only with our older version, not with the original (Wave 2)
- the original's `config_player.xml` is never written [code]
- dependencies are checked against all installed packages, not those being enabled [unchecked]

**Rendering**
- wires, lights and shadows of the ruin do not collapse [no hit] (6a)
- limb lights do not fade in the fish death animation [code: lighting audit A2 open] (7e)
- Lighting audit D4 (0-o, 1076): bent limbs left out for the focused character
- docked shuttle not shown on the status monitor [code: `status-monitor.md` gaps] (0-x 30)
- settled crosshair stands 3-10 px off the ring; UNVERIFIED against the original (P6)
- structure tint, orange pulse of highlighted items [code: `tutorial-runtime.md` 1425] (P6)
- HUD portrait shows the bare head, no attachments or tint mask [code: `view/characters/portrait.rs`] (P6)
- tagged head textures (none in vanilla); glow order in the head list [code: `campaign-setup.md` §10.1] (P6)
- LOS darkness, see section 3 (P6)

**UI**
- I9 power distributor and button terminal panels [code: no window]; H11 tooltips of sort/merge buttons, tag editing [audit: open] (7d)
- swappable arm (`prosthetics.md` §5.7, only `prostheticbikehornarm`) [code: no hit] (7e)
- hover texts for putting someone into a machine or taking them out [no hit] (P3)
- flashing docking button [code: `engine-steering.md` 840] (0-h)
- sonar markers of AI targets and caves [code: `view/machines.rs` has mission, submarine, location, mineral] (0-h)
- status monitor: crew cards, report buttons, turret indicators, clear button of the finder [code: not in `hud/machines/monitor.rs`] (0a)
- contextual orders (§7.6), target minimap (§7.8) [code: `hud/crew/command.rs` header] (0b)
- highlighted order nodes do not bounce [code: no hit] (0-x 13)
- tutorial info box (`EventUi::InfoBox`) [code: `view/events.rs` 562] (P6)
- some UI highlights: `CPRButton`, entity and order highlights [code: `tutorial-runtime.md` 1425] (P6)
- crew list shaking, not reproduced. 1953: crew list slides open on a loaded round, unchecked (P6)
- store UNVERIFIED: 129 items against 131, row pitch 80 against about 76 px, 10 category buttons against 11 (P6)
- store category name "БОЕПРИПАСЫ ДЛЯ" cut without "…"; category count [unchecked] (Small leftovers 954 / P6)
- Mod Settings tab is an empty frame
- Mods tab: local-file operations disabled [code: `mods_menu.rs` 895]
- read-only Mods variant in the pause menu [code: `workshop-menu.md` 1153]; layout conversion of default letter keys [no hit] (4.)
- XML layouts skip remote images [unchecked]
- Fluent texts still marked `# review` (all but en/ru) (7b)

**Audio**
- `waterambiencevolume` [code: `view/audio/mod.rs` 599 passes a constant 1] (P6)
- swimming sound missing; check every sound and the music in a diving suit (a run that lists every voice with its gain) (0-x 34)
- not all sounds heard in a suit; which ones is unknown (0-x 23)
- welding tool silent in a suit: not reproduced, cause unknown (0-x 32)

**Performance**
- up to 1100 MB while loading, not looked into (0-u3)
- simulation on its own thread; judged "not done, with reasons" in ADR 0031 (0-u2, 1515) (0-v 23)
- card shows 6-8 ms in heavy scenes, reason not checked (0-v 24)
- cost of the shrunk-picture shader (ADR 0030) not measured in the running game (0-t ninth report)
- opening time of the DLC catalog not measured in release (0-t)
- image quality timings on a quiet machine (6c)
- tick measurement on an idle machine (P1)

**DLC**
- devices are exchanged only after the outpost is saved and loaded; the original does it at once (0-t)
- `home-harbor/08-devices.md` 94 says the hint about the first nest is missing; 0-t, 1609 says "the hint about nests" is done: contradiction, not resolved

**Later phases**
- phase 7: content mods, one hook registry, Lua, Rust/WASM, C# last (Soundproof Walls 2.0 first); each off by default with a launcher switch. Also 679, 1997 (0-p)
- sub editor: only its core without a window; character editor: spec done, ADR and code missing [code: `main_menu.rs` 745]; 1941: file browser code [no hit] (P6)
- sub editor parts of gardening and genetics (phase 8) (7b)
- as a network client, `kept_aboard` must follow the server (P3)
- disembark perks, multiplayer only [code: only read] (3.)
- Talents: everything of `talents/07-multiplayer.md`; `hints.md`: traitor, voice chat and sabotage hints

**Tests, tools, comparison with the original**
- no install test for a drone left behind (6b)
- no test for `setactive`, DisableControls, AITurretPriority, IsDangerous, CameraShake (7a)
- no test for patients hidden by a psychosis, Examine and Cargo line of sight, captain at the helm, using worn items, aim assist, toggle run, motion sensors at real level walls (7d)
- no tests for the hint conditions autopilot at an outpost, checkpoint, helped submarine, relocation; saves older than 1.10 tried only on a changed new save (7e)
- `mods_hash_to_their_expected_hash` not run at the gate (`~/src/abyssal-test-mods` exists now) (0-w)
- ledger out of date: 393 `todo`, 268 `studying` (0-r)
- idle NPC ladder count not compared (0-i)
- physics parity scenes. 1., 2253: entity id dump and screenshot comparison
- .NET 8 probe for the RNG vectors (`random.md` §9.4). 0-u, 1473: probe of ARCHITECTURE §15 does not exist (1.)
- no screenshots of the repair tools
- in-game picture checks of batteries 344-347, supercapacitors 352/353, engine 475, terminals 358/359 (0a)

### To see in the game window

Done, but never confirmed by the user in the running game.

- the submarine editor: open, change, save, test round and back; the character editor: every mode, copy a character, save; popular mods in the Mods
  tab, subscribing to one (2026-12-26)
- last level, slides, new run; arriving; chat over the map; undocking at a terminal (also Kastrull); boss bar; beacon stations with nests (6a)
- red texts at locked door and cabinet; characters behind seats and on ladders; a person in the deconstructor (6b)
- image quality settings (6c)
- infection up to the turning, pet, sprayer, steam, camera shake in a breach, psychosis (7a)
- gardening and genetics by mouse, sounds, goggles panel, research station; when beak and spikes appear is UNVERIFIED (7b)
- summary after the crew died, submarine preview, shooting ice, dying Thalamus, turret order icon, deconstruction mark (7c)
- riot shield, give-in button, flash and ringing, charge whine, bubbles, reaching hands, crawlers on cave walls, beacon switch, money on bodies, guards at a damaged wall, guardians (7d)
- fitting a prosthesis (drag, double click), new-campaign preview, glowstick both ways, teleport with and without Alt (7e)
- showcase popup, reset by holding, "+N" of a reward, blueprint and fabricator row (Talents)
- map, mission unlocks, sonar docking ports, level contents, ruin scan, pirate fight, pylons and boss, campaign windows (hiring, clinic, upgrades, shipyard) (Wave 1/2)
- bot at the coilgun, doctor, tidying, chatter, greeting, pirate boarding (P1)
- music in all situations, dropped tools, splashes, muffled hearing, welded door; start of a campaign, husk's head, suit lamp of a dead wearer (P2)
- drifting items, dropped nitroglycerin, hit on a suit, ramming, plants bending, breach against rock (P3)
- health bars by setting, report icons, stolen look and quality, doors pushing characters (0-k)
- dead moloch or guardian, defence bot rotors, gas vents, reactor PDA (0-r)
- flak, depth charges, railgun shells, thrown grenade in water, knock-back, harpooned targets, spear from a wall, chaingun, explosion frame rate (S1)
- crawlers leaping, spinelings, crew following into a docked outpost, washed-out bot, reloading, aiming in water and on ladders (S2)
- breach, wrecked door, weld seam, crowbar, sonar modes, jamming, docking shake, reactor alarm, fabricator hum, light limit (S3)
- breach glow, docking, half-open door, ruin walls, turret beam across the hull, rack labels (0-o)
- 0-g (walking speeds); 0-e (cursors); 0-d (quests, notice board); 0-c (picker cursor); 0-b (two lamps); 0-a (handcuffs)
- 9 discharge coil by ear; 13 order highlight; 16 cutter sound; 17 circuit box; 18 arrows is tested only; 19-21, 24, 25; 22, 26-31, 33, 36-39; 40 "Вдохновитель"; 41 round lines; 43 console memory (0-x)
- "leave the station" label. In the working tree, not in a commit up to `8d9badc`; other tests and clippy were not run then (0-u5)
- whole DLC never seen in the running game: outpost building, goods in cabinets, windows, workstations, animals, catalogs, link tool, singularity reactor, shortcuts, ending (0-t)
- watch how bots behave in owned and abandoned outposts (0-t)
- turret beams from inside. 0m: welding and cutting doors, hatches, walls (0j)
- 1908 video sound by ear; 2117 door fix and a theft in view; 2038 cursor with the tab menu open; 2030 strong harpoon boxes on the Dugong shelf in the original (P6)

### Waiting for the user

- Soundproof Walls 2.0 works inside the original's sound engine: a stand-in for that engine, or a feature of our own with the same effect?
- spire-avoiding autopilot on or off by default (0-l)
- one try in the original: does its autopilot bump outposts; seeds 5 and 7 for comparison (0-h)
- 2 or 3 fresh campaigns of the original with other seeds, one after a finished round (asked "later", after the phase 5 commit) (0-u)
- numbers of the original for `docs/MEASUREMENTS.md` (`Harbor`, `Abyssal-test`); columns are empty (0-u3)
- screenshot of the untranslated part of the "leave outpost" menu (0-c)
- listen to the welder in a suit; if silent, log `abyssal::view::audio::out=trace`. Name the sounds that are missing in a suit (0-x 23) (0-x 32)
- "move the submarine" task not completed: not reproduced, needs another observation (0-x 14)
- campaign settings, "+" clipped under the scrollbar: compare with the original before any change (P6)
- original screenshot of the same spot for LOS darkness (`--biome greatseatransition`) (P6)
- crosshair offset: look at it in the original (P6)
- offered: soft edges for link tool lines in any case; no answer recorded (0-t)
- outpost name box: not compared with a picture of the original (0-t)
- Abyssal save with talents loaded in the original; not recorded by name (`Abyssal-full.save` loads, "everything works") (Talents)
- open-design MCP server fails, docker not installed (P6)

## Open questions

- Spec questions (sent to the fabricators spec session; not for the user), from the machine agent:
  `fabricators.md` §1.8 recipe counts (fabricator 303/329, medical fabricator 66/82) count raw
  elements incl. the empty `<Fabricate/>` variants use to clear a parent's recipe; the merged
  tables have 299 and 44. `fabricators.md` §12.3 step 1 (item reaches the last slot on the
  first update) contradicts §4.10 (one slot per update).

- **Open rendering issue (user report, 2026-12-20):** below an open hatch (Humpback,
  room with junction box "B", ladder and WARNING panel under hatch 395) a diagonal
  shadow appears. Not reproduced by opening hatch 395 with the debug key E (no character).
  Waiting for a full screenshot; suspects: controlled character on the ladder / focus
  highlight, a partially open hatch's closed-part occluder, or the set of active lights.
  The junction box "D" wedge was explained (lamp 324 through the stairwell).
- `campaign-setup.md` §10–11: which original quirks to fix (marked "fix?");
  sub sorting uses the proposed collation (§10.2); quirk §11.3 is currently
  not reproduced.
- `save-list.md` §5: de-duplicate save paths by canonical path? Accept both
  `/` and `\` in legacy `selectedcontentpackages`?

## Gotchas

- **`target` grows by 100 GB a day** (2026-12-24: 209 GB): each choice of packages and flags has its own set of 150 test programs, and
  cargo never deletes one. Remove `target/debug/build/<our crate>/<hash>` and `target/debug/incremental/*` that nothing has touched for an
  hour (not while cargo or a test runs). `profile.dev` keeps only line numbers since then, which makes the programs much smaller.

- **Scripted campaign runs start with a dialog** (user report 2026-12-22): the round-start event opens a
  conversation box that disables the character's controls until closed (`event-actions.md` §5.6 step 8). Close
  it first: `--step wait:40 --step key:e` per box without options; click an option otherwise. Check screenshots for
  the box before concluding anything (rule in `round-flow.md` §23 / `events.md` §19).

- Machine condition writes (`sim/machines/devices.rs` `set_condition`) go through `repair::set_condition`, so
  OnBroken runs at the write: the reactor meltdown explodes while its fuel is still counted (`reactor.md` §8.2;
  install test `humpback_reactor_meltdown_explodes`). Still open: `MachineEvent::ReactorMeltdown` is not consumed,
  so `ExplosionDamagesOtherSubs=false` is not applied (no effect on Humpback).

- Crew AI (`sim/ai/`): only crew members get a human AI (test/debug humans outside the crew have none,
  so API tests keep full control). The AI stage runs after `interaction::after_characters`; the
  controlled character (`CrewState::controlled` or player input) is skipped. Bot speech goes out as
  `AiLine`s (`Simulation::take_ai_lines`), composed and spoken by `view/crew.rs`; headless runs only
  queue them. Autonomous objectives are created on a bot's first decision, so order prefabs must be set
  before the first tick (the crew HUD does it).

- Scripted `hold:D`/`hold:A` steps in screenshot runs show a walking pose but do not move the
  controlled character (seen by the supplies agent, also with `--no-supplies`); unclear whether
  scripted input or movement regressed. Real keyboard input to be checked by the user.

- Allocator: `abyssal` uses mimalloc (MIT, `#[global_allocator]` in `main.rs`, user request
  2026-12-20). Builds for players: `cargo build --profile dist` (fat LTO); day-to-day `release`
  stays thin LTO. Before/after numbers still to measure once the console's `fpscounter` /
  `showperf` exist (AGENTS.md §4).

- Debug keys while controlling a character: F9 welder + welding fuel, F10 plasma cutter + oxygen
  tank, F11 extinguisher (repair tools). Broken doors (`doors.md` §7) now open their gap at 0.

- `play --sub X --reactor-on` powers up every reactor at start (`Simulation::power_up_reactors`,
  `reactor.md` §13). Use it for scripted runs and screenshots that need power; vanilla subs are
  saved with the reactor off. Right after the power-up the turbine is 0 until the first power
  phase gives a load (install test `humpback_reactor_powers_up_immediately`).

- `play --sub`: **the view's debug keys work only with `--dev`** (user decision, `debug-console.md` §18):
  they run console lines (`view/console.rs::dev_key_command`); scripted runs that press L, H, J, X, K…
  need `--dev`. Without it use the console: F3, or `--step key:f3 --step "type:spawn human cursor"
  --step key:enter --step key:f3`. C, B, R, X, E and H are game keys while a character is controlled.
  Objectives: console `objective add <id> [parent]` (the `ABYSSAL_OBJECTIVES` hook still works).
- An open debug console pauses the view (no ticks); an ERROR logged through `tracing` opens it
  (ADR 0020), so a new `tracing::error!` in a per-tick path pauses the game for the user.
- `play` opens the window first and loads content behind the loading screen (`play/loading.rs`).
  `--screenshot` counts only frames after the loading screen; runs with `--screenshot` or
  `--click/--step/--hover` never wait for a key and fail after 120 s (watchdog); the loading
  loop also stops on the closing flag set by `Running::join` (it does not read scripted input). A plain `play` waits for a
  key at "PRESS ANY KEY" (like the original); `play --sub` does not.
- Items spawned at runtime have no `LogicParts`, so wifi/radio state comes from the prefab
  (`RadioLibrary` in `sim/crew/`).

- Turrets and everything outside the hull look almost black with lighting on in the level-less
  view (checked by the LOS spec session); turrets themselves are drawn (`view/items/turret.rs`).
- `.sub` stores nested components (turret `LightComponent`) as separate elements before
  `<Turret>`; the loader's top-level order matching drops their saved values (rule settled in
  `submarine-format.md` §3.3.2, fix queued as 0d).

- Weapons tests must aim for ~30 ticks before firing: a shot uses the gun's last *placed*
  rotation (`weapons/hold/`), which smooths in over several ticks.
- Character armour lists (`characters/armour.rs`) and prosthesis fitting
  (`characters/prosthetics.rs`) are rebuilt/reconciled once per tick in `TickSet::Level`, so
  they lag one tick behind an equip change.
- Runtime items get physics bodies through `sim/item_bodies.rs` (`PhysicsScene::add_item_body`);
  held items have no enabled body, their angle lives in `HoldState::rotation`.

- `bevy_ecs` query order is not creation order: walk `EntityOrder` lists for anything
  the original does in list order. New systems must go into the right `TickSet`.
- `hull-water.md` §7.5's wave velocities assume flat edges; coupling across the gap
  makes them differ (the spec now says so; the test computes them from the state).

- Negative numbers in CLI values need `=`: `--camera=-300,0,1` (clap reads `-300` as a flag).
- `play --sub` still loads the full menu content (styles, texts, sounds) behind the loading
  screen before the view opens, plus the map prefabs (≈1 s).
- The scene is static: `WorldScene.generation` must change for the render thread to
  re-upload textures, sprites, lights and shadow masks.
- Light volumes (ADR 0016) are cached: static ones built at upload, a moved door
  rebuilds only the lights it reaches, `dynamic_lights` rebuild every frame; the
  original's 5-per-frame recalculation budget is not reproduced (ADR 0010 Q2).
- `target` is a reserved word in WGSL (the camera uniform field is `viewport`).

- Spec follow-ups found by the spec agents, not applied yet: `xml-reading.md`
  §4.2 says a failed int parse gives the default, but the original's getter
  yields 0 (`host-server-menu.md` §2.2); `main-menu.md` §5.3 lists the Host
  Server frame at 1280×720 as 538×562, truncation gives 537×561 (verify);
  `settings.md` §8 should note that the `campaignsettings` element writes
  booleans as `True`/`False` (`campaign-setup.md` §11).
- The user's real save lives in `~/.local/share/Daedalic Entertainment
  GmbH/Barotrauma/Сохранение.save` (+ `.Сохранение.save.bk0`). Screenshot tests
  of the Load Game panel read it; **never click Delete → Ok in a scripted test**
  (it deletes the real save and its backup). Use a copy in a temp folder for
  delete tests.
- `abyssal play` (also screenshot runs) opens the audio device and plays the
  menu music; `RUST_LOG=info` logs `audio output:` and `music:` lines.
- The user's laptop microphone clips at system level (`pw-record` shows full
  scale), so the level meter is full; not an Abyssal bug.
- Checking for Windows from Linux: `cargo check --target x86_64-pc-windows-gnu` (needs `mingw-w64`). FreeType finds `zlib.h` through
  `.cargo/config.toml`, which names the version of `libz-sys`; after an update of it a test of xtask says what to change.
- `--screenshot` captures after the script; an Apply that reloads content blocks
  the client thread, so add `--screenshot-frame 600` to see the result.
- Context-menu and list items sized with `set_abs_size` keep a size relative to
  the parent *at that moment*; a list's content size changes only on its next
  layout, so rows use `set_fixed_size` (see `ui/context_menu.rs`).
- Ui keyboard input: `Ui::input` collects key presses and typed text; only the
  focused text box consumes them, and they are cleared after each update.
  Text with Ctrl held (and no Alt) is ignored as a command.

- The release game does **not** read `Content/UI/MenuContent.xml`; the main
  menu is built in code and the notification column is downloaded
  (`main-menu.md` §6). The local file is only a loader test fixture.
- Layout-group stretching: a child's advance uses its size *before* that
  child is stretched (`gui-layout.md` §3; checked against the reference).
- Components that react to their children's events (dropdowns) are updated in
  a second pass after all others; their children come later in the update list.
- The mouse-on rule keeps the previous component while a button is held, so a
  scripted click must move the pointer in its own update before pressing.

- The original's own doc comment on `DependencyOrder` is backwards; follow the
  behaviour in `content-packages.md` §1.4.1.
- Wayland: winit's `primary_monitor()` may be `None`; the original labels
  display index 0 as primary anyway.

- vulkano 0.35 marks draw calls `unsafe`; that is why the renderer is wgpu.
- NVIDIA offers `Rgb10a2Unorm` first; the surface explicitly prefers 8-bit
  BGRA/RGBA (needed for screenshots too).
- Text blending: the spec's "premultiplied, heavier edges" reading produced
  solid boxes; text uses straight alpha (`ui-style.md` §2.5, UNVERIFIED mechanism).
- In egui, labels inside `ui.columns` are justified; wrap card contents in a
  plain top-down layout or wrapped lines get stretched letter by letter.

- The original refuses a whole package on any console error while it loads
  (`content-packages.md` §6.3), and duplicate text keys are random variants,
  not overrides (`texts.md` §3).
- `roxmltree::Document::text_pos_at` is O(n) per call; `abyssal-xml` uses its
  own line index instead (was 7.4 s → 0.3 s for loading all content).
- Numbers: `,` is a group separator, `"1,5"` parses as 15 (`xml-reading.md` §4.3).

- The game install is a Windows build; `Barotrauma.exe` and the DLLs will
  not run natively on Linux. The parity probe (`tools/parity-probe`) will need
  the .NET runtime with the managed assemblies, or Wine/Proton.
- Never commit anything from the install or the reference source (`AGENTS.md` §2.3).
- Notes about the local install's Steam setup are in `LOCAL.md` (not committed).
- The install ships HarmonyX, MonoMod, Roslyn (Microsoft.CodeAnalysis) and
  ICSharpCode.Decompiler: vanilla supports C# plugins itself. Lua comes from the
  LuaCs Workshop mod, not vanilla.
- Libraries in 1.15.40.0 (from `Barotrauma.deps.json`): Farseer.NetStandard 3.5.0,
  Lidgren.NetStandard 2012.1.7, Concentus 1.1.6 (Opus), Facepunch.Steamworks 2.4.1,
  HarmonyX 2.16.0, MonoGame 3.7.0, NVorbis 0.8.6, System.Data.SQLite.

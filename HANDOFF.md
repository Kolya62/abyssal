# HANDOFF

Read `AGENTS.md` first, then this file, then `docs/ARCHITECTURE.md`.
Update this file at the end of every session (rules in `AGENTS.md` §8).

_Last updated: 2026-12-21 (phases 0–4 done and pushed; phase 5: all batch 1–2 specs written, save format and outpost generation implemented; bot, name-tag and turret-effect fixes from play-testing)._

---

## State

**Phase 4 is done (2026-12-21)**: the "test sub" mode (`abyssal play --sub Humpback --reactor-on`) runs physics,
characters, items and components, power, signals, water and gas, fire, afflictions, crew and enemy AI (incl. bot
maintenance, diving gear, reactions to attacks), docking, ropes, decals, upgrades, per-sub drawing. Checks:
`cargo test --workspace` 1592 passed / 0 failed; clippy `-D warnings`, fmt, license-check and i18n-check clean.
Phase 5 status and the next steps are in "Next steps" items P4 and P5 below.

**Phases 0, 1 and 2 are done** (main menu with all its panels, settings menu with
all tabs, Mods tab, cursors, UI sounds and menu music). **Phase 3 (submarine view)
works**: any `.sub` loads with the original's entity ids and is drawn with lighting,
shadows, water and line of sight. What works:

```bash
cargo test --workspace
cargo xtask i18n-check && cargo xtask license-check
ABYSSAL_GAME_DIR="<install>" \
ABYSSAL_TEST_MODS_DIR=~/src/abyssal-test-mods cargo test --workspace -- --ignored
cargo run --release -p abyssal                       # launcher (default)
cargo run --release -p abyssal -- play               # game window (phase 1 demo)
cargo run --release -p abyssal -- launcher --screenshot out.png --tab mods --config <file>
cargo run --release -p abyssal -- play --screenshot out.png --config <file>
cargo run --release -p abyssal -- play --screenshot out.png --click 262,224 --hover 271,260
cargo run --release -p abyssal -- play --screenshot out.png --click 245,468 \
  --step click:1560,612 --step "type:My server" --step key:enter   # Host Server, typing
ABYSSAL_GAME_DIR=… cargo test -p abyssal-ui --test main_menu_install -- --ignored
cargo run --release -p abyssal -- check-install --mods-dir ~/src/abyssal-test-mods
cargo run --release -p abyssal -- play --screenshot out.png --config <file> \
  --click 280,636 --step wait:20 --step click:1414,329 --step click:1414,329  # Mods tab, enable by double click
ABYSSAL_SAVE_DIR="$HOME/.local/share/Daedalic Entertainment GmbH/Barotrauma" \
  cargo test -p abyssal-formats --test real_save -- --ignored --nocapture
cargo run --release -p abyssal -- play --sub Humpback            # submarine view
cargo run --release -p abyssal -- play --sub <path/to/file.sub> --camera=-300,0,1.2 \
  --step key:l --screenshot out.png --screenshot-frame 30         # lights off, screenshot
ABYSSAL_GAME_DIR=… cargo test --release -p abyssal-sim --test real_subs -- --ignored
ABYSSAL_GAME_DIR=… cargo test --release -p abyssal --bin abyssal install_tests -- --ignored
```

F3 opens the debug console everywhere (`help` lists commands). Submarine view keys (the debug
ones below only with `play --dev`, as console lines): WASD (the Left/Right/Up/Down bindings) move, Shift/Ctrl faster/
slower, wheel zooms about the cursor, middle mouse pans, L lighting, C chromatic
aberration, V places/removes a debug LOS eye at the cursor (uses `losmode`), F/G hold to
add/remove water in the hull under the cursor (the original's editwater rate), Escape
quits, E toggles the nearest door, B damages walls at the cursor (small explosion), N
repairs all walls (`fixwalls`). Indoor water is drawn only at zoom > 0.6. Scripted: `--step hold:F` / `release:F`
(scripted runs ignore the real mouse and wheel). H spawns a human under the cursor and
takes control of it (movement bindings, Run/Crouch/Ragdoll; it faces the cursor; the camera
follows), J spawns a crawler, Q cycles control through spawned characters and the free
camera, O opens/closes every door and hatch (free camera), K gives the controlled human a test kit (headset, jumpsuit, toolbelt, wrench, rounds), F5–F8 while controlling: oxygen 20 / next affliction / 15 blunt trauma / revive; the inventory HUD (slots, containers, drag and drop) and health screen effects are drawn; LOS follows the controlled character's head. `play --biome <id>` fixes the level-less biome (random otherwise, logged as `biome: X`; pass it in screenshot/parity runs), `play --dev` enables Q (cycle control / free camera) and middle-mouse pan; without it the camera follows the controlled character with the original's computed zoom (no wheel zoom, `camera.md`). While a character is controlled, H is the game's Health key (own health window); the debug H spawn works only with the free camera. The character HUD (portrait, health bar, affliction icons, health window, focus texts, Alt labels, progress bars, crosshair, cursor sprites) is drawn (`character-hud.md` §24). Y gives the controlled human a revolver with 6 rounds, U a harpoon gun with spears (aim RMB, fire LMB), X a debug explosion at the cursor; R starts a fire under the cursor (flames, smoke, flickering shadowed light,
`fire.md` §14.1–§14.2; per-frame lights in `WorldFrame::dynamic_lights`). The viewer runs
the original's level-less sub forces (§6.4.1) and draws everything in sub 0's frame
(`sub_drift`: simulation world positions minus the sub's drift since load; cursor points
plus it); multi-sub drift (docking) is not drawn yet.

**Phase 4 so far** (ADR 0011–0013): `abyssal-sim/src/sim/` is the ECS simulation
(`bevy_ecs` 0.20, single-threaded schedule of `TickSet`s in the original's tick order,
`FixedClock` 60 Hz with the 0.25 s backlog rule, `EntityOrder` lists in creation order,
unsynced `MtRandom`). `Simulation::new(&World, &MapPrefabs, SimOptions)` fills it from the
phase 3 records; `play --sub` runs it (physics step + water). Water/oxygen/pressure in
hulls and gaps follow `docs/specs/hull-water.md` (status §18): waves, coupling, gap
throttle, room-to-room and room-to-outside flow, overlaps, propagation; checked on screen
by the user (flooding works). The renderer draws water per 32-unit column from
`WorldFrame::hull_water` (waves visible).
**Doors** (`sim/doors.rs`, `docs/specs/doors.md` §22): open flag and animated amount,
speeds from prefab and `.sub`, weld rules, the gap's `open` written every tick, door body
sized from the leaf sprite (§3.1) and switched on/off (§4.5), broken doors as sensors,
outside fixture mask. Key E in `play --sub` toggles the nearest door within 100 units;
leaves slide via `BodyTransform::crop`. Not yet: pushing characters, signals, dynamic
door occluders for light/LOS. **Power** (`sim/power/`, `docs/specs/power.md` §16,
written by an implementation agent from the spec only): grids, solve, batteries,
junction boxes, relays, distributors, reactor power side; signals go to an outbox.
**Reactor, engines, steering, sonar** (`sim/machines/`, status sections of `reactor.md`, `engine-steering.md`, `sonar.md`) are simulated; vanilla subs saved with PowerOn false stay cold. **Shadows**: each
shadow-casting light is the original's visibility polygon built on the CPU and drawn as a
fan plus the 25-unit soft rim into the light map at screen resolution (ADR 0016,
`abyssal-render/src/world/light_volume.rs`); smooth edges at any zoom, no floor leaks.
**Submarine body vs characters** (`sim/characters/sub_contact.rs`, `physics.md` §6.7,
status §6.7.8a): characters enter a sub through open gaps on contact (deferred entry),
cannot-enter creatures collide, limb impacts knock the crew about (`ApplyImpact`).
`play --sub` runs the original's level-less forces (buoyancy, drag, ballast neutralised
once, §6.4.1); a creature pushing on the hull reaches a terminal speed. **Stairs** follow
`physics.md` §3.4.1 (slope anchored to the rect bottom; the old centred slope stuck out
41 px above Humpback's upper floor and caught walking characters).
**Pumps, vents, oxygen generators** (`sim/machines/`, spec status section) and **wall
damage with breach gaps** (`sim/walls.rs`, `wall-damage.md` status) were implemented by
agents from the specs; door shadows and door LOS follow the doors (`world-rendering.md`
§15); structure shadows use body rectangles. Ledger notes of all new specs are applied.
Wall damage is drawn by the damage shader (`world-rendering.md` §8.1). **Fire**
(`sim/fire.rs`, `fire.md` §22): growth, oxygen use, water extinguishing, merging,
spreading, fake fires; not drawn yet (needs particles and lights). **Characters**:
params registry (`abyssal-content/src/characters`, `character-params.md`), ragdoll
physics (`sim/characters/`, `ragdoll.md` status: spawn, limbs/joints, collider, hulls and
sub transitions, water, flow forces, impacts as events); no animation, AI or drawing yet
(a temporary controller stand-in; `character-rendering.md` is only a DRAFT — its session
hit the usage limit). Door windows are cut out of door shadows and LOS.
In progress when this was written (agents): particles + gap jets, signals + a unified
item loop, the Humanhusk ragdoll rule (`character-params.md` §4.4).
Specs written by spec sessions (not implemented yet unless noted above): `particles.md`,
`gap-particles.md`, `signals.md`, `signal-components.md`, `character-rendering.md` (draft), `afflictions.md`, `character-health.md`,
`character-params.md`, `ragdoll.md`, `animation.md`, `turrets.md`, `projectiles.md`,
`attacks-and-explosions.md`, `handheld-weapons.md`, `level-resources.md`. Their ledger notes and cross-spec fixes are applied.

Phase 3 (specs `submarine-format.md`, `map-entity-prefabs.md`, `world-rendering.md`,
each with an "Implementation status" section at the end; ADR 0010):
- `abyssal-formats/src/sub_file.rs`: opening `.sub`/`.xml` by extension.
- `abyssal-xml`: `variant.rs` (variantof/inherit merge), `color.rs` (colour parsing,
  shared with `abyssal-ui`).
- `abyssal-content/src/prefabs/`: structure and item prefab registries (overrides,
  `<Clear>`, variants, aliases, `.sub` lookups, sprites, decorative sprites, components
  that draw). `build_from_reports` builds them from loaded packages.
- New crate `abyssal-sim`: `ids.rs` (16-bit id space, registry, `IdRemap`),
  `entities.rs`, `submarine.rs` (`World::load_submarine`: dispatch, remap, recentring,
  links, containers, doors → gaps, hidden layers, linked subs). Plain records; the ECS
  comes in phase 4 and is filled from them.
- `abyssal-render/src/world/`: `WorldScene` (static, uploaded once), `WorldFrame`,
  `WorldRenderer` (targets and passes of `world-rendering.md` §3.2, light map with
  CPU light volumes (ADR 0016), water/air, LOS, chromatic aberration).
- `crates/abyssal/src/view/`: `scene.rs` builds the scene from the world and prefabs,
  `tiling.rs` (§2.8), `camera.rs` (free camera), `viewer.rs` (client thread of
  `play --sub`). The render thread's frame is now `play::render::Frame { ui, world }`.

Phase 1 result:
- **Renderer** (`abyssal-render`): wgpu 30 on the **Vulkan backend only**,
  GPU choice (discrete first, or by name), window surface (8-bit BGRA/RGBA),
  textures, instanced sprite batches (WGSL, validated by naga in tests),
  frame read-back for screenshots. No `unsafe`.
- **Text** (`abyssal-font`): font slots from UIStyle files, per-language font
  choice and fallbacks, `<Size>` tables, GUI scale, FreeType (bundled 2.13.2)
  rasterisation into 1024² atlases with the original's metrics, line wrapping
  incl. CJK rules. Verified on screen: all 13 languages render with the
  original fonts (screenshot via `play --screenshot`).
- **Game window** (`abyssal play`): title art from `style.xml` (with language
  override) + main menu labels of all 13 languages, each in the font the
  original picks; window size follows the monitor by default.
- **Launcher** (`abyssal-launcher`): egui 0.38 + egui-wgpu on our surface,
  Phosphor icons, Noto Sans/Noto CJK from the install, tabs Play / Install /
  Mods / Graphics / Performance / Audio / Language / Diagnostics / About;
  background package scan with "the original would refuse" verdicts; GPU list;
  system report; launcher window sized relative to the monitor.
- **Settings** (`abyssal-config`): `~/.config/abyssal/config.toml`. Graphics
  and audio settings are the original's (`docs/specs/settings.md`: same names,
  defaults, enums; not clamped on load) plus Abyssal's `gpu` and
  `frames_in_flight`; imported once from `config_player.xml` (enums
  case-sensitive, device names decoded). The language follows the system
  locale unless chosen (English fallback). Size 0 = monitor size.
- **Launcher Graphics/Audio tabs** use the **game's own labels and tooltips**
  (game text keys from the original's settings menu, e.g. `ParticleLimit`,
  `LOSEffect`, `VCInputMode`) in the current language, with the original's
  slider ranges and steps; without an install these sections ask for it.
- **Game window** honours `display`, all three display modes (exclusive
  fullscreen via a matching video mode), HUD/inventory/text scale and the frame
  limit when vsync is off.
- **Mod auto-ordering** (`abyssal-content::auto_order`,
  `docs/specs/content-packages.md` §1.4.1): `Above` = the declaring package goes
  above its dependency; stable topological order (highest input first among
  ready packages), cycles keep the list; `autoordermodlist` (default true).
  Applied in `EnabledSet`; the launcher's Mods tab shows the load order.
- **Strings**: 74 Fluent messages × 13 languages (`en`, `ru` reviewed; others
  marked `# review`). The generator used this session lived in the session
  scratchpad; edit `.ftl` files directly from now on.
- Specs added: `docs/specs/ui-style.md` (fonts, scale, wrapping, colours),
  `docs/specs/settings.md` (player settings), `content-packages.md` §1.4.1
  (auto-ordering). ADRs: `docs/adr/0001`–`0004`.
- Git: local repository (branch `main`), no remote yet. Author identity in the
  repo config: Nikolai / GitHub noreply address of `Kolya62`. Claude is a
  co-author (`AUTHORS.md`, commit trailers).

Phase 2 so far:
- **Threads** (ADR 0005): main thread = winit only; client thread owns the GUI
  and updates it at the **display's refresh rate** (sim will keep 60 Hz);
  render thread owns wgpu and draws the newest `UiDrawList` (triple buffer).
  Worker pool (rayon) = **all logical cores** by default (setting now applied).
- **`abyssal-ui`**: colours (XNA names, `gui.` slots, alpha-only multiply),
  style registry (component styles, overrides by package priority, child
  styles, `Size` tables, sprite slots), rect transforms (anchors, pivots,
  mirrored offsets, scale bases, canvas/ultrawide), layout groups (stretch),
  frames, images (style sprites), text blocks (wrap, auto-scale, per-line
  alignment), buttons (state machine, click events, sounds queued), mouse-on
  rule, colour/sprite fades, tooltips, UI sprites (tile, aspect, stretch,
  nine-slice incl. the original's quirks), scissor clipping.
- **Main menu** (`abyssal-ui/src/screens/main_menu.rs`): background with Perlin
  drift, vignette, title + shadow (per-language override), footers (Abyssal
  version + disclaimer, ADR 0006), the four navigation groups, panel frames,
  credits close; geometry equals the spec tables (ignored install test).
  Quit works; other panels show "not implemented yet".
- `--click X,Y` / `--hover X,Y` on `play` script input for screenshot tests
  (the real mouse is ignored then; each click is move / press / release in
  separate GUI updates).
- **Settings menu** (`abyssal-ui/src/screens/settings_menu.rs`): tabs with the
  original's icons, Graphics / Audio / Controls / Gameplay rows with the game's
  texts, pending copy, Close↔Cancel, Apply (saves `config.toml`; display mode,
  resolution, display, vsync and frame limit applied live through the main
  thread; language/scale changes rebuild the UI), key rebinding and Reset.
  Gaps listed in `settings-menu.md` §13. Geometry checked by the install test.
- New components: tick box, scroll bar / slider, list box (clipping, wheel),
  dropdown (overlay, drawn last). `abyssal-config` gained `gameplay` and
  `controls` (key bindings, `keys.rs`), both imported from `config_player.xml`.
- Spec `key-bindings.md` (input types, defaults, file format, key table).
- **Message boxes** (`screens/message_box.rs`): open-link prompt (wiki; Yes
  opens the system browser, Escape closes), tutorial warning (once, saved),
  settings confirmations (nothing stored yet; never written into the install).
- **Rich text** (`‖color:…‖`, `metadata`, `icon` → `?`) with per-glyph colours.
- **XML layout loader** (`screens/xml_layout.rs`, `gui-layout.md` §11):
  conditionals, element set, exact attribute names; remote images skipped.
- **Credits panel** from `Content/Texts/Credits.xml` (scrolls, loops) and
  **Tutorials panel** (`tutorials.md`: list from `Tutorials` files, banner,
  description, completed check marks from `config_player.xml`). Starting a
  tutorial is not implemented. `play --screenshot-frame N` waits N frames.
- Specs: `gui-layout.md`, `main-menu.md`, `settings-menu.md` (new);
  `ui-style.md` §2.5 blending settled (non-premultiplied).
- **Host Server panel** (`screens/host_server.rs`, spec `host-server-menu.md`):
  play-style banners with arrows, name / max players / password / language /
  server executable rows, tick boxes, Start checks (empty name flash, forbidden
  words, outdated mod executable), dedicated-server argument builder. Values
  come from `<install>/serversettings.xml` (read-only), languages from
  `Data/languageoptions.xml`, forbidden names from `Data/forbiddenwordlist.txt`,
  executables from enabled packages. Start logs the arguments and shows "not
  implemented yet" (launching needs networking). The Host Server button is now
  enabled (`main-menu.md` §11 item 7).
- **Text box** (`abyssal-ui/src/ui/text_box.rs`): keyboard focus, caret blink,
  typing, Backspace/Delete/arrows, Ctrl+A/C/X/V/Z/R, Ctrl+Backspace, mouse
  selection, double-click, undo history, max length, masking, overflow shift,
  pen icon, flash; system clipboard through `arboard` (already in the lock via
  egui-winit). Escape releases a focused box. Modifier keys are forwarded.
- `play --step click:X,Y|type:TEXT|key:NAME` (ordered, after `--click`) for
  scripted typing in screenshot tests.
- **Load Game panel** (`screens/load_game.rs`, spec `save-list.md`): save list
  from the original's save folder (+ legacy `Data/Saves`), filter box with clear
  button and placeholder, sort dropdown, rows with warnings (incompatible,
  package mismatch), info frame (location name, state, submarine, time, seed),
  Delete (confirmation, deletes backups too), Backups popup, missing fresh-save
  package prompt, Show in folder. Load ends in "not implemented yet". Dates use
  the machine's UTC offset via `jiff`. Gaps: `save-list.md` §5 status list.
- **`.save` reader** (`abyssal-formats/src/save.rs`): gzip + entry archive,
  session-root fast path, save records, save times (Unix and tagged), folder
  listing, backups, delete. Ignored test `real_save` reads a real save folder
  (`ABYSSAL_SAVE_DIR=…`). `ContentPackage` gained `requires_fresh_save` and
  `has_synced_content()`.
- `MenuTexts` gained `game_opt` and `selected_variants`; `MessageBox` gained
  `build_custom` (content group, relative size) and `set_button_enabled`.
- **New Game panel** (`screens/new_game.rs`, `campaign_settings.rs`, spec
  `campaign-setup.md`, status in §10.1): page 0 (save name, seed, category,
  search, sub list with prices/classes/strikethrough, preview image and specs,
  live starting balance), settings window (presets from
  `Data/campaignsettings.xml`, tick boxes, carousels, number inputs), page 1
  crew (jobs from `Jobs`, names from the human names file, gender buttons,
  randomise, rename), start checks; Start ends in "not implemented yet".
  Portraits and the appearance menu are stubs (need character rendering).
- Data: `.sub` headers (`abyssal-formats/src/sub_info.rs`, only the start of the
  file is decompressed), campaign settings in `config.toml` `[campaign]`
  (imported once from `config_player.xml`; `abyssal-config/src/campaign.rs`),
  jobs / start item sets / names / head tags (`abyssal-content/src/crew.rs`).
  Sub previews are cached as PNG files in `~/.cache/abyssal/sub-previews`.
- UI additions: strikethrough, clipping container (`set_clip_children`),
  `is_pressed`, `Color::scale`, `MessageBox::build_custom`; button labels fall
  back to the `GUITextBlock` style (UNVERIFIED, `gui-layout.md` §10.4).
- `play --step wait:N` waits N GUI updates (page animations).
- **Mods tab** (`screens/mods_menu.rs`, spec `workshop-menu.md`, status §12.8):
  editable no-Steam variant — core dropdown, enabled/disabled lists with drag and
  drop (also between lists), swap button, double click, Ctrl/Shift selection,
  search, file filters, markers (order, fatal errors, missing dependencies, code
  mods), context menu (local-file operations disabled), presets (save/load/delete;
  Abyssal's `~/.local/share/abyssal/ModLists`, the original's read-only),
  dependency info box, auto order. **Apply** stores the list in `config.toml`
  `[content_packages]` (absent = follow the original's `config_player.xml`
  read-only), reloads the content and rebuilds the screens on the Mods tab.
  Data layer: `abyssal-content` `apply.rs`, `markers.rs`, `mod_list.rs`,
  `presets.rs`, `EnabledSet::resolve`; launcher and check-install use the stored
  list too. Client glue `crates/abyssal/src/play/mods.rs`.
- GUI: list selection modes, item dragging (`ui/list_box.rs`, hand-over between
  lists), double clicks, secondary clicks, context menus (`ui/context_menu.rs`),
  `Ui::bitmap`. Test `abyssal-ui/tests/list_drag.rs` runs without the install.
- `play --step` also takes `rclick:X,Y`, `move:X,Y`, `down:X,Y`, `up` (drags).
- **Audio** (`crates/abyssal-audio`, ADR 0009, spec `audio.md`, status §11):
  `cpal` output on an "audio" thread, own mixer (categories, gain clamp, 32-voice
  pool, 5 per sound, no stealing, focus mute, dynamic range compression), `lewton`
  decoding, streamed music with decode positions. `abyssal-content/src/sounds.rs`
  reads `guisound`/`music` with identifiers and overrides. Client
  `play/sound.rs`: all 15 UI sound types (random variants), main-menu music
  (type `menu`, 5 s timer, 1/60 fades, looping, continue position), live volume
  preview in the settings menu, device change on Apply. Device lists in the Audio
  tab come from `cpal` (default first). Checked by ear by the user.
  Also: PulseAudio host on Linux (real device names; ALSA listed plugins), music
  ambience slot, `duckvolume`, `startfromrandomtime`, `<clear>`, silent buttons,
  device-loss handling, `OpenAL Soft on ` name matching, microphone capture with
  the level meter and noise-gate slider (`ui/progress.rs` progress bar).
- **Cursors**: `Cursor` style slot (`style.rs` `CursorKind`), choice rules of
  `gui-layout.md` §6 (`ui/cursor.rs`), drawn last at GUI scale / 1.5; the system
  cursor is hidden in the game window.
- Settings menu: Mod Settings tab (empty frame, hidden badge), Extra Content tab
  (no-Steam text), rebinding binds the lowest key code held and ignores clicks on
  buttons outside the list, green flash on Apply.
- Game folder auto-detection (`abyssal-platform/src/steam.rs`): more Steam roots
  (Snap, Debian, `~/.steam/root`; Windows HKLM keys and `Steam`/`SteamLibrary`
  folders on every drive), `appmanifest_602960.acf` `installdir`, Windows uninstall
  key `Steam App 602960`. Manual choice in the launcher stays.
- **"Support the author" block** (ADR 0008, `screens/support.rs`): top-right of
  the main menu, USDT addresses (ERC20, TRC20) with QR codes generated at runtime
  (`qrcodegen`, MIT; `Ui::bitmap`, whole pixels per module), click copies the
  address; hidden while a panel is open. Unit test checks the TRON base58check
  checksum; screenshots decode with `zbarimg` at 1080p and 720p.
- **ADR 0007**: Rust mods as WebAssembly components (wasmtime), sandboxed,
  outside `filelist.xml`; built with the simulation's hook registry
  (`ARCHITECTURE.md` §7.5).

### Known gaps after phase 1

- Audio device lists (needs the audio engine, `cpal`).
- Writing the original's `config_player.xml` (we only read it).
- Dependencies are checked against all installed packages; the original
  checks against the packages being enabled.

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
| Debug console (`debug-console.md` §18) | viewer debug keys only behind `--dev` and mapped to console commands; own commands prefixed `abyssal.`; own English help, verbatim short status/error lines, no cosmetic original bugs; ERROR opens the console and pauses SP, WARN yellow, DEBUG/TRACE only with `verboselogging`; debug-build commands only behind `--dev`; Steam cloud/analytics/translation tools/achievements not implemented; console log file per the original's settings (2026-12-20) |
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
- **Game install**: version **1.15.40.0**, Windows build, includes the Home & Harbor
  DLC. Use it as `ABYSSAL_GAME_DIR`.
- Original user data folder (saves, Workshop mods):
  `~/.local/share/Daedalic Entertainment GmbH/Barotrauma/` — contains one save
  and an empty `WorkshopMods/Installed`.
- Test mods (outside the repo, never commit them): `~/src/abyssal-test-mods/`
  — DynamicEuropa (Workshop 2532991202), downloaded with
  `steamcmd +login anonymous +workshop_download_item 602960 <id>` (anonymous
  Workshop downloads work for this game). steamcmd itself is not installed
  system-wide; get it from Valve's CDN when needed.
- Reference source: `~/src/barotrauma-reference` (shallow clone of `master`,
  commit `0ff1b79`, 2026-12-16; its `.csproj` say **1.15.40.0**). The repo has no
  tag for 1.15.40.0 (latest tag v1.12.7.0), so pin by commit. → `ABYSSAL_REFERENCE_SRC`.

## Facts found in the install (1.15.40.0)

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

00. **Autopilot (user request 2026-12-21, after outpost lighting/power-up)**: `engine-steering.md` §9.2–9.6 path
   following + avoidance + destinations (level start/end, via the submarine path finder of `ai-pathfinding.md`),
   §12 enable-maintain-position helper, and the nav terminal's autopilot controls (maintain position / go to start /
   go to end) per `machine-interfaces.md`. Already done: §7.1 autopilot setter, §9.1 maintain position
   (`sim/machines/steering.rs`). Spec exists; check it for open points first.
0a. **Machine agent queue** (running): status monitor DONE (`sim/minimap.rs`, `hud/machines/monitor.rs`; gaps: blueprint bake,
   crew cards/report buttons, turret indicators, docked subs, handhelds, side-by-side with nav) → machine damage audit
   fixes DONE (tests/machine_damage.rs, ignored humpback_timeline_start) → monitor mismatches DONE (blueprint bake on the CPU,
   `view/blueprint.rs`; finder clear button still a gap) → nav terminal + sonar DONE (+ sonar spec answers: wall-only outline, nudge, point blips with sonarsize, explosion
   blips) → step (c) mostly DONE (fabricator quality, item-loop order, linkuitocomponent, reactor infographic,
   item-in-use); LEFT: in-game screenshot checks of batteries 344–347, supercaps 352/353, engine 475, terminals 358/359 (`hud/machines/steering.rs`, `sonar.rs`, `sim/sonar_view.rs`; gaps: docking view,
   markers, level hooks, passive pings; spec questions sent) → remaining machine
   gaps (in-game check of battery/engine/terminal/custom interface, fabricator quality bonus,
   reactor infographic/item-in-use warning/alternative layouts, `linkuitocomponent`, fabricator in
   component order).
0c. **Holding fixes from the spec answers** DONE, plus the item use path (pipe, food, flares; `vanilla_usable_items_fire_their_use_effects`); bandages/syringes on self need `medical-treatment.md` (queued with medical): controller aiming
   rule (`holdable.md` §6.9), holdable family = Holdable/MeleeWeapon/Throwable only (§2.2), drop hand = any left-hand
   slot decided before the slot is cleared (§10), explosion armour-sector hit point (`attacks-and-explosions.md` §9.3 step 4).
0d. **Component loading fix** DONE (+ turret lights; searchlight 478 toggles from periscope 535): build each item's component list depth-first with nested
   components before their parent (turret LightComponent before Turret) and match saved `.sub` elements against it
   (first not-yet-loaded component with the exact name, `submarine-format.md` §3.3.2); apply every serializable
   attribute on load, not only saveable ones, in the sim too (R-29 flak `Reload=1.7`); "use prefab values" keeps only
   alwaysUseInstanceValues (§3.3 step 9). Test: Humpback coilgun 584 light Range = 2048.
   Same task: turret lights must live in the sim with their saved state (`IsOn`, range, colour) and react to signals:
   the light's own `toggle`/`set_state` inputs and the turret's `toggle_light`/`set_light` (`turrets.md` §11).
   User-visible bug: Humpback searchlight 478 is toggled by periscope 535 `trigger_out` → searchlight `toggle`
   (wire 1011); it does nothing now. `view/turrets.rs` must draw from the sim light state, not the prefab
   (`world-rendering.md` §4.5/§15). Give it to the weapons-client agent (owns `view/turrets.rs`).
0e. **Crew HUD fixes from the user's screenshots** DONE (channel panel, dropdown, chat open, wheel portrait, 3 engineer shortcuts, HUD hiding §2): chat box open
   by default (`chatopen` default true, CB §7.2) and persisted; radio channel panel (channel digits, arrows, MEM, CB §9);
   chat mode dropdown instead of a toggle; command wheel centre shows the target's portrait with the job icon; job
   shortcut nodes incl. operate reactor (engineer has 3: reactor, electrical, mechanical); identify the orange round icon
   at the right edge (not in the original); check report button visibility vs the original.
0f. **Turret HUD** (`turret-hud.md`): §2 HUD hiding DONE (`hud/crew/hiding.rs`, `Simulation::hud_conditions`); §3+ turret
   indicators DONE (`hud/inventory/turret.rs`, `view/turrets.rs`; 'no signal' text not yet).
0g. **Supplies follow-up** (small, next free slot): per `initial-supplies.md` §19 "Code change needed": legacy
   `cargocontainername` is a content error and otherwise ignored (no identifier/tag/name matching,
   `map-entity-prefabs.md` §6); start item files are read like generic prefab files (`StartItems` recursion, root
   `ItemSet`, `Override`/`Clear`, other names are errors, §5.1).
0h. **Small UI fix** DONE 2026-12-20 (crew HUD cursor now feeds the drawn cursor, `CrewView::cursor_kind`): the radio channel digit field (`hud/crew/channel.rs`) did not show the `IBeam`
   cursor on hover; it must behave as a text box (`gui-layout.md` cursor states, `ui/cursor.rs` maps TextBox/Caret →
   IBeam). Screenshot `scratchpad/hud-ref/crew/ours_channel_no_ibeam.png`.
0i. **Junction box labels overflow** (user, Russian UI): "Энергия"/"Нагрузка" labels next to the digital displays are
   drawn far too large and clipped (`scratchpad/hud-ref/monitor/ours_junction_labels_overflow.png`); check the text
   scaling/limit rules in `machine-interfaces.md` (§2.8 limit, auto-scale) for the power transfer interface.
0j. **Fixed by the coordinator 2026-12-20 (user reports), not yet seen by the user in a build:** name tags and health
   bars hidden behind LOS segments (`view/hud.rs` `hide_occluded_tags`, `los_segments_now` in abyssal-render); sprite
   shader no longer calls an entry point from another (wgpu rejected it); button labels of styles without a
   `GUITextBlock` child get no state sprites (no green backdrop on switches, `gui-layout.md` §10.4); own inventory
   hidden while stunned/ragdolled > 0.1 s or dead and locked while stunned; crew list scroll bar draws the disabled
   full-length thumb when nothing scrolls (U2); LOS eye = turret barrel while operating a turret (searchlights visible).
   Still to verify in game: walking (worked in the user's last run), turret beams from inside.
0k. **Open:** crew row "current task" icon DONE (AI agent; spaces kept in keys, `[roomname]` filled in bot lines, steering clamp+multiply, weld stop rules);
   info tab menu DONE (`hud/tab_menu/`, `view/tab_menu.rs`) + 0g supplies follow-up DONE + 0i junction box labels DONE (normalize auto-scale). Console + loading screen DONE (debug keys need `--dev`; readout hashes in `play/readout.rs`; console lines via `console-*` Fluent keys, §11.1).
0l. **Wiring panel closes in the viewer** FIXED (cause: the viewer's `start_on_select` stand-in started a repair on the intact junction box and deselected it; now Repair is pressed only when the item is not full). `repair_install::humpback_timeline_start` FIXED (test bug: the delay counts only while in use; after the power-up the grid is dark ~45 ticks as in the original, `reactor.md` §13; the test now measures each item's countdown start).
0m. **Doors and hatches cannot be welded in game** DONE headless (welder/cutter work on real Humpback door 265, hatch 395, wall 90; the visible cause was misplaced progress bars: drift + anchor + parent sub fixed; self-damage per §7.6 verified with tests). To confirm in the viewer (user): the fixture
   tests weld a door (1188 ticks), but in `play --sub Humpback` the welder does not weld doors/hatches. Reproduce on
   Humpback headless with a real door (e.g. door 265) through the character use path (aim + use, ray from the tool),
   find what differs from the fixture (ray fixture filter for door bodies, door body category, `Repairable`/weld
   target selection, hatch orientation), fix, add an install test. Same report: the plasma cutter cuts neither walls
   nor hatches in game; and the user says the original lets your own cutter/welder hurt you (check `repair-tool.md`
   §7.3: the user's own limbs vs the ray's ignore list; the spec currently says a skilled user is not burned — verify
   against the reference via the repair-tool spec session before changing code).
0p. **Item repair interface and visuals** DONE (repair frame, QTE, particles, repair loop, fix animation, broken icons; `start_on_select` stand-in removed from the viewer; user: no repair animation, no durability shown; high priority,
   slot): `repair.md` §8 interface (inside the item's GuiFrame: header, description, required skills, DeviceProgressBar
   with the colour gradient and the quick-time slider, Repair/Sabotage/Tinker buttons, "Repairing..." label), §9
   visuals and sounds (damage particles, `repair` sound loop, broken icons, status monitor distortion), the fix
   animation (arms working at the item, `repair.md` §3 step 1, `animation.md`); replace the viewer's
   `start_on_select` stop-gap with the real interface.
0r. **Repair interface spec corrections** DONE (repair-UI agent; all 9 items): `repair.md` status lists 9 code changes —
   fix animation never allows movement (stop, face, approach if out of reach); particles get the item's hull; §8 fonts
   (LargeFont 15 % header, SmallFont description/skills, SubHeadingFont heading and "N%"), Repair button min width
   1.2 × text, 2 % row spacing, horizontal text squeeze; no "high reputation" colour (full green + "N%"); slider
   lerp(white, green, 0.5) when a press would succeed, cooldown green / Red × 0.5 with the bar gradient; the slider runs
   for every client while any fixer has the item selected, any action; `Description` is plain text; header chain
   element → item `header` → `name` attribute → empty (never the display name); broken-item icons: interactable flag
   only, visibility ray once per second, fade from the character (500→1000), hide threshold 100 from the camera centre.
0s. **Dragging follow-up** DONE (eating is cosmetic, `HealthEvent::CosmeticHit`; any severed hand releases the hold): per `cpr-and-dragging.md` status — eating a dead body
   applies no health change (only the unsynced draws, particles and the blood decal; hit point = character position;
   draw order A, hit A, B, hit B, sever; a bite counts when the timer's fraction crosses an integer from > 0.5),
   `animation.md` §16.8 test 13; release the hold when any hand is severed (and on any later sever while a hand is
   already lost) in the sever handling (`ragdoll.md` §9.5 step 4), test 10.
0t. **Enemy AI follow-up** DONE (restriction flags toggle, latch drag mass/5000): monster targeting restriction commands per `debug-console.md`
   §10.12.6 (flags `None`/`PlayerCharacters`/`PlayerSubmarines`, toggle semantics, first argument only, parse error
   line, two `console-monster-restrictions*` keys); the water drag term `creature mass / 5000` per sub–limb latch joint
   (`physics.md`, `ai-enemy.md`; `physics.rs` says "no attached characters yet").
0u. **Crew maintenance AI fixes** DONE (repair to 100 %, reactor refuel, clock seed + `play --seed <n>`, idle hull wandering; 30-min run stays powered; JB 367 in wet airlock access 568 still reaches 0 %, checking with the AI spec session; user: "machines break too often"; human-AI agent;
   audit `play-machines-audit.md` in the side-session notes): machines only deteriorate at content rates (no
   overvoltage/fire/water damage), the original survives because bots repair and refuel. Defects:
   (1) `ai/objectives/tasks.rs` `repair_target_valid` applies the 80 % threshold to every target; §4.1 skips it for
   items the loop already has an objective for or the bot's selected item → repairs stop at 86–93 % and loop;
   (2) `operate.rs` reactor: §5.3 refuel and repair-first missing → blackout at ≈18 min;
   (3) `view/viewer.rs` `load_scene` uses `SimOptions::default()` unsynced seed 0 → same items wear at the same
   seconds every session; seed from the clock or `--seed`;
   (4) suspect: idle bots barely change hulls (mechanic stays in hull 569 for 1200 s) → command room and hull 558
   never seen/repaired; check `idle.rs` step-10 path search. Tests listed in the audit.
0v. **Small sim/client bugs found by the graphics agent** DONE (breach gaps keep freed ids, glow phase draws, X in --dev free camera, queued console explosions keep their cursor): breach gaps spawned by `sim/walls.rs` have no
   `GameId`, so `water::flow_view` and `SimSnapshot::gaps` drop them (gap particles never emit at wall breaches);
   gaps do not draw their glow phase from the unsynced stream at construction (`hull-water.md` §11, RNG out of step);
   with `--dev` and a free camera the X key is caught by SelectPreviousCharacter instead of the debug explosion;
   12 debug explosions at one spot gave the same section damage as 4 (check).
0w. **Decals/upgrades follow-up** DONE (FuelConsumptionRate setter, §16.4 test, Severed.disable_effects): `FuelConsumptionRate` setter ignores NaN/∞ else
   `max(0, v)` (upgrades §8); fix the §16.4 test (Humpback has no sonarmonitor; navterminal on Scout/Transport subs);
   add a "disable sever effects" flag to severing (`CharacterEvent::Severed`), true only when restoring state (health
   load, husk conversion, prosthesis removal), and skip the blood decal then (decals §7.5).
0x. **Misc item components** DONE (`sim/misc_items/`; arc sprites and light map of the discharger not yet, §9.4 single-precision note in the spec status): ElectricalDischarger, TriggerComponent, pipe weak points, Propulsion,
   ItemLabel signals, unknown component elements (`misc-item-components.md`), plus consuming
   `MachineEvent::ReactorMeltdown` for `ExplosionDamagesOtherSubs=false`.
0y. **Shared capped force, rope order, spear snap** DONE: `physics::limit_force` to the exact
   `physics.md` §6.6 rule for every caller; per-item component enable order (`ropes.md` §1: effect-spawned ropes run
   before the projectile); spear must stay stuck while reeling (`projectiles.md` §10 zero prismatic limits). Known gap:
   the viewer draws every sub in sub 0's frame, so an undocked drone stays drawn at its load position.
0z. **Bot reactions to being attacked** DONE (`sim/ai/reactions.rs`; open: CPR exemption now that CPR exists, a test through a real wrench swing, karma/instigators/arrest need later data): `ai-human.md` §6.4–§6.6 attack
   accumulation, responses (retreat / combat / arrest, friendly-fire thresholds 10/40, accidental bot hits, heal
   memory, CPR exemption), `DialogAttackedByFriendly` lines, informing other NPCs, §6.5.1 modes, plus combat creation
   by sensing (§6). Player-team bots never fight their own player (§6.5.1 rule 1): they retreat on damage > minor.
0aa. **Per-sub drawing frames + discharger arcs** DONE (`WorldFrame::sub_offsets`, `abyssal-render/src/world/placement.rs`, `view/sub_frames.rs`, `view/misc_items.rs`; Typhon2's coil fires nothing in the install test, probably unpowered at load): every sub drawn in its own frame (undocked drones drift
   visibly); ElectricalDischarger arc sprites and light-map pass (`misc-item-components.md` §2.13).
0ab. **Door 265 / hull safety / diving gear** DONE (`ai/gear.rs`, `ai/unequip.rs`, `objectives/diving.rs`; seed-7 30-min run repairs 10 reported items incl. JB 367). FIXED: a worn suit/mask gave no oxygen (runtime-created items lacked power-net entries, machine states, loop parts and repair state; one shared path `items::register_runtime` now): settled by the specs. Gates with an
   empty chosen output send nothing (Humpback's sensor → OR → door chains only close doors; `ai-human.md` §5.6), so
   JB 367 unreported is legitimate. Hull safety must be recomputed per bot (no copying via `set_unsafe`); the seed-7
   lock-up between 569 and 571 is original behaviour, so `humpback_thirty_minutes_maintained` must assert what the
   original guarantees. Diving gear: suit vs mask per §7.1, gap-to-outside, split `brain.protected`, §14.2 priorities,
   retries, tank step, unequip (§7.4), gear for the path (§15.2 step 9). Typhon2's coil fires nothing because its
   supercapacitors are saved empty and the reactor is off (original behaviour).
P4. **DONE 2026-12-21:** phase 4 committed (ec53ab8) and pushed as is (user decision: no history rewrite) to the
   public repo https://github.com/Kolya62/abyssal (`origin`, `main` tracks `origin/main`). CI runs on push.
P6. **Play-testing fixes 2026-12-21 (uncommitted):**
   - **Phase 5 code:** single-player save format (`abyssal-formats/src/save/`, byte-exact XML in
     `abyssal-xml/src/lossless.rs`; user saves round-trip, U1/U2 pass; not wired into the game loop: needs the
     campaign model, save-format §12.11) and outpost generation (`abyssal-content/src/outposts/`,
     `abyssal-sim/src/outpost/`; 72 vanilla outposts generate; `abyssal outpost --seed 3 --location-type City`,
     `abyssal play --sub Humpback --outpost 3 --location-type City`; level placement and NPC spawning not done,
     outpost-generation §26).
   - **Bots:** idle arrival and go-to arrival now ignore the path's dirty flag and the go-to "arrived in hull" only
     applies to hull targets (fixes bots turning back and forth at a hull centre, the user's "circling bot");
     indoor wander measures wall distances every update from the bodies found every 1 s; spacing between standing
     idle bots (§13.5 steps 2–3); climbing close-enough rules for hatches and static items. Abyssal deviation, user
     decision: `AiTweaks::crew_seeks_safe_hull` (on by default; `Simulation::set_crew_seeks_safe_hull`) lets crew
     bots inside use the best-hull search and walk to a safe hull (the original only escapes in-room, ai-human
     §23 item 1). Specs updated (ai-human §13.2, §14.4, §15.2–§15.3, §23 item 1, implementation status;
     ai-pathfinding §7.6) and ledger notes added.
   - **Diving gear return** (Abyssal deviation, user decision): `AiTweaks::return_diving_gear` (on by default;
     `Simulation::set_return_diving_gear`): gear goes back to the container it was taken from
     (`GearOrigins`, recorded in `items::take_and_equip`), is never dropped while the bot is busy or no container
     is reachable (only when suffocating in a suit); ai-human §7.4. Test `bot_returns_a_suit_to_its_locker`.
   - **Pump water** now skips auto-controlled pumps (signal lock timers, ai-objectives §6, was missing): all
     Humpback pumps are signal-driven, a bot kept switching pump 406 against its circuit. Test
     `bots_leave_auto_controlled_pumps_alone`. Doors with buttons: `follower_opens_a_door_with_buttons` passes
     (no bug found).
   - **Repair targets** now apply "repaired by another" when the loop picks targets (ai-objectives §4.1, was
     only in the repair-item priority): two repair orders no longer send two bots to one box
     (`two_repair_orders_do_not_share_one_box`). Gear origin is recorded when a bot takes the item
     (`items::remember_origin`, also from get-item); `fetched_masks_go_back_to_their_cabinets`.
   - **Idle in forbidden rooms** (Abyssal deviation, user decision): `AiTweaks::leave_forbidden_rooms` (on by
     default) shortens the idle target timer to 1 s in a forbidden room without a path (ai-human §13.2 step 9).
     The install test `idle_bot_leaves_the_ballast_tank_soon` does not tell it apart from the original (both
     leave at once after a teleport); the user's case (Lola after a fix-leak in the ballast) is not reproduced.
   - **Reactor:** an independent re-derivation from the reference reproduced reactor.md §17.1–§17.3; fixed the
     near-zero power epsilon (1e-4) and the f32 form of the failure-timer step (spec §4.2, §8.1, code).
   - **Texts:** duplicate translation keys pick one variant per language load (`TextStore::get_pinned`,
     texts.md §3.2): the diving suit locker's two Russian names no longer alternate.
   - **FPS counter** (`fpscounter`) sits right of the top-left crew/command/tab buttons in game and has the
     original's physics line (simulation ticks in the last second, red below 60, shown once the round ran > 1 s;
     `console-overlay-physics`).
   - **Equipment tooltip lines** (inventory-hud §9.4): damage protection per affliction and skill bonuses of
     wearables, as the original shows them (`abyssal-ui/src/hud/inventory/equipment.rs`; install test
     `equipment_lines_install`).
   - **Wear vs hold** (inventory.md §16.2 c/d): slot rules already matched the spec (a suit dragged to the hotbar
     is worn, as in the original; pick it up with the Use key or double-click a worn suit to hold it). Real bug
     fixed: `OnWearing` effects ran while a suit was merely held (now `Inventories::is_worn`).
   - **Crosshair**: placed from this frame's camera, pose and mouse (`CharHud::place_for_frame`; was one frame
     stale). A settled aim still shows the cross 3–10 px off the ring (barrel line vs cursor, character-hud §13.3,
     UNVERIFIED against the original: check there). Side finding to check: `equip_item` returns true for
     grenadelauncher, hmg, scrapcannon, autoshotgun, assaultrifle, nucleargun, arcemitter but they end up in no hand.
   - **Voronoi** (user decision 2026-12-21, level-generation §31 item 1 (b)): third-party Fortune solver ported to
     `abyssal-core/src/voronoi/` (compared with the public Joukhadar C# upstream; all notices kept, in
     `THIRD_PARTY_NOTICES.md`); the game's additions (VoronoiCell, GraphEdge flags, f32 rounding, area wrapper) are
     specified in level-generation §10 and still to implement. Spec §10.1 fixed (queue ties, .NET x64 int
     conversion, empty input, zero-length border edges, site identity).
   - **Round flow:** ADR 0021 (state machine in `abyssal-world`, background round builds on a staging World
     handed over by move, error rule for every build, menu animates during map generation); `AGENTS.md` §4
     reworded with the user's OK.
   - **User requests 2026-12-21 (in progress):** pause menu on Escape (agent: spec `pause-menu.md` + code for the
     test mode); New Game / Load Game from the main menu (after level generation + campaign map agents finish:
     implement ADR 0021 round flow, campaign session from saves, outpost round start); tutorials (after events
     and the round flow; tutorials.md covers only the menu list, running them needs a spec); sub editor and
     character editor (roadmap phase 8 pulled forward: spec agents writing `sub-editor.md`,
     `character-editor.md`; code after the phase 5 core). Tutorial runtime spec DONE (`tutorial-runtime.md`:
     Basics 38 events, Roles 110; all 33 action types already in event-actions.md; no videos in vanilla,
     D1 (a) no decoder; ADR 0021 addendum adds the Tutorial mode); its ledger notes are still to apply. Events
     engine code agent running. Video player: user decided to build it now (D1 (b)); ADR 0022 + spec
     `video-playback.md` agent running (libvpx/libopus packaging to settle). Further phase 5 spec agents
     running: `npc-interactions.md` (markers, NPC interaction types, dialogue UI), `store.md`, `talents.md`,
     `level-creatures.md`, `campaign-ui/` (map screen, hiring, upgrades/shipyard, medical clinic, round
     summary, disembark perks, campaign settings).
   - **Pause menu** DONE (`pause-menu.md`, `abyssal-ui/src/screens/pause_menu.rs`, `view/pause.rs`): Escape
     opens/closes it, game pauses, Settings overlay, Main Menu; Abyssal "Quit Game" entry (user decision).
     PulseAudio "Client disconnected" errors no longer open the console (`logging.rs`).
   - **Editor specs** DONE: `sub-editor/` (7 parts, phases E0–E10) and `character-editor/` (6 parts + fields);
     D1 (user): own folder + explicit export to LocalMods; other decisions: recommendations. ADR "editor
     sessions" needed before code.
   - **Level generation** stages 1–13 DONE (`abyssal-world/src/level/`, 108 vanilla levels generate; dump:
     `cargo run --release -p abyssal-world --example level_dump -- --seed s --params coldcavernsbasic --out l.svg`);
     stage 14+ (ruins, solid edges, bodies, meshes, spires, barriers) to do. **Campaign map** DONE
     (`abyssal-world/src/map/`; 299/299 `initialdepth` of the user's save match; save round trip byte-identical);
     spec issues §16 items 9–11 (border sites vs the 1.13.4.0 save). Duplicate param/level-data code in
     `level/` and `map/` to merge.
   - **Video** DONE (ADR 0022, `crates/abyssal-video`): rusty_vp9 + vp8-decoder + opus-pure + matroska-demuxer
     (all pass the real-time gate; frames bit-exact with FFmpeg; GPU YUV→RGB = CPU reference). Intros UTG → FF →
     Daedalic before the menu (skip after 0.5 s; `--skip-intro`; launcher Play-tab switch), H&H ending video API
     (`screens/dlc_ending.rs`, not called yet). Audio not checked by ear. Follow-up DONE: tutorial video panel
     (`abyssal-ui/src/hud/events/video_panel.rs`; `abyssal play --video-panel <file> [--video-panel-text]`),
     `abyssal play --dlc-ending-test [FILE]`, `abyssal video-frame --frame N --out DIR [FILE…]` for parity frames.
     Not done: the tutorial info box (`tutorial-runtime.md` §4.6) that opens the panel (`EventUi::InfoBox` is
     logged "not drawn yet"); campaign-end call (round-flow §15). Intro skip by Space fixed by coordinator
     (winit reports Space as a named key; now matched by its physical code).
   - **NPC interactions** spec DONE (`npc-interactions.md`: markers, service NPCs, dialogue box, mission givers;
     decisions: vanilla markers; switches on by default to keep services after event speakers and return
     merchants to their counters).
   - **Level creatures** spec DONE (`level-creatures.md`: event-set scaling, population layout, intensity gating,
     abyss monsters, background creatures complete); its four `events.md` corrections handed to the events agent;
     other cross-spec pointers (level-generation §23/§28, level-objects §6.4, save-format §5.8, game-loop §2.2)
     and ledger notes still to apply.
   - **Store** spec DONE (`store.md`: stock, price formulas incl. reputation/specials/requested goods,
     buy/sell, cargo delivery, world steps, store screen, worked price table); no user decisions.
   - **Talents** spec DONE (`talents/`, 9 files: XP/levels, trees, 45 triggers, 53 abilities, 46 conditions,
     84 stats, UI, examples; vanilla uses 38 abilities / 31 conditions / 27 triggers); an ADR for the trigger
     dispatcher is needed before code; ledger notes and cross-spec findings still to apply.
   - **Campaign UI** specs DONE (`campaign-ui/`: map screen, crew hiring, upgrades/shipyard/maintenance,
     medical clinic, round summary, disembark perks (multiplayer only in 1.15.40.0), settings table). With
     this, every phase 5 spec is written; open work is code plus the cross-spec findings and ledger notes the
     spec agents listed (not applied yet: upgrades.md §13.1/§13.2, round-flow §16.1, gui-layout carousel,
     events.md (given to the events agent), level-generation/level-objects/save-format/game-loop pointers from
     level-creatures, talents findings, sub/character editor findings).
   - **Events engine** DONE (`abyssal-content/src/events/`, `abyssal-sim/src/sim/events/`): content, runner,
     manager, most actions/checks; UI actions go out as `EventUi` (`take_event_ui()`), not drawn yet;
     `abyssal run-event --event tutorial_basic_1 --sub Selkie --sub Content/Tutorials/BasicsTutorial.sub --auto`
     runs the first tutorial step headless; 122/148 tutorial events fully supported (gaps: property registry).
     Not done: campaign/level actions, set selection, saves, network. ARCHITECTURE §4 updated (engine in sim).
     The `abyssal` bin tests did not compile at that moment (`PauseView::new` signature, round-flow agent WIP).
   - **Cross-spec findings + ledger notes APPLIED** (all phase 5 spec agents' lists; 391 ledger entries
     updated, 180 todo→studying, 4 new in utils.toml). Rejected: `DropOnConnect` is not written by 1.15.40.0
     (old vanilla subs carry it from ≤1.15.12.0); `editsubs` uses the plain loader. Still to write: specs for
     the file browser (`FileSelection.cs`) and growables. **Code fix pending:** `abyssal-ui/src/screens/new_game.rs`
     sorts ties lowercase-first; `campaign-setup.md` §10.2 now says ordinal (do it after the round-flow agent,
     which touches the main menu). The events agent's `events.toml` got 9 notes appended: re-read before editing.
   - **Round flow / New Game / Load** DONE (ADR 0021; `abyssal-world/src/flow/`, `session/`, `round/`;
     client `crates/abyssal/src/play/flow.rs`; `abyssal play --save <file>` new). New Game builds a session,
     writes the on-load save (original's folder, numbered name, no backup), generates the start outpost and
     docks; Load restores crew, skills, health, items (prefab/condition/slot only). Pause: Retry, Save and Quit
     (friendly outpost only; **writes the save as loaded, not round progress** until the sub/item writers exist;
     `.bk` backup first), Main Menu. Stubs: `round/level.rs` (until the level agent lands: level-less rounds),
     missions, events at round start, outpost NPCs, purchases, transitions, summary, game over (round-flow
     §28). Loading a save with a destination selected starts in the connection level: confirmed by the
     reference (§28 settled). Not done: docking refusal (LocationType lacks the attributes); crew list slides
     open on a loaded round (unchecked). `new_game.rs` tie sort now UTF-16 ordinal (fixed by coordinator).
   - **Specs `file-browser.md` and `growables.md`** DONE (all "spec not written yet" pointers replaced; fixes
     applied to item-containers §5.3, character-hud §10.4, status-effects OnPicked, character-editor 06 §5).
     Decisions (coordinator): ignore rename events of unlisted entries; growables D1 report+skip broken parts,
     D2 clamp flowers. **Ballast flora** spec DONE (`ballast-flora.md`: infection, growth, targets, power
     drain, damage, defence, toxins, rendering, saves, RNG; many original quirks to reproduce, e.g. stored power
     never drops so it always grows fast; cross-spec fixes in pumps §10, decals §9.1, item-sprites, fire, power).
     Not applied: ai-objectives §17 cleanup skips. **Code DONE** (`abyssal-content/src/prefabs/ballast_flora.rs`,
     `abyssal-sim/src/sim/ballast_flora/`, `crates/abyssal/src/view/ballast_flora.rs`): see it with `play --sub
     Humpback --reactor-on --dev`, F3, `ballastflora infect`, `ballastflora growthwarp 60`. All listed quirks
     reproduced; `water::update_hulls` became an exclusive system (flora runs inside the root hull's update);
     `DoorState::jammed`. Left: network/karma/hints, talents multiplier (0), level spore triggers (hook ready),
     `showballastflorasprite` command, no sub/save writer yet (element kept in memory only).
   - **Level generation stages 14–23** DONE (ruins, walls/bodies, meshes, ice, spires, outposts, barriers,
     level objects, runtime walls; `abyssal_world::level::build_level(&RoundContent, &RoundRequest, …)`;
     108 levels × mirror, 0/105 outposts unreachable). level/map duplicates merged (`level/params.rs`, `data.rs`).
     Missing: wrecks/Thalamus/corpses/beacon, resources, crush depths, outpost power-up, background creatures,
     ruin component flip, level-object grid/triggers. Spec questions in level-generation §33. Suspicious:
     `tormsdale` 156 000 px wide for seed 1537834231 with no location (outpost picks, check in abyssal-sim outpost).
   - **Event UI + tutorial properties** DONE (`abyssal-ui/src/hud/events/`, `crates/abyssal/src/view/events.rs`):
     tutorial message boxes, conversation dialog with options (input → sim verified), objective list sync,
     item/inventory/UI highlights, markers and Talk bubbles, reactor infographic. 148/148 tutorial events have
     no known gap. See: `abyssal play --sub "$ABYSSAL_GAME_DIR/Content/Tutorials/BasicsTutorial.sub" --event
     tutorial_basic_1`. Choices made (unspecified): `UseAutoDocking` stored bool; key-name colour gui.Orange.
     Left: tutorial mode itself (loader with Selkie + outpost, end/death flows), FadeToBlack, info/video panel,
     structure tint, item pulse, some UI highlights. The "hang" the user saw was a slow debug-build window.
     Crew-list shaking (user saw it in an agent window): not reproduced in the tutorial scene; open.
   - **Level in rounds** DONE: campaign rounds and `play --sub X --level SEED [--level-params ID]` run inside a
     generated level (`round/level.rs`, `sim/level.rs` `install_level` + `LevelInfo` depth, runtime walls hook,
     `abyssal-render/src/level/` pass, `view/level.rs`). User's save → coldcavernsbasic, mirrored, 1417 m.
     **`level-rendering.md` DONE** (spec; §20 lists 16 differences of our level renderer: batch grouping,
     destructible wall textures/overlay/fade, 0.8 edge factor, ambient byte truncation + flash + previous-frame
     ambient, backdrop tiling/texel steps, water particle wrap, level objects/background creatures/Background
     particles not drawn, WavePos, top/bottom barriers, aberration share, collapse). Decision (coordinator):
     invisible solid extra walls reproduced. **Queued: level rendering fix agent** (spec §20).
     Left: level objects not drawn, walls not light/LOS occluders, DestructibleWall sprites, body creation order
     (contact-order parity), level impacts/out-of-bounds/depth kill/depth damage, AI on level waypoints, sonar
     level lines (`sonar-level-content.md` §4), docking refusal. Tormsdale 156 000 px = `endoutpostmid` picked
     with unknown locations (§3.2 step 4), not a bug. Side note: some tormsdale outposts lack TurretModuleBottom.
   - **Licence: Barotrauma mods exception** added (user decision 2026-12-21, ADR 0025): `LICENSE-EXCEPTIONS.md`
     now holds two permissions (Steamworks SDK; mods made for the original game, any licence, client or server,
     content/C#/Lua; not Abyssal's own code, not the game's files, not Rust/Wasm mods). SPDX id unchanged.
     README, AGENTS §2.3, ARCHITECTURE §7.4 and the launcher About line (13 languages) updated.
   - **Rust mods in the roadmap**: phase 7 row now lists them (ADR 0007, ARCHITECTURE §7.5). Licence: third
     permission "Abyssal mods exception" (user 2026-12-21, ADR 0025 addendum): any licence; SDK/bindings built
     into a mod do not make it GPL. Multithreaded Rust mods (user 2026-12-21, ADR 0007
     addendum): declared-access mod systems scheduled with engine systems, parallel queries on per-worker
     instances, command buffers merged in list order, pure jobs; no mod-created threads. Core budget for code
     mods: ARCHITECTURE §7.4.
   - **User play-test 2026-12-21 (run7)**: (a) campaign settings window: number rows' "+" clipped ~11 px under
     the list's scrollbar. Cause: the input container is fixed size (spec §5.2, original `IsFixedSize = true`),
     laid out before the scrollbar appears; the description shrinks, the container doesn't. The original seems to
     do the same — ask the user to compare with the original before changing anything. (b) New Game crew page:
     portraits + appearance menu are stubs (`new_game.rs` header) — queued (`campaign-setup.md` §6.3–§6.6; HUD
     portrait drawing exists now). (c) High-pressure warning in the docking passage: FIXED — docking hulls had no
     `GameId`, so snapshots reported "no hull"; now they take a freed id (docking-port §8.1 step 7, same scheme
     as the gap); tests `a_new_campaign_docking_corridor_is_inside_hulls`, `a_test_round_..._is_inside_hulls`,
     `docking_hulls_carry_a_freed_id`. Port centres are 86 px apart = spec (172 × 0.5); the visible "gap" is
     drawing: docking hulls not drawn, no client occluders (§8.2 step 10), hatch red light static (scene lights
     ignore sim IsActive) — goes with the light/scene fix. Also: HUD "in pressure" ignores hull lethal
     pressure; `hull_oxygen_fraction` misses docking hulls (id index). (d) Possible: menu music starts during the intros.
   - **Items audit** DONE (`docs/audits/2026-12-21-items.md`, read-only): flashlight crooked = held item drawn at
     the latest tick while arms are interpolated (+ no real-ragdoll pose test); no light = item lights baked
     static at load (no held/moving lights), static lamps ignore sim power/IsOn; holdable never "active" (OnActive
     never runs: battery never drains, 21 items); handheld sonar: no equipped-item HUD pass, wrong display
     centre; head-worn holdables not drawn; LevelResource wrongly in NOT_COMPONENTS (shifts component indices
     for 35 items); missing components list. Specs DONE: `light-component.md` (new; worn lights DO shine — world-rendering
     §4.1 corrected), `holdable.md` §4.1 active rule, `character-hud.md` §13.8 equipped-item HUD, `sonar.md` §13
     handheld sonar, `item-sprites.md` §6.10 held drawing (position AND rotation interpolated). **Queued: items/
     lights code agent** (audit top-10 items 1–6 + docking hull drawing/occluders, hatch lights following sim,
     HUD lethal pressure, `hull_oxygen_fraction` for docking hulls). Decision pending (user): 14 H&H component types have
     no behaviour (spec would need decompiling the DLC).
   - **Fixed by coordinator (2026-12-21)**: vsync/frame-limit change applies at once (shared `GuiRate` read by
     every client loop; was fixed at window creation); Escape releases a focus-on-selected item (periscope/
     turret) before the pause menu (`pause-menu.md` §1). Harpoon boxes on the Dugong's ammo shelf: ORIGINAL
     BEHAVIOUR — hidden `coilgunharpoonbox_strong` declares `primary="ammoboxcontainer" amount="2"` (probability 1)
     and the placer skips no hidden prefabs; tests `dugong_shelf_gets_the_strong_harpoon_quirk`,
     `no_harpoon_boxes_in_player_subs`; initial-supplies §7 note (UNVERIFIED in game). Russian disclaimer is now
     "неофициальная замена движка игры" and the launcher tagline "Замена движка Barotrauma" (user's wording).
     GitHub repo topics added (13: rust, game-engine, gamedev, 2d-game, barotrauma, reimplementation,
     engine-reimplementation, wgpu, vulkan, bevy-ecs, linux, windows, gpl3). Intro skip by Space fixed.
   - **Queued (user yes 2026-12-21): cargo scooter test** with the items/lights code agent: `cargoscooter`
     propulsion (force 150, water only, battery drain 0.2/s), containment (mobilebattery slot; small/medium items,
     excluded toolbelt/toolbox/bandolier/cargoscooter/largemobilecontainer), its light once item lights are drawn.
   - **Fixed after the commit (coordinator):** the drawn cursor froze while the tab menu was open (the menu takes
     the mouse, so the character HUD, which draws the cursor, never saw pointer moves): `CharHud::track_cursor`
     keeps the position while blocked (`view/hud.rs`, `view/viewer.rs`). Not yet in a running build.
   - **Sonar drawing fixed by coordinator (2026-12-21, user screenshots vs the original; reading the reference
     allowed by the user):** blips are now drawn additively (MI §7.4 step 5 — was plain alpha), the second blip
     sprite at full scale, rotation 0, jitter and distortion mirror redrawn every frame (MI §7.6 corrected),
     only the current ping's circle is drawn (§7.4 step 3; `SonarPingView::current`). Still missing (queued):
     docking-port lines and docking indicator (§7.7), sonar markers (§7.8: AI targets with labels, locations,
     other subs). The light disc around the sub is the ping circle (user: correct).
   - **Outpost brawl fixed by coordinator:** at outposts crew and NPCs attacked each other — the AI's
     `friendly` treated every other team as hostile. Now ai-human §6.1 steps 1, 5 (friendly-team table), 7, 8,
     10 (campaign NPC rule: friendly-outpost service NPCs, hostile-faction aggression) and 11; steps 2/3/4/6/9
     still need data (timer, husks, prisoners, pets, hostile team lists). Test `crew_and_outpost_npcs_do_not_fight`.
   - **Round loading tips fixed by coordinator:** the in-game loading screen picked a tip and then
     `open_for_round` cleared it; now it opens first and picks after (`play/loading.rs`; test
     `a_round_load_keeps_the_tip_picked_after_opening`).
   - **Focus texts fixed by coordinator:** a focused character's name/title keep their case (SubHeading font's
     forced upper case off, as in the original); hint lines on an opaque black background (`focus.rs`,
     character-hud §10.2 updated).
   - **User decision 2026-12-21: code agents may read the reference source for behaviour** (never copy code,
     comments or original-only identifiers; no line-by-line translation; a spec found wrong is fixed first,
     AGENTS §8.1 item 3). The split "spec agent reads, code agent doesn't" is now optional except for behaviour
     learned from decompiled binaries (still mandatory, §8.1 item 4).
   - **Outpost NPCs** DONE (step 1a of the campaign chain): `abyssal-world/src/round/npcs.rs`, `sim/npcs.rs`,
     `sim/events/round_start.rs` (event sets at round start), `view/npcs.rs`. NPCs spawn per OG §18 with AI and
     forced orders, service interactions/markers/bubbles/hints, merchant opens the store with its faction;
     HR/clinic/upgrades/sub shop show a "not implemented yet" notice (`npc-service-*`, 13 languages). Outpost
     events run (city: 27 active — verify vs original). Tutorial/entrance outposts now carry their parameters
     (they had no NPCs). Left: NPC prefab `character` elements, commander, preferred modules in idle, speaker
     follow order, Examine LOS, low-reputation lines, right-click close, campaign-interface tabs, event history
     in saves, the service windows.
   - **Crew portraits + appearance menu** DONE (`abyssal-ui/src/screens/new_game/{crew,portrait}.rs`): CPU-composed
     portraits (tint mask, attachments), gender buttons, head list with preview, sliders, colour grids, randomise in
     the job row; the chosen head/variant reach the first round (`NewCampaignSetup.appearance`, `NewInfo.head`).
     Left: tagged head textures, glow order in the head list, skills/personality rolled at round start, HUD
     portrait box still bare head.
   - **Checked (coordinator): 27 active outpost events in a city are correct.** City start (separatists +
     clowns): 8 Home & Harbor events + 19 vanilla — separatists 2 + triggeralways 1, clowns 3, clowns generic 1,
     city random 1, generic random 3, optional modules 3, missions 3, `outpostevents.research.triggeralways` 2 (no
     `locationtype` in the data, so it applies to every outpost in the original too; its events check
     `ruin_missions_completed` and do nothing otherwise). Our CreateEvents matches the reference; MinPopulation
     and OncePerOutpost are handled. Most of them wait for their triggers.
   - **DONE (user yes 2026-12-21, replaces the 2026-12-20 "baseline x86-64" decision): build for
     x86-64-v2** (SSE4.2/POPCNT, no FMA — v3's FMA could change float results and break parity). Apply after the
     running agents finish (a rustflags change rebuilds everything): `.cargo/config.toml` `-C target-cpu=x86-64-v2`
     for the Linux and Windows targets, CI, `cargo xtask pgo` (it sets CARGO_ENCODED_RUSTFLAGS, which overrides
     the config — add the flag there), ADR 0024 updated.
   - **Campaign mechanics** DONE (step 1b; `abyssal-world/src/campaign/`, `map/type_change.rs`, `sim/campaign.rs`,
     `screens/round_summary.rs`, `play/summary.rs`, `view/campaign.rs`, new spec `reputation.md`): end-round button
     (`LeaveLocation`/`EnterLocation`), destination list (stand-in for the map screen), round summary, transitions
     (outpost → connection → next outpost, docking/end biome auto-transition), game over (Quit/Load), world steps
     (stores, specials, type changes, recovery, radiation), reputation changes (NPC damage, thefts, stolen items
     at round end, per-round limits), skill gain (helm, weapons), HUD notices, **real progress saving** (lossless
     sub regeneration + crew skills/XP/health/inventories, wallet, reputation, map, stores) with `.bk` backup.
     Left: missions/rewards, summary running behind the next round, map screen, fuel/safety/left-behind prompts,
     campaign end, crew orders/creatures in saves, hull water/doors/wiring regeneration, wall-damage/witness/plant
     reputation, more skill-gain sites. `map_install` tests assume the old save folder (new saves there now) and
     need `--test-threads=1` (shared scratch name) — fix the tests.
   - **User reports 2026-12-21 (evening), queue:** outposts dark (coordinator on it: power-up §17 missing),
     guards ignore thefts/attacks + bots path through doors without access + take from inaccessible containers
     (agent running), talent tooltip shows raw `color:gui.orange…color:end` markup, console rows overlap (wrapped
     message height), animated tiles/sprites in outposts not animated; check that fire works and spreads in
     outposts (burning, spread through gaps, damage, smoke, fire light) — headless test in a city outpost; the
     command wheel's shortcut ("!") node offers "operate reactor" to the mechanic (Orval Hurley) — CHECKED: original
     behaviour (crew-and-orders §7.4.2, situational, not job-filtered); user: keep as in the original. NEW: shadow
     bug — hard black vertical band between two lit rooms / the room beyond a door goes fully dark (this session's
     screenshots images/59.webp and images/60.webp under /tmp/claude-1000/-home-nikolai--------------abyssal/
     12ebf250-1622-45cc-a766-cc9806710e89/); FIXED 2026-12-22: not a regression — body-less `castshadow` structures (the
     Mule's background `piratesub10`) got a sprite-rect occluder; the original builds convex hulls only with wall
     bodies (world-rendering §4.7). `view/scene.rs` `casts_convex_hull`; tests `only_wall_bodies_cast_shadows`, install
     `no_shadow_caster_fills_a_room` (Mule, Azimuth, Berilia, Orca, Wallaby were affected). NEW: at a turret (periscope view) the normal cursor arrow is still drawn over the turret
     crosshair (images/61.webp). Agents running: guards/doors/containers (AI), shadows near docking hulls,
     HUD fixes DONE 2026-12-22 (turret cursor: the end-round controls drew a second cursor, now one cursor drawn
     last; console rows: `Ui::set_abs_size` did not resize fixed nodes; talent tooltip: component tooltips now parse
     rich text only where the original builds rich strings (talents, fabricator, store, load/new game, mod presets,
     mission difficulty; user: plain tooltips stay raw as in the original) + `%` colour extension; talent progress line
     and the deconstructor output tooltip (name + description) not done). Guards/doors/containers DONE 2026-12-22
     (security = three jobs incl. outpostsecurityofficer; witnesses call guards; arrest mode with warnings, handcuffs,
     confiscation; thefts noticed by NPCs/cameras; doors checked for access before pressing; get-item skips locked /
     no-access / illegitimate items). Left: pat-downs, structure-damage reactions, instigators, guards spawning
     handcuffs, in-game visual check of the door fix and a theft in view. App icon (user-supplied picture, 2026-12-22):
     `assets/icon/` (256/512 PNG, multi-size ICO), window icon for launcher and game (`abyssal_launcher::window_icon`),
     Windows exe icon via `crates/abyssal/build.rs` (winresource, MIT). Unreadable at 16 px; no Linux .desktop yet. Coordinator: outpost power-up DONE (power_up.rs, friendly-outpost no-wear,
     no fuel burn while docked); light count check running. open-design MCP server fails: docker not installed.
   - **Work order decided with the user (2026-12-21, after commit b05b99e):**
     1. **Campaign chain** (user: "поставь ту цепочку" — before the visual queue): (a) outpost NPCs
        (`npc-interactions.md`: merchants, quest givers, markers, dialogue) — opens the store properly; (b) campaign
        mechanics: level transitions/world steps, money, reputation changes (missions App. B, stealing, recovery),
        experience; (c) missions (`missions.md`): first those that need no level contents (cargo, rescue, monster),
        then wrecks/beacons/pirates; (d) campaign event actions (MissionAction, Reputation, MoneyAction, GiveExp …);
        (e) talents (ADR for the trigger dispatcher first).
     2. Items/lights fix (light-component.md etc.) + cargo scooter + artifacts tests + **StatusHUD** (user
        2026-12-21: the health scanner's and the engineer's info screens do not work — `StatusHUD` for the health
        scanner and the electrician's goggles; audit top-10 item 8).
     2b. **Red interaction notices** (user 2026-12-21: using a door you may not open shows no red message). The
        plumbing exists (sim `InteractionEvent::MissingItems`/`InsufficientSkills` → `view/hud.rs` red HUD
        message), so find why nothing shows for locked doors/buttons (msg on the button's `RequiredItem`?
        `AccessDenied` of doors.md §… is only a "hook"; the §3.8 rule "only the component whose hit key matches";
        events dropped before the HUD?) and cover every vanilla red notice: missing required item (ID card),
        access denied, insufficient skills, can't use here/now, item msgs — with install tests per case.
     2c. **UI open micro-freezes** DONE (ADR 0027): hitch detector (`RUST_LOG=abyssal::hitch=info`), scripted tour
        (`ABYSSAL_HITCH_TOUR=1`), GUI texture preload thread, measuring-only layout fonts + font warm-up thread,
        status-monitor blueprint decoded at round start. Worst client frame: navigation terminal 293 ms (up to
        1.5 s) → 12 ms, reactor 38 → 13 ms, battery 28 → 7 ms; render reactor 40 → 3.6 ms. Layout cache NOT done
        (worst build 3.5 ms; caching would keep widget state between openings = behaviour change) — coordinator
        decision: keep it off. GUI GPU textures 126–139 → 319 MiB with preload — coordinator decision: no byte
        budget for now (fits 4 GB; revisit if VRAM pressure shows). **Also fixed: later rounds drew the first
        round's textures** (scene generation was always 1; now `Arc::ptr_eq` too, also for the level pass; GPU test).
        `ABYSSAL_WARM=0` disables warm-up.
     3. Crew portraits in New Game; 4. level rendering (§20); 5. physics §6.8.9 fixes; 6. level contents (wrecks,
     Thalamus, beacons, resources); 7. image quality (ADR 0026); 8. editors.
   - **Queued: image quality options** (user yes 2026-12-21, ADR 0026): SMAA/FXAA post-process, supersampling
     ×1.5/×2, mipmaps; all off by default; no TAA/DLAA/MSAA/anisotropic.
   - **Level runtime** DONE (`sim/sub_level.rs`, `level_forces.rs`, `level/sonar.rs`, AI `graph.rs`): depth damage
     to walls (wall-damage §4.5/§14.8; Humpback at 4500 m: 0 → 19 486 in 20 s), `DamageDepth` for hull water,
     character pressure vs real depth, `ai/gear.rs::depth` real, depth kill, nav terminal depth warning; level
     impacts (closing speed ≥ 3, ApplyImpact, sounds, shake, first-10-s rule); body creation order (§26); sonar
     level lines on active pings; level waypoints in the AI graph. **Approximations** (spec had no formulas):
     out-of-bounds forces + dislodge check, depth-kill coordinate — now settled in `physics.md` §6.8 (new:
     impact, out-of-bounds current, dislodge, depth kill, depth damage, one impact queue, sounds); **code fix
     queued: physics.md §6.8.9 list** (OOB F = 0.5·d N from the 30 000 px margin, raw A→B normals for dislodge,
     ApplyImpact with −n (crew is thrown the wrong way now), one record-ordered impact queue, Blunt/Slash sound
     split + unclamped range, depth kill also disables characters and keeps depth damage running, two depth
     timers starting at 10 with grace gating only the wall pass, ranged damage per call). **DONE** (all §6.8.9
     items; one impact queue via a shared record counter; ice particles `view/ice_impacts.rs`; §6.8.2 f32
     rounding corrected from the reference). Left: items in ApplyImpact, pinned limbs (§6.7.6 3–5), sub–sub
     impacts, the "other body is a Structure" level branch. Not done: sub–sub/crushing impacts, pinned limbs, items in ApplyImpact, passive sonar/other
     subs, AI §8.2/§8.3/§3.3 level node rules, waterambiencevolume. l10n test args extended (coordinator).
   - **Queued: level contents agent** (after level part 2): ruins, wrecks + Thalamus (`level-ruins-wrecks.md`
     §5), beacon stations, corpses, level creatures (`level-creatures.md`), resources; ledger WreckAI is todo.
   - **Store** DONE (`abyssal-content/src/prefabs/price.rs`, `abyssal-world/src/store/`, `sim/supplies/cargo.rs`,
     `sim/trade.rs`, `abyssal-ui/src/screens/store/`, `view/store.rs`): records, prices (§14.2 table exact),
     specials/requested goods, buy/sell, cargo delivery at round start, `cargo` save element (round trip), screen
     matched to the user's original screenshot within a few px; layout test keeps every price inside its row.
     Open it: load a save, F3, `abyssal.store [key]` (stand-in until outpost merchants exist). Left: merchant NPCs,
     world steps/transitions (functions ready), talents, money messages text, tooltips' wearable lines.
     UNVERIFIED §17: `merchantoutpost` 129 items vs spec 131; row pitch 80 vs ~76 px; 10 category buttons shown
     by the original vs 11 in the spec. Seen on the final screenshot: "БОЕПРИПАСЫ ДЛЯ" cut without "…" — check.
   - **Queued: artifacts install test** (user question): every artifact outside the case, in the case with a
     battery, with a dead battery, in/out of water; suspect: the case's Voltage may stay 1 after the battery dies.
   - **Queued: campaign mechanics agent** (after level part 2 + round flow): depth damage to walls
     (`wall-damage.md` depth row + §14.8; crush depth already computed with upgrades; ranged damage exists;
     needs the level's real-world depth), reputation changes (missions Appendix B, stealing, kills, recovery per
     world step: campaign-map §10, ai-human), money/mission rewards, then store hookup. Faction/reputation
     loading, saving and the tab-menu display already exist.
   - **Performance pass pulled forward** (user 2026-12-21: "add all the optimizations we discussed"; list in the
     Decisions table row "Performance pass"). Order: (1) texture pipeline DONE (ADR 0023): lazy + streamed
     loading, CPU copies freed, BC7 cache `~/.cache/abyssal/textures/` (1 GiB LRU, background encoder, setting =
     the original's `compresstextures`; dep `texture-compressor` MIT/Apache). Humpback: first frame 4.4 s → ~1.9 s,
     GPU 1055 → 543 MiB, RSS 2.0 → 1.4 GiB, frame 1.6 → 1.1 ms; image identical with BC7 off, 61 dB with it.
     Atlases not done (would change bilinear rounding; bindless arrays later). No PipelineCache (unsafe fn; driver
     cache suffices). Tools: `ABYSSAL_TEXTURES=reference`, `ABYSSAL_RENDER_CHECK=1`, frame stats in screenshot runs; (2) build: DONE (ADR 0024): mimalloc and
     LTO profiles were already there; added `cargo xtask pgo` (instrumented build → scripted Humpback
     training run → llvm-profdata → `dist` with profile-use; own target folders under `target/pgo/`; flags via
     CARGO_ENCODED_RUSTFLAGS because of the space in the repo path). **User 2026-12-21: do not run PGO until
     phase 9 (release)** and the `tracy` feature
     (`--features abyssal/tracy`); baseline x86-64 kept; (3) incremental light/shadow updates
     and deterministic parallel sim + no per-frame allocations — after the level and round-flow agents finish
     (they touch the same code). Measure before/after (AGENTS §4).
   - **Two-handed guns:** `Simulation::hold_item` (player-style equip into both hands); `equip_item` wears guns
     with a `Bag` Wearable (spec §6.10, as in the original). `gloopshotgun` still does not fire (not checked).
   - **LOS darkness** (user: hidden areas darker in the original): measured a Humpback frame with
     `--biome greatseatransition`: hidden pixels 1–5/255, as world-rendering §5.4 gives (background × ambient).
     Waiting for an original screenshot of the same spot to compare; nothing changed.
   - **Find safety** forgets go-to / gear-search handles whose subobjective was dropped while another
     objective was current (a bot hung on the ballast ladder after welding a leak under it);
     `leak_under_the_ballast_ladder_is_fixed_and_the_bot_gets_out`. Wearing a helmet under a diving suit is
     allowed by the data (suit `slots="OuterClothes"` only), as in the original.
   - **Bot trace:** `RUST_LOG=info,ai_trace=debug abyssal play …` logs every bot's position, facing and
     objective chain once per second (`viewer.rs` `trace_bots`).
   - **Name tags** now use this frame's camera and interpolated positions (`CharHud::place_for_frame`).
   - **Turret shots:** `Fired` events re-anchored to the end-of-tick barrel (`turret::anchor_shots`); launch
     particles follow the barrel (Abyssal deviation, user decision; turrets.md §13).
   - Checks: `cargo test --workspace` 1649 passed / 0 failed; clippy, fmt, license-check, i18n-check clean.
P5. **Phase 5 started 2026-12-21** (user: "Этап 5 начинай без меня"). Specs written (not yet implemented):
   `level-generation.md`, `campaign-map.md`, `save-format.md`, `outpost-generation.md` (session notes in the shared
   notes folder). Decided by the coordinator: save-format §16 (legacy in-install saves go to the save folder; unresolved
   records kept verbatim), campaign-map §17 items 1 (a) and 2 (both client and server variants). **Waiting for the
   user:** the Voronoi solver source (level-generation §31.1 / campaign-map §17.3, a licence question) and the
   dedicated-server probe (level-generation §31.2: running an install executable; not with the local install, see `LOCAL.md`).
   Level generation and the campaign map are blocked on the Voronoi decision; save format and outpost generation can
   be implemented. Code agents start after the phase 4 commit and push. Second batch: `round-flow.md` DONE (needs an ADR for the round-flow state machine and the background next-round
   build before code; §25 decided: error → main menu); `level-objects.md` and `level-ruins-wrecks.md` DONE (Perlin rules in the new `perlin-noise.md`: `perlin.rs` now truncates toward zero and builds
   the noise map in f32 (DONE 2026-12-21, spec §6 vectors match bit for bit); outpost placement now in `outpost-generation.md` §16,
   whole-sub flip in `submarine-format.md` §7.2);
   `missions.md` DONE (D1: mission mode only as a dev command; D2: keep missing-prefab missions);
   `events.md` + `event-actions.md` DONE (event set order follows content load order, U1;
   Home & Harbor actions listed only, phase 8). All phase 5 batch 1–2 specs are written.
0n. **Dragging, CPR and medical treatment** DONE (`sim/characters/drag.rs`, `cpr.rs`, `sim/medical.rs`; docking and ropes DONE (`sim/docking/`, `sim/ropes/`; Kastrull/Remora load docked), ropes.md MP decisions taken (client snap sound played, client snap timer reset; phase 6); user: G only opens the inventory, characters and monsters cannot be
   dragged): implement `cpr-and-dragging.md` (grab/drag/CPR, put into controllers),
   `medical-treatment.md` (health window treatment, bandages/syringes on self and others); then `docking-port.md`,
   `ropes.md`.
0q. **Tab menu spec corrections** DONE (tab-menu agent; 1 px stretch rounding noted in the spec): `tab-menu.md` status "Spec corrections after
   implementation": talent name/tree keys and defaults (§8.3.1), centre group as one stretched horizontal group,
   branch heights = sum of rows (130/290), Character tab height 662 via the tab button vs 663 via "Manage talents",
   lock icons inset (not outset) 6 px from the row's bottom-right on every row incl. the primary branch.
0b. **Crew list, character switching, orders, chat, objectives** DONE (`sim/crew/`, `hud/crew/`, `view/crew.rs`):
   test-mode crew of 3, Z/X switching, command wheel (middle mouse), reports, chat (T/R/B), bubbles; gaps in the
   specs' status sections (contextual orders, target minimap, radio channel panel, AI hooks).

0. **Queued (agreed with the user 2026-12-20), in order as agent slots free up** (done since: item sprites +
   highlight + dynamic items, camera + biome, character HUD, weapons sim + client, holding, armour, severance,
   prosthetics, machine interfaces, fabricators, status monitor, crew/orders/chat): repair tools DONE (`sim/repair_tool/`,
   `view/repair_tools.rs`, status in `repair-tool.md` §23; no screenshots yet); initial supplies DONE (`sim/supplies/`; `--no-supplies`, `--supplies-seed`, `--supplies=campaign`); debug console DONE (`abyssal-ui/src/console/`,
   `play/console.rs`, `view/console.rs`, ADR 0020, status `debug-console.md` §20) and loading screen DONE
   (`screens/loading.rs`, `play/loading.rs`, `play/readout.rs`, status `loading-screen.md` §17; the five readout
   hashes of ADR 0018 are still missing, see there); crew AI DONE (`sim/ai/`: waypoint graph, path finder,
   steering, human AI controller, objective manager, orders → objectives, idle, find safety, go-to/follow/wait,
   fix leaks, extinguish, repair, operate reactor/steering/pump, pump water, reduced combat; status sections
   at the end of `ai-core.md`, `ai-pathfinding.md`, `ai-human.md`, `ai-objectives.md`; install tests
   `abyssal-sim/tests/ai_install.rs`; crew list objective icon + order highlight); enemy AI DONE (`sim/ai/enemy/`, `sim/ai/targets.rs`: sonar pings and lit lights attract monsters), wiring and circuit boxes DONE, docking/ropes/medical/CPR/dragging/misc components,
   decals and upgrades DONE (`sim/decals.rs`, `abyssal-sim/src/upgrades.rs`, `view/decals.rs`; dev command `abyssal.decal blood 1.5`). Phase 4 graphics polish DONE (wall damage verified, gap glow, halo, turret "no signal", debugdraw); also
   (`world-rendering.md` §8.3, §15), monitor blueprint bake, physics parity scenes against the original.

1. **Finish phase 3** (gaps are listed at the end of each phase 3 spec):
   parity checks against the original (entity id dump of Dugong/Humpback/Remora in
   the original, screenshot comparison in test mode under Wine); biome background
   and water particles; culling; damage shader; docking placement of linked subs.
2. **Phase 4** (started): specs `physics.md`, `game-loop.md`, `random.md`; ADR 0011
   (the tick follows the original's order; `ARCHITECTURE.md` §8.2 rewritten) and ADR
   0012 (physics = close port of Box2D 2.3.1, zlib, with the Farseer fork's
   differences D1–D35; Box2D source kept in `~/src/box2d-v2.3.1`, notice in
   `THIRD_PARTY_NOTICES.md`). Done: `abyssal-core/src/random.rs` (game MT, seeded .NET
   Random, `StringToInt`, `Rand` formulas; spec vectors pass), Perlin noise moved to
   `abyssal-core`. `abyssal-physics`: the solver (shapes,
   manifolds, dynamic tree and broad phase with the fork's quirks, contacts with
   veto callbacks, island solver, sleeping, revolute/weld/prismatic/distance/rope/
   mouse joints, deferred add/remove; 73 tests incl. stacking, pendulum,
   determinism); status and open points at the end of `physics.md`. No TOI (the
   game keeps it off). Game layer: `abyssal-sim/src/physics.rs` (`PhysicsScene`: categories,
   submarine body from walls/hulls/doors at the hidden position, interior walls,
   stairs, doors, loose item bodies with seeded densities; buoyancy/drag implemented
   but off until there is a level and ballast control; `physics.md` §3.11 lists the
   UNVERIFIED geometry). `play --sub` steps it at 60 Hz and the renderer moves those
   items' sprites through per-frame body transforms (`WorldSprite::body`). Not yet:
   collision listener/impacts, level bodies, characters, items outside hulls in
   world space, docking joints. Done since: the ECS world and tick schedule (ADR 0013), hull
   water/oxygen/pressure (`hull-water.md`), wave rendering, doors, power, pumps/vents/
   oxygen generators, wall damage and breaches. Next: the wall damage shader, fire, the
   signal system (power and
   doors already produce/consume signals through hooks), then characters (params,
   ragdoll, animation, health), then weapons. Unify the item loop (`TickSet::Items` has
   separate door and power systems; the original runs all components per item in list
   order). Answer power.md §16 Q1–Q10 with a trace of the original.
   A .NET 8 probe would confirm the RNG vectors (`random.md` §9.4); no .NET runtime is
   installed.
3. Phase 5 (decided with the user 2026-12-20): with levels, implement `sonar-level-content.md` (terrain, ice spires,
   wrecks/thalamus, other subs, currents, minerals, creatures, markers, depth warnings; §2 lists what the level must
   provide); talents and talent trees, disembark perks
   (`ledger/disembarkperks.toml`), together with the campaign; specs not written yet.
4. Later in phase 2's area (small): read-only Mods variant with the pause menu,
   icon font, layout conversion of default letter keys (`key-bindings.md` §4).
5. Early spikes (spec first): `.save` round trip, Lidgren handshake with an
   original server under Wine, CoreCLR hosting, Farseer-style physics step.

## Open questions for the user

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
- Stair-stepped shadow edges (user report): fixed by ADR 0016 (light volumes at screen
  resolution).

- Where Abyssal-hosted servers keep `serversettings.xml` (the original's
  dedicated server writes it into the install; `host-server-menu.md` §9).
  Decide with the networking work (ADR).
- `campaign-setup.md` §10–11: which original quirks to fix (marked "fix?");
  sub sorting uses the proposed collation (§10.2); quirk §11.3 is currently
  not reproduced.
- `audio.md` §8.3: Abyssal falls back to the system default device instead of the
  original's first list entry (the default comes first in Abyssal's list, so it is
  the same in practice).
- Decided 2026-12-20: mods stay where the original keeps them (`LocalMods`,
  Workshop folder) plus launcher-added folders; no own default mods folder. Sub
  editor stays in phase 8.
- Decided 2026-12-20 (`workshop-menu.md` §12): mod list in `config.toml`,
  presets in Abyssal's folder + the original's read-only, local-mod file
  operations disabled, code mods load only their XML content.
- `save-list.md` §5: de-duplicate save paths by canonical path? Accept both
  `/` and `\` in legacy `selectedcontentpackages`?

- **Voronoi solver source** (`level-generation.md` §31.1): (a) public upstream Fortune port with attribution
  (recommended), (b) port the third-party parts of the game's files, (c) clean-room. Blocks level generation and
  the campaign map.
- **Dedicated-server probe** (`level-generation.md` §31.2): not with the local install.
- Decided 2026-12-20: remote news/spam list off by default (opt-in), own main
  menu footer, analytics row hidden (ADR 0006).

## Gotchas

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
- Cross-checking the whole workspace for Windows (`--target x86_64-pc-windows-gnu`)
  fails in `freetype-sys` (no zlib for the cross C build); check single crates
  without C dependencies instead.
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

# HANDOFF

Read `AGENTS.md` first, then this file, then `docs/ARCHITECTURE.md`.
Update this file at the end of every session (rules in `AGENTS.md` §8).

_Last updated: 2026-12-24 (phases 0–5, the Home & Harbor DLC 0-t and the optimization passes done in code; next: play-testing the DLC, small fixes, then phase 6)._

---

## State

**The Home & Harbor DLC is done in code (2026-12-24)**: a player's own outpost (found or taken over, built from modules, furnished from
catalogs), its resources, people, workstations, research, animals, shop and world steps, the singularity reactor and the other devices, travel
by shortcuts, the DLC's event actions and ending, saves in both directions. Accepted by tests and test pictures, **not yet played**: 0-t has
the list of what to watch.

**Phase 5 is done in code (2026-12-22)**: a single-player campaign from the new-campaign screen to its end and the next run:
map, outposts with services and NPCs, missions of every single-player class, events, monsters, enemy crews, talents, gardening,
genetics, prostheses, saves in both directions (tried in the original), tutorials UI, hints, music. Accepted by tests and test
pictures; **much of it has not been seen or heard in the game window**: every package under 0-f has a "To see" list.
Checks: see 0-w. Known gaps are the "Left" lines of 0-f, items 6a to 7e. Start: `abyssal play` (main menu).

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
| More platforms (phase 9, user 2026-12-22) | ARM64 builds for all platforms, macOS and BSD builds. To settle then: macOS renders through Metal (check every shader and wgpu feature we use); on ARM64 the simulation's float results must equal x86-64's (parity tests, multiplayer); C# mods and Steam load libraries from the install, which exist only for x86-64 Linux and Windows (macOS: check), so they may be missing elsewhere; BSD: sound, windowing and .NET. Without real devices such builds are only compiled, not tried in the game. An ADR when the work starts |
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

0-f. **PHASE 5 COMPLETION (user decision 2026-12-22): finish phase 5 completely, small leftovers included; only then
   commit, push to GitHub (public repo, main) and launch the game for the user.** No commit before that. At most four
   code agents at once (user). Rules for reading the original: AGENTS §2.1, §8.1 as changed 2026-12-22. Editors are
   phase 8, multiplayer phase 6, mods phase 7: not part of this. Tick items here when they are accepted.
   **User, night of 2026-12-22 (asleep): finish phase 5 alone; after it commit, push, release build, clean the old
   `target` folders.** Check then: the mineral scanner upgrade is sold for scout and transport subs only.
   Gotcha: the NVIDIA card can fail to wake from power saving (Xid 119, desktop crash 2026-12-22 06:47); then only a real
   reboot helps.
   **Queue for free agent slots, in this order** (four at most, CARGO_BUILD_JOBS=2 each):
     1. SAVES: DONE by the coordinator for the submarine (`sim/live_save.rs`, `campaign/live.rs`, `submarine-format.md` §4.9
        steps 3b, 3c; test `live_save_install`: doors, reactor, batteries, pumps, lights, labels, memory, wiring, circuit
        boxes, wall damage, water, oxygen, decals, flora, autopilot flags). To check with the user: such a save in the
        original. Left: crew orders, creatures, state of items in inventories (headset channel), distributor groups,
        plants, painted walls; Abyssal does not resume a fabricator's half-made item after loading.
     2. P1 bots (0-k): DONE.  3. S3 submarine (0-n): DONE.
     4. talents: DONE (ADR 0028; accepted 2026-12-22 by tests and pictures, not seen in the window). 171 of 173 vanilla talents
        have every trigger and stat they need; experience, choosing, reset, saving, prices, rewards, recipes. Left:
        `genesplicer` and `geneticgenious` (need genetics, 0-r); talents of the NPC `jacovsubra` (custom `<Character>` elements
        of NPCs); messages show in the player's HUD, not over the crew member; an Abyssal save with talents not loaded in the
        original. To see: `giveexperience 7250`, choose and apply; showcase popup; reset by holding; the "+N" of a mission
        reward; a blueprint, then the fabricator row. Gotcha: temporary stats live in the health container, so a fixture
        without afflictions loses them silently.
     5. P3 loose items (0-k), armour hit sounds, impact damage, remaining physics, G3: DONE.
     6a. Campaign end, prompts, map and mission leftovers: DONE in code (accepted 2026-12-22 by tests and pictures; not seen in
         the window). The end: heal, map reset §10.6, stores, metadata, save, slides, credits, next run; camera, shake and collapse
         in the last level. Prompts: fuel, danger, no mission, left behind, hostile outpost, forced map, terminal's undock question.
         Chat over the map, summary over the running next round, hidden subs, destination requirements, boss bars, `LayerAction`.
         Fixed on the way: buttons stuck out of message boxes; the terminals of Kastrull and Remora did not know what was docked.
         **Left**: the Home & Harbor ending has no trigger; limbs do not blink (the sleeping boss's lids); wires, lights and
         shadows of the ruin do not collapse; summary: job icons, reputation bars, summary over the world after the crew died;
         teleports and the "same" transition when leaving; `onsubmarinehelpedagainstattacker`; background creatures.
         **To run at the final gate**: `mission_classes_install` whole, level-events budget, `monsters_come_on_the_way`,
         `pirates_come_aboard_in_pods` (all in release).
         To see: the whole last level with slides and the new run; arriving (the summary stays, the cursor too); typing in the
         chat over the map; undocking at a terminal, also in Kastrull; a boss bar; beacon stations with nests.
     6b. Rest of the saves, red interaction notices, C11, a person in the deconstructor: DONE in code (accepted 2026-12-22 by the
         agent's tests; nothing seen in the window, nothing loaded in the original). Contents of drones and shuttles, headset
         channels, water, walls, orders, both marks and half-made items come back; known creatures are in our own
         `creature_metrics.xml`. Fixed on the way: on a change of submarine items lost settings changed in that round.
         As in the original: a crowbar in the hand does not open a door by a click, it must be forced with Use.
         Rerun by the coordinator 2026-12-22 16:11 in release: `live_save`, `occupant`, `shuttle_save` install tests 9/9.
         **Tried in the original by the user 2026-12-22: `Abyssal-full.save` loads and "everything works"** (where
         its saves are: `LOCAL.md`).
         Its console warned about the location type `DescendantOutpost`: the test save was made with the DLC enabled
         (`selectedcontentpackagenames`), the user's original runs without it. The user wants the test saves with the DLC (2026-12-22).
         **Left**: `campaignsaveonly` upgrades and `unlockrecipes` of saves older than 1.10; a shuttle inside a shuttle keeps
         its place in the file; no install test for a drone left behind; attach limits (no vanilla item uses them).
         **To run at the final gate**: every ignored install test of abyssal-world, abyssal-sim and abyssal.
         To see: red text at a locked door and cabinet; characters behind seats and on ladders; a person in the deconstructor
         (icon, texts, blood, sounds).
     6c. image quality options (ADR 0026): anti-aliasing, supersampling, mipmaps, all off by default, **in the game's graphics
         tab and in the launcher** (user 2026-12-22): in code. Renderer tests pass on the GPU (`quality_gpu`, `lighting_gpu`).
         Found by the pictures and fixed 2026-12-22: with ×1.5 and ×2 the sight shadow and the water were drawn in the wrong
         place (`los.wgsl`, `water.wgsl` did not know the scale; test `a_larger_world_image_shows_the_same`); mipmaps on ran out
         of the 4 GB of graphics memory in the check (now the plain BC7 cache serves until the one with mipmaps is made).
         Pictures of all seven variants looked at 2026-12-22 15:24: right. Fastest of 80 frames, Humpback 1920×1080, read-back
         included, agents compiling meanwhile (compare only with each other): off 10.4 ms, FXAA 11.7, SMAA 12.5, ×1.5 13.2,
         ×2 14.3, mipmaps 12.8 (while encoding them), SMAA+×2+mipmaps 16.7. FXAA blurs text on labels; SMAA does not.
         Memory: 2.7 of 4 GB with everything on and two renderers alive, so one game fits. The crash at the end of that run
         was the test's own uncompressed comparison, now skipped there.
         **Open**: timings on a quiet machine at the final gate; trying the settings in the window.
         Test windows are now titled "Abyssal [automatic test]": the user took them for a hung game twice (2026-12-22).
     7a. The unconnected effects of 0-j, husk transformation, pets, sprayer, G1, F1, F2 of 0-n: DONE in code (accepted 2026-12-22
         by tests, `creatures_install` in abyssal-sim 13/13 and abyssal-world; nothing seen or heard in the window). Spec
         `pets.md`. Fixed on the way: `OnDamaged` effects of characters never fired, effects on limbs never ran, creatures ate
         60 times too slowly. As in the data: vanilla husk infections do not give the player control of the husk.
         **Left**: a turned husk loses "ignored by enemy AI"; paint lies under sprites of depth 0.8 to 1 (a deviation);
         `triggerPets`; bots may try to rescue people hidden by a psychosis; no test for `setactive`, DisableControls,
         AITurretPriority, IsDangerous, CameraShake. Not run by the agent: `misc_items_install`, abyssal-world library,
         abyssal-ui after its HUD changes.
         To see and hear: an infection up to the turning, a pet (icon, sky blue name, sounds), sprayer colour and cloud, steam of
         extinguished fire, camera shake in a breach, psychosis (water film, blows, broken-looking devices).
     7b. Gardening and genetics (0-r): DONE in code (accepted 2026-12-22 by the agent's tests and pictures; mouse and sound not
         tried in the window). All 15 plants grow to fruit; genes are researched, refined, combined, worn and torn out; both
         survive a save; talents `genesplicer`, `geneticgenious`. Specs `genetics.md`, gardening in `ai-objectives.md` §17.8.
         Fixed on the way: attributes with the value `Infinity` were refused (`abyssal-xml/src/values.rs`).
         As in the original: bots water, fertilize and pull out dead plants, but do not sow or harvest, and only in their own
         submarine. A dead plant's name in the planter panel is dark on dark, also as there.
         **Left**: networking (phase 6), sub editor parts (phase 8), the Home & Harbor resource generator; deconstructor:
         `timeinoutposts`, OnDeconstructing/OnDeconstructed effects, combining into the output slot; idle NPCs do not turn to
         who uproots a plant; console lines are `# review` drafts except en/ru.
         **To run at the final gate**: `gardening`, `genetics`, `gardening_install`, `gardening_genetics_install`.
         To see and hear: dragging a seed onto a planter and its panel slot; Uproot and Empty with their bars; the goggles panel;
         the research station's sound and texts; when beak and spikes of a weak gene appear (UNVERIFIED).
     7c. Leftovers A (client): DONE in code (accepted 2026-12-22 by tests and pictures; not seen in the window). Summary with job
         icons, reputation bars and over the running world after the crew died; blinking limbs and lids; ice fragments (edges of
         destructible ice were not solid: no rim, no sonar echo; fixed); background creatures; HUD marks turn with the camera;
         saved light ranges; more hints; slot icons, tooltips, store names; full-screen submarine preview; dead Thalamus fade.
         The "10 ms of recording" did not reproduce: 0.3 to 0.75 ms recording, 0.6 to 1.4 ms submitting at the busiest places.
         **At the gate**: `store_install` and `the_summary_fits_in_every_language` again (both passed for the agent).
         To see: the crew dies (summary over the world: Quit, Load, Escape); Tab, submarine, click the picture; shooting ice in
         Great Sea; a dying Thalamus; a turret order's icon; marking an item for deconstruction; "frame stats" in the log.
     7d. Leftovers B (simulation): DONE in code (accepted 2026-12-22 by tests; nothing seen or heard in the window). Monsters
         (circling, patrol, playing dead, held weapons, cave walls, pets defending their owner, automatic turrets), bots and
         guards (pat-downs, wall damage as an offence, handcuffs, relocation, breaking free), weapons, shields that block
         others, price and visibility events, money on corpses, give-in button, flash and ringing ears, propeller wake, reaching hands.
         **Deviation**: a bot on a ladder whose path is finished may weld 10 px beyond its reach (`ladder_slack`,
         `ai-objectives.md` §2.2); with the original's 186 px a leak under the ballast ladder was fixed only by luck.
         Tick spikes: breaches in many places at once took 223 ms, now 37 ms; the first tick of a round still takes 110 to
         190 ms; averages of the three journeys 2.1, 8.3 and 10.4 ms. The rest belongs to 0-v.
         **Left**: audit rows I9 (distributor and button terminal panels), H11 (tooltips, tag editing), six `[~]` rows without a
         test; flying rounds pass cave crystals; pins of `AutoOperate` turrets; non-human shooters aim like humans; interface
         elements linked to a property. No test of their own: patients hidden by a psychosis, Examine and Cargo line of sight,
         captain at the helm, using worn items, aim assist, toggle run, motion sensors at real level walls.
         To see and hear: riot shield, give-in button, flash and ringing after an explosion, charge whine, bubbles, hands
         reaching for cabinets, crawlers on cave walls, sonar beacon switch, money on bodies, guards at a damaged wall, guardians.
     7e. Leftovers C: DONE in code (accepted 2026-12-22 by tests and pictures; not seen in the window). Prostheses in the health
         window (panel, dragging, quick action, sound, drawing); preview in the new-campaign screen; glow of held items (A1) and
         limbs facing left (A2); deconstructor joins half-used outputs; clinic, husk chatter, idle NPCs at an uprooted plant;
         `togglecampaignteleport`; saves older than 1.10 (tested on a changed new save, no real old one tried).
         Fixed on the way: a prosthesis acted on both sides at once; treating by double click never worked.
         **Left**: the swappable arm (`prosthetics.md` §5.7, only `prostheticbikehornarm`); tests for the hint conditions
         autopilot at an outpost, checkpoint, helped submarine, relocation; the fade of limb lights in the fish death animation.
         Deviation: a teleport without a new level also renews the shops' daily specials.
         To see and hear: fitting a prosthesis by dragging and by double click; the preview in a new campaign; a glowstick both
         ways; the teleport with and without Alt.
   - **Wave 1 (running)**: [x] mission unlocks + event actions (accepted 2026-12-22; not yet seen in the window); [x] autopilot + nav terminal + sonar docking ports and markers (accepted 2026-12-22; not yet seen in the window); [x] campaign map screen
     (accepted 2026-12-22 by the pictures its install tests write with `ABYSSAL_SHOTS=<dir>`; not yet seen in the window).
     **User report 2026-12-22: strong white noise on the map.** DONE, matched to the user's two screenshots of the original
     by numbers (`campaign-ui/01` §5.2): alpha 12 instead of 19, and a new pattern in every drawn frame
     (`DrawCmd::Noise`). `ABYSSAL_SHOTS_GPU=1` beside `ABYSSAL_SHOTS` gives pictures through the real renderer; the
     plain ones exaggerate the grain. Gotcha: the original's sprite batch blends straight alpha by default.
     Compared with the original on the same save (test `saved_maps_are_drawn`, `ABYSSAL_SAVE_DIR`): fixed the missing
     faction icons and the news title's alignment. The original also keeps the chat button (bottom left) over the map; ours
     hides it with the HUD: to do. Faction icons and title checked on a picture: match.
     Left there: the navigation terminal's undock prompt must open the map (`CampaignHud::open_map()`), reward and faction
     colour of submarine encounters, icons of ended missions vanish at once, the party marker's start under the news
     strip (compare with the original, spec check U6);
     [x] level rendering (accepted 2026-12-22 by screenshots; `level-rendering.md` §20 is its status). Left: wall fragments
     (computed and dropped in `RuntimeWalls::damage_walls_in_range`), background creatures, collapse effect (end mission),
     world-anchored HUD turning with the camera, 10 ms of recording per frame in Ridge and Great Sea (old problem).
   - **Wave 2** (level contents and missions running): [x] level contents and triggers
     (accepted 2026-12-22 by its install tests, not yet seen in the window): resources, wrecks, corpses, beacon stations,
     Thalamus, triggers; spore clouds infect running ballast pumps (Humpback after 53 s). **Left**: generation compared
     only with our older version, not with the original; dead Thalamus colour fade; splash of items entering hull water;
     plants pushed aside; turrets' own `AutoOperate`; mirrored barrel position; background creatures; corpses carry no
     money; [x] **monster, artifact and malfunction events and the remaining
     mission classes** (reported 2026-12-22 by install tests, run in a snapshot of the tree from 09:59 plus the agent's last
     edits; six of its files changed since: **rerun `missions_*_install`, `level*`, `round*` on the finished tree before
     accepting**; nothing seen in the window). Salvage, beacon, nest, mineral, abandoned outpost, scan, clearing ruins or a
     Thalamus, end boss, pirates (`docs/specs/ship-command.md`; 2 turrets manned, 96 shots in 90 s). Everything but multiplayer
     combat can be won and lost. Fixed: every ruin mission got a level without a ruin (`ismissionready` default).
     Tick: full level 6.3 ms, living Thalamus 5.3 ms (release profile); single spikes of 99 and 222 ms untraced.
     **Left**: the end of the campaign: map reset (`campaign-map.md` §10.6), camera moves, shaking, collapse
     effect, `endcollapse` sound; submarines that start hidden, faction of the vessel and its crew, reputation for helping,
     `OutpostDestroyed`; commander speaking its orders and choosing better ammunition; destination requirements of events
     (§9.1), `ignorebyai`, boss health bars, `LayerAction`; status sections of `level-creatures.md`, `level-resources.md`;
     rerun `every_biome_chooses_its_monsters`. To see in the window: target icons, progress bar and sonar markers in a ruin
     scan; eggs, artifacts, minerals hanging in caves; a pirate fight; pylons and boss of the last level; [x] ballast flora in saves; [x] event metadata, `CheckMoneyAction` and
     playing missions (accepted 2026-12-22 by tests and pictures, not yet seen in the window): cargo, monster, escort,
     go-to, custom; rewards, experience, reputation, automatic faction missions, multi-level paths. **Left**: summary marks one after another; a stable key in `MissionMarker` (sonar
     distances can swap for up to 7 s, since DONE); summary header loses a line at 1280×720 with a very long location name;
     (was: `missions.md` §6-§7: cargo, monster,
     salvage, escort first); [x] talents (ADR 0028); [x] campaign windows: hiring,
     clinic, upgrades with exchanges and repairs, shipyard (accepted 2026-12-22 by install tests and pictures, not yet seen
     in the window; the mineral scanner is sold to scouts and transports only). Fixed on the way: every load refilled the
     submarine with starting supplies. **Left**: replacing lost shuttles (Abyssal leaves none behind yet), the clinic's exception for who started a fight, full-screen submarine preview. To see in the window:
     portraits, the upgrade list's glow, tooltips on the plan, the terminal closing when walking away. As in the original:
     extinguishers stay behind when changing the submarine, a cancelled paid exchange returns no money.
   - **Wave 3**: [ ] campaign end, summary running behind the next round, fuel/safety/left-behind prompts, crew
     orders/creatures/hull water/doors/wiring in saves; [ ] image quality options (ADR 0026); [ ] sonar docking ports,
     indicator and markers, docking view, passive sonar; [ ] red interaction notices (2b) and StatusHUD check;
     [ ] remaining physics (items in ApplyImpact, pinned limbs, sub-sub impacts).
   - **Small leftovers**: [ ] guards: pat-downs, structure damage, instigators, spawned handcuffs; [ ] held items
     dropped on death; [ ] prisoner/escort handcuff escape, bots breaking free of dragging, turret auto-operate;
     [x] fire in outposts; [x] outpost powers the docked sub, outpost oxygen; [x] talent progress line; [ ] deconstructor output tooltip; [ ] revolver held 9 px low; [ ] artifacts install
     test; [ ] `Examine` line of sight, `Cargo` icons, NPC follow order; [ ] cargo scooter; [ ] store: "БОЕПРИПАСЫ ДЛЯ" cut,
     category count; [ ] `map_install` tests: thread safety, and counts written for the one 1.13.4.0 save (the user's
     "Сохранение 0/1.save" of 2026-12-21 were written by Abyssal, no missions in them; initial depths match 316/316 and
     339/339); [x] an Abyssal save loads in the original 1.15.40.0 (user, 2026-12-22: campaign, crew,
     items in place, took a mission and left the outpost; no save error in the console); [x] the original's fresh
     1.15.40.0 save (user's Abyssal-test) round-trips, and its seed gives the same map in Abyssal: all fields of 138
     locations and 209 connections (test `generate_a_fresh_1_15_save`; the secondary faction is unsynced); [x] Linux .desktop file, 16 px icon;
     [ ] every other "Left:"/"Not done" note in this file that belongs to phase 5.
   - **Final gate**: fmt, clippy `-D warnings`, all tests, the ignored install tests, license-check, i18n-check; a save
     round trip on a copy of the original's save; look at every user-reported fix in the game window (handcuffs, lamp,
     cursor, notice board, leave-outpost menu); specs, ledger and this file current. Then commit, push, launch.
0-k. **Parity audit (user request 2026-12-22): `docs/audits/2026-12-22-parity.md`**, 67 findings by reading both sources,
   none seen in a running game; the submarine systems were hardly compared. All belong to phase 5. Tick them in the
   report when fixed. Work packages for the next agents:
   - **P1 bots: DONE in code** (accepted 2026-12-22 by tests, `abyssal-sim/tests/bots.rs`, `ai_install` 32/32,
     `missions_pirates_install` 4/4; not seen in the window): turrets for bots and enemy crews, all 16 orders, rescue and first
     aid, tidying, chairs, outpost duty, spotting outside, crouching, chatter, boarding pods, and the hook-ups P6, P12, D4,
     R5, R6. Fixed on the way: controllers of items created during a round never worked (bought pods too).
     **Small leftovers done by the coordinator (user request 2026-12-22: "fix the small ones yourself")**; code written, tests
     `the_crew_says_when_rods_run_low`, `a_commander_loads_the_best_ammunition`, `a_trip_outside_ends_at_home`,
     `dragging_a_victim_brings_the_guard`, `overlapping_holes_look_again_when_one_changes`: fuel rods and welding fuel running
     low (A10); no exploring outside while a monster or vessel mission is open (`Simulation::forbid_trips`); radiation lines;
     the commander's first ammunition; reaction to dragged victims (A13); overlapping holes (G4). Found on the way:
     `botpriority` of items was never read, so bots did not prefer any item (now `ItemPrefab::bot_priority`), nor did they
     avoid items inside tools.
     **Left**: loading ignores tag conditions; known creatures are not saved (`Simulation::known_creatures`/
     `set_known_creatures` are ready: item 6b); the husk exception of chatter; relocation of items (`ai-human.md` §7.6).
     **To run**: `cargo test -p abyssal --bin abyssal bot_line`; one tick measurement on an idle machine (2.2-2.9 ms
     against 2.4 before).
     As in the original: a submarine with a launcher only boards, never rams; an unconscious crew member nobody has seen is
     found only on the order "rescue". Gotcha: bots in test scenes need an ID card (`initialize_crew_member`).
     To see: a bot at the coilgun, a doctor dragging and treating, idle bots tidying and sitting, chatter, the greeting in an
     outpost, a pirate boarding (the look of pod and passenger is not checked at all).
   - **P2 presentation: DONE** (accepted 2026-12-22 by tests and pictures; nothing heard, not seen in the window): music by
     biome and intensity, blood and gib particles, splashes, impact sounds, suit lights as real components, opening and
     closing camera pan, wounds and burns, hints (`docs/specs/hints.md`), muffled hearing, masks hiding names, thermal
     goggles. **Left**: about 15 hint triggers (listed in `hints.md`); with P3: hit sounds of armour (C10, data in `LimbHit`)
     and impact damage of dropped items (I4, `ItemContact::Impact`). To listen to: music in an outpost, at sea, near a
     monster, at a round's end; dropped tools; items falling into water; a suit's muffled hearing; a welded door. To look
     at: the start of a new campaign, leaving an outpost, splashes, a husk's head, the suit lamp when its wearer dies.
     Notes: event sets now use the real intensity; scripted runs show no hints and no opening unless `ABYSSAL_OPENING=1`;
     set `XDG_DATA_HOME` to a scratch folder for campaign test runs.
   - **P3 loose items and physics: DONE in code** (accepted 2026-12-22 by tests: `tests/loose_items.rs`, `tests/gap_barriers.rs`,
     `loose_items_install` 6/6; nothing seen or heard in the window): water, currents, leaving and entering subs, impacts
     (nitroglycerin, contents too), armour's own hit sounds (C10), items in ApplyImpact, pinned limbs, impacts between subs,
     drop depth (I11), a person put into a machine (I16), held items dropped on death, plants pushed aside, barriers at openings
     against rock (G3). Specs: `physics.md` §6.7.10, §6.9, `hull-water.md` §5.4. 500 loose items: 1.39 ms per tick (1.49 before).
     **Final gate**: repeat the install tests of weapons, dragging, docking, supplies, hold poses, worn containers, live save,
     sub level, cargo, salvage, minerals (they ran before G3).
     **Left**: a deconstructor holds a person but does not harm them (I6, `linkedcontrollercharactercomponent`), hover texts for
     putting someone in or taking them out, seats drawn in front of their user (C11), a thrown item ignores the hand's spin.
     The revolver 9 px low needs no change (the arm sags as in the reference).
     **User decision 2026-12-22, a deliberate difference from the original**: things dropped aboard must not get lost through the
     floor or a wall (by its source the original lets tiny ones through, 24 of 543 revolver rounds). They leave a submarine only
     through an open hatch or a breach: `physics.md` §6.9.3, `kept_aboard` in `sim/item_bodies.rs`. As a network client Abyssal
     must follow the server instead (phase 6).
     To see: things drifting in a flooded room, a tool dropped by a diver, dropped nitroglycerin, a hit on a diving suit, a
     ramming, plants bending, a stunned person put into a deconstructor, a breach against rock.
   - DONE in code (build and neighbouring tests pass; no test of their own yet, not seen in the window): health bars of
     everybody damaged, by the setting (H2); friendly outposts for autonomous tasks (A9); weapons and medical skill from
     fighting and healing (C6, `info/skills.rs` `hostile_damage_gain`, `healing_gain`).
   - **Small, coordinator**: report icons in the world (H4) DONE (not yet seen in the window), stolen look, quality and ID card owner
     (H6) DONE, left: order icons on slots, recipe and skill hint lines; doors pushing characters and reopening for another sub: DONE (`sim/door_push.rs`).
   - Second audit pass: DONE, see 0-n.
0-s. **Unlocked talents were pure green (user report 2026-12-22, images/67.png)**: `StyleRegistry::color` did not know the
   `gui.` prefix, so about 60 places in the HUD, tab menu, health window, summary and labels used their fallback colour
   (0,255,0 / 255,0,0) instead of the style's (154,213,163 / 245,105,105). The user saw the same on the hints shown when
   pointing at an NPC (bright green): same cause. Fixed in the lookup; the talent picture is right
   (checked 2026-12-22), the hints over characters too (pet picture). Colours written by hand were compared with the original as well.
0-r. **Systems that do not exist yet** (found 2026-12-22 by comparing the ledger, the item data and the code; single player, so
   part of phase 5):
   - **Gardening**: `growable`, `planter` (spec `growables.md` done, no code; bots' gardening objective has no targets).
   - **Genetics**: `geneticmaterial` (12 items): research, combining, refining, tainted genes, splicer; no spec of its own.
   - **Pets**: `petbehavior` (7 species: feeding, happiness, products, eggs, saving); only read from saves.
   - Done by the coordinator 2026-12-22 (code and tests written, see the test names for the state): `entityspawnercomponent`
     (gas vents in ruins; `misc-item-components.md` §13, test `a_spawner_fills_its_area`), `<conditionalsprite>` (dead molochs,
     hammerhead matriarchs and guardians kept their living look; test `the_dead_show_their_conditional_sprites`).
     Also written 2026-12-22: `remotecontroller` (the engineer's reactor PDA: `misc-item-components.md` §14, `sim/remote.rs`, test
     `a_remote_control_reaches_the_reactor`), decorative sprites on limbs (rotors of the defence bot, Jove, leucocyte; test
     `limbs_carry_decorations`). All their tests pass (13:35). To see in the window: a dead moloch or
     guardian, a defence bot's rotors, gas vents in a ruin, the reactor panel with the PDA in hand and its fuel slots.
     Mental states of escorted people: written (`sim/ai/mind.rs`, test `passengers_lose_their_mind`).
   - Open: `linkedcontrollercharactercomponent` (1; item 6b). `sprayer`: done with item 7a.
   - The ledger is out of date in places (many `todo` entries are implemented under another name): clean up at the end.
0-j. **Written but not connected (user request 2026-12-22; script + manual check).** Part of phase 5, fix all:
   - Effects nothing carries out (`HookKind`, uses in vanilla data): HideLimb 40, TriggerEvent 36, SpawnCharacter 26
     (pet eggs, bosses), GiveSkill/GiveExperience/GiveTalentInfo (DONE with talents), AITrigger 12, RemoveCharacter 8,
     DropContainedItems 3, DropItem 1. `UnlockRecipe`, `TalentTrigger`: DONE with talents. `ForceSay`: open.
   - Husk: `HealthEvent::HuskTransformation` and `HuskAppendage` have no consumer: an infected human never turns.
   - Containers: `InventoryEvent::AutoInject`, `SetContainedActive` have no consumer.
   - Properties effects write and nothing reads: `ObstructVision(Amount)` 12 (diving suit view), `LowPassMultiplier` 9
     (muffled hearing in a suit), `HideFace` 13 (masks hide the name), `Indetectable`, `InvisibleTimer`,
     `IgnoreMeleeWeapons`, `DisableControls`, `ShowMessage` 25, `DontCleanUp` 10, `AITurretPriority` 12, `IsDangerous` 9.
   - `StatusHUD` thermal goggles (`view/status_hud.rs` `thermal` is read from the data and never used; 15 uses).
   - Campaign saves: DONE except upgrades from the sim (see the queue in 0-f).
   - Radiation damage to characters outside (`radiation_damage_{amount,delay}`), `regenerate_loot`,
     `clean_hull_section`, local psychosis (`set_local_psychosis`, `start_fake_fire`): written, never called.
   - Door failure sound (`InteractionEvent::DoorFailed`).
0-i. **Idle NPCs and ladders (user report 2026-12-22)**: preferred outpost modules (weight ×10–100) and docked outpost
   parts were missing in `objectives/idle.rs`; DONE. Install test `idle_npcs_use_the_ladders` (city, 4 game minutes):
   17 of 26 NPCs change rooms, 9 use ladders. Not compared with a count from the original.
0-h. **Sonar docking ports (user report 2026-12-22): DONE** in code (`machine-interfaces.md` §7.7), not yet seen.
   **Autopilot**: `sim/machines/autopilot.rs`; Humpback "go to level end": 4 of 8 seeds arrive (abyssal, 1, 3, 6), 2, 4, 7
   stop at ice spires (formula as in the reference), 5 dithers below the start outpost (the reference makes path
   nodes of an outpost ten times as expensive) and stalls later: compare seeds 5 and 7 with the original. Left: flags in saves
   (`Simulation::steering_saves()` → `campaign/capture.rs`), `showsonarmarker` of location types, bot sonar report,
   flashing docking button, sonar markers for AI targets, caves, minerals; manual steering ignores the helm skill;
   **Bumps outposts at 1–3 m/s: by its source the original does the same** (`engine-steering.md` §9.7; an install test
   recomputes the original's formulas up to the contact, largest difference 0.0006 m/s²: avoidance starts 334 px away at
   3.8 m/s, stopping needs over 2000 px). It contradicts the user's memory: one try in the original is needed. User 2026-12-22, from memory of the original: its autopilot also gets
   confused at ice spires and does not always find a good path, but does not seem to hit outposts. Coordinator compared
   by reading, no difference found: exit point (outpost centre), usable waypoints, node reached and skip rules, wanted
   velocity, avoidance of other subs, speed cap, submarine borders. Not compared yet: engine force and ballast while
   braking, contact between subs, where exactly the hull touches (run `autopilot_install`, it prints every contact).
   Trace 2026-12-22 (Humpback, seed abyssal, end outpost only 1545 × 723 px at 66048,46600): the path's last node is
   66040,46591, i.e. inside the outpost, the one before the hit 65498,45965, 285 px below it, while the sub's top is
   487 px above its centre; avoidance starts about 200 px before contact at 1.5–3 m/s, too late to brake. Next: who
   owns those nodes (outpost ring, tunnel end), whether the original's links there are obstructed
   (`level-generation.md` §21.5), and the same run with a full-size campaign outpost.
   `enemy_ai::disabled_enemy_ai_does_nothing`: FIXED in the test. The fixture's light human is seen from about 290 px only,
   and a monster drops a target beyond that range (as in the reference); the test measured the drift, not the switch.
0-o. **Lighting, shadows, shaders (user request 2026-12-22): DONE, accepted by pictures and tests, not yet seen in the
   window.** `docs/audits/2026-12-22-parity-lighting.md` (§12 = state of each fix; the light limit A10 works since S3). The user's whitish line at the hull:
   turret lights were drawn a second time without the barrel's rotation and lit the white rim of the shell texture;
   fixed, sea and hull near turrets are darker now, as in the original. No reflections or normal maps exist in the
   original. **Left**: sight fade at round start needs the opening camera pan (C3,
   with P2); worn sprites not clipped under suits (E5); greyed DLC covers in the settings (E6); helmet lights are drawn
   but no simulation parts (power, signals, fade at death; `exosuit`, `clownexosuit` dark); saved light ranges; to look at
   in the window: breach glow, docking, half-open door, ruin walls, turret beam across the hull, text labels on racks.
   `humpback_conditionals_evaluate` (vent fans) failed because nobody switched the reactor on (batteries off in the
   file; the last commit measures the same, no regression): the test now powers the reactor up.
0-q. **User request 2026-12-22: the launcher looks like AI slop; redesign it visually** — DONE, look accepted by the user
   2026-12-22 (ARCHITECTURE §14 describes it). Green enamel, engraved plates, a red start key on every tab, the boat
   from the icon on the Play tab; the original's title art is no longer shown. Layout and contrast tests in
   `abyssal-launcher`. Also fixed: debug builds of the launcher panicked on the first frame (texture deltas not cleared).
0-p. **Code mods (user question 2026-12-22, phase 7; Workshop survey: 635 items from the most-subscribed and code-mod
   searches, public Steam pages).** LuaCsForBarotrauma 729k subscribers. Of the 130 most subscribed about 30 name Lua,
   C# or LuaCs; 4 name C#: LuaCs itself, Soundproof Walls 2.0 (247k), Item IO Framework (60k), Material IO (50k).
   Next C# ones: ConditionBarsForInteractionLabels 35k, Hull Deformation 22k, In Game Character Customizer 20k,
   BaldFix 17k, Hunter's Genetics 17k, Barotrauma 3D 13k, Advanced AI 11k. Descriptions only, files not looked at, so
   C# use can be higher. Some new mods use the game's own C# plugin system (1.15, no LuaCs).
   **Decided by the user 2026-12-22, order inside phase 7** (ARCHITECTURE §18): content mods, one hook registry, Lua,
   Rust/WASM, C# last for a list of mods (first candidate: Soundproof Walls 2.0). Rust mods: folder `mods/`.
   Every code mod (Rust, Lua, C#): a switch in the launcher, off by default (user, ARCHITECTURE §7.5).
0-n. **Second parity audit (user request 2026-12-22): `docs/audits/2026-12-22-parity-submarine.md`**, 152 findings, 143
   confirmed by reading both sources, none seen in a running game. All belong to phase 5; tick them in the report.
   Packages for the next agents:
   - **S1 weapons: DONE** (accepted 2026-12-22 by tests, not yet seen in the window; `tests/weapons_parity.rs`). Left: shots at
     level objects with wall damage (no solid body), one call for a single ice wall in `round/level.rs`, `OnUse` of motion
     sensors (`clown.xml`). To see in the window: flak next to monsters, depth charges, loaded railgun shells, thrown grenade
     in water, one hit per crowbar swing, stronger knock-back, harpooned targets slowing down, spear taken out of a wall,
     chaingun barrels, charge glow, frame rate in big explosions (75 sparks per frag grenade instead of 19).
     Gotchas: delayed effects without `disabledeltatime` apply 1/60 of their value; a recovered spear keeps acting on its
     last victim until it hits something else; both as in the original.
   - **S2 bots and monsters, with A7 and A8: DONE in code** (accepted 2026-12-22 by tests, not yet seen in the window; the
     audits mark `[x]` tested, `[~]` without a test of its own: 32 entries). Left: circling (A14), patrol and play-dead
     poses (A15), held weapons of monsters, return from the abyss, pets; bots spotting enemies outside (A11) and
     crouching (A12) went to P1. To see in the window: crawlers leaping, spinelings shooting; the crew following into a
     docked outpost and back; a bot washed out coming back; bots reloading and not hitting friends; aiming in water and on
     ladders. Gotchas: with waypoints about 4 m apart a bot paces at an open door (the original's 2 m rule), so test
     scenes need dense waypoints; two workspace copies must not share one cargo target folder.
   - **S3 submarine: DONE in code** (accepted 2026-12-22 by tests, `tests/submarine_parity.rs`; not seen or heard in the
     window; W2's dust and O2 were wrong findings). **Left**: **the contents of linked submarines (drones, shuttles) are not saved**, only place and "left behind";
     motion sensors ignore level walls and other subs; G3 (item 7c); G1, F1, F2 are in item 7a.
     Also fixed: outpost corridors started with 30 % air, `play --outpost` had no power, shuttles stayed behind in a level,
     an effect without an inventory dropped its item in the world. Confirmed by tests: fire spreads in outposts (flames,
     smoke, damage), an outpost powers a docked sub (0.96 of nominal) and refills its oxygen.
     To see and hear: a breach, a wrecked door, weld seam, crowbar; sonar layout, pings, passive mode, jamming; docking shake;
     reactor alarm, fabricator hum; the light limit at a low value.
   Specs to correct first: report section 15 (`ragdoll.md` §12.1, `animation.md`, `ai-enemy.md`; test `warm_up_scene`).
   Not compared: the Farseer solver, sub-to-sub impacts, pets, network, DLC.
0-m. **Difficulty settings and Jovian radiation (user question 2026-12-22).** Compared with the reference. Fine: start
   money, shop prices, mission reward and experience factors, mission limit, start items, hostility in map generation,
   the radiation's advance per world step, radiated outposts, locked gates. Had no effect: vitality of crew and
   others, oxygen, fuel, repair failure harm, `WorldHostility`/`LevelDifficulty` conditions (infections from bleeding
   on High+): `sim/difficulty.rs`, DONE and tested; event difficulty by hostility too (EC1). Radiation harm on the way:
   `campaign/radiation.rs`, written, tests pending. Left: husk warning setting (no husk messages yet), pat-down probability (no pat-downs yet),
   shipyard price factor (with the shipyard).
0-l. **Feature request (user 2026-12-22): an autopilot that goes round ice spires.** The original's path ignores them
   and the sub is only pushed back, so it gets stuck. Plan: a separate setting beside the original's behaviour: path
   costs from damaging cells near the route, a detour through side tunnels, and a stop with the warning where nothing
   fits; needs an ADR (own behaviour, single player and host only). Default on or off: ask the user.
0-g. **Characters moved faster than in the original (user report 2026-12-22): DONE** (not yet seen in the window).
   Bare speeds were right; nothing slowed anybody down. Now: suit gaits (`<TriggerAnimation>`, animation.md §3.9),
   foot/hand injuries, limping, afflictions, `DisableRunning`, worn stats (combat suit +20 %, abyss suit −20 %):
   `characters/slowdown.rs`, `CharacterHealth::worn_stats`; test `a_suit_and_injuries_slow_a_human_down`.
0-x. **User reports from play, 2026-12-22 (after the commit of phase 5)**:
   1. Tab menu, mission tab: the location's type lies on its name (Russian, 1920×1080). Cause: heights came from the default
      font, not the text's own; the location's picture at the right was missing too (`tab-menu.md` §6.2). Changed in
      `hud/tab_menu/{build,campaign,mod}.rs`, `view/tab_campaign.rs`; test `the_mission_tab_shows_the_place`.
   2. Store: after "Purchase", the window that asks "buy now or deliver to the submarine" closes by itself as soon as the
      cursor moves onto it. Cause: not the cursor; the store recounts the items aboard every 1.5 s, and a changed count
      rebuilt the screen without the box. The rebuild now waits for the answer (`screens/store/mod.rs`; the shipyard had
      the same fault).
   3. Starting outpost of a new campaign: buying welding fuel and a fuel rod does not complete the task, and the player
      cannot leave the outpost. Cause of the first: `CheckPurchasedItemsAction` always answered no (never connected to
      the store). Connected now (`sim/events/campaign.rs`, `campaign/facts.rs`). Why the label to leave stayed away: point 12.
   4. Leaving while skipping the tutorial tasks: the question stays after the first click on its answer and closes only at
      the second, or never lets the tutorial be skipped (the text does not change, user's picture). Cause: a released
      mouse button counted as a click in every part of the interface that got the release, also where it was not pressed.
      The terminal below the question still had its mouse on "undock" and asked again. A release now counts only where the
      press was (`ui.rs` `input`, `viewer.rs` `hits`); this concerns **every window above another one**.
   5. HUD message on a reputation change shows a placeholder: "Репутация: [value] Коалиция Европы -1". The number now takes
      the placeholder's place (`view/campaign.rs`).
   6. People of the outpost walk into the player's docked submarine, put on the player's things and take them. **Fixed.**
      **When (user, 2026-12-22 20:1x)**: the outpost's walls are shot through and its rooms fill with water; then they take things.
      Reproduced with every outpost room 85 % full: the water carries residents through the docking port into the dry
      submarine. There they stayed for good: `idle.rs` `suitable_subs` accepted any submarine the bot stood in, and rooms
      farther than 2500 (weight 0) were no candidates at all. Now they go home as in the original (`ai-human.md` §13.2 step 8,
      §13.3; test `a_resident_goes_home_from_the_players_submarine`: 7 s). While the outpost is under water they stay aboard.
      **Ban (user decision 2026-12-22, deviation)**: aboard a player's submarine they find nothing to take, not even diving
      gear (`AiTweaks::dwellers_leave_players_items`, `ai-objectives.md` §11.2; test `a_resident_aboard_finds_nothing_to_take`,
      which also shows that the original's rule finds the player's things). Escorted people are exempt.
      Also fixed: "refuel items" (`objectives/loading.rs`) chose from every docked submarine. `npcs.rs` logs who of the outpost
      comes aboard or takes something there (`RUST_LOG=info`, lines "outpost:").
   7. Messages about skills, experience, money and reputation belong above the character, floating, not at the top of the
      screen with the red notices. Written: `hud/character/floating.rs` (`character-hud.md` §10.7; the numbers of one
      kind add up), used for all campaign messages. Also wrong before: a skill message showed the new level ("+17")
      instead of the gain ("+1").
   8. Conversations cannot be clicked on any more (**regression** of the fix of 4: the press never reached them, only the
      release). Cause: a conversation clears the held buttons every frame; the viewer now remembers the pressed mouse buttons by
      themselves (`mouse_down`). The camera no longer follows the mouse while a conversation or the command interface is
      open, and the character sits at 40 % of the height during a conversation (`camera.md` §3 step 4, §5).
   9. The discharge coil could not be heard. A status effect's sounds are only decoded when the effect first runs, and that
      first time stayed silent (`audio/weapons.rs` `effect_sounds`), so rare one-shot sounds were affected. Now such a sound
      waits up to a second for its file (`Waiting`). `a_vanilla_coil_draws_its_arcs` checks that the discharge asks for its
      sound; hearing it in the game is not checked yet.
   10. The hint box did not close at "Hide" when "disable hints" was ticked: with the hints off, `HintView::frame` stopped
      before the box had slid out. Fixed (`HintBox::visible`); test `a_hidden_hint_slides_out_with_hints_off`.
   11. Vertical corridors of outposts had no ladder (picture: a tall shaft with a fan, a person sits at its bottom). Ladders
      were never extended to the module above: the hatch cover that the generator disables still counted as a wall
      (`outpost/build.rs` `align_ladders`, spec `outpost-generation.md` §12.8). Fixed; `vanilla_outposts_generate` checks it.
   12. Coming up to the submarine, the yellow "leave the station" label did not appear at the top of the screen (user,
      2026-12-22 20:5x). Cause: the first outpost's objective "leave the outpost" is marked `canbecompleted="false"`; the mark
      was lost between the event engine and the interface, so the label waited for it for ever. Fixed
      (`ObjectiveView::can_be_completed`, `SyncRow::can_complete`); tests `what_cannot_be_completed_is_not_waited_for`,
      `the_way_out_opens_after_the_first_lessons` (install, plays the lessons through).
   13. The tutorial's task "man a gun" is not completed although the player used a turret and fired it (user, 2026-12-22).
      As in the original it waits for an **order** (`operateweapons`) to anybody of the crew. The original shows this by
      flashing the order in the command interface; ours did not. Written: `CommandWheel::highlight` (`event-actions.md`
      §11.6; test `an_event_points_at_an_order`); not looked at in the game yet, the nodes do not bounce.
   14. The tutorial's task "move the submarine" is not completed either (user, 2026-12-22 21:1x). In a real level the whole set
      of tasks runs and this one completes 42 m from the outposts (`leaving_the_outpost_completes_the_move_task`): **not
      reproduced**, cause unknown.
   15. Soft blue-green moving patches of light on the back walls inside an outpost (picture, user, 2026-12-22 21:1x): the glow
      of background creatures behind it. It was drawn with the characters' lights, after the rooms are closed off from outside
      light. Fixed: `CharacterFrame::background_lights`, before the hull fill (`world-rendering.md` §4.5 step 3); test
      `creature_light_stays_behind_the_hull`.
   Where the crew starts (user's question, 2026-12-22): as in the original the whole crew starts in the outpost if the submarine
      is docked to it, it is not hostile and its parameters allow it; else in the submarine (abandoned outposts, the last ones).
   16. The plasma cutter's working sound is not heard in water (user, 2026-12-22 21:4x). By the game's data it has one, in air
      and water alike; with the head under water every sound is muffled (600 Hz low-pass, same as the original), the cutter
      from -16 to -25 dB, so quieter but audible. Found by reading and fixed, not listened to in
      the game yet:
      - `sim/audio.rs` `item_audio` took the place of an item that was once picked up from the floor from its switched-off
        body, which stays where the item lay: its loop is out of range as soon as the holder is 7.5 m away. Whether this is
        the user's case depends on where the cutter came from. Test `a_tools_sound_goes_with_its_holder`.
      - `audio/mod.rs`: only `Holdable` and `RepairTool` played `OnUse` for a use; underwater scooters, the sprayer, buttons,
        levers and switches were silent (`sounds_on_use`, `world-audio.md` §6.6-§6.7).
   17. Circuit box window: only zooming works (user, 2026-12-22 22:0x). The middle button pans, but it is also the default key
      of the command interface, which opened over the box: the item flag `disablecommandmenuwhenselected` was not read. Alt +
      left button pans too; the movement keys of the original were missing. Fixed, not tried in the game yet: the flag and
      "mouse on an inventory" (`CrewModel::command_key_off`, `crew-and-orders.md` §7.1), the keys (`circuit_box.rs`,
      `circuit-box.md` §8.1).
   18. The arrows of the markers at the edge of the screen are wrong (picture: the red medical cross has its arrow above it,
      pointing left; user, 2026-12-22 23:0x). The arrow's picture points up and the original turns it a quarter further; ours
      did not (`indicators.rs` `place`, used by every such marker: orders, broken items, events, crew). Fixed; test
      `the_arrow_points_at_its_target`.
   Points 19–21, 24 and 25 are built and their tests pass (2026-12-23 00:2x); not seen in the game yet.
   19. Deconstructor and fabricator windows: dragging an item out moved the window; the expected results did not refresh after
      more was put in (user, 2026-12-22 23:4x). The press on a slot also started the window's drag, so the window followed the
      mouse and the item fell back into its slot: `MachineInput::on_inventory`. The result list was vertical, so only the first
      kind was seen: now a row, counts as `campaignstore.quantity`. Tests `a_press_on_a_slot_does_not_drag_the_window`,
      `deconstruction_results_stand_in_a_row`.
   20. Full output (user remembers that the original stops). By the reference the original's **deconstructor does throw the
      results on the floor** and goes on; only the fabricator refuses to start. Ours is the same, except that condition and
      quality were set after placing, so an item could miss its stack and fall: fixed (`spawn_prepared`), test
      `good_items_stack_in_the_output`. Stays as in the original (user, 2026-12-22 23:57).
   21. Bots did not react to a plasma cutter or a welding tool: damage of status effects was never reported to the AI
      (`effects/apply.rs` `report_hurt`), and the attacker's memory did not count and fade as in the original
      (`reactions.rs`, `ai-human.md` §6.4–§6.5). Test `cutter_damage_is_reported_as_an_attack`.
   Points 22 and 26 to 39: built and tested 2026-12-23, in the same commit as the rest of 0-v; not seen in the game yet.
   22. A suit or mask put on by the player stays on after switching to another character (user, 2026-12-22). Measured on
      Humpback (`gear_comes_off_after_the_player_switches_away`): a free bot takes a suit back in about 30 s, a mask within
      5 s. **With an order or a priority of 50 and more (steering) the suit stays for good**: the original drops it there,
      ours keeps it by the user's earlier decision `return_diving_gear`. A wait order keeps the suit in both. The mask goes
      into the pocket always, unless the inventory is full. **Decision of the user
      (2026-12-23)**: a busy bot too puts it into a free locker; without one it drops it. Fixed.
   23. In a diving suit not all sounds are heard (user, 2026-12-22). By the code the rule equals the original's: a worn suit
      sets `LowPassMultiplier` 0.2 and every world sound is muffled at 600 Hz (`world-audio.md` §4.5), same filter. **Open**:
      find out which sounds, with `RUST_LOG=abyssal::view::audio=debug`.
   24. Flames and muzzle flashes are apart from the barrel (tools and weapons; user, 2026-12-22 23:5x: as in the original).
      Two causes found by reading: the place was measured before the submarine moved in the tick but turned into the
      submarine's frame after it, so in a moving submarine every flame lagged (`viewer.rs` `before`, `weapons.rs`,
      `repair_tools.rs`); the light of a tool stood at the end of the tick while the tool is drawn between ticks
      (`drawn_pose`). Not seen in the game yet. On a submarine that does not
      move the place equals the drawn barrel to 1 px (`the_flame_starts_at_the_drawn_barrel`).
   25. A bot said of itself that it is hardly wounded and repeated the line all the time (user, 2026-12-22 23:59). The
      original never says it of itself and once per wounded; fixed (`rescue.rs` `first_word`), test
      `small_wounds_are_mentioned_once_and_never_ones_own`.
   26. Characters an event wants examined had no yellow mark with an exclamation mark (user, 2026-12-23 01:5x). The mark is for
      near by (range -100 to 500), ours used the range of the other icons, which are seen from afar, so it never showed
      (`markers.rs` `visible_range`). Fixed, test `the_examine_mark_is_seen_near_by`.
   27. The deconstructor shows which materials will come out but not how many (user, 2026-12-23 02:0x, with a picture). The
      number's box was too narrow with the style's padding. Fixed, install test `deconstruction_counts_are_shown_whole`.
   28. The output slot of a fabricator blinks while it works, once at least one finished item lies in it (user, 2026-12-23
      02:1x, with a picture: steel). In the original it flashes only while the machine stands still; ours kept the flag when it
      started (`fabricator.rs` `flash_output`). Fixed, test `the_output_flashes_only_while_the_fabricator_stands_still`.
   29. A mineral mission shows `[resourcename1]`, `[resourcequantity1]` and `[handoverpercentage]` in its name and description
      (user, 2026-12-23 02:3x, picture of the mission list). The rule (`missions.md` §7.6) was never coded. Now in
      `missions/texts.rs` (`resources`, `name`, `header`, `plain`) for the map, the Mission tab, messages, the summary and the
      sonar. Fixed, tests `mineral_missions_name_what_they_want`, `no_mission_text_shows_a_variable`.
   30. The status monitor shows a piece of the outpost beside the submarine (user, 2026-12-23, with a picture). The blueprint was baked
      from the whole scene; now only from the sprites of the monitor's own submarine (`blueprint.rs` `baked`). Fixed, test
      `only_the_monitors_own_submarine_is_baked`. A docked shuttle is still not shown (known gap, spec §4.2).
   31. Characters sometimes pick up empty fuel rods of the reactor for no visible reason (user, 2026-12-23). Tidying is
      as in the original: the reactor's operator drops the spent rod, then somebody puts it into the reactor cabinet. Ours also
      took the reactor itself for the best storage (`unequip.rs` `find_container` read what fits, not `containablerestrictions`),
      so a rod could go back in and be dropped again without end. Fixed, install test
      `a_spent_rod_is_not_put_back_into_the_reactor`.
   32. The welding tool is not heard at all in a diving suit (user, 2026-12-23; the first example for point 23). **Not
      reproduced**, cause unknown. Checked link by link: the tool reports a use in each tick, with and without a suit
      (`a_tool_works_in_every_tick_with_and_without_a_suit`); our mixer plays its loop at -25.5 dB, muffled at -33.1
      (cutter -17.7 and -27.0; `a_muffled_tool_is_still_heard`), what a 600 Hz filter must leave. So it is duller and
      quieter, as in the original, and small loudspeakers hardly play what is left. Next: the user listens in the new build;
      if it is still silent, `RUST_LOG=abyssal::view::audio::out=trace` shows whether the voice starts.
   33. There is no sound when an item is picked up (user, 2026-12-23). The original plays the interface sound `PickItem` for the
      own character; ours only in the inventory window. New event `InteractionEvent::Taken`. Fixed, test in
      `picking_from_containers_and_the_floor`. The interface sounds are not muffled by a suit.
   34. The swimming sound is missing too; the user asks to check **every sound and the music in a diving suit** (2026-12-23,
      with points 23, 32, 33). **Open.** Compared by reading: muffle rule and 600 Hz filter, pool of 32 voices, water ambience (the
      swimming sound is this ambience, louder with the speed of the body while the head is in water), compression: all equal
      to the original; music is never muffled. The filter leaves the welder at -31.9 dB instead of -24.3, so audible.
      Next: a run that lists every voice with its gain while a suited character swims and welds (needs a build).
   35. A character floating in water does not turn after the mouse, it hangs stiff (user's question, 2026-12-23). Compared by
      reading: as in the original. In water the body turns to the mouse only while aiming; without movement only the head follows
      it within the neck's limits, legs and hands float slightly; the facing changes by swimming. Nothing changed.
   36. Do bots change empty tanks in the suit, welder and cutter, and reload weapons (user's question, 2026-12-23)? Compared by
      reading: yes, as in the original. Suit: at 0 % (below 10 % the bot already goes to safety; quirk of the original), own
      spare first, then the submarine's. Welder: before welding. Weapons: from the inventory, then fetched, in combat only.
      Cutter: bots use it only as a weapon, then it is reloaded like one. Fixed: with no good tank left a bot took an **empty**
      one (`diving.rs` `LEAST_AIR`), did not take gear or tanks of others in an emergency, and could not clear a wrong tank
      out of the welder. Fixed, install tests `a_suited_bot_changes_its_empty_tank`,
      `a_welder_without_fuel_gets_a_new_tank`.
      Also compared (user, same night): masks follow the same code as suits; battery weapons (stun baton, coil rifle,
      scrap cannon) are reloaded like others, but not the arc emitter (its weapon component names no battery); an empty
      battery of a scooter is changed from the bot's own pockets only; flashlights and hand-held sonars are never
      recharged by bots, in the original either. No differences found, nothing changed.
   37. **Decision of the user (2026-12-23)**: bots also change the empty battery of the arc emitter; the original's do not (our
      deviation, `AiTweaks::recharge_unnamed_batteries`, `ai-objectives.md` §10.12). The headset was meant too, but in this
      version of the game it has no battery. Fixed, install test `a_bot_changes_the_battery_of_an_arc_emitter`.
   38. The health window showed dozens of small icons over the body, and noise instead of the icon in the list (user,
      2026-12-23, with a picture). It was one buff ("Вдохновитель"): its icon is a cell of the talents' sheet (`sheetindex`),
      and `hud.rs` read only `sourcerect`, so the whole sheet was drawn, on the health bar too. One reader for all now
      (`crew.rs` `icon_source`, also used by `machines.rs`). Which conditions the window shows equals the original. Fixed, tests `an_icon_is_one_cell_of_its_sheet`, `affliction_icons_are_cells`.
   39. The texture compression setting says "(recommended)" in the game and the launcher, with a tooltip of ours (user,
      2026-12-23: BC7 saves much and nothing can be seen; the original's text warns of artifacts, which its DXT5 has). Keys
      `settings-recommended`, `settings-texture-compression-tooltip`; layout: `the_graphics_page_fits_in_every_language`.
   40. The effect "Вдохновитель" disappears and an empty circle takes its place (user, 2026-12-23, build `2330ef3`). The circle
      is the original's "+N" button: `hideiconafterdelay` effects move under it after 5 s. Its text was black on black (colour
      of the button instead of the `GUITextBlock` inside its style), and the hidden icons closed while the mouse crossed the
      gap to them. **Fix written, not compiled and not tested** (the user stopped the build): `hud/character/health.rs`
      `button_text_color`, `hover_area`, two new tests; `hud/character/mod.rs`; spec `character-hud.md` §6.5.
      Asked: the talent reaches the captain too (`allowself="true"`; `friendly_crew` includes the owner), read in the code.
   41. The original shows a blue message with the location at the start of a round, ours does not (user, 2026-12-23). True: the
      lines of `round-flow.md` §6.1 steps 1–2 (outpost: "Location: X"; journey: biome, "Destination: X", "Mission: Y") were in the
      spec only. Written: `view/round_lines.rs`, shown once per round by `CampaignHud::notices` through the message queue that was
      there already. Not seen in the game yet.
   42. Found by a test (2026-12-23): two threads that compress the same picture at once wrote one temporary file; an entry of the
      texture cache could fail or be damaged. Fixed (`texture_load.rs` `put`), test `many_can_store_the_same_entry_at_once`.
   43. The original's console remembers the commands that were typed, and what they switched on stays on in the next mission; ours
      forgot both with every round (user, 2026-12-23): ours was made anew with every screen. Fixed: `ConsoleCore::memory`/`recall`,
      `play/console.rs` `ConsoleFeed`, `view/console.rs` `KeptSwitches`; rules: `debug-console.md` §15.5. The line of sight and the HUD
      come back with a new round in the original too. Not seen in the game yet.
   44. The original seems to give more experience for a finished mission than ours (user, 2026-12-23). Compared with the user's
      saves of the original (`Harbor2.save` and its backups): **equal**. One journey: 5300 mk and 490 experience for each, ours computes
      252 + 148 + 90 for the same three missions (test `missions_pay_what_the_original_pays`); the first mission brought 144 in both
      games. Levels (450, then 500 more each) and the other sources of experience are the same too. Nothing changed.
0-w. **Final gate of phase 5, passed 2026-12-22 19:19**: fmt, clippy `-D warnings`, i18n-check, license-check; all ordinary tests
   (2864); every ignored install and graphics card test of the workspace in release, except
   `mods_hash_to_their_expected_hash` (needs a folder of mods, `ABYSSAL_TEST_MODS_DIR`). Parts that later edits did not touch
   ran before those edits. The release build starts: main menu, and Humpback at an outpost (7.0 ms a frame at 1920×1080).
   Gotcha: build many install tests with `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` and in a
   target folder of their own, else 50 minutes instead of 12; the slowest are `ai_install` (16 min) and
   `level_events_install` (14 min): run them beside the others.
0-v. **Optimizations without loss of picture (user asked for ideas 2026-12-22)**. **Order (user, 2026-12-22 night)**: first
   points 19–24 of 0-x, then every optimization of this item except PGO (phase 9); measure and build only while the user does
   not play. Facts: recording and submitting a frame
   takes 1 to 4 ms even in Ridge and Great Sea; the simulation tick (one thread, budget 16.7 ms) takes about 6 ms in a full
   level, with ticks of 17 to 24 ms in event journeys (measured while others compiled). So the simulation comes first.
   The user's own game, campaign start at an outpost, release, 2026-12-22 19:24 (frame limit 300, no vsync): thread `client`
   99 % of a core (simulation and interface share it, so a long tick also holds up the interface: check whether it is
   saturated or waits actively), `render` 59 %, everything else below 6 %; graphics card 98 % at its 60 W limit, 2.1 GB of
   its memory; 2.1 GB of memory, 2.5 GB at most.
   **Started 2026-12-22 (user: "do the optimization, the DLC, small fixes", in this order).** Measured again in an outpost,
   21 minutes in: `client` 99 %, `render` 68 %, card 64-87 %, 2.4 GB. The client thread does not spin: it sleeps when a frame
   is done early (`viewer.rs`, end of the loop). The user's settings (no vsync, limit 300) ask it for 300 interface updates
   a second, and `sim.snapshot()`, which copies the whole drawn world, is called several times in each for one list.
   **How to measure**: CPU per cent at a frame limit is worthless (the processor changes its clock with the load). Count new
   frames at full speed: `RUST_LOG=abyssal::pace=debug` logs them every 5 s; vsync off, limit 2000, Dugong at a generated
   outpost (`play --sub Dugong --reactor-on --outpost 7 --seed 1 --supplies-seed 1 --biome coldcavernsoutpost`). `samply` needs
   `perf_event_paranoid` 1 (the user's password); without it: `gdb` starts the game and samples the thread `client`.
   Results (same build flags): commit `564c346` **98 frames/s**; steps 1 to 3 **216 frames/s**:
   1. Precise queries instead of whole snapshots (`Simulation::hull_snapshots`, `wall_snapshots`, `drawn_characters`, ...);
      a snapshot of the characters no longer gathers all rooms and gaps (`Env::submarines`).
   2. `crew.rs`: order targets are looked for only when the command interface is or can be opened. `items/mod.rs`: item
      states, wires and lights are read once per tick, not per frame (`FrameInputs::fresh`).
   3. Tick: no copies of the holdable, projectile and conditional definitions of every item in every tick.
   4. Texture lookup without allocation (`texture_ids`, `sprite_of`), closed tab menu reads the crew four times a second:
      **250 to 300 frames/s** (2872 ordinary tests pass; the picture is the same but for the walking bot).
   The biome is drawn at random in this mode and changes the speed: give the run `--biome coldcavernsoutpost`.
   The simulation's tests with the game's files pass on this state (161, 2026-12-22 23:15). In the user's own game: 129 to
   328 new frames per second, median 170.
   **Night of 2026-12-23** (same scene; frames *shown* per second, `render:` in the log, not frames made): commit `7f2211b`'s
   code about **243**, now **315 to 330**; the client makes a frame in 1 ms instead of 3.4, renderer thread 65 % to 53 %.
   5. `abyssal_core::collections::{HashMap, HashSet}`: `rustc-hash` everywhere (new maps: `HashMap::default()`). A tick 9 %
      faster. The order of iteration is fixed now, nothing may depend on it.
   6. Tick: no strings and copies per component (`ComponentEffects::wearable`), armour only when what is worn changes
      (`armour.rs` `WornBefore`), no scan for connection effects where there are none. Humpback with crew and monsters
      2.65 ms to about 2.4 ms; `ai_install` `a_full_crew_and_monsters_keep_the_pace` prints a digest of the world: equal.
   7. Frames between two ticks reuse what the tick decided: item, door and wire sprites (`items/mod.rs` `Drawn`), labels,
      lights, doors, shots, descriptions of inventory items, who hears whom. One character is asked for alone
      (`snapshot_one`, `character_brief`).
   8. `scene_list.rs`: only the scene sprites the camera can see go to the graphics card, neighbours merge. Not a pixel
      differs (`level_gpu` `leaving_out_unseen_sprites_changes_no_pixel`).
   9. `logging.rs`: `log` records of the graphics library stop at the shown level (they took 19 % of the renderer thread).
   10. Without a frame limit the client begins a frame when the renderer took the last one (`pacing.rs`).
   Tools: `RUST_LOG=abyssal::gpu_times=debug` gives the time of each pass on the card (`gpu_times.rs`): 1.87 ms a frame in this
   scene (background 0.51, scene 0.39, light map 0.32, final 0.26, back structures 0.19). `LD_PRELOAD` sampler with 1000 stacks
   per second and thread names: scratch `bench/tick/samp2.c`, `gprof.py`, `gsym.py` (needs `force-frame-pointers`).
   The real release build (fat LTO) shows **370 frames/s** in this scene, client 60 %, renderer 53 %, card 90 %: the card is the
   limit now. From the start of the program to the first world frame 3.1 s (1.0 opening the card, 0.36 pipelines, 0.44 textures).
   Checked on this state (2026-12-23 01:24): fmt, clippy, licence, 2882 ordinary tests, 163 simulation and 65 client tests with
   the game's files. Points 19–25 of 0-x are in the same commit.
   **Early morning of 2026-12-23: the rest of this item** (user: "all optimizations but PGO"). Same scene, same flags,
   nothing else running: **about 325 to 400-410 frames/s**, graphics card 1.68 to 1.44 ms a frame, tick of the hurried
   journey 7.4 to 5.6-5.8 ms (`a_hurried_journey_keeps_the_pace` prints a digest of the world: unchanged), private and shared
   memory together **2198 to 904 MB, peak 2616 to 1114**; the card 2085 to 1829 MB, with texture compression 1061.
   11. Card: what an opaque back wall covers is not shaded (`world/cover.rs`), dark and off-screen lights and the unneeded
      water copy are left out.
   12. Tick: `sim/having.rs` picks the items with a component in one look; the power net is taken out of the world only for
      the parts that use it; rooms are looked at in the physics step only when somebody outside touches a hull (`env.rs`
      `Outside`); motion sensors no longer make a full snapshot of everybody.
   13. Long ticks: `EntityIds` remembers up to where all ids are taken. Each creature and each breach walked through
      thousands: 80 ms of the first tick, 20 ms of a crash. (Measured before the fix: 214 and 60 ms at most in a level with
      monsters, 5 to 19 otherwise.)
   14. View: items are read on three threads of the view's own after a tick (`items/mod.rs` `refresh`); one snapshot of the
      characters per frame instead of eight.
   15. Memory, by size: the blueprint of the status monitor kept 259 MiB of decoded pictures (now baked in the background
      when a monitor is opened, ADR 0027 §4); mimalloc kept what sleeping threads had freed (`memory.rs`, ADR 0024: the
      **only `unsafe`** of ours, three calls of mimalloc's own functions); glyph pages two times and four bytes a pixel (160
      MiB); trees of all outpost modules (170 MiB, now the packed files, `SubFile::pack`); sounds as `f32` (now `i16`);
      about 15 copies of the game's texts (`TextLibrary`); every music file that ever played; textures of the last round.
   16. Sounds decoded in one round serve the next (`KeptSounds`). The launcher's "frames in flight" did nothing, now it does.
   17. Building a level: the mass of a static body was added up again for each of its thousands of fixtures (88 % of the
      time). Kept as a running sum, bit for bit the same (`World::add_mass`): from the start of the program to the first
      picture 3.4 s instead of about 6, and 2.9 instead of 4.6 (`--level seed1`, `seed2`).
   18. Path search with a heap instead of a look through all nodes for each step; same paths
      (`the_heap_finds_what_a_full_look_finds`).
   19. One copy of a picture on the card for the scene, the characters and the interface (`shared.rs`, ADR 0023 §2): 2085 to
      1829 MB without texture compression.
   20. Loading: texts of all languages in parallel, no copies of the module trees, parsed files freed in the background.
   **The rest of the list, measured (user, 2026-12-23: "all of it, but PGO")**, dropped where the numbers show no gain:
   - Level generation on several threads: the generation itself takes about 100 ms after point 17.
   - Physics islands in parallel: the solver is 0.7 % of a tick (0.05 ms); waking threads costs more.
   - Cache and budget for paths: 0.15 % of a tick. Spatial grid: looking for things nearby is 0.05 %.
   - Cache of parsed XML: all XML takes 235 ms of processor time, about 20 ms on twelve threads, of 3 s.
   - Texture arrays (all sprite textures in one binding): written whole, the picture identical to the pixel, frames the same
     (408 against 410) and recording slower (0.31 against 0.28 ms, in a level 0.42 against 0.28): wgpu goes through all
     bound textures again. An earlier test with one white texture had promised 22 %; that was cheaper sampling.
   - Finishing the command buffers on a second thread: 353 against 350 frames/s, more processor time.
   - Smaller GUI atlases: not made smaller; point 19 saves more.
   Already there: BC7 on by default, saves written on their own thread.
   **Second pass (user, 2026-12-23: graphics memory of the interface, heavy scenes, the card by pass, compressed pictures of
   the interface if it does not catch the eye; then the DLC, 0-t).** The user works in another session at
   the same time: build with 4 threads at `nice 19`.
   21. The card's memory is taken in blocks of 32 MiB, not 128-256: at an outpost with compression 1061 to 789 MiB on the card,
       main memory about 900 to 770 (ADR 0023 §2).
   22. Glyph pages take two bytes a pixel; the menu's large pictures leave the card in a round (ADR 0027 §2-3); the interface
       shares the world's textures also when these have mipmaps, and is compressed with the same setting (ADR 0023 §4).
   23. Heavy scenes, scratch `bench/heavy.py` (console commands through `--step`), Berilia in a level with two outposts and two
       wrecks at difficulty 80: with 7-13 crew only 10-30 frames/s, with 32 monsters 7. Every bot looked for broken devices in
       every hull it sees by asking each of all items for its hull (13 % of the thread): now the broken ones first
       (`broken_devices`). `item_hull` uses the kept rectangles; `having.rs` keeps the items sorted by kind while the list of
       items stays (`ItemKinds`; compared with a full look in debug builds); level objects are read into last tick's lists.
       Longest tick 49 to 16 ms; frames with the crew about 22 to 38, with monsters 7 to 20-40.
       What is left is flat: a tick there is 8-10 ms, more than half the walk over all items (signals 15 %, effects 12 %,
       lights 7 %, conditionals 6 % of it), plus 2-3 ms of sounds and views, plus 4-6 ms for the frame after a tick. More would
       need the simulation on a thread of its own beside the frame's (now both on `client`): a large change, the user decides.
   24. The card by pass, usual scene 1.2 ms a frame: light map 0.26, final 0.25, background 0.17, scene 0.16, post 0.14, back
       structures 0.11, the rest under 0.05 each. Nothing stands out. (In heavy scenes it shows 6-8 ms: with so few frames it
       probably lowers its clock; not checked.)
   25. Result in the usual scene, the user's settings (compression, mipmaps), before to after the second pass: card 1061 to
       565 MiB, main memory 920 to about 790 MiB, frames the same. The compressed copies are made at the first start.
   Checked after the second pass (2026-12-23): fmt, clippy, licence, i18n, 2903 ordinary tests, all 381 with the game's files (with
   `abyssal-sim` checking `ItemKinds` against a full look), 31 on the graphics card.
   Checked before the second pass (2026-12-23): fmt, clippy, licence, i18n, 2898 ordinary tests, all 370 tests with the game's files, 28
   on the graphics card.
   Longest ticks in levels with monsters: first tick 94 to 39 ms and 214 to 83 ms, a crash 60 to 31 ms.
   Tools, scratch `bench/`: `run.py` (frames), `mem.py`, `memline.py` (memory by kind, over time), `spikes.py` (what long ticks
   did), `lvl.sh` (loading a level). Never compile while measuring. PGO: phase 9.
   Frame limit (user, 2026-12-22): without vsync there is none by default (`settings.md`); game view and renderer run freely,
   a frame is drawn once (`GuiRate::game_tick`, `render.rs` `IDLE_REDRAW`).
   Nothing here may change results (RNG order, item order, floats: no FMA) or pixels (render check "identical").
   1. Simulation: a span per tick stage and per component type, then the hot spots; path searches (cache, search budget,
      off-thread only if the answer arrives at a fixed tick); spatial grid for entity lookups; skip idle items without
      signals or power; read-only passes and physics islands in parallel with sorted merges; no allocations per tick.
   2. Graphics card: timestamp queries per pass first (there are none); then draw only what is on screen, scissor lights to
      their circle, skip full-screen passes with nothing to do, bindless textures against bind group changes.
   3. Memory: BC7 on by default after a comparison by the user, unload textures of the last round, smaller GUI atlases.
   4. Loading: cache parsed XML (keyed by hash and version), pre-decoded sounds, level generation stages in parallel.
   5. Build: PGO with a campaign round as training, fat LTO for players. Not x86-64-v3 (ADR 0024).
   6. Smoothness: frame pacing, lower latency (`frames_in_flight` 1 as an option), save writing off the tick.
   When: the tick spikes too are **not** part of phase 5 any more (user 2026-12-22: finish quickly; last measurement: longest
   254 ms, while others compiled); **all of it right after the commit of phase 5, before the DLC (user decision
   2026-12-22)**, starting with the simulation; PGO stays in phase 9.
0-u. **Exact comparison with the original (user idea 2026-12-22: "bit for bit")**: comparing machine code or bytecode is
   pointless (C# against Rust); compare the *results* of the same input. There: random streams, an unchanged submarine
   and save written back byte for byte, the campaign map of a seed against a fresh save of the original
   (`map_install` `generate_a_fresh_1_15_save`). The probe of ARCHITECTURE §15 does not exist; it must not load the DLLs
   of the install in Downloads (rule: its executables are never run). Reference data therefore comes from saves the user
   makes in the original. Run 2026-12-22 16:59 on `Abyssal-test.save` (seed `GqfhZXJo`): 138 locations and 209 connections equal
   in every field, except the secondary faction of 6 locations and which mission a place gets: the original draws both on
   its unseeded stream, so they differ between two runs of the original too. Expected numbers in `map_install` now come
   from the save (they were those of the 1.13.4.0 one). Wanted (user: "later", do not ask again
   before phase 5 is committed): 2 or 3 fresh campaigns with other seeds, and one after a finished round. Network
   messages byte for byte: phase 6. Physics is compared with tolerances, not bit for bit.
0-u1. **Needless copies in memory (user, 2026-12-23): DONE 2026-12-24.** Measured with the save `Harbor` (DLC on), private
   and shared memory with what is swapped out: 709 to **580 MB**; what our code holds: about 420 to 276 MB (of the difference some 30 MB
   were pictures being compressed in the first run only). Found with a watching allocator that remembers a call stack every 128 KiB (scratch
   `bench/heap/`: `mkheap.sh NAME`, `heap.py`, `sum.py`; `regions.py` for the whole process: **count swap too**, else the numbers
   depend on what else runs).
   - Item definitions were copied for the simulation (all) and the wiring in every round: `MapPrefabs::items` is a list of `Arc`s.
   - GUI styles and fonts were copied for each of 17 windows: `Content::styles` and `fonts` are shared.
   - Letters stayed in memory after they were on the card (47 MB): `AtlasPage::forget_uploaded` (ADR 0027 §2).
   - Music files were read whole (49 MB, up to 30 MB on the client thread at once): read while they play (`spawn_stream`).
   - All 13 languages lay unpacked, English twice: `PackedTexts`, `Language` (`abyssal-l10n`).
   - Saved DLC resources kept their XML: only what we do not know (`Held::unread`).
   Left as they are: 275 decoded sounds of a round (104 MB, no copies), XML of definitions (27 MB, read by many parts).
0-u4. **Lights (user, 2026-12-24: "speed up the light", "what else could the graphics card draw", "can the steps of shadows made on the card not
   be removed"): DONE.** Shapes of lights are kept until something moves, not made for lights nobody sees, and computed faster with
   the same bits. Berilia at an outpost 104 to 231 frames/s, crew of 13 64 to 100. Answers with numbers in ADR 0016 (addition): shadows on
   the card would have no steps with a test per pixel, but differ from the original and win nothing any more; nothing else is worth moving.
   User decision 2026-12-24: shadows stay as in the original.
0-u3. **All results are written down for the comparison with the original (user, 2026-12-24): `docs/MEASUREMENTS.md`**, with conditions, how
   the scenes are started and empty columns for the user's numbers of the original (saves `Harbor` and `Abyssal-test`). In short, commit
   `2330ef3` to now: 32 monsters 14 to 41-59 frames/s, crew of 13 15-50 to 54-118, `Harbor` 409 to 422-476; memory about a quarter less, the
   card 1061 to 597 MiB. **Next to look at**: the 1100 MB while loading. Measure while the computer is quiet, and
   only one game at a time (`pgrep abyssal`, the measuring builds have names of their own).
0-u2. **Spread the load over all cores (user, 2026-12-23): DONE 2026-12-24 (ADR 0031).** In heavy scenes the ticks fill 60 % of
   the `client` thread, what is left makes the frames. Now beside each other: sounds and reading the items after a tick, particles;
   in a frame the items, and the interface with labels. Drawn only near the view; submarines more than 6000 px away are not read. Twelve
   more kinds of items in `having.rs`, marked turrets, only level objects that can change. Numbers: 0-u3.
   Not done, with reasons in the ADR: the tick on several threads, the simulation on a thread of its own. Already tried without gain: a
   second recording thread, physics islands, level generation.
   What is left on the client thread is flat (profile with `hprof.py`, `heap/tickdeep.py`): it still waits about 6 % for the reading.
   **Checked 2026-12-24**: fmt, clippy, licence, i18n, 2982 ordinary tests, all 472 with the game's files (`abyssal-sim` with debug
   assertions; the speed test of the DLC's video only on a quiet computer).
0-t. **Home & Harbor DLC (user asked 2026-12-22)**: its data loads as a package (items, creatures, outpost modules, events,
   missions, talents); plants work. Its **own mechanics do not**: they live in its C# plugin. Nothing in our code for the
   outpost building and management screens, resources and economy, technologies, dwellers, item catalogs, singularity
   reactor, rocket launch, map shortcuts; 14 item components and about 20 event actions are only recognised and reported.
   So its story cannot be played to its end. The plugin's source is public in the reference repo (164 files, `DLC/`),
   nothing needs decompiling. Steam ownership (`checksteamappownership`) is read but not checked yet (no Steam layer).
   **Plan (2026-12-22)**, sized by the public source (`DLC/Home & Harbor/`: 164 files, 38,400 lines; the largest are the
   outpost builder, resources and their generators, dwellers, workstations, the management windows). Each step: spec
   (`docs/specs/home-harbor/NN-*.md`), code, sounds, layout tests in en/ru/de, saves both ways.
   1. Content files of its own (resources, technologies, purchasable modules) and the campaign data it saves
      (`PersistentOutpostData`, `CampaignSaveLoadHooks`): read, keep, write back unchanged first.
   2. Resources and economy: kinds, generators, limits, the daily step, log; its event actions (`ModifyResourceAction`,
      `CheckResourceAction`, `TryTriggerResourceMissionAction`, ...).
   3. The player's outpost: founding or taking it over, building and removing modules, item swap; crew start inside the
      submarine for its missions (below).
   4. Dwellers, workstations, facilities, creatures and ranching.
   5. Technologies and research.
   6. Windows: management, overview, resources, builder, dwellers, technologies, item swap, map tooltip and shortcuts.
   7. Item components: singularity reactor, item catalog and blueprints, link tool, turret control panel, infestable vent,
      launch button; the ending.
   **State 2026-12-23**: step 1, spec `docs/specs/home-harbor/01-data-and-saves.md`; code `abyssal-content/src/home_harbor/`:
   all nine content types (resources only their common fields), research state with saving, a module file's openings, the storage
   of exchanged items. 11 tests, and `home_harbor_install` on the DLC's files (120 resources, 34 technologies, 165 modules of
   which 45 are sold). **Not connected yet**: nothing in the game reads `HomeHarbor`; campaign and locations do not take their
   part of the save (they keep it unchanged as unknown data).
   **User 2026-12-23**: read the public source directly and write the code from it (own structure, nothing copied); only short
   notes in `docs/specs/home-harbor/` instead of long specs.
   Step 2 begun, notes `02-resources.md`: definitions `home_harbor/economy.rs`, behaviour `abyssal-world/src/home_harbor/`
   (amounts of all kinds, conditions, changes, indicators, prices, tax, temporary effects, log, save; which items an amount
   stands for; generators and recipes in a world step); 16 tests, and `home_harbor_install`: 100 world steps at six kinds of
   outposts, all 35 generators and 68 recipes of the DLC. New for all packages: `ItemExtensions` files are read
   (`prefabs/extensions.rs`), their components stand in `ItemPrefab::added` and are not made by the simulation yet.
   Missing in step 2: placing and counting items in the live outpost (second half of `ItemResource.cs`), workstations and
   inhabitants (`WorkstationComponent.cs`, `OutpostDwellerManager.cs`), sending the missions (`Stock::world_step` only reports the
   triggers), the event actions `ModifyResourceAction`, `CheckResourceAction`, `TryTriggerResourceMissionAction`.
   **Connected (2026-12-23)**: `MapContent::with_home_harbor`; every `Location` has an `outpost` (`home_harbor/outpost.rs`: whose it
   is, wallet, resources, devices, generators, log), made with the map, read from and written to `PersistentOutpostData`, moved on by
   `campaign/world_step.rs`; what is not known yet (dwellers, creatures, pending modules, the built outpost) stays as it was.
   Connected too (2026-12-23, second part): prices and stock of the stores (`LocationStores::set_market`), wealth from money spent
   (`outpost::money_spent`, called by `services::pay` and the store window), research in the campaign and its save
   (`home_harbor/progress.rs`, `GameSession::home_harbor`), events `ModifyResourceAction`, `CheckResourceAction`,
   `CheckTechnologyAction`, `UnlockTechnologyAction` (`home_harbor/events.rs` in content and world; a question waits one tick for the
   campaign's answer). A new campaign equals the original's: all 128 locations and every amount that is not left to chance.
   Missions outposts send (`home_harbor/sending.rs`), by the world step and by `TryTriggerResourceMissionAction`.
   The live outpost is counted when a round starts there and when it is left: people, light, furniture, devices
   (`abyssal-sim` `sim/census.rs`, `home_harbor/counting.rs`; test `home_harbor_round_install`). `Harbor.save` was made before the
   original counted anything; `Harbor2.save` (standing in a city) has counts of three outposts: all fixed devices of the city equal ours
   (`the_devices_are_the_originals`), what differs can be carried. `ABYSSAL_DLC_JOURNEY` = a folder with copies: `before.save` (backup 0),
   `after.save` (backup 1), `there.save` (the save itself).
   The goods lie in the outpost's cabinets while the player is there, and what is taken or brought changes the stock
   (`abyssal-sim` `sim/supplies/stock.rs`, `home_harbor/stocking.rs`, `counting.rs` `arrive`/`depart`): 963 things against 967 in the save
   of the original. Not seen in the game yet.
   Events that resources start (`counting.rs` `start_events`; the DLC has three, all for outposts of the player).
   **Outposts of the player** (`docs/specs/home-harbor/03-ownership.md`, `ownership.rs`): an event makes one the player's and gives it back;
   try it with the console: `triggerevent testoutpostownership`. Shortcuts of a new map (`shortcuts.rs`) equal the original's, all 54.
   11 of the DLC's 28 event actions run now.
   **The outpost stays as it was built** (`03-ownership.md` §5–§6, `home_harbor/building.rs`, `abyssal-sim` `outpost/saved.rs`; test
   `the_players_outpost_stays_as_it_was_built`). The crew may rewire, take off and use everything there.
   **Devices that make resources, dwellers, workstations** (`04-makers.md`; `sim/makers/`, `dwellers.rs`, `neglect.rs`, `claims.rs`): ids and
   generators equal the original's (24 of 24 in the city of `there.save`); people keep their places over a save, work there, learn, produce
   while the player is away. Components of `ItemExtensions` are now parsed with the item (`ItemPrefab::added` is gone).
   Found on the way, for every campaign: an item made during a round could be written over the element of one that was gone when it got its
   id (`ItemSave::made_later`); items of an `<Override>` prefab were saved without `isoverride`, so mods' items lost their settings.
   **Building** (`05-building.md`; `abyssal-sim` `outpost/extend.rs`, `home_harbor/{orders,plan,moving,shop}.rs`): modules are bought,
   given up, joined, moved and taken down, devices exchanged, a module's faction changes shops and hires. Devices are exchanged when the
   outpost is saved and loaded again (the original: at once). Tests `a_module_is_built_and_taken_down`, `modules_are_moved`,
   `modules_and_devices_are_bought` in `home_harbor_round_install`.
   **Windows** (`06-windows.md`; `abyssal-ui` `screens/harbor/`, `screens/campaign_map/outpost.rs`; the client fills them:
   `view/services/harbor*.rs`): management with overview, modules, resources, people, research; the box on the map. Letters are now made
   at their size (ADR 0029). Tests `view/services/tests/harbor.rs` (en/ru/de, pictures with `ABYSSAL_SHOTS`).
   **Events** (`07-events.md`): every event action of the DLC, the services in talks, expeditions, the Descendants' spreading over the map,
   the DLC's ending.
   **Devices** (`08-devices.md`): turret lines, torpedoes with engines, cutting laser, Thales cannon, control panel of turrets, launch
   button, nests in vents, the shop at a workstation of one's own outpost (`store/own_shop.rs`).
   **Animals** (`09-animals.md`; `sim/makers/animals.rs`, `home_harbor/animals.rs` in content and world): pens, fences, growing, young,
   starving; creatures left in an outpost are there again. New for all: `SelectiveColliderComponent` (`misc_items/fence.rs`).
   **Link tool** (`08-devices.md` §9; `misc_items/link_tool.rs`, `view/link_tool.rs`) and **singularity reactor** (`10-singularity.md`;
   `machines/singular.rs`, `misc_items/singularity.rs`, window `hud/machines/singularity.rs`, picture bent around it
   `abyssal-render/src/world/pulls.rs`): tests `tests/singularity.rs`, `view/device_tests.rs` (install, pictures).
   Catalogs of furniture and devices (notes `11-catalogs.md`): buttons in the builder tab, window `hud/machines/catalog.rs` filled by
   `view/machines_catalog.rs`, buying in `home_harbor/catalogs.rs` (world), blueprints and taking back in `misc_items/furnishing.rs`, the
   preview while aiming in `view/placing.rs` (for every attachable thing, the client had none before). **Found on the way**: an outpost now
   belongs to the team its location type names (`outpostteam`: the player's own `Team1`, abandoned ones none); before, every outpost
   counted as `FriendlyNpc`, so the crew could put nothing up in its own outpost and its bots saw it as a stranger's. The team changes at
   once when the outpost is taken over, with the rules for theft and the crew's orders (`Simulation::set_outpost_team`). Materials in the
   player's own outpost now count for upgrades, modules and catalogs. **To watch in play**: how bots behave in owned and in abandoned outposts.
   Since then also (each with a test): ranchers feed animals and play with pets (`ai/objectives/ranching.rs`), the alert about too many
   animals, titles and talks of people at workstations (`makers/talks.rs`), travel by shortcuts (map marks, list
   `campaign_map/shortcuts.rs`, `home_harbor/shortcuts.rs`), the placing rules of `MissionActionExtended`, `forceteam1spawninsidesub`, no
   radiation with the DLC (setting greyed out), the hint about nests, creatures break fences in their way, and who joins or leaves by
   `NPCChangeTeamAction` gets or loses the crew record (this was wrong in the base game too: they were not saved).
   **Left of the DLC**: nothing known. The catalog opens in ~0.2 s in a debug build; to be measured in a release build.
   Nothing of this has been seen in the running game yet.
   **User report 2026-12-23**: the text in the box for the outpost's new name ("Port Abyssal", picture at 1280x720) is not in the
   middle of its height. Measured: 3 px above the letters, 6 below (1920x1080: 6 and 7). The original's own formula gives the same
   there (box 25 px, line 16.2 px, each cut to whole pixels), so it stays; not compared with a picture of the original. Found on the way
   and fixed for every window: a block's middle and half the line height were cut to whole pixels together instead of one by one
   (`abyssal-ui/src/text.rs` `first_line`), which put other labels a pixel too high.
   **User report 2026-12-23 (second), pictures of the management window at 1280x720, all three fixed (seen on new test pictures)**: (1) the heading "Пища" of a shelf in the
   resources tab lights up only between its icon and its arrow, its number "20" is small and off the line of the name; (2) the box with
   the balance: "1,073,741,823 КРЕД." is squeezed into it; (3) text is smeared at 1280x720, in every window: text that is made smaller
   to fit stretches ready letters (`abyssal-font/src/gpu.rs`, `scale`) instead of drawing them at the smaller size.
   **User report 2026-12-23 (third), picture of the list of modules at 1280x720, fixed (seen on new test pictures; three equal names are the
   game's own translation)**: the tick box "Показывать только изученное" lies on
   the heading "Администрация"; the places for the modules' pictures are empty (the painter of test pictures could not draw made
   pictures; to be checked on a new one); three modules in a row are called "Базовый модуль".
   **User report 2026-12-23 (fourth), picture of the pen in the filter of the modules, fixed (seen on a new test picture)**: in the original a cross that clears the
   text stands right of the pen (`createClearButton`); the ragged edge is the painter of test pictures (nearest texels).
   **User report 2026-12-23 (fifth), picture of the control panel of turrets (window being written, not in any build yet), fixed (seen on new
   test pictures in three languages)**: the
   button "Огонь" lies over the panel's name, and the knob on the left is missing. The name's block had no height of its own; the knob's
   picture was not found because `%ModDir%` in the kept elements of components was never expanded (`prefabs/item.rs`, now `with_paths`):
   this hit every picture and sound that the client reads from a component of the DLC or of a mod.
   **User report 2026-12-23 (sixth), test pictures of the link tool (not in any build yet)**: the lines look wrong. Compared with the
   source: the original draws links and squares in the world (3 px at zoom 1, larger when the camera is nearer, lit like the room) and
   tints the whole thing under the mouse; ours were 3 px on the screen, unlit, with a rectangle for the thing. The links of the test
   room lay almost on each other. Fixed, seen on new test pictures at two zooms (`view/link_tool.rs` `add_to`, `items/mod.rs`
   `tinted`; test `a_link_tool_joins_cabinets_and_machines`); not seen in the running game. Asked again (user, same night): why the
   lines have stairs. The picture was made without anti-aliasing; the original has none either (`PreferMultiSampling = false`). Our
   setting for it (off by default) works on the finished world, so now on these lines, too (seen on a picture with SMAA). Offered to
   the user: soft edges for these lines in any case.
   **User report 2026-12-24 (seventh), picture of the warning buttons of the singularity reactor's window (not in any build yet)**: at
   1920x1080 "Стабилизатор" is torn in the middle of the word, three lines stick out of the button. Also seen there: the labels beside
   the warning lights are far too small. Cause: the shrinking of wrapped labels counts the lines of the larger size. Fixed for this window
   (`Ui::fit_words`: the largest size at which every word is whole); `text_problems` now reports torn words in every layout test.
   **User report 2026-12-24 (eighth), picture of the same window at 1280x720, no words**: seen on it: labels beside the lamps cannot be
   read; letters of small text stand unevenly ("Интенсивность подпитки"); the wanted curve in the right half of the field can hardly
   be seen. Fixed: small letters stand on quarters of a pixel (ADR 0029, every window); lines and areas that are partly transparent
   took their opacity twice (`widgets.rs` `line`), so the wanted curve, the docking strips of the sonar and the red zone of the
   ordinary reactor's temperature were fainter than in the original. The tiny label of the power lamp is as small in the original.
   **User report 2026-12-24 (ninth), the same window at 1280x720**: the lamps and switches look coarse (large pictures are shrunk to a
   third with four texels a pixel, thin parts get lost), and the label "Энергия" over the power button cannot be read. The user wants
   both better than in the original. Fixed: shrunk pictures count all their texels in every window (ADR 0030, `sprite.wgsl`, test
   `shrunk_gpu`); the power lamp's label takes the width it needs (`reactor_parts.rs`, both reactors). Seen on new test pictures; what
   the shader costs has not been measured in the running game.
   **User report 2026-12-24 (tenth), picture of the power button after the ninth fix**: the label is wider than the button's frame and lies
   on its upper line. Fixed: the frame is as wide as the label, lamp and label stand inside it over the button (both reactors, checked in
   en/ru/de by `power_problems` and `drawn_over_the_row`; the frame's picture is cut for a square and is stretched as a whole here). Found on the way: small capitals differed in height by a pixel ("STEUERUNG", the R), because each
   letter is hinted by itself and `Exo2-Bold.ttf` rounds the R up at some sizes; such a size now has its height from the nearest even one
   (`RasterFont::even`, test `capitals_are_equally_high_at_every_size`).
   **A save of the original with the DLC on**: the user's `Harbor.save` (2026-12-23, Heroic prefix, seed `rabCO3nB`, new campaign,
   128 locations, 64 with resources). Read a copy only. `ABYSSAL_DLC_SAVE=<copy>` runs `a_new_campaign_is_the_originals`
   (`home_harbor_map_install.rs`). `Home.save` (seed `bKUFE0lH`) is without the DLC: good for a fresh vanilla map (0-u). In the
   original's settings the DLC button names what it will do ("Включить" = it is off), and needs "Apply" and a yes to the warning.
   Gotcha: the original sorts identifiers in capital letters (invariant globalization), so `_` comes after `Z`; new outposts draw
   their amounts in that order.
   Not read yet by the round builder: `forceteam1spawninsidesub` (11 missions, all of the DLC: the crew starts in the
   submarine also at a friendly outpost).
   **User decision 2026-12-22: after phase 5 and the optimization pass (0-v), before multiplayer** (`docs/ARCHITECTURE.md`,
   phase 5b).
0-e. **Cursor audit (user request 2026-12-22)**: `play/input_queue.rs` remembers the pointer, so every new screen
   (main menu, round summary, round HUD) and a rebuilt menu (resolution change) shows the cursor at once; the HUD,
   store and pause cursors follow the pointer whoever takes the mouse; closing a menu hands the position back; a
   crosshair (turret, aiming) gives way to the cursor over every GUI part, not only the inventory; the main menu's
   cursor moves while a campaign is prepared. Loading screens draw no cursor, as in the original. Not yet seen in
   the game window. Asked again 2026-12-22 and checked by reading the code of every window: only the slides at the
   campaign's end had none although the original shows it there; fixed (`play/ending.rs`, `round-flow.md`), its test and
   those of the map, prompts, services and hints pass (29; `the_summary_fits_in_every_language` failed in the 15:22 build
   while leftovers A were changing the summary: run it again after their report). Without a
   cursor as in the original: loading, the slides at the campaign's start, a crosshair, `togglehud`.
0-d. **Quests (user report 2026-12-22)**: DONE below the window: conversation → mission at the location → "mission
   unlocked" box, saved and loaded (`abyssal-content/src/missions/`, `abyssal-world/src/map/missions.rs`,
   `campaign/{mission_action,event_requests}.rs`); reputation, money, skill, path and combat actions work. Checked on
   a copy of the original's 1.13.4.0 save: 9 missions come back, only `worldstepssinceunlocked="-1"` is added, as
   1.15.40.0 does. A mission just taken is not in the Mission tab (original rule); it will be on the map screen.
   Behaviour changes: events are seeded with |seed| (levels with a negative seed hash pick other events than before);
   a missing bool in `CheckDataAction` counts as false. Gotcha: `SetDataAction` metadata still lasts one round only.
   **Notice board** = the outpost flyers (`opdeco_hrflyers`): campaign-gated items could never be focused; now they
   can (`npc-interactions.md` §6.6; prompt, icon, install test `the_notice_board_offers_a_job`). **Encounters** are
   selected as in the original, but events ignored outpost module tags (NPCs and items spawned in random rooms,
   module triggers never fired): the tags now reach the events (`Simulation::set_outpost_module_tags`).
0-c. **"Leave outpost" menu (user report 2026-12-22)**: the frozen cursor over the destination picker is fixed
   (`view/viewer.rs`; the picker took the pointer moves), not yet seen in the game window. **Open: "not all of it is
   translated"**: every text key of the button, picker and round summary exists in the Russian texts, and place names
   such as "Echion Linea" are Latin in the original's Russian too; ask the user for a screenshot.
0-b. **Two lamps on one another (user report 2026-12-22, images/64.png): fixed**, not yet seen in the game window:
   the glow sprite, light-map sprite and light texture of a turned lamp now turn with it (`view/scene.rs`, test
   `light_sprites_turn_with_the_item`).
0-a. **Handcuffs (user report 2026-12-22, images/63.png): done, not yet seen in the game window.** Locked hands
   (`cpr-and-dragging.md` §2.6): `Ragdoll::lock_hands`, pose in `characters/humanoid.rs`, own inventory locked in the
   HUD. Left: turret AI skipping cuffed enemies (no auto-operate yet), escort/prisoner escape (`ai-objectives.md`
   §16), "bots break free of dragging" (not for cuffed ones), held items dropped on death (not done for anybody),
   guards spawning handcuffs when they have none.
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
     HUD lethal pressure, `hull_oxygen_fraction` for docking hulls). 14 H&H component types have
     no behaviour (state of the DLC: item 0-t; its source is public, no decompiling).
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
     message height), animated tiles in outposts SOLVED by the outpost power-up (user confirmed 2026-12-22); check that fire works and spreads in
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

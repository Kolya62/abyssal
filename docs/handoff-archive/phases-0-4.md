# HANDOFF archive: phases 0 to 4 (2026-12-20 – 2026-12-21)

Moved here unchanged from `HANDOFF.md` on 2026-12-25 (state of the commits up to `8d9badc` and the work
after it). "Now", "not yet", "uncommitted" and test counts mean the time of writing. What was still open is
listed in the live [`HANDOFF.md`](../../HANDOFF.md).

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

## Steps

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

## Questions answered

- Stair-stepped shadow edges (user report): fixed by ADR 0016 (light volumes at screen
  resolution).

- `audio.md` §8.3: Abyssal falls back to the system default device instead of the
  original's first list entry (the default comes first in Abyssal's list, so it is
  the same in practice).
- Decided 2026-12-20: mods stay where the original keeps them (`LocalMods`,
  Workshop folder) plus launcher-added folders; no own default mods folder. Sub
  editor stays in phase 8.
- Decided 2026-12-20 (`workshop-menu.md` §12): mod list in `config.toml`,
  presets in Abyssal's folder + the original's read-only, local-mod file
  operations disabled, code mods load only their XML content.

- Decided 2026-12-20: remote news/spam list off by default (opt-in), own main
  menu footer, analytics row hidden (ADR 0006).

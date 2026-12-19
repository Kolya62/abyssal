# HANDOFF

Read `AGENTS.md` first, then this file, then `docs/ARCHITECTURE.md`.
Update this file at the end of every session (rules in `AGENTS.md` §8).

_Last updated: 2026-12-20 (session 1: setup, architecture, phases 0 and 1 done; phase 2 in progress)._

---

## State

**Phases 0 and 1 are done; phase 2 is in progress** (main menu, settings menu,
message boxes, credits and tutorials panels done). What works:

```bash
cargo test --workspace
cargo xtask i18n-check && cargo xtask license-check
ABYSSAL_GAME_DIR="/home/nikolai/Загрузки/Barotrauma.v1.15.40.0/game" \
ABYSSAL_TEST_MODS_DIR=~/src/abyssal-test-mods cargo test --workspace -- --ignored
cargo run --release -p abyssal                       # launcher (default)
cargo run --release -p abyssal -- play               # game window (phase 1 demo)
cargo run --release -p abyssal -- launcher --screenshot out.png --tab mods --config <file>
cargo run --release -p abyssal -- play --screenshot out.png --config <file>
cargo run --release -p abyssal -- play --screenshot out.png --click 262,224 --hover 271,260
ABYSSAL_GAME_DIR=… cargo test -p abyssal-ui --test main_menu_install -- --ignored
cargo run --release -p abyssal -- check-install --mods-dir ~/src/abyssal-test-mods
```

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
  defaults, enums; not clamped on load) plus abyssal's `gpu` and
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
  drift, vignette, title + shadow (per-language override), footers (abyssal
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

### Known gaps after phase 1

- Audio device lists (needs the audio engine, `cpal`).
- Writing the original's `config_player.xml` (we only read it).
- Dependencies are checked against all installed packages; the original
  checks against the packages being enabled.

## Decisions made with the user

| Decision | Value |
|---|---|
| Project name | `abyssal` |
| Licence | GPL-3.0-or-later + Steamworks exception (`COPYING` downloaded from gnu.org); header in every source file |
| Porting model | like the Horizon project (Minecraft in Rust): read the original as a reference, write our own implementation, port ledger, parity tests against the original |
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
| Saves | original saves must work **both ways** (abyssal reads and writes the original format) |
| Multiplayer | must work **with original clients** and original servers, same game version (original protocol: Lidgren UDP + Steam P2P, Steam auth) |
| Physics | as close to the original as possible: own Farseer/Box2D-2.x-style solver, parallel by island |
| Repository | local git for now; will be pushed to a git host later |
| Wine / Proton | available on the user's machine (for running the original in parity tests) |
| Languages | all UI languages of the original (13, `i18n/languages.toml`) |
| UI | same as the original |
| Launcher | yes, with settings (`docs/ARCHITECTURE.md` §14) |
| Repo language | English for code, comments and docs; talk to the user in Russian |
| Rust | always the newest stable toolchain and edition (`channel = "stable"`, edition 2024 today, `rust-version` = current stable) |
| Steamworks | the licence grants an additional permission to combine with the Steamworks SDK (`LICENSE-EXCEPTIONS.md`) |
| `unsafe` | avoid; only where no safe alternative exists, isolated (`AGENTS.md` §3) |
| Spec first | every ported behaviour gets a spec in `docs/specs/` before code (`AGENTS.md` §8.1) |
| Broken mods | refused as a whole like the original by default; a lenient mode may exist |

## Environment

- OS: CachyOS (Arch-based) Linux, shell fish. `rustc 1.100.1`, `cargo` in `/usr/bin`.
- Project folder: `/home/nikolai/Рабочий стол/abyssal` (the path contains Cyrillic
  and a space: always quote it).
- **Game install** (version **1.15.40.0**, Windows build, includes the Home &
  Harbor DLC): `/home/nikolai/Загрузки/Barotrauma.v1.15.40.0/game`.
  Use it as `ABYSSAL_GAME_DIR`.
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

1. Rest of phase 2: New Game / Load Game / Host Server panels need specs of
   the campaign setup, the save list and server settings (pointers in
   `main-menu.md` §5.8–5.9); Mods tab (`workshop-menu.md` spec); cursor
   sprites; icon font; UI sounds once audio exists.
2. Settings menu gaps (`settings-menu.md` §13) and layout conversion of default
   letter keys (`key-bindings.md` §4).
3. Early spikes (spec first): `.save` round trip, Lidgren handshake with an
   original server under Wine, CoreCLR hosting, Farseer-style physics step.

## Open questions for the user

- Git hosting later: GitHub? Public from the start?
- Decided 2026-12-20: remote news/spam list off by default (opt-in), own main
  menu footer, analytics row hidden (ADR 0006).

## Gotchas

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

- The game in `~/Загрузки` is a Windows build; `Barotrauma.exe` and the DLLs will
  not run natively on Linux. The parity probe (`tools/parity-probe`) will need
  the .NET runtime with the managed assemblies, or Wine/Proton.
- Never commit anything from the install or the reference source (`AGENTS.md` §2.3).
- The copy in `~/Загрузки` has `steam_api64.dll.bak` and a `steam_settings`
  folder, i.e. a Steam emulator replaced the Steam library. Content files are
  fine as a data source, but Steam auth, P2P and the DLC ownership check will
  not behave like a genuine install, so multiplayer compatibility tests need a
  genuine Steam install (Steam is installed in `~/.local/share/Steam`).
  abyssal must not rely on or support emulators (`AGENTS.md` §2.3).
- The install ships HarmonyX, MonoMod, Roslyn (Microsoft.CodeAnalysis) and
  ICSharpCode.Decompiler: vanilla supports C# plugins itself. Lua comes from the
  LuaCs Workshop mod, not vanilla.
- Libraries in 1.15.40.0 (from `Barotrauma.deps.json`): Farseer.NetStandard 3.5.0,
  Lidgren.NetStandard 2012.1.7, Concentus 1.1.6 (Opus), Facepunch.Steamworks 2.4.1,
  HarmonyX 2.16.0, MonoGame 3.7.0, NVorbis 0.8.6, System.Data.SQLite.

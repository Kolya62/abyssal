# Loading screen (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the original
client's full-screen loading screen: when it opens and closes, the background image,
the overlays and decorations, the status line with the load percentage, the loading
tip, the "press any key" wait, the first-launch language picker drawn on it, message
boxes and input while it is open, audio, and the intro videos it can play (only as
far as needed to leave them out). Written in our own words; no code copied.
"Derived" = follows from reading the code and the data, not yet seen on screen.

Related specs: `main-menu.md` §2.2–2.3 (background placement/drift and vignette — the
same helper is used here), `ui-style.md` (fonts, sizes, upper-casing, wrapping, GUI
sampler), `texts.md` (text lookup, random variants, language selection), `random.md`
(unsynced stream helpers), `game-loop.md` §1.3 (client tick while loading),
`audio.md` §5 (music during loading), `content-packages.md` (startup load order and
errors), `settings.md` (`language`, `enablesplashscreen`), `gui-layout.md` (message
boxes, click semantics), `map-entity-prefabs.md` §2.8 (tiled draw).

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

## Sources

- `C/GUI/LoadingScreen.cs` (the whole screen: drawing, tip, picker, splash videos,
  loading coroutine wrapper)
- `C/GameMain.cs` (`LoadContent`, `Load` startup thread and its progress milestones,
  `Update` loading branch and close rule, `Draw`, `ShowLoading`, `ResetFrameTime`)
- `S/CoroutineManager.cs` (coroutine start, naming, stepping order)
- `S/ContentManagement/ContentPackageManager.cs` (`Init` progress ranges,
  `SetCoreEnumerable`, `SetRegularEnumerable`, `LoadProgress.Transform`)
- `S/ContentManagement/ContentPackage/ContentPackage.cs` (`LoadContentEnumerable`:
  UI style and text files first, per-file progress)
- `C/GameSession/GameModes/SinglePlayerCampaign.cs` (`LoadInitialLevel`, initial camera
  transition waiting for the screen to close)
- `S/GameSession/GameModes/CampaignMode.cs` (`LoadNewLevel` → initial level, `Missions`)
- `C/GameSession/GameModes/Tutorials/Tutorial.cs` (`Start`, `Loading`, `UpdateState`)
- `C/Networking/GameClient.cs` (round start with/without the loading screen)
- `C/GameSession/GameModes/MultiPlayerCampaign.cs` (initial camera transition wait)
- `C/Events/EventManager.cs`, `C/GameSession/HintManager.cs` (wait for the screen)
- `C/GUI/GUIMessageBox.cs` (`DisplayInLoadingScreens`), `C/GUI/GUI.cs`
  (`DrawBackgroundSprite`, `DrawMessageBoxesOnly`, `UpdateGUIMessageBoxesOnly`, cursor)
- `S/Map/Map/LocationType.cs` (`UsePortraitInRandomLoadingScreens`, portraits,
  `GetPortrait`), `C/Events/Missions/MissionPrefab.cs` (mission portraits)
- `S/Sprite/SpriteSheet.cs`, `C/Sprite/SpriteSheet.cs` (cells, frame count, clamping),
  `C/Sprite/Sprite.cs` (tiled draw)
- `C/Utils/ToolBox.cs` (`WrapText`), `S/Utils/Rand.cs`, `S/Text/RichString.cs`,
  `S/Utils/RichTextData.cs`, `S/Text/TextManager.cs` (`IsCJK`)
- `Libraries/MonoGame.Framework/Src/MonoGame.Framework/Graphics/SpriteBatch.cs`
  (flip effects swap texture coordinates only; read for behaviour only)
- `C/Media/Video.cs` (splash video playback; only what §10 needs)
- `C/Steam/SteamTimelineManager.cs` (timeline mode while loading; §12)
- `S/Settings/GameSettings.cs` (`EnableSplashScreen`)
- Install: `Content/Map/LocationPortraits/MainMenu1.png` (2160×1080),
  `Content/UI/MainMenuVignette.png` (1752×2160), `Content/UI/noise.png` (512×512),
  `Content/Map/MapHUD.png` (2048×2048), `Content/UI/cursor.png` (28×38),
  `Content/Fonts/NotoSans/NotoSans-Bold.ttf`, `Content/Fonts/NotoSans/NotoSansCJKsc-Bold.otf`,
  `Content/Map/locationTypes.xml`, `Content/Texts/<Language>/*.xml`
  (`loadingscreentip`, `loading`, `pressanykey`),
  `DLC/Home & Harbor/Content/Map/locationTypes.xml`,
  `DLC/Home & Harbor/Content/Missions.xml`,
  `DLC/Home & Harbor/Content/Texts/<Language>/*.xml`,
  `Content/SplashScreens/*.webm` (only to name what is not played)

**Decided (user, 2026-12-21):** Abyssal plays the intro videos as the original does
(`video-playback.md` §7; superseding the earlier "no intro videos" decision). The loading
screen is shown exactly as in the original otherwise (§10).

Out of scope: the in-round campaign level transition fade and round summary
(`SinglePlayerCampaign.DoLevelTransition`; own spec later), the server lobby's random
portrait background (`NetLobbyScreen`, uses the same location flag, own spec), the
debug-build quick-start options, the analytics consent prompt.

## 1. When the loading screen is open

The client has one loading screen object, created at startup and reused. It is either
**open** (it replaces the selected screen for both update and drawing) or closed.

| Situation | Opens? | Waits for a key at 100 %? | Percentage shown? |
|---|---|---|---|
| Game startup (content loading) | yes, from the first frame | **yes** | yes (§3.1) |
| Single-player campaign: new campaign, loading a save, restarting after the campaign end screen (whenever a campaign must load its initial level because no level/sub is loaded) | yes | **yes** | no |
| Tutorial start | yes | **yes** | no |
| Multiplayer client: round start (server lobby → round) | yes | **no** (closes by itself) | no |
| Multiplayer campaign client: a new round requested while already on the game screen in a campaign | **no** (round loads without a loading screen) | – | – |
| Single-player campaign next level / outpost transition | **no** (a fade and the round summary, out of scope) | – | – |
| Sub editor "test" mode | **no** | – | – |
| Returning to the main menu, quitting a round | **no** | – | – |
| Level generation in general | only as part of the rows above | | |
| Dedicated server | never drawn (the loader just runs) | | |

Notes:
- The multiplayer client closes all open message boxes just before opening the loading
  screen for a round.
- "Waits for a key" is a single flag set by whoever opens the screen; the startup
  screen uses its initial value (wait). Opening for single player / tutorial sets it to
  wait; the multiplayer client sets it to not wait.

## 2. Lifecycle and timing

### 2.1 Client tick while open

From `game-loop.md` §1.3, made precise here:

- The draw call draws the loading screen instead of the selected screen, every frame,
  with the real frame time.
- Each fixed tick (1/60 s) while open: the tick accumulator is **reset to zero** during
  the tick and then the step is subtracted as usual, leaving it at −1 step. Consequence
  (derived): the next tick only runs once **two** steps of real time have accumulated,
  so at ≥ 60 fps ticks run at about **30 per second** and the total game time advances
  at about half of real time while the loading screen is open. At low frame rates (one
  frame ≥ 2 steps) one tick runs per frame. Never more than one tick per frame.
  (`game-loop.md` §1.3 step 4 says "exactly one tick per frame"; this section is the
  more precise statement.)
- In such a tick, unless an intro video is playing (§10): music/sound player update,
  message boxes update (§8); then the close check (§2.4); then the multiplayer client
  update. The selected screen is **not** updated: no world simulation, no GUI other than
  message boxes, no debug console, no pause menu.
- Coroutines, Steam callbacks, task completions and the sound manager still step in
  every tick (after the loading branch).

### 2.2 Startup sequence

1. Window and graphics are created; the loading screen is opened immediately and the
   **startup load runs on a separate thread**, so the screen keeps animating while
   content loads.
2. If no UI language is configured (`texts.md` §5): the Vanilla core package's text
   files are loaded on their own, the language picker (§7) is shown and the load thread
   waits until a language is picked; those text files are unloaded again and the choice
   is saved to the config.
3. The sound system is created (`audio.md` §5.10). The intro videos are queued here
   (§10, `video-playback.md` §7.1; Abyssal loads content in parallel from the start and
   starts the sound system early when intros are queued).
4. Content packages load (§3.1). Within each package, UI style and text files load
   first, so fonts and texts become available early: until the first UI style file has
   loaded no text is drawn at all; until a text file containing tips has loaded no tip
   is drawn.
5. Post-content initialisation with fixed progress milestones (§3.1), the main menu
   screen (or the crash-report screen) is **selected** while the loading screen is still
   open, then the state is set to 100.
6. "Press any key" wait (§2.4), then the menu shows.

### 2.3 In-game sequence (single player, tutorial, multiplayer round)

The opener passes a loader (a coroutine) and the wait flag.

1. Opening: wait flag stored, screen opened, state set to 0, and a wrapper coroutine is
   started.
2. Wrapper first step (in the same tick as the opening, because coroutines step after
   the code that opened the screen; derived): state := **−1** (no percentage), a new
   tip is chosen (§6.2), a new background is chosen (§4.2). Then it waits until the
   loading screen has been **drawn at least once**.
3. Next tick: the loader coroutine is started (it first steps in the following tick).
4. The wrapper waits while the loader runs, then sets state := 100.
5. Close check (§2.4).

The single-player campaign loader does all its work (round start including level
generation, selecting the game screen) in **one** coroutine step, and the tutorial
loader in two; so in the original the screen is drawn once with "LOADING..." and then
**freezes** until the round has been built (derived). The step-2 "drawn once" wait is
what guarantees that a frame of the loading screen appears before the freeze.
The multiplayer round loader yields often (it waits for server data), so its screen
animates.

### 2.4 Close rule

Checked once per tick while open, before coroutines step. The screen closes when all
of these hold:

- state ≥ 100;
- no intro video is playing or queued (§10, `video-playback.md` §7.2);
- either the wait flag is off, **or** (at least one keyboard key is currently **held**
  — any key, including modifiers — **or** the primary mouse button was *clicked*
  (released) in this tick, `gui-layout.md`) **and** the game window has focus.

Consequences (derived): a key that is still held when loading reaches 100 % closes the
screen at once; clicking only counts on release. Nothing else happens on that key: the
selected screen starts updating from the next tick, by which time key *hits* and clicks
of the closing tick are no longer reported, so the key press does not leak into the
game (a held key is of course still held).

Closing is a **hard cut**: there is no fade in or out of the loading screen.

### 2.5 What waits for the screen to close

While the loading screen is open the round does not run at all (no screen update). In
addition, these explicitly wait until it is closed: the single-player and multiplayer
campaign initial camera transition (and the campaign-start slideshow), the event
manager's round-start processing, the hint manager's hints, and the tutorial state
machine (which also waits for the level to finish generating).

## 3. Progress and status line

### 3.1 Startup progress (percentage)

The state is a number; the status line shows a percentage only when it is ≥ 0.

- Content package loading maps to **1…70**: state = 1 + 69 × p, where p ∈ [0, 1] is the
  overall content progress:
  - N = 1 + number of enabled regular packages (core counted once).
  - The core package covers p ∈ [0.01, 0.01 + 0.99/N]; the regular packages cover the
    rest up to 1.0. Inside the regular range each package to load gets an equal share,
    loaded in **reverse list order** (bottom of the mod list first).
  - Inside a package, after loading the file with index i (0-based, UI style and text
    files first, then the rest; plugin files first within each group) its progress is
    i / (number of files listed directly in the package) — so the first file reports 0
    and the last reports (n−1)/n (derived; files from conditional file groups count in i
    but not in n, so the value can exceed 1 for packages with file groups — a harmless
    original quirk).
  - When a phase finishes, its progress is reported as the end of its range.
- Then fixed milestones, in this order: **75** (core prefabs, game mode presets, saved
  subs refreshed), **80** (game screen, particles, lights created), **85** (main menu,
  crash screen, server list created), **90** (Steam stats; editors and test screen
  created), **95** (particle editor created), then the remaining editors, the menu (or
  crash screen) is selected, start-up message boxes are queued, **100**.
- Before the first progress report the value is the initial 0, but no text can be drawn
  then (fonts not loaded), so in practice the first visible percentage is ≥ 1.
- Abyssal: content loading uses the same 1…70 mapping. Abyssal's own post-content
  start-up work (registries, screens, GPU resources) is divided into five consecutive
  stages reported as 75/80/85/90/95, and 100 is set when the main menu is ready. The
  exact split is Abyssal's own (no parity test on timing).

### 3.2 In-game loads

The state is −1 for the whole load (the 0 set on opening is overwritten before the
first draw, derived), so the line reads only the loading text, then 100 → "press any
key" text. There is no progress bar, no spinner and no throbber anywhere on this
screen.

### 3.3 Status line text

- state ≥ 100: text `pressanykey` (vanilla English "Press any key to continue",
  Russian "Чтобы продолжить, нажмите любую клавишу").
- otherwise: text `loading` (English "Loading...", Russian "Загрузка..."); if state ≥ 0,
  followed by a space, the state rounded to a whole number (half away from zero; .NET
  `N0` formatting under invariant culture — values here never reach 1000, so no group
  separator), a space and `%`. Example: "Loading... 37 %".
- The whole line is **upper-cased** (culture-invariant, `ui-style.md` §4.2) before
  drawing and measuring: "LOADING... 37 %", "PRESS ANY KEY TO CONTINUE",
  "ЗАГРУЗКА... 37 %".
- A missing key gives an empty text (`texts.md` §3.1), e.g. " 37 %".
- (Debug builds show a quick-start text instead; not reproduced.)
- Font: **LargeFont** (`ui-style.md` §2; 32 px at 1920×1080 in English, BebasNeue;
  language overrides apply, e.g. Russian uses the Oswald override). Colour white.
  Position: top-left at (trunc(0.05 × W), trunc(0.75 × H)) — (96, 810) at 1920×1080.
  Not wrapped. If LargeFont is not available (early startup) the line is skipped and
  the tip moves up to this position.

## 4. Background

### 4.1 Images

- **Default**: the hard-coded file `Content/Map/LocationPortraits/MainMenu1.png`, whole
  texture (vanilla 2160×1080). It is **not** taken from the `MainMenuBackground` style,
  so the Home & Harbor main menu image is not used here (derived).
- The startup screen always shows the default (no random choice is made at startup).

### 4.2 Choice for each in-game load (wrapper step 2)

1. Take the location types whose `UsePortraitInRandomLoadingScreens` attribute is true
   (attribute on the location type element, default **true**; vanilla sets it false only
   on `EndLocation`). Pick one uniformly at random (unsynced stream, `random.md`
   `GetRandomUnsynced`). Take its portrait number `r mod count`, r = `Int(int.MaxValue)`
   on the unsynced stream. A chosen type without portraits gives none.
2. Then, if a game session exists and its game mode's mission list contains a mission
   whose prefab has portraits (`<Portrait>` children of the mission element): use the
   **first** such mission (mission-list order) and take its portrait `r' mod count`
   with a second unsynced `Int(int.MaxValue)`. This overrides step 1. The session seen
   here is whatever exists when the wrapper first steps — for a single-player campaign
   the loaded campaign (its current location's selected missions, per the campaign's
   mission list rule), for a multiplayer client typically the previous session or none.
3. If the result is none, the default image is used.
4. The choice stays until the next in-game load (it is not reset when the screen
   closes).

Vanilla candidates (derived from `locationTypes.xml`): None, City, Outpost, Abandoned,
Military, Research, Mine, Tutorial, Ruins, NewIapetus (EndLocation excluded) — 1–2
portraits each, all 2160×1080. Home & Harbor adds BuddingOutpost, PlayerOutpost,
DescendantOutpost, Tormsdale, and one mission with portraits
(`salvagedescendantlog_lostnetwork`, 2 portraits).

Portrait textures are loaded lazily; the first draw of a not-yet-loaded portrait loads
it (Abyssal: load it in the background choice step, before the first draw).

### 4.3 Placement and drift

Exactly as the main menu background (`main-menu.md` §2.2): draw area from x =
trunc(Vw / 2) to the right edge, full height (Vw = drawn vignette width, §5.1); scale =
max(area w / src w, area h / src h) × 1.1; centred on the area centre plus the Perlin
drift from total game time × 0.02 (note §2.1: total time advances at about half speed
while the loading screen is open). Colour white, no flip. Values at 1920×1080: area x 438,
width 1482, scale 1.1, overhang 894 × 108.

## 5. Overlays and decorations

### 5.1 Vignette

The hard-coded file `Content/UI/MainMenuVignette.png`, whole texture (vanilla 1752×2160;
not looked up through the style, unlike the main menu). Scale = min(W / 1752, H / 2160)
(from the texture size), top-left at the screen origin, white. 876 px wide at 1080 p;
opaque on its left part, so it hides the background's left overhang.

### 5.2 Film grain

- Texture `Content/UI/noise.png` (512×512, opaque grey noise) tiled over the whole
  screen (tiled draw as `map-entity-prefabs.md` §2.8: never stretched, period = 512 ×
  texture scale).
- Per frame: t = total time × 0.02; strength = noise(t, t, 0); texture scale =
  noise(5t, 2t, 0) × 4 (uniform; noise = the 0…1 Perlin function of `main-menu.md`
  §2.2). Start offset = (random in [0, 512), random in [0, 512)) from the unsynced
  stream, **new every drawn frame** (the grain flickers at the frame rate).
- Colour: white × (strength × 0.1), i.e. all four channels scaled; drawn in the
  non-premultiplied batch, so a texel g contributes out = g·f² + dst·(1 − f) with f =
  strength × 0.1 ≤ 0.1: up to a 10 % darkening with very faint grain.
- Abyssal: one full-screen quad with repeat addressing and UV = (pixel + offset) /
  (512 × scale) gives the same image; a texture scale of exactly 0 (noise value 0,
  practically unreachable) draws nothing.

### 5.3 Decorative sprite sheets (additive)

Both use `Content/Map/MapHUD.png`, are drawn with **additive** blending (the texture
has a black background), scale s = H / 1080 on both axes, white, and pick their frame
from d = noise(T × 0.25, T × 0.5, 0) with T = total time in seconds (not × 0.02).
Frames are numbered row-major (index = column + row × columns); cell size = source
size / columns (rows), integer division; index = trunc(frame count × d), clamped to
the last cell.

| | Map | Graph |
|---|---|---|
| Source rect in MapHUD.png | (0, 0, 2048, 640) | (1025, 1259, 1024, 732) |
| Columns × rows, frames | 6 × 5 = 30 | 4 × 10 = 40 |
| Cell size | 341 × 128 | 256 × 73 |
| Anchor position | (0.99 W, 0.01 H) | (0.001 W, Y₂) — Y₂ = the tip's start y, §6.3 |
| Origin (texels, unscaled) | (341, 0) = top-right of the cell | (0, **128**) |
| Flip | horizontal **and** vertical | vertical |
| Drawn when | always | not while the language picker is shown |

- Flipping only mirrors the texture inside the quad; the quad's position is computed
  with the unflipped origin (MonoGame swaps texture coordinates only). So the map quad
  spans x = 0.99 W − 341 s … 0.99 W, y = 0.01 H … 0.01 H + 128 s; the graph quad spans
  x = 0.001 W … 0.001 W + 256 s, y = Y₂ − 128 s … Y₂ − 55 s.
- The graph's origin y is the **map's** cell height (128), not its own (73) — an
  original quirk that places the graph wholly above the tip, just above/overlapping the
  status line (derived). Reproduce it.
- At 1920×1080 (s = 1): map x 1559.8…1900.8, y 10.8…138.8.

### 5.4 Random readout (additive)

A short text in **LargeFont**, right-aligned so that its right edge is at 0.95 W and its
top at 0.06 H (1824, 64.8 at 1080 p), colour white × (1 − d) (all channels), additive,
where d is the decoration noise of §5.3. The text is a value kept between frames,
initially empty; on every drawn frame:

- d < 0.2: one of **five fixed strings** at random (unsynced), found by hash in the
  installed assembly; see Decision D1 for the hashes;
- 0.2 ≤ d < 0.3: nine random alphanumeric characters (`random.md`, random seed string
  helper: unsynced `Int(62)` over A–Z, a–z, 0–9);
- 0.3 ≤ d < 0.5: four numbers 0…99 (unsynced `Int(100)` each), each zero-padded to two
  digits, separated by single spaces, e.g. "07 42 99 13";
- d ≥ 0.5: unchanged (keeps the last value, fading as d rises).

Drawn also while the language picker is shown (no LargeFont yet at that point in
practice, so nothing appears — derived).

## 6. Loading tips

### 6.1 Data

- Text key `loadingscreentip`; every entry with that key in the active language is one
  variant (`texts.md` §3: random variant, overrides). Vanilla 1.15.40.0: **73** tips in
  each of English, Russian, Simplified Chinese, Japanese (spread over
  `EnglishVanilla.xml`, `EnglishVanillaEndgame.xml`, `EnglishDLCCompanionUpdateFinal.xml`
  and their translations); Home & Harbor adds **3** more per language. Longest English
  tip ≈ 400 characters. No vanilla tip contains rich-text tags.
- Tips are never copied into Abyssal; they come from the install via `abyssal-l10n`.

### 6.2 Choice and rotation

- One tip per opening; **no rotation** while the screen is open.
- In-game loads: a new tip is looked up when the wrapper starts (§2.3 step 2) — a random
  variant on the unsynced stream (`texts.md` §3).
- Startup: the tip is looked up when the screen is created, before any text is loaded;
  it becomes visible as soon as a text file with tips has loaded. The **first non-empty
  value drawn is frozen** for the rest of this opening, even when more text files load
  later (so at startup the pick is effectively among the tips loaded at that moment —
  normally the Vanilla ones; derived). Abyssal: pick once the core package's text files
  of the active language have loaded (same pool in practice; the original's exact pool
  depends on thread timing and is not reproduced).
- Picking a language in the picker (§7) looks the tip up again in the new language.

### 6.3 Layout

- Font **Font** (the main UI font; 14 px at 1920×1080 in English), drawn only if the font
  exists and the (rich-text-sanitised) tip is not empty.
- Start position: x = the status line's x (trunc(0.05 W)); y = Y₂ = status line y + 1.2 ×
  measured height of the upper-cased status text in LargeFont (not truncated). If
  LargeFont is missing, Y₂ = the status line's y.
- Wrapped to **0.3 × W** pixels (576 px at 1920 wide) with the font's wrapping rules
  (`ui-style.md` §4.1; text scale 1).
- Line spacing = the measured height of the **whole unwrapped tip** (for a tip without
  explicit line breaks: one line height). Line i is drawn at y = trunc(Y₂ + i × spacing).
- Colour: **(228, 217, 167, 255)** (pale beige) for a plain tip; a tip containing
  rich-text tags is drawn in **white** with its colour ranges applied (ranges continue
  across wrapped lines by character count). Vanilla tips are all plain → beige.

## 7. First-launch language picker

Shown (instead of the status line, the tip and the graph decoration) while the startup
waits for a language (§2.2 step 2). Background, vignette, grain, map decoration and the
random readout are drawn as usual.

- Entries: every language that has Vanilla text files, **English first**, then the rest
  by language identifier (ordinal); each shown by its `translatedname` (`texts.md` §5).
- Fonts (hard-coded files, `ui-style.md` §2.4): `Content/Fonts/NotoSans/NotoSans-Bold.ttf`
  at trunc(30 × H / 1080) px; for a name containing CJK characters
  `Content/Fonts/NotoSans/NotoSansCJKsc-Bold.otf` at the same size.
- Layout: first entry's top-left at (trunc(0.05 W), trunc(0.3 H)); each next entry
  0.5 × H / (number of entries) lower (not truncated). Left-aligned.
- Hover: mouse strictly inside the entry's measured text box (exclusive edges). Colour
  white when hovered, otherwise white × 0.6 (all channels; non-premultiplied batch →
  60 % opacity grey-white).
- Click: primary button *clicked* on a hovered entry sets the language, re-picks the
  tip in that language, closes the picker; the fonts are released.
- Cursor: `Content/UI/cursor.png` (whole texture) at scale 0.5, top-left at the mouse
  position (this is the only time the screen draws its own cursor).
- No keyboard navigation; no other way to close it.

## 8. Message boxes, cursor and input

- While open, only message boxes flagged "display in loading screens" are updated and
  drawn (the first eligible default-type box; plus the round summary box if any —
  `gui-layout.md` message box rules). The multiplayer client uses the flag for
  connection errors, disconnects and similar prompts. Other message boxes created
  during loading (e.g. start-up Steam errors) appear after the screen closes.
- The GUI cursor is drawn only when at least one message box was drawn; otherwise the
  loading screen shows no mouse cursor (except the picker's own, §7).
- Input does nothing else: no Escape/pause menu, no debug console, no chat. The only
  effects of input are the close rule (§2.4), message box interaction and the picker.

## 9. Audio

- No sound is tied to the loading screen itself: no sound on open, close, key press or
  tip; no UI click sounds (except message box buttons).
- Music keeps running and updating in each loading tick (not during intro videos):
  `audio.md` §5. At startup no screen is selected until the end, so `menu` music fades
  in during the startup loading screen (`audio.md` §5.10). During in-game loads the
  loader selects the game screen before the screen closes, so music selection follows
  the game-screen rules while "PRESS ANY KEY" is shown (derived).
- The sound manager keeps updating (streams, fades). World sounds do not advance
  because the world is not updated.

## 10. Intro videos (original) and Abyssal

Original, for reference only:
- At startup, after the language picker and sound system creation, if the
  `enablesplashscreen` config value is true and the `-skipintro` argument is absent,
  three videos from `Content/SplashScreens/` are queued with per-video audio gains.
- While any video is queued or playing: the loading screen draws only the video
  (letterboxed over black), music/sound player and message boxes are not updated, and
  the close rule is blocked. A video can be skipped 0.5 s after it starts by Escape,
  Space, Enter or primary mouse button (window focused); a finished video is held until
  1.5 s after its start. A playback error disables the config value. Loading continues
  in the background meanwhile.

**Abyssal**: superseded on 2026-12-21 (the user decided to build the video player). The
intro sequence, its skip rules, errors and Abyssal's command-line and config handling are
specified in `video-playback.md` §7 (default on as in the original, decision D2) and
implemented (`abyssal-ui/src/screens/intro.rs`, `crates/abyssal/src/play/loading.rs`).
The launcher's Play tab has a "Play intro videos at startup" switch bound to
`enablesplashscreen` (decision D3).

## 11. Draw order and blending

Per frame, in this order (no explicit clear in the original; the vignette and background
cover the screen. Abyssal clears to black first, no visible difference):

1. Batch A — deferred, **non-premultiplied** alpha blending, GUI sampler (`ui-style.md`
   §2.5): background (§4) → vignette (§5.1) → film grain (§5.2) → status line and tip
   (§3.3, §6), or the language picker (§7) → message boxes and, if any were drawn, the
   GUI cursor (§8).
2. Batch B — deferred, **additive**, default (linear clamp) sampler: graph decoration
   (§5.3, not with the picker) → map decoration (§5.3) → random readout (§5.4).

The splash video, when playing, replaces all of this (original only).

## 12. Errors and edge cases

- Any of the hard-coded image files missing: the original fails at creation or draws
  nothing for it. Abyssal: report a content error once, skip that element, draw the rest
  (a missing default background → black area).
- No location type eligible / chosen type without portraits → default background.
- Mission portrait override uses the first mission with portraits even if a later
  mission is the "main" one.
- Startup: a fatal core package error throws in the original (the game shows its crash
  report). Abyssal never panics on content: it keeps the loading screen open, shows the
  errors in a message box flagged for loading screens (`content-packages.md` §6), and
  offers to quit; the status line stays at the last percentage.
- Window closed during startup loading: the load stops and the game exits.
- A key held from before the load completes closes the screen immediately (§2.4).
- A round start received by a multiplayer client while the previous start is still
  loading is deferred until it finishes (no second loading screen stacks).
- Steam timeline: the original reports a "loading screen" timeline mode while open
  (later Steam integration; not needed for the screen itself).

## 13. Abyssal implementation notes (not original behaviour)

- Threading (`docs/ARCHITECTURE.md`): the renderer draws the loading screen from a small
  snapshot (state, tip text, background choice, total time, readout text, picker
  state); loading work never runs on the main thread. In-game loads may run without
  blocking drawing, so Abyssal's screen keeps animating where the original freezes
  (§2.3) — an accepted difference (not visible in still screenshots, no gameplay
  effect). All visible states (texts, percentages, the 100 → wait → close sequence)
  stay as specified.
- Total game time while open follows §2.1 (≈ half speed); keep it, since the drift and
  decoration animation speed depend on it.
- The film grain and sprite draws are trivial GPU work; no CPU-side per-pixel work.
- `play --sub` (development command): shows the startup loading screen while content
  loads and then enters the round **without** waiting for a key (as the original's
  debug quick-start does); the round's own loading follows the single-player row of §1
  only if it goes through a campaign; a plain sub test follows the sub editor row (no
  loading screen).

## 14. Constants

| Name | Value | Notes |
|---|---|---|
| Startup content progress range | 1 … 70 | `// Matches original behaviour: startup percentage mapping` |
| Core package share | [0.01, 0.01 + 0.99 / N] of p | N = 1 + enabled regular packages |
| Startup milestones | 75, 80, 85, 90, 95, 100 | §3.1 |
| In-game state while loading | −1 | no percentage |
| Status line position | (0.05 W, 0.75 H), truncated | LargeFont, white, upper-cased |
| Tip offset below status line | 1.2 × status text height | |
| Tip wrap width | 0.3 W | Font |
| Tip colour (plain) | (228, 217, 167, 255) | rich tips: white |
| Background scale factor / drift time scale | 1.1 / 0.02 | shared with main menu |
| Default background | `Content/Map/LocationPortraits/MainMenu1.png` | whole texture |
| Vignette | `Content/UI/MainMenuVignette.png`, scale min(W/w, H/h) | whole texture |
| Grain | `Content/UI/noise.png`; time × 0.02; strength noise(t,t,0); scale noise(5t,2t,0) × 4; colour × strength × 0.1 | random offset per frame |
| Decoration noise | noise(0.25 T, 0.5 T, 0) | T in seconds |
| Map sheet | MapHUD (0,0,2048,640), 6×5, at (0.99 W, 0.01 H), origin (341,0), flip H+V | additive |
| Graph sheet | MapHUD (1025,1259,1024,732), 4×10, at (0.001 W, Y₂), origin (0,128), flip V | additive |
| Decoration scale | H / 1080 | uniform |
| Readout | right edge 0.95 W, top 0.06 H, white × (1 − d) | bands 0.2 / 0.3 / 0.5 |
| Readout digits | 4 × two-digit 00–99 | |
| Readout seed string | 9 characters | |
| Picker font size | trunc(30 × H / 1080) | NotoSans-Bold / NotoSansCJKsc-Bold |
| Picker layout | start (0.05 W, 0.3 H), step 0.5 H / count | hover white, else × 0.6 |
| Picker cursor scale | 0.5 | `Content/UI/cursor.png` |
| Tick accumulator while open | reset, then − 1 step | ≈ 30 ticks/s at ≥ 60 fps |
| Splash skip delay / hold (original only) | 0.5 s / 1.5 s | not used by Abyssal |

## 15. Test plan

Unit tests (hand-written fixtures):
1. Startup progress mapping: packages with given file counts (core only; core + 2 mods)
   → the sequence of displayed percentages, including the core range end and the
   reverse regular order.
2. Status text: state −1 / 0 / 37.5 / 70 / 100 → "LOADING...", "LOADING... 0 %",
   "LOADING... 38 %", "LOADING... 70 %", "PRESS ANY KEY TO CONTINUE"; upper-casing of
   Cyrillic; missing keys.
3. Close rule truth table: state, wait flag, held key, click, focus.
4. Tick pacing: frame times 1/144, 1/60, 1/30, 1/10 s → ticks per second and total-time
   rate while open (§2.1).
5. Background choice: fixture location types (flag default/false, 0/1/2 portraits),
   mission with portraits overriding, fallback to default; RNG mocked.
6. Tip: random variant pick, freeze after first non-empty value, re-pick on language
   change; layout: wrap width, line y truncation, beige vs white.
7. Decorations: frame index for d = 0, 0.5, 0.999, 1; quad rectangles with flips and the
   128-px graph origin at 1920×1080 and 1280×720; readout bands with a mocked RNG.
8. Picker: ordering (English first), hover box edges, font choice for CJK names,
   positions for 13 languages at 1080 p.
9. Intro: `enablesplashscreen` true + no `-skipintro` → no video queued, config value
   round-trips unchanged.

Screenshot parity at 1920×1080 (`crates/abyssal-parity`, install needed, `#[ignore]`):
- Abyssal golden images with total time frozen at **T = 0**: all Perlin values are 0.5
  at the lattice origin → no drift, grain strength 0.5 (f = 0.05) at texture scale 2,
  map frame 15, graph frame 20, readout empty. Grain offset fixed to (0, 0) by a test
  hook. Cases: (a) startup "LOADING... 37 %" with a fixed English tip (default
  background); (b) "PRESS ANY KEY TO CONTINUE"; (c) Russian; (d) a long tip that wraps
  to ≥ 4 lines; (e) a location portrait background; (f) language picker with all 13
  Vanilla languages, mouse over the third entry.
- Against the original: screenshots of the startup screen (English, "LOADING... n %"
  and "PRESS ANY KEY") and of a campaign load. Animated regions are masked (background
  drift area right of the vignette, map/graph decoration rectangles, readout); compare
  the vignette region, the status line and tip text block (glyph positions within 1 px,
  colours within 2 levels allowing for the ≤ 5 % grain), and check that the masked
  decoration rectangles each match **one** of the 30/40 sheet frames at the computed
  positions.

## 16. UNVERIFIED (needs the running game)

1. Tip colour (beige) and the tip block position under the status line; capture the
   startup screen at 1920×1080 and measure.
2. Animation speed while loading is about half of the main menu's (§2.1): record the
   background drift on the startup screen and on the main menu and compare.
3. A held key at the moment loading completes closes the screen at once; a held
   modifier (Shift/Alt) counts: hold Shift during a campaign load.
4. The single-player campaign load freezes the screen with "LOADING..." until the round
   is built (§2.3).
5. The graph decoration sits above the status line (128-px origin quirk, §5.3).
6. The Home & Harbor mission portrait replaces the location portrait when that mission
   is selected before loading a save.
7. Music start relative to the startup percentage without intro videos (run the
   original with `-skipintro`; `audio.md` §5.10).

## Decisions for the user

- **D1 — the five fixed readout strings (§5.4).** They exist only in the original's code,
  not in the install's data; one is a quoted line from another game (SCP – Containment
  Breach). Options: (a) reproduce them verbatim as behaviour constants (screen parity,
  small legal risk under §2.2 "never copy"); (b) Abyssal's own five short strings of
  similar look; (c) skip the band (show the seed-string band instead). Recommended: (b)
  — the readout is flickering decoration, masked in parity tests, and no player relies on
  the exact words. The strings are recorded outside the repository (side-session notes)
  in case (a) is chosen.
  **Decided (user, 2026-12-20):** show the original strings without copying them: Abyssal
  stores only their SHA-256 hashes (UTF-16LE) and reads matching entries from the
  `#US` heap of the player's installed `Barotrauma.dll` at runtime, read-only, falling
  back to random characters when nothing matches (ADR 0018).
  The five hashes, in the original's list order (SHA-256 of each string's UTF-16LE code
  units, exactly the bytes of its `#US` entry without the length prefix and the trailing
  flag byte; each was checked to occur in the `#US` heap of the 1.15.40.0
  `Barotrauma.dll`):
  1. `7c7841fddeb4b784a9179e419c74762b56db8972cbbb28df7438fa003b18f5cb`
  2. `896756a6673d81eea77ea4adfb2317fb738a66f6d86e1a361c82442d76c50c48`
  3. `aca3774f4ddf84860c9ab3e131e1c6f6c2d87dbb0e81fae0974dcd20dba611f6`
  4. `75d97e6f404928175eeb68d8117b1f28454c230c2ecb957d627cb4ecfeec1111`
  5. `aad5e19c2798c3b197058693385a0e76ad858939102f2b02295940441e273d78`
  The choice among them is uniform and unsynced, so the order only keeps the list stable.
  A short string may occur more than once in the heap; duplicates are the same text, so
  keep one entry per hash.
- Intro videos: **decided** — none (§10).

## Ledger notes (to apply)

- `C/GUI/LoadingScreen.cs` — studying, reference: "Background choice, vignette, film
  grain, MapHUD decorations, random readout, status line, tip choice/freeze/layout,
  language picker; splash videos dropped by user decision. (spec:
  docs/specs/loading-screen.md)"
- `C/GameMain.cs` — add to notes: "Startup load thread, progress milestones 1–70/75–100,
  loading-screen tick pacing and close rule, ShowLoading. (spec:
  docs/specs/loading-screen.md §2–3)"
- `C/Media/Video.cs`, `C/Media/Video.Internal.cs` — add to notes: "Only used for intro
  videos (and tutorials, separate); intro videos are not played in Abyssal by user
  decision (spec: docs/specs/loading-screen.md §10)."
- `S/ContentManagement/ContentPackageManager.cs` — add to notes: "Init progress ranges
  used by the loading screen (spec: docs/specs/loading-screen.md §3.1)."
- `S/ContentManagement/ContentPackage/ContentPackage.cs` — add to notes: "Per-file load
  progress, UI style and text files first (spec: docs/specs/loading-screen.md §3.1)."
- `S/Map/Map/LocationType.cs` — add to notes: "`UsePortraitInRandomLoadingScreens`,
  portraits and portrait index rule (spec: docs/specs/loading-screen.md §4.2)."
- `C/Events/Missions/MissionPrefab.cs` — add to notes: "Mission portraits as loading
  background override (spec: docs/specs/loading-screen.md §4.2)."
- `C/GUI/GUIMessageBox.cs` — add to notes: "`DisplayInLoadingScreens` filter (spec:
  docs/specs/loading-screen.md §8)."
- `C/Steam/SteamTimelineManager.cs` — add to notes: "Loading-screen timeline mode
  (spec: docs/specs/loading-screen.md §12); later."

## 17. Implementation status

Implemented (2026-12-20, from this spec only):

- **Screen** (`crates/abyssal-ui/src/screens/loading.rs`): progress mapping (§3.1,
  `StartupProgress`), status text (§3.3), tick pacing (§2.1, `LoadingClock`), close rule
  (§2.4), in-game background choice (§4.2, `choose_background`; no in-game loads exist yet),
  background placement and drift (§4.3), vignette, film grain as tiled quads with a random
  offset per frame (§5.2), MapHUD map and graph decorations with flips and the 128-px quirk
  (§5.3), the readout bands (§5.4), tip choice/freeze/re-pick and layout (§6), the language
  picker (§7: order, positions, fonts, hover, click, own cursor), draw order with an additive
  batch (§11). Additive blending: `DrawCmd::Additive` → sprite mode 3; the GUI pipeline now
  blends premultiplied in the shader (same result for ordinary sprites).
- **Startup flow** (`crates/abyssal/src/play/loading.rs`): the window opens first; content
  loads on a `loader` thread with per-file progress (`load_package_files_with_progress`) and
  milestones 75/80/85/90/95; fonts and texts arrive after the UI styles are built; menu music
  starts at the end of loading (§9) and is handed to the menu. `play` waits for a key at
  100 %; `play --sub` does not (§13). Runs with `--screenshot` or scripted input never wait and
  never show the picker, and fail after 120 s (watchdog); they stop when the window closes even while
  holding (`Running::join` sets a closing flag). Their screenshots count only the next
  screen's frames (`Frame::loading`). `ABYSSAL_LOADING_SCREENSHOT=1` holds the screen at 100 %
  for a screenshot of it.
- **Readout strings** (D1, ADR 0018): `abyssal-formats::dotnet_strings` (own PE/CLI/metadata
  parser, `#US` walk), `abyssal-core::sha256`, `crates/abyssal/src/play/readout.rs`
  (selection by hash, fallback to random characters with one log line).

Deviations and gaps:

- **Readout hashes**: the five SHA-256 values are now listed in D1 and in ADR 0018
  (2026-12-21); `readout::HASHES` must carry them, otherwise the band shows random
  characters.
- The language picker is shown after content loading (the original shows it before), only
  when no language is configured and the system language is not one of ours (Abyssal follows
  the system language otherwise; `ABYSSAL_LANGUAGE_PICKER=1` forces it for testing).
- A loading error is drawn as red text under the status line (any key or click quits)
  instead of a message box (§12).
- Text appears once the whole package set has loaded (≈ 70 %), not after the first UI style
  file: content files load in parallel.
- Not yet: screenshot parity tests (§15), tip rich-text colour ranges (rich tips are drawn
  plain white), Steam timeline mode.

In-game loads (§2.3, 2026-12-21): `crates/abyssal/src/play/loading.rs` `round` shows the
screen while the round flow's build job runs (no percentage, `open_for_round`), sets 100
when the round is installed and applies the close rule (a key for campaign rounds; never in
unattended runs). The test mode keeps the startup screen until its round is shown
(ADR 0021 §8). The scene is built after the screen closes (`round-flow.md` §28 item 6).

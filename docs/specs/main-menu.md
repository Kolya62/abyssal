# Main menu screen (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the original
client's main menu: background, vignette, title art, footer texts, the navigation
column, the panels its buttons open, the remote notification panel
(`MenuContent.xml`), and what happens on resolution and language changes. Written in
our own words; no code copied. "Derived" = follows from reading the code and the
data, not yet seen on screen.

Generic GUI rules (rect transforms: anchors, pivots, relative/absolute offsets,
min/max size, scale bases; layout groups and stretching; component states; how a
component draws its style sprites; the generic XML layout loader) are in
**`gui-layout.md`** and are only referred to here. Styles, fonts, UI scale and named
colours are in `ui-style.md`; text lookup in `texts.md`; config attributes in
`settings.md`.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

## Sources

- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (the whole screen)
- `C/Screens/Screen.cs`, `S/Screens/Screen.cs` (screen frame, select/deselect)
- `C/GUI/GUIComponent.cs` (XML component loader, `Conditional`, `Accordion`, `Link`,
  remote images)
- `C/GUI/GUI.cs` (background drawing helper, ultrawide test, UI width, scale helpers,
  pause menu refusal on the main menu, accordion pop-up list)
- `C/GUI/GUICanvas.cs`, `C/GUI/RectTransform.cs`, `C/GUI/GUILayoutGroup.cs`,
  `C/GUI/GUIImage.cs`, `C/GUI/UISprite.cs`, `C/GUI/GUIButton.cs` (only to derive the
  pixel tables below; rules belong to `gui-layout.md`)
- `S/ProcGen/PerlinNoise.cs` (background drift noise)
- `S/Sprite/Sprite.cs` (per-language sprite override)
- `C/GameMain.cs` (when the screen is created, resolution-change event, Escape
  handling, open-link prompt)
- `S/Settings/GameSettings.cs` (`remotemainmenucontenturl`, `tutorialskipwarning`,
  `DismissedNotifications`, language/resolution change hooks)
- `C/Settings/SettingsMenu.cs` (settings panel creation and tabs)
- `C/Screens/CreditsPlayer.cs` (credits panel)
- `C/Sounds/SoundPlayer.cs` (music type selection)
- `S/Utils/AssemblyInfo.cs` (version line)
- `C/SpamServerFilter.cs` (second request sent at menu creation)
- `S/Steam/SteamManager.cs` (stat lookup used by `Conditional`)
- `S/GameAnalytics/GameAnalyticsConsent.cs` (consent states shown in the footer)
- `S/Text/LocalizedString/LocalizedString.cs`, `S/Text/TextManager.cs` (lazy text
  refresh on language change)
- Install: `Content/UI/MenuContent.xml`, `Content/UI/style.xml`,
  `Content/UI/Server/PlayStyles.xml`, `DLC/Home & Harbor/Content/UI/style.xml`,
  `Content/Texts/<Language>/*.xml`, `Content/Texts/Credits.xml`,
  `Content/Sounds/sounds.xml`, `config_player.xml`

Out of scope (own specs later): the single-player campaign setup and load-game lists
(`C/Screens/CampaignSetupUI/SinglePlayerCampaignSetupUI.cs`,
`C/Screens/CampaignSetupUI/CampaignSetupUI.cs`), the server browser
(`C/Screens/ServerListScreen/ServerListScreen.cs`), the settings menu contents
(`C/Settings/SettingsMenu.cs`), the Workshop/mod list and bulk updater
(`C/Steam/WorkshopMenu/`, `C/Steam/BulkDownloader.cs`), the credits file format
(`C/Screens/CreditsPlayer.cs`), starting a dedicated server process, the Steam social
overlay (`C/Social/SocialOverlay.cs`), the startup prompts shown before the menu
(language picker, analytics consent), and the debug-build developer buttons.

## 1. Lifecycle

### 1.1 Creation

- The screen is created **once**, during the loading coroutine, after content and
  styles are loaded (at the 80 % loading mark) and before the server list and editor
  screens. It is then selected as the first screen (unless a crash report screen must
  be shown).
- Like every screen it owns a root frame: full canvas size, no style, not focusable.
  Everything below is a child (or deeper descendant) of that root unless stated.
- Children of the root are created in this order, which is also their **draw order**
  (later = on top):
  1. left footer (§3.1)
  2. right footer (§3.1)
  3. version-mismatch warning (§3.2)
  4. title shadow (§3.3)
  5. title (§3.3)
  6. navigation column (§4)
  7. remote-content container (§6)
  8. (debug builds only: developer buttons; not reproduced)
  9. panel frames, in this order: Settings, New Game, Load Game, Host Server,
     Tutorials, Credits (§5.3)
- At the end of creation, panel positioning for the current aspect ratio is applied
  (§5.3) and the "no panel" state is selected (§5.1).
- Creation also starts two asynchronous web requests (§6.1): the remote menu content
  and the global server spam list.

### 1.2 Selecting the screen

Each time the main menu becomes the active screen (start-up, leaving a round, leaving
an editor, disconnecting, …):

- the mod-update badge is reset to hidden with a zero count (§4.4);
- Workshop items queued for installation while in another screen are installed;
- the "pause menu may not be toggled" flag is cleared;
- generic screen switching runs (previous screen deselected, particles cleared, any
  focused text box released, saving indicator hidden, HUD re-enabled);
- an active multiplayer client is disconnected and dropped;
- the submarine editor's backed-up submarine info is cleared and any loaded submarine
  is unloaded;
- the version-mismatch warning visibility is recomputed (§3.2);
- the DLC badge visibility is recomputed (§4.4).

Leaving the screen always resets to "no panel" (§1.3), so on return no panel is open.

### 1.3 Leaving the screen

Deselecting the main menu selects "no panel" (§5.1). Other screens return to the menu
through a common "return to main menu" action that selects the screen if needed and
then also selects "no panel".

### 1.4 Per-frame update

Every frame while the main menu is active:

- Host Server is enabled only when hosting is possible (§4.5);
- the analytics status line text is refreshed (§3.1);
- the Workshop update count is refreshed at most every **60 s** (from the original)
  and the mod-update badge shown when it is above 0 (§4.4);
- visible badges are re-positioned (§4.4);
- when the New Game panel is open, the campaign setup UI is updated, and its
  character customisation menus are added to the GUI update list.

### 1.5 Drawing

One sprite batch (deferred order, the GUI sampler, scissor test enabled, default
blend state — see `ui-style.md` for the GUI batch) draws, in order: clear to black,
background (§2.1–2.2), vignette (§2.3), then the whole GUI (this screen's tree, message
boxes, tooltips, pop-ups, cursor). There is no world camera and no animation other
than the background drift.

## 2. Background and vignette

### 2.1 Background sprite choice

- Look up the component style `MainMenuBackground` (`ui-style.md` §1.3; looked up
  case-insensitively). Take its sprites that apply to the normal state (sprites without
  a `state` count for every state) and pick **one at random** (non-synchronised RNG; a
  new pick each launch).
- Vanilla defines one sprite (`Content/Map/LocationPortraits/MainMenu1.png`, source
  rect 2160×1080). Home & Harbor overrides the whole style with its own 2160×1080
  image; because overrides replace the element wholesale (`ui-style.md` §1.1), only the
  DLC image is a candidate when the DLC is enabled.
- If there is no such style or it has no normal-state sprite: use the first portrait
  of a random location type.
- The choice is made lazily on the first draw and made again whenever the set of
  enabled content packages changes (so enabling the DLC switches the image).
- (Unstable builds use a dedicated image; not reproduced.)

### 2.2 Background placement and drift

- Let the vignette's drawn width be `Vw` (§2.3). The background's **draw area** is the
  rectangle from x = `Vw / 2` (truncated to an integer) to the right screen edge, full
  screen height. (Its width is screen width − `Vw/2`.)
- Scale = max(area width / source width, area height / source height) × **1.1**
  (constant from the original), uniform.
- Overhang ("padding") on each axis = source size × scale − area size.
- The sprite is drawn centred on the area centre plus a drift offset:
  - `t` = 0.02 × total game time in seconds (the fixed-step time counter that starts at
    0 when the game starts);
  - `nx` = noise(t, t, 0), `ny` = noise(t, t, 0.5), where noise is Ken Perlin's
    improved 3-D noise (2002 reference: reference permutation table, 6t⁵−15t⁴+10t³
    fade, 12-gradient selection from the low 4 hash bits) with the result mapped from
    −1…1 to 0…1 as (n + 1) / 2; single octave;
  - offset = ((nx − 0.5) × padding x, (ny − 0.5) × padding y).
- Colour white, no flip. The background slowly wanders within its overhang and never
  shows an edge.
- Licence note: the original's noise file is a third-party CC-BY-4.0 implementation of
  the public reference algorithm; we implement the algorithm from Ken Perlin's
  published reference, not from that file.

Derived values (HUD scale 1):

| Resolution | `Vw` | draw area x / width | scale | overhang x / y |
|---|---|---|---|---|
| 1920×1080 | 876 | 438 / 1482 | 1.1 | 894 / 108 |
| 1280×720 | 584 | 292 / 988 | 0.733 | 596 / 72 |

### 2.3 Vignette

- Sprite = default sprite of the component style `mainmenuvignette` (style name
  matched case-insensitively; vanilla `MainMenuVignette`, `Content/UI/MainMenuVignette.png`,
  source rect 1752×2160).
- Scale = min(screen width / sprite width, screen height / sprite height). Drawn with
  its top-left at the screen's top-left corner (origin ignored), white, after the
  background. At 1920×1080 it covers x 0…876, full height; it darkens the left side
  behind the navigation column.
- The original dereferences the vignette before checking it exists (a missing style
  would crash). Abyssal: report a content error, skip the vignette and use the whole
  screen as the background area.

## 3. Fixed overlay elements

### 3.1 Footers

- Two vertical layout groups, each: relative size 1.0 × 0.06 of the root, anchor
  bottom-centre, child anchor bottom-left. One holds left-aligned lines, the other
  right-aligned lines; they overlap (both span the full width).
- Each line: text block of relative size 1.0 × 0.3 of its footer, font `SmallFont`,
  text colour white with alpha 178 (white "× 0.7"; the original's colour × float
  scales **alpha only**), alignment bottom-left or bottom-right. Each new line is
  inserted as the **first** child, and the group stacks from the bottom, so the line
  created last is lowest.
- Left footer, bottom to top:
  1. Version line: `Barotrauma v<executable version> (<configuration><platform>,
     branch <git branch>, revision <git revision>)`, hard-coded English, e.g.
     configuration `Release`, platform `Windows`/`Linux`/`MacOS`. (Exact shipped
     branch/revision text UNVERIFIED: read it off a screenshot of the original.)
  2. Analytics status: text key `GameAnalyticsStatus.<state>` with state one of
     `Unknown`, `Error`, `Ask`, `No`, `Yes`; refreshed every frame.
- Right footer, bottom to top:
  1. Publisher copyright line (hard-coded English, contains the current year).
  2. Developer copyright line (hard-coded English, contains the current year).
  3. Privacy-policy link: text key `privacypolicy` (fallback "Privacy policy"). Its hit
     area is the tight box around the drawn text, not the whole line. Hovered (and
     the mouse is on this component): text and a 1-px underline along the bottom of
     that box are white; otherwise both are white with alpha 178. Clicking opens the
     open-link prompt (§5.11) for the publisher's privacy-policy URL.
- Both footers are hidden while the Credits panel is open, shown otherwise.
- Abyssal deviations: §11.

### 3.2 Version-mismatch warning

- Shown only when the executable's version is **lower** than the game version
  declared by the vanilla core package; recomputed each time the screen is selected.
  For Abyssal the "executable version" is the target game version (1.15.40.0), so the
  warning appears when the install's vanilla content is newer than what Abyssal
  targets — keep it.
- Frame: relative size 0.7 × 0.065 of the root, anchor top-left, absolute offset
  (15 × GUI scale, truncated) on both axes, style `InnerFrame`, tinted with the named
  colour `Red` (`ui-style.md` §5.1).
- Inside: horizontal layout group, relative size 0.95 × 0.9, centred, relative spacing
  0.05, containing
  - an image with style `GUINotificationButton`, square with side = the group's height
    (relative size 1.0 on the smaller axis), tinted `Orange`;
  - a wrapping text block 0.85 × 1.0, text colour `Orange`, text key
    `versionmismatchwarning` with `[gameversion]` = executable version and
    `[contentversion]` = vanilla package version.

### 3.3 Title art

- Two images with style `TitleText`, both relative size 0.4 × 0.25 of the root, anchor
  bottom-right, relative offset (0.08, 0.05) — i.e. inset 8 % of the width from the
  right and 5 % of the height from the bottom.
  - The first is a drop shadow: additionally offset by 8 px (unscaled) to the right and
    down, colour black with alpha 127, not focusable.
  - The second is the title itself (style colour white for every state).
- The `TitleText` sprite has `maintainaspectratio="true"`, so it is drawn uniformly
  scaled to fit inside the rect and centred (`gui-layout.md`, sprite drawing).
- The sprite carries per-language `<override language="…" sourcerect="…"/>` children
  (vanilla: a different source rect for Simplified and Traditional Chinese). An
  override is chosen when the sprite is **built** (at style load), comparing one
  language identifier per override with the active language; a `texture` on the
  override replaces the file, a `sourcerect` replaces the source rect.
- Both images are hidden while the Credits panel is open and visible otherwise.

Derived (HUD scale 1): at 1920×1080 the rect is x 999…1767, y 756…1026 (offsets truncated to whole pixels) and the art is
drawn 768×246 at y 768…1014; at 1280×720 the rect is x 666…1178, y 504…684 and the art
512×164 at y 512…676; the shadow is 8 px right/down of the art.

## 4. Navigation column

### 4.1 Column container

- Vertical layout group: relative size 0.3 × 0.85 of the root, anchor centre-left,
  absolute offset 50 px (unscaled) from the left, **stretch on**, relative spacing 0.02.
- Four children ("groups"), each a horizontal layout group (no stretch), in this
  order, with their own relative size and a **horizontal relative offset** that the
  vertical layout keeps (only the vertical offset is managed by the layout), giving the
  staggered look:

| # | Group | Relative size (of column) | Horizontal relative offset |
|---|---|---|---|
| 1 | Campaign | 0.9 × 1.0 | 0.10 |
| 2 | Multiplayer | 0.9 × 1.0 | 0.05 |
| 3 | Customize | 0.9 × 1.0 | 0.15 |
| 4 | Options | 0.9 × 0.8 | 0.00 |

  Because of stretching, the four heights (1.0, 1.0, 1.0, 0.8 of the column plus
  three spacings) are scaled down to fit the column.

### 4.2 Group template (groups 1–3)

Children of the group's horizontal layout, left to right:

1. Icon image: relative size 0.2 × 0.7 of the group, the group's icon style (below),
   not focusable. Icon styles use `maintainaspectratio="true"` and are tinted
   (44,208,150).
2. Spacer: frame without style, relative size 0.02 × 0.
3. Navigation block: vertical layout group (no stretch), relative size 0.75 × 0.75,
   relative offset (0, 0.25) (pushed down by a quarter of the group height; the
   horizontal layout keeps the vertical offset). Its children, top to bottom:
   - Header: text block, relative size 1.0 × 0.18, style `MainMenuGUITextBlock`
     (stretched plate sprite, padding 10 on all sides), font `LargeFont`, text colour
     black, alignment left, **forced upper case**, the group's header key.
   - Button plate: frame, relative size 1.0 × 1.0 **of the navigation block** (so it
     extends below the block), style `MainMenuGUIFrame`.
     - Button list: vertical layout group (no stretch), relative size 0.8 × 0.2 of the
       plate, top-left, relative spacing 0.035. Each button has relative size
       1.0 × 1.0 **of the list**, so every button is as tall as the list itself and
       they stack downward past the list's rect.

Group 4 (Options) differs: icon 0.15 × 0.6; spacer 0.01 × 0; then a vertical layout
group 0.8 × 1.0 with no header and no plate, holding a button list of relative size
0.8 × 0.25 (relative spacing 0.035, buttons again 1.0 × 1.0 of the list).

### 4.3 Groups, headers and buttons

All navigation buttons: style `MainMenuGUIButton` (transparent in the normal state;
on hover a plate sprite tinted (44,208,150); disabled colour (125,125,125,125); label
colour (228,217,167), disabled label colour (125,125,125,125); label padding 10 left
and right; the label uses the `Font` slot because the style names no font), text
alignment left, **forced upper case**. Clicking plays the generic UI "select" sound.

| Group | Icon style | Header key | Buttons, top to bottom (text key → action) |
|---|---|---|---|
| Campaign | `MainMenuCampaignIcon` | `CampaignLabel` | `TutorialButton` → Tutorials panel; `LoadGameButton` → Load Game panel; `NewGameButton` → New Game panel |
| Multiplayer | `MainMenuMultiplayerIcon` | `MultiplayerLabel` | `JoinServerButton` → server browser screen; `HostServerButton` → Host Server panel |
| Customize | `MainMenuCustomizeIcon` | `CustomizeLabel` | `settingstab.mods` → Settings panel on its Mods tab; `settingstab.dlc` → Settings panel on its Extra Content tab; `SubEditorButton` → submarine editor screen; `CharacterEditorButton` → character editor screen |
| Options | `MainMenuOptionIcon` | — | `SettingsButton` → Settings panel; `EditorDisclaimerWikiLink` → open-link prompt for the wiki; `CreditsButton` → Credits panel; `QuitButton` → quit |

Details:

- The Mods, Extra Content and Settings buttons each sit in a style-less container
  frame filling their list slot (the container also hosts the badge, §4.4).
- Wiki URL: text key `EditorDisclaimerWikiUrl`, falling back to the wiki's root URL
  when the key is missing (no vanilla language defines it). The prompt appends the
  text of key `wikinotice` (§5.11).
- Clicking a button whose panel is already open opens it again (re-running its
  opening steps, e.g. New Game re-randomises, §5.2). There is no persistent
  "selected" highlight on navigation buttons.

### 4.4 Badges

- **Mod updates** (Customize → Mods): a button with style `GUIUpdateButton`, square
  with side 0.95 × the Mods button's height, tooltip key `ModUpdatesAvailable`, hidden
  by default. Shown while the Workshop update count is above 0. The count (refreshed at
  most every 60 s, only with Steam) is the number of subscribed/installed Workshop
  packages whose Workshop item is downloading, waiting to download, or newer than the
  installed copy. Click: starts the Workshop bulk-update flow (out of scope); the click
  does not count as handled. Reset to hidden with count 0 when the screen is selected
  and when the mod list or updater says so.
- **Extra content available** (Customize → Extra Content): a button with style
  `TalentPointNotification`, same size rule, tooltip key `DLCAvailable`. Visible when
  any DLC from the store catalogue that has a content package is **owned** and its
  package is either not installed or not enabled. Recomputed when the screen is
  selected and when the settings or mod menus change enabled packages. Click: same as
  the Extra Content button.
- Position, every frame while visible: horizontal offset from the button's left edge =
  measured width of the button's displayed label (font of the button) + 25 × GUI scale
  (truncated); vertically centred on the button.
- Steam is required for both; without it both stay hidden. Abyssal must not fake
  ownership (`AGENTS.md` §2.3).

### 4.5 Enabled state

- Only Host Server is ever disabled: enabled when Steam is initialised (or in debug
  builds), checked every frame. All other buttons are always enabled.

### 4.6 Derived geometry (HUD scale 1, before font-dependent effects)

Rounded to whole pixels; the exact rounding follows `gui-layout.md`. Use as a check, not
as the source of truth.

| Item | 1920×1080 | 1280×720 |
|---|---|---|
| Column rect | x 50, y 81, 576×918 | x 50, y 54, 384×612 |
| Group heights (1–3 / 4), spacing | ≈238 / ≈190, ≈5 | ≈159 / ≈127, ≈3 |
| Group width; indents 1/2/3/4 | 518; 58/29/86/0 | 346; 38/19/58/0 |
| Icon (groups 1–3) | 104×166 | 69×111 |
| Navigation block (offset down) | 389×178 (59) | 259×119 (40) |
| Header | 389×32 | 259×21 |
| Button (groups 1–3) | 311×36, spacing ≈1 | 207×24, spacing ≈1 |
| Button (Options) | 331×48, spacing ≈2 | 222×32, spacing ≈1 |

UNVERIFIED: whether the header's `LargeFont` text (with 10 px padding) fits its
height at small resolutions; check against screenshots.

## 5. Panels and actions

### 5.1 Panel selection rules

The screen has one "current panel": none, Settings, New Game, Load Game, Host Server,
Tutorials, Credits (Join Server, Character Editor, Submarine Editor are actions that
switch screens and leave the current panel set to their own value, which has no
frame). Selecting a panel:

1. makes the title visible;
2. closes the settings menu instance if one exists (unsaved settings changes are
   discarded without confirmation; the original has an open TODO for a confirmation);
3. runs the panel's opening steps (§5.2); some steps redirect to another panel or
   stop early;
4. stores the panel as current; shows the footers unless the panel is Credits;
5. hides all panel frames, then shows the frame of the current panel if it has one.

There is no close button on the regular panels; a panel stays open until another one
is selected or the screen is left. Credits has its own close button (§5.7).

When a step stops early to show the tutorial warning (§5.4), steps 4–5 do not run: the
current panel is set to none, but the frame of a previously open panel stays visible
behind the message box until the user answers (derived).

### 5.2 Opening steps per button

| Button | Opening steps |
|---|---|
| New Game | If `tutorialskipwarning` is on: show the tutorial warning (§5.4) instead and leave the current panel as none. Otherwise: randomise the starting crew, go to the setup's first page, create a default save name, randomise the map seed, refresh the submarine list. |
| Load Game | Rebuild the save list. |
| Settings | Create a fresh settings menu inside the Settings frame (default tab). |
| Mods | Create a fresh settings menu and select its Mods tab; the current panel becomes Settings. |
| Extra Content | Same with the DLC ("extra content") tab. |
| Join Server | If `tutorialskipwarning` is on: tutorial warning. Otherwise switch to the server browser screen. |
| Host Server | If `tutorialskipwarning` is on: tutorial warning. Otherwise refresh the server-executable drop-down (§5.8) and show the Host Server frame. |
| Tutorials | Add completion check marks to completed tutorials (§5.5). |
| Character Editor | Clear the main submarine; show the waiting cursor for 0.02 s, then switch to the character editor screen. |
| Submarine Editor | Waiting cursor for 0.02 s, then switch to the submarine editor screen. |
| Credits | Hide the title; restart the credits scroll from the top. |
| Wiki | Open-link prompt (§5.11); no panel change. |
| Quit | Exit the game immediately, no confirmation (normal shutdown path). |

### 5.3 Panel frames

All panel frames are children of the root, created hidden.

| Panel | Relative size (of root) | Min / max size (px, unscaled) | Style |
|---|---|---|---|
| Settings | 0.6 × 0.8 | 600×400 / 2000×1500 | none, not focusable |
| New Game | 0.6 × 0.7475 (0.65 × 1.15) | 600×400 / 2000×1500 | `GUIFrame` (default) |
| Load Game | 0.6 × 0.65 | 600×400 / 2000×1500 | `GUIFrame` |
| Host Server | 0.42 × 0.78 (0.6 × 0.7, 0.65 × 1.2) | 420×480 / 1400×1800 | `GUIFrame` |
| Tutorials | 0.6 × 0.65 | 600×400 / 2000×1500 | `GUIFrame` |
| Credits | 1.0 × 1.0 | — | none, not focusable |

Positioning (applied at creation and on every resolution change, to every panel
including Credits):

- Normal aspect ratios: anchor and pivot centre-right, relative offset (0.05, 0) —
  the panel's right edge is 5 % of the width from the screen's right edge.
- Ultrawide (width/height > 2.3, `ui-style.md` §3): anchor and pivot centre, no offset.

Derived at 1920×1080: Settings 1152×864, New Game 1152×807, Load Game 1152×702,
Host Server 806×842, Tutorials 1152×702, all with right edge at x 1824 and vertically
centred. At 1280×720: 768×576, 768×538, 768×468, 538×562, 768×468, right edge 1216.

Panels are drawn above the remote-content container, so an open panel covers the
notification column where they overlap.

### 5.4 Tutorial warning

- Message box: empty header, body text key `tutorialskipwarning`, two buttons:
  `tutorialwarningskiptutorials` and `tutorialwarningplaytutorials`.
- Either button: turn `tutorialskipwarning` off in the config, save the config, close
  the box, then select the originally requested panel (first button) or the Tutorials
  panel (second button). Default is on (`settings.md`), so a fresh install sees the
  warning once.

### 5.5 Tutorials panel

- Inside the frame: an `InnerFrame` 0.9 × 0.9, centred; in it a horizontal layout
  group 0.95 × 0.95, centred, stretch, relative spacing 0.02 with:
  - left: a list box 0.4 × 1.0; selecting an entry plays the select sound and shows
    it on the right;
  - right: a vertical layout group 0.6 × 1.0, stretch, relative spacing 0.05:
    - banner holder: `InnerFrame` 1.0 × 0.5 with an image filling it, scaled to fit
      its smaller extent; the selected tutorial's banner sprite; without a banner
      nothing is drawn and the `InnerFrame` shows through (`tutorials.md` §5.3);
    - info holder: frame 1.0 × 0.5, style `GUIFrameListBox`, holding a vertical layout
      group 0.95 × 0.9, centred, absolute spacing 10 × GUI scale: header text
      (`SubHeadingFont`, height from text), description (wrapping, height from text),
      and a start button (relative 0.5 wide, anchored bottom-right, outside the layout;
      text key `startgamebutton`) that starts the selected tutorial.
- Entries: one text block per tutorial prefab, ordered by the prefab's order value;
  left padding 30 × GUI scale; minimum height twice the text height; all entries
  auto-scaled to a common text size. The first tutorial is selected initially.
- Completed tutorials (from the player's completed-tutorial list) get, when the panel
  is opened, a square check mark (style `ObjectiveIndicatorCompleted`, side 0.8 × the
  left padding) anchored centre-left in the entry.
- When the set of tutorial prefabs changes (content reload), the list is rebuilt. The
  original appends a second copy of the whole panel content without removing the
  first (derived from reading); Abyssal rebuilds cleanly.

### 5.6 Settings, Mods, Extra Content

The settings menu is created to fill the Settings frame; its layout and behaviour are
in `settings-menu.md`. The Mods and Extra Content buttons are shortcuts to its `Mods`
and `DLC` tabs.

### 5.7 Credits panel

- Inside the Credits frame: a background blocker frame (style `GUIBackgroundBlocker`)
  the size of the canvas, centred, not focusable, with relative offset (0.05, 0) on
  normal aspect ratios (compensating the frame's own offset) or none on ultrawide
  (decided once, at creation).
- A container 0.75 × 1.5 of the frame, anchor centre-right, style `OuterGlow` tinted
  black with alpha 204; it holds the credits player (full size), which loads
  `Content/Texts/Credits.xml` (a fixed path, read through the same XML component loader
  as §6.3) into a style-less list box, scrolls it at the file's `scrollspeed`
  (default 100 px/s) and loops back to the top.
- Close button (text key `close`, at the credits player's bottom-right) selects "no
  panel". Title and footers are hidden while Credits is open.
- The credits player rebuilds its list on resolution change; the original's rebuild
  also removes the close button (derived from reading; UNVERIFIED — open Credits,
  change resolution, check for the button). Abyssal keeps the button.

### 5.8 Host Server panel (overview)

Built at creation and rebuilt on every resolution change, from the saved server
settings file (`serversettings.xml`; missing → defaults). Content: a vertical layout
group 0.7 × 0.95, centred, child anchor top-centre, relative spacing 0.01, stretch:

1. Header: text key `HostServerButton`, `LargeFont`, centred, upper case.
2. Play-style selector: a black container holding the play-style banner (style
   `PlayStyleBanner.<style>` from `Content/UI/Server/PlayStyles.xml`), an `InnerGlow`
   frame, a sloped name tag (`GUISlopedHeader`, `SmallFont`, text
   `serverplaystyle` + `servertag.<style>`, coloured by the banner's `BannerColor`),
   previous/next arrows (`UIToggleButton`, the left one mirrored) that cycle through
   the play styles with wrap-around, and a description (`servertagdescription.<style>`).
   Default play style from the file, else `Casual`.
3. Spacer.
4. Labelled fields (label text left, field on the right half): server name
   (`ServerName`; max length from the network limits), max players (`MaxPlayers`;
   minus/plus buttons `GUIMinusButton`/`GUIPlusButton` and a number box clamped to
   1…the protocol maximum; default 8), password (`Password`; masked), language
   (`Language`; the server language list, `texts.md` §5.1), server executable
   (`ServerExecutable`; only shown when a mod provides another executable).
5. Tick boxes: public (`PublicServer`, tooltip `PublicServerToolTip`), ban after wrong
   password (`ServerSettingsBanAfterWrongPassword`), karma (`HostServerKarmaSetting`,
   tooltip `hostserverkarmasettingtooltip`).
6. Spacer; start button (`StartServerButton`, style `GUIButtonLarge`, 0.4 × 0.07).

Start: an empty name flashes the name box; a public server whose name contains a
forbidden word asks for confirmation (`forbiddenservernameverification`); an outdated
modded executable asks for confirmation (`versionmismatchwarning` +
`versionmismatch.verifylaunch`); submarine hash calculations are awaited
(`pleasewait`, `waitforsubmarinehashcalculations`); then a dedicated server process is
launched and the client connects to it. Process launching and connection are out of
scope (networking specs).

### 5.9 New Game and Load Game panels (pointer)

- New Game: a vertical layout group 0.9 × 0.9 centred (stretch, relative spacing 0.02)
  with an `InnerFrame` 1.0 × 0.95 that hosts the single-player campaign setup UI.
- Load Game: a style-less frame 0.9 × 0.9 centred, absolute offset 10 px down, that
  hosts the save list.
- Starting or loading a campaign (save-name collision message
  `SaveNameInUseHeader`/`SaveNameInUseText`, missing submarine
  `SubNotSelected`/`SelectSubRequest`, copying the submarine into the temporary save
  folder, starting the first level) belongs to the campaign specs.

### 5.10 Quit

Immediate normal exit (no confirmation). Abyssal: the same, through its own shutdown
path (save config, stop threads).

### 5.11 Open-link prompt

Used by the wiki button and the privacy-policy link (not by remote-content links,
§6.6):

- Message box with empty header, body = text key `openlinkinbrowserprompt` with
  `[link]` replaced by the URL, plus, if given and non-empty, a blank line and the
  text of an extension key (the wiki uses `wikinotice`); buttons `Yes` and `No`.
- `Yes` opens the URL with the system's default handler, then closes; `No` closes.
- Not shown when the URL is empty or another such prompt is already visible. The box
  is marked as a verification prompt, so Escape closes it (§9).

## 6. Remote menu content (`MenuContent.xml`)

### 6.1 Where it comes from

- Release builds **do not read the local `Content/UI/MenuContent.xml`**. It is not
  listed in any content package; reading it is only a compile-time test switch of the
  original. The local file is a snapshot of what the developers serve.
- At creation, if the config attribute `remotemainmenucontenturl` is non-empty
  (default `https://www.barotraumagame.com/gamedata/`; present-but-empty disables it,
  `settings.md`), the client requests `<url>MenuContent.xml` asynchronously.
- Response handling: transport error → warning in the console, nothing shown; HTTP
  status other than 200 → warning, nothing shown; otherwise any characters before the
  first `<` are dropped (byte-order marks etc.), the rest parsed as XML and cached for
  the session, and each child element of the root is passed to the component loader
  (§6.3) with the remote-content container as parent. No retry, no refresh while the
  game runs.
- The same base URL is also used, at the same moment, to request the global server
  spam list (`<url>spamfilter/serve_spamlist.php`, unless `disableglobalspamlist` is
  on). Its handling belongs to the server browser spec; it matters here only because
  it is a second automatic network request at menu creation.

### 6.2 Container

- A frame filling the root, no style, not focusable, drawn above the navigation column
  and title and below the panels (§1.1).
- The shipped snapshot's root child is a vertical layout group: anchor top-right,
  relative offset (0.004, 0.015), relative size 0.25 × 0.9, relative spacing 0.005,
  child anchor top-right, no style — a column of notifications at the top-right.

### 6.3 Element set (as used by the main menu)

The generic loader (`gui-layout.md`) builds one component per element, recursively,
reading rect-transform attributes from each element. Element names are
case-insensitive. Summary of what matters for the menu:

| Element | Builds | Notes |
|---|---|---|
| `Text`, `GUITextBlock` | text block | text from `text`, else the element's inner text; the two-character sequence `\n` becomes a line break; rich text allowed; `font` = font slot name (default `Font`, unknown → `Font`); `color`; `scale`; `wrap` (default true); `alignment` (default left if the text has a line break, else centre); `style` (`null` = no style). Size is frozen after creation. |
| `Link` | button | as `Button`, plus `url`; click behaviour §6.6. |
| `Frame`, `GUIFrame`, `Spacing` | frame | `style`; `Spacing` defaults to no style. |
| `Button`, `GUIButton` | button | `style`, `textalignment` (default centre), `text`; click §6.6. |
| `ListBox`, `GUIListBox` | list box | `ishorizontal` (default: not `isvertical`, i.e. vertical), `style`; children go into the list's content area. |
| `GUILayoutGroup`, `LayoutGroup` | layout group | `ishorizontal`/`isvertical`, `childanchor` (default top-left), `stretch`, `relativespacing`, `absolutespacing`. |
| `Image`, `GUIImage` | image | sprite attributes (`texture`, `sourcerect`, …) or `url` (§6.7); `scaletofit` (`ScaleToFitSmallestExtent` default, `ScaleToFitLargestExtent`, `None`). |
| `Accordion` | button + hidden content | §6.5. |
| `GridText` | rows of three text blocks | comma-separated values, three per row (left, centre, right), rows 70 % of the parent's width. |
| `Conditional` | nothing | §6.4; only meaningful as a child. |

Common attributes after building: `tooltip`; `autoscalevertical`,
`autoscalehorizontal` (text blocks and button labels); `resizetofitchildren` with
`relativeresizescale` (size computed once from the children at load).

An unknown element name is an error that aborts loading of the rest of the document
(already built components stay). Paths in `texture` are relative to the game root
(no content package).

### 6.4 `Conditional`

- Before building an element, every `Conditional` child of it is checked; if any
  fails, the element and its whole subtree are skipped.
- A `Conditional`'s attributes are evaluated **in document order**. Two kinds:
  - Filters (fail → skip; pass → continue with the next attribute):
    `language` (comma list; passes if the active language is in it), `gameversion`
    (executable version equal), `mingameversion` (executable version ≥),
    `maxgameversion` (executable version ≤), `identifierdismissed` (passes if the
    identifier is **not** in the dismissed list, §6.6).
  - Deciders (the result of this attribute is the result of the whole
    `Conditional`; **later attributes are ignored**):
    `buildconfiguration` (`debug`, `unstable`, `release`, case-insensitive; true only
    for the running build type; any other value → false); `mingamelaunches` (true if
    the Steam stat `gamelaunchcount` is **greater than** the number; false without
    Steam or if not a number); `appsubscribed` / `appnotsubscribed` (Steam app id
    owned / not owned; false without Steam or if not a number).
  - Unknown attributes are ignored. A `Conditional` with no failing attribute passes.
- Consequences for the shipped snapshot: in the review notification
  (`identifierdismissed`, `mingamelaunches`, `buildconfiguration`), `mingamelaunches`
  decides and `buildconfiguration` is never checked; in the supporter-pack banner,
  `appnotsubscribed` decides.
- Version attributes that are not valid version strings raise an error that aborts
  the document (as an unknown element does).
- For Abyssal: "executable version" = target game version; "build type" = `release`;
  Steam conditions use the real Steam state (never faked).

### 6.5 `Accordion`

- Built as a button from the accordion element's own attributes (`text`, `style`,
  size…).
- Each child element (except `Conditional`) is built as a **sibling** of the button,
  in the button's parent, then hidden and excluded from layout. Its anchor and pivot
  are remembered.
- `openontop` (default false):
  - **false**: clicking toggles all content components between visible (and part of
    the layout) and hidden (and excluded), then re-runs the parent layout.
  - **true** (the shipped snapshot uses this everywhere): clicking detaches each
    content component from the tree and positions it in screen space so that its
    remembered pivot sits on the button's rect at its remembered anchor point
    (computed once, at the click). Example: anchor bottom-right, pivot top-right →
    the content hangs below the button, right edges aligned. It is then drawn as a
    pop-up above the normal GUI (after the settings/pause menus and message boxes in
    update order). Only one pop-up is open at a time: clicking an accordion whose
    content is open removes it; clicking another replaces it.
  - Any primary-button **press** anywhere closes all pop-ups (checked every frame
    after the pop-ups are submitted). Derived consequence: pressing the accordion
    button while its pop-up is open closes it on press and reopens it on release,
    and a click inside the pop-up (e.g. on a `Link`) closes it before the click
    completes. UNVERIFIED: check in the original with the "Want to test unreleased
    content?" accordion (if served): open it and try the "Learn more" link and the
    scroll bar.
- An accordion's own `identifier` is not dismissed on click (its click handler
  replaces the plain button's).

### 6.6 `Button` and `Link` clicks; dismissed notifications

- `Button`: if it has an `identifier`, add it to the dismissed list; nothing else.
- `Link`: same dismissal, then open `url`: through the Steam overlay browser if Steam
  is initialised, else with the system's default handler. **No confirmation prompt.**
- The dismissed list is the config root attribute `DismissedNotifications`
  (comma-separated identifiers, `settings.md`); adding one saves the config
  immediately. A dismissed element does not disappear at once: `identifierdismissed`
  is only re-checked when the content is rebuilt (next launch or resolution change).
- Abyssal: open URLs only through a confirmation prompt of our own (a deliberate,
  documented deviation; see §11), or through the Steam overlay when available.

### 6.7 Remote images (`url` on `Image`)

- The original derives a cache file name from the URL: remove every `/` and `:` and
  the substrings `https` and `http` from the whole URL, take the result's file name
  without extension, remove all `.` from it, then append the URL path's original
  extension. The cache file is `Downloads/<name>` relative to the game's working
  directory (i.e. inside the install).
- If the cache file exists it is used. Otherwise the image is fetched **synchronously**
  on the thread building the menu (blocking it) and written to the cache. A transport
  error (warning), an incomplete response or a non-200 status makes the element build
  nothing (its children, e.g. the `Link` over a banner, are not built either).
- The sprite is then loaded from the cached file with the element's sprite attributes.

### 6.8 Errors

Any error while parsing or building remote content is swallowed (sent to analytics in
release builds); components built before the error remain. Nothing is shown to the
user.

### 6.9 Shipped snapshot (for testing the loader)

The install's `Content/UI/MenuContent.xml` (root `Menu`) contains one top-right column
(§6.2) with: three accordions (style `MainMenuNotificationButton`, relative size
0.6 × 0.04, `openOnTop="true"`) whose content is a list box (relative size 1.0 × 0.6
or 1.0 × 0.35, pivot top-right, anchor bottom-right) holding a `TextFrame`-styled
frame with a vertical layout of `Text` elements (white headings, `smallfont` bodies)
and in one case a `Link` styled `GUIButtonSmall`; the first accordion is limited to
unstable builds by a `Conditional`. Then two banner images (relative size 0.8 × 0.08,
`ScaleToFitLargestExtent`), one from a local texture and one from a remote `url`, each
with a `Conditional` and a full-size `Link` (style `MainMenuNotificationButtonLarge`,
1.01 × 1.05, `autoscalehorizontal`, a two-line text with `\n`, tooltip, identifier for
dismissal). All texts are English literals, not text keys.

### 6.10 Abyssal policy

- **No network request without the user's consent.** Abyssal does not request remote
  menu content (nor the spam list) unless the user has opted in through an Abyssal
  setting; until then the container stays empty, which is exactly what the original
  shows offline or with `remotemainmenucontenturl=""`. The original's attribute is
  still honoured (empty = disabled even after opting in). The consent setting, its
  wording (our own i18n strings) and where it is asked need an ADR (§11).
- Never write into the install: the image cache lives in Abyssal's own data/cache
  directory, with the same file-name rule.
- Remote images are fetched off the simulation and render threads; the banner appears
  when ready (the original blocks instead; the end result after loading is the same).
- A developer switch may load the local `Content/UI/MenuContent.xml` instead of the
  remote document (like the original's test switch) to exercise the loader in tests.

## 7. Resolution change

Triggered when the back-buffer size, display mode, display or v-sync changes (applied
from the settings menu). Before the screen reacts, fonts and style size tables are
recalculated (`ui-style.md` §1.4, §2.2) and the canvas is resized, so every rect
transform recomputes from its relative values. Then the main menu:

1. re-applies panel positioning (§5.3; ultrawide may have changed);
2. rebuilds the Host Server panel from the saved server settings file (unsaved edits
   in that panel are lost);
3. recreates the settings menu inside the Settings frame, keeping the in-game
   "settings menu open" flag as it was (so the settings panel the user was using is
   rebuilt for the new size);
4. if remote content was received: clears the container and rebuilds it from the
   cached document (conditions re-evaluated, so newly dismissed notifications vanish
   now; no new request).

Separately, the credits player rebuilds its list (§5.7). Nothing else is rebuilt:
the column, title, footers, warning, Tutorials, New Game and Load Game panels only
relayout. The background and vignette are recomputed every frame anyway. The credits
blocker's ultrawide offset is not updated (set once at creation).

## 8. Language change and content changes

- Changing the language (settings) does **not** rebuild the main menu. Every text that
  came from a text key is a lazily evaluated string: on its next use after the
  language change it looks the key up again, so labels, buttons, footers and the
  warning switch language on the next frame. Upper-casing and wrapping follow the new
  text. Fonts are rebuilt lazily for the new language (`ui-style.md` §2.2).
- Not refreshed: the title sprite's per-language override (chosen when styles were
  loaded; UNVERIFIED whether a restart is needed — switch between English and
  Simplified Chinese in the original's settings and look at the title), sizes computed
  once from text (tutorial entry heights, host-server description height), the cached
  text position/alignment of blocks whose text is not reassigned (UNVERIFIED: compare
  the right-aligned footer lines after a switch to a fresh start), and remote content
  (`language` conditions are only re-checked on a rebuild; the snapshot's texts are
  English literals anyway).
- Abyssal rule: after a language change the main menu must look like a fresh start in
  the new language, unless a check of the original shows a visible difference that
  matters for parity (then spec it here).
- Content package changes re-pick the background (§2.1), and tutorial changes rebuild
  the Tutorials list (§5.5).

## 9. Input

- Mouse only for the menu itself; there is **no gamepad navigation** and no keyboard
  focus traversal (Tab/arrows) for the navigation buttons in the original.
- Escape on the main menu, in priority order (global handler): release a focused text
  box; close the Steam social overlay if open; close an open verification prompt (the
  open-link prompt); close the bug-report box; let plugins consume it. It never closes
  a panel and never opens the pause menu (the pause menu refuses to open while the main
  menu is the active screen).
- Enter in a message box triggers its "enter" action if it has one.
- Ctrl+Shift+Tab toggles the Steam social overlay (global; out of scope).
- Clicking a navigation button plays the UI "select" sound; badge buttons as well.

## 10. Music

The music selector uses type `menu` while the active screen is not the game screen and
the game screen has never been entered in this session; after the first round it uses
type `default` on non-game screens. Exceptions (`audio.md` §5.2): before any screen
is selected (startup) the type is `menu`; editors, test mode and the server lobby use
`editor`. Vanilla's `menu` track is the music entry with identifier `mainmenumusic` in
`Content/Sounds/sounds.xml` (overridden by the Home & Harbor DLC). Track selection and
fades (sequential, not a cross-fade) are in `audio.md` §5.

## 11. Abyssal deviations (decided 2026-12-20)

These follow from `AGENTS.md` §2.3 (branding) and the no-unrequested-network rule.
Decisions were made with the user; see `docs/adr/0006-remote-content-opt-in.md`.

1. **Version line**: Abyssal's own version and the target game version (own i18n
   string, e.g. "Abyssal 0.1.0 (game 1.15.40.0)"), in the original's place and font.
2. **Copyright lines**: replaced by Abyssal's own disclaimer (a reimplementation of the
   engine that requires the original game; own i18n string), same place and font. The
   original's copyright lines are not shown.
3. **Privacy-policy link**: omitted (Abyssal collects no data).
4. **Analytics status line**: omitted.
5. **Remote content and spam list**: off by default. A setting ("load news from the
   game's website", own i18n string) enables fetching the remote `MenuContent.xml`, its
   images and the global spam list (§6.10). With it off, the notification column is
   empty and no request is made.
6. **Remote `Link` URLs**: always opened only after a confirmation prompt (§6.6).
7. **Host Server enabling**: the button is enabled and the panel is built
   (`host-server-menu.md`); Start runs the checks of §6.1 steps 1–3, logs the
   dedicated server's arguments and shows a "not implemented yet" notice until the
   networking work (phase 6) can launch the server.
8. **"Support the author" block** (`docs/adr/0008-support-the-author-block.md`): a
   framed block at the top-right corner (where the notification column starts) with
   the USDT donation addresses (TRON TRC20, Ethereum ERC20), their QR codes and a
   warning to send only USDT on the shown network; clicking an address copies it.
   Hidden while a panel is open.

## 12. Data references

Style names used directly by the screen: `MainMenuBackground`, `mainmenuvignette`
(`MainMenuVignette`), `TitleText`, `InnerFrame`, `GUINotificationButton`,
`MainMenuGUITextBlock`, `MainMenuGUIFrame`, `MainMenuGUIButton`,
`MainMenuCampaignIcon`, `MainMenuMultiplayerIcon`, `MainMenuCustomizeIcon`,
`MainMenuOptionIcon`, `GUIUpdateButton`, `TalentPointNotification`, `GUIFrame`,
`GUIFrameListBox`, `ObjectiveIndicatorCompleted`, `GUIBackgroundBlocker`,
`OuterGlow`, `GUITextBlock` (default text-block style); Host Server panel:
`PlayStyleBanner.<style>`, `InnerGlow`, `GUISlopedHeader`, `UIToggleButton`,
`GUIMinusButton`, `GUIPlusButton`, `GUIButtonLarge`; shipped remote snapshot:
`MainMenuNotificationButton`, `MainMenuNotificationButtonLarge`, `TextFrame`,
`GUIButtonSmall`. Fonts: `Font`, `SmallFont`, `LargeFont`, `SubHeadingFont`. Named
colours: `Red`, `Orange`.

Text keys: `CampaignLabel`, `MultiplayerLabel`, `CustomizeLabel`, `TutorialButton`,
`LoadGameButton`, `NewGameButton`, `JoinServerButton`, `HostServerButton`,
`settingstab.mods`, `settingstab.dlc`, `SubEditorButton`, `CharacterEditorButton`,
`SettingsButton`, `EditorDisclaimerWikiLink`, `EditorDisclaimerWikiUrl` (absent),
`wikinotice`, `CreditsButton`, `QuitButton`, `ModUpdatesAvailable`, `DLCAvailable`,
`versionmismatchwarning`, `GameAnalyticsStatus.{Unknown,Error,Ask,No,Yes}`,
`privacypolicy`, `openlinkinbrowserprompt`, `Yes`, `No`, `tutorialskipwarning`,
`tutorialwarningskiptutorials`, `tutorialwarningplaytutorials`, `startgamebutton`,
`close`; Host Server panel: `ServerName`, `MaxPlayers`, `Password`, `Language`,
`ServerExecutable`, `PublicServer`, `PublicServerToolTip`,
`ServerSettingsBanAfterWrongPassword`, `HostServerKarmaSetting`,
`hostserverkarmasettingtooltip`, `StartServerButton`, `serverplaystyle`,
`servertag.<style>`, `servertagdescription.<style>`, `Warning`,
`ModServerExesAtYourOwnRisk`, `forbiddenservernameverification`,
`versionmismatch.verifylaunch`, `pleasewait`, `waitforsubmarinehashcalculations`,
`cancel`.

Config attributes (`settings.md`): `tutorialskipwarning`, `remotemainmenucontenturl`,
`disableglobalspamlist`, `DismissedNotifications`, `language`, graphics size/mode.

## 13. Test plan

Fixtures are hand-written; tests needing the install are `#[ignore]` and read
`ABYSSAL_GAME_DIR`.

1. **Layout unit tests** (fixture styles with simple rectangles): component rects of
   the column, groups, icons, headers, buttons, title, footers, warning and every panel
   frame at 1920×1080, 1280×720, 2560×1440 and an ultrawide 2560×1080 / 3440×1440,
   against §4.6, §3.3, §5.3 (and recomputed values for the others).
2. **Background maths**: draw area, scale and overhang (§2.2 table) for several
   resolutions and vignette sizes; the drift offset at chosen times, with the noise
   function checked against Ken Perlin's published reference values.
3. **Conditional evaluation**: attribute-order semantics, filter vs decider
   attributes, dismissed identifiers, unknown attributes, bad version strings, Steam
   absent.
4. **Remote content loader** on hand-written documents: every element in §6.3, `\n`
   handling, default alignments, accordion inline and pop-up placement, unknown element
   aborting the rest, leading junk before `<`, image cache file-name rule (several
   URLs), failed image skipping its children.
5. **Panel state machine**: each button's effect on the current panel, footer/title
   visibility, tutorial warning flow and config write, Host Server disabled without
   Steam, badges hidden without Steam.
6. **Screenshot parity** against the original (ignored tests, install + reference
   screenshots captured by hand): main menu with no panel open, remote content disabled
   in the original's config (`remotemainmenucontenturl=""`), HUD/text scale 1, at
   **1920×1080** and **1280×720**, in **English** and **Russian** (plus one CJK language
   for the title override, e.g. Simplified Chinese). The background region is masked
   (or compared with the drift frozen at a known offset), since the original's time
   cannot be controlled. Additional captures: hover on one navigation button; each
   panel frame open (Settings, Tutorials, Host Server, Credits at a known scroll
   position masked); the version-mismatch warning (Abyssal side forced on).
7. **Resolution change**: switch 1920×1080 → 1280×720 with the Settings panel open;
   panel positions match a fresh start; remote content rebuilt from the cache without a
   new request.
8. **Language change**: switch English → Russian on the main menu; compare to a fresh
   Russian start (§8 rule); resolve the UNVERIFIED items there.
9. **No network**: with consent off, assert no HTTP request is made at menu creation.

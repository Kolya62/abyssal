# Settings menu (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the in-game settings
menu of the original client: where it appears, its frame, tabs, every row of every tab,
how values are shown, key rebinding, and when changes take effect. Written in our own
words; no code copied. The stored settings themselves (attribute names, defaults,
ranges, slider snapping, file writing, what "apply" does to each subsystem) are in
`settings.md`; this spec only points to it. Generic component behaviour (anchors,
pivots, scale bases, layout groups, buttons, tick boxes, dropdowns, scroll bars, list
boxes, tooltips, flash effect) is in `gui-layout.md`. Fonts, style lookup, `Size`
children and named colours are in `ui-style.md`.

"Derived" = follows from reading the code, not yet seen on screen. Pixel numbers are
derived and may be off by ±1 px because of integer truncation.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`M/` = `Libraries/MonoGame.Framework/Src/MonoGame.Framework/`.

## Sources

- `C/Settings/SettingsMenu.cs` (whole menu: frame, tabs, rows, rebinding, apply/close)
- `C/GUI/GUI.cs` (in-game overlay container, pause menu "Settings" button,
  persisting-element update order, confirmation box helper, UI scale helpers)
- `C/GameMain.cs` (Escape key handling, pause while menu open, graphics apply and the
  resolution-changed event)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (main-menu panel size and position, the
  Settings / Mods / Extra content entry buttons, rebuild on resolution change)
- `S/Settings/GameSettings.cs` (applying a new config, change detection, default key
  maps, default aim assist)
- `C/PlayerInput.cs` (key/mouse binding names, "clicked" semantics)
- `M/Input/KeyboardState.cs` (order of pressed keys)
- `S/InputType.cs` (list and order of bindable inputs)
- `C/GUI/RectTransform.cs` (scale bases), `C/GUI/GUIComponent.cs` (style size
  restrictions, flash), `C/GUI/GUIButton.cs`, `C/GUI/GUITickBox.cs`,
  `C/GUI/GUIDropDown.cs`, `C/GUI/GUITextBlock.cs`, `C/GUI/GUILayoutGroup.cs`
- `C/Steam/WorkshopMenu/Immutable/ImmutableWorkshopMenu.cs`,
  `C/Steam/WorkshopMenu/Mutable/MutableWorkshopMenu.cs` (Mods tab, summary only; full
  spec in `workshop-menu.md`)
- `C/Sounds/SoundManager.cs` (volume re-application, device loss),
  `C/Networking/Voip/VoipCapture.cs` (capture loss)
- `C/Settings/IgnoredHints.cs`, `C/Networking/SpamServerFilter.cs` (Gameplay buttons)
- `S/GameAnalytics/GameAnalyticsConsent.cs` (consent tick box)
- `S/Text/TextManager.cs`, `S/Text/LocalizedString/LocalizedString.cs`,
  `S/Text/RichString.cs` (language change behaviour)
- Install: `Content/UI/style.xml` (styles listed in §12.1),
  `Content/Texts/English/*.xml`, `Content/Texts/Russian/*.xml` (text keys in §12.2;
  all keys checked present in both languages except where noted)

Related specs: `settings.md` (values), `gui-layout.md` (components), `ui-style.md`
(styles, fonts, scale), `texts.md` (lookup, fallback, language).

## 1. Entry points and placement

There is at most **one** settings menu at a time. Opening a new one first closes the
existing one (with the close rules of §11.3, but without restoring volumes).

### 1.1 Main menu panel

- Opened by the main-menu buttons with text keys `SettingsButton` (opens on the
  Graphics tab), and the main menu's Mods and Extra-content entries (open the same menu
  with the Mods resp. Extra Content tab selected).
- Parent: the main menu's settings panel, an **invisible** container (no style):
  relative size (0.6, 0.8) of the screen, min 600×400, max 2000×1500 px. Not ultrawide:
  anchored and pivoted centre-right, moved inwards by 5 % of the screen width.
  Ultrawide (`ui-style.md` §3): centred, no offset. At 1920×1080 the panel is 1152×864
  at x 672…1824, y 108…972 (derived).
- No background blocker; the main menu stays visible and usable around it. The game is
  not paused (there is nothing to pause).
- Selecting another main-menu entry closes the settings menu (§11.3) and silently drops
  pending changes. There is no "unsaved changes" prompt anywhere.
- Clicking the main menu's Settings entry while the menu is open rebuilds it (pending
  changes dropped, Graphics tab).

### 1.2 In-game overlay

- Opened from the pause menu button with text key `PauseMenuSettings` (pause menu:
  Escape outside the main menu). The pause menu is hidden while the settings overlay is
  shown.
- Overlay container: full-screen, no style, drawn above the normal GUI (same layer as
  the pause menu). Message boxes opened from the menu (confirmations) are added to the
  GUI update list before the overlay each frame; whether they are drawn above it is
  UNVERIFIED (open "ResetInGameHints" from the overlay and look). Inside it:
  1. a full-canvas frame with style `GUIBackgroundBlocker` (darkens everything behind);
  2. the menu's parent: centred, scale basis "smallest" (`gui-layout.md`), relative size
     (1.0, 0.8), min 640×480, with the default `GUIFrame` style (a frame is created
     without naming a style; `pause-menu.md` §8). Because the basis is the smaller screen side, at 16:9 the
     parent is **1080×864** at 1920×1080 (x 420…1500, y 108…972), i.e. narrower than
     the main-menu version (derived).
- While the overlay is open: single-player simulation is paused (not in a running
  multiplayer round), inventory input is blocked, and it counts as an input-blocking
  menu for gameplay.
- Leaving: the Close/Cancel button returns straight to the game (the pause menu does
  **not** reappear). Escape closes the overlay **and opens the pause menu** (the normal
  Escape chain: the settings overlay is not a separate step in it; with the pause menu
  flag already cleared, Escape toggles the pause menu, which first force-closes the
  settings overlay). Changing screens also closes it.

### 1.3 Rebuilds

The whole menu is rebuilt from the current settings (Graphics tab selected, pending
changes discarded, apply flash lost) whenever the game's resolution-changed event fires,
i.e. after any graphics-mode apply (`settings.md` §10: width, height, vsync, display
mode or display changed). This happens for both placements; the in-game overlay stays
open and is rebuilt in place (derived; UNVERIFIED on screen: apply a resolution change
from the pause menu and check that the overlay reappears on the Graphics tab).

## 2. Frame

### 2.1 Hierarchy (relative sizes)

All of the following fill their parent unless stated; layout-group rules per
`gui-layout.md`.

1. **Main frame**: fills the parent; default `GUIFrame` style (sliced frame sprite).
2. **Main column**: centred, 0.95×0.95 of the main frame; vertical layout group, child
   anchor top-right, no spacing, no stretch. Children top to bottom:
   1. **Title**: (1.0, 0.07); text key `Settings`, `LargeFont`, left-aligned, vertically
      centred, default `GUITextBlock` style colours.
   2. **Tab row**: (1.0, 0.86); horizontal layout group, children left to right:
      - padding (0.01, 1.0), no style;
      - **tab bar** (0.06, 1.0): vertical layout group, absolute spacing
        trunc(5 × GUI scale) px (`ui-style.md` §3), computed when the menu is built;
      - padding (0.01, 1.0), no style;
      - **content frame** (0.92, 1.0), style `InnerFrame`.
   3. **Bottom row**: width 0.92 of the main column (= content frame width), height
      0.04; horizontal layout group, stretch on, relative spacing 0.01. Because the main
      column anchors children top-right, the row is right-aligned and lines up with the
      content frame.
3. Each **tab page** is a frame without style, 0.95×0.95 of the content frame, centred.
   Exception: the Mods page fills the content frame (1.0×1.0). Only the selected page is
   visible.

### 2.2 Derived geometry at 1920×1080 (main-menu placement)

| Element | Size (px) | Notes |
|---|---|---|
| Main frame | 1152×864 | x 672, y 108 |
| Main column | 1094×820 | x 701, y 130 |
| Title row | 1094×57 | |
| Tab row | 1094×705 | |
| Tab bar | 65×705 | after 10 px padding |
| Tab button | 65×65 | square, 5 px apart |
| Content frame | 1006×705 | `InnerFrame` |
| Tab page | 955×669 | centred in content frame |
| Bottom row | 1006×32 | buttons are 37 px high (style), overflow the row by 5 px |
| Column (two-column pages) | 465 wide | gap 23 |
| Standard row | 40 high | 0.06 of page height |
| Spacer | 20 high | 0.03 of page height |

In-game overlay at 1920×1080: same proportions inside 1080×864 (tab bar ≈ 61 px,
content frame ≈ 943 px wide). UNVERIFIED until the screenshot test of §14 runs.

### 2.3 Tab bar

- One button per tab, in this order: Graphics, Audio & voice chat, Controls, Gameplay
  & UI, Mods, Mod Settings, Extra Content.
- The **Extra Content** tab exists only when the menu is opened from the main menu
  (the Mods page is then the editable variant, §8). In the in-game overlay there are
  six tabs.
- Each button: square with scale basis "smallest" (side = tab bar width), no text, its
  own max-size limits removed; style `SettingsMenuTab.<id>` where `<id>` is `Graphics`,
  `AudioAndVC`, `Controls`, `Gameplay`, `Mods`, `ModSettings`, `DLC`. Each style holds
  one 64×64 icon from `Content/UI/SettingsMenuAtlas.png` drawn keeping its aspect ratio
  (not sliced), used for all states; the state colours tint it (normal
  169,212,187; hover 220,220,220; selected 255,255,255; pressed 100,100,100; values from
  `style.xml`).
- Tooltip: text key `SettingsTab.<id>` (same ids).
- Click → that page becomes visible and that button gets the selected state; all
  others are deselected. Selecting a tab never applies or discards anything.
- Selecting the Audio tab first rebuilds the Audio page (§5.1) if the OpenAL default
  output or capture device no longer matches the saved device names.
- Mod Settings button: carries a notification badge (style `TalentPointNotification`,
  half the button size, square on height, bottom-right corner, tooltip key
  `settingstab.modsettings.newsettingsavailable`). Hidden by default; shown and pulsing
  (scale 1 → 1.25, period 1.5 s) after an applied mod-list change enables a package
  that registers mod settings (§9).
- The menu always opens on the Graphics tab unless the entry point selects another.

### 2.4 Bottom buttons

Two buttons with the default `GUIButton` style (height fixed by the style, 37 px at
1080p), equal widths, left to right:

1. **Close / Cancel**: text key `Close` when there are no pending changes, `Cancel`
   when there are (re-evaluated every frame, §11.1). Action §11.3.
2. **Apply**: text key `applysettingsbutton`. Enabled only when there are pending
   changes **and** either the current tab is not Mods, or the Mods page is the editable
   variant showing its installed-mods sub-tab with no item detail view open. Action
   §11.2.

There is no "reset to defaults" button for the whole menu (the Controls tab has its
own, §6.4).

## 3. Row building blocks

The Graphics, Audio and Gameplay pages are split into two columns: left (0.4875 of the
page width), a gap (0.025), right (0.4875); each column is a vertical layout group with
no spacing. On the Audio and Gameplay pages the gap shows a vertical line through its
centre, full page height, 2 px wide, colour `TextColorDim` (`ui-style.md` §5.1). The
Graphics page has no line.

Rows (heights relative to the column = page height):

- **Label**: (1.0, 0.06), anchored centre-left; text left-aligned, vertically centred,
  font `SubHeadingFont`, default text-block style. Text = a text key.
- **Dropdown**: (1.0, 0.06) with `GUIDropDown` style (style fixes the height: 30 px at
  1080p). Entries in the order stated per row; the current value is selected and the
  list is scrolled to it; the opened list shows up to 10 entries (at least 2) before
  scrolling. Values not in the list: `settings.md` §6.3. Choosing an entry writes the
  pending value.
- **Slider**: a horizontal layout group (1.0, 0.06) holding
  - the slider (0.72, 1.0), style `GUISlider` (height 30 px at 1080p), handle size 0.05
    of the track, N positions (step 1/(N−1)); and
  - a value label (0.28, 1.0), default font, centred, no wrapping.
  Range, positions, label formats and initial position: `settings.md` §3–§6.1. Moving
  the slider updates the label and the pending value immediately. A tooltip, where
  listed, is on the slider (not on the label).
- **Tick box**: (1.0, 0.06) → style `GUITickBox` fixes its height (30 px at 1080p);
  label left-aligned beside the box, default font. Tooltip on the whole tick box.
- **Small button**: relative size (1.0, 1.0) of the column, but style `GUIButtonSmall`
  fixes its height (20 px at 1080p), so it is a full-width thin button; text upper-cased
  by the style.
- **Spacer**: (1.0, 0.03), invisible.

Invisible rows still take their space (layout groups skip only components that ignore
layout groups).

Percent label: text key `percentageformat` with `[value]` = rounded percent
(`settings.md` §6.1).

## 4. Graphics tab

Left column, top to bottom:

| # | Row | Text key(s) | Notes |
|---|---|---|---|
| 1 | Label | `Resolution` | |
| 2 | Dropdown | entries `<w>x<h>` | list and choice: `settings.md` §7.1 |
| 3 | Spacer | | |
| 4 | Label | `DisplayMode` | |
| 5 | Dropdown | `Windowed`, `Fullscreen`, `BorderlessWindowed` | `displaymode`, `settings.md` §3 |
| 6 | Spacer | | |
| 7 | Label | `TargetDisplay`, tooltip `TargetDisplay.Tooltip` | tooltip on the label |
| 8 | Dropdown | `PrimaryDisplayFormat` / `SecondaryDisplayFormat` | `display`, `settings.md` §7.2 |
| 9 | Spacer | | |
| 10 | Tick box | `EnableVSync`, tooltip `EnableVSyncTooltip` | `vsync` |
| 11 | Tick box | `EnableTextureCompression`, tooltip `EnableTextureCompressionTooltip` | `compresstextures` |

Right column (note: it starts with a spacer):

| # | Row | Text key(s) | Notes |
|---|---|---|---|
| 1 | Spacer | | |
| 2 | Label | `LOSEffect` | |
| 3 | Dropdown | `LosModeNone`, `LosModeTransparent`, `LosModeOpaque` | `losmode` |
| 4 | Spacer | | |
| 5 | Label | `LightMapScale` | |
| 6 | Slider | tooltip `LightMapScaleTooltip` | `lightmapscale`, percent label |
| 7 | Spacer | | |
| 8 | Label | `VisibleLightLimit` | |
| 9 | Slider | tooltip `VisibleLightLimitTooltip`; label integer or `unlimited` | `visiblelightlimit` |
| 10 | Spacer | | |
| 11 | Tick box | `RadialDistortion`, tooltip `RadialDistortionTooltip` | `radialdistortion` |
| 12 | Tick box | `ChromaticAberration`, tooltip `ChromaticAberrationTooltip` | `chromaticaberration` |
| 13 | Label | `ParticleLimit` | |
| 14 | Slider | no tooltip; label integer | `particlelimit` |
| 15 | Spacer | | |

`framelimit` and `specularity` are not shown (`settings.md` §3).

**Abyssal additions** (not in the original; `docs/adr/0026-anti-aliasing-and-mipmaps.md`), under the
texture compression tick box of the left column, all off by default: *Anti-aliasing* (drop-down: off,
FXAA, SMAA), *World resolution* (drop-down: as the window, ×1.5, ×2) and *Mipmaps* (tick box), with our
own texts (`gfx-…` in `i18n/`). They apply at once; mipmaps load the world's textures again. The
launcher's graphics page has the same three under "Abyssal extras".

## 5. Audio & voice chat tab

### 5.1 Building and rebuilding

- When the page is built (menu opening, or a rebuild) outside a multiplayer session,
  and either it is a rebuild or no voice capture is running: the capture device list is
  read; if it is not empty, any running capture is stopped and a capture is started on
  the **pending** capture device, to drive the level meter (§5.3). If no capture is
  running afterwards, the pending `voicesetting` becomes `Disabled` (this alone makes
  the menu show pending changes, §11.1, derived).
- Rebuild = the page is cleared and built again from the pending settings. Triggers:
  either "RefreshAudioDevices" button; selecting the tab while the OpenAL default
  devices differ from the saved names (§2.3); the output or capture device being lost
  while the in-game overlay is open (the sound system then switches device itself and
  stores the new choice in the current settings).

### 5.2 Rows

Left column ("audio"):

| # | Row | Text key(s) | Notes |
|---|---|---|---|
| 1 | Label | `AudioOutputDevice` | |
| 2 | Dropdown | device names | `audiooutputdevice`; list, labels, resolution of the current entry: `settings.md` §4. macOS: a read-only box (style `GUITextBoxNoIcon`) showing the current device name, refreshed every frame |
| 3 | Small button | `RefreshAudioDevices`, tooltip `RefreshAudioDevicesToolTip` | rebuilds the page |
| 4 | Spacer | | |
| 5 | Label | `SoundVolume` | |
| 6 | Slider | percent | `soundvolume`; live preview |
| 7 | Label | `MusicVolume` | |
| 8 | Slider | percent | `musicvolume`; live preview |
| 9 | Label | `UiSoundVolume` | |
| 10 | Slider | percent | `uivolume`; live preview |
| 11 | Tick box | `MuteOnFocusLost`, tooltip `MuteOnFocusLostTooltip` | |
| 12 | Tick box | `DynamicRangeCompression`, tooltip `DynamicRangeCompressionTooltip` | |
| 13 | Spacer | | |
| 14 | Label | `VoiceChatVolume` | |
| 15 | Slider | percent (0–200 %) | `voicechatvolume`; live preview |
| 16 | Tick box | `DirectionalVoiceChat`, tooltip `DirectionalVoiceChatTooltip` | |
| 17 | Tick box | `VoipAttenuation`, tooltip `VoipAttenuationTooltip` | |

Right column ("voice chat"):

| # | Row | Text key(s) | Notes |
|---|---|---|---|
| 1 | Label | `AudioInputDevice` | |
| 2 | Dropdown | device names | `voicecapturedevice`; macOS: read-only box as above |
| 3 | Small button | `RefreshAudioDevices`, tooltip `RefreshAudioDevicesToolTip` | |
| 3a | macOS only: spacer 0.003, small button `MacResetMicPermissions`, tooltip `MacResetMicPermissionsToolTip` | | confirmation box (title `MacResetMicPermissions`, text `MacResetMicPermissionsConfirm`, buttons `OK`/`Cancel`); OK resets the OS microphone permission and quits the game |
| 4 | Spacer | | |
| 5 | Label | `VCInputMode` | |
| 6 | Dropdown | `VoiceMode.Disabled`, `VoiceMode.PushToTalk`, `VoiceMode.Activity`; per-entry tooltips `VoiceMode.<member>Tooltip` | `voicesetting` |
| 7 | Spacer | | |
| 8 | Label | `NoiseGateThreshold` | visible only while pending `voicesetting` = `Activity` |
| 9 | Level meter + noise-gate slider | | §5.3 |
| 10 | Spacer | | |
| 11 | Label | `MicrophoneVolume` | |
| 12 | Slider | percent of raw value | `microphonevolume` |
| 13 | Spacer | | |
| 14 | Label | `CutoffPrevention` | |
| 15 | Slider | tooltip `CutoffPreventionTooltip`; label `<n> ms` (literal " ms", not a text key) | `voicechatcutoffprevention` |

Live preview: moving a volume slider immediately sets the matching sound category
gain (sound → default and water-ambience categories; music; UI; voice). The voice
preview uses the raw slider value (up to 2), while a normal apply caps it at 1
(`settings.md` §10; derived difference). Gain chain, device lists and device fallback:
`audio.md` §3 and §6.

### 5.3 Level meter and noise gate

- Row (1.0, 0.06): a progress bar (style `GUIProgressBar`, initial fill 0) and, over it,
  filling it, a slider (style `GUISlider`, white, handle size 0.03, step 0.01, its track
  frame hidden). Meter fill, colours, slider mapping: `settings.md` §6.2. No numeric
  label.
- The meter is always visible; the slider and the label of row 8 are shown only in
  Activity mode (checked every frame, so switching the dropdown shows/hides them at
  once). Hidden parts keep their space.
- With no capture running the meter shows 0.

## 6. Controls tab

### 6.1 Layout

A single centred column: vertical layout group, 0.5 of the page width, anchored and
pivoted top-centre, children centred horizontally. Top to bottom:

1. Label `AimAssist`.
2. Slider, tooltip `AimAssistTooltip`, percent label (`aimassistamount`, `settings.md`
   §5).
3. Tick box `EnableMouseLook`, tooltip `EnableMouseLookTooltip` (`enablemouselook`).
4. Spacer.
5. **Binding list**: list box (default `GUIListBox` style), relative size (2.0, 0.7) of
   the column, i.e. the full page width and 70 % of its height, centred. Not focusable;
   entries cannot be selected.
6. Spacer.
7. Reset row: horizontal layout group (1.75, 0.1) of the column, children centred,
   holding one small button (0.45 of the row width; style `GUIButtonSmall`), text key
   `Reset`, tooltip `SetDefaultBindingsTooltip`.

The rows of the column add up to slightly more than the page height (0.06×3 + 0.03×2 +
0.7 + 0.1); the tick box is shorter than 0.06 because of its style height, so the
overflow is small (derived; check in the screenshot test).

### 6.2 Binding rows

- Each list row: (1.0, 0.1) of the list content (10 rows fit in the visible area; the
  list scrolls), horizontal, holding two cells of (0.5, 1.0).
- Cell: a label (0.6, 1.0), font `SmallFont`, forced upper case, left-aligned; and a
  binding button (0.4, 1.0) anchored top-right, style `GUITextBoxNoIcon` (height 30 px
  at 1080p), centred text = name of the bound key or mouse button (§6.5).
- **Game inputs** (39, in this order; label key `InputType.<name>`):
  `Select`, `Use`, `Aim`, `Up`, `Down`, `Left`, `Right`, `Attack`, `Run`, `ToggleRun`,
  `Crouch`, `InfoTab`, `Chat`, `RadioChat`, `CrewOrders`, `Ragdoll`, `Health`, `Grab`,
  `DropItem`, `SelectNextCharacter`, `SelectPreviousCharacter`, `Voice`, `RadioVoice`,
  `LocalVoice`, `Deselect`, `Shoot`, `Command`, `ContextualCommand`, `ToggleInventory`,
  `TakeOneFromInventorySlot`, `TakeHalfFromInventorySlot`, `NextFireMode`,
  `PreviousFireMode`, `ActiveChat`, `ToggleChatMode`, `ChatBox`,
  `ShowInteractionLabels`, `ScrollUp`, `ScrollDown`.
  These are split into two lists: the first 20 (`Select` … `SelectNextCharacter`) go
  in the left cells, the remaining 19 (`SelectPreviousCharacter` … `ScrollDown`) in the
  right cells, row by row. So row 1 = `Select` | `SelectPreviousCharacter`, row 2 =
  `Use` | `Voice`, …, row 19 = `DropItem` | `ScrollDown`, row 20 = `SelectNextCharacter`
  alone (column-major reading order, not alternating).
- **Legacy inputs** `Chat`, `RadioChat`, `LocalVoice`, `RadioVoice`: label text is
  `legacyitemformat` with `[name]` = the normal label; label colour is halfway between
  its normal and disabled text colour; the button colour halfway between its normal and
  disabled colour, and its text colour halfway between its normal colour and the
  label's disabled text colour. They still work like other rows.
- **Inventory slots**: 10 more cells after the game inputs, two per row in order
  (rows 21–25: slots 1|2, 3|4, 5|6, 7|8, 9|10); label `inventoryslotkeybind` with
  `[slotnumber]` = 1…10. They edit `inventorykeymapping` `slot0`…`slot9`.
- Total: 25 rows.

### 6.3 Rebinding

- Clicking a binding button selects it (style "Selected" state) and deselects every
  other binding button; it is now waiting. Clicking the waiting button again deselects
  it (but see the click rule below).
- While waiting, checked once per frame:
  1. The release of the left mouse button that selected the button is ignored (once).
  2. If **any** keyboard key is down: Escape → stop waiting, nothing changes. Otherwise
     the key with the **lowest key code** among those down (MonoGame `Keys` numbering,
     i.e. Windows virtual-key codes) is bound. Binding happens on key **press**, so
     holding Shift first binds Shift; pressing Ctrl+A together binds A.
  3. Else, on a **click** (press then release) of: left button → bound, but only if the
     cursor is not over a button outside the binding list (so clicking tabs or
     Apply/Close does not bind it; clicking empty space, a slider, a tick box, a label,
     or another binding button in the list does); right button, middle button, mouse
     buttons 4 and 5 → bound; wheel up / wheel down (any scroll in that direction) →
     bound.
  4. After binding, the button text shows the new name and all binding buttons are
     deselected.
- Consequences (derived, UNVERIFIED): clicking the waiting button again or clicking
  another binding button binds the left mouse button to the waiting input; clicking a
  tick box while waiting both binds the left button and toggles the tick box.
- In the in-game overlay, Escape also runs the global Escape handling, which closes the
  overlay and opens the pause menu (§1.2) — so Escape cancels the wait *and* closes the
  menu there (derived, UNVERIFIED). In the main menu Escape only cancels.
- There is no conflict check: several inputs may share a key; nothing is unbound
  automatically. There is no way to set an input to "none" from the menu.
- Bindings go into the pending settings like any other value (applied on Apply).

### 6.4 Reset

The Reset button, immediately in the pending settings:

- sets all game-input bindings and the 10 inventory bindings to their defaults
  (defaults are defined by key position on a QWERTY keyboard and converted to the
  current keyboard layout; inventory slots default to digits 1…9, 0);
- moves the aim-assist slider to 5 % and sets its label, **without** writing the pending
  aim-assist value (`settings.md` §5, UNVERIFIED in game);
- refreshes every binding button text and re-selects the Controls tab.

It does not touch mouse look. It counts as a pending change even if nothing differed
(§11.1).

### 6.5 Binding names

- Number-row keys `D0`…`D9` → the single digit.
- Other keys → the MonoGame key member name as is (e.g. `LeftShift`, `Space`, `Tab`,
  `OemTilde`, `None` for unbound). Not localized.
- Mouse: left → text key `Input.LeftMouse`, right → `Input.RightMouse` (on Windows,
  swapped if the system swaps mouse buttons); others → `Input.MiddleMouse`,
  `Input.MouseButton4`, `Input.MouseButton5`, `Input.MouseWheelUp`,
  `Input.MouseWheelDown`.
- A name is resolved once per binding value and kept (it does not follow a language
  change until the binding object is recreated).

## 7. Gameplay & UI tab

Left column:

| # | Row | Text key(s) | Notes |
|---|---|---|---|
| 1 | Label | `Language` | |
| 2 | Dropdown | each language's translated name | `language`; order: `settings.md` §5 |
| 3 | Spacer | | |
| 4 | Tick box | `PauseOnFocusLost`, tooltip `PauseOnFocusLostTooltip` | |
| 5 | Spacer | | |
| 6 | Tick box | `DisableInGameHints`, tooltip `DisableInGameHintsTooltip` | |
| 7 | Small button | `ResetInGameHints` | confirmation box: title `ResetInGameHints`, text `ResetInGameHintsTooltip`, buttons `Yes`/`No`; Yes clears the ignored-hints list **immediately** in memory (not a pending change; written with the next save of the settings file) |
| 8 | Spacer | | |
| 9 | Tick box | `ChatSpeechBubbles`, tooltip `ChatSpeechBubbles.Tooltip` | |
| 10 | Label | `ShowEnemyHealthBars` | |
| 11 | Dropdown | `ShowEnemyHealthBars.ShowAll`, `.BossHealthBarsOnly`, `.HideAll` | |
| 12 | Spacer | | |
| 13 | Label | `InteractionLabels` | |
| 14 | Dropdown | `InteractionLabels.Everything`, `.InteractionAvailable`, `.LooseItems` | |

Right column:

| # | Row | Text key(s) | Notes |
|---|---|---|---|
| 1 | Label | `HUDScale` | |
| 2 | Slider | percent | `hudscale`, 0.75–1.25 |
| 3 | Label | `InventoryScale` | |
| 4 | Slider | percent | `inventoryscale` |
| 5 | Label | `TextScale` | |
| 6 | Slider | percent | `textscale` |
| 7 | Spacer | | |
| 8 | Small button | `clearserverlistfilters` | confirmation box (header `clearserverlistfilters`, body `clearserverlistfiltersconfirmation`, buttons `Ok`/`Cancel`, min size 300×175); Ok **immediately** replaces the local server spam filter with an empty one and saves it to `Data/serverblacklist.xml` |
| 9 | Spacer | | |
| 10 | Spacer | | not on macOS |
| 11 | Tick box | `statisticsconsenttickbox`; tooltip `GameAnalyticsStatus.<state>` with state `Unknown`, `Error`, `Ask`, `No`, `Yes` | not on macOS; §7.1 |

### 7.1 Analytics consent tick box

- Not part of the pending settings. Ticked exactly when consent is `Yes`; the tick state
  and tooltip are re-synced every frame from the consent state; disabled when the state
  is `Error`, and always disabled in debug builds.
- Ticking asks for consent (state `Ask` → the consent prompt opens once content has
  loaded). Unticking shows a "please wait" box (text key `PleaseWait`) and sends `No`;
  the box closes when the answer is sent.
- Abyssal: behaviour is an open question (§13).

## 8. Mods tab (summary)

Content is the mod-list ("workshop") menu, filling the content frame. Full layout and
behaviour: `workshop-menu.md`. Menu-level rules only:

- Opened from the main menu: the **editable** variant (enabled/disabled lists with
  drag and drop, core package selector, search and filters, auto order, presets; with
  Steam also sub-tabs for popular mods and publishing and a "find mods" button). Its
  mod-list changes are pending changes of the settings menu (§11.1) and are applied by
  Apply only while its installed-mods sub-tab is shown without an item detail page
  (`workshop-menu.md` §7).
- Opened outside the main menu: the **read-only** variant (core package name, enabled
  list, search box, text `CannotChangeMods`; `workshop-menu.md` §2). Apply is disabled
  while this tab is selected.

## 9. Mod Settings tab (summary)

Shows settings registered by code mods (plugins) for enabled packages. Content is
defined by the mods; the frame is:

- Heading `settingstab.modsettings`, `SubHeadingFont`, bottom-left aligned, padding
  25 left / 5 bottom, row (1.0, 0.05).
- Below: left 30 %: list box of enabled packages that registered settings (package
  name per entry, in enabled-package order); right 70 %: list box (no selection,
  padding 10) with the selected package's setting controls, a small gap, and a small
  button `settingstab.modsettings.resetsettings` (0.4 × 0.03, hidden until a package is
  selected) that resets that package's settings the local user may change. Both lists
  0.9 of the page height. The first package is selected automatically.
- Mod setting changes are pending changes (§11.1); Apply applies them and, outside
  multiplayer, saves them; Close reverts them.
- Abyssal: this needs the plugin settings API in the compat layer
  (`AGENTS.md` §5.4); until then the tab shows the empty frame.

Exact frame (filled the same way with no settings registered):

- The page holds a vertical layout group filling it (no stretch, no spacing).
- Heading text block, relative (1.0, 0.05): text `settingstab.modsettings`,
  `SubHeadingFont`, alignment bottom-left, padding left 25 and bottom 5 (top and right
  0).
- A horizontal layout group of relative size (1.0, 1.0) of the page (so it runs past
  the page bottom by 5 %), holding two style-less frames: left (0.3, 1.0) and right
  (0.7, 1.0).
- Left: a vertical group (1.0, 0.9) at the frame's top with a list box (1.0, 1.0),
  default style: the packages.
- Right: a vertical group (1.0, 0.9), child anchor top-centre, with a list box
  (1.0, 1.0), default style, selection mode none, padding 10 on all sides; then an
  empty frame (1.0, 0.015) and the reset button (0.4, 0.03), style `GUIButtonSmall`,
  hidden. Both follow the full-height list, so they lie outside the group (clipped by
  nothing; invisible or empty in practice).
- The tab button gets a hidden notification badge: a button with style
  `TalentPointNotification`, half the tab button's height, square, anchored
  bottom-right, tooltip `settingstab.modsettings.newsettingsavailable`; shown when new
  mod settings appear after Apply.

## 10. Extra Content tab

Only in the main-menu placement. Sources: `C/Settings/SettingsMenu.cs` (the tab), `C/Settings/DLC/DlcInfo.cs`,
`C/Steam/WorkshopMenu/Mutable/MutableWorkshopMenu.cs` (switching a package), the install's `Data/dlc_catalog.xml`.

**What is listed.** The entries of `Data/dlc_catalog.xml` (`name`, `descriptiontag` or else `description`, `iconpath`, `appid`,
`hascontentpackage`) with `hascontentpackage="true"`. An entry belongs to the content package from the `DLC` folder with the same
`steamappid`.

**The page.** A refresh button (square, 0.066 × the page height, top-right, style `GUIReloadButton`, tooltip `RefreshModLists`) builds
the tab anew. The entries stand side by side in an area of 1.0 × 0.8 in the middle (0.5 × 0.8 if there is only one; with more than two
the original scrolls sideways). Each: the cover, below it one button as wide as 0.85 of the entry.

**The cover** is drawn in grey (weights 0.299, 0.587, 0.114) while the expansion is off or not owned. Under the mouse it turns like a card
in a fifth of a second; its back is the mirrored cover, darkened to 0.15, with the description on it once it has turned.

**The button**, by how the expansion stands:

| State | Button |
|---|---|
| owned and here | `dlcdisable` (red) or `dlcenable` (green): moves the package to the end of the other list of the **pending** mod list; Apply makes it count |
| owned, not here | `dlcinstall` with a progress bar (`dlcinstallwaiting`, `PublishPopupDownload`, after 5 s without progress a badge with `dlcstuckwaiting`) |
| not owned | `dlcinstall`, and on the cover a store button (style `StoreAddToCrateButton`, tooltip `dlcbuylinktooltip` with `[dlcname]`) |

**Without Steam** the original shows only a red `dlcnodlcs` (`SubHeadingFont`) and `dlcnodlcsdescription`, and lists expansions among the mods.

**Abyssal** (user report 2026-12-26: Home & Harbor stood among the mods, and the tab said that there is no Steam):

- Expansions are never among the mods, with Steam or without. The tab lists what is in the `DLC` folder also without Steam, and it can be
  switched on and off there, as in the original's mod list. The two texts are shown only if there is nothing to list.
- Steam is asked whether the player has an expansion as soon as it runs. If it says no, the entry is that of the third row, although the
  files lie on the disk: the game's own depot brings them to everybody. The install button is off then, with the tooltip `dlcnotowned`,
  so that nobody can switch on what they do not have.
- **Deviation, user decision 2026-12-26**: the original drops an expansion that is enabled but not owned when it starts with Steam. Abyssal
  leaves it as it is, and the button is `dlcdisable` then.
- Installing opens Steam (`steam://install/<app>`), the store its web page. There is no progress bar; the refresh button looks again.
- More than two entries are not scrolled; there is one today.
- Home & Harbor's plugin is part of Abyssal, so nothing says that its C# code does not run.

## 11. Pending changes, Apply, Close

### 11.1 Pending copy and change detection

- On opening (and on every rebuild) the menu takes a copy of the current settings: the
  **pending** copy. All tabs edit only this copy, except the items explicitly marked
  "immediately" (§11.4).
- "Has pending changes" = the pending copy differs from the current settings, **or** the
  editable Mods page has mod-list changes, **or** any mod setting has a pending change.
  It is re-evaluated every frame (Close/Cancel text, Apply enabled state).
- Comparison is field by field: numbers and strings by value, enums by value, but the
  key-binding tables by **identity**: any rebinding or Reset counts as a change even if
  the resulting bindings are identical (derived from .NET equality of the original's
  types; UNVERIFIED on screen: rebind a key to the same key and watch the Close button
  turn into Cancel). Abyssal should reproduce this visible behaviour.
- Moving a slider back to its original position only clears the change if the snapped
  value equals the stored one exactly (off-grid stored values never come back,
  `settings.md` §6.1).
- If another part of the game changes the current settings while the menu is open,
  some code paths (e.g. the mod list's auto-order tick box) replace the pending copy
  with the current settings; the controls are not refreshed and keep showing the old
  pending values (derived).

### 11.2 Apply

In this order:

1. Mod settings are applied, and saved to disk when not in a multiplayer session.
2. The pending copy becomes the current settings, with the effects in `settings.md`
   §10 (graphics mode re-applied if width, height, vsync, display mode or display
   changed → the menu is rebuilt, §1.3; fonts rebuilt on text-scale change; audio
   devices reopened; HUD rebuilt on HUD-scale change; item key-name texts re-parsed on
   key-binding change; volumes re-applied; language switched).
3. If the editable Mods page shows its installed-mods sub-tab: its mod-list changes are
   applied (when the mod list changed, the Mod Settings tab is first cleared).
4. `config_player.xml` is saved (`settings.md` §8).
5. The main frame flashes green (standard flash, 1.5 s, `gui-layout.md`). After a
   rebuild the flash is not visible because the flashed frame no longer exists.

The menu stays open. The pending copy now equals the current settings, so the left
button reads Close and Apply is disabled (unless step 2 itself adjusted width/height,
which always triggers a rebuild anyway).

### 11.3 Close / Cancel and other ways out

- **Close/Cancel button**: re-applies the volumes of the **current** settings (undoing
  any live preview), then closes.
- **Closing** (any way): every mod setting reverts its pending change; the Mod Settings
  page is cleared; voice capture is stopped unless a multiplayer session is running with
  voice enabled; the menu is removed; the in-game overlay flag is cleared. Pending
  changes are dropped without a prompt.
- Escape in the overlay, selecting another main-menu entry, or a screen change close the
  menu **without** re-applying volumes, so a previewed volume stays audible until the
  next time volumes are applied (derived quirk, UNVERIFIED: move the music slider, leave
  via another main-menu entry, listen).

### 11.4 Immediate actions (not pending)

- Volume sliders: live preview only; the stored value is still pending.
- "RefreshAudioDevices": rebuilds the Audio page; nothing stored.
- Opening the Audio page may start voice capture and may set pending `voicesetting` to
  `Disabled` (§5.1).
- "ResetInGameHints" (after Yes) and "clearserverlistfilters" (after Ok): immediate,
  §7.
- Analytics consent tick box: immediate, §7.1.
- macOS microphone permission reset: immediate, quits the game.
- Extra Content install/store buttons: immediate; enable/disable: pending mod list.

### 11.5 Restart, resolution and language

- Nothing in this menu asks for a restart. `compresstextures` only affects textures
  loaded afterwards (`settings.md` §3); mod-list changes reload content as part of
  Apply (mod-list spec).
- Resolution, display mode, target display and vsync: applied on Apply, immediately,
  with no confirmation or revert timer; the menu is rebuilt (§1.3).
- Language: applied on Apply, immediately, without restart and without rebuilding the
  menu. Text packs are switched and cached strings dropped (`texts.md` §5); fonts are
  rebuilt lazily for the new language (`ui-style.md` §2.2). Texts already on screen
  resolve against the new language the next time they are drawn, but their measured
  size and position stay those of the old text until a layout refresh, and strings
  computed once as plain text (slider value labels, key names, dropdown captions
  UNVERIFIED) keep the old language until recomputed (derived; UNVERIFIED on screen:
  switch English → Russian, Apply, screenshot every tab without closing the menu).

## 12. Data used

### 12.1 Style names (`Content/UI/style.xml`)

`GUIFrame`, `InnerFrame`, `GUIBackgroundBlocker`, `GUITextBlock`, `GUIButton`,
`GUIButtonSmall`, `GUIDropDown` (with children `GUITextBlock`, `GUIListBox`,
`DropDownIcon`), `GUIListBox`, `ListBoxElement` (UNVERIFIED which element style dropdown
entries use; see `gui-layout.md`), `GUIScrollBar` (list scroll bars), `GUISlider`
(children `GUIFrameHorizontal`, `GUIButtonHorizontal`), `GUITickBox`,
`GUITextBoxNoIcon`, `GUIProgressBar`, `GUIToolTip`, `SettingsMenuTab.Graphics`,
`SettingsMenuTab.AudioAndVC`, `SettingsMenuTab.Controls`, `SettingsMenuTab.Gameplay`,
`SettingsMenuTab.Mods`, `SettingsMenuTab.ModSettings`, `SettingsMenuTab.DLC`,
`TalentPointNotification`, `GUIReloadButton`, `StoreAddToCrateButton`; message boxes use
their own styles (`gui-layout.md`). Fonts: `LargeFont`, `SubHeadingFont`, `Font`,
`SmallFont`. Colours: `TextColorDim`, `Green`, `Orange`, `Red`. Texture:
`Content/UI/SettingsMenuAtlas.png` (via the tab styles).

### 12.2 Text keys

- Frame: `Settings`, `Close`, `Cancel`, `applysettingsbutton`, `SettingsTab.Graphics`,
  `SettingsTab.AudioAndVC`, `SettingsTab.Controls`, `SettingsTab.Gameplay`,
  `SettingsTab.Mods`, `SettingsTab.ModSettings`, `SettingsTab.DLC`,
  `settingstab.modsettings.newsettingsavailable`, `percentageformat`; entry buttons
  `SettingsButton`, `PauseMenuSettings`.
- Graphics: `Resolution`, `DisplayMode`, `Windowed`, `Fullscreen`,
  `BorderlessWindowed`, `TargetDisplay`, `TargetDisplay.Tooltip`,
  `PrimaryDisplayFormat`, `SecondaryDisplayFormat`, `EnableVSync`,
  `EnableVSyncTooltip`, `EnableTextureCompression`, `EnableTextureCompressionTooltip`,
  `LOSEffect`, `LosModeNone`, `LosModeTransparent`, `LosModeOpaque`, `LightMapScale`,
  `LightMapScaleTooltip`, `VisibleLightLimit`, `VisibleLightLimitTooltip`, `unlimited`,
  `RadialDistortion`, `RadialDistortionTooltip`, `ChromaticAberration`,
  `ChromaticAberrationTooltip`, `ParticleLimit`.
- Audio: `AudioOutputDevice`, `AudioInputDevice`, `RefreshAudioDevices`,
  `RefreshAudioDevicesToolTip`, `SoundVolume`, `MusicVolume`, `UiSoundVolume`,
  `MuteOnFocusLost`, `MuteOnFocusLostTooltip`, `DynamicRangeCompression`,
  `DynamicRangeCompressionTooltip`, `VoiceChatVolume`, `DirectionalVoiceChat`,
  `DirectionalVoiceChatTooltip`, `VoipAttenuation`, `VoipAttenuationTooltip`,
  `VCInputMode`, `VoiceMode.Disabled`, `VoiceMode.PushToTalk`, `VoiceMode.Activity`,
  `VoiceMode.DisabledTooltip`, `VoiceMode.PushToTalkTooltip`,
  `VoiceMode.ActivityTooltip`, `NoiseGateThreshold`, `MicrophoneVolume`,
  `CutoffPrevention`, `CutoffPreventionTooltip`; macOS: `MacResetMicPermissions`,
  `MacResetMicPermissionsToolTip`, `MacResetMicPermissionsConfirm`, `OK`.
- Controls: `AimAssist`, `AimAssistTooltip`, `EnableMouseLook`,
  `EnableMouseLookTooltip`, `InputType.<name>` (39 names, §6.2), `legacyitemformat`,
  `inventoryslotkeybind`, `Reset`, `SetDefaultBindingsTooltip`, `Input.LeftMouse`,
  `Input.RightMouse`, `Input.MiddleMouse`, `Input.MouseButton4`, `Input.MouseButton5`,
  `Input.MouseWheelUp`, `Input.MouseWheelDown`.
- Gameplay: `Language`, `PauseOnFocusLost`, `PauseOnFocusLostTooltip`,
  `DisableInGameHints`, `DisableInGameHintsTooltip`, `ResetInGameHints`,
  `ResetInGameHintsTooltip`, `Yes`, `No`, `ChatSpeechBubbles`,
  `ChatSpeechBubbles.Tooltip`, `ShowEnemyHealthBars`, `ShowEnemyHealthBars.ShowAll`,
  `ShowEnemyHealthBars.BossHealthBarsOnly`, `ShowEnemyHealthBars.HideAll`,
  `InteractionLabels`, `InteractionLabels.Everything`,
  `InteractionLabels.InteractionAvailable`, `InteractionLabels.LooseItems`, `HUDScale`,
  `InventoryScale`, `TextScale`, `clearserverlistfilters`,
  `clearserverlistfiltersconfirmation`, `Ok`, `statisticsconsenttickbox`, `PleaseWait`,
  `GameAnalyticsStatus.Unknown`, `GameAnalyticsStatus.Error`, `GameAnalyticsStatus.Ask`,
  `GameAnalyticsStatus.No`, `GameAnalyticsStatus.Yes`.
- Mods (read-only variant): `enabledcore`, `enabledregular`, `CannotChangeMods`.
- Mod Settings: `settingstab.modsettings`, `settingstab.modsettings.resetsettings`.
- Extra Content: `RefreshModLists`, `dlcnodlcs`, `dlcnodlcsdescription`,
  `dlcbuylinktooltip`, `dlcinstall`, `dlcenable`, `dlcdisable`, `dlcnotowned`,
  `dlcinstallwaiting`, `dlcinstalldownloaded` (missing in English), `dlcstuckwaiting`,
  `PublishPopupDownload`.
- Language names: each text pack's `translatedname` (`texts.md`).

Text keys are looked up case-insensitively (`texts.md` §3); the casing above follows the
usage, not the files.

## 13. Notes for Abyssal

- Platform-specific rows: Abyssal follows the platform it runs on (macOS rows only on
  macOS).
- Steam-only parts (Mods sub-tabs, Extra Content) depend on the Steamworks integration;
  without it, show exactly what the original shows without Steam.
- The analytics consent row is **hidden** (decided with the user 2026-12-20: Abyssal
  sends no analytics). The rows below it move up by one row; nothing else changes.
- Abyssal adds one row to the Gameplay tab for the remote-content opt-in
  (`docs/adr/0006-remote-content-opt-in.md`), in the place of the hidden analytics
  row, with an own i18n label and tooltip.
- Below it Abyssal adds "Use Steam" (`online.use_steam`) and "Steam achievements" (`online.achievements`), both on by default
  (`net-steam.md` §11, `achievements.md` §7).
- Reproduce the quirks marked "derived" only after they are confirmed in the original;
  until then implement the straightforward reading given here.
- Current Abyssal gaps (2026-12-20): the Mod Settings tab shows only its empty frame (no plugins yet);
  the Extra Content tab is there since 2026-12-26 (§10). Rebinding (lowest key code,
  no binding over buttons outside the list), the confirmation boxes and the green
  apply flash, audio device lists, "RefreshAudioDevices" and the level meter with the
  noise-gate slider are done.

## 14. Test plan

Fixtures: hand-written minimal `style.xml` (the §12.1 styles with simple coloured
sprites), English and Russian text fixtures containing only the §12.2 keys (our own
placeholder strings), a `config_player.xml` with known values (including an off-grid
`visiblelightlimit`, a legacy binding, `voicesetting="Activity"`).

Unit / layout tests (no install):

1. Tab order and count: 7 tabs from the main menu, 6 in the overlay.
2. Row order and component types of every tab match §4–§7 (walk the built component
   tree).
3. Geometry at 1920×1080 for both placements matches §1–§2.2 (±1 px).
4. Binding list: 25 rows, column-major split 20/19, inventory rows 21–25, legacy rows
   dimmed.
5. Rebinding state machine (§6.3) with scripted input: key press, Escape, combos (lowest
   key code), each mouse button, wheel, click on a tab button (no bind), click on
   another binding button (binds left mouse).
6. Pending/Apply/Close: button text and Apply enabled state for: no change, slider moved
   and moved back, rebind to the same key, Reset, Mods tab sub-states; Close restores
   previewed volumes; leaving via another main-menu entry does not.
7. Apply of a resolution change rebuilds the menu on the Graphics tab.
8. Noise gate label/slider visibility follows the input-mode dropdown.

Screenshot parity (manual capture from the original, `ABYSSAL_GAME_DIR`, `#[ignore]`):

- Resolution 1920×1080, Borderless, HUD/text scale 100 %, default config otherwise.
- Languages: English and Russian.
- Main-menu placement: one screenshot per tab (Graphics, Audio, Controls scrolled to
  top and to bottom, Gameplay, Mods (no Steam), Mod Settings (no plugins), Extra
  Content (no Steam)); Audio with input mode Activity; a dropdown opened (Resolution);
  a binding button waiting; a tooltip shown (EnableVSync).
- Overlay placement (pause menu → Settings in a single-player round): Graphics and
  Controls tabs.
- After Apply: the green flash (capture mid-flash).
- Language switch without closing (§11.5): English → Russian, Apply, every tab.
- Compare per-pixel with a small tolerance for font anti-aliasing; record differences
  in the ledger.

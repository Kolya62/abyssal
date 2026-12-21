# Sub editor, part 1: the editor screen (behaviour spec)

Part 1 of the sub editor spec; index: `docs/specs/sub-editor/README.md`. Describes the
submarine editor **screen**: entering it from the main menu and leaving it, the first
state, the screen layout (top bar, entity count panel, the four drop-down panels, the
floating frames under the top bar, the entity menu with categories, search and the
prefab grid), the visibility toggles, layers, the undo history panel, the editing modes,
the right-click context menu, the editor camera deltas, the grid, the ruler, background
reference images, editor lighting, the editor dummy character, the autosave timer and its
prompt, the Test button and the return from the test round, the per-frame update order,
the frame draw order with every screen-level overlay, the master keyboard table, music
and sounds. Written in our own words; no code copied. "Derived" = follows from reading the
code, not yet seen on screen.

Target: game version 1.15.40.0, reference commit 0ff1b79.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

**Owned elsewhere (linked, not repeated):** placing prefabs, selection, moving, the
transform widget (rotate/scale toggles), snapping, clipboard, delete, undo commands and
the undo buffer rules, grouped layers in selection: `02-entity-editing.md`. Property
panels, opening items with the dummy, the wiring panel content, item assemblies, the
circuit box in the editor: `03-properties.md`. Hull/gap/waypoint tools, waypoint
generation, linked submarines: `04-hulls-gaps-waypoints.md`. Save and load dialogs:
`05-sub-info-and-load.md`. Writing `.sub` files and autosave files: `06-saving.md`.
Generic GUI: `gui-layout.md` (rect transforms, layout groups, list boxes §10.7,
dropdown §10.8, context menu §10.12, tooltips §7, UI sounds §12); styles, fonts, GUI
scale and named colours: `ui-style.md`; text lookup: `texts.md`; settings:
`settings.md` §5; camera: `camera.md`; editor draw batches: `world-rendering.md` §3.6,
`map-entity-prefabs.md` §5.4; music: `audio.md` §5.2.

## Sources

- `C/Screens/SubEditorScreen.cs` (fields and limits, UI creation, entity list, entering
  and leaving, file drop, autosave timer and prompt, dummy character, Test, entity menu
  and filter, modes, context menu, layers, GUI update list, undo history panel, per-frame
  update, draw, grid, out-of-bounds area, layer queries)
- `C/Screens/EditorScreen.cs` (editor background colour picker, leave-time resets)
- `C/Screens/EditorImage.cs` (background reference images)
- `C/Map/MapEntityPrefab.cs` (prefab tooltip text, modded check)
- `C/GameSession/GameModes/TestGameMode.cs`, `S/GameSession/GameModes/TestGameMode.cs`
  (round end returning to the editor; crew of the test round)
- `S/GameSession/GameSession.cs` (round end, forced outpost module entry point)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (editor entry, clearing the backup)
- `C/GameMain.cs` (Escape chain, no auto-pause in the editor, quit to main menu)
- `C/GUI/GUI.cs` (pause menu entries for the editor and the test round, message and
  prompt helpers, screen-edge indicator)
- `C/GUI/GUIContextMenu.cs` (option constructors), `C/GUI/GUIListBox.cs` (select sound
  rule), `C/GUI/GUITickBox.cs`, `C/GUI/GUIComponent.cs` (fade-out)
- `C/Camera.cs` (move smoothness), `C/PlayerInput.cs` (click/press edges, Ctrl/Shift,
  secondary mouse label)
- `C/Sounds/SoundPlayer.cs` (music type in editors), `C/Sounds/SoundManager.cs`
  (sound categories)
- `C/DebugConsole.cs` (`editsubs`/`subeditor`, `togglegrid`)
- `C/Map/Submarine.cs` (light counts), `C/Items/Components/LightComponent.cs` (what
  counts towards the light limits), `S/Map/Structure.cs` (wall list),
  `S/Map/Hull.cs` (volume), `S/Map/SubmarineBody.cs` (neutral ballast share),
  `S/Map/CoreEntityPrefab.cs` (hull/gap/waypoint/spawnpoint prefabs),
  `S/Map/MapEntityPrefab.cs` (category flags, prefab list order),
  `S/Prefabs/PrefabCollection.cs` (enumeration order), `S/Map/Entity.cs` (reserved id)
- `S/Settings/GameSettings.cs` (`editorimages` load/save)
- `C/Map/MapEntity.cs`, `C/Items/Item.cs`, `C/Map/Structure.cs`, `C/Map/WayPoint.cs`,
  `C/Map/Hull.cs`, `C/Map/Gap.cs` (only the visibility-flag and layer checks)
- Install: `Content/Texts/English/EnglishVanilla.xml`,
  `Content/Texts/English/EnglishVanillaEditorTexts.xml` (text keys), `Content/UI/style.xml`
  (style names), `Content/Sounds/sounds.xml` (UI sounds), `Content/Items/**`,
  `Content/Map/**` (survey of `subcategory` and multi-flag `category` values)

## 1. Terms

- **s**: the GUI scale (`ui-style.md`). "×s" sizes are truncated to integers where the
  original truncates (`trunc(v × s)`).
- **Editor sub**: the main submarine being edited (the only loaded sub outside a test).
- **Backup snapshot**: a submarine info captured from the editor sub when Test starts
  (§18); its `.sub` element is produced by the save routine of `06-saving.md`.
- **Dummy**: the invisible human character the editor creates and controls (§16).
- **Opened item**: the item the dummy currently has selected, i.e. whose interface or
  inventory is shown in the editor (`03-properties.md`).
- **Panels**: the four drop-down panels toggled from the top bar: visibility (§6),
  layers (§7), previously used (§5.6), history (§8).
- **Layer table**: the editor's ordered map *layer name → (visible, grouped)*
  (insertion order; §7). It lives for the whole program run, not per editor session.
- **Visibility flags**: program-wide flags that decide whether walls, structures, items,
  wires, waypoints, spawn points, links, hulls and gaps are drawn and selectable in the
  editor (§6).
- **Mode**: `default` (editing) or `wiring` (§9).
- **Prefab list order**: core entity prefabs (hull, gap, waypoint, spawnpoint), then
  structure prefabs, item prefabs, item assembly prefabs; inside each kind the order of
  the prefab collection, which in the original is the enumeration order of a hash map
  keyed by identifier with a per-process randomised string hash (**effectively random
  per run**; Decision 1).

## 2. Entering the editor

### 2.1 Entry points

- Main menu → Customize → `SubEditorButton` (`main-menu.md` §5.2): the main menu shows
  the wait cursor, waits 0.02 s, clears it and selects the editor. Selecting the main menu
  itself always **discards the backup snapshot and unloads all submarines**, so this
  entry always starts with no editor sub.
- Console `editsubs`/`subeditor` (`debug-console.md`): optional argument = a `.sub` path
  (loaded as the main sub before entering) or `ingame` (keep the current in-game sub and
  do **not** use the backup snapshot). The autosave timer is started only if the previous
  screen was not the game screen. The entity spawner is removed afterwards.
- Returning from a test round (§18.3).

### 2.2 Steps on entering (in order)

1. Generic screen switch: the previous screen's leave steps run, particles are cleared,
   the current context menu is closed, the wait cursor cleared, keyboard focus dropped
   (unless the console has it).
2. Start an asynchronous fetch of the player's published Workshop item ids (used by the
   save dialog, `05-sub-info-and-load.md`; failures are ignored).
3. Allow pause-menu toggling again (the round end of a test blocks it).
4. Make sure the autosave folder and its index file exist (`06-saving.md`).
5. Ambient light = the loaded level's ambient colour if a level is loaded, else
   (3, 3, 3, 3) (`world-rendering.md` §3.6).
6. Clear the "autosave in progress" flag.
7. Entity menu: on the very first entry of the program run open the **All** category,
   later reopen the category that was last chosen (§5.3).
8. If the backup snapshot is to be used and exists: unload all submarines.
9. Sub name label (§4.1 item 14) = the backup's name if a backup exists, else the
   current main sub's name, else `unspecifiedsubfilename` ("Unnamed"); truncated with an
   ellipsis to the label width (LargeFont).
10. Remember the entry time (for the hours-in-editor statistic, §3 step 3).
11. Clear any forced mouse-on component; switch to **default** mode (§9; does nothing if
    already default); untick the rotate and scale toggles.
12. Editor sub:
    - backup used and present → a new submarine built from the backup; if the save
      dialog's preview image exists and the backup has a live preview texture, the preview
      image shows it; the backup is discarded;
    - otherwise, no main sub → a new **empty** sub (default sub info, load errors not
      shown), then the layer table is rebuilt from the (no) entities (§7.6);
    - otherwise the existing main sub is kept.
13. Update the sub's transform without interpolation; **camera position = sub position +
    its hidden-sub position** (the sub's centre in world space). Zoom is not touched: the
    editor camera object lives for the program run, so its zoom persists between visits
    (first visit: the default zoom of `camera.md` §1, i.e. the global zoom scale; max
    zoom 10).
14. Mute the `default` and `waterambience` sound categories (gain multiplier 0). UI sounds
    and music are not affected.
15. Rebuild the linked-sub dropdown (§4.1 item 15).
16. Update the camera transform.
17. Create the dummy (§16).
18. If the `enablesubmarineautosave` setting is on (and autosave was not suppressed by the
    console entry) start the autosave timer (§17).
19. Background images: load pending images from the settings (§14.1).
20. If the layer table is empty, rebuild it from the entities (§7.6).

Never auto-paused on focus loss (the client's "pause on focus lost" excludes the
editor).

## 3. Leaving the editor

Leaving = selecting any other screen (main menu, game screen for Test). In order:

1. Close the opened item (§16.3).
2. Remove the autosave prompt if shown.
3. Hours-in-editor statistic: elapsed real time since entering (in hours) is added to
   the hours-in-editor achievement statistic unless it exceeds 1.5 × the total time the game
   has been running (then an error is logged instead, and the entry time is kept).
4. Clear the forced mouse-on component.
5. If image editing mode (§14) is on, save the settings file.
6. Clear the prefab selected for placing.
7. Close the save and load dialogs.
8. Deselect all entities; clear the undo history (`02-entity-editing.md`).
9. Release builds: deactivate console cheats.
10. Switch to default mode (this recreates the dummy if the mode changes; removed again
    in step 13).
11. Clear the music override; set the `default` and `waterambience` category gains back
    to the `soundvolume` setting.
12. Stop the autosave timer.
13. Remove the dummy (and process physics changes).
14. Close every open colour-picker message box (property colour pickers,
    `03-properties.md`), disposing their pickers.
15. Clear the entity filter (§5.4).
16. Deselect the transform widget and reset its colour (`02-entity-editing.md`).
17. Clean up static entity references (`02-entity-editing.md`).
18. Release builds: lighting and line of sight back on, the `editwater`/`editfire` cheats
    off, crew AI enabled again.

**Kept** for the next visit: the layer table, the visibility flags, hidden subcategories,
the editor lighting toggle, the entity menu open/closed state and category, the camera
zoom, grid and wiring-transparency toggles, background images and image editing mode,
the previously used list, the backup snapshot (only set by Test). **Lost**: undo history,
selection, filter text, opened item, mode (always default on entry).

To the main menu: the main menu then unloads all submarines and discards the backup
(§2.1), so unsaved work is gone; the back button and the pause menu ask first (§4.1
item 1, §21).

## 4. Screen layout

Everything is a child of the GUI canvas unless stated. Anchors/pivots `TopLeft` unless
stated. Positions given as "offset (x, y)" are absolute offsets from the anchor.

```
+--------------------------------------------------------------------------+
| top bar: < | Open | Save | Test | Vis Lay Rec Hist | Name   [Add sub v] | Edit Wire | Wp | Rot Scl  Editing layer: X |
+--------------------------------------------------------------------------+
| entity count |  [panel under its button]  [hull volume tooltip frame]
|  panel       |
| [save asm]   |
| [snap grid]  |
| [wire panel] (wiring mode)
|                          world view
|                                                  [✓ Autosaved.]
|                        [=== toggle ===]
+--------------------------------------------------------------------------+
| [icon] Category   Filter [_____x]   [All][Structure][Decorative]...      |
| ------------------------------------------------------------------------ |
| Category/   | grid of prefab tiles ...                                   |
| subcategory |                                                            |
+--------------------------------------------------------------------------+
```

### 4.1 Top bar

- Frame: style `GUIFrameTop`, width = canvas width, relative height 0.01 with minimum
  35 px; after the children are built the minimum height becomes
  `max(child minimum heights) / 0.8`.
- Content: a horizontal layout group (0.98 × 0.8 of the bar, anchor `Center`, child
  anchor `CenterLeft`, relative spacing 0.005).
- "Square button" below = relative size (0.9, 0.9) with **height** scale basis (a square
  0.9 × the group height). "Line" = a frame of style `VerticalLine` (style-fixed width),
  relative (0.01, 0.9). "Spacer line" = an unstyled frame (0.02, 1.0) holding a centred
  `VerticalLine` frame (0.1, 0.9).
- Tooltips marked "+ shortcut" append a new line with the shortcut text in grey
  (125,125,125) using rich text, e.g. `Ctrl + S` (literal, not localised).

Children in order:

| # | Element | Style | Tooltip key(s) | Action |
|---|---|---|---|---|
| 1 | square button | `GUIButtonToggleLeft` | `back` | Message box (no header) with `PauseMenuQuitVerificationEditor`, buttons `Yes`/`Cancel`, tagged as a verification prompt (Escape closes it). Yes: close all message boxes, select the main menu (§3). Cancel: close. |
| 2 | line | | | |
| 3 | square button | `OpenButton` | `OpenSubButton` | Drop the save dialog; open the load dialog (`05-sub-info-and-load.md`). |
| 4 | line | | | |
| 5 | square button | `SaveButton` | `SaveSubButton` + shortcut `Ctrl + S` | Drop the load dialog; open the save dialog (`05`). (A debug-build-only "mods enabled" warning exists; not reproduced.) |
| 6 | line | | | |
| 7 | square button | `TestButton` | `TestSubButton` | Test (§18). |
| 8 | line | | | |
| 9 | square button | `SetupVisibilityButton` | `SubEditorVisibilityButton` + newline + `SubEditorVisibilityToolTip` | Toggle the visibility panel (§6); hide the other three panels. |
| 10 | square button | `EditorLayerButton` | `editor.layer.button` + newline + `editor.layer.tooltip` | Toggle the layers panel (§7); hide the others. |
| 11 | square button | `RecentlyUsedButton` | `PreviouslyUsedLabel` | Toggle the previously used panel (§5.6); hide the others. |
| 12 | square button | `UndoHistoryButton` | `Editor.UndoHistoryButton` | Toggle the history panel (§8); hide the others. |
| 13 | line | | | |
| 14 | sub name label | text block, LargeFont, `CenterLeft`, relative (0.3, 0.9) | — | Shows the sub name (§2.2 step 9; updated by load/save, parts 05/06). |
| 15 | linked-sub dropdown | dropdown (`gui-layout.md` §10.8), relative (0.15, 0.9), 20 visible entries, button text `AddSubButton` | `AddSubToolTip` | Entries: saved subs of type player, sorted by name; when rebuilt on entering (§2.2 step 15) subs whose file lies directly in `Submarines/Downloaded` are excluded (the list built at UI creation does not exclude them). Choosing one starts placing it as a linked sub (`04-hulls-gaps-waypoints.md`). Opening the list clears the entity selection. |
| 16 | spacer line | | | |
| 17 | edit-mode tick box | `EditSubButton`, square | `SubEditorEditingMode` + shortcut `Ctrl + 1` | Ticking switches to default mode (§9). Unticking it by clicking while already in default mode only unticks the box (mode unchanged; derived, UNVERIFIED 6). |
| 18 | wiring-mode tick box | `WiringModeButton`, square | `WiringModeButton` + newline + `WiringModeToolTip` + shortcut `Ctrl + 2` | Ticked → wiring mode, unticked → default mode. |
| 19 | spacer line | | | |
| 20 | square button | `GenerateWaypointsButton` | `GenerateWaypointsButton` + newline + `GenerateWaypointsToolTip` | If any waypoint exists: message box (no header) `generatewaypointsverification`, buttons `ok`/`cancel`; OK runs generation. Without waypoints: generation runs at once. Generation itself: `04-hulls-gaps-waypoints.md`. On success a HUD message `waypointsgeneratedsuccesfully` in green (plays `UIMessage`). Afterwards the waypoints visibility flag is on; only the confirmed path also ticks the panel's `waypoint` box (the direct path leaves the box unticked; UNVERIFIED 9). |
| 21 | spacer line | | | |
| 22 | rotate toggle | tick box `SubEditorRotateToggle`, relative (0.9, 0.9) height basis | `SubEditor.RotateToggleToolTip` | `02-entity-editing.md` (transform widget). |
| 23 | scale toggle | tick box `SubEditorScaleToggle` | `SubEditor.ScaleToggleToolTip` | same. |
| 24 | active-layer label | text block (0.15, 1.0), centred, default font | — | `editor.layer.editinglayer` with `[layer]` = the layer selected in the layers panel, or empty when none. |

The panels toggled by items 9–12 are placed at offset
`(max(button left, entity count panel right, save-assembly frame right), top bar
height)` each time they are opened.

### 4.2 Entity count panel

- Frame (default style), relative (0.08, 0.5) of the canvas, offset (0, top bar height),
  minimum width `max(170, 1.5 × SmallFont width of SubEditorShadowCastingLights)`.
  Always shown.
- Inside: vertical stretching layout group (0.95, 0.95) centred, absolute spacing
  `trunc(4 × s)`.
- Five rows. Each row: label text block (relative width 0.75, SmallFont, `CenterLeft`)
  with a value text block as its child: relative (0.33, 1.0), anchor `TopRight`, pivot
  `TopLeft` (just right of the label), right-aligned, default font.

| Label key | Value | Limit L |
|---|---|---|
| `Items` | items in the world minus the items in the dummy's inventory | 5000 |
| `Structures` | all map entities − items − hulls − waypoints (incl. spawn points) − gaps (so structures and linked subs) | 2000 |
| `Walls` | structures whose prefab has a body (`body="true"`), even with collision disabled | 500 |
| `SubEditorLights` | shown as `n/600`: per item not inside any inventory, its light components whose `lightcolor` alpha > 0 and `range` ≥ 1 | 600 |
| `SubEditorShadowCastingLights` (label wraps) | shown as `n/100`: the above that also have `castshadows` on and `drawbehindsubs` off | 100 |

- Value colour: named colour Red when n > L, else `lerp(Green, Orange, n / L)`
  (named colours, `ui-style.md`). Recomputed every frame.
- After building, the panel's size is set to: width =
  `max over rows (label text width / 0.75) / 0.95`; height =
  `sum over rows (1.5 × row height + spacing) / 0.95`.
- The same limits drive save-time warnings (`06-saving.md`).

### 4.3 Floating frames under the top bar

All three are children of the top bar, anchor `BottomLeft`, pivot `TopLeft` (they hang
below the bar).

1. **Hull volume frame**: style `GUIToolTip`, relative (0.15, 2.0) of the bar, minimum
   (300, 85). Visible while any selected entity is a hull. Every frame its x offset =
   `max(visibility panel right, previously used panel right)` (their rectangles count
   even while hidden). Two SmallFont text blocks, each half the height (second at
   relative offset 0.5):
   - `TotalHullVolume` + ":" + newline + Σ hull volumes;
   - `SelectedHullVolume` + ":" + newline + Σ selected hull volumes, then if that sum > 0
     and `B` = 0.07 × total volume > 0: if `B / selected` < 1, a space and
     "(" + `OptimalBallastLevel` with `[value]` = `B / selected` formatted with 4
     decimals + ")"; otherwise " (" + `InsufficientBallast` + ")".
   - Hull volume = rect width × height (`hull-water.md`). 0.07 = neutral ballast share
     (matches original). Numbers use the system culture's default formatting.
2. **Save-assembly frame**: style `InnerFrame`, relative (0.08, 0.5) of the bar, minimum
   (`trunc(250 s)`, `trunc(80 s)`), offset (`trunc(10 s)`, below the entity count panel
   by its height + `trunc(10 s)`). Holds a default-style button (0.9, 0.8) centred,
   text `SaveItemAssembly`, text auto-scaled horizontally → save-assembly dialog
   (`03-properties.md`). After building, the frame's minimum height = button height / 0.8.
3. **Snap-to-grid frame**: same style and size, stacked below the save-assembly frame
   (offset y = save-assembly frame height + count panel height + `trunc(10 s)`). Button
   text `subeditor.snaptogrid` (fallback key `spriteeditor.snaptogrid`) → snap the
   selection to the grid (`02-entity-editing.md`).

Frames 2 and 3 are visible while the selection is non-empty, the mode is default and no
circuit box is open in the editor.

The wiring panel (`03-properties.md`) is created when entering wiring mode at offset
(`trunc(10 s)`, top bar height + count panel height + `trunc(10 s)`).

### 4.4 Autosave prompt

Shown when an autosave file has been written and the editor is still the selected
screen (writing: `06-saving.md`; timer: §17). Any previous prompt is removed first.

- Horizontal layout group, size (`trunc(150 s)`, `trunc(32 s)`), child of the **entity
  menu**, anchor `TopRight`, screen-space offset (`−trunc(16 s)`, `−trunc(48 s)`) (just
  above the menu's top-right corner; it slides with the menu), not focusable.
- Children: an image (0.25, 1) style `MissionCompletedIcon`, scaled to fit; a text block
  (0.75, 1) `AutoSaved` ("Autosaved."), SubHeadingFont, green, no padding, auto-scaled
  both ways.
- All three fade out: wait 1 s, fade alpha to 0 over 0.5 s, then removed.

### 4.5 Resolution change

When the backbuffer size differs from the size at UI creation, at the start of the next
update: the save/load dialogs, the save-assembly and snap frames are dropped, the whole
screen UI is rebuilt and the entity lists refilled. State held outside the widgets
survives (mode, layer table, visibility flags, hidden subcategories, lighting toggle,
undo history, category); the previously used list and the filter text are lost (derived).

## 5. Entity menu and entity list

### 5.1 Frame and header

- **Entity menu**: frame (default style), absolute size (backbuffer width,
  `trunc(359 s)`), anchor `BottomRight`.
- **Toggle button**: relative (0.15, 0.08) of the menu, minimum height 15, anchor
  `TopCenter`, pivot `BottomCenter` (sits on top of the menu's upper edge), style
  `UIToggleButtonVertical`. Tooltip: `EntityMenuToggleTooltip` + newline + the name of
  the `ToggleInventory` binding in grey (refreshed whenever the binding changes). Click:
  flip the "menu open" flag, switch to default mode, and flip the button's icon children
  vertically when closed (unflipped when open).
- **Slide**: an open state `o` ∈ [0, 1] moves toward 1 at 5/s while the menu is open and
  the mode is default, else toward 0 at 5/s. The menu's screen-space offset y =
  `lerp(menu height − 10, 0, o)`: a closed menu shows only its top 10 px (and the toggle
  button). In wiring mode the menu is always closed.
- **Content**: vertical layout group (0.98, 0.96), anchor `BottomCenter`, child anchor
  `TopCenter`, relative spacing 0.04, stretching:
  1. Header row: horizontal stretching group (0.95, 0.13), child anchor `CenterLeft`:
     - current-category icon: button (1, 1) height basis, style
       `CategoryButton.<current>` (re-styled on change), not focusable;
     - current-category name: text block (0.2, 1), LargeFont, `MapEntityCategory.All` or
       `MapEntityCategory.<Category>`;
     - filter label: text block (0.1, 1), SubHeadingFont, `serverlog.filter` ("Filter"),
       maximum width = 1.5 × its text width;
     - filter box: text box (0.17, 1), default font, with a clear button, overflow
       clipping;
     - unstyled spacer (0.075, 1);
     - category buttons, each square (height basis) with maximum size = its height: first
       **All** (style `CategoryButton.All`, no tooltip), then one per category in this
       order: Structure, Decorative, Machine, Medical, Weapon, Diving, Equipment, Fuel,
       Electrical, Material, Alien, Wrecked, ItemAssembly, Legacy, Misc — style
       `CategoryButton.<Category>`, tooltip `MapEntityCategory.<Category>`. Click → open
       that category (§5.3). The button of the current category is in the selected state.
  2. A `HorizontalLine` frame (0.8, 0.01) (the style fixes its height).
  3. List container (1.0, 0.9), unstyled, holding two list boxes filling it:
     - **categorized list**: default list style, "select on mouse down"; holds one group
       frame per (category, subcategory) (§5.2);
     - **flat list**: grid layout, "select on mouse down", shows each prefab tile in the
       selected state while that prefab is the one being placed, plays the select sound,
       hidden initially. Choosing a tile → §5.5.

### 5.2 Building the lists

Rebuilt from scratch every time a category is opened (§5.3) and after a resolution
change.

1. Header column width `Wh` = the largest of: SubHeadingFont width of
   `mapentitycategory.misc`, of every category name, and of every subcategory display
   name — each measured with spaces replaced by line breaks (i.e. the widest single
   word) — plus `trunc(50 s)`.
2. Groups: for each category in the enum order of §5.1 (excluding none), for each prefab
   in prefab list order whose category flags include it: the prefab joins group key
   *category name + raw `subcategory` string* (case-sensitive). Groups are created in
   first-encounter order. A prefab with several category flags appears in several
   groups; a prefab with no flags is in no group (only in the flat list). Hidden prefabs
   are still grouped (filtered in step 4).
   - Old content with `category="Thalamus"` was converted at load to Wrecked with
     subcategory `Thalamus` (`map-entity-prefabs.md`).
   - Core prefabs (hull, gap, waypoint, spawnpoint) have category Structure, no
     subcategory, no sprite; names `EntityName.<id>`, descriptions
     `EntityDescription.<id>`.
3. Tiles per row `N = ceil(categorized list content width / max(125 s, 60))` — computed
   once from the **whole** list width and also used for the narrower group lists.
4. Each group frame (unstyled, full list width; its "category" is the group's category):
   - a `HorizontalLine` frame at its top (full width, style-fixed height);
   - header text in the left column (width `Wh`, frame height, padding `trunc(10 s)` on
     all sides, wrapping, top-left aligned):
     - group without subcategory: the category name in SubHeadingFont;
     - with subcategory: the category name in the default font, and below it (offset y =
       that text's height + `trunc(10 s)`) `subcategory.<subcategory>` (fallback: the raw
       string) in SubHeadingFont;
     - the category name is looked up from the **first prefab's full category value**:
       when that prefab has several flags (vanilla has e.g. `Machine,Weapon`,
       `Wrecked, Legacy`) the composite key has no text and the name is empty
       (Decision 2);
   - an inner grid list right of the column: width = frame width − `Wh`, anchor
     `CenterRight`, unstyled, no scroll bar (auto-hide off), "select on mouse down",
     selection shows the prefab being placed, plays the select sound; choosing → §5.5;
   - tiles (§5.5) for each prefab of the group, skipping prefabs with `hideinmenus` or
     `hideineditors` unless debug draw is on (release builds; debug builds never skip);
   - the inner list and the frame are then sized to the content height (total tile
     height + list padding); tiles are sorted by display name (ordinal string order).
5. Flat list: a tile for every prefab in prefab list order (same hidden rule), sorted by
   display name (ordinal).

There is no attribute `allowedineditor`; `hideineditors`/`hideinmenus` are the only
filters (`map-entity-prefabs.md` §1.6).

### 5.3 Opening a category

Clicking a category button (or All), entering the editor (§2.2 step 7) and deleting an
item assembly reopen the menu with a category (or none = All):

1. Rebuild the lists (§5.2).
2. Mark the matching category button selected (All when none); set the current-category
   name and icon.
3. Remember the category; switch to default mode (§9); close the save and load dialogs;
   update the toggle button icon flip.
4. In the categorized list show only the group frames of that category (all for All),
   and make every tile visible.
5. If the filter text is non-empty, apply it (§5.4).
6. Scroll the categorized list to the top.

### 5.4 Filter

Typing in the filter box applies the filter whenever the text differs from the last
applied text. Matching is a case-insensitive substring test on the prefab's display name
(not identifier, not description).

- **Text empty or whitespace-only**: show the categorized list, hide the flat list. Walk
  the group frames in order: a frame not of the current category is hidden **and the walk
  stops there** (later frames keep their previous state, the scroll bar is not updated);
  otherwise the frame is shown and each tile is visible if its name contains the text
  (always for empty text; whitespace text keeps only names containing it). Then scroll to
  the top. (Derived from the original's early exit; with All selected no frame is hidden.)
- **Otherwise**: show the flat list, hide the categorized list; a tile is visible if
  (no category is selected or the prefab's flags include it) and its name contains the
  text; scroll to the top.
- **Clearing**: right-click on the filter box (while not placing, §12 of the update
  order), leaving the editor, or the clear button → filter "" applied, both lists
  scrolled to the top, box emptied.
- Clicking (primary release) anywhere outside the filter box removes its keyboard focus.
  `Tab` focuses it (§Keyboard).

### 5.5 Prefab tiles

Each tile (in a grid list; relative width `1/N` of that list, height = width, minimum
height 50, then minimum and maximum height fixed to its width → square):

- Frame style `GUITextBox`; user data = the prefab; mouse rect clamped to the parent.
- Frame colour: modded prefab (package is not the vanilla core package — DLC included)
  → the package's accent colour (`content-packages.md`; magenta if none); hidden prefab
  (only listed with debug draw) → red, and the name gets the prefix `[HIDDEN] `
  (literal).
- Tooltip (rich text): the name (legacy prefabs: `legacyitemformat` with `[name]`) in
  the bright text colour; then a new line and the description if non-empty; then, if
  modded, a new line with the package name in its accent colour (MediumPurple fallback).
- Content: vertical stretching group (0.8, 0.8) centred, child anchor `TopCenter`,
  relative spacing 0.03, not focusable:
  1. Icon (only if the prefab has a sprite): image (1.0, 0.8), loaded asynchronously,
     sprite effects of the icon. Items use their inventory icon and its colour if they
     have one, else their sprite with the prefab's sprite colour; other prefabs their
     sprite in white. Legacy prefabs: colour × 0.6. After layout the image scale =
     `min(width / sprite width, height / sprite height, 1.5)` and the image width is set
     to `sprite width × scale` (centred).
  2. Item assemblies: a custom-drawn preview (1.0, 0.75) (assembly icon drawing,
     `03-properties.md`), clipped to the frame, plain-text tooltip; skipped while
     textures are still loading.
  3. Name: text block (1.0, auto height), SmallFont, centred, truncated with an ellipsis
     to the width; legacy → text colour × 0.6. Empty name → console warning
     `Entity "<identifier>" has no name!` (with the package), text and tooltip = the
     identifier, red.
  4. Item assemblies from a local package that contains only that one file: a
     `GUIButtonSmall` button (1.0, 0.2), minimum height 20, text `Delete` → message box
     `DeleteDialogLabel` / `DeleteDialogQuestion` (`[file]` = assembly name), `Yes`/
     `Cancel`; Yes deletes the assembly (`03-properties.md`) and reopens the ItemAssembly
     category; failure → console error `DeleteFileError` (`[file]`).

**Choosing a prefab** (any of the three lists; a click on the delete button or its text
does nothing here):

1. Both entity lists lose their selection; the prefab is pushed onto the previously used
   list (§5.6).
2. Core prefab (hull/gap/waypoint/spawnpoint) whose visibility box (`hull`, `gap`,
   `waypoint`, `spawnpoint`) is unticked: hide the previously used panel, show the
   visibility panel at offset (`max(count panel right, save-assembly frame right)`, top
   bar height) (the layers/history panels are not hidden), tick the box and flash it
   green.
3. With an opened item: if it has its own inventory, the prefab goes into that item
   (Shift) or becomes the dragged prefab (`03-properties.md`; sounds there); if it has
   none, nothing more happens. Without an opened item: play `PickItem` and start
   placing the prefab (`02-entity-editing.md`).
4. The list keeps no selection (the callback refuses it), so the list's own select sound
   does not play.

### 5.6 Previously used panel

- Frame (default style) relative (0.1, 0.2) of the canvas, minimum (200, 200), hidden
  initially. List (0.9, 0.9) centred, scroll bar always visible, plays the select sound;
  choosing an entry = choosing that prefab (§5.5).
- Pushing a prefab: the list's selection is cleared; an existing entry of the same prefab
  is removed; a new entry is inserted **at the top**: text block (1.0, 0.05), minimum
  height 15, SmallFont, the display name truncated to the list width.
- The original intends a cap of 10 entries, but its count check looks at the list box's
  own children (background and scroll bar), never reaches 10, and the list grows without
  limit (derived; UNVERIFIED 3). Abyssal reproduces the unbounded list.

## 6. Visibility panel

- Frame (default style) relative (0.15, 0.5) of the canvas, minimum width 190, hidden
  initially. Inside: vertical stretching group (0.95, 0.98) centred.
- Ten tick boxes (1.0, 0.1), label keys and flags:

| User data | Label key | Flag | Initial (program start) |
|---|---|---|---|
| `lighting` | `ShowLighting` | editor lighting (§15) | off |
| `wall` | `ShowWalls` | structures with a body | on |
| `structure` | `ShowStructures` | structures without a body | on |
| `item` | `ShowItems` | items other than wires | on |
| `wire` | `ShowWires` | wire items | on |
| `waypoint` | `ShowWaypoints` | path waypoints | **off** |
| `spawnpoint` | `ShowSpawnpoints` | spawn points | **off** |
| `link` | `ShowLinks` | link lines between entities and linked-sub outlines | on |
| `hull` | `ShowHulls` | hulls | **off** |
| `gap` | `ShowGaps` | gaps | **off** |

- Then a header text block `subcategories` (SubHeadingFont), minimum height 1.5 × its
  text height, and a list (1.0, 0.1), minimum height = panel height / 3, with one tick
  box per distinct non-empty `subcategory` value among all prefabs (first-encounter in
  prefab list order, case-sensitive): (1.0, 0.15), SmallFont, wrapping label
  `subcategory.<x>` (fallback: raw), ticked = not hidden. Labels are auto-scaled to a
  common size; a label wider than 1.25 × its box gets the full text as tooltip and is
  truncated to 1.25 × the box width.
- Panel size after building: width = `max(current width, widest tick box label text /
  0.95)`, height = Σ children minimum heights / 0.98. The ten main labels are auto-scaled
  to a common size.
- **Effects** (editor only, while the editor is the selected screen):
  - Walls/structures/items/wires flags: the entity is not drawn and not selectable.
  - Hulls/gaps: not drawn (hulls still drawn with debug draw) and not selectable.
  - Waypoints/spawn points: icon not drawn and not hoverable unless debug draw is on.
  - Links: link lines and linked-sub drawing are skipped.
  - A hidden subcategory: items and structures of that subcategory are not drawn in any
    editor batch and not selectable.
  - Entities on a hidden layer: not drawn, not selectable (§7).
- The flags are program-wide; other code ticks boxes too: choosing a core prefab (§5.5),
  generating waypoints (§4.1), save-time "water in hulls" warning turns hulls on
  (`06-saving.md`), double-clicking hull water with the `editwater` cheat turns hulls on
  (flag only).

## 7. Layers

### 7.1 Layer table

Each map entity has a layer name (a `.sub` attribute, `06-saving.md`; empty or
whitespace = no layer). The layer table holds, in insertion order, every known layer
with two flags: **visible** (default on) and **grouped** (default off; its effect on
selection: `02-entity-editing.md`).

- Querying whether an entity's layer is visible (only while the editor is selected and
  no sub is unloading): no layer → visible; unknown layer → it is added (visible = the
  entity is not disabled, not grouped) and the answer is "visible"; else the flag.
- Querying whether it is grouped: no layer → no; unknown layer → added as above and the
  answer is **"grouped"** for that one query (quirk); else the flag. Outside the editor
  both queries answer visible/not grouped.
- Hidden layers are not drawn, not selectable; their entities also are disabled in the
  test round (§18.2 step 8).

### 7.2 Layers panel

- Frame (default style) relative (0.25, 0.4) of the canvas, minimum (300, 320), hidden
  initially. Vertical group (0.9, 0.9) centred holding:
  1. **Layer list** (1.0, 0.8): scroll bar always visible.
  2. Button area (1.0, 0.2) with two horizontal rows (1.0, 0.5) of two buttons
     (0.5, 1.0) each, style `GUIButtonFreeScale`, labels auto-scaled to one size:
     row 1 `editor.layer.newlayer` ("New layer"), `editor.layer.deletelayer`; row 2
     `editor.layer.renamelayer`, `editor.layer.selectlayer`. All but "New layer" start
     disabled and are enabled only while a layer row is selected.
- List content, rebuilt after every layer change (rebuilding clears the list selection
  and disables the three buttons):
  1. Header row: horizontal group (1.0, 0.075), child anchor `BottomLeft`, three
     `GUIButtonSmallFreeScale` buttons in upper case: (0.25) `editor.layer.headervisible`,
     (0.15) `editor.layer.headerlink` with tooltip `editor.layer.headerlink.tooltip`,
     (0.6) `name`. They do nothing; texts too wide are truncated and get the full text
     as tooltip. (The header row is the list's first element; UNVERIFIED 1.)
  2. One row per layer in table order: frame (1.0, 0.1) style `ListBoxElement`, user data
     = layer name; horizontal group `CenterLeft`:
     - (0.25) centred: a square tick box (no label) = visible;
     - (0.15) centred: a square tick box = grouped;
     - (0.6) the name, `CenterLeft`; too wide → truncated, full name as tooltip.
- **Tick boxes**: change the flag (if the layer vanished meanwhile, the panel is rebuilt
  instead). Unticking visibility of the selected layer clears the list selection (a
  hidden layer cannot be the active layer; the buttons stay enabled but act on nothing).
- **Selecting a row** (click not on a tick box): play `Select`; clicking the selected row
  again deselects it and disables the buttons; otherwise it becomes selected and the
  buttons are enabled. The selected row is the **active layer**:
  - shown in the top bar (§4.1 item 24);
  - every entity added afterwards through a stored add/delete command (placing, pasting,
    duplicating, dragging into containers, …) that is not removed gets the active layer,
    and the active row flashes green;
  - if the layer list holds keyboard focus when the entity selection update runs
    (§19 step 19), the focus is taken away from it first.

### 7.3 Layer operations

None of these is recorded in the undo history.

- **New layer** (panel button; context menu "Create new layer from selection" with the
  menu targets): name = `editor.layer.newlayer` text, made unique by appending
  ` (1)`, ` (2)`, … (first free); the given entities move into it (§7.4); the layer is
  added visible and ungrouped; the panel is rebuilt.
- **Delete layer**: every entity in that layer gets no layer; the layer is removed from
  the table. No confirmation.
- **Rename layer**: a text prompt (title `editor.layer.renamelayer`, text box pre-filled
  with the name, buttons `Ok`/`Cancel`, relative size (0.2, 0.175), minimum (300, 175)).
  OK: the layer is removed from the table; every entity in it gets the new text as layer
  (whitespace text too); if the new name is not empty/whitespace, it is added **at the
  end** of the table with the old flags unless a layer of that name already exists (then
  the entities join the existing layer and the old flags are dropped). An empty or
  whitespace name therefore acts like delete.
- **Select items in layer**: adds every non-removed entity of the layer to the selection
  (existing selection kept).

### 7.4 Moving entities to a layer

For each entity: if it is selected, the property panel is reset (rebuilt,
`03-properties.md`); its layer is set (none → empty). "Remove selection from layer"
(§10) sets the empty layer without resetting the panel.

### 7.5 Layers in the test round

After the test round starts, every layer in the table is enabled or disabled on the new
main sub according to its visible flag (layer enabling: `submarine-format.md`/`06`).

### 7.6 Rebuilding the table

Rebuilding (new empty sub on entering, after loading a sub, after pasting): remember the
old table, clear it, add each layer used by any entity in entity order (visible = the
entity is not disabled), then restore the remembered flags of layers that still exist
(order: entity order), rebuild the panel. Loading a sub with layers hidden by default:
`05-sub-info-and-load.md`.

## 8. History panel (undo history)

- Frame (default style) relative (0.15, 0.2) of the canvas, minimum (200, 200), hidden
  initially. List (0.925, 0.9) centred, scroll bar visible, plays the select sound.
- Over it, same size, an unstyled black frame (the wiring-mode notice) with a centred
  wrapping text `editor.undounavailable` in SubHeadingFont, orange; visible exactly in
  wiring mode (updated whenever the list is rebuilt, which happens on every mode change).
- Content (rebuilt whenever the history changes): one entry per stored command, newest
  at the **top**, then the entry `undo.beginning` (tooltip `undo.beginningtooltip`) at the
  bottom. Each entry: text block (1.0, 0.05), minimum height 15, SmallFont, the command
  description (`02-entity-editing.md`) truncated to the list width, tooltip = the full
  description. The entry for the **current position** (the last executed command, or
  "Beginning" when none is executed) is green.
- Clicking an entry jumps to the state right after that command (undoing or redoing as
  many steps as needed); "Beginning" undoes everything. The list's selection is cleared
  every frame while the panel is visible, so the same entry can be clicked again.

## 9. Modes

- Default (editing) and wiring. Switching to the current mode does nothing. Otherwise:
  1. set the mode and update both mode tick boxes without re-triggering them;
  2. clear highlighted entities, deselect everything (also the filtered selection);
  3. **clear the undo history** (`02-entity-editing.md`);
  4. recreate the dummy (§16; its inventory is emptied);
  5. wiring: give the dummy a new `screwdriver` item in its right hand and create the
     wiring panel (§4.3, content `03-properties.md`).
- Triggers: the two tick boxes, `Ctrl+1` / `Ctrl+2`, the entity menu toggle and any
  category opening (→ default), entering and leaving the editor (→ default).
- What changes in wiring mode at screen level: the entity menu slides closed; the
  save-assembly and snap frames hide; the history panel shows its notice and undo/redo
  keys are ignored; the selection update, placing, the context menu and the editor
  entity update do not run; the dummy's HUD (inventory) and the wiring panel are drawn
  (§20); the dummy follows the cursor; wires are highlighted under the cursor. The wiring
  behaviour itself: `wiring.md` §9 and `03-properties.md`.
- There is no separate "character mode" in 1.15.40.0: the dummy exists in both modes
  (§16).

## 10. Context menu

Opened on a **secondary-button release** in default mode when no prefab is being placed,
no item is open, the cursor is not over the filter box and no context menu exists. The
cursor being over other UI does not prevent it (derived; UNVERIFIED 5). Framework:
`gui-layout.md` §10.12 (option labels are text keys, or literal when no text exists).

**Targets**: if any highlighted entity is not selected, the highlighted entities;
otherwise the selected entities. "Has targets" = at least one.

### 10.1 With Shift held

| Label key | Enabled | Action |
|---|---|---|
| `SubEditor.EditBackgroundColor` | always | Background colour picker (§14.5). |
| `SubEditor.ToggleTransparency` | always | Toggle wiring-mode transparency (program-wide, default on; effect `03-properties.md`). |
| `SubEditor.ToggleGrid` | always | Toggle the grid (§12; default off; also console `togglegrid`). |
| `SubEditor.PasteAssembly` | always | Paste an item assembly from the clipboard at the cursor (`03-properties.md`). |
| `Editor.SelectSame` | has targets | Add to the selection every entity with a prefab whose identifier equals a target's prefab identifier, not yet selected. Gaps: if any target is a door gap, only door gaps are added, else only non-door gaps. Items with a door: their linked gap is added too. |
| `SubEditor.AddImage` | always | Add a background image (§14.2). |
| `SubEditor.ToggleImageEditing` | always | Toggle image editing mode (§14); turning it off saves the settings file. |

### 10.2 Without Shift

| Label key | Enabled | Action |
|---|---|---|
| `label.openlabel` | exactly one target, an item with a planter component, or with a component that has an interface frame and is not a connection panel, not a repairable, not a container whose inventory is not drawn | Open it with the dummy (`03-properties.md`). |
| `editor.cut` | has targets | Cut the targets (`02-entity-editing.md`). |
| `editor.copytoclipboard` | has targets | Copy the targets (`02`). |
| `editor.paste` | the copy buffer is not empty | Paste at the cursor's world position (`02`). |
| `delete` | has targets | Store a delete command for the targets, then remove each not yet removed (`02`). |
| (empty label) | never | Blank separator line. |
| `editor.layer.movetoactivelayer` | an active layer exists (§7.2) | Move the targets to it (§7.4). |
| `editor.layer.removefromlayer` | any target has a non-empty layer | Set every target's layer to empty. |
| `editor.layeroptions` | has targets | Sub-menu below. |
| hint line | never | `editortip.shiftforextraoptions` with `[button]` = the secondary mouse button's name (`Input.RightMouse`, or `Input.LeftMouse` with swapped buttons) + newline + `editortip.altforruler`. |

Sub-menu of `editor.layeroptions` ("Layer..."):
1. `editor.layer.movetolayer` (has targets) → sub-menu: `editor.layer.nolayer`, then
   every layer name in table order; each moves the targets there (§7.4).
2. `editor.layer.createlayer` (has targets) → new layer from the targets (§7.3).
3. `editor.layer.selectall` (has targets) → add to the selection every entity whose
   layer equals a non-empty layer of some target.
4. Every layer name in table order again, each moving the targets there.

## 11. Camera

The editor has its own free camera (`camera.md` §3.1, §3.6; max zoom 10). Editor
specifics:

- **Initial position**: §2.2 step 13. The view target is cleared every frame while the
  dummy exists, so the camera never follows the dummy.
- **Per-frame call** (§19 step 11): keyboard movement is disabled while a text input has
  keyboard focus, or while Ctrl is held and no entity drag is in progress (Ctrl is then
  reserved for shortcuts); otherwise it is enabled unless a circuit box is open. Zoom in
  all cases only while the cursor is over no UI element.
- **Middle-mouse pan** (`camera.md` §3.6) after the camera update, unless a circuit box
  is open; also cancels the focus glide.
- **Focus on selection** (`F`, default mode, no keyboard focus, selection non-empty):
  focus point `f` = centre of a rectangle built from the selected entities' rects with
  negated heights, merged by taking the minimum left and top and the maximum right and
  "bottom" (= top − height); centre = (left + width/2, top + height/2) with integer
  halves truncated toward zero. For one entity this is its centre; for several it is
  the true centre in x but not always in y (reproduce). Glide (each update, before the
  camera update): if any of the `Up`, `Down`, `Left`, `Right` bindings is held, the glide
  is cancelled; else the target is `(f.x, f.y − m/2)` where `m` = the visible entity
  menu height in world units (world view top minus the world y of the screen row whose
  y equals the backbuffer height minus the menu's top), so `f` ends up centred in the
  area above the menu. When both axes are within 1 unit of the target the glide stops,
  else `P ← P + (target − P) / 8` (move smoothness, `camera.md`). A focus point exactly
  at (0, 0) means "no glide" (quirk).

## 12. Grid and out-of-bounds area

### 12.1 Grid

One routine used by the editor (with zoom threshold) and the circuit box view (without,
`circuit-box.md` §8):

- Editor: drawn only when the grid toggle is on (default off), cell = sub grid size
  16 × 16, in the front batch after selection drawing (§20), depth 0 (front-most in that
  back-to-front batch).
- With threshold: nothing below zoom 0.5.
- Line thickness (world units) = `max(1, 2 × k / z)` with `k = max(1, trunc(s))`.
- Colour = white × 0.1 as RGBA (25, 25, 25, 25), drawn in the non-premultiplied batch
  (so each line blends a faint dark-grey; UNVERIFIED 7); with threshold and zoom < 1 the
  colour is further multiplied by `max(0, (z − 0.5) × 2)`.
- Let `V` = the world view rectangle (left `x0`, top `y0`, width `w`, height `h`; world Y
  up). Vertical lines at x = `floor(x0/16)×16`, stepping +16 while
  `x < floor((x0 + w)/16)×16 + 16`, each from `(x, y0)` to `(x, y0 − h)`. Horizontal lines
  at y = `ceil(y0/16)×16`, stepping −16 while `y ≥ ceil((y0 − h)/16)×16 − 16`, each from
  `(x0, y)` to `(x0 + w, y)`. Lines are centred on these coordinates.

### 12.2 Out-of-bounds area

Not used by the sub editor itself; the circuit box view uses it (`circuit-box.md` §8.2,
colour red × 0.33). Input: a square playable area of side `A` centred on the origin, a
colour, the camera. Four filled rectangles at depth 0 in the caller's batch (draw space,
Y down; view = world view rectangle):

1. top strip: full view width, from the view's top edge to the area's top edge;
2. bottom strip: full view width, from the area's bottom edge down past the view's
   bottom edge (the original's height is the view bottom **plus** `A/2`, longer than
   needed; the excess is off screen);
3. right strip: from the area's right edge to the view's right edge, vertically only the
   area's extent;
4. left strip: from the area's left edge to the view's left edge, same vertical extent.

Negative widths/heights are normalised (the rectangle spans between the two edges), so a
strip whose edge lies on the other side ends up off screen. Visible result: exactly the
part of the view outside the square is tinted once (no overlap).

## 13. Ruler

- While Alt (left or right) is held, a primary-button **press** records the cursor's
  world position as the ruler start; the start is cleared as soon as the primary button
  is not held.
- While a start exists, drawn in the HUD batch after the GUI (§20): a green line, width
  4 px, from the start to the cursor (screen space); text `"<d> m"` where `d` = world
  distance × 0.01 rounded to 2 decimals, at cursor + (`trunc(24 s)`, `trunc(24 s)`),
  default font, normal text colour, on a black background with padding 4.
  Shift: both ends rounded to the nearest 16-unit grid point first. (Whether trailing
  zeros are printed: UNVERIFIED 10.)
- The press also reaches the normal selection logic (the ruler does not consume it).

## 14. Background reference images

User images drawn behind (or, while editing them, over) the sub for tracing. A
program-wide list, persisted in the settings file.

### 14.1 Storage

- Settings element `editorimages` (`settings.md` §1, written by the settings writer)
  with one `image` child per image: `pos` (two floats "x,y"), `rotation` (radians),
  `opacity`, `path` (absolute file path as chosen), `scale`, `drawtarget` (`World` or
  `Camera`).
- Reading: missing `editorimages` → no images. A child without `path` (empty/whitespace)
  is skipped; defaults pos (0,0), scale 1, rotation 0, opacity 1; `drawtarget` parsed
  case-sensitively, anything else → `World`. Read images are kept as **pending**.
- Pending images are turned into real images on the next editor entry (§2.2 step 19):
  current images are disposed first, then each pending image's file is loaded; an image
  whose file cannot be loaded is **dropped** (and is gone from the settings at the next
  save). Writing the settings writes the real images then any still-pending ones.
- Saved when: an image is added, image editing is turned off, the editor is left while
  image editing is on, and whenever the settings are saved for other reasons.

### 14.2 Adding

Shift context menu "Add image" (§10.1) opens the file selection dialog (`file-browser.md`) at the user's
home folder (nothing if it does not exist) with filters `PNG` (`*.png`), `JPEG`
(`*.jpg, *.jpeg`), `All files` (`*.*`), PNG preselected. On choosing a file: a world
image at the cursor's world position is added, the settings are saved. Dropping image
files onto the window does **not** add background images (it sets the save dialog's
preview image, §14.6).

### 14.3 Drawing

- An image: its texture centred on its position, rotated, scaled, colour white ×
  opacity, depth 0. **Camera** images are positioned in screen pixels (default sampler
  batch, no transform). **World** images are positioned in world draw space (x, −y) and
  use the camera transform.
- Not editing: drawn right after the background clear, below everything (camera images
  first, then world images, each in list order).
- Editing (image editing mode on): drawn after the front entity batch instead (over the
  sub), and each image also draws an axis-aligned outline of its bounds (red if
  selected, else green; thickness 4 px, world images `trunc(4 / z)` world units, which is
  0 above zoom 4) and, when selected, its handle. Then the text
  `SubEditor.ImageEditingMode` in LargeFont, yellow, on black × 0.4 with padding 8,
  centred horizontally at 1/10 of the screen height.
- Bounds = position − size/2 with size = texture size × scale (rotation ignored); an
  image without texture: 512 × 512 at its position.

### 14.4 Editing (image editing mode)

Each update while the mode is on (§19 step 2):

1. Every selected image updates:
   - unless its handle is held: a primary press inside its bounds starts dragging; while
     dragging the position moves by the mouse delta (÷ zoom for world images); the drag
     ends when the primary button is released;
   - `+` (`OemPlus`) or Up arrow held: opacity +0.01 per update; `-` (`OemMinus`) or Down
     arrow held: −0.01; `0` pressed: opacity 1; clamped to [0, 1].
2. Primary press: the **first** image in list order whose bounds contain the cursor
   becomes the only selected image (clicking empty space keeps the selection).
3. `Delete`, or `Ctrl+D`: remove all selected images.
4. `Space`: every selected image switches target: world → camera: position = its
   screen position (with Shift: the screen centre), scale × zoom; camera → world:
   position = world position of the screen point (stored as (x, −y)), scale ÷ zoom.
5. Entity selection is disabled for this frame (also blocks `Delete` of entities).

**Handle** (selected image): a square 32 px widget with line thickness 3 (world images:
`max(3, trunc(3 / z))`), yellow, green while held, at distance `scale × R` from the
image centre in direction `rotation − 90°`, `R` = half the larger texture side (100
without texture); a green line from the centre to it. Holding it: rotation = angle from
the centre to the cursor + 90° (unwrapped to stay continuous with the previous angle,
clamped to ±360°), scale = distance / `R`; Shift snaps rotation to 45°, Ctrl snaps scale
to 0.1. Its tooltip shows the scale (2 decimals) and the rotation in whole degrees (the
original's text is hard-coded English; Abyssal notes).

### 14.5 Background colour

Shift context menu "Edit background colour": message box titled
`CharacterEditor.EditBackgroundColor`, buttons `Reset`, `OK`, relative size
(0.2, 0.175), minimum (300, 175). A horizontal row (1.0, 0.25) of three groups (0.33):
a SmallFont centred label `R`/`G`/`B` (0.2, minimum width 15) and an integer input
(0.7) 0–255. Any change sets the background colour and the `subeditorbackground`
setting at once (not saved). Reset: 13, 37, 69. OK: close and save the settings file.

### 14.6 File drop onto the window (screen level)

- `.sub`: read the sub info; corrupted → console error
  `Could not drag and drop the file. File "<path>" is corrupted!`; else confirmation
  (title `Load`, body `SubEditor.LoadConfirmBody` with `[submarine]`) → load it
  (`05-sub-info-and-load.md`); deny → discard.
- `.xml`: paste the file text as an item assembly at the mouse position read directly
  from the OS (`03-properties.md`).
- `.png`, `.jpg`, `.jpeg`: only while the save dialog is open: becomes the preview image
  (`05`).
- Other: console error
  `Could not drag and drop the file. "<ext>" is not a valid file extension! (expected .xml, .sub, .png or .jpg)`.

## 15. Editor lighting

- Toggle: the visibility panel's `lighting` box (off by default; kept between visits).
- While on, every update: for each item's light components the light's colour is set to
  transparent if (the item has no enabled body and is inside a container that hides its
  items) or the light belongs to a wearable, else its light colour; the light's sprite
  effects follow the item's; then the light manager updates.
- Draw: the light map is rendered before the world (§20) and multiplied over the world
  after the image-editing overlay, only if the global lighting switch is also on
  (`world-rendering.md` §3.6, §4.5).

## 16. The editor dummy

### 16.1 Creation

Created on entering (§2.2 step 17) and on every mode change (§9); an existing dummy is
removed first together with every item in its inventory.

- A human (`human` species) at world (0, 0), empty name seed, with the reserved entity
  id 65533 (`ushort` max − 2), no AI; given a fixed placeholder name.
- Its inventory slots that are not personal slots (personal = card, bag, headset,
  inner clothes, outer clothes, head) and lie in the lower half of the screen are moved
  up by `50 s` px (room for the entity menu), then the slots are rebuilt.
- It becomes the controlled character. It is never drawn in the world.

### 16.2 Per-frame handling (summary; details `03-properties.md`)

- Its submarine is set to the editor sub each frame; the camera's view target cleared.
- Default mode: all its visual inventory slots are moved to the top centre of the
  entity menu (where opened items' inventories appear).
- Wiring mode without an opened item: teleported to the cursor each frame; controlled
  (local control and character control run) so it can use the screwdriver and wires;
  Shift snaps the cursor to vertical/horizontal from the held wire's last node (§Keyboard).
- With an opened portable container: teleported to the item's old position every frame.
- Its held items follow it; held wires update (so a dragged wire end follows).
- Its HUD (`character-hud.md`) is added to the GUI and updated; the item it has selected
  updates its HUD (or is closed if it is neither selected in the editor nor in wiring
  mode); in wiring mode a single selected item updates its HUD too.
- The item count (§4.2) excludes its inventory.

### 16.3 Closing the opened item (screen-level triggers)

Escape, `Use` while an item is open (default mode), a click outside the item's HUD
(when no prefab is dragged), leaving the editor, starting Test. Effect:
`03-properties.md`.

## 17. Autosave timer

- Started on entering when `enablesubmarineautosave` is on (§2.2 step 18); stopped on
  leaving.
- One cycle: target = now + `autosaveintervalseconds` (real time). Each frame (coroutine
  step) the cycle continues while (now < target and the editor is selected) or the game
  is paused or it was paused last check:
  - when the game becomes paused (pause menu, settings menu, console), an autosave is
    made immediately (once per pause) and the pause start is noted;
  - when it unpauses, the target is pushed back by the paused duration.
- When the cycle ends and the editor is still selected: autosave, then a new cycle.
- An autosave is skipped unless the map has entities, the setting is on and no autosave
  is running. Writing, index file and rotation (`maxautosaves`): `06-saving.md`. After a
  successful write the prompt of §4.4 appears; a failure → console error
  `Auto saving submarine failed!` (with the exception).

## 18. Test

### 18.1 Checks

Pressing Test (top bar item 7):

1. Errors collected: no hulls → `NoHullsWarning`; no waypoint that is saved with the sub
   and has spawn type `Human` → `NoHumanSpawnpointWarning`.
2. Any error → message box titled `Error`, text = the errors joined by a blank line,
   relative size (0.25, 0) with minimum (400, 200), default OK button; nothing else
   happens. No other validation (entity limits, warnings of `06-saving.md`) runs.

### 18.2 Starting

3. Close the opened item.
4. Capture the **backup snapshot** from the editor sub (the sub's current state
   serialised as in `06-saving.md`, current game version; the original file is not
   touched, nothing is written to disk).
5. Create a game session in test mode with the snapshot, no save path, default campaign
   settings. Its crew: `character-info.md` §10.1.
6. If the snapshot is an outpost module (has outpost module info), a second snapshot is
   given to the session as the **forced outpost module**: the round generates an outpost
   around the module instead of loading the module alone (`outpost-generation.md` §3.5).
7. Select the game screen (the editor's leave steps run, §3: undo history, selection,
   filter, dummy, autosave timer are cleared; sound gains restored).
8. Start the round without a level (`character-info.md` §10.2; ambient and background:
   `world-rendering.md` §3.5).
9. Apply the layer table's visible flags to the new main sub (§7.5).
10. Register the round-end action: unload all subs, select the editor, drop the session.

The sub editor's Test never asks for an outpost around a normal sub or a scripted event
(those test-mode options belong to other editors). In the round the music type is
`editor` (`audio.md` §5.2), console cheats are allowed, the pause menu offers
**`PauseMenuReturnToEditor`** (no confirmation) besides Resume, Settings and `PauseMenuQuit`
(with `PauseMenuQuitVerification`); there is no round summary.

### 18.3 Returning

"Return to editor" ends the round (`round-flow.md` §9: end-of-round actions, no summary,
pause menu closed, pause toggling blocked), whose end action unloads every sub and
selects the editor. Entering (§2.2) then: rebuilds the editor sub from the snapshot
(everything changed during the test is discarded), restores the name label and the
preview image, recentres the camera on the sub (zoom kept), keeps the layer table (not
rebuilt since it is not empty), the category, visibility flags and images; starts in
default mode with no selection and an **empty undo history** (cleared when leaving for
the test). Quitting to the main menu from the test discards the snapshot (§2.1).

## 19. Per-frame update order

The editor's update runs only while the game is not paused (`game-loop.md` §1.3). Order:

1. Clear the "skip inventory slot hotkeys" flag.
2. Background image editing update (§14.4).
3. Console water/fire cheat handling (`editwater`/`editfire`, `debug-console.md`).
4. Resolution change → rebuild the UI (§4.5).
5. Forget the opened item if it was removed.
6. Wiring mode, nothing wire-like held: highlight wires under the cursor and wire entries
   of the hovered entity list box (`03-properties.md`).
7. Hull volume frame visibility and position; save-assembly and snap frame visibility.
8. Focus glide (§11).
9. While the history panel is visible, clear its list selection.
10. Undo/redo keys (§Keyboard).
11. If no text input has keyboard focus: wiring number keys; default-mode `Use`, `F`,
    `Tab`; entity menu toggle tooltip refresh and `ToggleInventory`; then either (Ctrl
    held and no entity drag) camera update without movement + `Ctrl+S`, `Ctrl+A`,
    `Ctrl+1`, `Ctrl+2`, or the normal camera update. With keyboard focus: camera update
    without movement.
12. Middle-mouse pan.
13. Escape with a dummy → close the opened item.
14. Editor lighting (§15).
15. Dummy handling (§16.2): wiring-mode wire editing (`wiring.md` §9), slot placement,
    Shift wire snapping, teleports, control, view target clear, dummy's sub.
16. With an opened item: dragging prefabs into its and its linked items' slots
    (`03-properties.md`).
17. On primary release, commit buffered item additions as one undo command; commit
    pending property-change commands when due (`02`, `03`).
18. Track the primary-button drag start position (for slot painting, `03`).
19. Entity selection update (`02-entity-editing.md`) if: the cursor is not over a child
    of the top bar, no item is open, default mode, and (cursor over no UI, or something is
    selected, or a selection rectangle is in progress).
20. Ruler start/reset (§13).
21. Default mode: if a prefab is being placed → placing update (`02`); else a secondary
    click (when not about to close the opened item's HUD) clears the filter if over the
    filter box, otherwise opens the context menu (§10; only with no opened item) and
    clears the dragged prefab; a click outside the opened item's HUD closes it. Then the
    editor entity update (`02`).
22. Entity menu slide (§5.1).
23. Primary release outside the filter box → filter box loses focus.
24. Secondary click closes the load dialog (if open) or else the save dialog.
25. Dummy: hull lookup at the cursor, held items follow, held wires update, opened
    item / wiring-mode item HUD update, character HUD update (§16.2).
26. Transform widget update (`02`).

GUI update list (order of addition; `gui-layout.md` §5): nothing when the HUD is
disabled; else the first filtered selected entity's editing UI, entity menu, visibility
panel, previously used panel, history panel, entity count panel, layers panel, top bar;
in wiring mode the wiring panel; the highlighted entity list box (overlapping entities
picker, `02`); with a dummy: its character HUD, then its selected item's UI, or in wiring
mode a selected wire's UI; then the load dialog if open, else the save dialog if open.

## 20. Frame draw order

`world-rendering.md` §3.6 and `map-entity-prefabs.md` §5.4 define batches A–D; full
order with the overlays this part adds:

1. Update the camera transform; if editor lighting is on, render the light map.
2. Update every loaded sub's transform.
3. Clear to the editor background colour (`subeditorbackground`, default 13, 37, 69).
4. Background images when not in image editing mode (§14.3).
5. Batch A (back-to-front, non-premultiplied, camera transform): with debug draw, two
   white × 0.5 lines through the sub's hidden-sub position (vertical and horizontal,
   across the view, width `trunc(2 / z)`); back structures (depth ≥ 0.9 or background
   sprite) except hidden subcategories.
6. Batch B: if the opened item is a wearable, its sprite at its draw position (scale,
   sprite colour, depth) and a white outline of its rect (thickness `max(2/z, 1)`)
   (it would otherwise be invisible in the dummy's hands); other back entities except
   hidden subcategories; hull painted colours at depth 0.8.
7. Batch C: damageable walls (no damage shader) except hidden subcategories.
8. Batch D: front entities except hidden subcategories; in default mode the placement
   preview and the selection drawing (`02`); in wiring mode with a dummy its held items
   (drawn as back, non-editing); the grid (§12.1).
9. Image editing overlay (§14.3) if that mode is on.
10. Light map multiplied over the screen if editor lighting and the global lighting
    switch are on.
11. Debug line-of-sight drawing if that debug option is on.
12. HUD batch (deferred, GUI sampler, screen space):
    1. If zoom < 5: a screen-edge indicator for the sub (`character-hud.md` §11.1) at the
       sub's world position (or its hidden-sub position when it has no body), hidden
       while the sub is closer than the view width to the view centre, sprite
       `SubmarineLocationIcon`, colour light blue (173, 216, 230) × 0.5.
    2. For every gap linked to exactly two entries that are the same hull: a 40 × 40 px
       square centred on its screen position drawn with the `GUIToolTip` style's normal
       sprite (white) and the `GUINotificationButton` style's normal sprite (orange); when
       the cursor is closer than `30 × z` px, the tooltip `gapinsidehullwarning`
       (`04-hulls-gaps-waypoints.md`).
    3. Wiring mode with a dummy: the dummy's HUD (inventory) and the wiring panel drawn
       directly.
    4. Entity editor HUD drawing (`02`, `03`).
    5. The transform widget if enabled (`02`).
    6. The GUI (update-list components, message boxes, tooltips, cursor:
       `gui-layout.md` §5).
    7. The ruler (§13).

## 21. Escape and the pause menu

Global Escape handling (`game-loop.md` §1.3) in the editor, first match wins: a focused
text input loses focus; an open verification prompt closes; …; an open pause menu
closes; otherwise the **pause menu opens** unless the dummy has an item open in default
mode or the dummy's open item shows an interface (wiring mode panels). In the same frame
the editor itself closes the opened item (§19 step 13).

Pause menu in the editor: bug report button, `PauseMenuResume`, `PauseMenuSettings`,
`PauseMenuQuit` ("Main Menu") with the verification prompt
`PauseMenuQuitVerificationEditor` (buttons `Yes`/`No`) → quit to the main menu without
saving. While it is open the game counts as paused (the editor update stops; autosave,
§17).

## Keyboard and mouse

Master table for the sub editor screen (`C/Screens/SubEditorScreen.cs`,
`C/Screens/EditorScreen.cs`, `C/Screens/EditorImage.cs`). "No focus" = no text input
(or other keyboard subscriber) has focus. Ctrl = left/right Control (Command on macOS).
Bindings by name are `key-bindings.md` (defaults in parentheses). Keys of other parts
are listed in their files.

| Input | Condition | Effect |
|---|---|---|
| `Ctrl+Z` | (no focus, or the focused element is a direct child of the property panel), not wiring mode | Undo one step (`02`). |
| `Ctrl+Shift+Z`, `Ctrl+Y` | same | Redo one step. |
| `Ctrl+S` | no focus, no entity drag in progress | Open the save dialog (`05`). |
| `Ctrl+Shift+S` | same | Quick save if the name label is not "Unnamed", else the save dialog (`05`/`06`). |
| `Ctrl+A` | no focus, no entity drag, default mode | Selection non-empty → deselect all; else select every entity selectable in the editor plus every wire whose both ends are connected (`02`). |
| `Ctrl+1` / `Ctrl+2` | no focus, no entity drag | Default / wiring mode (§9). |
| `F` | no focus, default mode | Focus glide to the selection (§11). |
| `Tab` | no focus, default mode | Focus the filter box. |
| `Use` (E) | no focus, default mode, dummy exists | No opened item: open the first highlighted item that has an interface (not connection panel/repairable) and either no container, a drawn container, or a circuit box (`03`). Else close the opened item. |
| `ToggleInventory` (Q) | no focus, default mode | Toggle the entity menu (as its button). |
| `1`–`9`, `0` | no focus, wiring mode, dummy exists | Choose wire 1–9, 10 in the wiring panel if that many; inventory slot hotkeys are skipped this frame (`03`). |
| `Shift` | wiring mode, no opened item (or a pickable one), dummy holds a wire with nodes | Cursor snapped: vertical or horizontal from the wire's last node (the axis with the larger distance), the free coordinate rounded to 8 (`03`). |
| `Escape` | dummy exists | Close the opened item; pause menu rules §21. |
| `Up`/`Down`/`Left`/`Right` bindings (WASD) | as `camera.md` §3.1, movement conditions §11 | Move the camera; cancel the focus glide. Shift ×2, Ctrl ×0.5 speed. |
| Mouse wheel | cursor over no UI | Zoom (`camera.md` §3.1). |
| Middle button held | no circuit box open | Pan (§11). |
| Alt + primary press | — | Start the ruler; Shift: snap the ruler ends to the 16 grid (§13). |
| Secondary click | default mode, not placing, cursor over filter box | Clear the filter. |
| Secondary click | default mode, not placing, no opened item, no context menu | Context menu; with Shift the extra menu (§10). Also clears the dragged prefab. |
| Secondary click | load or save dialog open | Close it (load dialog first). |
| Primary click | outside the filter box | Filter box loses focus. |
| Primary click | outside the opened item's HUD, no dragged prefab | Close the opened item. |
| Shift + choose prefab | an item with inventory is open | Put the prefab straight into it (`03`). |
| Shift (transform widget drag) | rotate/scale tool | Disables angle/scale snapping (`02`). |
| Image editing: primary press on an image | image editing mode | Select it / drag it (§14.4). |
| Image editing: `+`/Up, `-`/Down (held), `0` | image selected | Opacity ±0.01 per update / reset to 1. |
| Image editing: `Delete`, `Ctrl+D` | image editing mode | Remove selected images. |
| Image editing: `Space`, `Shift+Space` | image editing mode | Toggle world/screen anchoring (Shift: to the screen centre). |
| Image handle: Shift / Ctrl while dragging | — | Snap rotation to 45° / scale to 0.1. |

## Sounds

- **Music**: type `editor` while the editor (or a test round) is shown (`audio.md`
  §5.2 step 3); leaving clears any music override.
- **World sounds muted**: the `default` and `waterambience` sound categories have gain 0
  while the editor is selected (§2.2 step 14), so item and ambience sounds are silent;
  restored to `soundvolume` on leaving. Test rounds play normally.
- **UI sounds** (`gui-layout.md` §12, `audio.md`):
  - `PickItem`: choosing a prefab in any entity list (§5.5).
  - `Select`: buttons (top bar, panel buttons, message box buttons, category buttons);
    clicking a history entry; selecting/deselecting a layer row (played by the editor
    itself); choosing a context menu option; dropdown entries.
  - `TickBox`: every tick box (visibility, subcategories, layer flags, mode tick boxes,
    rotate/scale toggles).
  - `UIMessage`: the waypoint-generation success message.
  - Placing, opening items, dragging prefabs into slots (`PickItem`/`PickItemFail`):
    parts 02/03.
- No sound for the autosave prompt, the entity menu slide, the ruler, images.

## Abyssal notes

- **Threading** (`docs/ARCHITECTURE.md` §3): the editor sub, the dummy and every entity
  edit live in the simulation-thread `World`; the editor screen UI, camera, panels, the
  ruler, images and the layer panel run on the client thread and send edit commands. The
  layer table and visibility flags are editor state, not world state: keep them in an
  editor resource the renderer reads through the snapshot (hidden layers/subcategories/
  flags filter what is drawn and hit-tested).
- **No global state**: the original's program-wide statics (visibility flags, layer table,
  grid/transparency toggles, images, previously used list, backup snapshot, editor camera)
  become fields of an editor session object that outlives single editor visits
  (`AGENTS.md` §3).
- **Files**: the autosave folder, the settings file and published-id lookup follow
  `06-saving.md`/`settings.md` (never inside the install, `AGENTS.md` §5). Background
  images and dropped files are user-chosen paths outside content: plain file access is
  fine; content lookups still go through the case-insensitive resolver.
- **Test**: maps to `StartTest(TestSetup { source: EditorDocument, return_to: SubEditor })`
  (ADR 0021 §8). The snapshot is serialised in memory with the `06-saving.md` writer;
  the return path must rebuild the editor sub from it exactly as §18.3 says.
- **Deterministic order**: the original's prefab enumeration order is random per run
  (Decision 1); Abyssal uses a fixed order and must document it.
- **Hard-coded English** in the original: the `[HIDDEN] ` prefix (debug only), the image
  handle tooltip, the console messages. Abyssal adds `i18n` keys for the image tooltip
  (visible to users); console texts stay English like the rest of the console.
- **Hours in editor** statistic: a hook for the Steam stats integration (ADR 0019); no-op
  without Steam.
- Debug-build-only behaviour of the original (mods warning on save, never hiding hidden
  prefabs) is not reproduced; release behaviour is the target.

## Test plan

Unit tests (hand-written fixtures):

1. Entity list grouping: fixture prefabs with categories `Machine`, `Machine,Weapon`,
   none, subcategories `a`/`A`/empty, `hideinmenus`/`hideineditors` → expected groups
   (case-sensitive keys), membership in several groups, hidden prefabs excluded unless
   debug draw, tile sort by name (ordinal), header text empty for a multi-flag first
   prefab (or the Decision 2 choice).
2. Tiles per row `N` and square tile sizes at s = 1 and s = 1.5 for 1920 and 1280 widths.
3. Filter: empty, whitespace, substring case-insensitive, category restriction in the
   flat list, the early-exit rule in the categorized list.
4. Previously used: order, de-duplication, unbounded growth.
5. Layers: unique naming (`New layer`, `New layer (1)` …), rename to new/existing/empty/
   whitespace names, delete, move, remove, select-in-layer, rebuild keeping flags,
   lazy registration and the "grouped" answer quirk, active layer applied to added
   entities.
6. History panel: entry order, green entry, jump arithmetic for every target (before,
   at, after the current position, Beginning).
7. Entity counts and colours at 0, L/2, L, L+1; light counting rules; hull volume texts
   (ratio < 1, ≥ 1, zero selected).
8. Context menu: option list and enabled states for each target situation, Shift
   variant, "select same" door-gap rule.
9. Grid line generation for sample views (positive/negative coordinates), thickness and
   colour factor at zooms 0.4, 0.75, 1, 2.
10. Focus point formula for one and several rects; glide stop and cancel.
11. Autosave timer: interval, pause → immediate save + target extension, stop on leave.
12. Test refusal: no hulls, no saved human spawn point, both (joined text).
13. Editor images: settings parse/write (defaults, invalid drawtarget, missing path),
    world↔camera conversion, opacity keys, selection of the first hit.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`):

1. Every text key and style name this spec cites exists in the English texts and
   `style.xml`.
2. Build the vanilla entity list: group count per category, no hidden prefab listed,
   every listed prefab has a name.
3. Subcategory list of the visibility panel equals the distinct vanilla `subcategory`
   values.

Screenshot parity (original under Wine, 1920×1080, s = 1, default settings):

1. Fresh editor (empty sub), entity menu open on All.
2. Each of the four panels open; the hull volume frame with one hull selected.
3. The entity menu on Structure with filter "door"; the flat list.
4. Context menu without and with Shift; the "Layer..." sub-menus.
5. Grid on at zoom 1 and 0.75; ruler with and without Shift.
6. A world and a camera background image in editing mode.
7. Wiring mode screen (menu closed, notice in history panel).

Round trip: Test → Return to editor yields an editor sub whose serialised form equals the
pre-test serialisation (`06-saving.md` writer), layers and their flags unchanged.

## UNVERIFIED

1. Clicking the layers panel's header row: is it selectable like a layer row (enabling
   the layer buttons with no layer)? Check: open the layers panel with one layer, select
   it, click the header row's empty area; see whether the buttons stay enabled and the
   top-bar label clears.
2. Group frames in the categorized list draw a 2 px line only at the top (style-fixed
   height). Check: screenshot of the entity menu at 1920×1080.
3. Previously used list grows beyond 10 entries. Check: choose 12 different prefabs, open
   the panel and count.
4. A test round whose whole crew dies does not end by itself (only "Return to editor"
   ends it). Check: test a sub, kill the crew with the console, wait.
5. Right-clicking over the entity menu or the top bar opens the context menu. Check:
   right-click on an empty area of the entity menu.
6. Clicking the ticked edit-mode tick box unticks it while the mode stays default.
   Check: click it twice in default mode and look at the box.
7. Grid line appearance (RGBA 25,25,25,25 non-premultiplied: faint darkening). Check:
   screenshot with the grid on over the default background, sample a line pixel.
8. Top bar height at 1920×1080 with English texts (driven by the tallest child minimum
   height / 0.8). Check: measure the bar in a screenshot.
9. Generating waypoints on a sub without waypoints sets the waypoints flag but leaves
   the visibility box unticked. Check: new sub with hulls, Generate waypoints, open the
   visibility panel.
10. Ruler text formatting of trailing zeros (e.g. `1.6 m` vs `1.60 m`). Check: measure
    exactly 160 units with Shift snapping (10 grid cells).
11. The sub indicator appears only when the sub centre is more than a view width away
    from the view centre. Check: pan far away at zoom 1 and observe the icon.
12. Escape in default mode with no item open opens the pause menu with exactly Resume,
    Settings, Main Menu (plus the bug button). Check: press Escape in the editor.

## Decisions for the user

1. **Prefab and subcategory order.** The original orders subcategory groups (and the
   visibility panel's subcategory list) by the first prefab met in a hash-map order that
   changes every run. Options: (a) content load order (order of the prefabs in the
   loaded content files, packages in load order); (b) alphabetical by displayed
   subcategory name, groups without subcategory first. **Recommended: (a)**, closest to
   the order content authors wrote, and deterministic.
2. **Empty category headers.** When the first prefab of a group has several category
   flags, the original shows an empty category name (whether that happens depends on the
   random order). Options: (a) reproduce (empty header for such groups under the chosen
   order); (b) always show the group's own category name. **Recommended: (b)** — the
   original's result is not reproducible anyway and (b) is what it shows in the common
   case.

## Findings for other specs

Items for specs outside `sub-editor/` applied 2026-12-21 (status per item: `README.md` §8).
Items addressed to other parts of this spec were not part of that pass.

1. `camera.md` §3 caller table: "sub editor, Ctrl held (shortcuts) or a non-default mode
   → allowMove false" is inaccurate. The mode does not matter; movement is disabled when
   a text input has keyboard focus, or when Ctrl is held while no entity drag is in
   progress (Ctrl held during an entity drag keeps movement allowed); otherwise allowed
   unless a circuit box is open. Zoom: cursor over no UI in all three cases.
2. `map-entity-prefabs.md` §5.4 item 5 says the grid is at depth 0.6; the grid lines are
   drawn at depth 0 (front-most of batch D).
3. `world-rendering.md` §3.6 step 1 calls editor lighting a "toolbar toggle"; it is the
   `lighting` tick box of the visibility panel. Step 3 puts background images first;
   that holds only outside image editing mode — in image editing mode they are drawn
   after batch D (over the sub) together with their outlines.
4. The brief for this part mentions adding background images "by file drop"; the
   original adds them only through the Shift context menu's file dialog (file drops of
   images only set the save dialog's preview image).

## Ledger notes (applied 2026-12-21)

| Ledger file | Entry (`original`) | Status | Note |
|---|---|---|---|
| `ledger/screens.toml` | `Barotrauma/BarotraumaClient/ClientSource/Screens/SubEditorScreen.cs` | studying | Sub editor: screen entry/leave, layout, entity menu and list, panels, layers, history panel, modes, context menu, camera focus, grid, ruler, dummy, autosave timer and prompt, Test and return, update and draw order, keys. (spec: docs/specs/sub-editor/01-screen.md §2–§21) |
| `ledger/screens.toml` | `Barotrauma/BarotraumaClient/ClientSource/Screens/EditorScreen.cs` | studying | Sub editor: background colour picker, leave-time cheat/lighting resets. (spec: docs/specs/sub-editor/01-screen.md §3, §14.5) |
| `ledger/screens.toml` | `Barotrauma/BarotraumaClient/ClientSource/Screens/EditorImage.cs` | studying | Sub editor: background reference images (storage, drawing, editing). (spec: docs/specs/sub-editor/01-screen.md §14) |
| `ledger/map.toml` | `Barotrauma/BarotraumaClient/ClientSource/Map/MapEntityPrefab.cs` | studying | Sub editor: entity list tooltips and modded check. (spec: docs/specs/sub-editor/01-screen.md §5.5) |
| `ledger/gamesession.toml` | `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/TestGameMode.cs` | studying | Sub editor: round end returns to the editor. (spec: docs/specs/sub-editor/01-screen.md §18) |
| `ledger/gamesession.toml` | `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/TestGameMode.cs` | studying | Sub editor: test crew construction (see character-info.md §10.1). (spec: docs/specs/sub-editor/01-screen.md §18.2) |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/CoreEntityPrefab.cs` | studying | Sub editor: hull/gap/waypoint/spawnpoint prefabs in the entity list. (spec: docs/specs/sub-editor/01-screen.md §5.2) |
| `ledger/prefabs.toml` | `Barotrauma/BarotraumaShared/SharedSource/Prefabs/PrefabCollection.cs` | studying | Sub editor: enumeration order is a hash-map order, random per run. (spec: docs/specs/sub-editor/01-screen.md §1, Decision 1) |
| `ledger/gui.toml` | `Barotrauma/BarotraumaClient/ClientSource/GUI/GUI.cs` | studying | Sub editor: pause menu entries in the editor and test round. (spec: docs/specs/sub-editor/01-screen.md §18.2, §21) |
| `ledger/root.toml` | `Barotrauma/BarotraumaClient/ClientSource/GameMain.cs` | studying | Sub editor: Escape rule with an opened item, no auto-pause on focus loss. (spec: docs/specs/sub-editor/01-screen.md §2.2, §21) |

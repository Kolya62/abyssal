# Sub editor 04: hulls, gaps, waypoints, spawn points, linked submarines (behaviour spec)

Part 4 of the sub editor spec; index: `docs/specs/sub-editor/README.md`. Covers the four
built-in map entity kinds that are not item or structure prefabs (hull, gap, waypoint,
spawn point): how they appear in the entity menu, the rectangle/point drawing tool that
creates them, their selection areas, editing HUDs and editor overlays, hull linking, the
hull volume panel, gaps created by doors, the automatic hull generator (console
`autohull`), waypoint linking and the automatic waypoint generator (the top-bar button),
and linked submarines (the top-bar "Add submarine" drop-down, the placeholder, its HUD,
links to docking ports and ammo sources). Written in our own words; no code copied.
"Derived" = follows from reading the reference source; nothing here was traced in the
running game yet (see UNVERIFIED).

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Not repeated here** (owned elsewhere, linked):

- Generic selection, highlighting, moving, nudging, resize handles, flips, copy/paste,
  delete, undo/redo: `02-entity-editing.md` (this part gives only hull/gap/waypoint/linked-sub
  deltas).
- Placement of the top-bar controls (the "Add submarine" drop-down, the Generate waypoints
  button), the show-entities panel with its tick boxes, the entity menu itself, the screen
  overlay pass and draw order: `01-screen.md`.
- Generic serializable-property editors (text box, colour, bool, the translation text
  picker), the editing-HUD frame placement, item linking: `03-properties.md`.
- Validation warnings at save (`NoWaypoints`, `NoHulls`, `NonLinkedGaps`, `WaterInHulls`,
  `NoHumanSpawnpoints`, `WaypointInLayer`, `DisconnectedWaypointNetworks` …) and the `.sub`
  element format: `06-saving.md`; reading: `submarine-format.md` §3.4–§3.7.
- How a gap finds its hulls and when re-linking runs: `hull-water.md` §4.2–§4.4. Door gap
  creation and refresh: `doors.md` §3.4, §15. Hull water/oxygen rules: `hull-water.md` §2.
  The water/fire console cheats: `hull-water.md` §10, `fire.md` §3.2, §6.2.
- What navigation does with waypoints: `ai-pathfinding.md` §2–§3; linked-sub loading and
  docking at round start: `submarine-format.md` §3.7, `docking-port.md` §2.3–§2.4.
- Gift-wrap convex hull: `level-generation.md` §18.6.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Map/Hull.cs`, `C/Map/Hull.cs` (construction, rect setter, move, removal, volume,
  wet-room rule, room-name fallback, editing HUD, hull links, editor drawing, water/fire
  cheat input)
- `S/Map/Gap.cs`, `C/Map/Gap.cs` (constructors, orientation, re-link triggers, resize
  hook, mouse area, editing HUD, editor drawing)
- `S/Map/WayPoint.cs`, `C/Map/WayPoint.cs` (spawn types, constructors, clone, generator,
  closest-node searches, links, editing HUD, spawn type cycling, drawing, icons)
- `S/Map/LinkedSubmarine.cs`, `C/Map/LinkedSubmarine.cs` (linked-sub prefab, placeholder,
  outline, editing HUD, refresh, links, drawing, what is kept for saving)
- `S/Map/CoreEntityPrefab.cs` (the four built-in prefabs), `S/Map/MapEntityPrefab.cs`
  (prefab list order, prefab selection), `C/Map/MapEntityPrefab.cs` (the generic
  rectangle placement tool and its preview)
- `C/Map/MapEntity.cs` (door/gap selection coupling, edited-entity filter, waypoint
  clone-link on Ctrl-move, resize end hook)
- `S/Map/MapEntity.cs` (removal unlinks, `HiddenInGame`, position = rect centre)
- `C/Screens/SubEditorScreen.cs` (top-bar drop-down and Generate waypoints button,
  show-entities tick boxes, hull volume panel, prefab selection side effects, select-same
  rule for door gaps, snap-to-grid of door gaps, waypoint generation entry, automatic
  hull generation, gap-inside-hull overlay, per-frame cheat input)
- `C/Screens/EditorScreen.cs` (cheat modes reset on leaving)
- `C/DebugConsole.cs` (`autohull` command and prompts), `S/DebugConsole.cs`
  (`editwater`/`editfire` toggles)
- `S/Map/Submarine.cs` (grid size, grid snapping, absolute rect, pick ray, visibility
  ray, sub-local frame), `C/Map/Submarine.cs` (mouse to grid; `WaterInHulls` warning turns
  hulls visible), `S/Map/SubmarineInfo.cs` (ruin detection), `S/Map/SubmarineBody.cs`
  (neutral ballast fraction 0.07), `S/Map/Structure.cs` (wall list membership),
  `S/Map/Entity.cs` (double removal is harmless)
- `S/Items/Components/Door.cs`, `C/Items/ItemPrefab.cs` (door gap made when a door is
  placed)
- `L/Utils/MathUtils.cs` (rectangle splitting, alignment flags, inverse lerp),
  `L/Extensions/RectangleExtensions.cs` (y-up containment)
- `C/GUI/GUI.cs` (point field, line drawing width, HUD message), `C/GUI/GUIStyle.cs`
  (named colours, `Arrow` and `UIGlowCircular` sprites), `C/GUI/GUIDropDown.cs`,
  `C/GUI/GUIListBox.cs` (re-selecting an entry fires again),
  `C/Serialization/SerializableEntityEditor.cs` (translation-tag field for room names)
- Install: `Content/Texts/English/EnglishVanilla.xml`, `EnglishVanillaEditorTexts.xml`
  (all text keys below), `Content/UI/style.xml` (colours `Red` 245,105,105,
  `Green` 154,213,163, `Orange` 243,162,50; sprites `Arrow`, `UIGlowCircular`; styles
  `GenerateWaypointsButton`, `GUIToolTip`, `GUINotificationButton`, `GUIMinusButton`,
  `GUIPlusButton`, `GUIButtonSmall`), `Content/UI/MainIconsAtlas.png`,
  `Content/UI/CommandUIBackground.png` (waypoint icons), `Content/Submarines/Humpback.sub`,
  `Dugong.sub`, `Typhon.sub` (gzip; generated waypoint data checked: path nodes inside hulls
  sit 110 px above the hull floor — 112 of 142, 85 of 107, 189 of 225 — the rest are
  stairs, ladder, door and hand-made nodes).

---

## 1. Terms and coordinates

- **Editor frame**: the coordinates entity rects have in memory while editing. The main
  submarine sits at its hidden position and its own offset is (0, 0) in the editor, so
  editor world coordinates = stored rect coordinates = file coordinates + hidden position
  (`submarine-format.md` §7.1; derived). Saving subtracts the hidden position (06).
- **Rect**: (X, Y, W, H) with **y up**; Y is the **top** edge, the bottom is Y − H. Centre
  ("position") = (X + W/2, Y − H/2) as floats.
- **Grid**: 16 × 16 px. **Grid point under the mouse** = (⌊x/16⌋·16, ⌈y/16⌉·16) of the
  mouse world position = the top-left corner of the grid cell under the mouse (plus the main
  sub offset modulo 16, which is 0 in the editor).
- **Core prefabs**: the four built-in prefabs `hull`, `gap`, `waypoint`, `spawnpoint`
  (identifiers are data names; they also resolve in `.sub` lookups). **Node** = a waypoint
  whose spawn type is `Path`; **spawn point** = any other spawn type
  (`ai-pathfinding.md` §2.1).
- **Linked-sub placeholder**: the editor entity that stands for a linked submarine (it has
  no prefab of its own).
- **Pick ray** (closest hit): a physics ray from A to B that returns the nearest fixture
  passing a filter, its hit point and normal. Fixtures are skipped when they are sensors
  (unless sensors are allowed), have no category, have **exactly** the item category (such
  fixtures are never hit, even when items are asked for), fail the caller's predicate, do
  not share a category with the requested mask, belong to an ignored body, or are a platform
  structure while the mask does not include platforms. "Inside allowed" first tests whether
  A lies inside a matching fixture; if so that fixture is the hit at A.
- **Visibility ray**: returns the nearest blocking body between A and B, or none. Blocking
  fixtures have the wall, repairable-wall (or level, unless ignored) category; skipped are:
  level fixtures (ignored here), bodies of a submarine (the hull colliders), vine tiles,
  "ruin room" bodies, hull fixtures, platform and stair structures, disabled wall sections.
  Sensors **block** in all uses in this part. Segments shorter than 0.1 sim units never
  block.
- Physics units: 100 px = 1 m (`physics.md`). Ray endpoints are converted with this scale.
- **Truncation**: a node created by the generator at a float position p gets a 6 × 6 rect
  with corner (int(p.x) − 3, int(p.y) + 3), so its position is (int(p.x), int(p.y)) with
  truncation toward zero. Nodes and spawn points placed with the tool get a 16 × 16 rect
  (§3.3).

## 2. Core prefabs in the entity menu

| Identifier | Name key (English) | Description key | Resizable | Linkable | Allowed links |
|---|---|---|---|---|---|
| `hull` | `EntityName.hull` ("Hull") | `EntityDescription.hull` | both axes | yes | `hull` |
| `gap` | `EntityName.gap` ("Gap") | `EntityDescription.gap` | both axes | no | — |
| `waypoint` | `EntityName.waypoint` ("Waypoint") | `EntityDescription.waypoint` | no | no | — |
| `spawnpoint` | `EntityName.spawnpoint` ("Spawnpoint") | `EntityDescription.spawnpoint` | no | no | — |

- Category **Structure** (`MapEntityCategory.Structure`), no subcategory, scale 1, no
  sprite, no tags. The prefab list yields the core prefabs **first** (then structures,
  items, assemblies); the menu sorts tiles by name anyway (01).
- A tile of a core prefab has **no image**: only the name text (small font, centred). The
  tooltip is the name in the bright text colour plus a new line and the description.
- Selecting a core prefab in the menu, in addition to the generic effects (01/02: placing
  prefab set, "previously used" list, `PickItem` UI sound): if the show-entities tick box
  whose key equals the prefab identifier (`hull`, `gap`, `waypoint`, `spawnpoint`) exists
  and is **not** ticked, the "previously used" panel is hidden, the show-entities panel is
  shown (top-left offset x = max(right edge of the entity count panel, right edge of the
  save-assembly frame), y = top panel height), the tick box is ticked (which turns that
  kind's visibility on) and flashes green.
- The show-entities tick boxes relevant here (labels; placement 01): `ShowWaypoints`
  ("Waypoints") → node visibility; `ShowSpawnpoints` ("Spawnpoints") → spawn point
  visibility; `ShowLinks` ("Links") → link lines of linked subs (§9.7); `ShowHulls`
  ("Hulls"); `ShowGaps` ("Gaps"). All four kinds start **hidden** when the editor screen is
  created.

## 3. The drawing tool (core prefabs and linked subs)

Core prefabs and linked-sub prefabs use the generic rectangle tool (items and structures
have their own placement, 02).

### 3.1 States

1. **Armed** (prefab chosen, no drag yet). Each frame a crosshair is drawn through the grid
   point under the mouse: a white horizontal line from x − screen width to x + screen width
   and a white vertical line ± screen height (lengths in world units equal to the screen
   size in pixels), thickness int(2 / zoom) world units (so 2 screen px; at zoom > 2 the
   truncated thickness is 0 and the crosshair is invisible — derived, UNVERIFIED 1).
2. **Pressing the primary button** while the mouse is not over any GUI element stores the
   current grid point as the **anchor** and enters **dragging**. Quirk: "no anchor" is
   represented by the point (0, 0), so a drag that starts exactly at grid point (0, 0) is
   not recognised (the state stays armed).
3. **Dragging**: every frame the preview rect is computed from the anchor A and the
   current grid point G:
   - width = G.x − A.x if the prefab resizes horizontally, else 16; height = A.y − G.y if it
     resizes vertically, else 16;
   - a negative width moves X left by |width| and makes it positive; a negative height moves
     Y up by |height| and makes it positive;
   - width and height are then at least 16;
   - the main sub offset is subtracted (0 in the editor).
   The preview is a dark-blue (`DarkBlue`) rectangle outline of thickness 1 world unit
   (drawn in the world pass, flipped to screen y). Consequence: the rect spans from the
   anchor cell's top-left corner to the current cell's top-left corner, so the cell under
   the mouse is **not** included when dragging right/down, and the anchor cell is not
   included when dragging left/up; a click without movement gives one 16 × 16 cell.
4. **Release** of the primary button while not over GUI: the instance is created from the
   current rect (§3.3), the anchor is cleared, and the prefab is **un-armed unless Shift is
   held** (Shift keeps drawing more of the same). A release over GUI does nothing; the drag
   continues.
5. **Secondary click** at any time: un-arm (placing prefab cleared). Choosing a prefab again
   clears the anchor.

### 3.2 Inputs not used

There is no rotation, flip or scale for these prefabs while placing; the grid cannot be
bypassed while drawing (Shift only affects un-arming).

### 3.3 What a release creates

| Prefab | Created entity | Undo |
|---|---|---|
| hull | a hull with the rect in the main sub (§4.1) | one "add" command |
| gap | a gap with the rect in the main sub, orientation from the rect (§5.1) | one "add" command |
| waypoint | a 16 × 16 waypoint at the anchor cell (position = anchor + (8, −8), the centre of the clicked cell), spawn type `Path` | one "add" command |
| spawnpoint | the same, spawn type `Human` (any prefab whose identifier contains `spawn`) | one "add" command |
| linked sub | a placeholder whose **centre** is the rect's top-left corner (= the anchor), read from the chosen sub file (§9.2) | **none** (not undoable) |

Both waypoint and spawn point instances get the **waypoint** prefab internally (only the
spawn type tells them apart; nothing of this is saved).

## 4. Hulls

### 4.1 Creation effects

A new hull: oxygen 100 %, water 0, surface at the bottom, background paint cells created
(16 × 16 cells, `submarine-format.md` §3.4 item 6), `RoomName` empty, `AmbientLight`
0,0,0,0, `IsWetRoom`/`AvoidStaying` false, AI target only when the sub is not a wreck.
Then (sub not loading): every item re-finds its hull and **all gaps re-link**
(`hull-water.md` §4.4). Waypoints are **not** refreshed (§7.8).

A newly drawn hull keeps the empty room name until the sub is reloaded; at load every hull
with an empty name gets a generated one (`submarine-format.md` §6.6; see Findings 2).

### 4.2 Hover and selection area

- Selectable only while hulls are visible (tick box) and the hull's layer is visible.
- The mouse is "on" a hull only in its **border band**: inside the rect (strict) but not
  inside the rect shrunk by 8 px on every side. Clicking the interior of a hull therefore
  selects whatever else is there, never the hull. With hulls hidden the hull is never
  hovered (unless global debug drawing is on).

### 4.3 Move, resize, delete, clone

- **Move** (02): the rect shifts by the integer parts of the amount (invalid amounts are
  refused with the console error "Attempted to move a hull by an invalid amount (…)").
  Water volume is kept; surface, draw surface and pressure = bottom + water / width. Items
  re-find hulls; all gaps re-link.
- **Resize** (02 handles; minimum one grid cell per axis): the oxygen **percentage** is kept,
  the water **volume** is kept unclamped (it may exceed the new volume × 1.05 until the next
  write), surface/pressure recomputed as on a move, wave arrays reallocated when the width
  changes, the background paint cells are **recreated empty** (painted colours loaded from
  the file are lost), items re-find hulls, all gaps re-link. Undo stores the old/new rect.
- **Delete** (02): removes the hull, its ballast flora and fires; every entity linked to it
  drops the link (both directions); items re-find hulls; all gaps re-link (their links to the
  removed hull are dropped first). Waypoints inside keep a stale current hull until refreshed.
- **Clone** (copy/paste, Ctrl-drag): a new hull with the same rect and every serialized
  property copied (room name, ambient light, oxygen, flags, layer…); water is not copied.

### 4.4 Editing HUD

Shown while the hull is the first entity of the edited selection (02/03):

- Frame: relative size (0.3, 0.25) of the canvas, anchor CenterRight, min width 400 px
  (not scaled); then placed by the generic HUD placement (03).
- Inside: a list box (0.95, 0.8) of the frame, centred, no style, does not take keyboard
  focus, containing the generic property editor (03) with the entity name as title in the
  large font. Editable properties: `RoomName` (a text field with a picker button over the
  texts whose keys start with `RoomName.` — the English texts have 71 distinct such keys, e.g.
  `roomname.electrical`; the field turns green with tooltip `StringPropertyTranslate` when
  the value is a valid key, grey with `StringPropertyCannotTranslate` otherwise; picker and
  field: 03), `AmbientLight` (colour), `IsWetRoom`, `AvoidStaying` (bools), and the generic
  `DisallowedUpgrades`, `SpriteDepth`, `Scale`, `HiddenInGame`. Order and labels: 03.
- Three extra lines inserted into the editor at positions 1, 2 and 3 (after the title),
  each a fixed-size text block (HUD width × GUI-scaled 20 px), small font, colour `Orange`:
  `HoldToLink` ("Hold space and click with the mouse to link to another item."),
  `hulllinkinfo` ("Linked hulls will show as one room on status monitors."),
  `AllowedLinks` + ": " + the allowed list (`hull`; "None" key `None` if empty), joined with
  the language's colon punctuation.
- Value rules that the HUD shows through the setters: a room name containing `ballast`,
  `bilge`, `airlock` or `dockingport` (any case) forces `IsWetRoom` on and it cannot be
  turned off; `AvoidStaying` reads true for wet rooms (`submarine-format.md` §3.4 item 7).

### 4.5 Linking hulls

While a hull is the edited entity and **Space** is held, a primary or secondary click
(released) acts on every entity in the highlighted list (02) other than the hull itself that
the mouse is on, that has a link list and is linkable:
- secondary click, or the two are already linked in either direction → remove the link in
  **both** directions;
- otherwise add it in both directions.
The allowed-links list is **not** enforced: a hull can be linked to any linkable entity
under the mouse (items included). Space suppresses selection and moving (02), so the
selection does not change. Not recorded in undo.

Meaning (not editor behaviour, for reference): linked hulls form one room on status
monitors; gaps between linked hulls emit no flow particles.

### 4.6 Drawing (editor)

Drawn when hulls are visible and the layer is visible (or debug drawing), in the editor's
entity pass (01). In this order:

1. Selected or highlighted: rect outline, colour `LightBlue` × 0.8 if highlighted else
   `Red` × 0.5, thickness max(5 / zoom, 1) world units (≈ 5 screen px), depth 0.
2. Water: filled rect from the bottom, height = water volume / width, `Blue` × 0.25.
3. Outline: `Blue`, thickness max(⌈1.5 / zoom⌉, 1), depth (id mod 255) × 10⁻⁶.
4. Oxygen tint: filled rect `Red` × ((100 − oxygen %) / 400) (transparent at full oxygen).
5. Debug drawing only (zoom > 0.5): pressure/oxygen texts, water bars, fire rects, wave
   line — `hull-water.md`/`fire.md` debug hooks.
6. For every linked entity that is a hull: a line of width 2, colour `Green`, from this
   hull's centre to the other hull's centre. Mutual links draw the line twice.

### 4.7 Hull volume panel

- Frame style `GUIToolTip`, child of the top panel: relative size (0.15, 2.0) of the top
  panel, anchor BottomLeft, pivot TopLeft (hangs below the top panel), min size 300 × 85 px
  (not scaled). Initially hidden.
- Every editor frame: visible iff the selection contains a hull; offset x = max(right edge of
  the show-entities panel, right edge of the "previously used" panel), y = 0.
- Two text blocks, small font, each relative (1.0, 0.5); the second offset by 0.5 of the
  height. Texts are re-evaluated every frame:
  - `TotalHullVolume` + ":\n" + Σ volume of all hulls (volume = W × H, in px²; default
    number formatting of the current culture, UNVERIFIED 2);
  - `SelectedHullVolume` + ":\n" + Σ volume of selected hulls; then, if that sum > 0 and the
    total > 0: let r = 0.07 × total / selected; r < 1 → " (" + `OptimalBallastLevel` with
    `[value]` = r formatted with four decimals ("0.0000") + ")"; else " (" +
    `InsufficientBallast` + ")". The 0.07 is the neutral ballast fraction (matches original).

### 4.8 Water and fire painting

The console toggles `water`/`editwater` and `fire`/`editfire` work in the editor
(behaviour: `hull-water.md` §10, `fire.md` §3.2, §6.2). Editor deltas:
- the input is read at the start of every editor frame; the hull under the mouse is found
  with the full hull-list lookup (world coordinates, inclusive), so newly drawn hulls work;
- permission is always granted in the editor;
- changing water turns hull visibility on (the tick box is not updated);
- water set here is saved with the sub (`water` attribute) and triggers the `WaterInHulls`
  save warning (06);
- leaving the editor screen turns both modes off (release builds).

## 5. Gaps

### 5.1 Creation and orientation

- Drawn gap: rect from §3; **horizontal** (an opening in a vertical wall; water and
  characters pass horizontally) iff W < H; a square gap is vertical. Open amount 1, no door,
  layer empty. It links its hulls at once (`hull-water.md` §4.3).
- Other creators: doors (§5.3), the hull generator (§6.2 step 18), wall damage and docking
  (not editor).

### 5.2 Move, resize, delete, clone

- **Move**: the rect shifts, then the gap re-links (unless it has "disable hull rechecks",
  which only docking gaps have).
- **Resize**: every frame of the drag sets the rect, and each rect change re-links with the
  **old** orientation. When the drag ends the orientation is recomputed as W < H, **without**
  a re-link, so the hull links may follow the old orientation until the next re-link (any
  hull add/move/resize/delete, moving the gap, reload). Undoing the resize restores the rect
  (re-link) but not the orientation. A loaded gap whose stored `horizontal` contradicts its
  shape is re-oriented by any resize (derived quirks).
- **Delete**: removed from every hull's connected-gap list; its links are dropped.
- **Clone**: same rect and orientation, in the same sub; the hidden-in-game flag and layer
  are not copied by the gap itself (generic clone rules: 02).

### 5.3 Door gaps in the editor

- Placing an item with a `Door` component creates its gap immediately (rect = the item's
  rect, horizontal = **not** the door's orientation, same sub, linked into the item's link
  list) and refreshes it (`doors.md` §3.4 steps 2–3). That gap creation is not an undo
  command; deleting the door deletes its gap (`doors.md` §15).
- Selection coupling (delta for 02): selecting a door item (single or added) also selects
  its gap (refreshing the gap first); selecting a door gap also selects its door item;
  rectangle selection adds the partner of every selected door/gap; removing one from the
  selection removes the partner.
- The editing HUD and resize handles never use a door gap: the edited entity is the first
  selected entity that is **not** a gap with a door.
- Shift context-menu "select same" (`Editor.SelectSame`): when the targets include a door
  gap, gaps without doors are not added, and vice versa; for each matching door item its
  gap is added too.
- Snap to grid (02): a door item is moved to the cell centre and its gap is moved by the
  difference between the item position and the gap position.
- Scale change of a door: the gap is refreshed and its rect set to the item rect
  (`doors.md` §15).

### 5.4 Hover and selection area

Selectable while gaps are visible and the layer is visible. The mouse is "on" a gap in its
border band: inside the rect (strict) and not inside the rect shrunk by 5 px.

### 5.5 Editing HUD

- Frame: relative (0.3, 0.15) of the canvas, anchor CenterRight, min width 400 px; then the
  generic placement (03).
- Vertical layout group (0.9, 0.85) of the frame, centred, stretch, spacing 5 × GUI scale.
- Children: title text `entityname.gap` ("Gap"), large font, relative height 0.2; a tick box
  `sp.hiddeningame.name` ("Hidden in Game"), relative (0.5, 1.0), ticked = the gap's
  `HiddenInGame`; toggling writes the flag directly (no undo, `TickBox` sound).
- Height then = Σ(child height + spacing) / 0.85 × 1.25.

### 5.6 Drawing (editor)

Drawn when editing, gaps visible and the layer visible:

1. Base colour: `Red` if the open amount is exactly 0, else `Cyan`; `Gold` when highlighted;
   if hidden (hidden in game, disabled, or hidden by a linked entity) lerp 25 % toward
   transparent black.
2. Filled rect, colour × 0.2, depth (id mod 255) × 10⁻⁶.
3. Two lines of width 5, colour × 0.6: a horizontal gap gets lines along its top and bottom
   edges, a vertical gap along its left and right edges, each inset 2 px into the rect.
4. Arrows, unless the gap has exactly two links that are the same hull: one per linked hull,
   pointing toward it. Direction: horizontal gap → (sign(hull centre x − gap centre x), 0);
   vertical gap → toward the hull vertically (down on screen when the hull centre is below
   the gap centre). Position: gap centre + direction × half the gap's width (or height),
   i.e. on the edge facing the hull. Zero direction (hull centre aligned with the gap) →
   drawn pointing +x (horizontal) or down (vertical) in `Red`. Sprite: style sprite `Arrow`,
   its own origin, rotation = angle of the direction + 90°, scale (min(gap thickness, 32) /
   arrow width, 15 / arrow height) where gap thickness is H for horizontal gaps and W for
   vertical ones; colour × 0.8.
5. Selected: outline of the rect grown by 5 px on each side, `Red`, thickness
   max(1.5 / zoom, 1).
6. Debug drawing only: flow-force arrow and the outside collider line.

### 5.7 Gap-inside-hull overlay

In the editor's screen overlay pass (01), for **every** gap (regardless of gap visibility)
whose two links are the same hull: at the gap's centre on screen, a 40 × 40 px square (not
scaled) drawn with the first sprite of style `GUIToolTip` (state None) in white, then the
first sprite of style `GUINotificationButton` tinted `Orange`. When the mouse is within
30 × zoom px of that point, the tooltip `gapinsidehullwarning` is drawn there.

## 6. Automatic hull generation (`autohull`)

### 6.1 Entry

There is **no button**; the only entry is the console command `autohull` (debug console,
`debug-console.md`), which does nothing outside the sub editor. Prompts are literal console
strings (not text keys), answered in the console:
1. If any hull or gap exists: "This submarine already has hulls and/or gaps. This command
   will delete them. Do you want to continue? Y/N". **Any** answer leads to prompt 2 (the
   answer is ignored; quirk).
2. "The automatic hull generation may not work correctly if your submarine uses curved
   walls. Do you want to continue? Y/N". Runs only when the answer, lower-cased, is exactly
   `y`.
Without hulls or gaps only prompt 2 is asked.

### 6.2 Algorithm

All rects below are in a **flipped frame** (y down: a world rect (X, Y, W, H) becomes
(X, −Y, W, H), whose top is −Y). "Contains" for a point is half-open: X ≤ px < X + W and
Y ≤ py < Y + H. "Intersects" is a strict overlap on both axes. Integer halves use integer
division.

1. **Delete** every hull and every gap in the entity list (door gaps included). Not
   recorded in undo.
2. **Blockers and wall points**, in entity-list order:
   - an item with a `Door` component → blocker; one point at its bottom centre
     (X + W/2, −Y + H);
   - a structure **with a body** → blocker; if W > H: two points at its left and right ends at
     mid-height (X, −Y + H/2) and (X + W, −Y + H/2); else two points at its top and bottom
     centre (X + W/2, −Y) and (X + W/2, −Y + H);
   - everything else is ignored. Rotation is ignored (the rect is unrotated).
3. Fewer than 4 points → console error "Generating hulls for the submarine failed. Not
   enough wall structures to generate hulls." and stop (hulls and gaps are already gone).
4. **Bounds**: the rect from the minimum to the maximum point coordinates.
5. **Split**: start with [bounds]. For each point in order, first split every rect whose
   open vertical interior contains the point's y into an upper part of height
   int(py − Y) and the rest (inserted right after it); then likewise every rect whose open
   horizontal interior contains its x. The result is the grid of cells between all distinct
   point coordinates.
6. Sort cells by Y, then X.
7. **Row merge**: for i from 0 while a next cell exists: if the next cell's Y is greater,
   continue. Probe R = (X + W − 8, Y + H/2) and L = (X, Y + H/2). Take the first blocker
   (blocker order) containing R; it is a **separator** only if it does not contain L. With no
   separator, append the next cell to this one (W += next W, remove next) and test the same i
   again.
8. **Floors, pass 1**: for each blocker with W ≥ H, take its rect shifted 16 px up. For each
   cell intersecting it: if the cell's top is above the shifted top, set the cell height to
   max(blocker's real middle − cell top, cell height) (cells reach down to the middle of the
   floor); else if the cell's bottom ≤ the blocker's real bottom, remove the cell.
9. **Floors, pass 2**: for each blocker with W ≥ H (real rect), remove every intersecting
   cell whose top ≥ blocker top − 8 and bottom ≤ blocker bottom + 8.
10. **Left trim**, per row from the left: probe (X + 2, Y + H/2); if no blocker contains it,
    remove the cell and test the next one; at the first cell whose probe is inside a blocker,
    keep it and the rest of the row (skip to the first cell with a greater Y).
11. **Right trim**, per row from the right, with probe (X + W − 2, Y + H/2), symmetric.
12. Sort cells by X, then Y.
13. **Column merge**: for i: skip unless the next cell has the same W and the same X. Probe
    B = (X + W/2, Y + H − 8), U = (X + W/2, Y); the first blocker containing B is a separator
    only if it does not contain U. No separator → H += next H, remove next, test i again.
    Quirk: cells need not be adjacent (removed cells between them); the merged height is the
    sum of heights, not the span.
14. **Grow**: every cell Y −= 16, H += 32 (16 px up and down).
15. Sort by Y, then X.
16. **Trim overlaps**: for each i, find the first j > i with a greater Y that intersects
    cell i; set cell i's height to (cell j's Y − cell i's Y).
17. **Hulls**: one hull per cell, rect flipped back to y-up, in the main sub (constructor
    without undo command; each construction re-links items and gaps).
18. **Platform gaps**: for each blocker that is a platform structure: a gap with the
    platform's rect moved 8 px down and height 16 (so it covers top − 8 … top − 24), created
    through the editor constructor (**one undo "add" command per gap**), orientation from
    the rect (a wide platform gives a vertical gap).

### 6.3 Results and limits

- Door gaps deleted in step 1 are **not** recreated: the doors keep a reference to the
  removed gap and get a new gap only after save and reload (`doors.md` §3.4 step 2). Wall
  openings without doors get no gaps.
- Undo: only the platform gaps are undoable; the deleted hulls/gaps and the new hulls are
  not. Existing undo entries that reference deleted entities remain (02).
- No sound, no message on success.

## 7. Waypoints and spawn points in the editor

### 7.1 Visibility, hover, selection

- A waypoint is drawn and selectable when its layer is visible and (node → nodes visible;
  spawn point → spawn points visible), or debug drawing is on.
- Mouse "on": within a circle of radius 0.6 × 12 = 7.2 px (node) or 0.6 × 32 = 19.2 px
  (spawn point) around its position.

### 7.2 Linking nodes

While a waypoint is selected, a primary click (released, mouse not over GUI) with **Space**
held toggles a link with every **waypoint** (node or spawn point) in the highlighted list
other than itself: already linked from this side → remove both directions; else add the
link on both sides (if only the other side had it, it now holds it twice; quirk). The link
lists are edited directly (no path-finder notification, no undo).

### 7.3 Ctrl-move clone links

When exactly one entity is cloned by a Ctrl-move (02) and both the original and the clone
are waypoints and the original is a node, the original is linked (both ways) to the clone.
While Ctrl-dragging such a selected waypoint, its preview draws a single line from the
current position to the start position instead of its links (§7.7). Clones copy: rect, ID
card description and tags, spawnpoint tags, spawn type, job. Not copied: exit point size,
links, gap, ladder.

### 7.4 Assigning gap, ladder and stairs by clicking

While a waypoint is selected, a primary click **without** Space (released, not over GUI;
evaluated in the waypoint's editing update on the frame of the click, ordering with
selection changes: UNVERIFIED 3), at world point P:
1. Re-find the current hull (full lookup in the editor).
2. Gap: for every gap in gap-list order, if its world rect strictly contains P it becomes the
   connected gap; otherwise, if it is the connected gap, the connection is cleared. Net
   effect: the last gap under P, or none — clicking a selected waypoint anywhere outside its
   gap **unlinks** the gap.
3. Ladder: the same over all items, using each item's world rect grown by 5 px, considering
   only items with a `Ladder` component (items without one change nothing).
4. Stairs: re-detected with a 1.2 m downward ray against the stairs category; a hit
   structure with a stair direction becomes its stairs (`ai-pathfinding.md` §2.2).
Not recorded in undo. Usual workflow: move the waypoint onto the door or ladder, then click
on it.

### 7.5 Editing HUD

Frame: relative (0.3, 0.15) of the canvas, anchor CenterRight, min width 400 px; vertical
layout group (0.9, 0.85), centred, stretch, spacing 5 × GUI scale; frame height afterwards =
Σ(child height + spacing) / 0.85; then generic placement (03).

**Node** (spawn type `Path`):
1. `Waypoint` ("Waypoint"), large font, relative height 0.2.
2. `LinkWaypoint` ("Hold space to link to another waypoint"), relative height 0.2.

**Spawn point**:
1. `Spawnpoint`, large font, relative height 0.2.
2. Only if the layer is not empty: `editor.layer` + ": " + layer name (colon punctuation of
   the language), height from the text.
3. Spawn type row: horizontal layout group, relative height 0.2, stretch, relative spacing
   0.05: label `SpawnType` (relative width 0.5); a square button (size from the row height)
   style `GUIMinusButton`; the current type's **enum name** (not localised: `Human`,
   `Enemy`, …), relative width 0.3, centred; a square button style `GUIPlusButton`. Behaviour
   §7.6.
4. `IDCardDescription` label (small font, tooltip `IDCardDescriptionTooltip`) with a text box
   as its child: relative (0.5, 1.0) of the label, anchor CenterRight, max 150 characters,
   same tooltip, initial text = the description. Every text change writes the description;
   Enter and losing focus write it and flash the box green.
5. `IDCardTags` label (tooltip `IDCardTagsTooltip`) with a text box (0.5, 1.0) CenterRight,
   max 60 characters, initial text = tags joined with ", ". Every change: tags = the text
   split at commas, each trimmed and lower-cased (empty entries kept). Enter / losing focus:
   the box text becomes the tags joined with "," and flashes green.
6. `SpawnpointJobs` label (tooltip `SpawnpointJobsTooltip`) with a drop-down (0.5, 1.0)
   CenterRight, same tooltip: first entry `Any` (no job), then every job prefab with a
   non-blank name in job-prefab order, shown by name; the current job is pre-selected.
   Selecting writes the job.
7. `spawnpointtags` label with a text box (0.5, 1.0) CenterRight, max 60, tooltip
   `spawnpointtagstooltip`, initial text joined with ", ". Change: tags = the text parsed as a
   comma-separated identifier list. Enter / losing focus: text = tags joined with "," + green
   flash.
8. Only for `ExitPoint`: a point field labelled `dimensions` (height max(GUI-scaled 20, 26)
   px; label 0.4 of the width, inputs 0.6 right-aligned, "X" and "Y" integer inputs), minimum
   0 each, initial = exit point size; changes write the size.

None of these edits is recorded in undo.

### 7.6 Spawn type cycling

The spawn types in declaration order are `Path`, `Human`, `Enemy`, `Cargo`, `Corpse`,
`Submarine`, `ExitPoint`, `Disabled`. Minus/plus step the index by −1/+1 within `Human` …
`Disabled` and wrap (`Human` − 1 → `Disabled`; `Disabled` + 1 → `Human`). So `Path` can
never be chosen (a spawn point cannot become a node) and `Disabled` **can** (it saves as
`spawn="Disabled"`, draws without an icon). A combined flag value (not in the list) steps
to `Disabled` with either button. The label shows the new name. When the new or the old type
is `ExitPoint` the HUD is rebuilt (to add or remove the dimensions field). Button click
sound `Select`; no undo.

### 7.7 Drawing

Drawn in the editor (or with debug drawing at zoom ≥ 0.1) when visible (§7.1), at the
waypoint position (screen-flipped):

1. Dangling references (stairs, ladder item or gap that were removed) are cleared first.
2. Colour: no current hull → `DodgerBlue`, else `Green`; spawn points `Gray`; not traversable
   (`ai-pathfinding.md` §2.2) → `DarkGray` × 0.5; highlighted → lerp 80 % toward white.
3. Icon size: 12 (node) or 32 (spawn point); × 1.5 (truncated) when not disabled and it has a
   door, a ladder, stairs, or is a spawn point.
4. Selected or highlighted: style sprite `UIGlowCircular`, white, in a square of
   int(1.5 × icon size) centred on the position.
5. Icon: from the table below by the spawn type name; combined flags and `Disabled` have no
   icon. Overrides: a `Human` point with a job that has an icon uses the `Path` sprite; else
   a waypoint whose gap has a door uses `Door` (plus a second `Ladder` sprite when it also
   has a ladder; with no ladder and a horizontal door — a hatch — the colour becomes
   `Yellow`; and if the position is not strictly inside the door item's world rect the
   colour becomes `Red`); else a waypoint with a ladder uses `Ladder`. Scale = icon size /
   sprite source width; with a gap but neither door nor ladder: colour white and scale × 1.5.
   Drawn centred, depth 0.001; the second sprite is drawn offset by half the first sprite's
   scaled size (down-right on screen).

   | Name | File | Source rect |
   |---|---|---|
   | Path | `Content/UI/MainIconsAtlas.png` | 0, 0, 128, 128 |
   | Human | same | 128, 0, 128, 128 |
   | Enemy | same | 256, 0, 128, 128 |
   | Cargo | same | 384, 0, 128, 128 |
   | Corpse | same | 512, 0, 128, 128 |
   | Ladder | same | 0, 128, 128, 128 |
   | Door | same | 128, 128, 128, 128 |
   | Submarine, ExitPoint | `Content/UI/CommandUIBackground.png` | 0, 896, 128, 128 |

6. A `Human` point with a job icon: the job icon centred, colour = the job's UI colour, scale
   = icon size / icon width × 0.8, depth 0.
7. Links: during a Ctrl-move of this selected waypoint, one line to the move start point;
   otherwise one line per linked entity to its draw position. Colour `Green` if this
   waypoint is traversable and the connection is not obstructed, else `Gray`; × 0.7, width 5,
   depth 0.002. Both ends draw a shared link.
8. Thin white lines (width 1) to the connected gap's position and to the ladder item's
   position; red lines (width 1) to blocking items (run-time only).
9. Exit point with a non-zero size: a `Cyan` rectangle of that size centred on the position,
   thickness 5.
10. At camera zoom > 0.4: the entity id in the small font at (x − 10, y − 30 screen px
    above), colour: node with 0 links → `Red`; node with 1 link → `Red` if outside any hull
    and without ladder, else `Yellow`; otherwise `WhiteSmoke` (spawn points always). Level
    tunnel nodes also print their tunnel type (not in the editor).

### 7.8 When the current hull is refreshed

At construction, when clicked while selected (§7.4), during generation (§8), and at load
(`ai-pathfinding.md` §2.2). Moving a waypoint or moving/resizing/deleting hulls does **not**
refresh it, so the colour (§7.7) can be stale (derived quirk).

## 8. Automatic waypoint generation

### 8.1 Entry (top-bar button)

- Button style `GenerateWaypointsButton` (placement 01); tooltip = `GenerateWaypointsButton`
  ("Generate waypoints") + new line + `GenerateWaypointsToolTip`.
- Click, when **any** waypoint exists (nodes or spawn points): a message box without header,
  text `generatewaypointsverification`, buttons `ok` and `cancel` (default message box
  layout, `gui-layout.md`). OK → generate; on success the HUD message
  `waypointsgeneratedsuccesfully` in `Green` (`UIMessage` sound; large font; lifetime
  clamp(length / 5, 3, 10) s; not added if the same text is already shown); node visibility
  on **and** the "Waypoints" tick box ticked; close the box. Cancel → close.
- Click with no waypoints: generate at once; success message as above; node visibility on,
  but the tick box is **not** updated (quirk: it stays unticked while nodes are drawn).
- Failure (no hulls at all): console error "Couldn't generate waypoints: no hulls found.",
  no message; node visibility is still turned on. No main sub → nothing.
- Not recorded in undo; old undo entries referencing removed nodes remain (02).

### 8.2 Order of the passes

1. Remove old nodes (§8.3). 2. Enable open doors' bodies (§8.4). 3. Hull nodes (§8.5 or
§8.6 for ruins). 4. Platform nodes (§8.7). 5. Outside ring (§8.8; not for ruins and outpost
modules). 6. Deferred removals (§8.9). 7. Stairs (§8.10). 8. Ladders (§8.11).
9. Stacked ladders (§8.12). 10. Gaps (§8.13). 11. Orphans and checks (§8.14).
12. Restore doors. Returns success.

All lists are walked in their global order: hulls in hull-list order, structures in
wall-list order (structures whose prefab has a body) or entity-list order (stairs), items
in item-list order, gaps in gap-list order. There is no randomness. New nodes get ids as in
`submarine-format.md` §4.4 and are appended to the end of the waypoint list.

### 8.3 Removal of old nodes

Every waypoint in the global waypoint list with spawn type exactly `Path` is removed (links
of the remaining waypoints to them disappear). Kept: all spawn points; waypoints whose spawn
type carries the `Disabled` flag (they are not in the list); hand-made nodes are **not** kept.

### 8.4 Doors

Every door whose body is currently disabled (open doors) gets its body enabled for the
duration, so rays treat all doors as closed walls. They are disabled again at the end.

### 8.5 Hull nodes (not ruins)

For each hull:
1. Skip if H < 100.
2. **Floor test**: up to five pick rays (wall | platform categories, fixtures of submarine
   bodies excluded), each from (hull centre x + o, hull centre y) straight down to y = hull
   bottom − 50, with o = 0, +0.2 W, +0.4 W, −0.2 W, −0.4 W in that order; stop at the first
   hit. No hit → no nodes for this hull.
3. Height above the floor h = 110 if H > 220, else H/2 (integer division). Node y = hull
   bottom + h.
4. W < 150 → one node at (X + W/2, y) (float half), unlinked.
5. Else nodes at x = X + 50, X + 150, … while x ≤ X + W − 50. Each new node is tested for
   stairs (1.2 m ray down, §7.4 step 4): if it finds stairs it is marked for deferred removal
   and skipped (the chain continues from the previous kept node); otherwise it is linked to
   the previous kept node. If no node was kept, one node at (X + W/2, y) is added (unlinked,
   not stairs-tested).

### 8.6 Hull nodes in ruin modules

A sub counts as a ruin when its type is `Ruin` or `OutpostModule` and one of its outpost
module flags starts with `ruin`. For each hull (the edge margin becomes 75 and stays 75 for
the platform pass):
1. If W < 300 or H < 300: if W > H, one row at y = Y − H/2 (int), x = X + 75 … while
   x ≤ X + W − 75 step 100; else one column at x = X + W/2 (int), y = Y − 75 down while
   y ≥ Y − H + 75 step 100.
2. If that made nothing: a grid x = X + 75 … ≤ X + W − 75 step 100, y = Y − 75 … ≥ Y − H + 75
   step 100 (x outer, y inner). If still nothing: one node at the hull centre. Only in this
   step 2 branch, every node is marked for deferred removal when it lies inside any
   wall-list structure **with a body** whose rect is "inflated by 10": the rect's x range is
   X − 10 … X + W + 10 (left-closed, right-open) and its y range is (Y − H − 30, Y − 10]
   (the inflation is applied to the y-up rect as if y were down, so the top shrinks by 10 and
   the bottom grows by 30; quirk).
3. Link: for each node of the hull, for dir = −1, +1: the closest node horizontally within
   (190, 100) and vertically within (100, 190) (§8.15); each is linked only if it has the
   same current hull.

### 8.7 Platform nodes

For each wall-list structure that is a platform: nodes at x = X + 50 (75 for ruins) …
≤ X + W − 50 (75) step 100, at y = platform top + 110. Each is linked to the previous
platform node if any; then if a horizontal closest-node search to the left or to the right
within (100, 110), ignoring the previous node, finds anything, the new node is removed at
once and the chain breaks (the next node starts a new chain).

### 8.8 Outside ring (not ruins, not outpost modules)

1. **Bounds**: union of all hull rects (y-up, top = max top). With W₀, H₀ its size (integer
   quarters/halves): X −= min(500, W₀/4); Y += min(500, H₀/4); W += min(1500, W₀/2);
   H += min(1000, H₀/2). (So the box grows by up to 500 px left/up, and the rest of the
   growth goes right/down.) If W ≤ 200, grow both sides by (200 − W) each. If H ≤ 200, add
   (200 − H)/2 to Y and (200 − H) to H.
2. **Rows**: for i = 0 (top, y = Y) and 1 (bottom, y = Y − H): nodes at x = X + 100, X + 200, …
   while x < X + W − 100, each linked to the node created just before it (except the first);
   the first and last of row i are its corners. (With no node in a row the "last" corner is
   whatever waypoint is last in the global list; edge case.)
3. **Columns**: for i = 0 (left, x = X) and 1 (right, x = X + W): nodes at y = Y − H, Y − H +
   100, … while y < Y; the first links to the bottom row's corner on that side (first node for
   the left, last for the right), the others to the previous node, and the last one links to
   the top row's corner on that side. The result is one closed loop.
4. **Pull toward the walls**: let c = the sub origin (hidden position) and the half height
   hh = (H / 2, integer) in metres. For each ring node p: Δx = c.x − p.x; pick ray (wall
   category, sub-body fixtures excluded) from p to (c.x − 0.5 Δx, c.y); on a miss, a second
   ray from p straight to (p.x, c.y). On a hit: distance d = 1 m, except when Δx > 0 (node on
   the left half) and the sub has no `Shuttle` tag: d = lerp(1, 3, t) with
   t = clamp((|c.y − p.y| − hh) / (0 − hh), 0, 1) (3 m at the centre height, 1 m at ≥ hh away;
   keeps nodes off the engine at the tail). The node's rect corner is set to (hit point +
   normal × d) in px, keeping its 6 × 6 size (so its position ends up 3 px right and 3 px
   below that point; quirk), and its hull is re-found.
5. **Prune**, nodes in creation order, with `prev` = the previously visited node (initially
   none): a node is marked for removal if it is inside a hull, or a pick ray of 0.1 m from it
   toward c (wall | item mask, sub-body fixtures excluded, inside allowed) hits; then `prev`
   = it and continue. Otherwise it is marked if `prev` is not marked and some other ring node
   that is not marked lies closer than 50 px. `prev` = it.
6. Marked nodes are removed now (their links vanish, opening the loop).
7. **Re-link**, for i over the remaining ring nodes in order: skip a node with more than one
   link. Up to two attempts: stop when it has 2 links; the search radius r starts at 500
   and is divided by its current link count before each attempt (0 links → infinite).
   Candidate: the closest remaining ring node within r (Euclidean) that is not itself, not
   already linked to it, shares no linked node with it, has fewer than 2 links, whose row or
   column index (0 or 1 from steps 2–3) is less than i (only restricts i = 0 and 1; quirk),
   and that passes the visibility ray (a hit on any structure or any wall-category body
   rejects it). Link to it.

### 8.9 Deferred removals

All nodes marked so far (stairs-tested floor nodes, ruin nodes in walls, ring nodes) are
removed (ring nodes a second time — harmless) and the mark set is cleared.

### 8.10 Stairs

For each structure in the entity list with a stair direction:
- end 0 at (X + 5, Y + 32) for `Left` stairs, (X + 5, Y − H + 100) for `Right`;
- end 1 at (X + W − 5, Y − H + 100) for `Left`, (X + W − 5, Y + 32) for `Right`;
- each end, for dir = −1, +1: the closest node horizontally within (150, 50) that has no
  stairs, else any closest node in the same window; link.
- a middle node at the midpoint of the two ends; link end 0 – middle – end 1; then all three
  detect their stairs (§7.4 step 4).

### 8.11 Ladders

For each item with a `Ladder` component (rect of the item):
1. **Lowest node** at (centre x, bottom + 10). Ladder chain list = [lowest (hook up)].
2. **Ground**: pick ray 1 m down from the lowest node (wall | platform | stairs, sub-body
   fixtures excluded). Start height s = (the hit **body's centre** y if hit, else the lowest
   node's y) + 110.
3. **Start node**: if |lowest y − s| > 40 and the grid-based hull lookup ("Decisions for the user" 2)
   finds a hull at (centre x, s): a node there (hook up), linked to the lowest node; it
   becomes the start and the previous node. Otherwise the lowest node is the start.
4. **Chain**: for y = start y + 75, +150, … while y < item top − 1 (y may be raised inside the
   loop):
   - door test: pick ray from (start x, y) down to the previous ray point (wall category,
     sensors included, ignoring bodies already hit, only bodies of items with a `Door`);
   - if no door: the same ray with any category but only structure bodies;
   - a hit body is added to the ignored bodies.
   - Door hit: a node at the door item's centre (hook up), its gap = the door's gap, linked to
     the previous node; previous ray point := (same x, door centre y − door item height);
     y := max(door centre y, y).
   - Otherwise: a node at (start x, y) if nothing was hit, else at hit point + 110 px up;
     hook up only if something was hit; linked to the previous node; previous ray point :=
     that node; on a hit y := max(node y, y).
5. **Cap**: if the previous node's rect top (y + 3) < item top − 40: a node at (centre x,
   item top − 1) (hook up), linked to the previous node.
6. Every chain node gets this ladder. Each "hook up" node: it is a **hatch node** if it has a
   gap that is not room-to-room. For dir = −1, +1: hatch node → closest node horizontally
   within (500, 1000) that is outside every hull, else → closest node horizontally within
   (150, 100); both ignore this ladder's own chain nodes and treat the door's body (if any)
   as transparent. Link.

### 8.12 Stacked ladders

For each ladder item: its nodes ordered by rect top, highest first (stable). The highest
(cap) links to the closest node **above** it vertically within (25, 50) that belongs to a
different ladder; the lowest links to the closest such node **below** within (25, 50).

### 8.13 Gaps

For each gap:
- **Horizontal**: skip if H < 100 (ruins: H < 50). Node at (centre x (int), bottom + 110)
  (ruins: vertical centre), carrying the gap. Window (150, 70) when the gap is room-to-room
  and not a ruin, else (1000, 1000). For dir = −1, +1: the closest node horizontally in the
  window with the gap's door body transparent; link.
- **Vertical**: not a ruin → skip room-to-room gaps and gaps linked to no hull (so only
  floor/ceiling openings to the outside, i.e. outer hatches); skip W < 50; skip if any
  waypoint already carries this gap (hatches made in §8.11). Node at the gap centre carrying
  the gap. dir = sign(first linked hull's centre y − gap centre y); link to the closest node
  vertically in dir within (50, 100) (ruins (500, 500)); ruins also in −dir. Then for
  dir = −1, +1: the closest node horizontally within (500, 1000) that is outside every hull,
  door body transparent; link. (Ruin vertical gaps with no linked hull make the original
  fail with an exception; Abyssal notes.)

### 8.14 Orphans and checks

1. Every node with no links is removed.
2. For each remaining node that is outside every hull, has no ladder and has fewer than 2
   links: console error "Couldn't automatically link the waypoint <id> outside of the
   submarine. You should do it manually. The waypoint ID is shown in red color." (one per
   node; the label is red only for 0 links, else yellow — §7.7).

### 8.15 Closest-node search

Inputs: the searching node S, dir ∈ {−1, +1}, horizontal or vertical, a window (tx, ty), an
optional transparent body, optional excluded nodes, optional filter.
- Candidates: nodes in the global waypoint list (spawn type `Path`), not S, with |Δx| ≤ tx and
  |Δy| ≤ ty (Δ = candidate − S).
- Horizontal: the sign of Δx must equal dir; cost = |Δx| + |Δy| / 5. Vertical: the sign of
  Δy must equal dir; cost = |Δy| + |Δx| / 5, halved for candidates that have a ladder.
- Skipped: already linked to S, excluded, failing the filter.
- Only when the cost beats the best so far: visibility ray S → candidate; a blocking body that
  is not the transparent body and not a submarine body rejects the candidate when it is a
  structure, or a wall-category body of an item with a `Door`. Other blocking bodies do not
  reject.
- Result: the lowest cost; ties keep the earlier candidate.

### 8.16 Constants (all match original)

| Constant | Value |
|---|---|
| Height above floor | 110 px (H/2 when H ≤ 220) |
| Minimum hull height for nodes / horizontal gap height | 100 px |
| Edge margin / spacing | 50 px (ruins 75) / 100 px |
| Single-node hull width | < 150 px |
| Floor test ray end | hull bottom − 50 px |
| Stairs detection ray | 1.2 m down |
| Ladder interval / bottom offset / thresholds | 75 px / 10 px / 40 px |
| Ring interval / prune distance / re-link radius | 100 / 50 / 500 px |
| Ring wall distance | 1–3 m |
| Windows (tx, ty) | stairs (150, 50); ladder (150, 100); hatch (500, 1000); stacked ladders (25, 50); room gap (150, 70); outer gap (1000, 1000); vertical gap (50, 100); ruin vertical (500, 500); platforms (100, 110); ruins (190, 100)/(100, 190) |
| Ruin narrow hull | W or H < 300 px; min gap size 50 px |

## 9. Linked submarines

### 9.1 The "Add submarine" drop-down

- Drop-down (placement 01) with button text `AddSubButton` ("Add submarine"), tooltip
  `AddSubToolTip`, up to 20 visible entries.
- Entries: every saved submarine (the sub list, `campaign-setup.md` §2.1) of type `Player`,
  shown by name, user data = that sub. When the editor screen is created the list contains all
  of them sorted by name; each time the editor screen is entered it is rebuilt **without**
  subs whose file lies directly in the Workshop download folder, sorted by name; after every
  save it is rebuilt the same way but **not sorted** (list order; quirk). The edited sub itself
  appears if it is a saved player sub.
- Opening the list clears the entity selection.
- Choosing an entry (also the same one again) shows its name on the button and makes a
  linked-sub prefab for it the placing prefab (§3). No extra sound beyond the drop-down's
  selection sound; the entry is not added to "previously used".

### 9.2 Placing

On release (§3): the chosen sub's file is opened (gzip or plain XML via the sub-file
reader). If it cannot be read, nothing is placed (silently). Else a placeholder is created
in the main sub with:
- its outline (§9.3) and cargo capacity (`cargocapacity`, default 0) from the file root;
- its rect: the bounding box of the outline points, size (max x − min x, max y − min y),
  **centred** on the release anchor; no outline points → a 10 × 10 rect with top-left at the
  anchor;
- a copy of the file's root element renamed `LinkedSubmarine` with attribute `filepath` = the
  chosen sub's file path, kept as the placeholder's saved data;
- no links, original port ids 0.
No undo command is stored.

### 9.3 Outline

From the root element's direct children named exactly `Structure`: resolve the prefab by
`name`/`identifier` (unknown → skipped); scale = `scale` attribute or the prefab scale; take
`rect` as (x, y, w, h); if the prefab is not horizontally resizable, w × scale / prefab scale;
likewise h for vertical. Add the four corners (x, y), (x + w, y), (x, y − h), (x + w, y − h).
Rotation and flips are ignored. The outline is the gift-wrap convex hull of all corners
(`level-generation.md` §18.6), in the linked sub's own file coordinates.

### 9.4 Hover, move, clone, delete

- Mouse "on" the placeholder: within 50 px of its centre (no visibility toggle).
- Moving shifts the rect; the outline moves with the centre. While moved (02), the preview
  draws the outline at the new place with alpha 0.5.
- Clone: a deep copy of the saved data, a new placeholder at the same centre with the same
  path; links are not copied.
- Delete: generic (02); links on both sides are dropped.

### 9.5 Editing HUD

Frame: relative (0.3, 0.25) of the canvas, anchor CenterRight, min width 400 px; vertical
layout group (0.9, 0.8), centred, stretch, spacing 5 × GUI scale; height afterwards =
Σ(child height + spacing) / 0.8; generic placement (03). The HUD is updated by the
placeholder itself every frame.
1. `LinkedSub` ("Linked submarine"), large font, relative height 0.2.
2. `LinkLinkedSub` ("Hold space to link to a docking port"), small font, `Orange`, relative
   height 0.2 (editor only).
3. A horizontal row (relative height 0.2): a text box, small font, relative width 0.75, with
   the file path; inside it a button anchored CenterRight with pivot CenterLeft (so it sits
   just right of the box), relative width 0.25 / 0.75 of the box (= a quarter of the row),
   full height, text `ReloadLinkedSub` ("Refresh"), style `GUIButtonSmall`, tooltip
   `ReloadLinkedSubTooltip`.
   Displayed path: when the stored path starts with `Submarines` (pre-package layout), the
   HUD instead shows the first `.sub` file among the local packages and the vanilla core
   package whose file name without extension equals the stored one (case-insensitive), or
   `LocalMods/<name>/<name>.sub` if none (the stored path is unchanged until Refresh).

**Refresh** (button): with T = the box text:
- if no file exists at T: message box header `Error`, text `ReloadLinkedSubError` with
  `[file]` = T; the box flashes red and its text is reset to the stored path; stop;
- open T; unreadable → stop silently;
- set `filepath` = T on the new root, flash the box green, rebuild the outline (§9.3), replace
  the saved data with the new root renamed `LinkedSubmarine`, re-read the cargo capacity,
  store T as the path. The rect is **not** recomputed; links are kept. Not undoable.

Because the placeholder stores a snapshot, later changes to the linked sub's file reach the
parent only through Refresh (or by removing and re-adding).

### 9.6 Links (docking ports and ammo sources)

While the placeholder is the edited entity, a primary click (released) with Space held, for
each highlighted entity under the mouse that is an item (not the placeholder) and **allowed**
— an item whose identifier or tags include `dockingport` or `turretammosource` — toggles the
link: linked → remove both directions; else add (the item's side only if missing).
Meaning at load (`docking-port.md` §2.4, `submarine-format.md` §3.7): the first linked docking
port is the parent port the linked sub docks to; every turret of the linked sub is linked to
each linked ammo-source item.

### 9.7 Drawing

Editor only, when an outline exists:
- Colour `Green`; `Orange` when highlighted; `Red` when selected (wins).
- The outline edges (closed loop) at outline point + placeholder centre, width 5, depth 0;
  a cross of two lines ±50 px through the centre, width 5.
- If link lines are shown (`ShowLinks`): a line from the placeholder centre to each linked
  entity's position, width 3, `Green` × 0.5 if the link is allowed (§9.6) else `Red` × 0.5.

### 9.8 What the editor keeps for saving

The placeholder keeps: the saved data (the linked sub's whole root, renamed, with
`filepath`), its position, links, original linked-port id and own-port id (0 unless loaded).
The save writer (06) adds `pos` (centre minus the hidden position), drops `previewimage`,
writes `linkedto` (link ids), `originallinkedto`, `originalmyport`. Format:
`submarine-format.md` §3.7.

### 9.9 Loading a sub with linked subs into the editor

In the editor a `LinkedSubmarine` element becomes a placeholder (not a loaded sub): id from
the parent remap's "next free after the maximum" counter, outline and cargo capacity from
the element, rect centred on `pos`, saved data = a copy of the element, `filepath` from the
attribute, `linkedto` ids remapped and resolved into links after the main sub's entities are
loaded, `originallinkedto` remapped, `originalmyport` raw. The loader reports it as "not
loaded" (it stays in the entity list).

---

## Keyboard and mouse

| Input | Condition | Effect |
|---|---|---|
| Primary press (not over GUI) | core/linked-sub prefab armed | set anchor, start drag (§3.1) |
| Primary release (not over GUI) | dragging | create the entity (§3.3); prefab un-armed |
| Shift held at release | dragging | keep the prefab armed |
| Secondary click | prefab armed or dragging | un-arm |
| Space + primary click | hull edited | toggle link with highlighted linkable entities (§4.5) |
| Space + secondary click | hull edited | remove links with highlighted entities (§4.5) |
| Space + primary click | waypoint selected | toggle links with highlighted waypoints (§7.2) |
| Primary click (no Space) | waypoint selected | re-find hull, gap, ladder, stairs at the click (§7.4) |
| Ctrl + drag release of one path node | moving (02) | clone and link the clone (§7.3) |
| Space + primary click | linked-sub placeholder edited | toggle links with highlighted allowed items (§9.6) |
| HUD text boxes: typing / Enter / focus loss | waypoint HUD | write; Enter and focus loss also normalise and flash (§7.5) |
| Primary/secondary held, double clicks | console water/fire mode | `hull-water.md` §10, `fire.md` (§4.8) |
| Console `autohull`, answers `y`/other | editor | §6.1 |

Mouse areas: hull border band 8 px, gap border band 5 px, waypoint circle 7.2/19.2 px,
placeholder 50 px.

## Sounds

- Menu selection of a core prefab: `PickItem` (01/02).
- Buttons in this part (Generate waypoints, spawn type minus/plus, Refresh, message box
  buttons): default click `Select`; the gap HUD tick box: `TickBox`; the job drop-down and
  "Add submarine" drop-down selections: `Select` (`audio.md` §4.3, `gui-layout.md` §12).
- Waypoint generation success message: `UIMessage`.
- Placing, linking, generating hulls, refreshing a linked sub: no sound. These entities make
  no world sounds in the editor.

## Abyssal notes

- **Threading** (`docs/ARCHITECTURE.md` §3): drawing, hull generation, waypoint generation,
  linking and HUD edits all change the editor's world. Run each as one editor command on
  whichever thread owns the editor world (01 decides); the HUD only sends commands. Both
  generators are pure functions of the world and must stay deterministic (fixed list orders,
  no RNG).
- **Physics in the editor**: waypoint generation needs ray queries against wall, platform,
  stairs and door bodies (with open doors treated as closed) and the main sub's own body
  excluded. Abyssal must keep static bodies for editor entities up to date (or answer the
  rays from geometry with identical rules: §1 pick/visibility ray filters).
- **Errors, never panics**: the ruin vertical-gap case without a linked hull (§8.13) and any
  missing references must be skipped with a logged warning. Linked-sub files are untrusted:
  an unreadable or malformed file is reported (the original is silent; Abyssal should show a
  message, wording in `i18n/*/`), never a crash.
- **Files**: the "Add submarine" list and Refresh read sub files only through the
  case-insensitive resolver; the typed path in the Refresh box is user input (accept
  absolute paths, but never write anything). The linked-sub snapshot is copied into the
  parent's own file on save, never back into the install.
- Our own new strings (if any message is added) go to `i18n/<lang>/*.ftl`; all texts listed
  here come from the install.
- Keep the quirks that change saved data (truncation of node positions, the +3/−3 corner
  offset of wall-pulled ring nodes, gap orientation at resize end, room name left empty,
  door gaps lost after `autohull`): saves must round-trip and look like the original's.

## Test plan

Unit tests (hand-written fixtures, no install data):
1. Drawing tool: anchor/current grid points in all four drag directions, a click without
   movement (16 × 16), non-resizable prefabs (16 × 16 at the anchor cell), anchor at (0, 0)
   ignored, Shift keeps the prefab armed, secondary click un-arms.
2. Gap orientation: drawn W < H → horizontal; square → vertical; resize end re-orients
   without re-link; undo restores rect only.
3. Hull resize keeps oxygen % and water volume, recreates empty paint cells; move keeps water.
4. Hull links: Space+click toggles both directions; secondary removes; allowed list not
   enforced.
5. Door/gap selection coupling and the edited-entity filter (door gap never edited).
6. `autohull` on small fixtures: (a) a box of four walls → one hull 32 px taller than the
   inner wall span, trimmed per §6.2; (b) two rooms side by side separated by a wall and a
   door; (c) a two-storey box with a floor and a platform → two hulls and one platform gap
   (rect top − 8 … top − 24); (d) < 4 points → error, hulls/gaps deleted; (e) prompt flow
   (first answer ignored).
7. Waypoint generator on fixtures with physics bodies: (a) one hull 400 × 300 with a floor →
   nodes at x = X+50, X+150, X+250, X+350, y = bottom + 110, chained; (b) a hull 120 wide →
   one centred node; (c) a hull 90 high → none; (d) stairs → floor nodes near stairs removed,
   three stair nodes, end positions per direction; (e) a ladder through a hatch door → door
   node with gap, cap node, hook-ups within (150, 100), hatch links outside within
   (500, 1000); (f) a horizontal door gap between two hulls → gap node linked both sides;
   (g) outside ring geometry for a known hull box (corner growth, loop, pull distance 1–3 m,
   +3/−3 corner quirk); (h) orphan removal and the console error for an outside node with
   one link; (i) spawn points kept, their links to old nodes dropped; (j) ruin module branch
   (narrow line, grid, inflated wall removal).
8. Closest-node search: cost formula, ladder halving, sign rule (Δ = 0 rejected), visibility
   rejection only for structures and door walls, tie keeps first.
9. Spawn point HUD: cycle order including `Disabled` and the wrap; ID card tag
   normalisation; ExitPoint field appears/disappears.
10. Linked sub: outline from a fixture `.sub` with resizable and non-resizable structures,
    scale handling; rect centred; Refresh with a missing file (error, reset) and a valid one
    (outline replaced, rect unchanged); allowed-link filter; save data snapshot.

`#[ignore]` install tests (`ABYSSAL_GAME_DIR`):
11. For Humpback, Dugong, Typhon: run the generator on the loaded sub (old nodes removed) and
    compare the set of generated node positions and links with the shipped waypoints
    restricted to the generator-made ones (path nodes 110 px above floors, ladder, stairs,
    gap, ring nodes); report differences (vanilla subs were partly hand-edited, so this is a
    diff report, not a strict equality).
12. Load every vanilla sub with a linked sub (Remora, Kastrull, …) into the editor: the
    placeholder outline is non-empty, links resolve to docking ports.

Screenshot parity (1920 × 1080, editor):
13. A hull selected with water and low oxygen, a linked hull line, the hull volume panel and
    HUD; gaps of both orientations with arrows (one linked to one hull, one room-to-room,
    one inside a single hull with the warning icon); a node network with ladder/door/stairs
    icons and coloured id labels; each spawn point HUD variant; a linked sub outline with
    link lines.

## UNVERIFIED

1. Crosshair while armed disappears at zoom > 2 (thickness truncated to 0). Check: arm the
   hull tool, zoom in past 2×, see whether the white crosshair is drawn.
2. Number formatting of the hull volume totals for large values (scientific notation or
   culture-specific separators). Check: select a hull in a large sub (e.g. a total over
   10 000 000 px²) and read the panel; also with a non-English system locale.
3. Ordering of the waypoint click re-derivation (§7.4) relative to selection changes on the
   same click: select a waypoint inside a door gap, then click on an empty spot; check
   whether its gap link (white line) disappears.

## Decisions for the user

1. **Undo for the generators.** The original records nothing for waypoint generation and only
   per-gap entries for `autohull`. Options: (a) reproduce exactly; (b) record each run as one
   undoable command (no effect on saved files). Recommended: (b).
2. **Hull lookup for the ladder start node (§8.11 step 3).** The original uses the
   per-submarine lookup grid built at load, which does not know hulls drawn, moved or resized
   since the sub was loaded, so the generated ladder start nodes differ between "generate
   right after drawing hulls" and "generate after save and reload". Options: (a) reproduce the
   stale grid; (b) always use the full hull list (equals the original's result after a
   reload). Recommended: (b).
3. **`autohull` first prompt.** The original ignores the answer to "already has hulls … Y/N"
   and always asks the second question. Options: (a) reproduce; (b) stop on anything but `y`.
   Recommended: (b) (no compatibility impact).

## Findings for other specs

Items for specs outside `sub-editor/` applied 2026-12-21 (status per item: `README.md` §8).
Items addressed to other parts of this spec were not part of that pass.

1. `ai-pathfinding.md` §2.4 is a summary; the full generator is §8 here. Gaps in the summary:
   hulls get nodes only when a floor ray hits; hulls narrower than 150 px get one centred
   node; floor nodes standing over stairs are removed; stair ends are at top + 32 / bottom +
   100 depending on direction; the ladder start height is 110 px above the **centre** of the
   ground body, not the hit point; horizontal gap windows are (150, 70) for room-to-room and
   (1000, 1000) otherwise; vertical gap nodes exist only for outer openings ≥ 50 px wide;
   ruins and outpost modules get no outside ring; ring nodes are pulled 1–3 m off the walls
   (`Shuttle`-tagged subs always 1 m). No contradiction found.
2. `submarine-format.md` §6.6 leaves the remaining room-name fallbacks UNVERIFIED. From the
   source: after the airlock rule the name is `RoomName.Sub` + a position name: vertical band
   `Top` if the hull centre y > borders top + 0.66 × borders height, else `CenterY` band if >
   top + 0.33 × height, else `Bottom`; horizontal `Left` if centre x < left + 0.33 × width,
   `CenterX` if < left + 0.66 × width, else `Right`; combined flag names are `TopLeft`,
   `TopCenter`, `TopRight`, `CenterLeft`, `Center`, `CenterRight`, `BottomLeft`,
   `BottomCenter`, `BottomRight` (all nine `roomname.sub…` keys exist in the install). The
   vertical test adds
   fractions of the height to the **top** edge (y-up), which looks inverted relative to the
   frames involved; the owner should verify on a sub with unnamed hulls in game. The airlock
   rule for outposts also requires the sub type to be outpost or outpost module.
3. `hull-water.md` §4.4 lists "editor resize" as a re-link trigger: correct for the rect
   change, but the orientation change at the end of a gap resize does not re-link (§5.2).
4. For `02-entity-editing.md`: door/gap selection coupling and the edited-entity filter
   (§5.3), the waypoint Ctrl-clone link (§7.3), the snap-to-grid door gap move, generators
   leaving undo entries that reference removed entities, linked-sub placement without undo.
5. For `03-properties.md`: the hull HUD's three orange lines and the `RoomName.` translation
   picker (§4.4); hulls can be linked to any linkable entity (allowed list not enforced).
6. For `06-saving.md`: `WaterInHulls` turns hull visibility on and ticks the "Hulls" tick box;
   linked-sub save data is the stored snapshot (§9.8); `NonLinkedGaps` counts gaps with no
   links at all.
7. For `01-screen.md`: the Generate waypoints button flow with the unsynced tick box (§8.1);
   the gap-inside-hull overlay (§5.7) is drawn in the overlay pass for all gaps; the cheat
   input (§4.8) is read at the very start of the editor update; the "Add submarine" list
   refresh points (§9.1).
8. `debug-console.md`: `autohull` prompt texts and the ignored first answer (§6.1).

## Ledger notes (applied 2026-12-21)

| Ledger file | Entry (`original`) | Status | Note |
|---|---|---|---|
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/Hull.cs` | keep (implemented) | "Sub editor: creation/move/resize/delete effects, volume, wet-room rule, room-name fallback. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §4)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaClient/ClientSource/Map/Hull.cs` | studying | "Sub editor: hull mouse band, editing HUD, hull linking, editor drawing, editor cheat input. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §4)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/Gap.cs` | keep (implemented) | "Sub editor: orientation from rect, re-link on move/resize, mouse band. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §5)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaClient/ClientSource/Map/Gap.cs` | studying | "Sub editor: gap HUD, editor drawing with arrows, orientation at resize end. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §5)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/WayPoint.cs` | studying | "Sub editor: waypoint generator (all passes, constants), closest-node search, clone, placement spawn type. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §7, §8)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaClient/ClientSource/Map/WayPoint.cs` | studying (from todo) | "Sub editor: waypoint drawing and icons, linking, gap/ladder assignment by click, HUDs, spawn type cycling. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §7)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/LinkedSubmarine.cs` | studying | "Sub editor: linked-sub prefab, placeholder rect and outline, clone, editor load, saved data kept. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §9)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaClient/ClientSource/Map/LinkedSubmarine.cs` | studying (from todo) | "Sub editor: placeholder drawing, HUD, Refresh, docking-port/ammo-source links. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §9)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/CoreEntityPrefab.cs` | studying (from todo) | "Sub editor: the four built-in prefabs, category, resize/link flags, name keys. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §2)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/MapEntityPrefab.cs` | studying | "Sub editor: prefab list order, choosing a prefab clears the anchor. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §2, §3)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaClient/ClientSource/Map/MapEntityPrefab.cs` | studying (from todo) | "Sub editor: generic rectangle drawing tool and preview. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §3)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaClient/ClientSource/Map/MapEntity.cs` | studying | "Sub editor: door/gap selection coupling, edited-entity filter, waypoint clone link. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §5.3, §7.3)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs` | studying | "Sub editor: grid snapping, absolute rect, pick and visibility ray filters. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §1)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaClient/ClientSource/Map/Submarine.cs` | studying | "Sub editor: mouse to grid; water warning shows hulls. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §1, §4.8)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/SubmarineInfo.cs` | studying (from todo) | "Sub editor: ruin detection for waypoint generation. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §8.6)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/Structure.cs` | keep (implemented) | "Sub editor: wall list = structures whose prefab has a body. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §8)" |
| `ledger/map.toml` | `Barotrauma/BarotraumaShared/SharedSource/Map/SubmarineBody.cs` | studying | "Sub editor: neutral ballast fraction in the hull volume panel. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §4.7)" |
| `ledger/screens.toml` | `Barotrauma/BarotraumaClient/ClientSource/Screens/SubEditorScreen.cs` | studying | "Sub editor: Add submarine drop-down, Generate waypoints flow, hull volume panel, core prefab selection side effects, autohull algorithm, gap-inside-hull overlay, door gap snap/select-same. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §2, §4.7, §5, §6, §8.1, §9.1)" |
| `ledger/screens.toml` | `Barotrauma/BarotraumaClient/ClientSource/Screens/EditorScreen.cs` | studying | "Sub editor: water/fire modes reset on leaving. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §4.8)" |
| `ledger/root.toml` | `Barotrauma/BarotraumaClient/ClientSource/DebugConsole.cs` | keep (implemented) | "Sub editor: autohull prompts. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §6.1)" |
| `ledger/root.toml` | `Barotrauma/BarotraumaShared/SharedSource/DebugConsole.cs` | keep (implemented) | "Sub editor: editwater/editfire toggles used in the editor. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §4.8)" |
| `ledger/items.toml` | `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Door.cs` | keep | "Sub editor: door gap made at placement, removed with the door. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §5.3)" |
| `ledger/items.toml` | `Barotrauma/BarotraumaClient/ClientSource/Items/ItemPrefab.cs` | studying | "Sub editor: door gap refresh when a door is placed. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §5.3)" |
| `ledger/utils.toml` | `Libraries/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` | keep | "Sub editor: rectangle splitting for autohull, alignment flags, inverse lerp. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §6.2, §8.8)" |
| `ledger/gui.toml` | `Barotrauma/BarotraumaClient/ClientSource/GUI/GUI.cs`, `GUIStyle.cs`, `GUIDropDown.cs`, `GUIListBox.cs` | keep | "Sub editor: point field, line width truncation, HUD message, Arrow/UIGlowCircular, re-select fires. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §3.1, §5.6, §7.5, §9.1)" |
| `ledger/serialization.toml` | `Barotrauma/BarotraumaClient/ClientSource/Serialization/SerializableEntityEditor.cs` | studying (from todo) | "Sub editor: translation-tag field for RoomName. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §4.4)" |
| (none found; add to `ledger/extensions.toml`) | `Libraries/BarotraumaLibs/BarotraumaCore/Extensions/RectangleExtensions.cs` | studying | "Sub editor: y-up rectangle containment used by ruin waypoint removal. (spec: docs/specs/sub-editor/04-hulls-gaps-waypoints.md §8.6)" |

"keep" = leave the current status (it is already `studying` or later) and append the note;
entries without "keep" are `studying` now. Never lower an existing status.

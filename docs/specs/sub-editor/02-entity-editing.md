# Sub editor, part 2: editing map entities (behaviour spec)

Part 2 of the sub editor spec; index: `docs/specs/sub-editor/README.md`. Describes how the
editor creates and changes map entities in **default mode**: placing a prefab chosen in
the entity menu (into the world or into an opened container), selecting (click,
rectangle, modifiers, companions such as door gaps and wires, grouped layers), moving,
duplicating, nudging, the rotate/scale transform widget, flipping, resize handles, snap
to grid, copy/cut/paste/delete, pasting item assembly XML, the undo/redo command model
and its buffer, and the editor overlays drawn by the selection code and by the
structure/item editor drawing. Written in our own words; no code copied. "Derived" =
follows from reading the reference source; nothing here has been traced in the running
game yet (the UNVERIFIED section says how). Terms introduced here (selection set,
primary entity, hovered entity, placing prefab, anchor, detached copy, replacement,
container target, dragged prefab, overlap list, bulk buffer) are ours.

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Not here** (owned elsewhere, linked):

- Screen layout, entity menu, layers panel, undo history panel frame, top-bar toggles
  (incl. the rotate/scale toggles' placement), camera, grid drawing, character mode,
  measuring ruler (Alt), focus (F), master key table: `01-screen.md`.
- Property panel (incl. the `Rotation`, `Scale` fields and the mirror/reset buttons'
  placement), linking (Space + click), opening items and their inventories, wiring mode
  panel, item assemblies (save, list, placement preview and instancing), circuit box:
  `03-properties.md`.
- Hull, gap, waypoint, spawn point and linked-sub tools, their placement specifics,
  editing HUDs and drawing: `04-hulls-gaps-waypoints.md`.
- Saving, `.sub` element writing, validation warnings (entity count limits):
  `05-sub-info-and-load.md`, `06-saving.md`.
- `.sub` attributes, ids and remapping: `submarine-format.md` §2, §4; prefab attributes
  (`resizehorizontal`, `allowrotatingineditor`, `canflipx`, `minscale`…):
  `map-entity-prefabs.md` §1.6, §3.1, §4.1; draw passes: `map-entity-prefabs.md` §5.4,
  `world-rendering.md` §3.6; wiring mode and wire node editing: `wiring.md` §7.11, §9;
  attach-by-default of holdables placed in the editor: `holdable.md` §8.6 (table row
  `attachedbydefault`); door/gap pairing: `doors.md` §3.4, §15; GUI rules:
  `gui-layout.md`; colours and GUI scale: `ui-style.md`; UI sounds: `audio.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `C/Map/MapEntity.cs` (all: selection, highlight list, moving, nudging, resizing,
  multi-flip, copy/cut/paste, overlays, links drawing)
- `S/Map/MapEntity.cs` (entity list order, move, clone of entity groups with links and
  wires, remove/shallow remove, flips, highlight set, `Scale`, `SpriteDepth`, `Layer`)
- `C/SubEditorCommands.cs` (every command type)
- `C/Map/MapEntityPrefab.cs`, `S/Map/MapEntityPrefab.cs` (generic placement, selected
  prefab, placement previews)
- `C/Map/StructurePrefab.cs`, `S/Map/StructurePrefab.cs` (structure placement)
- `C/Items/ItemPrefab.cs` (item placement)
- `C/Map/Structure.cs`, `S/Map/Structure.cs` (editing parts: selectability, hit test,
  editor draw colours and rectangle, mirror buttons, scale/rotation setters, flips,
  clone, move, transformed quad)
- `C/Items/Item.cs`, `S/Items/Item.cs` (editing parts: selectability, hit test, editor
  draw colours and rectangle, triggers, mirror buttons, rotation/scale setters, flips,
  clone, move, remove)
- `C/Screens/SubEditorScreen.cs` (transform widget, selection centre, snap to grid and
  its frame, paste assembly, context menu, prefab selection, previously used list,
  undo/redo/store/clear, bulk buffer, entity added/deleted, layer helpers, per-frame
  update, draw order of overlays)
- `C/GUI/Widget.cs` (widget input and drawing used by the transform widget)
- `C/Map/ItemAssemblyPrefab.cs`, `S/Map/ItemAssemblyPrefab.cs` (paste of assembly XML)
- `S/Map/CoreEntityPrefab.cs` (core prefabs use the generic placement)
- `S/Map/Entity.cs` (id assignment), `S/Map/Submarine.cs` (grid size, grid snapping,
  rectangle helpers)
- `S/Items/Components/Door.cs` (linked gap creation and removal),
  `S/Items/Components/ItemContainer.cs` (removal in the editor),
  `S/Items/Components/Signal/ConnectionPanel.cs` (wire removal in the editor),
  `C/Items/Components/Signal/ConnectionPanel.cs`, `C/Items/Components/Signal/Wire.cs`,
  `S/Items/Components/Signal/Wire.cs` (editor move of wires, node helpers)
- `C/Serialization/SerializableEntityEditor.cs` (property command buffering and merging)
- `C/Items/Inventory.cs`, `C/Items/CharacterInventory.cs` (commands stored by inventory
  edits in the editor)
- `C/Items/Components/Turret.cs`, `Signal/WifiComponent.cs`, `Signal/MotionSensor.cs`,
  `Machines/Engine.cs`, `EntitySpawnerComponent.cs`, `TriggerComponent.cs`,
  `ItemLabel.cs` (client; editor-only component overlays, §12.7)
- `S/Items/Components/Holdable/Holdable.cs` (attach on placement, hook only)
- `C/GUI/GUI.cs` (cursor icon of a dragged prefab, `IntScale`, rotated rectangle),
  `C/PlayerInput.cs` (button/key edge semantics), `L/Utils/MathUtils.cs` (rotation,
  rounding, angle wrapping), `S/Utils/Shapes/Quad2D.cs` (quad overlap),
  `L/Extensions/StringFormatter.cs` (undo entry value formatting)
- Install: `Content/Texts/English/EnglishVanillaEditorTexts.xml` and other English text
  files (keys below), `Content/UI/style.xml` (`GUIToolTip`, named colours).

---

## 1. Terms, coordinates and shared rules

### 1.1 Coordinates

- World space, Y up, display units. The editor's main submarine sits at position (0, 0)
  (its body is at the hidden position H, `submarine-format.md` §7.1), so an entity's
  world rect equals its stored rect (hidden coordinates). Wire nodes are sub-local
  (without H); converting a node to world adds H.
- **Grid** G = 16 × 16 display units.
- **Grid-floor** of a point: x → ⌊x/16⌋·16, y → ⌈y/16⌉·16, then + (sub position mod 16)
  per axis (C-style remainder, sign of the dividend; 0 in the editor). Used for the
  mouse during placement, paste centres, clone/move results.
- **Grid-round**: each axis to the nearest multiple of 16, ties to even (the original
  uses banker's rounding), + the same sub remainder. Used by resize handles.
- **Truncate-to-grid**: each axis to the multiple of 16 toward zero. Used by mouse moves.
- `Move(d)` of any entity adds `(int)d.x`, `(int)d.y` (truncation toward zero) to its rect;
  bodies, sections, lights, components and wires move by the float amount (§4.6).

### 1.2 Entity list order

All hit tests and many loops walk the **map entity list**. A new entity is inserted:

1. Entities without a sprite (hulls, gaps, waypoints, linked subs): appended.
2. Structures whose damage effect is drawn (walls with a body): at the first index
   whose entry is a structure with a **smaller** sprite depth (non-structures count as
   depth 1.0), i.e. walls stay sorted by descending depth; appended if none.
3. Otherwise: right **after the first** entry with the same prefab.
4. Otherwise (client): right after the first entry whose sprite uses the same texture;
   appended if none.

(Matches original behaviour; it also decides draw batching. `submarine-format.md`
names the routine in its sources but does not specify it; see Findings.)

### 1.3 Ids of entities created in the editor

Every entity created by the editor (placement, clone, paste, undo restore, door gap)
takes the **first free id at or above the main sub's id offset** (searching upward,
stopping below 65 532; `submarine-format.md` §4.4). Detached copies held by the
clipboard or the undo buffer (§1.4) do **not** keep an id: they take one while being
created and free it at once when detached, so they never block ids. Consequence:
undoing a delete, or redoing an add, recreates the entities with **new** ids (whatever is
first free then), not their old ones (derived). Pasting assembly XML uses its own
offset: the first id of the lowest free block at least as long as the XML's child count,
then the remap of `submarine-format.md` §4.2.

### 1.4 Detached copies and replacement chains

A **detached copy** is a clone of an entity (with its contents, links among the cloned
group and wires, §10.1) that was removed from the world without tearing down what it
needs for cloning again (contained items stay in its inventories, links stay). The
clipboard (§10) and add/delete commands (§11.3) store detached copies and **clone them
again** to recreate entities.

When a command recreates an entity, the old (removed) object records the new one as its
**replacement**; for items, each component and each container inventory records its
counterpart (by component index). Every command resolves its stored references through
the replacement chain (follow until an object has no replacement) before acting. Abyssal
can implement this with a stable editor handle per logical entity instead (§13).

### 1.5 Selection set and order

The **selection set** is an ordered set. Its iteration order reproduces the original's
hash set: insertion order, except that an element added after removals takes the slot of
the **most recently removed** element (LIFO slot reuse); clearing resets it. Building a
new set from a list keeps the list order. The order decides the **primary entity** (the
first of the *filtered selection*: the selection without gaps that belong to a door),
whose editing HUD (part 03) and resize handles (§8) are active, and the order of
clones/copies.

Every removed entity is dropped from the selection. Selection changes are not undoable.

### 1.6 Highlight set

An entity is **highlighted** if its own highlight flag or an external highlight is set
(items also while they show a campaign interaction icon). The highlight set is the set
of highlighted entities. The selection update clears all own flags at its start each
frame (§3.3), then sets the flag on the hovered entity (§3.2), on a container target
(§2.4, §4.3) and on the primary entity while it shows resize handles (§8).

---

## 2. Placing prefabs

### 2.1 Choosing a prefab (entity menu click)

Clicking an entity in the entity menu lists (part 01) does, in order:

1. Deselect both lists; if the mouse is on a button inside the entry (or its child) →
   nothing else.
2. Record the prefab as **previously used** (hook for part 01: the list holds at most 10;
   if it already holds 10 the **last** entry is removed first; an existing entry for the
   same prefab is removed; the new entry is inserted at the top).
3. Core prefabs (hull, gap, waypoint, spawn point): make the matching show-entities
   toggle visible (part 01/04).
4. If an item is **opened** in the editor (part 03: the dummy character has a selected
   item): if it has an own inventory, place into that inventory instead (§2.5); either
   way stop here (an opened item without an inventory makes the click do nothing more).
5. Otherwise play the `PickItem` UI sound and make the prefab the **placing prefab**;
   the placement anchor is cleared.

While a placing prefab exists the selection update clears the selection every frame
and does nothing else (§3.3); right-click cancels placement (§2.2–2.4). Placement runs
only in default mode and when no item is opened.

### 2.2 Generic placement (core prefabs, item assemblies)

Used by hulls, gaps, waypoints, spawn points (their specifics: part 04) and item
assemblies (instancing: part 03).

- Right click (press → release edge) → placing prefab cleared, stop.
- Size starts at 16 × 16. Mouse point M = grid-floor of the mouse world position.
- **Anchor**: when none is set and the primary button is held with the mouse on no GUI
  element, anchor A := M.
- With an anchor: width = M.x − A.x if the prefab resizes horizontally, height = A.y − M.y
  if it resizes vertically (other axes 16). The rect is normalised (negative sizes flip
  the corner, `Submarine` absolute rect rule) and each side is at least 16. Minus the
  sub position.
- When the primary button is **up** (state, not edge) and the mouse is on no GUI element:
  create the instance from the rect, clear the anchor, and clear the placing prefab
  **unless Shift** is held.

### 2.3 Structures

- Right click → cancel (as above).
- M as above; default size = prefab size × prefab scale.
- No anchor: anchor := M when the primary button is held and the mouse is on no GUI.
- With an anchor: size = default size; on resizable axes width = M.x − A.x, height =
  A.y − M.y; on a resizable axis whose |size| < 16 the size becomes **+16** (so a short
  drag back past the anchor snaps forward). Rect = normalised rect from A with that size
  — a **non-resizable** structure is therefore placed at the **press** point, not at the
  release point.
- When the primary button is up (no GUI check here): rect minus the sub position →
  new structure in the main sub; store an **add** command (§11.3); clear the anchor;
  clear the placing prefab unless Shift. No sound.

### 2.4 Items into the world

- Right click → cancel.
- **Container target** (only while Shift is held): the first entity in list order under
  the mouse (§3.2 hit test) that is selectable, an item, has an own inventory, is not
  inside an inventory and whose inventory is not full (stacks considered). It is
  highlighted each frame.
- **Non-resizable item prefab**: on a primary **click** (press → release edge) with the
  mouse on no GUI: create the item with rect top-left = M, size = sprite size × prefab
  scale (truncated), in the main sub; set its body to the rect centre; refresh a door's
  linked gap (which creates the gap, `doors.md` §3.4); find its hull. With Shift and a
  container target: try to put it into the target's inventory (as if by the controlled
  character); on success play `PickItem`. Then store an **add** command for the item.
  The placing prefab **stays** (items are placed repeatedly until right click).
- **Resizable item prefab**: size starts at prefab size × prefab scale; anchor set on hold
  with no GUI under the mouse; while anchored the resizable axes follow the mouse but
  never below the prefab's unscaled size; on button up: create at the anchor with that
  size, clear the anchor, set the body, find the hull, store an add command. The placing
  prefab stays. No container target use.
- Holdables with `attachedbydefault` attach to the wall at creation in the editor
  (`holdable.md`); others become loose items with an enabled body.
- **No placement limit**: there is no out-of-bounds check and no per-type cap while
  placing (derived). Entity count warnings are part of saving (part 06).

### 2.5 Items into an opened container

When an item is opened (step 4 of §2.1), with its inventory `I`:

- **Shift + item assembly**: instance the assembly at (0, 0) and take its items that are
  not inside another item; try to put each into `I` (first free fitting slot). Items that
  do not fit are removed (their contents first, so no "keep contents" prompt). If any
  remain, store one **add** command for them. Sound: `PickItem` if any was put, else
  `PickItemFail`.
- **Shift + item**: create one item and try to put it into `I`; failure → `PickItemFail`
  and the item is removed; success → `PickItem` and an **add** command.
- **No Shift (item or assembly)**: the prefab becomes the **dragged prefab** (an
  "infinite stack" on the cursor) and `PickItem` plays. The cursor shows the prefab's
  inventory icon (or sprite) scaled to fit 64 × 64 × GUI scale at the mouse, or the
  assembly's preview; the cursor state is the hand.
- With a dragged prefab and Ctrl **not** held, every frame for the opened item's
  container inventories and those of items it links to (drawn slots only):
  - Item prefab, on a primary click **or** while dragging (button held and the mouse
    ≥ 20 × GUI scale px from where the hold started): for the slot under the mouse,
    create a new item; if the slot accepts the prefab → put it into that slot (removed
    on failure); else if the slot holds a container that can probably take it → put it
    into that container's inventory (on success flash the slot border green, 0.1 s
    fade-in, 0.4 s); else remove it and flash the slot red. Each surviving item adds a
    single-item **add** command to the **bulk buffer** (§11.6, "add" group). On a
    click (not a drag) play `PickItem` if any item was created, else `PickItemFail`.
  - Item assembly, on a primary click only: for an **empty** slot under the mouse,
    instance the assembly; put its items into consecutive empty slots starting there
    (skipping occupied slots; failures shift the start back); items beyond the slots go
    wherever the inventory accepts them; failures are removed with their contents. The
    survivors form one bulk-buffer add command. Sound as above (always played on a
    click).
  - Normal inventory item dragging is cancelled while a dragged prefab exists.
- Right click (with no placing prefab) clears the dragged prefab; closing the item
  clears it too (part 03).

### 2.6 What a new entity gets

- Id: §1.3. Layer: when an **add** command is stored and a layer is active in the layers
  panel, every receiver that is not removed gets that layer and the layer's row flashes
  green (part 01). This happens for every stored add/delete command, so clones and pastes
  are moved to the active layer too (derived).
- Clones keep every saved property of the original (including `Layer`, flips, scale,
  rotation) unless the rule above overrides the layer.

### 2.7 Placement previews (drawn in the world pass, default mode only)

Drawn after the front entities, before the selection overlays (§12):

| Prefab | Not anchored | Anchored |
|---|---|---|
| Generic (§2.2) | two white lines through M, horizontal and vertical, each spanning ± one screen width/height in world units, thickness ⌊2 / zoom⌋ | dark blue (`0,0,139`) 1-px rectangle outline of the placement rect |
| Item assembly | the generic preview plus each assembly entity's preview at M (or the anchor) — part 03 | same |
| Structure | the main sprite tiled over the default rect at M (texture scale = prefab texture scale × prefab scale, prefab sprite colour) plus a white crosshair band: the rect stretched one screen width (in world units) left and right, and one screen height up and down, outline thickness max(1/zoom, 1) | the same over the drag rect |
| Item, non-resizable | the sprite at M + sprite size × prefab scale / 2, prefab scale, prefab sprite colour, no rotation | — |
| Item, resizable | the sprite tiled from M with size prefab size × prefab scale | tiled from the anchor with the drag size |

---

## 3. Selection

### 3.1 Selectable entities

| Entity | Selectable in the editor when |
|---|---|
| Structure | its subcategory is not hidden, its layer is visible, and walls (structures with a body) are shown / other structures are shown (show-entities toggles, part 01) |
| Item | subcategory not hidden, layer visible, **not inside an inventory**, body absent or enabled, items shown. So connected wires and items in containers are not selectable by clicking or rectangle |
| Hull, gap, waypoint/spawn point, linked sub | part 04 (show toggles and layer visibility) |

A layer is visible unless the layers panel hides it; an entity whose layer is not yet
known registers the layer as visible-if-not-disabled and counts as visible.

### 3.2 Hit test and the hovered entity

Hit tests per type:

- Generic: strictly inside the world rect.
- Item: the mouse rotated about the item's world position by the item's rotation
  (inverse of the draw rotation) lies strictly within half the rect size of that
  position on both axes (uses the body position for items with a body).
- Structure (not stairs): the same test around the body centre (world position + body
  offset × scale) with the body size (prefab `bodywidth`/`bodyheight` × scale if set,
  else the rect size) and the body rotation (prefab body rotation + rotation, adjusted
  for flips; `map-entity-prefabs.md` §3.5).
- Stairs: inside the world rect and within 40 px of the stair diagonal (the mouse rotated
  about the rect centre by the body rotation is used for the distance only).

**Hovered entity** (computed only while no move drag is active): walk the entity list;
for every selectable entity under the mouse insert it into an ordered candidate list:
entities **without a sprite** go to the front; an entity with a sprite goes after all
sprite-less ones and after those with a **smaller** sprite depth (before equal ones).
The hovered entity is the first candidate. Net rule: any sprite-less entity under the
mouse wins (the last one in list order); otherwise the smallest sprite depth (frontmost)
wins; ties → the later one in list order. Its highlight flag is set.

If the mouse is over the **overlap list** (§3.9), the hovered entity is the entry under
the mouse instead.

### 3.3 When the selection update runs

Each frame (default mode), the selection update runs only if: the mouse is not on a
child of the top panel, no item is opened, not wiring mode, and (the mouse is on no GUI
element, or something is selected, or a rectangle selection is pending). If the layers
list has keyboard focus it loses it first.

Inside the update, in order:

1. If a resize drag is active (§8): stop it if nothing is selected; return.
2. Clear all highlight flags (§1.6).
3. If "disable select" is set (set by the transform widget while held and by the wire
   tools): clear it and return. Setting it also cancels any pending move/rectangle.
4. If no move and no rectangle are pending and the mouse is on GUI or outside the window:
   close the overlap list unless the mouse is on it; return.
5. If a placing prefab exists: clear the rectangle start and the selection; return.
6. With no text field focused: **Delete** (§10.4); with Ctrl: **C**, **X**, **V**
   (first match in that order, §10).
7. Hovered entity (§3.2) and overlap list timing (§3.9).
8. Nudging (§4.5).
9. The state machine (§3.4).

### 3.4 State machine (default mode)

States: **idle**, **move pending** (a move start point is set), **rectangle pending**
(a rectangle start point is set). "Released" below means the primary button is up
(state), which is first true on the frame after the physical release.

**Idle**: when the primary button is held, Space and both Alt keys are up, and the mouse
is not on the overlap list:
- if the mouse is on any **selected** entity (hit test, §3.2): move start := mouse;
- rectangle start := mouse (always);
- stop the camera's movement.
So pressing on a selected entity enters *move pending* (with a rectangle start kept as
well); pressing elsewhere enters *rectangle pending*.

**Move pending**: §4.1. When the move outline is drawn past the threshold (§4.1) the
rectangle start is cleared; otherwise it survives the release, and on the next frame the
*rectangle pending* branch completes as a click: a click on a selected entity without
dragging therefore selects just that entity (Ctrl: toggles it, §3.5).

**Rectangle pending**: each frame:
- size = (mouse.x − start.x, start.y − mouse.y); every entity's "included in selection"
  mark is cleared;
- if |size.x| > 16 or |size.y| > 16 (strict): the candidate set = every selectable
  entity whose transformed quad overlaps the rectangle (§3.6), plus grouped-layer
  members (§3.7); all candidates are marked "included";
- else (a click): the candidate set = the hovered entity (or its whole grouped layer,
  §3.7), marked "included"; empty if nothing is hovered;
- when released: apply (§3.5), add wires (§3.8), clear the start and size, clear all
  marks → idle.

The "included" mark tints entities blue while the rectangle is pending (§12.1).

### 3.5 Applying a selection (modifiers)

- **No Ctrl**: the selection := the candidate set (in candidate order); then for each
  candidate add its door companion (§3.8).
- **Ctrl**: for each candidate, toggle: remove it (and its door companion) if selected,
  else add it (and its door companion).
- **Shift** has no selection meaning (Shift changes moves, §4).
- Wires are added afterwards in both cases (§3.8).

### 3.6 Rectangle overlap

The rectangle (normalised) and each entity's **transformed quad** are compared: items use
their rect rotated about its centre by −rotation; structures by −rotation, or +rotation
when flipped on exactly one axis; other entities the plain rect. Two quads overlap if
their axis-aligned bounds overlap strictly (touching edges do not count) and a corner of
one is inside the other or two edges intersect. Uses the stored rect (not the body
position) for items.

### 3.7 Grouped layers

A layer marked **grouped** (layers panel "link" column, part 01) selects as a unit: when
an entity of a grouped layer becomes a candidate (click or rectangle), **every** entity
whose `Layer` equals that layer joins the candidates — including entities that are not
selectable (hidden types, contained items carrying the layer) (derived). With Ctrl the
whole group toggles member by member. An entity whose layer is not known yet registers it
and is treated as grouped (quirk, derived). Moving, copying and deleting then act on the
whole group because it is the selection.

### 3.8 Companions

- **Door ↔ gap**: whenever an entity is added through the selection rules (§3.5, Ctrl+A,
  the overlap list, single selection), a door item also adds its linked gap (refreshing the
  gap first: layer copied from the door, `doors.md` §3.4 step 3), and a gap with a
  connected door adds the door item. Removing (Ctrl toggle) removes the companion too.
  The filtered selection skips door gaps, so they never get an editing HUD or handles.
- **Wires**: after every rectangle/click application, every wire item whose two ends are
  both selected is added. An end that is not connected is resolved to the item whose
  connection panel lists the wire as **hanging** (`wiring.md`); a wire with both ends
  missing is never added. Wires are not removed when their ends are deselected.

### 3.9 Overlap list (several entities under the mouse)

While the mouse is still (squared mouse speed ≤ 10 px²/frame) a timer accumulates the
frame step; at > 1 s, if the mouse is not within 20 px of an existing list, the list is
(re)built from the hover candidates (§3.2 order) and the timer resets. Moving the mouse
resets the timer; leaving the 20-px margin of the list closes it. The list is not rebuilt
while the mouse is on it or when the candidates are unchanged; fewer than 2 candidates →
no list.

Layout: a list box (style `GUIToolTip`) on the canvas, size 180 × (18·n + 5) px (not
GUI-scaled), max height 256, minimum size = its own size plus its vertical padding,
offset to mouse + (15, 15) px at creation. One text block per candidate: 15 px high,
content width, the entity name cut to 140 px in the small font (`gui-layout.md` limit
rule), small font. In wiring mode each entry's tooltip lists the wire's two ends as
`wirelistformat` ("[item] ([pin])"), one per line (part 03/`wiring.md`).

Selecting an entry: with Ctrl (not wiring mode) → toggle that entity (§3.5 rules);
otherwise select only it (clear, then add with companions). The list is updated by the
editor each frame and added to the GUI update list by the screen (part 01).

### 3.10 Select all, select matching, deselect

- **Ctrl+A** (default mode, no text field focused, no move pending): if anything is
  selected → deselect all; else add (with companions) every selectable entity and every
  wire item whose both ends are connected (even though such wires are not selectable).
- **Select matching** (Shift + right-click menu, `Editor.SelectSame`, enabled when there
  are targets, §10.5): add every entity (not yet selected) whose prefab identifier equals
  that of any target. Gaps: only door gaps if a target is a door gap, only non-door gaps
  otherwise. A matching door also adds its linked gap. Added directly (no other
  companions).
- **Select all items in this layer** (context menu layer options): part 01.
- The selection is cleared when entering or leaving the editor, when loading a sub,
  when switching mode, and while placing (§2.1); removed entities leave it (§1.5).

---

## 4. Moving

### 4.1 Mouse move and duplicate

In *move pending* (§3.4), each frame:

- **Container target** (Shift only): the first entity in list order under the mouse that
  is a selectable item with an own inventory, not inside an inventory, is not itself a
  selected item, and can take **any** selected item. Highlighted.
- When released: d = mouse − start. Without Shift, d is truncated to the grid per axis.
  The move happens if |d.x| ≥ 16 or |d.y| ≥ 16, **or Shift is held** (then d is the raw,
  unsnapped vector and even a zero move counts).
  - **Ctrl held → duplicate**: clone the selection (§10.1, selection order); drop failed
    clones; if exactly one clone results, it is a waypoint and the first selected entity
    is a *path* waypoint → link the original to the clone (part 04). The selection := the
    clones; each clone moves by d; store an **add** command for the clones. The
    originals do not move.
  - **Otherwise → move**: remember every selected rect; move each selected entity by d;
    with Shift and a container target, try to put each selected item into the target's
    inventory: success → `DropItem` sound, the item counts as deposited; failure →
    `PickItemFail`. Store a **transform** command (selection, new rects, old rects); if
    anything was deposited also store an **inventory place** command for the deposited
    items. Deposited items leave the selection.
  - Clear the move start → idle (the rectangle start may still be pending, §3.4).

While pending, the moved outlines are previewed (§12.3).

### 4.2 Entities affected by a move

`Move` per type: items also move their body, every component (a door's body and convex
hulls, light sources, containers re-place their contents, trigger bodies…) and find their
hull again (always in the editor). Structures move sections, bodies, convex hulls and
lights. A door's gap does **not** follow its door by itself; it moves because it is a
selection companion (§3.8).

Wires: an item with a connection panel moved in the editor drags the end nodes of its
wires; a selected wire moves all its nodes except ends lying in an unselected connected
item's rect (`wiring.md` §9). Because a wire only moves its nodes while **selected**,
undoing or redoing a move whose wire is no longer selected moves the wire's item but not
its nodes (derived quirk).

### 4.3 Placing into containers by moving

Covered in §4.1 (Shift + drop on a container target). Only one target per release; the
items keep their move (they are moved first, then put into the inventory, which
re-positions them).

### 4.4 Duplicating by other means

There is no duplicate key; Ctrl+D exists only in debug builds (planter debug window,
not reproduced). Copy + paste (§10) is the other way to duplicate.

### 4.5 Nudging with the arrow keys

With no text field focused, every frame (during the selection update):

- Nudge amount per axis: on the frame an arrow key is pressed (edge) → ±1 (Up = +y,
  Down = −y, Left = −x, Right = +x). While any arrow key is held, a delay accumulates the
  fixed frame step (1/60 s per update, independent of real frame time); once it reaches
  0.5 s the amount is the sum of held keys per axis **every frame** (±1 display unit per
  frame). The delay resets when no arrow key is held.
- When the amount becomes non-zero after being zero, the selected rects are remembered;
  every selected entity moves by the amount (truncated, so 1 unit).
- When the amount becomes zero after being non-zero, store a **transform** command
  (current selection, current rects, remembered rects). A held key therefore yields two
  commands: the first single step, then the repeating part (derived).
- With a text field focused the delay is reset and nothing moves.
- Nudging is not snapped to the grid. If the selection changes during a nudge, the
  stored lists differ in length and the command reports the console error
  "Receivers.Count did not match Rects.Count (a vs b)." when executed (derived).

### 4.6 Camera interaction

Pressing (idle) stops the camera's smooth movement; Ctrl disables camera movement keys
(part 01), so Ctrl + arrows only nudge.

---

## 5. Rotating and scaling with the transform widget

There are **no rotate keys** and no rotate handles on entities. Rotation is changed by
the `Rotation` property (part 03; items only if the prefab allows rotating in the editor,
`map-entity-prefabs.md` §4.1; structures likewise) or by this widget.

### 5.1 Toggles and visibility

Two top-panel tick boxes (styles `SubEditorRotateToggle`, `SubEditorScaleToggle`,
tooltips `SubEditor.RotateToggleToolTip` "Edit Rotation", `SubEditor.ScaleToggleToolTip`
"Edit Scale"; placement: part 01) enable the widget; both may be on. Both are reset to off
when the editor is entered. The widget is enabled when the filtered selection is
non-empty and at least one toggle is on; disabling it deselects it.

### 5.2 The widget

- A filled square, side 16 × GUI scale (truncated), colour `GUIStyle.Yellow`
  (`255,255,0`) when idle, `GUIStyle.Blue` while grabbed; outline thickness 1 (3 when
  grabbed, irrelevant for the filled shape). Input area: the square inflated by 20 px on
  each side.
- **Selection centre** C: over the filtered selection without drawable wire items, the
  midpoint of the min and max **draw positions** (not rect bounds) per axis; (0, 0) if
  there is none.
- Position (each draw, unless the game is paused): while grabbed with scaling on → at the
  mouse; otherwise at C(screen) + u × 300 × GUI scale, where u = (1, 0) when idle and the
  unit vector from the grab pivot (screen) to the mouse while grabbed (so in rotate-only
  mode it orbits the pivot at a fixed radius).
- Drawn before it: a line from C (or the pivot while grabbed) to the widget, black width
  7 then red width 3. While grabbed the tooltip (below) is drawn at widget + (8, −8) × GUI
  scale (half the size), white text on black × 0.5.
- Drawn after the world and the character HUD, before the GUI (§12.8).

### 5.3 Grabbing, dragging, releasing

- **Grab**: primary button pressed (edge) with the mouse in the input area (no GUI under
  the mouse). Snapshot, for the selection **plus all items contained in selected items
  (recursively)**, per entity: scale, rotation (structures: their `Rotation` in radians;
  items: their rotation; others 0), draw position, rect, structure texture offset, and per
  item: wire nodes and width, label text scales, light ranges, turret rotation limits.
  Pivot P = the selection centre at grab time. Scale limits: min = 0.01 / max(smallest
  snapshot scale, 0.01), max = 10 / min(largest snapshot scale, 10).
- **While held** (widget held, also when the mouse leaves the input area): "disable
  select" is set every frame (§3.3). Skip the frame if the widget's world position has not
  changed. Otherwise:
  - rotation (if the rotate toggle is on) θ = angle of (mouse − P_screen) in screen
    space (atan2(y, x), y down); unless Shift, rounded to the nearest 5° (π/36, ties to
    even); tooltip line `SubEditor.TransformWidget.Rotation` with the value in degrees,
    format `0.000` in the current culture;
  - scale (if the scale toggle is on) k = |mouse − P_screen| / (300 × GUI scale); unless
    Shift, rounded to the nearest 0.1; clamped to [min, max]; tooltip line
    `SubEditor.TransformWidget.Scale` ("Scale: ×[value]", `0.000`);
  - both lines are joined by a newline when both exist;
  - apply (§5.4) with θ (or none) and k (or none).
- **Release** (primary button up while grabbed): refresh the values shown in the editing
  HUD's editors (without generating property commands), deselect the widget, store the
  **transform-tool** command (§11.3), colour back to yellow.
- Item and generic editing updates (linking, components' editor updates) are skipped
  while the widget is grabbed, and item components draw without their editing overlays.

### 5.4 Applying a transform (also used by redo/undo)

For each snapshotted entity, from its snapshot (θ = 0 and k = 1 restore it; "none" leaves
that aspect untouched):

1. Rotation (only if a rotation is part of the command, and only for items and
   structures whose prefab allows rotating in the editor): new rotation = snapshot
   rotation + θ × s, with s = −1 for structures flipped on exactly one axis, else +1; set
   through the `Rotation` property (degrees; wraps, `submarine-format.md` §2.3). Turret
   rotation limits = snapshot limits + θ in degrees (both ends).
2. Scale (only if part of the command): `Scale` = snapshot scale × k (then clamped by
   the type's setter: structures 0.1–10, items the prefab range); for prefabs resizable
   on an axis, that axis' rect size = snapshot size × k (truncated, ignored if ≤ 0); a
   structure with a resizable axis also gets texture offset = snapshot offset × k. Label
   text scales, light ranges and wire widths are scaled by k from the snapshot.
3. Position: new world position = P + R(−θ)·((snapshot draw position − P) × k), where R
   rotates in Y-up space (so positive θ turns clockwise on screen); move the entity by
   (new − current draw position). Wire nodes: the same transform about P − H, applied to
   the snapshot nodes (which replaces the nodes).

Contained items are part of the snapshot, so they rotate/scale with their container.

---

## 6. Scale and rotation as properties (deltas only)

The property panel (part 03) edits `Scale` (editor range 0.01–10, step 0.1, 3 decimals)
and `Rotation` (step 0.1, 3 decimals, ± buttons, shown only for prefabs that allow
rotation). Setter rules that matter for editing:

- Structure `Scale`: clamped 0.1–10; non-resizable axes become the unscaled default
  size × (scale / prefab scale) (at least 1), anchored at the top-left; stairs rebuild
  their bodies, other structures their sections; light sprite scales follow. The
  structure editing HUD also multiplies the texture offset by (new scale / scale when the
  offset was set) when the scale field changes (part 03).
- Item `Scale`: clamped to the prefab range; non-resizable axes from the default rect ×
  relative scale; the body follows the new centre.
- `Rotation` (degrees): structures wrap to (−180°, 180°] and rebuild sections/stair
  bodies; items ignore writes unless rotation is allowed, wrap to [−180°, 180°), and in
  the editor re-place contained items, light sources, turret light components and trigger
  bodies.

Undo of these goes through property commands (§11.3).

---

## 7. Flipping

### 7.1 Per-entity flip rules

- Base (hulls, gaps, waypoints, linked subs…): toggle the flag. When flipping "relative
  to the sub" (whole-sub flips, not used by the editor's tools) the entity also mirrors
  its position about the sub origin.
- Structure: base flip; the sprite flips if the prefab sprite can flip; stairs swap
  direction and rebuild bodies; structures with a body rebuild sections. Rotation is
  unchanged (the sign is handled when drawing and hit testing).
- Item: base flip (relative only when not inside an inventory); if the prefab cannot flip
  on that axis (and the flip is not forced) the flag is reset to false and nothing else
  happens; otherwise, if rotation is allowed, rotation := −rotation (wrapped to
  [−π, π) for X, to [0, 2π) for Y); the sprite flips if the sprite can flip; every
  component flips (wires: `wiring.md` §7.11; doors, turrets, lights… per their specs);
  contained items are re-placed.
- Stored flags: `flippedx`/`flippedy` (`submarine-format.md` §2.3).

### 7.2 Flipping a selection about its centre (Ctrl+N, Ctrl+M)

Handled by the editor's per-frame entity update (default mode, something selected; it
does **not** check text focus, so it also fires while typing with Ctrl held — derived
quirk):

- **Ctrl+N** (horizontal): x_c = (min world-rect left + max world-rect right) / 2 over the
  selection; for each selected entity (selection order): flip X (not relative to the sub),
  then move by ((x_c − world position x) × 2, 0).
- **Ctrl+M** (vertical): y_c = (min world-rect bottom + max world-rect top) / 2; flip Y, then
  move by (0, (y_c − world position y) × 2).
- Entities that cannot flip are still mirrored in position. Wire moves follow §4.2.
- **Not undoable** (no command is stored).

### 7.3 Mirror buttons (editing HUD)

`MirrorEntityX` / `MirrorEntityY` buttons (tooltips `MirrorEntityXToolTip`,
`MirrorEntityYToolTip`; layout part 03; for items disabled when the prefab cannot flip
on that axis): flip **every selected entity** in place (not relative, no position
change), and the HUD's own entity too if it is not selected. Then the button colour shows
the HUD entity's flag: base colour = green (`GUIStyle.Green`) if flipped else white,
converted to HSV with saturation × 4 and value × 0.8 for the normal and selected colours;
hover colour = value × 1.2 (saturation unchanged). Items also write the rotation back
into the HUD's rotation field (no command results because the value is already current).
Not undoable.

---

## 8. Resize handles

Active for the **primary entity** if its prefab resizes on at least one axis
(structures, resizable items, hulls, gaps). Handles are **updated** whenever anything is
selected (even with several selected) but **drawn** only when exactly one entity is
selected (quirk: with several selected, the primary entity's invisible handles still
react; derived).

- Handle set: x ∈ {−1, +1} if horizontally resizable else {0}; y ∈ {−1, +1} if vertically
  resizable else {0} — corners when both, mid-edges when one.
- Handle position: (x · w/2, y · h/2) rotated by −rotation, mirrored per flipped axis, +
  the entity position, converted to screen.
- Grab distance: 8 × GUI scale px (screen); handle size: 10 × GUI scale px.
- Each frame the primary entity is highlighted. On a primary press (edge) within the grab
  distance of a handle (the last matching handle in x-then-y order wins): clear the
  rectangle and move starts, start resizing in that handle's direction, clear highlights.
- **While resizing** (the selection update does nothing else):
  1. Remember the rect at the start (R0) once.
  2. Map the mouse into the entity's unrotated frame: mirror about R0's centre per flipped
     axis, then rotate about it by +rotation (the inverse of the entity transform).
  3. Unless Shift: grid-round it.
  4. Per direction (R0 = x, top y, w, h): right handle: x_m ≥ R0.x + 16, width = x_m − R0.x;
     left handle: x_m ≤ R0.right − 16, width = round(R0.right − x_m), x = round(x_m);
     bottom handle (y = −1): y_m ≤ R0.y − 16, height = R0.y − y_m; top handle (y = +1):
     y_m ≥ R0.bottom + 16, height = y_m − R0.bottom, top = y_m. (Rounding ties to even.)
  5. Re-centre for rotation/flips: the new rect keeps its size, and its centre becomes the
     new local centre mapped through the entity's transform about R0's centre (rotate by
     −rotation, then mirror). With no rotation and no flip this is the plain rect.
  6. Truncate to integers; set the rect if any component changed (structures rebuild
     sections).
  7. When the primary button is no longer held: stop; fire the "resized" notification
     (hulls/gaps react, part 04); store a **transform** command (resized = true, one
     entity, new rect, R0); structures update their light sources to the new rect; forget
     R0.
- Minimum size while dragging: 16 on the dragged axis. Undo restores R0 exactly.

---

## 9. Snap to grid

A frame with one button, visible when something is selected, not in wiring mode and no
circuit box is open (layout: an `InnerFrame` below the top panel, part 01 places it;
button text `subeditor.snaptogrid`, fallback `spriteeditor.snaptogrid`, "Snap to Grid").
Clicking it:

1. For every selected **item without a wire component** and every selected
   **structure** (other types are ignored): offset = (centre of the grid cell containing
   the entity's position) − position, per axis ((⌊p/16⌋ + 0.5)·16 − p); move by the offset
   (truncated, §1.1). The position is the rect centre (the body position for items with a
   body). A door's linked gap is then moved so its position equals the door's.
2. For every selected wire item: each node, converted to world (+ H), is moved to the
   centre of its grid cell.

So entities are centred on cells, not aligned to grid lines (an even-sized entity ends
half a cell off the grid; matches original). **Not undoable.**

---

## 10. Copy, cut, paste, delete, context menu

### 10.1 Cloning a group

Used by copy, paste, duplicate and commands. Given an ordered list L:

1. Clone each entity in order (items: all saved properties, then all components' saved
   properties in property-name order, required-item identifiers, flips, then rotation
   restored, components' loaded hooks, then **contained items cloned recursively** and
   put into the clone's matching container, then component-specific clone steps — circuit
   boxes copy their internal state with the contained-item mapping; structures: saved
   properties and flips). A failing clone logs "Cloning entity "<name>" failed." and the
   group stops there (the clones made so far are returned).
2. Links: for each original, links to other members of L are recreated between the
   clones (links leaving L are dropped).
3. Doors refresh their linked gap: the cloned gap if the gap was in L, else a **new gap**
   is created (`doors.md` §3.4).
4. Wires (clone of a wire item): copy the nodes; for each end: if the original end is
   unconnected, find the member of L whose connection panel lists the original as
   hanging and register the clone as hanging there (body disabled, inactive); if the end
   is connected to a member of L, connect the clone to the matching connection (by
   connection index) of that member's clone, without adding a node. Errors (connected
   item missing, connection not found) log a console error and skip that end.
5. A cloned wire whose original had any connection but whose clone ends up with a
   missing end, that is not on a docking-port item and is not hanging from a cloned
   panel, is **removed** from the clones (so wires are copied only together with both
   ends or their hanging panel).

### 10.2 Copy (Ctrl+C, context menu "Copy to clipboard")

Despite the menu text (`editor.copytoclipboard`), copying does **not** use the system
clipboard. The clipboard is an in-memory list: clone the given list (§10.1) and detach
every entity created during the cloning (clones and their contents, new door gaps),
keeping links and contents. The clipboard list = the clones from step 1–5 (contained
items are inside them). Empty input → nothing. Ctrl+C copies the selection (selection
order); the context menu copies its targets (§10.5). The clipboard is cleared when the
editor is left (static references cleanup).

### 10.3 Paste (Ctrl+V, context menu "Paste")

With a non-empty clipboard, at the mouse world position W:

1. Clone the clipboard list (§10.1). The pasted set = **every entity that is new in the
   entity list** (clones, their contents, new door gaps).
2. Centre: the average world position of the pasted entities that are not wire items
   (all of them if there are only wires), grid-floored. Offset = grid-floor(W − centre).
3. The selection := the pasted set; each moves by the offset and its submarine is set to
   the main sub; then every pasted container re-places its contents.
4. Store an **add** command for the pasted set **without inventory handling** (contents
   are already in the set).
5. Rebuild the layer list from the entities (part 01).

The clipboard is unchanged, so pasting repeatedly makes more copies.

### 10.4 Delete and cut

- **Delete** key (no text field focused, something selected): store a **delete** command
  for the selection, then remove every selected entity that is not removed yet; clear the
  selection. Context menu "Delete" (`delete`) does the same for its targets.
- **Cut** (Ctrl+X, context menu `editor.cut`): copy (§10.2), store a delete command,
  remove the entities. Empty → nothing.
- What a removal also removes (editor rules): contained items (containers delete their
  contents in the editor instead of dropping them); a door's linked gap; wires that would
  be left connected to nothing (removed, not dropped; `wiring.md` §7.8, §9); wires
  connected elsewhere are disconnected from the removed item. Links to the removed entity
  are dropped from the other entities.
- Undo caveat (derived): the delete command snapshots only its receivers (and their
  contents). A wire that was not selected but was removed or disconnected by the removal
  is **not** restored by undo; select wires with their items (rectangle selection does
  this, §3.8) to keep them.

### 10.5 Context menu (right click, default mode, no placing prefab, no item opened)

Targets: if any highlighted entity is **not** selected → all highlighted entities; else
the selection. Created only if no context menu is open. Right-clicking the entity
filter box clears the filter instead (part 01). Layout and behaviour of the menu:
`gui-layout.md` §10.12.

Normal menu (in order; owner of the action in brackets):

| Text key | Enabled | Action |
|---|---|---|
| `label.openlabel` "Open" | exactly one item target that has a planter, or a component that is not a connection panel, not repairable, not a hidden-inventory container, and has an interface | open it (part 03) |
| `editor.cut` | targets | cut targets (§10.4) |
| `editor.copytoclipboard` | targets | copy targets (§10.2) |
| `editor.paste` | clipboard not empty | paste at the mouse (§10.3) |
| `delete` | targets | delete targets (§10.4) |
| (empty separator, disabled) | — | — |
| `editor.layer.movetoactivelayer` | a layer is active | part 01 |
| `editor.layer.removefromlayer` | any target has a layer | part 01 |
| `editor.layeroptions` (sub-menu) | targets | part 01 |
| hint: `editortip.shiftforextraoptions` ([button] = the secondary mouse label) + newline + `editortip.altforruler` | disabled | — |

Shift + right click menu: `SubEditor.EditBackgroundColor`, `SubEditor.ToggleTransparency`,
`SubEditor.ToggleGrid` (part 01), `SubEditor.PasteAssembly` (§10.6),
`Editor.SelectSame` (§3.10), `SubEditor.AddImage`, `SubEditor.ToggleImageEditing`
(part 01).

Layer moves from this menu are not undoable (part 01).

### 10.6 Paste item assembly (Shift menu)

Reads the **system clipboard** as text at the mouse world position:

- Empty or whitespace → console error "Unable to paste assembly: Clipboard content is
  empty." and stop.
- Not parseable as XML → "Unable to paste assembly: Clipboard content is not valid XML."
- Otherwise instance the root element as an assembly into the main sub at the mouse
  (ids §1.3, each entity moved by the position, wire nodes moved by position − H, a wire
  item still farther than |H|/2 from H is moved by the position once more, then the
  map-loaded steps; part 03 owns assembly instancing). The selection := the new entities
  (with companions). An exception → "Unable to paste assembly: Failed to load items."
  with the exception. Nothing created → stop.
- Store an **add** command without inventory handling.

---

## 11. Undo and redo

### 11.1 Buffer

- A list of commands and an index (number of applied commands).
- **Store**: drop every command after the index (they are discarded without cleanup in
  the original; Abyssal may clean them up), append, index += 1. If the list is longer
  than clamp(`subeditorundobuffer`, 1, 10240) (default 32, `settings.md` §5): clean up and
  drop the **first** command, index := list length. Refresh the history panel. For
  add/delete commands also run the "entity added or deleted" step (§2.6).
- **Undo n**: up to n times, if index > 0: index −= 1, un-execute that command. Refresh.
- **Redo n**: up to n times, if index < length: execute the command at index, index += 1.
  Refresh.
- **Clear**: drop any pending property change (not committed), clean up every command,
  empty the list, index 0, refresh. Happens when leaving the editor, loading a sub and
  switching mode (default ↔ wiring).
- Undo/redo keys work only in default mode (§Keyboard). In wiring mode the history panel
  shows the black overlay with `editor.undounavailable` (orange, sub-heading font, part
  01) and nothing is recorded (the buffer is cleared on the switch).
- Selection, camera and UI state are not part of commands.

### 11.2 History panel data (panel UI: part 01)

Rebuilt after every change: one entry per command, **newest at the top**, then
`undo.beginning` ("Beginning", tooltip `undo.beginningtooltip`) at the bottom. Entry text
= the command description (cut to the list width in the small font), tooltip = the full
description; the entry whose position equals the index (the current state; "Beginning"
when the index is 0) is green. Selecting the entry of the command at list position i
(0-based) brings the index to i + 1 (redo i + 1 − index times or undo index − i − 1
times); "Beginning" undoes everything. The list plays its select sound and is
deselected again the next frame.

### 11.3 Command types

| Command | Stores | Execute (redo) | Un-execute (undo) | Description key (placeholders) |
|---|---|---|---|---|
| **Transform** | entities, new rects, old rects, "resized" flag | for each entity (replacement-resolved): move by (rect location − current location), then set the rect | same with old rects | resized: `Undo.ResizedItem` ([item] = first entity's name, "Resized [item]"); else n > 1: `Undo.MovedItemsMultiple` ([count]), else `Undo.MovedItem` ([item]) |
| **Add/delete** | receivers, a "was deleted" flag, a detached snapshot of the receivers (§11.4), their parent inventory slots, a nested add/delete command for their contents, circuit box states | add: recreate from snapshot; delete: remove | add: remove; delete: recreate | deleted: n > 1 `Undo.RemovedItemsMultiple` ([count]) else `Undo.RemovedItem` ([item], "null" if none); added: `Undo.AddedItemsMultiple` / `Undo.AddedItem` |
| **Inventory place** | inventory, (slot, item) pairs, "dropped" flag | not dropped: put each item into the inventory at its slot (no swap, no combine, no network event); dropped: drop each item | the opposite | dropped: `Undo.DroppedItem` ([item] = first); else n > 1: `Undo.ContainedItemsMultiple` ([count], [container] = owner item name or "[ERROR]"), else `Undo.ContainedItem` ([item], [container]) |
| **Inventory move** | old inventory, new inventory, item, old slot, new slot | put the item into the new inventory at the new slot (swap allowed) | put it back into the old inventory at the old slot | `Undo.MovedItem` ([item]) |
| **Property** | receivers (entities or item components), property name, new value, old values grouped by value | set the new value on each receiver | set each receiver's own old value | n > 1: `Undo.ChangedPropertyMultiple` ([property], [count], [value]); else `Undo.ChangedProperty` ([property], [item], [value]) |
| **Transform tool** | per-entity snapshot (§5.3), pivot, rotation (optional), scale (optional), scale limits | apply θ, k (§5.4) | apply 0, 1 | n > 1: `Undo.ChangedTransformMultiple` ([amount]), else `Undo.ChangedTransform` ([item]) |

[value] formatting: floats with one decimal (invariant culture), vectors "(x, y)" with
zero decimals, 3/4-vectors "(…)" with one decimal each, points "x,y", colours
"r,g,b,a", rectangles "x,y,w,h", anything else its plain text form (booleans
`True`/`False`). [property] is the property's name as defined (e.g. `Scale`).

Property command details: after setting a value, if the editing HUD shows that receiver
(or the receiver's item), its field is updated without generating a new command.
Receivers are resolved through replacements (components too).

### 11.4 Add/delete command in detail

**On creation** (before the caller removes anything for a delete):

1. For each receiver inside an inventory, remember (slot index, item) → inventory.
2. Snapshot: clone the receivers as a group (§10.1).
3. For every receiver item: save each circuit box's state to XML (in order); collect all
   not-removed items in its container inventories.
4. If contents were collected and inventory handling is on: create a nested add/delete
   command for them with the same flag (recursively); for a delete, remove them now.
5. Detach every snapshot clone and delete the contents of their container inventories
   (contents are restored by the nested command instead).
6. On an unexpected error: the command becomes empty and logs "Could not store object".

**Recreate** (undo of delete, redo of add):

1. Clone the snapshot as a group (§10.1); pair clone i with receiver i (up to the shorter
   length).
2. For item pairs: each component of the old item (resolved) gets the component at the
   same index of the clone as replacement; container inventories likewise; then the old
   entity gets the clone as replacement.
3. Put each item clone back into every remembered inventory slot of its receiver (no
   swap/combine, no network event).
4. Set every clone's submarine to the main sub.
5. Run the nested command the same way (its inventories resolve to the recreated
   containers).
6. Load the saved circuit box states into the recreated items' circuit boxes in order;
   if the index runs out: "Unable to restore wiring in circuit box, index out of range."

**Remove** (undo of add, redo of delete): remove each receiver's replacement-resolved
entity that is not removed; then the nested command (contents already removed by their
container are skipped).

**Cleanup** (command dropped from the buffer): fully remove the snapshot clones, clear
everything, clean up nested commands.

### 11.5 Merging

- **Property commands** (part 03 triggers them): a change is kept pending for up to 1 s.
  A new change of the **same property** with the **same receiver count** merges the
  pending one into it if the receiver lists are equal in order (the new command keeps
  the pending command's old values, so it undoes to the state before the first change);
  if the lists differ, or the property/count differs, the pending command is stored
  first. The pending command is stored when 1 s passes without a change or when the
  editing HUD disappears (checked every frame). Undo/redo keys do not commit a pending
  change first (derived: pressing Ctrl+Z within 1 s undoes the previous command; the
  pending change is stored later and truncates the redo branch).
- **Bulk buffer** (inventory slot painting, part 03 triggers): single add commands (slot
  placement, §2.5) or single delete commands (Ctrl + click/drag on inventory slots) are
  collected under an "add" or "remove" group. Switching to the other group first commits
  the buffer. When the primary button is up and the buffer is in use, commit: the first
  command becomes the master and every later one is merged into it (receivers, snapshot
  clones, nested commands and inventory slots appended; circuit box states of merged
  commands are **not** carried over — derived quirk), then the master is stored.
- Nothing else merges: every move, resize, placement, paste, duplicate and delete is its
  own command.

### 11.6 Who stores which command

| Action | Command |
|---|---|
| Place structure / item (§2.3, §2.4), item into opened container with Shift (§2.5), assembly placement (part 03), paste assembly (§10.6), hull/gap/waypoint creation (part 04) | add |
| Slot painting with a dragged prefab (§2.5) | add (bulk) |
| Ctrl + click/drag on inventory slots (part 03) | delete (bulk) |
| Double-click (quick use) on an item in an inventory in the editor (part 03) | delete (single) |
| Delete key, context menu delete, cut | delete |
| Paste, duplicate (Ctrl + drag) | add |
| Mouse move, nudge, resize handle | transform |
| Shift + move onto a container | transform, then inventory place |
| Dragging an item out of an inventory into the world (part 03) | inventory place (dropped) |
| Moving an item between inventory slots (part 03) | inventory move (one per moved item) |
| Property panel edits, colour picker, turret rotation-limit widgets (part 03) | property |
| Transform widget release | transform tool |

**Not undoable**: Ctrl+N/M and mirror buttons (flips), snap to grid, linking (Space +
click), layer assignment/moves and layer operations, "Reset to prefab", sprite reload,
selection changes, everything in wiring mode (wire nodes, rewiring), automatic hull/
waypoint generation unless part 04 says otherwise, opening/closing items, camera.

---

## 12. Overlays

All world overlays are drawn in the front batch of the editor frame
(`map-entity-prefabs.md` §5.4 step 5): placement preview (§2.7), then the selection
overlay (§12.3–12.4), then the grid. Entity-drawn overlays (§12.1–12.2, §12.5–12.7) are
drawn by the entities themselves in their editor draw. Screen-space overlays (§12.6, §12.8)
come after the world.

### 12.1 Entity colours in the editor

| Entity | Rule (first match) |
|---|---|
| Structure | "included in selection" (§3.4) → `GUIStyle.Blue`; highlighted → `GUIStyle.Orange` × max(sprite colour alpha / 255, 0.1); else its sprite colour. Then × 0.5 if hidden in game. A **selected** structure uses its plain sprite colour (no orange) |
| Item | override colour if any; "included" → `GUIStyle.Blue`; highlighted (and item highlights not disabled by the `toggleitemhighlights` console command) → `GUIStyle.Orange` × max(alpha, 0.1); else its sprite colour (or contained colour). × 0.5 if hidden in game |

Wiring-mode transparency (× 0.15) belongs to part 01/`wiring.md`.

### 12.2 Selection rectangles drawn by entities

- **Structure**, selected: a white rotated rectangle around the **body** (body centre and
  size, body rotation, §3.2), thickness max(1, ⌊2 / zoom⌋).
- **Item**, selected or highlighted, with no body or an enabled body: a white rectangle
  around the rect at the draw position, rotated by the item rotation; position floored
  and size ceiled to cover the fractional part; thickness max(2 / zoom, 1). Then each
  prefab trigger rectangle (`<trigger>` children, transformed by scale and flips) in
  `GUIStyle.Green`, thickness ⌊max(1.5 / zoom, 1)⌋.
- Hull/gap/waypoint rectangles: part 04.

### 12.3 Move preview (while a move is pending)

Not drawn while the mouse is on the editor's GUI (entity menu, entity count panel,
editing HUD, top panel). d = mouse − start (y flipped to screen), truncated to the grid
unless Shift. If |d.x| ≥ 16 or |d.y| ≥ 16 or Shift: clear the rectangle start (§3.4) and
for each selected entity:

- disabled-body wire items: the wire drawn offset by d (no rectangle);
- waypoints: the waypoint icon at its position + d (part 04 draw), no rectangle;
- linked subs: their outline drawn at position + d with alpha 0.5, then continue below;
- otherwise (and linked subs): the prefab's preview drawn into the entity's world rect
  moved by d — structures: tiled main sprite at 0.8 colour with the entity's scale,
  rotation (negated if the sprite has exactly one flip in its own effects) and flips
  (only on axes the sprite may flip); items: sprite at 0.8 colour, scale, rotation,
  flips (resizable items tiled); generic: a white rectangle — then a white rotated
  rectangle of the world rect at the moved centre, rotation = the entity's rotation
  (structures: negated when flipped on exactly one axis), thickness max(3 / zoom, 2).

### 12.4 Rectangle selection

While a rectangle is pending (and the mouse is not on the editor's GUI): a filled
rectangle in `GUIStyle.Blue` × 0.1 from the start corner with the current size, and its
four edges in `GUIStyle.Blue`, thickness max(2, 2 / zoom), the vertical edges shortened
by half the thickness at both ends so corners do not overlap.

### 12.5 Links

Every structure and every item (items only if their body is absent or enabled) draws its
links when editing, if links are shown (show-entities "Links" toggle `ShowLinks`, part 01)
and the HUD is not disabled: for each linked entity a line between the two world
positions, first width 3 in colour × 0.25, then width 1 in colour. Colour × 0.5 of: red
(`GUIStyle.Red`) if the link is not allowed by the prefabs' allowed links; light green
(`144,238,144`) if allowed; purple (`128,0,128`) if allowed and either side is an item
displayed side by side when linked. Linking itself: part 03.

### 12.6 Resize handles (screen space)

For the single selected resizable entity (§8): filled squares of 10 × GUI scale px
centred on each handle, white × 1.0 when the mouse is within the grab distance else
× 0.6. When hovering a handle with the button not held the cursor becomes the hand
cursor.

### 12.7 Component overlays in the editor

Drawn by item components with the editing flag (suppressed while the transform widget is
grabbed). Listed so the renderer has the hooks; exact rules live with the components:

| Component | Overlay |
|---|---|
| Wifi component (selected) | cyan × 0.5 cross (width 2) and 32-sided circle (thickness 3) of the range |
| Motion sensor (selected) | cyan × 0.5 outline of the detection area (thickness 2) at the transformed detect offset |
| Engine (propeller damage enabled) | red 16-sided circle of the damage range × scale at the propeller position, thickness 2 |
| Entity spawner | red outline of the spawn area (rectangle thickness 4 or 32-sided circle thickness 4), plus the max-amount padding outline thickness 2 |
| Trigger component | debug outline of its physics body in light grey × 0.7 |
| Turret (selected) | rotation-limit sector and two draggable widgets (property commands) — part 03 |
| Electrical discharger (selected, Space held) | its electricity preview — part 03 |
| Item label | re-lays out its text when scale or rect changed |

### 12.8 Screen-space order

After the world (and the light map if editor lighting is on): the dummy character's
HUD/inventory when drawn, resize handles (§12.6), the transform widget (§5.2) if enabled,
then the GUI (overlap list, context menu, panels), then the ruler (part 01). The dragged
prefab cursor icon (§2.5) is drawn by the GUI pass before the cursor.

---

## Keyboard and mouse

"No text focus" = no GUI element has keyboard focus. All rows are default mode unless
stated.

| Input | Condition | Effect |
|---|---|---|
| Left press/hold on a selected entity | idle, no Space/Alt | start a move (§4.1) |
| Left press/hold elsewhere | idle, no Space/Alt | start rectangle/click selection (§3.4) |
| Left release after drag ≥ 16 (or Shift) | move pending | move selection (snapped unless Shift) |
| Ctrl at release | move pending | duplicate instead of move |
| Shift at release over a container | move pending | move unsnapped and put selected items into it |
| Left release (click or rectangle) | rectangle pending | replace selection |
| Ctrl at release | rectangle pending | toggle candidates |
| Left press on a resize handle | primary entity resizable | resize (§8); Shift = no grid rounding |
| Left press on the transform widget | widget enabled | rotate/scale (§5); Shift = no snapping |
| Mouse still > 1 s over overlapping entities | — | overlap list (§3.9); Ctrl + pick toggles |
| Right click | placing prefab | cancel placement |
| Right click | no placing prefab, no item opened | context menu (§10.5); Shift = extra menu; on the filter box: clear filter |
| Left click / drag on inventory slots | dragged prefab, Ctrl up | place copies (§2.5) |
| Shift + click in the entity menu | item opened | put the item/assembly into it (§2.5) |
| Shift at placement release | structure / generic prefab | keep the prefab selected |
| Shift + click placing an item | container under the mouse | put the new item into it |
| Delete | no text focus, selection | delete selection |
| Ctrl+C / Ctrl+X / Ctrl+V | no text focus | copy / cut / paste at mouse (first match only) |
| Ctrl+A | no text focus, no move pending | select all / deselect all |
| Ctrl+N / Ctrl+M | selection (text focus not checked) | flip selection horizontally / vertically about its centre |
| Arrow keys | no text focus, selection | nudge 1 unit; after 0.5 s hold, 1 unit per frame |
| Ctrl+Z | no text focus (or focus on a direct child of the editing HUD), not wiring mode | undo 1 |
| Ctrl+Shift+Z, Ctrl+Y | same | redo 1 (Ctrl+Y and Ctrl+Shift+Z in one frame redo twice) |
| Click a history entry | — | jump to that state (§11.2) |
| Space + click, Alt, F, Tab, Ctrl+S, Ctrl+1/2, Escape, E (use) | — | part 01/03 |

On macOS the original uses the Command keys for "Ctrl" (all rows).

## Sounds

| Sound (`guisound` type) | When |
|---|---|
| `PickItem` | prefab chosen in the entity menu (no item opened, §2.1); item placed with Shift into a container (§2.4); Shift + click into an opened item succeeded; dragged prefab picked up; slot placement click succeeded (§2.5) |
| `PickItemFail` | Shift + click into an opened item failed; slot placement click created nothing; Shift-move into a container refused an item (§4.1) |
| `DropItem` | Shift-move put an item into a container (§4.1) |
| list select sound | selecting an undo history entry (part 01) |

Placing in the world (without Shift), moving, resizing, flipping, deleting, copy/paste
and undo/redo play no UI sound. Inventory insertions done by these tools go through the
inventory rules (`inventory.md`); any sound they play there is not added by the editor.

## Abyssal notes

- **Threading**: the client thread owns the editor GUI and input; the World is owned by
  the simulation thread (`docs/ARCHITECTURE.md` §3). Editing operations (place, move,
  clone, remove, transform, undo/redo) should be sent as editor commands to the
  simulation thread and applied there in order within one tick; the hover/selection
  state can live on the client using snapshot data (rects, depths, quads). The undo
  buffer is client-side but its recreate/remove steps run on the simulation thread.
- **Replacement chains**: use a stable editor handle per logical entity (mapping to the
  current ECS entity) instead of object replacement links; behaviour must be the same
  (commands always act on the current incarnation).
- **Ids**: reproduce §1.3 (first free from the sub offset; detached copies hold no id),
  so a sub saved after editing has the same ids as the original would write (Decision 1).
- **Selection order**: implement §1.5 (LIFO slot reuse) explicitly; Rust's ordered sets do
  not do this.
- **Rounding**: grid-round, the 5°/0.1 snapping and the resize `round` use ties-to-even
  (`f32::round_ties_even`); the `mod 16` remainder is the truncated remainder (Rust `%`).
- **Clipboard**: copy/paste of entities stays in memory (as the original). Paste assembly
  reads the system clipboard through `arboard` (already a dependency of the binary crate).
- **Never write into the game install** (AGENTS.md §5): nothing here writes files.
- **Debug-only** behaviour (Ctrl+D planter window) is not reproduced.

## Test plan

Unit tests (hand-written fixtures, no install):

1. Grid helpers: grid-floor/round/truncate incl. negatives and ties (−8, 8, 24 → round to
   even multiples), sub remainder.
2. Entity list insertion order (§1.2) with fixture prefabs: same prefab, same texture,
   walls by depth.
3. Hovered entity (§3.2): overlapping sprite-less + sprites with equal and different
   depths; item rotation hit test; structure body offset/rotation; stairs 40-px rule.
4. Selection state machine (§3.4–3.5) driven by scripted input frames: click, rectangle
   below/above 16, Ctrl toggle, click on a selected entity without drag (reduces the
   selection one frame later), release-is-state semantics.
5. Companions: door ↔ gap add/remove; wire auto-add with a hanging end; grouped layer
   incl. unknown layer quirk.
6. Selection order (§1.5): add/remove/add sequences give the expected primary entity.
7. Move: snapped vs Shift, threshold 16, duplicate with Ctrl (clones selected, originals
   unmoved, add command), Shift drop into container (transform + inventory place).
8. Nudge timing: key hit, 0.5 s hold at 1/60 steps, two commands for a long hold.
9. Clone group (§10.1): links inside/outside the group, door gap creation, wire ends
   (connected, hanging, orphan removal, docking-port exception).
10. Copy/paste: centre excluding wires, grid offsets, selection = pasted set, add command
    without inventory handling, repeated paste.
11. Delete/cut: contents and door gap removed; free wires removed; undo restores receivers
    with contents and inventory slots, new ids (§1.3).
12. Undo buffer: store truncates redo branch; overflow at clamp(setting) drops the first;
    history jump arithmetic (§11.2); clear on mode switch.
13. Property merging (1 s window, same property and count, equal receiver order) and bulk
    buffer merging/commit on button up, group switch commit.
14. Transform tool: rotation sign for structures flipped on one axis, scale limits, wire
    node transform about P − H, undo restores exactly.
15. Resize handles: each direction, min 16, grid rounding, rotated and flipped entity keeps
    the opposite edge fixed (§8 step 5); undo restores R0.
16. Flips: Ctrl+N/M centre maths incl. unflippable items; item rotation negation and wrap
    ranges.
17. Snap to grid: centring rule, ignored types, door gap follows, wire nodes.
18. Undo descriptions: every key and placeholder, value formatting (§11.3).

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`):

- Load Humpback into the editor model, select all, copy, paste at a fixed point: entity
  count doubles exactly; every pasted wire connects to pasted items; ids follow §1.3.
- Delete then undo a container with contents (e.g. a cabinet): contents restored into the
  same slots.
- Every vanilla prefab placed once via §2.3/§2.4 rules: no panics, sizes as expected.

Screenshot parity (1920×1080, GUI scale 1): one selected structure with handles; an item
highlighted orange; a rectangle selection in progress with blue-tinted entities; a
pending move outline; the transform widget grabbed with both tooltips; the overlap list.

## UNVERIFIED

1. §3.4 click on a selected entity reduces the selection to it: in the original select
   three items, click one of them without moving; expect only that one selected.
2. §1.3 undo of delete gives new ids: delete an item, undo, save, and compare its `ID` in
   the saved file with the original id (expect the first free id at that moment).
3. §4.5 two commands for a long arrow hold: hold Right for 2 s with an item selected and
   look at the undo history (expect two "Moved" entries).
4. §8 invisible handles with several selected: select a wall plus another item, press on
   where the wall's handle would be; expect the wall to resize.
5. §7.2 Ctrl+N while typing in a property text field with something selected flips the
   selection: type in a field, press Ctrl+N.
6. §11.5 Ctrl+Z within 1 s of a property change undoes the previous command: change a
   property, immediately press Ctrl+Z, check the history.
7. §10.4 undo after deleting a single item does not restore its wires: delete a wired
   junction box by click-selection, undo; expect the wires gone or disconnected.
8. §3.9 overlap list sizes are not GUI-scaled: at GUI scale ≠ 1 the list stays 180 px wide.
9. §12.7 component overlays: compare a selected wifi component, motion sensor, engine and
   entity spawner with screenshots.
10. §2.6 duplicates move into the active layer: with a layer active, Ctrl-drag an entity of
    another layer; check the clone's layer.

## Decisions for the user

1. **Ids after undo/redo.** (a) Reproduce the original: recreated entities get new
   first-free ids (§1.3). (b) Keep their old ids when free. Recommended: **(a)**, so saved
   files match the original's output byte for byte in parity tests; ids are compacted on
   load anyway, so neither breaks compatibility.
2. **Actions the original does not record in the undo history** (flips, snap to grid,
   layer moves, linking). (a) Keep them non-undoable (parity). (b) Make them undoable in
   Abyssal (extra command types; history entries the original never shows). Recommended:
   **(a)** for parity; revisit after the editor works.
3. **Known quirks** (Ctrl+N/M while typing, invisible handles with several selected,
   wires not restored by undo, bulk merge dropping circuit box states). (a) Reproduce.
   (b) Fix in Abyssal. Recommended: **(a)** except that (b) is reasonable for losing
   circuit box state on redo of bulk placement, which only loses data.

## Findings for other specs

Items for specs outside `sub-editor/` applied 2026-12-21 (status per item: `README.md` §8).
Items addressed to other parts of this spec were not part of that pass.

- `submarine-format.md` lists the map-entity list insertion routine in its Sources but
  does not specify the order; §1.2 here specifies it. It affects hit testing and draw
  batching, so `submarine-format.md` §5 or `map-entity-prefabs.md` §5 should link here or
  copy the rule.
- `map-entity-prefabs.md` §4.1 says "if false, the `Rotation` property ignores writes"
  for `allowrotatingineditor`; correct, but item rotation wraps to [−π, π) while
  structures wrap to (−π, π] (`submarine-format.md` §2.3 says "(−180°, 180°]" for all);
  items flipped vertically wrap the negated rotation to [0, 2π) (§7.1). Worth noting in
  `submarine-format.md` §2.3.
- Part 01 should own: the snap-to-grid frame's exact layout (`InnerFrame`, relative size
  0.08 × 0.5 of the top panel, min 250 × 80 × GUI scale, anchored bottom-left with pivot
  top-left, offset (10 × GUI scale, −(assembly frame height + entity count panel height +
  10 × GUI scale)); button 0.9 × 0.8 centred, horizontal auto-scale), the rotate/scale
  toggles, the show-entities "Links" toggle, the layers context sub-menu, the undo panel
  frame and the history list's select sound.
- Part 03 should own: turret rotation-limit widgets (they store property commands),
  the electrical discharger preview, inventory slot editing commands (§11.6 rows), and
  the assembly placement preview.
- Part 04 should cover: hull/gap "resized" reactions, waypoint duplicate linking (§4.1),
  and hull/gap/waypoint selectability toggles.

## Ledger notes (applied 2026-12-21)

- `ledger/map.toml`:
  - `C/Map/MapEntity.cs` → `studying`; "Sub editor: selection state machine, hover and
    overlap list, moving/duplicating, nudging, resize handles, multi-flip, copy/cut/paste,
    overlays, links. (spec: docs/specs/sub-editor/02-entity-editing.md §3–4, §7–8, §10,
    §12)".
  - `S/Map/MapEntity.cs` → `studying`; "Sub editor: entity list order, group clone with
    links and wires, detach/remove, flips, highlight set. (spec:
    docs/specs/sub-editor/02-entity-editing.md §1.2, §1.6, §7.1, §10.1)".
  - `C/Map/MapEntityPrefab.cs`, `S/Map/MapEntityPrefab.cs` → `studying`; "Sub editor:
    placing prefab, generic placement and previews. (spec:
    docs/specs/sub-editor/02-entity-editing.md §2.2, §2.7)".
  - `C/Map/StructurePrefab.cs` → `studying`; "Sub editor: structure placement and preview.
    (spec: docs/specs/sub-editor/02-entity-editing.md §2.3, §2.7, §12.3)".
  - `C/Map/Structure.cs`, `S/Map/Structure.cs` → `studying`; "Sub editor: selectability,
    hit test, editor colours and body rectangle, mirror buttons, scale/rotation setters,
    flips, clone. (spec: docs/specs/sub-editor/02-entity-editing.md §3.1–3.2, §6–7,
    §12.1–12.2)".
  - `C/Map/ItemAssemblyPrefab.cs`, `S/Map/ItemAssemblyPrefab.cs` → `studying`; "Sub editor:
    paste of assembly XML, id block. (spec: docs/specs/sub-editor/02-entity-editing.md
    §1.3, §10.6)".
  - `S/Map/CoreEntityPrefab.cs` → add "Sub editor: core prefabs use generic placement.
    (spec: docs/specs/sub-editor/02-entity-editing.md §2.2)".
  - `S/Map/Entity.cs` → add "Sub editor: ids of editor-created entities. (spec:
    docs/specs/sub-editor/02-entity-editing.md §1.3)".
  - `S/Map/Submarine.cs` → add "Sub editor: grid snapping helpers. (spec:
    docs/specs/sub-editor/02-entity-editing.md §1.1)".
- `ledger/root.toml`:
  - `C/SubEditorCommands.cs` → `studying`; "Sub editor: transform, add/delete, inventory
    place/move, property, transform-tool commands. (spec:
    docs/specs/sub-editor/02-entity-editing.md §11)".
  - `C/PlayerInput.cs` → add "Sub editor: released = state, clicked = edge. (spec:
    docs/specs/sub-editor/02-entity-editing.md §3.4)".
- `ledger/screens.toml`: `C/Screens/SubEditorScreen.cs` → keep status; add "Sub editor:
  transform widget, snap to grid, paste assembly, context menu targets, prefab selection,
  previously used, undo buffer, bulk buffer, layer assignment of new entities. (spec:
  docs/specs/sub-editor/02-entity-editing.md §2, §5, §9–11)".
- `ledger/gui.toml`: `C/GUI/Widget.cs` → `studying`; "Sub editor: widget input/draw for the
  transform widget. (spec: docs/specs/sub-editor/02-entity-editing.md §5.2–5.3)";
  `C/GUI/GUI.cs` → add "Sub editor: dragged prefab cursor icon. (spec:
  docs/specs/sub-editor/02-entity-editing.md §2.5)".
- `ledger/items.toml`:
  - `C/Items/Item.cs`, `S/Items/Item.cs` → `studying`; "Sub editor: selectability, hit
    test, editor colours, selection/trigger rectangles, mirror buttons, rotation/scale
    setters, flips, clone, move, editor removal. (spec:
    docs/specs/sub-editor/02-entity-editing.md §3, §6–7, §10.1, §12)".
  - `C/Items/ItemPrefab.cs` → `studying`; "Sub editor: item placement and preview. (spec:
    docs/specs/sub-editor/02-entity-editing.md §2.4, §2.7)".
  - `S/Items/Components/Door.cs` → add "Sub editor: gap created on clone/placement,
    removed with the door. (spec: docs/specs/sub-editor/02-entity-editing.md §3.8,
    §10.1, §10.4)".
  - `S/Items/Components/ItemContainer.cs` → add "Sub editor: removal deletes contents.
    (spec: docs/specs/sub-editor/02-entity-editing.md §10.4)".
  - `S/Items/Components/Signal/ConnectionPanel.cs`,
    `C/Items/Components/Signal/ConnectionPanel.cs`, `S/Items/Components/Signal/Wire.cs`,
    `C/Items/Components/Signal/Wire.cs` → add "Sub editor: wires on move/clone/remove/snap.
    (spec: docs/specs/sub-editor/02-entity-editing.md §4.2, §9, §10.1, §10.4)".
  - `C/Items/Inventory.cs`, `C/Items/CharacterInventory.cs` → add "Sub editor: commands
    stored by inventory edits. (spec: docs/specs/sub-editor/02-entity-editing.md §11.6)".
  - `C/Items/Components/Turret.cs`, `…/Signal/WifiComponent.cs`, `…/Signal/MotionSensor.cs`,
    `…/Machines/Engine.cs`, `…/EntitySpawnerComponent.cs`, `…/TriggerComponent.cs`,
    `…/ItemLabel.cs` → add "Sub editor: editor overlay. (spec:
    docs/specs/sub-editor/02-entity-editing.md §12.7)".
  - `S/Items/Components/Holdable/Holdable.cs` → add "Sub editor: attach on placement (hook).
    (spec: docs/specs/sub-editor/02-entity-editing.md §2.4)".
- `ledger/serialization.toml`: `C/Serialization/SerializableEntityEditor.cs` → add "Sub
  editor: property command buffering and merging. (spec:
  docs/specs/sub-editor/02-entity-editing.md §11.5)".
- `ledger/utils.toml`: `L/Utils/MathUtils.cs` → add "Sub editor: rotation helpers, ties-to-
  even rounding, angle wrapping. (spec: docs/specs/sub-editor/02-entity-editing.md §5, §8)".
- `S/Utils/Shapes/Quad2D.cs`, `L/Extensions/StringFormatter.cs` → find the ledger entries
  (`grep -rn "Quad2D.cs\|StringFormatter.cs" ledger/`) and add "Sub editor: rectangle
  overlap / undo value formatting. (spec: docs/specs/sub-editor/02-entity-editing.md §3.6,
  §11.3)".

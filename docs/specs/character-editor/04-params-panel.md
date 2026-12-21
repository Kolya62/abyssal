# Character editor, part 4: the params panel

Part 4 of the character editor spec (index: `docs/specs/character-editor/README.md`).
Target: game version 1.15.40.0, reference commit 0ff1b79. The scrolling parameter panel
on the right: its frame, what it lists in each edit mode, the generic **property block**
component (one block per XML element: title, sections, one control per field), labels and
tooltips, default dimming, the add/remove buttons for sub-elements, the programmatic
"set field" path used by every handle, and how changes reach the test character. The
fields themselves (names, defaults, ranges, write modes) are in `fields.md`.

The property block is the same component the sub editor uses for item and structure
properties (`sub-editor/03-properties.md`); the sub-editor-only behaviours (several
selected entities at once, undo commands, the colour-picker dialog, text pickers, network
updates) do not occur here. Implement the component once.

## Sources

- `C/GUI/ParamsEditor.cs` (panel frame)
- `C/Serialization/SerializableEntityEditor.cs` (property block, controls, labels,
  tooltips, dimming, programmatic updates)
- `C/Screens/CharacterEditor/CharacterEditorScreen.cs` (panel contents per mode,
  add/remove buttons, set-field path)
- `S/Characters/Params/EditableParams.cs`, `CharacterParams.cs`,
  `Ragdoll/RagdollParams.cs` (block creation per element, sub-element add/remove)
- `S/Serialization/Editable/Editable.cs`, `C/GUI/GUINumberInput.cs` (ranges, step, ±
  visibility), `C/GUI/GUI.cs` (component letters X/Y/Z/W, R/G/B/A, X/Y/W/H)
- `L/Extensions/StringFormatter.cs` (label fallback spacing)
- Install texts: no `sp.*` keys exist for character, ragdoll or animation fields in
  1.15.40.0 (checked in `Content/Texts/English/*.xml`)

---

## 1. Panel frame

A frame of relative size (0.25, 1.0) of the canvas, minimum size (340, screen height at
creation), placed top-right, no style, colour (20, 20, 20, 255). Inside, a list box of
relative size (0.98, 0.98), centred, colour black, no style, item spacing 10, scroll bar
hidden when not needed but its space kept. Created once per program run. Visible while
the Parameters toggle is on (F1); updated and drawn after all other editor GUI (on top).
Rebuilding = clearing the list and refilling it (§2).

## 2. Contents per mode

Rebuilt on: mode changes, selection changes, spawn, animation type change, undo/redo,
add/remove buttons, structure edits, recreate, loading files. A **spacer** is a
style-less, non-focusable frame of the panel colour (20, 20, 20) and the given height.

| Mode | Contents, in order |
|---|---|
| none | empty; the Parameters toggle is turned off |
| Character | the character document's block (title §3.1) with a spacer of trunc(10 × ys) inserted as its second row; then one block per sub-element, grouped by kind in this order (document order within a kind): `health` (always; built from defaults when the element is missing), `ai` (followed by its `target` blocks), every `bloodemitter`, every `gibemitter`, every `damageemitter`, every `sound`, every `inventory` (each followed by its `item` blocks); then a spacer of trunc(10 × ys); then the decorations of §5.2 |
| Ragdoll | the ragdoll root block (root fields only) and a spacer of 10 px; then for each `collider`: its block and a spacer of 10 px |
| Limbs | selected limbs → for each, in selection order: the limb's block followed by blocks for all its sub-elements, recursively (§2.1), no spacers, then its decorations (§5.3). No selection → each limb's own block (no sub-elements) followed by a spacer of 10 px |
| Joints | selected joints → each joint's block and a spacer of 10 px; none selected → every joint's block and a spacer of 10 px |
| Animations | the current animation document's block and a spacer of 10 px |

Block titles use `LargeFont`, except blocks nested inside a character sub-element
(targets, inventory items) which use `SmallFont`.

### 2.1 A limb's sub-element blocks

In this order: `sprite` (title `Sprite`); `deformablesprite` (its sprite fields, title
`Sprite`, then one block per `spritedeformation` titled `Deformation (<type>)`, fields of
`fields.md` §A.21 plus the type's own §A.22–§A.25); each `decorativesprite` (its sprite
fields titled `Sprite`, then a second block titled `Decorative Sprite` with §A.20);
`attack`; each `damagemodifier`; `sound`; `lightsource` (then its `lighttexture` block).
The `damagedsprite` element is not listed. For `attack`, `damagemodifier` and
`lightsource` the original first creates a block with no fields and no title text (an
empty black title row), then the real block titled `Attack`, `Damage Modifier`, `Light
Source`; the attack block contains, after its own fields, one nested block per
`affliction` (title `Affliction (<affliction name>)`, the affliction prefab's display
name; `Affliction (Invalid)` when unknown). Titles are literals of the original (README
D4). **UNVERIFIED** 1: check that the empty rows are visible above Attack, Damage
Modifier and Light Source blocks.

Character sub-element titles: `Health`, `AI`, `Target`, `Sound`, `Inventory`, `Item`;
emitters are titled with their element name with spaces before capitals (as written in
the file, e.g. `bloodemitter` stays one word). Root titles: the character document is
`Character Config File`; ragdoll and animation documents use their file name without
extension, with a space before each capital (`HumanDefaultRagdoll` → "Human Default
Ragdoll"). Limbs, joints and colliders use their `Name` (`fields.md` §B.3).

---

## 3. The property block (generic component)

### 3.1 Structure

A component as wide as the panel list containing a vertical layout group with absolute
spacing trunc(5 × g). Row height h = max(trunc(24 × g), the fixed heights of the
`GUITickBox`, `GUITextBox` and `GUINumberInput` styles when they define one). With a
title: first row = a text block (block width × h, fixed size) with the title in the
title font, white text on a black background. The block's height is resized to the sum
of its rows plus spacing after building and after custom rows are inserted.

Fields listed: the element's **shown** fields (Editor column not "—" in `fields.md`).

### 3.2 Sections

Fields carry an optional section header (`fields.md` §D, animation files only). Order:
fields without a section first, then each section in the order first met; a field without
its own header belongs to the previous field's section. Sections with the same text
merge. Each section starts with a header row: text block (block width × max(h, 26), fixed)
in `SubHeadingFont`, colour = the style's bright text colour.

### 3.3 Labels and tooltips

- **Label**: the first non-empty of: the text for `sp.<field>.name`, the text for
  `<field>` (field name as a text key; e.g. the field `Name` resolves to the game text
  `name` = "Name"), else the field name with a space inserted before every upper-case
  letter except the first (`LimbScale` → "Limb Scale", `ID` → "I D"). The original also
  tries keys qualified with its internal type names first; none exist in the game's texts,
  and Abyssal does not support them.
- **Tooltip**: the text for `sp.<field>.description`, else `<field>.description`, else
  the field's description text (an English literal of the original; README D4), else none.
  Colour and rectangle fields use "label + line break + tooltip".

### 3.4 Controls by field type

In every row the label occupies the left half (1 − 0.5) and the control the right half
(anchored `TopRight`), `SmallFont`, both with the tooltip, unless stated otherwise. Rows
are fixed-size. Controls are created with the current value; a value outside the
control's range is **shown** clamped but the stored value is unchanged until the user
edits it (the change callback is attached after the initial value).

| Type | Row height | Control |
|---|---|---|
| bool, editable | h | a tick box spanning the row, label as its text; toggling sets the value; if the stored value then differs (a setter refused it) the box is reset and flashes red |
| bool, read-only | max(h, 26) | label + the value text (`True`/`False`) |
| enum | h | drop-down listing every member (`fields.md` §C), as many visible entries as members; choosing sets the value |
| enum flags (`TargetType`) | h | multi-select drop-down of the zero member and the single-bit members; members whose bit is set are pre-selected (the zero member only when the value is zero); at least one must stay selected unless a zero member exists; after each change the value := selected member names joined by `, ` |
| int, editable | max(h, 26) | integer number input, range = editor range (free = full integer range) |
| int, read-only | max(h, 26) | label + the value as text |
| float | max(h, 26) | float number input: range (free = ± the largest float), decimals, step, ± buttons per §3.5; after the user enters a value or presses ±, if the stored value differs from the input (a setter adjusted it, e.g. scale clamps), the input shows the stored value |
| Vector2, Point | max(h, 26) | a horizontal layout group (0.5 width, children `CenterRight`, stretch, relative spacing 0.05) with two cells (0.45, 1) — left to right X, Y — each a `SmallFont` letter (0.3, centred) and a number input (0.7) with the field's range, decimals and step (Point: integer); each component sets the vector |
| Color | max(h, 26) | label (relative width 0.2, minimum (80, 26), its text truncated to fit); a black swatch frame (relative 0.04 width) right after the label holding a button (0.8, 0.9) filled with the value (clicking does nothing here); a horizontal group (TopRight, children `CenterRight`, stretch, relative spacing 0.001, width = the rest but at least half) with four cells R, G, B, A (0.18 each): a letter (0.2, minimum width 15) and an integer input 0–255 (0.7); each sets a channel and recolours the swatch |
| Rectangle | max(h, 26) | label (0.25 width, truncated to fit); a horizontal group (0.8, TopRight, children `CenterRight`, stretch, relative spacing 0.01) with four cells X, Y, W, H (0.22 width, minimum (50, 0), maximum (150, 50)): letter (0.3) + integer input (0.7) range 0–9999 |
| string, identifier | h | a horizontal group (children `CenterLeft`, stretch): label (0.5) and a text box (0.5), overflow clipped, disabled when read-only, length-limited when annotated; the value is applied on Enter or when the box loses focus; then the box shows the stored value and flashes `gui.Green` for 1 s |

**Default dimming**: after building and after every change of a field, the label and
value texts of its row are drawn with alpha 0.5 when the value equals the declared
default (`fields.md` §B.3; an empty string equals a missing one), else alpha 1.

### 3.5 Number inputs

As `campaign-setup.md` §5.4, with these rules (correcting its step text, README
finding 2):
- **Step** (± buttons, no step annotation): integers 1; floats clamp(round(min + (max −
  min) × 0.01, d), 0.1, 1000) with d = trunc(lerp(3, 0, clamp((max − min − 10) / 990, 0,
  1))). So a 0–1 range steps 0.1 (not 0.01) and a −360–360 range steps 0.1.
- **± buttons** for floats: shown when the annotation forces them, else only when both
  bounds are finite; the float minus button does nothing unless both bounds are set.
  Integer inputs always show them.
- Setting a value from code clamps it to the range and reports a change unless it is
  equal within 0.0001 (`campaign-setup.md` §5.3).

---

## 4. Set field (the path every handle uses)

To set field f of a document part P (character, ragdoll root, a limb, a joint, an
animation …) to value v:
1. If P has no block in the panel yet, a block for P is **appended to the panel**
   (visible side effect; e.g. dragging an IK handle outside Limbs mode adds limb blocks).
2. f is looked up among P's fields (case-insensitive). For limbs and joints, when P has no
   such field, the first direct sub-element that has it is used instead (a limb's
   `SourceRect` and `Origin` live in its `sprite`), creating its block if needed; when
   none has it, the localized console error `charactereditor.nofieldforparameterfound`
   (`[parameter]` = f) and nothing else.
3. The field's control receives v as if typed: numbers clamped to the control's range;
   vectors, rectangles and colours component by component (each component a separate
   change); booleans through the tick box; enums through the drop-down; the control
   flashes `gui.Green`. Strings: the text changes but is **not** applied (the editor never
   sets a string field this way).
4. The control's change callback stores the value in the field and updates dimming.

Consequence: every handle edit is limited by the field's editor range (e.g. `CycleSpeed`
0–10, `MovementSpeed` 0–20, joint limits unlimited).

## 5. Adding and removing sub-elements

### 5.1 Buttons

| Kind | Placement | Button |
|---|---|---|
| Remove | a style-less fixed frame (block width × trunc(30 × k × ys); k = 0.8 for targets, inventory items and afflictions, else 1) inserted as the block's **first** row (above its title) | relative size 0.9 (square, height-based), anchored `BottomRight`, style `GUICancelButton`, colour `gui.Red` |
| Add (inside a block) | a style-less frame (block width × trunc(60 × ys)) appended as the block's last row | (0.45, 0.4), anchored `CenterLeft`, the text |
| Add (panel end) | a frame (list width × trunc(50 × ys)) in the panel colour, appended to the panel | (0.45, 0.6), centred, the text |

Every add/remove click changes the document (below) and rebuilds the panel. None of them
is undoable or stores a snapshot; they are written on the next save.

### 5.2 Character mode decorations

- The `ai` block: Add button `charactereditor.addaitarget`; each `target` block: Remove.
- Each emitter, `sound` and `inventory` block: Remove. Each `inventory` block: Add button
  `charactereditor.addinventoryitem`; each of its `item` blocks: Remove.
- Panel end, in order: `charactereditor.addbloodemitter`, `.addgibemitter`,
  `.adddamageemitter`, `.addsound`, `.addinventory`.

Effects:
- Add target: a `target` element with `tag` = `newtarget<N>` (N = current number of
  targets), `state` = `Attack`, `priority` = `0` appended to `ai`; if a target with that
  tag already exists the console warning about duplicate target tags is printed and
  nothing is added.
- Add blood/gib/damage emitter, Add sound: an empty `bloodemitter` / `gibemitter` /
  `damageemitter` / `sound` element appended to the root.
- Add inventory: an `inventory` element with one empty `item` child appended to the root.
- Add inventory item: `item` with `identifier=""` appended to that inventory.
- Remove: the element is removed from its parent.

### 5.3 Limbs mode decorations (per selected limb)

- Each `damagemodifier` block: Remove.
- `sound`: present → Remove on its block; absent → panel-end Add `charactereditor.addsound`.
- `lightsource`: present → Remove; absent → panel-end Add `charactereditor.addlightsource`.
- `attack`: present → each `affliction` block: Remove (0.8); the attack block: Add
  `charactereditor.addaffliction`, then Remove (inserted first), then a spacer of
  trunc(20 × ys) in the panel colour as its last row; absent → panel-end Add
  `charactereditor.addattack`.
- Panel end: Add `charactereditor.adddamagemodifier`.

Effects: Add attack / sound / damage modifier → an empty `attack` / `sound` /
`damagemodifier` element appended to the limb (attack and sound only when missing). Add
light → `lightsource` with a child `lighttexture texture="Content/Lights/pointlight_bright.png"`.
Remove → the element removed. Add affliction: the attack's values are first written into
its element (`fields.md` §B.1 mode F), then `affliction identifier="internaldamage"
strength="0" probability="1"` is appended, the afflictions are re-read from the element
(an unknown identifier gives a console error naming the species but its block still
shows), and the values written again. Remove affliction: write, remove the element,
re-read, write.

## 6. How changes reach the test character

| Change | When the test character uses it |
|---|---|
| animation fields | immediately (the controller reads the current animation parameters every tick) |
| character fields | at the next spawn of the species; the editor does not run the systems (health, AI, sounds) that read most of them |
| ragdoll, limb, joint, collider and sprite fields set **through the panel** | values the simulation reads every tick from the parameters apply immediately; values used when the ragdoll is built (body shapes and sizes, densities, friction, restitution, collision flags, scales, joint anchors, limits, stiffness, weld, sprites and their rectangles, origins, depths) apply at the next **rebuild** (Recreate / F5, scale slider release, structure edits, Reset, loading a ragdoll) |
| the same fields changed **by handles** | the handle also changes the live object directly (joint anchors and limits, joint scale, pull targets, sprite rectangles and origins, collider size), so these show at once |
| sub-elements added or removed | next rebuild (ragdoll) or spawn (character) |

**UNVERIFIED** 2: the per-tick/build-time split for individual fields. Check in the
original, without pressing F5: change `ColliderHeightFromFloor` (expect immediate),
`ImpactTolerance`, limb `SteerForce`, `ConstantTorque`, `Density` (expect rebuild-only),
joint `Stiffness` (expect rebuild-only) and note which take effect.

Abyssal: the editor sends the complete changed parameter set of the affected document to
the test world; the test world replaces its per-tick copies at once and keeps the
build-time values of the live bodies until a rebuild command.

---

## Keyboard and mouse

F1 toggles the panel (`01-screen.md` §10). Inside the panel the normal component input
applies (text boxes take keyboard focus, which disables the editor's letter and number
keys; wheel scrolls the list).

## Sounds

Component UI sounds only (`01-screen.md` §11).

## Abyssal notes

- The property block is built from a per-element **field table** (the data of
  `fields.md` §A: name, type, default, editor range, decimals, step, read-only, section,
  write mode), not from reflection. Labels and tooltips per §3.3.
- Dimming and defaults compare typed values (§B.3), so a field written as `1.0` and one
  written as `1` both count as default 1.

## Test plan

Unit: label fallback (field `LimbScale` → "Limb Scale", `ID` → "I D", `Name` → game text
`name`); section ordering and merging with a fixture table; control kind per type;
out-of-range initial value shown clamped and stored value unchanged; step formula for
ranges (0, 1), (−360, 360), (0, 2048), (0.1, 2), (0, 100000); ± visibility; set-field
clamping, sub-element fallback and the missing-field error; flags drop-down value text;
add/remove effects on a fixture document (attack with affliction add/remove keeps values;
target tag collision warning). Screenshot parity: Character mode for Crawler, Limbs mode
with Crawler head selected, Animations mode for Human Walk.

## UNVERIFIED

1. Empty title rows above Attack, Damage Modifier and Light Source blocks (§2.1): select
   Crawler's head in Limbs mode in the original and screenshot the panel.
2. Live vs rebuild application per field (§6).

## Decisions for the user

README D4 (literal titles, section headers and descriptions).

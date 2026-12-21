# Character editor, part 2: handles, sprite sheet, limbs, joints, IK, structure edits

Part 2 of the character editor spec (index: `docs/specs/character-editor/README.md`).
Target: game version 1.15.40.0, reference commit 0ff1b79. The on-screen handles, the
sprite-sheet view, selecting and editing limbs (source rectangle, origin, size, sprite
orientation, collider adjustment, nudging), joints (anchors, limits), IK pull targets,
the ragdoll scale sliders, limb pair editing, and creating, duplicating and deleting limbs
and joints. Every value change goes through the params panel path of `04-params-panel.md`
§4 ("set field": clamped to the field's editor range, field flashes); the parameters and
their file forms are in `fields.md`. Snapshots: `01-screen.md` §9.

## Sources

- `C/Screens/CharacterEditor/CharacterEditorScreen.cs` (ragdoll manipulation, sheet,
  handles, joint limit widgets, nudging, structure edits)
- `C/GUI/Widget.cs` (handle object)
- `S/Characters/Params/Ragdoll/RagdollParams.cs` (limb/joint params, generated names)
- `S/Characters/Animation/Ragdoll.cs` (rebuild, joint/limb reset), `S/Characters/Limb.cs`
  (limb joints: limits from params, flipped anchors), `S/Physics/PhysicsBody.cs` (body size get/set by
  shape), `C/Characters/Limb.cs` (damage-modifier overlay, sprite params reload)
- `L/Utils/MathUtils.cs` (rotated rectangle, angle wrapping), `L/Extensions/VectorExtensions.cs`

---

## 1. Handles

### 1.1 Persistent handles

A persistent handle has: an id, a shape (square, circle, cross), a size, a draw position,
an input margin, a colour and an optional second colour, a filled flag, a tooltip (with an
optional offset and a show flag), an enabled flag, an optional **linked** handle, and
hooks (before/after update, before/after draw, mouse down/held/up). They live in three
per-session tables (animation, joint selection, limb edit) keyed by id, created on first
use and forgotten when handles are cleared (spawn, GUI rebuild, undo/redo, structure
edits, ragdoll recreate, mode changes that clear the selection do **not** clear them).

A global **selected list** holds the handles under interaction. **Multi-select** is on
while Left Ctrl is held and Animations mode is off; when it turns off with more than one
selected handle, only the first stays.

Update (each editor update, all handles of the three tables):
1. Before-update hook (usually sets enabled); disabled → leave the selected list, stop.
2. Input rectangle = the draw square (side = size, centred on the draw position)
   inflated by the input margin on each side. Mouse over = no GUI component under the
   mouse and the mouse inside the input rectangle.
3. Mouse over → hovered; if (multi-select and not yet selected) or the selected list is
   empty → join the selected list. Not over but in the list → leave it.
4. If in the selected list: primary pressed this update → mouse-down hook; held →
   mouse-held hook (with dt); released this update → mouse-up hook.
5. After-update hook.

"Controlled" = selected and the primary button held. Drawing: before-draw hook; square:
second colour outline (thickness 2) if set, then the main colour outline (thickness 3
when selected, else 1; filled when the filled flag is set); circle: same with radius =
size/2, 40 segments; cross: two lines of length = size (width 3 when selected, else 1),
second colour first (width 2); when selected and the tooltip is shown and not empty: a
tooltip box at draw position + offset (default (size, −size/2)) with the text colour on
black × 0.5; after-draw hook.

Families:

| Family | Shape / size | Colours | Enabled | Common behaviour |
|---|---|---|---|---|
| Animation (`03`) | given; size × multiplier while selected (default 2) | given | Animations mode and the handle's animation type = the current one | input margin 1000 while controlled (the drag never loses it), filled while controlled, position refreshed each draw unless controlled, mouse-up → animation snapshot; tooltip offset (selected size/2 + 5, −10) |
| Joint selection (§6) | circle 10, 20 while selected | yellow when its joint is selected, else `gui.Red` | Joints mode | margin 1000 while controlled; tooltip = joint name, shown only while the joint is not selected, offset (−text width − 30, −10); mouse-down (no joint creation running): select the joint (replace the selection unless multi-select; multi-select toggles it), refresh all joint handles, rebuild the params panel; mouse-up (no creation): ragdoll snapshot |
| Limb edit (§4) | given (sheet: 8), × 1.5 while selected | yellow, second colour grey, text yellow | Limbs mode and its limb selected | margin 1000 while controlled, filled while controlled, mouse-up → ragdoll snapshot; tooltip offset (selected size/2 + 5, −10) |

### 1.2 Simple handles

Stateless squares drawn and handled **during the draw pass** (once per frame): size s
(default 10), centred on a position. Input rectangle = the square inflated by 0.75 s per
side. Hovered = mouse inside it, no GUI component under the mouse, and no persistent
handle selected. Look: hovered → outline of the square inflated by 0.3 s, thickness 3,
filled while the primary button is held; else a 1-px outline. While hovered: a tooltip
right of the square (or the handle's own hover text); primary held → if auto-freeze
(per-handle setting, else the Auto Freeze option) the editor is frozen; if the handle
"holds position" the main collider's physics is switched off; then the handle's action
runs. Hovered without the button held: frozen := the Freeze option, collider physics on.
A primary click (release) while hovered stores a snapshot by mode (`01-screen.md` §9).

### 1.3 Angle handles

Built on a simple handle. Inputs: centre C, value v in degrees (non-finite → 0), circle
radius r (default 30), handle size (default 10), rotation offset o (radians), clockwise
flag (default on), show-value flag (default on), wrap mode (to (−180, 180] or [0, 360)),
auto-freeze and hold-position options, rounding step (default 1).
- Handle position = C + r·(cos θ, sin θ) with θ = radians(±v) + o − π/2 (+v when
  clockwise); on screen (y down) 0° points up and clockwise is positive. A line C → handle
  in the colour.
- While held: line width 3, circle of radius r (40 segments), new angle from the mouse
  direction d: clockwise a = atan2(d) + π/2 − o, else a = −atan2(d) − π/2 + o; wrapped by
  the wrap mode; in degrees, rounded to a multiple of the step (half to even); |a| ≥ 360
  → 0; with show-value, the angle (0 decimals) in black on the colour (`SmallFont`) at C;
  then the setter runs.
- Hover without pressing: tooltip "<text> (<value, 0 decimals>)" at (C.x + 50,
  C.y − size/2 − 50).

---

## 2. Sprite sheet view

### 2.1 Content and layout

Textures = the distinct textures (by file path) of the limbs' active sprites, in limb
order; limbs without a sprite or texture are skipped. Rebuilt on spawn, ragdoll rebuild,
structure edits, Reload Textures, and whenever a texture became invalid (reloaded
elsewhere). Textures are stacked downward from screen (30, 20), each drawn at zoom z;
the **sheet rectangle** = (30, 20, widest texture width × z, Σ heights × z) (integer).
The y offset of a texture = 20 + trunc(Σ heights of earlier textures × z).

Drawing (sheet shown), per texture: the texture at (30, y) scaled by z unless Hide Body
Sprites; a white outline of its scaled bounds; then for each limb using this texture:
- its **sheet rectangle** = source rectangle × z (location and size, truncated) + (30, y);
- its **origin point** p = rectangle position + origin × z; when the character faces
  left, p.x = rect right − round(origin.x × z) (the live origin is mirrored while flipped);
- the limb's active worn items over it at p: each item's sprite with origin = the limb's
  origin when the item inherits the origin, else its own (mirrored when the limb faces
  left), source = the limb's rectangle when it inherits the source rectangle, else its own,
  scale = (1 when it inherits scale, else item scale / ragdoll `TextureScale`) × z. An
  inactive worn item ends the whole sheet drawing for this frame (quirk, reproduce);
- Joints mode: the joint ends on the sheet (§6.3); Limbs mode: rectangles and handles
  (§4.2); otherwise: the rectangle outline white when hovered else grey, and the limb name
  at p + (10, −10) (white on black × 0.5) when hovered with no GUI under the mouse and no
  handle selected.

### 2.2 Sheet controls (centre area)

A frame (0.5, 0.1) anchored `BottomLeft` with relative offset (0, 0.1), holding a vertical
layout group (spacing 5). `E` = (120, 20) × g, `T` = 20 px:
1. Text `charactereditor.spritesheetzoom` + `:` (E.x × T, white).
2. A row (2·E.x × T): slider (style `GUISlider`, (0.69, 1), `CenterLeft`, bar size 0.2,
   step 0.01; value = (z − min)/(max − min)); moving it sets z = lerp(min, max, value).
   Reset button `charactereditor.reset` (style `GUIButtonFreeScale`, (0.3, 1.25),
   `CenterRight`): z = min(1, max), slider updated.
3. Ticks (E.x × T, white text): `charactereditor.hidebodysprites` (Hide Body Sprites),
   `charactereditor.showwearables` (Show Wearables: unequip all or equip as
   `01-screen.md` §5.2 step 4), `charactereditor.unrestrict` (Unrestrict, §2.3).

### 2.3 Zoom limits

w = widest texture width, h = total texture height, margin 20. Unrestricted: max =
(screen width − 60 − 20 − left area width) / w. Otherwise: h > w → max = (centre area
bottom − 20 − 20) / h; else max = (centre area left − 30 − 20) / w. min = max when max <
the previous min, else 0.25. z := clamp(1, min, max). Computed when the sheet controls
are built (every GUI rebuild) and when Unrestrict changes (slider moved to match).
Unrestrict also hides the limb controls (§4.1).

---

## 3. Selection and ragdoll overlays

### 3.1 Selecting limbs by clicking

On a primary press with no GUI component under the mouse and no persistent handle
selected, for every limb with an active sprite that is not attached to a selected joint,
in limb order:
- Limbs mode, the mouse outside the sheet rectangle and inside the limb's body rectangle
  (§3.2) → select it;
- the mouse inside the limb's sheet rectangle (computed even while the sheet is hidden,
  `01-screen.md` UNVERIFIED 5) → select it.

Select: if Limbs mode is off, turn it on (set with flash). Not selected → without
multi-select the selection becomes this limb, with multi-select it is added; params panel
rebuilt. Already selected and multi-select → removed; panel rebuilt. With overlapping
limbs every hit is processed in order (without multi-select the last hit wins).

### 3.2 Body rectangle

The limb body's size in display units (`ragdoll.md` §2.2: circle → diameter square;
capsule → (2r, h + 2r); horizontal capsule → (w + 2r, 2r); box → (w, h)) × camera zoom,
centred on the limb's screen position and rotated with the limb.

### 3.3 Limb overlay (Limbs mode)

Per limb with an active sprite: selected (and not the start or end limb of a joint being
created) → yellow outline, thickness 3, of the body rectangle. Mouse inside the body
rectangle (no GUI, no handle selected, not inside the sheet rectangle): selected →
origin drag (§4.4); not selected → white 1-px outline and the limb name at its screen
position + (10, −10), white on black × 0.5.

### 3.4 Ragdoll overlay

Drawn when Skeleton, Ragdoll, Joints or Limbs mode, or IK Targets is on. In Joints mode,
with a joint selected, no creation running and Left Alt not held: the text
`charactereditor.holdleftalttomanipulatejoint` at (W/2 − 180, 100), white on black ×
0.5, padding 10, `Font`. Then per limb: IK handles (§7); per joint attached to the limb:
the anchor point of the joint's side on this limb (local anchor in display units,
rotated by the limb rotation, y flipped, × zoom, + the limb's screen position).
- Skeleton: a black point (size 5) and a white point (size 1) at the limb's screen
  position; a line to the anchor point, black width 3 then white width 1.
- Joints mode: joint handles (§6.2).

### 3.5 Damage-modifier sectors

When Damage Modifiers is on: for each limb (the selected limbs, or all when none is
selected) and each of its damage modifiers: an arc outline (40 segments, thickness 2)
around the limb's screen position, radius = half the body size's diagonal × zoom,
`gui.Red` when the modifier's multiplier > 1 else `gui.Green`; span = |sector end −
sector start| × facing direction, starting at −(body rotation) − π/2 + sector start ×
facing direction (sector in radians, `character-health.md` §5.5.1).

---

## 4. Limb editing (Limbs mode)

### 4.1 Limb controls (centre area)

A frame filling the centre area with a vertical layout group (`TopLeft`); ticks of size
E.x × T, white text, in order: `charactereditor.lockspriteorigin` (Lock Sprite Origin),
`.lockspriteposition`, `.lockspritesize`, `.adjustcollider` (Adjust Collider; changing it
also sets the Colliders view toggle to the same state), `.onlyshowselectedlimbs`. Shown
in Limbs mode unless Unrestrict is on.

### 4.2 Sheet rectangles and handles

Per limb (not the joint-creation start or end limb): its sheet rectangle outline is drawn
when the limb is selected or Show Only Selected Limbs is off — yellow selected, white
hovered, `gui.Red` otherwise. A hovered unselected limb (no GUI, no handle selected) shows
its name at p + (10, −10).

For a **selected** limb, three limb-edit handles (size 8, half size 4):

| Handle | Shape, position | Hidden when | Tooltip | Drag |
|---|---|---|---|---|
| Origin | cross; each frame at the texture origin + (origin + rect position) × z, clamped into the sheet rectangle | Lock Sprite Origin (disabled) | `charactereditor.origin` + `: ` + relative origin (two decimals each) | position = mouse clamped into the sheet rectangle; origin = (position − texture position − rect position × z) / z; damaged sprite gets the same relative origin; field `Origin` := relative origin (origin / rect size); pair editing (§8) |
| Position | square; rect top-left − (4, 4) unless being dragged | Lock Sprite Position, or the limb is the head of the human species | `charactereditor.position` + `: ` + rect position (README D6 iv) | position = mouse; new rect location = trunc((mouse + 4 − (30, texture y)) / z), size kept; damaged sprite same rect; field `SourceRect`; new origin from the origin handle's draw position (the origin point stays put on the sheet) → §4.3; pair editing |
| Size | square; rect bottom-right + (4, 4) unless being dragged | Lock Sprite Size, or the human head | `charactereditor.size` + `: ` + rect size | position = mouse; width = trunc((mouse.x − 4 − (rect.x × z + 30)) / z), height = trunc((mouse.y − 4 − (rect.y × z + texture y)) / z); sprite size updated; Adjust Collider → §4.6; §4.3 without a new origin; damaged sprite rect; field `SourceRect`; pair editing |

The original lets width and height reach zero or below on the live sprite while the
field clamps to 0–9999; Abyssal clamps the live rectangle to the field's range so sprite
and file agree.

### 4.3 Origin after a rectangle change

Lock Sprite Origin on: the absolute origin (pixels inside the rectangle) is kept — or set
to the given new origin — and field `Origin` := the new relative origin. Off: the
relative origin is kept (the absolute origin follows the new size); `Origin` unchanged.

### 4.4 Dragging the origin on the body

Limbs mode, a selected limb, the mouse inside its body rectangle (§3.3), Lock Sprite
Origin off, primary held: delta = −(mouse movement this frame) × 0.5 / zoom / limb scale
/ ragdoll texture scale, rotated into the limb's frame; origin += delta, clamped to
[0, rect size]; damaged sprite origin same; field `Origin` := relative origin; pair
editing; the relative origin (two decimals) drawn yellow on black × 0.5 at the limb's
screen position + (10, −10). (Mouse movement = speed per second × frame time.)

### 4.5 Nudging with the arrow keys

For each selected limb (skipping the human species' head): Left = x − 1 (Ctrl: width − 1),
Right = x + 1 (Ctrl: width + 1), Up = y − 1 (Ctrl: height − 1), Down = y + 1 (Ctrl:
height + 1); then §4.7. If the needed lock is on (Lock Sprite Size for Ctrl, Lock Sprite
Position otherwise) the whole nudge stops at that limb **without** storing a snapshot;
otherwise a ragdoll snapshot is stored after the limbs. A key hit nudges once; holding an
arrow nudges again every update once it has been held for more than 0.2 s (one key at a
time, priority Left, Right, Down, Up; the timer resets when no arrow is held).

### 4.6 Adjust Collider

When a rectangle's size changes with Adjust Collider on: the limb body's size := (new
width, new height) in sim units × limb scale × ragdoll `TextureScale` × 0.9 (the collider
is made slightly smaller than the sprite rectangle), resized per its shape (capsule:
radius = width/2, height = height − width; horizontal capsule: radius = height/2, width
= width − height; circle: radius = min/2; box: width, height; never negative). Then fields
`Radius`, `Width`, `Height` := the body's radius, width, height in display units ÷ limb
`Scale` ÷ ragdoll `LimbScale` ÷ ragdoll `TextureScale`.

### 4.7 Applying a nudged rectangle

Sprite rectangle := new one; damaged sprite same; resizing with Adjust Collider → §4.6;
origin: when moving and the origin handle exists → new origin from that handle's draw
position → §4.3, else §4.3 without a new origin; field `SourceRect`; pair editing.

---

## 5. Sprite orientation

The **current limb** = the last selected limb; if none, the last selected joint's first
limb (its second limb while Left Alt is held). Drawn while the sheet is shown, after the
GUI (`01-screen.md` §8):
- label at (sheet-controls frame left + 350 × xs, H − 95 × ys): with a current limb
  `charactereditor.spriteorientation` + `:`, white when the limb has no own orientation
  (its `SpriteOrientation` is NaN, so the sheet orientation applies) else yellow; without
  one `charactereditor.spritesheetorientation` + `:` in white; grey × 0.5 background,
  padding 10, `Font`;
- an angle handle (§1.3) at (frame left + 610 × xs, H − 75 × ys), radius 40, handle 15,
  offset 0, clockwise, rounding 10, no auto-freeze, colour as the label; value = the
  limb's effective orientation (own, else the sheet's) or the sheet orientation; tooltip
  = `charactereditor.spriteorientationtooltip` (or `.spritesheetorientationtooltip`) +
  blank line + `charactereditor.generalorientationtooltip`; setting: the current limb, all
  selected limbs and their pair counterparts get field `SpriteOrientation`, or (no limb)
  the ragdoll field `SpritesheetOrientation`.

Reset button: a style-less frame (0.1, 0.025) anchored `BottomCenter` in the centre area,
absolute offset (0, −5) × g, relative offset (−0.05, 0), holding a button
`charactereditor.reset` (style `GUIButtonFreeScale`, filling it). Visible while the sheet
is shown and there is a current limb. Click: for the selected limbs (none: the first —
Alt: second — limbs of the selected joints) and their counterparts, `SpriteOrientation`
:= NaN (use the sheet orientation).

---

## 6. Joints (Joints mode)

### 6.1 Joint controls (centre area)

A frame (0.5, 0.075) with a vertical layout group (`TopLeft`) holding one tick (E.x × T):
`charactereditor.copyjointsettings` (Copy Joint Settings), tooltip
`charactereditor.copyjointsettingstooltip`; its text is `gui.Red` while on, else white.

### 6.2 Joint handles on the ragdoll

For each limb and each joint attached to it (§3.4): skip it when Left Alt is held and the
limb is the joint's first body, or when Alt is not held and it is the second body — so
normally each joint shows one handle at its anchor on its **second** limb, and with Alt
at its anchor on the first. One joint-selection handle per joint (the same handle for
both sides) placed at that anchor point.

For a **selected** joint at that end:
- limits enabled and no creation running → limit handles (§6.4) with auto-freeze and
  hold-position, rotation offset = −(the other limb's rotation) + this limb's sprite
  orientation (− π when the character faces left);
- a reference line from the anchor, length 150 px, along the reference limb's direction
  (first limb, second with Alt; direction = its rotation − its sprite orientation), grey
  × 0.7, width 2;
- the joint name and the anchor's local position (0 decimals) drawn left-above the anchor
  (offset −(1.2, 0.5) × text size), white on black × 0.5;
- primary held and its handle controlled and no creation: auto freeze on → frozen, else
  main collider physics off; delta = mouse movement (sim units) / zoom, y flipped, rotated
  into the limb's frame; the joint's local anchor on this limb += delta; field
  `Limb1Anchor` (first body) or `Limb2Anchor` := anchor / joint scale in display units;
  Copy Joint Settings → every selected joint gets the same local anchor on the same side
  and field; pair editing (§8). Not held → frozen := Freeze option, collider physics on.

### 6.3 Joint ends on the sheet

For each limb drawn on the sheet and each joint attached: the end position = (local anchor
on this limb in display units / joint scale / limb texture scale × z, y flipped, x ×
facing direction) + the limb's origin point p. Two **linked** joint-selection handles per
joint (one per end). When drawing the second end and the joint is selected or either end
handle is hovered: a line between the two ends in the handle's colour, width 2.

For a selected joint: limits enabled and no creation → limit handles at this end (no
auto-freeze, no hold-position, rotation offset = the second limb's sprite orientation).
While this end's handle is controlled: delta = mouse movement (sim units), y flipped, x ×
facing direction, × joint scale × limb texture scale / z; local anchor += delta; fields,
Copy Joint Settings and pair editing as §6.2.

### 6.4 Limit handles

Two angle handles at the anchor, no value text, clockwise = the joint's
`ClockWiseRotation`: **upper** (cyan, radius 40, tooltip "<joint name>: " +
`charactereditor.upperlimit`) and **lower** (yellow, radius 25, `charactereditor.lowerlimit`),
values = the live limits in degrees. Setting the upper limit: live upper limit := value
(radians), then §6.5, field `UpperLimit` := the validated value in degrees; Copy Joint
Settings → each selected joint: limits-enabled copied when different (field
`LimitEnabled`), upper limit and field set; pair editing → matching counterpart joints
(both first bodies, or both second bodies, are the limb and its counterpart) get the
upper limit (the limits-enabled copy of the original is a no-op there). Lower likewise.
While a limit handle is held, also drawn: a sector of radius 20, thickness 4, colour
`gui.Green` × 0.5 if upper − lower > 0 else `gui.Red`, spanning upper − lower and
starting at o + lower − π/2 (clockwise) or o − upper − π/2; a sector at the handle's
radius in its colour (thickness 5); the value (0 decimals) in black on the colour,
`SmallFont`, at the anchor.

### 6.5 Limit validation

If upper < lower: when lower > 0, lower −= 2π; when upper < 0, upper += 2π. Then both
are wrapped to (−π, π].

---

## 7. IK targets and ragdoll scale

### 7.1 IK handles (IK Targets on)

For each hand and foot limb: a filled `gui.Red` 5×5 square at its pull joint's world
target (+ the body's draw offset) and a simple handle there (size 8, cyan, tooltip
"IK (<limb name>)"). While held: the limb is added to the selection (panel rebuilt) if
missing; the pull target := the mouse in world space; field `PullPos` := the pull joint's
local anchor in display units / limb `Scale` / ragdoll `LimbScale`; a purple line from the
limb's centre to the handle. Click release stores a ragdoll snapshot.

### 7.2 Ragdoll controls (Ragdoll mode, centre area)

A frame (0.5, 0.25) with a vertical layout group (`TopLeft`): tick
`charactereditor.uniformscale` (Uniform Scale, white, default on); two blocks of
(300, 20) × g + (0, 20): a text (E.x × T, WhiteSmoke, centred) `charactereditor.jointscale`
(or `.limbscale`) + `: ` + value with two decimals, and a slider ((300, 20) × g,
`BottomLeft`, style `GUISlider`, bar size 0.1, step 0.001) mapping 0…1 linearly to
0.1…2.
- Joint slider moved: the Freeze option is turned off; field `JointScale` := value;
  text updated; joints re-read from the document (anchors rescale live); with Uniform
  Scale also `LimbScale` := value and the limb slider moved.
- Limb slider moved: field `LimbScale`; text; with Uniform Scale also the joint scale
  and slider.
- Releasing the limb slider's thumb: recreate the ragdoll (`05-files.md` §6.2) and store
  a ragdoll snapshot. Releasing the joint slider's thumb: recreate only with Uniform
  Scale; snapshot. A release outside the thumb is not detected by the original
  (derived); Abyssal treats any release that ends a thumb drag as a release.

---

## 8. Limb pair editing

Option (humanoids only). An edit applied to a limb is applied to its **counterparts**:
for a limb whose type name contains `Left` or `Right`, the limb of the type with
Left ↔ Right swapped; when the ragdoll has several limbs of one type, all other limbs of
the same type plus all limbs of the swapped type. Types without a side have none. Joint
anchors: for every joint, if the edited joint's first body is the edited limb and that
joint's first body is a counterpart, it gets the same first anchor (likewise second).
Limits: see §6.4.

---

## 9. Structure edits

### 9.1 Structure buttons (Limbs or Joints mode)

A frame (200, 160) × g anchored `BottomRight` in the centre area, absolute offset
(30, 0) × g, minimum height 120, colour black, with a layout group (0.95, 0.95),
centred, stretching, spacing 5, and four buttons (1, 0.25), style
`GUIButtonSmallFreeScale`, labels at a shared scale:

| Button | Text key | Enabled | Action |
|---|---|---|---|
| Delete Selected | `charactereditor.deleteselected` | limbs or joints selected | §9.3 |
| Duplicate Limb | `charactereditor.duplicatelimb` | a limb selected | §9.2 |
| Create Joint | `charactereditor.createjoint` | limbs or joints selected | toggle joint creation (§11); colour yellow while it runs |
| Create Limb | `charactereditor.createlimb` | Limbs mode | toggle limb drawing (§10); yellow while drawing |

### 9.2 Duplicate limb

From the first selected limb a new `limb` element is built with only: `id` = last limb's
id + 1, `radius`, `width`, `height` (the source's values), and a `sprite` child with the
source sprite's `texture` attribute and `sourcerect` = its current rectangle as
`x, y, w, h`. Everything else (type, name, joints, attack, …) is not copied. Then §9.5.

### 9.3 Delete

1. Every selected joint: its element removed from the document and from the joint list.
2. Selected limbs: for a humanoid species the localized console error
   `charactereditor.humanoidlimbdeletiondisabled` and no limb is deleted; the main limb
   is skipped with the console error `Can't remove the main limb, because it will cause
   unreveratable issues.` (literal); the others are removed.
3. Renumbering: the limb at list position i gets id i when different, and its name is
   regenerated (`fields.md` §B.3; custom names of renumbered limbs are lost).
4. Joints touching a removed limb are removed; the others get remapped limb ids, and a
   regenerated name when remapped.
5. Recreate the ragdoll (`05-files.md` §6.2). Not undoable (`01-screen.md` §9).

### 9.4 Delete key

Same as the button, regardless of mode (with nothing selected it still recreates).

### 9.5 Inserting a new limb

The new element is inserted after the last `limb` element (or as the root's first child
when there is none) and its parameters appended to the limb list; the ragdoll is rebuilt
(`ragdoll.md` §2.1); sheet textures rebuilt; teleport to the spawn position; handles and
selection cleared; the new limb selected; params panel rebuilt.

---

## 10. Drawing a new limb (Create Limb)

Toggling drawing on also shows the sheet (set with flash). While drawing: Limbs mode is
forced on; text `charactereditor.drawlimbonspritesheet` at (W/2 − 200, H/4), yellow,
`LargeFont`; while the primary button is held, the first frame fixes the corner at the
mouse, later frames set size = mouse − corner, each component at least 2; the rectangle
is drawn in yellow. On release: the rectangle is moved by (−30, −20), divided by z
(integer) and becomes a new limb: `id` = last id + 1, `width`/`height` = rectangle size ×
ragdoll `TextureScale`, a `sprite` child with `texture` = the first limb's sprite
`texture` attribute and `sourcerect` = `x, y, w, h`; §9.5; then Lock Sprite Origin off and
Adjust Collider on. Drawing ends. (It works anywhere on screen; dragging up or left gives
a 2 × 2 rectangle.)

## 11. Creating a joint

States: off → choose start → choose end → off. Toggled by Create Joint or Ctrl+E (Limbs
or Joints mode); turning it on shows the sheet (flash). Secondary click or Escape cancels.

- **Joints mode** (needs a selected joint, else off): choose start: start limb = the last
  selected joint's second limb; first anchor follows the mouse (over the sheet: start
  limb's sheet-rect centre − mouse; elsewhere: the mouse in the start limb's local frame,
  display units); a click → choose end. Choose end: end limb = the limb closest to the
  mouse (over the sheet: by sheet-rect centre; elsewhere: by screen position), excluding
  the start limb and limbs without a sprite; a click creates the joint (§11.1).
- **Limbs mode** (needs selected limbs, else off): a click over a selected, non-hidden
  limb (closest; sheet or world) sets the start limb and first anchor → choose end; end
  as above, also excluding hidden limbs.
- Anchors: over the sheet, first = first anchor / z and second = (end rect centre −
  mouse) / z, both with x negated; in the world, first as stored and second = the mouse
  in the end limb's local frame (display units).
- Feedback: text `charactereditor.selectanchor1pos` (choose start) or
  `charactereditor.selectlimbtoconnect` (choose end) at (W/2 − 240, H/4), yellow,
  `LargeFont`; the start limb's sheet and body rectangles outlined yellow (thickness 3),
  the end limb's `gui.Green`; a `gui.Green` line (width 3) from the start anchor to the
  mouse (over the sheet: from start rect centre − first anchor; elsewhere: from the start
  limb's position + first anchor rotated by its rotation).

### 11.1 New joint

If a joint with the same ordered pair (`limb1`, `limb2`) exists: the localized console
error `charactereditor.existingjointfound` (`[limbid1]`, `[limbid2]`) and nothing else.
Otherwise a `joint` element with `limb1`, `limb2`, `limb1anchor`, `limb2anchor` (each
`x, y` with exactly two decimals, invariant culture) is inserted after the last `joint`
element, or after the last `limb` element when there are no joints (no limb element: the
localized console error `charactereditor.cantaddjointsnolimbelements`); its parameters
appended; ragdoll rebuilt; sheet textures; teleport to the spawn position; handles and
selection cleared; Joints mode on (flash); the new joint selected. Creation ends.

---

## Keyboard and mouse

Covered by `01-screen.md` §10 (arrows, Delete, Ctrl+E, Alt, Ctrl multi-select, primary
press selection, secondary click cancel).

## Sounds

None of its own: tick boxes, buttons and sliders play their UI sounds
(`01-screen.md` §11); handle drags make no sound; changes to the test character's body
make the usual world sounds (impacts) when the simulation runs.

## Abyssal notes

- Handle edits change the client's documents and send the changed values (live joint
  anchors/limits, pull targets, sprite rectangles and origins, scales) to the test world
  as commands; rebuilds are a command with the whole ragdoll parameter set.
- Persistent handles live in the editor screen state (no global mutable state); the
  "selected list" is a field of that state.

## Test plan

Unit: angle handle maths (position from value, value from mouse for clockwise and
counter-clockwise, wrap modes, rounding 1 and 10, ≥360 → 0); limit validation (§6.5)
table: (upper, lower) = (−30°, 60°), (170°, −170°), (10°, 20°) …; sheet layout (texture
offsets, rectangle scaling, origin point when flipped); zoom limits (§2.3) for tall and
wide sheets; nudge with locks (no snapshot on lock); Adjust Collider sizes per shape;
renumbering after delete (ids, regenerated names, joint remap and removal); duplicate and
new-limb elements (attribute set and text); new joint element text (two decimals),
duplicate-pair refusal, insertion position; pair counterparts for humanoid limb types and
for a fixture with two `LeftFoot` limbs.
Screenshot parity: Limbs mode with a selected limb (handles, outlines), Joints mode with a
selected joint and its limit handles held (sectors).

## UNVERIFIED

1. Handle feel: drag speeds of §4.4 (× 0.5) and §6.2 against the original (drag the
   origin of Human torso by 100 px at zoom 1 and compare the resulting `Origin`).
2. The inactive-worn-item quirk (§2.1): equip a human with a hidden/inactive wearable
   and check whether the rest of the sheet overlay disappears.

## Decisions for the user

README D6 iv (position tooltip placeholder). The live rectangle clamp (§4.2) is an
Abyssal robustness choice that changes no file output.

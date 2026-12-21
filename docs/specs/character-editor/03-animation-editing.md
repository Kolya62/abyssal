# Character editor, part 3: animation editing

Part 3 of the character editor spec (index: `docs/specs/character-editor/README.md`).
Target: game version 1.15.40.0, reference commit 0ff1b79. Choosing the animation type
under test, the on-screen animation handles (movement and cycle speed, head and torso
position, lean and angle, tail and foot angles, step size, hand movement, swim waves),
the foot markers, and the options that drive the test character (test pose, auto move,
follow cursor). Field meanings: `character-params.md` §5, `animation.md`. Handle
primitives: `02-ragdoll-editing.md` §1. Every value change goes through "set field"
(`04-params-panel.md` §4), so it is clamped to the field's editor range (`fields.md`
§A) and the panel field flashes.

## Sources

- `C/Screens/CharacterEditor/CharacterEditorScreen.cs` (animation controls, animation
  handles, Run/E keys)
- `S/Characters/Animation/AnimController.cs` (forced type, current parameter set, test
  pose), `S/Characters/Animation/HumanoidAnimController.cs`,
  `S/Characters/Animation/FishAnimController.cs`, `S/Characters/Animation/Ragdoll.cs`
  (collider bottom, forced standing)
- `S/Characters/Character.cs` (movement override, forced run, follow cursor, crouch in
  editors)
- `S/Characters/Params/Animation/*.cs` (fields, foot-angle text)
- `C/GUI/GUI.cs` (dotted sine guide), `L/Extensions/VectorExtensions.cs`

Notation (screen space, y down): **R** = the head's screen position (the collider's when
there is no head); **dir** = facing direction (+1 right, −1 left); **F** = screen-space
forward: for swim types the swimming collider's forward direction derived from its
rotation r as (−sin r, −cos r), for grounded types (dir, 0); **sim(v)** = v in sim units
(display px / 100); **disp(v)** = v in display px; **z** = camera zoom; **m** = mouse
movement in screen px this frame; **a·b** = dot product; **right(v)** = v normalised and
turned to (v.y, −v.x).

---

## 1. Choosing the animation

### 1.1 Animation controls (centre area, Animations mode)

A style-less frame filling the centre area with a vertical layout group (`TopLeft`),
holding a row of (2 × E.x − trunc(5 × xs), E.y) where E = (120, 20) × g:
- text `charactereditor.selectedanimation` (E, WhiteSmoke, right-aligned);
- a drop-down (trunc(150 × xs), E.y), anchor `Center`, pivot `CenterLeft` (it starts at
  the row's centre), 5 visible entries. Entries, labelled with the type name (data
  names, not translated): `Walk`, `Run` (only if the ragdoll can walk), `SwimSlow`,
  `SwimFast`, `Crouch` (only if it can walk and the species is humanoid). Selected entry:
  the forced type, or Walk (can walk) / SwimSlow when none is forced.

Choosing an entry: forced type := it, then

| Type | Forced standing | Forced run | Floor collisions (test room) | Also |
|---|---|---|---|---|
| Walk, Run, Crouch | on | on only for Run | on (if off) | if the previous type was not grounded: teleport to the spawn position (`01-screen.md` §3.2) |
| SwimSlow | off | off | off (if on) | — |
| SwimFast | off | on | off (if on) | — |

then the params panel is rebuilt (it lists the new current animation). The new type's
history is **not** initialised here (`01-screen.md` §9, README D6 i).

In the editor the forced type is kept every update (outside editors the humanoid
controller clears it each update; `animation.md` §3.3). The humanoid "crouching" state
is the forced Crouch type or the Crouch binding.

### 1.2 Run and E keys

(No text focus, `01-screen.md` §10.) Let *swimming* = forced type is SwimSlow or
SwimFast; *fast* = forced type is Run or SwimFast.

- **Run binding**: target list index — can walk: fast & swimming → 2 (SwimSlow), fast &
  grounded → 0 (Walk), slow & swimming → 3 (SwimFast), slow & grounded (Walk, Crouch) → 1
  (Run); cannot walk: fast → 0 (SwimSlow), else 1 (SwimFast). If different from the
  current entry: the current animation's history is cleared, the entry is chosen (§1.1),
  and the new current animation's state is stored as a snapshot.
- **E** (Ctrl not held): swimming → entry 0 (Walk; SwimSlow when the ragdoll cannot
  walk); otherwise entry 2 (SwimSlow; for a non-walking species index 2 does not exist and
  nothing happens). No snapshot handling.

### 1.3 Options that drive the character

- **Test Pose** (`01-screen.md` §6.3): the controller's test pose (`animation.md` §12.4);
  only allowed while the current type is grounded, forced off otherwise; key X.
- **Auto Move**: while on, the character's movement input is (1, 0) instead of the
  movement bindings (it walks or swims right); speed limits still apply
  (`animation.md` §4.2).
- **Follow Cursor**: humanoids on the ground and not in water face the cursor (with the
  usual margin) when on; when off they always face right. Fish flip by movement as usual.
- Run: the forced run flag (§1.1) makes the character move at the fast speed without the
  Run binding; the Run binding itself does not make the character run while a type is
  forced (it switches the type, §1.2).

---

## 2. Speed handles

Shown in Animations mode. If Left Alt is not held and the current animation is humanoid
or grounded: text `charactereditor.holdleftalttoadjustcyclespeed` at (W/2 − 120, 150),
white on black × 0.5, padding 10, `Font`.

| Handle | Shown | Look | Position | Drag |
|---|---|---|---|---|
| Movement speed | unless (Alt held and the animation is humanoid or grounded) | circle, size 20 (30 while selected), turquoise, second colour black; tooltip `charactereditor.movementspeed`, after a drag "…: v" with one decimal | R + F × disp(`MovementSpeed` × 0.5) × z | `MovementSpeed` := clamp(old + sim((m / 0.5)·F) / z, 0.1, 20); for humanoid swim types also `CycleSpeed` := the new movement speed |
| Cycle speed | Alt held and the animation is humanoid or grounded | same, MediumPurple; tooltip `charactereditor.cyclespeed` + `: ` + value (2 decimals), refreshed each frame | R + F × disp(`CycleSpeed` × 0.5) × z | `CycleSpeed` := old + sim((m / 0.5)·F) / z (field range 0–10) |

Both: position refreshed before drawing while being dragged; while selected, a line from
the handle to R in the handle's colour.

---

## 3. Head and torso

### 3.1 Angles (any type)

Angle handles (`02-ragdoll-editing.md` §1.3), white, wrap to ±180, hold position,
clockwise when the character faces left (dir < 0), rotation offset = −(collider
rotation) + the limb's sprite orientation × dir:

| Handle | Centre | Radius | Tooltip | Field |
|---|---|---|---|---|
| Head angle | head's screen position (only with a head) | 25 | `charactereditor.headangle` | `HeadAngle` |
| Torso angle | torso's position; for humanoid grounded and humanoid swim types moved 25 px against the collider's up direction (world), then to screen (only with a torso) | 30 | `charactereditor.torsoangle` | `TorsoAngle` |

A NaN angle ("not set") shows as 0; touching the handle sets a real value.

### 3.2 Positions and lean (grounded types)

Square handles of size 10 (20 while selected), second colour black.

**Humanoid grounded** (Walk, Run, Crouch):

| Handle | Colour | Tooltip | Position (world → screen) |
|---|---|---|---|
| Head | `gui.Red` | `charactereditor.head` | (head x + disp(head lean amount × dir), disp(head pull-joint target y)) |
| Torso | DodgerBlue | `charactereditor.torso` | (torso x + disp(torso lean amount × dir), disp(torso pull-joint target y)) |

(Lean amounts and the pull-joint targets are the controller's current values,
`animation.md` §6.5.) Drag: on mouse-down the axis is unset; the first frame with mouse
movement picks **horizontal** when |m.x| > |m.y|, else vertical. With Left Alt held only
that axis changes: horizontal → `HeadLeanAmount` (`TorsoLeanAmount`) += sim(m.x) / z ×
dir and the handle's x follows the mouse; vertical → `HeadPosition` (`TorsoPosition`) −=
sim(m.y) / z / `JointScale` and the handle's y follows. Without Alt both change. Frames
without mouse movement change nothing. While dragging (axis chosen): full-screen guide
lines in the handle colour — with Alt one line along the chosen axis (a horizontal line
through the handle for horizontal, a vertical one for vertical), without Alt both. While
selected and not dragging: a line to the head (torso).

**Fish grounded** (Walk, Run):

| Handle | Colour | Tooltip | Position |
|---|---|---|---|
| Head position | `gui.Red` | `charactereditor.headposition` | (head x, head pull-joint target y) |
| Torso position | DodgerBlue | `charactereditor.torsoposition` | (torso x, torso pull-joint target y) |

Drag: the handle is held at that position; `HeadPosition` (`TorsoPosition`) −= sim(m.y)
/ z / `JointScale`; a full-screen vertical guide line through the handle while dragging.

---

## 4. Tail, feet, steps, hands, waves

### 4.1 Tail angle

With a tail limb and a fish animation: angle handle at the tail's screen position,
radius 25, white, tooltip `charactereditor.tailangle`, offsets as §3.1 (using the tail's
sprite orientation), field `TailAngle`.

### 4.2 Foot angles

With at least one foot limb (left or right):
- **Fish**: for every LeftFoot/RightFoot limb: an entry for its limb id is added to the
  foot-angle map with 0 when missing; an angle handle at (foot x, collider bottom y),
  value = degrees(entry), radius 25, tooltip `charactereditor.footangle`, rotation offset
  −(collider rotation) + the foot's sprite orientation × dir, clockwise when dir < 0, wrap
  ±180, **auto-freeze**; setting: entry := radians(value), then field `footangles` := the
  map as text (`fields.md` §B.2). Note the added zero entries end up in the file on the
  next save.
- **Humanoid**: one handle at the right foot (else the left), value `FootAngle`, radius
  25, same offset, clockwise when **dir > 0** (opposite to the others), wrap ±180, field
  `FootAngle`.

### 4.3 Step size (grounded types, a foot exists)

Square handle LimeGreen (second colour black), size 10 (20 selected), tooltip
`charactereditor.stepsize`, after a drag `…: x, y` (2 decimals). Position = screen
(collider x, collider bottom y) + (disp(step.x) × dir, −disp(step.y)) × z, where step =
the controller's current (scaled) step size (`animation.md` §6.3). Drag: the handle
follows the mouse; `StepSize` += sim(m.x × dir, −m.y) / z / `JointScale`. While selected:
a line to the collider bottom.

### 4.4 Hand movement (humanoid)

`gui.Green` square handle (second black), tooltip `charactereditor.handmoveamount`, after
a drag `…: x, y` (2 decimals).
- **Grounded** (with a hand or arm limb): position = screen(collider position + (dir, 0)
  × 10 px) + (disp(hand.x) × dir, disp(hand.y)) × z where hand = `HandMoveAmount`. Drag:
  the handle follows the mouse; `HandMoveAmount` += sim(m.x × dir, m.y) / z (the y input
  is **not** negated). Selected: line to the base point.
- **Swim**: base = collider position + (the collider's up vector rotated by its
  rotation) × 40 px; same drag; additionally `HandCycleSpeed` := new hand x × 4.

### 4.5 Swim waves

**Fish swim** (with a tail): A = disp(`WaveAmplitude`) × z / 20, L = disp(`WaveLength`) ×
z / 20, base B = collider screen position − F × disp(collider radius) × 3 × z.
- Length handle (circle 15, NavajoWhite, second black, tooltip
  `charactereditor.tailmovementspeed`) at B − F × L; drag: `WaveLength` :=
  clamp(old − sim(m)·F / z × 20, 0, 200).
- Amplitude handle (`charactereditor.tailmovementamount`) at the midpoint of B and the
  length handle + right(F) × dir × A; drag: `WaveAmplitude` := clamp(old + sim(m)·right(F)
  × dir / z × 20, −100, 100).
- **Human swim**: same with A = disp(`LegMoveAmount`) × z / 5, L = disp(`LegCycleLength`)
  × z / 5, base B = screen(character draw position − (F with y negated) × 75), tooltips
  `charactereditor.legmovementspeed` / `charactereditor.legmovementamount`, fields
  `LegCycleLength` (clamp 0–20, factor 5) and `LegMoveAmount` (clamp −2–2, factor 5).
- Both handles refresh while dragged. While either is dragged: a dotted sine guide of 1000
  dots (size 2, NavajoWhite): dot i (t = i/999) at B + right(D) × sin(t / L × 5000) × A
  + D × t, where D = length-handle position − B.

### 4.6 Foot markers (grounded types)

For every foot limb: a light-grey × 0.7 filled 6 × 6 square at its walking reference
position (+ the body's draw offset); when its reference joint index is valid, a
`gui.Green` 6 × 6 square at its foot target and a light-grey × 0.2 line (width 5) from
the reference position to that joint's world anchor A; the green target square is drawn
in any case. Positions are the controller's foot IK reference/target of the last update
(`animation.md` §6.8, §7.1).

---

## Keyboard and mouse

`01-screen.md` §10: Run binding, E, X, Left Alt (cycle speed, axis lock), Ctrl+Z/R in
Animations mode. Multi-select is off in Animations mode.

## Sounds

None of its own. The test character's footsteps follow the edited animation (step
events, `world-audio.md` §8.4).

## Abyssal notes

The test world reads the current animation parameter set every tick; each handle change
sends the changed set (or field) to the simulation thread. Handles read the controller's
live values (lean amounts, pull-joint targets, step size, foot reference/target
positions) from the latest test-world snapshot.

## Test plan

Unit: Run/E key index tables for walking and non-walking species; handle value updates
for given mouse movements (movement speed clamp 0.1–20 and swim cycle-speed sync, axis
lock for head/torso, step size with dir = −1, hand y not negated, wave clamps and
factors); fish foot-angle map gains zero entries and writes the text form; NaN angle shown
as 0. Screenshot parity: Human Walk with Alt held (cycle-speed handle), Hammerhead
SwimSlow with the wave guide while dragging.

## UNVERIFIED

1. The swimming forward vector F (−sin r, −cos r) on screen: check that the movement
   speed handle of a swimming Hammerhead lies ahead of its head in the original.
2. Fish wave handle geometry: screenshot Crawler SwimSlow handles and compare the base
   point (3 × collider radius behind the collider).

## Decisions for the user

README D6 i (undo after choosing from the drop-down).

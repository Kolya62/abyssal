# Gameplay camera: free camera, character camera, transitions, shake (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
client moves and zooms the game-world camera: the free camera (no controlled character:
spectating, `freecam`, editors) and the character camera (following the controlled
character or the item a controller focuses), how zoom is chosen, what the mouse wheel
does, round transitions, camera shake and spin, and how all of it is interpolated with
the fixed tick. Written in our own words; no code copied. "Derived" = follows from
reading the code, not yet compared on screen.

Relation to other specs:
- `world-rendering.md` §2.1 (transforms, world view rect) and §2.2 (zoom limits, global
  zoom scale `g`, resolution change) stay authoritative. Its §2.3–§2.5 are summaries;
  **this spec is the detailed rule set** for them (see "Ledger notes" for the pointer to
  add there). The LOS fade-in during round transitions is `world-rendering.md` §5.5.
- Where the camera inputs are computed inside the tick: `game-loop.md` §2 (step 9 local
  control, step 11 camera), `interaction.md` §9.5, §9.8, §14.3.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `L/` = `Libraries/`.

## Sources

- `C/Camera.cs` (state, free and follow update, shake, spin, interpolated transform,
  listener, spectating position write)
- `S/Screens/GameScreen.cs` (camera target selection, health/conversation shift, turret
  barrel target, `MoveCamera` arguments, initial position on `Select`)
- `C/Screens/GameScreen.cs` (per-frame `UpdateTransform`)
- `C/GameMain.cs` (pause: camera-only update; `Timing.Alpha`)
- `S/Timing.cs` (interpolation)
- `C/Characters/Character.cs` (`Controlled` setter, `ControlLocalPlayer` camera part:
  pressure zoom, offset amount; `UpdateControlled`; `UpdateLocalCursor`;
  `KillProjSpecific`, `DisposeProjSpecific`; `CameraShake` and `CollapseEffectStrength`
  properties)
- `S/Characters/Character.cs` (`Update`: dead characters skip local control; implosion
  zoom)
- `S/Items/Components/Machines/Controller.cs` (focus target, camera offset lerp)
- `S/Items/Item.cs` (`OffsetOnSelectedMultiplier`, component multipliers),
  `S/Items/Components/ItemComponent.cs`, `S/Items/Components/Turret.cs` (ammo multiplier)
- `S/Items/Components/Holdable/Holdable.cs` (`CameraAimOffset`, `Aimable`, in-game
  sprite depth editing with `ScrollUp`/`ScrollDown`)
- `C/Items/Inventory.cs`, `C/Items/CharacterInventory.cs` (camera freeze)
- `C/PlayerInput.cs` (wheel delta, wheel as a bindable "button")
- `S/InputType.cs`, `S/Settings/GameSettings.cs` (`EnableMouseLook`, key map)
- `C/CameraTransition.cs`, `C/GameSession/GameModes/SinglePlayerCampaign.cs`,
  `C/GameSession/GameModes/MultiPlayerCampaign.cs`, `C/Networking/GameClient.cs`
  (transitions, end cinematic, follow-sub tick box, round end),
  `S/GameSession/GameModes/CampaignMode.cs` (`EndTransitionDuration`)
- `C/GameSession/CrewManager.cs` (spectator click on a crew member)
- `L/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (`Alignment` → vector)
- `S/ProcGen/PerlinNoise.cs` (noise used by the shake)
- Shake/spin writers: `S/Map/Explosion.cs`, `S/Map/SubmarineBody.cs`,
  `C/Map/SubmarineBody.cs` (client position correction moves the camera),
  `C/Characters/Animation/Ragdoll.cs`, `S/Characters/Animation/Ragdoll.cs`,
  `S/Items/Components/DockingPort.cs`, `S/Map/Levels/LevelObjects/LevelTrigger.cs`,
  `C/Characters/Health/AfflictionPsychosis.cs`, `S/Events/Missions/EndMission.cs`,
  `S/Map/Structure.cs`, `S/Map/Submarine.cs` (unload clears the target)
- `C/DebugConsole.cs`, `S/DebugConsole.cs` (`freecam`, `followsub`,
  `togglescreenshake`, `setfreecamspeed`, `camerasettings`, `shake`)
- `C/Screens/SubEditorScreen.cs` (editor `MoveCamera` arguments, middle-mouse pan)
- Install (read only, measured): `Content/Items/**/*.xml`, `Content/Map/Thalamus/*.xml`,
  `Content/Upgrades/UpgradeModules.xml` (`offsetonselected`, `cameraaimoffset`,
  `offsetonselectedmultiplier` values)

## 0. Short answers

- **Mouse wheel while controlling a character: no zoom, ever.** The follow update never
  reads the wheel and overwrites the free-camera zoom target with the current zoom every
  tick (§3.2 step 8). The wheel only reaches the UI element under the cursor (list boxes,
  chat, sonar/minimap zoom when the cursor is over them) and the `ScrollUp`/`ScrollDown`
  inputs, whose only gameplay reader is sprite-depth editing while placing an attachable
  item (§7). It does **not** cycle hotbar slots.
- Zoom while controlling is computed, not chosen: `DefaultZoom` (1.3 with mouse look,
  1.0 without) scaled by the screen (`g`), pulled toward `MinZoom` the further the cursor
  pushes the camera offset (up to 1000 px), with a small zoom-in bonus on screens below
  1080p; it eases 1/8 of the way per tick (§6).
- Free camera (no target): WASD/arrows (the movement bindings), Shift ×2, Ctrl ×0.5,
  wheel zoom about the cursor in 12 % steps, easing; middle-mouse pan only in the sub
  editor (§3.1, §3.6).

## 1. Terms and state

Units: world display units (pixels at zoom 1, y up), seconds. One tick = 1/60 s
(`dt`). "Per tick" rules run once per fixed update.

| State | Initial | Meaning |
|---|---|---|
| `P` | (0, 0), game screen: (−10, 50) | camera position (world, view centre) |
| `P_prev`, `z_prev` | = `P`, `z` | values at the start of the current tick, for interpolation (§12) |
| `z` | 1 × `g` (§12.3) | zoom (screen px per world unit) |
| `z_target` | = `z` | free-camera zoom target |
| `v` | (0, 0) | free-camera eased input direction |
| `T` | (0, 0) | follow target; **(0, 0) means "no target" (free mode)** |
| `A` | 0 | offset amount (px): how far the cursor may push the view |
| `o_prev` | (0, 0) | last unfrozen follow offset |
| `freeze` | false | set by UI each tick before the camera update; cleared after it |
| `s` | 0 | shake strength |
| `S` | (0, 0) | shake displacement of the current tick |
| `t_shake` | 0 | shake noise time |
| `r`, `ω` | 0, 0 | rotation (rad) and angular velocity of the spin spring |
| `lock` | 0 | movement lock timer (free-camera keyboard input ignored while > 0) |

Parameters (per camera; the game screen's camera keeps them for the whole session):

| Parameter | Default | Notes |
|---|---|---|
| `DefaultZoom` | 1.3 if `enablemouselook`, else 1.0 (read live) | console override clamped to [0.5, 2] |
| `MinZoom` | 0.1 | setter clamps to [0.001, 10]; lowered by the campaign intro (§10.3) |
| `MaxZoom` | 2.0 (sub editor 10) | setter clamps to [1, 10] |
| zoom smoothness `Kz` | 8 | min 0.01 |
| move smoothness `Km` | 8 | min 0.01 |
| free-camera speed factor | 1 | `setfreecamspeed` |
| spin damping / stiffness | 0.05 / 0.2 | both start at 0 and take these values at the end of the first update (only the very first tick differs) |

Global (all cameras): `followSub` (default true), `shakeDisabled` (default false).

**Zoom setter** (every assignment to `z`, including from other systems): clamp to
[`MinZoom`, `MaxZoom`] (lower bound 0.01 instead while debug draw is on), then the world
view rectangle is resized about its centre (`world-rendering.md` §2.1). Constants:

| Constant | Value |
|---|---|
| free move speed | 20 / z world units per tick-equivalent (× 2 Left Shift, × 0.5 Left Ctrl) |
| free velocity easing | `dt × 10` per tick |
| free zoom step | wheel delta / 1000 × z (one notch of 120 → +12 %) |
| free zoom easing | `dt × 10` per tick; with Left Ctrl `1 / (Kz × 10)` = 1/80 |
| cursor offset normaliser | 0.4 × W horizontally, 0.3 × H vertically |
| full zoom-out offset | 1000 px |
| small-screen zoom bonus | 0.3 × (1 − min(g, 1)) |
| follow easing | 1/`Kz` (zoom) and 1/`Km` (position) per tick |
| shake noise speed | `dt × 5` per tick; displacement scale 2; decay `dt × 2` per tick; off below 0.01 |
| death movement lock (multiplayer) | 2 s |

## 2. Free mode vs follow mode

The camera is in **follow mode** while `T ≠ (0, 0)`, else in **free mode**. Exact
equality with the origin is the switch: a view target exactly at world (0, 0) makes the
camera behave as free for that tick (derived quirk; reproduce by using the same test).

Who sets `T` (per tick, game screen camera stage, `game-loop.md` §2 step 11):
only when there is a controlled character **and** a light/LOS view target (§5).
Otherwise `T` keeps its last value.

Who clears `T` to (0, 0):
- `Controlled` changes from a character to none (the setter also clears the light view
  target; any change of `Controlled` closes the open health window);
- multiplayer only: the controlled character dies (§9.2);
- the controlled character is removed (disposed);
- a camera transition starts (§10);
- round end on a multiplayer client; unloading the submarines; entering `freecam`;
- the sub editor when it leaves character test mode.

The client's submarine position correction (`physics-body-net.md`) that teleports the
sub under the camera also moves `P` (and `T` when non-zero) by the same amount, so a
correction does not jolt the view. The sub used is the controlled character's sub, or
with no character the sub closest to `P`.

## 3. Per-tick camera update

Arguments: `allowMove`, `allowZoom`, `allowInput` (default true), `followSub`
(default: the global flag). Callers:

| Caller | allowMove | allowZoom |
|---|---|---|
| game screen tick (step 11) | true | cursor not over any UI element and not over an inventory |
| game paused (pause menu, settings menu, debug console open; single player or before a multiplayer round starts) | only when paused from the debug console | same |
| sub editor, a text input has keyboard focus | false | cursor not over UI |
| sub editor, Ctrl held while no entity drag is in progress (shortcuts) | false | cursor not over UI |
| sub editor, otherwise (any mode; Ctrl held **during** an entity drag included) | true unless a circuit box is open | cursor not over UI |

The editor mode (default, wiring, …) does not affect these arguments
(`sub-editor/01-screen.md`; applied 2026-12-21).

Order inside one update:
1. `P_prev ← P`, `z_prev ← z`. `lock ← lock − dt`. Movement `m ← (0, 0)`.
2. Free mode (§3.1) or, if `allowMove`, follow mode (§3.2). (Follow mode with
   `allowMove` false — e.g. while paused — moves and zooms nothing.)
3. Spin spring (§3.3).
4. Shake (§3.4).
5. `P ← P + m + S` (no validity check on this path). `freeze ← false`.

### 3.1 Free mode

1. Speed `u = 20 / z`.
2. If `allowMove` and not `freeze`:
   - if no text field has keyboard focus, `allowInput`, and `lock ≤ 0`: Left Shift held
     → `u × 2`; Left Ctrl held → `u × 0.5` (both: × 1); input direction `d` from the
     `Left`, `Right`, `Down`, `Up` bindings (`key-bindings.md`, defaults A/D/S/W; keys
     are summed, so opposite keys cancel; diagonals are not normalised); else `d = 0`;
   - `v ← lerp(v, d, dt × 10)`; `m = v × u × dt × speedFactor × 60`;
   - follow-sub: only on the game screen, with `followSub` and the game not paused:
     the submarine closest to the view centre (`Submarine.FindClosest`) adds its velocity
     × dt (converted to display units) to `m`, so the view rides along.
   (While `freeze` is set nothing moves and `v` keeps its value.)
3. If `allowZoom`:
   - `c` = cursor in world (screen → world with the transform of the last drawn frame,
     §12.1); `k = (c − P) × z`;
   - `z_target ← clamp(z_target + wheelDelta / 1000 × z, MinZoom', MaxZoom)` where
     `MinZoom' = MinZoom × 0.1` with debug draw, else `MinZoom`; `wheelDelta` = change of
     the accumulated wheel value since the previous input poll (positive = away from the
     user, zoom in);
   - Left Ctrl held: `z ← z + (z_target − z) / (Kz × 10)`; else `z ← lerp(z, z_target,
     dt × 10)` (both through the setter);
   - unless the F key is held: `P ← c − k / z` (the world point under the cursor stays
     under it, using the pre-zoom transform for `c`).

### 3.2 Follow mode

With `M` = mouse position in screen pixels, `W×H` = camera resolution:
1. `o = ((Mx − W/2) / (0.4 W), −(My − H/2) / (0.3 H))`; if `|o| > 1`, normalise.
   `λ = |o|` (raw cursor length, kept for step 6).
2. `o ← o × A`.
3. If the cursor is over any UI element and `A > 0` → `freeze ← true`.
4. If the health window, the command interface or a conversation dialog is open:
   `o ← 0`, `freeze ← false`.
5. If `freeze`: when `|o|² > 0.001`, `o ← o_prev`. Else `o_prev ← o`.
6. If `allowZoom`:
   - `q = min(|o| / 1000, 1)`;
   - `zs = lerp(DefaultZoom, MinZoom, q) × g`;
   - `κ = sqrt(λ)` if `enablemouselook`, else 0.3;
   - `z* = zs × (1 + lerp(0.3 × (1 − min(g, 1)), 0, κ))`;
   - `z ← z + (z* − z) / Kz` (setter clamps; so `z*` above `MaxZoom` is never reached).
7. (Not gated by `allowZoom`.) `z_target ← z`, so switching to free mode keeps the zoom.
8. `m = ((T + o) − P) / Km`.

Consequences: the camera centre converges on `T + o` and the zoom on `z*` geometrically,
1/8 of the remaining gap per tick (95 % after 23 ticks ≈ 0.38 s). The wheel is never
read in this mode. The horizontal offset saturates once the cursor is 0.4 W from the
centre (at 90 % of the width), the vertical one at 0.3 H; the clamp to unit length makes
the reachable offset a circle of radius `A`.

### 3.3 Spin spring (every update, both modes)

`r ← r + ω × dt`; `ω ← ω × (1 − 0.05)`; `ω ← ω − r × 0.2` (stiffness and damping are
per tick, not scaled by `dt`). `r` rotates the world transform (`world-rendering.md`
§2.1) and is **not** interpolated. Writers of `ω` and `r`: §11.

### 3.4 Shake (every update, both modes)

- `s < 0.01` or shake disabled: `S = (0, 0)`, `t_shake = 0` (`s` itself is left as is,
  so while disabled it does not decay).
- Else: `t_shake ← t_shake + dt × 5`; `S = (N(t_shake, t_shake, 0) − 0.5,
  N(t_shake, t_shake, 0.5) − 0.5) × s × 2`; `s ← lerp(s, 0, dt × 2)` (× 29/30 per tick).

`N` is Ken Perlin's improved 3-D noise (2002 reference permutation table, single octave,
cell index = integer part & 255, quintic fade, result mapped from [−1, 1] to [0, 1]) —
the same basis function that builds the cached table of `character-rendering.md` §6.9,
evaluated directly here (not through the table). Exact rules, including truncation toward
zero for negative inputs (irrelevant here: the timer is non-negative): `perlin-noise.md` §1.

`S` is **added to the position** (step 5), so shake displacements accumulate: in follow
mode the follow term pulls the view back by 1/8 of the error per tick; in free mode (and
in follow mode while paused, `allowMove` false) the view keeps the accumulated drift
(derived). `S` is also exposed to camera transitions (§10.1).

### 3.5 Freeze

`freeze` is set (before the camera update of the same tick) by:
- the inventory: a slot is selected, items are not being dragged into the world, and
  `min(|o_prev| / 1000, 1) ≤ 0.25` (i.e. the last unfrozen offset was at most 250 px);
- the character inventory: the cursor is inside an open sub-inventory's background frame;
- the follow update itself (§3.2 step 3).

Effect: follow mode keeps the previous offset (the view does not slide while the player
works in the inventory); free mode does not move. It is cleared at the end of each
update.

### 3.6 Sub editor extras

After its camera update the sub editor pans while the middle mouse button is held
(and no circuit box is open): `P.x ← P.x − Δmouse.x × dt × 60 / z`,
`P.y ← P.y + Δmouse.y × dt × 60 / z`. The game screen has **no** middle-mouse pan
(middle mouse is the `Command` binding there). Editors are otherwise free cameras.

## 4. Character camera inputs (local control, `game-loop.md` step 9)

Runs inside the controlled character's local control (`interaction.md` §2.2 step 7), only
when controls are not disabled, no input-blocking menu is open and no conversation dialog
is open. The character must be alive: a dead controlled character skips local control
entirely (§9.1).

### 4.1 Pressure zoom

If the character is not protected from pressure (`character-health.md` §12.1) and it is
outside any hull or its hull's lethal pressure is **> 0**: a timer `τ` grows by `dt`;
when `τ > 1`: `p` = hull lethal pressure (100 outside), strength `σ = clamp(p / 100, 0,
1)`, and `z ← lerp(z, DefaultZoom + max(p, 10) / 150 × U(0.9, 1.1), σ)` (setter clamps;
`U` = the client's unsynchronised RNG, `random.md`, one draw per tick). Otherwise `τ = 0`.
Note `DefaultZoom` here is **not** multiplied by `g`. The follow update of the same tick
then eases from this value (§3.2 step 6), so the zoom settles in between and jitters
every tick (worked example F).

Implosion: when the character's pressure timer reaches 100 (`character-health.md`
§12.2 step 3) the controlled character's camera gets `z ← 5`, clamped to `MaxZoom` (2).

### 4.2 Offset amount `A`

Each tick, in this order (the base write happens first, so the final lerp starts from the
base value, **not** from last tick's `A` — the "easing" is only one step):
1. Base: humanoid → `A = 250`; otherwise `A = clamp(mass, 250, 1500)`.
2. Target `a = 0`, then the first matching case:
   1. pause menu open → `A = a = 0`;
   2. the light view target is an item whose prefab has `focusonselected` →
      `A = a = offsetonselected × item multiplier × component multipliers` (§8);
   3. a held item has an aimable `Holdable` with `cameraaimoffset > 0` and `Aim` is held
      → `A = a =` the largest such offset;
   4. a selected item has an interface frame that should be drawn, no character view
      target, not incapacitated → `A = a = 0`, and the cursor is pinned to the character
      (± clamped mouse speed, `interaction.md` §14.3);
   5. `enablemouselook` off → `A = a = 0`;
   6. the light view target is this character:
      - pause menu open or incapacitated → `A = a = 0` (only when `dt > 0`);
      - cursor over UI → `a = A` (the base);
      - else if the cursor is farther than 1 m from the first limb → a visibility ray
        (`CheckVisibility`, filter as in `ai-pathfinding.md` §6.4 step 3) from the first
        limb to the cursor; `f` = hit fraction (1 when nothing is hit, or when the hit
        body is a structure that casts no shadow); `a = max(250, 500 × f)`;
      - else `a` stays 0.
3. `A ← lerp(A, a, 0.05)`.

Effective values for a human with mouse look on:

| Situation | `A` |
|---|---|
| cursor within 1 m of the first limb | 237.5 |
| clear line to the cursor (`f = 1`) | 262.5 |
| line blocked at `f ≤ 0.5` | 250 |
| line blocked at `f` = 0.8 | 257.5 |
| cursor over UI | 250 |
| aiming a scoped rifle (500) | 500 |
| interface open / mouse look off / pause | 0 |

### 4.3 Cursor

After the offset amount the cursor (world, or sub-local when inside a sub's hull) is
recomputed from the mouse with the last drawn transform, and again after the camera
update (step 11), still with the last drawn transform (§12.1).

## 5. Follow target `T` (game screen, step 11)

With a controlled character and a light view target `V`:
- `V` is the controlled character: `T` = its world position + its collider's network
  position error offset (display units), so the view follows the smoothed draw position
  after a correction. If the health window is open, the character is placed at 60 % of the
  screen width (window aligned left) or 40 % (aligned right); with a conversation dialog
  at 40 % of the height; with the command interface it stays centred. Shift:
  `T ← T − σ / z` where `σ = (screenTarget − (W/2, H/2))` with y negated (W/2, H/2 in
  integer pixels; current, not interpolated `z`).
- `V` is an item with a turret component → `T` = the turret's transformed barrel world
  position (`turrets.md` §3.2).
- Any other `V` → its world position.

`V` is the character (set after its local control each tick) unless a controller's
secondary use later in step 9 set it to the focus item (`interaction.md` §9.5 step 3,
§9.8). The controller also writes `T` = focus item position and eases `A` there by
`dt × 10`; the step-11 rule above overwrites that `T` in the same tick, and from the
second tick on §4.2 case 2 has already set `A` exactly (so the controller's ease is a
no-op).

## 6. Zoom while controlling a character

Steady-state zoom `z*` of §3.2 step 6, with `A` from §4.2. For quick reference
(`MinZoom` 0.1):

| g (resolution) | mouse look | cursor | `A` | `z*` |
|---|---|---|---|---|
| 1 (1920×1080) | on | centre | any | 1.3 |
| 1 | on | right edge, clear line | 262.5 | 0.985 |
| 1 | off | anywhere | 0 | 1.0 |
| 0.667 (1280×720) | on | centre | any | 0.953 |
| 0.667 | on | edge (`λ = 1`) | 250 | 0.667 |
| 0.667 | off | anywhere | 0 | 0.713 |
| 2 (3840×2160) | on | centre | any | 2.6 → clamped 2.0 |

Other zoom writers while controlling: pressure (§4.1), implosion (§4.1), transitions
(§10). Nothing else (no zoom-out for speed, hull size or vehicles; turrets and periscopes
zoom out only through their larger `A`, §8).

On screens with `g > 1.54` the mouse-look default (1.3 × g) exceeds `MaxZoom` 2 and is
clamped: the view shows more of the world than at 1080p (at 4K: 1920×1080 world units
instead of 1477×831) (derived).

## 7. The mouse wheel in gameplay

Exhaustive list of readers while a character is controlled on the game screen:
1. **Camera**: none (§3.2).
2. **`ScrollUp` / `ScrollDown`** (`key-bindings.md`, defaults: wheel up / wheel down;
   "held" = the wheel moved in that direction since the previous poll): read only by a
   held `Holdable` with `allowingamespritedepthediting` during its secondary use
   (placing an attachable item): a hit changes the sprite depth by ±0.01; after 0.5 s of
   continuous movement it changes at 0.1 per second; clamped to the item's editable range
   (defaults 0.6..0.9). Nothing else in vanilla code reads these inputs (no hotbar cycling,
   no fire-mode cycling: `NextFireMode`/`PreviousFireMode` default to M/N).
3. **UI under the cursor**: scrollable lists (crew list, chat, menus), the sonar display
   (wheel moves its zoom slider by delta / 1000 when the cursor is over the sonar view,
   `sonar.md`), the status monitor's map zoom (not in hull-status mode) when the cursor
   is over it.
4. Any input type the player rebound to the wheel (e.g. `Use` on wheel up) reads it as a
   one-frame press.

## 8. Controllers, periscopes, turrets, scopes

While a controller (periscope, turret console, camera monitor) focuses an item
(`interaction.md` §9.5): the view follows the focus item (turret: its barrel, §5), the
LOS view target is that item, and `A = offsetonselected × M_item × M_components`, where
`M_item` = the item's `offsetonselectedmultiplier` (default 1; saved; editable on
turrets in editors; raised by the `turretincreaseoffsetonselected` upgrade, `+4%` per
level, `upgrades.md`) and `M_components` = product over the focus item's components
(1 for all but turrets, whose factor is the `offsetonselectedmultiplier` of the first
loaded projectile item, else of the last fired one, else 1). This case precedes the
mouse-look check, so turrets pan and zoom out **even with mouse look disabled**.

Vanilla values (install, measured):

| Item | `offsetonselected` |
|---|---|
| `camera`, `surveillancecamera` (and one unnamed variant) | 500 |
| legacy searchlight | 515 |
| `depthchargetube`, legacy railgun | 700 |
| `chaingun`, `coilgun`, `pulselaser`, `fleshgun1`, `fleshspike1` | 750 |
| `searchlight` | 780 |
| `doublecoilgun`, `flakcannon`, `railgun` | 800 |

Aim offsets (`cameraaimoffset`, used while `Aim` is held, §4.2 case 3): the `scope` item
itself (500); `rifle` and `harpooncoilrifle` get 500 while a scope is attached (status
effects on their scope slot) and 0 when it is removed; a security talent item likewise.

Leaving the controller: the view target returns to the character in the next tick and
the camera glides back at 1/8 per tick; there is no snap.

## 9. Death, spectating, switching characters

### 9.1 Single player (no network session)

A dead controlled character stays `Controlled`, its local control no longer runs (dead
characters stop their update before it), and the light view target keeps pointing at it.
So the camera **keeps following the body** in follow mode, with the last `A` (no new
writes) and the cursor offset still applied; the wheel still does nothing (derived).
Switching to another crew member (`SelectNextCharacter` Z / `SelectPreviousCharacter` X,
or clicking the crew list) changes the target; the view glides to the new character at 1/8
per tick. Clicking refuses dead and unconscious members; the keys only skip rows of other
teams and removed characters, so they can select an unconscious member (and a dead one
during its 2-s row animation) — `crew-and-orders.md` §5.

### 9.2 Multiplayer client

On the controlled character's death: chat death notice, LOS disabled, `Controlled ←
none`, `T ← (0, 0)`, `lock ← 2 s` (keyboard camera movement ignored for 2 s so the view
does not fly off while the player was still holding movement keys), light view target
cleared. The camera is now a free camera (§3.1) with the zoom it had (`z_target` was
kept equal to `z`). While there is no controlled character:
- the "Follow submarine" tick box (`CamFollowSubmarine`) is shown and toggles the global
  `followSub`;
- clicking a crew member in the crew list moves `P` to that character's draw position
  (no follow; free mode continues);
- the client sends its camera position as the spectating position (two f32 in the
  `SpectatingPos` segment; also while the controlled character is dead) for the server's
  relevance checks (networking spec).
Respawn: a new controlled character sets `T` again next tick (follow resumes with a
glide from wherever the free camera was).

### 9.3 `freecam`

Console `freecam`/`freecamera` (a cheat command; not in the sub editor; a multiplayer
client only relays it to the server): stores the controlled character, sets `Controlled ← none` and `T ← (0, 0)`;
running it again re-controls the stored character if it is still alive. The camera is
the free camera of §3.1 meanwhile (wheel zoom works).

## 10. Camera transitions

### 10.1 Transition rules

A transition has a target entity, optional start and end alignments, wait `w`, pan
duration `D` (default 10 s), optional start/end zoom, `fadeOut` (default true),
`losFadeIn`, `allowInterrupt`, `removeControl` (default true), end wait 0.1 s, runs while
paused by default. Starting one stops any running transition (inheriting its remembered
controlled character). Its coroutine:
1. Remembers `Controlled`; if `removeControl`, disables LOS and sets `Controlled ← none`
   (again whenever something re-controls a character during the transition).
   `T ← (0, 0)`.
2. `z0` = start zoom or the current `z`; `z1` = end zoom or 0.5. `t` runs from `−w` to `D`;
   `p = max(t, 0) / D`.
3. Each step: bounds = the target's position, or for a submarine its border rectangle;
   an alignment maps to a point of the bounds: x from left (−1) to right (+1), y from top
   (−1, the world-space maximum y) to bottom (+1); centre = (0, 0).
   - start = start alignment point, or the camera position at the start shifted by how
     far the target moved since;
   - end = end alignment point, or the remembered character's position, or the target's;
   - `P ← smoothstep(start, end, p) + S` (absolute, so shake does not accumulate here);
     `z ← smoothstep(z0, z1, p)` (setter clamps; not scaled by `g`);
   - fade to black: when `fadeOut` and `p > 0.9`, overlay alpha `(p − 0.9) × 10`;
   - LOS ramp when `losFadeIn` (`world-rendering.md` §5.5);
   - Escape ends the pan early when `allowInterrupt`;
   - leaving the game screen ends the transition (overlay cleared).
4. End wait (0.1 s): `P ← end`, `z ← z1` each step.
5. Overlay cleared, LOS on with alpha 1 (not in dev mode), `Controlled ←` the remembered
   character if it still exists. The follow camera then takes over from the end position
   and zoom (it eases from `z1` to `z*` at 1/8 per tick).

`smoothstep(a, b, x) = a + (b − a) × (3x² − 2x³)` with `x` clamped to [0, 1].

### 10.2 Uses

| When | Target | Start → end | Zoom | Other |
|---|---|---|---|---|
| SP/MP campaign, first round (or reset) | controlled character | camera → character | intro zoom (§10.3) → 1.0 | wait 1 s, pan 5 s, no fade, LOS fade-in, interruptible, control kept |
| SP campaign, later rounds | controlled character (or main sub) | camera → character | 0.5 → 1.0 | pan 5 s, no fade, LOS fade-in only with a character, interruptible |
| MP campaign, later rounds | main sub | camera → the controlled character (remembered at the start), else the sub | 0.5 → 1.0 | pan 5 s, no fade, LOS fade-in, interruptible, control removed during the pan |
| SP campaign round end (not the final one) | main sub | camera → sub bottom-centre (leaving a location) or centre | current → 0.5 | pan 5 s (`EndTransitionDuration`), no fade |
| multiplayer round end cinematic | reference sub | sub centre-left → centre-right | current → 0.5 | pan 10 s, fade out |
| tutorial end, end-mission boss cinematics | sub / boss | see source | 0.3–0.1 × UI y-scale | spectacle only |

The multiplayer campaign uses the same start transitions (`world-rendering.md` §5.5).

### 10.3 Campaign intro zoom

First round: `P` = centre of the start outpost's (else the main sub's) docked borders;
`zi = 0.8 / (max(border width, height) / W)`; `z ← MinZoom ← min(zi, MinZoom)`.
**`MinZoom` stays lowered for the rest of the session** (the camera object persists), so
with a very large outpost (`zi < 0.1`) mouse-look zoom-out later goes below 0.1 (derived).

### 10.4 End mission

Three looks at the boss (`missions.md` §7.14), each a transition of §10.1 with the boss as
target and end alignment *centre*, no fade to black, no sight ramp, control removed, not
interruptible, **stopped while the game is paused**:

| Phase entered | Starts after | Pan | Zoom | Stays |
|---|---|---|---|---|
| no item destroyed | 3 s | 8 s | 1 → 0.3 × UI y-scale | 3 s |
| all items destroyed | 5 s | 5 s | 1 → 0.4 × y-scale | 7 s |
| boss killed | 3 s | 3 s | current → 0.1 × y-scale | for good |

The HUD is not switched off: without a controlled character its own parts are gone, the crew
list and the chat stay. While a look runs the released character is a bot of the crew. The
last look never gives the control back, so nobody is "last controlled" in the save of the
campaign's end (`round-flow.md` §10).

## 11. Shake and spin sources

All client-side; most only when the local controlled character is involved.

| Source | Condition | Effect |
|---|---|---|
| explosion (`attacks-and-explosions.md` §10) | always (every machine computes it) | `s ←` shake × max((range − d) / range, 0), `d` = \|`P` − centre\| / 2 — an **assignment**, can lower a stronger shake |
| submarine impact (`physics.md` §6.7.7) | controlled character in that sub, its knockback cooldown ≤ 0 | `s ← max(impact × 10, s)`; player sub not docked to a non-player sub: `ω ← clamp(0.1 × (Δx / (w/2) × Iy − Δy / (h/2) × Ix), −1, 1)` with Δ = impact point − body centre (sim), w, h = border size (sim), I = impulse |
| level side bounds push (`physics.md` §6.8.2) | controlled character in that sub, sub more than 30 000 px beyond a side edge | `s ← max(s, min(F × 0.0001, 5))`, F = 0.5 × d newtons (d = distance past the margin, plus the quadratic term) |
| crush-depth wall damage (`physics.md` §6.8.5) | controlled character in that sub, per wall that **passed the chance draw** of a depth-damage pass (also walls not past their crush depth, ratio 0 → 10) | `s ← max(s, lerp(10, 50, past-crush ratio))` |
| limb impact (`ragdoll.md` §8.3) | controlled character | `s ← min(max(strongest impact, s), 3)` |
| water flow on limbs (`ragdoll.md` §7.4) | controlled character in water | `s ← max(s, min(\|F\| / 10, 5) × fraction of limbs in water)` |
| docking (`docking-port.md` §5 step 9) | controlled character in either sub | `s ←` \|velocity difference\| (assignment) |
| level trigger with `camerashake` | triggerer is the controlled character or its sub | `s ← max(s, value)` |
| psychosis fake impact (`afflictions.md` §7.3) | controlled character | `s ← lerp(0.1, 1, strength / 100) × 10`; `ω ← U(−i, i)` with that `i` |
| status effect `camerashake` (character property) | target is the controlled character | `s ← value` (invalid floats ignored) |
| status effect `collapseeffectstrength` | target is the controlled character, a level is loaded | `s ← max(c³ × 100, s)`; `r ← c × (P(T × 0.01, T × 0.05) − 0.5)` (`P` = cached noise table of `character-rendering.md` §6.9, `T` = total time); level chromatic aberration `c × 50` |
| end-mission cinematic | while it runs | `s ← clamp(timer³, 5, 200)` |
| console `shake` | — | `s ← 10` |

Breach explosions (`wall-damage.md`), docking sparks, turret recoil "explosions" and
other `<Explosion>` elements reach the camera only through the explosion row.

Spin magnitude (derived from §3.3): `ω = 0.2` peaks at `r ≈ 0.034` rad after 21 ticks;
`ω = 1` peaks at `r ≈ 0.17` rad (≈ 10°).

## 12. Interpolation, drawing and resolution

### 12.1 Per frame

Each drawn frame builds the transform from `lerp(P_prev, P, α)` and `lerp(z_prev, z, α)`
(`α` = accumulator / step, frozen while paused) and the current, uninterpolated `r`
(`world-rendering.md` §1.4, §2.1). All screen↔world conversions during the next ticks
(cursor world position, free-camera zoom anchor) use this last drawn transform.

Because `P_prev`/`z_prev` are captured at the start of the camera update (step 11),
changes made earlier in the same tick (pressure zoom, implosion zoom, a transition step
that ran before the screen update, position corrections) are not interpolated: they
become the "previous" value at once (derived).

### 12.2 Entering the game screen

`P ←` the controlled character's position, else the main sub's position, and the
transform is rebuilt (interpolated, so the very first frame can still blend from the old
`P_prev`) (derived).

### 12.3 Resolution

At construction and whenever the backbuffer size changes: `z`, `z_target` and `z_prev`
are multiplied by `g_new / g_old` (`world-rendering.md` §2.2).

### 12.4 Listener

Each frame the sound listener is placed at the controlled character's view target (or
the character), else at the view centre, at depth `−100 / z` (`world-audio.md`).

## 13. Settings and commands

| Name | Kind | Effect |
|---|---|---|
| `enablemouselook` (default true) | setting (`settings.md`) | `DefaultZoom` 1.3 vs 1.0; mouse-look offset (§4.2 case 5); small-screen bonus exponent (§3.2 step 6) |
| key bindings `Up`/`Down`/`Left`/`Right` | setting | free-camera movement |
| Follow submarine tick box | multiplayer spectator UI | global `followSub` |
| `followsub` | console | toggles `followSub` |
| `togglescreenshake` | console | toggles `shakeDisabled` (no settings-menu option exists) |
| `setfreecamspeed [speed]` | console | free-camera speed factor (default 1) |
| `camerasettings [default zoom] [zoom smoothness] [move smoothness] [min zoom] [max zoom]` | console | sets those parameters (its help text claims a default zoom of 1.1; the real default is §1) |
| `freecam` / `freecamera` | console | §9.3 |
| `shake` | console | `s ← 10` |
| debug draw | console | zoom floor 0.01 (free camera 0.1 × `MinZoom`) |

## 14. Worked examples

A. **Mouse look, 1080p, cursor to the right edge.** Cursor (1920, 540): `o = (1.25, 0)`
→ normalised (1, 0), `λ = 1`. Clear line → `A = 262.5`, `o = (262.5, 0)`. `q = 0.2625`,
`zs = 1.3 − 1.2 × 0.2625 = 0.985`, bonus 0 → `z* = 0.985`. From rest at 1.3 the zoom
after one tick is `1.3 + (0.985 − 1.3)/8 = 1.2606`; the centre moves 262.5/8 = 32.8 px
right. The character ends up 262.5 px left of the screen centre × 0.985 = 259 screen px.

B. **Mouse look off, 1280×720.** `g = |(1280, 720)| / |(1920, 1080)| = 0.6667`; `A = 0`;
`z* = 1.0 × 0.6667 × (1 + lerp(0.1, 0, 0.3)) = 0.6667 × 1.07 = 0.7133`.

C. **Railgun via periscope, 1080p, cursor at the right edge, mouse look on.**
`A = 800`; `o = (800, 0)`; `q = 0.8`; `z* = lerp(1.3, 0.1, 0.8) = 0.34`. View centre =
barrel + 800 px. With mouse look off: `z* = lerp(1.0, 0.1, 0.8) = 0.28`.

D. **Scoped rifle.** Aim held, cursor at the edge: `A = 500`, `z* = lerp(1.3, 0.1, 0.5) =
0.7`; releasing Aim returns `A` to 262.5 at once and the zoom eases back.

E. **Inventory freeze.** Cursor on an inventory slot with a selected slot, last offset
262.5 px (> 250) → no freeze, the view may still slide; with the cursor near the
character (`A = 237.5`, last offset ≤ 237.5) → frozen.

F. **Pressure, unprotected in a hull with lethal pressure 100 (1080p, cursor centre).**
After 1 s: `z ← 1.3 + 0.667 × U(0.9, 1.1)` ∈ [1.9, 2.03] → clamped ≤ 2, then the follow
step: `z + (1.3 − z)/8` ∈ [1.825, 1.9125]; a new random value every tick (visible
jitter). Lethal pressure 30: `σ = 0.3`, the end-of-tick zoom settles near 1.436.

G. **Explosion shake.** `camerashake` 50, range 1000, camera 400 px away: `d = 200`,
`s = 50 × 0.8 = 40`; falls below 0.01 after 245 ticks (≈ 4.1 s).

H. **Multiplayer death.** Zoom 1.0 at death; free camera with `z_target = 1.0`; W held
for the next 2 s does nothing (`v` eases to 0); afterwards W moves the view at
`20 / 1.0` units per tick (1200 px/s), the wheel zooms in 12 % steps.

I. **Implosion (single player).** Timer reaches 100: `z ← 5 → 2`; the character dies;
the camera keeps following the body and eases back toward `z*` (§9.1).

## 15. Implementation notes for Abyssal

- The camera is client view state (`crates/abyssal/src/view`), updated once per fixed
  tick at the camera stage, after the simulation step that produced the controlled
  character's state; the renderer gets the interpolated transform per frame through the
  snapshot (`docs/ARCHITECTURE.md` §9). It never mutates the `World`.
- The offset-amount inputs (§4.2 ray, pressure zoom §4.1) need simulation data (hull
  lethal pressure, physics ray); compute them where local control runs and pass them in.
- Free and follow modes are one camera with the `T = (0, 0)` switch, not two cameras: the
  zoom target hand-over (§3.2 step 7) and the shake accumulation depend on it.

## 16. Test plan

Unit tests (hand-written inputs, no install):
1. Free mode: speed with Shift/Ctrl/both; velocity easing; diagonal not normalised;
   movement lock; follow-sub velocity added only when not paused; wheel step 120 → +12 %
   of the current zoom; Ctrl zoom easing 1/80; cursor anchor keeps the world point
   (F suppresses it); zoom clamps (debug floor).
2. Follow mode: offset normalisation (edge values 1.25 / 1.667 → unit circle); worked
   examples A–D exactly; zoom target forced to `z`; wheel ignored; `allowZoom` false keeps
   `z` but still moves; `allowMove` false moves nothing; health/conversation shift of `T`;
   freeze keeps `o_prev`; mode switch at `T = (0, 0)` including the origin quirk.
3. Offset amount selection: every case of §4.2 in order, the table values, the
   reset-then-lerp quirk, focus items with multipliers (turret ammo factor), mouse look
   off with a turret.
4. Pressure zoom with a seeded RNG: timer gating at 1 s, `> 0` threshold, strength,
   example F; implosion clamp to `MaxZoom`.
5. Shake: decay count of example G; noise evaluated at known `t` against a reference
   implementation of improved Perlin noise; disabled → `S = 0` and `s` unchanged;
   explosion assignment vs `max` writers.
6. Spin spring: peak values of §11 for `ω` 0.2 and 1.
7. Transitions: smoothstep path, alignment mapping (top = world max y), end wait,
   interruption, control restored, intro `MinZoom` persistence.
8. Interpolation: `P_prev` capture point; pre-update zoom writes not interpolated.

Parity / screenshot checks (with the install, `#[ignore]`): run a scripted single-player
round in Abyssal and compare view framing against original screenshots at the cursor
positions of examples A–D (`world-rendering.md` screenshot harness).

## UNVERIFIED (needs the running game)

1. Single-player death camera (§9.1): die in a single-player mission and check that the
   view keeps following the body with mouse-look offset and no wheel zoom.
2. Wheel delta per notch on Linux builds (`world-rendering.md` UNVERIFIED 8): free-camera
   zoom step per notch; compare a few notches against screenshots.
3. Pressure zoom jitter (§4.1, example F): stand outside without a suit and check the
   per-frame zoom jitter is visible as derived.
4. 4K framing (§6): at 3840×2160 with mouse look on, the character view should show the
   1080p "zoom 1" area (zoom clamped at 2).
5. Shake drift in free mode (§3.4): trigger `shake` from the console in `freecam` and
   check that the view ends displaced rather than returning.

## Implementation status (Abyssal)

Implemented (2026-12-20; `crates/abyssal/src/view/camera.rs` `GameCamera`,
`view/camera_link.rs`, sim side `crates/abyssal-sim/src/sim/camera.rs`; `abyssal play
--sub <name>`):
- §1–§3: one camera with the `T = (0, 0)` switch; free mode (§3.1: speed, Shift/Ctrl,
  eased velocity, lock timer, wheel step about the cursor with the last drawn transform,
  Ctrl easing 1/80, F suppresses the anchor, debug floor); follow mode (§3.2 steps 1–8:
  normalised cursor offset, freeze, no offset while the health window is open, computed
  zoom, zoom target hand-over, 1/8 position easing; the wheel is never read); spin spring
  (§3.3, zero parameters on the first update); Perlin shake added to `P` (§3.4);
  interpolation of `P`/`z` per frame and cursor conversions with the last drawn transform
  (§12.1); resolution change (§12.3); initial position at the controlled character
  (§12.2); listener at the view target or the character, z from the current zoom (§12.4).
- §4: offset amount cases 1–6 with the reset-then-lerp step (pause never applies: the
  view has no pause menu); visibility ray from the first limb (structures without
  shadows count as clear); pressure zoom with the client RNG and the implosion zoom.
- §5, §8: the view target is the controller's focus item from the simulation
  (`Interactor::camera`, turrets: barrel pivot); its `offsetonselected`. The health window
  shift assumes the window is aligned left (character at 60 % of the width).
- §9.1 (single player: the camera keeps following a dead controlled character), §9.3
  (`freecam` equivalent: developer key Q, below).
- §11: explosions (assignment, distance halved; a non-positive `camerashakerange` gives
  no shake, decision 2), submarine impacts on the controlled character's sub (`max`, spin
  from the impact point, body centre and the hulls' bounding box as border size; events
  `CameraImpacts` from `sub_contact.rs`).

Level sources (2026-12-21): the level side bounds push (`min(force × 0.0001, 5)`, force from
Abyssal's approximated push — must become the exact F of `physics.md` §6.8.2) and the
crush-depth wall damage (`lerp(10, 50, ratio)` per damaged wall — must be per wall that passed
the draw, §6.8.5) reach the camera as
`s ← max(s, …)` when the controlled character is in that sub (`sim/sub_level.rs`
`LevelCameraShakes`, `view/camera_link.rs`); level impacts shake through the submarine
impact row (`ApplyImpact`).

Abyssal developer keys (decision 1): `play --dev` enables Q (cycle control through the
crew and spawned characters and the free camera, like `freecam`) and middle-mouse panning
of the free camera. Without `--dev` the view starts controlling the captain and the
camera can only follow; `--camera X,Y,ZOOM` (scripted screenshots) starts the view free
as before (wheel zoom and WASD work there).

The spin rotation turns every world pass and the cursor's screen ↔ world conversion
(`Camera::rotation`, 2026-12-22); HUD elements anchored in the world (`HudCamera`: name tags,
labels) do not turn with it yet.

Not yet: the item multiplier `offsetonselectedmultiplier` and the
turret ammo factor (§8) count as 1; of the §11 sources docking and the console's
`shake`; camera transitions (§10) other than
the opening and closing pans of a round (`view/cinematics.rs`) and the looks of the end mission
(§10.4, `view/end_scene.rs`, with the collapse's shake and turn);
multiplayer death/spectating (§9.2); console commands (§13); sub editor (§3.6);
`followSub` (the view draws in submarine 0's frame, so following the sub is implicit).
"Aimable" Holdables (§4.2 case 3) are read as any Holdable-family component (`holdable`,
`meleeweapon`, `rangedweapon`, `repairtool`, `throwable`); `cameraaimoffset` is a float
property (the status-effect property table had it as a vector; fixed).

Tests: `view::camera::tests` (worked examples A–D, F, G, offset table, free-mode keys and
wheel, follow mode rules, freeze, origin quirk, spin peaks, shake noise against the
reference noise, interpolation, resize, health-window shift).

## Decisions for the user

1. **Debug free camera while controlling a character.** The original has no wheel zoom
   with a character. Options: (a) match exactly: the wheel never zooms while a character
   is controlled; a free camera only through an equivalent of the `freecam` console
   command (detaches control); (b) additionally keep a developer-only toggle (e.g. a
   debug key or a `--dev` flag) that detaches the camera for inspection without losing
   control. Recommendation: (a) by default, with (b) only behind an explicit dev flag.
2. **Explosion shake with a zero `camerashakerange`.** At distance exactly 0 the
   original computes 0/0 and the camera position becomes NaN (the view breaks for the
   rest of the round). Reproduce, or treat a non-positive range as "no shake"?
   Recommendation: guard it (no observable difference in any working case).
3. **Screen shake setting.** The original offers shake toggling only via the console.
   Add a settings-menu option (accessibility), or keep console only? Recommendation: keep
   console only for parity; revisit with the launcher's own settings.

**Decided (user, 2026-12-20):** all three recommendations — 1: (a) by default, the
developer free-camera toggle only behind an explicit dev flag; 2: a non-positive
`camerashakerange` means no shake; 3: shake toggling stays console-only.

## Ledger notes (to apply)

- `ledger/root.toml`, `C/Camera.cs`: notes → "Transforms, zoom limits, global zoom scale
  (spec: docs/specs/world-rendering.md §2.1–§2.2); free/follow update, offset, zoom,
  shake, spin, interpolation, freeze (spec: docs/specs/camera.md §1–§3, §12)". Status
  stays `studying` until implemented.
- `ledger/root.toml`, `C/CameraTransition.cs`: `todo` → `studying`, source `reference`,
  notes "Camera transitions: smoothstep pan/zoom, alignments, end wait, control restore
  (spec: docs/specs/camera.md §10; LOS ramp: world-rendering.md §5.5)".
- `ledger/screens.toml`, `S/Screens/GameScreen.cs`: add "Camera target rules (spec:
  docs/specs/camera.md §2, §5)".
- `ledger/characters.toml`, `C/Characters/Character.cs`: add "Camera inputs of local
  control: pressure zoom, offset amount, death/dispose target reset (spec:
  docs/specs/camera.md §4, §9)".
- `ledger/items.toml`, `S/Items/Components/Machines/Controller.cs` and
  `S/Items/Components/Holdable/Holdable.cs`: add "camera offset (spec:
  docs/specs/camera.md §8)" / "camera aim offset, wheel sprite-depth editing (spec:
  docs/specs/camera.md §7, §8)".
- `ledger/gamesession.toml`: `SinglePlayerCampaign.cs`, `MultiPlayerCampaign.cs`
  transition use (spec: docs/specs/camera.md §10.2–§10.3).
- `docs/specs/world-rendering.md` §2 (to add when no other session is editing it): a
  pointer "Gameplay behaviour in detail: `camera.md`"; its §2.4 phrase "eased by 0.05 per
  update" describes the offset amount, which is reset to its base every tick (camera.md
  §4.2).

# Character animation (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how the original
turns a character's movement input into forces, torques, pull-joint targets and
collider velocities on its ragdoll every tick: the shared animation controller (state,
choice of animation parameters, speeds, using and holding items, ladders), the
humanoid controller (walk, run, crouch, swim, climb, falling prone, CPR, dragging,
flipping) and the fish controller used by monsters (swimming sine wave, walking
monsters, flipping and mirroring). Hook points (step sounds, item holding, health
penalties, AI steering) are named, not specified.

The ragdoll itself (bodies, joints, colliders, floor detection, collider levitation,
water and gap forces, impacts, stun) is `ragdoll.md`; the XML parameters this spec reads
are `character-params.md`. Tick order is `game-loop.md` §2, §4, §5; this spec refines
only what happens inside `TickSet::Characters`, `TickSet::Animation` and
`TickSet::PostPhysics` (§2). Written in our own words; no code copied. "Derived" =
follows from reading the reference source; nothing here has been traced in the running
game yet (§21 says how).

Related: `physics.md` (units §1.1, bodies §3.7, force helpers §6.6), `ragdoll.md`,
`character-params.md`, `random.md` (synced stream, used by CPR), `game-loop.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`F/` = `Libraries/Farseer Physics Engine 3.5/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`, `X/` = `Libraries/XNATypes/`.

## Sources

- `S/Characters/Animation/AnimController.cs` (shared state, parameter selection,
  speeds, use/hold item, hand IK, ladders, temporary animations, constant torque)
- `S/Characters/Animation/HumanoidAnimController.cs` (stance, walk cycle, swim, foot
  IK, falling prone, CPR, dragging, flip)
- `S/Characters/Animation/FishAnimController.cs` (monster swim and walk, mirror, flip)
- `S/Characters/Animation/Ragdoll.cs` (movement fields, target clamp, `MoveLimb`,
  collider switch, collider bottom, flip of joints, `TrySetLimbPosition`)
- `S/Characters/Limb.cs` (`MoveToPos`, pull joint, mirroring, stuck limbs)
- `S/Characters/Character.cs` (input → target movement, `ApplyMovementLimits`,
  `CanRun`, facing, speed multipliers), `S/Characters/AICharacter.cs` (simple physics)
- `S/Characters/Params/Animation/AnimationParams.cs`, `HumanoidAnimations.cs`,
  `FishAnimations.cs` (field names, defaults; see `character-params.md`)
- `S/Physics/PhysicsBody.cs` (`MoveToPos`, `SmoothRotate`, `ApplyForce`, `ApplyTorque`)
- `F/Dynamics/Joints/FixedMouseJoint.cs` (pull joint defaults)
- `X/MathHelper.cs`, `L/Utils/MathUtils.cs` (smooth step, rounding, triangle solve,
  inverse lerp)
- `S/Screens/GameScreen.cs` (where the animation passes run)
- `C/Characters/Animation/Ragdoll.cs` (footstep sound selection; client only)

---

## 1. Conventions and helper operations

### 1.1 Units and time

- Positions in sim metres (`physics.md` §1.1): 100 px = 1 m. Ragdoll positions are
  physics-world positions: sub-local hidden coordinates when inside a submarine,
  world coordinates outside (`physics.md` §6.5).
- **Most animation work is per tick and ignores dt**: walk-cycle advance, movement
  smoothing, pull-target smoothing, torques. Only timers (use-item, death, falling
  prone, swim-state lock, CPR) count dt. At a fixed 60 Hz tick this is the original's
  behaviour; Abyssal must keep the per-tick form (a dt-scaled rewrite changes results).
- XML angles are degrees, converted to radians on load unless noted; the exceptions
  are flagged in the text (§6.8, `character-params.md`).
- `Dir` is +1 facing right, −1 facing left. Characters start facing right.

### 1.2 Smooth step ("lerp factor")

Wherever this spec says "smooth toward x with factor t", the value moves by
`s(t) = 3t² − 2t³` of the remaining gap, with t clamped to [0, 1]; t = 0 leaves the
value, t = 1 snaps exactly to x. It is evaluated in double precision and rounded to
single at the end; vectors are smoothed per component. Useful values:

| t | s(t) | used for |
|---|---|---|
| 0.3 | 0.216 | swim and climb movement |
| 0.4 | 0.352 | human `movementlerp` default |
| 25·dt = 0.41667 | 0.37616 | held-item rotation |
| ≥ 1 | 1 | snap |

Plain "linear lerp" is said explicitly where it is used instead.

### 1.3 Pulling a body toward a point

`pull(body, target, k, point)`: an impulse is applied at `point` (default: the body
centre) equal to `mass · ((target − point)·k − 0.5·v)`, v = the body's linear velocity.
The resulting velocity change `(target − point)·k − 0.5·v` does not depend on mass. It
is rejected (no effect) when |target − point| > 100 m or any value is invalid. Applied
off-centre it also spins the body. No dt.

`MoveLimb(limb, target, k, fromCentre = false)` is `pull` with `point` = the limb's
pull anchor (its `pullpos` attribute in body space, scaled and mirrored, see
`ragdoll.md` §3) or the body centre when `fromCentre`.

### 1.4 Rotating a body toward an angle

`rotate(body, θ*, k, wrap = true)`: predicted angle θₙ = θ + ω/60 (always the constant
1/60, not dt). Error e = the shortest signed angle from θₙ to θ* when wrapping, else
`clamp(θ* − θₙ, −π, π)`. Torque `τ = mass · e · 60 · k/100`. Kinematic bodies instead
get ω = e·60·k/100. Callers that already pass `limb mass · c` as k therefore produce a
torque proportional to mass².

### 1.5 Pull joints

Every limb has one single-body mouse joint (`physics.md` §3.7): anchor A = the limb's
pull position on its body, anchor B = a target in physics-world space. Defaults:
disabled, 5 Hz, damping ratio 0.7, max force 1000 × limb mass. Setting B more than
50 m from A, or to an invalid value, is refused (logged). "Reset pull joints" only
disables them: B stays where it was, so a joint enabled again in the same tick goes on from
its last target (§16.3 step 6 smooths that target). Only a limb that is *placed* without lerp
(§15 step 4) gets B := A. Animation code sets B and enables the joint; the solver then
pulls the body like a damped spring.

### 1.6 Small math helpers

- `roundToStep(v, d)`: truncate toward zero to a multiple of d.
- `angle(v)` = atan2(v.y, v.x). `up(θ)` = (sin(−θ), cos(−θ)) = (−sin θ, cos θ).
- `triangleAngle(a, b, c)`: angle opposite side a by the law of cosines; when the
  triangle is impossible (NaN) the result is **1.0 rad**.
- `inverseLerp(lo, hi, v)` is clamped to [0, 1]; when lo = hi it is 1 if v ≥ hi, else 0.
- `swap(v)` exchanges x and y.

### 1.7 Per-tick limb flag "disabled"

Each limb has a per-tick flag set by item and hand code earlier in the tick (holding,
aiming, using, CPR, dragging) meaning "the stance code must not move this limb". The
stance code checks it; the end of every humanoid update clears it on all limbs (§5
step 15). The fish controller clears it the same way (§16).

---

## 2. Where animation runs in the tick

Order from `game-loop.md` §2, with the animation-relevant work:

| Original step | Abyssal set | Animation work |
|---|---|---|
| 9 Characters | `TickSet::Characters` | input or AI → `TargetMovement`, crouch flag, `TargetDir` (§4); item use calls `UpdateUseItem`/`HoldItem` (§12), which mark limbs disabled and queue holds |
| 12 Previous transforms | `TickSet::CapturePrevious` | ragdoll bodies store previous transform (`ragdoll.md` §11) |
| 14 Character animation | `TickSet::Animation` (1st) | for each enabled, non-frozen character in character-list order: refresh temporary animation swaps (§3.9), the controller update (§5 humanoid / §16 fish), rope state check |
| 15 Ragdolls | `TickSet::Animation` (2nd) | `ragdoll.md` §5: hull/water/floor detection, **collider levitation** (sets the collider's Y velocity after the controller set its X velocity), water and gap forces |
| 16 Submarines | `TickSet::Animation` (3rd) | — |
| 17 Physics step | `TickSet::Physics` | — |
| 18 Post-step animation | `TickSet::PostPhysics` | for each enabled, non-frozen character: place queued held items (§12.2) |

Within `TickSet::Animation` the three passes are strictly sequential: all characters'
controllers, then all ragdolls, then all submarines. Characters that are disabled
(by distance, `game-loop.md` §4.1) or frozen are skipped in both animation passes.

---

## 3. Shared controller state

### 3.1 Movement fields (stored on the ragdoll)

- `TargetMovement` (m/s, vector): what the character wants. Writing it ignores
  invalid values and clamps each component to ±20 m/s. Reading it returns the network
  correction override when one is set (multiplayer steering), else the stored value.
  Some writers (CPR, steep-slope push, dragging) write the stored value directly,
  bypassing the override.
- `movement` (m/s): the smoothed value that actually drives the collider.
- `TargetDir`, `Dir`: wanted and current facing. Facing changes only by flipping (§15,
  §16.6).
- Floor and water state (`floorY`, `standOnFloorY`, floor normal, `onGround`, `inWater`,
  `headInWater`, `surfaceY`, `Stairs`, ignore-platforms flag) come from the ragdoll
  update of the **previous** tick (`ragdoll.md` §6–§7), because the controller runs
  before the ragdoll pass.
- `ColliderHeightFromFloor` (m) = XML px / 100 × ragdoll `jointscale` (human 140 px ×
  0.5 = 0.70 m): the gap between the collider's bottom and the floor, where the legs
  hang.
- `levitatingCollider` (default on): lets the ragdoll pass float the collider.

### 3.2 Animation state

`Anim` ∈ {None, Climbing, UsingItem, Struggle, CPR, UsingItemWhileClimbing}.
"Using an item" = UsingItem or UsingItemWhileClimbing; "climbing" = Climbing or
UsingItemWhileClimbing. Starting item use while climbing gives
UsingItemWhileClimbing, and starting to climb while using does too; stopping either
part returns to the other part (or None). Other starts and stops just set or clear.

### 3.3 Which parameter set is current

1. A forced animation type (editor, status effects) wins.
2. Else, in water **or** the ragdoll cannot walk (`canwalk` false): swim params —
   SwimFast if moving fast, else SwimSlow.
3. Else grounded params: a crouching humanoid uses Crouch; otherwise Run if moving
   fast, else Walk.

"Moving fast" (speed multipliers are already inside `TargetMovement`, so the
thresholds are plain):

| Situation | Test | Human threshold |
|---|---|---|
| in water or cannot walk | \|TargetMovement\| > (SwimSlow.speed + SwimFast.speed)/2 + 0.0001 | 2.0 m/s |
| climbing | \|TargetMovement.y\| > (Walk.climbspeed + Run.climbspeed)/2 | 1.5 m/s |
| otherwise | \|TargetMovement.x\| > (Walk.speed + Run.speed)/2 | 3.2348164 m/s |

A variant used by AI compares against the average × speed multiplier after the
temporary speed limits (§4.2).

"Moving backwards": not in water, sign(TargetMovement.x) = −Dir, not climbing, and the
current params are not a non-flipping fish grounded set.

### 3.4 Pose getters

Each is "not set" when its param set is missing or the value is NaN:

- head height = **grounded** `headposition` × jointscale (grounded even while swimming;
  the floor ray uses it);
- torso height = grounded `torsoposition` × jointscale;
- head angle / torso angle = **current** params angle (radians; NaN = not set);
- step size = grounded `stepsize` × jointscale (vector);
- `WalkPos`: the walk-cycle phase in radians, unbounded.

Human (jointscale 0.5): walk head 1.60 m, torso 1.25 m, step (0.50, 0.195) m; run
1.5757 / 1.2265 / (0.65, 0.25); crouch 1.3944 / 0.9739 / (0.4383, 0.2399).

### 3.5 Floor helpers

- Height above floor = collider bottom − `floorY`. "Above floor" = that height >
  −0.1 m (margin for closing hatches).
- Collider bottom (`ragdoll.md` §6.4): collider X; the lowest point of the collider's
  fixtures minus `ColliderHeightFromFloor` only while the character is alive, not
  stunned and not incapacitated. For a standing upright human that is the floor.
- Flip lock: `LockFlipping(t = 0.2 s)` forbids flipping until game time + t.

### 3.6 Speeds

- Walk/Run speed = `movementspeed`, × `backwardsmovementmultiplier` when moving
  backwards. Crouch likewise (human crouch backwards factor 0.6). SwimSlow/SwimFast =
  `movementspeed` (no backwards factor). Asking a non-walking fish for a walk speed
  reports an error and gives 0.
- Current speed (`run` = wants to run): in water or cannot walk → SwimFast if run else
  SwimSlow; else Run if run, Crouch if crouching humanoid, else Walk.

### 3.7 Humanoid facing from the cursor

For a player character that is not using an item, not doing CPR, on the ground, not
in water and not climbing (or climbing while aiming): if it does not follow the
cursor, `TargetDir` = right; otherwise a humanoid faces the cursor with a dead zone of
40 px around the collider X. Multiplayer: the server takes facing from the client's
input flags; other clients use the server's value. AI sets `TargetDir` itself (AI spec).

### 3.8 Constant torque and blinking

Skipped while incapacitated. Each non-severed limb with a non-zero `constanttorque`:
movement = TargetMovement in water or climbing, else (TargetMovement.x, 0); limbs
flagged "only when moving" skip when |movement|² < 0.01. Factor f = max(|collider
velocity|·0.5, 1). If the limb ignores the constant angle: torque
`mass · constanttorque · Dir · f`; else rotate to main-limb angle +
rad(`constantangle`)·Dir with k = `mass · constanttorque · f`. Limbs with
`blinkfrequency` > 0 blink (§3.8.1). Vanilla humans have neither.

#### 3.8.1 Blinking

Eyelids, eyeballs that look about, teeth, tentacles: 22 vanilla ragdolls have limbs that
blink. A blink is physical: it turns the limb's body. It also decides the damage of the
Endworm's teeth (status effects with the condition `blinktimer` "lt -1").

Limb attributes: `blinkfrequency` (0; seconds between blinks, not a rate),
`blinkdurationin` (0.2 s), `blinkholdtime` (0 s), `blinkdurationout` (0.5 s),
`blinkrotationin` (0°), `blinkrotationout` (45°), `blinkforce` (50), `onlyblinkinwater`
(false), `usetextureoffsetforblinking` (false), `blinktextureoffsetin` and
`blinktextureoffsetout` (0.5, 0.5), `blinktransitionin` and `blinktransitionout`
(`Linear`; also `Smooth`, `Smoother`, `EaseIn` = 1 − cos(t π/2), `EaseOut` = sin(t π/2),
`Exponential` = t²).

Two clocks per limb, both from 0. E = out duration + hold time.

- **Timer** (limb loop, `ragdoll.md` §3.3 step 4; only while the limb is attached and the
  character lives and does not play dead): while it is above −E it counts down by dt,
  else it is set to `blinkfrequency`.
- **Phase** (controller update, right after the constant torque, also while
  incapacitated; attached limbs only, in water only if so flagged). With R = main limb
  angle, and "turn to a with share s" = the angular helper toward R + rad(a) · Dir with
  k = mass · `blinkforce` · s:
  - timer ≤ −E: phase := in duration; turn to the out rotation with share 1;
  - else phase −= dt, then
    - phase > 0: s = in transition(1 − phase / in duration); turn to the in rotation with
      s; texture origin = lerp(offset out, offset in, s);
    - |phase| < hold time: turn to the in rotation with share 1;
    - otherwise s = out transition((−phase − hold) / out duration), clamped to 0…1; turn
      to the out rotation with s; texture origin = lerp(offset in, offset out, s).

The texture origin (only with `usetextureoffsetforblinking`) replaces the relative origin
of the sprite the limb shows and stays until the next change.

An attack with `blink` sets the timer of the limbs it pushes (`applyforceonlimbs`, attached
ones), else of its own limb, to −E in every tick it runs. **Frozen** (the sleeping boss,
`missions.md` §7.14): the phase is not advanced and not reset; at −hold time the limb rests
with the in offset.

### 3.9 Temporary animation swaps

Status effects can swap one animation type to another file with a priority. A swap
lasts only while it is re-requested every tick: each controller update first marks
every active swap inactive; a swap still inactive at the next update restores the
default params and is removed (about one tick of grace). A request with lower or
equal priority for a different file is ignored but reported as success.

---

## 4. Input → target movement (inside `TickSet::Characters`)

### 4.1 Player characters

1. Raw vector: ±1 per axis from the Left/Right/Up/Down inputs (or an override
   movement); run wanted if the Run input is held (and no animation type is forced)
   or a force-run flag is set; then run = run ∧ "can run".
2. "Can run": not prevented by effects (unless allowed while encumbered), allowed
   while dragging, not crouching, not moving backwards, no must-walk flag, not holding
   a rope.
3. `TargetMovement` = movement limits (§4.2) applied to raw with the current speed
   (§3.6) for `run`.

AI characters write `TargetMovement` from their steering (`ai-pathfinding.md` §6.2,
§7.5; `ai-enemy.md` §3 step 13). The steering vector goes through the **same** limits
(§4.2) as the raw input, unchanged: step 2 really **multiplies** it by the current speed,
and step 3 then clamps the length. There are two clamps in total: the steering
accumulator is first clamped to length |speed| (`ai-pathfinding.md` §6.2), then the
limits multiply by the speed and clamp again. On land (not normalised) a steering of
length L becomes min(L × speed, limit): a full walking steering (L = 1.7449) gives
3.045 → clamped to 1.7449 m/s; a weak steering of 0.3 gives 0.52 m/s; any L ≥ 1 walks at
full speed. In water the vector is normalised first, so only its direction matters.
Enemy AI uses max(speed, 1) for the accumulator and the current speed (or the steering
length, which squares it before the clamp) for the limits, and clamps the result to
5 m/s inside a hull in water; human AI clamps the vertical component to ±1 on land
before the limits. No AI path bypasses the limits.

### 4.2 Movement limits

1. In water the raw vector is normalised; on land it is not (vertical input only
   matters for ladders and platforms).
2. × current speed.
3. Length clamped to `speed · (1 − lerp(0, maxReduction, r))` — the temporary speed
   limit. r ∈ [0, 1] is computed only when the health params apply movement penalties:
   for each foot (right, then left, severed included) r = clamp(r + lerp(0, 0.8,
   limb damage), 0, 1); humanoids in water add both hands the same way; non-humanoids
   with severed Tail limbs add lerp(0, in water ? 1 : 0.5, severed / total tails); clamp
   (limb damage from the `character-health.md`). maxReduction: humanoids 0.8 on land, 0.5 in
   water; others 0.5 on land, 0.9 in water.
4. × speed multiplier = max(0, greatestPositive − (1 − greatestNegative)) of this
   tick's status-effect multipliers; the multipliers are then reset to 1 for the next
   tick.

### 4.3 Crouching

The crouch flag of a humanoid follows the Crouch input every tick, also in the air and for
bots (whose key is never held); a forced crouch type sets it too. Item code may set it
directly later in the tick (§12.1). The collider changes only on the ground (§5 step 3). The controller clears it in some states (§5 step 3).

---

## 5. Humanoid controller update (one tick)

In order; "return" ends this character's controller update for the tick (the end
steps 14–15 are then skipped too).

1. Return if frozen or there is no main limb.
2. Constant torque and blink (§3.8). `levitatingCollider` = not hanging on a rope.
3. If on the ground and able to move: clear the crouch flag when a selected controller
   item controls the pose, a ladder is selected, or a non-crouch type is forced.
   Choose the collider: index 1 (crouch collider) if crouching and not swimming, else
   index 0 (`ragdoll.md` §2.4: switching up may be refused under a low ceiling).
4. **Impact stun**: if this tick's strongest impact (`ragdoll.md` §8) is > 0, request a
   stun of min(impact × 0.5, 5) s through the stun setter that never lowers an existing
   stun (`character-health.md`), clear it, **return**.
5. Dead: while the death timer is < 5 s, advance it by dt and fall prone (§11) with
   strength 1 − timer/5. Alive: timer = 0. Continue.
6. Cannot move (incapacitated, stunned, or a non-walker out of water): on the ground
   with the fall timer < 1 s, advance it and fall prone at strength 1. Then hand
   control to the ragdoll (`ragdoll.md` §9.2: levitation off, collider rotation free,
   collider disabled and snapped to the main limb, which inherits its velocity, pull
   joints reset unless being dragged); **return**. Otherwise fall timer = 0.
7. If the collider is disabled, re-enable it: same X; Y = lowest limb Y + radius +
   half height, clamped not to exceed the highest limb Y nor go below its current Y
   (UNVERIFIED exact clamp order; verify with a get-up trace); reset its dynamics;
   velocity = main limb velocity.
8. Collider rotation: swimming → rotation free. Not swimming and free: if more than
   0.001 rad from upright, angular velocity = (shortest angle to 0) × 10 /s (still
   free); else lock rotation. Locked but off by more than 0.001 rad → set rotation to
   0 by transform (contacts ignored).
9. Editor test pose → test pose (§12.4). Else, if nobody drags this character:
   locked hands (`cpr-and-dragging.md` §2.6) are disabled and hand-IK'd (§7.2, with the
   current animation's arm and hand IK strengths, no angular velocity limit) to waist
   (else torso) position + rotate((−0.3·Dir, −0.2), its angle), i.e. behind the back;
   not when dead, stunned or incapacitated (steps 4–6 return first); then, unless using an item, reset all pull joints (only the lower
   body's when using an item while climbing).
10. **Simple physics** (`ragdoll.md` §10): climbing → climb (§10); else simple
    standing (§8). Stop rope states; flip if allowed (step 14 condition); teleport
    every non-severed limb to the collider position keeping its angle; **return**.
11. Dragging someone → drag (§14.2). Not doing CPR → CPR timers = 0.
12. Timed item pick-up reach (§12.1).
13. By `Anim`:
    - Climbing / UsingItemWhileClimbing: levitation off; climb (§10); count down the
      use-item timer.
    - CPR: CPR (§14.1).
    - Otherwise: count down the use-item timer (at ≤ 0 the UsingItem state stops);
      swim-state lock timer −= dt; with forced standing or test pose `swimming` =
      false, else when `swimming` ≠ `inWater` and the lock timer ≤ 0, `swimming` =
      `inWater` and the lock = **0.5 s** (hysteresis against a fluctuating surface).
      If not picking and the selected item grabs when selected (not in an inventory,
      no enabled body, this character not its active repairer) and no movement input:
      use item without movement at the grab position (§12.1). Then swim (§9) if
      swimming, else stand (§6) unless the secondary selected item is a
      pose-controlling controller with the user in position.
14. Flip (§15) when game time > flip-lock time, `TargetDir` ≠ `Dir` and no limb is
    stuck (held by a weld, e.g. a latched attachment).
15. Clear every limb's disabled flag; remember aiming / melee flags of this tick and
    clear them.

---

## 6. Standing and walking (humanoid, grounded params `gp`)

Missing `gp` → nothing.

### 6.1 Preparations

- moveDown = lower-leg length if a shin is severed, else 0.2 × lower-leg length if a
  foot is severed, else 0.
- Slope from the floor normal n: "slowing slope" |n.x| > 0.5 (= sin 30°); "slowed" =
  slowing slope and sign(n.x) = −sign(TargetMovement.x) (walking uphill); "too steep"
  |n.x| > 0.819152 (= sin 55°).
- walkCycleMultiplier = 1. On stairs or slowed: TargetMovement.x clamped to ±1.7 m/s
  and multiplier × 1.5; a severed shin: × 1.5 more.
- getUp = `getupforce` / jointscale.
- feet level P = collider bottom − (0, moveDown).

### 6.2 Wading slowdown

Only when |TargetMovement.x| > 1 m/s: inside a hull, the ragdoll's `surfaceY` is set to
the hull's water surface (side effect read by later code); bottom = max(P.y, hull
bottom); slowdown = clamp((surfaceY − bottom) / torso height, 0, 1) × 1.5 m/s.
TargetMovement keeps its direction with length max(|TargetMovement| − slowdown, 1).
Never slower than 1 m/s; the full 1.5 m/s slowdown at torso-deep water.

### 6.3 Cycle sample (from the phase before this tick's advance)

wx = cos(WalkPos), wy = sin(WalkPos); step = (stepsize.x·wx, stepsize.y·wy).
footMid = P.x. Limp: limp = legPenalty·1.1 + spaceherpes strength / its max
(legPenalty from the `character-health.md`, starting at −0.1); if > 0, footMid += |wx|·limp·
min(|TargetMovement.x|, 0.3)·Dir.

### 6.4 Movement smoothing and collider velocity

- `movement` = the network override if present, else smoothed toward TargetMovement
  with factor `movementlerp` (default 0.4 → 35.2 % per tick). |movement.x| < 0.005 →
  0. movement.y = 0.
- Return if there is no head or no torso.
- On the ground (and not a multiplayer client simulating a remote character):
  collider velocity = (movement.x · |cos(collider angle)|, v.y halved if positive else
  unchanged). The Y velocity is then corrected by the ragdoll's levitation later in the
  tick (`ragdoll.md` §6.5).

### 6.5 Torso, head and waist targets

getUp ×= max(head.y − P.y, 0.5). Because the smoothing factor is clamped to 1, any
getUp ≥ 1 snaps the targets to the pose; the pull-joint spring does the smoothing.
(Standing human: 2 × ~1.6 = 3.2.) Torso, head and (if present) waist pull joints are
enabled.

- "Uphill" = |movement.x| > 0.01, |n.x| > 0.1 and sign(n.x) ≠ sign(movement.x).
- "Moving horizontally" = TargetMovement.x is not ≈ 0.
- Too steep and not on stairs: if sign(TargetMovement.x) ≠ sign(n.x), force
  TargetMovement.x = sign(n.x)·1.7 and movement = TargetMovement (slide down).
- **On stairs or uphill**: torso B = (smooth(torso.x → footMid +
  movement.x·`torsoleanamount`, getUp·0.8), smooth(torso.y → P.y + torso height −
  |wx·0.05|, getUp·2)); head likewise with `headleanamount` and head height; waist B =
  waist − movement·0.06.
- **Otherwise**: if not on the ground, movement = 0. Step lift: offset =
  π·`stepliftoffset` (+ π·`stepliftfrequency` if Dir < 0); lift = 0 when
  TargetMovement.x = 0, else sin(WalkPos·Dir·`stepliftfrequency` + offset) ·
  `stepliftamount`/100 m. Crouch drop = `movedownamountwhenstationary` when crouching
  and not moving, else 0.
  - torso (not disabled): B = smooth(torso → (footMid + movement.x·torsolean, P.y +
    lift + torso height − crouchDrop), getUp);
  - head (not disabled): B = smooth(head → (footMid + movement.x·headlean, P.y +
    lift·`stepliftheadmultiplier` + head height − crouchDrop), getUp·1.2);
  - waist (not disabled): B = waist + movement·0.06.

### 6.6 Torso and head angles

"Aiming" in §6, §9 and §10 means: a pose-controlling item is aimed, a melee weapon is
readied, or Aim is held while a flip lock (§3.5) runs.

- Torso (angle set, not disabled): a = torso angle − (crouch extra torso angle when
  crouching, not moving and not aiming) − spaceherpes strength/150; rotate torso to
  a·Dir with k = `torsotorque`.
- Head (not disabled): if not aiming and `fixedheadangle` and a head angle is set,
  rotate to (head angle − crouch extra head angle when crouching and still)·Dir with
  k = `headtorque`; otherwise look at the cursor (§12.3).
- The crouch "extra" angles are subtracted **as radians without conversion** (XML 0.4
  and 0.2 for the human = 22.9° and 11.5°). Reproduce as is.

### 6.7 Airborne

Not on the ground: if either foot's velocity differs from the main limb's by more than
5 m/s, fall prone with strength 10, legs only. Then stop (no walk cycle in the air).

### 6.8 Walking (moving horizontally)

- Advance: **WalkPos −= rad(`cyclespeed`) · walkCycleMultiplier · movement.x** per tick
  (walking right decreases the phase). `cyclespeed` is degrees per tick per m/s.
- Feet, left first (i = −1) then right (i = +1):
  1. f = −i·step + (sign(movement.x)·footmoveoffset.x, footmoveoffset.y)
     (offset × jointscale). Left uses +step, right −step.
  2. f.y < 0 → f.y = −0.15 m (the stance foot is pushed 15 cm into the floor).
  3. Limp: f.x ×= lerp(1, 0.75, clamp(d/50, 0, 1)), d = that foot's damage-type
     affliction strength (100 if the foot is missing).
  4. `footlifthorizontalfactor` h > 0 and the foot exists: xd = (foot.x − waist.x +
     footmoveoffset.x)·Dir from the foot's **actual** position; f.y ×= lerp(1 − h,
     1 + h, inverseLerp(jointscale, −jointscale, xd)) — feet behind the waist lift
     higher, feet in front lower (also scales the −0.15 plant).
  5. Uphill and not on stairs: f.y ×= 2.
  6. f.y = min(f.y, waist.y − P.y − 0.4).
  7. Step event (§18) when the phase crosses a multiple of π (right foot: sin of the
     old phase < 0 and of the new phase > 0; left foot: the reverse).
  8. Foot present and not disabled: MoveLimb(foot, P + f, `footmovestrength`) and
     foot IK (§7.1) to the same target with `legbendtorque`, `foottorque`,
     rad(`footangle`). Foot missing but a severed foot body exists: foot IK only.
- Hands (arm swing): hx = −wx·`handmoveamount`.x (not scaled); low = `handclampy`;
  hy = low + |sin(WalkPos_new − 1.5π)·handmoveamount.y| (uses the **advanced** phase,
  unlike hx); add = (sign(movement.x)·handmoveoffset.x, handmoveoffset.y)
  (× jointscale). Right target = torso + add + (−hx, hy if sign(wx) = Dir else low);
  left = torso + add + (hx, hy if sign(wx) = −Dir else low). Hand IK (§7.2) with
  `armmovestrength`, `handmovestrength`, no angular-velocity limit. Hand IK clamps the
  reach, so a target far below just means "hang down".

### 6.9 Standing still

- Feet: the loop runs i = −1 then +1, but i = −1 is the **right** foot here (swapped
  relative to walking).
  - Crouching: x = sign(step.x·i)·0.35 (step from the frozen phase); y = P.y, + 0.15
    if that foot is behind (sign(x) ≠ Dir); x += P.x.
  - Otherwise: x = step.x·i·0.2, or sign(step.x)·`stepsizewhenstanding`.x·i (not
    scaled) when that param is non-zero; target = (P.x + x, P.y − 0.1).
  - Not on stairs and not on a slowing slope: y = max(min(floorY, y + 0.5), y) (lift the
    target onto a floor up to 0.5 m above it).
  - Not disabled: force `footmovestrength` and leg torque `legbendtorque`, but when
    crouching leg torque **100** and force × 2; MoveLimb + foot IK.
- Hands (each not disabled):
  - upper arm, if its |ω| < 10: rotate to clamp(−ω, −0.5, 0.5) with k = mass·50·
    `armmovestrength` (wrap);
  - elbow, if the hand's |ω| < 10: torque on the forearm (or hand) =
    clamp(−(elbow angle − limit), −π/2, π/2)·mass·100·armmovestrength, limit = the
    elbow joint's lower limit when Dir > 0 else its upper limit;
  - wrist: torque on the hand = clamp(−wrist angle, −π/2, π/2)·mass·100·
    `handmovestrength`.

---

## 7. Inverse kinematics

### 7.1 Foot IK (leg)

Inputs: foot, target p, leg torque, foot torque, foot angle. Invalid p → logged error,
nothing.
- hip = the world anchor of the waist/torso–thigh joint on the thigh side.
- c = max(|p − hip|, |upper − lower|) (leg lengths, §7.3).
- legAngle = angle(p − hip) + π/2, shifted by multiples of 2π to within π of the
  **torso** angle.
- c ≥ upper + lower → straight leg (both bend angles 0); else
  upperBend = triangleAngle(lower, upper, c), lowerBend = triangleAngle(upper, lower, c).
- Severed foot or shin: leg torque × 10 and both bend angles = legAngle·Dir·0.5.
- thigh: rotate to legAngle + upperBend·Dir, k = thigh mass·leg torque, no wrap;
  shin: legAngle − lowerBend·Dir, k = shin mass·leg torque; foot: legAngle −
  (lowerBend + foot angle)·Dir, k = foot mass·foot torque. Severed parts are skipped.

### 7.2 Hand IK (arm)

Inputs: hand, target p, arm torque (1), hand torque (1), max ω (∞).
- shoulder = the shoulder joint's world anchor A (abort if missing or no upper arm).
  The target is recorded for item code.
- c = |p − shoulder| clamped to [|upper − fore|, upper + fore − 0.01].
- armAngle = angle(p − shoulder) + upper-arm sprite orientation − π/2, shifted by 2π
  multiples to within π of the upper arm's current angle.
- upperBend = triangleAngle(fore, upper, c)·Dir, lowerBend = triangleAngle(upper, fore,
  c)·Dir.
- For each body whose |ω| < max ω: upper arm rotate to armAngle − upperBend
  (k = 100·arm torque·mass, no wrap); forearm to armAngle + lowerBend
  (k = 100·hand torque·mass); hand to the forearm's **target** angle (or armAngle without a
  forearm), k = 10·hand torque·mass. Torques only: the arm hangs from the shoulder.

### 7.3 Limb lengths

From joint anchors and pull positions (anchors = XML px × joint `scale` × ragdoll
jointscale / 100, pull positions = XML px × limb `scale` × ragdoll limbscale / 100;
`ragdoll.md` §2):
- upper arm = shoulder-to-elbow anchor distance on the upper arm; forearm =
  elbow-to-wrist anchors on the forearm + wrist anchor on the hand to the hand's pull
  position (without a forearm: elbow anchor on the hand to its pull position). The
  right arm is measured and used for both.
- thigh = hip-to-knee anchors on the thigh; shin = knee-to-ankle on the shin + ankle
  anchor on the foot to the foot's pull position.
- Vanilla human (hand-computed): upper arm ≈ 0.284 m, forearm ≈ 0.288 m, thigh
  ≈ 0.384 m, shin ≈ 0.50 m (UNVERIFIED, §22).

---

## 8. Simple standing (simple physics)

1. |movement.x| < 0.005 → 0 (before smoothing, unlike §6.4).
2. movement smoothed toward TargetMovement with `movementlerp`, both axes.
3. In water: collider velocity = movement. On the ground (and not a remotely
   controlled character on a client): velocity = (movement.x, v.y halved if positive).
   No cos factor, no slope, stairs or wading rules; no walk cycle. Limbs are glued to
   the collider by §5 step 10.

---

## 9. Swimming (humanoid, swim params `sp`)

Ignore platforms. Return if no params, head or torso.

1. **Surface limiter** (px): 1 by default; inside a hull = max(1, px(collider.y + 1 m) −
   surface px) — how far a point 1 m above the collider centre sticks out of the water. The
   surface is the one of `ragdoll.md` §7.1, looked up through open gaps above: in an almost
   full room it is the surface of the room above, and a gap to the outside takes the limit
   away.
2. **Facing from roll**: collider angle in degrees wrapped to [0, 360). If
   |TargetMovement| > 0.1 and the character is not remote, not aiming, not using an
   item and has no pose-controlling controller: 20 < r < 170 → `TargetDir` left;
   190 < r < 340 → right (dead zones around upright and upside down).
3. **Steering**: aiming with the cursor more than 0.4 m from the torso → rotate the
   collider to angle((cursor − torso)·Dir) − π/4·Dir (wrapped), k = `steertorque` ×
   speed multiplier; else if |TargetMovement| > 0.1 → target angle =
   angle(TargetMovement) − π/2 (head points along the motion), same k.
4. Torso: pull from its centre toward collider + up(collider angle)·0.4 m, k = 5.
5. movement smoothed toward TargetMovement with factor 0.3 (21.6 %).
6. Torso angle: rotate to collider angle + torso angle·Dir (or the collider angle when
   unset), k = `torsotorque`. Head: if not aiming and `fixedheadangle` with a head
   angle → collider angle + head angle·Dir, k = `headtorque`; else look at the cursor
   (vanilla swim has `fixedheadangle` false).
7. **Surface** (threshold 50 px): if the limiter > 1 and TargetMovement.y > 0: without
   horizontal input, rotate the head to 0 with k = 5 and WalkPos += 0.05; with
   horizontal input, TargetMovement = (sign(x)·√(|T|² − T.y²), max(T.y, 0.2·T.y)) and a
   torque of +Dir on the head. Then movement.y ×= max(0, 1 − (limiter − 1)/50).
8. **Collider velocity** (not a client simulating a remote character): t =
   `movementlerp` used as a **linear** lerp; when |TargetMovement| > 1e−5 and not
   simple physics: forward = (cos(angle + π/2), sin(angle + π/2)), d = forward ·
   normalise(movement); if d < 0, t = clamp((1 + d)/10, 0.01, 0.1) (slow when swimming
   backwards relative to the body). Target = movement, except its y = min(v.y,
   movement.y) when the limiter > 50. v = lerp(v, target, t).
9. **Cycles**: WalkPos += |movement|; legCycle += min(|movement|² + collider ω, 1)
   (ω signed); handCycle += rad(`handcyclespeed`)·sign(movement.x). Treading water
   (|movement|² < 0.001): leg multiplier 0.3, legCycle += 0.4, handCycle += 0.1
   (otherwise multiplier 1).
10. **Leg kick**: base = waist (or torso) − up(angle)·(thigh + shin); kick =
    rotate((sin(legCycle/`legcyclelength`)·`legmoveamount`·mult, 0), collider angle)
    (`legmoveamount` not scaled). Foot IK (§7.1): right foot to base − kick, left to
    base + kick, leg torque = `legtorque` × speed multiplier × (1.2 − leg penalty),
    `foottorque`, rad(`footangle`). No foot pulling.
11. **Hands**: handPos = midpoint of torso and head.
    - Idle (head out of water with no horizontal input and moving up, or
      |TargetMovement|² < 0.001): handPos += rotate((Dir·0.2, 0), torso angle); right
      target = handPos + (sin(hc/1.5)·0.1, sin(hc/3.5)·0.1 − 0.25), left = handPos +
      (sin(hc/2)·0.1, sin(hc/3)·0.1 − 0.25); MoveLimb each with k =
      `armmovestrength`; stop.
    - Stroke: handPos += clampLength(head velocity, 1)·0.1; amount =
      swap(`handmoveamount`), offset = swap(`handmoveoffset`); hx = cos(hc)·amount.x·
      `cyclespeed`, hy = sin(hc)·amount.y·`cyclespeed`; right local = (−hx, −hy) +
      offset, left local = (hx, hy) + offset; local x forced to ≥ 0.3 facing right
      (≤ −0.3 facing left); rotated by the torso angle. Strength
      k = min(speed multiplier·(1 − that hand's penalty), 1), capped at 0.1 when the
      hand holds an item. Hand IK with `armmovestrength`·k, `handmovestrength`·k, then
      wrist torque clamp(−wrist angle, ±π/2)·mass·100·`handmovestrength`.

Kick period: at slow-swim full speed (1.5 m/s) the leg increment is min(2.25 + ω, 1)
= 1 per tick → 2π·8.1974 ≈ 51.5 ticks ≈ 0.86 s; fast swim 2π·5.1599 ≈ 32.4 ticks.

---

## 10. Ladders (shared by humans and fish)

Incapacitated → `Anim` = None, stop. The selected secondary item has no ladder →
stop climbing, stop. Set onGround = false and ignore platforms.

1. fast = not forced slow by species and moving fast; params = Run if fast else Walk.
   slide = `slidespeed` > `climbspeed` of those params, TargetMovement.y < −0.1 and fast.
2. Target y clamped to [−(slide ? slidespeed : climbspeed), climbspeed]; movement
   smoothed toward the clamped target with factor 0.3 (both axes).
3. Limbs by type (secondary type preferred when several exist); missing hands fall
   back to the upper arms.
4. Ladder: anchor = (ladder rect centre x, rect top y), size = rect size. **Stacked
   ladders**: the first ladder in the global ladder list (creation order, not the lowest)
   that is interactable by the character, is not this one, has its centre x within 16 px
   of this ladder's centre x, has its centre not above this ladder's centre, and whose top
   is at most 16 px below this ladder's bottom (an overlap counts) extends the height to
   "this top − that ladder's bottom". Only one level is joined per tick (that ladder's own
   neighbour is not followed; `interaction.md` §8.4).
   Coordinates are converted between the character's and the ladder's submarine spaces.
5. step = `climbstepheight`/100 m (**not** jointscale-scaled: walk 0.30, run 0.60);
   bottom = collider y − ColliderHeightFromFloor − radius − height/2 (feet level);
   bm = `climbbodymovedistance`·Dir.
6. Torso (unless the character had feet and lost both; one that never had feet is still
   pulled; the head and the collider always are): MoveLimb to (ladderX − 0.35·bm, bottom + torso
   height), head to (ladderX − 0.2·bm, bottom + head height), collider pulled to
   (ladderX − 0.1·bm, its own y), all with k = `climbbodymoveforce`.
7. Hands: hy = bottom + torso height + 0.1·movement.y − ladder top, − step when fast,
   capped at −0.5. Hands move unless aiming with a pose-controlling item in that hand
   while not moving vertically (|movement.y| ≤ 0.01):
   - right: x = ladderX (+0.75·width when sliding); y = (sliding ? hy + step :
     roundToStep(hy, 2·step)) + ladder top;
   - left: x = ladderX − width·(slide ? 1 : 0.5); y = (sliding ? hy + step :
     roundToStep(hy − step, 2·step) + step) + ladder top;
   - each: MoveLimb with `climbhandmoveforce` plus a torque of 2·Dir. The hands snap
     to alternating rungs `step` apart.
8. Feet: fp = (ladderX − 0.05·Dir, bottom + ColliderHeightFromFloor − 2.7·step −
   ladder top) (+ step when fast). Only if fp.y > −height − 0.2 and both feet and shins
   exist; a leg whose shin angle differs from the waist/torso by more than π is skipped.
   Sliding: left to (fp.x − 0.5·width, fp.y), right to fp. Else left y =
   roundToStep(fp.y + step, 2·step) − step, right y = roundToStep(fp.y, 2·step); add
   ladder top; MoveLimb from the centre with `climbfootmoveforce`. Step event (§18)
   when a foot's snapped y changed by more than one step since the last tick. Legs get
   a torque of −8·Dir (knee bend).
9. Collider lift: mf = 0.8 + |sin(π·hy/step)|; F = (0, movement.y·mf), + 0.3·mf on y
   when not in water. Above the ladder top (character y > top) F.y ≤ 0. Near the bottom,
   with minH = ColliderHeightFromFloor/2 + collider height: if the floor fixture is set
   and its collision category is neither Stairs nor Platform (so it is a Wall or Level
   fixture), and y < standOnFloorY + minH, then F.y = clamp((standOnFloorY + minH −
   y)·5, F.y, 1). The floor fixture is the one the last floor recompute stored
   (`ragdoll.md` §6.1–§6.3): every recompute clears it and sets it only when the ray
   found a stand candidate (and the character is neither hanging on a rope nor flying
   with an item). The test is on the fixture's category, not on the `Stairs` field: a
   stair fixture found while the character is not on the ground leaves `Stairs` empty
   but still disables the clamp. Without a stand floor in ray reach the clamp does not
   apply, although `standOnFloorY` keeps the value of a floor that is gone
   (`ragdoll.md` §6.3). So a climber resting on a closed hatch keeps descending with
   Down held once the hatch opens: the hatch forces a floor recompute (`doors.md` §4.5
   step 3), the ray passes the disabled hatch body, and with no floor in reach the
   fixture stays empty (worked case in §22 item 11). Applied as a capped force (`physics.md` §6.6) of (F·20 +
   subVelocity·50)·collider mass, subVelocity only when the character is in no hull but
   the ladder is in a sub. Gravity still acts: with no input the 6·mf upward
   acceleration (4.8–10.8 m/s²) roughly balances 9.82 (UNVERIFIED, §22).
10. Head (humanoids): aiming → look at the cursor; using an item while climbing →
    look at the selected item, − π/4·Dir; else rotate to π/4·Dir (0 when moving down),
    k = `headtorque`.
11. A ladder item without triggers releases the character. Authority only (server,
    single player, or the client for its own character): Left/Right input without
    Up/Down stops climbing and clears ignore-platforms.

---

## 11. Falling prone and death pose

`fallProne(strength, hands = true, torso = true, legs = true)`; nothing when
strength ≤ 0.
- Hands: if the head moves faster than 1 m/s and is not severed, hand IK both hands to
  head + normalise(head velocity) with arm strength 0.1·strength (protect the head).
- Torso (not in water): d = sign(ω − v.x − Dir·0.01); torque = cos(torso angle)·d·5·
  strength·torso mass (tip over rather than collapse).
- Legs: thigh and shin of each side: torque = |shortest angle(torso, limb)|·mass·
  sign(torso angle − limb angle)·5·strength (keeps them in line, no splits).

Used by: dead (1 → 0 over 5 s), incapacitated on the ground (1 for 1 s), airborne feet
mismatch (10, legs only), CPR target (1, legs only).

---

## 12. Items and hands (hooks into item specs)

### 12.1 Using an item

`UpdateUseItem(allowMovement, handPos, handMoveAmount)`:
- use-item timer = 0.05 s; start UsingItem.
- Movement not allowed (and the secondary item is not a fixed-direction controller):
  TargetMovement = 0, face the hand position; if the hand position is farther than the
  arm length (in water: distance; on land: horizontal distance), walk/swim toward it at
  the current non-running speed × max(speed multiplier, 1) (land: horizontal sign only).
- Disabled character → stop here.
- Hand target clamped to 0.9 × arm length from the right shoulder (else left shoulder,
  else main limb), before and again after adding `handMoveAmount` (px → m).
- Both hands disabled, pull joints enabled, anchor B = hand target.
- Reaching low: the character's Y "as if standing" (a human on the crouch collider adds
  `movedownamountwhenstationary`); not in water and that Y − hand Y > arm length →
  crouch flag set directly (not through input, so client and server agree). "Hand Y" is the
  hand position asked for, before any clamping.
- Timed picking calls it every tick with an upward bob (0, 100 px)·((elapsed/10) mod
  0.1) (0–10 px saw-tooth, 1 s period); movement allowed if not climbing and (the item
  does not grab when selected, or movement input is held). Grab position = item
  position − half an arm length in y, not below the item's bottom edge.

### 12.2 Holding an item

Summary only; the complete rules (hold requests and their callers, hanging vs hold pose,
handles and two-handed items, the left-shoulder base, smoothing with the shared previous
facing, pusher, IK targets, worked examples) are `holdable.md` §5–§6.

`HoldItem` only queues per-item parameters (the latest call wins); placement runs in
`TickSet::PostPhysics` so the drawn item matches the solved hand. Queued items no
longer in this character's inventory are skipped. Summary of placement:
- aiming is ignored while stunned or incapacitated; handle positions rotate with the
  item body;
- aim branch (aiming, not climbing, no aim-blocking controller, item position set):
  direction to the target (aimable items: from the aim source; else the torso's
  forward); hold angle = angle of (diff.x, diff.y·Dir) − torso angle·Dir + aim wobble;
  item angle = torso angle + hold angle·Dir; pose-controlling items with zero movement
  in water damp the torso (ω −= 0.1ω, pull with −0.5·v);
- otherwise item angle = (hand or torso angle) + hold angle·Dir;
- item placed with its handle at the holding hand's pull anchor; rotation smoothed
  with factor 25·dt on [0, 2π), snapped when the facing changed or the difference
  exceeds π; then hand IK each holding hand toward the handle with the current params'
  `armikstrength`/`handikstrength`, max ω 15 rad/s.
- Aim wobble = ((perlin(t/220, t/240) − 0.5) + 0.25·(perlin(t/20, t/30) − 0.5)) ·
  strength, strength = holding hands' damage + worn items' wobble stat (0 if ≤ 0.1,
  ≤ 1), t = game time (input frame / 60 for remotely controlled characters) + 5 (right
  hand) or + 10 (left).
- Human aim source = collider position + up(collider angle) · shoulder height,
  shoulder height = collider height/2 (+ 0.4 in water; − 0.15 crouching, and −
  `movedownamountwhenstationary` when crouching and not moving horizontally).

`Grab(right, left)`: both hands disabled, pull joints enabled with max force 500;
the left hand receives the right position and vice versa (only CPR calls it, with equal
positions).

### 12.3 Looking at the cursor

Head angle target = angle((cursor − head)·Dir), clamped to the neck joint's limits
offset by the torso angle (wrapped to ±π); rotate with k = `headtorque`.

### 12.4 Poses

`pose(lh, rh, lf, rf, footForce = 10)` relative to the waist (or torso): hands disabled
and hand-IK'd to waist + (x·Dir, y); feet disabled and pulled from their centres to
(waist.x + x·Dir, collider bottom + y) with k = |foot.x − target.x|·footForce·foot mass.
Test pose: hands (∓0.75, −0.2), feet (∓walk `stepsize`.x·0.5, −0.1·jointscale) (raw
step size, not scaled).

---

## 13. Using the post-physics pass

The post-physics pass (§2) runs only §12.2's queued placements. No humanoid or fish
specific work runs after the step.

---

## 14. CPR and dragging (summary)

### 14.1 CPR

Ends when there is no target, the target is conscious, alive and not stunned, or has no
torso. The performer crouches; TargetMovement.x toward the target + (−Dir·0.75, 0), zero
within 0.1 m; faces the target's head; flips the target once at the start if it faces
the same way; the target falls prone (legs only); the performer's head and torso are
disabled and it stands (§6); both hands grab the target's torso + 0.2 m up. Head pulled
to target head + 0.8 m up; torso to (own x, collider bottom + torso height − 0.1).
Authority side: oxygen stabilisation of the target (`character-health.md`). Every 1 s a pump:
impulse (0, −20)·mass-free cap 64 m/s on both torsos, impact damage disabled for 0.15 s,
low-skill damage (`character-health.md`), and after 2 s of CPR (authority only) a revive roll compared with a draw
from the **synced (server-and-client) stream** (`random.md`): the draw order is part of
multiplayer parity. Success adds oxygen (`character-health.md`). Skill gain at most every 10 s.

### 14.2 Dragging

Needs at least one hand. Target grab limbs = forearms (else torso / main limb).
Unconscious targets have their pull joints reset. While climbing: conscious targets
cannot be dragged; the target is flipped to match, its torso pulled to own torso +
(−Dir·0.2, 0), its hands to own torso + (Dir, 1)·0.2, max force 5000, platforms
ignored. On foot: hands disabled (one in water); a line-of-sight check between hand and
target limb (authority) breaks the drag when blocked (except by selective colliders).
Pulling torso/main limb: hand max force 5000; if not allowed to run while dragging,
TargetMovement ×= clamp(own mass / target mass, 0.5, 1); hand B = shoulder +
dir·min(distance, 2·arm), dir bent halfway to straight down on land; target pulled to
shoulder + dir·arm with k 200. Pulling a forearm: hand B = hand + diff, target pulled to
limb − diff with k 5000. Unless the target's pose is controlled, the target limb is
disabled and its `movement` = −diff. Break free at > 1.4 m when the target can act and
moves away. Moving away scales TargetMovement by clamp(1.5 − distance, 0, 1).
Unconscious targets copy stairs, platform flag and TargetMovement; conscious AI targets
keep 0.5 m to the side and lock flipping for 0.5 s.

---

## 15. Flipping (humanoid)

When §5 step 14 allows it:
1. Ragdoll part (`ragdoll.md` §4): toggle flipped state and `Dir`; mirror every
   non-severed joint (limits (lo, hi) → (−hi, −lo), anchor x negated); mirror limbs
   that flip (legs on land always; others per their `flip` attribute): limb dir,
   mouth position x, pull anchor x.
2. WalkPos = −WalkPos (the cycle continues after mirroring).
3. Held items are mirrored.
4. Every non-severed limb is re-placed (on land; in water nothing is negated, the body
   rolls with the collider, except the arms, which are negated there too):
   - arms, forearms, hands: angle negated and **not** wrapped, position kept;
   - thighs, shins, feet: position mirrored left–right about the torso's x only when crouching
     with its pull joint off; angle negated when it flips or when crouching;
   - others: angle negated when it flips;
   - angles of all but the arms wrapped to ±π on land. (The original multiplies three
     matrices for the mirroring; the product is a plain mirror in x, whatever the torso's
     angle.)
   - Placement checks a wall/level ray from the collider to the new position (when
     more than 1 cm away) and stops at 90 % of the hit; the body is teleported
     (contacts ignored); its pull joint is reset; attached projectiles move along.

---

## 16. Fish controller (monsters)

Used by every character whose character file does not set `humanoid` true
(`character-params.md` §2). Params: swim P (SwimSlow/SwimFast), grounded G (Walk/Run,
only when `canwalk`).

### 16.1 Extra helpers

- `rotateNoWrap(limb, θ*, ref, k)`: first shift θ* by whole turns of 2π until it is
  within 2π of the reference limb's angle (add 2π while ref − θ* > 2π, subtract while
  < −2π), then `rotate` without wrapping (§1.4). Keeps joints from being wound by full
  turns. The reference is the main limb.
- Main limb (`ragdoll.md` §2.6), "first limb of a type" = first in limb order,
  skipping severed limbs.

### 16.2 Controller update (one tick)

1. **Settle delay**: return while less than 0.1 s of game time has passed since the
   character was created (joints pull limbs into place first).
2. Return if frozen; if there is no main limb, reset aim flags and return.
3. Constant torque and blink (§3.8).
4. `levitatingCollider` = not hanging on a rope and not climbing.
5. **Cannot move** (out of water and cannot walk, or input not allowed: stunned,
   ragdolled, incapacitated, dead): hand control to the ragdoll (`ragdoll.md` §9.2).
   Then, if dead and the death timer < 5 s: timer += dt and die-wiggle (§16.7); else if
   out of water, a non-walker and input allowed (a conscious fish on land): die-wiggle
   without advancing the timer. Reset aim flags; return. Otherwise death timer = 0.
6. **Re-enable the collider** if disabled: in water, move it (contacts ignored,
   angle 0) to (its x, main limb y); on land, y = clamp(lowest limb y + r + h/2, low =
   its current y, high = highest limb y) with the clamp's max applied first then min
   (so if its y is above the highest limb, it stays); angle 0; enable.
7. Timed pick reach (§12.1; monsters normally have none).
8. Unless `Anim` = UsingItem: reset all pull joints (the code below re-enables the ones
   it needs, so pull joints are re-chosen every tick).
9. **Impact stun**: strongest impact > 0 → stun = clamp(0.5·impact, current stun, 5)
   (if the current stun exceeds 5 it stays), clear it. No return (unlike §5 step 4).
10. Aiming: |TargetMovement| clamped to 2 m/s.
11. Climbing → ladders (§10).
12. **Locomotion**:
    - in water and not forced standing: collider rotation free; swim (§16.3);
    - else if it can walk and (inside a hull or forced standing): when G exists, stand
      angle a = rad(`colliderstandangle`)·Dir; if the shortest angle from the collider
      to a exceeds 0.001 rad, collider ω = that angle × 60 (closes it in one tick) and
      rotation free, else rotation locked; then, if not climbing, walk (§16.4);
    - else (walker outside hulls and out of water): no locomotion.
13. Dragging or eating a character → §16.8, reset aim flags, return (no flip this
    tick).
14. Editor test pose.
15. **Simple physics**: teleport every non-severed limb to the collider position
    keeping its angle; return (no flipping).
16. **Target direction** — only if not remotely controlled, the AI allows flipping and
    not aiming:
    - on land, or swim params with `mirror` true: right if TargetMovement.x > 0.1 and
      > 0.2·|TargetMovement.y|; left if < −0.1 and < −0.2·|TargetMovement.y|; else
      unchanged;
    - in water with `mirror` false: collider angle wrapped to (−π, π], in degrees moved
      to [0, 360): 20 < r < 160 → left, 200 < r < 340 → right, else unchanged (angle 0
      = body "up"; −90° faces right).
17. **Flip** (§16.6).
18. Remember and clear aim / melee flags.

### 16.3 Swimming

1. movement := TargetMovement (no smoothing). Moving = |movement|² > 0.00001.
2. **Collider velocity**: t = 0.5; when moving, not simple physics and
   `rotatetowardsmovement`: forward = (−sin θ, cos θ) (the collider's local +y), d =
   forward · normalise(movement), if d < 0 then t = clamp((1 + d)/10, 0.01, 0.1). A
   dynamic collider's velocity = lerp(v, movement, t) (linear). Top speed = |TargetMovement|.
3. Simple physics → stop.
4. Main limb pull joint enabled.
5. **Not moving** and not `updateanimationwhennotmoving`: WalkPos smoothed toward π/2
   with factor 5·dt; main limb pull target = collider position. Aiming: diff =
   (cursor − (torso or main limb))·Dir, TargetMovement := (0, −0.1), θ =
   wrap(angle(diff) − π/2·Dir); rotate the collider to θ with k = 2·`steertorque`·SM;
   torso (when a torso angle is set) rotateNoWrap to θ + torso angle·Dir with
   2·`torsotorque`. Stop.
6. **Moving** (or animate-when-still):
   - m' = −movement when the AI's reverse flag is set, else movement.
   - μ = angle(m') − π/2. mainAngle = torso angle if the main limb is the torso and the
     angle is set, head angle if the main limb is the head and set, else 0; × Dir. Shift
     μ by ±2π until |main limb angle − (μ + mainAngle)| ≤ π.
   - `rotatetowardsmovement` true: collider rotate to μ (wrap) with k = `steertorque`·SM;
     torso (angle set) rotateNoWrap to μ + torso angle·Dir, k = `torsotorque`; head
     likewise with `headtorque`; tail (angle set): every non-severed limb with
     `applytailangle`, or if none the first Tail limb, rotateNoWrap to μ + tail angle·Dir
     with k = `tailtorque`, multiplied when the main limb is torso/head with a target
     angle and `tailtorquemultiplier` > 1 by lerp(1, mult, inverseLerp(0, π/2,
     |main − tail| − |mainTarget − tailAngle|)).
   - `rotatetowardsmovement` false: μ = −π/2 facing right, +π/2 facing left (reverse:
     wrapTwoPi(μ − π)); collider rotate to head angle·Dir (main = head) or torso
     angle·Dir (main = torso), k = `steertorque`·SM; torso/head plain rotate to angle·Dir;
     tail: Tail-type limbs with `applytailangle`, else the first Tail, plain rotate to
     tail angle·Dir with `tailtorque` (no multiplier).
   - **Wave**: Lw = |`wavelength`·jointscale|, A = |`waveamplitude`·SM|. If both > 0:
     WalkPos = wrapTwoPi(WalkPos − |m'|/Lw) per tick.
   - Each non-severed limb in limb order:
     - LeftFoot/RightFoot with an entry in P's `footangles` (by limb id): rotateNoWrap to
       μ + angle·Dir with `foottorque` (the `footangles` numbers are radians, see
       `character-params.md`);
     - Tail-type or `applysinemovement` limbs (Lw, A > 0): torque
       sin(WalkPos·`sinefrequencymultiplier`)·mass·A·`sineamplitudemultiplier`;
     - `steerforce` > 0 and the collider physics-enabled: force movement·steerforce·
       mass·max(SM, 1) at the limb's pull anchor (uncapped; uses movement, not m').
   - **Main limb pull target** B: diff = B − main limb position; with
     `usesinemovement`, B = smooth(B → collider position, factor 1 if |diff|² > 10 else
     |sin WalkPos|); else B = lerp(B, collider position, 1 if |diff|² > 10 else 0.5).
     The pull joint drags the main limb toward the collider; the body follows through its
     joints. This is how the collider drives a fish.
7. floorY := y of limb 0.

### 16.4 Walking (crawlers, mudraptors, …)

1. movement smoothed toward TargetMovement with factor **0.2** (10.4 % per tick).
2. Dynamic collider on the ground: velocity = (movement.x, v.y halved if positive);
   height is held by the ragdoll's levitation (`ragdoll.md` §6.5).
3. Simple physics → stop.
4. bottom = collider bottom (§3.5).
5. μ = 0, shifted by 2π to within π of main limb angle − mainAngle.
6. Step lift as §6.5 (same formula, TargetMovement.x = 0 → 0).
7. Limp: p = leg penalty (§16.9); if p > 0, limp = |cos WalkPos|·p·min(|TargetMovement.x|,
   0.3)·Dir.
8. Torso: angle set → rotateNoWrap to μ + torso angle·Dir, `torsotorque`. If torso height
   and `torsomoveforce` > 0: target = bottom + (limp, torso height + lift), with x =
   torso x when the torso is not the main limb; MoveLimb with `torsomoveforce` **and**
   pull joint enabled with B = target.
9. Head: angle set and head ≠ main → rotateNoWrap (`headtorque`); only then "facing backwards"
   = sign(head.x − main.x) ≠ Dir. Head height, `headmoveforce` > 0 and not facing
   backwards: target = bottom + (limp, head height + lift·`stepliftheadmultiplier`), x
   kept when head ≠ main; MoveLimb + pull joint as the torso.
10. Tail (angle set): Tail limbs with `applytailangle`, else the first Tail; rotateNoWrap to μ
    + tail angle·Dir with `tailtorque`.
11. Cycle: **WalkPos −= main limb v.x · `cyclespeed` / jointscale / 100** per tick (note:
    driven by the main limb's actual velocity, unlike humans).
12. Step vector s = (cos WalkPos·step.x·3, sin WalkPos·step.y·2) when |TargetMovement.x| >
    0.01, else 0 (step = `stepsize` × jointscale).
13. Each non-severed limb:
    - feet: base = (limb x, bottom y); if `refjoint` > −1 and valid, base.x = that joint's
      world anchor A x (bad index → error, unchanged); base += (`stepoffset`.x·Dir,
      `stepoffset`.y) (px/100 × jointscale). LeftFoot target = base + (s.x + 0.1·movement.x,
      max(s.y, 0)); RightFoot = base + (−s.x + 0.1·movement.x, max(−s.y, 0)); MoveLimb with
      `footmoveforce`. Step event (§18): left foot when sin(previous WalkPos) > 0 and
      s.y < 0, right foot when sin(previous) < 0 and s.y > 0. `footangles` entry → rotateNoWrap
      to μ + angle·Dir with `foottorque`;
    - LeftLeg/RightLeg with `legtorque` ≠ 0: torque mass·legtorque·Dir.
    Vanilla crawler: both claws are RightFoot (ids 11 and 15), so they move in phase.

### 16.5 Speeds and targets for monsters

Monsters never follow the cursor; facing comes from §16.2 step 16. AI writes
TargetMovement (enemy AI: speed = current speed, steering limited through §4.2; inside
a hull and in water its length is clamped to 5 m/s — AI spec). `SpeedMultiplier` keeps
its last computed value between ticks and is read here (steer torque, wave amplitude,
steer force).

### 16.6 Flip and mirror

- Allowed only when no limb is stuck, the current params have `flip` true and the AI
  does not forbid it.
- flip cooldown −= dt every tick while allowed (may go negative).
- When `TargetDir` ≠ `Dir`: flip timer += dt; required speed = current params
  `movementspeed`/2, halved again inside a hull (speed multipliers ignored); fast
  enough = |main limb v.x| > required; horizontal = |TargetMovement.x| >
  |TargetMovement.y|. Flip when (timer > `flipdelay`, cooldown ≤ 0 and ((fast enough and
  horizontal) or moving backwards)) or the character is a remote player (at once). Then
  timer = 0 and cooldown = current params `flipcooldown`. Otherwise timer = 0.
- **Flip** = the ragdoll flip (`ragdoll.md` §4), then for every non-severed limb that
  flips (legs on land always; else its `flip` attribute, so a leg with `flip` false mirrors
  below but does not turn here): when the sprite sheet is
  horizontal (`spritesheetorientation` in (45°, 135°) or (255°, 315°) — 255, not 225)
  and the current params are swim params, rotate the body by π·Dir in place (contacts
  ignored).
- **Mirror** (on land, or swim params with `mirror` true), lerp = swim ? `mirrorlerp` :
  true: centre of mass C (mass-weighted over enabled, non-severed limbs; collider
  position if none). Each non-severed limb: new angle = for mirroring limbs −(θ + π)
  (horizontal sheet in swim) or −θ, else unchanged; new position = (2·C.x − x, y);
  placed through the ray-checked placement (§15 step 4: ray from C, 90 % of the hit,
  platforms ignored). With lerp the body gets a smoothed move target instead of a
  teleport; without, a teleport and pull joint reset. Then the position smoothing factor
  = 0.8. (The original also mirrors a dragged character of less than ten times the own mass,
  but a monster that holds somebody never reaches the flip: §16.2 step 13.)

### 16.7 Death wiggle

Nothing when the death duration ≤ 0. noise = (perlin(WalkPos·0.002, WalkPos·0.003) −
0.5)·5, s = 1 − timer/5.
- Base limb: the head; if the head is the main limb and only itself is connected to
  it, none; if a torso exists (severed allowed) with more connected limbs than the head,
  the torso. No head: the first non-severed torso; none → stop.
- Connected set K = limbs reachable from the base through joints (empty for none). Tail
  = first non-severed Tail limb.
- Base torque √m·Dir·(sin WalkPos + noise)·30·s; the tail (if in K) the same with −Dir.
- WalkPos += dt·10·s.
- For each limb in K except head, tail, severed and disabled bodies: force (C − pos)·
  sin(WalkPos)·√m·30·s with a 10 m/s velocity cap (C = centre of mass). A limb with
  mass ≤ 0 or invalid offset: report an error, timer := 5, stop. (Client: lights and
  sprites fade by timer/5.)

The Perlin function is a deterministic library routine (UNVERIFIED algorithm, §22).

### 16.8 Dragging and eating (summary)

- There is no mass limit for the holder. Mouth limb = first Head (none → stop).
- Authority: line of sight from the mouth (or the character position in simple physics)
  to the target, across sub/outside spaces; a blocking body (subs ignored) releases the
  target.
- Eating (non-humanoid, `caneat`, input allowed, has a head): mouth position = head
  position + rotated (`mouthpos`.x·w/2, `mouthpos`.y·h/2), w and h of the whole body with its
  round caps, x mirrored with the limb (character position in simple
  physics). extent = max(head's max extent, 1) m; too far (water: distance, land:
  horizontal) → release. eatSpeed = `eatingspeed` / (√max(target mass, 1)·10);
  eatTimer += dt·eatSpeed. drag = clamp(10·eatSpeed, 0, 40); if > 0.1 the target's main
  limb rotates toward the mouth limb's angle with k = 2·drag, and its main limb (unless
  in simple physics) and collider are pulled to the mouth with k = sin(eatTimer) + drag.
  Water: mouth force diff·mouth mass·50·sin(eatTimer)·max(sin(0.5·eatTimer), 0). Land:
  f = sin(100·eatTimer)·mouth mass; impulse (0, f·`eatimpulse`) capped 64 m/s, torque
  −f·`eattorque`. Jaw (first Jaw limb) torque −sin(150·eatTimer)·mass·25. OnEating
  effects (`character-health.md`).
- Dead target (after the OnEating effects): pf = clamp(eatSpeed/2, 0.02, 0.5); dmg = `eatingspeed`.
  1. **Gate A**: one draw `Value()` from the **unsynced** stream; < pf/6 → a *cosmetic hit*
     with `internaldamage` of strength dmg.
  2. **Gate B**: one more unsynced draw (always taken, after gate A's hit if there was one);
     < pf → a cosmetic hit with `bleeding` of strength dmg.

  A *cosmetic hit* is on the target's **main limb**. Its hit point is the target
  **character's** position, not the limb's. Sound is off. It runs only steps 3–4 of the
  limb damage routine (`character-health.md` §5.5): no stun, impulse, `ApplyDamage`, attacker
  or OnDamaged effects.
  - The affliction is never admitted to the target's health, so eating does not change a dead
    body's afflictions.
  - Step 3 still draws one unsynced `Value()` for the template and applies the limb's
    modifiers.
  - **[client]** damage or blood particles appear as in `character-health.md` §5.5.1 "Sounds and particles".
  - A bleeding hit on a target that bleeds leaves a blood decal of size clamp(bleeding/5,
    0.5, 1) in its hull.
  - dmg ≤ 0 creates no affliction, so no step-3 draw and nothing visible.

  Unsynced draws per tick, in order: A, [A's step-3 draw], B, [B's step-3 draw], [sever
  draw below].
  - **Bite boundary**: frac(eatTimer) < 0.5 **and** frac(eatTimer − dt·eatSpeed) > 0.5 (f32).
    This means an integer was just crossed, with the previous fraction strictly above 0.5.
  - At a bite: if no severable joint remains (a joint not severed, `canbesevered`, both
    limbs not severed), drop the target's inventory when the eater is lighter, queue the
    target's removal, pet hook, release. Otherwise, unless this is a multiplayer client,
    sever a random severable joint (unsynced draw).
- Latching is AI (latch spec).

### 16.9 Leg penalty quirk

Leg penalty: for each foot, sum := sum + clamp(sum + lerp(0, 0.5, damage), 0, 1)
(the running sum is added twice); result clamped to [0, 1]. Reproduce as is. Used for
limping (§6.3, §16.4).

---

## 17. Death and kill effects on animation

On death (`character-health.md`): movement and TargetMovement = 0, held items dropped (unless
hands are locked or the player disconnected), selections cleared, pull joints reset,
**every revolute limb joint's motor disabled** (no joint friction: the corpse goes
limp). The character update stops at "dead" (no control, no AI), AI characters force
simple physics off, and animation still runs: humanoids fall prone for 5 s (§5 step 5),
fish die-wiggle for 5 s (§16.7).

---

## 18. Step events (hooks)

The simulation emits a step event; sounds and particles are client-side consumers.
- Walking: one event per half cycle, alternating feet, when the walk phase crosses a
  multiple of π (§6.8 step 7). Sound: the foot's hit sound, or water footsteps when the
  hull has more than 5 px of water and the foot is near the floor; worn items may add
  sounds (audio spec).
- Climbing: when a foot's snapped rung changes (§10 step 8), with the limb's sound
  interval (0.4 s); sound "footstep_armor_heavy" is the client's choice.
- Fish walking: §16.4.

---

## 19. Constants

### 19.1 Hard-coded (humanoid unless noted)

| Value | Units | Meaning |
|---|---|---|
| 20 | m/s | TargetMovement component clamp |
| 0.4 | factor (s = 0.352) | default `movementlerp` |
| 0.3 | factor (s = 0.216) | swim and climb movement smoothing |
| 0.2 | factor (s = 0.104) | fish walk movement smoothing |
| 0.5 / 0.01–0.1 | linear lerp t | fish swim collider velocity / backwards |
| 0.005 | m/s | movement.x snap to 0 |
| 0.5 | factor | upward collider velocity halving on ground |
| 55° (0.819152), 30° (0.5) | normal x | too steep / slowing slope |
| 1.7 | m/s | stairs/uphill cap, steep-slope push |
| 1.5 | factor | walk cycle multiplier on stairs/uphill, severed shin |
| 1.0, 1.5 | m/s | wading: minimum speed, maximum slowdown |
| 0.3 | m/s | limp TargetMovement cap |
| 0.5 | m | minimum head height for get-up scaling |
| 0.8, 2.0, 1.2 | × getUp | uphill x / y smoothing, head factor |
| 0.05 | m | uphill torso bob |
| 0.06 | m per m/s | waist lead |
| /100 | | `stepliftamount` to metres |
| 1/150 | rad per strength | space-herpes torso droop |
| 5 | m/s | airborne foot velocity mismatch |
| 10 | strength | airborne leg recovery |
| −0.15 | m | stance foot target below floor |
| 0.75, 50 | factor, strength | foot-damage step shortening |
| 2 | factor | uphill foot lift |
| 0.4 | m | foot below waist minimum |
| 1.5π | rad | hand swing phase |
| 0.35, 0.15 | m | crouch stance foot x, back-foot lift |
| 0.2 | × step.x | standing foot spread |
| 0.1, 0.5 | m | standing foot drop, floor snap range |
| 100, × 2 | torque, force | crouch leg hold |
| 10, 0.5, 50 | rad/s, rad, × mass | idle upper arm |
| 100, π/2 | × mass, rad | idle elbow / wrist |
| 10 | 1/s | collider upright angular gain |
| 0.001 | rad | upright tolerance |
| 0.5 | s | swim/walk state lock |
| 5, 1 | s | death animation, falling-prone duration |
| 0.5, 5 | factor, s | impact stun |
| 20°, 170°, 190°, 340° | deg | humanoid swim facing from roll |
| 20°, 160°, 200°, 340° | deg | fish (no mirror) facing from roll |
| 0.4 | m | swim aim minimum distance; swim torso anchor height |
| 5 | k | swim torso pull, surface head pull |
| π/4 | rad | swim aim tilt, climb head angle |
| 50 | px | surface threshold |
| 0.05, 0.2 | rad, factor | surface WalkPos bump, vertical keep |
| 1, 0.001, 0.3, 0.4, 0.1 | | leg increment cap; treading water |
| 1.2 | | swim leg torque penalty base |
| 0.2, 0.1, 0.25; 1.5, 3.5, 2, 3 | m; divisors | idle swim hands |
| 1, 0.1 | m/s, factor | stroke lead from head velocity |
| 0.3, 0.1 | m, cap | stroke minimum reach, holding hand strength cap |
| 0.05 | s | use-item timer |
| 0.9 | × arm | use-item reach clamp |
| 500 | N | `Grab` pull max force |
| 25·dt | factor | held item rotation smoothing |
| 15 | rad/s | held item hand IK max ω |
| 100, 10 | × mass | hand IK arm / hand torque |
| 0.01 | m | hand IK reach margin |
| 1.0 | rad | impossible-triangle angle |
| 40 | px | cursor facing dead zone |
| 0.2 | s | default flip lock |
| 0.35, 0.2, 0.1 | × climb body distance | climb torso / head / collider offset |
| 0.1, −0.5 | | climb hand bob, top cap |
| 0.75, 0.5, 1 | × ladder width | climb hand x |
| 2, −8 | torque·Dir | climb hand torque, knee bend |
| 2.7, 0.05, 0.2 | | climb foot offsets |
| 0.8, 0.3, 20, 50, 5 | | climb lift force |
| 16 | px | ladder stacking threshold |
| 0.1 | s | fish settle delay after spawn |
| 0.1, 0.2 | m/s, ratio | fish target direction thresholds |
| 10 | m² | fish main-limb pull snap |
| 5·dt | factor | fish idle WalkPos smoothing |
| 2 | m/s | fish aiming speed cap |
| 3, 2 | factor | fish step vector |
| 0.1 | × movement.x | fish foot lead |
| 30, 0.002, 0.003, 10, 10 m/s | | death wiggle |
| 0.1, 10, 40, 50, 100, 150, 25, 6 | | eating |
| 0.75, 0.1, 0.2, 0.8, 1 s, 2 s, 0.15 s, 10 s, −20 | | CPR |
| 5000, 200, 0.2, 0.5, 1.4, 1.5 | | dragging |

### 19.2 From animation params

Field names, defaults and scaling are tabulated in `character-params.md` §5. Which
fields each section reads: §6 walk/run/crouch fields; §9 swim fields; §10 climb fields
of walk/run; §16.3 fish swim fields; §16.4 fish walk/run fields.

### 19.3 Vanilla human (install, for tests)

| | Walk | Run | Crouch | SwimSlow | SwimFast |
|---|---|---|---|---|---|
| movementspeed | 1.7448974 | 4.7247353 | 1.4841671 | 1.5 | 2.5 |
| cyclespeed | 3.1523502 | 1.8 | 3.528752 | 3.640148 | 3.640148 |
| stepsize | 1, 0.39 | 1.3, 0.5 | 0.8766, 0.4798 | | |
| head / torso position | 3.2 / 2.5 | 3.1515 / 2.4530 | 2.7888 / 1.9477 | | |
| getupforce | 1 | 0.7 | 1 | | |
| head / torso lean | 0.05 / 0.05 | 0.1206 / 0.0687 | 0.2 / 0.0064 | | |
| footmovestrength | 6 | 9 | 8 | | |
| footlifthorizontalfactor | 0.3 | 1 | 1 | | |
| footangle (deg) | 5 | 10 | 5 | 65 | 65 |
| legbendtorque | 15 | 50 | 15 | | |
| handmoveamount | 0.4287, 0.0797 | 0.15, 0 | 0.23, 0.2078 | 0.53, 0.0625 | 0.53, 0.0625 |
| handclampy | −1 | −0.1 | −0.2 | | |
| stepliftamount / offset / freq | 3 / −0.5 / 2 | 5 / −0.5 / 2 | 4 / −0.5 / 2 | | |
| head / torso angle (deg) | 0 / −5 | 0 / −10 | 0 / −10 | 20 / 0 | 20 / 0 |
| head / torso / foot torque | 60/100/70 | 60/200/80 | 50/170/25 | 10/20/1 | 10/40/5 |
| steertorque / legtorque | | | | 2 / 12 | 2 / 12 |
| legmoveamount / legcyclelength | | | | 0.3741 / 8.1974 | 1.7241 / 5.1599 |

Values rounded here; tests read them from the install (`character-params.md` §7).

---

## 20. Worked examples

### 20.1 Human walking right, one tick

Vanilla walk params, healthy, SM = 1, Dir = +1, on the ground, collider upright, dry
hull, flat floor at y = 0, collider centre at y = 1.125 m (0.70 + 0.15 + 0.275).

- TargetMovement = (1, 0) × 1.7448974 = (1.7448974, 0). Moving fast? 1.745 > 3.235 no →
  Walk. Wading: dry → no slowdown.
- Phase at tick start W = −1.000 rad: wx = 0.540302, wy = −0.841471; step =
  (0.5·0.540302, 0.195·(−0.841471)) = (0.270151, −0.164087) m.
- movement: from rest 0 + 0.352·1.7449 = **0.614204** m/s, next tick 1.012208, ratio
  0.648 per tick; steady **1.744897**. Collider v.x = movement.x (cos 0 = 1); levitation
  sees |1.125 − 1.125| ≤ 0.01 and leaves v.y.
- getUp = 1/0.5 = 2, × max(1.6, 0.5) ≈ 3.2 → snap to pose.
- Lift: offset = −π/2; sin(−1·2 − π/2)·0.03 = sin(−3.570796)·0.03 = **+0.012484** m.
- Torso B = (x + 1.744897·0.05, 0.012484 + 1.25) = (x + **0.087245**, **1.262484**);
  head B = (x + 0.087245, **1.612484**); waist B = waist + (0.104694, 0); torso rotate to
  −0.0872665 rad (k 100), head to 0 (k 60).
- Advance (steady): ΔW = −rad(3.1523502)·1.744897 = −0.0550189·1.744897 =
  **−0.0960023** rad → W = −1.0960023; a full cycle (two steps) = 65.45 ticks =
  **1.091 s**, body travel 1.904 m.
- Left foot (i = −1): f = (0.270151, −0.164087) → y = −0.15; lift factor (h = 0.3,
  foot assumed 0.270 m ahead of the waist): inverseLerp(0.5, −0.5, 0.270) = 0.230 →
  0.7 + 0.6·0.230 = 0.838 → y = **−0.1257**; target (x + 0.2702, −0.1257): the stance
  foot.
- Right foot (i = +1): f = (−0.270151, 0.164087); foot 0.270 m behind: factor 1.162 → y
  = **0.1907**: the swinging foot. MoveLimb k = 6, foot IK leg torque 15, foot torque 70,
  foot angle 0.0872665 rad.
- No step event (sin(−1.096) < 0 and wy < 0). Next events at W = −π (left) and −2π
  (right).
- Hands: hx = −0.540302·0.42871723 = −0.231637; hy = −1 + |sin(−1.0960023 −
  4.712389)|·0.0796659 = **−0.963580**; right target = torso + (0.2316, −0.9636), left =
  torso + (−0.2316, −1.0).

### 20.2 Hammerhead swimming right, one tick

Vanilla: jointscale 1, main limb Torso, `canwalk` false, collider capsule r 0.8 m, h 3.0
m → mass 10·(2·0.8·3.0 + 2·π·0.8²) = 10·(4.8 + 4.0212) = 88.21 kg (overlap counted
twice, `physics.md` §3.1). Limbs (density only; the XML `mass` attribute is not used for
bodies — UNVERIFIED, §22): head 170×140 px ρ 50 → 119 kg; torso 150×150 ρ 10 → 22.5 kg;
tail1 100×120 → 12 kg; tail2 200×80 → 16 kg; tail3 290×40 → 11.6 kg. SwimSlow: speed 8,
steertorque 40, waveamplitude 18, wavelength 145, torso/head/tail torque 140/60/190,
head = torso = tail angle 90°, `flip` false, `mirror` false.

- AI steering (1, 0) → normalised × 8 → TargetMovement (8, 0). Fast? 8 > 10.0001 no →
  SwimSlow.
- forward (collider at −π/2) = (1, 0), d = 1 → t = 0.5: v = lerp((6, 0), (8, 0), 0.5) =
  (7, 0).
- μ = −π/2; mainAngle = π/2; torso at 0 → no shift.
- Collider rotate to −π/2, k 40: τ = 88.21·e·60·0.40 = 2117·e (e.g. θ = −1.50, ω = 0 →
  e = −0.0708 → −149.9 N·m). Torso → 0: 22.5·60·1.40·e = 1890·e. Head → 0: 4284·e. Tail1
  → 0: 1368·e.
- Wave: WalkPos −= 8/145 = 0.055172 rad/tick (period 1.898 s); sine torques 12·18·sin W =
  216·sin W (tail1), 288·sin W (tail2), 208.8·sin W (tail3).
- Torso pull target = lerp(B, collider, 0.5). Facing: −90° → 270° → right; `flip` false
  → no flip.

### 20.3 Crawler differences

jointscale 0.65; head `steerforce` 10 and torso 0.1 → in water each gets force
TargetMovement·steerforce·mass·max(SM, 1) at its pull anchor; SwimSlow wavelength
40.9427·0.65 = 26.61 → ΔWalkPos = 4/26.61 = 0.1503 rad/tick at 4 m/s. Walk: step
(0.4575, 0.5592)·0.65, torso height 0.7075·0.65 = 0.4599 m, ΔWalkPos = −v.x·3.7959/0.65/100
per tick, step lift 0.2 m, frequency 1, offset 0.6π.

---

## 21. Test plan

Hand-written fixtures only: a minimal humanoid ragdoll (torso, head, waist, two
thigh/shin/foot chains, two upper-arm/forearm/hand chains, two colliders) and a minimal
fish ragdoll (torso, head, two tail limbs, one foot), with hand-written animation files
for each type.

Unit tests:
1. Smooth step values (§1.2 table), double evaluation, exact endpoints.
2. `pull` impulse (mass independence, 100 m guard, off-centre spin); `rotate` torque
   (1/60 prediction, wrap vs clamp, mass factor, kinematic path).
3. Parameter selection and moving-fast thresholds (epsilon in water only).
4. Movement limits: normalise in water only, temporary limit, multiplier stacking and
   reset (0.5 and 1.3 → 0.8).
5. Walk cycle: advance per tick, foot targets with −0.15 plant and lift factor, step
   events at multiples of π alternating feet, hand targets using old phase for x and new
   phase for y (§20.1 numbers).
6. Standing still: swapped foot order, crouch stance, floor snap within 0.5 m.
7. Swim: facing from roll dead zones, surface limiter, backwards-swim lerp, leg kick
   period, treading water.
8. Ladder: rung snapping with truncation toward zero, sliding, collider lift clamp near
   the floor and above the top.
9. Foot and hand IK: straight-leg branch, impossible triangle → 1.0 rad, angle wrapping
   to within π of the torso / upper arm.
10. Fish: settle delay, flip state machine (delay, negative cooldown, hull halving,
    remote immediate), mirror positions about the centre of mass, horizontal sheet range
    (255°), wave per tick with wrap, main-limb pull target snap at 10 m².
11. Fish walk: cycle from main limb velocity, ×3/×2 step vector, claws of the same type
    in phase.
12. Leg penalty double-add quirk; crouch extra angles used as radians.
13. Eating a dead body (§16.8): with a fixed unsynced seed, the draw order A, [A hit], B,
    [B hit], [sever]; the target's afflictions are unchanged after many ticks; bleeding hits on a
    bleeding target in a hull add decals; bite boundary only when the previous fraction > 0.5.

Parity (needs the install and a probe in the original, `#[ignore]`):
- **Walk trace**: spawn a human on a flat hull floor, hold Right for 300 ticks, dump per
  tick WalkPos, movement, collider position/velocity and every limb transform; compare.
- **Run, crouch, swim, ladder traces**: same procedure.
- **Hammerhead swim trace**: TargetMovement (8, 0) in open water for 120 ticks.
- **Crawler walk trace** on a hull floor.
- **Death**: kill a human and a crawler, record 5 s (needs the Perlin routine).
- CPR revive roll consumes exactly one synced draw per pump after 2 s.

## 22. Open questions / UNVERIFIED

1. Crouch extra head/torso angles are used as radians (editor range suggests degrees):
   confirm by observing the crouch pose; Abyssal reproduces the radian use either way.
2. Climbing equilibrium: with no input, does the collider hold still or drift? Measure
   collider y on a ladder in the original.
3. Collider re-enable clamp order for humanoids (§5 step 7): verify with a get-up trace.
4. Whether any AI path writes TargetMovement without the movement limits (AI spec).
5. Limb lengths (§7.3) are hand-computed; log the arm and leg lengths in the original.
6. Perlin noise algorithm used by the death wiggle (shared library): port and compare.
7. ~~Limb blink details~~ — resolved from the source (§3.8.1): blinking is physical.
8. Order of speed-multiplier stacking within a tick (health update stacks, control or
   AI computes and resets): confirm with a status-effect speed trace.
9. Body masses ignore the XML `mass` attribute (density only): confirm with a body dump
   of a spawned hammerhead (collider 88.21 kg, tail1 12 kg, head 119 kg).
10. Stun decay rate (`character-health.md`): decides how long impact stuns last.
    Answered by `character-health.md` §10.2: 1 per second (stun strength = seconds left).
11. Settled from the reference (no longer open): the §10 step 9 clamp needs a floor
    fixture of category Wall or Level from the last floor recompute; a recompute that
    finds no stand candidate clears the fixture, so the stale `standOnFloorY` is not
    used. Worked case for the parity run: on the Humpback, a climber resting on the
    closed central hatch with Down held would otherwise hover ~0.8 m above where the
    hatch was; after the hatch opens, the forced recompute's 3.2 m ray misses the deck
    below by ~2 cm, the fixture stays empty and the character climbs on down.

## Ledger notes (to apply)

- `S/Characters/Animation/AnimController.cs` — studying, reference: "Shared state, param selection, moving-fast thresholds, speeds, use/hold item, hand IK, ladders, temporary swaps, constant torque. (spec: docs/specs/animation.md §3–§4, §7.2, §10, §12)"
- `S/Characters/Animation/HumanoidAnimController.cs` — studying, reference: "Humanoid update order, walk cycle, standing, swim, foot IK, falling prone, CPR, dragging, flip. (spec: docs/specs/animation.md §5–§11, §14–§15)"
- `S/Characters/Animation/FishAnimController.cs` — studying, reference: "Fish update order, sine swim, walking monsters, flip/mirror state machine, death wiggle, eating. (spec: docs/specs/animation.md §16–§17)"
- `S/Characters/Character.cs` — add to notes: "input → target movement, movement limits, speed multiplier, can-run, cursor facing (spec: docs/specs/animation.md §4)"


## Implementation status (Abyssal)

Implemented from this spec in `crates/abyssal-sim/src/sim/characters/`: `anim.rs` (§1
helpers, §3 state, parameter selection, speeds, constant torque, §4 control, §7 IK and
limb lengths, §11, ray-checked limb placement, §18 step events), `humanoid.rs` (§5, §6,
§8, §9, §12.3, §15), `ladder.rs` (§10, both controllers), `fish.rs` (§16 except §16.8; §14 and §16.8 are in `drag.rs` and `cpr.rs`, see the status of
`cpr-and-dragging.md`; test 13 is in `crates/abyssal-sim/tests/dragging.rs`),
`control.rs` (§4 as step 20 of the character update in `TickSet::Characters`; the
controller dispatch in the first pass of `TickSet::Animation`). The noise of §16.7 is
`abyssal_core::perlin::NoiseMap` (`character-rendering.md` §6.9). The temporary
controller stand-in is gone; its impact-stun, cannot-move and re-enable rules are §5
steps 4, 6, 7 and §16.2 steps 5, 6, 9.

Design: the controller state is `Animator` (`Ragdoll::anim`): the five parameter sets
cloned from the species at spawn, `Anim` state, `TargetDir`, `WalkPos`, swim cycles,
crouching, swimming with its 0.5 s lock, death/fall/use-item timers, flip lock, fish flip
timer and cooldown, creation time (fish settle delay), speed multiplier (1), per-tick
disabled flags, limb lengths (§7.3, measured at spawn), ladder grip. All per-tick
arithmetic is literal (no dt scaling) except the timers.

API (`Simulation`): `set_character_input(id, Option<MovementInput>)` (left, right, up,
down, run, crouch, ragdoll: makes the character the controlled one; §4.1 and the
controlled branch of `ragdoll.md` §9.3), `set_character_cursor`, `set_character_facing`
(`TargetDir`, as AI would), `set_character_ladder(id, Option<LadderGrip>)` (a ladder
rect in world px; hook until ladder items can be selected), `set_target_movement` (AI
stand-in), `flip_character` (now also sets `TargetDir`). `CharacterEvent::Step` carries
§18 events.

Tests: unit tests in `anim.rs` (§1.2 table and the §20.1 movement numbers, `rotate`
torque incl. the §20.2 collider torque, wrap vs clamp, mass factor, small helpers,
movement limits), `humanoid.rs` (§20.1 worked example: step, lift, torso/head targets,
ΔWalkPos, foot targets with the −0.15 plant and lift factor, hand targets with old/new
phase, cycle length), `ladder.rs` (rung snapping), `fish.rs` (§16.9 quirk, 255° sheet
range, §20.2 wave step and collider lerp). `tests/animation.rs` (hand-written humanoid
and fish): standing pose, walking 3 s (distance, phase, alternating step events),
running and turning, crouch collider and pose, swimming, climbing a ladder and letting go,
fish swimming forward, falling prone when stunned and getting up. Existing
`tests/characters.rs` adjusted where the stand-in's limp limbs were asserted.
Install (`characters_stay_together_in_humpback`): vanilla human standing 600 ticks: head
161.8, torso 122.1, waist 95.5, feet 10.7 px above the floor; limb lengths 0.2839 /
0.2884 / 0.3840 / 0.5005 m (matches §7.3); walking right 300 ticks: 841 px relative to
the sub (steady movement 1.7449 m/s), WalkPos −28.62, 9 step events, pose kept.

Items (2026-12-20): only the §12.2 rule "item placed with its handle at the holding
hand's pull anchor, then hand IK" is implemented, for handheld weapons
(`sim/weapons/hold.rs`, see `handheld-weapons.md` status). Missing from §12.2 for the rest
(spec session needed): how `holdpos`/`aimpos` and `holdangle`/`aimangle` give the hand
target and item angle outside the aim branch (units, rotation by torso angle, facing
mirror), `handle1`/`handle2` defaults and which hand takes which handle for two-handed
items, the queued parameter list of `HoldItem`, the smoothing formula in full, and the
placement of non-weapon holdables.

§12.1 `UpdateUseItem` (2026-12-21): `sim/characters/use_item.rs` (state and 0.05 s timer,
no-movement branch with facing and walking toward the target, hands clamped to 0.9 × arm
length from the right/left shoulder or main limb before and after the move amount, both
hands disabled and pulled, low-target crouch with the crouch `movedownamountwhenstationary`
when crouching); used by the repair fix animation (`repair.md` §3 step 7.1, test
`fix_animation_targets_the_item`). Timed picks and opened cabinets (`grabwhenselected`) call it from step 12
of the controller since 2026-12-22 (`Reach`; test `hands_reach_for_the_item`).

§3.9, §4.1–§4.2, §6.3 (2026-12-22): `slowdown.rs`: temporary animations requested by
`<TriggerAnimation>` (files loaded with the content), movement penalties of injuries, limping,
the speed multiplier of afflictions, effects and worn stats, `DisableRunning`; install test
`a_suit_and_injuries_slow_a_human_down`.

§3.8.1 (2026-12-22): `characters/blink.rs`, parameters `BlinkParams` in `abyssal-content`; the
texture origin reaches the client as `LimbSnapshot::blink_origin`.

Parity audit S2 (2026-12-22, `docs/audits/2026-12-22-parity-submarine.md` §11): aiming in water,
on ladders and with melee weapons, aim wobble (`weapons/hold/place.rs`), secondary limb types and the
submarine's velocity on ladders, limping steps, gliding mirrors, secondary items that keep the pose
(what the hands and seats hold is `InHand`, written before the controllers pass). The reverse
flag and the flip permission come from the enemy AI.

Not implemented (hooks): the editor test pose (§12.4), network movement override,
fish aiming (§16.3 step 5), stuck
limbs (none exist). Ladder stacking (§10 step 4) and the release of ladders without
triggers (step 11) come from the selected ladder (`interaction.md` §8, implementation
status there); `set_character_ladder` stays as a debug path.

Assumptions (verify with the probe):
1. "≈ 0" (moving horizontally, horizontal input at the surface) is |x| < 1e−4.
2. §6.3 limp = −0.1 + 1.1·legPenalty + herpes (the "starting at −0.1" belongs to the
   limp sum); a healthy leg penalty is 0, so the swim leg torque factor is 1.2.
3. §7.2 upper-arm sprite orientation = the limb's `spriteorientation` (degrees), else the
   ragdoll's `spritesheetorientation` (human 180° → a hanging arm has angle 0).
4. §7.3 legs are measured on the right side (left as a fallback), like the arms.
5. §7.1/§7.2: shin, foot, forearm and hand rotations do not wrap (like thigh and upper
   arm); the hip is the thigh-side anchor of the joint to a Waist/Torso limb, the shoulder
   the body-A anchor of the joint from the upper arm to a Torso/Waist limb.
6. §6.5 "uphill" and "moving horizontally" are evaluated before the steep-slope push;
   the stairs/uphill branch moves the head with the torso's 0.8/2 factors and bob.
7. §6.8 step 4 uses the jointscale-scaled `footmoveoffset.x`; no waist → torso.
8. §6.9 `stepsizewhenstanding` counts as set when either component is non-zero.
9. §9 step 7: the `movement.y` reduction is inside the surface condition.
10. §9 step 9: treading-water increments are added on top of the regular ones.
11. §11 head protection: hand IK with arm torque 0.1·strength, hand torque 1.
12. §5 step 7 keeps the collider's angle (step 8 straightens it); §16.2 step 6 does not
    touch the velocity.
13. Standing always uses the grounded type and swimming always the swimming type, whatever the
    water flag says during the 0.5 s swim lock (audit M7).
14. Unloaded animation files are used as zeros (original); types a species does not use
    are absent.
15. §3.4 heights come from the current grounded type: Crouch, or Run when "moving fast" (§3.3,
    so by the climbing speed on a ladder and the swimming speed in water), else Walk; refreshed at
    the start of every controller update (replaces `ragdoll.md` implementation assumption 4).
16. §10: the knee torque goes to the shins; the leg-angle skip compares the shin with the
    waist/torso;
    the head's "moving down" is TargetMovement.y < 0; "collider height" is the capsule's
    `height`; step 9's clamp needs a floor fixture whose category is neither Stairs nor
    Platform (§22 item 11); `ladder.rs` tests the floor fixture's categories (fixed
    2026-12-20).
17. (Removed: the crouch flag follows the key every tick, §4.3.)
18. The debug control without a cursor faces the horizontal input (not the original's
    rule, which needs a cursor).
19. §16.6: with `mirrorlerp` the drawn limbs glide (`ragdoll.md` §11); the mirror runs for
    grounded params or swim params with `mirror`.
20. §16.3 tail multiplier: |main − tail| from body angles, |mainTarget − tailAngle| from
    the params; §16.4 torso/head move whenever the height is set (not NaN).
21. §16.4 step events fire on every tick their condition holds (no interval).
22. §12.3 without a cursor (AI) the head is not turned.
23. (Removed: §15 step 4 is a plain mirror in x.)
24. §4.2 on land the raw vector is not normalised but its length is clamped to the
    speed, so Right+Up walks at speed/√2 horizontally.

Findings: in Humpback the hammerhead (pushed out of a hull, pressed against the hull) is
pulled together by its swim pull joint and pushes the submarine to 0.6–1 m/s within 10 s
(the submarine's own character handler, `physics.md` §6.3, is still missing); an idle
conscious swimmer hovers (§9 step 8 lerps the collider velocity to 0) and its collider
can fall asleep; the §6.9 elbow/wrist torques overshoot on very light hand bodies
(< 0.1 kg), vanilla masses are stable.

Spec questions: assumptions 2, 3, 4, 9, 10, 16 and 21 are readings of ambiguous
sentences; the epsilon of assumption 1; whether §16.6 mirror means "on land" or "grounded
params".

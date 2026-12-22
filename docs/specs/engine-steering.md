# Engines and steering (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the **engine** item
component (target force, force smoothing, power draw, the thrust applied to the
submarine body, rotation/flip rules, propeller damage, network) and the **steering**
item component of nav terminals (controlled sub, manual steering, autopilot with
maintain-position and path following, obstacle avoidance, the velocity and position
signals, docking-port lookup, round-start maintain position, network). The ballast side
of steering is the pump's `set_targetlevel` input (`pumps-vents-oxygen.md` §3.4); the
submarine body, drag and buoyancy are `physics.md` §6.4; power is `power.md`. Path
finding, level cells and AI orders are other specs and are hooks here.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§16 says how).

Related: `power.md` (§2.2 powered fields, §4.2 voltage, §5.1–5.3 consumers, §11 repair
adjustment and tinkering), `physics.md` (§1 units, §6.4 sub forces, §6.6 force helper
and velocity cap), `signals.md` (§5 sending, §7.1 generic inputs, §15 number text),
`pumps-vents-oxygen.md` (§3.4 pump inputs, §8 neutral ballast level),
`sonar.md` (transducers decide the controlled sub, display scale for clicks),
`turrets.md` (§5 barrel rotation of rotatable thrusters), `game-loop.md` (§3.3 item
order, §6 power before items), `submarine-format.md` (legacy rotation rule).

Path abbreviations as in `reactor.md` (`S/`, `C/`, `V/`, `L/`).

## Sources

- `S/Items/Components/Machines/Engine.cs` (attributes, update, force, power, rotation,
  propeller damage, broken update, `set_force`, save flip handling, legacy load rule)
- `C/Items/Components/Machines/Engine.cs` (HUD slider, lock indicator, animation,
  particles, client event read/write)
- `V/Items/Components/Machines/Engine.cs` (server event read/write)
- `S/Items/Components/Machines/Steering.cs` (state, controlled sub, update, autopilot,
  avoidance, path, steering velocity, AI operation, `velocity_in`)
- `C/Items/Components/Machines/Steering.cs` (HUD input, maintain-position clicks and
  nudges, docking assist, client event read/write, `MaintainPos`/level flags)
- `V/Items/Components/Machines/Steering.cs` (saved flags, server event read/write)
- `S/Items/Components/Machines/Controller.cs` (only: none of its logic couples to
  engines or steering beyond ordinary signals; see §13)
- `S/Map/Submarine.cs` (`ApplyForce`, `EnableMaintainPosition`, `Velocity`,
  `RealWorldDepth`), `S/Map/SubmarineBody.cs` (`ApplyForce`),
  `S/Physics/PhysicsBody.cs` (`ApplyForce` with velocity cap),
  `S/Networking/NetConfig.cs` (max body velocity 64)
- `S/GameSession/GameSession.cs`, `V/Networking/RespawnManager.cs`,
  `S/Events/Missions/SubmarineEncounterMission.cs` (callers of maintain position)
- `S/Serialization/XMLExtensions.cs` (`ParseVector2`), `L/Utils/MathUtils.cs`
  (`RotatePoint`, `InverseLerp`, `NearlyEqual`), `S/Physics/Physics.cs` (display to
  real-world ratio 1/100), `S/Map/Levels/Level.cs` (`GetRealWorldDepth`)
- Install data: `Content/Items/Engine/engine.xml`, `Content/Items/Legacy/legacyengine.xml`,
  `Content/Items/Command/command.xml`, `Content/Upgrades/UpgradeModules.xml`,
  `Content/Talents/Captain/TalentsCaptain.xml`, `Content/Talents/Mechanic/TalentsMechanic.xml`,
  `DLC/Home & Harbor/Content/Items/Engine/DescendantEngines.xml` (plasma thruster),
  vanilla subs (wiring check: `velocity_x_out` → engine `set_force`, `velocity_y_out` →
  pump `set_targetlevel`)

## 1. Units, time, order

- Forces in sim units (N, `physics.md` §1); positions in display units (px; 100 px =
  1 m); submarine velocity in sim units (m/s). Engine force and steering values are
  percentages −100…100.
- dt = item step 1/60 s.
- Order in a tick: power phase (consumption asked from the **previous** item update's
  target force; voltage stored) → items in list order: the nav terminal sends
  `velocity_x_out` / `velocity_y_out` during its update; an engine uses the latest
  received value at its own next update (same tick if it comes later in the item list,
  next tick otherwise). Engine forces are accumulated on the sub body and integrated by
  the physics step of the **next** fixed update stage (`physics.md` §6.1).

## 2. Engine: attributes and state

Save rule (generic, `reactor.md` §2.1): saveable properties are written when they differ
from the default, editable ones always (`MaxForce`, `PropellerPos`, the two disable
flags, `RotationAffectsThrustDirection` here; `NeutralBallastLevel` for steering).
Loading applies attributes in element order through the setters.

| Name | Type | Default | Saved | Meaning |
|---|---|---|---|---|
| `MaxForce` | float | 500 | yes | Thrust scale, ≥ 0. |
| `PropellerPos` | vector | 0,0 | yes (saved **unflipped**, §4.6) | Propeller offset from the item centre (px, before item scale). |
| `DisablePropellerDamage` | bool | false | yes | |
| `DisablePropellerParticles` | bool | false | yes | |
| `RotationAffectsThrustDirection` | bool | true | yes (instance values always used) | Whether item rotation turns the thrust. |
| `AllowBackwardsThrust` | bool | true | **no** (prefab only) | Minimum thrust −100 if true, else 0. |
| powered fields | | | | `power.md` §2.2: vanilla `engine` 2000 kW / min voltage 0.5, `largeengine` 4000, `shuttleengine` 500, plasma thruster 1000. |

Runtime (not saved): **force** f (clamped to [min thrust, 100] by its setter), **target
force** f* (−100…100), **last received target force** (optional), **user**
(character), previous voltage (for stress), control lock timer (UI only), damage timer,
animation/particle state (client). The engine is active from construction.

**Legacy rule**: when an engine is loaded as part of a saved sub whose recorded game
version is older than 1.15, `RotationAffectsThrustDirection` := false (applies to
loading from a saved sub only, not to newly placed items; a sub without a recorded
version is not affected).

Vanilla data:

| Identifier | max force | consumption | propeller pos | notes |
|---|---|---|---|---|
| `engine` | 300 | 2000 | −320,0 | propeller damage range 60 |
| `largeengine` | 500 | 4000 | −760,0 | range 100 |
| `shuttleengine` | 300 | 500 | −200,0 | range 30 |
| `plasmathruster` (DLC) | 1000 | 1000 | −480,0 | no backwards thrust; has a turret component (rotatable) and a repair-tool child |
| legacy engines | 2000 / 300 | 2000 / 500 | | |

Upgrades: `increaseenginemaxforce` +8 % `maxforce` per level. Talents: item stat
"engine max speed" (mechanic, × 1.025…1.2) multiplies max force; "engine speed"
(captain, × 1.2) multiplies the final force (§4.3).

## 3. Engine power draw

Asked by the power phase for `power_in` only; 0 for any other connection or while
inactive:

consumption := (|f*| ÷ 100)^1.5 × power consumption, then the repair adjustment
(× lerp(1.5, 1, condition ratio) below the repair threshold, `power.md` §11).

The draw follows the **target**, not the smoothed force. On grid resolved: previous
voltage := voltage of `power_in`.

## 4. Engine update (item not broken)

### 4.1 Steps

1. OnActive effects with the powered rule (`power.md` §5.2).
2. **[client]** propeller animation: frame index += f ÷ 100 × animation speed × dt,
   wrapped (hook).
3. Control lock timer −= dt.
4. If power consumption = 0: previous voltage := 1, has power := true; else has power
   := voltage ≥ min voltage (only used by the HUD).
5. If a last received target force exists: f* := it. (It is **never cleared** by the
   engine itself; only a HUD/client change clears it, §6.)
6. f := f + (goal − f) × 10 dt (setter clamps to [min thrust, 100]), goal := 0 if
   voltage < min voltage, else f*. (Factor 1/6 per tick at 60 Hz.)
7. If |f| > 1 ("operating"): compute and apply the thrust (§4.2–4.4), propeller damage
   (§4.5), particles (client); if the item also has a turret component, set that
   turret's "last fired time" to now (AI/turret hook).

### 4.2 Thrust magnitude

- voltage factor v := 1 if min voltage ≤ 0, else min(voltage, 2).
- F := f × v^(2/3).
- condition ratio c := condition ÷ max condition (0 if max condition ≤ 0).
- **AI noise** (hook): noise := |F| × lerp(1.5, 1, c); the item's AI target sound range
  := lerp(min, max sound range, noise ÷ 100); its hull's AI target sound range := max of
  its own and that value.
- multiplier m := 0.1; if the engine has a **user**: m := m × lerp(0.5, 2, √(user's
  `helm` skill level ÷ 100)).
- F := F × (max force × talent "engine max speed") × m.
- If the item's repairable is being tinkered with: F := F × (1 + tinkering strength ×
  1.5).
- F := F × talent "engine speed".
- F := F × lerp(0.5, 2, c) (an engine at full condition gives twice the force of one at
  half the scale; at condition 0 it would give 0.5 but a broken engine does not run).
- If the submarine is horizontally flipped XOR (the item is flipped and has a turret):
  F := −F.

### 4.3 Direction

Force vector := (F, 0) rotated as follows:
- if the engine has no turret and `RotationAffectsThrustDirection` is false → no
  rotation;
- else: if it has a turret and the item is flipped, negate the x component first; then
  rotate by −θ, where θ = the item's rotation (radians) without a turret, or the
  turret's barrel rotation − π with one (`turrets.md` §5). Rotation is computed in
  double precision (cos/sin of the double angle) and the result rounded to float.

### 4.4 Applying it

The vector × dt × 60 is applied to the submarine (the item's sub) through the body force
helper (`physics.md` §6.6): ignored on non-dynamic bodies and when |force|² < 0.01;
reduced so the body speed does not exceed **64 m/s** in the force direction (slowing
forces are not reduced). At the fixed 60 Hz step dt × 60 = 1, so the applied force is
the vector itself. Forces of all engines and buoyancy/drag add up on the body.

### 4.5 Propeller damage (hook, attack spec)

Unless disabled: damage timer += dt; when it reaches 0.5 s it is set to 0.1 (so the
first hit comes after 0.5 s, then every 0.4 s). If the item defines a `propellerdamage`
attack: scaled range := attack damage range × item scale; propeller world position :=
item world position + propeller pos rotated (§4.3 rotation, applied even when rotation
does not affect thrust) × item scale; for every enabled, not removed character within
max(2 × scaled range, 500) px on both axes: the first limb (in limb order) that is not
severed, has an enabled body and lies within the scaled range gets the attack (no
attacker, at the propeller position, multiplier 1, plays sound); the character's last
damage source := the engine item. Vanilla: lacerations 5, bleeding 10, target force
500, sever probability 1.

### 4.6 Other engine rules

- **Broken update** (condition ≤ 0): generic broken update, then f := f + (0 − f) × 0.1
  (per tick, not dt-scaled). No thrust.
- **Flip**: horizontal flip negates `PropellerPos.x`, vertical flip negates `.y`. Saving
  undoes the item's current flips on `PropellerPos` before writing, then restores it.
- **Stress** (repair spec, deterioration under stress): current stress := |f ÷ 100 ×
  (1 if min voltage ≤ 0 else min(previous voltage, 1))|. "In use" for deterioration
  while |f| > 1; the deterioration delay runs down at |f| ÷ 100 per second. All three
  use the **smoothed** force f, never the target f\* (an engine with f\* = 100 but no
  power eases f to 0 and does not wear). Broken sound volume (client): 0 above 10 %
  condition, else |f*| ÷ 100 × (1 − condition % ÷ 10).
- **Condition and wear, worked** (repair spec §4.4, §15.5): `engine`/`largeengine` wear
  0.125/s after a 120–300 s delay, × the stress multiplier (threshold 0.9, cap 6, +0.05/s,
  −0.1/s). At full throttle with voltage ≥ 0.9 the multiplier reaches 6 after 100 s, so
  with a delay ≥ 100 s the engine goes from 100 to 0 in 800 steps (133.3 s) at 0.75/s:
  delay 120 s → below 80 % on tick 8820 (147.0 s), broken on tick 15 210 (253.5 s).
  Thrust on the way: × lerp(0.5, 2, c ÷ M) (§4.2: 2.0 at 100 %, 1.6 at 80 %, 1.1 at
  40 %), power draw × lerp(1.5, 1, c ÷ M) below the 80 % threshold (§3).

### 4.7 Particles **[client]**

While the engine works (§4.1) and `DisablePropellerParticles` is off, at the propeller (§4.5): every
`ParticleEmitter` of the component emits backwards (thrust direction + 180°) with the velocity × |f| ÷ 100, and
60 `bubbles` per second appear with the velocity −thrust (length at most 5000) ÷ 5 × U(0.8, 1.1), hull guess = the
item's hull. Code: `crates/abyssal/src/view/machine_particles.rs` (2026-12-22).

## 5. Engine signals

| Input | Effect |
|---|---|
| `set_force` | If the value parses as a float (`signals.md` §15.1; failure → ignored): control lock timer := 0.1 (HUD shows "signal controlled" and disables the slider while > 0); last received target force := clamp(value, min thrust, 100); user := the signal's sender (may be none). |
| `power_in` | power only. |
| generic inputs | `signals.md` §7.1 (e.g. `set_active`/`toggle` change the active flag; inactive → draws nothing and does not update). |

The engine sends no signals of its own (`condition_out` comes from the repairable).

**User lifetime** (settled from the source): the engine never clears its user on its
own; only the next `set_force` (sender or none) or a network/HUD change replaces it. The
skill is read live every operating tick (job skill, skill overrides, affliction
multipliers, wearable bonuses — character spec). After the character is removed from
the game its state no longer changes, so the engine keeps using the last value: Abyssal
keeps the user's last computed `helm` level when the entity is gone. A dead but not
removed character is read live.

Derived consequence: because the sender becomes the engine's user, a nav terminal that
has a user (§8) passes that character's `helm` skill into the thrust multiplier (§4.2),
even after the character has walked away from the terminal; a signal with no sender
resets it to "no user" (multiplier 0.1 flat).

## 6. Engine network

| Direction | Fields | Rules |
|---|---|---|
| client → server | f* ÷ 10 truncated, as ranged integer −10…10 (5 bits) | Server: if the client may access the item: clear the last received target force, log a change, f* := value × 10, user := client character. Always echo a server event. |
| server → client | f* ÷ 10 truncated (ranged −10…10), user id (16 bits, null id if none) | Client: delayed correction if within its correction time after a local change (5 + 16 bits stored), else f* := value × 10, user := entity with that id (if found). |

Server events are created only in reply to client events; signal-driven targets are not
sent (each side computes them from the same signals). The HUD slider (step 0.05 of its
range: 10 % steps for 0…100 or −100…100 ×2) sets f*, clears the last received target
force, sets the user and sends a client event.

## 7. Steering: attributes and state

| Name | Type | Default | Saved | Meaning |
|---|---|---|---|---|
| `AutoPilot` | bool | false | yes (instance values) | Setter side effects: §7.1. |
| `MaintainPos` | bool | false | yes (instance values) | Maintain-position mode flag (UI tick box on clients). |
| `LevelStartSelected` | bool | false | yes | Autopilot heads to the level start exit. |
| `LevelEndSelected` | bool | false | yes | Autopilot heads to the level end exit. |
| `NeutralBallastLevel` | float | 0.5 | yes | Clamped 0…1. Ballast level when not steering vertically (also used by ballast neutralisation). |
| `DockingAssistThreshold` | float | 1000 | yes | Docking-mode distance (px), client hook. |
| powered fields | | | | vanilla nav terminals: 10 kW, min voltage 0.5. Active from construction (a saved `IsActive` still applies). |

Runtime: target velocity V (each component clamped −100…100; invalid values ignored,
resetting V to 0 if V itself was invalid), steering input S (same clamp), position to
maintain (optional, world px), "refresh position pending" flag, steering path, path
finder, timers (network 0.1 s, ray cast 0.5 s, path recalculation 5 s, connected subs
1 s), avoid strength (vector), steering adjust speed a (initial 1), user (character),
AI ram timer, AI tactical target, "navigate tactically", ice spire warning, connected
subs list, last `velocity_in` time, docking sources, "searched docking ports".

### 7.1 Autopilot setter

No-op when the value does not change. Turning on: `MaintainPos` := true; if no position
to maintain: refresh it (§7.3). Turning off: position to maintain := none,
`MaintainPos` := false, both level flags := false. (These flag writes are the plain rule
of the dedicated server; with an interface the destination group of §7.4 refuses to
untick its selected box, so the flags keep the last destination.)

### 7.2 Controlled sub

Refreshed at the start of every update (before the power check) and whenever a
position is refreshed: the item's own sub, except when the item's sonar component uses
transducers (`sonar.md`): then the sub of the **first** connected transducer, or none if
no transducer is connected.

### 7.3 Refresh position to maintain

Refresh the controlled sub; position := controlled sub's world position, else (no
controlled sub) the item's sub's world position, else the item's own world position.
"Refresh pending" := (no controlled sub and the sonar uses transducers). While pending,
the first update that finds a controlled sub sets the position to that sub's position
if `MaintainPos` is set and a position exists, and (server) marks unsent changes.

On map load: if `MaintainPos`, refresh the position (the saved flags restore the mode;
the position itself is not saved).

### 7.4 Destination group (single player and clients)

Wherever the interface exists (single player, clients) the three flags **are** the ticked
state of the three radio boxes of `machine-interfaces.md` §6.3, which form one group:

- Exactly one destination D ∈ {maintain, level start, level end} is selected at any time.
  A terminal is created with **level end** selected; saved flags select their box when
  they load.
- Writing `true` to a flag selects its box and unticks the other. Writing `false` to the
  selected flag does nothing; so turning the autopilot off keeps D (its box stays ticked,
  disabled), and D is what the flags save.
- Clicking the selected box changes nothing (the tick sound still plays). So a click can
  never turn the autopilot off; only the mode switch does.
- Selecting **maintain** from another destination: position := the controlled sub's
  position (none without a controlled sub).
- Selecting a **level** destination: position := none. The path is recomputed at once
  only when the destination equals the level destination selected most recently before
  (initially level end); otherwise the old path is followed until the recalculation
  timer (§9.2 step 1, at most 5 s) runs out (quirk of the interface's bookkeeping;
  reproduce). The timer is not reset by a recomputation outside §9.2 step 1.
- Turning the autopilot on selects maintain (§7.1): coming from a level destination this
  takes the sub's position; with maintain already selected, an existing position is kept
  (e.g. the one of a map load with the autopilot off), else it is refreshed.

## 8. Steering update

1. On the first update: collect docking sources (§11).
2. Network timer −= dt; if unsent changes and the timer ≤ 0: create the event (client:
   client event and start the correction delay; server: server event), timer := 0.1,
   unsent changes := false.
3. Refresh the controlled sub; resolve a pending position refresh (§7.3).
4. If not **has power** (voltage ≥ min voltage): stop here (no signals, no control).
5. A removed user is cleared. OnActive effects applied.
6. User skill u := user's `helm` skill ÷ 100 if there is a user, a controlled sub, and
   the user has this item selected or has selected an item this one is linked to (e.g.
   the status monitor); else 0.
7. Mode:
   - **AI ramming**: if AI ram timer > 0, a tactical target exists and there is a
     controlled sub: ram timer −= dt; V := steering velocity towards the target with
     slow-down 0 (§9.4).
   - **Autopilot**: if no `velocity_in` signal arrived within the last 1 s: run the
     autopilot (§9); then throttle := clamp(dot(controlled sub velocity, V) ÷ 100, 0,
     1) (1 without a controlled sub); max speed := lerp(0.5, 1, u) × 100; V := V with
     its length limited to lerp(100, max speed, throttle). (So once the sub moves fast
     along V, an unskilled pilot's autopilot caps V at 50.)
   - **Manual**: ice spire warning off; skill gain for a selecting user with character
     info (hook, §12); then if S ≠ V: if a ≥ 0.99, V := S; else V := V + unit(S − V) ×
     min(k × dt, |S − V|) with k = (1 ÷ (1 − a))² × 10.
8. Output signals (§10).
9. If navigating tactically and the user is gone or no longer has this item selected:
   stop tactical navigation, ram timer := 0, set maintain position (§9.5).

## 9. Autopilot

### 9.1 Entry

Nothing without a controlled sub. If a position to maintain exists: V := lerp(V,
steering velocity(position, slow-down 10), 0.1) (fixed factor per tick, **not**
dt-scaled); ice spire warning off; done. Otherwise path following (§9.2).

### 9.2 Path following

1. Ray-cast timer −= dt, path timer −= dt; if path timer ≤ 0: recompute the path
   (§9.6), path timer := 5 (first update: timer starts at 0 → immediate).
2. No path → ice spire warning off; done.
3. Path progress check with minimum distance 1000 px (path spec hook: advances the
   current node when close enough).
4. Connected subs timer −= dt; at ≤ 0 refresh the list of subs docked/connected to the
   controlled sub, timer := 1.
5. If ray-cast timer ≤ 0 and a next node exists: d := (next node position − sub
   position) in sim units; if 0.001 < |d|² < 30² (within 30 m) and the node is
   **visible** (§9.3): skip to the next node. Timer := 0.5. Both the distance and the
   visibility test use the node's **stored** position, which for a node that belongs to a
   sub (the waypoint ring of an outpost) is sub-local, not a world position: such nodes
   are in practice never skipped and are only passed by step 3 (quirk; steps 3 and 6 use
   world positions).
6. Desired velocity N := steering velocity(current node world position, slow-down 2) if
   a current node exists, else 0.
7. Avoidance (§9.4) → new avoid strength W.
8. avoid strength A := lerp(A, W, 10 dt); V := lerp(V, N + 100 A, 0.1); if |V| > 100,
   scale V to length 100.
9. **[client]** autopilot hint (hook).

### 9.3 Visibility of a node

For each of the four corners (±½ border width, ±½ border height) × 1.1 around the sub's
world position: cast a ray from the corner to corner + (node − sub position) against
level and wall collision categories, ignoring the item's own sub body. Visible iff no
ray hits.

### 9.4 Steering velocity and avoidance

**Steering velocity**(target, slow-down σ): g := (target − sub world position) −
(sub velocity × 100 px/m) × σ. If |g| > 500: 100 × unit(g); else g ÷ 5.

**Avoidance** (inputs: sub world position p, sub velocity v (m/s), border width w and
height h):
- avoid distance D := (max(1000 |v.x|, 0.75 w), max(1000 |v.y|, 0.75 h)); R := |D|;
  damaging radius Rd := clamp(1.5 R, 5000, 10000). W := 0. Ice spire warning := false.
- For every level cell near p (level grid lookup with search depth 4, level spec):
  - **Damaging cells or cells with a dynamic body**: for each edge (with the cell's
    translation): q := closest point on the edge to p; e := q − p; dist := |e| −
    max(w, h) ÷ 2; skip if dist > Rd; n := unit(e); dot := n · v; strength :=
    clamp(lerp(1, 0, dist ÷ Rd − dot), 0, 1); W += −n × strength; if dot > 0 and the
    cell is damaging → ice spire warning := true.
  - **Other cells**: for each edge intersecting the segment from p to the cell centre at
    point x: e := p − x; ignore if |e.x| > D.x **and** |e.y| > D.y; if |e|² < 1 → e :=
    (0, 1); n := unit(e); dot := 0 if v = 0 else v · (−n); ignore if dot < 1;
    change := n × max(R − |e|, 0) ÷ R; skip if |change|² < 0.001; W += change × (dot −
    1).
- For every loaded sub other than the controlled one and its connected subs: M := (sum
  of both border sizes, integers) ÷ 2; e := p − other position (if nearly 0 → (1, 1));
  ignore if |e.x| > 1.2 M.x or |e.y| > 1.2 M.y; n := unit(e); dot := 0 if v = 0 else
  unit(v) · (−n); ignore if dot < 0; distance factor := inverse_lerp(1.2 (M.x + M.y),
  M.x + M.y, |e.x| + |e.y|); velocity factor := inverse_lerp(0, 3, |v|); W += 100 × n ×
  distance factor × velocity factor × dot.

(Inverse lerp clamps to 0…1 and returns 1/0 for an empty interval, `L/` helper.)

### 9.5 Destinations

- **Level start / end**: autopilot on, `MaintainPos` false, position none, the other
  level flag false, tactical off; if the flag was not already set: set it and recompute
  the path.
- **Tactical** (AI): optionally store the target; autopilot on, maintain off, position
  none, both level flags off; if not already tactical: tactical on and recompute.
- **Set maintain position**: if `MaintainPos` was off: on (unsent changes); if no
  position: refresh controlled sub and take its position (as §7.3, unsent changes);
  tactical off.

### 9.6 Path

Nothing without a loaded level (the existing path stays). The submarine path finder
(`ai-pathfinding.md` §3.1: nodes without a sub, plus the nodes outside hulls of subs with
a static body; no visibility checks, no minimum gap size, not "inside a submarine") is
created on first use. Target: the tactical target when navigating tactically, else the
level end exit when `LevelEndSelected`, else the level start exit. Start: controlled sub
position (item position without one).

Step penalty (m), decided by the node being **left**: 0 when it has no tunnel, there is no
controlled sub, or its tunnel is the main path; otherwise 1000 (side paths and caves: the
autopilot prefers the main path but can leave a side path it is on). (The original also
has a rule that would forbid leaving the main path for another tunnel, but it can never
apply: the main path case has already returned 0. So side paths are entered freely from
the main path and only their own steps cost.)

Consequence near outposts (derived; checked against a generated level, not against the
running game): the nodes of an outpost's ring and of its links to the tunnels belong to
the outpost, so as start candidates they count as nodes "in another sub" (× 10,
`ai-pathfinding.md` §4.3 step 2) and never take the start shortcut. Below an outpost the
recalculated path can therefore start at a farther tunnel node **behind** the sub, and the
sub goes up and down for a while before it leaves.

Ice spires (§9.4) push at rest from up to 5000 px and can outweigh N, so the autopilot can
stop in front of them for good; the terminal's warning text says so (destroy the spire or
steer by hand).

An unreachable result replaces the path by an empty one: no current node, desired velocity
0, so the sub only brakes and avoids walls.

**Reaching the destination**: there is no arrival rule. When the last node has been
passed (step 3 of §9.2, within 1000 px) there is no current node; N = 0 and V decays to
the avoidance term. Every 5 s the path is recomputed from the sub's position: near the
exit it again consists of the end node (or the last few), so the sub hovers around the
end node, drifting between recomputations. The autopilot stays on; docking is the
player's work (§11).

### 9.7 The autopilot runs into the outpost at the end

It follows from the rules above that the autopilot does not stop in front of an outpost, and
that is the original's behaviour as far as its source tells:

- Nothing brakes on the way. The wanted velocity (§9.4) stays at full length until the sub is
  500 px from the current node, but a node is passed at 1000 px (§9.2 step 3). After the last
  node N = 0, which only lets go of the engine; the drag of 0.01 v² takes seconds to matter.
- The end node lies at the outpost's centre, so the way leads into its hull.
- The avoidance of other submarines begins 20 % of the mean of both sizes away, that is
  0.1 × (sum of the widths) or 0.1 × (sum of the heights).

Measured with Humpback and a small end outpost (seed "abyssal"): avoidance begins 334 px away
at 3.8 m/s and brakes with 0.24 m/s². Stopping needs v² ÷ 2a, more than 2000 px, so the hulls
meet at about 3 m/s. With this brake an outpost would have to be some 20 000 px wide for the
margin to be enough. The motion up to the contact agrees with the formulas of §4.2 and
`physics.md` §6.4 to 0.001 m/s² in every tick (install test
`humpback_meets_the_outpost_as_the_formulas_say`).

**UNVERIFIED** in the running game: steer Humpback with "go to level end" into an end outpost
and watch the speed at contact.

## 10. Steering signals

Sent every powered update (§8 step 8), sender = the steering's user (may be none), in
this order:

| Output | Value | Format |
|---|---|---|
| `velocity_x_out` | V.x, negated if the controlled sub is horizontally flipped | float text (`signals.md` §15.2) |
| `velocity_y_out` | lerp((n × 100 − 50) × 2, −100 × sign(V.y), |V.y| ÷ 100), n = `NeutralBallastLevel` | float text |
| `current_velocity_x` | controlled sub velocity x × 3.6 (km/h; computed as m/s × 0.01 × 100 × 3.6) | fixed 4 decimals (`0.0000`, §10.1) |
| `current_velocity_y` | controlled sub velocity y × −3.6 (positive = down) | fixed 4 decimals |
| `current_position_x` | sub world x ÷ 100 (m), or the transducer centre (below) | fixed 4 decimals |
| `current_position_y` | sub real-world depth (m), or the transducer centre depth | fixed 4 decimals |

The last four only with a controlled sub. **Transducer centre**: if the item's sonar uses
transducers, centres on them (`sonar.md`) and has any: mean of the connected transducers'
world positions; x ÷ 100 and the level's real-world depth of that y (−y ÷ 100 without a
level). Real-world depth (level spec): outside a campaign (−(y − parameter-set height) +
80 000) ÷ 100; in campaigns the level data's initial depth replaces 80 000
(`sonar-level-content.md` LV-3; the parameter set's unrounded `Height`, not the level
size).

### 10.1 Number formats (settled from the .NET 8 runtime source)

- `velocity_x_out`, `velocity_y_out`: shortest round-trip float text
  (`signals.md` §15.2). A negated zero prints `-0` (e.g. V.x = 0 on a flipped sub).
- `current_*` (custom format `0.0000`): all arithmetic in 32-bit floats in the stated
  order (velocity × 0.01, × 100, × ±3.6; position × 0.01). Formatting: the float is
  first converted to **7 significant decimal digits**, correctly rounded from its exact
  binary value (ties to even); that digit string is then rounded to 4 decimals by
  looking only at the next digit (≥ 5 rounds the magnitude up). This double rounding is
  intended (e.g. 1.00004998 → 7 digits `1.000050` → `1.0001`). Always at least one
  integer digit and exactly four decimals, no group separators, `-` for negatives.
  A **negative value that rounds to zero, and negative zero itself, print `-0.0000`**:
  a sub at rest sends `-0.0000` on `current_velocity_y` (0 × −3.6 = −0).
  NaN → `NaN`, ±∞ → `Infinity` / `-Infinity`.

`velocity_y_out` meaning with vanilla wiring (`set_targetlevel` on ballast pumps, which
maps −100…100 to target level 0…100 %): V.y = 0 → 2(n·100 − 50) (n = 0.5 → 0 → 50 %);
V.y = +100 (up) → −100 → 0 % (empty the ballast); V.y = −100 (down) → +100 → full.

Inputs:

| Input | Effect |
|---|---|
| `velocity_in` | a := 0.2; S := parse "x,y" (exactly one comma, each part with the permissive float style; wrong part count → (0, 0); a failed part → 0); S.x := clamp(S.x, −100, 100); S.y := clamp(−S.y, −100, 100) (the signal's y is positive **down**); V := S; remember the time. Overrides the autopilot for 1 s. |
| `transducer_in` | sonar component (`sonar.md`). |
| others | generic (`signals.md` §7.1). |

Output `toggle_docking`: sent by the AI (§12) and when a client presses the docking
button (§14).

## 11. Docking sources and docking assist

- **Docking sources** (first update): docking ports linked to the item (editor links),
  then all docking ports reachable from the `toggle_docking` connection (not
  traversing backwards) whose sub exists and is not an outpost. Used by the AI (§12).
  Reachable = along wires in both directions; into a circuit box from its input pin to what the
  pin feeds, and out of it from a component wired to an output pin; through an item only from an
  input to the output paired with it by name (`power_in` → `power_out`, `signal_in1…4` →
  `signal_out1…4`, `signal_in`, `signal_in1`, `signal_in2` → `signal_out`); and between wifi
  components in range. Kastrull's terminal reaches both of its hatches through circuit boxes only.
  (`S/Items/Item.cs`)
- **Docking assist** (client HUD only; hook): every 1 s the client re-collects the
  ports reachable from `toggle_docking` (ignoring inactive relays); every frame docking
  mode := a non-docked source port in
  the controlled sub and a non-docked target port of opposite direction and same
  orientation in another sub (not docked to it, not above the level) within
  `DockingAssistThreshold`; the closest pair becomes the active source/target. While in
  docking mode with the autopilot on, the client shifts its position to maintain (if there
  is one) by the target sub's velocity (px) × dt each frame. Docking mode does not stop
  path following. The sonar zooms in (sonar spec hook).

## 12. AI and other callers

- Creating the objective of **any** `steer` order for a terminal first sets its position
  to maintain := the terminal's own sub's position, whatever the option and even while the
  autopilot is navigating (it then holds until step 4 of `ai-objectives.md` §5.4 sets the
  destination and clears the position).

- AI operation (AI spec): sets the user; repairs a broken terminal if skilled; turns the
  autopilot on; skill gain; option `maintainposition` (when ordered: set maintain
  position), `navigateback` / `navigatetodestination` / `navigatetactical` (outside
  outposts: undock via `1` on `toggle_docking` if any source is docked; when ordered:
  the matching destination §9.5); also operates the sonar; ice-spire voice line.
- Skill gain (character spec): while steering manually with the sub moving (|v|² ≥
  0.01) and not docked to a static body in a campaign: `helm` += skill-increase-per-
  second-when-steering × clamp(|V| ÷ 100, 0, 1) × dt.
- **Enable maintain position** (round start: sub placed at the level start/end or an
  outpost spawn point, respawn shuttle, encounter mission sub): for every steering
  component in that sub with connections: collect the engines and pumps reachable
  through its non-power connections; if more than half of them (integer half) are in
  another sub, skip it; else `MaintainPos` := true, position := sub world position,
  autopilot := true, (server) unsent changes.

## 13. Controller coupling

The controller component (periscopes, turret control panels, surveillance) has no
direct coupling to engines, steering, sonar or reactors: it only sends ordinary signals
(`position_out`, `trigger_out`, `signal_out`) and focuses the camera on items marked
"focus on selected". Rotatable thrusters (DLC plasma thruster) receive aiming signals
on their turret component (`turrets.md`), and the engine reads the barrel rotation
(§4.3). A turret control panel can be linked to a nav terminal (data `allowedlinks`),
which only matters for UI placement (client hook).

## 14. Steering network

| Direction | Fields |
|---|---|
| client → server | autopilot (bit), docking button pressed (bit); if not autopilot: S.x, S.y (32-bit floats); else: has position (bit) and then position x, y (floats) or heading to start (bit). |
| server → client | autopilot (bit), docking button pressed (bit), user id (16 bits); if not autopilot: S.x, S.y, V.x, V.y, a (floats); else: as the client message. |

- **Server applies** (fields read first; access checked after): user := client
  character; autopilot := value (setter §7.1); if docking pressed: send `1` on
  `toggle_docking` with the client's character as sender and create a server event
  flagged "docking pressed"; manual: S := received, a := lerp(0.2, 1, character's
  `helm` ÷ 100); autopilot: `MaintainPos` := position present, position := received;
  without position: level start := heading-to-start, level end := not, recompute the
  path; with position: both level flags false. Unsent changes := true (echo).
- **Client applies**: if docking pressed: send `1` on `toggle_docking` with the user id's
  character as sender (immediately, even during correction); then delayed correction
  if within its correction time; else autopilot := value; manual: S, V, a := received;
  autopilot: as the server, plus clears "refresh pending". The user id is otherwise not
  applied.
- HUD (client; state changes only): autopilot switch; maintain/start/end radio boxes
  (one group, §7.4); clicking in the steering circle sets S := mouse offset (px,
  y up; clamped per component to ±100) in manual mode, or the position to maintain :=
  sub position + offset ÷ display radius × sonar range ÷ zoom in maintain mode; keys:
  a := lerp(0.2, 1, `helm` ÷ 100); with the run key S += input × 200 dt; otherwise an
  accumulating nudge in steering-input units (accumulation 5/s up to 1; a carried vector
  grows by 0.2 × accumulation per HUD update and is added to S whole each update while its
  length exceeds 0.1; exact rules and a worked example: `machine-interfaces.md` §6.6). Nudge buttons: enable
  the autopilot at the sub position if needed and move the position by the button
  amount × 500 ÷ zoom.

## 15. Edge cases

- **Unpowered nav terminal**: sends nothing (§8 step 4). Engines keep their last
  received target force indefinitely and keep pushing if they have power; pumps keep
  their target level. (Derived; matches the original's behaviour of a sub that keeps
  going after the terminal loses power.)
- **Engine without power**: goal 0, force decays at 10/s factor; consumption still
  asked from f*, so the grid load does not drop when the voltage does.
- **Backwards thrust disabled**: `set_force` and the force clamp to 0…100; f* from the
  network is not clamped (ranged −10…10) — derived; the force setter clamps.
- **velocity_in with garbage**: V := (0, 0) (failed parse) — stops the sub for 1 s of
  autopilot override.
- **Transducer subs**: with transducers on another sub (remote control), position
  maintenance and outputs refer to that sub; with none connected, no controlled sub →
  autopilot does nothing and the current_* signals are not sent.
- **Flipped sub**: `velocity_x_out` is negated and every non-turret engine's force is
  negated, so the two cancel (a flipped sub steers like an unflipped one).
- **Loading saved flags** (settled from the source and from saves written by the
  original): the element lists `MaintainPos`, `LevelStartSelected`,
  `LevelEndSelected` **before** `AutoPilot` (declaration order; each written only when
  true, §7), and the loader applies attributes in element order through the setters.
  So `AutoPilot` = true always comes last; its setter forces `MaintainPos` := true and,
  having no position yet, refreshes one (§7.3); map load then refreshes it again
  (§7.3). Consequence: a sub saved while the autopilot was **navigating** to the level
  start/end reloads **holding position** at its loaded position. With an interface the
  group (§7.4) then shows maintain; only a dedicated server keeps the level flag set.
  Reproduce.

## 16. Test plan

Unit tests (hand-written fixtures):
1. Engine power: (|f*|/100)^1.5 × consumption, inactive → 0, other connection → 0,
   repair factor below threshold.
2. Force smoothing: factor 10 dt toward f*, toward 0 below min voltage; clamp at min
   thrust; broken decay 0.1 per tick.
3. Thrust magnitude: table over voltage {0.5, 1, 2, 3}, condition {0.25, 0.5, 1}, user
   skill {none, 0, 25, 100}, tinkering, talents; flipped sub / flipped turret engine.
4. Direction: rotation off/on, turret rotation − π, flipped turret engine.
5. Apply force through the helper: below 0.01² ignored; velocity cap 64 m/s.
6. `set_force`: parse failure ignored, clamp, sender becomes user, persistence of the
   last received target.
7. Steering manual approach: a = 1 (instant), a = 0.2 (15.625/s), a = 0.6 (62.5/s).
8. Autopilot maintain position: steering velocity for |g| > 500 and ≤ 500; lerp 0.1 per
   tick; throttle cap with u = 0 and 1.
9. Avoidance: hand-made level cell fixtures (damaging edge, ordinary edge with
   intersection), other sub boxes; check W.
10. Signals: `velocity_y_out` formula for n ∈ {0, 0.5, 1}, V.y ∈ {−100, −50, 0, 50, 100};
    `velocity_x_out` flip; `current_*` formatting with 4 decimals; nothing when
    unpowered; `velocity_in` parse and y negation; 1 s override.
11. Enable maintain position: majority-in-other-sub rule.
12. Save round trip: engine attributes incl. unflipped propeller pos; steering flags.
13. Network encodings for engine (5-bit force, user id) and steering (both directions).

Parity (install, `#[ignore]`):
- Fixed-step trace of a vanilla sub (e.g. one with `largeengine`) under a scripted
  `velocity_in` sequence: sub position/velocity per tick vs the original.
- Signal text of `current_velocity_x` and `velocity_y_out` captured via a wired display
  in the original.

## 17. Worked examples

### 17.1 Engine force at 50 % speed

`engine` (max force 300, 2000 kW, min voltage 0.5), full condition (c = 1), no talents,
no tinkering, grid voltage 1, sub not flipped, no rotation, f* = 50 from a terminal with
**no** user:
- Power: (0.5)^1.5 × 2000 = **707.1 kW** (requested from the first power phase after f*
  changed).
- Smoothing from f = 0: f₁ = 50 × 1/6 = 8.333, f₂ = 15.278, …, f_n = 50 (1 − (5/6)^n):
  ≥ 49 after 22 ticks (0.37 s).
- Thrust at f = 50: F = 50 × 1^(2/3) × 300 × 0.1 × 2 = **3000 N** along +x (applied as
  is: × dt × 60 = × 1).
- Same engine with voltage 2: × 2^(2/3) = 1.5874 → 4762 N; at voltage 0.6: × 0.7114 →
  2134 N; at 0.49: goal 0, decays.
- With a user of `helm` 50: m = 0.1 × lerp(0.5, 2, 0.7071) = 0.1 × 1.5607 → 4682 N; `helm`
  0 → 0.05 → 1500 N; `helm` 100 → 6000 N.
- At condition 50 %: × 1.25 / 2 → 1875 N (no user).
- `largeengine` at 50 %, no user: 50 × 500 × 0.1 × 2 = 5000 N; draw (0.5)^1.5 × 4000 =
  1414.2 kW.

### 17.2 Steering

- Manual, signals (a = 0.2): S jumps from (0,0) to (100, 0) by `velocity_in` → V := S
  immediately (the signal writes V directly).
- Manual, HUD by a pilot with `helm` 40: a = 0.52, k = (1/0.48)² × 10 = 43.40/s → V.x
  reaches 100 from 0 in 2.30 s.
- `velocity_y_out` with n = 0.5: V.y = 50 → lerp(0, −100, 0.5) = −50 (target level 25
  %); n = 0.6, V.y = 0 → 20 (60 %).
- Maintain position 1000 px to the right of a sub at rest: g = (1000, 0) → |g| > 500 →
  N = (100, 0); V := lerp(V, N, 0.1) each tick (63 % after 9.5 ticks). With the sub
  moving right at 2 m/s: g = 1000 − 200 × 10 = −1000 → (−100, 0) (brakes).

## 18. UNVERIFIED (needs the running game) and decisions

Everything the reference source, the install data and the .NET runtime source can
answer is settled in the sections above (load order of saved flags §15, `0.0000`
formatting §10.1, engine user lifetime §5). Remaining check:

- **Trajectory parity**: whole-sub motion under engines depends on the physics solver
  (`physics.md`). Check: in the original, a vanilla sub with one `largeengine` at rest
  in open water, `velocity_in` = `50,0` from tick 0; log sub position and velocity every
  tick for 30 s and compare with Abyssal's run of the same scene.

**Decisions for the user**: none.

Note for another spec (not a question here): `pumps-vents-oxygen.md` §3.4 names
`set_speed` as the vanilla receiver of `velocity_y_out`; the vanilla subs wire it to
`set_targetlevel` (checked: Humpback). The pump spec's owner should correct it.

## Ledger notes (to apply)

For `ledger/items.toml` (status `studying`, `source = "reference"`):

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Engine.cs`
  (append) — "Engine: force lerp 10·dt to target (0 below min voltage), power
  (|f*|/100)^1.5·consumption, thrust f·v^(2/3)·maxforce·0.1·helm(lerp 0.5..2 of
  √skill)·tinker·talents·lerp(0.5,2,cond), flip and rotation rules, ×dt×60 via the
  capped force helper, propeller damage every 0.4 s, set_force keeps last value and
  sender as user. (spec: docs/specs/engine-steering.md §2–§6)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Engine.cs` —
  "HUD slider (10 % steps, clears signal target), lock indicator, animation, particles,
  client event (force/10 ranged −10..10) with delayed correction. (spec: docs/specs/engine-steering.md §6)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Machines/Engine.cs` —
  "Server event read (access, log, user) and write (force/10, user id); echo always.
  (spec: docs/specs/engine-steering.md §6)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Steering.cs` —
  "Steering: controlled sub via transducers, manual approach (k=(1/(1−a))²·10),
  autopilot maintain position (lerp 0.1/tick, slow-down 10), path following and
  avoidance, throttle cap lerp(50,100,skill), velocity/position signals and formats,
  velocity_in (y negated, 1 s override), docking sources, AI options. (spec: docs/specs/engine-steering.md §7–§12)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Steering.cs` —
  "HUD inputs (steer circle, keys, nudges, radio boxes), docking assist (hook), client
  event write/read. (spec: docs/specs/engine-steering.md §11, §14)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Machines/Steering.cs` —
  "Saved MaintainPos/LevelStart/LevelEnd flags, server event read/write, docking button
  relay. (spec: docs/specs/engine-steering.md §7, §14)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/Controller.cs` —
  "No direct coupling to engines/steering/sonar/reactor beyond signals. (spec: docs/specs/engine-steering.md §13)"
- For `ledger/map.toml`, `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs`
  (append) — "EnableMaintainPosition (majority-in-other-sub rule), ApplyForce
  delegation. (spec: docs/specs/engine-steering.md §4.4, §12)"

## Implementation status (Abyssal)

Audit fix (2026-12-20): §4.6 wear, stress and delay use the smoothed force `f`
(`repair.md` §4.1–§4.3). Tests: `tests/machine_damage.rs` (unpowered engine with a target
does not wear; a powered engine's delay runs at |f| ÷ 100 while f eases up).

Implemented from this spec only in `crates/abyssal-sim/src/sim/machines/engine.rs`
(`EngineState`), `machines/steering.rs` (`SteeringState`, `steering_velocity`, the
`0.0000` formatter `fixed4`) and `machines/devices.rs` (item-loop updates, signal
handlers, draw sync, snapshots, API: `Simulation::engine`, `steering`, `steering_mut`,
`set_autopilot`, `machine_events`). The engine draw rule is in `sim/power/device.rs`
(`MachineDraw::ratio` = (|f*|/100)^1.5, × power consumption × repair factor). The force
goes to the sub body through `PhysicsScene::apply_submarine_force` (§4.4 helper:
static bodies and |F|² < 0.01 ignored, 64 m/s cap), which is gated by
`SceneOptions::submarine_forces` like buoyancy and drag, so the level-less viewer's sub
does not drift; the thrust is still computed and shown (`EngineSnapshot::thrust`).
Tests: unit tests in `engine.rs` (§17.1 draw, smoothing, ≥ 49 after 22 ticks, thrust
table for voltage 0.6/1/2/3, helm 0/50/100, condition 50 %, flipped sub; `set_force`
clamp, backwards rule, persistence; directions incl. turret and flipped turret; broken
decay; propeller timer; flips and the legacy rule) and `steering.rs` (`0.0000` format
incl. `-0.0000`, double rounding, carry, NaN/∞; `velocity_y_out` table; `-0` text of a
negated zero; `velocity_in` parsing; manual approach for a = 1, 0.2, 0.6 and the helm-40
example; maintain-position steering velocity and lerp; throttle cap; autopilot setter
and the saved flag order), and `tests/reactor_engine_sonar.rs` (engine 50 % from a
signal: 707.1 kW asked from the next power phase, 3000 N; force moves the sub only
with submarine forces on; terminal → engine wiring, `velocity_x_out` `50`,
`velocity_y_out` `20`, `current_velocity_y` `-0.0000` at rest, maintain position).

Done: §2 attributes (`MaxForce`, `PropellerPos` with the item's flips applied,
`Disable…`, `RotationAffectsThrustDirection`, prefab-only `AllowBackwardsThrust`,
legacy rule for saved subs with a recorded version < 1.15); §3; §4.1–4.4, §4.6 broken
decay and flips; §4.5 with the blow itself (`machines/propeller.rs`, 2026-12-22, test
`a_running_propeller_cuts`); §5; §7, §7.1–7.3
(controlled sub from the first transducer, position refresh and pending refresh, map
load); §8 steps 3–8; §9.1 maintain position; §10 outputs and `velocity_in`; §10.1
formats.

Not implemented (hooks or missing systems): character skills of an **engine** user (reads
as `helm` 0), talents, tinkering, upgrades, AI noise, sub flipping (never flipped), turret
barrel rotation (θ = 0 for engines with a turret), network (§6, §14).

Assumptions:
1. Without a level the real-world depth is −y ÷ 100 for the sub too (as stated for
   transducers).
2. Engine forces are applied in the item stage and integrated by the same tick's
   physics step (the physics stage runs after the items).

**Autopilot (2026-12-22)**: §7.4 destination group, §8 steps 5–9 (user skill while the
terminal or a linked item is selected, ramming, tactical fallback), §9.1–§9.6, §11 docking
sources, §12 (bot pilot, skill gain, enable maintain position at the start of rounds that
do not start docked, the order's position), the real-world depth in `current_position_y`.
- Code: `sim/machines/autopilot.rs` (path graph, planning, following, visibility,
  avoidance), `steering.rs` (destinations), `devices.rs` (update, skill gain, API:
  `select_destination`, `enable_maintain_position`, `autopilot_path`, `waypoint_distance`,
  `steering_saves`), `sim/level.rs` (`LevelRoute`, `NearCells`, `LevelRuntime::cells_near`)
  filled by `abyssal-world/src/round/level.rs`.
- Tests: unit tests in `autopilot.rs` (walls, spires, floating ice, other subs, main path
  preference) and `steering.rs` (group, AI destinations, nudges); `abyssal-sim/tests/
  autopilot.rs` (following, visibility, destinations, unreachable, override, round start);
  install tests `abyssal-world/tests/autopilot_install.rs` (Humpback travels 591 of 598 m
  and 880 of 921 m without touching the level's walls; it bumps the outposts at both ends
  at 1–3 m/s, as the rules demand: §9.7) and `ai_install.rs` `ordered_pilot_sets_the_destination`.
- Differences and gaps: a changed destination recomputes the path at the terminal's next
  powered update, not at the click; the reachable-machines search of "enable maintain
  position" does not pass circuit boxes or wifi; the autopilot flags are not written to saves
  yet (`Simulation::steering_saves` has them, the save capture does not use it); link
  changes from docking do not reach the graph (`ai-pathfinding.md` §3.2); the pilot does
  not give the sonar report (`ai-objectives.md` §5.4 step 5).
- Not compared with the running original: whether it also stops at the same ice spires and
  hesitates below outposts (§9.6). Check: the same seed and sub in both.

Docking (2026-12-21, with `docking-port.md` §24): the docking button sends `1` on
`toggle_docking` with the pressing character as sender (`Simulation::press_docking_button`,
§14); docking assist mode (§11) and the "docked → undock button" state come from
`Simulation::docking_assist` (sources: ports reachable forward from `toggle_docking`; target
ports of other subs, same orientation, opposite direction, within `DockingAssistThreshold`).
The position to maintain follows the target sub in docking mode and the nudge buttons work
(2026-12-22). Not yet: the docking box flashes (`machine-interfaces.md` §6.4).

# Miscellaneous placed item components (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: the remaining item components that vanilla submarines place and that had no behaviour
spec: the **electrical discharger** (`dischargecoil`), the **trigger component** (general rules
and the pipe weak points), **inherit condition from linked wall** (`wallpipeweakpoint`),
**propulsion** (extinguisher, scooters) and the **item label** (`label`, `textdisplay`, plus
`numberdisplay`). §7 settles what happens to component elements in `.sub` files whose type the
game does not know (`InfestableVentComponent`, `ConditionalResourceGeneratorComponent`). §12
lists every component placed in vanilla submarines with its owning spec. Sounds, particles and
drawing appear only as **hooks** with their constants.

Related specs (read for the parts referenced here): `game-loop.md` (§2.1 round duration, §3.3
item update, §3.4 condition setter, §9.2 network events), `power.md` (§2.2 powered attributes,
§4.6 grid voltage, §5.2 overvoltage factor, §5.4 directly wired batteries, §6.3 battery
providing), `signals.md` (§7.1 component handlers, §7.2 truthiness), `conditionals.md` (§1
trigger quirk, §4.2, §8.1 component active state), `status-effects.md` (§16.9 property names),
`attacks-and-explosions.md` (§2 attack data, §3.3 per-dt damage, §5.1, §6.1, §9.6 EMP),
`physics.md` (§3.1 shapes, §6.6 capped force helper), `ragdoll.md` (§2.3 colliders),
`wall-damage.md` (§3 sections and section queries, §4.5 callers, §5 `SetDamage`),
`pumps-vents-oxygen.md` (§3 pumps, the weak point rows of the pump table), `repair.md` (§1.2
condition setter, §5.6 impacts), `fire.md` (§18.3 extinguisher), `turrets.md` (§2.2 turret
ammunition), `world-audio.md` (§6.7), `particles.md`, `world-rendering.md` (pass list, light
map), `gui-layout.md` (§10.3 text block), `ui-style.md` (§2.3 font sizes), `texts.md`,
`xml-reading.md` (§4.5 colours), `submarine-format.md` (§3.3, §3.3.2, §3.3.3, §4.5 links),
`random.md` (§3 helpers, unsynced stream), `interaction.md` (§10.3 use table),
`handheld-weapons.md` (§1 generic item use).

## Sources

Reference source (paths relative to the reference repo root; `S/` =
`Barotrauma/BarotraumaShared/SharedSource/`, `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`):

- `S/Items/Components/ElectricalDischarger.cs` (§2: data, use, update, power, node search,
  damage, signals, server event)
- `C/Items/Components/ElectricalDischarger.cs` (§2.13: visual data, particles, arc drawing,
  client event read)
- `S/Items/Components/Power/Powered.cs` (§2.6: overvoltage cap, directly wired batteries,
  voltage), `S/Items/Components/Power/PowerContainer.cs` (charge setter clamp)
- `S/Items/Components/TurretAmmo.cs` (§2.15 discharger modifiers of turret ammunition)
- `S/Items/Item.cs` (item use, attack override search, component load/save, unknown
  component elements, plugin component elements)
- `S/Items/Components/ItemComponent.cs` (default use, default signal handler, child
  components, active-state inheritance, instance load, save)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (which properties are
  written, §1.2)
- `S/Characters/Character.cs` (attack entry point and its dt-scaled impulse, propulsion
  speed multiplier and its reset, held item use)
- `S/Map/Explosion.cs` (EMP, §2.11)
- `C/Items/Item.cs`, `C/Map/Lights/LightManager.cs`, `C/Screens/GameScreen.cs` (where arcs
  are drawn; editor preview; trigger body debug draw)
- `S/Items/Components/TriggerComponent.cs`, `C/Items/Components/TriggerComponent.cs`,
  `V/Items/Components/TriggerComponent.cs` (§3)
- `S/Map/Levels/LevelObjects/LevelTrigger.cs` (shared triggerer rules, attack loading,
  status effect and attack application, distance factor, collision categories)
- `S/Physics/PhysicsBody.cs` (capped force, maximum extent)
- `S/GameSession/GameSession.cs` (round duration, float)
- `S/Items/Components/Machines/InheritConditionFromLinkedWall.cs` (§4.4)
- `S/Map/Structure.cs` (health-changed notification in `SetDamage`), `S/Map/MapEntity.cs`
  (link resolution)
- `S/Items/Components/Holdable/Propulsion.cs` (§5)
- `S/Items/Components/ItemLabel.cs`, `C/Items/Components/ItemLabel.cs`,
  `V/Items/Components/ItemLabel.cs` (§6)
- `S/Items/ItemPrefab.cs` (plugin/extension component elements, §7)
- `DLC/Home & Harbor/SharedSource/ItemComponents/InfestableVentComponent.cs` (existence only,
  §7)

Install data (read-only): `Content/Items/Weapons/dischargecoil.xml`,
`Content/Items/Pump/pump.xml` (weak points), `Content/Items/Assemblies/WallPipeWeakpoint.xml`,
`WeakPipeHorizontal.xml`, `WeakPipeVertical.xml`, `Content/Items/Button/button.xml` (valve),
`Content/Items/Tools/tools.xml` (extinguisher), `Content/Items/Diving/divinggear.xml`
(scooter), `Content/Items/Labels/labels.xml`, `Content/Items/Alien/alienitems.xml`,
`Content/Items/Weapons/flakcannon.xml`, `railgun.xml` (other trigger users),
`Content/UI/style.xml` (`UnscaledSmallFont`), `Content/Lights/Electricity.png` (512 × 512),
`Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml` (collider for examples),
`Content/Submarines/*.sub` (23 files, survey §12), `DLC/Home & Harbor/Content/Items/
Extensions/ItemExtensions.xml` (§7).

---

## 1. Common rules used in this spec

### 1.1 Tick stages

In `game-loop.md` terms: signals are delivered while the **sending** item updates (Items
stage); held items are used in the **Characters** stage (character control, once per tick
while the use input — or the shoot input for shootable items — is held, and aim when the item
requires it; `handheld-weapons.md` §1); component updates run in the **Items** stage (§3.3 step
5, prefab component order); physics contacts arrive in the **Physics** stage callbacks; forces
and impulses applied by components are solved in the next physics step.

### 1.2 Which properties are saved

A component element in a `.sub` or save gets every serializable property that is
**editable** (always written, whatever its value) or **saveable and different from its
default**. Non-editable, non-saveable properties are never written. On load, **every**
serializable property named by an attribute is applied (case-insensitive), saveable or not,
unless "use prefab values" applies (`submarine-format.md` §3.3 step 9); properties marked
"always use instance values" are applied even then. Consequence used throughout: vanilla subs
carry per-instance copies of editable values (e.g. each discharge coil's `Range`), and those
win over the prefab.

The generic component attributes written on every component (`PickingTime`, `CanBePicked`,
`LockGuiFramePosition`, `GuiFrameOffset`, `AllowInGameEditing`, `Msg`) and the powered ones
(`power.md` §2.2) are not repeated in the tables below.

Client-only properties (marked **[client]**) exist only in the client build: a dedicated
server neither reads nor writes them, so a save written by a dedicated server lacks them and
the next load uses the prefab values. Abyssal keeps them (they are ordinary data; AGENTS.md
§5.1 round trip).

### 1.3 Child components

A component element nested inside another component element is a **child component**: it is
created while its parent is being constructed and is added to the item **before** the parent,
so in the item's component list (and in a saved `.sub`) the child precedes its parent. A child
inherits the parent's active state (`InheritParentIsActive`, default true, not saved): it
follows every change of the parent's active flag, takes the parent's flag at the end of item
load, and its own activity conditionals are not evaluated while the parent is inactive
(`conditionals.md` §8.1).

---

## 2. `ElectricalDischarger`

A powered component that, when used, fires an electric arc: it builds a tree of arc nodes
from the item across nearby walls and characters and applies its attack to every character
the tree reaches. Vanilla: `dischargecoil` (15 placements in 11 subs), also `arcemitter`
(talent weapon), `faradayartifact`, `piezocrystal` (level resource), `aliencoil` (ruins).

### 2.1 Data

| Attribute | Type | Default | Saved | Notes |
|---|---|---|---|---|
| `Range` | float | 500 | yes (editable) | Search range of the branches (px). |
| `RangeMultiplierInWalls` | float | 25 | yes (editable) | See §2.8; enlarges the character candidate radius by its square root and makes travel along walls cheap. |
| `RaycastRange` | float | 0 | yes (editable) | Length of the straight main arc (px); 0 = arcs start at the item. |
| `DischargeDuration` | float | 0.25 | yes (editable) | Seconds the arc stays visible after a discharge, and the window for retrying the power check (§2.5). The prefab element may use the legacy name `Duration`, read once from the **prefab** element after the properties (overrides `DischargeDuration`); an instance attribute `Duration` (old subs) matches no property and is ignored. |
| `Reload` | float | 0.25 | yes (editable) | Seconds after the visible arc before the coil can be used again. Also a status-effect property name (`status-effects.md` §16.9). |
| `MainArcVariance` | float | 0.5 | yes (editable) | Sideways jitter of the main arc (raycast only). |
| `ChildArcVariance` | float | 0.25 | yes (editable) | Jitter of branches through water/air. |
| `ChildArcVarianceAcrossStructures` | float | 0.05 | yes (editable) | Jitter of branches along walls. |
| `OutdoorsOnly` | bool | false | yes | Only outside characters are hit; arcs avoid hulls (§2.8). |
| `IgnoreUser` | bool | false | no | The user is never a target. |
| `characterusable` | bool | false | no | Generic component attribute: may a character use it directly. |
| `ElectricityScale` [client] | Vector2 | 1,1 | yes (editable) | Arc sprite scale. |
| `ElectricityScaleRandomMultiplier` [client] | Vector2 | 0.5,2 | yes (editable) | Random width factor range. |
| `ElectricityColor1`, `ElectricityColor2` [client] | Color | 173,216,230,255 / 255,255,255,255 | yes | Arc colour is a random mix of the two. |
| `SparkParticle` [client] | identifier | `ElectricShock` | no | Particle along arc segments. |
| `SparkParticleSize` [client] | Vector2 | 0.3,0.3 | yes (editable) | Size factor of sparks. |
| `SparkParticleColorMultiplier` [client] | Color | white | yes (editable) | Applied only if not white. |
| `SparkParticleInterval` [client] | float | 50 | yes (editable) | Spacing of sparks along a segment (px); ≤ 0 → no sparks. |
| `SparkParticleLifetime` [client] | float | 0 | yes (editable) | > 0 overrides the particle lifetime. |
| `SmokeParticle` [client] | identifier | `swirlysmoke` | no | Particle at every node. |
| `SmokeParticleSize` [client] | Vector2 | 1,1 | yes (editable) | Size factor of smoke. |

Powered attributes (`power.md` §2.2) apply: `PowerConsumption` is the energy one discharge
takes from batteries (§2.6), `MinVoltage` is **not** used by the discharger's own checks,
`Voltage` only scales the impulse (§2.9), `VulnerableToEMP` (§2.11).

Child elements: `<Attack>` (the attack applied to hit characters, `attacks-and-explosions.md`
§2; without one nothing is damaged), `<StatusEffect>` (vanilla: `OnUse` — sounds, particles,
a visual explosion), `<RequiredItems type="Contained">` (checked by the generic item use,
`handheld-weapons.md` §1).

**Attack override**: when the discharge happens, the attack used is the `<AttackOverride>` of
the first directly contained item that has one, else of the first such item contained in a
linked item (linked items in link order), else the discharger's own attack. No vanilla item
defines `<AttackOverride>`.

### 2.2 Vanilla values

Prefab `dischargecoil` (`Content/Items/Weapons/dischargecoil.xml`): `duration 0.25`,
`outdoorsonly true`, `powerconsumption 10000`; attack: `targetimpulse 50`, afflictions `stun`
8, `electricshock` 80, `burn` 10; `OnUse` effect on the item: two discharge sounds (range
20 000, random), 50 `risingbubbles` particles, an explosion with range 5000, camera shake 5,
sparks, no flames, no shockwave, no force, no stun, no damage. Connections: `power_in`,
`trigger_in`. No `Repairable`.

Saved instance values (all have `DischargeDuration`/`Duration` 0.25, `Reload` 0.25,
`OutdoorsOnly` true, `MinVoltage` 0.5; every coil's `power_in` is wired directly to one or
more `supercapacitor` power outputs):

| Sub | Coils | `Range` | `RangeMultiplierInWalls` | `PowerConsumption` | Supercapacitors on `power_in` | Trigger source |
|---|---|---|---|---|---|---|
| Berilia | 2 | 900 | 10 | 10 000 | 1 each | 2 buttons each |
| Dugong | 1 | 400 | 25 | 10 000 | 2 | button, nav terminal |
| Herja | 1 | 230 | 25 | 10 000 | 1 | AND component |
| Kastrull | 2 | 150 | 20 / 15 | 10 000 | 2 (shared) | button |
| Orca | 1 | 500 | 25 | 10 000 | 1 | nav terminal |
| Orca2 | 1 | 500 | 25 | 10 000 | 1 | nav terminal |
| R-29 | 2 | 700 | 25 | 2 000 | 1 (shared) | relay outputs |
| Remora | 2 | 100 | 100 | 5 000 | 2 / 1 | button |
| Typhon2 | 1 | 1000 | 25 | 10 000 | 3 | nav terminal |
| Wallaby | 1 | 300 | 5 | 10 000 | 1 | nav terminal |
| Winterhalter | 1 | 750 | 25 | 10 000 | 2 | button, nav terminal |

Orca's `supercapacitor` (id 345): `Capacity` 20, `Charge` 20, `MaxOutPut` 20 000 000.

### 2.3 Run-time state (not saved)

Active flag (initially off), "charging" flag, discharge timer, reload timer, the user (a
character or none), the captured turret ammunition (§2.15), the node list (each node: world
position, parent index or none, length, angle), and the hit list (character + node, in
insertion order). Turning the component inactive (by any means) clears the node list and the
hit list.

### 2.4 Use (starting a discharge)

The discharger's use, called through the generic item use (`handheld-weapons.md` §1: refused
when the item is broken and not usable when broken, or the component lacks its required
contained items):

1. Already active → refused.
2. Multiplayer client → refused (clients start discharges only from the server event, §2.12).
3. Used by a character and the component is not character-usable → refused.
4. Otherwise: charging := on; capture the turret ammunition (§2.15); discharge timer :=
   effective duration; active := on; user := the using character, or else the user of the
   item's turret component, or none; **[server]** queue the discharger event (§2.12).
5. The use **always reports failure**, so the generic OnUse effects and sounds are not run by
   the use itself; they run at the discharge (§2.7).

### 2.5 Update (Items stage, while active)

Per update with step dt (**[client]** first: draw a new random frame offset in [0, 16) for the
arc sprites, unsynced):

1. If the discharge timer ≤ 0: if the reload timer > 0, reload timer −= dt and stop;
   otherwise active := off (clearing nodes and hits) and stop.
2. Discharge timer −= dt.
3. If charging and the power check passes (§2.6): discharge (§2.7).

Consequences (dt = 1/60, single precision): the discharge happens in the first update after
the use if power is available; the timer is then set back to the duration, so the arc is drawn
for the discharge tick and the following 15 updates (0.25 − 15 dt is still slightly positive
in single precision; it takes **16** decrements to reach ≤ 0); the reload countdown takes 16
more updates; the update after that turns the component off. A new use is accepted from then:
with a continuous trigger the coil fires every **34 ticks** (0.567 s). Without power the
check is retried every update while the timer runs (16 tries); if none passes, the component
turns off when the timer runs out (a leftover reload timer is already ≤ 0).

### 2.6 Power check and energy draw

- **Power check**: if `PowerConsumption` ≤ 0 → passes. Otherwise, if the item has no
  connections at all → "has power" of the generic rule (`power.md` §5.2). Otherwise passes iff
  the instantaneous power of the **directly wired batteries** (`power.md` §5.4: sum over
  batteries on the `power_in` recipients with condition > 0 and output enabled of min(charge ×
  3600, max output ÷ 60)) ≥ `PowerConsumption`. Without a `power_in` connection that sum is 0.
  Grid voltage and `MinVoltage` play no part.
- **Grid consumption**: the discharger reports **0** consumption to the grid in every
  situation; it never loads the grid, it takes energy from the batteries directly.
- **Energy draw** (at the discharge, only if `PowerConsumption` > 0): need := consumption.
  Candidate batteries := the batteries on the `power_in` recipients (power outputs of items
  with a battery component) with output enabled, charge > 0.0001 and max output > 0.0001 —
  **no condition check here** (unlike the power check). Repeat while need > 0.0001 and any
  candidate remains (the candidate set is re-evaluated each round with current charges):
  share := need ÷ number of candidates, capped at the smallest min(charge × 3600, max output)
  over the candidates (note: max output here, not ÷ 60); for each candidate in recipient order:
  need −= share, charge −= share ÷ 3600 (the charge setter clamps to [0, capacity]);
  **[server]** queue that battery's state event (`power.md`). The loop ends because every
  round empties at least one candidate or the need.

### 2.7 Discharge

1. Run the component's **OnUse** effects with dt = 1 and no character (vanilla: sounds,
   bubbles, visual explosion at the item).
2. Power check again (an OnUse effect could have changed the consumption); failing → stop
   (charging stays on; §2.5 retries).
3. Reload timer := `Reload`; discharge timer := effective duration (so an effect that changed
   the duration takes effect now).
4. Energy draw (§2.6).
5. Node search from the item's world position with the effective range (§2.8).
6. Damage (§2.9) with the current attack (override rule, §2.1).
7. **[client]** discharge sounds, smoke and spark particles (§2.13).
8. Charging := off.

### 2.8 Node search

All positions are world positions in px. Random draws use the **unsynced** stream (`random.md`
§3: `U(a, b)` = float range, `Int(n)` in [0, n), `Vector(len)`). The effective values are the
attributes × the turret ammunition multipliers (§2.15); "mult" = effective
`RangeMultiplierInWalls`, R = effective `Range`, RC = effective `RaycastRange`.

#### 2.8.1 Search centre and main arc

- If RC > 0: aim direction := (cos θ, sin θ) × facing (±1) of the item's body when it has one
  (θ = body rotation); else the turret's firing direction when the item has a turret; else
  (1, 0). Search centre C := item position + aim × RC.
- Otherwise C := item position.

#### 2.8.2 Submarines and walls in range

- Submarines in range: the item's own submarine, plus every other loaded submarine whose
  border rectangle, grown by R on every side and moved to the submarine's position, contains C.
- Wall candidates, in wall-list order (`wall-damage.md` §2): structures with a body that are
  not platforms; belonging to no submarine or to a submarine in range; whose world rectangle
  grown by R contains C (inclusive bounds). With `OutdoorsOnly`, a wall of a submarine is
  skipped when there is a hull on **both** sides of it: test points = the wall body's centre
  (sub-local, rect coordinates) ± normal × offset, where normal = (sin r, cos r) for
  horizontal walls and (−cos r, sin r) for vertical walls (r = body rotation), offset =
  max(32, body height for horizontal / body width for vertical walls); "hull" = any hull whose
  rectangle contains the point. So only outer hull walls remain.

#### 2.8.3 Root and character candidates

- Nodes := [] then: with RC > 0, a root node at the item position (or the turret's firing
  position) followed by the main arc's intermediate nodes from the item position to C with the
  main variance (§2.8.7; these start from the **item** position even when the root is at the
  turret's firing position, and no node is placed at C); without, a single root node at C.
  The first recursive step (§2.8.4) starts at **position C** (the search centre), with the
  **last node in the list** as its parent. That parent is the last intermediate node of the
  main arc, or the root when the arc is too short for any. The step does **not** start at that
  node's position: the first branch's intermediate nodes run from C, while its first new node
  hangs off the last main-arc node (settled 2026-12-21).
- Character candidates, in character-list order: skip characters that are not enabled, the
  user when `IgnoreUser`, characters inside a submarine when `OutdoorsOnly`, characters in a
  submarine that is not in range. A character is a candidate when |pos − C|² < (RC + R)² ×
  mult (the multiplier is **not** squared: radius (RC + R) × √mult). With RC > 0 additionally:
  if the squared distance from the character to the segment C–item is < R² × mult, it becomes a
  candidate (if not already) and is added **directly to the hit list** with its closest node
  (closest of all current nodes; first on ties), without the duplicate check.
- Dead characters are enabled, so corpses can be candidates.

#### 2.8.4 The recursive step

Inputs: current position P, parent node index p, remaining range r. Stop if r ≤ 0 or there are
already ≥ 100 nodes (checked only here; node creation itself is not capped).

1. **Closest candidate** (over the remaining candidates in list order; first minimum wins):
   - horizontal wall: |wall centre y − P.y| + the horizontal distance by which P lies outside
     the wall's x-span [left, right] (0 inside);
   - vertical wall: |wall centre x − P.x| + the vertical distance by which P lies outside the
     wall's y-span [top − height, top];
   - character: distance from the character's position to the segment P – node p;
   - with `OutdoorsOnly`: skip a candidate if the midpoint of P and the candidate's position is
     inside any hull (world coordinates).
2. None, or the closest distance > r → **random arcs** (§2.8.6) and stop.
3. r −= closest distance.
4. Wall → §2.8.5; character → step 5.
5. **Character**: intermediate nodes from P to the character's position with the child
   variance (§2.8.7; p advances to the last one), then a node at the character's position
   (parent p), remove the character from the candidates, add (character, node p) to the hit
   list unless the character is already in it — note the recorded node is the **node before**
   the character node — and recurse from the character's position with the new node as parent
   and range r.

#### 2.8.5 Wall branch

For a horizontal wall (vertical walls: swap the axes as noted):

1. Side: with `OutdoorsOnly` and the wall in a submarine, s := sign(wall centre y − submarine
   position y) (the outer face); otherwise s := sign(P.y − wall centre y) (the face towards P).
   Vertical: the same with x. A sign of 0 puts the nodes on the centre line.
2. Section := the wall's section index of P (world, **clamped**, `wall-damage.md` §3); −1 →
   stop this branch entirely.
3. Target T := (section centre x clamped to [left, right], section centre y + body height / 2
   × s). Vertical: (section centre x + body width / 2 × s, section centre y clamped to
   [top − height, top]).
4. Intermediate nodes P → T (child variance; p advances), a node at T (parent p) — call its
   index t; remove the wall from the candidates.
5. **First continuation** (towards section 0): E0 := centre of section 0 shifted by body
   height / 2 × s on y (vertical: body width / 2 × s on x). Intermediate nodes T → E0 with the
   across-structures variance, starting from parent t; then a node **at T** (not at E0) whose
   parent is the last of those nodes; recurse from **T** with that node as parent and range r
   − (rect height / 2) ÷ mult. The rect **height** is used for vertical walls too (their long
   axis).
6. **Second continuation**: the same towards the last section's centre (shifted the same way),
   also ending with a node at T and a recursion from T with the same reduced range. The first
   continuation removes what it reaches; the second sees the rest.
7. **Characters near the wall**: an index loop over the **live** candidate list, which the
   recursions below also modify. It is not a snapshot. Each iteration re-reads the list's
   length and takes the entry at index j, then j advances. When a deeper recursion removes an
   entry at an index ≤ j, the later entries shift down one place and the one that moves into
   slot j is **skipped**. This is common: the recursion started for character X usually reaches
   X and removes it (step 5), so the candidate right after X is not checked in this loop.
   Entries removed beyond j are simply not visited. In list order: skip non-
   characters, the user when `IgnoreUser`, characters in a submarine when `OutdoorsOnly`.
   Using the bounding box of the character's limb positions: horizontal wall — the box must
   overlap the wall's x-span (inclusive), and at least one of |box min y − wall centre y|,
   |box max y − wall centre y| must be ≤ r; vertical — the box must overlap the y-span and one
   of the x distances to the wall centre x must be ≤ r. A matching character is added to the
   hit list (unless already in it) with node p (the node before the wall node, i.e. the last
   intermediate node of step 4 or the parent the step started with); then, if any node exists,
   recurse from the closest node's **position** (closest to the character's position over all
   nodes that exist now, including those created by earlier recursions; strict minimum of
   squared distance, so the first one wins on ties) with that node as parent and range r − √(that
   squared distance) (f32). Here r is the range already reduced by the wall distance (§2.8.4
   step 3). The character is **not** removed here, so that recursion may reach it again as a
   character candidate (step 5, which then removes it).

Effect: once an arc touches a wall it keeps almost all of its range (with mult 25 a
horizontal wall 32 px thick costs 16 ÷ 25 = 0.64 px, a vertical wall 512 px long 10.24 px)
and the search jumps on from the hit point, so the coil reaches characters anywhere near the
hull walls within range of the first wall.

#### 2.8.6 Random arcs

count := Int(4) (0–3). Up to 20 attempts: target := P + Vector(150 × U(0.5, 1.5)) (the range
draw first, then the vector); with `OutdoorsOnly` and **P** (not the target) inside a hull, the
attempt is skipped; otherwise add a node at the target with parent p, and stop once the number
of added nodes ≥ count. So 1, 1, 2 or 3 arcs (count 0 still adds one), or none when P is in a
hull with `OutdoorsOnly`; targets themselves are never checked.

#### 2.8.7 Intermediate nodes between A and B (variance v)

d := |B − A|; d ≤ 0 → none. n := unit normal (−dy, dx) ÷ d. x := 150; while x < d − 150: offset
:= (0.5 − |x ÷ d − 0.5|) × 2 × v × d × U(−1, 1); add a node at A + (B − A) ÷ d × x + n × offset
whose parent is the previous one (the first one's parent is the given parent); x += 150 ×
U(0.5, 1). Draw order per node: the offset draw, then the step draw. No nodes when d ≤ 300.

#### 2.8.8 Final pass

For every node with a parent, in index order: length := |node − parent| × U(1, 1.25); angle :=
direction angle of (parent − node). These only feed drawing (§2.13).

### 2.9 Damage

For each (character, node) in the hit list, in order, skipping removed characters:

- voltage factor := clamp(voltage of the discharger, 1, 2) (`power.md` §5.2; voltage is the
  `power_in` grid's voltage — a coil whose only grid neighbours are batteries sees an unloaded
  grid with voltage 0, `power.md` §4.6, so factor 1);
- target limb := the character's limb closest to the node (squared distance; first on ties);
- apply the attack to the character as attacker = user, hit position = node position, dt =
  **voltage factor**, impulse direction = character position − node position, that target limb
  (`attacks-and-explosions.md` §6.1). The dt only scales the impulses (target impulse 50 ×
  factor for the coil); affliction strengths are applied in full (stun 8, electric shock 80,
  burn 10 per discharge, through the limb's resistances, `character-health.md`);
- then the attack's **OnSuccess** effects with the user, target limb, node position and dt =
  voltage factor — always OnSuccess, whatever the result (vanilla attack has none).

Afflictions on multiplayer clients follow `character-health.md` (the server's result wins).

### 2.10 Broken

While the item's condition is 0 the broken update runs instead (`game-loop.md` §3.3): it stops
active sounds and clears nodes and hits, but does **not** advance the timers or turn the
component off. A coil that breaks while active therefore stays active and refuses every use
until it is repaired. The generic item use is refused while broken anyway. `dischargecoil` has
no `Repairable` and its prefab is not damaged by explosions or projectiles, so this is not
reachable in vanilla.

### 2.11 EMP

The discharger is powered, so EMP explosions (`attacks-and-explosions.md` §9.6) consider it
when `VulnerableToEMP`: its condition only drops if the item has a `Repairable` (the coil has
none), it has no light and no battery. EMP drains the supercapacitors that feed it (their own
§9.6 rule), which is what disables a coil in practice.

### 2.12 Signals and network

- **Inputs** (handler replaces the generic one, `signals.md` §7.1): `activate`, `use`,
  `trigger_in` with a value other than `"0"` → generic item use with dt 1 and **no user** (the
  signal's sender is not passed, unlike the generic handler). The item use runs every
  auto-activating component of the item. No outputs.
- **[server] event** (queued by a successful use, §2.4): the user's entity id as an unsigned
  16-bit integer (0 = none).
- **[client] reading it**: if the id is not 0, user := that character (an id of 0 leaves the
  previous user); current consumption := power consumption; charging := on; capture turret
  ammunition; timer := effective duration; active := on — without the "already active" check.
  The client then runs §2.5–§2.7 itself (own unsynced arcs, own power check on its copy of the
  battery charges, local OnUse effects).
- Battery charges changed by the draw are corrected by the batteries' own events.

### 2.13 Client hooks (sounds, particles, drawing)

- **Sounds**: the component's own `OnUse` sounds play at each discharge, besides the OnUse
  status-effect sounds (`world-audio.md` §6.7; vanilla defines its sounds in the effect).
- **Particles** at each discharge: for every node, one smoke particle at the node (size ×
  `SmokeParticleSize`); for every node with a parent, spark particles from the parent to the
  node every `SparkParticleInterval` px starting at the parent (size × `SparkParticleSize`,
  lifetime overridden when `SparkParticleLifetime` > 0, colour multiplier when the spark colour
  is not white); then for every hit, sparks from the character's position to its node. Zero-
  length segments emit no sparks.
- **Arc drawing**: nothing while the discharge timer ≤ 0 (except in the editor). Sprite sheet
  `Content/Lights/Electricity.png`, 4 × 4 frames of 128 × 128, origin (0.5, 0) of a frame.
  - **Frame offset**: an integer in [0, 16), drawn at the very start of **every** update of the
    active component (§2.5), before the timer checks, with `Int(16)` on the process-wide
    **unsynced** stream (`random.md`). It is not drawn per frame, so it changes once per tick.
  - For node i with length > 1 (nodes in list order):
    - frame (i + frame offset) mod 16;
    - position = node (y flipped to screen);
    - colour = mix of colour 1 and colour 2;
    - rotation = −angle − π/2;
    - scale = (min(length ÷ 128, 1) × U(random multiplier x, y), length ÷ 128) ×
      `ElectricityScale` (per component).
  - **Colour mix** (settled 2026-12-21): t := U(0, 1) as f32, clamped to [0, 1]. Per channel
    (R, G, B, A, bytes as f32): c1 + (c2 − c1) × t in f32, then **truncated** toward zero to
    an integer. There is no rounding; the result always stays within 0…255. A turret's
    loaded ammunition may replace colour 1, colour 2 and the scale (§2.15).
  - **Random draws per drawn node** (settled 2026-12-21): exactly two, **colour first, then
    width**, both on the unsynced stream. U(a, b) = a + (b − a) × the stream's next double,
    in double, then converted to f32. Nodes with length ≤ 1 draw nothing. Every rendered
    frame draws again, so a paused game still flickers.

    The stream is not shared with any peer, so a renderer-local stream is acceptable. The only
    difference is that in the original these draws also advance the client simulation's
    unsynced draws, which nothing compares. Draw passes: with the additive particles inside submarines in the scene
  (`world-rendering.md` pass list step 12) **and** into the light map's additive pass, so arcs
  also light their surroundings. Debug draw: segments and 10-px squares in light cyan.
- **Editor**: while Space is held on a selected coil, the node search runs every frame
  (preview, no damage) and the arcs are drawn.

### 2.14 Order within the tick

Use: when the trigger signal is sent (Items stage, during the sender's update) or by a status
effect `<Use/>`. Discharge: at the discharger's own component update; if the signal arrives
after the coil's update in the item list, the discharge happens in the next tick. Attacks are
applied at once; their impulses are solved in the next physics step.

### 2.15 Turret ammunition (hook, `turrets.md` §2.2)

When the item also has a turret, the ammunition of the turret's latest shot is captured at use
time (none otherwise). It multiplies `Range`, `RaycastRange`, `RangeMultiplierInWalls` and
the duration by its discharge multipliers, and may replace the main/child arc variances and
(client) the two colours, spark colour and electricity scale. No vanilla item combines a
turret with a discharger, and no vanilla ammunition sets these values.

### 2.16 Edge cases (reproduce)

1. The coil draws nothing from the grid; only directly wired batteries matter.
2. Availability uses max output ÷ 60 and battery condition; the draw uses max output and
   ignores condition.
3. Voltage only changes the impulse, not the afflictions.
4. The node recorded for a hit is the node **before** the character's own node.
5. Wall continuations restart at the hit point; vertical walls are charged their rect height.
6. Random arcs with `OutdoorsOnly` test the start point, not the targets.
7. The character candidate radius is (RC + R) × √mult; direct hits in open water need
   distance ≤ R.
8. An instance `Duration` attribute is ignored; the prefab alias is read once.
9. Signal-triggered discharges have no user (no attacker credit, `IgnoreUser` ignores nobody).

---

## 3. `TriggerComponent`

A sensor (or solid hitbox) attached to an item that collects the bodies touching it and, every
update, applies forces, status effects and attacks to them. Vanilla placed in subs: the pipe
weak points (§4); elsewhere: gravity spheres, anomalies, submarine pushers, acid emitters,
guardian pods, alien current generators, alien turret/coil hitboxes (`sensor="false"`), flak
and railgun gravity shells.

### 3.1 Data

| Attribute | Type | Default | Saved | Notes |
|---|---|---|---|---|
| `Force` | float | 0 | yes (editable, instance always) | Radial force towards the item (negative pushes away). |
| `DirectionalForce` | Vector2 | 0,0 | yes (editable, instance always) | |
| `RelativeDirectionalForce` | bool | false | yes (editable, instance always) | §3.5. |
| `VerticalForce`, `HorizontalForce` | bool | true | yes (editable, instance always) | Zero the y / x component of the result when false. |
| `DistanceBasedForce` | bool | false | yes (editable, instance always) | §3.5. |
| `ForceFluctuation` | bool | false | yes (editable, instance always) | §3.6. |
| `MaxVelocity` | float | 64 | yes if ≠ default (instance always) | Cap of the force helper. |
| `ForceFluctuationStrength` | float | 1 | yes if ≠ default (instance always) | Clamped to [0, 1] on set. |
| `ForceFluctuationFrequency` | float | 1 | yes if ≠ default (instance always) | Hz; at least 0.01. |
| `ForceFluctuationInterval` | float | 0.01 | yes if ≠ default (instance always) | s; at least 0.01. |
| `Radius`, `Width`, `Height` | float | 0 | yes (editable) | Body size in px before item scale (§3.2). |
| `BodyOffset` | Vector2 | 0,0 | yes (editable) | Before item scale, mirrored by flips, rotated with the item. |
| `ApplyEffectsToCharactersInsideSub` | bool | false | yes if ≠ default | Read by nothing (dead data). |
| `MoveOutsideSub` | bool | false | yes if ≠ default | §3.4. |
| `triggeredby` | string | `Character` | no (prefab element only) | Flag names `Human`, `Creature`, `Character` (= both), `Submarine`, `Item`, `OtherTrigger`, comma-joined (.NET enum parsing, case-sensitive names, white space allowed around commas); otherwise a species name or group of any character prefab (then = characters of that species/group); otherwise an error is reported and the trigger reacts to nothing. |
| `triggeronce` | bool | false | no | §3.4 (quirk). |
| `sensor` | bool | true | no | false → a solid body (hitbox for items without a body; projectile/tool hits, `projectiles.md`). |
| `IsActive` | bool | true | no | Initial active flag (the component defaults to **active**). |
| `comparison` | And/Or | And | no | Combination of the `<Conditional>` children (`conditionals.md` §1). |

Child elements: `<Conditional>` (triggerer filter), `<StatusEffect>`, `<Attack>`/`<Damage>`,
nested `<TriggerComponent>` (child component, §1.3), activity conditionals
(`<IsActiveConditional>` etc.). Status effects are also loaded into the generic component
effect lists, but the trigger's update does not run the generic OnActive effects.

**Attacks** loaded by a trigger that is not "trigger once" have every affliction strength
multiplied by the fixed step (1/60) at load, so the per-tick application totals the stated
strength per second.

### 3.2 Body

Created when the item has finished loading and recreated when `Radius`, `Width` or `Height`
change: if `Width` × scale and `Height` × scale are both > 0 (in metres after ÷ 100) → a
static rectangle of that size; otherwise a static circle of radius max(`Radius` × scale ÷ 100,
0.01) m — so `Radius` 0 gives a **1-px** circle. Density 1.5, collision category "wall",
colliding with: characters (if `Human` or `Creature`), items and projectiles (if `Item`),
walls (if `Submarine`). Sensor per `sensor`. Placed at the item's position + offset (§3.1),
angle −item rotation; it belongs to the item's submarine (sub-local physics). The collider
radius used by the distance factor ("trigger radius", px) = the circle radius, or for a
rectangle min(width, height), × 100.

### 3.3 Triggerers

- **Contact begins** (physics callback): severed limbs ignored; the entity is the body's
  owner (an entity, a limb's character, a submarine body's submarine). Accepted when
  (`conditionals.md` §1 table): characters — the character's submarine equals the item's
  submarine (unless `MoveOutsideSub`), the species/group filter matches, and the human/creature
  flag matches; items — same submarine (unless `MoveOutsideSub`) and the `Item` flag;
  submarines — the `Submarine` flag; then every entity must pass the `<Conditional>`s (an
  entity without the named property fails, `conditionals.md` §4.2). Accepted entities join
  the triggerer set (a set: one entry per entity, however many of its bodies touch).
- **Contact ends**: a disabled or removed character leaves at once; otherwise the entity
  leaves unless another of its fixtures still touches the trigger.
- **Becoming active** (from inactive): every enabled contact currently on the trigger body is
  re-run through "contact begins" (so a trigger re-enabled by its activity conditionals picks
  up who is already inside). **Becoming inactive** clears the set.

### 3.4 Update (Items stage, while active; also when broken if `updatewhenbroken`)

1. `MoveOutsideSub` and the item is in a submarine: move the item to its world position
   outside any submarine (no hull, no submarine) and move the body with it. Else, if the item
   has a dynamic or kinematic body: move the trigger body to follow the item.
2. Drop triggerers that are removed or no longer touch the body.
3. `triggeronce`: if it already fired → stop; if there are triggerers → mark fired and turn
   **inactive** — which clears the set, so nothing is applied this update either (quirk: a
   trigger-once trigger component never applies anything; no vanilla trigger component uses
   it).
4. "Trigger active" := set not empty (readable as `TriggerActive` by conditionals). If active
   and there are conditionals: with And, any triggerer failing them turns the component
   inactive; with Or, it turns inactive only if no triggerer fails them (`conditionals.md` §1
   quirk). Turning inactive empties the set, so step 6 does nothing this update.
5. Force fluctuation (§3.6).
6. For each triggerer (the original's set iterates in insertion order, reusing freed slots;
   the order does not change any result here — Abyssal: insertion order):
   - status effects (in list order; an effect of type OnBroken ends the whole list). For each
     effect, in this order (settled 2026-12-21):
     1. If it targets `This`: run it on the item's property objects at the item's world
        position.
     2. Triggerer, **regardless of the effect's target flags** (no `Character`/`UseTarget`
        flag is needed). A character triggerer gets the effect on the character; with
        `Contained` it also runs on every item contained in items of its inventory, not on
        the inventory items themselves. An item triggerer gets it on its property objects. A
        submarine triggerer runs it with the submarine as entity and no targets.

        The position passed is the item's world position **only if** the effect targets
        `This`; otherwise none, so the effect uses its target's own position
        (`status-effects.md`). The normal target filters (target identifiers, conditionals)
        still apply.
     3. With `NearbyItems`/`NearbyCharacters`: on the targets near the item's world position.
   - attacks: damageable triggerers (characters, items, structures) take each attack with no
     attacker at the item position with this dt (`attacks-and-explosions.md` §5.1); a submarine
     triggerer: ranged structure damage (`wall-damage.md` §4.4) at the item position with each
     attack's damage range and structure damage × dt, and each attack to every character in
     that submarine;
   - forces, skipped entirely when |`Force`| < 0.01 and |`DirectionalForce`|² < 0.0001:
     characters whose collider is dynamic — the collider (if enabled) and every limb with
     multiplier limb mass ÷ ragdoll mass × collider mass; a submarine — its body; an item with
     a body — that body (§3.5).
7. Send `"1"` if still active else `"0"` on `state_out`.

### 3.5 Force on one body

d := item position − body position (px, from sim positions). |d|² < 0.0001 → nothing.
Distance factor := 1 when not `DistanceBasedForce`, else 1 − (|d| − body max extent ÷ 2) ×
100 ÷ trigger radius (|d| and extent in metres; extent per `physics.md` shapes: capsule h/2 +
r, circle r, rectangle half-diagonal); ≤ 0 → nothing. **The factor is not capped at 1.**
Radial := `Force` × unit(d). Directional := `DirectionalForce` × (sign d.x, sign d.y) when
`RelativeDirectionalForce` (so a negative x pushes away from the item horizontally, a sign of
0 gives 0); otherwise `DirectionalForce` mirrored by the item's flips and rotated by −item
rotation. F := (radial + directional) × current fluctuation × factor × multiplier; zero x if
not `HorizontalForce`, y if not `VerticalForce`; |F|² < 0.01 → nothing; body mass < 1 → F ×=
mass; apply through the capped force helper with `MaxVelocity` (`physics.md` §6.6).

### 3.6 Force fluctuation (authority only)

Current fluctuation starts at 1. Only while "trigger active" and `ForceFluctuation`, on the
server or in single player: timer += dt; when timer ≥ `ForceFluctuationInterval`: v :=
sin(2π × frequency × round duration) (single precision; round duration is the float sum of the
steps, `game-loop.md` §2.1); current fluctuation := lerp(1 − strength, 1, (v + 1) ÷ 2); timer
:= 0; **[server]** queue the trigger event. The timer persists while the trigger is inactive.

### 3.7 Signals, network, save

- Signals: the generic handler first (`activate`/`use`/`trigger_in` → item use with the
  sender, `toggle`, `set_active`/`set_state`), then `set_force` (invariant float, any number
  style), `set_distancebasedforce`, `set_forcefluctuation` (.NET boolean parse: "true"/"false"
  ignoring case and surrounding white space; anything else ignored),
  `set_forcefluctuationstrength`, `set_forcefluctuationfrequency`,
  `set_forcefluctuationinterval` (floats, setters clamp). Output `state_out` (§3.4 step 7).
- **[server] event**: current fluctuation as a ranged float in [0, 1] with 8 bits; clients set
  it. Clients collect their own triggerers and apply forces locally with the received
  fluctuation.
- Save: §3.1. Triggerer set, fluctuation and timer are not saved.
- **[client]** editor: the trigger body is drawn (light grey × 0.7); debug draw shows it in game.

---

## 4. Pipe weak points

### 4.1 Prefabs

`pipeweakpoint1_water` (`pump.xml`; tags `weakpoint,pipeweakpoint`; scale 0.5; damaged by
explosions; receives submarine impacts: tolerance 6.5, damage 2, probability 0.2,
`repair.md` §5.6; static body 32 × 32; broken sprite up to condition 20; linkable to
`valve`). Variants: `pipeweakpoint2_water` (larger sprite, body 48 × 64) and
`wallpipeweakpoint` (non-interactable, links `valve,inner`, **not** damaged by explosions or
submarine impacts, body 96 × 420, `Pump maxflow 300`, adds `<InheritConditionFromLinkedWall/>`).
Components in component-list order (§1.3: children first):

1. `Pump` (`pumps-vents-oxygen.md` pump table): max flow 500 (wall: 300), flow 100 %,
   `updatewhenbroken`, not vulnerable to EMP, cannot cause lethal pressure; active iff
   condition < 20 **and** its hull is not full. Pump-in particles (bubbles, splash, burst) and
   the stream loop sound (volume from `CurrFlow`) are its hooks; below condition 30 an Always
   effect emits drip particles.
2. Child trigger A (bots' inner): `triggeredby="Character"`, `Radius` 75, relative directional
   force (−200, 0), fluctuation strength 0.75, interval 1.
3. Parent trigger B (bots): `triggeredby="Character,Item"`, `Radius` 0 (→ 1-px circle),
   relative directional (−180, 0), `VerticalForce` false, distance-based; activity conditional
   `Pump` `CurrFlow` > 0; `<Conditional IsPlayer="false"/>`; attack (only humans) `slow` 30.
4. Child trigger C (players' inner): `Radius` 75, relative directional (−450, 0), fluctuation
   strength 0.2, interval 1.
5. Parent trigger D (players): `triggeredby="Character"`, as B with (−250, 0) and
   `<Conditional IsPlayer="true"/>`.
6. `Repairable`: threshold 30, fix 25/5 s, mechanical 30, wrench; failure lacerations 5 and
   stun 1 to the hands (`repair.md`).
7. (`wallpipeweakpoint` only) `InheritConditionFromLinkedWall` (§4.4).

All four triggers have `updatewhenbroken`. Saved instances in vanilla subs carry their own
trigger values (instance values always win, §3.1): `pipeweakpoint2_water` instances equal the
prefab; every `wallpipeweakpoint` instance has A = (−250, 0) and B = (−200, 0) instead of the
prefab's −200/−180.

### 4.2 How the parts work together

- The weak point leaks (its pump pumps water **into** its hull at up to max flow) while its
  condition is below 20 and the hull is not full. `pipeweakpoint*` lose condition through
  explosions and submarine impacts; `wallpipeweakpoint` takes its condition from its wall
  (§4.4).
- B and D are active while the pump flows (`CurrFlow` > 0); A and C follow their parents
  (§1.3). The children have **no** conditionals: both inner triggers push every character
  within 37.5 px (75 × scale 0.5) away from the leak horizontally: −200 × fluctuation A and
  −450 × fluctuation C. The parents are 1-px bodies: they only catch a character whose body
  overlaps the item centre; their attack slows (`slow` 0.5 per tick per trigger, humans only)
  and their distance-based force uses a 1-px trigger radius, so the factor grows with overlap
  (§3.5, §9.3). Item triggerers never pass B's `IsPlayer` conditional (no such property), so
  the `Item` flag has no effect.
- A linked `valve` (`button.xml`, a controller — `interaction.md`) disables the weak point's
  pump while closed (its effects set the pump's `Disabled` on linked entities, re-enabled every
  0.25 s while open), which stops the flow and so the triggers.
- Repair: the weak point's `Repairable` raises its condition (non-interactable wall weak points
  cannot be repaired by hand; see §4.4).

### 4.3 Vanilla placements

`pipeweakpoint2_water` 7 (Camel 1, Orca 2, Typhon 2, Wallaby 2), each linked to a valve;
`wallpipeweakpoint` 8 (Camel 1, Orca 3, Orca2 2, Typhon 2), each linked to one `y_wallwpipes`
wall (`MaxHealth` 75, 48 × 208 rect, vertical, 3 sections: 96, 96, 16). Elsewhere: 5 more in
enemy submarines. Total trigger components in `Content/Submarines`: 15 items × 4 = 60.

### 4.4 `InheritConditionFromLinkedWall`

No attributes of its own; no update; no signals.

- **After the map has loaded**: for every linked entity (`submarine-format.md`: links are added
  in both directions for linkable targets; a duplicate link is listed twice) that is a
  structure **with a body**, remember it and subscribe to its health-changed notification. None
  → a warning is logged and the component does nothing.
- **On every health change** of a remembered wall (`wall-damage.md` §5: whenever `SetDamage`
  changes a section's damage — attacks, explosions, impacts, welding, campaign and respawn
  repairs, network updates; **not** the load-time damage, which is set before the
  subscription): lowest := min(1, min over remembered walls and their sections of 1 − section
  damage ÷ wall max health); item condition := item max condition × lowest, through the normal
  condition setter (`repair.md` §1.2; ignored on multiplayer clients, which get the server's
  condition messages).
- So the most damaged section decides; a wall at full health gives full condition; at load the
  item keeps its saved `conditionpercentage` until the wall's health next changes.
- A hand repair of the weak point (if it were interactable) or any other condition write lasts
  only until the wall's next health change.

---

## 5. `Propulsion`

Pushes the user while a held item is used. Vanilla: `extinguisher` (force −80, water only,
bubbles; 41 placements in 17 subs — the recoil of the spray), `underwaterscooter` and
`cargoscooter` (150, water, bubbles, battery required, drain 0.2/s, loop sound),
`ancientweapon` (−40, both), `hmg` (−30, both, not to hands). Extinguishing itself is the
extinguisher's repair tools (`fire.md` §18.3; repair-tool spec, §12).

### 5.1 Data

| Attribute | Type | Default | Saved | Notes |
|---|---|---|---|---|
| `UsableIn` | `Air`/`Water`/`Both`/`None` | Both | no | Also a status-effect property name. |
| `Force` | float | 0 | yes (editable) | Along the aim direction. |
| `FixedForce` | Vector2 | 0,0 | yes (editable) | Added as is. |
| `MaxVelocity` | float | 64 | yes (editable) | Cap of the force helper. |
| `ApplyToHands` | bool | true | no | |
| `Particles` [client] | string | "" | no | Particle prefab emitted per use. |

### 5.2 Use (Characters stage, each tick the input is held)

Through the generic item use (`handheld-weapons.md` §1; required contained items, e.g. a
battery for scooters):

1. No user or a removed user → fails.
2. The user does not hold the **aim** input, or its stun > 0 → fails.
3. `UsableIn` None → fails.
4. Active := on; use timer := 0.1 s.
5. In water with `UsableIn` Air, or out of water with `UsableIn` Water → **succeeds without
   any force** (so OnUse effects and sounds still run: a scooter used out of water drains its
   battery and plays its loop).
6. dir := (cursor position − character position) (same frame); invalid → succeeds without
   force. dir := dir with length clamped to 200, ÷ 200 (full strength at ≥ 200 px).
7. push := dir × `Force` × the character's propulsion speed multiplier × (1 + the character's
   `PropulsionSpeed` stat) + `FixedForce`. The multiplier is 1 unless a status effect set it
   within the last 0.1 s (it starts at 0 until the character's first movement update; no
   vanilla effect sets it). Vanilla `PropulsionSpeed` stats: abyss/respawn diving suits,
   clown exosuit −0.5, exosuit −0.75, makeshift armour −0.3, backpack −0.3, PUCS −0.2,
   combat diving suit +0.2, slipsuit +0.4.
8. In water with `Force` > 0: the character's target movement := dir (overrides the movement
   input this tick; `animation.md`).
9. Capped force (`physics.md` §6.6, cap `MaxVelocity`) of push on: every limb wearing this
   item, the collider, and with `ApplyToHands` the right-hand limb if the item is in the right
   hand slot and the left-hand limb if in the left hand slot.
10. **[client]** one `Particles` particle at the item, angle = body rotation (+π when facing
    left), speed 0, in the item's hull.
11. Succeeds.

### 5.3 Update (Items stage, while active)

Use timer −= dt; ≤ 0 → inactive. While active, the item's AI target sound range is raised to
its maximum (AI hook). So the component stays active 0.1 s (6–7 ticks) after the last use.

### 5.4 Signals, network, save

Generic signal handler (`signals.md` §7.1): `activate`/`use`/`trigger_in` → item use with the
signal's sender as user (which then needs that character to hold aim), `toggle`,
`set_active`. No own network event (the use follows the synced character input). Save: §5.1.

---

## 6. `ItemLabel`

Text drawn on an item. Vanilla: `label` (resizable sign, 97 placements), `textdisplay` (147,
wall display with a `set_text` input, 20 of them wired), `numberdisplay` (variant, not placed
in subs).

### 6.1 Data

| Attribute | Type | Default | Saved | Notes |
|---|---|---|---|---|
| `Text` | string | "" | yes (editable, instance always) | A text tag or literal (§6.3). Editor length limit 100 (no limit elsewhere). |
| `IgnoreLocalization` | bool | false | yes (editable) | |
| `TextColor` | Color | 0,0,0,255 | yes (editable, instance always) | |
| `TextScale` | float | 1 | yes (editable, instance always) | §6.5. |
| `Padding` | Vector4 | 0,0,0,0 | yes if ≠ default | Left, top, right, bottom in px before item scale. Legacy upgrade for subs older than 0.12.0.0 on `textdisplay` (`submarine-format.md` §8.3). |
| `Scrollable` [client] | bool | false | yes (editable) | |
| `ScrollSpeed` [client] | float | 20 | yes if ≠ default | px per second. |

Prefabs: `label` — defaults (black text, no padding, no scrolling, wraps); `textdisplay` —
`scrollable true`, `padding 10,5,10,12`, `textcolor 1,1,1,1` (white), inputs `set_text`,
`set_color` (its light component, `light-component.md`), `set_text_color`; `numberdisplay` — padding
5,5,5,5, text scale 0.6, not scrollable, ignores localization.

Vanilla instances (Content/Submarines): 244; text tags such as `label.batteryarray` (11),
`label.ballast`, `label.airlock`, `label.ventralturretcontrol` (7 each); 33 empty; text
colours mostly white on displays and black/grey on labels; text scales 1, 0.8, 0.9, 0.7, 0.3,
1.3 (stored with float noise such as `0.79999995`, §6.5).

### 6.2 Signals (all machines)

Handler replaces the generic one (`signals.md` §7.1): no `toggle`/`set_active`.

- `set_text`: if the value equals the current text exactly → nothing; else text := value (no
  length cap) and the change is reported (§6.6).
- `set_text_color`: if the value differs from the last colour text received → text colour :=
  colour parse of the value (`xml-reading.md` §4.5, no error messages, failure → white);
  remember the value. Not sent over the network (every machine runs the signal itself) but
  saved.

### 6.3 Displayed text [client]

- If the text is one of `[CurrentLocationName]`, `[CurrentBiomeName]`, `[CurrentSubName]`, the
  component is activated and at its next update the displayed text becomes the start
  location's display name, the level's biome display name, or the item's submarine display
  name (empty when unavailable). The stored text keeps the tag.
- Otherwise displayed := the text when `IgnoreLocalization`, else the localized text for the
  tag equal to the text, falling back to the text itself when no such tag exists (`texts.md`).
- A text write is ignored when the item's rect is narrower than 5 px (client only).

### 6.4 Layout and drawing [client] (hook)

- A text block (`gui-layout.md` §10.3) the size of the item's rect, font `UnscaledSmallFont`
  (24 px × text scale setting, `ui-style.md` §2.3), padding × item scale; not scrollable →
  centred and wrapped; scrollable → left-centred, not wrapped. No rounding to whole pixels.
- Real text scale := clamp(`TextScale` × 12 ÷ font size, 0.1, 10) — a nominal 12-px em × the
  stored scale, independent of the text scale setting.
- Drawn with the item (not when inside an inventory) at depth = item sprite depth − 0.0001 (on
  top of its own sprite), top-left at (item draw x − rect width / 2, item draw y + rect height
  / 2) in world space, plus (scroll offset + scroll padding, 0) when not editing.
- Editor: the text block is rebuilt when the item's scale or rect changes; scrolling labels
  show the text cut to the rect width.
- `textdisplay` also has a light component with range 0 and a lit overlay sprite
  (`light-component.md` §9.4).

### 6.5 Scrolling [client] (Items stage, while active)

Component active := `Scrollable` (or a pending special tag). Update: after the special-tag
step, not scrollable → inactive and stop.

- **Preparation** (whenever the displayed text, scale or rect changes): area width :=
  max(rect width − left padding − right padding, 0) (scaled padding). If the measured text
  width × real scale < area width → no scrolling: show the full text, offsets 0. Otherwise:
  scrolling text := ceil(area width ÷ space width) spaces + displayed text; per-character
  widths (measured × real scale); scroll padding := widest character; scroll index clamped to
  [0, displayed text length].
- **Per update**: scroll offset −= dt × `ScrollSpeed`; then rebuild the visible part: from the
  scroll index, if the first character is entirely out (offset < −its width) advance the index
  and set the offset to **0** (the overshoot is dropped), wrapping the index to 0 after the
  last character; then append characters while offset + accumulated width + next width +
  scroll padding < area width.
- `TextScale` as read back by the original client is the real scale ÷ (12 ÷ font size), so
  values are clamped to [0.1, 10] × font size ÷ 12 and pick up float noise; a dedicated server
  stores the value as given. Abyssal stores the value as given and applies the clamp when
  drawing.

### 6.6 Network and save

- **[server]** a text change starts (or restarts) a 0.1 s quiet timer; when it expires, if the
  text differs from the last text sent, the label's event is queued: the text as a string.
  Clients set the text from it (§6.3 rules). Late joiners: ordinary entity-event rules of the
  networking spec.
- Save: §6.1; the text, colour (including colours set by signals) and scale persist.

---

## 7. Unknown component elements in `.sub` files

Vanilla subs contain two component element names that the 1.15.40.0 game does not define:
`InfestableVentComponent` (113 in `Content/Submarines`: on `vent` 99 and `loosevent` 14, in 10
subs; 430 more in outposts, wrecks, tutorials) and `ConditionalResourceGeneratorComponent` (11,
on `reactor1` in 11 subs; more on outpost reactors and vending machines). Both come from the
**Home & Harbor** DLC: its content package adds item extensions (`ItemExtensions.xml`:
`InfestableVentComponent` on items tagged `vent`, `ConditionalResourceGeneratorComponent` on
items tagged `reactor`, `vendingmachine` and on `ethanolpowergenerator`) whose component types
come from the DLC plugin; the subs were saved with the DLC active.

Rules (settled from `S/Items/Item.cs`, `S/Items/ItemPrefab.cs`, `S/Items/Components/
ItemComponent.cs`):

- An item's components come from its prefab, plus extension/plugin component elements of
  loaded packages (for the item's identifier and for each of its tags in ordinal tag order).
- Loading an instance, each component element is matched to the first not-yet-loaded component
  of the same **exact, case-sensitive** name (`submarine-format.md` §3.3.2). An element that
  matches nothing — such as these two without the DLC — is **skipped silently** (no log, no
  error, nothing created).
- Saving writes only the item's existing components, so the original **drops** unmatched
  elements when it re-saves a sub or save.
- A prefab element naming an unknown component type *is* reported (error naming the type and
  the content file) and skipped; that is a content error (`content-packages.md`), not this case.

Abyssal: load the same way (skip silently, no warning per element; one summary diagnostic per
sub is allowed); on save keep unmatched elements unchanged in their original position among
the item's component elements (AGENTS.md §5.1 — the original would drop them, which loses DLC
state when a save made without the DLC is later loaded with it). Their behaviour belongs to a
Home & Harbor spec (§12).

---

## 8. Constants

| Constant | Value | Where |
|---|---|---|
| Discharger node cap | 100 (checked at each recursion step) | `ElectricalDischarger` |
| Intermediate node spacing | first at 150 px, then + 150 × U(0.5, 1); only between 150 and d − 150 | `ElectricalDischarger` |
| Random arcs | count Int(4) (minimum 1 added), 20 attempts, length 150 × U(0.5, 1.5) | `ElectricalDischarger` |
| Node length jitter | × U(1, 1.25) | `ElectricalDischarger` |
| Wall continuation cost | rect height / 2 ÷ mult | `ElectricalDischarger` |
| OutdoorsOnly wall side offset | max(32, body thickness) | `ElectricalDischarger` (grid 16 × 2) |
| Battery units | charge × 3600 per frame; max output ÷ 60 (check) / max output (draw); draw stops at 0.0001 | `Powered`, `ElectricalDischarger` |
| Overvoltage factor | clamp(voltage, 1, 2) | `Powered` (max 2) |
| Defaults | range 500, wall multiplier 25, duration 0.25, reload 0.25, variances 0.5/0.25/0.05 | `ElectricalDischarger` |
| Discharge cycle at 60 Hz | 34 ticks (16 visible + 16 reload + 1 turn-off + 1 new use) | derived §2.5 |
| Arc sprite | 512 × 512 sheet, 4 × 4 frames of 128, origin (0.5, 0) | `C/ElectricalDischarger`, install |
| Spark interval default | 50 px | client |
| Trigger minimum radius | 0.01 m (1 px) | `TriggerComponent` |
| Trigger force thresholds | skip if |Force| < 0.01 and |Dir|² < 0.0001; |F|² < 0.01 → none; mass < 1 → × mass | `TriggerComponent` |
| Trigger defaults | max velocity 64, fluctuation strength 1, frequency 1 (≥ 0.01), interval 0.01 (≥ 0.01) | `TriggerComponent` |
| Trigger body density | 1.5 | `TriggerComponent` |
| Trigger attack affliction scaling | × 1/60 at load (not trigger-once) | `LevelTrigger` |
| Fluctuation network | 8-bit ranged float [0, 1] | `TriggerComponent` |
| Weak point leak threshold | condition < 20 (pump activity conditional) | `pump.xml` |
| Propulsion aim clamp | 200 px | `Propulsion` |
| Propulsion active time | 0.1 s | `Propulsion` |
| Propulsion multiplier reset | 0.1 s after last set | `Character` |
| Label base text size | 12 px (÷ `UnscaledSmallFont` size) | `C/ItemLabel` |
| Label real scale clamp | [0.1, 10] | `C/ItemLabel` |
| Label text write minimum width | 5 px | `C/ItemLabel` |
| Label depth offset | −0.0001 | `C/ItemLabel` |
| Label scroll speed default | 20 px/s | `C/ItemLabel` |
| Label network quiet time | 0.1 s | `V/ItemLabel` |

Provenance notes for code: `// Matches original behaviour: <constant>` on each of the above.

---

## 9. Worked examples

dt = 1/60 in single precision; numbers from a float32 script of the rules above.

### 9.1 Orca's discharge coil: timing and energy

Orca `dischargecoil` (id 626): `Range` 500, `RangeMultiplierInWalls` 25, consumption 10 000,
`power_in` wired only to `supercapacitor` 345 (capacity 20, charge 20, max output 2·10⁷),
triggered by the nav terminal's `signal_out1`.

- Power check: min(20 × 3600, 2·10⁷ ÷ 60) = 72 000 ≥ 10 000 → passes.
- Draw: share = min(10 000, min(72 000, 2·10⁷)) = 10 000; charge −= 2.7777777 → 17.222221.
  Charges after successive shots (no recharge): 17.222221, 14.444444, 11.666666, 8.888888,
  6.1111107, 3.333333, 0.55555534 → **7 shots**; the 8th check sees 0.5556 × 3600 = 2000 <
  10 000 and fails (16 retries, then off).
- Grid: the coil reports no load, so the battery's output grid has load 0 and power 0 →
  voltage 0 → factor 1 → impulse 50 per hit.
- Timing with the trigger held: discharges at ticks 0, 34, 68, …; arcs drawn on ticks 0–15 of
  each cycle.
- Reach: characters outside the sub are candidates within 2500 px of the coil; a character
  in open water is hit directly only within 500 px; along the hull walls the arc keeps
  ≈ 500 − (distance to the first wall) px of search range at every wall it touches.
- Per hit: `stun` 8, `electricshock` 80, `burn` 10 on the limb nearest to the recorded node.

### 9.2 Arc tree on a fixture

No submarine; coil at (0, 0), `Range` 500, mult 25, `OutdoorsOnly` false; one horizontal wall
with a body: rect left −480, top 40, 960 × 32 (body height 32, centre (0, 24), 10 sections,
section 5 centre (48, 24), section 0 centre (−432, 24), section 9 centre (432, 24)); one
crawler at (230, −40) whose limbs span x 200…260, y −60…−20.

1. Candidates: the wall (C inside the grown rect); the crawler (233.5² < 500² × 25).
2. Root node 0 at (0, 0). Step from (0, 0), parent 0, r 500: wall distance |24 − 0| = 24;
   crawler 233.5 → wall. r = 476.
3. s = sign(0 − 24) = −1; section 5; T = (48, 24 − 16) = (48, 8). |T| = 48.7 < 300 → no
   intermediate nodes; node 1 = (48, 8), parent 0.
4. First continuation towards (−432, 8): distance 480 → intermediate nodes at x = 150 (jitter
   ≤ 0.625 × 0.05 × 480 = 15 px sideways) and while x < 330; then a node at (48, 8) parented to
   the last one; recurse from (48, 8) with r = 476 − (32 / 2) ÷ 25 = 475.36. The crawler
   is the only candidate: distance from (48, 8) (degenerate segment) = 188.2 ≤ 475.36 → no
   intermediate nodes (188 < 300), a node at (230, −40), the crawler is removed and hit with
   the node at (48, 8); recurse from the crawler with r = 287.2 → nothing left → 1–3 random
   arcs.
5. Second continuation towards (432, 8) (distance 384): one or two intermediate nodes, a node at
   (48, 8), recursion with 475.36 → no candidates → random arcs.
6. Near-wall check: no candidates left.
7. Damage: the crawler, hit position (48, 8), impulse direction (182, −48) normalized × 50 ×
   factor, limb nearest (48, 8).

### 9.3 Pipe weak point push

Typhon `pipeweakpoint2_water` (id 924) at condition 10 in a hull that is not full: the pump
flows, B and D activate, A and C follow. A human player (collider capsule r 0.15 m, h 0.55 m,
density 10 → mass 10 × (0.3 × 0.55 + 2π × 0.15²) = 3.064 kg; max extent 0.425 m) stands with
its collider centre 10 px left of the item centre and level with it:

- A (−200, fluctuation f_A ∈ [0.25, 1]) and C (−450, f_C ∈ [0.8, 1]) both push it left
  (d.x > 0 → −200 and −450): on the collider up to 650 N at f = 1, i.e. Δv ≤ 650 ÷ 3.064 ÷ 60 =
  3.54 m/s per tick before the 64 m/s cap; limbs get the mass-weighted share.
- The collider (radius 15 px) also covers the item centre, so the 1-px parent D catches it:
  factor = 1 − (0.10 − 0.2125) m × 100 ÷ 1 px = 12.25 → a further 250 × 12.25 = 3062.5 N on
  the collider (before the cap), and `slow` 0.5 per tick (30/s). At 20 px the collider would
  no longer touch the centre and D would not apply. B ignores the player (`IsPlayer` is
  true).
- Fluctuation (interval 1 s): the timer reaches 1 after **61** ticks (60 steps sum to
  0.99999994 in single precision), so successive samples of sin(2π × round time) advance by
  61/60 s ≡ 1/60 of a cycle: the push strength drifts through a full cycle about every 61 s
  instead of oscillating at 1 Hz.

### 9.4 Wall weak point from wall damage

Orca `wallpipeweakpoint` (id 20) linked to `y_wallwpipes` (max health 75, sections 96/96/16).
A crawler bite of 35 on section 1: lowest = 1 − 35/75 = 0.5333 → condition 53.33 (max
condition 100): no leak. A second bite (section damage 70): 1 − 70/75 = 0.0667 → condition
6.67 < 20 → the pump leaks at up to 300 and the triggers start. Welding the section back to
damage exactly 60: everything is f32 (section damage and max health are f32, the condition is
max condition × the f32 fraction, and the pump's `IsActiveConditional condition="lt 20"`
compares f32 values with a strict `<`, `conditionals.md`). 60/75 = 0.80000001, 1 − that =
0.19999999, × 100 = **19.999998** < 20, so the pump **keeps leaking** at exactly 60. The leak
stops on the first weld step that takes the damage below 60: the next f32 below 60 (59.999996)
gives 20.000004 ≥ 20, and 59.9 gives 20.133327. (Settled 2026-12-21: the formula was right and
the old example's "condition 20" was wrong.)

### 9.5 Extinguisher and scooter

Extinguisher held in both hands, in water, aiming ≥ 200 px away: push = 80 N away from the
cursor on the collider (Δv 0.435 m/s per tick, cap 64) and on each hand limb. With an abyss
diving suit (−0.5): 40 N. Out of water: nothing (fails at "usable in water" → succeeds without
force; the extinguisher has no own OnUse effects). Scooter in water: 150 N towards the cursor
plus target movement = dir; the battery loses 0.2 condition per second of use.

### 9.6 Label scrolling with a fixture font

`textdisplay` rect 63 × 24, scale 0.5, padding (10, 5, 10, 12) → (5, 2.5, 5, 6); area width =
53. Fixture font: every glyph 6 px wide at the real scale. Text "HELLO WORLD" (66 px ≥ 53) →
scrolling text = 9 spaces + text (20 characters), scroll padding 6. Offset −1/3 px per tick:
the first character leaves after **18** ticks (−6.0000005 < −6), so 18 ticks per character and
360 ticks per cycle. Visible characters: while accumulated + 6 + 6 < 53 → 7 characters.

---

## 10. Order within the tick (summary)

| Part | Stage |
|---|---|
| Discharger use (signal / status effect) | Items (sender's update) |
| Discharger update, discharge, damage | Items (own update) |
| Trigger contacts | Physics callbacks |
| Trigger update (forces, effects, attacks, `state_out`) | Items |
| Weak point pump and its activity conditionals | Items (component order: pump, A, B, C, D, repairable) |
| Inherit condition | whenever a linked wall's section damage changes |
| Propulsion use | Characters |
| Propulsion update | Items |
| Label signals | Items (sender's update); client scrolling in Items |

---

## 11. Test plan

Hand-written fixtures only (minimal item XML with the component, a hand-built wall/character
layout, a seeded unsynced stream).

1. **Discharger timing**: use → discharge in the same update; 16 visible updates, 16 reload,
   off on the 33rd; a use while active refused; continuous trigger → 34-tick period; no power
   → 16 retries then off.
2. **Power**: availability sum (condition 0 and output-disabled batteries excluded), max output
   ÷ 60 cap; draw loop with two unequal batteries (share capped by the emptier one, second
   round), broken battery drained by the draw; consumption 0 → always passes; no `power_in`
   with consumption > 0 → never; grid consumption 0.
3. **§9.1 charges** (7 shots: 17.222221 … 0.55555534).
4. **Node search** on the §9.2 fixture with a seeded stream: candidate radius (RC + R)√mult;
   wall distance formulas (horizontal/vertical, inside/outside the span); target point and
   side (both `OutdoorsOnly` modes); continuations restart at T with the rect-height cost;
   hit node = node before; random arc counts 1/1/2/3; `OutdoorsOnly` start-in-hull → no arcs;
   midpoint-in-hull skip; node cap; raycast main arc and direct hits.
5. **Damage**: voltage factor 1/1.5/2 scales only the impulse; closest limb; OnSuccess always;
   removed characters skipped; `IgnoreUser`; attack override search order.
6. **Discharger signals and network**: value `"0"` ignored; no user from signals; event bytes
   (u16 id, 0 for none); client read re-arms even when active.
7. **Trigger body**: radius 0 → 0.01 m; rectangle when width and height > 0; offset with flips
   and rotation; trigger radius for the factor.
8. **Triggerers**: flag parsing (`Character,Item`, `Human, Item`, species name, invalid → none),
   same-sub rule, conditionals (And/Or deactivation clears the set), re-activation collects
   existing contacts, separation with a second fixture still touching, trigger-once applies
   nothing.
9. **Forces**: radial and directional (relative signs, flips, rotation), distance factor above
   1, axis flags, light-body scaling, limb multiplier, capped helper.
10. **Fluctuation**: 61-tick interval, lerp bounds, server-only, 8-bit event value.
11. **Weak point** (§9.3/§9.4 fixtures): component order child-before-parent in a saved
    element list; activity via `CurrFlow`; inherit condition from several walls and sections;
    load does not trigger the update; a valve's `Disabled` stops the triggers.
12. **Propulsion**: aim/stun/environment gates, success without force, 200-px clamp, stat
    multiplier, target movement only in water with positive force, hands only when held in that
    hand, 0.1 s active.
13. **Label**: `set_text` equality and no cap; `set_text_color` memory and parse failure →
    white; special tags; localization fallback; 0.1 s debounce event (one event for a burst);
    §9.6 scroll numbers; save of colour set by signal.
14. **Unknown component elements**: a fixture `.sub` item with an extra
    `<InfestableVentComponent/>` loads without diagnostics per element and saves it back in
    place.
15. **Parity (install, `#[ignore]`)**: every vanilla discharger, trigger component, propulsion
    and label prefab loads with the §2.2/§4.1/§5/§6.1 values; the 15 coils' instance values
    match §2.2; the 8 wall weak points link to a 75-health wall; the survey counts of §12.

---

## 12. Survey: components placed in vanilla submarines and their owners

Method: every `<Item>` in the 23 files of `Content/Submarines` (including contained items),
mapped to its prefab in `Content/Items` with `variantof` inheritance (union of components),
counting items per component. Owner = the spec that specifies the component's behaviour.

| Component | Items | Subs | Owner |
|---|---|---|---|
| `Holdable` | 6 291 | 23 | **none yet** — holdable/attach spec (attach/detach, wall attachment, deattach timing; parts in `inventory.md`, `interaction.md`, `handheld-weapons.md` §2) |
| `ConnectionPanel` | 4 554 | 23 | `wiring.md` (parallel session) |
| `Wire` | 3 825 | 23 | `wiring.md` (parallel session) |
| `LightComponent` | 2 054 | 23 | `light-component.md` (component logic, placement, per-frame light); rendering in `world-rendering.md` §4; signals `signal-components.md` §20 |
| `ItemContainer` | 1 171 | 23 | `item-containers.md` |
| `Repairable` | 1 134 | 23 | `repair.md` |
| `Vent` | 479 | 21 | `pumps-vents-oxygen.md` |
| `Door` | 477 | 22 | `doors.md` |
| `PowerTransfer` | 254 | 23 | `power.md` |
| `Powered` (lockers, shelves, charging docks) | 253 | 20 | `power.md` |
| `MotionSensor` | 246 | 19 | `signal-components.md` |
| `ItemLabel` | 244 | 20 | this spec §6 |
| `WaterDetector`, `AndComponent`, `NotComponent`, `OrComponent`, `DelayComponent`, `SignalCheckComponent`, `AdderComponent`, `MemoryComponent`, `GreaterComponent`, `DivideComponent`, `FunctionComponent`, `ConcatComponent`, `DemultiplexerComponent`, `ColorComponent`, `XorComponent`, `OscillatorComponent`, `SmokeDetector`, `OxygenDetector`, `Terminal`, `CustomInterface` | 243, 242, 208, 175, 158, 52, 31, 29, 12, 12, 6, 5, 2, 2, 2, 1, 17, 8, 4, 32 | — | `signal-components.md` |
| `Controller` | 201 | 22 | `interaction.md`, `signal-components.md` |
| `Pump` | 150 | 22 | `pumps-vents-oxygen.md` |
| `RelayComponent` | 143 | 19 | `power.md` §8 |
| `Ladder` | 127 | 23 | `interaction.md` |
| `PowerContainer` | 104 | 23 | `power.md` §6 |
| `Turret` | 99 | 21 | `turrets.md` |
| `Projectile` | 90 | 14 | `projectiles.md` |
| `WifiComponent` | 48 | 4 | `signals.md` |
| `Quality` | 46 | 18 | **partial** — `inventory.md` (stacking), `repair.md` (condition stat); quality stats and fabrication quality: `fabricators.md` (parallel session) |
| `RepairTool` | 42 (extinguisher 41, plasma cutter 1) | 17 | **none yet** — repair-tool spec (numbers already in `fire.md` §18.3, `wall-damage.md` §4.5, `doors.md`) |
| `Propulsion` | 41 | 17 | this spec §5 |
| `DockingPort` | 38 | 22 | `docking-port.md` (parallel session) |
| `Engine` | 29 | 22 | `engine-steering.md` |
| `Fabricator` | 26 | 14 | `fabricators.md` (parallel session) |
| `Sonar` | 25 | 20 | `sonar.md` |
| `CircuitBox` | 25 | 17 | `circuit-box.md` (parallel session) |
| `Wearable` | 24 (costumes, jumpsuits, masks) | 9 | **partial** — `inventory.md` §6.9, `character-rendering.md`; stats and damage modifiers: character HUD/health sessions (`character-hud.md`, `character-health.md`) |
| `OxygenGenerator` | 22 | 21 | `pumps-vents-oxygen.md` |
| `Steering` | 22 | 20 | `engine-steering.md` |
| `MiniMap` | 20 | 17 | machine-interfaces session — but `machine-interfaces.md` as written excludes the status monitor / mini map, so it is **still unowned** |
| `Reactor` | 19 | 18 | `reactor.md` |
| `Deconstructor` | 15 | 14 | `fabricators.md` (parallel session) |
| `ElectricalDischarger` | 15 | 11 | this spec §2 |
| `TriggerComponent` | 15 items (60 components) | 5 | this spec §3–§4 |
| `RangedWeapon`, `MeleeWeapon` | 10, 5 | 6, 2 | `handheld-weapons.md` |
| `InheritConditionFromLinkedWall` | 8 | 4 | this spec §4.4 |
| `Pickable` | 6 | 1 | `inventory.md` |
| `SonarTransducer` | 4 | 4 | `sonar.md` |
| `Growable` | 4 (Winterhalter seeds) | 1 | `growables.md` |
| `PowerDistributor` | 2 | 2 | `power.md` §9 |
| `InfestableVentComponent` (DLC) | 113 elements | 10 | Home & Harbor DLC spec (later); ignored without the DLC (§7) |
| `ConditionalResourceGeneratorComponent` (DLC) | 11 elements | 11 | Home & Harbor DLC spec (later); its type is in the reference repo, `DLC/Home & Harbor/SharedSource/Items/ConditionalResourceGeneratorComponent.cs` (corrected 2026-12-22), so nothing needs decompiling |

Not covered by any spec yet: `Holdable` (attach part), `RepairTool`, `MiniMap`,
and the DLC components. (`LightComponent`: `light-component.md`, 2026-12-21.)

---

## 13. `EntitySpawnerComponent`

Sources: `S/Items/Components/EntitySpawnerComponent.cs`; `Content/Items/Alien/alienitems.xml`
(the bare component), `Content/Items/Assemblies/Alien/GasCloudVent.xml` (its only use with values:
toxin clouds of a ruin's gas vent). Mods use it for creatures.

### 13.1 Data (all saved, all editable)

| Attribute | Default | Meaning |
|---|---|---|
| `itemidentifier`, `speciesname` | empty | What appears; commas separate several, one is drawn each time. Species win over items |
| `onlyspawnwhencrewinrange` | true | A living character of a player team must be in the crew area |
| `crewareashape`, `spawnareashape` | Rectangle | `Rectangle` or `Circle` |
| `crewareabounds`, `spawnareabounds` | 500,500 | Size of the rectangle, centred on item + offset |
| `crewarearadius`, `spawnarearadius` | 500 | Radius of the circle |
| `crewareaoffset`, `spawnareaoffset` | 0,0 | Offset from the item's centre (world, y up) |
| `spawntimerrange` | 10,40 | Seconds between attempts; both negative: only by signal |
| `spawnamountrange` | 1,3 | Least and most per attempt |
| `maximumamount` | 8 | In all, 0 = no limit. The count is not saved: it starts again after loading |
| `maximumamountinarea` | 8 | Alive or lying in the area, 0 = no limit |
| `maximumamountrangepadding` | 500 | Widens the spawn area for that count |
| `canspawn` | true | Switched on |
| `preloadcharacter` | false | The first creature is made at the start and waits, disabled |
| `affectedbypvpspawnmonsterssetting` | false | PvP only |

### 13.2 Update (Items stage, always active; not when broken)

Every tick `state_out` := 1 or 0 (`canspawn`). Then, on the authority, when the interval is not
switched off: a goal is drawn once from the range (unsynced), the timer counts up, and once it is
**beyond** the goal there is one attempt, a new goal and the timer at 0, also when the attempt failed.

### 13.3 Signals (they replace the generic inputs)

`set_state`: `canspawn` := value is not `0`. `toggle` (not `0`): inverts it. `trigger_in` (not `0`):
one attempt at once.

### 13.4 An attempt

Nothing happens when it is switched off, the total is reached, nobody of the crew is in the crew area
(if needed), neither species nor item is set (unless the area limit is 0), or the area holds the
allowed number: living characters of the species, or items of the kind in the item's own submarine.
**Quirk**: the whole attribute is compared, so with a comma list nothing is ever counted.
Else a number is drawn from `[least, most)` (integers, `least` when equal), at least 1; for each a
point (circle: angle and distance evenly, so more in the middle; rectangle: evenly) and a kind.
Items go through the spawn queue into the item's submarine, creatures into the character queue.

### 13.5 Implementation (2026-12-22)

`sim/misc_items/area_spawner.rs`; creatures through `sim/spawner.rs` `queue_creature`. Not done:
`preloadcharacter` (the creature is made when it is needed; no vanilla item sets it), the PvP switch (phase 6).

## 14. `RemoteController`

Sources: `S/Items/Components/RemoteController.cs`, `C/Items/Components/RemoteController.cs`,
`S/Characters/Character.cs` (interaction check), `C/Items/Item.cs` (HUD of an item). Vanilla: one item,
the engineer's `reactorpda` (target `reactor`, only in the own submarine, drawn when equipped).

### 14.1 Data (prefab only)

`target` (tag or identifier), `onlyinownsub` (false), `range` (10,000 px).

### 14.2 The target

The closest item in list order (a later one wins a tie) within range of the control that is not hidden
or closed to the player's team and has the tag or identifier. With `onlyinownsub`: only in the
submarine the control is in, whose team must be the user's; none in open water. The original looks for it
when the control is equipped or selected, and again when the target is gone or too far or the control
changes submarines; Abyssal looks each time it is needed, which gives the same item unless a closer one
appears meanwhile.

### 14.3 Reach

The target counts as in reach (distance 0) while its control is in a hand or selected, after the checks
on hidden and locked items, inventories, wires and "cannot be interacted with at all". So the inventory
of the target (fuel rods) can be used as well.

### 14.4 Interface

The interfaces of the target are those it shows when selected (`interaction.md` §14.2: selectable
components, required items, highest `hudpriority`), updated and drawn like those of an equipped item
(`character-hud.md` §13.8): they never close by themselves and do not hold the character in place.

### 14.5 Implementation (2026-12-22)

`sim/remote.rs`, `Who::remote` in `sim/interaction/reach.rs`, `view/machines.rs` `equipped_frame`.

## UNVERIFIED (needs the running game)

1. **Shipped build equals the public source for the discharger timing.** Check: Orca, single
   player, wire a button that is held (or a pulse generator at 60 Hz) to the coil's
   `trigger_in`, fire with a full supercapacitor and the reactor off: count discharges until
   the coil stops (expected 7) and measure the period with the debug frame counter (expected
   34 ticks).
2. **Weak point parent triggers are 1-px bodies.** Check: enable debug draw in single player
   on Typhon, damage a `pipeweakpoint2_water` below 20 (console `damageitem`), and look at the
   trigger bodies drawn around it: expected two 37.5-px circles and two dots at the centre.

## 16. `SelectiveColliderComponent`

Source: `SharedSource/Items/Components/SelectiveColliderComponent.cs`. A barrier: a box of its `<Body>` size (not scaled with the
item) at the item, which stops characters and projectiles.

- It stands unless the item is broken (`DisableColliderIfBroken`) or is not fixed in its place (`DisableColliderIfNotAttached`,
  default true).
- Characters whose species is in `SpeciesAllowedToPass` walk through, and with `AllowPassingIfSelectedByAnotherCharacter` whoever is
  dragged by somebody.
- `BlockClosestWayPoint`: it stands in the way at the nearest waypoint within `ClosestWayPointDistance` (300 px). Paths still lead there;
  creatures that break doors attack it when they come to that waypoint, before any door.

## Decisions for the user

None.

## Findings for other specs (not applied here)

- `power.md` §5.1 lists "electrical discharger (charging draw)" among consumers with their own
  rule: the discharger reports **0** grid consumption always and draws energy from directly
  wired batteries at the discharge (§2.6 here). §5.4: the draw uses max output (not ÷ 60) and
  skips the condition check.
- `signals.md` §7.1: the discharger's handler uses the item without passing the signal's
  sender as user (§2.12).
- `submarine-format.md` §3.3.3 `ItemLabel` row: also `Scrollable` and `ScrollSpeed` (client
  build only); dedicated servers drop them on save.
- `map-entity-prefabs.md` "Other drawables": `ItemLabel` and the discharger drawing are now §6.4
  and §2.13 here.
- `interaction.md` §10.3: `Propulsion` and `ElectricalDischarger` rows "later" → §5.2 and §2.4
  here.
- `turrets.md` §2.2 row `Discharge*Multiplier`: consumed as in §2.15 here.
- `pumps-vents-oxygen.md` weak point rows: the wall weak point's condition comes from its wall
  (§4.4) and a linked valve sets the pump's `Disabled` (§4.2).

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/ElectricalDischarger.cs`
  (studying): "Data and legacy Duration alias, use/activation, 34-tick cycle, battery-only
  power check and draw (zero grid load), discharge order, node search (walls, characters,
  continuations from the hit point, random arcs), damage with voltage-scaled impulse, broken
  state, signals, server event. (spec: docs/specs/misc-item-components.md §2)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/ElectricalDischarger.cs`
  (studying): "Visual properties, discharge particles, arc sprite drawing (4x4 sheet, scene and
  light map), editor preview, client event read. (spec: docs/specs/misc-item-components.md
  §2.12-§2.13)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/TriggerComponent.cs` (studying):
  "Data, body creation (1-px minimum), triggerer rules, update (trigger-once and conditional
  deactivation quirks), force formula with uncapped distance factor, fluctuation, signals,
  state_out. (spec: docs/specs/misc-item-components.md §3)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/TriggerComponent.cs`,
  `Barotrauma/BarotraumaServer/ServerSource/Items/Components/TriggerComponent.cs` (studying):
  "Fluctuation event (8-bit), editor body draw. (spec: docs/specs/misc-item-components.md
  §3.7)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelObjects/LevelTrigger.cs` (append):
  "Shared triggerer acceptance, collision categories, attack affliction × step at load,
  status effect/attack application, distance factor — as used by trigger components. (spec:
  docs/specs/misc-item-components.md §3)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/
  InheritConditionFromLinkedWall.cs` (studying): "Subscribe to linked walls with bodies after
  load; condition = max condition × lowest section health fraction on every wall health
  change. (spec: docs/specs/misc-item-components.md §4.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/Propulsion.cs`
  (studying): "Use gates, environment success without force, 200-px aim clamp, stat
  multiplier, forces on collider/wearing limbs/hands, 0.1 s activity. (spec:
  docs/specs/misc-item-components.md §5)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/ItemLabel.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Items/Components/ItemLabel.cs`,
  `Barotrauma/BarotraumaServer/ServerSource/Items/Components/ItemLabel.cs` (studying):
  "set_text/set_text_color, localization and special tags, text block layout and scale,
  scrolling, 0.1 s debounced text event, saved properties. (spec:
  docs/specs/misc-item-components.md §6)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs` (append): "Unmatched instance
  component elements skipped silently and dropped on save; attack override search. (spec:
  docs/specs/misc-item-components.md §2.1, §7)"
- `Barotrauma/BarotraumaShared/SharedSource/Serialization/SerializableProperty/
  SerializableProperty.cs` (append): "Save rule: editable always, saveable when not default.
  (spec: docs/specs/misc-item-components.md §1.2)"

## Implementation status (Abyssal)

Simulation (2026-12-21, `crates/abyssal-sim/src/sim/misc_items/`, implemented from this spec
only): every item with one of these components gets a `MiscParts` list; the item loop runs each
part at its component's place (`Part::Misc` in `sim/items.rs`) and delivers signals to it; the
client-facing and would-be network events go out as `MiscEvent`s
(`Simulation::take_misc_events`). Child components (§1.3) follow their parent's active flag,
take it at the end of the item's load and skip their own activity conditionals while the parent
is off; parents are found from the prefab's nested component elements.

- **Discharger** (§2, `discharger.rs`): data with the prefab's legacy `Duration`; use (§2.4:
  refused while active or for a character when not character-usable, always reports failure,
  `DischargerUsed` event with the user's id); update with the 34-tick cycle (§2.5); the power
  check on the directly wired batteries and the draw over them without the condition check
  (§2.6; the discharger reports 0 grid consumption, `power/device.rs`); the discharge (§2.7:
  OnUse with dt 1 and no character through the interaction `Used` event, which also plays the
  component's own OnUse sounds, power check again, draw, search, damage, `Discharged` event);
  the node search (§2.8) as a function over a scene of walls, characters and hulls (submarines
  in range from the hull bounds, the outdoors wall filter, candidates, raycast main arc and
  direct hits, wall branches with both continuations and near-wall characters, random arcs,
  intermediate nodes, final pass, all on the unsynced stream); damage (§2.9: voltage factor
  scales only the impulse, closest limb, OnSuccess effects always); broken update (§2.10);
  signals (§2.12: `activate`/`use`/`trigger_in` ≠ "0" use the item with no user).
- **Trigger** (§3, `trigger.rs`): data with the setter clamps; the body (§3.2) created when the
  item has finished loading, in the item's submarine space (circle with the 1-px minimum or
  rectangle, density 1.5, category wall, mask from `triggeredby`, sensor flag); triggerers
  (§3.3) read from the body's contacts at each update (a fixture touching now and not at the
  last update is a "contact begins"; overlap is tested directly because a contact another
  handler vetoed stays "not touching" in the solver), with the same-sub, species/group,
  human/creature, item and submarine rules and the `<Conditional>`s; re-collection on
  activation, clearing on deactivation; the update (§3.4: trigger-once quirk, `TriggerActive`,
  the And/Or deactivation quirk, status effects per triggerer, attacks with afflictions × 1/60
  at load, forces with the uncapped distance factor and the capped helper, `state_out`); the
  fluctuation (§3.6, round time as the f32 sum of the steps, 8-bit event value); the signals
  (§3.7).
- **Pipe weak points** (§4): the composition works through the pump, the triggers and
  `InheritConditionFromLinkedWall` (§4.4, `inherit.rs`: linked walls with a body in both link
  directions, subscribed after the map loaded; `walls::set_damage` step 9 calls the listener,
  which writes max condition × the lowest section fraction through the condition setter). The
  effects layer gained `IsHullFull` on pumps (`pumps-vents-oxygen.md` §3) and `IsPlayer` on
  characters (player input or the crew's controlled character) for the weak points'
  conditionals.
- **Propulsion** (§5, `propulsion.rs`): the use from the character's item use and from items
  used without a character (fails: no user); gates, the environment rule (success without
  force), the 200-px aim clamp, the `PropulsionSpeed` stat, target movement in water, capped
  forces on the collider and the holding hands, the particle event, the 0.1 s activity; the
  generic signal inputs (use with the sender).
- **Label** (§6.2, §6.6, `label.rs`): the simulation keeps the text and colour
  (`Simulation::item_label`), `set_text` / `set_text_color`, the 0.1 s debounced `LabelText`
  event, `save_attributes`. The client's label drawing follows the simulation's text and
  colour (`LabelViews::sync`, re-localised with the game texts).
- **Unknown component elements** (§7): `Item::unknown_components` keeps unmatched elements as
  read with the matched component they followed; `Item::component_elements_for_save` puts them
  back in place (there is no save writer yet).
- **Client** (`crates/abyssal/src/view/misc_items.rs`): the discharge smoke and spark particles
  and the propulsion particle (§2.13, §5.2 step 10); sounds come from the OnUse effects and the
  interaction `Used` events (scooter loop, discharge sounds).

`ItemLabel` client drawing (2026-12-20, from §6.1, §6.3–§6.5;
`crates/abyssal/src/view/labels.rs`): instance attributes over the prefab element over the
§6.1 defaults; displayed text through the game texts (`[CurrentSubName]` = the sub's name, the
location and biome tags are empty without a level; no text on rects narrower than 5 px); the
text block of the item rect with scaled padding, `UnscaledSmallFont` of the current language,
real scale clamp(`TextScale` × 12 ÷ font size, 0.1, 10); not scrollable → wrapped and centred,
scrollable → one left-aligned line with the §6.5 scrolling (preparation, per-tick offset,
dropped overshoot, index wrap, visible part); top-left at (x − w/2, y + h/2); depth = item
sprite depth − 0.0001, drawn with the per-frame item sprites (lit, hidden by LOS like items),
not when the item is in an inventory. Glyphs are rasterised on the client thread with the
original's font metrics into atlas pages, uploaded by the renderer as generated textures. The
label's editor parts and the `textdisplay` light overlay (`light-component.md`) are not done.

Arc drawing (2026-12-21, §2.13, §2.5; `view/misc_items.rs` `arc_quads`,
`MiscVisuals::arc_sprites`): while `Simulation::discharge_arcs` reports a discharger, every
node with a drawn length > 1 is one sprite of `Content/Lights/Electricity.png` (frame
(i + offset) mod 16 of the 4 × 4 sheet of 128-texel frames, origin (0.5, 0), pivot at the
node in the drawn frame, rotation −angle − π/2 so it runs to the parent, size
(min(length ÷ 128, 1) × U(random multiplier), length ÷ 128) frames × `ElectricityScale`,
colour colour 1 + (colour 2 − colour 1) × U(0, 1) per channel, truncated to bytes). The frame
offset is redrawn once per simulation tick (Int(16)); colour and width draws are fresh every
drawn frame (colour first). The client draws come from the view's own random stream, not the
simulation's unsynced stream. The sprites go to `WorldFrame::electrical_arcs`: additive into
the light map after the character silhouettes and into the final image after the additive
particles in subs (`world-rendering.md` §15). The client attributes are read from the
prefab's component element (instance values not kept, like the particle attributes). Install
test (`view/viewer.rs` `a_vanilla_coil_draws_its_arcs`): Orca's coil fires on `trigger_in`,
its arcs are visible for 16 ticks and drawn (19 nodes, 18 sprites on 1.15.40.0). Typhon2's
coil produced no discharge in the same test: no power at load, not investigated further.

The two §2.8 points settled on 2026-12-21 are fixed in `discharger.rs`: the first recursive
step starts at C with the main arc's last node as its parent (test
`first_step_starts_at_the_search_centre`); the near-wall character loop of §2.8.5 step 7 walks
the live candidate list by index (test
`near_wall_loop_skips_the_candidate_after_a_removed_one`), recursing from the closest node
(strict minimum of the squared distance over all current nodes) with r − √(squared distance).

Not yet: the editor preview, turret ammunition (§2.15) and
`<AttackOverride>` of contained items (§2.1; no vanilla content), the client event read and the
network events themselves, `MoveOutsideSub` and triggers that follow a moving item (§3.4 step
1; no vanilla submarine places one), the trigger body's rebuild when `Radius`/`Width`/`Height`
change, `TriggerActive` and the components' other properties for conditionals and status-effect
writes (e.g. the discharger's `Reload`), the propulsion speed multiplier set by status effects
(always 1, §5.2 step 7) and limbs wearing a propulsion item, the label's special tags at runtime
(no level), the AI sound range hook (§5.3).

Deviations: the discharger's impulse direction is the hit limb's position − the node (the
shared attack code), not the character's position − the node (§2.9).

Arc drawing questions settled from the reference (2026-12-21):
- **Frame offset.** §2.13 now defines it. Check that the code draws it once per simulation
  update of an active coil, not per rendered frame.
- **Colour mix.** It is f32 `c1 + (c2 − c1) × t` with truncation, not rounding. If the code
  rounds, switch to truncation (a visual difference only).
- **Draw order.** Colour first, then width. The view's own stream is acceptable (the stream
  is unsynced and visual only); no code change is needed for the stream choice.
- **Typhon2 coil in the install test: not a code bug.** Typhon2's coil (id 1177) is wired
  correctly: `trigger_in` from nav terminal 212 `signal_out3`, and `power_in` from
  supercapacitors 371, 372 and 373.
  - All three supercapacitors are saved with **charge 0** (Orca's single one, 345, has 20).
    The only source on their grid (junction 1121) is reactor 1621, which is off at load.
    Nothing starts a player sub's reactor automatically. The grid's two batteries, 426 and
    427, are empty too.
  - So the power check (§2.6) fails on all 16 retries and the coil turns off. That matches
    the original.
  - With the reactor feeding the grid at voltage 1, each supercapacitor (rate 400 of 1000,
    exponential → 160 kW, efficiency 0.1) gains 0.0044444 per tick. The first shot needs
    3 × charge × 3600 ≥ 10000, about **209 ticks (3.5 s)** after the reactor powers the grid.
  - Each shot then drains 2.78 kW·min, so a continuous trigger fires about every 3.5 s, not
    every 34 ticks.

  For the install test, power the reactor (or set the capacitors' charge) before triggering.
  Coil data on Typhon2 differs from Orca's: `Range` 1000 and the legacy instance attribute
  `Duration` (ignored, §2.1).

Questions settled from the reference (2026-12-21):
- **§9.4: no code change.** The implementation's f32 result is right. The example was wrong
  and has been fixed: at exactly 60 the condition is 19.999998 < 20 and the leak goes on. It
  stops below 60. Keep the evaluation order max condition × (1 − damage ÷ max health), all f32,
  and the strict `<`. Nothing is left to verify in game.
- **§2.8.3: done (2026-12-21).** The first recursive step starts at C, with the last main-arc
  node only as its **parent**.
- **§2.8.5 step 7: done (2026-12-21).** The loop runs by index over the **live** candidate
  list; the range is r − √(squared distance) with r already reduced by the wall distance, and
  the closest node is taken over all current nodes.
- **§3.4 step 6: no code change**, if "the triggerer itself" is applied without any target
  flag. Check only the position argument: the item's position when the effect targets `This`,
  otherwise none.

Tests: `misc_items/tests.rs` (the §9.2 arc tree, random arc counts and the `OutdoorsOnly` start
rule, direct hits within range and intermediate nodes, the raycast centre, the §9.3 force and
factor, flips/rotation, rectangles, the 61-tick fluctuation with its bounds and setter clamps,
the per-tick attack scaling, `triggeredby` parsing, child component parents, the label rules
and debounce, the propulsion aim clamp, unknown elements in place); `tests/misc_items.rs` (the
34-tick cycle with the §9.1 charges and arcs for 16 updates and zero grid load, no power → off
after 16 retries, the draw shared over two unequal batteries in two rounds, a character hit with the full afflictions, a trigger pushing a character with
re-collection on activation, `IsPlayer` conditionals, the §9.4 wall weak point with its pump and
four triggers, a scooter moving a diver with its 0.1 s activity, a label changed by signals with
one text event, an unknown component element kept, the meltdown's ignored subs); install
(`tests/misc_items_install.rs`, ignored): the §12 counts with every vanilla sub running, a
scooter with a battery in flooded Humpback, a vanilla text display taking `set_text`, a
Humpback meltdown sparing another sub's wall (all four pass on 1.15.40.0: 15 coils in 11 subs,
60 trigger components in 5 subs, 244 labels, 41 propulsion items, 8 wall weak points linked to
75-health walls; 113 `InfestableVentComponent` and 11 `ConditionalResourceGeneratorComponent`
elements kept). `view/labels.rs` unit tests (attribute
precedence and defaults, real scale clamp, displayed text rules, centred/wrapped and scrollable
placement, the §9.6 scrolling example).

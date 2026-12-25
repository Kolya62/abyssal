# Ballast flora (behaviour spec)

The ballast flora is a hostile plant that infects a submarine's ballast pump and grows
through the submarine on a 32-px grid of branches from a root. It seeks out junction
boxes, batteries, pumps and doors, drains power from what it claims, fights back against
fire by flooding its tank and jamming doors, releases toxins when attacked, and dies when
its root is destroyed. This spec covers the content file, infection, growth, targets,
health and damage, the state machine, toxins, removal, AI and HUD hooks, drawing,
particles and sounds, saving and the multiplayer events.

Target version 1.15.40.0. Tags: **[client]** = only where a client build runs (single
player included), **[server]** = dedicated or listen server only, **[authority]** = single
player or server (not a multiplayer client), **[multiplayer]** = only matters online.

## Sources

Paths relative to the reference repository root. `S/` = `Barotrauma/BarotraumaShared/SharedSource`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource`, `V/` = `Barotrauma/BarotraumaServer/ServerSource`.

- `S/Map/Creatures/BallastFloraBehavior.cs`, `C/Map/Creatures/BallastFloraBehavior.cs`,
  `V/Map/Creatures/BallastFloraBehavior.cs` (branch type, behaviour, all rules)
- `S/Map/Creatures/BallastFloraPrefab.cs`, `S/Map/Creatures/BallastFloraEventData.cs`
- `S/Map/Creatures/State/BallastFloraStateMachine.cs`, `IBallastFloraState.cs`,
  `GrowIdleState.cs`, `GrowToTargetState.cs`, `DefendWithPumpState.cs`
- `S/ContentManagement/ContentFile/BallastFloraFile.cs`, `GenericPrefabFile.cs`
- `S/Items/Components/Growable.cs` (shared vine tile: rect, sides, types, foliage
  configuration, growth step), `C/Items/Components/Growable.cs` (vine sprite element)
- `S/Items/Components/Machines/Pump.cs` (`InfectBallast`, `Hijacked`, `TargetLevel`)
- `S/Map/Submarine.cs` (`AttemptBallastFloraInfection`, `ImmuneToBallastFlora`,
  `PickBody`, `CheckVisibility`), `S/Map/Levels/LevelObjects/LevelTrigger.cs`
- `S/Map/Hull.cs`, `C/Map/Hull.cs`, `V/Map/Hull.cs`, `S/Map/HullEventData.cs`
- `S/Map/Explosion.cs` (`RangedBallastFloraDamage`), `S/Items/Components/Holdable/RepairTool.cs`
  (`FireDamage`, branch hits), `S/Map/FireSource.cs` (`IsInDamageRange`, `DamageRange`)
- `S/Items/Item.cs` (`Infector`, `HasBallastFloraInHull`, `IsClaimedByBallastFlora`),
  `C/Items/Item.cs` and `C/Items/ItemPrefab.cs` (infected sprites)
- `S/Items/Components/Door.cs` (`IsJammed`, state change), `S/Items/Components/Power/PowerTransfer.cs`
  (extra load), `S/Items/Components/Power/PowerContainer.cs`
- `S/Characters/AI/HumanAIController.cs` (`IsBallastFloraNoticeable`, report order),
  `S/Characters/AI/Objectives/AIObjectiveExtinguishFires.cs`, `…ChargeBatteries.cs`,
  `…CleanupItems.cs`, `…LoadItems.cs`, `…OperateItem.cs`, `…PumpWater.cs`,
  `…RepairItem.cs`, `…RepairItems.cs`
- `C/GameSession/HintManager.cs`, `S/DebugConsole.cs` and `C/DebugConsole.cs`
  (`ballastflora`, `killmonsters`, `showballastflorasprite`, `explosion`)
- `V/Networking/KarmaManager.cs`, `S/Networking/KarmaManager.cs`
- `S/Map/LinkedSubmarine.cs`, `S/Networking/RespawnManager.cs`,
  `S/Events/Missions/SubmarineEncounterMission.cs`, `S/Enums.cs` (`BallastFloraDamageMultiplier`)
- `S/Serialization/SerializableProperty/SerializableProperty.cs`, `S/Serialization/XMLExtensions.cs`
- `S/Extensions/IEnumerableExtensions.cs` (snapshot iteration), `S/Utils/ToolBox.cs`
  (weighted selection), `Libraries/BarotraumaLibs/BarotraumaCore/Extensions/RectangleExtensions.cs`
- `V/Networking/NetEntityEvent/ServerEntityEventManager.cs` (event deduplication, mid-round replay)
- Install data: `Content/ContentPackages/Vanilla.xml` (`MapCreature` entry),
  `Content/Items/Gardening/ballastflora.xml`, `Content/Items/Alien/alienitems.xml`
  (`ballastfloratoxins`), `Content/Map/Biomes/Common/CommonLevelObjects.xml`
  (`ballastfloraspores`), `Content/Items/Electricity/poweritems.xml`,
  `Content/Items/Pump/pump.xml` (infected sprites), `Content/Items/Tools/tools.xml`
  (`firedamage`), explosion `ballastfloradamage` values across item files,
  `Content/Talents/Engineer/TalentsEngineer.xml` (`pyromaniac`), `Content/Orders.xml`
  (`reportballastflora`), `Data/karmasettings.xml`, `hintmanager.xml`,
  `Content/Sounds/sounds.xml` (`ArmorBreak`)

Related specs: `growables.md` (the shared vine tile rules: §7.5 tile types, §7.6 foliage
configuration, §14.3 visual growth), `level-objects.md` §5.4 (spore trigger),
`pumps-vents-oxygen.md` (pump state), `power.md` §6, §7.2 (batteries, junction box extra
load), `attacks-and-explosions.md` §9.7–§9.8, `repair-tool.md` §5, §7.5, `fire.md` §1,
§9, `doors.md`, `ai-human.md`, `ai-objectives.md`, `character-hud.md` §10.4,
`world-rendering.md`, `particles.md` §3, `world-audio.md` §2.3, `save-format.md` §4.3,
`submarine-format.md` §3.4, §4.2, §7.1, `random.md`, `content-packages.md` §5.2, §6.

---

## 0. Terms and conventions

- **Flora** (behaviour): one infestation. A hull holds at most one flora (its **root
  hull**, the flora's "parent"). The global flora list holds every flora in creation
  order.
- **Branch**: one grid cell of the plant. The **root** is the branch created at
  infection. **Root growths** are decorative branches placed at random points near the
  root (§7.6). All other branches are **normal** branches.
- **Origin** O: the root hull's centre plus the flora's **offset** (a vector set at
  infection, §3.3). A branch **position** p is relative to O, in pixels, Y up. Normal
  branches sit on a 32-px grid (the root is at (0, 0)); root growths do not.
- Spaces: positions in the submarine's **hidden space** (entity rect space,
  `submarine-format.md` §7.1) are used for physics bodies, ray casts and item spawning;
  **world** positions (hidden + submarine position) for distances to items, fires and
  explosions and for drawing. "Hull position" = the hull rect's centre in hidden space.
- **Branch rect**: 32 × 32 around the branch, built from the position truncated towards
  zero (t): x from t(x) − 16 to t(x) + 16, y from t(y) − 16 to t(y) + 16 (stored with
  Y = top edge, `fire.md` §1).
- **Sides**: Top (1), Left (2), Bottom (4), Right (8). Each branch has a **connected**
  set and a **blocked** set; a side is **occupied** if it is in either. A branch **can grow
  more** while fewer than four sides are occupied. Tile type values: `growables.md` §7.5.
- dt = the hull update step (1/60 s as f32 = 0.016666668). All arithmetic f32 unless
  stated. "Per tick" = once per hull update.
- **Unsynced** = the unsynced random stream (`random.md` §3.1); every random draw in this
  spec uses it (§21).
- **Snapshot iteration**: where marked, a loop runs over a copy of the list taken when the
  loop starts, so branches removed during the loop are still visited.

---

## 1. Content

### 1.1 File type

- Content type `BallastFlora`, alternative element name `MapCreature` in the package
  file (`content-packages.md` §2; required in core packages). Vanilla:
  `<MapCreature file="Content/Items/Gardening/ballastflora.xml" />`.
- Generic prefab file (`content-packages.md` §5.2). Element names (case-insensitive):
  `BallastFloraBehavior` = one prefab; `BallastFloraBehaviors` = a container whose
  children are processed the same way; `Override` and `Clear` as usual. **Any other**
  element name is an error ("invalid element"), which fails the package load
  (`content-packages.md` §6). (Unlike item files, the singular name is fixed.)
- Prefab identifier: attribute `identifier`. Display name: the text with that identifier
  as key (vanilla `ballastflora`), falling back to the `name` attribute (`texts.md`).
- Lookup by identifier; a missing identifier yields "no prefab".

### 1.2 Prefab attributes (behaviour properties)

Each is a property of the flora: read from the prefab element at creation and saved per
flora (§18). Names are the data-format names (case-insensitive). Defaults are the
property defaults (used when the attribute is absent); "vanilla" is `ballastflora.xml`.
Listed in **declaration order**, which is also the order they are written (§18.2).

| Attribute | Type | Default | Vanilla | Meaning |
|---|---|---|---|---|
| `BaseBranchScale` | float | 0.25 | 0.5 | Branch sprite scale. |
| `BaseFlowerScale` | float | 0.25 | 0.5 | Flower sprite scale. |
| `BaseLeafScale` | float | 0.5 | 0.5 | Leaf sprite scale. |
| `FlowerProbability` | float | 0.33 | — | Chance of a flower on a new branch. |
| `LeafProbability` | float | 0.7 | — | Chance of leaves on a new branch. |
| `PulseDelay` | float | 3 | — | Seconds between flower pulses. |
| `PulseInflateSpeed` | float | 3 | — | Pulse growth per second. |
| `PulseDeflateSpeed` | float | 1 | — | Pulse shrink per second. |
| `BreakthroughPoint` | int | 32 | — | Branch count that must be **exceeded** to break through (§7.8). |
| `HasBrokenThrough` | bool | false | — | Whether the plant has broken through (runtime state). |
| `Sight` | int | 300 | 500 | Target detection radius (px, world). |
| `BranchHealth` | int | 100 | 50 | Max health of new normal branches and root growths. |
| `RootHealth` | int | 400 | 200 | Max health of the root. |
| `HealthRegenPerBranch` | float | 0.00025 | — | Regeneration per connected normal branch, **per tick** (§10.7). |
| `MaxBranchHealthRegenDistance` | int | 30 | — | Depth at which regeneration reaches 0. |
| `RootColor` | colour | 255,255,255,255 | 255,150,150,255 | Tint of the root and root growths. |
| `PowerConsumptionMin` | float | 300 | 100 | Drain at the end of a drain cycle (kW). |
| `PowerConsumptionMax` | float | 3000 | 750 | Drain at the start of a cycle (kW). |
| `PowerConsumptionDuration` | float | 10 | 10 | Drain cycle length (s). |
| `PowerRequirement` | float | 250 | 500 | Stored power used per second × anger for fast growth (§10.8). |
| `MaxAnger` | float | 5 | 5 | Upper anger clamp. |
| `MaxPowerCapacity` | float | 10000 | 10000 | See §10.8 (acts as a floor, not a cap). |
| `AttackItemPrefab` | identifier | empty | `ballastfloratoxins` | Item spawned as toxins (§12). |
| `ExplosionResistance` | float | 0.8 | 0.8 | Explosion damage reduction before breakthrough. |
| `FireVulnerability` | float | 5 | 10 | Damage per second from each fire in range (§10.4). |
| `SubmergedWaterResistance` | float | 0.5 | 0.5 | Fire damage reduction under water (§10.1). |
| `BranchDepth` | float | 0.8 | 0.8 | Sprite depth of non-root-growth branches. |
| `BurstSound` | string | empty | `ArmorBreak` | Damage-sound type of bursts (§17.2). |
| `AvailablePower` | float | 0 | — | Stored power (runtime; see §10.8 for the setter quirk). |
| `Anger` | float | 1 | — | Runtime anger, clamped to [1, `MaxAnger`] on every set. |

Values are applied through the property setters: first every property is reset to its
default in declaration order, then the element's attributes in document order. Because
of the `AvailablePower` setter (§10.8), resetting it after `MaxPowerCapacity` makes it
equal to `MaxPowerCapacity` (10000) from the start.

Client-only attributes: `branchatlas`, `decayatlas` (texture paths; vanilla
`ballastflorabranches.png`, `ballastflorabranches_burned.png`).

### 1.3 Prefab children (case-insensitive names)

| Element | Count (vanilla) | Meaning |
|---|---|---|
| `BranchSprite` | 16 | `type` (tile type name, default `Stem`), `sourcerect`, `origin` (default 0.5,0.5): a region of the branch atlas per tile type. A second entry for the same type makes the original throw when a flora of this prefab is created on a client (the package itself loads); Abyssal keeps the first entry and reports a warning at load. |
| `FlowerSprite` | 3 | Flower variants (sprite elements). The number of these is the **flower variant count** (also counted on a dedicated server, which loads no sprites). |
| `DamagedFlowerSprite` | 3 | Damage overlays per flower variant. |
| `HiddenFlowerSprite` | 3 | Flowers drawn before breakthrough. |
| `LeafSprite` | 2 | Leaf variants; count = **leaf variant count**. |
| `DamagedLeafSprite` | 2 | Damage overlays per leaf variant. |
| `DamageParticle` | 2 | Particle emitters (`particles.md` §3.1) for damage (§17.1). |
| `DeathParticle` | 2 | Emitters for branch removal. |
| `Targets` | 1 | Each child element (any name) is a **target rule**: `tags` (identifier list), `priority` (int, default 0). Several `Targets` elements append. Vanilla, in order: `junctionbox` 100, `battery` 90, `pump` 60, `door` 50. |

Other children are ignored. Vanilla tile type sprites: `Stem` is a 1 × 1 region (the root
and unconnected root growths are effectively invisible as branches); the 15 others are
64 × 64 regions.

---

## 2. State

### 2.1 Per flora

Properties of §1.2; offset; root hull; prefab; target rules; branch list (order matters:
creation order, removals keep the others' order); the root (none until created); the
**claimed set** (items, insertion order), with two derived sets: **claimed junction
boxes** (power-transfer components of claimed items, `power.md` §7) and **claimed
batteries** (power-container components); the **ignore list** (item → remaining growth
steps, insertion order); drain cycle timer (`PowerConsumptionTimer`, starts 0); timers
defence cooldown, toxins cooldown, fire-check cooldown, self-damage timer, toxins timer,
toxins spawn timer (all start 0); the list of branches vulnerable to fire; the list of
physics bodies; a dead flag; the state machine (current and last state); growth warps
(int, console only).

### 2.2 Per branch

| Field | Initial | Notes |
|---|---|---|
| id | see §7.7 | int |
| position | — | relative to O |
| rect | §0 | |
| tile type | creation type | §7.5 |
| connected / blocked sides | none | |
| connections | empty | side → neighbour; first entry per side wins; never cleaned up |
| flower / leaf configuration | none (variant −1, rotation 0, scale 1) | `growables.md` §7.6 |
| max health / health | 100 / 100 | health setter clamps to [0, max health] **using the max at that moment** |
| failed growth attempts | 0 | not saved |
| parent branch | none | setting a different non-null parent sets depth := parent depth + 1 |
| depth | 0 | distance from the root in branches |
| root / root-growth flags | false | |
| removed flag | false | |
| disconnected from root | false | |
| current hull | none | §7.4 |
| claimed item | none | (plus a pending claimed id while loading) |
| remove timer | 60 s | counts down while health ≤ 0 (§10.5) |
| spawning-item flag, attack item | false, none | toxins (§12) |
| growth step | 0 | visual (§16.4); not saved |
| pulse | 1, inflating = false, pulse delay U(0, 3) | §16.5 |
| accumulated damage | 0 | for particles, HUD and events |
| damage visualisation timer | 0 | shake (§16.6) |
| health colour **[client]** | transparent | §16.3 |

Every branch construction draws the pulse delay **first**, before anything else about the
branch is decided (§21).

---

## 3. How an infection starts

### 3.1 Sources

Only two paths create a flora in vanilla:

1. **Spore clouds** (level objects with a trigger that has `infectidentifier`;
   `level-objects.md` §5.4): each tick a submarine is inside such a trigger, the trigger
   calls the submarine's infection attempt (§3.2). Vanilla: `ballastfloraspores`
   (commonness 0.5, at most 3 per level; 0 in `coldcaverns`, `outpostlevel`, `endzone`,
   `plateaugarden`) and `ballastfloraspores_aphoticplateau` (0.8 in `theaphoticplateau`,
   5 in `plateaugarden`, at most 20); both: trigger radius 1500, triggered by submarines,
   identifier `ballastflora`, chance 0.05. Sonar shows them (`sonar-level-content.md` §3.5).
2. **Console** `ballastflora infect [identifier]` (§3.4).

No event action, mission or status effect infects. Wrecks, outposts and the like can be
infected only if they are submarine triggerers of a spore trigger (`level-objects.md` §5).

### 3.2 Infection attempt (per submarine) [authority]

1. Clients do nothing. A submarine flagged **immune** does nothing (set by submarine
   encounter missions on their mission submarine, `missions.md`).
2. Per submarine timer (shared by all triggers touching it, not saved, starts 0): if it
   is below 1 s, add dt and stop. Otherwise reset it to 0 and continue. With one trigger
   this rolls on every 62nd call (61 additions of dt reach 1.0166664).
3. Draw `Range(0, 1)` (float); if it is ≥ the chance, stop.
4. Collect the items (global item list order) of this submarine **and the submarines
   connected to it that have the same submarine type** (docked shuttles; a docked outpost
   is not included; `docking-port.md`). If any of them has the
   tag `ballast`, candidates = items with tag `ballast` and a pump component; otherwise
   every item with a pump component. Order: that item list.
5. No candidates → stop. Pick one uniformly (`Range(0, count)` index).
6. Infect only if the picked pump is **on** (active), **has power** (active and voltage
   ≥ min voltage, `pumps-vents-oxygen.md` §3.1), its flow % > 0 (pumping in) and its item
   condition > 0. Otherwise nothing (the attempt is spent).
7. Infect (§3.3) with the trigger's identifier and "one per submarine"; [server] then send
   the pump's state event (`pumps-vents-oxygen.md` §7.1).

### 3.3 Infecting a pump

Inputs: the pump, a prefab identifier, "allow several per submarine" (false from
triggers, true from the console).

1. The pump item's current hull; none → stop.
2. Unless several are allowed: if **any** hull of that hull's submarine already has a
   flora → stop. (Connected subs are separate submarines here.)
3. That hull already has a flora → stop.
4. Prefab not found → log an error, stop.
5. Offset := pump item world position − hull world position.
6. Create the flora in that hull with "first growth" (§4), set it as the hull's flora;
   [server] send a **Spawn** event (§19).

### 3.4 Console

`ballastflora infect [id]`: candidates = items of the main submarine (and connected subs of the same type)
that have a current hull, tag `ballast` and a pump component, whose hull has no flora;
none → error message. Prefab = the given identifier, or the first prefab in the
collection when omitted (unknown id → error). Pick one uniformly (unsynced index) and
infect it with "several allowed" (§3.3), then print a message naming the pump, prefab and
hull. No state requirements on the pump. `ballastflora growthwarp <n>`: every flora's
growth warps := n (§6.2). Both are cheats. `showballastflorasprite` **[client]** toggles
drawing infected item sprites before breakthrough (§16.7). `killmonsters` kills every
flora (§13.3). `explosion` can carry ballast flora damage (`debug-console.md`).

---

## 4. Creation and the root

Creating a flora (infection, a client's Spawn event, or loading — §18.3 — without the
root step):

1. Store prefab, offset and root hull; apply the properties (§1.2) from the prefab element.
2. Load the prefab's children (§1.3): target rules, variant counts, **[client]** sprites
   and emitters.
3. Create the state machine (no state).
4. With "first growth": create the **root** (below).
5. Append the flora to the global flora list.

**Root**: position (0, 0), type Stem, blocked sides Bottom + Left + Right (so it can only
grow upwards), growth step 1 (vine fully grown, flowers not started), max health and
health := `RootHealth` (in that order), root flag, current hull := the root hull (not
looked up), id §7.7, no foliage. Append it to the branch list and create its body (§7.9).
Creating a root when one exists logs an error (and still creates it).

---

## 5. Per-tick update

Runs inside the root hull's update, as its first step (`hull-water.md` §3 step 1,
`game-loop.md` §3.1), on every machine. Order:

1. [authority] If there are no branches: remove the flora (§13.4) and stop.
2. For each branch (list order): visual growth with interval 1 s (§16.4), pulse (§16.5),
   **[client]** health colour (§16.3).
3. Damage bookkeeping: **[client]** §17.1/§15; **[server]** §19.3.
4. Power drain (§9.1) — on every machine.
5. Multiplayer clients stop here.
6. Regeneration (§10.7).
7. State machine update (§6).
8. If broken through: fire check (§10.4).
9. Self damage and withering (§10.5, §10.6).
10. Anger decay: if anger > 1, anger −= dt (setter clamps to ≥ 1).
11. Toxins (§12).
12. If the defence cooldown ≥ 0, subtract dt; same for the toxins cooldown. (They stop
    just below 0.)

Damage from outside (explosions, tools, fires through step 8) can arrive at any point of
the tick through §10.1.

---

## 6. State machine

### 6.1 Mechanics

A state has enter, exit, update and a status: **running**, **terminate** or **return to
last**. The machine keeps the current and the last state.

**Enter a new state S**: last := current; call current's exit (if any); current := none;
call S's enter; current := S. Consequence (reproduce): if S's enter itself enters another
state T, T is entered (enter called, last := none because current was none), but then
the outer step overwrites current with S, so T is **discarded** and last stays none.

**Machine update** (§5 step 7): if there is no current state, enter a new grow-idle state
and stop (no state update that tick). Otherwise update the current state, then read its
status:
- running → nothing;
- return to last, and a last state exists whose own status is running → enter that last
  state again (its enter runs again; the state it replaces becomes "last");
- anything else → enter a new grow-idle state.

### 6.2 Grow-idle state

Holds its own growth timer (starts 0). Status: always running.

**Enter**: for each branch that can grow more (list order): scan for targets from it
(§8.1); stop at the first branch whose scan finds a target to pursue, which enters a
grow-to-target state — discarded by §6.1's rule. Net effect of this enter: only the
immediate claims a scan may make (§8.1 step 4).

**Update**:
- timer > 0: timer −= growth speed (§10.8; this may spend stored power);
- else: **grow** (below), then advance the ignore list (§8.4), then timer := 0 if growth
  warps > 0, else 5.

**Grow** (idle version):
1. Candidates: branches not disconnected, with failed attempts ≤ 8, that can grow more
   (list order). None → stop.
2. Pick one by weight = its depth (`random.md` §3.5; one draw). The root has weight 0; if
   it is the only candidate it is still returned (r = 0 ≤ 0); with other candidates it is
   picked only when the draw gives exactly 0.
3. Pick a random free side of it: the unoccupied sides in the order Top, Left, Bottom,
   Right, one uniform index draw (`Range(0, n)`).
4. Try to grow a branch there (§7.2); the result does not matter.
5. Scan for targets from the **picked parent branch** (not the new branch), §8.1. A found
   target enters a grow-to-target state (properly, since this is not inside an enter).

The steps after "grow" in the update (ignore list, timer reset) still run on the
grow-idle state object even when grow switched the machine to another state.

### 6.3 Grow-to-target state

Created with a target item and a **starter** branch; its target-branch list = [starter].
Its growth timer starts at 0, so it grows on its first update. Enter: nothing. Status:
terminate when finished, else running. Update as §6.2 with this grow:

1. If any target branch is removed: add the target to the ignore list with 10 steps (if
   not already there), finish.
2. If the target item is gone (removed): finish.
3. For each branch of a copy of the target-branch list (in order):
   1. skip if its failed attempts > 8, it is disconnected, or it cannot grow more;
   2. side := the side facing the target: d = (branch position + O world) − target world
      position; if |dx| > |dy| (each truncated to an integer first) → Left when dx > 0,
      else Right; otherwise Bottom when dy > 0, else Top;
   3. skip if that side is occupied;
   4. try to grow there (§7.2); remember any success; append the new branch (root growths
      are not included) to the target-branch list;
   5. if the new branch contains the target (§8.3): claim the target with it (§8.2),
      finish, stop.
4. If no attempt succeeded: add the target to the ignore list with 1 step (if not there),
   finish.

When finished, the machine (§6.1) enters a fresh grow-idle state, whose enter runs the
scan of §6.2.

### 6.4 Defence state

§11.

---

## 7. Growth

### 7.1 Overview

Normal branches grow one cell at a time from an existing branch, in grow-idle (random
direction, deeper branches preferred) or grow-to-target (towards the target) state. Every
successful growth may add root growths. Growth never crosses walls and never leaves the
flora's submarine, but it does cross hull boundaries and doors (§7.3).

### 7.2 Growing one branch

Inputs: parent branch, side, "root growth" flag, optional forced position. Result:
success and the new branch.

1. Unless root growth: if the side is occupied on the parent → fail (no side changes).
2. Position := forced position, or the parent's position + 32 in the side's direction
   (Top = +y). Rect from it (§0).
3. **Collision** (§7.3): if it collides → the side becomes blocked on the parent (a no-op
   for root growths, whose side is "none"), the parent's failed attempts + 1, fail.
4. **Flower**: draw `Range(0.0, 1.0)` (double); if `FlowerProbability` > it → a random
   flower configuration with the flower variant count, scale range [0.5, 1), rotation
   [0, 360) (`growables.md` §7.6, three draws). **Leaf**: same with `LeafProbability` and
   the leaf variant count.
5. Create the branch (pulse draw first, §2.2): parent branch = the parent (depth = parent
   depth + 1), type CrossJunction, the configurations, the rect, id (§7.7), max health and
   health := `BranchHealth` (in that order), root-growth flag.
6. Current hull := hull lookup (`hull-water.md` §4.3 `FindHull`) at the branch's world
   position with the root hull as the guess. No hull, or a hull of another submarine →
   (unless root growth) the side becomes blocked on the parent; failed attempts + 1;
   fail. The created branch is dropped (its draws are spent).
7. Link it (§7.4) with the parent given.
8. Append to the branch list.
9. Success hooks (§7.8).
10. If growth warps > 0, decrement.
11. Root growth top-up (§7.6).
12. [server] Send **BranchCreate** (new branch, parent) — after the events of any root
    growths created in step 11.
13. Success.

### 7.3 Collision test

The rect collides if:
- (only for normal branches) an existing branch's rect **contains** it entirely — for
  same-size rects this means the same cell; or
- any of its four edges, as a ray segment in hidden space (rect moved by the root hull's
  hidden position + offset, truncated to integers), hits a body (`repair-tool.md` §5.1
  without "inside", §5.3 filter, ignore sensors) with mask Wall | Character | Item |
  Level whose user data is a **structure** or a **submarine** and whose fixture collides
  with items.

So walls stop growth; characters, items (including **doors**, closed or not), platforms
and other branches' bodies do not. Ray picking ignores fixtures that are exactly of the
Item category and platforms (mask lacks Platform). A wall entirely inside the 32 × 32
square is not crossed by the edges and does not block (derived).

### 7.4 Linking a branch to its neighbours

For every branch in the list (list order) — the new branch itself is **not** yet in the
list when growing or receiving, but **is** when linking after load (§18.4):
1. d = new position − other position. Skip unless |dx| ≤ 32 and |dy| ≤ 32 and at least
   one of |dx|, |dy| is 0, where |dx|, |dy| are truncated to integers first (so a root
   growth less than 1 px off an axis counts as aligned).
2. c := the other's side facing the new branch: if |dx| > |dy| then Right when dx > 0,
   else Left; otherwise Top when dy > 0, else Bottom (a zero offset gives Bottom).
   o := opposite of c (the new branch's side facing the other).
3. Only when a parent was given:
   - the other has c **blocked** → new branch gets o blocked; **skip to the next branch**
     (no connection is recorded);
   - else if the other is not the parent → other gets c blocked, new gets o blocked;
   - else → other gets c connected, new gets o connected.
4. Record connections where absent: new[o] := other, other[c] := new.

With the self-pair at load (d = 0): c = Bottom, o = Top, so a loaded branch's Top
connection slot (and Bottom, if still free) points to **itself** unless an earlier branch
filled it. Reproduce (affects which neighbours §13.1 frees, and costs extra anger).

### 7.5 Tile types

After every successful growth (§7.8), every branch's type is recomputed: a branch whose
type is Stem keeps it forever; any other takes the value of its **connected** set
(`growables.md` §7.5; connected none = 0 = Stem). New branches start as CrossJunction and
become a Stump towards their parent. Root growths usually have no connections and
therefore turn into **Stem** at the first recompute (invisible branch sprite, flowers and
leaves still drawn); one that lies on an axis with the root becomes a stump.

### 7.6 Root growths

After a successful growth (§7.2 step 11), while the root exists:
- desired = clamp(⌊(number of non-root-growth branches with health > 0, root included) ÷
  20⌋, 3, 30);
- if the number of root growths < desired: draw radius = max(root growths, 1) ×
  `Range(3, 5)` (float), then a random vector of that length (`Range(0, 2π)` angle,
  `random.md` §3.3), and try to grow from the root with "root growth" and that forced
  position. A success recurses (its own step 11), so the count is topped up until the
  desired number is reached or an attempt fails.

Root growths skip the occupied-side test and the same-cell test, do not block sides of
the root on failure, but **do** add to the root's failed attempts (a root with more than
8 is no longer used by grow-to-target, §6.3). While the root has health > 0, damage to a
root growth only starts its shake (§10.1). They are drawn at depth 0.2 (§16.2).
After a removal (§13.1) one surplus root growth (the **last** in the list) is removed per
removal call.

### 7.7 Branch ids

New id = (highest id among current branches, 0 if none) + 1. Ids are reused after the
highest-id branch is removed. The first root gets 1.

### 7.8 Success hooks and breakthrough

1. If not yet broken through:
   - if the branch count (all kinds) > `BreakthroughPoint` → **break through**: set the
     flag, enable every branch body; **[client]** shrapnel at every branch (§17.1) and the
     burst sound at O with damage value `BreakthroughPoint` (§17.2);
   - **[client]** if the new branch has a flower: shrapnel at it, its growth step := 2
     (fully grown at once), burst sound at it with damage value 1.
   (Both run in the same call when this growth causes the breakthrough.)
2. Create the new branch's body (§7.9).
3. Recompute all tile types (§7.5).

### 7.9 Branch bodies

Every branch has a static rectangle body (the hit box for tools and debug draw): size
32 × 32 (the root 96 × 96), density 1.5, at the branch's hidden position (root hull
hidden position + offset + position), category RepairableWall colliding only with
RepairableWall, user data = the branch, **enabled only after breakthrough** (§7.8 enables
existing ones). Removed with the branch (§13.1).

---

## 8. Targets and claims

### 8.1 Scanning from a branch

1. Branch world position W = O (world) + p.
2. For each item in the global item list (creation order):
   1. skip if its submarine differs from the root hull's, or its world distance to W >
      `Sight` (squared compare);
   2. skip if claimed or in the ignore list;
   3. priority := the first target rule (rule order) whose priority > the best priority so
      far and whose tags include one of the item's tags; none → skip;
   4. visibility: two rays (`ai-pathfinding.md` §6.4 step 3 `CheckVisibility` filter:
      level, wall and repairable-wall fixtures; sensors, platforms, stairs, disabled wall
      sections, branches, hull fixtures ignored), in hidden space with h = (16, 16):
      from item position − h to branch position − h, and from item position + h to
      branch position + h (branch position = root hull position + offset + p). A ray whose
      first hit is a submarine body, a structure or an item other than this one (in
      practice a closed door) blocks → skip;
   5. best priority := priority, best item := this item.
   So the result is the first visible item of the highest priority.
3. No best item → nothing.
4. If an existing branch (health > 0, not a root growth; list order) contains the best item
   (§8.3): claim it with that branch (§8.2) and report nothing.
5. Otherwise report the item: the caller enters a grow-to-target state with this branch
   as starter.

### 8.2 Claiming an item

Set the item's **infector** := the branch (may be none when loading); add its
power-transfer component (if any) to the claimed junction boxes and its power-container
component (if any) to the claimed batteries; add the item to the claimed set; the branch's
claimed item := the item. [server] Unless loading, send **Infect** (yes, item, branch).

### 8.3 "Contains"

The branch rect moved by O's world position (truncated to integers) overlaps the item's
world rect, strictly (touching edges do not count).

### 8.4 Ignore list

Advanced once per growth step of any grow state (§6.2): every entry whose value ≤ 0 is
removed, the others decrement. An entry of value v therefore hides the item from v + 1
scans' worth of growth steps. Added by: claim removal (10, §13.2), a removed pursuit
branch (10) and a failed pursuit (1). Not saved.

### 8.5 Releasing a claim

§13.2.

---

## 9. Effects of claims

### 9.1 Power drain (every machine, every tick)

1. Cycle timer += dt; if > `PowerConsumptionDuration`, reset to 0.
2. Drain c := lerp(`PowerConsumptionMax`, `PowerConsumptionMin`, timer ÷ duration): a
   spike that falls linearly over the cycle. Per-tick amount a := c × dt.
3. For each claimed junction box (set order): if its extra load > max(min, max) (someone
   else set more) skip; else extra load := c (`power.md` §7.2: the box adds it to its draw
   and lets it decay only after 1 s without a set, so the flora keeps it applied); then
   stored power += a if the box's current consumption (negated) > a, else += that
   negated consumption × dt (no effect in practice, §10.8).
4. For each claimed battery: b := min(its max output, a × 0.1); if its charge > b: charge
   −= b, stored power += b.

### 9.2 Infected sprites [client]

Items whose prefab has `<InfectedSprite>` / `<DamagedInfectedSprite>` (vanilla:
`junctionbox`, `powerdistributor`, `pump`, `smallpump`, the H&H pumps) draw them while
they have an infector whose flora has broken through (or the debug toggle is on): only
static, non-resizable items, after the active sprite, at depth − 0.001 (colour = the
item's colour) and − 0.002 (colour = the infector's health colour), same position,
rotation, scale and flips (`item-sprites.md` §1 row 3).

### 9.3 Interaction

Claiming does not block players from using the item. Crew AI avoids claimed items (§14).
Claimed pumps and doors are used by the defence (§11).

---

## 10. Health and damage

### 10.1 The damage routine

Inputs: branch, amount, attack type (Fire, Explosives, Other, CutFromRoot), attacker
(optional character). "External" = Fire or Explosives.

1. External → the branch's damage visualisation timer := 1 (shake, §16.6).
2. If the branch is a root growth and the root exists with health > 0 → stop.
3. External → accumulated damage += amount; anger += amount × 0.001 (the **unmodified**
   amount).
4. Multiplayer client → stop. Server: Other/CutFromRoot → accumulated damage += amount.
5. Attacker given and toxins cooldown ≤ 0 → toxins timer := 25, toxins cooldown := 60
   (§12).
6. Fire only: with an attacker, amount × (1 + the attacker's `BallastFloraDamageMultiplier`
   stat; vanilla talent `pyromaniac` +0.5); if the branch is **in water**, amount × (1 −
   `SubmergedWaterResistance`); then the defence check (§11.1).
7. Positive amounts are limited to the branch's health; negative ones to (health − max).
8. Health −= amount.
9. [server] Karma (§20).
10. If health ≤ 0 and the type is not CutFromRoot → remove the branch (§13.1); if it was
    the root, also kill the flora (§13.3) (a second kill after the one inside removal).

**In water**: the branch has a current hull, the **root hull's** water volume > 0, and the
branch's hidden-space y (root hull position + offset + p) is below the surface of its
**own** current hull (`hull-water.md` §2.5). (Mixed rule; reproduce.)

### 10.2 Explosions

`attacks-and-explosions.md` §9.7: for every hull's flora (hull list order), each branch
(snapshot iteration) strictly within range takes ballast flora damage × falloff × cover
multiplier × (1 if broken through, else 1 − `ExplosionResistance`) as Explosives with the
explosion's attacker. Runs on all machines; clients stop at §10.1 step 4. Vanilla
`ballastfloradamage` ranges from 20 (some materials) through 50 (welding fuel tank,
incendium grenade-type items), 100 (frag grenade, UEX), 150 (depth charge) up to 1000
(reactor meltdown, nuclear shells, H&H large torpedoes).

### 10.3 Repair tools and flamers

A repair tool whose `firedamage` > 0 lets its ray hit branch bodies (`repair-tool.md`
§5.3, §7.5); each hit body's branch takes `firedamage` × dt as **Fire** with the user as
attacker. With "repair multiple" the ray passes through every branch body on its way
(a branch hit does not count as a hit type that stops the ray). Bodies exist only after
breakthrough (§7.9). Vanilla: `weldingtool` 10, `plasmacutter` 10, `flamer` 25 (usable in
air only), `flamerunique` 20, `ancientweapon` 30. Tools with `firedamage` 0 pass through
branches. Melee weapons, projectiles and handheld guns have no ballast flora damage
(only explosions they cause, §10.2).

### 10.4 Fires

Only after breakthrough. Every 10 s (the first check right after breakthrough, then the
cooldown is 10 s of ticks): rebuild the list of fire-vulnerable branches: for each
branch with a current hull (list order), for each **real** fire of that hull (list order)
whose damage-range box contains the branch's world position (`fire.md` §9.1 step 1 with
the fire's damage range R = min(√w × 10, 250); the vertical bound reaches the hull top):
add the branch — once **per fire**, so two fires burn it twice. Every tick, each listed
branch that is not removed takes `FireVulnerability` × dt as Fire with no attacker. The
list is stale for up to 10 s (a branch keeps burning after the fire is out, and new
fires are noticed late). Fake fires never count. Bots do not extinguish fires in hulls
touched by a flora (§14), so fires keep burning it.

### 10.5 Withering (cut from the root) and dead branches

Each tick (§5 step 9), for each branch (list order):
1. Non-root branch whose parent is none, disconnected, or at health ≤ 0: damage
   s² × dt as CutFromRoot, s = lerp(5, 0.1, parent health ÷ parent max) (parent ratio 0
   when there is no parent). So 25/s under a dead or missing parent, 0.01/s under a
   healthy disconnected one.
2. Health ≤ 0: release its claim (§13.2); remove timer −= dt; ≤ 0 → mark for removal.
After the loop the marked branches are removed (§13.1). CutFromRoot never removes
directly, so a withered branch stays at 0 health for 60 s before removal, and its
children wither in turn.

### 10.6 Self-destruction before breakthrough

Each tick, when the self-damage timer ≤ 0 (every 61 ticks: it is set to 1 and lowered by
dt at the end of every tick's step 9): if not broken through and **no** branch can grow
more, every branch (snapshot iteration) takes `Range(1, m)` (float, m = `RootHealth` for
the root, `BranchHealth` otherwise) as Other with no attacker. Then the timer := 1. A
boxed-in flora therefore kills itself within seconds.

### 10.7 Regeneration [authority]

If the root exists and `HealthRegenPerBranch` > 0: h := (number of normal branches that
are connected) × `HealthRegenPerBranch` (per tick, not scaled by dt). For each branch
(list order) that is connected and whose health ≤ 90 % of max: amount = (D − depth) ÷ D ×
h with D = `MaxBranchHealthRegenDistance`; if > 0: health += amount (clamped) and
accumulated damage −= the gained health. The root (depth 0) gets the full amount; depth
≥ D nothing; healing stops just above 90 %.

### 10.8 Anger and growth speed

- Anger: + damage × 0.001 per external hit (§10.1 step 3), + 0.01 per removal call
  (§13.1, including repeated calls on removed branches), − 1 per second (§5 step 10);
  always clamped to [1, `MaxAnger`].
- Growth speed (per grow-state update while the timer > 0): load := `PowerRequirement` ×
  anger × dt. If stored power > load: stored power −= load and the timer falls by anger ×
  2 × dt; otherwise by dt.
- **Stored power setter**: any assignment stores max(value, `MaxPowerCapacity`), so it
  never falls below `MaxPowerCapacity` (10000) and the fast branch is always taken unless
  load ≥ 10000 or a mod sets `MaxPowerCapacity` ≤ 0. Reproduce: in vanilla, growth always
  runs at anger × 2 and the junction-box/battery "income" (§9.1) changes nothing for the
  plant (the drain on the submarine is real).
- Result: one growth step per 5 ÷ (2 × anger) s (anger 1: 152 ticks; §24.3).

---

## 11. Defence state (pumps and doors)

### 11.1 Entry

In §10.1 step 6 (Fire only): if the defence cooldown ≤ 0: if the current state is not a
defence state → enter a defence state (branch = the damaged branch, items = the claimed
set, attacker) and cooldown := 180; else cooldown := 10.

### 11.2 The state

Construction: from the claimed items (set order), every pump component and every door
component. Timer 10 s.

**Enter**:
1. Target pumps: the listed pumps whose item's current hull is the damaged branch's
   current hull; each is driven (below) and **hijacked** (ignores all signals, `pumps-vents-oxygen.md` §3.1; [server] the setter sends the pump's event).
2. If there are no target pumps, or none has power → finished.
3. If the branch has a current hull and the attacker exists and is in that same hull:
   every listed door whose gap links to that hull is closed (state change without network
   origin, `doors.md` §5.1) and **jammed** (`doors.md` §6.3); remember them; "trying to
   drown".

**Drive a pump**: if it has a target level (`pumps-vents-oxygen.md` §3.4) → target level
100; else flow % := 100.

**Update**: drive every target pump; if trying to drown and not yet filled: if the branch's
hull is gone or its water ≥ 95 % → filled, timer += 10 (keep it full 10 s more). Timer −= dt.

**Status**: return to last when finished, when the branch has no current hull, or when
the timer < 0; else running.

**Exit**: un-hijack the target pumps; un-jam the remembered doors (they stay closed).

So: up to 10 s of filling (20 s if the hull filled while the attacker was inside), then
the previous state resumes (§6.1). With no powered claimed pump in that hull the state
ends after one update, so doors are jammed for one tick only. The pump's on/off state is
not changed: a switched-off claimed pump does not fill. Fire sources (no attacker) can
trigger the defence but never jam doors.

---

## 12. Toxins

Per tick (§5 step 11), while the toxins timer > 0.1 (set to 25 s by an attacker's hit,
at most once per 60 s, §10.1 step 5):
1. Toxins spawn timer −= dt. If `AttackItemPrefab` is set and the spawn timer ≤ 0: spawn
   timer := 1, then:
   1. Group the branches that have a current hull, a flower (variant ≥ 0) and are
      connected, by hull (hulls in first-appearance order along the branch list).
   2. For each hull: if none of its group has a live emitter (spawning flag set, or an
      attack item that is not removed): pick one branch of the group uniformly
      (`Range(0, count)`), set its spawning flag, and queue the item at hidden position
      root hull position + offset + p in the root hull's submarine (spawn queue, `game-loop.md` §3.7); when it spawns, the branch's attack item := it and the
      flag clears.
2. Toxins timer −= dt.

Vanilla `ballastfloratoxins`: invisible 2 × 2 item, health 10, loses 1 condition per
second and removes itself when broken (so it lives 10 s), particle emitter `toxins`
(1/s), looping sound `Content/Items/Alien/AlienPump.ogg` range 500, and every tick
applies `acidburn` 0.15 per second to characters within 200 px (`status-effects.md`).
It is flagged dangerous (bots avoid the hull, `ai-human.md` §4.2). The same item is spawned
by the alien gas cloud vent (`GasCloudVent.xml`). A 25-s window thus makes up to three
waves per flowered hull (≈ 0, 11, 22 s, UNVERIFIED timing of spawn and removal).

---

## 13. Removal, death and cleanup

### 13.1 Removing a branch

(Every call, even for an already removed branch:)
1. Anger += 0.01.
2. Remember whether it was already removed; take it out of the branch list; mark removed.
3. Propagate disconnection: repeat until nothing changes: every branch with a parent that
   is removed or disconnected becomes disconnected.
4. For its body (if it still has one; snapshot iteration): remove the body; then for each
   recorded connection (side → neighbour, insertion order; may include itself, §7.4, and
   already removed neighbours): clear the opposite side from the neighbour's blocked and
   connected sets, recompute the neighbour's type; [authority] if the neighbour is not the
   root and its type is Stem or its connected set is empty → remove it (recursively).
5. **[client]** death particles at the branch (§17.1).
6. Multiplayer clients stop here.
7. If root growths > desired (§7.6) → remove the **last** root growth in the list.
8. If it had a claimed item → release the claim (§13.2).
9. If it is the root → kill the flora (§13.3), stop.
10. [server] If it was not already removed and the root hull exists and is not removed →
    send **BranchRemove**.

### 13.2 Releasing a claim

Add the item to the ignore list with 10 (if absent); take it out of the claimed set;
clear its infector; clear it from every branch that claims it; drop its junction-box and
battery entries. [server] If the item and the root hull are not removed → send **Infect**
(no, item).

### 13.3 Killing the flora

Set dead; mark **every** branch disconnected; release every claim (§13.2); call the
current state's exit (pumps un-hijacked, doors un-jammed). [server] Send **Kill** if the
root hull is not removed. The branches then wither (§10.5) at 25/s where the parent is
dead/removed, slowly where the parent is still healthy, and are removed 60 s after
reaching 0 — except the **root**, which never withers. If the root was removed, the
branch list eventually empties and the flora is removed (§5 step 1). If it was killed
while the root lives (`killmonsters`, restoring a lost shuttle), the root and its root
growths (immune while the root lives, §10.1 step 2) stay, branches under a still-healthy
parent wither only slowly, and the flora remains (disconnected, not growing, draining
nothing).

### 13.4 Removing the flora

Kill (§13.3); remove every branch (snapshot); clear the lists; the root hull's flora :=
none; remove leftover bodies (never expected); take it out of the global list; [server]
send **Remove** if the root hull is not removed.

Callers: the empty-list check (§5 step 1); the root hull being removed (unloading);
respawn-shuttle reset (`RespawnManager`, every hull of the shuttle); the client's Remove
event. Kill callers: root destroyed (§10.1), `killmonsters` (all hulls), restoring
purchased lost shuttles in the campaign (all hulls of the linked sub, with walls repaired
and water drained).

### 13.5 Persistence across rounds

Nothing removes a flora at round end; it is saved with its hull (§18) and resumes in the
next round.

---

## 14. Crew AI and hints (hooks)

No objective attacks the flora; bots react indirectly:
- **Report**: a bot's hull scan reports `reportballastflora` (order: hidden, priority
  100, fade 20) when a flora of the bot's submarine has broken through and has more than
  2 living, non-removed branches whose current hull is that hull (`ai-human.md` §5.1 item 3; order table).
- **Fires**: a hull is not a fire-fighting target if it is a root hull or holds a living
  branch of a flora of the bot's submarine (`ai-objectives.md` §3.1).
- **Claimed items** ("claimed by ballast flora" = the item is in the claimed set of the
  flora **rooted in the item's current hull** — an item claimed by a flora rooted in
  another hull is not seen as claimed): not repaired, not operated, no pump
  operation, no battery charging, not loaded into, not used as cleanup container (`ai-objectives.md` §4–§7, §17).
- **Cleanup**: items in a hull that is a root hull are not cleaned up.
- **Toxins** are dangerous items (`ai-human.md` §4.2 safety factor).
- **Hint** **[client]** `onballastflorainfected`: shown when the controlled character's
  hull satisfies the report rule (on a friendly sub), or when a `reportballastflora`
  order targets a hull of a submarine of the controlled character's team.

---

## 15. HUD and status monitor

- **[client]** Root progress bar: each update, if the controlled character's current hull
  is the root's current hull and the root's accumulated damage is > 0 or < −0.1 (being
  damaged or regenerating), request a HUD progress bar keyed to the flora at the root's
  world position with health ÷ max, colours `HealthBarColorLow` → `HealthBarColorHigh`,
  text = the prefab's display name (`character-hud.md` §10.4 row). Skipped for the root of
  a dead flora.
- **Status monitor**: the flora is **not** shown (no minimap layer, no item marker);
  claimed items look as usual there (`status-monitor.md`).
- Debug draw (client, debug drawing on): body squares (root magenta, others cyan), the
  ignore list labels, colours for disconnected/parentless branches, state and target
  labels, damage numbers. Not needed for parity.

---

## 16. Rendering [client]

### 16.1 Pass, visibility

The root hull takes part in the back ("below water") entity pass while it has a flora and
is then **never culled** (always visible). In the hull's back-pass draw, the flora is drawn
first, then the decals (`decals.md` §9.1, `world-rendering.md` §3.2 step 6): inside the
main back-to-front batch, so the flora is distorted by water and lit by the light map like
items. Not drawn in the sub editor.

### 16.2 Per branch (list order)

Base position = root hull **draw** position + offset + p + shake, Y flipped. Depth d =
0.2 for root growths, else `BranchDepth`; flower layer d + 0.01, branch layer d + 0.02,
leaf layer d + 0.03 (larger = further back, `world-rendering.md` §1.3). Colour = `RootColor`
for the root and root growths, else white. Damaged = health < max health.

1. **Branch** (after breakthrough only): if the branch atlas is loaded: the atlas region of
   the branch's tile type at base + growth offset (§16.4), colour, origin = region size ×
   origin, scale `BaseBranchScale` × vine step, depth branch layer. If damaged and the
   decay atlas is loaded: the same region of the decay atlas, colour = health colour,
   depth branch layer − 0.000001.
2. **Flower** (variant ≥ 0; also before breakthrough): sprite = flower sprite of the
   variant after breakthrough, else the hidden flower sprite; scale `BaseFlowerScale` ×
   config scale × flower step, × pulse after breakthrough; rotation = config rotation;
   origin = that sprite's origin; depth flower layer − k₁. If damaged, broken through and a
   damaged flower sprite exists for the variant: it with the health colour, the **flower
   sprite's** origin, depth one step (0.000001) in front.
3. **Leaf** (variant ≥ 0, after breakthrough): leaf sprite, colour, scale `BaseLeafScale`
   × config scale × **flower step**, rotation, depth leaf layer + k₂; if damaged and a
   damaged leaf sprite exists: health colour, one step in front.

Depth counters (per draw call over the flora): k₁ starts at 0.000001 and **decreases** by
0.000001 after each flower (so later flowers go further back); k₂ starts at 0.000001 and
increases after each leaf. When k₂ exceeds 0.01, k₁ (not k₂) is reset to 0.000001; the
flower reset test never fires. Reproduce.

A variant without a sprite (fewer hidden/flower/leaf sprites than variants) or a tile type
without a branch sprite makes the original fail; Abyssal skips that sprite and warns once.

Vanilla sizes: branch 64 × 0.5 = 32 px; flower 128 × 0.5 × [0.5, 1) × pulse ≤ 1.25 → 32–80
px; leaf 256 × 0.5 × [0.5, 1) → 64–128 px.

### 16.3 Health colour

Each tick, if health < max: target = white × (1 − health ÷ max) (all four channels,
premultiplied fade); health colour := lerp(health colour, target, 0.05) per channel.
Starts transparent; stays at its last value once health is full again. Used by the decay
atlas, damaged overlays and the infected-item overlay (§9.2).

### 16.4 Visual growth

`growables.md` §14.3 with growth interval 1 s (so the vine is full after 1 s and flowers
after 2 s) and no decay. New and loaded branches start at step 0 (the root at 1; flowered
branches before breakthrough jump to 2, §7.8). Dedicated servers run it too (harmless).

### 16.5 Pulse

Each tick for connected branches: while the pulse delay > 0, lower it and stop.
Inflating: pulse += `PulseInflateSpeed` × dt; above 1.25 → deflating. Deflating: pulse −=
`PulseDeflateSpeed` × dt; below 1 → inflating and pulse delay := `PulseDelay`. (The first
deflate step happens at once, so the first pulse starts after the random initial delay +
`PulseDelay`.) Only flowers after breakthrough use it.

### 16.6 Shake

While a branch's damage visualisation timer > 0: timer −= dt; shake = (P(t₁, t₂) − 0.5,
P(t₂, t₁) − 0.5) × 10 × timer, with t₁ = total time × 0.2 + x ÷ 100, t₂ = total time × 0.5
+ y ÷ 100 (x, y = branch position) and P the game's Perlin noise (`perlin-noise.md`).
When the timer runs out the last shake stays (tiny).

### 16.7 Infected items

§9.2.

---

## 17. Particles and sounds [client]

### 17.1 Particles

- **Damage**: each tick, for every branch (the root of a dead flora is skipped entirely,
  including the reset below) with accumulated damage > 0: each damage emitter emits at the branch's world position with
  the accumulated damage **as the time step** (so `particlespersecond` × damage
  particles, `particles.md` §3.2; emitter timers are shared by all branches); then the
  accumulated damage := 0 (every visited branch, every tick, whatever its value). Vanilla: `whitegoosplash` 2 per
  damage point, `mudrapeggbrownchunks` 5 per damage point.
- **Death**: on every removal call, each death emitter emits once with time step 1 at the
  branch (vanilla bursts: 3 `whitegoosplash`, 10 `mudrapeggbrownchunks`).
- **Shrapnel**: `Range(16, 32)` (integer, 16–31) particles `shrapnel` at the point, each
  with velocity = random vector of length `Range(0, 250)` and rotation `Range(0, 360)`
  (draw order: length, angle, rotation), direct creation (`particles.md` §3.3). At every
  branch on breakthrough and at each flowered branch grown before breakthrough.
- Toxins: the toxin item's own emitter (§12). Spores: level object emitters.

In single player the damage-particle accumulation sees only external damage (§10.1
steps 3–4), so withering and stuck self-damage make no particles; on multiplayer clients
the accumulated damage comes from BranchDamage events (§19.2) — any type.

### 17.2 Sounds

- **Burst**: damage-sound selection (`world-audio.md` §2.3) with type `BurstSound`
  (`ArmorBreak`, 4 variants, no damage range) and range 800: damage value 1 at a flowered
  branch grown before breakthrough; `BreakthroughPoint` (32) at O on breakthrough.
- **Toxins**: the toxin item's looping `AlienPump.ogg` (item sound, range 500).
- No sound for branch damage, death, power drain or the defence. Pumps and doors make
  their own sounds when driven (`pumps-vents-oxygen.md`, `doors.md`).

---

## 18. Saving and loading

### 18.1 Where

Inside the root hull's `<Hull>` element of the submarine file (sub files and campaign
saves alike, `submarine-format.md` §3.4 step 5): after the hull's linked entities,
`originalambientlight`, `backgroundsections` and the `decal` children, before the hull's
properties are serialised — one `<BallastFloraBehavior>` child.

### 18.2 Written element

Value text paths X/S: `save-format.md` §4.3.

1. Element `BallastFloraBehavior`; attributes `identifier` (prefab id), `offset` (S vector),
   then the properties of §1.2 in declaration order, each **only when it differs from its
   default** (S text: floats "G", bools `True`/`False`, colour `r,g,b,a`, ints,
   identifiers/strings as is). Vanilla writes `BaseBranchScale`, `BaseFlowerScale`,
   `Sight`, `BranchHealth`, `RootHealth`, `RootColor`, `PowerConsumptionMin`,
   `PowerConsumptionMax`, `PowerRequirement`, `AttackItemPrefab`, `FireVulnerability`,
   `BurstSound`, `AvailablePower` (10000), plus `HasBrokenThrough` and `Anger` when not
   at their defaults.
2. One `<Branch>` per branch, list order: children `<FlowerConfig>` and `<LeafConfig>`
   (`variant` X int, `rotation` X float degrees, `scale` X float); attributes `pos` (S
   vector), `ID` (X int), `isroot`, `isrootgrowth` (X bools), `health`, `maxhealth` (S
   floats), `sides`, `blockedsides`, `tile` (X ints: side sets and type values), then
   `claimed` (X int, the claimed item's id) if it has a claimed item, then `parentbranch`
   (X int, parent id) if it has a parent that is not removed.
3. One `<ClaimedTarget id="<item id>" branchId="<infector id>">` per claimed item (set
   order); an item without infector is skipped with an error.

Not saved: failed attempts, growth step, pulse, remove timer, disconnection, current
hull, timers, cooldowns, the state machine, the ignore list, the drain cycle timer,
growth warps.

### 18.3 Loading (inside hull loading)

On a hull child named `ballastflorabehavior` (any case): prefab by `identifier`; unknown →
the element is ignored (the original drops it on the next save; Abyssal keeps the raw
element and writes it back unchanged, AGENTS.md §5.1). Otherwise create the flora
without first growth and offset 0 (§4), set it as the hull's flora, then:

1. Reset all properties to defaults and apply the element's attributes (§1.2) — the
   prefab's values are therefore only those saved; offset := `offset` (default 0,0).
2. Children (names ignoring case) in order:
   - `Branch`: position `pos` (default 0,0), `isroot`, `isrootgrowth` (default false), `ID`,
     `health`, `maxhealth`, `sides`, `blockedsides` (default 0 when missing), `claimed`,
     `parentbranch` (default −1), `tile` (default 0 = Stem). Foliage: legacy integer
     attributes `flowerconfig` **and** `leafconfig` → decode (`growables.md` §19.2 step 1),
     else the `FlowerConfig` / `LeafConfig` children (missing → none). Create the branch
     (pulse draw) with no parent; set id, then **health, then max health** — so a saved
     health above 100 is clamped to 100 by the initial max (a full root of 200 loads as
     100 / 200; reproduce); then sides, blocked sides, flags. A root-flagged branch
     becomes the root (the last one wins). `claimed` > −1 → pending claimed id :=
     remapped id (`submarine-format.md` §4.2). Append.
   - `ClaimedTarget`: raw `id` > 0 → remember (remapped id, `branchId`).
3. Parents: for each loaded branch with `parentbranch` > −1 (load order): the branch with
   that id in the list (first match) becomes its parent (depth = parent depth + 1;
   parents load before children because the list is in creation order); not found → a
   warning.
4. No root → every branch disconnected; else propagate disconnection (§13.1 step 3).

### 18.4 After the map is loaded

From the hull's post-load step (`submarine-format.md` §6): for each remembered claimed
target (load order): the entity with that id is an item → claim it (§8.2, loading, with the
branch of that id or none); else log an error. Then for each branch (list order): current
hull := lookup (§7.2 step 6); pending claimed id → its item becomes the branch's claimed
item (missing → error); link it (§7.4) **without parent** (no side changes; the self-pair
quirk); create its body (enabled per `HasBrokenThrough`).

### 18.5 Round trip

Abyssal writes exactly the element above, keeps unknown attributes and children of
`BallastFloraBehavior`, `Branch`, `FlowerConfig`, `LeafConfig`, `ClaimedTarget`, and
preserves the original's load quirks (root health clamp, self links) on load, since
saves from the original rely on them.

---

## 19. Network [multiplayer]

### 19.1 Framing

All flora events are **hull** entity events of the root hull (`hull-water.md` §12):
hull event type as a ranged integer 0…3 (value 3 = ballast flora), then a byte header,
the payload, then the flora's drain cycle timer (32-bit float) — always last. Payloads
are written when the event is **sent**, from the state at that moment. Bit conventions
for ranged values: `inventory.md` §13, `decals.md` §10.2; entity-event queueing,
deduplication of identical unsent events and the mid-round replay of unique events: the
networking spec.

| Header | Value | Payload |
|---|---|---|
| Spawn | 0 | prefab identifier (string), offset x, offset y (floats) |
| Kill | 1 | — |
| BranchCreate | 2 | parent id (i32), branch id (i32), root-growth (bool), tile type (ranged 0…15), connected sides (ranged 0…15), flower config, leaf config, max health (u16), x ÷ 32 and y ÷ 32 truncated (i32 each), the parent's **index** in the server's branch list (i32, −1 if none or not found) |
| BranchRemove | 3 | branch id (i32) |
| BranchDamage | 4 | branch id (i32), health (float) |
| Infect | 5 | item id (u16), infect (bool), then if infect: infector branch id (i32, −1 if none) |
| Remove | 6 | — |

Foliage config on the wire: variant (ranged −1…15), rotation clamped to [0, 360] as a
ranged float of 8 bits, scale as a ranged float [0, 2] of 8 bits.

### 19.2 Client handling

- Spawn: create the flora with first growth (root id 1) at the offset; drain timer from
  the trailer.
- BranchCreate: build the branch (pulse draw) at (x × 32, y × 32) — root growths lose their
  sub-cell position, and with them all that grows from them — with id, root-growth flag, type, connected sides, configurations,
  max health; health stays at the constructor's 100 (not set). Parent link by the
  **index** into the client's own list; the `parent id` field only feeds the linking step
  (§7.4; unknown → warning, linked without parent). Append and run the success hooks
  (§7.8: breakthrough is decided locally by count, shrapnel and burst sounds).
- BranchRemove: remove the branch with that id (§13.1, client form); unknown → warning.
- BranchDamage: set health (clamped to max); unknown → warning.
- Infect yes: claim (branch by id or none); no: release; unknown item → warning.
- Kill / Remove: §13.3 / §13.4.
- Then drain timer := the trailer.
Clients run §5 steps 1–4 only: visual growth, pulse, damage particles/HUD, power drain
(with the synced timer). The server decides everything else.

### 19.3 Server damage events

Once per second (a 1-s timer in §5 step 3): for branches in list order whose accumulated
damage magnitude > 1: send BranchDamage, reset its accumulated damage; stop after the 11th
event of that pass. Smaller amounts keep accumulating.

### 19.4 Other sync

Pump hijack state rides on the pump's event; door jam state follows doors' own sync
(`doors.md`); spawned toxins are ordinary spawned items.

---

## 20. Karma [server]

Every damage routine call that reaches §10.1 step 9 with an attacker: the attacker's
karma changes by applied damage × `BallastFloraKarmaIncrease` (karma settings; vanilla
presets 0.05 / 0.03 / 0.05), reason "Damaged ballast flora".

---

## 21. Randomness

All draws are on the **unsynced** stream (`random.md` §3.1; client and server draw
independently, which is why the server sends results). Order per operation:

| Operation | Draws, in order |
|---|---|
| Infection attempt | `Range(0f, 1f)`; if below chance and candidates exist: `Range(0, n)` pump index |
| Console infect | `Range(0, n)` pump index |
| Any branch construction | `Range(0f, 3f)` pulse delay (first) |
| Grow-idle grow | weighted pick (1 `NextDouble`, none if no candidate); free side `Range(0, k)`; then the growth attempt |
| Growth attempt (§7.2) | none if it collides; else `Range(0.0, 1.0)` flower roll, [flower: `Range(0, variants)`, `Range(0.5, 1.0)`, `Range(0.0, 360.0)` (doubles)], `Range(0.0, 1.0)` leaf roll, [leaf: same three], pulse delay; then (on success) root growths |
| Root growth | `Range(3f, 5f)`, `Range(0f, 2π)` angle, then a growth attempt |
| Stuck self-damage | `Range(1f, m)` per branch (snapshot order) |
| Toxins | `Range(0, n)` per hull needing an emitter |
| **[client]** shrapnel | `Range(16, 32)`; per particle `Range(0f, 250f)`, angle, `Range(0f, 360f)` |
| **[client]** burst sound | `world-audio.md` §2.3 |
| **[client]** particles | `particles.md` §10 |

The unsynced stream may differ from the original (`random.md` §8), so these sequences
are not a parity requirement; the draw counts and order are kept so seeded Abyssal tests
are stable and single-player behaviour matches in distribution. In single player the
client draws (shrapnel, sounds, particles) interleave with the simulation draws.

---

## 22. Edge cases and quirks (reproduce unless noted)

1. Nested state entry (§6.1): the scan in grow-idle enter never starts a pursuit.
2. Stored power is floored at `MaxPowerCapacity` (§10.8).
3. Loaded health clamp at 100 before max is set (§18.3).
4. Self links after load (§7.4); stale connections (never cleaned) make later removals
   re-visit removed neighbours, each re-removal adding 0.01 anger and possibly trimming a
   root growth.
5. Snapshot iteration in explosions and stuck self-damage: removed branches still take
   damage and can be "removed" again.
6. The root is removed only by damage (§10.1 step 10); kill alone leaves it (§13.3).
7. Fire-vulnerable list duplicates per fire and is stale for 10 s (§10.4).
8. In-water test mixes the root hull's water with the branch hull's surface (§10.1).
9. Regeneration is per tick, not per second (§10.7).
10. Branch growth crosses doors (items) but not walls; the centre must lie in a hull of
    the same submarine (gaps between hulls stop it).
11. "Claimed by ballast flora" for AI looks only at the item's current hull's flora (§14).
12. Defence with no powered claimed pump in the hull lasts one update (§11.2).
13. Client branch health starts at 100 even for max 50 (§19.2), so it is not "damaged"
    until a BranchDamage arrives.
14. Two Kill events can be queued for the root's death (removal + damage routine); the
    second is dropped if the first is still unsent (deduplication).
15. A flora whose submarine is flipped (`FlipX`) is not mirrored (nothing in the flip
    touches it; derived).
16. Zero flower variants with `FlowerProbability` > 0: variant 0 is chosen with no sprite
    (`Range(0, 0)` = 0); Abyssal skips drawing it (§16.2).
17. A branch saved without `health` loads dead and is removed 60 s later.

---

## 23. What Abyssal must reproduce exactly vs. may change

- **Exactly**: every rule above that affects the simulation (growth order, collision,
  linking, ids, targets, damage, timers, the defence, toxins, removal, save format and
  load quirks, network payloads and order), including the quirks of §22 items 1–14 and
  17, and the f32 arithmetic.
- **May change**: the unsynced draw sequences (not their counts/order where tests rely on
  them); debug drawing; crashing on missing sprites (skip instead); keeping an unknown
  flora prefab's element on resave (required by AGENTS.md §5.1).
- **Must not**: make the flora grow at a different rate by "fixing" the stored-power
  setter, or fix the root-health load clamp — saves and online play depend on the same
  behaviour.

---

## 24. Worked examples (install data, 1.15.40.0)

### 24.1 Infection in a spore cloud

Humpback carries two pumps tagged `ballast` (404 in tank hull 566, 405 in tank 574). While
the sub sits in one `ballastfloraspores` trigger (radius 1500), an attempt rolls every 62
ticks (≈ 1.03 s) with chance 0.05: on average 20 rolls ≈ 20.7 s, if the picked pump is on,
powered and pumping in (flow % > 0). A ballast pump that is pumping out or idle cannot be
infected; the roll is still spent.

### 24.2 Root placement (Humpback pump 404)

Hull 566 spans x 1360…2096, y −328…−72 (local), centre (1728, −200). Pump 404 centre
(1705, −280) → offset (−23, −80). The root sits at the pump centre; its body is 96 × 96
(disabled until breakthrough). It can only grow up: the first normal branch is at (0, 32),
i.e. local (1705, −248). Cells up to y = 32 × 6 have their top edge at −280 + 192 + 16 =
−72; a 7th cell's rect would reach −40, crossing the ceiling if the wall's lower face is at
the hull top (UNVERIFIED for this sub's wall geometry; check by growth warp in game).

### 24.3 Growth timing

Growth speed at anger a is 2a × dt per tick (stored power never runs out, §10.8). The
timer falls from 5: anger 1 → 151 decrements (0.033333335 each) to reach ≤ 0, so a growth
every **152** ticks (2.53 s); anger 2 → 77 ticks; anger 5 → 32 ticks (0.53 s).
Timeline after infection: the flora's first update enters grow-idle (scan only), the
second grows the first branch (+3 root growths if their spots are clear: desired = clamp(⌊2 ÷ 20⌋, 3, 30) = 3,
radii max(0,1)×U(3,5) = 3–5 px, then 1×, then 2× → 6–10 px), so the list holds 5. With
every growth succeeding, the k-th normal branch makes the count 4 + k, so breakthrough
(count > 32) comes with the **29th** normal branch at update 2 + 28 × 152 = 4258 (≈ 71 s at
anger 1). Root growths stay at 3 while fewer than 80 non-root-growth branches (root
included) are alive (desired 4 at 80, 5 at 100, … 30 from 600). In practice failures (walls, hull edges) and pursuits make it slower
(UNVERIFIED wall-clock; check with a timer in game).

### 24.4 Power drain on a claimed junction box and battery

Vanilla cycle 10 s: extra load on the box 750 kW at t = 0, 587.5 at 2.5 s, 425 at 5 s,
100 at 10 s, then back to 750. A claimed `battery` (capacity 2000, max output 1000) loses
c × dt × 0.1 per tick: 1.25 per tick at the spike (75 per second), 10 per second at the end,
42.5 per second on average → an unrecharged full battery is empty in ≈ 47 s.

### 24.5 Burning branches (after breakthrough, no regeneration)

Per-tick damage and ticks to kill (f32): welding tool / plasma cutter 0.16666667 →
branch (50) 300 ticks (5 s), root (200) 1200 ticks; flamer 0.4166667 → 120 / 480 ticks;
`flamerunique` 0.33333334 → 151 / 601; `ancientweapon` 0.5 → 100 / 400. With the
`pyromaniac` talent (× 1.5): welder 200 ticks per branch, flamer 80. In water (× 0.5):
welder 601 ticks per branch. Each tool hit also starts toxins (if off cooldown) and
the defence (if off cooldown): claimed powered pumps in that hull fill the tank for 10 s.
A branch the flamer kills is removed at once; its children then wither at 25/s
(0.4166667 per tick, 120 ticks for 50 HP) and vanish 60 s later. Regeneration while the
root burns: with 30 connected normal branches the root heals 0.0075 per tick once ≤ 90 %
(180 HP), against the flamer's 0.4167.

### 24.6 Explosions

Frag grenade (`ballastfloradamage` 100, range 750, `attacks-and-explosions.md` §11 item 2): a
branch 375 px away, no cover:
before breakthrough 100 × 0.5 × 0.19999999 = 9.999999; after 50. Anger + 0.01 or 0.05.
Reactor meltdown (1000, range 750) at 300 px after breakthrough: 600 per branch (no cover) — the
root (200) dies → the flora is killed; each branch adds 0.6 anger, so anger reaches 5 after
seven branches.

### 24.7 Fire

A fire of width w = 100 has damage range R = min(10 × 10, 250) = 100: branches whose
world position is within [left − 100, right + 100] horizontally and between the flame base
and the hull top lose 10 HP per second per such fire (vanilla `firevulnerability` 10), i.e.
a 50-HP branch in 5 s, the root in 20 s; in water (root hull wet, branch below its
surface) half. The list refreshes every 10 s.

### 24.8 Pre-breakthrough self-destruction

If the root's only free side (Top) is blocked by a wall right above the pump and no branch
exists, the root cannot grow more; every 61 ticks it takes `Range(1, 200)` damage (mean
100.5), so it dies within a few seconds and the flora disappears.

---

## 25. Test plan

Hand-written fixtures only (tiny hulls, walls, pumps, junction boxes, a flora prefab
element with made-up sprite rects; no install files). Use a seeded test generator in place
of the unsynced stream.

1. **Content**: prefab file with `BallastFloraBehavior` root, `BallastFloraBehaviors`
   container, `Override`, an invalid element (package error), duplicate `BranchSprite`
   type (reported), defaults vs attributes, `AvailablePower` = `MaxPowerCapacity` after
   load, target rule order and appended `Targets`.
2. **Infection**: timer period 62 calls; immune sub; ballast-tag filter vs all pumps;
   connected sub's pump chosen; pump off / unpowered / pumping out / broken → no flora;
   second infection refused on the same sub but allowed by console; offset = pump − hull.
3. **Root**: id 1, blocked sides, health 200/200, body 96 × 96 disabled.
4. **Growth**: first update enters state only; second grows up; weighted pick with depth
   weights (root alone still picked); free-side draw order; wall collision blocks the side
   and counts failures; door does not block; same-cell refusal; centre outside any hull
   blocks; other-sub hull blocks; draws spent on failure after the collision test.
5. **Linking and types**: parent/non-parent/blocked cases of §7.4; stump towards parent;
   T-sections; root growth turning Stem; integer truncation alignment for a root growth
   at (0.5, 4).
6. **Root growths**: counts 3 → 4 at 80 living branches; radius growth; recursion order
   of BranchCreate events (root growths first); trimming the last root growth on removal.
7. **Breakthrough**: at 33 branches; bodies enabled; flower before breakthrough jumps to
   step 2 (client hook); counts for §24.3.
8. **State machine**: nested-enter discard; grow-to-target success claims and finishes;
   failure adds ignore 1; removed pursuit branch adds ignore 10; return-to-last after the
   defence; terminate → new idle with its enter scan.
9. **Targets**: priority order, first-in-item-list tie, sight radius, door blocking the
   rays, open door not blocking, already-containing branch claims at once, ignore-list
   expiry after v + 1 steps.
10. **Power**: extra load timeline of §24.4 on a fixture junction box; battery drain per
    tick; skip when a higher extra load is set; stored power stays 10000.
11. **Damage**: each type's bookkeeping (§10.1); root-growth immunity; talent multiplier;
    in-water rule with mixed hulls; heal clamp with negative amounts; root death kills.
12. **Explosions** (§24.6), **tools** (§24.5 tick counts), **fires** (duplicates, 10-s
    staleness, fake fires ignored).
13. **Withering**: speeds for parent ratios 0, 0.5, 1; 60-s removal; cascade; root
    survives `killmonsters`.
14. **Stuck flora**: §24.8.
15. **Regeneration**: per-tick amounts by depth; 90 % threshold.
16. **Defence**: pumps in the damaged branch's hull only; target level vs flow; hijack
    ignores signals; door jam only with the attacker in the hull; one-tick defence without
    powered pumps; 95 % fill extends by 10 s; cooldowns 180/10.
17. **Toxins**: 25-s window, 60-s cooldown, one emitter per flowered hull, positions.
18. **Removal**: neighbour freeing via connections, recursive removal of Stem/empty
    neighbours, claims released with ignore 10, Kill/Remove events gated on the hull.
19. **Saving**: write a fixture flora and compare text (attribute order, X/S formats, only
    non-default properties, `parentbranch` only for live parents); load the legacy integer
    foliage; root health clamp on load; self links after load; claimed targets remapped;
    unknown prefab element preserved; round trip byte-identical except the documented
    clamps.
20. **Network**: byte layout of each header against a hand-computed bit stream; client
    application (index-based parent, health 100, quantised root growths); damage event
    throttle (11 per pass, > 1 threshold).
21. **Parity (install, ignored)**: load a campaign save containing a flora from the
    original and re-save it (compare); grow a flora in Humpback with fixed seeds and
    compare branch layouts against a recording from the original (needs the probe of
    §26).

---

## 26. UNVERIFIED (needs the running game)

1. Toxin wave timing (§12): spawn queue latency and the item's removal tick. Check: debug
   console, attack a broken-through flora with a welder, log toxin item creation and
   removal times.
2. Wall-clock time to breakthrough in a real tank (§24.3) and Humpback ceiling height in
   cells (§24.2). Check: `ballastflora infect` in Humpback, `ballastflora growthwarp 40`,
   count branches below the ceiling with debug draw.
3. Whether a mid-round joiner sees an existing flora correctly through the replayed unique
   events (§19.1): join a server with an infected sub mid-round and compare.
4. Visual check of the depth-counter quirk (§16.2) on a large flora (flowers vs leaves
   ordering). Screenshot comparison.

## 27. Decisions for the user

None. (Keeping an unknown prefab's flora element on resave follows AGENTS.md §5.1.)

---

## 28. Cross-spec changes made with this spec

- `attacks-and-explosions.md` §9.7: pointer to §10.2 here; snapshot iteration noted.
- `repair-tool.md` §7.5: pointer to §10.3 here.
- `level-objects.md` §5.4: pointer to §3.2–§3.3 here.
- `pumps-vents-oxygen.md` §10 and the out-of-scope list: pointer; the defence drives only
  the **claimed** pumps in the damaged branch's hull (was "the pumps in its hull").
- `power.md` §11 table: pointer to §9.1 here.
- `item-sprites.md` §1 row 3: pointer; "static, non-resizable items, after breakthrough".
- `hull-water.md` §2.10, §3 step 1, §12: pointers.
- `game-loop.md` §3.1 step 1: pointer.
- `level-resources.md` (ballast flora bullet): pointer.
- `content-packages.md` §2 table: root element names.
- `decals.md` §9.1: a hull with a flora is never culled.
- `submarine-format.md` §3.4 step 5: pointer to §18.
- `fire.md` §9.5: pointer; per-fire duplicates, 10-s refresh, after breakthrough only.
- `world-audio.md` §2.6.2 caller table: pointer.
- `debug-console.md` `ballastflora` row: pointer.
- `ai-objectives.md` §4.1 (first "claimed by ballast flora"): definition pointer.
- `character-hud.md` §10.4 table (flora row): pointer; the bar also shows while the root
  regenerates (accumulated damage < −0.1).
- `map-entity-prefabs.md` (infected sprite row): pointer.

## 29. Ledger notes

- `C/Map/Creatures/BallastFloraBehavior.cs` → studying: "Prefab sprites/emitters/targets,
  shrapnel, damage particles with accumulated damage as dt, root HUD bar, shake, draw
  depths and quirks, client event reading. (spec: docs/specs/ballast-flora.md §1.3,
  §15–§17, §19.2)"
- `V/Map/Creatures/BallastFloraBehavior.cs` → studying: "Variant counting, damage event
  throttle, event payloads, drain timer trailer. (spec: docs/specs/ballast-flora.md §19)"
- `S/Map/Creatures/BallastFloraBehavior.cs` → studying: "Branch state, update order,
  growth/linking/collision, root growths, breakthrough, targets/claims, power drain,
  damage, withering, regeneration, anger, toxins, removal/kill, save/load quirks.
  (spec: docs/specs/ballast-flora.md §2–§13, §18)"
- `S/Map/Creatures/BallastFloraEventData.cs` → studying: "Event kinds (multiplayer).
  (spec: docs/specs/ballast-flora.md §19)"
- `S/Map/Creatures/BallastFloraPrefab.cs` → studying: "Prefab id, display name fallback.
  (spec: docs/specs/ballast-flora.md §1)"
- `S/Map/Creatures/State/*.cs` (machine, interface, grow idle, grow to target, defend with
  pump) → studying: "(spec: docs/specs/ballast-flora.md §6, §11)"
- `S/ContentManagement/ContentFile/BallastFloraFile.cs` → studying: "Generic prefab file,
  singular `BallastFloraBehavior`, plural `BallastFloraBehaviors`, alternative package
  element `MapCreature`, required in core. (spec: docs/specs/ballast-flora.md §1.1)"

## 30. Implementation status (Abyssal, 2026-12-21)

Implemented from this spec only:

- **Content** (`crates/abyssal-content/src/prefabs/ballast_flora.rs`): content types
  `BallastFlora`/`MapCreature`, root names and invalid elements as package errors (§1.1),
  properties with their setters, defaults and save text (§1.2, §18.2), children (§1.3;
  a duplicate `BranchSprite` type is a warning, the first wins), target rules. Infected
  item sprites in `prefabs/item.rs` (`infected_sprite`, `damaged_infected_sprite`).
  `MapPrefabs::ballast_flora`.
- **Simulation** (`crates/abyssal-sim/src/sim/ballast_flora/`): spore attempt (§3.2, as
  `Simulation::attempt_ballast_flora_infection`, called by the spore clouds'
  triggers, `level-objects.md` §5.4), infecting a pump, console infect and growth warp (§3.3–§3.4), root
  (§4), the per-tick update as the first step of the root hull's update (§5;
  `water::update_hulls` became an exclusive system that runs the flora before its hull),
  the state machine with the nested-enter discard (§6), growth with edge-ray collision,
  hull check, linking (incl. truncation and the load self-links), tile types, root
  growths, breakthrough and branch bodies (§7), scans with the two visibility rays,
  claims, ignore list (§8), power drain on junction boxes and batteries (§9.1), the
  damage routine, explosions (`weapons/explosion.rs` step 5), repair tools and flamers
  (`repair_tool/fix.rs`, `pass.rs`: `Owner::FloraBranch`, filtered unless `firedamage` >
  0), fires (10-s list, per-fire duplicates), withering, stuck self-damage, regeneration,
  anger and the stored-power floor (§10), the defence with hijacked pumps and jammed
  doors (§11; `DoorState::jammed` blocks signals, interaction and the open animation like
  a weld), toxins through the spawn-queue stage (§12), removal/kill/remove (§13), AI hooks
  (§14: repair targets and repair priority, operate, pump water, extinguish targets, the
  `reportballastflora` report), the root HUD bar request (§15), visual growth, pulse,
  health colour and shake (§16.3–§16.6), save/load (§18) with unknown attributes and
  children kept and an unknown prefab's element kept verbatim
  (`Simulation::save_ballast_flora`; hull records carry the saved element and the remapped
  item ids, `entities::SavedFlora`). `killmonsters` kills every flora.
- **Client** (`crates/abyssal/src/view/ballast_flora.rs`): branch, decay, flower,
  hidden-flower and leaf sprites with the depths and the depth-counter quirk of §16.2 in
  the main below-water batch, infected item sprites (§9.2), damage/death particles with
  shared emitter timers, shrapnel, the burst sound (`WorldAudio::damage_sound_at`).
  Console `ballastflora infect [id]` / `ballastflora growthwarp <n>` (`view/console.rs`,
  `console-ballastflora-*` strings).

Tests: `abyssal-content` unit tests (§25 item 1); `abyssal-sim/tests/ballast_flora.rs`
(§25 items 2–4, 6–7, 9–15, 19; growth determinism for a seed, the boxed-in root of
§24.8, the explosion example of §24.6, battery drain of §24.4, fires); install test
`tests/ballast_flora_install.rs` (vanilla prefab; Humpback ballast infection running
minutes of growth, breakthrough, claims and drain).

Deviations and gaps:
- Karma (§20) is not done; client hints (§14) are not shown.
- The network (§19) is done since 2026-12-25 (`ballast_flora/net.rs`, `abyssal-net`: `map_watch.rs`,
  `bridge/map.rs`; when what is told and the differences: `net-client-simulation.md`, "The map" §1).
- `showballastflorasprite` exists as `Simulation::toggle_infected_sprites` but has no
  console command (debug-build command).
- The infected-item overlay uses the prefab's sprite colour and depth (the instance's
  loaded colour/depth override is not in the simulation's draw state).
- The submarine writer does not exist yet: `save_ballast_flora` produces the element to
  put after the hull's decals; the round trip is tested on that element.
- Unsynced draws of client effects (shrapnel counts, sounds, particles) use the client's
  own generator instead of the shared unsynced stream (§21 allows it).
- Spore triggers (`level-objects.md` §5.4) are not in the level code yet; the attempt is
  exposed for them.

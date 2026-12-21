# Enemy AI: monsters, latching, swarms and pets (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: the AI that drives every non-human character that does not use the human AI
(monsters, pets, defence bots, guardians): its data (`<ai>`, `<target>`/`<targetpriority>`,
`<latchonto>`, `<swarmbehavior>`, `<petbehavior>`, and the AI fields of limb `<attack>`s),
its states and transitions, how it perceives and scores targets, its memory of targets,
reactions to being attacked, wall-target selection on submarines and entering subs through
doors and holes, attack-limb choice and the whole attack cycle (cooldowns, after-attack
behaviour, straight/sweep/circle approach, ranged aiming) down to the limb attack itself
(hit detection, forces, cooldown timers), eating, escaping and fleeing, idle wander,
patrol, play-dead/hiding, following and protecting, latching onto subs, level walls and
characters, swarming, pets' needs, temporary target-state changes and AI triggers, its
random draws, and its network/save hooks. Path following, waypoints and the steering
primitives are hooks (`ai-pathfinding.md`); the `AITarget` object, the base controller and
the shared tick are hooks (`ai-core.md`); what a hit does to a target is
`attacks-and-explosions.md`.

Related specs: `ai-core.md` (AITarget ranges and decay, base controller, visible hulls,
per-tick order, AI random streams, network/save parts), `ai-pathfinding.md` (indoor and
outdoor steering, `SteeringSeek`/`SteeringWander`/`SteeringAvoid`/`SteeringManual`, path
finder, door access, `Wander`), `ai-human.md` (pet owners' reactions, bots fighting
monsters), `game-loop.md` (§4.2 per-character update, §1.6 coroutines), `random.md`
(§6.2 AI element choice, unsynced stream), `character-params.md` (§2 root attributes,
§3.1 variant `ai` merge, §6–§7 ragdolls and real values), `attacks-and-explosions.md`
(§2 attack data, §3.3 per-dt rule, §5 applying an attack, §6 targets), `physics.md`
(§6.7 submarine body and characters, example D ramming), `ragdoll.md` (§12.1 hull
detection), `animation.md` (§16.8 eating and dragging, flipping), `wall-damage.md` (§3
sections, §6 gaps, §7 holes), `doors.md` (door bodies, broken doors), `hull-water.md`
(gaps, flow target hull), `status-effects.md` (§2.9, §11.6 AI triggers; OnLatched,
OnEating), `conditionals.md` (target and attack conditionals), `character-health.md`
(vitality, attackers), `submarine-format.md` (§3.6 waypoints; Humpback data),
`engine-steering.md`, `sonar.md` (AI target sound ranges of engines and sonar).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

Reference source (paths relative to the reference repo root):

- `S/Characters/AI/EnemyAIController.cs` (everything in §3–§14 unless noted)
- `C/Characters/AI/EnemyAIController.cs` (debug drawing only; no behaviour)
- `S/Characters/AI/LatchOntoAI.cs` (§15)
- `S/Characters/AI/SwarmBehavior.cs` (§16)
- `S/Characters/AI/PetBehavior.cs` (§17)
- `S/Characters/AI/AIController.cs` (escape search, gap steering, hole and disabled-wall
  tests, target setter bookkeeping — the parts the enemy AI relies on)
- `S/Characters/Params/CharacterParams.cs` (`AIParams`, `TargetParams`, `SubParam` reset,
  first-`ai`-element rule)
- `S/Characters/Attack.cs` (AI fields, contexts, target types, attack/cooldown timers)
- `S/Characters/Limb.cs` (`UpdateAttack`, `ExecuteAttack`, cooldown tick)
- `S/Characters/Character.cs` (attack contexts, attackers list, friendliness, facing,
  movement limits, client replay of attacks, creature save/load, `OnAttacked` order,
  sever → re-evaluate attacks)
- `S/Characters/AICharacter.cs` (pet update, AI update gate)
- `S/Characters/Animation/FishAnimController.cs` (eating a character to the end → pet)
- `S/Characters/CharacterEventData.cs`, `V/Characters/CharacterNetworking.cs`,
  `C/Characters/CharacterNetworking.cs` (AI state byte, pet bytes, attack and latch events)
- `S/StatusEffects/StatusEffect.cs` (`AITrigger`)
- `S/Map/Structure.cs`, `S/Map/Hull.cs` (wall and hull AI targets), `S/Map/Submarine.cs`
  (`CheckVisibility`), `S/Map/SubmarineBody.cs` (active attack → impact multiplier)
- `S/Events/Missions/MonsterMission.cs` (mission aggression override),
  `S/GameSession/GameModes/CampaignMode.cs` (creature save), `S/Events/*` (swarm creation)
- Install data: `Content/Characters/{Crawler,Mudraptor,Hammerhead,Peanut}/*.xml`, their
  `Ragdolls/*DefaultRagdoll.xml`, `Content/Items/{Door/doors,Command/command,Engine/engine,Tools/tools,Diving/divinggear}.xml`,
  `Content/Map/StructurePrefabs.xml`, `Content/Submarines/Humpback.sub`

---

## 1. Creation and where the AI runs

### 1.1 Which controller

A character gets the enemy AI when it is not a human and its `usehumanai` is false
(`ai-core.md`). Creating one for a human is a hard error in the original (never happens in
content).

### 1.2 Choosing the `ai` element (construction)

1. Collect every direct child of the character's main element named `ai` (case-insensitive),
   with its `commonness` (default 1).
2. None → content error ("no AI element"); the controller is created with plain outdoor
   and indoor steering and nothing else (no states run usefully; `AIParams` — §2.1 — is
   then also missing, see §1.3).
3. One element → that one. Several → weighted pick with a dedicated generator seeded with
   `StringToInt(character seed)` (`random.md` §6.2).
4. For each child of the chosen element in document order: a `chooserandom` child picks
   **one** of its own children uniformly with the same generator (one draw per
   `chooserandom`, only if it has children) and loads it; any other child is loaded
   directly. Loading recognises `latchonto` (§15), `swarm` / `swarmbehavior` (§16) and
   `petbehavior` (§17) by lower-cased name; a later one of the same kind replaces the
   earlier one. Everything else (targets) is ignored here.
5. A character with pet behaviour, or whose `group` is `human`, is put on the
   **FriendlyNPC** team.
6. Attack capabilities are evaluated (§2.6); outdoor steering and indoor (path) steering
   are created — the indoor one told whether the creature can open doors (`canopendoors`)
   and break doors (§2.6) (`ai-pathfinding.md`); the active steering is the outdoor one;
   the state is set to **Idle**.
7. Derived sizes (§2.7). The list of the character's own physics bodies (including severed
   limbs) is captured once, for friendly-fire ray tests.
8. If `playdeadprobability` > 0: decide once whether this creature may play dead
   (`Value()` on the unsynced stream ≤ probability).

### 1.3 Target data comes from the first `ai` element (quirk)

The target list (`AIParams`, §2.1) is built by the character parameters from the **first**
`ai` child only, whatever step 3 chose; latch/swarm/pet behaviour comes from the chosen
element. Vanilla monsters have one `ai` element, so this only matters for mods. If the
character has no `ai` element the first access to `AIParams` reports a content error,
**disables** the controller and uses empty parameters.

`AIParams` belongs to the character instance (each character loads its own parameters), so
the run-time changes of §11 and §17 never leak to other characters.

### 1.4 Where it runs

The decision update (§3) runs inside the character's own update (`game-loop.md` §4.2), on
the authority only (server or single player), only for an enabled AI controller on a
character that is not controlled by a player and not remote-controlled, and only after the
shared character update (so never for dead, unconscious, incapacitated or stunned
characters, which return earlier). Pet needs (§17.4) run before that in the same
character update, also on clients (partly). A static debug switch can turn the whole enemy
AI off, and a static debug "targeting restrictions" setting (ignore player characters /
player subs) exists; both are console tools (§3 step 9).

---

## 2. Data

### 2.1 `<ai>` attributes (`AIParams`)

Read with the property reader (case-insensitive; with case-duplicates the later attribute
wins, `xml-reading.md`).

| Attribute | Default | Meaning (sections) |
|---|---|---|
| `combatstrength` | 1 | How strong others think this creature is; compared for `stronger`/`weaker`/`equal` (§6.1) and by events. |
| `sight` | 1 | Multiplier on targets' sight ranges (§5). |
| `hearing` | 1 | Multiplier on targets' sound ranges (§5). |
| `maxperceptiondistance` | −1 | Hard cap on perception distance; negative = none (§5). |
| `aggressionhurt` | 100 | Memory priority gain per relative damage taken (§10). |
| `aggressiongreed` | 10 | Memory priority gain per relative damage dealt (§8.9). |
| `fleehealththreshold` | 0 | Health % under which the creature flees (§12.4). |
| `attackwhenprovoked` | false | Being hurt turns the attacker's target entries to Attack (§10). |
| `avoidgunfire` | false | Escape briefly when hit from another sub (§10). |
| `damagethreshold` | 0 | Single-hit damage needed for gunfire avoidance and for releasing dragged targets (§10). |
| `avoidtime` | 3 | Seconds of escape after gunfire / after being knocked off a sub (§10, §12). |
| `minfleetime` | 20 | Seconds of fleeing after a hit below the flee threshold (§10). |
| `aggressiveboarding` | false | Prefers getting inside: open doors and holes weigh ×5 (§6.4). |
| `enforceaggressivebehaviorformissions` | true | Monster missions force aggression (§11.4); outposts always perceivable in outpost levels (§6.5). |
| `targetouterwalls` | true | Outer walls may be wall targets when outside (§7). |
| `randomattack` | false | Attack limb chosen by weighted random instead of the priority formula (§8.3). |
| `canopendoors` | false | Creature can use doors (with access) (§3, `ai-pathfinding.md`). |
| `usepathfindingtogetinside` | false | Use path steering near a target sub to get in via doors (§3 step 12). |
| `keepdoorsclosed` | false | Read, not used by the enemy AI in 1.15.40.0. |
| `avoidabyss` | true | Treat the abyss as outside the allowed zone (§13.6). |
| `stayinabyss` | false | Stay between abyss start and end (only when `avoidabyss` is false). |
| `patrolflooded`, `patroldry` | false | Patrol flooded / dry hulls of a friendly sub when idle (§13.2). |
| `idlestandstillinterval` | 0,0 | Wander time between stand-still pauses (min, max) (§13.1). |
| `idlestandstillduration` | 0,0 | Pause length (min, max); pauses only when min > 0. |
| `startaggression`, `maxaggression` | 0, 100 | Circle pattern intensity range (§8.7). |
| `aggressioncumulation` | 0 | Intensity added per circle strike (§8.7). |
| `walltargetingmethod` | Target | Flags `Target`, `Heading`, `Steering`: which rays look for walls (§7.1). |
| `playdeadprobability` | 0 | Chance (decided once) of playing dead inside subs (§13.3). |

Children: `target` and `targetpriority` (both §2.2, in document order; duplicates allowed),
`petbehavior` (its presence makes the character a **pet** for everybody: `IsPet`).

### 2.2 `<target>` attributes (`TargetParams`)

| Attribute | Default | Meaning |
|---|---|---|
| `tag` | "" | Targeting tag (§6.1). |
| `state` | Idle | AI state used for this target (§4). |
| `priority` | 0 | Base priority. |
| `reactdistance` | 0 | Generic distance (Avoid/Aggressive/PassiveAggressive react range; Follow/Protect keep-distance; Observe). 0 = unused. |
| `attackdistance` | 0 | Attack range for Aggressive/PassiveAggressive/Observe; 0 → half the react distance. |
| `timer` | 0 | Generic timer (Observe duration). |
| `ignorecontained` | false | Skip items that are in an inventory/container. |
| `ignoreinside` / `ignoreoutside` | false | Skip while **this creature** is inside / outside a hull. |
| `ignoretargetinside` / `ignoretargetoutside` | false | Skip targets that are in a sub / not in a sub. |
| `ignoreifnotinsamesub` | false | Skip targets not in this creature's sub, or with a different inside/outside status. |
| `ignoreincapacitated` | false | Skip incapacitated characters. |
| `mingroupsize`, `maxgroupsize` | 0, 0 | Use only when the friendly group within `groupradius` is ≥ min (if min > 1) and ≤ max (if max > 0). |
| `groupradius` | 1500 | Radius for the group count (px). |
| `threshold` | 0 | Generic threshold (Protect retaliation, affliction tags, FleeTo health). |
| `thresholdmin`, `thresholdmax` | −1, −1 | FleeTo hysteresis (§6.3). |
| `perceptiondistancemultiplier` | 1 | Divides the distance before perception (§6.5). |
| `maxperceptiondistance` | −1 | Per-target perception cap. |
| `offset` | 0,0 | Follow/Hide offset; its length is added to the react distance. |
| `attackpattern` | Straight | `Straight`, `Sweep`, `Circle` (§8.7). |
| `prioritizesubcenter` | false | Prefer targets near the sub's horizontal centre (§6.6). |
| `sweepdistance`, `sweepstrength`, `sweepspeed` | 0, 10, 1 | Sweep pattern. |
| `circlestartdistance` | 5000 | Circle pattern start distance. |
| `ignoretargetsize` | false | Circle: ignore the target's size. |
| `circlerotationspeed` | 1 | Circle base rotation speed. |
| `dynamiccirclerotationspeed` | false | Circle: speed up instead of closing in when far. |
| `circlerandomrotationfactor` | 0 | Circle: per-cycle random speed spread. |
| `circlestrikedistancemultiplier` | 5 | Circle: strike distance multiplier (< 1 disables the multiplier test). |
| `circlemaxrandomoffset` | 0 | Circle: max random aim offset. |

Child `<conditional>` elements: property conditionals (`conditionals.md`); those not marked
target-self must match the **target**, target-self ones must match **this creature**.

A `target` with `tag="room"` and `ignoretargetinside="true"` is reported as a potential
content error (it can never match; rooms are always inside). Variant merging of `ai`
children by tag: `character-params.md` §3.1.

### 2.3 AI fields of `<attack>` (on ragdoll limbs)

The attack object is `attacks-and-explosions.md` §2; these fields are read there and used
here. Defaults in brackets.

| Field | Meaning |
|---|---|
| `context` [Any] | `Any`, `Water`, `Ground`, `Inside`, `Outside`, `NotDefined` (§8.2). |
| `targettype` [Any] | Flags `Character`, `Structure`, `Item` (§8.2). |
| `targetlimbtype` [None] | Preferred limb type of a character target (§8.8). |
| `hitdetectiontype` [Distance] | `Distance`, `Contact`, `None` (§9.2). |
| `range` [0] / `damagerange` [0] | AI attack range / hit range, px (× range multiplier). |
| `duration` [0.25] | Attack window, s (§9.1). |
| `cooldown` [5], `secondarycooldown` [0], `cooldownrandomfactor` [0] | §9.3. |
| `afterattack` [FallBack], `afterattackdelay` [0], `afterattacksecondary` [FallBack], `afterattacksecondarydelay` [0] | §8.5. |
| `reverse` [false] | Swim backwards while this attack is the attack limb. |
| `retreat` [false] | Steer away from the target while this is the attack limb (§8.6). |
| `snapropeonnewattack` [true] | Snap this limb's rope when switching attacks. |
| `fullspeedafterattack` [false] | Run during the cooldown. |
| `ranged` [false], `minrange` [0], `minpreferredrange` [100], `requiredangle` [20], `requiredangletoshoot` [0], `aimrotationtorque` [0], `aimwithlimbs` [""], `avoidfriendlyfire` [false], `swayamount` [0], `swayfrequency` [5] | Ranged attacks (§8.10). |
| `priority` [0], `priorityignoresdistance` [false] | Attack limb choice (§8.3). |
| `blink` [false] | Blink animation on the attacking limbs. |
| `rootforceworldstart/middle/end`, `roottransitioneasing`, `force`, `torque`, `applyforceonlimbs`, `applyforcesonlyonce` | Forces (§9.4). |
| `submarineimpactmultiplier` [1] | Impact multiplier while this attack is active (`physics.md` §6.3). |
| `<conditional>` children | Target conditionals (characters only) and self conditionals (§8.2). |

Limb attribute `attackpriority` (ragdoll limb, default 1, editor range 0.1–10): how much
attackers prefer hitting **this** limb (§8.8).

### 2.4 `<latchonto>` — §15.1. `<swarmbehavior>` — §16.1. `<petbehavior>` — §17.1.

### 2.5 Content found in the install (for tests)

Crawler (`Crawler.xml`): `combatstrength 100`, `sight 1`, `hearing 1`,
`fleehealththreshold 10`, `aggressiveboarding true`, `aggressiongreed 10`,
`aggressionhurt 200`, `avoidgunfire true`, `damagethreshold 10`. Targets (tag state priority
[extras]): stronger Avoid 200 [react 2000]; husk PassiveAggressive 200 [react 2000, attack
500]; decoy, provocative, weapon Attack 100 [same sub]; nasonov Attack 100 [ignoreinside];
dead Eat 100; weaker Attack 80; human Attack 80; tool Aggressive 50 [react 1000, same sub];
leucocyte Avoid 50 [react 1000]; engine Avoid 50 [react 400, ignoreinside]; monsterfood Eat
30; room Attack 30; wall Attack 15; door Attack 5; sonar Attack 5 [ignoreinside]; turret and
searchlight Attack 1 [ignoreinside]; crawlerbroodmother Protect 10, crawler_large Protect 5,
watcher Protect 1 [react 750/750/1000, ignoreinside]. A `chooserandom` with two `latchonto`
(both `attachtowalls`, head limb, `localattachpos 40,10`, `attachlimbrotation 100`,
`mindeattachspeed 5`, `maxdeattachspeed 8`, `damageondetach 30`, `detachstun 5`; one with
`attachtosub true`, one false; an `offset` attribute is present and unused). Swarm
`mindistfromclosest 200`, `maxdistfromcenter 1000`, `cohesion 0.5`. Vitality 80, health
regeneration when eating 10, `eatingspeed 5`.

Crawler attacks (ragdoll limbs): Jaw (limb 8, `attackpriority` 2): Ground, Character, range
50, damage range 50, duration 0.25, cooldown 0.5, random 0.25, Pursue, priority 0. "Jump
Attack" (limb 14, hidden): Ground, Character, range 200, damage range 100, duration 0.5,
cooldown 5, secondary 0.01, random 0.25, PursueIfCanAttack, priority 1, target limb Torso,
root force (0,25)/(10,50)/(10,−50) Smooth. "Water Attack C" (limb 16, hidden): Water,
Character, range 150, damage range 100, duration 0.5, cooldown 3, secondary 0.5, random
0.25, FollowThrough, priority 0. "Structure Attack" (limb 17, hidden): Any, Structure, range
100, damage range 50, duration 0.5, structure damage 35, item damage 10, cooldown 3,
secondary 1, random 0.25, FallBack, after-attack delay 0.2, priority 0.

Mudraptor: `combatstrength 240`, `aggressiveboarding true`, `fleehealththreshold 0`,
`aggressiongreed 20`, `aggressionhurt 300`, `attackwhenprovoked true`, `avoidgunfire false`;
`latchonto` (walls only, limb HeadArmor) as a direct child; targets decoy/provocative/weapon
Attack 100 [same sub], nasonov Attack 100, stronger Avoid 100 [react 2000], tigerthresher
Avoid 100 [react 2000], human Attack 90, tool Aggressive 80 [react 1000, same sub], equal
Aggressive 70, weaker Attack 60, door Attack 30, dead Eat 10, wall 10, room 10, sonar 10
(all Attack, ignoreinside for sonar), turret/searchlight 1, watcher Protect 1,
mudraptor_veteran Follow 1 [react 750], monsterfood Eat 1. Swarm 300/1000/0.25. Vitality
150. Attacks: Jaw (limb 1): Inside, Any, range 100, damage range 100, duration 0.2,
structure 18, item 13, cooldown 1, random 0.5, Pursue, priority 1.25. HeadArmor (limb 2):
Ground, Any, range 100, damage range 80, duration 0.3, structure 60, item 40, cooldown 6,
secondary 1, random 0.25, ReverseUntilCanAttack, priority 2 (the element carries both
`AfterAttackDelay="0.5"` and a later `afterattackdelay="0"`; the later one wins → **0**).
WaterAttack (limb 30, hidden): Outside, Any, range 100, damage range 100, duration 0.3,
structure 60, item 40, cooldown 3, random 0.25, FollowThrough, priority 1. RightFoot (limb 9):
Ground, Character+Item, range 100, damage range 50, duration 1, item 40, cooldown 2, random
0.1, FallBackUntilCanAttack, priority 0.75.

Hammerhead: `combatstrength 400`, `sight 2`, `hearing 1`, `aggressionhurt 100`,
`aggressiongreed 10`, `fleehealththreshold 0`, `attackwhenprovoked true`,
`aggressiveboarding false`, `avoidgunfire true`, `damagethreshold 20`; ragdoll
`canentersubmarine False`. Targets: decoy/provocative/weapon Attack 100 [same sub], nasonov
Attack 100, door Attack 80, wall Attack 80, stronger/equal Aggressive 75 [react 2000], tool
Aggressive 50 [react 1000, same sub], leucocyte Avoid 50, human Aggressive 50 [react 2000],
weaker Aggressive 25 [react 1000], hammerheadmatriarch Protect 10, sonar Attack 10,
turret/searchlight 1, terminalcell Idle 1. Swarm 300/3000/0.25. Vitality 350. Attacks: four
claws (limbs 7, 8, 13, 14): Character, range 250, damage range 200, duration 0.2, cooldown
3, secondary 1, random 0.25, PursueIfCanAttack, priority 0.9, item damage 10.
NoseAttackCharacter (limb 15, hidden): Character, range 100, damage range 100, cooldown 10,
secondary 2, random 0.1, FollowThroughUntilCanAttack, priority 1, target limb Torso,
conditional `stun lte 0` (target). NoseAttackStructure (limb 16, hidden): Structure, range
200, damage range 150, duration 0.25, structure 90, item 60, cooldown 10, random 0.1,
FallBack, priority 1, `submarineimpactmultiplier 3`.

### 2.6 Attack capabilities (re-evaluated on construction and whenever a limb is severed)

Over all limbs that are not severed, not disabled and have an attack:

- **can attack walls**: true from the start if a latch element with `attachtosub` exists;
  otherwise any attack with structure damage > 0, or a ranged attack whose target type
  accepts Structure;
- **can attack doors**: any attack with (item damage > 0 or ranged) **and** whose target
  type accepts Structure (doors are items but count as structures here);
- **can attack items**: can attack doors, or any attack with (item damage > 0 or ranged)
  whose target type accepts Structure or Item;
- **can attack characters**: any attack whose target type accepts Character.

"Accepts" = target type Any or shares a flag. The indoor steering is told the "can break
doors" value (`ai-pathfinding.md`).

### 2.7 Derived sizes

From the collider size (`physics.md` §3.1; capsule: width 2r, length h + 2r):
`ColliderWidth`, `ColliderLength` (m); `MinGapSize` = min of the two, in px;
`AvoidLookAheadDistance` = max(collider max extent × 1.5 + 1, 3) m;
`requiredHoleCount` = ceil(collider width px / 96) (wall section size,
`wall-damage.md` §3.2). Crawler: 0.65 × 1.43 m → min gap 65 px, look-ahead 3 m, holes 1.
Mudraptor: 0.64 × 1.84 m → 64 px, 3 m, 1. Hammerhead: 1.6 × 4.6 m → 160 px, 4.45 m, 2.

---

## 3. The decision update (once per character update, authority)

In this order:

1. Base controller update (visible-hull refresh, `ai-core.md` §3.3).
2. AI triggers tick (§11.5).
3. Clear the character's inputs; clear "trying to steer through a gap"; **reverse** off.
4. Re-evaluate the team (events may change it).
5. Ladders and platforms (§13.7).
6. Walking facing: when not in water, |movement.x| > 0.1 and this peer has authority, face
   toward the selected target (or the escape gap): toward the current path node's x
   instead when farther than 100 px from the target and a valid path exists. Without a
   target, face the movement direction.
7. If target states were changed (§11) and the state is Idle or Patrol: run the state-reset
   timer; at 0 restore the original target parameters (§11.3).
8. Ignore list: while its timer > 0 count it down; at 0 clear the list and set the timer to
   10 (plain, no random). Count the avoid timer down to ≥ 0. Update the selected target's
   memory location (§6.8). Every 1 s (interval timer) fade memories (§6.8).
9. **Flee check**: if max(health %, 0) < `fleehealththreshold` **and** a target is selected:
   find the character behind it (the target, or the owner of a targeted item); flee
   (state Flee) if that character is a human the creature can perceive (§5, no visibility
   test) or is chasing this creature (§12.5); otherwise go Idle. Either way drop the wall
   target; when not fleeing also drop the selected and last target. No target update runs
   in this branch.
   Otherwise: if the static targeting restrictions changed since last time, force a target
   update now and drop the target; then if the target timer > 0 count it down, else — only
   when the avoid timer is 0, or when an AI trigger is active and the return-to-level timer
   (§13.6) is 0 — **update targets** (§6).
10. Choose the steering manager:
    - with `usepathfinding` (character root, default true), `usepathfindingtogetinside`
      and `canopendoors`: use the indoor one when inside a sub, or when a valid path exists
      and the selected target's sub is within (half its larger border side + 5000 px), or
      within (half side + steering buffer); while indoor the buffer grows 100/s, else it is
      reset to 500; clamp 500–5000. Switching resets the manager switched to;
    - otherwise: indoor when inside a sub and `usepathfinding`, else outdoor (reset on
      switch).
11. Run the state (§4): set **run** and "use steering length as speed" (true in Idle while
    in water).
12. Latching update (§15) unless the ragdoll is in simple physics. Clear "steering
    through gap". Swarm: active if forced or (Idle and not in a hull); refresh and steer
    (§16). Keep inside the level (§13.6).
13. Movement: speed = the animation's current speed for run (only if the character can
    run) or walk (`animation.md`); update the steering with max(speed, 1); target movement
    = the movement limits applied to the steering vector with that speed — or with the
    steering length when "use steering length" is set (`animation.md` §4.2: the vector
    is normalised in water and then **multiplied** by that speed before the length
    clamp, so it is not a clamp alone); inside a hull while in water the result is
    clamped to length 5.

Some states return early from the whole update (marked "abort" below): the rest of the
steps (latching, swarm, level, movement) are skipped for that update, leaving the previous
target movement in place.

---

## 4. States

`Idle, Attack, Escape, Eat, Flee, Avoid, Aggressive, PassiveAggressive, Protect, Observe,
Freeze, Follow, GoTo, FleeTo, Patrol, PlayDead, HideTo, Hiding`. The state of a target
entry is the state the creature adopts when that target wins (§6.7).

### 4.1 Setting the state

Assigning the current value does nothing. PlayDead → Idle is refused. Leaving Eat releases
the eaten character (deselect) without resetting the state. Otherwise the previous state
is remembered and these side effects run (before the value changes):

- detach from any latch target (reset);
- stop the "hide tail" timer and restore temporarily hidden limbs unless moving between
  HideTo and Hiding;
- entering Hiding releases dragged targets (§10);
- release stuck limbs; drop the attack limb (§8.4); movement margin 0; reset the escape
  search (§12.2); if target states are changed and the new state is Idle, restart the
  state-reset timer (10 s × U(0.75, 1.25));
- reset the block-check timer, reach timer and aim sway time; if circling was broken off,
  no strike is pending and the phase is not CloseIn, go back to circle phase Start;
- any state other than Idle sets the play-dead cool-down to 60 s;
- **[client]** entering Attack plays the attack sound (max once per 3 s).

### 4.2 Changing the selected target

The selected target setter (`ai-core.md` §3.4) remembers the previous value and the last
non-null one; a change between an item and the character that owns it is not treated as a
change. On a real change:

- If latched onto a sub (§15) and either target is set: release the latch (and drop the wall
  target) unless the new target is a wall whose body — or whose sub's body — is the one
  latched to, and no section of that wall is passable (§7.4). Otherwise (not latched) drop
  the wall target.
- With a new target: the observe timer = target entry `timer` × U(0.75, 1.25) (if an entry
  is current); reach timer 0; aim sway 0; circle phase reset as in §4.1.

### 4.3 Per-state behaviour (from §3 step 11)

- **Freeze**: reset steering (stand still).
- **Idle**: §13.1. **Patrol**: §13.2. **PlayDead**: ragdoll the character (§13.3).
- **Attack**: run unless an attack cooldown is running (§9.3), or the attack limb has
  `fullspeedafterattack`; then the attack update (§8).
- **Eat**: §14. **Escape**, **Flee**: run; escape (§12).
- **Avoid, PassiveAggressive, Aggressive**: no or removed target → Idle, abort. Let d =
  distance to the target and L = the attack limb (or the best one for the target,
  §8.3). If L exists and d ≤ L's range: run; Avoid escapes, the others attack (§8).
  Otherwise the react distance R = the entry's `reactdistance` if > 0 and the creature is
  not being chased (§12.5), else the perceiving range of the target (§5.3). Within R:
  Aggressive — or PassiveAggressive within the attack distance A (`attackdistance` if > 0,
  else R/2) — run and attack; otherwise switch to **Escape** with the avoid timer =
  `avoidtime` × 0.5 × U(0.75, 1.25), running if chased or within R/2. Beyond R: idle
  behaviour (§13.1).
- **Protect, Follow, GoTo, FleeTo, HideTo, Hiding**: no or removed target → Idle, abort.
  - Protect, character target: the latest entry in the protected character's attackers
    list that qualifies — alive, conscious, not removed, not of this creature's or the
    protected one's species/group, in a sub of the same team as this creature's sub (both
    none counts), and, for players or characters friendly to this creature, with
    accumulated damage ≥ the entry's `threshold` — is attacked: its target entries are
    changed to Attack with priority = 2 × the current entry's priority (§11.1), it is
    selected, state Attack, wall target updated; abort.
  - Distance d = |dx| + |dy|; inside a sub, when |dy| > 50 and the target character's hull
    is not visible, |dy| counts ×3. React distance R = the entry's `reactdistance` if > 0,
    else the perceiving range (§5.3); plus the length of the entry `offset`.
  - d > R + movement margin: the margin becomes 0 for FleeTo/HideTo/Hiding/GoTo and R
    otherwise; Hiding falls back to HideTo; run; follow (§13.4).
  - Else: HideTo becomes Hiding; the margin shrinks by dt (≥ 0, ≤ R). GoTo within R:
    stop. FleeTo and Hiding: stop steering; in water, pull the collider to the target
    position + offset with force mass/10; for an item target turn the collider and main
    limb to the item's rotation (swim-fast steer torque, head or torso torque); for a
    `guardianshelter` item hide and disable the tail limbs after 1 s (once); apply a
    "curled up" pose. Otherwise (Protect/Follow within range): idle behaviour.
- **Observe**: no target → Idle, abort. No run. R as above (entry react distance or
  perceiving range), A = entry attack distance or R/2.
  - Beyond R: idle behaviour.
  - Within A + margin: margin = A; reset steering; in water steer gently toward the target
    (0.2 × direction, steering length as speed) — or away from it, reversing and running,
    when within 0.75 A; on land face the target. The observe timer counts down; at < 0 the
    target is ignored (§6.9), state Idle, target dropped.
  - Between: run if farther than 2 A; margin shrinks by dt; follow (§13.4).

---

## 5. Perception

### 5.1 Effective sight and hearing

Normally `sight` and `hearing` of §2.1. In PlayDead or Hiding both are **0.2** (constant,
not a multiplier); in the first state after leaving PlayDead or Hiding they are ×1.5.

### 5.2 Can perceive

Inputs: a target (`ai-core.md` §4 gives its sight range S and sound range N), a distance d
(the caller's modified distance, or the real distance when none is given), and whether to
test visibility.

1. No entity → no.
2. `maxperceptiondistance` ≥ 0 and d beyond it → no.
3. Inside sight = d ≤ S × sight; inside sound = d ≤ N × hearing.
4. Visibility is tested only when asked **and** one of: the creature is a pet and either
   it or the target is in a sub; or the creature is in a sub and the target is outside any
   sub or in the same sub when that sub is **not** a player sub. So monsters attacking the
   player sub, or outside, perceive through walls ("wall hack"); in wrecks, ruins and
   outposts they do not.
5. Without the visibility test: perceived if inside sight or sound.
6. With it: not in either → no. If the target (a character or an item) is in one of the
   creature's visible hulls (`ai-core.md`) → perceived. Otherwise only sound counts, with
   **half** the hearing.

### 5.3 Perceiving range of a target

max(S × sight, N × hearing), capped at `maxperceptiondistance` when that is ≥ 0. Used as
the fallback react distance (§4.3) and nowhere else.

### 5.4 Visibility cache

The line-of-sight test used by the attack and eating code (`ai-core.md`'s character
visibility) is cached here for 0.2 s (one cached answer per creature, whatever the target).

---

## 6. Target selection

Runs from §3 step 9 (and is forced after a targeting-restriction change). If the
creature's "force disable targeting" timer is > 0 the update does nothing at all (the old
target stays, and the target timer is not restarted, so it is tried again every update).

### 6.1 Targeting tags of a candidate

- **Character** target (let "wants to attack me" = it is currently trying to attack this
  creature, `ai-core.md`): the first rule that applies gives exactly one tag:
  1. dead → `dead`;
  2. pet with `attackwhenprovoked` and provoked by it (§17.3) → `hostile`;
  3. pet and it is the owner → `owner`;
  4. pet and (it is on an unfriendly team, not handcuffed, and either its "force disable
     targeting" timer is 0 or it wants to attack me — or it is attacking the owner or
     being attacked by the owner, §17.3) → `hostile`;
  5. the highest-priority target entry whose tag is among the candidate's active
     affliction tags, if its `threshold` ≥ the damage the candidate has done to this
     creature (attackers list, decays over time; `character-health.md`) → that tag;
  6. the highest-priority entry matching the candidate's species name, group, or one of
     its species `tags` → that tag;
  7. the candidate uses the enemy AI: pet relations first — it is a pet and (this one is a
     pet or has a `pet` entry) → `pet`; this one is a pet and the candidate's force-disable
     timer > 0 and it does not want to attack me → `pet`; it is a husk and there is a
     `husk` entry → `husk`; it is not of the same species or group → `stronger`, `weaker`
     or `equal` by comparing `combatstrength`.
  "Highest priority" = the entry with the largest priority, the first one on ties.
- **Item**: every entry tag the item has (in entry order; an entry tag may appear once per
  entry). If none: `sonar` if it has a sonar component, and/or `door` if it has a door
  component.
- **Structure**: `wall`. **Hull**: `room`. Anything else: no tags (never a target).

Consequence: items tagged like a species (e.g. diving suits carry the item tag `human`)
are targeted with that species' entry.

### 6.2 Candidate filters (in order; a failed filter skips the candidate)

For every target in the global AI target list (`ai-core.md`, list order):

1. The target says it should be ignored (undetectable, no entity, disabled, above the
   level — `ai-core.md`); it is on the ignore list (§6.9); its type is "human only".
2. Unless outposts may be targeted — in outpost levels, or when the main sub is an outpost
   (decided at construction), or in the test game mode — targets in an outpost.
3. The creature itself. Both this creature and a character target were spawned by a
   mission. Debug targeting restrictions (player characters, items whose root owner is a
   player; player subs).
4. Character targets: those with the "ignored by enemy AI" ability; friendly characters
   when this creature has **no** target entries at all; same team and this creature's
   "force friendly with group" equals the candidate's group.
5. Non-character targets in a sub: wrecks and beacon stations; structures, hulls and items
   **without a physics body** in an unattackable sub (§6.10); the megaruin of end levels
   (an outpost-generation sub forced to the end location).
6. Hulls: when this creature is in a hull; hulls of no sub; ruin hulls.
7. Items: if the item is in a hull and the creature is not ("outside to inside"), skip when
   it is a door the creature can neither break nor open — or, for any item, when the
   creature cannot attack walls. A non-door item in a hull targeted from outside: skipped
   when it is in a ruin. Otherwise (that case not applying), items with the tag `nasonov`
   count only when in a player sub or in an inventory (so a nasonov item inside a hull,
   targeted from outside, skips this restriction). `decoy` items while the creature is in
   a hull.
8. Structures: without a body; platforms; not in a sub; ruin walls; walls with the prefab
   tag `inner` while the creature is outside; walls whose sections are all holes when the
   creature does not try to get inside (§6.4).
9. Doors: not in a sub; inner doors (not an outdoor door — an outdoor door's gap leads to
   exactly one hull) while the creature is outside; closed doors when it cannot break
   doors; open or broken doors when the ragdoll `canentersubmarine` is not True.
10. Other damageable non-characters with health ≤ 0 (items with condition 0; walls never,
    their health is their max health).
11. No targeting tags.

### 6.3 Choosing the target entry

Walk the entries of all tags (tags in §6.1 order, entries in list order). An entry is
skipped when an already chosen entry has a **higher** priority (so a later entry with equal
priority replaces an earlier one), or when:

- `ignoreinside` and the creature is in a hull; `ignoreoutside` and it is not;
- group size limits fail (§2.2; the count is all living friendly characters within the
  radius including itself, recomputed when the radius changes);
- `ignoreincapacitated` and the candidate is an incapacitated character;
- `ignoretargetinside` and the target is in a sub; `ignoretargetoutside` and it is not;
- a target conditional fails on the candidate (any serializable entity) or a self
  conditional fails on the creature;
- `ignoreifnotinsamesub` and (different sub, or exactly one of creature/target is in a
  hull — the target's hull is the character's or item's current hull);
- state Observe or Eat and the candidate is a character in a different sub;
- item candidates: `ignorecontained` and the item is in an inventory; state FleeTo and the
  creature's health % is above the threshold (`threshold`; with both `thresholdmin` and
  `thresholdmax` > 0: `thresholdmax` while already fleeing to this entry, else
  `thresholdmin`); state Attack or Aggressive and the creature cannot attack items; items
  tagged `guardianshelter` that a friendly other character already has selected.

No surviving entry → skip the candidate.

### 6.4 Value modifier (before distance)

Start with 1.

- **Character** candidates using the enemy AI, chosen through the `stronger` entry while
  this creature is in Avoid, Escape or Flee: ×2 if it is the selected target ("frightened,
  hold on"); ×2 if it is chasing this creature; ÷2 if this creature is in a hull and the
  candidate's hull is not visible.
- **Walls**: = 200 / the wall's max health (weaker walls preferred; 200 is a normal hull
  wall). Then for each section that has a gap (`wall-damage.md` §6), with
  "leads inside" = the gap is not room-to-room and has a flow-target hull, and
  "try to get inside" = ragdoll can enter (True), or Partial with `aggressiveboarding`:
  - trying, outside: a passable hole (§7.4) → ×5 if it leads inside and the creature is
    an aggressive boarder, ×1 if it leads inside otherwise, ×0 if it does not lead inside;
    not passable but leads inside, aggressive boarder, can attack walls → ×(1 + gap open);
  - trying, inside: aggressive boarder — an outer wall → 0 and stop; an inner wall with a
    passable hole → ×0.5; can't attack walls → 0 and stop; else = 0.1 (set, not
    multiplied). Not an aggressive boarder — can't attack walls → 0 and stop; else
    ×(1 − open × 0.25), at least 0.1 ("break things");
  - not trying (cannot enter): inner wall or can't attack walls → 0 and stop; aggressive
    boarder → ×(1 + open);
  - after each gapped section the modifier is clamped to [0, 5].
  Sections without a gap change nothing, so an undamaged wall keeps 200 / max health,
  which is **not** clamped (a 10-health wall gives 20).
- **Doors**, aggressive boarder only: outside — open/broken door → 5; closed → 1 + gap open
  × 4; inside — open or outdoor door → 0, else 1.
- Other non-character targets with health ≤ 0 → skip.
- Outpost level with "prioritise outpost" (no hostile character — counted only while this
  creature itself is not incapacitated — in the player sub, at least one in the outpost):
  map entities in a non-outpost sub ×0.1.
- **Eat** entries: when the creature regenerates health by eating
  (`healthregenerationwheneating` > 0) and is not a pet: ×lerp(1, 0.1, health % / 100).
- × the entry priority. Zero → skip.
- Unless the entry tag is `decoy`: ÷2 for every **other** swarm member (§16) that has this
  target selected; without swarm members, ÷2 for every other friendly character in the
  level that has it selected.

### 6.5 Distance and perception

1. Skip if the target has a sector and this creature is outside it (`ai-core.md`).
2. d = distance between world positions (unmodified copy kept as d₀). ×0.9 if the target is
   in memory; ÷ `perceptiondistancemultiplier` when > 0. Skip if beyond the entry's
   `maxperceptiondistance` (when > 0).
3. In PlayDead: only characters are considered. Otherwise skip unless perceived (§5.2,
   with d; visibility asked when the candidate is not the selected target or the creature
   is in PlayDead/Hiding) — except that in outpost levels with
   `enforceaggressivebehaviorformissions`, outpost hulls and walls always count.
4. The selected target: if the creature is outside any sub and the entry tag is `door` or
   `wall`, cast a ray (walls and level, allowing a start inside a fixture) from the creature
   to the target; if it hits something whose distance from the target exceeds half the
   sub's border width (x) or height (y) — "the target is on the other side of the sub" —
   ignore the target, drop it and skip. Otherwise ×1.1 (stick to the current target).
5. Unless being chased: Avoid/PassiveAggressive/Aggressive entries with a react distance
   > 0 smaller than d → skip.

### 6.6 Final value

1. d = max(d, 100). Memory for the target (created with priority 10 if missing; kept at
   ≥ 10 unless it is the selected target — §6.8).
2. In a non-ruin sub, inside a hull: if |dy| exceeds the current hull's height,
   d ×= clamp(excess / 100, 2, 3) (other floors count farther).
3. Creature outside any sub, non-character target in a sub, entry with
   `prioritizesubcenter` or pattern Circle/Sweep, and no evaluated target so far was
   "close" (d₀ < collider length in px, checked only when a new best is taken): in a main
   sub (the player's or the enemy sub in PvP) d ×= lerp(1, 5, |x − sub centre x| / 10000
   clamped); otherwise, for Circle only, ×5.
4. Character target in the creature's own hull: d ÷ 2.
5. Allowed zone (§13.6): for any entry state except Escape/Avoid — and except Attack while
   it is already the attacked selected target — a target outside the allowed zone and
   not in the creature's own sub is skipped unless one of the creature's recent attackers
   with damage > 0 is that target, or is on the player team while the target is in a
   player sub or on the player team.
6. **value = modifier × memory priority / √d.**

### 6.7 Taking the best

A candidate replaces the best so far when its value is strictly greater, after these last
checks:

- Item targets with an owner (picked up or in a character's inventory chain, and the owner
  has a live AI target): skip if the owner is this creature, is ignored, is friendly, has
  the "ignored by enemy AI" ability, or any entry for the owner's tags has state Idle.
- Character targets, when the creature is in a hull and the target is in another hull:
  Observe/Eat entries, and Follow/GoTo/Protect when the creature cannot climb, interact,
  open doors or path-find — skip unless the target's hull is visible.
- Character targets in a different sub, or with a different inside/outside status: in a
  sub not connected to the creature's sub (both in subs) → skip; in a sub the creature is
  not in → ×0.5; target outside while the creature is inside → skip unless it is the
  selected target. Both outside: if d > clamp(collider length px × 10, 1000, 5000) and the
  level blocks the straight line → skip.

After the loop: the current entry and memory become the winner's (or none), **state =
the winner entry's state (Idle when none)**, the selected target = the winner. If not
latched (or a wall target exists) and the state is Attack/Aggressive/PassiveAggressive,
update the wall target (§7.1). Target timer = 1 × U(0.75, 1.25) s.

### 6.8 Memory

Per target: a remembered location and a priority clamped to [1, 100].

- Created with priority 10 and the target's position. "Keep alive" raises it to ≥ 10.
- Every update: while the selected target exists and can be perceived (no visibility
  test), its memory location follows it. A removed selected target is dropped.
- Every 1 s: every memory loses 0.5 (the selected target 0, the last target 0.25); memories
  ≤ 1, of removed entities, or no longer in the target list are deleted.
- Changes: being hurt (§10), dealing damage (§8.9), fear while escaping (+2/s, §12.1),
  explicit selection (`SelectTarget` sets the priority: 100 by default, or the given value).

### 6.9 Ignore list

Ignoring a target adds it to a set and restarts one shared timer at 10 × U(0.75, 1.25) s;
when it runs out the whole set is cleared. Selecting a target explicitly removes it from
the set.

### 6.10 Unattackable subs

Missions and events can mark subs (optionally with their docked subs and the creature's own
sub) whose walls, hulls and body-less items the creature never targets. Items with a body
(flares, held items) are still targets.

---

## 7. Walls, holes and entering submarines

### 7.1 Wall target (`UpdateWallTarget`)

Run after a target update in an aggressive state, and when Protect switches to attack.
The wall target is cleared first. Nothing happens without a selected target, when the
creature cannot attack walls, or when it has a valid, non-dirty path (inside: the path
finder handles walls).

1. Reference point P = the attack limb's position if any, else the creature's.
2. Rays, by `walltargetingmethod` flags: **Target** — P to the selected target's
   position; **Heading** — P along the collider's forward direction for 5 × look-ahead;
   **Steering** — P along 5 × the current steering vector. Positions are converted to the
   target sub's space when the creature is outside and the target inside (or to the
   creature's sub's space in the opposite case).
3. Each ray is a visibility cast (walls, repairable-wall bodies and level; subs' outer
   bodies — including static item bodies, which are fixtures of the sub's body — hull
   fixtures, platforms and stairs ignored); sensors are ignored and hole sections are
   skipped when the AI's can-enter value (§7.6) is not False; otherwise (cannot enter, or
   latched onto a sub) sensors and hole sections are hit. Only the closest hit counts, and it is a
   wall hit when it is a structure in the **target's** sub — when the creature is outside,
   an `inner` wall only if the creature can enter (True/Partial), and an outer wall only
   with `targetouterwalls` (the `inner` test uses the **ragdoll's** value, not the AI's
   latched one). The section index of the hit point; −1 → ignored.
4. Section choice around the hit index i (looking at i − 2 … i + 2, out-of-range indices
   count as not holes): a hole section the creature can pass (the ragdoll's can-enter
   value is not False and the hole is wide enough, §7.4) → take it and stop; other hole sections are skipped; a
   section with more damage than section **i** has (compared with i's damage, not with
   the best so far) becomes the choice. Position = that section's centre (sub-local).
5. Among the hits, those farther from P than the target are dropped (squared distances,
   wall positions in the creature's space); the nearest remains.
6. Surface point: horizontal wall — normal (0, sign(creature y − wall y)), point moved by
   half the body height (or the rect height when the body height is ≤ 0) along it;
   vertical — normal (sign(creature x − wall x), 0) and half the body width.
7. The latch target is set to that wall point and normal (§15.3; only with
   `attachtosub`).
8. If the ragdoll can enter (True) or the section is not a hole and not every section is a
   hole: a wall prefab with `noaitarget` while the ragdoll can enter → unless the selected
   target is a door, ignore the selected target and drop it ("blocked by a wall that must
   not be targeted", e.g. nose and tail pieces); otherwise the **wall target** = (point,
   wall, section). Else (hole/disabled for a creature that cannot enter) → ignore the
   selected target and drop it.

### 7.2 Using the wall target

While a wall target exists the attack aims at its point (§8.1). When the attack is about
to be executed (§8.9) and the selected target is not that wall, the wall's own target is
selected instead (keeping the current memory priority), state Attack, attack limb dropped,
and nothing else happens that update. Because selecting a new target drops the wall target
unless the creature is latched (§4.2), a non-latched creature then attacks the wall's
centre until the next target update, which may switch back to the original target and
recompute the wall target (reproduce; §22).

### 7.3 Entering (`TrySteerThroughGaps`, ragdoll can enter = True only)

Called at the start of each attack update; if it steers, the attack update ends there.

- A wall target whose section is a passable hole with a gap → steer through that gap
  (§7.5, wall form, target = the section's world position).
- Else a selected wall: the first passable hole section with a gap → steer through it.
- Else a selected door item whose gap is outdoor, has a flow-target hull and is open or
  broken: if the creature can walk or that hull is > 25 % water, and the gap is wider than
  the collider width (px) → steer through the gap toward the hull's centre, only within
  max(collider length px, 100) of the gap.

### 7.4 Passable hole

Section k of a wall is passable when it is a hole (`wall-damage.md` §7.1) and the run of
consecutive hole sections containing k (looking at most `requiredHoleCount` − 1 sections to
each side) has at least `requiredHoleCount` sections. "All sections are holes" = disabled
wall.

### 7.5 Steering through a gap

The base rules are shared (`ai-core.md` §3.7); summarised here with the enemy additions.

Wall form: fails without a gap; fails when farther from the target point than min(wall
rect width, height); the gap's flow-target hull is required; the target point is moved to
the hull's centre line (horizontal wall: the hull's vertical centre; vertical wall: the
hull's horizontal centre); then the gap form without a distance limit.

Gap form (base controller): needs the flow-target hull; optional max distance to the gap;
resets the indoor path; direction toward the target point (invalid → fail). If the gap
cannot fit the collider's larger dimension and the collider faces more than 45° away from
both the direction and the current movement: already in the target hull → steer along the
gap→target direction plus a random x jitter U(−0.5, 0.5); outside any hull → steer
backwards (make room to turn); either way success. Otherwise steer toward the target:
success.

Enemy additions: marks "trying to steer through a gap"; on success clears the wall target,
detaches any latch (cooldown 2 s), releases stuck limbs, adds weak avoidance (weight 1),
and — wall form only — selects the gap's AI target when already in a hull (gaps have none,
so the selection becomes empty) or the wall's target otherwise. "Steering through gap" is
set to the result.

### 7.6 `CanEnterSubmarine`

The AI reports **False** while latched onto a sub, otherwise the ragdoll's value. The
physics entry check uses the ragdoll value; the deferred entry uses this one
(`physics.md` §6.7.2, §6.7.4).

Inside the enemy AI this latched value is used **only** for the two flags of the wall rays
(§7.1 step 3: sensors and hole sections). Every other can-enter test of the enemy AI reads
the **ragdoll's own** value, so a latched crawler still counts as "can enter (True)":
the `inner` wall test and the section choice (§7.1 steps 3–4), the wall-target rule
(§7.1 step 8), entering and the wall aim (§8.1 step 4), "try to get inside" in target
selection (§6) and the open-door filter (§6.2).

### 7.7 Flipping

The creature may flip only when not reversing, not eating a selected character, not latched
onto a sub, and not in water inside a hull whose smaller side is ≤ the collider's larger
dimension (px) (`animation.md`).

---

## 8. Attacking (`UpdateAttack`, the AI side)

### 8.1 Target position

1. No/removed target or no current entry → Idle. Attached to a controller item → nothing.
2. Attack position = the target's position. An item held/worn by a character
   (`GetOwner`): friendly or "ignored by enemy AI" owner → drop target, Idle; otherwise the
   owner becomes the selected target.
3. Wall target → its point (+ the wall's sub position); the sim position is in the
   creature's sub space when they share the sub. Otherwise the target's position relative
   to the creature's sub.
4. The **ragdoll's own** can-enter value is True (not the AI's latched value, §7.6): try
   entering (§7.3) → done. Otherwise, a selected wall with no
   wall target: aim at the first section that is not a hole; all holes → ignore, Idle,
   drop.
5. An item with a selective collider that is disabled or does not block this creature →
   Idle, drop.

### 8.2 Valid attacks

A limb's attack is valid against target T when: cooldown is 0; the context fits (§8.2.1);
the target type accepts T (Character → characters; Structure → structures, hulls **and**
items; Item → items; Any → anything with a type); non-ranged attacks need item damage > 0
against items and structure damage > 0 against structures; character targets match all
target conditionals, and the creature matches all self conditionals; ranged attacks need
T beyond `minrange` and the limb pointing within `requiredangle` of it (§8.10); attacks
with a root-motion end force longer than 1 are invalid against a character in another
hull or knocked down/ragdolled, an item in another hull, and whenever |dy| to the attack
position > 50 px.

**8.2.1 Contexts.** The creature's current contexts are Water (in water) or Ground, plus
Outside (no hull) or Inside. An attack with context Any or NotDefined fits always; Water
fails on Ground and vice versa; Inside fails Outside and vice versa.

### 8.3 Choosing the attack limb

Over all limbs except an ignored one, skipping severed and stuck limbs and invalid attacks:

- `randomattack`: weighted random by attack `priority` (unsynced).
- Otherwise the highest score (strictly greater; first wins ties), with base b = 1 +
  attack priority (simple physics → b):
  - distance D from the limb to the attack position; max M = max(range × 3, 1000); D > M
    → 0;
  - ranged: `priorityignoresdistance` → b if min-preferred < D ≤ range, else 0; D below
    `minpreferredrange` → b × lerp(0.01, 1, (D/min)²); else b × lerp(1, 0, (D − min)/(M −
    min));
  - melee in range (D ≤ range): on land, |dy| > damage range → 0; else **b × 10**;
  - melee out of range: b × (1 if `priorityignoresdistance`, else lerp(1, 0, (D − range)/
    (M − range))).

A limb with score 0 can still be chosen when it is the only valid one (0 > −1).

### 8.4 When the attack limb changes

Re-evaluated when none is set or every 3 × U(0.9, 1.1) s — only while no attack is running
and no cooldown runs. Setting a different limb deselects any dragged/eaten character and
snaps the previous limb's rope (with `snapropeonnewattack`); setting the same limb again
when its cooldown is 0 does the same. The fall-back vector is cleared and **reverse** takes
the new attack's `reverse`.

### 8.5 Cooldown and after-attack behaviour

A cooldown is "running" when the attack limb's or the previous attack limb's cooldown timer
is > 0. When it runs and (there is no previous limb, no current limb, or the current
limb's cooldown runs), with L = current (or previous) limb:

1. Within the first `afterattackdelay` seconds of the cooldown (timer ≥ cooldown + random
   part − delay) → do nothing this update.
2. The after-attack timer grows by dt; the active behaviour is `afterattacksecondary` once
   that timer exceeds `afterattacksecondarydelay` (> 0), else `afterattack`. Switching
   from Eat to a non-Eat secondary releases the eaten target.
3. Behaviour:
   - **Wait**: stop steering; done.
   - **WaitUntilCanAttack**: "until-can-attack" test (below) with "stop" as fallback.
   - **Eat**: eat (§14) unless L is severed (then release, Idle); done.
   - **Pursue / PursueIfCanAttack**: no secondary cooldown → Pursue keeps steering at the
     target without attacking ("pursue"); PursueIfCanAttack follows through (§8.6) and is
     done. With a secondary cooldown that has expired: if the target "just changed" — the
     value the selected target had before its most recent assignment (any assignment,
     even of the same value, `ai-core.md`) exists and is neither the same entity nor an
     item owned by the current target character (or the reverse) → no attack; PursueIfCanAttack follows through and is done, Pursue
     drops the attack limb. Same target → another valid limb (excluding L, §8.3) becomes
     the attack limb; none → as without secondary cooldown. Secondary cooldown not yet
     expired → no attack, keep steering.
   - **FallBackUntilCanAttack / FollowThroughUntilCanAttack / ReverseUntilCanAttack**
     (Reverse sets **reverse**): "until-can-attack" with fall back (§8.6; follow through
     for the FollowThrough variant) as fallback.
   - **IdleUntilCanAttack**: "until-can-attack" with idle behaviour (no last-target
     following) as fallback.
   - **FollowThrough**: follow through; done. **FollowThroughWithoutObstacleAvoidance**:
     follow through without avoidance; done.
   - **FallBack**, **Reverse** (sets reverse), anything else: fall back; done.
   - "Until-can-attack": if L's secondary cooldown timer > 0 or L has no secondary
     cooldown, or the target changed (as above), or no other valid limb exists → run the
     fallback; done. Otherwise the other limb becomes the attack limb and the attack
     continues below.
4. No cooldown running → the fall-back vector is cleared.

### 8.6 Fall back and follow through

The attack vector is captured once (attack position − own position) and kept until cleared
(§8.4, §8.5 step 4). Steer along its negation (fall back) or along it (follow through);
invalid → straight up. In water, unless reversing or avoidance is disabled, avoid
obstacles (weight 15). With "check blocking" (circle FallBack) the result is "not blocked":
a level ray of half the look-ahead in that direction finds nothing (checked every 0.1 s).
An attack with `retreat` always falls back instead of approaching.

### 8.7 Approach, reach and patterns

Can attack starts as "not climbing" (and the cooldown/after-attack logic may clear it). If
still possible: a severed attack limb is dropped; a missing or no longer valid attack limb
is re-chosen; can attack = a limb exists and its cooldown is 0.

**Blocked approach (creatures that cannot open doors).** Outside, full physics, target in a
sub, and the creature lacks door-breaking, wall-breaking or `targetouterwalls`: with no
wall target and within 2000 px of the attack position, a short ray (2 × collider front
length toward the target, sub space, subs' outer bodies ignored) whose closest hit is a
sub wall (when outer walls are not targeted or cannot be attacked) or a sub door (when
doors cannot be broken) → Idle, ignore, drop.

**Target limb.** Full physics, no wall target, character target: the target limb (§8.8);
none → Idle, ignore, drop. The attack position becomes that limb.

**Distance.** Evaluated only while a ready attack limb exists (otherwise it counts as 0
and the target-limb, reach and final checks below are skipped). From the attack limb (or
the creature in simple physics) to the attack position. Outside a sub, a lead margin is
added when the target moves: margin = target velocity (m/s) × (range − damage range) (px)
× duration × dot(target heading, own heading) — mixed units, added to the px offset
(reproduce) — only when
range > damage range, the current offset is beyond the damage range and the headings agree
(dot > 0); the velocity used is the wall's sub velocity, the target character's collider
velocity, or the target's sub velocity. Can attack = distance < range; on land with a
walking ragdoll also facing the attack position. When it can: reach timer 0; aggressive
boarders do not attack open doors (they pass through them).

**Reach timeout.** Pattern Straight, can't attack, distance < 5 × range: when the creature
is nearly still (speed² < 0.1) or faster than the target (squared speeds; target velocity
= its sub's, its collider's or its body's), the reach timer grows; above 10 s → reset,
ignore, Idle, drop.

**Crouch.** Humanoid creatures within 2 × range of a target lower down in the same hull
crouch when |dy| > range/2 and |dx| ≤ range.

**Final checks.** Ranged: the limb must point within `requiredangle` (§8.10); with
`avoidfriendlyfire` no living friendly character (not attacking the pet's owner) may lie
on the line. Melee inside a hull against a character, no wall target: a wall between them
blocks the attack.

**Steering limb.** The attack limb when it can attack with a melee attack, else head (or
torso); none → Idle.

**Steering** (path steering = the indoor manager only when it is the active one):
- `retreat` → fall back.
- Indoor: try breaking doors on the path (§8.11) → done. Pursue margin = min(range × 0.9,
  300) (300 without a limb). When it can't attack or is farther than the margin, and is
  not steering through a gap: in a non-ruin sub, in water (or pursuing, or unable to walk),
  with the character target in a visible hull and a clear line of sight (§5.4) → steer
  straight at the target; otherwise path-seek the target (weight 2, min gap = min gap
  size, start node on the character's side, visibility check, +50 cost for outside nodes
  when inside a player sub). A dirty path → reset steering when the current hull has an
  open outdoor door gap, then steer straight at the target; an unreachable path → Idle,
  ignore, drop. Close enough: ranged attacks keep still if the target is ahead beyond the
  margin, else fall back; melee resets steering. Steering through a gap → steer straight at
  the target.
- Outdoor: steer position = attack position, offset by (collider − steering limb) in full
  physics. Patterns (only outside hulls):
  - **Sweep** (`sweepdistance` > 0): amplitude = lerp(0, strength, (sweepdistance − D)/
    sweepdistance clamped); while > 0 the sweep time advances by dt × speed and the steer
    point is rotated about the creature by sin(time) × amplitude; at 0 the time restarts at
    U(−1000, 1000) × speed.
  - **Circle**: §8.7.1.
  - Then (unless the circle FallBack took over): Straight + ranged limb → hold-position
    logic: "can hold" = after-attack FallBack, FallBackUntilCanAttack, IdleUntilCanAttack,
    Wait or WaitUntilCanAttack; fall back (reversing) if it can hold, can attack and is
    closer than min(250, range × 0.25); advance (seek, weight 10) if it cannot hold, or
    cannot attack outside a hull, or is farther than 0.9 × range; hold (stop, face target)
    if it can hold; else wander with avoidance. Other cases: seek the steer point (weight
    10; path seek when indoor) unless it can attack within min(0.9 × range, 100).
    Outside a hull, avoid obstacles (weight 30, look-ahead min(D, look-ahead)) when the
    target is a character outside subs, the distance is 0, the distance exceeds the
    look-ahead, or the attack is ranged.

#### 8.7.1 Circle pattern

Skipped while a cooldown runs or an attack (other than in the Strike phase) is running.
Target size = 0 with `ignoretargetsize`, else half the larger border side of the target's
sub, or the target character's collider width (px), or 100. "Progressive" =
`maxaggression` > `startaggression`. Phases:

- **Start**: intensity = inverse-lerp(start, max, clamp(aggression × U(0.9, 1.1), start,
  max)); direction from the collider heading (in practice always +1); reset rotation,
  strike timer, block timer, break flag. Progressive: rotation speed = lerp(0.01, 0.5,
  clamp(intensity × U(0.9, 1.1))) × base speed, fall-back distance = lerp(start distance,
  start/2, …), aim offset = random vector of length lerp(max offset, 0, …); else base
  speed, full start distance, random offset up to the max. Speed × U(1 − f, 1 + f) with f =
  `circlerandomrotationfactor`. Aggression clamped to [start, max]. Melee attacks can't
  attack in this phase. Next: a target sub narrower than 1000 px with a melee limb → break
  circling, CloseIn; farther than size + start distance → CloseIn; closer than size +
  fall-back distance → FallBack; else Advance.
- **CloseIn**: within range × strike multiplier → strike timer = cooldown, Strike; else
  (not broken off) within 0.9 × start distance (ignore size) or size + start/2, and the
  target slower than the max speed → Advance. Melee can't attack.
- **FallBack**: fall back with blocking check; blocked or beyond size + fall-back distance
  → Advance. Melee can't attack.
- **Advance**: broken off or target faster than max → CloseIn; beyond size + 1.2 × start
  distance → speed ×(1 + dt) while dynamic and < 100, else CloseIn; otherwise rotate the
  steer point around the target (+ offset) by speed × dt × direction (cumulative when
  progressive); when closer to that point than (size, or fall-back distance when 0; plus
  half the fall-back distance for ranged attacks on subs) — compared as squared sim
  distance against the sim value (reproduce) — strike (melee, can attack, within size +
  fall-back) or restart; when the circling path is blocked (level ray, every 0.1 s): first
  invert the direction, then speed ×(1 + dt) while < 1, then drop the offset, then break
  circling (melee) or FallBack (ranged). Melee: no attack unless within range × strike
  multiplier while facing (dot > lerp(0.5, 0.9, intensity)) → Strike.
- **Strike**: keep moving forward; the strike timer counts down; at 0 → Start and
  aggression += `aggressioncumulation`.
- Strike multiplier: 0 if `circlestrikedistancemultiplier` < 1; 2 unless heading at the
  target (dot > 0.9); when heading: the multiplier, reduced by lerp(0, max(m − 1, 1),
  clamp(|target vx| / 10, 0, 1)) when |target vx| > 1, but not below 2. Max speed = the
  swim-fast speed × 0.3 (sub targets) or × 0.5 (speed limits applied).

### 8.8 Target limb

From the target character's limbs of the attack's `targetlimbtype` (all limbs when None or
when none of that type exist), skipping severed and hidden limbs: the smallest squared
distance to the attack limb ÷ max(limb `attackpriority`, 0.1).

### 8.9 Executing (`UpdateLimbAttack`, then the limb, §9)

When it can attack, after aiming (§8.10):

1. No target or no attack → false. The active attack = this attack (§9.6).
2. Wall-target switch (§7.2) → true.
3. No damageable target → false.
4. Ranged with `requiredangletoshoot` > 0: the first aim limb must point within it, else
   true (wait).
5. Creatures that can interact and have an inventory use the item in the attack limb's slot
   (right hand, left hand, head): aim first when required (§8.10; can't shoot yet → true),
   then shoot/use it.
6. Press the attack input (for client replay). If the attack is not running yet:
   **[server]** send a "set attack target" event (§19) when 0.5 s passed since the last one
   or the target, attack limb or target limb changed; **[client/single]** play the attack
   sound (max once per 3 s).
7. Run the limb attack (§9). On a hit: if the cooldown started, set the aim timer to
   min(cooldown, 1.5) × U(0.75, 1.25); latch onto a character target (§15.3); melee hits on
   a living target that did damage add memory priority (damage / target health after the
   hit) × `aggressiongreed` (halved for non-characters; structures' health is their max
   health); a melee hit that did no damage or killed the target lowers the priority by
   max(half, 1) and returns "still worth it" = priority > 1.
8. A false result → ignore the target. If it could not attack but an attack is running,
   the attack timer is reset (§9.1).

### 8.10 Ranged attacks and held weapons

- Pointing: forward = the limb's rotation corrected by its sprite orientation and facing;
  the angle to the target (degrees) must be ≤ `requiredangle` (validity) and ≤
  `requiredangletoshoot` when > 0.
- Aiming limbs: `aimwithlimbs` indices (or the attack limb when empty or "−1"); each turns
  toward the target with `aimrotationtorque` when > 0; the aim input is pressed whenever a
  ranged attack is the attack limb (also replayed on clients).
- Held weapons (`Aim`): cursor = target (+ sway: forward × distance/2 × `swayamount`
  rotated by sin(time × `swayfrequency`)/2); no line of sight → aim timer 1.5 ×
  U(0.75, 1.25), not ready; the aim timer must run out; then ready when within the
  distance-scaled angle (π/4 × lerp(1, 0.1, (d − 300)/700)) or closer than 300 px and a ray
  (characters, walls, level, blocking items) hits the target, its sub, a hostile character
  (or one attacking the owner), or an item damaged by projectiles (or a holdable one).

### 8.11 Breaking doors on the path

With door breaking and a valid path, when the target is not in the creature's hull: the
first blocking item with condition > 0 on the current node → select it (keeping the memory
priority), Attack, drop the attack limb; else the door of the current or next node that
cannot be traversed and (the creature is not in a sub of its own team or has no access) →
select it the same way. Also used while eating and escaping.

---

## 9. The limb attack (attack code side)

What the AI decides: target, attack limb, attack position, distance, target limb. What the
attack code does (per update while the AI calls it):

### 9.1 Attack timer

The attack is "running" from the first call; the timer grows by dt; when it reaches the
duration the attack ends (timer and after-attack timer reset) and the cooldown starts
(§9.3) — a miss costs a full cooldown. A hit also ends it and starts the cooldown.
Resetting the attack timer (AI could not attack) does not start a cooldown.

### 9.2 Hit detection

Distance d = the AI's distance (or the limb–position distance in display units).
- **Distance**: when d < damage range, cast a visibility ray from the limb to the attack
  position (sub space when the target is in a sub and the limb is not). Hit when: the
  target is an item and the ray hits that item, or the target is a **door** (no blocking
  test for doors); the target is a structure and the ray hits a structure or that
  structure's sub; otherwise when the ray hits nothing.
- **Contact**: hit when the limb body touches one of the target's bodies (a character's
  non-severed limbs; a structure's bodies, or its sub's outer body when the limb is outside;
  an item's body).
- **None**: always executes.
- No damage target → no hit.

### 9.3 Cooldowns

On execution or expiry: for non-player attackers, random part = lerp(−c·f, c·f, Value())
with c = cooldown and f = `cooldownrandomfactor` (one unsynced draw even when f = 0), timer
= cooldown + random part; secondary timer = secondary cooldown + lerp(−s·f, s·f, Value())
(a second draw). Players: plain values. Each limb's timers count down by dt in the limb
update (clamped at 0). The AI's "until-can-attack" rules use the secondary timer.

### 9.4 Execution and forces

- Execution happens on the authority (or the controlling client): the attack's damage
  multiplier is reset and multiplied by 1 + the natural melee/ranged attack stat; a
  character target with a target limb gets the limb form, others the entity form
  (`attacks-and-explosions.md` §5.1–§5.2) with dt = 1 and the hit position = the attacking
  limb's position; items not `damagedbymonsters` take nothing. Then the attack timer resets
  and the cooldown starts. **[server]** an "execute attack" event at most every 0.5 s per
  limb (§19).
- Forces every call (or only on the first call with `applyforcesonlyonce`): torque
  mass × facing × `torque` × the limb's attack force multiplier, and a linear impulse
  mass × `force` × multiplier toward the attack position (capped at the max body speed) —
  on the `applyforceonlimbs` limbs (non-severed, valid indices) or on the attack limb. The
  root force (Bézier of start/middle/end at timer/duration, eased; x × facing) × the
  character's mass is applied to the main limb every call. When a melee attack is not
  running any more, the collider is moved to the main limb if they are farther apart than
  0.1 m.
- `blink` triggers the blink of the force limbs (or the attack limb).

### 9.5 Player-controlled monsters and client replay (hooks)

Player-controlled monsters pick the valid limb closest to the cursor (root-force attacks
only when nothing else is valid) and a 1 s input cooldown (`ai-core.md` / control spec).
Clients replay AI attacks: while the attack input is held they run the limb attack with
the target from the last "set attack target" event; execution itself comes from the
server's "execute attack" event.

### 9.6 Active attack

The last attack the AI ran stays "active" for its duration after the last call; physics
uses its `submarineimpactmultiplier` for impacts (`physics.md` §6.3, example D).

---

## 10. Being attacked (`OnAttacked`)

Called by the damage code after the damage is applied and before the attacker is added to
the attackers list (`character-health.md`); also for "virtual" karma damage. The damage
code has no client check, so it also runs on clients that apply damage themselves (e.g. an
"execute attack" event, §19): there the AI update does not run, but memory changes and the
state setter's side effects (§4.1) do, until the server's next status overwrites the state.
Every call:

1. Reaction time r = U(0.1, 0.3); target timer = min(timer, r). Release stuck limbs. Any
   damage > 0 detaches a latch (reset, cooldown 1 s) — "was latched on a sub" is noted
   before.
2. No attacker, removed or dead → done.
3. The attacker's memory (created, kept alive) gains damage / max(current vitality, 1) ×
   `aggressionhurt`. Damage ≥ `damagethreshold` releases dragged targets (snap the attack
   limb's rope; creatures that can interact snap held items' ropes).
4. Was latched → Escape, avoid timer = `avoidtime` × 0.5 × U(0.75, 1.25), select the
   attacker unless friendly; done. In Flee → select the attacker unless friendly; done.
5. Unfriendly attacker and damage > 0: "can attack" = (same sub as the creature and can
   attack characters) or (attacker in a sub and can attack walls).
   - can attack: in PlayDead, 50 % (unsynced) chance to ignore it entirely (done); in
     PlayDead or Hiding select the attacker and Attack.
   - `attackwhenprovoked` and can attack: un-ignore the attacker; husks → the `husk`
     tag's entries, others → the attacker's entries changed to Attack with priority 100
     (§11.1).
   - else, no entry for the attacker's species: husk → `husk` entries to Attack (or
     Escape when it can't attack); an enemy-AI attacker that is stronger/weaker/equal
     (combat strength) → its entries to Attack/Escape unless the creature has a
     `stronger`/`weaker`/`equal` entry respectively; any other attacker → Attack/Escape.
   - else, can attack, human attacker with matching entries: every Aggressive or
     PassiveAggressive entry turns the attacker's entries to Attack, priority 100.
6. Retaliate = unfriendly, not the selected target, same sub; gunfire avoidance =
   `avoidgunfire` and a different sub. In Attack with an attack running or a cooldown
   running: no retaliation; with an attack running, no avoidance.
   - Retaliate: every limb's cooldown timer ×= r (a quick counter-attack).
   - Else avoidance with damage ≥ `damagethreshold`: Escape, avoid timer = `avoidtime` ×
     U(0.75, 1.25), select the attacker.
7. max(health %, 0) below the flee threshold: Flee, avoid timer = `minfleetime` ×
   U(0.75, 1.25), select the attacker. The clamp matters: health % is negative while a
   creature with a negative min vitality (husks: −100) is alive and unconscious, and the
   original clamps it to 0 in both flee checks (here and §3 step 9), so threshold 0 never
   flees.
8. A pet whose owner uses the human AI: the owner reacts as if attacked (`ai-human.md`).

Retaliation and avoidance draw no extra random beyond step 1 and the avoid timer.

---

## 11. Temporary target-state changes and AI triggers

### 11.1 Changing a character's entries (`ChangeTargetState(character, state, priority)`)

Marks "states changed" and restarts the state-reset timer (10 × U(0.75, 1.25) s).

- Unless this creature is a pet and the target is human: change the entries for the
  target's **species name** (§11.2) with "ignore attacks if not in the same sub" = the
  target is not human.
- Human targets: priority := the highest priority of the `human` entries if any; for Attack
  or Escape also change `weapon` and `tool`; for Attack, when the target is in a sub and the
  creature is outside and can break doors or walls: `room` at half priority, `wall` at
  half priority (if it can attack walls), `door` at half priority (if it can break doors
  and is an aggressive boarder); and (not a pet vs human) `provocative`, existing entries
  only.

A tag form (`husk`) changes that tag's entries the same way.

### 11.2 Changing a tag's entries (`ChangeParams`)

- No entry with the tag: unless "only existing" or a temporary entry with that tag already
  exists, add a new entry (state, priority or 10) and remember it as **temporary**.
- Existing entries: priority = max(current, given) when given; state set; for Attack also
  set `ignoreifnotinsamesub` as requested and clear `ignoreinside`, `ignoreoutside`,
  `ignoretargetinside`, `ignoretargetoutside`, `ignoreincapacitated`. The tag is
  remembered as **modified** (first time only).

### 11.3 Restoring (`ResetOriginalState`)

When the state-reset timer runs out in Idle/Patrol: clear the flag; for every modified tag
that still has entries: forget it; if a temporary entry with the same tag exists, remove
**all** temporary entries; reset the **first** entry of that tag from its XML element
(§11.6) — and, if it was the current entry or the state is Idle/Patrol, drop the target and
set state and previous state to Idle. Consequence: temporary entries (e.g. `room` added to a
hammerhead that was shot) live until a later change makes that tag "modified" and a reset
runs (reproduce).

### 11.4 Monster missions

When a monster mission spawns its monsters and a monster has
`enforceaggressivebehaviorformissions` (default true): its flee threshold becomes 0 and
every entry in Avoid, Escape, Flee or PassiveAggressive becomes Attack — except entries
tagged `engine`.

### 11.5 AI triggers (`<AITrigger>`, `status-effects.md` §2.9, §11.6)

- Launch: ignored when that trigger object is already triggered or active here. If an
  active trigger already holds the current entry: the new trigger needs
  `allowtooverride`, and an active trigger on the current entry with
  `allowtobeoverridden` is removed; otherwise ignored. The trigger starts (duration ≤ 0 =
  permanent), is stored with the **current entry**, and that entry's state becomes the
  trigger's state (priority unchanged). No current entry → the trigger is stored but
  changes nothing.
- Every update: non-permanent triggers count down; when one ends its entry is reset from
  XML (as §11.3) and, if it was current or the state is Idle/Patrol, the target is dropped
  and the state set to Idle.
- Target updates may run during an active trigger even while the avoid timer runs (§3
  step 9).
- The trigger object belongs to the status effect that carries it, so its "triggered"
  flag is shared by every character that effect is applied to (reproduce per owner of the
  effect object).

### 11.6 Entry reset

Reset re-reads all properties of the entry from its XML element (values changed at run time
are discarded; temporary entries reset to the values they were created with).

---

## 12. Escape, flee and avoidance

### 12.1 Escape (states Escape, Flee; Avoid in attack range)

1. A removed target → Idle. A character target's memory gains 2 × dt ("fear").
2. Exit search (§12.2) with door breaking = can break doors.
3. If not steering through an exit: a character target in the same hull → steer away; else
   with door breaking and a valid path, a closed door on the current/next node without
   access → select it (memory priority), Attack, drop the attack limb, done.
4. No exit target: steer away from a character target; otherwise wander (avoiding leaving
   the level when outside) with avoidance (weight 5) outside.
5. Steer away = reset steering, steer along the direction from the target (straight up if
   invalid; horizontal only when inside and not in water), avoid (weight 5).

### 12.2 Exit search (base controller)

Shared with `ai-core.md` §3.8 (the owner of the base rules); summary:

- After a full search the next one waits 2 s.
- Inside a hull with path steering, when no search is pending: over all gaps of the
  creature's sub that are not room-to-room, not the current exit, not marked unreachable:
  door gaps need door access (`ai-pathfinding.md`); other gaps need open ≥ 1 and size ≥ the
  min gap size — so **breach gaps never qualify** (their open is at most 0.75); a gap whose
  flow-target hull is the creature's hull is taken at once; else the nearest. Afterwards,
  an exit in another hull whose path became unreachable is marked unreachable and the
  search restarts.
- With an exit: when outside, close (< 100 px) to an exit that is not a closed door, without
  path steering, or with an unreachable/finished path: release the secondary item, reset
  steering and path, then outside or close → steer out of the sub (from the hull centre
  through the gap, or away), else steer at the exit; "steering through" = within 250 px.
  Otherwise path-seek the exit (indoor) or seek it (weight 10).
- Without an exit: clear the search state and the unreachable list.

### 12.3 Avoid / PassiveAggressive transitions — §4.3.

### 12.4 Flee threshold

Health % = vitality / max vitality × 100. With threshold T > 0 and health below T, the
update (§3 step 9) keeps the creature in Flee only while the cause is a perceivable human or
a chaser, otherwise Idle without target; no target updates run while a target is held.
OnAttacked below T always enters Flee for `minfleetime` × U(0.75, 1.25) (the avoid timer
also blocks target updates). Both flee checks compare **max(health %, 0)** with T, so
T = 0 never triggers, even when health % itself is negative (vitality below 0 while alive,
possible whenever min vitality is negative, e.g. husks with −100, `character-health.md`
§4.2). Only these two checks clamp: the FleeTo threshold filter (§6.2) and the eating
modifier (§6.4) use the unclamped health %.

### 12.5 Being chased

A character is chasing this creature when its enemy AI has this creature selected and is in
Attack or Aggressive. Used for react distances (§4.3, §6.5) and fear (§6.4).

---

## 13. Idle, patrol, play dead, following and level bounds

### 13.1 Idle (`UpdateIdle`)

1. Play dead allowed (decided at construction) and in a sub: count the play-dead cooldown;
   at 0 switch to PlayDead. Else with `patrolflooded` or `patroldry` switch to Patrol (the
   rest still runs this update).
2. Outdoor steering and deeper than 0.75 × the crush depth (real-world depth) → steer
   straight up with avoidance (weight 5); done.
3. Follow the last target (only when asked): the selected or last target exists, the
   previous state was Attack, the creature is outside a hull, and the previous attack limb
   has no attack, or its after-attack is not FallBack, or its cooldown is over: with a
   memory, if within 50 px of the remembered location or outside the allowed zone → drop
   the target; else seek the location (weight 5) with avoidance (15); done. No memory →
   drop the target.
4. Not climbing: indoor and not in water → stand-still/wander cycle (stand still for
   U(duration) when the wander timer ran out and the min duration > 0; wander for
   U(interval) after a pause; wander = indoor wander with radius max(collider length px,
   100), `ai-pathfinding.md`); else outdoor wander (avoid leaving the level) with avoidance
   (weight 5) in water.

### 13.2 Patrol

Indoor only (else idle). A new patrol hull is searched when none is set or the path is
unreachable/finished (timer cut to ≤ 5 s); the timer then counts down. Searching: candidate
hulls of the same team's connected subs, at least 2 × the collider's larger dimension in
both sides; with only one patrol flag set, dry patrol skips hulls > 50 % water and flooded
patrol skips hulls < 80 %; dry patrol skips dry (< 80 %) hulls whose centre is more than half
a ceiling height away vertically. Weight = hull size (w + h) × distance factor (rises to 1
at 1000 px, falls to 0 at 3000) × water factor (dry: 1 − water/100; flooded: water/100).
Pick weighted (unsynced); find a path (min gap 1.5 × min gap size, node filter: flooded
nodes ≥ 80 % water or outside, dry nodes ≤ 50 %); unreachable → remove the hull, margin +0.5
(≤ 5), retry in ≤ margin seconds; reachable → follow it, next search in 30 × U(0.5, 1.5) s.
No candidate → retry in 30 s. While following an unfinished path: path-seek with that
filter; otherwise idle (with last-target following).

### 13.3 Play dead and hiding

PlayDead ragdolls the creature; perception is 0.2 (§5.1); only characters are considered
as targets; being damaged: 50 % ignore, else attack the attacker (§10). The play-dead
cooldown (initially 0) is 60 s after any non-Idle state.

### 13.4 Follow (`UpdateFollow`)

Inside with indoor steering: swim straight at a character target in a visible hull (in
water or unable to walk, non-ruin sub), else path-seek (weight 2). Outside: seek (weight 5).
Indoor with a non-dirty unreachable path → Idle and ignore. Outdoor in water: avoidance 15.

### 13.5 Swim speed indoors — §3 step 13 (clamp 5).

### 13.6 Allowed zone and returning (`SteerInsideLevel`)

Allowed zone (no level or end biome: everything): with `avoidabyss`, below the abyss start
→ go up; with `stayinabyss`, above the abyss start → down, below the abyss end → up; beyond
the level's horizontal bounds by more than the current outside-bounds margin → back in
(horizontal overrides vertical). Outdoor steering only, skipped in Attack unless already
returning: outside the zone → return direction and a return timer of 5 × U(0.75, 1.25) s;
while it runs: reset steering, steer 10 × direction, avoid (15).

### 13.7 Ladders and platforms

Ignore platforms when moving mostly downward (target movement y < −0.5 and steeper than
horizontal). With indoor steering and a current waypoint below the collider bottom
(converted between subs): ignore platforms only when the drop height is below half the
impact tolerance; when the creature cannot climb and the node is a ladder within the
collider's extent horizontally, ragdoll to drop through (at most 1 s per attempt, attempts
5 s apart). Climbing along the same ladder: vertical movement only.

---

## 14. Eating (state Eat, or after-attack Eat)

1. No/removed target → release (Idle).
2. Characters and items only (else ignore, release, drop). Mouth limb = the non-removed,
   non-severed head (or secondary-type head) closest to the target; none → content error,
   ignore, release, drop. Mouth position from the animation (`animation.md` §16.8), or the
   creature's position in simple physics.
3. Allowed distance = max(mouth body extent, min(collider extent + collider height from
   floor, 2 m)). Too far = no line of sight (§5.4), or in water the distance exceeds it, or
   on land the **signed** x difference exceeds it. Too far → seek the target (offset by
   the mouth when visible, weight 2), break doors on the path (indoor) or avoid (15).
4. Close: a character target is selected (grabbed; the animation eats it, `animation.md`
   §16.8, which also severs limbs, removes the fully eaten body and tells the pet behaviour);
   an item within the item's extent horizontally and the collider extent + height from
   floor vertically is pulled in (body: velocity ×0.9 − 0.25 × direction; no body: the
   mouth limb is pinned to it with the "using item" animation), marked as eaten now, and
   damaged by 0.02 × `eatingspeed` per second (legacy item damage, per-dt), with OnEating
   effects on both; when its condition reaches 0 and it has no repair component, the pet
   is told (only on the transition) and the item is removed. Items farther away get a pull
   force on the mouth limb (max 5 m/s). Steer toward the target (3 × direction) and, on
   ground or in water, push the collider (×50 mass, max 10 m/s).

---
## 15. Latching (`LatchOntoAI`)

### 15.1 `<latchonto>` attributes

| Attribute | Default | Meaning |
|---|---|---|
| `attachtowalls` | false | Latch onto level (cave) walls while idle outside. |
| `attachtosub` | false | Latch onto submarine walls (wall targets); also grants "can attack walls" (§2.6). |
| `attachtocharacters` | false | Latch onto a character after a hit. |
| `mindeattachspeed`, `maxdeattachspeed` | 5, 8 | Sub speed (m/s) band for random detaching; max is raised to ≥ min. |
| `maxattachduration` | −1 | > 0: detach after this many seconds. |
| `cooldown` | 2 | No re-latching for this long after a detach check. |
| `damageondetach` | 0 | Internal damage when shaken off. |
| `detachstun` | 0 | Stun when shaken off. |
| `localattachpos` | 0,0 | Attach point on the attach limb (px). |
| `attachlimbrotation` | 0 | Degrees added to the limb angle (× facing). |
| `weld` | true | Collider joint: weld (true) or a motorised revolute joint (false). |
| `freezewhenlatched` | false | After 5 s latched to a static body, zero all limb velocities every update. |
| `attachlimb` | main limb | Limb name (case-insensitive) or limb type; fallback main limb. |

Unknown attributes (e.g. the crawler's `offset`) are ignored. The latcher detaches when its
character dies.

### 15.2 State

Target sub, target wall, target character, target body, attach position (sim, in the target
sub's space for walls), surface normal, joints, attach cooldown, detach-check timer,
latched duration, the facing the joints were made with.

### 15.3 Setting the target

- Wall (from §7.1, only with `attachtosub`, wall in a sub): reset, then target = that wall,
  its sub and the sub's physics body, with the given point and normal.
- Character (after a hit, §8.9; only with `attachtocharacters` and the same sub): reset,
  target = the character's main limb body, normal = from the target toward the creature.
- Level wall cell (only with `attachtowalls`): reset; the first cell edge crossed by the line
  from the creature to the cell centre gives the point and its normal.

### 15.4 Update (each decision update, full physics only)

1. Detach (reset) when the character target is in another sub than the creature, or when
   the creature is inside a sub while the target is a sub (wall).
2. While attached: latched time += dt; freeze option; when the attach limb's facing differs
   from the joint's, mirror the first joint's local anchor x and reference angle; any joint
   whose anchor is more than 10 m from its limb body → detach (reset). Character target: no
   attack limb → detach (cooldown 1 s); target farther than 2 × the attack's damage range
   from the attack limb → detach (cooldown 1 s); else register as one of the target's
   latchers.
3. Cooldown and detach-check timers count down.
4. Character target: the attach point follows the creature. The published attach position
   = the point (+ the target sub's position when the creature is outside it), when not zero.
5. By AI state:
   - **Idle**: with `attachtowalls`, outside a sub, in a level, not attached: every 5 s look
     at the level cells around the creature (search depth 1) and take the nearest
     crossing point (line creature → cell centre, first crossed edge per cell) within
     200 m; then, or in other cases (no wall latching) clear the point. No point/body →
     release (no reset). Cooldown over: within 1.2 × max(collider radius, width, height)
     of the point → attach and stop steering; else release and steer to the point (seek,
     with weak avoidance: look-ahead 1, weight 0.1). Cooldown running but attached → stop
     steering.
   - **Attack, Aggressive**: unless steering through a gap, no point, neither sub nor
     character latching, no attack limb, no target body, or already attached to that body:
     attach when the attack limb is within the attack's damage range of the reference point
     (the target character, or the published attach position).
   - **Other states**: detach (reset).
6. Detach check (attached, every 5 s, and immediately the first time): the cooldown is set
   to `cooldown`; with `maxattachduration` > 0 → detach (the first check is delayed by that
   duration); sub wall target: the section under the attach limb (clamped) is a passable
   hole → detach; sub speed > max → detach; between min and max → detach with probability
   (speed − min) / (max − min) (unsynced), and then also take internal damage
   `damageondetach` and stun `detachstun`, cooldown = max(2 × stun, `cooldown`). The check
   timer restarts at 5 s.
7. While attached, apply the character's **OnLatched** effects (dt).

### 15.5 Attaching

Needs an attach limb, a target body and no cooldown; already on that body → nothing; on
another → detach first (no reset). Local attach point = `localattachpos` × the limb's scale
× the ragdoll limb scale (the limb scale is applied twice; reproduce), x mirrored when the
limb faces left. Limb angle = angle of (−normal) − 90° + `attachlimbrotation` × facing,
wrapped to the limb's revolution count; the limb is placed at point + normal × |local
point|. A weld joint (frequency 10 Hz, damping 0.5, the target body kinematic for the
joint, no collision between them) ties the limb's local point to the target point. The
collider is placed at point + normal × |collider front| with angle (−normal) − 90°, and
joined by a weld (same settings) or a revolute joint with a motor (max torque 0.25). A
character target gets the latcher registered. With `maxattachduration` > 0 the detach
check waits that long. **[server]** a "latched" event (§19).

### 15.6 Detaching

Remove the joints, optional cooldown, unregister from the target character, optional reset
of the target data. **[server]** a "detached" event when it was attached.

### 15.7 Effects elsewhere

Latched on a sub: the AI cannot enter (§7.6) and cannot flip; being hit (damage > 0)
detaches with a 1 s cooldown and starts a short escape (§10); steering through a gap
detaches with a 2 s cooldown; any state change detaches. Bots treat a creature latched onto
someone else differently (`ai-human.md`).

### 15.8 Forces a creature puts on the submarine

Checked against the reference (spec review 2026-12-21):

- **Latch joints push nothing.** Both latch welds (limb and collider) use the "body B
  infinite mass" option (`physics.md` D32), with the sub as body B, so inside those joints
  the sub has no inverse mass and gets **no impulse**; the creature alone is corrected.
  The two welded bodies do not collide with the sub either (connected bodies do not
  collide). Only the motorised revolute collider joint (`weld` = false; no vanilla
  creature found in the Humpback examples uses it, the crawler uses the default weld)
  transmits forces to the sub.
- **Drag grows while latched.** The sub's drag (`physics.md` §6.4) adds, for every joint on
  the sub body whose other body is a **limb**, that limb's character mass / 5000 to both
  coefficients. The collider is not a limb, so a welded crawler counts once: 23.1 kg →
  +0.00462 (horizontal 0.01 → 0.01462, vertical 0.05 → 0.05462).
- **Contacts push.** The creature's other limbs, and a creature that is not latched, touch
  the hull as ordinary bodies (`physics.md` §6.7), and the contact impulses act on the sub
  as in any Box2D contact. A swimming creature's collider is pulled halfway (t = 0.5 per
  tick, less when not facing the movement) toward its target movement every tick
  (`animation.md`); pressed against a wall, each tick's approach is cancelled by the
  contact, so the push is up to about m_collider × 0.5 × |movement| × 60 per second —
  ≈ 350 N per 1 m/s of movement for the crawler's 11.7 kg collider (derived upper bound;
  the pull joints of the limbs add to it).
- **Scale.** Humpback's body mass is at least 25 751 kg (hull fixtures alone: 257.51 m² ×
  density 100; walls, doors and static items add more). Starting from rest, a constant push
  F moves it ≈ F × t² / (2 M) while drag is negligible: **several hundred px per minute
  (3–6 m) correspond to a net push of only ≈ 40–90 N.** A crawler pushing against the hull
  can produce that easily in the original as well; a crawler hanging from its welds
  should produce much less (only its free limbs touching the hull). Without any creature,
  the neutralised ballast leaves b ≈ 0.000013 (`physics.md` §6.4.1): ≈ 0.23 m (23 px)
  upward in the first minute.

So drift from a **pushing** crawler is expected physics; drift of that size from a
**latched** crawler whose free limbs do not press on the hull points to a force path that the
original does not have (UNVERIFIED 4 gives the check).

---

## 16. Swarms (`SwarmBehavior`)

### 16.1 Data

`mindistfromclosest` (10 px), `maxdistfromcenter` (1000 px), `cohesion` (1, stored ÷ 10),
`forceactive` (false). Element name `swarm` or `swarmbehavior`.

### 16.2 Membership

Members are set when monsters are spawned as a group (monster events, monster missions,
end-mission minions, status-effect spawns that complete a group): every spawned AI character
with swarm behaviour gets the same member list (including itself). Every update (§3 step
12): members that died, were removed, or flee are removed for good; each remaining member
is active unless it is AI-disabled and remote-controlled, is the locally controlled
character, or its own swarm is not active. A swarm is active when forced, or when the
creature is Idle and not in a hull. Steering needs more than one active member.

### 16.3 Steering

Over all members: centre of mass of the members' positions; nearest other member. Closer
than the minimum → steer away from it (+x when exactly on top); else farther than the max
from the centre → seek the centre with weight (distance − max)/10. Cohesion > 0: add the
members' average target movement × cohesion.

### 16.4 Target sharing

A swarm member's target value is halved for each other member that already has that target
selected (§6.4), so swarms spread over targets (decoys excepted).

---

## 17. Pets (`PetBehavior`)

### 17.1 `<petbehavior>` attributes

`maxhappiness` 100, `unhappythreshold` (25 % of max), `happythreshold` (80 % of max),
`hidestatusindicators` false, `maxhunger` 100, `hungrythreshold` (50 % of max),
`happinessdecreaserate` 0.1/s, `hungerincreaserate` 0.25/s, `playforce` 15, `playcooldown`
5 s, `toggleowner` false. Start: happiness and hunger at half their max. Children:
- `eat`: `tag`, `hunger` (−1, added on eating; negative feeds), `happiness` (1), `priority`
  (100), `ignorecontained` (true), `requiredhunger` "0-100" (min-max; malformed parts keep
  0/100);
- `itemproduction`: `requiredhappiness`, `requiredhunger` ("0-100" ranges), `rate` (0.016),
  `hungerrate`, `invhungerrate`, `happinessrate`, `invhappinessrate` (0), and `item`
  children (`identifier`, `commonness` 0; an empty or unknown identifier gives no prefab).

### 17.2 Team and targeting

Pets are FriendlyNPC (§1.2). Their perception always tests visibility when either side is
in a sub (§5.2). Target tags for pets follow §6.1 (owner, hostile, pet relations).

### 17.3 Provocation and defending the owner

- Provoked by X (with `attackwhenprovoked`): X has done damage to the pet (attackers list);
  an unfriendly X always provokes; a friendly bot provokes only while it is attacking the
  pet; a friendly player provokes from 10 damage on.
- "Attacking the owner": X is conscious, not handcuffed, and X's AI is attacking the owner,
  or the owner's AI is attacking X.
- Changing target states never turns a pet against humans as a species (§11.1).
- Non-owners cannot drag a pet that is in an aggressive state and not incapacitated (they
  are deselected).
- When a pet is attacked, an owner using the human AI reacts as if attacked (§10 step 8).

### 17.4 Needs update (every character update, before the AI decision)

1. Dead or removed → nothing.
2. The non-owner drag rule (§17.3).
3. Play hop: while within the first second after playing, stay ragdolled until the main
   limb falls back to within 3 × its extent above the starting height (falling); after that
   second stop ragdolling. The play timer counts down.
4. **Clients stop here.**
5. Owner dead or removed → no owner. Hunger += rate × dt, happiness −= rate × dt (clamped
   to [0, max]).
6. Foods: hunger within a food's range → make sure an Eat entry for its tag exists (use the
   **last** existing entry with that tag, else add one) and set it to Eat, the food's
   priority and `ignorecontained`; outside the range → **remove** the remembered entry
   (even one that came from the XML).
7. Hunger ≥ 99 % of max → internal damage 8 × dt on the main limb (starving).
8. Being dragged (selected by someone) → ragdoll and remember the height (play hop rule).
9. Item production: for each producer whose happiness and hunger are within its ranges:
   rate = base + happinessrate × h + invhappinessrate × (1 − h) + hungerrate × g +
   invhungerrate × (1 − g), with h, g the positions within the ranges (0–1; a zero-width
   range divides by zero); its timer (start 1) decreases by rate × dt; at ≤ 0 reset to 1 and
   draw r = U(0, Σ commonness) (unsynced); walk the items accumulating commonness and spawn
   the **first item with a prefab** whose running sum ≥ r (an earlier prefab-less entry
   passes the pick on to the next one).

### 17.5 Eating, playing, status

- Eating: an item fully eaten (§14) or a character fully eaten (`animation.md` §16.8) tells
  the pet: the first food whose tag matches one of the item's tags (or `dead` for a dead
  character) adds its hunger and happiness; **[client]** happy sound.
- Playing (a friendly character interacts): ignored while the play timer runs or the player
  is not on a friendly team; with `toggleowner` the owner playing again clears the owner,
  otherwise the first player becomes the owner; play timer = cooldown; ragdoll; happiness
  +10; main limb velocity +(0, `playforce`); remember the height. **[client]** happy sound
  with an owner, unhappy without.
- Status indicator (hidden with `hidestatusindicators`): hungry above the hungry threshold,
  else happy above the happy threshold, else sad below the unhappy threshold, else none.
- Display name: the written name of a name tag in the pet's inventory, if any.
- Spawned from an item held in a character's inventory (status effect spawn), the pet's
  owner is that character.

### 17.6 Persistence (campaign creatures)

Creatures (non-human, alive, in a sub, not "force saved in outpost") are saved with the
campaign only when they are in a player sub, or outside but owned by a player-team
character. Pets save `ownerhash` (on the creature element, the owner's info identifier, 0
none) and a `petbehavior` child with `hunger` and `happiness` (invariant "G" format); load
restores them (defaults 50) and finds the owner by that hash. A pet whose owner is a living
friendly NPC is saved with the outpost instead. Loading into a different sub than saved
places pets at their owner (if in a player sub), otherwise at a waypoint (campaign spec).

---

## 18. Randomness

All draws use the unsynced stream (`random.md`) except the AI element choice.

| Draw | Where |
|---|---|
| AI element weighted pick; one uniform pick per `chooserandom` | dedicated generator `StringToInt(seed)` (§1.2) |
| Play-dead decision `Value()` | construction, when the probability > 0 |
| Target timer U(0.75, 1.25) | every completed target update |
| Reaction time U(0.1, 0.3) | every `OnAttacked` call |
| Avoid timers U(0.75, 1.25) | escape from Avoid/PassiveAggressive, latched hit, gunfire, flee |
| Play-dead 50 % `Value()` | hit while playing dead and able to attack back |
| Attack limb re-selection U(0.9, 1.1); `randomattack` weighted pick | attack update |
| Cooldown random part and secondary part (2 × `Value()`) | every executed or expired AI-driven attack (§9.3) |
| Aim timer U(0.75, 1.25) | after a hit with cooldown; no line of sight while aiming |
| Ignore timer U(0.75, 1.25) | every ignore |
| State reset timer U(0.75, 1.25) | target-state changes; entering Idle while changed |
| Observe timer U(0.75, 1.25) | every target change with a current entry |
| Return-to-level timer U(0.75, 1.25) | each update outside the allowed zone |
| Sweep restart U(−1000, 1000) | sweep with zero amplitude |
| Circle: intensity U(0.9, 1.1) (twice when progressive), offset vector, speed spread | circle Start phase |
| Patrol hull weighted pick; patrol interval U(0.5, 1.5); stand-still and wander timers | patrol / idle |
| Gap nudge U(−0.5, 0.5) | tight-gap steering from inside |
| Latch detach `Range(0, 1)` | detach check in the speed band |
| Pet production `Range(0, Σ)` | production tick |
| Base controller hull-visibility timer | construction (`ai-core.md`) |

Since the AI runs only on the authority, none of these needs to match clients; replays of
the original need the same order per creature (test plan §23).

---

## 19. Network and save hooks

**[server → client]** (formats in the networking spec):
- Character status (on its health-update schedule): a flag "has enemy AI", the AI state as a
  byte, a flag "is pet", and for pets happiness and hunger as bytes =
  (int)(value / max × 255). Clients assign the state through the state setter, so the side
  effects of §4.1 run on clients too (detach latch, release eaten character, attack sound);
  clients set pet values back as byte / 255 × max.
- "Set attack target" event (§8.9 step 6): attack limb index (255 = none/removed), target
  entity id, target limb index (255 = none), and a position — which is the **attacker's own
  sim position**, not the attack position (reproduce). Clients store it and replay the limb
  attack while the attack input is held, and play the attack sound.
- "Execute attack" event (§9.4): same layout with the attack position; clients execute the
  attack locally (not for the character they control).
- "Latch" event: latched flag; when latched: the creature's sim position, surface normal,
  attach position, the level wall cell index (−1 for none), and one entity id (the wall if
  any, else the character, else none). Clients set the target (character, structure, or the
  level cell by index) and attach, teleporting the collider to the sent position. Unlatched
  → detach without reset.
- Inputs (attack, aim, ragdoll) travel with the character's input state (`ai-core.md`).

**Save:** no enemy AI state is saved; pet data only (§17.6).

---

## 20. Constants

| Value | Meaning | § |
|---|---|---|
| 1 s × U(0.75, 1.25) | target update interval | 6.7 |
| 1 s, 0.5/s, 0.25/s, 0 | memory fade interval and rates (other / last / selected) | 6.8 |
| 10, [1, 100] | memory start/keep-alive priority, clamp | 6.8 |
| 100 | default explicit selection priority | 6.8 |
| 3 s × U(0.9, 1.1) | attack limb re-selection | 8.4 |
| 10 s | reach timeout; ignore time (× U(0.75, 1.25)); state-reset cooldown (× U) | 8.7, 6.9, 11.1 |
| 60 s, 0.2, ×1.5 | play-dead cooldown, perception while playing dead/hiding, right after | 13.3, 5.1 |
| 2/s | fear (memory gain while escaping a character) | 12.1 |
| 5 | max value modifier (walls, doors) | 6.4 |
| 200 / max health | wall preference | 6.4 |
| ×1.1, ×0.9, 100 px | current-target stickiness, remembered-target distance, distance floor | 6.5, 6.6 |
| clamp(excess / 100, 2, 3) | other-floor distance factor | 6.6 |
| ÷2, ×0.5, ×0.1 | same hull; other sub; non-outpost when prioritising the outpost | 6.4, 6.6, 6.7 |
| lerp(1, 5, ‖dx‖ / 10 000), ×5 | sub-centre preference; circle off main sub | 6.6 |
| clamp(length px × 10, 1000, 5000) | outdoor level-blocked check distance | 6.7 |
| 500–5000 px, +100/s | steering buffer for path-finding entry | 3 |
| 5 | indoor swim speed cap | 3 |
| 2000 px, 2 × front | blocked-approach check range and ray length | 8.7 |
| min(0.9 × range, 300); min(0.9 × range, 100) | indoor pursue margin; outdoor close-enough | 8.7 |
| min(250, 0.25 × range), 0.9 × range | ranged hold: fall-back and advance distances | 8.7 |
| 5 × range | reach timeout window | 8.7 |
| 1000 px, × 3 | attack limb max distance (max(range × 3, 1000)) | 8.3 |
| ×10 | in-range melee preference | 8.3 |
| 0.01 | ranged too-close floor factor | 8.3 |
| 50 px | root-motion attack max vertical offset; reached-memory radius | 8.2, 13.1 |
| 0.1 s | circle/fall-back block check | 8.6 |
| 0.01 / 0.5 × base | circle min/max rotation speed (progressive) | 8.7.1 |
| 1000 px | narrow-sub width for breaking circling | 8.7.1 |
| 0.9, 1.2, 0.5 | circle close-in start fraction, advance limit, fall-back min fraction | 8.7.1 |
| 0.3, 0.5 | circle max target speed factors (sub, other) | 8.7.1 |
| 2, 0.9, 10 | strike multiplier floor, heading dot, target speed scale | 8.7.1 |
| 300 px, π/4, 1000 px | held-weapon aim: min distance, base angle, falloff end | 8.10 |
| 1.5 s × U(0.75, 1.25) | aim timer | 8.10 |
| 0.2 s | line-of-sight cache | 5.4 |
| 0.5 s | min interval of set-attack-target and execute-attack events | 8.9, 9.4 |
| 0.1 m | collider snap to main limb after a melee attack | 9.4 |
| 2 m, 0.02 × eating speed, ×50, 10 m/s, 5 m/s, 0.9 / 0.25 | eating reach cap, item damage rate, pull forces | 14 |
| 2 s, 100 px, 250 px | exit search interval, close-to-exit, steering-through-exit | 12.2 |
| 5 s × U(0.75, 1.25), ×10, 15 | return to level | 13.6 |
| 0.75 | crush-depth fraction for steering up when idle | 13.1 |
| 1 s, 5 s, impact tolerance / 2 | ladder drop: max ragdoll time, interval, max jump height | 13.7 |
| 5–30 s, U(0.5, 1.5), 1000/3000 px, 80 %/50 % | patrol timing, distance preference, water limits | 13.2 |
| 5 s, 200 m, 1.2, 10 m, 5 s, 10 Hz, 0.5, 0.25 | latch: wall search interval and range, attach reach, broken-joint distance, detach checks, joint settings, motor torque | 15 |
| 10, ×255 | pet friendly provocation damage, status byte scale | 17.3, 19 |
| 99 %, 8/s | pet starvation threshold and damage | 17.4 |

---

## 21. Worked examples (Humpback, real install values)

Common setup: Humpback (`Humpback.sub`, recentring offset 0 — `submarine-format.md`
§7) at rest (velocity 0), so coordinates below are sub-local px (y up). AI-target ranges
(`ai-core.md`): hulls see 1000 px at rest (lerp(1000, 5000, speed/10)), walls 1000
(lerp(1000, 4000, …)), doors and hatches 1500 (static); engines off, sonar passive,
turrets idle (their ranges are 0), crew standing still (a human's sight range ≈
clamp(√10.76 kg × 150, 250, 1000) = 492 px and sound 0). Every memory is new (priority 10,
no ×0.9), no swarm mates, no other friendly attackers. Values are §6.6 step 6.

Relevant Humpback entities (rect = x, top y, w, h): bilge hull 570 (−336, −328, 800, 128),
centre (64, −392); airlock 567 (1152, −72, 208, 272), centre (1256, −208); airlock access
568 (464, −72, 688, 256); bottom shell `shella0deg` 90 (−352, −454, 1091, 96), max health
200, body height 72, 12 sections, centre (193.5, −502); `Shella18deg` 99 / 105 centres
(−526, −443) / (930, −443); `shella0deg` 135 centre (1653, −374); airlock bottom hatch
`hatchwbuttons` 396 (1200, −327, 128, 49), centre (1264, −351.5), gap 410 linked only to the
airlock (outdoor), health 100; airlock–airlock access door `doorwbuttons` 261 centre (1144,
−224) (room-to-room); the two `shellacap0degb` 106/107 flanking the hatch have
`noaitarget` (no AI target).

### 21.1 Crawler outside the Humpback

Crawler (§2.5) spawned at (200, −1300), the `chooserandom` gave it the `attachtosub="true"`
latch. Capabilities: walls yes (latch + 35 structure damage), doors yes (item damage 10,
type Structure), items yes, characters yes; ragdoll True + aggressive boarder → tries to
get inside. Sizes: min gap 65 px, holes needed 1.

**Perception and values** (sight 1):

| Candidate | Distance | Perceived (range) | Entry | Modifier | Value |
|---|---|---|---|---|---|
| bilge hull 570 | 918.1 | yes (1000) | room 30 | 1 | 30 × 10 / √918.1 = **9.90** |
| wall 90 | 798.0 | yes (1000) | wall 15 | 200/200 = 1 | 150 / 28.25 = 5.31 |
| hatch 396 | 1425.4 | yes (1500) | door 5 | 1 + 0 × 4 = 1 | 50 / 37.76 = 1.32 |
| walls 99, 105 | 1123, 1126 | no | | | |
| engineering, airlock hulls | 1146, 1519 | no | | | |
| crew (engineering, ≈ 1070) | | no (492) | | | |

Winner: the bilge hull, state **Attack** (room entry). Target timer 0.75–1.25 s.

**Wall target**: ray (200, −1300) → bilge centre (64, −392) meets wall 90's lower surface
(y = −538) at x = 200 − 136 × 762/908 = 85.9 → section ⌊(85.9 + 352)/96⌋ = **4**
(x 32…128). No damage yet, so section 4 stays. Point (80, −502) moved by half the body
height along the normal (0, −1) → wall target **(80, −538)**; latch target set to the same
point and normal. The wall has an AI target → wall target kept.

**Approach and switch**: attack limb = the hidden "Structure Attack" (the only attack valid
against a structure; the others are Character-only). Outdoor steering seeks the point
(weight 10) with avoidance while farther than 300 px. The AI is ready to attack at the
attack **range** (100 px from the point), which comes before the latch can attach (the
attack limb within the **damage range**, 50 px, of the latch point). So at 100 px the
execution step (§8.9) finds the selected target (bilge) is not wall 90 and selects wall 90
instead (priority = the bilge memory's 10), Attack, attack limb cleared. The crawler is not
latched yet, so the target change drops the wall target (§4.2); from now on it aims at wall
90's centre (193.5, −502). The latch keeps its own target point (80, −538) and attaches as
soon as the re-chosen attack limb passes within 50 px of it (or of a newer point set by a
later wall-target update): head limb placed 0.4123 × 0.65 × 0.65 = 0.174 m out along the
normal, rotated by 100°, collider welded below the wall. While latched without a wall target
no new wall target is computed (§6.7), so the crawler attacks the selected target's position:
wall 90's centre while the wall is selected. If a later target update prefers the bilge
again (the bilge at d ≈ 150–230 px scores 20–25; the selected wall gets ×1.1 and gains from
gaps and greed), the latched crawler aims at the bilge centre, which is out of reach; after
10 s the reach timeout ignores the bilge, the state becomes Idle and the latch is released.
The exact sequence depends on where the limbs are (UNVERIFIED 1–2).

**Biting**: each hit: 35 structure damage to every section of wall 90 whose rect meets the
50 px circle around the attacking limb (e.g. sections 3–5 with the limb at x ≈ 80 just below
the wall). Cooldown 3 × (1 + U(−0.25, 0.25)) = 2.25–3.75 s; after-attack FallBack after a
0.2 s pause (a latched creature is held by the joint). Greed: +35/200 × 10/2 = +0.875 per hit
on the wall's memory. A section reaches a hole after 6 hits (35 × 6 = 210 → clamped 200),
≈ 15 s of biting at the same spot. A breach gap appears at the first hit (35 ≥ 20 = 10 % of
200) with open lerp(0, 0.35, (0.175 − 0.1)/0.6) = 0.044, growing with damage
(`wall-damage.md` §6.6). On each target update the wall's modifier rises ×(1 + open) per
gapped section (aggressive boarder, outside), e.g. ≈ ×1.94 after three hits on sections 3–5
(open 0.248 each); a passable hole (1 section needed) gives ×5, clamped to 5.

**Entering**: the detach check (every 5 s) sees a passable hole under the attach limb →
detach. The attack update's entry step (§7.3) finds a passable hole with a gap — in the wall
target if one exists, else the first one of the selected wall 90 — and steers through it
(only within min(1091, 96) = 96 px of the section centre, aiming at the bilge's vertical
centre); the latch gets a 2 s cooldown and the selection stays wall 90 (still outside).
Physics lets the collider through the hole (`physics.md` §6.7); the ragdoll's hull detection
moves it into the bilge; the next gap steering selects the gap's (absent) target → no
target, and the next target update picks from inside.

**Inside** (crawler at (80, −420), bilge 128 px high), a crew member in engineering at
(−100, −270): distance 234.3 ≤ 492 → perceived (player sub: no line-of-sight test);
|dy| 150 > 128 → ×clamp(0.22, 2, 3) = ×2 → d = 468.6 → value 80 × 10 / √468.6 =
**36.96**. Competing: the inner pipe wall 70 (saved max health 75 → modifier 2.667, ×15)
at d 392 → 400 / 19.80 = 20.2; wall 90 now has gaps and is an outer wall → 0 for an
aggressive boarder inside. Hulls are not targets inside. → attack the human.

**Attacking crew**: path through the room-to-room opening (gap 576) into engineering
(`ai-pathfinding.md`). In dry engineering (contexts Ground + Inside) at 150 px from the
human on the same floor: Jaw b = 1 → out of range → lerp(1, 0, (150 − 50)/(1000 − 50)) =
0.895; Jump b = 2 → in range (≤ 200) and |dy| ≤ 100 → 20 → **Jump**, aimed at the torso
(target limb type), root-motion leap (valid: same hull, target standing, |dy| ≤ 50).
After the hit (bite wounds 12, stun 1.5): cooldown 5 ± 25 %, PursueIfCanAttack with
secondary cooldown 0.01 → as soon as it expires, same target → another valid limb: Jaw
(cooldown 0) → bites every 0.5 ± 25 % s with Pursue in between; Jump stays invalid while
the target is knocked down. Greed per hit: damage / target vitality after the hit × 10.
In the flooding bilge (Water + Inside) only "Water Attack C" (range 150) is valid.

**Flee**: crawler vitality 80, threshold 10 % → below 8 health, the update keeps it in
Flee while it perceives a human or is chased (else Idle without target); a hit below 8
health starts Flee for 15–25 s. Fleeing inside looks for an exit gap: breach gaps (open ≤
0.75) never qualify, so it heads for an accessible door gap (the airlock hatch), breaking
doors on the way if needed. A crawler spawned by a monster mission has its threshold
forced to 0 and its Avoid/PassiveAggressive entries (stronger, husk, leucocyte) turned into
Attack — engine stays Avoid (§11.4).

Variant without sub latching (the other `chooserandom` branch): the same switch happens,
the wall target is dropped and never protected by a latch; it attacks wall 90's centre until
the next target update, where the bilge (d 225, ×0.9 → 21.1) usually beats the wall (d ≤ 100
→ 1.1 × 150 / 10 = 16.5), a new wall target is computed and the cycle repeats (§22 item 6).
Hits land only while the wall is the selected target (UNVERIFIED 2).

### 21.2 Mudraptor breaking in and attacking crew

Mudraptor (§2.5) outside at (1264, −1000) below the airlock (sight 1):

| Candidate | Distance | Entry | Modifier | Value |
|---|---|---|---|---|
| hatch 396 | 648.5 | door 30 | closed: 1 + 0 × 4 | 300 / 25.47 = **11.78** |
| wall 105 | 649.5 | wall 10 | 1 | 100 / 25.49 = 3.92 |
| wall 135 | 737.0 | wall 10 | 1 | 3.68 |
| airlock hull | 792.0 | room 10 | 1 | 3.55 |
| airlock access / ballast hulls | 920.8 / 924.8 | room 10 | 1 | 3.30 / 3.29 |

→ hatch, Attack. The wall-target ray hits the hatch's own door body (an item, not a wall)
→ no wall target. Contexts Water + Outside → only **WaterAttack** is valid (Jaw needs
Inside, HeadArmor/RightFoot need Ground). Hits on a door never need a clear ray: 40 item
damage per hit, cooldown 2.25–3.75 s with FollowThrough. Hatch condition 100 → 60 → 20 → 0:
memory +40/60 × 10 = 6.67, then +40/20 × 10 = 20, then (broken: health 0) −max(half, 1) →
≈ 18.3, still worth it. Broken → traversable: its modifier becomes 5 (×30 = 150); the
entry step steers through gap 410 (outdoor, 128 px > 64 px collider width; within
max(184, 100) px; the gap is narrower than the collider length 184 px, so if the collider
points more than 45° off it first backs up to turn) toward the airlock centre.

Inside the airlock at (1256, −300), crew member in the airlock access at (900, −270) behind
the closed door 261:

| Candidate | d | Entry | Modifier | Value |
|---|---|---|---|---|
| human | 357.3 | human 90 | 1 | 900 / 18.90 = **47.62** |
| door 261 | 135.4 | door 30 | inside, closed, inner: 1 | 300 / 11.63 = 25.79 |
| inner wall 134 (`ff_y_wall`, max health 75) | 122.4 | wall 10 | 2.667 | 266.7 / 11.06 = 24.1 |
| broken hatch 396 | | door | inside, open/outdoor: 0 | skipped |

→ human. The path leads through door 261, which it cannot open → the door-breaking rule
selects door 261 (memory priority kept), Attack. If the airlock is flooding (Water +
Inside) only the Jaw is valid: 13 per hit, cooldown 0.5–1.5 s → 8 hits. If dry (Ground +
Inside), at ≤ 100 px all three are in range: HeadArmor 3 × 10 = 30, Jaw 2.25 × 10 = 22.5,
RightFoot 1.75 × 10 = 17.5 (vertical limits 80/100/50 px) → HeadArmor (40 per hit,
cooldown 4.5–7.5 s).

Against the human (dry, Ground + Inside, 80 px): HeadArmor (blunt trauma 90, stun 3). Its
after-attack is ReverseUntilCanAttack with delay **0** (the later duplicate attribute),
secondary cooldown 1 × (1 ± 0.25): it swims/walks backwards for ≈ 1 s, then — same target —
switches to the best other valid limb (Jaw 22.5) and bites (cooldown 0.5–1.5 s, Pursue);
while HeadArmor's cooldown still runs, the previous-limb rule (§8.5) lets the Jaw attack
again whenever its own cooldown is 0; after HeadArmor's cooldown the 3 s re-selection picks
HeadArmor again. Greed 20: a hit of 90 on a 100-vitality human leaves 10 → +90/10 × 20 =
180 → memory clamps at **100**.

**Being shot**: a crew member (not the current target, same sub) hits it for 30, vitality
after 120 → that shooter's memory +30/120 × 300 = +75 (≥ 85). Not in Attack with a
running attack/cooldown → every limb cooldown × U(0.1, 0.3) (instant counter-attack).
`attackwhenprovoked`: `human` → Attack, priority max(90, 100) = 100; `weapon` Attack 100;
`tool` Aggressive → Attack, priority 100; `provocative` → Attack 100; no room/wall changes
(it is inside). `avoidgunfire` is false. **Flee threshold 0**: both flee checks clamp health % to ≥ 0
(§12.4), so the mudraptor never flees from damage — it fights to death. The changes revert 7.5–12.5 s
after it next becomes Idle.

### 21.3 Hammerhead against the hull

Hammerhead (§2.5) outside at (0, −1800), cannot enter (needs 2 holes, irrelevant), sight 2:

| Candidate | Distance | Range × 2 | Entry | Value |
|---|---|---|---|---|
| wall 90 | 1312.3 | 2000 | wall 80, modifier 1 | 800 / 36.23 = **22.08** |
| wall 99 | 1455.4 | 2000 | wall 80 | 800 / 38.15 = 20.97 |
| wall 105 | 1645.1 | 2000 | wall 80 | 19.72 |
| wall 91 | 1884.5 | 2000 | wall 80 | 18.43 |
| hatch 396 | 1922.5 | 3000 | door 80 | 800 / 43.85 = 18.25 |
| docking hatch 394 | 2346.0 | 3000 | door 80 | 16.52 |
| nav terminal (sonar, only while pinging: sound up to 8000) | 2573.7 | | sonar 10 | 1.97 |
| crew | ≥ 1650 | 984 | human 50 | not perceived |

Wall modifiers are 1 because 200/200 and no gaps; the hatch is outdoor and closed (no ×5 —
not an aggressive boarder). → wall 90, Attack (the entry pattern is Straight, so no
sub-centre weighting).

**Wall target**: ray (0, −1800) → (193.5, −502) meets y = −538 at x = 193.5 × 1262/1298 =
188.1 → section ⌊540.1/96⌋ = **5** (x 128…224) → point **(176, −538)**, normal (0, −1).
The hammerhead has no latch → nothing else.

**Attack**: the only valid attack against a structure is NoseAttackStructure (claws and
NoseAttackCharacter are Character-only). It is chosen even far away (score 0 beyond 1000 px,
still the only one). Approach at run speed (no cooldown running), seek weight 10, obstacle
avoidance (weight 30) while farther than 445 px (look-ahead 4.45 m). Sub at rest → no lead
margin. Within 200 px of the point it attacks; the hit registers as soon as the nose limb is
within 150 px and the ray to the point meets a structure. 90 structure damage to every
section whose rect meets the 150 px circle around the nose (e.g. sections 4–6 with the nose
≈ 150 px below section 5), and the impact of the head against the sub uses ×3
(`physics.md` example D). Greed: +90/200 × 10/2 = +2.25 (memory 12.25).

**Retreat and repeat**: cooldown 10 × (1 + U(−0.1, 0.1)) = 9–11 s, after-attack FallBack
with no delay: the attack vector is captured at the first fall-back update and the creature
swims along its reverse at walking speed, avoiding obstacles, for the whole cooldown. If it
gets out of perception range (≈ 2000 / 0.9 = 2222 px from the wall centre while
remembered), the target is lost: Idle, and since the last attack's after-attack is FallBack
with the cooldown still running it only wanders; when the cooldown ends it seeks the
remembered wall position (weight 5) and re-acquires the wall. Each new wall target looks at
sections ±2 around the ray hit and takes one with more damage than the hit section → it
keeps pounding the damaged area: 90 → 180 → 200 (holes in sections 4–6 after three passes,
≈ 30 s plus travel). Once the ray meets a hole section (the hammerhead's rays do hit hole
sections via the wall's repairable body), no neighbour has more damage than that hole, the
section is a hole and the creature cannot enter → "blocked by a disabled wall": wall 90 is
ignored for 7.5–12.5 s and the next best target (wall 99, 20.97) is taken — the hammerhead
moves along the hull.

**Shot by the coilgun** (damage ≥ 20, from another sub, no attack running): Escape for
2.25–3.75 s, selecting the gunner; `attackwhenprovoked` and "can attack" (the gunner is in
a sub and walls are attackable): `human` → Attack 100 (from Aggressive 50), `weapon` and
`tool` Attack 100, a **temporary `room` entry** (Attack, 50) is added, `wall` stays 80
(max), `provocative` Attack 100; no door change (not an aggressive boarder). After the
escape it may target hulls (sight 1000 × 2 when the sub is still); a hull target behind a
wall again yields a wall target on the wall in between.

---

## 22. Edge cases and quirks (reproduce)

1. Targets come from the first `ai` element even when another one was chosen (§1.3).
2. Entry ties: a later entry with equal priority wins (§6.3); highest-priority lookups
   (§6.1) keep the first.
3. Undamaged walls keep 200 / max health unclamped (a 10-health wall scores ×20); the
   clamp to 5 applies only after a gapped section (§6.4).
4. Outer walls without gaps are still targets for aggressive boarders inside (the "outer
   wall → 0" rule only runs in gapped sections).
5. "Prioritise outpost" counts hostiles only while the monster itself is not incapacitated
   (it tests its own state, not the other character's).
6. Non-latched creatures flip between the original target and the wall (§7.2, §21.1).
7. The wall-section choice compares neighbours with the hit section's damage, not with the
   best so far (§7.1 step 4); with a hole at the hit section nothing replaces it.
8. Breach gaps can never be escape exits (open ≤ 0.75 < 1).
9. The "force disable targeting" timer freezes the current target instead of clearing it.
10. States that abort (§4.3) skip latching, swarm and movement for that update.
11. The flee check uses "max(health %, 0) < threshold", so threshold 0 never flees, and a
    fleeing creature never re-targets while holding a target.
12. Cooldown random parts always draw twice from the unsynced stream, even with factor 0.
13. A miss (duration expired) starts the full cooldown and the after-attack behaviour.
14. The client "set attack target" event carries the attacker's own position (§19).
15. Clients run the state setter's side effects on every status update with a new state.
16. Temporary entries added by provocation persist until a later reset of the same tag
    (§11.3); a reset restores only the first entry of a tag.
17. Pet foods remove their entry when out of the hunger range, even an XML entry; an
    existing entry used for a food is the last one with that tag.
18. Item production passes the pick from a prefab-less item to the next one.
19. AI triggers are shared through their status effect object (§11.5).
20. The latch offset uses the limb scale twice (§15.5).
21. Eating on land compares the signed x difference (a target behind the mouth always
    counts as reachable horizontally).
22. Circle "too close to the point" compares a squared sim distance with an unsquared sim
    length (§8.7.1).
23. `offset` on crawler latch elements and `keepdoorsclosed` are read/ignored.
24. Mudraptor HeadArmor's after-attack delay is 0 (later duplicate attribute wins).
25. Items with the item tag of a species entry (diving suits tagged `human`) are targeted
    with that entry (§6.1).
26. When the selected target is lost, the follow-last-target step is skipped while a
    FallBack cooldown runs (§13.1).
27. Latch welds never push the sub (infinite-mass body B), but every latched limb adds its
    character's mass / 5000 to the sub's drag; contacts of a pushing creature do move the
    sub (§15.8).
28. Only the two flee checks clamp health % to ≥ 0 (§12.4); the FleeTo threshold and the
    eating modifier use it unclamped.
29. A latched creature still uses the ragdoll's own "can enter" value everywhere except the
    wall rays (§7.6), so a latched crawler aims at the wall's centre (§21.1).

---

## 23. Test plan

Fixtures are hand-written XML (a two-attack fish, a pet, a three-hull sub with an outer
wall, an inner wall, an outdoor hatch and an inner door) and a deterministic unsynced
stream (`SetLocalRandom`).

1. **Data**: `<ai>`/`<target>`/`<latchonto>`/`<swarmbehavior>`/`<petbehavior>` defaults and
   case-insensitive names; first-`ai` rule; `chooserandom` draw count and seed; capability
   flags (§2.6) incl. after severing; derived sizes for the three monsters (§2.7).
2. **Tags**: every §6.1 branch (dead, owner, hostile, affliction tag with threshold,
   species/group/tag, pet relations, husk, stronger/weaker/equal, item tags, sonar/door
   fallback, wall, room).
3. **Filters and entries**: one test per §6.2 filter and §6.3 condition; tie rule.
4. **Values**: the three tables of §21 recomputed from the fixture data and from the real
   install (ignored test with `ABYSSAL_GAME_DIR`, Humpback).
5. **Memory/ignore**: fade per second, keep-alive, clamp, removal; shared ignore timer.
6. **Wall target**: ray-hit section, neighbour choice, surface point and normal for
   horizontal and vertical walls, `noaitarget` ignore, disabled-wall ignore, "other side
   of the sub" check.
7. **Attack limb**: §8.3 scores (ranged/melee, in/out of range, vertical limits, ignore-
   distance), contexts table, target types, root-motion restrictions, conditionals,
   random attack weights.
8. **After-attack**: each of the 13 behaviours with/without secondary cooldown and with a
   changed target; delay window; secondary switch; previous-limb cooldown rule.
9. **Limb attack**: timer/expiry cooldown, the three hit detections (door no-block rule,
   structure hit by sub body), force application (once vs every call), cooldown draws.
10. **OnAttacked**: each branch (latched, flee, provoked, species reactions, retaliation
    multiplier, gunfire, flee threshold, play-dead 50 %), and §11 changes/reset timing.
11. **States**: Avoid/PassiveAggressive/Aggressive distance logic; Observe; Follow/Protect
    retaliation; FleeTo thresholds; Hiding pose; Idle follow-last-target; patrol hull
    weights; return to level.
12. **Latch**: attach geometry (weld anchors, angles, double scale), detach rules (speed
    band probability with fixed random, hole, max duration, distance, state change, hit).
13. **Swarm**: centre/closest steering and cohesion with three members; target halving.
14. **Pets**: hunger/happiness rates, food entries add/remove, starvation damage, play,
    production with ordering quirk, status icon, save/load of hunger/happiness/owner hash,
    status bytes.
15. **Parity** (ignored, needs the original): spawn a crawler/mudraptor/hammerhead with a
    fixed seed near a still Humpback in the original (debug "spawn" at a position) and log
    selected target, state, wall target and attack limb per second (the original's AI
    debug draw shows target, value, memory and entry priority); compare sequences.

---

## UNVERIFIED (needs the running game)

1. §21 physical outcomes (where the attack limbs actually are when hits register, how many
   sections each hit covers, retreat distances) — run the §23 item 15 parity scenario and
   compare section damage after each hit (`wall-damage.md` debug).
2. The crawler sequence of §21.1 (when the latch attaches relative to the target switch,
   whether the non-latching branch oscillates between the bilge and wall 90 and how often
   its hits land) — same scenario with each `chooserandom` branch (two seeds), logging
   selected target, wall target and latch state per update.
3. Human sight range numbers in §21 assume mass 10.76 kg and visibility 150 at rest; confirm
   with the AI debug overlay (target sight/sound ranges) in the original.
4. **Sub drift caused by a crawler** (§15.8). In the original test mode (Humpback, no input,
   ballast neutral), spawn one crawler outside next to the bilge's lower wall, let it latch,
   and record the sub's position every second for 60 s; repeat with the latch disabled
   (`attachtosub` off in a copy of the crawler) so it pushes, and with no crawler. Expect:
   baseline ≈ 23 px up; latched ≈ baseline plus only what the free limbs push; pushing
   clearly more. Compare Abyssal's three runs with these, and log in Abyssal the impulse
   each joint and each contact applies to the sub body (the welds must apply 0).

## Decisions for the user

None. (The debug console's enemy-AI switch and targeting restrictions are debug tools; Abyssal
may expose them the same way — implementation detail, no behaviour decision.)

## Findings for other specs

- `ai-core.md`: AITarget ranges used here — characters' sight (mass/visibility/speed,
  smoothed) and sound (mass/noise/speed, chat, voice), walls (min 1000, max 4000 by sub
  speed/10), hulls (1000–5000, sound decaying 1000/s, raised by engines/reactors/sonar),
  door items (static 1500), sectors; "should be ignored"; human-only type; the base
  controller's visible hulls (refreshed every **other** update: the timer is decremented
  by 1 per update, not by dt) and its random start; the attackers list (trimmed to 4 before each
  addition, so up to 5 entries; damage decays 1/s, 0.5/s below 2) and `OnAttacked` being called before the attacker is recorded;
  `TryGetAttackTarget` (enemy: only in Attack/Aggressive/PassiveAggressive).
- `ai-pathfinding.md`: door access and "can break doors" for the escape search; node
  blocking items; `IsStartNodeOnCharactersSide`; outside-node penalty; indoor `Wander`
  radius; path node filters (patrol); ladder nodes (§13.7).
- `physics.md` §6.7.4: the AI's can-enter override is "latched onto a sub" — consistent.
  §6.3 example D: the ×3 comes from the AI's active attack (§9.6 here).
- `attacks-and-explosions.md` §2: the AI fields listed there are specified in §2.3/§8/§9 of
  this file; limb attack execution (hit position = attacking limb, dt = 1, natural attack
  stat multiplier, `damagedbymonsters`) is §9.4 here.
- `animation.md` §16.8: the pet "fully eaten" notification and the AI's flip permission
  (§7.7 here).
- `status-effects.md` §11.6: launching is §11.5 here; note the shared trigger state.
- `character-params.md` §2: `usepathfinding` (default true) is read by §3 step 10; `group`
  `human` makes enemy-AI characters FriendlyNPC.
- Networking spec (future): status AI byte, pet bytes, set-attack-target / execute-attack /
  latch event layouts (§19).

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/EnemyAIController.cs` (studying):
  "States and transitions, decision update order, perception (wall hack rule, play-dead
  perception), target tags/filters/entry choice/value formula with all modifiers, memory
  and ignore list, wall-target rays and section choice, gap steering, attack-limb scoring,
  after-attack behaviours, approach patterns (straight/sweep/circle), ranged and held
  weapons, door breaking, greed, OnAttacked reactions, temporary target-state changes,
  AI triggers, escape/flee/avoid, idle/patrol/play dead/follow/protect/observe, ladders,
  eating, randomness, network hooks. (spec: docs/specs/ai-enemy.md §1–§14, §18–§19)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/AI/EnemyAIController.cs` (studying):
  "Debug drawing only; no behaviour. (spec: docs/specs/ai-enemy.md §23 item 15)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/LatchOntoAI.cs` (studying):
  "Latch data, targets (sub wall, character, level cell), per-update rules, attach geometry
  (double limb scale), detach checks and speed band, events. (spec: docs/specs/ai-enemy.md §15)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/SwarmBehavior.cs` (studying):
  "Membership, activity, separation/centre/cohesion steering. (spec: docs/specs/ai-enemy.md §16)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/PetBehavior.cs` (studying):
  "Needs, foods as Eat entries, starvation, play, item production with ordering quirk,
  status, network bytes, save. (spec: docs/specs/ai-enemy.md §17, §19)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/AIController.cs` (append):
  "Escape exit search, gap steering, passable hole and disabled wall tests as used by the
  enemy AI. (spec: docs/specs/ai-enemy.md §7.4–§7.5, §12.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Params/CharacterParams.cs` (append):
  "AIParams and TargetParams attributes/defaults, first-ai-element rule, entry reset.
  (spec: docs/specs/ai-enemy.md §2.1–§2.2, §11.6)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Attack.cs` (append): "AI fields,
  contexts, target types, attack/cooldown timers with two unsynced draws. (spec:
  docs/specs/ai-enemy.md §2.3, §8.2, §9.1, §9.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Limb.cs` (append): "Limb attack:
  hit detection, forces, execution and events. (spec: docs/specs/ai-enemy.md §9)"

## Implementation status (2026-12-21)

Code: `crates/abyssal-sim/src/sim/ai/enemy/` (controller, decision update, states,
perception and targeting, walls and gap steering, attacks and the limb attack, latching,
swarms, reactions), AI targets in `crates/abyssal-sim/src/sim/ai/targets.rs`, data in
`crates/abyssal-content/src/characters/ai.rs` (`<ai>`, `<target>`, `<latchonto>`,
`<swarmbehavior>`, limb attack AI fields) and `crates/abyssal-content/src/prefabs/ai_target.rs`.
Tests: `sim/ai/enemy/tests.rs` (sizes, contexts, limb scores of §21.1/§21.2, root force,
cooldown draws, swarm steering, capabilities), `characters/ai.rs` tests (defaults, first-`ai`
rule, `chooserandom` per seed, later duplicate attribute), `tests/enemy_ai.rs` (hand-written
fixtures: target choice and bite, Avoid → Escape, flee below the threshold, active vs passive
sonar ping, lit vs unlit searchlight, debug switch and restrictions), `tests/enemy_ai_install.rs`
(ignored, Humpback: crawler outside attacks the hull, crawler in the bilge bites a human,
crawler flees / mudraptor fights on, an active ping draws a crawler from 4500 px).

Done: §1 (controller for non-human species without `usehumanai`, created at spawn; `ai`
element choice with the seeded generator; first-`ai` rule; play-dead roll), §2 (all
attributes), §2.6–§2.7, §3 (decision order; steps 2, 4 and 6 are hooks, see below), §4.1–§4.2
(state setter side effects, target setter), §4.3 (Freeze, Idle, Attack, Eat, Escape, Flee,
Avoid/PassiveAggressive/Aggressive, Protect, Follow, GoTo, FleeTo/HideTo/Hiding without poses,
Observe), §5, §6 (tags, filters, entries, value formula, memory, ignore list), §7.1–§7.6,
§8.1–§8.6, §8.7 (Straight and Sweep, reach timeout, wall blocking), §8.8–§8.9, §8.11, §9.1–§9.4,
§9.6 (the active attack's `submarineimpactmultiplier` feeds `physics.md` §6.3), §10 (steps 1–7),
§11.1–§11.3, §11.6, §12, §13.1 (without crush depth and level edges), §13.4, §14 (characters
through the drag/eat animation; items only lose condition), §15 (sub walls and characters),
§16, sounds (`world-audio.md` §8.3: idle/attack on the character timer, attack on Attack
and on each attack start, damage after attacks), debug switches (`disableenemyai`,
`enableenemyai`, the four restriction commands; the crew switch too).

Not yet: AI triggers (§11.5), monster missions (§11.4), pets (§17), patrol (§13.2), play
dead and hiding poses (§13.3), ladders and platform dropping (§13.7 beyond "ignore platforms
when moving down"), circle pattern (§8.7.1: Circle entries approach straight), ranged attacks
and held weapons (§8.10: ranged limb attacks are never valid), obstacle-avoidance ray casts
(`ai-pathfinding.md` §6.4), the blocked-approach ray and lead margin (§8.7), level walls and
level rules (no levels: no idle latching, everything inside the allowed zone), affliction-tag
entries and pet relations in §6.1, the walking facing of step 6 (the fish controller faces
the movement), outposts/missions/unattackable subs filters, network events (§19), save.

Deviations (Abyssal): `OnAttacked` runs at the start of the next AI stage from a queue the
attack code fills (§10 says synchronously); the AI decisions of monsters run after the crew
decisions, after every character update (as for the human AI); the controller's seed string
is the species plus the character id; candidate targets are walked as hulls, walls, items,
characters (the original's one creation-ordered list only matters for exact ties); a latch
onto the same wall is kept when the wall target is recomputed (§15.3 resets it).

Spec review 2026-12-21 (implementer's questions, settled from the reference):

- **Health clamp — confirmed, no code change.** Both flee checks (§3 step 9, §10 step 7)
  compare max(health %, 0); the FleeTo filter and the eating modifier do not clamp
  (§12.4). The code matches (`reactions.rs`, `mod.rs` clamp; `perception.rs` does not).
- **§8.1 step 4 — confirmed, no code change.** It is the ragdoll's own value; the AI's
  latched value (§7.6) is used only for the two wall-ray flags of §7.1 step 3. Keep it that
  way when touching §7.1.
- **Targeting restriction commands — required code change**: see `debug-console.md`
  §10.12.6 and its Implementation status (flag names `None` / `PlayerCharacters` /
  `PlayerSubmarines`, toggle semantics, two Fluent keys).
- **Sub drift — partly expected; required code change and a check.** The latch welds are
  already created with the infinite-mass option (`latch.rs`), as in the original, so they
  cannot push the sub. Required: add the attached-character term to the sub drag
  (`physics.md` §6.4; `crates/abyssal-sim/src/physics.rs` says "no attached characters
  yet"), +0.00462 per latched crawler on both axes. Then measure as in UNVERIFIED 4: drift
  from a pushing crawler is expected (§15.8: 40–90 N of contact push already gives several
  hundred px per minute), from a crawler hanging on its welds it should be near the
  ballast baseline; if not, log the per-joint and per-contact impulses on the sub body.

Done (2026-12-21): the restriction set follows `debug-console.md` §10.12.6
(`sim/ai/enemy/restrictions.rs`, test 10c; "player characters" are player-controlled ones
only). The drag term is in `PhysicsScene::submarine_drag` (limb masses handed to the scene
every tick by the enemy AI stage); test `latch_weld_pushes_nothing_and_adds_drag` (a weld
with the infinite-mass option leaves the sub's motion unchanged, drag + mass ÷ 5000) and the
install check of a latched crawler (mass 23.1, drag 0.01462). The drift measurement of
UNVERIFIED 4 was not repeated.

# AI core: AI characters, controllers, AI targets and update order (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: the parts of the original's AI that the enemy and the human AI share. Which
characters get an AI and which kind, when the AI decision runs inside the tick and what
stops it, the common controller facilities (steering host, size-derived constants,
visible hulls, the selected AI target, the choice between the outdoor and the indoor
steering manager, steering through gaps, escaping through gaps, the item helpers for
taking and unequipping items), the **AI target** of characters, items, hulls and walls
(sight and sound ranges, minimum/maximum, static flags, fade-out, sectors,
indetectability, and every place that writes the ranges), a single table of the update
order and intervals of every AI part, the random streams of every AI draw site, and the
network and save parts that concern AI (hooks only). The behaviour of monsters
(`ai-enemy.md`), of bots and their objectives (`ai-human.md`, `ai-objectives.md`) and
navigation (`ai-pathfinding.md`) is described in those files; this file gives only the
contract they rely on.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (UNVERIFIED section).

Related specs: `game-loop.md` (§2 tick order, §3.1 hull update step 6, §3.3 item update
step 3 and step 9, §4.1 enabling, §4.2 per-character update, §8 random streams),
`random.md` (§3.1 streams, §4.1 `StringToInt`, §6.2 seeded generators),
`character-params.md` (§2 root attributes `noise`, `visibility`, `usehumanai`,
`pathfinderpriority`, `usepathfinding`; §3.1 variant merge of `ai`), `ragdoll.md` (§6
floor, simple physics, mass), `animation.md` (target movement, climbing), `interaction.md`
(§3 predicates, §6 `TryInteract`, §8 ladders), `inventory.md` (put/drop rules used by the
item helpers), `sonar.md` (§2.1, §4 ping raising AI target sound ranges),
`engine-steering.md` (engine noise hook), `reactor.md` (AI sound range hook),
`handheld-weapons.md`, `projectiles.md`, `turrets.md` (weapon AI target writes),
`hull-water.md` (§3 hull update), `wall-damage.md` (§9 wall AI target), `doors.md` (§14),
`status-effects.md` (property writes `soundrange`/`sightrange`), `ai-pathfinding.md`,
`ai-enemy.md`, `ai-human.md`, `ai-objectives.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

Reference source (paths relative to the reference repo root):

- `S/Characters/AICharacter.cs`, `C/Characters/AICharacter.cs` (AI character update,
  simple physics choice, debug draw)
- `S/Characters/AI/AIController.cs`, `C/Characters/AI/AIController.cs` (shared
  controller: steering host, sizes, visible hulls, selected target, gaps, escape, item
  helpers)
- `S/Characters/AI/ISteerable.cs` (steering host interface)
- `S/Characters/AI/AITarget.cs`, `C/Characters/AI/AITarget.cs` (AI target data, fade,
  sector, debug draw)
- `S/Characters/AI/HumanAIController.cs` (update order, steering selection, timers —
  the behaviour itself is `ai-human.md`)
- `S/Characters/AI/EnemyAIController.cs` (constructor, `<ai>` element choice, update
  order, steering selection, perception helpers — behaviour in `ai-enemy.md`)
- `S/Characters/AI/SteeringManager.cs`, `S/Characters/AI/IndoorsSteeringManager.cs`
  (timers only; behaviour in `ai-pathfinding.md`)
- `S/Characters/AI/Objectives/AIObjectiveManager.cs`, `AIObjectiveLoop.cs`,
  `AIObjectiveGoTo.cs`, `AIObjectiveIdle.cs`, `AIObjectiveCombat.cs`,
  `AIObjectiveFindSafety.cs`, `AIObjectiveInspectNoises.cs`, `AIObjectiveReturn.cs`,
  `AIObjectiveEscapeHandcuffs.cs`, `AIObjectiveCheckStolenItems.cs`,
  `AIObjectiveFindThieves.cs`, `AIObjectiveExploreOutside.cs`,
  `S/Characters/AI/MentalStateManager.cs`, `NPCConversation.cs`, `PetBehavior.cs`,
  `LatchOntoAI.cs`, `ShipCommand/ShipCommandManager.cs`, `Wreck/WreckAI.cs`,
  `Wreck/WreckAIConfig.cs` (intervals and random draw sites only)
- `S/Characters/Character.cs` (`Create`, AI target creation, `UpdateSightRange`,
  `UpdateSoundRange`, indetectable reset, `DisabledByEvent`, `GetVisibleHulls`,
  `Control`, `IsRemotelyControlled`, `IsBot`, `Revive`)
- `S/Characters/Params/CharacterParams.cs` (`AIParams` and its `<target>` list, where
  `<ai>` is read; `Noise`, `Visibility`, `UseHumanAI`, `PathFinderPriority`)
- `S/Items/Item.cs` (`aitarget` element, `SoundRange`/`SightRange`/`SonarLabel`
  properties, AI target update and deactivation)
- `S/Map/Hull.cs`, `S/Map/Structure.cs`, `S/Map/StructurePrefab.cs`, `S/Map/Entity.cs`,
  `S/Map/MapEntity.cs`, `S/Map/Submarine.cs`, `S/Map/Outposts/OutpostGenerationParams.cs`
  (AI targets of hulls and walls, `NoAITarget`, `EnableAITargetForAllStructures`)
- `S/Items/Components/Machines/Engine.cs`, `ReactorBase.cs`, `Sonar.cs`,
  `S/Items/Components/Holdable/RangedWeapon.cs`, `MeleeWeapon.cs`, `Propulsion.cs`,
  `S/Items/Components/Projectile.cs`, `Turret.cs`, `Scanner.cs`,
  `S/Items/Components/Signal/LightComponent.cs` (AI target writers)
- `S/Characters/CharacterEventData.cs`, `V/Characters/CharacterNetworking.cs`,
  `C/Characters/CharacterNetworking.cs` (AI fields in character messages — hooks)
- `S/Characters/CharacterInfo.cs` (`SaveOrders`, `LoadOrders` — save hook)
- `C/GameSession/GameModes/SinglePlayerCampaign.cs`,
  `C/GameSession/GameModes/MultiPlayerCampaign.cs`, `V/Characters/CharacterNetworking.cs`
  (`SetOwnerClient`) (who switches an AI off and on)

Install data (read only, `Content/`): `Characters/Human/Human.xml` (`noise`/`visibility`
150), `Characters/*/*.xml` (`<ai>` blocks, `pathfinderpriority`), `Items/**/*.xml` (125
`<aitarget>` elements, 7 status effects writing `soundrange`/`sightrange`).

---

## 1. Overview

| Part | Owner spec |
|---|---|
| Which characters have an AI, the AI character update, enable rules | this file §2 |
| Shared controller facilities | this file §3 |
| AI targets (data, fade, writers, perception contract) | this file §4 |
| Update order and intervals of all AI parts | this file §5 |
| Random draw sites | this file §6 |
| Network and save hooks | this file §7, §8 |
| Monster behaviour (`EnemyAIController`, latching, swarms, pets) | `ai-enemy.md` |
| Bot behaviour (`HumanAIController`, objective manager, orders, hull safety) | `ai-human.md` |
| Concrete objectives | `ai-objectives.md` |
| Waypoints, path finder, steering managers | `ai-pathfinding.md` |

The AI never runs on a multiplayer client. On the server and in single player it runs
**inside each AI character's update**, after the shared character update of that
character (§2.4), so AI decisions of different characters are interleaved with the
other characters' updates (`game-loop.md` §4.2).

## 2. AI characters

### 2.1 Creation

`Character.Create` decides the kind of character from the species and the `hasAi` flag
of the caller:

1. The species is not `human`, or the caller asked for an AI (`hasAi`, default yes): the
   character is an **AI character**. Its controller is a **human AI** when the species is
   `human` or the character file's root has `usehumanai="true"`; otherwise an **enemy
   AI**, constructed with the character's seed string (the same string the character
   itself is seeded with).
2. Otherwise (a human without AI, i.e. a player character): a plain character with no
   controller.

So every non-human creature, every bot and every outpost NPC is an AI character. In
single player the whole crew is created with AI (the crew manager uses the default), so
the character the player controls is an AI character whose decision is skipped while it
is controlled (§2.4); tutorials create their player character without AI. On a server,
characters spawned for clients are created without AI (`hasAi` false) and bots with AI. The controller is attached once; attaching subscribes the controller to the
character's "attacked" notification (and a new controller unsubscribes the old one).

After creation the server (only) queues a spawn event; mod plugin hooks run.

### 2.2 Controller construction (shared part)

When any controller is constructed:

1. **Hull visibility timer**: one draw from the **unsynced** stream in the range [0, 0)
   (the field it uses as the upper bound is still 0, so the result is always 0 — a
   wasted draw; reproduce the draw only if the unsynced stream is made deterministic,
   which Abyssal does not need, §6).
2. **Enabled** := true.
3. **Collider size** of the main collider (sim units): width = size.x, length = size.y,
   where a vertical capsule's size is (2r, h + 2r), a horizontal capsule (w + 2r, 2r), a
   circle (2r, 2r), a rectangle (w, h) (dimensions × ragdoll `limbscale`).
4. **Avoid look-ahead distance** (m) = max(1.5 × collider max extent + 1, 3), where the
   max extent is h/2 + r (vertical capsule), w/2 + r (horizontal capsule), r (circle) or
   half the diagonal (rectangle). So every creature looks at least 3 m ahead.
5. **Minimum gap size** (px) = min(width, length) in display units (the narrowest side).

Examples: human collider r 0.15, h 0.55 → width 0.30, length 0.85, max extent 0.425 →
look-ahead 3 m, minimum gap 30 px. Crawler (`radius` 50, `height` 120, `limbscale`
0.65) → r 0.325, h 0.78 → width 0.65, length 1.43, max extent 0.715 → look-ahead
max(2.0725, 3) = 3 m, minimum gap 65 px.

The enemy and human constructors continue in their specs; the parts relevant here:
- **Human AI**: creates an indoor steering manager (can open doors: yes, can break
  doors: no) and an outdoor steering manager, the objective manager, a reaction timer
  (0.3 × U(0.75, 1.25) s), a sort timer U(0, 1) s and a report timer U(0, 1) s (all
  unsynced draws), and subscribes to the character's death.
- **Enemy AI**: refuses a human species (exception → the creation fails). Reads the
  `<ai>` elements of the character's merged main element (the first child of an
  `<override>` root if the file is an override); with no `<ai>` element it reports an
  error and builds plain managers (no behaviour). Otherwise it picks one `<ai>` element:
  the only one, or a weighted random choice by `commonness` (default 1) with a
  **Mersenne-Twister seeded with `StringToInt(seed)`** (`random.md` §6.2); inside it, a
  `<chooserandom>` child picks one of its children with the same generator. Of the
  chosen element's children only `latchonto`, `swarm`/`swarmbehavior` and `petbehavior`
  are used here (meaning: `ai-enemy.md`). Pets and characters of group `human` join the
  friendly-NPC team. Then the attack flags are evaluated, the outdoor manager and an
  indoor manager (can open doors := `<ai canopendoors>`, can break doors := the attack
  evaluation) are created, the state is Idle, the required hole count is
  ceil(collider width in px ÷ wall section size), and the play-dead roll happens if the
  probability is > 0 (§6).

**Where `<ai>` is parsed.** The numeric parameters (`sight`, `hearing`, `canopendoors`,
`<target>` entries, …) come from `CharacterParams`, which reads **only the first** `<ai>`
child of the merged main element when the character's parameters are loaded (once per
character creation; variants merge `ai` by `tag`, `character-params.md` §3.1). The
enemy controller's weighted choice above only decides which latching/swarm/pet blocks
are used; with several `<ai>` elements the targets and numbers always come from the
first one (quirk, §11). The meaning of every `<ai>` and `<target>` attribute belongs to
`ai-enemy.md`.

### 2.3 What turns an AI on and off

An AI decision runs for a character in a tick only when all hold (§2.4): the character
is enabled and updated (`game-loop.md` §4.1: far characters are disabled), it is not
dead, unconscious, incapacitated or stunned, the machine has authority (server or single
player), the character is not the locally controlled one, it is not remotely controlled
(a client's character on the server), the controller exists and its **Enabled** flag is
set, and the per-kind debug switches (`DisableEnemyAI`, `DisableCrewAI`, console
commands) are off.

Writers of **Enabled**:
- construction: true; an enemy controller without AI parameters: false (with an error);
- single-player campaign: the previously controlled character's controller is turned off
  during the opening camera transition and on again when the player takes another
  character; the multiplayer campaign client turns the previous character's controller on
  when switching;
- ship command (AI subs): a boarder's controller is off for 1 s while it enters the
  boarding pod, then on again;
- nothing else in vanilla.

A character whose control is handed to a client (`SetOwnerClient`) becomes a remote
player; its AI stops (remotely controlled) until the client leaves, which hands it back
to the AI (no owner → not remote).

A monster disabled by an event is removed from the character list and its AI target
from the target list; enabling it again appends both (`game-loop.md` §3).

### 2.4 The AI character update

After the shared character update (`game-loop.md` §4.2, which already refreshed the
character's AI target ranges, §4.7.1):

1. If the character got disabled during that update: stop.
2. Pet behaviour update (enemy controllers with a pet block, not for remote players).
3. If dead, unconscious, incapacitated, or stunned (the stun affliction, not ragdolling):
   turn simple physics **off** and stop. (No AI decision for an incapacitated character.)
4. Simple physics choice (`game-loop.md` §4.2): remote players never; forced by the
   ragdoll's force flag; otherwise by distance (indoors `SimplePhysicsDistanceIndoors`,
   outdoors `…Outdoors`, measured to the closest player on the server, to the controlled
   character or camera on clients; on clients an on-screen character is never
   simplified; hysteresis at 90 %; optional off-screen distance with a 1.5× hysteresis on
   non-servers).
5. Multiplayer client: stop. Locally controlled character: stop.
6. If not remotely controlled and the controller is enabled: **AI decision update**
   (enemy: `ai-enemy.md`; human: `ai-human.md`; both start with the shared part §3.3).

The AI decision runs with the tick's delta time (1/60 s).

### 2.5 Inputs and movement timing

The character's own control step (part of the shared update, before the AI) does **not**
overwrite the target movement of an AI-controlled character; it reads the key states.
The AI decision clears all key states at its start and sets new ones. Consequences:
- **Movement** (target movement written by the steering managers) takes effect in the
  same tick (animation runs later in the tick, `game-loop.md` §2 step 14).
- **Key inputs** set by the AI (use, shoot, aim, attack, ragdoll, crouch key) are read by
  the control step and item use of the **next** tick's character update, then cleared by
  the next AI decision.
- Direct calls made by the AI (item use, interaction with doors, ladders, buttons,
  item pick-up, equip) take effect immediately.

## 3. Shared controller facilities

### 3.1 Steering host

Every controller is the host of its steering managers (`ISteerable`): its **steering**
is the character's target movement (read and written), its **velocity** the main
collider's linear velocity, its **sim position** and **world position** the character's.
Steering managers write the host's steering only in their update
(`ai-pathfinding.md` §6).

### 3.2 Capability flags

`CanFlip` (true; the enemy may override), `IsMentallyUnstable` (false; human: mental
state, `ai-human.md`), `CanEnterSubmarine` (from the ragdoll). Hooks for the owning
specs.

### 3.3 Base decision step: visible hulls

At the start of every AI decision (both kinds) the controller refreshes its **visible
hulls** on a counter that is decremented by **1 per decision** (not by time) from a reset
value of 0.5: when the counter is > 0 it is decremented, otherwise it is reset to 0.5 and
the list is recomputed. Result: the list is recomputed on the 1st decision and then on
every 2nd decision (every 2 ticks), regardless of the intended 0.5 s (quirk, reproduce).
The list is also computed on first access if empty.

Visible hulls of a character (`Character.GetVisibleHulls`; a rough check that ignores
walls except for linked hulls):
- none when the character is outside;
- the current hull;
- each hull connected to it within one "step" of the hull adjacency search (the search
  counts steps globally while recursing, so it can reach further along the first branch —
  derived; owned by the hull spec) that has a gap with open > 0.9, linked to the current
  hull, whose centre is within 500 px of the character, and whose own centre is within
  1000 px;
- each hull **linked** to the current hull (editor links, e.g. multi-hull rooms) that is
  not one of the adjacent ones, has a gap with open > 0.9 within 500 px that the
  character can see (visibility check, `interaction.md` §3), and whose centre is within
  1000 px.

Users: enemy perception (`ai-enemy.md`), human hull safety and door closing
(`ai-human.md`, `ai-pathfinding.md` §7.3).

### 3.4 Selected AI target

The controller holds a **selected AI target**, plus the previous and the "last different"
target. Setting it:
1. previous := current; current := new.
2. If they differ: if the previous one was set, "last" := previous; the change
   notification (`OnTargetChanged`, used by the enemy) is **skipped** when one of the two
   is an item owned by the other (a character switching to its own held item or back);
   otherwise it is sent.

`Reset` clears current and last (not previous) — the human version also re-sorts
objectives and sets a wait timer (`ai-human.md`). `SelectTarget` is empty in the base,
sets the target in the human AI (used by go-to, idle and turret code) and has its own
rules in the enemy AI.

`FaceTarget(entity)` sets the facing direction toward the entity's world x.

### 3.5 Path state queries

Helpers used by every objective (meaning of path fields: `ai-pathfinding.md` §5):
- **has valid path** (options: require not dirty — default yes; require unfinished —
  default yes; node predicate): only if the **current** steering manager is the indoor
  one, it has a path, the path is not unreachable, (unfinished if required), (not dirty
  if required), and every node passes the predicate if one is given.
- **current path unreachable**: indoor manager, not dirty, path present and unreachable.
- **current path null or unreachable**: unreachable as above, or indoor manager with no
  path.
- **current path finished**: indoor manager, not dirty, path present and finished.

All four are false while the outdoor manager is current (§3.6).

### 3.6 Choosing the steering manager

Each controller owns one outdoor `SteeringManager` and one `IndoorsSteeringManager`
(`ai-pathfinding.md` §6–§7) and selects one per decision:

**Enemy AI** (at the start of its decision, after targeting):
- If the character uses path finding (`usepathfinding`, default true), its `<ai>` has
  `usepathfindingtogetinside` and `canopendoors`: use **indoor** steering when the
  character is inside a sub, or it has a valid path (§3.5) and is within
  (half the larger side of the target's sub borders + 5000) px of that sub's centre, or
  within (half that size + steering buffer) px of it; while indoor, the steering buffer
  grows by 100 px/s; otherwise use outdoor steering and reset the buffer to 500. The
  buffer is clamped to [500, 5000]. "Target's sub" = the sub of the selected AI target's
  entity; none → that condition is false.
- Otherwise: indoor steering only while inside a sub and using path finding; else
  outdoor.
- Switching to a manager resets that manager's steering vector (the path is kept).

**Human AI** (each decision, before objectives):
- **Indoor** steering when: the bot is inside a sub; or (outside) its obstacle check says
  the way is blocked (`ai-pathfinding.md` §8.2); or it has a valid path (only possible
  while the indoor manager is already current); or it is close enough to its target:
  the selected AI target's entity is in a sub and the bot is within
  (half the larger side of that sub's borders + steering buffer) px of the sub's centre.
  While indoor, the buffer grows by 100 px/s if the bot is within (half size + 5000) px
  of the target sub, else it is reset to 500.
- Otherwise **outdoor** steering, buffer 500. Clamp [500, 5000].
- Switching to indoor resets its steering **and its path** (path dirty); switching to
  outdoor resets the outdoor steering.

The bot's crouching, path-dependent platform handling and the final movement limits
belong to `ai-human.md` / `ai-pathfinding.md` §7.5.

### 3.7 Steering through gaps

Two shared helpers steer a character through a gap (a hole in a wall or an open door),
bypassing the path:

**Through a wall section** (wall, section, target world position): fails if wall,
section or the section's gap is missing, if the character is farther than
min(wall width, wall height) from the target position, or the gap has no flow target
hull (`hull-water.md`). Otherwise the target position is replaced: for a horizontal wall,
its y := the flow target hull's vertical centre; for a vertical wall, its x := the hull's
horizontal centre; then the gap variant below runs without a distance limit.

**Through a gap** (gap, target world position, max distance — default none, allow
re-orientation — default yes):
1. Fail if the gap has no flow target hull, or (with a max distance) the character is
   farther than it from the gap.
2. If the indoor manager is current: reset its path (dirty).
3. Direction = normalised (target − character); invalid (zero length) → fail.
4. If re-orientation is allowed and the gap is too narrow for the character's longest
   collider side (gap size ≤ that side in px): if the collider's forward axis (collider
   rotation + 90°) is more than 45° away from both the direction and the current target
   movement:
   - already in the flow target hull → steer by (normalised (target − gap centre) +
     (U(−0.5, 0.5), 0)) and succeed (nudge through);
   - outside any hull → steer by −direction (back off to make room to turn) and succeed.
5. Steer by the direction (manual steering, `ai-pathfinding.md` §6.1) and succeed.

**Hole size**: a wall section index can be passed when its body is disabled and the
number of consecutive disabled sections around it (counting outward in both directions,
each direction stopping at the first intact section, at most required − 1 each way)
reaches the required count. **Wall disabled** = every section body disabled. The enemy
uses these for breaching (`ai-enemy.md`).

### 3.8 Escaping through gaps

Shared by monsters fleeing out of a sub and by humans returning outside
(`ai-enemy.md`, `ai-human.md`). State: escape target gap, "all gaps searched" flag with a
2 s retry timer, a set of unreachable gaps. Each call (dt):

1. If all gaps were searched: count the timer down; at ≤ 0 clear the flag.
2. If inside a hull and the indoor manager is current:
   - not searched yet: scan the gap list in order, skipping removed gaps, the current
     target, unreachable ones, gaps of another sub, room-to-room gaps; a gap with a door
     is a candidate only if the door is accessible (`ai-pathfinding.md` §7.3); a gap
     without a door only if open ≥ 1 and its size ≥ the minimum gap size. A candidate
     whose flow target hull is the current hull is taken at once (scan stops); otherwise
     the closest (squared distance) is kept — **but** only when no target is set yet:
     because the "closest so far" starts at 0, a target kept from an earlier scan is
     never replaced except by a same-hull gap (quirk). Then flag := searched, timer :=
     2 s.
   - already searched, a target exists, its flow target hull is not the current hull, and
     the current path is unreachable: mark the gap unreachable, clear the target and the
     flag.
3. With a target gap: let d = target − character, close = |d| < 100 px, closed door =
   the gap's door exists and is closed. If outside a hull, or close and the door is not
   closed, or no indoor manager, or the path is unreachable or finished: release the
   secondary item (ladder), reset steering and path, and steer manually: outside or
   close → away from the flow target hull's centre through the gap (normalised (gap −
   hull centre)), or −d̂ without a flow target hull; still inside and far → toward the
   gap. Return "passing" iff |d| < 250 px. Otherwise seek the gap with the indoor
   manager (path, weight 1, minimum gap width = minimum gap size), or with the outdoor
   manager's plain seek (weight 10) when there is no indoor manager (not reachable in
   practice since the indoor branch is taken first).
4. No target: clear target, flag and the unreachable set. Return false.

`ResetEscape` clears target, flag and unreachable set. The `canAttackDoors` argument is
not used by the shared part.

### 3.9 Item helpers

**Take item** (item, target inventory, equip, wear — default no, drop other if it cannot
be moved — default yes, allow swapping — default no, store unequipped — default no,
target tags):
1. No `Pickable` → fail. The component used for slots: the `Wearable` when wearing is
   allowed and the item has one, else the `Holdable` (none → treated as "no equip
   component").
2. If the item is inside another item's inventory whose container needs items the
   character lacks (`item-containers.md`), fail.
3. Not equipping (or no equip component): put it in any free "Any" slot
   (`inventory.md`), result = success.
4. Equipping: for each allowed slot combination of the component (skipping those that
   include "Any"; when not wearing, only hand combinations: right, left or both), for
   each inventory slot whose type is in the combination (that slot becomes the target
   slot): an item already there that is interactable and not stuck in the hand is first
   moved to an Any slot (recorded as "unequipped" when requested and the inventory is the
   character's own); if that fails and dropping is allowed: an occupant with the same
   prefab or matching the target tags makes the whole call fail — except when switching
   to a better pressure suit (first target tag is heavy diving gear, the new item is
   suitable pressure protection and the occupant is not, `ai-objectives.md`); otherwise
   the occupant is dropped.
5. No target slot found → fail. If the item may sit in an Any slot it is first put into
   one; then it is put into the target slot (swapping as allowed, no combining). If that
   fails, the inventory is told to free the hands for it by force (a swappable
   prosthetic's tool) and the put is retried; the result is returned.

**Unequip contained items** (character, container item, predicate, avoid dropping outside
friendly subs — default yes, allow destroying — default no, maximum count): only for an
item with its own visible inventory; if a predicate is given and nothing matches, nothing
happens. Each matching contained item (snapshot of the list) is, in order: removed
through the spawn queue when destroying is allowed, the machine is not a client and the
character's human prefab or job declares infinite spawns of it; otherwise, when the
character is outside a sub or not allowed to interact with that sub's items, first put
into the character's Any slots (success counts); otherwise dropped. Stops after the
maximum count. **Unequip empty items** = the same with "condition ≤ 0".

**Infinite spawns**: the human prefab's infinite items match by identifier or tag, or
the job has an infinite job item resolving (for the character's team and the PvP mode) to
the identifier.

**Re-equip unequipped**: every recorded item still owned by the character is taken again
(equip, wear, drop other, swapping, not recorded); the record is cleared.

### 3.10 Other hooks

`OnAttacked(attacker, result)` and `OnHealed(healer, amount)` are empty in the base;
`TryGetAttackTarget` and `Escape` are per kind. `OnStateChanged` is the enemy's.

## 4. AI targets

An **AI target** is what monsters (and, for noises, bots) can perceive: a sight range and
a sound range around an entity. One global list holds all of them in creation order.

### 4.1 Owners

| Owner | Created | Initial values |
|---|---|---|
| Character | at character construction; replaced by a new one (appended to the list end) on revive | min 0, max 100 000 (both), fade-out 2 s, not static, sight 0, sound 0 |
| Item | at item construction, from the prefab's `<aitarget>` child (§4.2) | from data |
| Hull | at hull construction when its sub has info and is not a wreck | min sight 1000, max sight 5000, sound 0 (min 0, max 100 000) |
| Wall (structure) | at construction when it has a body, has the `wall` tag, belongs to a sub that is not a wreck, and `NoAITarget` is false | min sight 1000, max sight 4000, max sound 0 |
| Gap, waypoint, other entities | none | — |

`NoAITarget` comes from the prefab and may be overridden by the saved structure; an
outpost whose generation parameters have `EnableAITargetForAllStructures` clears it on
all its structures while the outpost is placed — this happens after the walls were
constructed, so it only matters for code that reads the flag (derived; the AI target
itself is not created afterwards — quirk, §11).

Removal: removing the entity removes its target from the list and detaches it (its
entity reads as none). A monster disabled by an event leaves and re-enters the list
(§2.3).

### 4.2 Item data: `<aitarget>`

Attributes (case-insensitive names; values float unless noted):

| Attribute | Default | Meaning |
|---|---|---|
| `sightrange` | 0 | written first through the clamping setter (against the defaults 0 … 100 000) and then used as the default of `maxsightrange` |
| `soundrange` | 0 | same for sound |
| `minsightrange`, `minsoundrange` | 0 | lower clamps |
| `maxsightrange`, `maxsoundrange` | the clamped `sightrange` / `soundrange` | upper clamps |
| `soundrangeonsonarmultiplier` | 1 | multiplier for the sonar display only (`sonar.md`) |
| `fadeouttime` | 2 | seconds for a full fade |
| `static` | false | both ranges constant at their maxima; implies the two flags below |
| `staticsight`, `staticsound` | false | that range constant at its maximum |
| `sonardisruption` | 0 | sonar display disruption (`sonar.md`) |
| `sonarlabel` | "" | text id or literal for the sonar label |
| `sonaricon` | none | identifier |
| `type` | `Any` | `Any`, `HumanOnly`, `EnemyOnly` (enum; parse rules of `xml-reading.md`); `HumanOnly` targets are ignored by monsters; `EnemyOnly` has no reader (dead value) |

After reading, the target is **reset** (§4.3): static → both ranges at their maxima;
otherwise sight := max if `staticsight` else min, sound := max if `staticsound` else min.
So for a non-static target, `sightrange`/`soundrange` only define the maxima: the
**starting** values are the minima (usually 0) until something raises them (§4.7).

Vanilla survey (125 elements): `sightrange` 97, `soundrange` 65, `fadeouttime` 54,
`static` 43, `maxsightrange` 21, `staticsight` 13, `maxsoundrange` 8, `sonardisruption`
7, `sonarlabel` 3, `minsightrange` 3, `soundrangeonsonarmultiplier` 1, and 4 uses of an
attribute named `sight` (talent items and the sonar beacon) that **nothing reads** (dead
data). No vanilla `type`. Examples: doors and hatches `sightrange=1500 static` (sight
1500 always, no sound); nav terminal `sightrange=200 soundrange=8000 staticsight
fadeouttime=5` (sight 200 always, sound 0 until a ping, max 8000); reactor
`sightrange=500 soundrange=4000` (sight stays 0 — nothing raises it — sound from power
output); engines `minsightrange=1000 maxsightrange=4000 soundrange=5000/6000/7000
fadeouttime=5` (sight 1000 always, sound from thrust); turrets `maxsightrange=3000
maxsoundrange=8000/10000 fadeouttime=5` (sight from the light, sound on firing); handheld
guns e.g. `sightrange=2000 soundrange=4000 fadeouttime=5`.

The item's serialisable properties `SoundRange` and `SightRange` (not saved) read the
target's current value (0 without a target) and write it through the setter after
clamping the input to ≥ 0; `SonarLabel` (saved) rewrites the label (texts longer than
250 characters keep the part **after** the 250th character — quirk, reproduce).

### 4.3 Values, clamping and the update flag

- **Setting a range**: NaN is rejected (error, no change); otherwise the value is clamped
  to [min, max] of that range. If the clamped value is > 0, the target is not static and
  its fade-out time is > 0, the target is flagged **needs update**.
- **Increase/decrease helpers**: change by speed × dt × (max ÷ fade-out time) through the
  setter (speed default 1).
- The min/max fields are plain values: changing them does not re-clamp the current
  range until the next set.
- **Needs update** starts true for every target.

### 4.4 Fade (the target update)

Only **items** call the update, in their item update step 3 when the flag is set
(`game-loop.md` §3.3); an item is not deactivated while its target still needs updates
(step 9). The update:
1. Clears the indetectable flag (§4.5).
2. If not static and fade-out > 0: sight decreases by (max sight ÷ fade-out) × dt unless
   sight is static or already ≤ 0; sound likewise; if both are then ≤ 0, the flag is
   cleared.
3. Otherwise (static, or fade-out ≤ 0): the flag is cleared.

Because the decrease goes through the clamping setter, a non-zero minimum stops the fade
there and the flag stays set forever (e.g. engines: sight never drops below 1000, so the
engine item keeps updating). Characters, hulls and walls never run the fade: their
owners write the ranges every tick (§4.7).

In vanilla every writer of an item's ranges runs while the item is active (a component
update or use that also activates it), so a raised range always fades. A write to an
inactive item (e.g. a status effect targeting another item) stays until that item is
updated again (derived).

### 4.5 Indetectable and ignoring

- A target is **indetectable** when its flag is set or both ranges are ≤ 0. Setting the
  flag true records the current game time and flags needs update. Status effects set it
  through the entity's `InDetectable` property (`status-effects.md`).
- Reset: items clear the flag in every target update (§4.4) — a status effect must keep
  setting it each tick; characters clear it in their update once more than 0.1 s passed
  since it was last set (`Character` update, after the InWater/OnActive effects, so an
  effect applied every tick or by a duration list keeps it).
- **Ignored by everyone** (`ShouldBeIgnored`): indetectable; the entity is gone; the
  entity is a disabled map entity; or the target's world y is above the loaded level's
  height (outside the level at the top).

Disabled (far) characters keep their targets in the list at their last values (only
event-disabled monsters leave the list) — perceivers must apply their own checks.

### 4.6 Sector

A target has a sector (default the full circle) and a direction. "Within sector" for an
observer position p: always true for the full circle; otherwise the absolute shortest
angle between (p − target) and the direction ≤ half the sector. Only sonar pings set it
(`sonar.md` §4 step: sector 30° for directional pings, else 360°, direction = ping
direction with y negated); it is never reset afterwards, so a sonar's AI target keeps the
sector of its last ping (quirk). Monsters and the bots' noise check skip targets whose
sector does not contain them.

### 4.7 Writers of the ranges

#### 4.7.1 Characters (every character update)

In every update of an enabled character (alive or dead), before its attackers and
talents (`game-loop.md` §4.2), using its ragdoll mass m (sum of limb masses), its main
collider speed v (m/s), its parameters `visibility` V and `noise` N (character root,
default 100; human 150):

- **Sight**: base = clamp(√m × V, 250, 1000); target = min(base + √(m ÷ 20) × v × 2 × V,
  20 000) × (1 + sight-range stat). (The stat multiplies after the 20 000 cap; the
  setter's maximum 100 000 still applies.)
- **Sound**: dead → 0 at once. Otherwise target = min(√(m ÷ 10) × v × 2 × N, 20 000);
  if the character's text-chat volume > 0: target := max(target, volume × 0.5 × 2200 ×
  (1 − speech impediment ÷ 100)); for players on a server: max with (voice amplitude of
  the owning client × 1.5 × 2200 × impediment factor) — clients use 0 except debug
  builds; then × (1 + sound-range stat), capped at 20 000.
- **Smoothing**: new = smoothstep(current, target, dt × 5), i.e. current + (target −
  current) × s with s = 3t² − 2t³, t = clamp(dt × 5, 0, 1). At 60 Hz s = 0.0196759 per
  tick (time constant ≈ 0.85 s). NaN results are not written.

2200 px is the chat speak range (`ChatMessage.SpeakRange`).

#### 4.7.2 Hulls and walls (map entity stage)

- **Hull** (hull update step 6, `game-loop.md` §3.1): sight := lerp(1000, 5000, |sub
  velocity| ÷ 10) (velocity in m/s; unclamped lerp, clamped by the setter to
  [1000, 5000]); without a sub the minimum. Sound −= 1000 × dt (clamped at 0).
- **Wall** (structure update, the only thing structures do per tick): sight :=
  lerp(1000, 4000, |sub velocity| ÷ 10), clamped to [1000, 4000]; sound stays 0 (max 0).

#### 4.7.3 Items (component updates and uses)

| Writer | Rule | Spec |
|---|---|---|
| Engine, while operating | own sound := lerp(min, max sound, noise ÷ 100), noise = \|force × voltage factor^exp\| × lerp(1.5, 1, condition ÷ max condition); then the hull's sound := max(hull, own) | `engine-steering.md` |
| Reactor, while generating (rate > 0) and max output > 0 | own sound := lerp(min, max, \|current consumption\| ÷ max output); hull sound := max(hull, own) | `reactor.md` |
| Sonar, each tick per active ping, for its own target or (with transducers) each transducer's target | sound := max(sound, lerp(min, max, inverse_lerp(min, max, range × ping state ÷ zoom))); sector set at ping start | `sonar.md` §4 |
| Sonar `Range` setter | if the target's max sound ≤ 0: max sound := range | `sonar.md` §2.1 |
| Ranged weapon use | sound := max, sight := max | `handheld-weapons.md` |
| Melee weapon swing | sound := max, sight := max | `handheld-weapons.md` |
| Projectile launch | sight := max, sound := max | `projectiles.md` |
| Turret launch | sound := max (sight comes from its light) | `turrets.md` |
| Propulsion (scooter) while active | sound := max | — |
| Scanner while attached | sound += 2 × dt × max ÷ fade-out | — |
| Light component update, while on | if max sight ≤ 0: max sight := light range × 5 (permanent); sight := max(sight, max sight × brightness) | lights (hook) |
| Status effects with `soundrange`/`sightrange` | property write (§4.2); 7 vanilla effects, all `setvalue` | `status-effects.md` |

Order inside a tick: hull fade and sight (map stage step 1) and wall sight (step 2) come
before items (step 6). Inside an item, the target fade (step 3) comes before the
components (step 5), so a writer that sets the range every update holds it exactly at
its value; when the writer stops, the fade starts in the next update.

#### 4.7.4 What perceivers do with the ranges (contract)

- **Monsters**: a target is perceived when the distance ≤ sight range × the monster's
  `sight` factor or ≤ sound range × its `hearing` factor, subject to `maxperceptiondistance`,
  per-target perception multipliers, memories, sectors, visibility (behind walls only
  half the hearing) and the target type. Full rules: `ai-enemy.md`.
- **Bots**: hear items tagged `provocativetohumanai` held by valid intruders when the
  approximate hull distance (closed doors × 2) ≤ sound range × the bot's hearing (default
  1); spot enemy characters by line of sight, not by AI targets. Rules: `ai-human.md`,
  `ai-objectives.md`.
- **Sonar display** (client): passive blips of targets with sound range > 0 and a label;
  disruption. `sonar.md` hooks.

#### 4.7.5 Debug draw (client)

The console command `aitargets` toggles drawing: sound ranges as circles/sectors
(yellow for characters, orange items, orange-red others) and sight ranges (blue for
characters, cadet blue for items; contained items inside subs, hulls and walls are not
drawn). Visual hook only.

## 5. Update order and intervals of all AI parts

Times are simulation seconds at 60 ticks/s; "U(a, b)" = an unsynced uniform draw (§6);
"per decision" counters count decisions, not time. Each row names the spec with the
details.

| Stage (`game-loop.md` §2) | Part | Rule / interval | Details |
|---|---|---|---|
| 9 Characters, every enabled character | Character AI target ranges | every tick, smoothing §4.7.1 | §4.7.1 |
| 9, every character | Indetectable reset | > 0.1 s after last set | §4.5 |
| 9, AI character | Pet behaviour | every tick before the AI | `ai-enemy.md` |
| 9, AI character | Simple physics choice | every tick | `game-loop.md` §4.2 |
| 9, AI decision | Visible hulls | 1st decision, then every 2nd | §3.3 |
| 9, enemy | Triggers, inputs cleared, ladders/platforms, facing | every decision | `ai-enemy.md` |
| 9, enemy | State reset in Idle/Patrol | after 10 × U(0.75, 1.25) s | `ai-enemy.md` |
| 9, enemy | Ignored-target list clear | every 10 s | `ai-enemy.md` |
| 9, enemy | Memory fade | every 1 s | `ai-enemy.md` |
| 9, enemy | Target update | 1 × U(0.75, 1.25) s, only when not avoiding (or with an active trigger and no return); immediately when the targeting restrictions change | `ai-enemy.md` |
| 9, enemy | Steering manager choice | every decision | §3.6 |
| 9, enemy | Attack limb choice | 3 × U(0.9, 1.1) s | `ai-enemy.md` |
| 9, enemy | Block check | 0.1 s | `ai-enemy.md` |
| 9, enemy | Visibility checks | cached 0.2 s steps | `ai-enemy.md` |
| 9, enemy | Avoid / flee timers | `avoidtime` × 0.5 or 1 × U(0.75, 1.25), `minfleetime` × U(0.75, 1.25) | `ai-enemy.md` |
| 9, enemy | Return into level | 5 × U(0.75, 1.25) s | `ai-enemy.md` |
| 9, enemy | Latching | every decision unless simple physics; raycasts every 5 s | `ai-enemy.md` |
| 9, enemy | Swarm | every decision | `ai-enemy.md` |
| 9, enemy (server) | Attack target network event | ≥ 0.5 s apart unless target/limb changed | §7 |
| 9, enemy | Steering manager update, then movement limits | end of every decision | `ai-pathfinding.md` §6.2 |
| 9, human | Respond to attacks | every 1 s | `ai-human.md` §6 |
| 9, human | Hull safety staleness | 0.5 s per hull | `ai-human.md` §4 |
| 9, human | Unreachable hulls / ignored items clear | every 30 s | `ai-human.md` §4 |
| 9, human, outside | Obstacle ray cast | 5 s, 1 s while following a path | `ai-pathfinding.md` §8.2 |
| 9, human, outside or in a hostile sub | Spot enemies | 0.2 × U(0.75, 1.25) s | `ai-human.md` §6 |
| 9, human | Steering manager choice | every decision | §3.6 |
| 9, human | Crouch ray cast | every 1 s | `ai-pathfinding.md` §7.5 |
| 9, human | Objective sort | every 1 s (first after U(0, 1) s); immediately on reset | `ai-human.md` §11 |
| 9, human | Objective manager update (orders always; others after the wait timer) | every decision | `ai-human.md` §11 |
| 9, human | Loop objectives: target refresh / sync | 1 ÷ clamp(priority modifier × U(0.75, 1.25), 0.1, 1) × multiplier s; sync 1 × U(0.9, 1.1) s | `ai-human.md` §10 |
| 9, human | Reaction step (hull safety, reports, chatter, unequip) | 0.3 × U(0.75, 1.25) s | `ai-human.md` §3 |
| 9, human | Problem reports | every 1 s (first after U(0, 1) s) | `ai-human.md` §5 |
| 9, human | Current objective act, steering update, movement limits | every decision with an objective | `ai-human.md`, `ai-pathfinding.md` |
| 9, human | Facing flip | at most every 0.5 s | `ai-human.md` §8 |
| 9, human | Mental state | 7.5 × U(0.75, 1.25) s | `ai-human.md` §17 |
| 9, human commander | Ship command decisions / navigation | 6 × U(0.8, 1.2) s / 4 × U(0.8, 1.2) s | `ai-human.md` §17 |
| 9, go-to objective | Path wait before giving up | 3 s | `ai-pathfinding.md` §9 |
| 9, go-to objective | Gap seeking (swimming) | 1 × U(0.1, 1.1) s | `ai-pathfinding.md` §8.3 |
| 9, go-to objective | Scooter / exosuit checks | 0.5 × U(0.9, 1.1) s / 2 × U(0.9, 1.1) s | `ai-human.md` §15 |
| 9, steering update (indoor) | Path recalculation | timer lerp(3, 1, `pathfinderpriority`) × U(1, 1.2) s; forced re-plan when < −1 s | `ai-pathfinding.md` §7.1 |
| 9, indoor steering | Door check | 0.1 s moving fast, 0.3 s otherwise, none while standing | `ai-pathfinding.md` §7.3 |
| 9, indoor steering | Button press cooldown | 1 s while waiting for an opening door | `ai-pathfinding.md` §7.3 |
| 9, indoor steering | Wander wall ray casts | every 1 s | `ai-pathfinding.md` §7.6 |
| 9, outdoor steering | Avoidance ray casts | every 0.5 s (game time) | `ai-pathfinding.md` §6.4 |
| 10 Status effects | duration effects raising item ranges | per effect | `status-effects.md` |
| 13 Map entities, hulls | Hull AI target sight and sound decay | every tick | §4.7.2 |
| 13, structures | Wall AI target sight | every tick | §4.7.2 |
| 13, items | Item AI target fade, then component writers | every update of an active item | §4.4, §4.7.3 |

Indoor steering timers count a fixed 1/60 s per steering update call (not dt);
everything else counts dt. Because enemies perceive in stage 9, they see the AI target
values written at the end of the previous tick (hulls, walls, items) and the
characters' values of this tick for characters updated earlier in the list.

## 6. Random streams used by AI

Every AI draw uses the **unsynced** stream (`random.md` §3.1) unless listed otherwise;
those values differ between machines and need not be reproduced bit-exactly (the server
decides; clients receive results). Draw sites (all unsynced):

- Construction: shared hull visibility timer (§2.2, always 0); outdoor manager wander
  angle U(0, 2π); indoor manager first path timer U(0, 1); human reaction, sort and
  report timers; enemy play-dead roll (value ≤ probability).
- Outdoor steering: wander angle change U(0, 1) per wander call; avoidance direction
  rotation U(−0.2, 0.2) rad per ray hit; gap nudge U(−0.5, 0.5).
- Indoor steering: path timer U(1, 1.2) per recalculation.
- Human: reaction times, enemy-check interval, combat reaction delays U(2, 3), speech
  delays, chatter, idle targets (weighted hull choice, walk/stand timers, hull weights
  ×U(10, 100)), stolen-item checks, thief checks, handcuff escape, combat aim/spread/
  reload timers, find-safety/rescue/combat hull search timers, loop objective timers,
  objective manager delays (U(0, 1)/2 per added objective, wait U(0.5, 1) × count), order
  helper close-enough U(80, 100), outside exploration target, mental state, NPC
  conversations (index and weighted choice).
- Enemy: target update interval, attack limb interval and weighted random attack limb,
  idle stand/wander intervals, patrol hull choice and interval, circling offsets and
  speeds, sweep timer, reaction time U(0.1, 0.3), avoid/flee/state/observe/aim/ignore/
  return timers, play-dead state change (value < 0.5), latching velocity check, pet
  behaviour choices.
- Ship command: ram timer, decision/navigation intervals, firing position refresh.

Not unsynced:
- **Seeded Mersenne-Twister** `MTRandom(StringToInt(seed))`: the enemy `<ai>` element and
  `<chooserandom>` choice (§2.2) — equal on all machines for the same character seed.
- **Server-and-client (synced) stream**: wreck AI generation (configuration choice,
  brain prefab, brain hull, ammo, cell counts, spawn delay — part of level generation,
  `level-ruins-wrecks.md` §5.1), crew spawn point choice (`WayPoint` crew spawn selection: random
  non-job-specific human spawn point, fallback random human spawn point,
  `ai-pathfinding.md` §2.5), `WayPoint` random choice when the caller requests synced.
- The crew spawn point list is **shuffled with the unsynced stream** before the synced
  picks (`ai-pathfinding.md` §2.5).

The AI never draws from the synced stream during a round except the spawn point helpers
above (`game-loop.md` §8.2 lists "waypoint choice when requested synced").

## 7. Network (hooks; formats in the networking spec)

The server runs all AI; clients only see results.

- **Character position/state updates** (server → client, per write when the
  character's health update timer has expired — at most every 2 s alive, 10 s dead):
  after the status, a bit "has enemy AI"; if set: the enemy AI **state** (byte), a bit
  "is pet", and for pets happiness and hunger as fractions × 255 (bytes). The client
  applies the state to its local enemy controller (state change side effects such as the
  attack sound run client-side), ignoring it with a warning if the character has no
  enemy controller.
- **Target movement** and the ignore-platforms flag are part of every character
  position update (the AI's movement result travels this way).
- **Entity events** created by AI code:
  - `SetAttackTarget` (attack limb index, target entity id, target limb index, the
    attacker's sim position): sent by the enemy AI when an attack is set and not
    running, at most every 0.5 s unless the target, attack limb or target limb changed;
    clients set the attack target so the attack animation runs. `ExecuteAttack` uses the
    same layout (attack code).
  - `ObjectiveManagerState` (type: order or objective; for an order: order prefab id and
    option index; for an objective: identifier, option, and the operated item's id or 0):
    sent by the server whenever a bot's current objective changes; used by the client's
    crew interface. Non-human controllers write a single false bit.
  - `LatchOntoTarget`: latch state and positions (`ai-enemy.md`).
  - `TeamChange`, `AddToCrew`/`RemoveFromCrew`: team changes made by AI code
    (`ai-human.md`).
- **Spawn data** of a character: a bit "is AI character", and the character's current
  orders (count byte; per order: prefab id, target entity id or 0, order giver id if
  any, option index byte, manual priority byte, target position + hull id if any).
- **Orders** given by players and bots travel as order chat messages (`ai-human.md`).
- Clients never run AI decisions, but they construct the same controllers (with their
  own unsynced draws) for state, interface and animation needs.

## 8. Save (hooks)

No AI runtime state is saved: AI targets, paths, steering, memories, timers and
objectives are rebuilt each round. Saved:
- Bots' **current orders** in the campaign character data, as an `orders` element of
  `order` children (`id`, `priority`, `targettype`, optional `option`, `ordergiver`,
  `onmainsub` or `linkedsubindex`, then per target type `targetid`, an `ordertarget`
  child with `hullid` and relative `position`, or `structureid` + `wallsectionindex`);
  invalid orders are dropped and the following priorities shifted; targets not
  available next level are generalised or dropped. Loading re-issues them as orders.
  Rules: `ai-human.md`. Unknown attributes must round-trip (`AGENTS.md` §5.1).
- Item `SonarLabel` (property, §4.2). `SoundRange`/`SightRange` are not saved.
- Waypoints are part of the submarine file (`submarine-format.md` §3.6,
  `ai-pathfinding.md` §2.6).

## 9. Constants

| Constant | Value | Where |
|---|---|---|
| Minimum avoid look-ahead | 3 m; margin 1 m; factor 1.5 × max extent | `AIController` |
| Visible-hull refresh | counter reset 0.5, −1 per decision (every 2nd decision) | `AIController` |
| Visible hull distances | gap within 500 px, hull centre within 1000 px, gap open > 0.9 | `Character` |
| Escape | retry 2 s, close 100 px, passing 250 px | `AIController` |
| Gap nudge | ±0.5 x jitter; collider misalignment > 45° | `AIController` |
| Steering buffer | 500 … 5000 px, +100 px/s | human and enemy AI |
| AI target defaults | min 0, max 100 000, fade-out 2 s | `AITarget` |
| Hull AI target | sight 1000 → 5000 by sub speed ÷ 10 m/s; sound −1000/s | `Hull` |
| Wall AI target | sight 1000 → 4000; sound max 0 | `Structure` |
| Character ranges | sight base clamp 250 … 1000; cap 20 000; smoothing speed 5; speak range 2200; text chat × 0.5; voice × 1.5 | `Character` |
| Character indetectable hold | 0.1 s | `Character` |
| Light AI target | max sight := range × 5 if ≤ 0 | `LightComponent` |
| Scanner | sound × 2 rate | `Scanner` |
| Sonar label cut | 250 characters | `Item` |
| Enemy attack target event | ≥ 0.5 s apart | `EnemyAIController` |

## 10. Worked examples

### 10.1 A walking bot's sight and sound ranges

Human, mass m = 10.8 kg (sum of the human ragdoll's limb masses as built by Abyssal's
ragdoll code, `ragdoll.md` implementation notes), `visibility` = `noise` = 150, no stats.
Float32 script of §4.7.1.

| Collider speed | Sight target | Sound target |
|---|---|---|
| 0 m/s | clamp(√10.8 × 150 = 492.95, 250, 1000) = **492.95** | 0 |
| 1.5 m/s | 492.95 + 0.73485 × 1.5 × 2 × 150 = **823.63** | 1.03923 × 1.5 × 2 × 150 = **467.65** |
| 3.0 m/s | **1154.31** | **935.31** |

Starting at rest (sight 492.95) and running at 3 m/s: sight after 1 tick 505.96, 30
ticks 789.95, 60 ticks 953.58, 120 ticks 1093.39, 180 ticks 1135.82 (smoothing factor
0.0196759 per tick). A crawler (mass 23.1 kg, `visibility` 100) at rest is seen from
480.62 px × the observer's sight factor.

### 10.2 Humpback engine noise

Humpback's engine is a `largeengine` (AI target: min sight 1000, max sight 4000, max
sound 7000, fade-out 5 s) in the engine room hull. At full thrust and full condition:
noise = 100 → engine sound = lerp(0, 7000, 1) = 7000; the engine room hull's sound :=
max(hull, 7000) = 7000 every tick (the hull's −1000/s decay in step 1 is undone by the
engine in step 6). Engine sight stays at its minimum 1000 forever (the fade stops at the
minimum, so the engine item never deactivates for its target). A worn engine (condition
50 %) gives noise 125 → 8750, clamped to 7000.

The engine stops (force 0 → not operating): from the next tick the engine's target fades
by 7000 ÷ 5 = 1400/s → 0 after 300 ticks (5 s); the hull's target fades by 1000/s →
0 after 420 ticks (7 s). A monster with `hearing` 1 hears the engine room up to 7000 px
from the hull's centre while the engine runs, the hull still 3500 px 3.5 s after the
stop.

The same sub moving at 4 m/s: every hull's sight = lerp(1000, 5000, 0.4) = 2600, every
wall's sight = lerp(1000, 4000, 0.4) = 2200.

### 10.3 Visible-hull refresh cadence

A crawler whose AI decides every tick: visible hulls are recomputed at decisions 1, 3,
5, … (counter 0 → reset 0.5 and compute; next decision 0.5 → −0.5; next: compute). A
decision skipped because the character was stunned does not count.

## 11. Edge cases and quirks (reproduce)

1. The visible-hull timer counts decisions (−1 per decision against 0.5): refresh every
   2nd decision.
2. The base controller's constructor draws an unsynced value with upper bound 0.
3. With several `<ai>` elements, parameters and targets always come from the first one;
   only the latching/swarm/pet blocks follow the seeded weighted choice.
4. `sightrange`/`soundrange` of a non-static item target are only maxima; the starting
   values are the minima. Engines' and the reactor's sight never rise from data alone.
5. Engines' sight fade stops at the minimum 1000 and keeps the item updating forever.
6. A sonar AI target keeps its last ping's sector.
7. The `sight` attribute used by some vanilla items is never read.
8. `SonarLabel` longer than 250 characters keeps the tail after character 250.
9. `EnemyOnly` target type has no effect; `HumanOnly` only hides from monsters.
10. `EnableAITargetForAllStructures` clears `NoAITarget` after the walls were built, so
    it creates no AI targets.
11. Escape keeps a previously chosen gap unless a gap into the current hull appears
    (closest-distance seed 0).
12. Characters' sight keeps updating after death (sound drops to 0); far-disabled
    characters keep their last ranges and stay in the target list.
13. A light with max sight ≤ 0 permanently sets the max to range × 5 on its first
    update while on.
14. The selected-target change notification is skipped between a character and its
    own item.
15. Key inputs set by the AI act one tick later; movement acts in the same tick.
16. Hull and wall sight use an unclamped lerp clamped only by the setter.
17. The human controller's "has valid path" is false whenever the outdoor manager is
    current, so a path cannot keep a bot on indoor steering once it switched out.

## 12. Test plan

Hand-written fixtures only (minimal character XML with `<ai>` blocks, item XML with
`<aitarget>`, hull/wall entities).

1. **Creation**: species/flag matrix → no AI / human AI / enemy AI; `usehumanai` on a
   non-human → human AI; enemy on human species fails.
2. **`<ai>` choice**: two `<ai>` with commonness 1 and 3 and a `<chooserandom>`; seeded
   MT vectors (`random.md` §9) for a fixed seed string → expected element; parameters
   still from the first element.
3. **Size constants**: capsule, horizontal capsule, circle, rectangle → width, length,
   look-ahead (min 3 m), minimum gap.
4. **Visible hulls cadence** (§10.3) and the membership rules (gap open 0.9 vs 0.91,
   500/1000 px limits, linked hull visibility).
5. **Selected target**: notification suppressed for owner/own item; last target update.
6. **Steering selection** tables for enemy (both branches) and human (inside, blocked,
   valid path, buffer growth and reset, clamps).
7. **Gap steering**: distance and flow-hull failures; wall-section target rewrite;
   tight-gap nudge and back-off (seeded unsynced stream in tests).
8. **Escape**: candidate filters, same-hull shortcut, kept-target quirk, unreachable
   marking, close/passing thresholds.
9. **Take item / unequip**: slot rules, Any-slot move, drop vs fail on identical
   prefab, better-suit exception, forced hand freeing, infinite spawn destruction,
   avoid-dropping-outside.
10. **AI target data**: every attribute default; parse order (max defaults to the
    clamped base value); reset for static / static sight / static sound / none; dead
    `sight` attribute ignored; NaN rejected; clamping; needs-update flag rules.
11. **Fade**: rate max ÷ fade-out; stop at a minimum keeps the flag; item deactivation
    blocked while the flag is set; indetectable reset per update.
12. **Character ranges**: §10.1 numbers and the 60/120/180-tick values; dead → sound 0;
    chat volume term; stats multiply after the cap.
13. **Hull/wall writers**: §10.2 tick counts 300 and 420; sub-speed lerps and clamps.
14. **Item writers**: engine (incl. worn engine clamp), reactor, sonar (with
    `sonar.md` §11 item 3), weapons, propulsion, scanner, light max rule.
15. **Ignore rules**: indetectable, removed, disabled map entity, above level.
16. **Sector**: 30° directional sector, boundary angle exactly half the sector.
17. **Order of the tick**: an enemy reading a hull's sound in stage 9 sees the value of
    the previous tick's stage 13.
18. **Parity (install, `#[ignore]`)**: all 125 vanilla `<aitarget>` elements load with
    the values of §4.2; Humpback hulls get AI targets (18) and walls with the `wall` tag
    get theirs; the Humpback engine at full thrust gives 7000 on the engine room hull.

## UNVERIFIED (needs the running game)

1. **Shipped build equals the public source for AI targets.** Check: start a test
   level with Humpback, enable `aitargets` debug drawing, run the engine at full thrust
   and stop it; the engine room hull circle must shrink to nothing in ≈ 7 s and the
   engine's in ≈ 5 s (§10.2).
2. **Character range smoothing.** Check: with `aitargets` on, let a bot run from rest;
   its blue (sight) circle should grow from ≈ 493 px to ≈ 954 px in about 1 s at 3 m/s
   (§10.1; actual speed read from the debug info).
3. **Visible-hull cadence.** Check with a debug probe mod that logs the visible-hull
   recomputation of one crawler per tick: recomputed every second tick.

## Decisions for the user

None.

## Findings for other specs

- `ai-enemy.md`: parameters always come from the first `<ai>` element; the seeded choice
  only selects latching/swarm/pet blocks (§2.2). Perception rules live there (§4.7.4).
  The enemy's steering choice is §3.6 here; its decision ends with the steering update
  (§5).
- `ai-human.md`: the human steering selection, steering buffer and the "valid path only
  while indoor" quirk are §3.6 here; timers §5; orders save format §8.
- `ai-pathfinding.md`: the indoor timers count 1/60 per update call (§5); escape uses the
  door accessibility rule of its §7.3.
- `game-loop.md` §4.2: the AI decision is skipped while stunned (stun affliction) and the
  simple-physics choice is skipped then too (simple physics forced off).
- `sonar.md` §4: the sector set at a ping is never reset (§4.6 here).
- `character-params.md` §2: `noise`/`visibility` feed §4.7.1 (human 150, default 100).
- `status-effects.md`: `InDetectable` set by effects must be repeated each tick on items
  (reset per item update) and within 0.1 s on characters.

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Characters/AICharacter.cs` (studying):
  "AI character update order: pet, incapacitation stop with simple physics off, simple
  physics choice, authority/controlled/remote checks, AI decision. (spec:
  docs/specs/ai-core.md §2.3–§2.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/AIController.cs` (studying):
  "Steering host, size constants, visible-hull counter quirk, selected target, path
  queries, gap steering, hole size, escape with kept-target quirk, take/unequip/re-equip
  helpers, infinite spawns. (spec: docs/specs/ai-core.md §2.2, §3)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/AITarget.cs` (studying):
  "Data, parse order, reset, clamping setters, needs-update flag, fade, indetectable,
  ignore rules, sector. (spec: docs/specs/ai-core.md §4.1–§4.6)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/ISteerable.cs` (studying):
  "Steering host contract. (spec: docs/specs/ai-core.md §3.1)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/AI/AITarget.cs`,
  `.../AIController.cs`, `Barotrauma/BarotraumaClient/ClientSource/Characters/AICharacter.cs`
  (studying): "Debug drawing only. (spec: docs/specs/ai-core.md §4.7.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs` (append): "Create
  (AI kind), AI target creation/revive, sight and sound range formulas, indetectable
  0.1 s reset, visible hulls, AI input timing. (spec: docs/specs/ai-core.md §2.1, §2.5,
  §3.3, §4.5, §4.7.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Hull.cs`, `.../Map/Structure.cs`
  (append): "AI targets of hulls and walls and their per-tick writes. (spec:
  docs/specs/ai-core.md §4.1, §4.7.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs` (append): "aitarget element,
  SoundRange/SightRange/SonarLabel properties, target fade in the item update. (spec:
  docs/specs/ai-core.md §4.2, §4.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Params/CharacterParams.cs`
  (append): "Only the first ai element is parsed into AIParams. (spec:
  docs/specs/ai-core.md §2.2)"

## Implementation status (2026-12-21)

Code: `crates/abyssal-sim/src/sim/ai/` (inside `abyssal-sim`, not a separate
`abyssal-ai` crate: the decision runs in the character stage and drives
crate-private interaction, inventory, repair and repair-tool entry points; module
docs of `sim/ai/mod.rs` say why).

Done: human AI controllers for crew humans (`HumanAis`, created on first sight;
§2.1 restricted to crew members until NPC spawning exists), the decision in
`TickSet::Characters` after the interaction stage for every non-controlled AI
character in list order (§2.3–§2.5: skipped while disabled, dead, incapacitated or
stunned; inputs cleared at the start, aim/shoot/cursor read by the next control
step), collider sizes and minimum gap (§2.2, tests), visible-hull cadence (§3.3),
path queries (§3.5), human steering choice (§3.6, without the steering buffer),
the take/equip helper (§3.9, simplified), the unsynced stream for every draw (§6).

Enemy AI (2026-12-21, `sim/ai/enemy/`, status in `ai-enemy.md`): §2.1 enemy controllers
at spawn, §2.2 enemy part (`ai` element choice, play-dead roll), §3.6 enemy steering
choice, §3.7 gap steering and §3.8 escape search (used by the enemy AI). AI targets
(`sim/ai/targets.rs`): §4.1 owners (characters at spawn with the species' `visibility`
and `noise`, hulls at load, items with `<aitarget>` at load or first update, walls keep
their own sight in `WallState`), §4.2 item data (`AiTargetDef` in the item prefab; the
sonar `Range` rule of `sonar.md` §2.1), §4.3 setter, clamp and update flag, §4.4 fade in
item update step 3, §4.5 indetectable (flag and ranges), §4.6 sector (sonar pings), §4.7
writers: characters (§4.7.1, without chat and voice), hulls (§4.7.2), sonar pings, engines
(their hull too), ranged weapon use, melee swings, projectile launches, turret launches,
light components, the reactor (§4.7.3). Since 2026-12-22 also talking (§4.7.1), a scooter in use
and status effects that set `SoundRange`/`SightRange`. Not yet: the scanner, "an item stays active while its target needs
updates" (items are always updated), the `aitargets` debug draw, the bots' noise check.

Not yet: unequip/re-equip helpers, network and save hooks (§7–§8). The AI
decision runs after all character updates instead of interleaved (documented in
`sim/ai/mod.rs`).

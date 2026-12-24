# Human AI: controller, objective framework, orders, idle, find safety, go-to (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: the AI that drives human characters that are not controlled by a player (crew bots,
outpost and mission NPCs, and any non-human species with `UseHumanAI`): the
`HumanAIController` update, its sensing of danger (visible hulls, hull safety, unsafe
hulls), reporting problems to the crew, enemy spotting and the reaction to being
attacked (up to the creation of a combat objective), the diving-gear and item-handling
rules, crouch/run/facing decisions, the **objective framework** (`AIObjective`,
`AIObjectiveLoop`, `AIObjectiveManager`: priorities, current objective, orders, forced
order, dismissal, subobjectives, completion and abandoning, ignore lists), **orders as
data** (`Orders.xml`, the order instance, how an order becomes an objective, job
autonomous objectives), and four concrete objectives that belong to the framework: idle,
find safety, go-to/follow/wait, return. Mental states, NPC chatter and the AI ship
captain appear as hooks.

Not here (link targets): the concrete task objectives (extinguish, fix leaks, repair,
operate, rescue, combat, get item, find diving gear, pump water, charge batteries,
contain, prepare, cleanup …) are `ai-objectives.md`; the AI base class, AI targets,
per-tick order of AI parts and the common random streams are `ai-core.md`; waypoints,
path finding and steering are `ai-pathfinding.md`; monsters are `ai-enemy.md`; skills,
jobs and skill checks are `character-info.md`.

Related specs: `game-loop.md` (§4 character update, "AI decision update"
[authority]), `random.md` (§3 `Rand` streams; every draw here is on the unsynced stream),
`hull-water.md` (§2 hull state, §2.8 oxygen, §4 gaps), `fire.md` (§1.1 damage range,
§9.1 range box, §9.4 path distance), `doors.md` (door gaps), `wall-damage.md` (breach
gaps, 96 px sections), `submarine-format.md` (§3 hulls, `IsWetRoom`, `AvoidStaying`),
`inventory.md`, `item-containers.md` (autofill), `interaction.md` (can-interact,
selecting), `character-health.md` (oxygen, stun, afflictions), `afflictions.md`
(psychosis), `reactor.md` (§13), `engine-steering.md` (autopilot), `pumps-vents-oxygen.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `C/` =
`Barotrauma/BarotraumaClient/ClientSource/`, `V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

Reference source (paths relative to the reference repo root):

- `S/Characters/AI/HumanAIController.cs` (everything in §2–§8)
- `C/Characters/AI/HumanAIController.cs` (debug overlay only, §20.4)
- `S/Characters/AI/AIController.cs` (visible-hull refresh, `TakeItem`,
  `ReequipUnequipped`, escape — hooks)
- `S/Characters/AI/Objectives/AIObjective.cs`, `C/Characters/AI/Objectives/AIObjective.cs`
  (§9), `AIObjectiveLoop.cs` (§10), `AIObjectiveManager.cs` (§11), `AIObjectiveIdle.cs`
  (§13), `AIObjectiveFindSafety.cs` (§14), `AIObjectiveGoTo.cs` (§15),
  `AIObjectiveReturn.cs` (§16)
- `S/Characters/AI/Order.cs`, `S/ContentManagement/ContentFile/OrdersFile.cs`,
  `S/Map/OrderTarget.cs` (§12)
- `S/Characters/AI/MentalStateManager.cs`, `S/Characters/AI/NPCConversation.cs`,
  `S/Characters/AI/ShipCommand/*.cs` (§17, hooks)
- `S/GameSession/CrewManager.cs`, `C/GameSession/CrewManager.cs`,
  `V/GameSession/CrewManager.cs` (orders, reports, quick assignment, conversations)
- `S/Characters/Character.cs` (`SetOrder`, current-order list maintenance,
  `GetVisibleHulls`, team change, job predicates, pressure protection),
  `S/Characters/AICharacter.cs` (update guard), `S/Characters/CharacterInfo.cs` (manual
  order priority, order save/load), `S/Characters/Jobs/JobPrefab.cs` (autonomous
  objectives, idle behaviour, appropriate orders)
- `S/Characters/CharacterEventData.cs`, `V/Characters/CharacterNetworking.cs`,
  `C/Characters/CharacterNetworking.cs`, `V/Networking/ChatMessage.cs`,
  `V/Networking/GameServer.cs` (network hooks, §20)
- `S/Map/Hull.cs` (connected hulls, `AvoidStaying`, `LeadsOutside`), `S/Map/MapEntity.cs`
  (linked entities), `S/Map/FireSource.cs` (damage range), `S/Map/Structure.cs` (gap
  openness constants), `S/Tags.cs` (tag values)
- Read for numbers in the worked examples only (their rules are `ai-objectives.md`):
  `AIObjectiveOperateItem.cs`, `AIObjectiveFixLeaks.cs`, `AIObjectiveFixLeak.cs`,
  `AIObjectiveExtinguishFires.cs`, `AIObjectiveExtinguishFire.cs`,
  `AIObjectivePumpWater.cs`, `AIObjectiveFightIntruders.cs`, `AIObjectiveCombat.cs`,
  `AIObjectiveFindDivingGear.cs`, `AIObjectiveGetItem.cs`

Shipped build (decompiled, user decision 2026-12-20, `AGENTS.md` §2.1): the best-hull
search of find safety in `Barotrauma.dll` 1.15.40.0 (SHA-256 `fb00fe34…0b4e`) and its
three call sites (find safety, combat retreat, rescue), only to compare with the public
source (§14.5). No decompiled output is kept in the repository.

Install data (1.15.40.0, read only): `Content/Orders.xml`, `Content/Jobs.xml`,
`Content/Submarines/Humpback.sub`, `Content/Items/**` (`isdangerous` items, `chair`
tags, diving-suit lockers).

---

## 1. When the human AI is used

1. A character created with AI gets a `HumanAIController` when its species is `human`
   or its character params set `UseHumanAI`; otherwise an enemy controller
   (`ai-enemy.md`). Created right after the character itself, so the character's
   submarine is known but its *current hull* field is still empty at that moment (it is
   first filled by the character update). This matters for the first autonomous
   objectives (§11.3).
2. A character counts as a **bot** when it is not a player and its controller is a human
   AI controller that is enabled. Player characters also own a human AI controller (it
   exists for every human), but it never updates for them; its attack-response part is
   still called for players (§6.4).
3. The controller updates only on the machine with authority (single player or server),
   only when the character is enabled, not controlled by the local player, not remotely
   controlled, not dead/unconscious/incapacitated and not stunned (`game-loop.md` §4,
   `ai-core.md`). Clients never run bot decisions; they see their results through
   movement, item and chat sync (§20).
4. A debug switch disables all crew AI (the update returns immediately); off by default.
5. Optional parts: a **mental state manager** (created only for escort-mission
   characters, §17.1) and a **ship command manager** (created for AI-crewed submarines,
   §17.3).

## 2. Controller state

| State | Initial | Meaning |
|---|---|---|
| objective manager | new (§11) | Owns objectives and orders. Creating it creates the autonomous objectives (§11.3). |
| sort timer | U(0, 1) s | Time to the next objective sort (§3 step 10). |
| report timer | U(0, 1) s | Time to the next problem report (§5). |
| react timer | reaction time (§2.1) | Time to the next "react" cycle (§3 step 14). |
| crouch timer, crouch flag | 0, false | §8.1. |
| unreachable-clear timer | 0 | When ≤ 0: clear unreachable hulls and ignored items, restart at 30 s. |
| unreachable hulls | empty set | Hulls a go-to could not reach (find safety adds, §14.4). |
| unsafe hulls | empty set | Hulls whose safety ≤ 40 (§4.4). |
| ignored items | empty list | Containers that failed as stowing targets (§7.4) and items others ignore. |
| dirty hull set | empty | Hulls to recompute in the next react cycle (§4.4). |
| known hulls | empty map | Cached safety per hull with a 0.5 s staleness timer (§4.3). |
| current hull safety | 100 | Safety of the hull the bot stands in, last computed (§4.3). |
| attack accumulators | empty | Per attacker: summed attack result while active, and while incapacitated (§6.4). |
| heal memory | empty | Per healer: recent heal amount (§6.4). |
| freeze flag | false | Set after reacting to an attack while incapacitated (§6.5). |
| was-dead flag | false | §6.4. |
| steering | inside = indoors steering manager, outside = plain steering manager | Which one is active is chosen in §3 step 8 (`ai-pathfinding.md`). |
| steering buffer | 0 (clamped to 500 on first use) | §3 step 8. |
| obstacle timer, blocked flag, use-level-waypoints flag | 0, false, false | §3 step 6. |
| enemy check timer | 0 | §3 step 7. |
| stop-combat-outside time | none | Earliest absolute time after which the bot neither starts nor keeps fights while outside. Set by other objectives (dives); cleared whenever the bot is inside a submarine. |
| flip timer | 0 | §8.3. |
| auto-face-movement | true | Reset to true at the end of every update. |
| hostile teams | empty set | Teams this NPC treats as hostile (§6.8). |
| ceasefire, ignore faction hostility | false, false | §6.8. |
| can mark player team hostile | true | §6.8. |
| hearing | 1 | Multiplier on the sound range of "provocative" AI targets; used only by the fight-intruders/inspect-noises objectives. |
| report range | +∞ | How far other bots receive this bot's reports (§5.3). |
| find-weapons range | +∞ | Read by combat/prepare objectives. |
| aim speed, aim accuracy | 1, 1 | Setters clamp: speed ≥ 0.01, accuracy 0..1. Read by combat. |
| structure-damage accumulators | empty | Per attacker: total and per-second (§6.7). |
| items to relocate | empty | §7.6. |
| find-item state, item index | none, 0 | Incremental container search state (§7.4). |
| dragged timer, refuse-dragging timer | 0, 0 | §3 step 12. |

### 2.1 Reaction time

`reaction time = 0.3 × U(0.75, 1.25)` (0.225–0.375 s), a fresh draw each time it is used.

## 3. The controller update (per tick, authority)

Steps in order. dt = tick length.

1. If the character is removed: stop. If incapacitated: stop (and the freeze flag is
   cleared only when not incapacitated). Otherwise, if the "attacks while incapacitated"
   accumulator is not empty, clear it (those attacks were already answered, §6.4).
   Clear the was-dead flag.
2. **Attack response**: the respond timer decreases by dt; when ≤ 0, answer every entry
   of the active attack accumulator (§6.5) in insertion order; for each answered
   attacker that also has a heal-memory entry, lower that entry by 5 (and cap it at
   100); drop it when ≤ 0. Then clear the accumulator and restart the timer at 1 s.
3. Base controller update: refresh the visible-hull list on its own cadence
   (`ai-core.md`; see §4.1 for the list).
4. Every known-hull safety timer decreases by dt (§4.3).
5. Unreachable-clear timer (§2).
6. **Outside obstacle check** (only while the character has no submarine, i.e. swimming
   in the level): the obstacle timer decreases by dt; when ≤ 0:
   - remember whether the current path is valid; clear the blocked and
     use-level-waypoints flags; timer := 5 s;
   - take the spatial target: the selected AI target's entity, else the target of the
     last active go-to objective. If there is one and (it is outside any submarine, or
     the bot is not within 2000 px of its **selected AI target** — no selected target
     counts as "not within"): cast a ray from the bot to the target against
     level and wall bodies (ignoring the target's own submarine body if any). A hit sets
     *blocked*. *Use level waypoints* := blocked and the hit body is not a submarine
     (or is a ruin). If the current valid path uses waypoints of the wrong kind (level
     waypoints wanted but the path contains submarine/ruin nodes, or the opposite), the
     path is reset.
   - otherwise, if the path is valid: timer := 1 s; for every submarine docked to the
     main submarine (excluding the main sub), cast a short ray from the bot toward the
     current path node, clamped to 5 × the collider's front-extent length, in that
     submarine's frame; any obstruction marks the current path unreachable.
   Inside a submarine both flags are simply false.
7. **Enemy spotting** (§6.2) runs when the bot is outside, or when it is on the player
   team, not escorted, and standing in a submarine of a non-friendly team. Timer: every
   `0.2 × U(0.75, 1.25)` s.
8. **Steering mode**: indoor (path) steering is used when the bot is inside, or blocked,
   or has a valid path, or is near its selected AI target's submarine: distance to that
   submarine's position < steering buffer + half the submarine's larger border dimension
   (false when there is no selected target or it is outside). When switching to
   indoor steering it is reset and its path cleared; when switching to outdoor steering
   it is reset. While indoor steering is used and the bot is within 5000 px (same
   submarine-relative measure) the buffer grows by 100/s, otherwise it is reset to 500;
   with outdoor steering it is 500. Always clamped to 500..5000.
9. Apply the crouch flag computed on the previous crouch check to the humanoid animation,
   then run the crouch check (§8.1). Clear the character's inputs.
10. Sort timer: if > 0 decrease by dt; else sort objectives (§11.6) and restart at 1 s.
11. Update objectives (§11.5).
12. **Refuse being dragged**: skipped for characters whose NPC preset allows indefinite
    dragging, escorted characters and characters with locked hands. If nobody drags the
    bot, or the dragger is not a player, or is in the bot's team, or the bot opted in to
    friendly access by that character: the refuse timer decreases by dt and nothing
    else. Otherwise the dragged timer grows by dt; when it exceeds 10 s, or exceeds 0.5 s
    while the refuse timer is still positive (recently broke free), the bot breaks free
    (the dragger deselects it), the dragged timer resets, the refuse timer := 30 s, and
    the bot says the `dialogrefusedragging` line (delay 0.5 s, min 5 s between).
13. Report timer decreases by dt (if > 0).
14. **React cycle**: if the react timer > 0 it decreases by dt (and while a container
    search for stowing is in progress, §7.4, the item-unequipping routine runs every
    tick). Otherwise:
    1. update the character's team (team-change hook);
    2. if the bot is in a hull: player-team bots **propagate** the safety of every
       visible hull to the whole crew (§4.4), other bots refresh only their own; each
       of these hulls is removed from the dirty set; then every remaining dirty hull is
       refreshed. Then the dirty set is cleared (also when not in a hull);
    3. if the report timer ≤ 0: when the bot is in a submarine of its own team (or of
       its original team, or of a friendly team, or the bot is escorted) that is not a
       wreck, report problems (§5); otherwise only make itself a rescue target if it is
       a valid one (so bots treat themselves while swimming outside). Report timer :=
       1 s;
    4. speak about own issues (§5.5);
    5. unequip unnecessary items (§7.4);
    6. react timer := reaction time.
15. If there is no current objective: stop here.
16. **Act**: do the current objective (§11.8).
17. **Run decision**: run = not force-walk and (force-run or the current priority
    (§11.10) > 50). If the current objective is a go-to, its own run rule decides
    (§15.6).
18. If nobody is dragging the bot, or it wants to run: update the active steering with
    the character's current speed for (run and can-run). (A dragged bot that is not
    running lets the dragger move it.)
19. Movement post-processing (§8.2), then facing (§8.3); auto-face-movement := true.
20. Mental state update (§17.1), then ship command update (§17.3).

## 4. Sensing danger

### 4.1 Visible hulls

The list of hulls a character "sees" (a cheap approximation, not line of sight). Empty
when the character has no current hull. Otherwise:

1. the current hull;
2. every hull H of the current hull's **connected-hull set with search depth 1**
   (§4.5, including the current hull itself) that has a gap with openness > 0.9, linked
   to the current hull, closer than 500 px to the character, provided H's centre is
   closer than 1000 px to the character;
3. every hull reachable through editor hull-to-hull links from the current hull
   (recursively, unlimited depth) that is not in the set of step 2 and has a gap with
   openness > 0.9 closer than 500 px to the character that the character can see
   (`ai-core.md` visibility check), provided its centre is closer than 1000 px.

Quirk (reproduce): step 2 tests the current hull itself too, so whenever the current
hull has any open (> 0.9) gap within 500 px and its centre is within 1000 px, the
current hull appears **twice** in the list. This doubles its weight in the water ratio
of §4.2. The list is a reused buffer; the controller keeps the last computed list until
its next refresh (`ai-core.md` owns the refresh cadence).

Closed doors, hatches and duct blocks have gap openness ≤ 0.9 while closed, so a bot
behind a closed door does not see the next room (`doors.md`).

### 4.2 Hull safety (0–100)

Inputs: the hull (or none), a list of "visible hulls" (may be absent), the character, and
four ignore flags (water, oxygen, fire, enemies) plus "ignore pressure protection".

1. **Pressure**: without the ignore-pressure-protection flag: no hull → 100 if the
   character is protected from pressure, else 0; a hull with lethal pressure > 0 and an
   unprotected character → 0. With the flag: no hull → 0. "Protected from pressure" =
   immune to pressure (does not need air, has the pressure-immunity ability flag, or god
   mode) or pressure protection ≥ the real-world depth at the character's position
   (depth 1 when no level is loaded).
2. **Oxygen factor** `fo = lerp(0.39, 1, invlerp(30, 70, hull oxygen %))` (clamped
   inverse-lerp). So ≥ 70 % → 1; ≤ 30 % → 0.39, which alone gives safety 39, just under
   the threshold. `fo = 1` when ignoring oxygen, or when the character does not need
   oxygen, or its low-oxygen resistance ≥ 1.
3. **Water factor** `fw = lerp(1, 0.2, r)` where r = Σ water volume ÷ Σ volume over the
   given visible hulls (duplicates counted, §4.1), or over the hull alone when no list is
   given. `fw = 1` when ignoring water **or when the character is protected from
   pressure** (a diving suit good for the depth makes water harmless here).
4. **Fire factor** (unless ignoring fire): for the hull and each entity in its editor
   link list (non-hulls count 0): 1 if any fire source of that hull has the character
   inside its damage box (`fire.md` §9.1 step 1, damage range = `min(10 √w, 250)`),
   else `0.5 × number of fire sources + Σ damage range ÷ hull width`. Sum over the hull
   and its linked hulls; `ff = 1 − clamp(sum, 0, 1)`. Any fire therefore halves safety
   at least.
5. **Enemy factor** (unless ignoring enemies): count characters that have a current hull
   and are, without a visible list, in the hull or in a hull linked to it (weight 1); with
   a visible list, in one of the visible hulls (weight 1 when in the hull or linked to
   it, else 0.25). Only characters that are enabled and conscious, not friendly to the
   evaluating character (§6.1) and not handcuffed count. `fe = 1 − clamp(0.9 × count, 0,
   1)`.
6. **Dangerous items**: `fd = 0` if any item flagged dangerous is in the hull, else 1.
   Vanilla dangerous items (`isdangerous="true"`): `acidemitter`, `acidmistemitter`,
   `incendiumemitter`, `ballastfloratoxins`, `ruintoxins`. The flag can be changed per
   item instance at run time.
7. safety = `clamp(100 × fo × fw × ff × fe × fd, 0, 100)`.

**Objective safety** (used by other specs, no cache): the same formula for the
character's current hull and its visible hulls, ignoring nothing but with
"ignore pressure protection" set.

### 4.3 The bot's own view: flags and cache

When a bot evaluates a hull for itself:

- ignore fire ⇔ its current order is the extinguish-fires loop with priority > 0, or an
  extinguish-fire objective is active anywhere in its current objective's tree;
- ignore oxygen ⇔ it has diving gear with an oxygen source (§7.2);
- ignore enemies ⇔ it has a fight-intruders objective **or** order (captains and
  security officers have one autonomously, §12.5, so they never count enemies here);
- ignore water: never.

For its current hull with no explicit list it uses its visible hulls; it then stores the
result as **current hull safety**. With no hull at all, this bot-view helper returns 0
for a pressure-protected character and 100 otherwise — the opposite of the plain formula
(§4.2 step 1). Reproduce; in practice it is only reached for a bot outside, whose find
safety ignores it anyway (§14.2), see §23.

**Cache**: per bot and per hull, the last value and a 0.5 s timer (decreased in §3
step 4). Reading a hull's safety returns the cached value while the timer is positive;
otherwise it recomputes with the flags and list given **by that caller** and restarts the
timer. The cache does not remember which flags or list produced the value, so a value
computed by find safety's hull search (§14.4, other flags, connected-hull list) can be
returned to the next ordinary reader within 0.5 s, and vice versa. Reproduce. The
no-hull case is never cached.

### 4.4 Unsafe hulls, propagation, dirty hulls

- **Refresh** of hull H by a bot: if H is in its dirty set, use H's connected-hull set
  with search depth 1 (§4.5) as the list, else no list; read the safety (cache rules,
  §4.3); safety > 40 → remove H from unsafe hulls, else add it.
- **Propagate** (player-team bots, §3 step 14.2, and player reports §5.4): every bot in
  the crew (§5.3 crew definition, any range; the seeing bot itself included) refreshes H
  **for itself**: with its own flags (§4.3), its own cache and its own dirty set, and
  with no visible list unless H is dirty for that bot. The seeing bot's verdict is
  **not copied**: a suited bot that finds a low-oxygen room safe does not make it safe
  for an unsuited crewmate, and an unsuited bot's "unsafe" does not stick on a suited
  one. The crew thereby "radios" danger: a fire seen by one bot makes the room unsafe for
  all.
- **Dirty**: objectives ask for a recomputation of a hull (go-to targeting an unsafe hull
  or with an unsafe hull on its path, §15.2 step 6 — only when the current objective does
  not ignore unsafe hulls and the bot has no order or is waiting; idle stay-in-hull,
  §13.2 step 7); the hull is refreshed in the next react cycle. Operate-item does **not**
  ask: its priority is just 0 while the target's hull is unsafe (`ai-objectives.md` §5.1).
- Nothing else removes a hull from the unsafe set: there is no periodic sub-wide refresh,
  and entries never decay or expire (the 0.5 s cache of §4.3 only holds the **value**; the
  set changes only on a refresh). A hull nobody sees and nobody asks about stays unsafe
  (or safe) as last computed. Checked against the reference, spec review 2026-12-21; see
  §4.7 for what this means after a sub-wide danger.

### 4.5 Connected hulls (search depth quirk)

The hull graph helper collects hulls reachable through gaps (both linked entities of each
gap; optionally skipping gaps whose openness ≤ 0). Its "search depth" is not a depth: a
single counter is incremented for **every** newly discovered hull, and a hull's own gaps
are expanded only while the counter ≤ depth; expansion is depth-first in gap-list order.
With depth 1 the result is: the start hull, all its direct neighbours, and the direct
neighbours of the first neighbour discovered. With depth 5 (diving gear, §7.1) it is the
start hull, its neighbours and roughly the next few hulls along the first branches.
Reproduce exactly (`hull-water.md` §4 owns gap linking and gap-list order).

### 4.6 Hull safety examples (one character, no suit, oxygen 100 %, no enemies)

| Situation | fw | ff | safety | unsafe? |
|---|---|---|---|---|
| Dry room | 1 | 1 | 100 | no |
| Water ratio r | 1 − 0.8 r | 1 | 100 − 80 r | from r ≥ 0.75 |
| Humpback medbay (720 px wide), one fire 100 px wide, character outside its box | 1 | 1 − (0.5 + 100/720) = 0.361 | 36.1 | yes |
| Same fire, character in the box | 1 | 0 | 0 | yes |
| Oxygen 50 %, dry | 1 | 1 | 69.5 (fo = 0.695) | no |
| Oxygen 30 % | 1 | 1 | 39 | yes |

### 4.7 After a sub-wide danger (stale unsafe hulls)

Checked against the reference (spec review 2026-12-21). When a danger covers the whole sub
(e.g. oxygen below 31 % everywhere), every hull a bot sees while it lasts becomes unsafe for
it. An entry clears only through §4.4: a crew bot sees the hull again (propagation), or an
objective asks for it (dirty). The suit does count, but only when a refresh happens: a bot
wearing gear with an oxygen source ignores oxygen (§4.3), so each hull it refreshes now
reads safe. Idle filters candidates by the unsafe set whether or not the bot wears a suit
(§13.3). Nothing makes a suited bot treat its stale entries as safe.

**Humpback, idle-only crew in engineering (hull 569), suits on.** The bots see 569, the
central access passage 571 through the open hatch gap 577 (when within 500 px of it), and
the bilge 570 through the open floor gap 576 (a wet room, never an idle target). Hull 571's
other exits are closed button doors 664 (engine room 573) and 1014 (medbay 581) and the
closed duct 461, so it shows nothing new. Idle therefore only moves between 569 and 571, and
every other hull keeps its stale "unsafe" until the end, even after oxygen recovers. The
original behaves the same. The loop breaks only through:

- an order: while a bot has an order other than wait, its go-tos do not abandon on unsafe
  hulls (§15.2 step 6). Their paths open doors, so new hulls become visible;
- a reported loop target: its go-to finds the target hull unsafe, asks for a
  recalculation, abandons this attempt, and on the next react cycle the suited bot reads
  the hull as safe and the loop retries;
- a player's report (§5.4).

Loop targets need reports (§5.6), so in an idle-only run with no player none of these
happens, and broken items in the unseen rooms stay unrepaired.

## 5. Reporting problems to the crew

### 5.1 What a bot reports (every report cycle, §3 step 14.3)

Only while the bot is in a hull. The bot is "fighting" when a combat objective is active
in its current tree and "fleeing" when find safety is. Speech is allowed when its speech
impediment < 100 and it is not escorted. For each visible hull, in list order, and
remembering only the **first** report order created in this cycle:

1. **Intruders**: every enabled, detectable character in that hull that is a valid
   fight-intruders target for the bot (`ai-objectives.md`, own sub only): add it as a
   fight-intruders target (§5.3); if that succeeded and no order yet → order
   `reportintruders` on that hull. Escorted special cases: if the intruder is an escaped
   prisoner (and the bot is not a prisoner) the bot speaks `orderdialog.prisonerescaped`
   immediately and suppresses the normal speech; if the intruder's own AI is mentally
   unstable (and the bot is not) it speaks `orderdialog.mentalcase` likewise. Then, if
   the bot has no event-assigned combat behaviour and is not fighting, it **immediately
   adds a combat objective** against that intruder (offensive if §6.2's offensive rule
   holds, else defensive), so it reacts before the slower loop objectives do.
2. **Fire**: if the hull is a valid extinguish target (has fire, on the bot's sub or a
   connected one, no ballast flora in it) → add target; if added and no order yet →
   `reportfire`.
3. **Ballast flora**: if a ballast flora of the bot's submarine has broken through and
   has more than 2 living branches in that hull → `reportballastflora` (no target list).
4. If not fighting: **leaks**: each gap of the hull that is a valid fix-leaks target
   (own sub, not into other subs) → add target; if added, no order yet and the gap is
   not room-to-room → `reportbreach`.
5. If also not fleeing:
   - (outpost NPCs only) react to someone dragging a corpse of their team that was killed
     by the dragger's team, if seen: say `dialogdraggingcorpsereaction(security)` and add
     an arrest (security) or retreat combat objective against the dragger; one per cycle;
   - **injured**: each character in the hull that is a valid rescue target → add target;
     if added, no order yet, (the bot is not a medic, or the injured one is the bot
     itself) and the bot is not already rescuing → `requestfirstaid`;
   - **broken devices**: each repairable item in the hull that is a valid repair target
     and has at least one repairable component below its repair-icon threshold
     (`repair.md` §2.4) → add target; if added, no order yet and the bot is not already
     repairing → `reportbrokendevices`, targeting that item's first repairable component.

### 5.2 Speaking the report

If an order was created and speech is allowed: the chat text is the order's report line
for the hull's display name (§12.2 chat messages). Friendly NPCs (outpost dwellers) only
say it as normal speech, with a per-(order, room) cool-down of 60 s. Player-team bots add
the order to the crew's **active orders** (fade-out 20 s); only if it was not already
active (same order and same hull, or a hull linked to it) the bot says it on the order
channel, and on a server the order chat message is broadcast (manual priority 3, target
= the hull, giver = the bot). An already-active report only gets its fade-out restarted.

### 5.3 Adding targets (the crew's shared knowledge)

"Bots in the crew" of a caller = characters that are enabled, conscious, in the caller's
team, not incapacitated, bots, with a human AI controller; optionally within the caller's
report range (path distance through hulls with closed doors counting double,
`fire.md` §9.4; straight distance when either is outside; infinite range skips the test).
A caller with speech impediment ≥ 100 reaches only itself.

Adding target T for loop type L: walk the crew in character-list order; the **first** bot
whose L objective accepts T (not already reported, valid for that bot) receives it, and
nobody else in this call. The call returns whether anyone received it. Consequence
(reproduce): a problem spreads to one additional bot per report call; with one witness
reporting every ~1–1.4 s, a crew of five learns about a fire over ~5 s, in character-list
order. Completing a loop subobjective removes the target from every crew bot's reported
set (§10.5).

### 5.4 Reports from players

When a player issues a report order (single player: directly; multiplayer: the server on
receiving it), for the given hull (or every hull the player sees): propagate its safety
(§4.4) and add the matching targets to the crew: `reportfire` → that hull; `reportbreach`
→ every valid leak of the hull; `reportbrokendevices` → every valid repairable item in the
hull **that is not entirely below its repair threshold** (note the opposite test to §5.1);
`reportintruders` → valid intruders there; `requestfirstaid` → valid rescue targets
there. Other report identifiers do nothing.

### 5.5 Speaking about own issues

Player-team bots and dwellers of a player-owned outpost with speech impediment < 100,
each react cycle, each with a delay `U(0.5, 2)` s and at most once per 30 s per line:
oxygen < 30 → `DialogLowOxygen`; bleeding above its treatment threshold and not a medic
→ `DialogBleeding`; outside or in a hull with lethal pressure and not protected:
`DialogInsufficientPressureProtection` if it has some protection, else `DialogPressure`
with the room name (only when in a hull). The delay is drawn even when the line is then
suppressed by its cool-down.

### 5.6 What the crew can learn about (rooms behind closed doors)

Checked against the reference (spec review 2026-12-21). The fire, leak, rescue,
intruder and repair loops of autonomous (non-order) objectives target only what has been
reported (`ai-objectives.md` §1.2 "requires reports"), and a report needs the hull in some
bot's visible-hull list (§4.1). There is no other route:

- nothing is seen through walls or closed doors (a closed door's gap is ≤ 0.9 open);
- the job objectives `repairsystems` / `repairmechanical` / `repairelectrical` of mechanic,
  engineer and assistant (`Jobs.xml` autonomous objectives) are not orders and need reports;
  only an objective that is the bot's **current order** ignores the reported set;
- no crew behaviour inspects rooms for broken devices (`inspectnoises` is for security
  jobs and is about noises); the AI ship captain (§17.3) that issues repair orders exists
  only on AI-crewed subs, not for the player's crew;
- any bot reports, whatever its job, from its own current hull or any visible hull.

A room that bots avoid (wet rooms: idle never picks them, §13.3) is therefore learnt about
only when a bot is inside it for another reason, or sees it through an **open** gap.

**Humpback, junction box 367 in the airlock access (hull 568).** Hull 568 is a wet room in
vanilla (saved `IsWetRoom="True"`, and forced anyway because its room name contains
`airlock`). Its only inner door, 265 (`doorwbuttons`, closed at start), is **self-closing,
not automatic** (corrected 2026-12-21 from the saved sub and the reference): motion sensor
349 at the door (`Target` Any, `RangeX` 120, `RangeY` 100, `DetectOffset` 0,−100,
`MinimumVelocity` 0) feeds OR 389 (`TimeFrame` 4, saved `Output=""`, `FalseOutput="0"`)
into the door's `set_state` (`signal-components.md` §2, §21). While anyone was detected in
the last 4 s the gate's chosen output is empty, so it sends **nothing** and the door keeps
whatever state it has; once nobody has been detected for 4 s it sends `"0"` every update and
the door closes (or stays closed). Nothing in the sub sends a non-`"0"` value to the door, so
the chain can only **close** it. Its detection rectangle is about x 352…592, y −331…−131
(engineering 569's floor area within ~110 px of the door, plus the left part of 568); with
minimum velocity 0 a character standing still there counts too — which only keeps an
already open door open.

Door 265 opens only when a character uses it: a player clicking it, or a bot whose path
goes through it (door handling, `ai-pathfinding.md` §7.3). It closes about 4 s after the
last character leaves the rectangle. While open (openness 1 > 0.9) a bot in engineering
within 500 px of the door gap 539 sees hull 568 (its centre (808, −200) is within 1000 px),
and its next report cycle (≈ 1–1.4 s) reports JB 367 once it is below its repair-icon
threshold. Reasons for a bot's path to pass door 265: fetching a diving suit or oxygen tank
from 568's lockers and shelves (§7), going out through the airlock, or an order or objective
whose target is in 568. Using ladder 399 or standing near the door does **not** open it.
Idle wander never enters 568 (wet room, §13.3) and keeps a bot ≥ 150 px from the closed
door (`ai-pathfinding.md` §7.6). So in the original JB 367 stays unreported unless such a
trip happens; a run without one leaves it
unreported, as in Abyssal (UNVERIFIED 4).

**Humpback, the worn oxygen generator 541.** Checked against the reference and the install
(spec review 2026-12-21). Nothing in the crew AI reacts to low oxygen except diving gear
(§7, find safety §14): no objective checks the generator, and nothing reports items from a
distance or below a threshold without seeing them. A worn device is reported only by the
§5.1 rule: its hull must be visible and the device below its repair-icon threshold, which
is half of `RepairThreshold` (`repair.md` §2.4). For the oxygen generator that is 80 ÷ 2 =
**40 %**. The generator wears 0.125 % per second while running, after a start delay of
U(120, 750) s, so from 100 % it reaches 40 % about 480 s after it starts wearing. Its output
scales with (condition ratio)² (`pumps-vents-oxygen.md` §5.2), so at the moment it first
becomes reportable it already gives only 16 % of full output (36 % at condition 60). The
generator sits in hull 572 (`roomname.oxygengenerator`), reached only through button door
263 from the electrical room 558 (closed at start) or the closed duct 461 from the central
passage 571. Only a bot whose path enters 572 or opens door 263 sees it. Idle can pick 572
(not wet, 432 px wide), but rarely, from far away, and only while 572 and the path to it
are not unsafe (§13.3). A run in which nobody reports the generator before oxygen gets low
is therefore plausible in the original.

## 6. Hostility, enemy spotting and reaction to attacks

The combat objective itself (how a bot fights, retreats or arrests) is
`ai-objectives.md`. This section decides **when** one is created and with which mode:
`Defensive`, `Offensive`, `Arrest`, `Retreat`, `None` (= do nothing).

### 6.1 Friendliness between two characters (A judges B)

1. A = B → friendly.
2. B has a temporary "targeting disabled" timer and is not trying to attack A → friendly
   (unless the caller ignores pacified creatures).
3. B is a husk (and the caller does not ignore husk disguise; "only same team" implies
   ignoring it) → friendly exactly when A is disguised as a husk.
4. Both prisoners, or both hostile escortees → friendly.
5. Not in the same team and (only-same-team requested, or the teams are not friendly) →
   hostile.
6. B is a pet → friendly if same team or A's team is not "None".
7. Different species/group (`character-params.md`) → hostile.
8. Same team → friendly.
9. Either side's human AI lists the other's team as hostile (and has no ceasefire) →
   hostile.
10. In a campaign, if one of them is in the player team (Team1) and the other is an NPC
    with a human AI: in a friendly outpost level an NPC offering a service that faction
    hostility does not disable is friendly; otherwise friendly unless that NPC is
    aggressive because of a hostile faction (§6.8).
11. Otherwise friendly.

Implementation status (2026-12-21, after a user report that crew and outpost NPCs fought each
other): `ai/hulls.rs` `friendly` implements steps 1, 5 (friendly-team table: same team; Team1/Team2
↔ FriendlyNPC; None → FriendlyNPC), 7, 8, 9 (2026-12-22: the per-character hostile team lists and
ceasefire of `ai/conduct.rs`), 10 (`npcs::has_human_ai`, `friendly_outpost_level`,
`aggressive_due_to_faction`), 11, 3 (husks) and 6 (pets). Not yet: step 2 (no targeting-disabled
timer), 4 (prisoners/escortees). Test
`tests/outpost_npcs.rs::crew_and_outpost_npcs_do_not_fight`.

### 6.2 Spotting enemies

Runs per §3 step 7. Skipped when a combat objective is current or active, or the
stop-combat-outside time has passed. Among all characters in the bot's own submarine
(none = outside), not removed/dead/incapacitated/undetectable, not friendly, within 800
px (bot outside) or 1000 px (inside), not latched onto someone else (`ai-enemy.md`),
within 70° of the bot's head forward direction and visible to the bot: pick the closest
and add a combat objective against it (offensive when the target is weak and the bot has
more than half its vitality, or the bot has a fight-intruders objective/order, or is
forced offensive by params or the `killer` job; else defensive), aborting once the
stop-combat-outside time passes.

### 6.3 Adding a combat objective

Inputs: mode, target, optional delay, abort condition, abort/completion callbacks,
allow-hold-fire, speak-warnings.

1. Mode `None`, or the bot dead/incapacitated/removed, or not a bot → nothing.
2. Ceasefire and mode ≠ retreat and the target is on the player team → nothing.
3. If the bot already has a combat objective in its list:
   - it is offensive and the new mode is not → keep the old one;
   - its enemy is alive, active and within 300 px of the new target → keep the old one
     (prevents flicking between a pack of attackers);
   - else, if mode or target differ: remove the old one and add the new one (no delay).
4. Otherwise add the new one, delayed by the given delay when > 0 (§11.4).
The new objective carries the abort condition, hold-fire and warning flags and the
callbacks. Like every added objective it becomes current only at the next sort (§11.6),
except where noted.

### 6.4 Being attacked: accumulation

Every attack result on the character is passed to its controller (players included):

- Dead now and already dead before → ignore.
- While incapacitated or stunned: for non-player characters accumulate the attack into
  the incapacitated pool (per attacker: afflictions with the same prefab and source add
  their strengths, others append; the karma penalties add; the hit limb of the first
  entry is kept); if this single attack has more than 0.01 total damage, respond at once
  (§6.5) with the accumulated total, passing the single attack separately for reputation.
  Remember whether the character is dead now.
- No attacker, or the character is a player → respond at once with this attack (players
  have no running AI, so this is how NPCs notice attacks on players).
- Otherwise accumulate into the active pool; it is answered once per second (§3 step 2).

An attack result comes from **every** hit on a limb with a source: weapons, bites and the
afflictions of status effects (`status-effects.md` §7.2–§7.3), which is how welding tools
and plasma cutters hurt, a little every tick. What a character does to itself is no attack.
After the controller was told, the attacker's **memory** grows by the damage; it fades by 1
per second, by 0.5 per second below 2 (so that rapid small damage adds up).

Heals: each heal from a healer adds to that healer's heal memory; heal memory is
subtracted from damage when responding, so healing someone with a slightly harmful
treatment does not count as an attack.

### 6.5 Responding to an attack

Let `heal` = the attacker's heal memory, `real = damage − heal` (vitality damage only),
`total = damage including karma-penalty afflictions − heal`.

1. total ≤ 0.01 → ignore.
2. A bot that is alive but incapacitated and not yet frozen: recreate its autonomous
   objectives (drops combat), sort, set frozen. (Unfrozen in §3 step 1.)
3. No attacker, attacker unconscious or removed → ignore (fires and monsters are left to
   find safety).
4. "Same team" = same team, or the attacker is Team1 and the bot is escorted.
5. real ≤ 0 and (attacker is a bot or same team) → ignore (karma-only effects such as
   medicine side effects).
6. Attacker outside any submarine while the bot is inside one → ignore (area attacks).
7. Thresholds: minor 5, major 20; for same-team attackers that are not instigators: 10
   and 40.
8. **Friendly attacker** (§6.1):
   - attacker is doing CPR on this character → ignore;
   - damage to react to = real + the attacker's memory (§6.4); an attack answered from the
     active pool is in the memory already, so it counts about twice; for other-team
     attackers raised to at least `real + min(total − real, major / 2)`;
   - **accidental** (attacker is a bot, neither is mentally unstable, attacker has no
     event combat behaviour): unless the bot is forced offensive, if the attacker is in
     another team, or the bot is not security and the damage exceeds minor → retreat
     from the attacker; nothing else;
   - otherwise: if the attacker is infected by an alien infection or the damage exceeds
     minor, and the attacker is not a player of the same team → inform other NPCs
     (§6.6). If the bot is a bot: determine the mode for itself (§6.5.1); if the attacker
     is a player, the bot is not an instigator and is not already in combat, say a line:
     defensive/retreat → `dialogattackedbyfriendlysecurityresponse` (security) or
     `DialogAttackedByFriendly`; offensive/arrest → `dialogattackedbyfriendlysecurityarrest`;
     none → the security response line only when security and real > 1 (delay 0.5 s,
     10 s between). Add the combat objective with delay = reaction time when real > 1,
     else none (rapid low-damage tools such as welders get an instant answer). Unless the
     attacker was found to be fighting an enemy, notify the campaign that an outpost NPC
     was attacked (reputation; only the latest single attack counts).
9. **Hostile attacker**: if the bot's submarine is connected to the attacker's, inform
   other NPCs; if a bot, add a combat objective with its own mode.

#### 6.5.1 Mode for a character C (the attacked bot or a witness)

C without a human AI → none. Hostile attacker: C outside → defensive if the attacker is
also outside, else retreat; attacker in an unconnected submarine → none if C's current
order operates a controller-driven item (turret gunner keeps shooting), else retreat; C
forced offensive → offensive; C has fight-intruders objective/order → offensive; else
defensive. Friendly attacker (alien infection makes the damage 100):

1. attacker is a player and C is friendly to the attacker and (same team, or the level is
   a player-owned outpost): retreat only for the attacked bot itself when damage > minor,
   else none (player-team bots never fight their own players);
2. C outside or in a submarine not connected to the attacker's → none;
3. any non-friendly active character in C's submarine is in one of the **attacked
   bot's** visible hulls → none (friendly fire during a fight), mark "attacker is
   fighting an enemy";
4. C forced offensive → offensive;
5. witness with an event combat behaviour (not security) → that behaviour's witness
   reaction;
6. an instigator is around (the attacked bot, the attacker, C, or an active instigator in
   C's visible hulls) and the attacker is not one and is friendly to C → none for
   security, otherwise the instigator's witness reaction (default retreat); mark
   "fighting an enemy";
7. attacker is a friendly NPC and nobody is mentally unstable → security: the attacker's
   guard reaction (default offensive); others: its witness reaction (default retreat);
8. otherwise: if C's last active combat objective already targets the attacker, double
   the damage, forbid hold-fire, mark the attacker criminal and acting offensively; a
   criminal attacker raises the damage to at least minor; damage > major → mark criminal
   and offensive, security → offensive, the attacked bot → defensive, witnesses →
   retreat; damage > minor → mark acting offensively, security → arrest, others →
   retreat; else none.

### 6.6 Informing other NPCs

For every other character, skipping: the attacker, the bot, unconscious/removed ones,
those not in the bot's submarine or not in the attacker's, those without a job or that are
instigators, players, those without human AI, those that do not consider the bot
friendly. **If one of them is already in combat, the whole loop stops** (reproduce: the
remaining characters are not informed). Skip those friendly to an attacking monster
(e.g. cultists and husks). A character **witnesses** when the bot's hull or the
attacker's hull is among its visible hulls, or it can see the attacker (through windows).
Non-witnesses are skipped when the bot is knocked down or in another team, when they have
orders, or when out of the bot's report range; and they ignore defensive/retreat modes. A
non-security witness also triggers every security officer of its team (§6.7 trigger rule)
with that officer's own mode. Each informed character adds a combat objective with delay
= reaction time (witness) or `U(2, 3)` s (others).

### 6.7 Offences against NPC property (hooks with constants)

Static reactions used by outposts and NPC subs (campaign reputation is `campaign` spec):

- **Security trigger**: a security bot not already in combat gets a combat objective
  (delay = reaction time) whose completion clears the offender from everyone's
  structure-damage accumulators. "Call the others": try security officers of the team
  in order of distance to the offender; stop after the first that accepts.
- **Characters reacting to an offence** on submarine S: characters of S's team (friendly
  NPCs count a Team1 outpost as their own), within max distance of the offender (and able
  to see it when required), not the offender, not its team, alive, with a job and human
  AI.
- **Structure damage** (walls and items of S by an attacker of another team, only for
  structures indestructible in outposts): thresholds 5 (warning), 20 (arrest), 50
  (kill), 150 (mark team hostile); range 1000 px with visibility, or unlimited when the
  damage comes from outside/another sub (then only characters inside S or a sub
  connected to it react, and only the hostility mark applies). Each reacting character
  accumulates the damage per attacker, capped so that no more than 20 is accumulated per
  1 s window. Crossing 5 (non-criminal attacker, attacker active): one character faces
  the attacker and waits 5 s (if idle and still < 20) and says `dialogdamagewallswarning`
  for walls; crossing 20 or 50, or a criminal attacker: trigger security (arrest, or
  offensive above 50 which also marks the attacker criminal). A non-criminal attacker
  below 5 stops the whole evaluation.
- **Item theft**: items that are level resources are ignored; bots taking oxygen
  sources, extinguishers or diving gear are not thieves. Illegitimate items (or items
  containing some) taken by a non-friendly-NPC: cameras of the thief's submarine within
  1000 px that see the thief notice it and call security; every NPC within 1000 px of
  another team, active, with job, not escorted, who can see the thief notices it unless
  the item is an extinguisher while any connected hull burns, diving gear while any
  connected hull has a fixable leak, or handcuffs the thief is wearing; the first says
  `dialogstealwarning`; security arrests (abort when the thief no longer carries
  illegitimate items and was not criminal; then the officer fetches the item back with a
  get-item objective of base priority 10), else call the others. Planting a bot as a
  mule (taking an illegitimate item from a same-team character) makes the taker
  criminal. The item and its contents are marked stolen once; if noticed, the
  reputation loss is applied (`campaign` hook).
- **Pat-downs** (find thieves loop, otherwise out of scope here): the chance that a
  security NPC inspects a valid non-criminal target is, in a campaign with a current
  location that has reputation, lerp(max, min, the location's normalised reputation)
  with min/max derived from the campaign setting `PatdownProbability`
  (`campaign-setup.md` §2.2, definitions §2.2.2; `campaign-ui/07-campaign-settings.md`);
  otherwise 0.2. Criminal targets are always inspected (1.0); an "inspect everyone"
  request forces 1.0 and widens the inspect distance from 200 to 400 px (criminals 500).
- **Plant uprooted** (player taking a plant from another team's planter): reputation
  hook; characters within 1000 px who see it: the first idle one faces the offender for
  5 s and says `dialogplantuprooted`; security arrests, else call the others.

### 6.8 Hostile teams, ceasefire, faction

- Death of the bot by a killer of another team (the cause of death's killer) → try to mark the
  killer's team hostile **in the dead bot's own list only**. Other NPCs are not marked by a
  death: they answer through their attack reactions (§6.5–§6.6). The only other callers in
  1.15.40.0 are structure damage above 150 (§6.7, every reacting character) and submarine
  encounter missions (`missions.md`).
- Marking a team hostile never happens for player-team bots, never for Team1 by friendly
  NPCs in a player-owned outpost, never for Team1 when "can mark player team hostile" is
  off. It optionally makes the bot's pets that attack when provoked treat every member of
  that team as an attacker (damage 100). When newly added in a friendly (non-player)
  outpost by a human/player/no attacker, the crew-hostile announcement event is triggered
  once (`events` hook).
- Ceasefire hides hostile teams (§6.1 step 9) and blocks combat objectives against the
  player team except retreat. "In hostile faction": campaign only, not escorted; the
  NPC's faction (default: the outpost's faction for friendly NPCs in outpost levels) is
  hostile in the campaign. "Aggressive due to faction" = in hostile faction and not
  ignoring faction hostility.
- Attack target query (for others): the enemy of the current objective when it is combat.

### 6.9 Shared definitions

- **Security officer** (`IsSecurity`): a character whose job is `securityofficer`,
  `vipsecurityofficer` or `outpostsecurityofficer`. Vanilla outpost guards (`securitynpc*` in
  `NPCPrefabs/OutpostNpcs.xml`) use `outpostsecurityofficer`; the hireable ones
  `securityofficer`. Every "security" test of §6 and `ai-objectives.md` §10 uses this rule.
  (2026-12-22: Abyssal tested only `securityofficer`, so outpost guards treated an attack as
  "flee" and never answered: the user's report "guards do not react".)
- **Can see the target** (witnesses §6.6, thieves §6.7): the character, or a camera item,
  has a line of sight to the target that walls do not block (windows do not block).
  Its centre is tried, then the two limbs farthest to the sides of the line of sight (`rays.rs`). Walls that cast
  no shadow and door windows (`doors.md` §11) let the look through here, and only here: everything else a bot
  looks at (§6.2, combat, go-to) is hidden behind them. **Deviation**: the original asks whether the point where
  the *previous* visibility ray of the game ended lies on the window; Abyssal takes the point where this ray meets the door.
- **Connected submarines** (§6.5.1, §6.5 step 9): the submarine itself, every submarine
  docked to it (any depth) and its linked family (outpost modules, shuttles). Outside (no
  submarine) is connected to nothing.
- **Submarine team** (cameras, §6.7): the submarine's team; an outpost, with everything docked
  to it but the crew's own submarines, has the one its location type names (`outpostteam`:
  none for abandoned ones, team 1 for the player's own), the friendly NPCs' without a location.

## 7. Item handling and diving gear

### 7.1 Does a hull need diving gear?

`needs air` = the character needs air and its low-oxygen resistance < 1.
`gaps to outside` = some hull in the hull's connected set (depth 5, skipping closed gaps,
§4.5) has a gap that is not room-to-room with openness > 0.55 (half-way between the small
and large gap openness, 0.35 and 0.75, `wall-damage.md`).

1. No hull, or water > 90 %, or lethal pressure > 0, or gaps to outside:
   *needs suit* = not immune to pressure and (no hull, or lethal pressure, or gaps to
   outside, or the bot's current **order** operates an item located in this hull).
   Result: needs air or needs suit.
2. Else water > 60 %, or a wet room with water > 10 %, or oxygen < 31 % → needs air
   (a mask suffices).
3. Else no.

### 7.2 Does the character have diving gear?

- An item "matches" a tag or identifier when its prefab identifier equals it or it has
  the tag, its condition percentage ≥ the given minimum, (optionally) it is equipped, and
  a custom predicate holds. The inventory is searched recursively by default.
- If an oxygen-source tag is required and the item has its own inventory: if the item's
  container defines a slot restricted to that tag, some contained oxygen source **in that
  slot** with condition % > minimum must exist; otherwise any contained oxygen source with
  condition % > minimum. Only the first matching item is examined (if it fails, the
  answer is no, even if a second suit would pass; reproduce).
- **Suit**: tag `deepdiving`, equipped in an outer- or inner-clothes slot, and (by
  default) suitable for the depth: its wearable pressure protection ≥ real-world depth
  + 500 (`AIObjectiveFindDivingGear` rule, `ai-objectives.md`); with an oxygen source by
  default.
- **Mask**: tag `lightdiving`, equipped, with an oxygen source by default.
- **Diving gear** = suit or mask.
- Minimum oxygen for gear searches: 10 % inside a submarine of the bot's team unless an
  oxygen source with ≥ 10 % is already in the inventory, else 0.01 % (`ai-objectives.md`
  owns the rest of the diving-gear search).

### 7.3 Taking and re-equipping (hooks)

Equipping, swapping out the item in the needed slot, dropping identical items and the
"re-equip what was unequipped" memory are the AI base class's helpers (`ai-core.md`).

### 7.4 Unequipping unnecessary items (each react cycle; every tick while searching)

Skipped when both hands are disabled, there is no current objective, or the bot is not in
a hull. Definitions: *suffocating in suit* = low on oxygen (oxygen amount < 100), head not
in water, wearing a suit (oxygen not required) and carrying no oxygen source with
condition ≥ 1 %. *Carrying* = a contain-item or move-item objective is active.
*Gear needed on path* (for a go-to G) = G has a target whose hull is none and the bot is
not immune to pressure, or the target hull needs gear (§7.1), or the current valid
indoor path has outdoor nodes (and not immune) or passes any hull needing gear.

1. While carrying: if not stowing some other item and the move-item objective moves a
   suit while the active objective is a go-to whose path needs gear → abandon that go-to
   (do not put the suit away on the way to the locker through flooded rooms). Unless
   suffocating in a suit, stop.
2. **Diving gear** (when suffocating in suit, or not stowing another item), only if the
   current hull does not need gear (or when suffocating in suit):
   - keep the gear on when: find safety is current, in water, head in water, climbing,
     outside, in a shuttle, in a non-friendly submarine (unless escorted), any current
     order's objective keeps gear on even while inactive, any objective in the current
     tree keeps gear on (§9.1), the hull's oxygen < 40 %, or the hull is a wet room;
   - remove suit := not keeping it and not (player team with a current wait order);
     when suffocating in suit and the hull has oxygen and (find safety is not current or
     the available oxygen < 1): keep := false and remove suit := true (take it off
     before passing out);
   - take mask off := not keeping it;
   - when neither keeping nor suffocating: if idle is current → remove both; otherwise
     walk the current tree: the first go-to that needs gear on its path forbids removing
     either; a go-to that mimics a followed character decides once each: remove the suit
     / the mask exactly when the followed character has no diving gear.
   - Removing the suit (if equipped, not tagged `divinggear_wearableindoors` and
     interactable): when suffocating, outside, not allowed to interact with items of
     this sub, or the current priority ≥ 50 → drop it on the spot, mark it for relocation
     (§7.6, own outpost included) and re-equip; else (if no other search runs) search
     incrementally for a container (§7.5): found → add a move-item subobjective at the
     front of the current objective (does not drop on failure; on abandon: re-equip and
     ignore that container; on completion: re-equip), mark for relocation, stop for this
     cycle; no container → drop, relocate, re-equip.
   - Taking the mask off: first try to put it in any free general slot; if impossible,
     the same drop / container rules as the suit (move-item without the keep-on-failure
     flag).
   - **Abyssal deviation** (user decision 2026-12-21, setting `return_diving_gear`, on by
     default; off = the rules above exactly): when a bot takes an item out of a container
     it remembers that container. Removing the suit or the mask: (1) suffocating in the
     suit → drop as above; (2) otherwise, also at a priority ≥ 50 (a bot under orders or at
     the helm; user decision 2026-12-23), move it into the container it came from when that
     still has a slot for it, is interactable and reachable by an indoor path, else into the
     §7.5 container (the mask goes into a free general slot first when the priority is
     ≥ 50, else after its own container); (3) no container → drop it as above. Reason: with the original's
     rules suits end up lying on the floor. Not network-visible beyond ordinary item
     moves.
3. **Other items** (not while carrying, and only if both the current objective and its
   active subobjective allow automatic unequipping, §9.1; only inside a submarine whose
   items the bot may use, and when no diving-gear search runs): every held item that is
   interactable, can be unheld and is flagged to unequip automatically, except an item
   the current operate objective targets: try a free general slot, then a bag; weapons
   are never stowed in containers; otherwise search a container and move it there (as
   above, without the completion re-equip), or drop it and mark it for relocation.

### 7.5 Finding a container for an item

Incremental search over container items of the item's own submarine (spread over ticks
by the character's item search, `ai-objectives.md`/`ai-core.md`), skipping ignored
items, scoring each candidate:

| Candidate | Score |
|---|---|
| no access, no container, cannot accept the item, or inside a fabricator/deconstructor | 0 |
| the container has restrictions (its `containablerestrictions`, what bots are told to keep there; not the `Containable` lists of what fits, so a reactor is no storage for fuel rods) and the item belongs there | 10 |
| no restrictions; the item prefers this container (primary) | 5 |
| no restrictions; the item prefers it as secondary | 2 |
| no restrictions; the item has no preferences | 1 |
| no restrictions; preferences exist but do not match; container tagged `locker` | 0.5 |
| otherwise | 0 |

When the search finishes with a container, a path from the bot to it (indoor nodes only)
must exist; an unreachable container is added to the ignore list and the search restarts.

### 7.6 Relocation (player-team bots)

Items left on another team's submarine or outpost (optionally the bot's own outpost) are
remembered: when the docking port to the main sub undocks, or (campaign) before the next
level loads or on save-and-quit, any such item not carried by a Team1/Team2 character and
not already inside the main sub is moved to the main sub: into a suitable container, else
onto a random cargo waypoint, else a random path waypoint (unsynced RNG; `campaign` hook).
Items spawned in non-player outposts/subs are never relocated.

### 7.7 Store item

Other objectives can ask the bot to stow an item (e.g. a spent fuel rod): inside a
submarine whose items it may use, add a cleanup-item objective flagged as priority
(`ai-objectives.md`).

## 8. Movement decisions

### 8.1 Crouching

Every 1 s: cast a ray straight up from the character's position shifted horizontally by
its target movement (clamped to ±1 sim unit), length = half the main collider height +
its radius + margin (0.1 sim units, 0.2 while already crouching), against wall
structures (the submarine's own outer body is ignored). A hit sets the crouch flag, which
is applied to the animation at the next update (one-tick lag).

### 8.2 After the objective has steered

1. *Ignore platforms* := moving down (target movement y < −0.5 and |y| > |x|). With
   indoor steering, if the current path node is below the collider's bottom: ignore
   platforms := the vertical distance to the node < half the animation's impact
   tolerance (never drop from too high). Climbing a ladder whose next node is on the
   same ladder: horizontal movement := 0 (keep the sign of vertical).
2. Out of water the vertical target movement is clamped to ±1. Then the character's
   movement limits are applied for the chosen speed (`animation.md` §4.1–§4.2): the
   steering is **multiplied** by the current speed and then length-clamped (two clamps
   in total with `ai-pathfinding.md` §6.2).

### 8.3 Facing

Every flip may happen at most every 0.5 s: while the aim input is held, face the cursor
(when more than 10 px to the side) and, in that same check, apply the selected item's
secondary use; otherwise, if auto-face-movement is on and the horizontal target movement
exceeds 0.1 and not in water, face the movement direction. A change restarts the 0.5 s
timer.

### 8.4 Doors (hook)

Opening, waiting for and closing doors and hatches on a path, and duct blocks being
impassable while closed, are `ai-pathfinding.md` (indoor steering). This controller only
reads gap openness through visibility (§4.1) and safety.

## 9. The objective framework (`AIObjective`)

Every behaviour of a human bot is an **objective**: a node with a priority, an `Act` step,
a completion test and a list of **subobjectives**. Concrete objectives
(`ai-objectives.md`) plug into the rules below; this section is what the framework does
for them.

### 9.1 Per-objective state and switches

| Item | Default | Meaning |
|---|---|---|
| identifier | per type | Data-format name (order identifiers for order objectives; e.g. `idle`, `find safety`, `go to`, `return`). Order-created objectives get the order's identifier (§11.9). The value is used **exactly as written, spaces included**; nothing strips them. Lookups built from it compare case-insensitively only, so multi-word identifiers do not match the space-free style and text names in the install (§20.1, §23). |
| option | empty | Order option (e.g. `powerup`, `pumpout`). |
| priority modifier | 1 (constructor) | Scales the objective's own priority (job `prioritymodifier`, §12.5). |
| base priority | 0 | Used by the default priority rule. |
| priority | 0 | Last computed value (§9.3). |
| cumulated devotion | 0 | Clamped to 0..max devotion (10). |
| devotion rate | 5 per second | §9.3. |
| abandon | false | Setting it true fires the abandon handling (§9.5). |
| completed, checked | false, false | §9.4. |
| abort condition | none | Checked before the completion test; true → abandon. |
| abandon when subobjectives cannot complete | true | §9.4. |
| abandon if disallowed | true | §9.2. |
| allowed in outposts flags | from the order (ignore at outpost, ignore at own outpost) | §9.2. |
| allow replacement by ship command | true | §17.3. |
| force highest priority | false | One-shot boost for orders (§11.9); cleared by the next priority calculation and by a 1 s timer. |
| force walk (temporary / permanent) | false | Temporary is cleared at every priority calculation. |
| source objective / source event action | none | Bookkeeping (the parent of a subobjective; the event that created it). |

Behaviour switches (per type; values for the framework's own types and a summary of the
concrete ones are in §10.6 and §21):

| Switch | Default | Effect |
|---|---|---|
| allow subobjective sorting | false (loops: true) | Subobjectives are re-sorted by priority when the parent is current (§9.6). |
| concurrent objectives | false | Parent acts every tick together with all its subobjectives instead of waiting for them (§9.4). |
| allow multiple instances | false | Whether the manager / a parent may hold several objectives of this type (§11.4, §9.6). |
| prioritize if subobjectives active | false | An order of this type gets the highest order priority while it has subobjectives (§11.9). |
| force run | false | §3 step 17. |
| ignore unsafe hulls | false | Go-to subobjectives of this current objective do not abandon unsafe targets (§15.3). |
| keep diving gear on / also when inactive | false | §7.4. |
| allow automatic item unequipping | false | §7.4 step 3. |
| allow outside submarine | false | §9.2. |
| allow in friendly subs | false | §9.2. |
| allow in any sub | false | §9.2. |
| require one hand / both hands available | false | §9.2. |
| can be completed | not abandoned | Manager and parents remove objectives that cannot be completed. |

### 9.2 Is the objective allowed here?

In order:

1. If the character originally had hands: "both hands required" fails when hands are
   locked (handcuffed) or a hand is missing; "one hand required" fails when both hands are
   disabled.
2. Outside any submarine → the allow-outside switch.
3. **Ignored at outpost** → not allowed. This is true only when the objective is flagged
   ignore-at-outpost, the level is a friendly outpost (or the test game mode), the
   character is on the player team and not a friendly NPC turned hostile, its submarine
   is an outpost of the friendly-NPC team or of Team1, and not (the flag ignore-at-own-
   outpost is off and the outpost belongs to the character's team).
4. Allow in any sub → allowed.
5. Allow in friendly subs and the submarine belongs to the friendly-NPC team, or the
   character is escorted → allowed.
6. A friendly NPC standing in a Team1 outpost → allowed.
7. Otherwise allowed when the submarine's team is the character's team or its original
   team.

A disallowed objective gets priority 0 and, when "abandon if disallowed" is on and it is
not merely ignored at an outpost, is abandoned. Loops never abandon this way (§10.1).

### 9.3 Priority

- **Default rule**: disallowed → §9.2; an order → its order priority (§11.9); otherwise
  base priority + cumulated devotion.
- Concrete objectives override this; the common building blocks are: the order priority
  for orders, the **autonomous ceiling** `LowestOrderPriority − 1 = 59` so that any order
  beats any non-emergency autonomous task, the emergency band 90–100 for survival, and
  `lerp(0, max, clamp(devotion/100 + severity × distance factor × modifier, 0, 1))` style
  formulas (`ai-objectives.md`).
- **Recalculation** (only at sorts and when a parent re-sorts): clear temporary force-walk,
  compute, then clear force-highest-priority.
- **Devotion**: each update of a non-order objective while the manager is not waiting:
  if it is the current objective, or the **first** subobjective of the current
  objective, devotion grows by 5 × dt, capped at 10. Reset to 0 on deselection and reset.
  It keeps a bot on what it is doing (up to +10 points, or +0.1 inside the normalized
  formulas).
- **Distance factor helper** (used by many objectives): `d = |Δx| + (|Δy| > 100 ? 3 |Δy|
  : 0)` (vertical multiplier configurable), factor = lerp(factor at 0, factor at max,
  invlerp(0, max distance (10 000 by default), d)) clamped between the two end values.

### 9.4 Acting, checking, subobjectives

Each tick the manager makes the **current objective** try to complete:

1. Already completed → nothing.
2. **Check state**: mark checked; check every subobjective in list order (recursively):
   a completed one is removed; one that cannot be completed is removed and then, if this
   objective abandons when subobjectives fail: an order is **reset** (§9.5), anything else
   is **abandoned**. Then, if there are no subobjectives left or the objective is
   concurrent: run the abort condition (true → abandon, not completed) and the type's
   completion test; completion sets completed (§9.5). If completed → stop.
3. Otherwise let the subobjectives act: the first subobjective tries to complete
   (recursively, steps 1–4); for non-concurrent objectives that is all for this tick;
   concurrent ones let every subobjective try in turn and then act themselves.
4. The objective's own `Act` runs only when it has no subobjectives, or it is concurrent.

So a non-concurrent parent "waits" while its first subobjective works; a concurrent one
(find safety, combat, cleanup item, extinguish fire) steers itself while its children run.

**Non-current objectives** are not acted upon, and their completion is evaluated **once**:
the manager's completion query runs the state check only if the objective has not been
checked since its last reset, and afterwards just reads the stored flag (which only the
objective itself may set later). Reproduce.

### 9.5 Completion, abandoning, events, reset

- Completed → the one-shot `Completed` event fires (then its handlers are cleared);
  the type may add its own completion behaviour (go-to stops and faces the target).
- Abandon set true → the one-shot `Abandoned` event fires (handlers cleared); types may
  add behaviour (go-to stops, resets its path and speaks "cannot reach"; return speaks
  `dialogcannotreturn`).
- **Selected** (becomes current): reset, then the one-shot `Selected` event.
  **Deselected**: devotion := 0, then the one-shot `Deselected` event. Idle additionally
  makes its cleanup subobjectives drop their item.
- **Reset**: clear subobjectives, completed, checked and abandon flags, devotion. Loops
  also clear their ignore list and immediately re-collect targets (§10.4). Find safety,
  go-to, return reset their own state. Note that **becoming current resets an
  objective**, discarding its previous subobjectives.

### 9.6 Subobjective helpers

- **Add subobjective** (to the front or the back): the parent becomes its source; unless
  multiple instances are allowed, existing subobjectives of the same type are removed
  first.
- **Try add** (the pattern concrete objectives use): if the remembered subobjective
  reference is no longer among the subobjectives, forget it and add nothing this call;
  if there is no reference, construct, add (types allowing multiple instances are
  appended without removing others), attach the completion/abandon callbacks, return
  true.
- **Remove subobjective**: remove it if present and forget the reference.
- **Sort subobjectives** (only types that allow it, when there are subobjectives): compute
  every subobjective's priority with its raw priority rule (not the recalculation of
  §9.3, so force flags are not cleared), sort descending (ties per §11.6); for concurrent
  parents sort each child's subobjectives; otherwise, if the first subobjective changed,
  deselect the old first and select (= reset) the new first, then sort the new first's
  subobjectives.
- **Active objective** = follow the first subobjective down to a leaf. Queries "last
  active of type T" and "first active of type T" search the current objective and all its
  descendants (in pre-order).

## 10. Looping objectives (`AIObjectiveLoop`)

A loop owns a set of **targets** (fires, leaks, items, characters, pumps…) and one
subobjective per target; it never completes and never abandons by itself.

### 10.1 Fixed framework settings

Can always be completed; completion test is always false; `Act` does nothing (the
subobjectives do the work); subobjective sorting on; does not abandon when disallowed or
when a subobjective fails.

### 10.2 State

targets (set), objective per target (map), ignore list (set), reported targets (set),
target update timer, sync timer, ignore-list clear timer.

### 10.3 Update (every tick, also when not current)

1. Base update (§9.3 devotion; subobjectives' updates).
2. If the type has an ignore-list clear interval > 0: when the timer exceeds it, either
   **reset the whole loop** (default; clears subobjectives, §9.5) or only clear the ignore
   list and the timer (types that opt out); else the timer grows by dt.
3. Target timer: ≤ 0 → collect targets (§10.4); else decrease by dt.
4. Sync timer: ≤ 0 → timer := min(1 × U(0.9, 1.1), target timer); remove the
   subobjective of every mapped target that is no longer a target; then drop map entries
   whose objective is no longer a subobjective (only for keys still present in the
   type's master list). Else decrease by dt.

### 10.4 Collecting targets

1. Target timer := `1 ÷ clamp(modifier × U(0.75, 1.25), 0.1, 1) × type multiplier`
   (1–10 s; e.g. modifier 1 → 1.0–1.33 s, 0.5 → 1.6–2.67 s, 0.1 → 8–13.3 s).
2. Clear targets. For each element of the type's master list (all hulls, all gaps, all
   repairable items, all characters…): unless the loop is an **order**, a type that
   requires reports skips elements not in its reported set; skip invalid elements (type
   rule) and ignored ones; add. Stop after the target count exceeds the type's maximum
   (so maximum + 1 targets are kept; reproduce).
3. For every target without a subobjective: construct one (the type may decline);
   register it; append it as a subobjective; on its completion remove it from the map and
   call the type's completion hook (most loops then remove the target from every crew
   bot's reported set, §5.3); on its abandonment remove it from the map, **ignore the
   target** and bring the next collection forward to ≤ 0.1 s.

Orders find targets without reports: a bot explicitly ordered to fix leaks finds every
leak, while autonomous loops only know what the crew reported (§5).

### 10.5 Priority of a loop

1. Disallowed → §9.2 (priority 0, no abandon).
2. `t` = the type's target priority (may exceed 100); inverse types use `100 − t`.
3. If the current (first) subobjective's priority is higher, use that instead.
4. `t < 1` → priority 0.
5. Order: the order priority (§11.9) by default; types that do not force order priority
   use `t` instead.
6. Autonomous: `lerp(0, max, clamp((devotion + t × modifier) / 100, 0, 1))` with max =
   59; the rescue loop allows max = 90 when the bot itself is among its targets.

So an autonomous loop reaches its ceiling 59 when `t × modifier ≥ 100`.

### 10.6 Loop settings of the vanilla loop types (owned by `ai-objectives.md`, listed for the framework)

| Loop | requires reports | ignore-list clear (s) | reset on clear | target timer × | max targets | inverse | forces order priority |
|---|---|---|---|---|---|---|---|
| extinguish fires | yes | 30 | yes | 1 | ∞ | no | yes |
| fix leaks | yes | — | — | 1 | ∞ | no | yes |
| repair items | yes | — | — | 1 | ∞ | no | yes |
| rescue all | yes | — | — | 1 | ∞ | **yes** | yes |
| fight intruders | yes | 30 | yes | **0.2** | ∞ | no | yes |
| find thieves | no | 30 | yes | 1 | ∞ | no | yes |
| pump water | no | — | — | 1 | ∞ | no | yes |
| charge batteries | no | — | — | 1 | ∞ | no | yes |
| cleanup items | no | — | — | 1 | 100 | no | **no** |
| deconstruct items | yes | 30 | yes | 1 | 10 | no | yes |
| gardening | no | 30 | yes | 1 | ∞ | no | yes |
| load items | no | 20 | **no** | 1 | ∞ | no | yes |

Inspect noises is not a loop (a plain objective whose priority is its inner objective's).

## 11. The objective manager

### 11.1 Lists

- **Objectives**: autonomous and ad-hoc objectives (not orders), kept sorted by priority
  at each sort.
- **Current orders**: order instances, each with its objective, in the order they were
  set (this list is *not* sorted by manual priority).
- **Current order**: the forced order if any, else the current-order objective with the
  highest priority at the last sort.
- **Forced order**: an objective imposed by events/missions; outranks the current orders
  regardless of priority.
- **Current objective**: the current order or the first objective (§11.7).
- **Delayed objectives**: objectives waiting to be added (§11.4).
- Flags: failed autonomous objectives; failed to find diving gear for depth (§14.3).
- **Wait timer** (§11.8).

### 11.2 Priority scale (constants)

| Name | Value | Use |
|---|---|---|
| max objective priority | 100 | Immediate survival (suffocating, pressure, out of oxygen). |
| emergency priority | 90 | Find safety and life-saving; combat uses 91–100. |
| highest order priority | 70 | Forced order, first order in the crew list, boosted orders. |
| lowest order priority | 60 | Last of three orders. |
| autonomous ceiling | 59 | `lowest order − 1`, cap of loops and operate objectives. |
| run priority | 50 | Current priority **above** this makes the bot run (§3 step 17). |
| base devotion | 5 | Devotion rate per second. |
| max devotion | 10 | Cap. |
| idle priority | 1 | Constant. |
| go-to default (non-order) | 10 | §15.1. |

### 11.3 Autonomous objectives

Created by the manager's constructor and recreated by: an order set that leaves no orders
(§11.9), a team change (which first dismisses everything), reacting to an attack while
incapacitated (§6.5), and idle's retry (§13.2). Steps:

1. (Dead character: nothing.) Stop all pending delayed additions; remember the old idle
   objective; clear delayed objectives and objectives; clear the failed flag.
2. Add **find safety** and a new **idle** (copying the old idle's target hull, behaviour
   and preferred outpost module types).
3. For each job autonomous objective (§12.5) in job order: find the order prefab (a
   missing prefab is a hard error that aborts loading — reproduce as an error that
   refuses the content); if the prefab must set a target, pick a random matching item on
   the bot's submarine (same team, interactable) — friendly NPCs in a player-owned outpost
   may also pick one in that outpost; build an order with the autonomous option, target =
   that item, else the bot's current hull (empty on the very first creation, §1 item 1),
   target component = the prefab's component of that item, giver = the bot itself.
   Skip it when the order or the autonomous entry is "ignore at outpost", the level is a
   friendly outpost, the bot is not a friendly NPC (nor one turned hostile) and the main
   sub is docked only to outposts; skip it when the entry is "ignore at non-outpost" and
   the level is not a friendly outpost. Create its objective (§11.9) with the entry's
   priority modifier; if one results and it can be completed, add it with a delay of
   `U(0, 1) / 2` s and count it.
4. Wait timer := max(wait timer, `U(0.5, 1) ×` count), where count = 2 + the number of
   autonomous objectives scheduled. This bypasses the wait-permission rule (§11.8): every
   bot, NPCs included, stands still for 0.5–1 s per objective after (re)creation.

Quirk (reproduce): because the order target is the current hull when the order needs no
item, a **recreated** autonomous fix-leaks objective treats the hull the bot stood in at
that moment as its prioritized hull (`ai-objectives.md` fix-leaks priority rules).

### 11.4 Adding objectives

- **Immediate add**: by runtime type: types allowing multiple instances remove the
  **first** existing objective of the same type only if it is a duplicate (default
  duplicate rule: same option); other types remove every objective of the same type.
  Then append (the list is re-sorted at the next sort).
- **Delayed add**: cancel a pending addition of the same objective; schedule the
  addition after the delay (a coroutine on game time); when it fires and the round still
  runs (a game session exists and a level is loaded, or the test mode), add it and call
  the optional callback.

### 11.5 Updating objectives (each controller update, §3 step 11)

1. Update the forced order, then every current order's objective (regardless of the wait
   timer).
2. If the wait timer > 0: decrease it by dt and stop.
3. For each objective in list order: completed (§9.4 one-time check) → remove;
   cannot be completed → remove and set the failed-autonomous flag; else update it.
   Removal during the walk skips the following element for this tick (reproduce).
4. Select the current objective (§11.7).

### 11.6 Sorting (every 1 s, and when forced)

1. Recalculate the forced order's priority.
2. Recalculate every current order's priority, walking the list from the end; the
   current order becomes the one with strictly the highest priority, the **last** in the
   list winning ties (the first examined), including when all are 0.
3. Recalculate every objective's priority (from the end of the list); sort descending.
   Ties: the original uses the runtime's unstable sort (two elements: kept in order;
   three: compare-swap of positions (0,1),(0,2),(1,2), which can reorder ties; 4–16:
   insertion sort, stable; > 16: introsort, unstable). Abyssal reproduces this exactly
   for ≤ 16 elements and uses a stable sort above 16 (decided by the user, 2026-12-20;
   same approach as `save-list.md` §3.4). Above 16 only distinct priorities match the
   original; only heavily modded jobs reach it, and the AI runs only on the authority, so
   it cannot desync multiplayer.
4. Select the current objective (§11.7) and sort its subobjectives (§9.6).

Forced sorts: setting/clearing a forced order, the controller reset (§11.8), reacting
while incapacitated (§6.5).

### 11.7 Selecting the current objective

The current order is current when it exists, there is at least one objective, and its
priority is **strictly greater** than the first objective's; otherwise the first objective
is current. On a change: deselect the previous one, select (reset) the new one, set idle's
priority (always 1), and on a server send the objective-state event (§20.1).

### 11.8 Doing the current objective; the wait timer

- If the wait timer ≤ 0 the current objective tries to complete (§9.4); otherwise the
  steering is reset (the bot stands still).
- The **wait timer setter** keeps the value only when waiting is allowed: player-team bot,
  no orders, current objective not combat or find safety, not in water, not climbing,
  current hull not unsafe and not "forbidden" (no hull, or a hull flagged avoid-staying,
  which includes every wet room and docking-port temporary hulls); else it sets 0.
- **Controller reset** (single player: when the player switches control away from a
  character): sort, restart the sort timer, wait 5 s (10 s if idle is current), through
  the setter.

### 11.9 Orders

**Order priority** of an order objective:

- the forced order → 70;
- (callers only ask for objectives that are orders; asking for any other objective is a
  failure in the reference and never happens);
- manual priority > 0: forced-highest-priority → 70; "prioritize if subobjectives active"
  and it has subobjectives → 70; otherwise `lerp(60, 69, invlerp(1, 3, manual priority))`:
  manual 3 → 69, 2 → 64.5, 1 → 60;
- otherwise 0.

**Set order** (an order arrives for this bot, §12.6):

1. Dead bot → nothing. Clear unreachable hulls and ignored items.
2. A dismissal with an option removes the first current order matching it (§12.2); a
   dismissal without option removes every order.
3. Walk the current orders from the end: remove those without objective and those
   matching the new order (identifier and option); otherwise copy the manual priority
   from the character's own current-order list (§12.6); remove orders the character no
   longer has.
4. Clear the failed-to-find-gear-for-depth flag.
5. Create the objective (below). If one results, its abandonment **dismisses the order**
   (self-dismissal) and the order (with its objective) is appended to the current orders.
   A non-dismissal that produced none is logged as an error.
6. No orders left → recreate the autonomous objectives (§11.3). Otherwise, for a new
   objective and a player-team bot that should speak: say `DialogAffirmative` if the
   objective is allowed here, else `DialogNegative` (delay 1 s).

**Self-dismissal**: find the current order with the same identifier and option; build
its dismissal. Single player: set it through the character (§12.6) without speech.
Server: broadcast the dismissal as an order chat message from the bot to itself and set
it on the objective manager only — the character's own order list on the server keeps the
dismissed order (reproduce; §23). (Client: no AI.)

**Forced order**: set from an order by events/missions: create the objective, store it,
sort immediately. Clear: remove and sort.

**Order → objective** (`ai-objectives.md` owns each objective's behaviour; table §12.4).
A loaded mod plugin factory may supply the objective first (hook; Abyssal's mod layer).
After creation the objective takes the order's identifier and its ignore-at-outpost
flags. "Is subobjective" creations (an order used inside another objective) do not
register self-dismissal on completion.

### 11.10 Queries other parts use

current priority (= max of the current objective's priority and its subobjectives'),
has order (of type, with predicate; forced order included), has objective or order of
type, is order, has orders, current/forced order, active objective, first/last active
of type, all active of type, get objective of type (first in list).

Controller query **campaign interaction available**: false if the character is removed;
for a service interaction type (not `None`, `Talk` or `Examine`) also false while the NPC
is incapacitated or its manager's current objective is combat, find safety, extinguish
fires, fight intruders or fix leaks; true otherwise. Used by the NPC interaction rules
(`npc-interactions.md` §1.2; applied 2026-12-21).

## 12. Orders as data

### 12.1 `Orders.xml` format

Content type `Orders`. Root `<Orders>` (or `<Override>` wrapping elements, which then
override earlier definitions; `<Clear>` marks the file as overriding the whole
collection). Children `<Order>` and `<OrderCategory>`; anything else is an error. Names
are case-insensitive (`xml-reading.md`). Display names never come from the XML: order
names are the texts `OrderName.<id>` / `OrderNameContextual.<id>`, option names are the
text `OrderOptions.<id>` split at `,` or `，`. The `name` and `optionnames` attributes in
the vanilla file are therefore unused.

| Attribute of `<Order>` | Default | Meaning |
|---|---|---|
| `identifier` | — | Order id. `dismissed` is the dismissal. |
| `category` | none | `Emergency`, `Movement`, `Power`, `Maintenance`, `Operate` (case-insensitive). |
| `targetitemtype` | none | Item component type name the target item must have (e.g. `Reactor`, `Steering`, `Pump`, `Turret`, `Planter`, `ReactorBase`). Unknown → error. |
| `cantypebesubclass` | false | Accept subclasses of that component type (`ReactorBase` covers the reactor). |
| `targetitems` | empty | Tags/identifiers of target items, comma-separated; if it contains `;`, one comma list per option (options then hidden options) for option-specific targets. |
| `requireitems` | empty | Items that must also match (tags/identifiers). |
| `options`, `hiddenoptions` | empty | Option ids shown / hidden (hidden ones are usable by code and AI only). "Has options" = more than one visible option. |
| `color` | category colour, else white | UI. |
| `fadeouttime` | 0 | Active-order lifetime for reports (vanilla 20). |
| `usecontroller`, `controllertags` | false, empty | Operate the item through a linked controller (periscope) with those tags. |
| `targetallcharacters` | false | Crew-wide order (reports, ignore/deconstruct marks). A report = crew-wide and not must-set-target. |
| `appropriatejobs`, `preferredjobs` | empty | Quick-assignment preference (§12.6); for reports, which jobs see the report button. |
| `appropriateskill` | empty | Skill the order relies on (§18). |
| `mustsettarget` | false | Needs a target item. |
| `canbegeneralized` | true (false when must-set-target) | May drop its target when saved and the target will not exist next level (§20.2). |
| `hidden` | false | Not offered in the UI; clients may not issue it (server rejects). |
| `ignoreatoutpost`, `ignoreatownoutpost` | false, false | §9.2 step 3. |
| `mustmanuallyassign` | false | Not quick-assigned. |
| `autodismiss` | true for `Operate` and `Movement` categories, else false | §12.6. |
| `assignmentpriority` | 100, clamped 0..100 | Where a newly given order lands in the character's list (§12.6). |
| `traitormodeonly` | false | Report shown only with traitors enabled. |
| `coloredwhencontrollinggiver`, `displaygiverintooltip`, `displayiconwhencontained` | false | UI. |
| child `<sprite>`, `<optionsprites>` (one `<sprite>` per visible option, in order) | — | UI icons. |

`<OrderCategory category="…">` with a `<sprite>` and `color`: category icon.

### 12.2 The order instance

Prefab, option, manual priority (1–3; warns above 3), type (current/previous), the
objective (filled by the AI), target entity, target item component (setting it also sets
the target entity to its item; for controller orders the linked controller with the
order's tags is looked up, and when none exists the instance falls back to direct
operation), order giver, target position (an "order target": world position + hull),
target type (entity, position, wall section) and wall section index. Copies with a
changed field are separate instances.

- **Matching**: same identifier and same option.
- **Dismissal of an order**: the `dismissed` order with option `<id>` or `<id>.<option>`;
  it matches an order when the part before the dot equals the order's identifier and the
  part after (or empty) equals its option.
- **Option validity**: an empty option is valid only for orders without any options;
  `steer` options `navigateback` and `navigatetodestination` only in a level that
  connects two locations; everything else valid.
- **Target matching** for item searches: a matching component (subclasses when allowed;
  components that cannot be selected count only for controller orders); "matching
  items" on a submarine = items passing require-items, target-items (for the option),
  component-type tests, on that submarine or one connected to it, optionally on a
  player sub or Team1 outpost, optionally of a given team, not non-interactable, with a
  controller when needed, interactable for the given character.
- **Chat text**: `OrderDialog.<id>[.<option>]` (or `OrderDialogSelf.…` when giving it to
  oneself, except crew-wide orders) with `[name]`, `[target]`, `[roomname]`; a dismissal
  uses only the dismissed identifier as suffix; re-ordering existing orders uses
  `rearrangedorders` (or nothing when about oneself). Texts come from the install
  (`texts.md`).

### 12.3 Vanilla orders (install, 1.15.40.0)

| id | category | target | options (hidden) | assignment prio | other |
|---|---|---|---|---|---|
| `dismissed` | — | — | — | 100 | must manually assign |
| `ignorethis`, `unignorethis` | — | must set target | — | 100 | crew-wide |
| `follow` | movement | — | — | 90 | manual |
| `wait` | movement | — | — | 90 | manual, cannot be generalized |
| `return` | movement | — | — | 90 | manual |
| `prepareforexpedition` | movement | items `oxygensource,oxygensource,scooter`, require `deepdiving` | — | 100 | manual, no autodismiss |
| `findweapon` | emergency | items `weapon,tool,!stunner` | — | 100 | manual |
| `prepareforboarding` | movement | items (oxygen ×2, weapon ×2, helmet, armor, `antidama1` ×2, `antibloodloss2`), require `deepdiving,weapon` | — | 100 | manual, hidden, no autodismiss |
| `operatereactor` | operate | must set; type `ReactorBase` (+subclasses) | powerup, shutdown (blowup) | 10 | jobs engineer; skill electrical; ignore at outpost |
| `operateweapons` | operate | must set; items `turret`, type `Turret`, controller `periscope,nonswappableperiscope` | — | 10 | jobs security; skill weapons; ignore at outpost |
| `steer` | operate | must set; items `primarynavterminal`, type `Steering` | maintainposition, navigateback, navigatetodestination (navigatetactical) | 10 | jobs captain; skill helm; ignore at outpost |
| `fixleaks` | maintenance | — | — | 90 | preferred mechanic, engineer, assistant; skill mechanical |
| `extinguishfires` | emergency | — | — | 90 | |
| `fightintruders` | emergency | — | — | 90 | jobs security; skill weapons; ignore at outpost |
| `assaultenemy` | emergency | — | — | 90 | jobs security; skill weapons |
| `chargebatteries` | — | — | charge, stopcharging | 90 | jobs engineer, assistant; ignore at outpost |
| `pumpwater` | — | type `Pump` (optional) | pumpout, pumpin, stoppumping | 90 | jobs mechanic, assistant; ignore at outpost |
| `rescue` | emergency | — | — | 90 | jobs medic; skill medical |
| `repairsystems` | maintenance | — | — | 90 | jobs mechanic, engineer, assistant |
| `repairmechanical` | maintenance | — | — | 90 | jobs mechanic; skill mechanical |
| `repairelectrical` | maintenance | — | — | 90 | jobs engineer; skill electrical |
| `gardening` | maintenance | type `Planter` (optional) | — | 90 | jobs assistant |
| `loaditems` | maintenance | per option: `batterycellrecharger`; `oxygentankrefiller`; `turretammosource,depthchargeammosource` | batterycells, oxygentanks, turretammo | 90 | jobs assistant; ignore at outpost |
| `refuelitems` | — | items `refuelableitem` | — | 90 | jobs mechanic |
| `cleanupitems` | maintenance | — | — | 90 | jobs assistant; ignore at outpost |
| `deconstructitems` | maintenance | — | — | 100 | jobs assistant |
| `deconstructthis`, `dontdeconstructthis` | — | must set target | — | 100 | crew-wide |
| `exploreoutside`, `ranching`, `findthieves`, `inspectnoises`, `escapehandcuffs` | — | — | — | 100 | hidden (AI only) |
| `reportfire`, `reportbreach`, `reportbrokendevices` | — | — | — | 100 | report; jobs engineer, mechanic; fade 20 |
| `reportintruders` | — | — | — | 100 | report; jobs security; fade 20 |
| `requestfirstaid` | — | — | — | 100 | report; jobs medic; fade 20 |
| `reportballastflora` | — | — | — | 100 | report; hidden; fade 20 |
| `reporttraitor` | — | — | — | 100 | report; jobs `security` (no such job id; matches nobody); traitor mode only; fade 20 |

Categories: emergency, movement, power, maintenance, operate (icons and colours).
No vanilla order uses `power`; `chargebatteries`, `pumpwater` and `refuelitems` have no
category, so `chargebatteries` cannot be given from the vanilla UI at all and the other two
only contextually (`crew-and-orders.md` §13.1). The UI side of orders (crew list icons,
command interface, reports, chat lines) is `crew-and-orders.md`.

### 12.4 Which objective each order creates

| Order | Objective (`ai-objectives.md` unless noted) | Settings from the order |
|---|---|---|
| `follow` | go-to the **order giver** (§15) | none without giver. Repeat; follow flag; mimic for player-team bots; close enough U(80, 100), multiplier min(1 + n × U(0.8, 1), 4) with n = crew bots already following that giver; +100 swimming, +100 outside; allowed outside; ignore if target dead. |
| `wait` | go-to the order's target (position or entity), or the bot itself | Repeat; wait flag; allowed outside; close enough 100; silent failures. |
| `return` | return (§16), toward the giver's home sub | Completion dismisses the order. |
| `fixleaks` | fix-leaks loop | Prioritized hull = the order's target hull. |
| `chargebatteries` | charge-batteries loop | Option. |
| `rescue` | rescue-all loop | — |
| `repairsystems`, `repairmechanical`, `repairelectrical` | repair-items loop | Prioritized item = target item; relevant skill = the order's skill (none / mechanical / electrical). |
| `pumpwater` with a target pump | operate-item (that pump) | Not interactable → none. Option; no equip; override when the giver is commanding (§12.6); completion dismisses. |
| `pumpwater` without target | pump-water loop | Option. |
| `gardening` with a planter | gardening for that plant | Not interactable → none; completion dismisses. |
| `gardening` without | gardening loop | — |
| `exploreoutside` | explore outside | — |
| `extinguishfires` | extinguish-fires loop | — |
| `fightintruders` | fight-intruders loop | — |
| `assaultenemy` | fight-intruders loop | Also targets characters in other submarines (then allowed in any sub). |
| `steer` | operate-item (nav terminal) | First sets the terminal's position-to-maintain to its submarine's current position. Needs a target component that is interactable, else none. Option; controller per order; repeat; override when the giver is commanding. |
| `setchargepct` (not in vanilla XML) | operate-item (target power container) | Override unless the bot has no order; completes when the recharge ratio is within 0.05 of the option parsed as a 0..1 number (unparsable → complete at once). |
| `getitem` | get-item | Target item (or the target component's item); no equip; must be that exact item. |
| `cleanupitems` | cleanup-items loop | Target tagged `allowcleanup`, not inside an inventory and with an own inventory → its contents; another target item → that item; no target → all. |
| `escapehandcuffs` | escape handcuffs | — |
| `findthieves` | find-thieves loop | — |
| `prepareforexpedition` | prepare | Items for the option, required items; keep active when ready; check inventory; wear, no equip; find all; may be empty. |
| `prepareforboarding` | prepare | As above but not kept active. |
| `findweapon` | prepare | Pickable target item → that item; else target items with required items, no inventory check, combat-priority evaluation, any one item, must be non-empty. Not kept active; equip. Completion dismisses (registered twice; the second call finds nothing). |
| `loaditems`, `refuelitems` | load-items loop | Option, items for the option, target item. |
| `deconstructitems` | deconstruct-items loop | — |
| `inspectnoises` | inspect noises | — |
| anything else (`operatereactor`, `operateweapons`, …) | operate-item (target component) | Needs a target component that is interactable, else none. Option; controller per order; repeat; override when the giver is commanding; an objective already abandoned at construction → none. `ranching` and reports have no component → none. |
| `dismissed` | none | — |

"Commanding" giver = a player, or the commander of an enabled AI ship command (§17.3).
Bots giving autonomous orders to themselves are not commanding.

### 12.5 Job data: autonomous objectives and appropriate orders (`Jobs.xml`)

`<Job>` children `<AutonomousObjectives>` (each child: `identifier` (legacy: `aitag`),
`option`, `prioritymodifier` (default 1, floored at 0), `ignoreatoutpost`,
`ignoreatnonoutpost`) and `<AppropriateOrders>` (each child: `identifier`; used by the
UI's contextual order list and by NPC ship commanders that require appropriate orders,
§17.3). Job attribute `idlebehavior` (`Patrol`, `Passive`, `StayInHull`, `Active`;
default `Passive`).

Vanilla crew jobs (1.15.40.0, in file order; `IAN` = ignore at non-outpost):

| Job | Idle | Autonomous objectives (modifier) | Appropriate orders |
|---|---|---|---|
| captain | StayInHull | fightintruders 1, extinguishfires 1, rescue 1, steer/maintainposition 1, operatereactor/powerup 0.1, fixleaks 0.1, refuelitems 0.05 IAN | steer |
| engineer | Active | extinguishfires 1, repairelectrical 1, rescue 1, fixleaks 0.75, operatereactor/powerup 0.5, refuelitems 0.4 IAN, repairsystems 0.5, pumpwater/pumpout 0.1 | operatereactor, repairelectrical, chargebatteries, reportbrokendevices, repairsystems |
| mechanic | Active | fixleaks 1, repairmechanical 1, extinguishfires 1, rescue 1, refuelitems 0.6 IAN, repairsystems 0.5, pumpwater/pumpout 0.5, operatereactor/powerup 0.3 | fixleaks, pumpwater, repairmechanical, reportbrokendevices, repairsystems |
| securityofficer | Patrol | fightintruders 1, rescue 1, extinguishfires 0.75, inspectnoises 0.5, operatereactor/powerup 0.2, fixleaks 0.1, refuelitems 0.05 IAN | operateweapons, fightintruders |
| medicaldoctor | Active | rescue 1, extinguishfires 0.5, operatereactor/powerup 0.2, fixleaks 0.1, refuelitems 0.05 IAN | rescue, requestfirstaid |
| assistant | Passive | extinguishfires 1, pumpwater/pumpout 1, rescue 1, repairsystems 0.5, fixleaks 0.5, refuelitems 0.5 IAN, operatereactor/powerup 0.4 | — |

NPC jobs (watchman, commoner, prisoner (escapehandcuffs 1, fightintruders 1), vip,
vipsecurityofficer, outpostsecurityofficer (adds findthieves 1 IAN), outpostmanager,
farmer (gardening 0.75, cleanupitems 0.3), killer, structuredefender (adds
operateweapons 0.3, repairsystems 0.2, cleanupitems 0.1)) follow the same rules.
`ItemRepairPriorities` in `Jobs.xml` is the repair loop's data (`ai-objectives.md`).

### 12.6 Giving orders

**Through the character** (single player directly; on the server for messages from
clients; on clients for received order messages):

1. Not forced, the order has a giver and the character cannot hear the giver (chat
   distance and radio rules, `chat.md` §3.4) → ignored.
2. Invalid option (§12.2) → ignored.
3. **Auto-dismiss**: an `Operate` order with a target makes every other active same-team
   human-AI character with info dismiss its own auto-dismissing operate order with the
   same identifier and target (one machine, one operator); a `Movement` order makes the
   character dismiss its first other movement order if that one auto-dismisses.
4. Remove the character's existing order with the **same identifier** (any option): the
   orders ranked below it move up by 1; drop priorities ≤ 0; sort descending.
5. Add: a dismissal with option removes the matching order and moves the lower ones up
   by 1; a dismissal without option clears all; any other order pushes every order with
   manual priority ≤ its own down by 1, drops those reaching 0, is appended, and the
   list is sorted descending. The character's list holds at most 3 orders (priorities
   3, 2, 1).
6. A new non-dismissal order from a giver: the giver's talents get an "on give order"
   event (`character-info.md`), and the giver remembers the last and second-last ordered
   characters.
7. The bot's objective manager sets the order (§11.9); the client updates its crew-list
   icons (UI hook).

**Manual priority of a newly given order** (from the crew UI): 3 if the order's
assignment priority is 100 or the character has no orders; otherwise start at 3 and
subtract 1 for each of the character's orders (highest first) whose assignment priority
is higher than the new order's, stopping at the first that is not; at least 1. So
`operatereactor` (10) given to someone already told to fix leaks (90) lands below it,
and `fixleaks` given to a reactor operator lands on top.

**Quick assignment** (the UI picks the recipient): for operate orders, a character
already operating or targeting that item (selected it, or the bot with the highest
priority / modifier operate objective for it, later ones winning ties) who can hear the
giver; otherwise the first character (with info, giver's team, giver excluded unless
allowed) by: on the giver's submarine; already ordered to operate this item (operate
orders); has an appropriate job; does not yet have this order; has a preferred job; is a
bot; lower current objective priority; higher skill in the order's skill — and who can
hear the giver; else the giver.

**Reports and crew-wide orders** (`targetallcharacters`): reports become active orders on
the given hull (else the giver's hull; none → nothing) with their fade-out; ignore and
deconstruct marks update the item/wall flags; single player: the giver speaks the line;
multiplayer: sent as an order chat message. Player reports also feed the bots (§5.4).

**Multiplayer**: clients send order chat messages; the server rejects hidden orders and
spam, builds the order (option from identifier or index), applies reports (§5.4) and
crew-wide marks, sets targeted orders on the target character (§12.6 rules above), and
broadcasts the message to clients that can hear the sender (`networking` hook). Bots'
reports and self-dismissals are broadcast by the server (§5.2, §11.9).

**Team change** (any reason): the character gives itself a full dismissal (manual
priority 3), which clears its orders and recreates its autonomous objectives.

## 13. Idle (`AIObjectiveIdle`)

### 13.1 Settings

Identifier `idle`. Allowed in any sub; allows automatic unequipping; priority always 1;
never completes; its update does nothing (no devotion; its subobjectives are not updated
by it). Behaviour (from character params, `Undefined` → `Passive`; crew members get
their job's `idlebehavior` when they join the crew, and recreation copies it):

| Behaviour | new target interval (s) | stand-still (s) |
|---|---|---|
| Passive, StayInHull | 60–120 | 30–60 |
| Active | 40–60 | 20–40 |
| Patrol | 15–30 | 5–10 |

Walk duration 5–10 s. Initial: stand-still timer U(−10, 10), walk duration U(0, 10),
chair timer U(0, 5), autonomous retry timer 10 s, new-target timer 0, margin 0.
There is no job-based preferred room in vanilla; only stay-in-hull's remembered hull and
outpost-module preferences (set by outpost generation and events) bias the choice.

### 13.2 Act (when idle is current and has no subobjective)

1. No indoor steering → nothing.
2. If some autonomous objective failed (§11.5): count down the retry timer; at ≤ 0
   recreate the autonomous objectives (which replaces this idle).
3. Stop dragging anyone. A selected item: deselect it if its prefab allows deselecting
   while idling; otherwise stop here (keep operating it).
4. Not climbing → cleanup check (§13.4).
5. Stay-in-hull with no remembered hull and a current hull that is not forbidden (§11.8):
   remember the current hull.
6. The current target is invalid when absent, forbidden, or the current path passes an
   unsafe hull.
7. Stay-in-hull with a remembered, non-forbidden hull and a **valid** current target: if
   the remembered hull is unsafe, ask for its recalculation (§4.4) and continue below;
   else make it the target, navigate to it and stop. (The first target of a stay-in-hull
   bot is therefore still a random hull; after that it keeps returning to its hull.)
8. A valid target on an unsuitable submarine becomes invalid. Suitable submarine: exists,
   friendly team; a non-escorted friendly NPC only in its own team's submarine or any
   outpost; everyone else only in submarines of the same team as the one it stands in.
9. Timer rules (**finished steering** here and in step 12 = the current path exists and is
   finished or unreachable; the path's dirty flag is not looked at, unlike the general
   path queries of `ai-core.md` §3.5): target invalid/absent, or current hull forbidden with finished steering →
   "low" (if the timer exceeds the margin); climbing without target → low; climbing
   steeply (|target movement y| > 0.9) → "high"; swimming without target → low.
   - low: margin += 0.5 (max = minimum interval); timer := max(timer, margin). This never
     shortens a running timer; it only builds up a floor (reproduce).
   - high: timer := max(timer, minimum interval); margin := 0.
   - normal: timer := minimum interval if there is a target and the bot is swimming,
     else U(min, max); margin := 0.
    - **Abyssal deviation** (user decision 2026-12-21, setting `leave_forbidden_rooms`, on
      by default): in a forbidden current hull (e.g. a wet ballast tank) with no path at all
      (a finished task reset it) and not searching, timer := min(timer, 1 s), so the bot
      picks a new room soon instead of wandering there for up to 40–60 s; off = the rule
      above exactly (it never shortens a running timer).
10. Timer ≤ 0: on the first such tick collect candidate hulls (§13.3) and mark searching;
    on the next tick, with candidates: pick one by weight (unsynced weighted random); find
    a path (indoor nodes only; no unsafe hull other than the current one; end node in the
    target hull, not on stairs or a ladder, and not forbidden when the current hull is
    allowed); unreachable → drop that candidate, reset steering, clear the target, set
    low, stop; else select the hull's AI target, take the path, set normal, stop
    searching. No candidates → set high, stop searching.
11. Timer −= dt.
12. No target or no path → wander (§13.5). Else navigate: at the target hull with
    finished steering (step 9; a pending re-plan does not stop the arrival, otherwise the
    bot keeps seeking the hull's centre and turns back and forth on the spot) → if climbing, stop and let go of the ladder when within half the impact
    tolerance of the floor; otherwise wander. Not there → path-seek the hull (indoor
    nodes; end node not on ladders/stairs; unreachable → reset steering).

### 13.3 Candidate hulls

None while the bot is outside. Every hull that: is not unsafe; belongs to a submarine that
is not a ruin or wreck, is suitable (§13.2 step 8) and connected to the bot's submarine;
is not forbidden; is at least 200 px wide; and whose ceiling is not lower than the
humanoid head height. Weight = width × distance factor × water factor:

- distance factor: §9.3 helper with vertical multiplier 5, max 2500, 1 at 0, 0 at max
  (patrol: 1 − that, preferring far rooms);
- water factor: `1 − clamp(2 × water %, 0, 100)/100` (0 from half full);
- outpost modules with a preferred tag: × U(10, 100).

Hulls of weight 0 (too far, half full of water) stay candidates: the weighted pick takes them
only when every remaining weight is 0, and then the first in hull order. So a bot far from
every suitable room, like an outpost dweller washed into the player's submarine, still finds
its way back.

### 13.4 Cleanup while idling

Every `1 × U(0.9, 1.1)` s (first check immediately): inside a submarine whose items the
bot may use, in a hull, with both hands: among cleanable items in the current hull that
are valid cleanup targets (inventory check, no unloading) and not in idle's own ignore
list, take the horizontally closest and add a cleanup-item subobjective (idle's
modifier); its abandonment adds the item to idle's ignore list. While it exists the bot
does that instead of wandering.

### 13.5 Wander and stand still

Climbing → reset steering, let go. If not swimming and in a hull: stand-still timer −= dt.
While it is > 0 (standing):

1. walk duration := U(5, 10) (drawn every standing tick; reproduce for RNG).
2. If the room is wider than 200 px and no "too close" character is remembered: for each
   other bot in the same hull within 60 px: if it stands idle (its timer > 0) or is a
   go-to that is close enough: if one is already remembered on the other side, forget it
   and stop looking; else remember it. Face every bot within 60 px examined.
3. A remembered character within 50 px: away direction (random unit vector if on top of
   each other). Within 50 px of the room's left/right edge: forget it, reset steering,
   stand-still := 0, walk ≤ 5 s, and (not stay-in-hull, room narrower than 400 px or
   than 200 px × characters in it) a new target within 1 s. Otherwise release the
   secondary item and steer away. Stop.
4. Otherwise reset steering and forget. Every 5 s, if not using a secondary item: try to
   sit on every free chair (tag `chair`, not in an inventory, no enabled body, controller
   without user) in the room. Stop.

When the stand-still timer drops below −walk duration: stand-still := U(min, max). Then
(walking) indoor wander steering (`ai-pathfinding.md`).

**Face and wait** (used by offence reactions): stand-still := the given time, face the
target, clear the target, set high.

## 14. Find safety (`AIObjectiveFindSafety`)

### 14.1 Settings

Identifier `find safety`. Force run; keep diving gear on; ignore unsafe hulls;
concurrent; allowed outside and in any sub; does not abandon when subobjectives fail;
always completable; never completes. Fire-immune when every limb has a burn damage
modifier ≤ 0.01. Always present (created with the autonomous objectives).

### 14.2 Priority

Computed at sorts:

- **Outside**: 0 when there is a legitimate reason to be outside and proper protection,
  else 80. Legitimate: the current order is a go-to (follow/wait) or return; a rescue is
  active; any combat or return objective with priority > 0 exists; an explore-outside is
  active and neither abandoned nor impossible. Protection: not low on oxygen and immune
  to pressure, or wearing a suitable suit with oxygen.
- **Inside**, first match:
  1. suffocating in a suit (low oxygen, head out of water, suit worn), or (no
     find-diving-gear active and low oxygen with head in water and no gear with oxygen)
     → 100;
  2. the current hull needs more diving gear than the bot wears (§7.1–§7.2, minimum
     oxygen per §7.2) → 100, but 0 when the bot already failed to find a suit for the
     depth and wears some suit;
  3. current order is follow → 0;
  4. current order is go-to (wait/follow) or return and the bot is in a non-friendly
     submarine → 0;
  5. any combat objective with priority > 0 → 0;
  6. otherwise the accumulated value is kept.
  Clamp 0..100; while its own diving-gear subobjective is running (not completed, can be
  completed, priority > 0): at least 89.

Accumulation (every update, current or not, unless waiting): a pending "reset priority"
sets 0 once and skips the rest. Inside: current safety := the controller's current hull
safety; above 40: −10 per second, and 0 at once when safety ≥ 100 and not low on oxygen;
at or below 40: `+ (100 − safety) × dt` (e.g. safety 36 → +64/s). Clamp 0..100. Outside:
current safety := 0, priority untouched.

### 14.3 Act (concurrent: runs together with its subobjectives)

1. Pending reset → nothing.
2. Unless both hands are disabled, and unless the bot is under unprotected lethal
   pressure (except when suffocating in a suit or when no safe hull was found): decide
   the needed gear (§7.1; friendly NPCs in outposts never require a suit there, a mask
   suffices); needs equipment = suffocating in suit, or lacking the needed suit/gear with
   the minimum oxygen (§7.2). If so:
   - after a failed gear search, up to 2 retries: restart a 5 s retry timer (which
     resets the retry count when it expires), flip suit ↔ mask, drop the old search;
   - with no gear search: inside, drop the go-to; add **find diving gear**: a suit when
     §7.1 says *needs suit*, else a mask (`lightdiving`; low oxygen and high water alone
     ask for a mask). Abandoned → search for a hull within ≤ 1 s and remember the
     failure (keep the objective). Completed → pending reset, search within ≤ 1 s, remove it.
3. With no gear search running (or it cannot complete):
   - current safety < 40 → hull search timer := min(1, timer);
   - timer > 0 → count down; else run one step of the hull search (§14.4); not finished
     → simple escape (§14.5) and stop. Finished: timer := 3 × U(0.9, 1.1); new safe hull
     := result; cannot-find := none, or the result itself needs more gear; keep the
     previous safe hull if none. If there is a safe hull other than the current one:
     replace a go-to aimed elsewhere; add a go-to (fetch gear if needed, silent failure,
     outside allowed when protected from pressure, outside, in an airlock or in a hull
     leading outside). Its completion: if safety > 40, or the hull needs gear and the
     right gear is worn → pending reset and search soon; remove it; a failed gear search
     is removed (to retry). Its abandonment: mark the hull unreachable (when inside, or
     when it is not on a main submarine); remove it. Otherwise remove any go-to.
   - If any subobjective can still complete → stop.
   - Simple escape (§14.5).
   - No safe hull, not in a friendly home submarine (nor escorted in the player sub),
     some friendly submarine loaded and no return objective → add a **return** objective
     (escortees prefer the main sub; other friendly subs' airlocks count at 5× their
     distance), when the `return` order prefab exists.

### 14.4 Best-hull search (one hull per call)

New search (no search in progress):

1. All hulls of the bot's own submarine unsafe? (connected subs excluded.)
2. Shortcut: inside and not all unsafe: if every connected hull (depth 1, §4.5, the
   current excluded) is unsafe **and** its safety (no list) is below 40 and below the
   current hull safety → finished, no hull.
3. Candidates: every hull in a submarine, not a ruin, (when not allowed to change
   submarine: only the bot's), at least 2 × the collider's floor height tall, not in the
   caller's ignore list, not unreachable, in a submarine connected to the bot's (if the
   bot has one). Suitability = safety(hull, its depth-1 connected hulls, ignore oxygen
   when the bot needs none, ignore fire when fire-immune) × distance factor (§9.3 helper,
   0.9 at 10 000 px). Insert into a list sorted by suitability, descending (a new hull
   goes before the first strictly worse one). Empty → finished, none.

Each call examines the next candidate:

- **Bot inside**: only if its suitability beats the best so far:
  - if the bot may **not** change submarine (friendly NPCs) and the hull is not an outpost
    airlock module: path from the bot (indoor nodes); unreachable → 0 and mark
    unreachable; else, unless all hulls are unsafe, walk the path's distinct hulls
    (skipping the current one): an unsafe hull that is less safe than 40 and than the
    current hull → 0, stop; another unsafe hull subtracts `(100 − its safety) / 4` (stop
    at ≤ 0). A hull not on the bot's submarine or a friendly connected one → ÷ 10;
  - **otherwise → 0** (all non-friendly-NPC bots, and outpost airlock modules). Crew
    bots inside a submarine therefore never pick a hull. The shipped 1.15.40.0 build
    does the same (checked in its compiled code, §14.5); see §23 item 1.
  - **Abyssal deviation** (user decision 2026-12-21, setting `crew_seeks_safe_hull`, on by
    default): crew bots inside use the path rules above as well (indoor nodes; unreachable
    → 0 and marked unreachable; unsafe hulls on the path lower or zero the rating), and
    §14.3 step 3 then adds the go-to to the best hull. Reason: with the original's rule a
    bot without gear in a flooded room it could walk out of (e.g. a ballast tank) stays
    there. Off → the original's behaviour exactly. Not network-visible (AI runs on the
    server only).
- **Bot outside**: airlock hull → 100 (airlock flag); otherwise, while no airlock was
  found yet, a hull with a traversable (or accessible) door to the outside → 100;
  × distance factor (§9.3 helper from (bot x, its hull's y or its own y), 0.2 at
  10 000); hull of a non-friendly team → ÷ 10.

### 14.5 Shipped build check (decompiled)

Because the zeroing rule above looks unintended, the shipped `Barotrauma.dll` of
1.15.40.0 was read (user decision, 2026-12-20; `AGENTS.md` §2.1: shipped build vs public
source) for the best-hull search and its three call sites only. Result: **no
difference**. In the shipped build:

- the "bot inside" branch runs the path check only when the bot may not change submarine
  **and** the candidate is not tagged as an outpost airlock module; every other case
  (including every bot that may change submarine) sets the candidate's value to 0;
- find safety passes "may change submarine" = the bot's team is not the friendly-NPC
  team (team value 3); combat's retreat does the same; rescue passes "may change
  submarine" = true and ignores the bot's visible hulls;
- the "bot inside" test is "has a current hull and a submarine", the ÷ 10 rule, the
  outside-branch values (airlock 100, door to outside 100, distance factor 0.2 at
  10 000) and the inside distance factor (0.9 at 10 000) match the reference.

So crew bots (teams 1 and 2) inside a submarine never find a better hull through this
search in the shipped game; find safety falls back to the in-room escape, and combat
retreat and rescue get no hull from it. Implement it as described; the implementing
agent does not need the decompiled code (`AGENTS.md` §8.1 item 4).
- Becomes the best if strictly better, or (outside) an airlock when the best is not one.
- Advance; past the end → finished. The best so far is returned every call.

Other users: combat and rescue objectives call this search (with their own ignore list)
(`ai-objectives.md`).

### 14.5 Simple escape

Inside: sum, over fires in visible hulls and active, non-friendly, non-handcuffed
characters in visible hulls, a push away from each: horizontal sign of the offset ×
clamp(100 / distance, 0.1, 10) (vertical likewise only while climbing). Nonzero and in a
hull: move that way unless already within 50 px of the room's edge in that direction —
then face the other way and stop steering. Zero → idle's wander.

## 15. Go to, follow, wait (`AIObjectiveGoTo`)

Navigation itself (path finding, path following, doors, ladders, steering through gaps)
is `ai-pathfinding.md`; this section is the objective's own rules.

### 15.1 Settings and priority

Identifier `go to`. Allowed in any sub; allowed outside only with "allow going outside";
keeps diving gear on when its target has no hull; does not abandon when a subobjective
fails. Target: any spatial entity; **target hull**: the hull itself, an item's or
character's hull (character: its own, else its animation's), the hull at a structure's
position, a gap's flow-target hull, a waypoint's/fire's/order-target's hull.

Close enough (display units): base default 50 (never below 50). On creation: item target
→ max(minimum, its interact distance + half its larger dimension); character target →
100 when no minimum was given, else max(minimum, 50); others → the minimum (→ 50).
Effective value: a follow order with exactly one of target/bot outside → 50; else
base × multiplier (≥ 1) + extra-swimming × clamp(0.6 × multiplier, 1, 3) when in water +
extra-outside × the same when outside.

Priority: not allowed → 0 and abandon (unless an order); target missing or removed → 0
and abandon unless an order — **but the priority is then recomputed by the rule below**
(reproduce); ignore-if-dead with a dead target → 0 and abandon unless an order; else a
custom priority getter, else an override value, else the order priority (orders) or 10.

### 15.2 Act

1. No target → abandon.
2. Powered suit check every `2 × U(0.9, 1.1)` s: wearing an unpowered `deepdivinglarge`
   suit: carrying `divingsuitfuel` (≥ 1 %) → (player-friendly bots say
   `dialog.exosuit.refuel`, 10 s) unequip spent fuel inside and put the fullest fuel into
   the suit's slot 1; else (say `dialog.exosuit.outoffuel`, 30 s) and, when not in
   pressure, drop the suit and add a get-item objective for fuel; stop.
3. Target is the bot itself, or a friendly character drags it → stand still, stop.
4. Deselect the selected item and a non-ladder secondary item.
5. Removed target entity → abandon; else select its AI target.
6. **Unsafe check** (not for follow orders): unreachable := target hull in the unreachable
   set; when the current objective does not ignore unsafe hulls and (this is a wait
   order, or the bot has no orders at all): target hull unsafe → unreachable and ask for
   its recalculation; else every path hull that is unsafe → unreachable and ask for each.
   Unreachable: stop steering, mark the path unreachable; repeating go-tos speak "cannot
   reach"; others count down the 3 s path-wait and abandon when it runs out. Stop.
7. Indoor steering with a clean path that has outdoor nodes while the bot is inside and
   may not go outside → abandon. Else with indoor steering: path-wait −= dt; no path or
   unreachable → stop steering, and when the path-wait runs out: restart it; a repeating,
   not completed go-to speaks "cannot reach" unless done following; others abandon. A
   valid path (finished allowed) restarts the path-wait (3 s).
8. Abandoned → stop.
9. **Diving gear** (not for gear-search go-tos, not when outside heading into a hull):
   needs suit := (outside, or the path has outdoor nodes) and not immune to pressure;
   try gear := needs suit or the target hull needs gear (§7.1, which may set needs suit);
   mimic (follow) and not immune: the followed one wears a suit → try gear and suit; wears
   a mask and the bot's low-oxygen resistance < 1 → try gear. Needs equipment = lacks the
   suit (depth suitability required unless the failed-for-depth flag is set) or the gear,
   with minimum oxygen (§7.2). Not allowed to fetch gear: needs equipment → abandon. Else:
   both hands disabled → "can't find gear"; can't find and needs suit → abandon; needs
   equipment and can still find: stop steering and add find-diving-gear (suit when trying
   a suit). Its abandonment: can't find := true; needs suit → abandon; else retry once
   with the other kind, whose abandonment abandons the go-to only when inside and (not the
   current order, or the target outside). Completion removes it. Stop.
10. **Done following** (repeat, or a target item that cannot be interacted with): close
    enough, required condition true, the target visible to the bot, and not climbing
    (unless following) → completion handling (stop, face) and stop; for repeating go-tos
    this fires the completion event without marking completed.
11. **Swimming**: outside, or following where exactly one side is outside within 500 px:
    every `1 × U(0.1, 1.1)` s, when one side is inside and there is no valid path, seek
    the nearest gap within 500 px that is fully open, in a submarine, wide enough, ahead
    (dot ≥ 0) and (non-follow) with a flow target in the target's submarine; drop it when
    a ray to it is blocked. (The reference's "is ruin" test is true whenever either has a
    submarine, which is why only the no-valid-path condition matters; reproduce.) With a
    gap: steer through it (toward the target when following, else its hull centre)
    without collider reorientation plus avoidance (5, weight 1) and stop; failure drops
    the gap. **Scooter** every `0.5 × U(0.9, 1.1)` s: should use = the followed one rides
    a working scooter (mimic), else inside |Δx| > 500 or |Δy| > 150, outside distance >
    500; keep an equipped scooter; else, if hands can be freed (held items into any slot
    or bag), take a scooter with a charged `mobilebattery` inside, or a scooter plus a
    loose charged battery (main inventory only), equipping only with a battery. Equipped
    and should use → use it (swap in the fullest loose battery when its battery is empty;
    failing → don't use); not using → put it away. Not swimming: no gap, no scooter.
12. **Steering**: with indoor steering: node filter = indoor nodes only (inside, not
    allowed outside), or level nodes / submarine-and-ruin nodes (outside, not allowed
    outside, depending on the controller's use-level-waypoints flag), plus the extra
    filter. Outside without "use pathing outside": seek straight (weight 10) + avoidance
    (15) when swimming. Otherwise: inside the target hull with a finished path → stop
    (only when the target **is** that hull; the path itself must be finished, its dirty
    flag is not looked at; any other target is path-sought, and once the path is done
    the seek points straight at it);
    else path-seek the target (start node on the bot's side, end/node filters,
    visibility check for item and character targets). Outside without a usable path →
    scooter toward the target or manual steering straight at it + avoidance (weight 2);
    else scooter toward the current node. With outdoor steering: scooter, or seek
    (weight 10) + avoidance (15) when swimming.
    Scooter driving: requires an equipped `scooter`; reset steering, release the secondary
    item, aim at the point; following outside: full speed beyond 1.5 × close enough,
    within it only while not facing the point (dot < 0.9) and beyond close enough; others
    always; hold aim and shoot.

### 15.3 Completion and close-enough

Completion test: no target → abandon. Repeating go-tos never complete. Otherwise when
close enough and the required condition holds: item target → completed when the bot can
interact with it (`interaction.md`, linked items not checked); character target →
completed when the bot can interact with it while selecting it (the selection is undone
at once); anything else → completed.

Close enough: inside the target hull with a finished path → yes (the target is the hull
itself; dirty flag not looked at, as in §15.2 step 12). Climbing along a ladder
node of an unfinished path that is not at its end: no while the target is above, while
passing a hatch (not above the floor), or for a non-pickable item target. With the
non-euclidean option and not swimming: |Δy| ≤ CE and |Δx| ≤ CE. Else distance (from the
aim source when that option is on) < CE.

Abandoning: stop steering, face the target (or the override), reset the path, speak
"cannot reach" (only player-team bots, only when the current order is the current
objective, speech enabled and its condition true; a target-naming line without a name
falls back to `dialogcannotreachplace`; 20 s between). Completion: stop and face; at a
waypoint without ladders, let go of a ladder when above the floor.

### 15.4 Follow

Order `follow` (§12.4). Repeats forever (never completes; done-following each tick
just stops and faces the giver). Find safety yields (priority 0) unless gear is needed;
unsafe hulls never stop a follow. Mimic: player-team followers copy the giver's diving
gear (§7.4, §15.2 step 9) and scooter use. Several followers spread out because each new
follower's multiplier grows with the number already following (max 4).

### 15.5 Wait (hold position)

Order `wait` (§12.4). Target = the ordered position/entity or the bot itself (then it
stands still: step 3). Unsafe target hull or unsafe path → the bot leaves and stays away
until the hull is safe again (step 6 applies to wait orders even with orders present).
Player-team bots with a wait order keep their suit on (§7.4).

### 15.6 Run decision for go-to objectives

Force walk → walk. A non-player-team NPC whose **forced** order is this wait → walk.
Otherwise, with a target: outside → run beyond 300 px; inside → run when |Δy| > 100 or
|Δx| > 500, else walk. This replaces the priority-based decision of §3 step 17 whenever
the **current** objective is a go-to (orders `follow`/`wait`), not when the go-to is a
subobjective.

## 16. Return (`AIObjectiveReturn`, brief)

Identifier `return`. Allowed outside and in any sub. Priority: the order priority while it
is an order and neither abandoned nor completed, else 59. Target submarine (first match):
a preferred submarine still loaded; else the closest **home** submarine of the giver (or
the bot) whose player-ness matches whether the bot belongs to the session crew, searched
in main subs then all loaded subs; then the closest friendly submarine (main subs first).
None → abandon (warning outside the test mode).

Act: in a hull of a submarine not connected to the target → the escape behaviour
(`ai-core.md`), abandoning when there is no escape target or the path is unreachable; in a
submarine connected to the target but not the target → go to the hull of a docking port
docked toward the bot's sub (or a sub connected to both), preferring the closest airlock
of that submarine; failures are retried; in the target → completed. Outside: optionally
swim 5 s in a random direction to get unstuck; else pick the nearest airlock (any hull
leading outside until an airlock is found) of the target, then of other friendly subs
(at their distance × the multiplier when given; without multiplier the target's airlock
wins), make the target that hull's submarine, and go there (path only through the level
and that submarine, until 3 failures); each abandonment counts a failure, and a second
abandonment within 200 px of the previous one triggers the 5 s random swim. Completion:
the bot's submarine is the target. Abandonment by a player-team bot whose current order
is current: `dialogcannotreturn` (5 s).

## 17. Hooks: mental state, chatter, AI ship captain

### 17.1 Mental state (`MentalStateManager`)

Created and activated only for escort-mission characters. Every `7.5 × U(0.75, 1.25)` s
it maps the `psychosis` affliction (`afflictions.md`) to a type: index =
`floor(strength ÷ (max strength / 5) × U(1, 1.2))` clamped 0..4 → Normal, Confused,
Afraid, Desperate, Berserk (no affliction → Normal). Once Berserk it stays Berserk until
the type drops to Normal or Confused. When an Afraid/Desperate/Berserk type repeats on
two consecutive checks, the bot picks a random (unsynced) active character in its visible
hulls (another team, or anyone when berserk) and adds a combat objective: Afraid →
arrest with hold-fire (security) or retreat; Desperate → arrest (security vs humans) or
defensive; Berserk → offensive; aborted after 7.5 s; line
`dialogmentalstatereaction<Mode>` (25 s between). Berserk also adds an absolute,
aggressive team change named `mental` to team None. Without a combat reaction the bot
says `dialogmentalstate<Type>` (not for Normal; 35 s between). Any non-berserk type
removes the `mental` team change. "Mentally unstable" (§6.5) = Afraid, Desperate or
Berserk.

**Implementation (2026-12-22):** `sim/ai/mind.rs`; the state starts with the escort mark
(`Simulation::set_escorted`). Test `passengers_lose_their_mind` (`abyssal-sim/tests/bots.rs`).

### 17.2 NPC chatter (`NPCConversation`, crew manager)

**Data.** `NPCConversations` content files: a root `<Conversations identifier language>` with
`<Conversation>` children (other children, such as old personality traits, are skipped). A
conversation has `line`, `speaker` (index, 0), `allowedjobs`, `flags`, `speakertags`,
`minintensity`, `maxintensity`, `requiremetadatatrue`, `requiremetadatafalse`, `requirenextline`
(false); its children, of any name, are the possible answers in the same form. Files of the game's
language are used, without any those in English.

**When.** Not in the test mode, in tutorials that disable it, or when a server disables it. First after
U(5, 10) s (multiplayer 45–60), then every U(100, 180) s (× 5 in multiplayer): a random conversation
among all living characters with a human AI and speech impediment ≤ 100 (without a husk infection
that impedes speech). Clients leave it to the server.

**Welcome.** Until somebody has welcomed the crew: the first character of team `FriendlyNPC` or
`None` that is in a hull, not incapacitated and neither fleeing nor fighting, with an able character of another team in the
same hull, starts a conversation between the two that must have the flags `OutpostNPC` and
`EnterOutpost`, the NPC's human prefab tags, and by the location's reputation `LowReputation` (< 0.2
normalised) or `HighReputation` (> 0.8); at an `abandoned` location `OutpostNPC` is left out. It
counts as done also when no conversation fits. When that NPC is removed, somebody else may
greet.

**Putting it together** (unsynced draws). From the list (openings, later the answers of the last
line):

1. Draw one at random. Without text → the conversation ends.
2. If its speaker index is taken already, the metadata holds and that character has all its flags → it
   says it.
3. Else take the lines whose intensity range holds the event manager's intensity and whose metadata holds, and draw again and again: openings by weight, answers evenly.
   Weight = (flags + 1)², × 10 when not among the last 20 openings, else + 1 − 1/(position + 1). A
   drawn line without text, **or one whose speaker index is taken**, ends the conversation (quirk). Else everybody still free who
   may say it is a candidate; none, or `requirenextline` and nobody could give any answer → that line is out,
   draw again; otherwise a random candidate takes the index and says it.
4. Go on with that line's answers.

**May say**: can speak; the job is allowed (always asked for jobs with only job-specific dialog); has
all flags; can hear and see everybody who takes part already; with speaker tags the
personality has one of them, without any the personality allows `none`.

**Flags** of a character now: `SubmarineDeep` (main submarine at cosmetic damage depth); between
two locations `Initial` (first 30 s); at an outpost `EnterOutpost` (first 120 s, reputation not
negative, somebody of another team in the hull) and `EndLevel` (last biome); in any level `Casual`
(intensity ≤ 0.2) and `InRadiation`; `Underwater`; `Outside` or `Inside`; `PsychosisSelf` /
`Psychosis` (the controlled character has it: itself / others); the dialog flags of active affliction
effects; `OutpostNPC` and `OutpostNPC<faction>` (friendly NPC in an outpost);
`CampaignNPC.<interaction type>`; at an abandoned location `Bandit` (team none), `Hostage`
(friendly NPC); `PopulationLow`; `escort`.

**Speaking.** One line at a time in the ordinary way (`chat.md` §4.2: radio when it has one); the next after
`clamp(0.1 × length, 1, 5)` s. A speaker with speech impediment ≥ 100 cancels the rest. Idle
bots do not seek each other out to chat.

**Implementation (2026-12-22, audit A1):** `abyssal-content/src/conversations.rs`,
`sim/crew/chatter.rs`; the round builder allows it (`Simulation::allow_chatter`), the client
hands over the texts. `InRadiation` comes from the start and end location (radiation on and the amount beyond the location). The husk
exception: test `the_infected_do_not_chat`. The idle witness of an uprooted plant turns to the
offender (§6.7): test `somebody_idle_watches_who_pulls_out_a_plant`.
Tests `the_crew_chats`, `outpost_people_greet` (`abyssal-sim/tests/bots.rs`).

### 17.3 AI ship captain (`ShipCommandManager`)

Created for submarines crewed by AI (submarine-encounter missions, outposts with a
generated crew); one commander (the captain, else the best helm skill) decides every
`6 × U(0.8, 1.2)` s and navigates every `4 × U(0.8, 1.2)` s: it rates "ship issues"
(fix leaks, repair systems, power up the reactor, steer, operate weapons, global issues)
by importance, and assigns each issue above importance 10 to the most suitable crew
member (sorted as in quick assignment, §12.6, ×0.75 for non-appropriate jobs, devotion
buffer 5, easy switching between weapon stations) by giving that character an order with
manual priority 3; characters holding an order that forbids replacement are skipped; it
also steers toward or rams enemy subs (ram range 1500–8500 px, ram timer 50 s, cooldown
120 s), launches boarding parties (cooldown 120 s, chosen by weapons skill) and reacts to
structure damage (§6.7). Rules: `ship-command.md`; this controller only updates it (§3 step
20) and passes structure-damage events.

## 18. Skills (hooks to `character-info.md`)

Skill identifiers read by the human AI and its orders: `helm`, `weapons`, `mechanical`,
`electrical`, `medical` (and `farming` for the farmer job). Readers:

- quick assignment sorts by the order's `appropriateskill` (§12.6);
- the repair loop receives the order's skill as its "relevant skill" (`ai-objectives.md`);
- operate-item decides who keeps a shared machine by the component's degree of success
  (required skills of the component), steering by `helm` (`ai-objectives.md`);
- rescue compares `medical` with another rescuer; combat reads weapon skill hints;
- the ship commander is chosen by `helm`, boarders by `weapons` (§17.3).

## 19. Random draws

All on the unsynced stream (`random.md` §3); none affects multiplayer sync (AI runs on
the authority only). Listed so tests can seed and replay:

| Where | Draw |
|---|---|
| controller creation | sort timer U(0,1); report timer U(0,1); reaction time U(0.75,1.25) |
| each react cycle | reaction time |
| enemy check | U(0.75, 1.25) |
| own-issue lines | U(0.5, 2) per line whose condition holds |
| dragged-corpse reaction | U(0.5, 1) |
| informing others | U(2, 3) for non-witnesses; reaction time for witnesses and security |
| structure damage, theft, plant lines | U(0.5, 1) |
| autonomous objectives | random matching item (unsynced list pick); per objective U(0,1)/2 delay; wait U(0.5, 1) |
| follow order | close enough U(80, 100); multiplier U(0.8, 1) |
| loops | target timer U(0.75, 1.25); sync timer U(0.9, 1.1) |
| idle | creation U(−10,10), U(0,10), U(0,5); normal target timer U(min,max); every standing tick U(5,10); new stand-still U(min,max); coincident push direction (unit vector); weighted hull pick; preferred module U(10,100); cleanup timer U(0.9, 1.1) |
| find safety | search timer U(0.9, 1.1) |
| go-to | powered-suit timer U(0.9,1.1); gap timer U(0.1,1.1); scooter timer U(0.9,1.1) |
| return | random swim direction |
| mental state | U(0.75,1.25); U(1,1.2); random target; U(0.5,1) |
| crew manager | conversation U(100, 180); conversation picks |
| ship command | U(0.8, 1.2) timers |

## 20. Network and saves (hooks)

### 20.1 Objective state event (server → clients)

When the current objective changes on a server, the bot's character sends an
"objective manager state" entity event: the kind (ranged 0–2: none, order, objective);
then a valid flag; for an order: the order prefab's numeric identifier and, only if the
prefab has options, the option index among all options (ranged −1..count); for an
objective: its identifier, option, and the operated item's entity id (0 otherwise).
The order info comes from the **non-forced** current order (a forced order sends the
regular order's info, or "invalid"). Clients use it only to highlight order icons or show
an objective icon in the crew list (`C/.../AIObjective.cs`: option sprite, else the
target item's minimap icon, else the order symbol, else a UI style named
`<identifier>objectiveicon`; tooltip: the order tooltip for orders, else the text
`objective.<identifier>` inside `crewlistobjectivetooltip`). Both names are built from
the identifier **as is**, spaces kept, compared case-insensitively. The install defines
only `IdleObjectiveIcon`, `CombatObjectiveIcon`, `FindSafetyObjectiveIcon` and the texts
`objective.idle`, `objective.combat`, `objective.findsafety`. Result: idle and combat get
icon and tooltip; find safety looks up `find safetyobjectiveicon` / `objective.find
safety`, finds neither, and **shows no icon** (no sprite → the icon frame is hidden); every
other non-order objective (`go to`, `rescue all`, `fix leaks`…) likewise shows none, since
no style exists for it. The vanilla `FindSafety…` style and text are unreachable.
Byte layout: networking spec.

### 20.2 Orders in saves

Per character info, an `<orders>` element (single-player campaign save; multiplayer
campaign character data) with one `<order>` per current order, highest manual priority
first: `id`, `priority`, `targettype` (0 entity, 1 position, 2 wall section), `option`
(if any), `ordergiver` (the giver's character-info identifier), `onmainsub` or
`linkedsubindex` (index among the main sub's linked submarines ordered by entity id),
then `targetid`, or a child `<ordertarget hullid position>` (position relative to the
hull), or `structureid` + `wallsectionindex`. Orders whose target will not be connected
to the main sub next level (or the campaign switched subs) are saved without target when
they can be generalized, else dropped; dropped or invalid orders raise the following
orders' priorities so the list stays 3, 2, 1. Loading remaps entity ids through the
submarine's id offset, skips unknown prefabs and orders whose required target is
missing, and the character applies them at spawn with forced delivery (no hearing check,
no speech). Ignore marks are saved on the items/walls themselves (crew-wide orders are
rebuilt from them). Objectives, hull safety, unreachable/ignored lists, hostile teams,
devotion and timers are **not** saved; autonomous objectives are recreated at spawn.

### 20.3 Order messages

Orders, reports, dismissals and self-dismissals travel as order chat messages
(identifier or option index, target character, target entity/position/wall section,
manual priority, new-order flag). Clients apply received orders through the character
(§12.6), which also feeds their UI. Server rules: §12.6.

### 20.4 Client debug overlay

With the AI debug switch the client draws, above each bot not controlled locally (camera
zoom ≥ 0.4): name, orders sorted by manual priority with their objective priority, the
main objective (when there is no order with priority > 0), the subobjective and active
objective with priorities, the objective list, the path with node ids and cost, the
target-movement and steering vectors, and the target gap. Useful for the UNVERIFIED
checks; no gameplay effect.

## 21. Constants

| Constant | Value | Source / use |
|---|---|---|
| Reaction time | 0.3 × U(0.75, 1.25) s | §2.1 |
| Sort interval | 1 s | §3 step 10 |
| Report interval | 1 s | §3 step 14 |
| Respond-to-attack interval | 1 s | §3 step 2 |
| Heal memory decay | −5 per response, cap 100 | §3 step 2 |
| Unreachable/ignored clear | 30 s | §2 |
| Crouch check | 1 s; margin 0.1 (0.2 crouching) sim | §8.1 |
| Flip interval | 0.5 s; cursor dead zone 10 px; movement > 0.1 | §8.3 |
| Steering buffer | 500–5000 px, +100/s | §3 step 8 |
| Outside obstacle check | 5 s, 1 s with a valid path; near target 2000 px; ray ≤ 5 × collider front | §3 step 6 |
| Enemy check | 0.2 × U(0.75,1.25) s; 800 px outside / 1000 px inside; 70° | §6.2 |
| Similar combat target | 300 px | §6.3 |
| Damage thresholds | minor 5 / major 20; same team 10 / 40 | §6.5 |
| Inform delay | U(2, 3) s | §6.6 |
| Structure damage | 5 / 20 / 50 / 150; 20 per 1 s; 1000 px | §6.7 |
| Theft / plant reaction range | 1000 px | §6.7 |
| Refuse dragging | 10 s, 0.5 s, 30 s | §3 step 12 |
| Hull safety threshold | 40 (safe when > 40) | §4 |
| Low oxygen % | 30; oxygen factor 0.39 → 1 over 30–70 % | §4.2 |
| Water factor floor | 0.2 | §4.2 |
| Enemy weight | 0.9 per enemy; 0.25 count in other visible rooms | §4.2 |
| Fire term | 0.5 per fire + damage range ÷ hull width; 1 in range | §4.2 |
| Safety cache | 0.5 s | §4.3 |
| Visible hulls | gap open > 0.9; gap < 500 px; hull < 1000 px | §4.1 |
| Diving gear: outside gap openness | > 0.55 (= (0.35 + 0.75) / 2); search depth 5 | §7.1 |
| Diving gear: water | > 90 % (any), > 60 %, wet > 10 %; oxygen < 31 % | §7.1 |
| Keep gear on | hull oxygen < 40 % | §7.4 |
| Minimum oxygen for gear | 10 % (own sub) / 0.01 % | §7.2 |
| Suit depth margin | + 500 | §7.2 |
| Container scores | 10 / 5 / 2 / 1 / 0.5 / 0 | §7.5 |
| Priority scale | 100, 90, 70, 60, 59, 50, 10 (go-to), 1 (idle) | §11.2 |
| Devotion | 5 /s, max 10 | §9.3 |
| Force-highest reset | 1 s | §9.1 |
| Manual order priorities | 1–3 (max 3 orders) | §12.6 |
| Order priority | lerp(60, 69, (manual − 1) / 2) | §11.9 |
| Loop target timer | 1 ÷ clamp(mod × U(0.75,1.25), 0.1, 1) × multiplier | §10.4 |
| Loop sync | 1 × U(0.9, 1.1), ≤ target timer | §10.3 |
| Abandoned-target retry | ≤ 0.1 s | §10.4 |
| Autonomous wait | U(0.5, 1) × count; delays U(0,1)/2 | §11.3 |
| Control-switch wait | 5 s (10 s idle) | §11.8 |
| Idle intervals | §13.1 table; walk 5–10 s; margin +0.5 | §13 |
| Idle hulls | width ≥ 200; distance max 2500, vertical × 5; water 0 at 50 % | §13.3 |
| Idle spacing | 60 px look, 50 px push, wall margin 50, small room 400 | §13.5 |
| Idle chair check | 5 s | §13.5 |
| Idle autonomous retry | 10 s | §13.2 |
| Idle cleanup check | 1 × U(0.9, 1.1) s | §13.4 |
| Find safety | +100 × danger /s; −10 /s; search 3 × U(0.9,1.1) s; ≤ 1 s when unsafe; outside 80; gear boost ≥ 89; retries 2 / 5 s; airlock × 5 distance | §14 |
| Hull search | distance factor 0.9 (inside) / 0.2 (outside) at 10 000; path threat / 4; ÷ 10 foreign; height ≥ 2 × collider | §14.4 |
| Simple escape | clamp(100 / d, 0.1, 10); wall margin 50 | §14.5 |
| Go-to close enough | 50 min; item: interact + half size; character 100; follow U(80,100), multiplier ≤ 4; wait 100; extra 100 | §15.1 |
| Go-to timers | path wait 3 s; suit 2 × U(0.9,1.1); gaps 1 × U(0.1,1.1); scooter 0.5 × U(0.9,1.1) | §15.2 |
| Go-to distances | gap seek 500; scooter 500 / 150; avoidance look-ahead 5 | §15.2 |
| Go-to run | 300 outside; Δy > 100 or Δx > 500 inside | §15.6 |
| Return | stuck 200 px; random swim 5 s; 3 failures before other subs | §16 |
| Mental state | 7.5 × U(0.75,1.25) s; abort 7.5 s; lines 25 / 35 s | §17.1 |
| Conversations | U(100,180) s, × 5 MP; line gap clamp(0.1 × len, 1, 5) | §17.2 |
| Report fade-out (vanilla data) | 20 s; NPC report line cool-down 60 s | §5.2 |

## 22. Worked examples (Humpback, crew of five bots)

### 22.0 Setup

Humpback (`Content/Submarines/Humpback.sub`, local coordinates, y up; rect = left, top,
width, height). Relevant hulls:

| Hull (id) | Room | Rect | Notes |
|---|---|---|---|
| 564 (+565 linked) | command room | 464, 184, 1520, 256 | nav terminal at (1781, 58); periscopes |
| 581 | medbay | −256, 184, 720, 256 | doors 1014 (to 571) and 1018 (to 564); duct blocks 594 (up to 558), 1007 (to 559), 479 (down to 569) |
| 573 | engine room | −2096, 184, 1392, 256 | reactor at (−1252, 19); door 662 to 571; hatch 393 / duct 267 to ballast 574 |
| 571 | central access passage | −704, 184, 448, 256 | extinguisher at (−553, 39); opening 577 down to 569 |
| 569 | engineering | −704, −72, 1168, 256 | fabricator, deconstructor; door 265 to 568 |
| 568 | airlock access (wet) | 464, −72, 688, 256 | four suit lockers at x 712–856, y −224; door 261 to airlock 567 |
| 558 | electrical | −256, 392, 592, 208 | batteries, junction boxes |

All doors, hatches and duct blocks start closed (openness 0), so each bot's visible hulls
are just its own room (§4.1). Bots spawn at the job spawn points of the sub: captain
(1776, 40), engineer (−1120, 40), mechanic (−48, −200), security officer (864, 40),
medical doctor (128, 40). Character-list order (creation order) is assumed captain,
engineer, mechanic, security, medic. Normal mission level (not an outpost), so every
`refuelitems` entry (ignore at non-outpost) is skipped. The reactor starts with power off
(the sub file does not set it; `reactor.md` §2.1).

### 22.1 Idle crew at round start

Autonomous objectives created per bot (§11.3, §12.5) and the initial wait
(count = 2 + created):

| Bot | Created (modifier) | Count | Initial wait |
|---|---|---|---|
| captain | fightintruders 1, extinguishfires 1, rescue 1, steer 1, operatereactor 0.1, fixleaks 0.1 | 8 | U(0.5,1)×8 = 4–8 s |
| engineer | extinguishfires 1, repairelectrical 1, rescue 1, fixleaks 0.75, operatereactor 0.5, repairsystems 0.5, pumpwater 0.1 | 9 | 4.5–9 s |
| mechanic | fixleaks 1, repairmechanical 1, extinguishfires 1, rescue 1, repairsystems 0.5, pumpwater 0.5, operatereactor 0.3 | 9 | 4.5–9 s |
| security | fightintruders 1, rescue 1, extinguishfires 0.75, inspectnoises 0.5, operatereactor 0.2, fixleaks 0.1 | 8 | 4–8 s |
| medic | rescue 1, extinguishfires 0.5, operatereactor 0.2, fixleaks 0.1 | 6 | 3–6 s |

Sorting continues during the wait, so the current objective is already chosen; the bots
just stand. Priorities once the waits end (nothing broken, nobody hurt, nothing
reported):

| Bot | find safety | idle | steer | reactor (powerup) | loops | Current |
|---|---|---|---|---|---|---|
| captain | 0 | 1 | min(60 × 1, 59) = **59** | 60 × 0.1 = 6 | 0 (no reports) | steer — runs (59 > 50) the few px to the terminal |
| engineer | 0 | 1 | — | 60 × 0.5 = **30** | 0 (pump loop: the small pumps already pump out at −100 % → target 0) | reactor — walks (30 ≤ 50) to (−1252, 19) |
| mechanic | 0 | 1 | — | 60 × 0.3 = 18 | 0 | reactor at first, then idle |
| security | 0 | 1 | — | 12 | 0 | reactor at first, then idle |
| medic | 0 | 1 | — | 12 | 0 | reactor at first, then idle |

Every bot except the captain first selects the reactor. At each bot's next sort the
operate objective yields (priority 0) to another bot whose **current** objective is the
same reactor and whose degree of success with it is not lower (`ai-objectives.md`); the
engineer has the best electrical skill (40–50 against 25–35 and 15–25), so within about
a second everyone but the engineer drops back to idle. While current, the engineer's
devotion lifts it to at most 40. Once the reactor runs with fission rate > 1 the
objective's value is 0 and the engineer idles too. The captain stays at the terminal
indefinitely (59, no other captain aboard, autopilot off).

Idle afterwards: captain StayInHull (60–120 s targets, 30–60 s standing; after its first
random hull it keeps returning to the hull it first stood in), engineer/mechanic/medic
Active (40–60 s / 20–40 s), security Patrol (15–30 s / 5–10 s, preferring far rooms).
Candidate rooms exclude every wet room (docking ports 559–562, airlock 567, airlock access
568, ballast tanks 566/574, bilge 570) and hulls narrower than 200 px (docking-port
pieces 561, 562; command-room part 565). Weight = width × distance factor: for the medic
in the medbay, the command room (width 1520, ≈ 1120 px away horizontally, same deck)
weighs `1520 × (1 − 1120/2500) ≈ 839`, engineering (1168 wide, one deck down: d =
224 + 5 × 256 = 1504) weighs `1168 × 0.398 ≈ 465`.

### 22.2 A fire in the medbay and a breach in the engine room

State at t = 0 (one minute into the round): captain at the nav terminal (steer),
engineer idling in the engine room at (−1300, 40), mechanic idling in engineering at
(−48, −200), security idling in the command room at (900, 40), medic idling in the
medbay at (128, 40). Two things happen at once:

- a fire 100 px wide starts in the medbay at x = 380 (damage range min(10 √100, 250) =
  100, so its box spans x 280–580; the medic is outside it). Fire severity for the
  extinguish loop = 100 / 500 = **0.2**;
- one 96 px section of the engine room's left outer wall breaks fully: a gap of size 96,
  openness 1, to the outside. Leak severity = (1 + 9 × 96/200) × 1 × 10 = **53.2**.

**Sensing (first react cycle of each witness, ≤ 0.375 s).** The medic sees only the
medbay; the engineer only the engine room. Medbay safety for everyone outside the fire
box: fire term 0.5 + 100/720 = 0.639 → **36.1** (unsafe). Because the medic is on the
player team, all five bots refresh the medbay and put it in their unsafe sets. The engine
room is still dry: safety 100.

**Reports (every ≈ 1.2 s per witness, §5.3).** The medic reports the fire; the engineer
the breach. Each report hands the target to the next bot in character-list order:

| Report # (≈ time) | fire target goes to | leak target goes to |
|---|---|---|
| 1 (≈ 0.5 s) | captain — medic says the `reportfire` line for "Medbay" | captain — engineer says the `reportbreach` line for "Engine room" |
| 2 (≈ 1.7 s) | engineer | engineer |
| 3 (≈ 2.9 s) | mechanic | mechanic (only if the engineer still sees the engine room) |
| 4 (≈ 4.1 s) | security | security (likewise) |
| 5 (≈ 5.3 s) | medic | medic (likewise) |

The engineer leaves the engine room within a few seconds (below), after which nobody
reports the breach; we assume the door closes behind him after report 3, so the security
officer and the medic never learn about the leak autonomously.

**Engineer: find safety in a flooding room.** At its next sort (≤ 1 s) the engineer's
find safety asks whether the engine room needs more gear (§7.1): it has a gap to the
outside with openness 1 > 0.55 and the engineer is not immune to pressure → a **suit** is
needed, and he has none → priority **100** (rule 2 of §14.2), at once, before any water
has come in. Act: add find-diving-gear (suit); the boost keeps priority ≥ 89 while it
runs. The nearest suits are the autofilled lockers in the airlock access room: path engine
room → door 662 → central access passage → opening 577 → engineering → door 265 → airlock
access (≈ 2000 px; running, force-run). Once the suit (with its oxygen tank) is worn, the
gear objective completes, find safety resets to 0, and the engineer's view changes: he has
diving gear with oxygen (oxygen ignored) and is protected from pressure (water ignored),
so the flooding engine room now reads 100 for him.

How the engine room's safety evolves for bots without protection while it floods (no
fire, oxygen fine):

| water fraction | no gear | mask only (water counts) | suit (protected) | needs gear (§7.1) |
|---|---|---|---|---|
| 0.25 | 80 | 80 | 100 | suit (outside gap) |
| 0.50 | 60 | 60 | 100 | suit |
| 0.75 | 40 → unsafe | 40 → unsafe | 100 | suit |
| 0.90 | 28 | 28 | 100 | suit |
| 1.00, lethal pressure | 0 | 0 | 100 | suit |

Without an outside gap (water arriving only from a burst ballast hatch) gear is needed
only above 60 % water (a mask suffices until lethal pressure): at 61 % find safety jumps
to 100 for a bot without gear; with a mask the safety follows the "mask only" column, and
below 40 the find-safety priority grows by `(100 − safety)` per second instead.

**Medic: find safety in a burning room.** The medic's own view of the medbay is 36.1, so
his find safety grows by 63.9 per second from the first react cycle; at his next sort
(≤ 1 s) it exceeds idle (1) and becomes current, reaching 100 after ≈ 1.6 s. His
extinguish loop only gets the fire at report 5 (≈ 5.3 s) and would then rate
`lerp(0, 59, (100 × 0.5)/100) = 29.5` (the fire is in a visible hull, target priority
100), far below 100. Find safety looks for a hull: as written in the reference, a crew bot
inside a submarine rates every candidate 0 (§14.4), so no safe hull is found; the medic
runs away from the fire inside the medbay (push to the left, stopping 50 px from the left
wall at x ≈ −206, then turning to face the fire) and stays there, find safety pinned at
100, until the fire is out (then −10/s, or straight to 0 once the medbay reads 100). He
neither leaves nor helps. (The shipped build behaves the same, §14.5.)

**Everyone's priorities at t ≈ 6 s** (targets collected after each bot's loop timer:
modifier 1 → 1.0–1.33 s, 0.75 → 1.07–1.78 s, 0.5 → 1.6–2.67 s, 0.1 → 8–13.3 s):

| Bot | steer | find safety | extinguish (t, mod) | fix leaks (t, mod) | Current → what it does |
|---|---|---|---|---|---|
| captain | 59 | 0 | 20 × 1 → 11.8 | 53.2 × 0.1 → 3.1 | steer: keeps steering; ignores both problems |
| engineer | — | 100 (gear search) | 20 × 1 → 11.8 | 53.2 × 0.75 → 23.5 | find safety: fetching a suit |
| mechanic | — | 0 | 20 × 1 → 11.8 | 53.2 × 1 → **31.4** | fix leaks (force-run): its leak go-to needs a suit for the engine room (§15.2 step 9), so it first fetches one from the airlock-access lockers next door, then welds |
| security | — | 0 | 20 × 0.75 → **8.85** | — (never reported) | extinguish: goes to the medbay (door 1018) |
| medic | — | 100 | 100 × 0.5 → 29.5 | — | find safety: cowering at the far side of the medbay |

Notes on the numbers: autonomous loop priority = `59 × clamp((devotion + t × mod)/100, 0,
1)` (§10.5); devotion adds up to +5.9 to a loop once it is current. The mechanic's fix-
leaks loop takes the leak target priority 53.2 (no other bot is fixing leaks yet, ratio 1);
its sub-objective's own estimate (`58 × severity × distance factor`, distance factor
≈ 0.155 for the 2816 px weighted distance) is lower and therefore ignored by the loop. The
security officer's go-to targets the medbay, which is in his unsafe set; the go-to asks
for a recalculation (§15.2 step 6), and because an extinguish-fire objective is now
active in his tree his own view ignores fire, so the recalculated medbay reads 100 and he
continues (within the 3 s path-wait). When the engineer returns with his suit, the
mechanic is already the current fix-leaks bot, so the engineer's fix-leaks reads "enough
fixers" → 0 (`ai-objectives.md`), and the engineer heads for the fire as well (11.8).

**Then the player orders the mechanic `fixleaks` on the engine room** (contextual order,
target = hull 573; the mechanic has no orders, so manual priority 3):

1. Character side (§12.6): hearing check passes (radio), option valid (none), no
   auto-dismiss (maintenance), list = [fixleaks (3)].
2. Objective manager (§11.9): ignore lists cleared, a **new** fix-leaks loop is created
   with prioritized hull = engine room, appended to the current orders; the mechanic says
   `DialogAffirmative` after 1 s.
3. Its priority: order priority `lerp(60, 69, invlerp(1, 3, 3))` = **69** (target
   priority 53.2 ≥ 1, loops force the order priority). The order finds the breach
   without needing a report. The leak into the prioritized hull gets the sub-objective
   maximum 59 (severity and distance treated as 1).
4. At the next sort the current order (69) beats the first objective (the autonomous fix
   leaks, 31.4 + devotion): the order becomes current and is **reset on selection**; the
   autonomous loop is deselected (devotion 0) and its half-done sub-objectives stay with it
   but are no longer acted upon. The order's tree re-plans: suit already worn → straight
   to the breach with the welding tool. 69 > 50 → runs.
5. When the breach is welded the order's loop has no target: priority 0. The order is
   **not** dismissed automatically (loops never complete); the mechanic falls back to his
   first objective while the order stays in his list (and in the crew UI) until a player
   dismisses it. Other bots' fix-leaks loops get the target removed on completion.

### 22.3 Ranking summary for the scenario

Highest first: medic find safety 100 > engineer find safety 100 (with gear search
boost) > mechanic fix-leaks **order** 69 > captain steer 59 > mechanic autonomous fix
leaks 31.4 > medic extinguish 29.5 (never acted on) > engineer fix leaks 23.5 (until the
mechanic is fixing) > extinguish 11.8 (captain, engineer, mechanic) > security extinguish
8.85 > idle 1. Who does what: the captain steers, the engineer gets a suit then
extinguishes, the mechanic gets a suit and welds the breach (first autonomously, then as
an order), the security officer extinguishes, the medic hides in the burning medbay.

## 23. Edge cases and quirks (reproduce)

1. **Best-hull search rates every hull 0 for crew bots inside a submarine** (§14.4): the
   test that should restrict friendly NPCs to their own submarine and avoid airlock
   modules is written so that every bot allowed to change submarine (all except friendly
   NPCs) gets 0 for every candidate while inside. Crew find safety therefore never walks
   to another room; it only uses the in-room escape. Combat and rescue, which call the same
   search, inherit it. The shipped build does the same (§14.5). Abyssal changes this for
   find safety by default (§14.4 "Abyssal deviation"); combat and rescue keep the quirk.
2. Visible hulls may contain the current hull twice (§4.1), weighting its water twice.
3. The connected-hull "search depth" counts discovered hulls, not depth (§4.5).
4. The hull-safety cache ignores the flags and list of the caller (§4.3).
5. The bot-view safety of "no hull" is inverted relative to the plain formula (§4.3).
6. A reported target reaches one additional bot per report call (§5.3).
7. Bot reports of broken devices require a repairable below the repair-icon threshold,
   player reports skip items entirely below the repair threshold (§5.1 vs §5.4).
8. Hull-safety propagation ignores the report range; target sharing respects it.
9. Informing other NPCs stops for everyone as soon as one of them is already in combat
   (§6.6).
10. Loops keep up to max + 1 targets (§10.4).
11. Removing a finished objective during the manager update skips the next objective's
    update for that tick (§11.5).
12. Non-current objectives evaluate completion only once after each reset (§9.4).
13. Becoming current resets an objective and discards its subobjectives (§9.5, §22.2).
14. Loops with an ignore-list interval and the default reset (extinguish fires, fight
    intruders, find thieves, deconstruct, gardening) fully reset every 30 s, dropping the
    sub-objective in progress (§10.3).
15. Order ties: the last order in the manager's list wins; all-zero orders still select
    one as current order (which then loses to idle) (§11.6).
16. Autonomous (re)creation makes every bot, NPCs included, stand still for
    0.5–1 s per objective, bypassing the wait permission (§11.3).
17. A recreated autonomous fix-leaks prioritizes the hull the bot stood in (§11.3).
18. Run is decided by priority **strictly above** 50 (§3 step 17); exactly 50 walks.
19. The "has item with oxygen" test examines only the first matching item (§7.2).
20. Idle's "low" timer never shortens a running timer (§13.2 step 9); a stay-in-hull bot's
    first target is random (§13.2 step 7); walk duration is drawn every standing tick.
21. Go-to with a missing target sets abandon but still computes its normal priority
    (§15.1); its "is ruin" test is true whenever either side has a submarine (§15.2).
22. Repeating go-tos fire their completion event each tick they are done following
    without ever completing (§15.2 step 10).
23. On a server, self-dismissed orders stay in the character's own order list (and its
    save) while the AI forgets them (§11.9).
24. `findweapon` registers its self-dismissal twice; the second finds nothing (§12.4).
25. The objective-state event describes the non-forced current order (§20.1).
26. The crouch flag computed in one update is applied in the next (§3 step 9).
27. Unequipping uses "current priority ≥ 50" to decide dropping vs stowing, while running
    uses "> 50".
28. `name`/`optionnames` attributes in `Orders.xml` are ignored; `reporttraitor`'s
    appropriate job `security` matches no vanilla job.
29. Sort ties follow the runtime's sort (§11.6), including the three-element
    compare-swap order that can swap equal priorities (relevant for NPCs with exactly one
    autonomous objective, e.g. `vip`).
30. Find safety of a bot outside: its update does not touch the priority, which is set
    only at sorts (80 or 0, §14.2).
31. **Objective identifiers keep their spaces** (§9.1, §20.1): the crew-list icon
    style and tooltip text are looked up as `<identifier>objectiveicon` and
    `objective.<identifier>` with the spaces kept, so a bot in find safety (and in any
    other multi-word non-order objective) shows no objective icon, although the install
    has `FindSafetyObjectiveIcon` and `objective.findsafety`. Do not strip spaces.

## 24. Test plan

Unit tests with hand-written fixtures (hull rectangles, gaps, characters as plain data;
no install data):

1. **Hull safety** (§4.2, §4.6): every row of the §4.6 table; oxygen 30/50/70 %; enemy
   in the hull vs in a visible neighbour (0.25); two enemies → 0; dangerous item → 0;
   pressure protected vs not, inside lethal pressure; ignore flags; visible list with a
   duplicated current hull (water weighting).
2. **Visible hulls**: three hulls in a row with open/closed doors; distances 499/501 px for
   gaps and 999/1001 px for hull centres; linked hulls through a window gap; duplicate
   current hull.
3. **Connected hulls**: a star graph and a chain; depth 1 and 5 results as §4.5 states.
4. **Cache**: value reused within 0.5 s regardless of flags; recomputed after.
5. **Needs diving gear** (§7.1) for each branch; openness 0.55 vs 0.56; wet room 10/11 %;
   oxygen 30/31 %; the operate-order suit rule.
6. **Has diving gear** (§7.2): suit in the right slot with/without a tank, restricted tank
   slot, mask, first-item-only rule, depth + 500.
7. **Reporting**: one witness, five crew bots, report cycles → targets arrive one bot per
   call in list order; report speech only once while the active order exists;
   propagation of unsafe hulls to all bots; report range with closed doors doubling.
8. **Combat creation** (§6.3–§6.6): mode table of §6.5.1 for friendly/hostile attackers,
   security vs others, witness vs not; 300 px similar target; offensive not replaced;
   accumulation while incapacitated; heal memory decay.
9. **Objective framework**: is-allowed matrix (§9.2); devotion growth/cap/reset; force
   highest priority one-shot; check/act order for concurrent and sequential parents;
   abandon vs reset of an order on a failed sub-objective; one-time completion check;
   sub-objective sorting with re-selection.
10. **Loop**: target timer bounds for modifiers 1, 0.75, 0.5, 0.1, multiplier 0.2;
    requires-reports vs order; max + 1 targets; abandoned target ignored and re-collect in
    0.1 s; 30 s reset; priority formula and the 59 / 90 caps; inverse priority.
11. **Manager**: sort and current selection (strictly greater), ties (2, 3, 4 elements),
    order priority 69/64.5/60/70, forced order, wait timer permission, autonomous creation
    with ignore flags and wait count, delayed additions, removal skip quirk.
12. **Orders**: parse a hand-written `Orders.xml` fixture (option-specific target items
    with `;`, defaults of autodismiss and assignment priority, category parsing);
    option validity; dismissal matching (`id` and `id.option`); character order list
    maintenance (§12.6 steps 4–5) with 3 orders; manual priority from assignment
    priorities; auto-dismiss of another operator; the order → objective table (§12.4)
    for every identifier.
13. **Idle**: candidate filtering and weights (patrol inversion, water, preferred
    modules); timer rules; stay-in-hull first random target; wander spacing; chair.
14. **Find safety**: priority rules in order; accumulation (+(100 − s)/s, −10/s, 0 at 100);
    the gear-search boost; retry flipping suit/mask; best-hull search with the as-written
    zeroing for crew bots and the full path-threat logic for friendly NPCs; outside
    airlock preference; simple escape vectors and wall stop.
15. **Go-to**: close-enough variants (item, character, follow with outside mismatch,
    multipliers), unsafe-target abandonment for wait orders vs other orders, path-wait,
    diving gear decisions incl. mimic, run rule, completion for item/character targets.
16. **Save/load**: `<orders>` round trip incl. generalization, priority re-numbering,
    linked sub index and id remap (fixture sub with id offset).

Parity tests (install, `#[ignore]`): `Orders.xml` and `Jobs.xml` parse to exactly the
tables of §12.3/§12.5; Humpback hull/door data used in §22 (rects, which gaps belong to
doors/duct blocks, wet rooms); a deterministic replay of §22.1 (seeded unsynced stream,
fixed tick) checking current objectives and priorities after 10 s; §22.2 replay checking
the report hand-off order and the priority table at 6 s.

## UNVERIFIED (needs the running game)

1. Report hand-off timing in §22.2 (one bot per ≈ 1.2 s, list order) — check with the AI
   debug overlay that each bot's extinguish loop lists the fire only after the previous
   bots received it.
2. *(Answered by `initial-supplies.md` §12.1/§12.2, derived:)* each Humpback suit locker
   holds one diving suit with one oxygen tank inside, in every mode (campaign: the
   `campaignonly` element while the level difficulty is ≤ 35; otherwise the `notcampaign`
   element), no masks. The in-game check stays `initial-supplies.md` §15 item 1.
3. Missing find-safety icon (§20.1, §23 item 31; derived from the reference, not checked
   against the shipped build): Humpback, single player, bot crew, start a fire in the
   medbay with the medic inside; while the medic's current objective is find safety
   (AI debug overlay), its crew-list entry shows **no** objective icon, whereas an idle
   bot shows the idle icon with the "idle" tooltip. If an icon appears, the shipped
   identifier differs and §9.1/§20.1 must change.
4. **Humpback door 265 is self-closing** (§5.6). In the original, bot crew, no orders:
   (a) stand a bot at the top of ladder 399 with door 265 closed — it stays closed; open
   it by hand, step away — it closes about 4 s after the last character leaves the
   sensor rectangle, and stays open while someone stands inside it; (b) set JB 367's
   condition to 10 % with the console and watch a 30 min run with the AI debug overlay:
   note whether it is reported at all, by whom (`reportbrokendevices` line naming the
   airlock access) and what took that bot through door 265.

## Decisions for the user

Both decided by the user on 2026-12-20:

1. **Decompiling the best-hull search** — allowed, scoped to the shipped 1.15.40.0
   best-hull search and its direct call sites, to compare the shipped build with the
   public source (`AGENTS.md` §2.1). Done: no difference (§14.5). Decompiled output was
   kept outside the repository.
2. **Sort ties above 16 objectives** (§11.6) — reproduce the runtime's sort exactly up to
   16 elements and use a stable sort above that, as `save-list.md` §3.4 does.

## Findings for other specs

- `ai-core.md`: the visible-hull list is refreshed by a timer that is decreased by **1 per
  update** (not by dt) with interval 0.5 and an initial random range of zero width, so it
  refreshes every second update; the AI update is skipped entirely while the character is
  dead, unconscious, incapacitated or stunned (§1 item 3); attack results reach every AI
  controller through the character's attacked event; `TakeItem`, re-equipping,
  unequipping contained items and the escape behaviour live in the base class (§7.3, §16).
- `ai-objectives.md`: implement against §9–§10 (switches, priority building blocks,
  completion/abandon/reset semantics, loop settings §10.6); the extinguish-fire distance
  factor passes the character's **Y** coordinate as the X of its start point (so the
  factor depends on the submarine's world position; typically 0.1 for rooms not
  visible); fix-leaks "enough fixers" counts every bot whose current objective is a
  fix-leaks loop, orders included; operate-item yielding by degree of success (§22.1);
  find-diving-gear minimum oxygen and the depth + 500 suit rule are shared with §7.2;
  combat and rescue use find safety's best-hull search (§14.4, quirk 1); combat priority
  band 91–100.
- `ai-pathfinding.md`: steering-mode switching and the steering buffer (§3 step 8), the
  outside obstacle check that sets "use level waypoints" and marks paths unreachable
  (§3 step 6), indoor wander, gap steering and door handling are used here.
- `character-info.md`: the character's current-order list (max 3, priorities 3/2/1,
  maintenance rules §12.6), manual order priority from assignment priority, the
  `<orders>` save element (§20.2), the "on give order" talent event, the skill
  identifiers the AI reads (§18), `idlebehavior` and the autonomous objectives of jobs.
- `hull-water.md`: document the connected-hull helper's counter-based search depth
  (§4.5) next to gap linking, since other specs (fire, AI) depend on it.
- `game-loop.md` §4: link "AI decision update" to `ai-human.md` §3 for human bots.
- `texts.md`: text keys used: `OrderName.*`, `OrderNameContextual.*`, `OrderOptions.*`,
  `OrderDialog.*`, `OrderDialogSelf.*`, `rearrangedorders`, `DialogAffirmative`,
  `DialogNegative`, `DialogLowOxygen`, `DialogBleeding`, `DialogPressure`,
  `DialogInsufficientPressureProtection`, `dialogcannotreach{place,target,patient,fire,
  leak,outside}`, `dialogcannotreturn`, `dialogrefusedragging`, attack/offence lines of
  §6, `orderdialog.prisonerescaped`, `orderdialog.mentalcase`, `dialogmentalstate*`,
  `dialog.exosuit.*`.
- Networking spec (future): objective-state event (§20.1), order chat messages, server
  rejection of hidden orders.
- Campaign spec (future): item relocation, reputation hooks of §6.7, outpost-NPC-attacked
  notification.
- `initial-supplies.md`: the automatic item placer fills the diving-suit lockers that §7/§14 bots search.

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/HumanAIController.cs`
  (studying): "Controller update order, visible hulls (duplicate quirk), hull safety
  formula, flags and cache, unsafe/dirty/propagation, reporting and one-bot-per-call
  target sharing, own-issue lines, friendliness, enemy spotting, combat creation and
  attack response modes, informing NPCs, offence reactions, diving-gear need/possession,
  unequipping and container scoring, relocation, crouch/run/facing, dragging refusal.
  (spec: docs/specs/ai-human.md §1–§8, §19–§21)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/AI/HumanAIController.cs`
  (studying): "Debug overlay only. (spec: docs/specs/ai-human.md §20.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Objectives/AIObjective.cs`
  (studying): "Objective switches, is-allowed rules, default priority, devotion,
  check/act order, completion/abandon/reset, subobjective helpers. (spec:
  docs/specs/ai-human.md §9)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/AI/Objectives/AIObjective.cs`
  (studying): "Objective icon choice. (spec: docs/specs/ai-human.md §20.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Objectives/AIObjectiveLoop.cs`
  (studying): "Targets, reports, timers, ignore list reset, sync, priority with 59/90
  caps, max+1 quirk. (spec: docs/specs/ai-human.md §10)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Objectives/AIObjectiveManager.cs`
  (studying): "Priority scale constants, autonomous creation and wait, add/delayed add,
  update/sort/current selection, wait timer, order priority, set order, self-dismissal,
  order-to-objective mapping. (spec: docs/specs/ai-human.md §11, §12.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Objectives/AIObjectiveIdle.cs`
  (studying): "Behaviours and timers, target hull choice and weights, stay-in-hull,
  wander spacing, chairs, idle cleanup. (spec: docs/specs/ai-human.md §13)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Objectives/AIObjectiveFindSafety.cs`
  (studying): "Priority rules and accumulation, gear search and retries, best-hull search
  (crew-bot zeroing quirk, confirmed in the shipped build), simple escape, return
  fallback. (spec: docs/specs/ai-human.md §14)"
  Additional ledger source for this entry: `source = "decompiled"`, reason: "shipped
  build vs public source check of the find-safety best-hull scoring (crew bots inside a
  sub rate every hull 0); shipped 1.15.40.0 matches the source (spec:
  docs/specs/ai-human.md §14.5)". If the ledger keeps one `source` per entry, add a
  separate entry for the shipped `Barotrauma.dll` (`AIObjectiveFindSafety` best-hull
  search) with that source and reason.
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Objectives/AIObjectiveGoTo.cs`
  (studying): "Close enough, priority, unsafe checks, path wait, diving gear and mimic,
  gap seeking, scooter, steering choice, completion, run rule, follow and wait. (spec:
  docs/specs/ai-human.md §15)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Objectives/AIObjectiveReturn.cs`
  (studying): "Target selection, docked and outside return, unstuck swim. (spec:
  docs/specs/ai-human.md §16)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Order.cs` (studying): "Order
  prefab attributes and defaults, option-specific targets, matching, dismissal, option
  validity, chat keys, order instance. (spec: docs/specs/ai-human.md §12.1–§12.3)"
- `Barotrauma/BarotraumaShared/SharedSource/ContentManagement/ContentFile/OrdersFile.cs`
  (studying): "Orders content file structure and overrides. (spec:
  docs/specs/ai-human.md §12.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/MentalStateManager.cs`
  (studying): "Hook: psychosis types, combat reactions, team change. (spec:
  docs/specs/ai-human.md §17.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/NPCConversation.cs` (todo):
  "Only the crew-manager scheduling is specified (docs/specs/ai-human.md §17.2);
  conversation selection needs its own spec."
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/ShipCommand/ShipCommandManager.cs`
  (todo): "Hook paragraph only (docs/specs/ai-human.md §17.3)."
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/CrewManager.cs` (append): "Active
  orders and report fade-out, idle behaviour from job on joining, conversation timer,
  quick-assignment sorting. (spec: docs/specs/ai-human.md §5.2, §12.6, §13.1, §17.2)"
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/CrewManager.cs` (append): "Set
  character order (reports, ignore/deconstruct marks, SP vs MP), control switch wait.
  (spec: docs/specs/ai-human.md §11.8, §12.6)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs` (append): "Set order
  with hearing/option checks, auto-dismiss, order list maintenance, team-change
  dismissal, visible hulls, pressure protection. (spec: docs/specs/ai-human.md §4.1,
  §4.2, §12.6)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/CharacterInfo.cs` (append): "Max
  3 orders, manual order priority, order save/load. (spec: docs/specs/ai-human.md
  §12.6, §20.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Jobs/JobPrefab.cs` (append):
  "Autonomous objectives, idle behaviour, appropriate orders. (spec:
  docs/specs/ai-human.md §12.5)"

## Implementation status (2026-12-21)

**Parity audit P1 (2026-12-22**, `docs/audits/2026-12-22-parity.md` §3**):** §9.2 with hands and
submarines per objective (`objective::allowed`); §9.1 "automatic unequipping" and §7.4 step 3
(`unequip::tidy`; what a job or human prefab equips stays in the hands); §7.7 store item
(`stowing::store`); §13.2 step 2 (retry), §13.4 (cleanup while idling), §13.5 step 4 (chairs), the
idle reset (new room at once); §5.1 step 5 injured characters, `requestfirstaid`, no leaks while
fighting and no devices while fleeing; §5.4 all report kinds; §5.5 own issues; §6.2 enemies outside
and aboard hostile submarines; §8.1 crouching; §3 step 12 refusing to be dragged
(`spotting.rs`); §11.9 the forced highest priority (one second), "goes first while children are
active", no reply without an objective, dismissal on completion only for the orders of §12.4;
§12.6 step 3 for every team and with the dismissed bot's AI told; §17.2. Tests: `tests/bots.rs`.
§7.6 relocation (2026-12-22): `sim/relocation.rs`; the items come aboard at undocking or at the end of the round.
Not yet: §7.4 step 3 search spread over ticks.

**Parity audit S2 (2026-12-22**, `docs/audits/2026-12-22-parity-submarine.md` §10**):** §14.4 outside
branch (airlocks and rooms that lead outside; `find_airlocks` in `sim/ai/hulls.rs`) and §16 return
(`objectives/go_back.rs`); connected submarines, airlock modules and the NPC suit rule of find
safety; §15 follow distances, sight of the leader, dead leaders, unsafe rooms on the path, wished-for
suits, scooters and powered suits, holes (`objectives/goto.rs`, `swim.rs`); §8 steering outside with
avoidance (`outside.rs`); oxygen tanks from nothing for friendly outpost NPCs. Quirk kept: a hull
counts as an airlock as soon as any item tagged `airlock` lies **outside** it, so in practice every
hull does once such an item exists. Tests in `tests/outpost_npcs.rs`: `a_bot_outside_comes_back_in`,
`a_follower_must_see_its_leader`, `followers_spread_out`, `a_dead_leader_is_not_followed`,
`a_handcuffed_enemy_is_no_threat`, `talking_makes_noise`.

**Reactions, hostility and thefts (2026-12-22, user report: outpost guards ignored thefts and
attacks on NPCs).** `sim/ai/reactions.rs`: §6.4–§6.6 with the whole §6.5.1 table (steps 5–7
with the event combat behaviours of `CombatAction`, `event-actions.md` §10.3), the criminal and "acting offensively"
marks, double damage against an attacker already targeted (and its hold fire dropped), the
security definition of §6.9 (the cause of the report), witnesses that can see the attacker,
non-security witnesses calling every security officer of their team (§6.7 trigger rule),
connected submarines through docking. `sim/ai/conduct.rs`: criminal/offensive marks, hostile
team lists, ceasefire (also hides faction hostility), `TryMarkTeamAsHostile` (§6.8; no pets,
the crew-hostile announcement event is a hook). Deaths: `reactions::deaths` reads the health
cause of death's killer. `sim/ai/theft.rs`: §6.7 item theft with cameras, witnesses, the
fire/leak/handcuff exceptions, the first witness's `dialogstealwarning`, the arrest with its
abort condition (thief no longer carries illegitimate items) and the fetch-back get-item
(base priority 10), "call the others", the mule rule; the inventory reports each take with
its user (`InventoryEvent::Taken`); the campaign hands over the illegitimate items and the
player-outpost flag at round start and applies the stealing loss of a noticed theft
(`abyssal-world` `campaign/round_state.rs`). Tests: `tests/outpost_npcs.rs`
(`shooting_an_npc_brings_the_guard`, `a_minor_attack_gets_the_attacker_arrested`,
`small_and_accidental_hits_are_tolerated`, `a_killed_npc_marks_the_killers_team_hostile`,
`a_theft_in_view_is_noticed_and_answered`, `an_unseen_theft_is_not_noticed`,
`taking_a_legitimate_item_is_fine`, `crew_and_outpost_npcs_do_not_fight`), unit tests
`combat_mode_table`, `combat_mode_marks`; install `abyssal-world/tests/
outpost_reactions_install.rs`. Pat-downs are in `objectives/watch.rs`; structure damage (§6.7) in
`sim/ai/vandalism.rs` since 2026-12-22 (`damaging_the_outpost_brings_the_guard`), with the announcement of an
outpost that turns on the crew (event tag `crewhostileannouncement`, once per round). Not yet: alien infection,
the criminal mark "on deselection" (marked when a friendly NPC opens
fire instead, `ai-objectives.md` §10.4).

**Outpost NPCs (2026-12-21):** the forced order (§11.1, §11.5 step 1, §11.6 steps 1–2,
§11.9 "Forced order") is `Manager::forced` with `set_forced` / `clear_forced`
(`sim/ai/manager.rs`, `controller::set_forced_order`); outpost NPCs (`sim/npcs.rs`
`OutpostNpc`) get a human AI, their human prefab's idle behaviour and the spawn point's hull
as the stay-in-hull hull; "campaign interaction available" (§11.10) is
`sim::npcs::interaction_available`. Not yet: preferred outpost module types in the idle
weights (§13.3), the friendly-outpost rules of autonomous objectives (§11.3 step 3: `ignore at
outpost` entries are still skipped only by the non-outpost rule), hearing/report range.


Code: `sim/ai/controller.rs` (§3 update steps 1, 3–5, 8, 10–11, 13–19), `brain.rs`
(§2 state, §4.3 cache, §4.4 unsafe/dirty), `hulls.rs` (§4.1 visible hulls with the
duplicate quirk, §4.2 safety, §4.5 connected hulls with the counter quirk, §6.1
friendliness for team/species), `objective.rs` (§9 framework), `objectives/loops.rs`
(§10), `manager.rs` (§11: autonomous objectives from `Jobs.xml`, delayed adds,
update with the removal-skip quirk, sort with the runtime's sort reproduced up to 16
elements, current selection, wait timer, controller reset, set order with
affirmative/negative reply, self-dismissal; §12.4 order → objective), `objectives/
idle.rs` (§13 without chairs and cleanup), `safety.rs` (§14: priority,
accumulation, the in-room escape and, with the Abyssal setting, the best-hull search with
the path rules and the go-to; setting off = the as-written zero for crew bots), `goto.rs` (§15; gear: see below). Reports (§5.1–§5.3: fire,
leaks, broken devices, intruders, the one-bot-per-call hand-off, crew-wide active
orders with the report line) and player reports (§5.4). Crew integration
(`sim/crew/mod.rs` AI hooks): orders, control switch reset, report feed,
quick-assignment priority key, self-dismissal. Lines go out as `AiLine`s and the
client speaks them (`view/crew.rs`). The crew list shows the objective icon
(`<identifier>ObjectiveIcon` style or the order symbol, `crewlistobjectivetooltip`)
and the order highlight.

**Done 2026-12-21** (`view/crew.rs` `objective_keys` with test `keys_keep_spaces`; `controller::ai_movement`); the bot lines fill `[roomname]` from the line's hull (else the speaker's) and `[name]` from the target (`fill_line`, test `roomname_and_name_are_filled`). Was required:
- Objective icon and tooltip: build the style name and text key from the identifier
  **with its spaces** (`find safety` → `find safetyobjectiveicon`,
  `objective.find safety`), compared case-insensitively. Only idle and combat then find
  an icon; find safety and the other multi-word objectives show none (§20.1, §23 item 31).
  Removing the spaces would show an icon the original never shows.
- Movement (§8 step 2): apply the full movement limits to the steering (multiply by the
  current speed, then clamp), not a length clamp alone (`ai-pathfinding.md` §6.2,
  `animation.md` §4.1).

Not yet: §7.4 step 3 (diving gear and taking it off: see below), crouching rays
(§8.1), mental state, chatter, ship command
(§17), the forced order, saves (§20.2), the steering buffer, outposts and teams of
NPCs. Deviation (§15.2 step 12, §15.3): "inside the target hull with a finished path"
counts only after the go-to has path-seeked itself (since its creation or last reset).
The steering path outlives objectives; without this a new go-to "arrived" on the previous
objective's finished path without planning, and an item go-to whose item was out of reach
from there stood still forever (install test `reported_junction_box_is_repaired_to_full`
failed this way). Go-to close enough for item targets follows §15.1 (interact distance +
half the larger side, at least the minimum: operate 50, get item 100); distances can be
measured from the aim source (used by fix leak, `ai-objectives.md` §2.2).

Play-testing fixes (2026-12-21, from the user's runs with the per-second bot trace
`RUST_LOG=info,ai_trace=debug`): finished steering of idle (§13.2 steps 9 and 12) and the
go-to's "inside the target hull" (§15.2 step 12, §15.3) no longer require a clean path and
the latter applies only to hull targets (a bot kept turning at a hull centre while a
re-plan was pending); spacing between standing idle bots (§13.5 steps 2–3); the climbing
close-enough rules (hatch, static item) of §15.3; the Abyssal best-hull setting (§14.4).
The Abyssal gear-return setting (§7.4). Install tests: `bot_returns_a_suit_to_its_locker`,
`bot_leaves_a_flooded_ballast_tank`, `reactor_operator_repairs_when_also_ordered_to`,
`a_seen_broken_device_is_reported_and_repaired`.

Idle fix (2026-12-21): the §13.2 step 9 "low" rule now applies only while the timer exceeds
the margin; before, it raised the timer every tick so idle bots never picked a target hull
(test `idle_low_rule_never_holds_a_due_timer`, install `active_idle_bot_visits_several_hulls`).
The viewer seeds the unsynced stream from the clock; `play --seed <n>` reproduces a run.

Spec review 2026-12-21 (JB 367 at 0 % after 30 min): the report rules are the original's
(§5.6); no rule change. **To check in the code** (not a spec change): in that run door 265
never opened. Settled 2026-12-21: the sensor → OR 389 chain only closes door 265 (OR 389
is saved with `Output=""`, so it sends nothing while someone is detected and `"0"` after
4 s without detection; §5.6). The door opens only when a character uses it, so a run in
which no bot's path went through door 265 legitimately leaves JB 367 unreported. Code: the
gate must keep sending nothing for an empty chosen output (`signal-components.md` §1.3,
§2); no change is needed for this case.

Spec review 2026-12-21 (Humpback seed 7: unsafe-hull deadlock, oxygen generator, diving
gear). Checked against the reference.

1. **Stale unsafe hulls.** The original has no other refresh: no periodic sub-wide pass, no
   decay, no suit exception in idle (§4.4, §4.7). An idle-only crew stuck between 569 and
   571 with every other hull stale is the original's behaviour; so are the unrepaired
   junction boxes in unseen rooms (§5.6). One code difference: `controller::react` copies
   the seeing bot's verdict to the other bots with `set_unsafe`. **Required change:** for
   each crew bot (bots only: active, not incapacitated, same team, human AI; the seeing
   bot included) call that bot's own `brain.refresh(h)`. It then uses its own flags,
   cache and dirty set, at the seeing bot's report time.
2. **Worn oxygen generator.** No missing rule. Reportable only from a visible hull and
   below 40 % (output then 16 %), and hull 572 sits behind closed button door 263 (§5.6).
   Nobody reporting it before oxygen gets low is plausible in the original.
3. **Reduced diving gear** (`safety.rs` `needs_gear` + get item `deepdiving` with `wear`).
   Thresholds match §7.1: oxygen < 31 % (strict), water > 60 %, water > 10 % in a wet
   room, water > 90 %, lethal pressure > 0. **Required changes**, in order of effect:
   - Gear kind (§7.1, §14.3 step 2): ask for a **suit** only when §7.1 says *needs suit*
     (no hull, lethal pressure, a gap to outside, or the current order operates an item in
     this hull; each only under the step-1 conditions and when not immune to pressure).
     Low oxygen, water > 60 % and the wet-room case ask for a **mask** (`lightdiving`); a
     suit the bot already has satisfies a mask request (`ai-objectives.md` §12). Today
     every case fetches a suit.
   - "Gaps to outside" (§7.1: depth-5 connected hulls, a non-room-to-room gap with
     openness > 0.55) is missing from `needs_gear`.
   - "Has the gear" (§7.2): today `has_diving_suit` = any worn `deepdiving` item. It must be
     a worn suit with an oxygen source above the minimum oxygen (10 % in the own sub, §7.2),
     suitable for the depth (pressure protection ≥ depth + 500), or, for a mask request, a
     worn mask with a tank. Only the first matching item is examined.
   - Split `brain.protected` in two: *ignore oxygen* = diving gear (suit **or** mask) with
     an oxygen source (§4.3); *protected from pressure* = immune or a suit good for the
     depth (§4.2 steps 1, 3). Today one flag drives both, and a suit with an empty tank
     ignores oxygen.
   - Find safety priority (§14.2 inside steps 1–2): 100 when suffocating in a suit, or when
     the hull needs more gear than worn (0 after a failed suit search for the depth while
     some suit is worn); at least 89 while the gear search runs. Today only the
     accumulation drives it, so a wet room at 10–60 % water (safety > 40) never
     fetches a mask.
   - Act gate (§14.3 step 2): skip the gear step under unprotected lethal pressure unless
     suffocating in a suit or no safe hull was found; suffocating in a suit alone needs
     equipment. On failure: up to 2 retries with a 5 s timer, flipping suit ↔ mask; abandon
     → hull search within 1 s and remember the failure.
   - Left out of `ai-objectives.md` §12: the oxygen-tank step (contain `oxygensource` into
     the suit's oxygen slot at 10 %, retry with any condition and remove-existing), suit
     item priority (1000 / 0 / 1), the depth-failure memory, moving worn masks after
     getting a suit, stealing when the hull needs gear, the dialog lines
     (`DialogGetDivingGear`, `dialogswappingoxygentank`, `dialoglastoxygentank`,
     `DialogGetOxygenTank`, `DialogOutOfOxygenTanks`, `DialogLowOnOxygenTanks`,
     `dialogcantfindtoxygen`).
   - Elsewhere: taking gear off (§7.4: kept while hull oxygen < 40 %, in a wet room, in
     water, climbing, etc.; a suit removed when suffocating in it), and go-to fetching gear
     for a path that needs it (§15.2 step 9). Without §7.4 a bot
     keeps its suit forever.

Attack reactions (2026-12-21, `sim/ai/reactions.rs`): §6.4 accumulation (active pool
answered every 1 s, incapacitated pool at once above 0.01, players at once, heal memory with
the −5 decay), §6.5 responses (thresholds 5/20 and 10/40, accidental bot hits → retreat,
the friendly-attack lines with 0.5 s delay and 10 s gap, reaction-time delay only when
real > 1), §6.5.1 mode table (rules 1–4 and 8; no events, instigators, friendly NPCs),
§6.6 informing others (witnesses by visible hulls, the stop-at-first-in-combat quirk,
non-witnesses ignore defensive/retreat, U(2, 3) delay), §6.3 adding combat (offensive kept,
300 px similar target), §5.1 step 1 immediate combat against spotted intruders, §3 steps
1–2 (freeze on an attack while incapacitated, unfreeze). Combat now has the 10 s cool-down
(§10.4) and a defensive mode (keep away, shoot when close). The attack code feeds
`HumanAttacked` through `ai::enemy::report_attack`. Not modelled: CPR exemption, karma
afflictions, criminals, security triggers, spotting enemies outside (§6.2 needs a level).
Tests: unit `attack_thresholds`, `combat_mode_table`, `heal_memory`; install
`player_hit_makes_bot_retreat_and_complain`, `welder_touch_gets_no_reaction`,
`monster_attack_makes_bots_react`.

Hull safety and diving gear (2026-12-21, review items 1 and 3 above done):
- **Per-bot hull safety** (§4.4, §5.4): `controller::propagate`. The seeing bot refreshes its
  visible hulls; then every other crew bot (active, not incapacitated, same team,
  AI-controlled) refreshes each of them with its own flags, 0.5 s cache, dirty set and
  position. Nothing is copied (`set_unsafe` is no longer called by propagation). Player
  reports propagate the reported hull the same way. Test `hull_safety_is_per_bot` (unit),
  `suited_and_unsuited_bots_judge_low_oxygen_differently` (install).
- **Gear rules** (§7.1–§7.2): `sim/ai/gear.rs`. Suit only under the step-1 conditions (no
  hull, lethal pressure, gaps to outside, or an order operating an item in the hull);
  oxygen < 31 %, water > 60 % and the wet-room case ask for a mask. Gaps to outside: the
  depth-5 connected set (closed gaps skipped), a non-room-to-room gap open > 0.55. Has-gear:
  only the first equipped (and, for suits, depth-suitable) item is examined; its tanks are
  those of the slot restricted to `oxygensource` when the container has one, else all, with
  condition % > the minimum. `brain.gear` replaces `brain.protected`: `ignores_oxygen` (suit
  or mask with a tank above 0 %) and `pressure_protected` (immune, health pressure
  protection ≥ depth, or a depth-suitable suit worn). The wearable's pressure protection is
  the largest `PressureProtection` its `OnWearing` effects assign to the character
  (interpretation, see below); depth without a level = 1. Tests `needs_gear_branches`,
  `gaps_to_outside_open_threshold`, `has_gear_first_item_and_tanks`.
- **Find safety** (§14.2–§14.3): priority 100 when suffocating in a suit / drowning without
  gear or when the hull needs more gear than worn (0 after a failed suit search for the
  depth while a suit is worn), ≥ 89 while the gear search runs; the gear step with the
  lethal-pressure gate, suit/mask from §7.1, two retries on the 5 s timer flipping the kind,
  pending reset on completion; the best-hull search runs one candidate per call (the
  shortcut of §14.4 step 2 included) and ends without a hull, which sets "no safe hull
  found". Tests `find_safety_gear_priorities`, `find_safety_retries_and_accumulation`.
- **Go-to step 9** (§15.2): gear for a target outside, an outdoor path, a target hull that
  needs gear, and the follow mimic; the retry once with the other kind; "keeps gear on" when
  the target has no hull. The go-tos of a gear search skip the step (`GearRule::Skip`).
- **Taking gear off** (§7.4 steps 1–2, §7.5): `sim/ai/unequip.rs`, in the react cycle. Keep
  reasons, the wait-order and suffocation rules, the idle and tree walks (go-to needing gear
  on its path, mimic), dropping at priority ≥ 50, stowing in the best reachable container
  (scores of §7.5) through a move-item subobjective at the front of the current objective,
  masks first to a free slot, re-equipping what the gear pushed out of its slots. Test
  `unequip_decisions`; install `low_oxygen_brings_masks_and_safe_air_removes_them`,
  `flooding_to_outside_brings_suits`.
- Install tests changed: `humpback_thirty_minutes_maintained` asserts the reactor kept on and
  fuelled, reported items leaving the reports at full condition and no diving-gear search
  running ≥ 120 s; it no longer asserts junction boxes above 40 %.
  `door_265_opens_and_jb_367_is_reported` asserts that the sensor chain does **not** open
  door 265; the door is opened by a character use, then JB 367 is reported.

Not implemented: §7.4 step 3 (other held items), shuttles and
non-friendly subs among the keep-on reasons, incremental container
search (one call). The depth-failure memory is a flag on the controller, never cleared (no
levels yet).

Spec questions found while implementing (decide or confirm):
1. "The wearable's pressure protection" (§7.2, `ai-objectives.md` §12) is not defined in
   terms of data; Abyssal reads the `PressureProtection` value of the wearable's
   `OnWearing` character effects.
2. "Suffocating in a suit" differs: §7.4 requires carrying no oxygen source ≥ 1 %, §14.2
   rule 1 does not. Both are implemented as written, so a suited bot with a full tank that
   is low on oxygen gets find safety 100 but does not take the suit off.
3. §14.2 "at least 89 while its own diving-gear subobjective is running (… priority > 0)":
   subobjective priorities are not computed by the framework; the floor applies while the
   search exists and can complete.
4. §7.2 minimum oxygen: whether "already in the inventory" looks into containers (the
   suit's own tank) is not stated; Abyssal searches recursively.
5. `ai-objectives.md` §12 tank counts ("at 0", "below 10 in the main sub"): which tanks
   count is not stated; Abyssal counts oxygen sources in the bot's sub above the search
   minimum.

Finding for other specs (not AI): a worn diving suit or mask with a full tank gives no
oxygen. On Humpback, with suit 1138 (tank inside) equipped on a bot in a full-oxygen hull,
the character's oxygen available falls by 50/s to 0 and the tank keeps 100 % condition: the
`Containable` `OnWearing` effects of `divinggear.xml` (OxygenAvailable +1000, tank −0.3/s)
do not take effect while "use hull oxygen" is switched off. Bots in masks therefore pass out
in low-oxygen hulls (seen in the 30-minute run at about 1500 s), and suited bots read "low on
oxygen". Belongs to `status-effects.md` / `item-containers.md` / `character-health.md` §9.1.

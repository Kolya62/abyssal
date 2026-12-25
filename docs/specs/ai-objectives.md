# AI task objectives (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: the concrete **task objectives** of human bots that a "test sub" round needs: fix
leaks, extinguish fires, repair items, operate items (with what every operable component
does when a bot operates it: reactor, navigation terminal and sonar, turrets, batteries,
pumps, repair tools), pump water, charge batteries, rescue and treatment, fight intruders,
combat, get item(s), find diving gear, contain item, prepare, inspect noises, escape
handcuffs, and cleanup / load items at hook level. For each objective: how targets are
collected, the priority formula with its constants, the sub-objectives it creates, when it
completes or is abandoned, and the world actions it performs (interaction, item use,
repair, treatment). The objective **framework** (objective manager, objective base and loop
base, the priority scale, orders, idle, find safety, go-to, hull safety, reports, item
handling helpers, chatter) belongs to `ai-human.md`; this file only names the framework
facts it relies on (§1.2) and describes what each objective adds. Path finding and
steering belong to `ai-pathfinding.md`. `AIObjectiveDecontainItem` does not exist in this version.

Related specs (read for the parts referenced here): `ai-human.md` (framework, reports,
orders, idle, find safety, go-to, take/unequip helpers), `ai-core.md` (controller update,
inputs, AI targets), `ai-pathfinding.md` (paths, end-node filters, steering),
`game-loop.md` (§4.2 per-character update: control before the AI decision),
`interaction.md` (§3.4 reach, §10 item use each tick), `inventory.md` (put/equip rules),
`item-containers.md` (containment rules), `repair.md` (§7 repair, §12 bot hook,
§15.3 pump example), `wall-damage.md` (§3 sections, §4.5 repair-tool row, §5 `SetDamage`,
§6 breach gaps, §14.1 Humpback shell wall), `hull-water.md` (gaps, open amount, linked
hulls), `fire.md` (§1.1 constants, §6 extinguishing), `reactor.md` (§11 AI queries),
`engine-steering.md` (autopilot, maintain position), `sonar.md` (AI report), `turrets.md`
(§4, §7, §12), `pumps-vents-oxygen.md` (pump flow, lock timers), `power.md` (batteries),
`handheld-weapons.md` (ranged and melee use, reload), `projectiles.md`,
`character-health.md` (§8 bleeding, §15.3 suitable treatments), `medical-treatment.md`
(§2 applying a treatment), `cpr-and-dragging.md` (§2 holding, §4 CPR),
`afflictions.md` (§8 treatments, thresholds), `status-effects.md` (OnUse / OnSuccess /
OnFailure / OnTreatment), `character-info.md` (§4.5 skill check, §4.6 skill gain, §16.1
Humpback test crew), `random.md` (streams), `submarine-format.md` (item and wall data).

Path abbreviations as in `game-loop.md`: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

Reference source (paths relative to the reference repo root):

- `S/Characters/AI/Objectives/AIObjectiveFixLeaks.cs`, `AIObjectiveFixLeak.cs` (§2)
- `S/Characters/AI/Objectives/AIObjectiveExtinguishFires.cs`, `AIObjectiveExtinguishFire.cs` (§3)
- `S/Characters/AI/Objectives/AIObjectiveRepairItems.cs`, `AIObjectiveRepairItem.cs` (§4)
- `S/Characters/AI/Objectives/AIObjectiveOperateItem.cs` (§5)
- `S/Characters/AI/Objectives/AIObjectiveGardening.cs`, `AIObjectiveGardeningSpecificPlant.cs`,
  `S/Items/Components/Holdable/RepairTool.cs` (§17.8)
- `S/Items/Components/ItemComponent.cs` (`CrewAIOperate` default, `AIOperateRemotely`,
  `AIOperateAllowedOutside`, `AIContainItems`, `AIUpdateInterval`, `DegreeOfSuccess`,
  `IsEmpty`, `HasAccess`)
- `S/Items/Components/Machines/ReactorBase.cs` (§5.3), `Steering.cs` (§5.4), `Sonar.cs`
  (§5.4), `Pump.cs` (§5.7), `S/Items/Components/Turret.cs` (§5.5),
  `S/Items/Components/Power/PowerContainer.cs` (§5.6),
  `S/Items/Components/Holdable/RepairTool.cs` (§5.8, reach, use)
- `S/Characters/AI/Objectives/AIObjectivePumpWater.cs` (§6), `AIObjectiveChargeBatteries.cs` (§7)
- `S/Characters/AI/Objectives/AIObjectiveRescueAll.cs`, `AIObjectiveRescue.cs` (§8)
- `S/Characters/AI/Objectives/AIObjectiveFightIntruders.cs` (§9), `AIObjectiveCombat.cs` (§10)
- `S/Characters/AI/Objectives/AIObjectiveGetItem.cs`, `AIObjectiveGetItems.cs` (§11)
- `S/Characters/AI/Objectives/AIObjectiveFindDivingGear.cs` (§12),
  `AIObjectiveContainItem.cs` (§13), `AIObjectivePrepare.cs` (§14),
  `AIObjectiveInspectNoises.cs` (§15), `AIObjectiveEscapeHandcuffs.cs` (§16),
  `AIObjectiveCleanupItems.cs`, `AIObjectiveCleanupItem.cs`, `AIObjectiveLoadItems.cs`,
  `AIObjectiveLoadItem.cs` (§17, hooks)
- `S/Characters/AI/Objectives/AIObjective.cs`, `AIObjectiveLoop.cs`,
  `AIObjectiveManager.cs` (`CreateObjective` order mapping, priority constants,
  `GetOrderPriority`), `AIObjectiveGoTo.cs` (close-enough defaults, default priority),
  `AIObjectiveIdle.cs` (idle priority) — framework facts only (§1.2)
- `S/Characters/AI/HumanAIController.cs` (`ReportProblems`, `AddTargets`, `RemoveTargets`,
  `AddCombatObjective`, `AimSpeed`, `AimAccuracy`, `FindWeaponsRange`, `IsActive`,
  input clearing) — hooks
- `S/Characters/Character.cs` (`SetInput`, `ClearInputs`, `IsItemTakenBySomeoneElse`,
  `CanSpawnMissingItems`, `Bleeding`), `S/Items/Item.cs` (`Use`, `ApplyTreatment`,
  `IgnoreByAI`, `HasAccess`), `S/Items/ItemPrefab.cs` (`BotPriority`,
  `PreferredContainer` defaults), `S/Characters/Health/CharacterHealth.cs`
  (`GetSuitableTreatments`, `GetPredictedStrength`, `SortAfflictionsBySeverity`),
  `S/Map/FireSource.cs` (`IsInDamageRange`, position), `S/Map/Gap.cs` (`Size`),
  `S/Characters/Animation/AnimController.cs` (`ArmLength`), `S/Tags.cs` (tag values),
  `S/Characters/Jobs/JobPrefab.cs` (`ItemRepairPriorities`),
  `S/GameSession/AutoItemPlacer.cs` (where vanilla tools spawn: `initial-supplies.md`)

Install data (read only, quoted values only): `Content/Jobs.xml` (autonomous objectives,
`ItemRepairPriorities`, job items and skills), `Content/Orders.xml`, `Content/Items/Tools/tools.xml`
(welding tool, fuel tank, extinguisher), `Content/Items/Weapons/weapons.xml`,
`Content/Items/Jobgear/Security/securityofficer_gear.xml`, `Content/Items/Medical/medical.xml`
(bandage), `Content/Items/Pump/pump.xml`, `Content/Afflictions.xml` (bleeding),
`Content/Characters/Crawler/Crawler.xml`, `Content/Characters/Human/Ragdolls/*.xml`
(arm joints), `Content/Submarines/Humpback.sub` (hulls, walls, containers, machines).

## 1. Conventions and shared rules

### 1.1 Units and notation

Positions are world pixels unless stated (`hull-water.md` §1); y grows upwards. `dt` is the
tick length (1/60 s). "Priority" is the objective priority on the 0–100 scale of
`ai-human.md`: idle 1, run threshold 50, lowest order 60, highest order 70, emergency 90,
maximum 100. `lerp(a, b, t)` is linear, `invlerp(a, b, x)` = (x − a)/(b − a) clamped to
[0, 1] (the reference helper clamps). `PM` is the objective's priority modifier (from the
job's `<AutonomousObjectives>` or the order, §18). `dev` is the objective's cumulated
devotion (0…10, `ai-human.md`): it grows 5/s while the objective (or the first
sub-objective of the current objective) is the current one, is reset to 0 on
deselection and reset, and is not accumulated for orders.

**Skill identifiers** read here (`character-info.md` §4.5, effective levels): `mechanical`,
`electrical`, `medical`, `weapons`, `helm`.

### 1.2 Framework facts used here (owned by `ai-human.md` §5, §9–§11, §13, §15)

Only stated so that the formulas below can be followed; `ai-human.md` is normative.

- **Loop objectives** (fix leaks, extinguish fires, repair items, pump water, charge
  batteries, rescue all, fight intruders, cleanup, load items) keep a target set, one
  child objective per target, an ignore list and a reported-target set. Every
  `T_upd = 1 / clamp(PM × U(0.75, 1.25), 0.1, 1) × M` seconds (`M` = the objective's
  target-update multiplier, 1 unless stated; `U` = unsynced `Rand.Range`, `random.md`) the
  targets are rebuilt from the objective's candidate list in list order: a candidate is
  kept when (a) it was **reported** (unless the objective does not require reports, or it
  is one of the bot's orders), (b) it is **valid** (objective rule), and (c) it is not in
  the ignore list. Children are created for new targets; a child that completes removes
  its target from every crew bot's reported set; a child that is abandoned puts its target
  on the ignore list and makes the next target update happen within 0.1 s. Roughly every
  second (`U(0.9, 1.1)`, never later than the next target update) children whose target is
  no longer a target are dropped. An objective with an ignore-list clear interval > 0
  resets itself (dropping children and the ignore list) each time that interval elapses.
- **Loop priority**: with target value `v` (objective rule; for "inverse" loops 100 − v);
  if the first child's cached priority is higher, `v` := that priority; `v < 1` →
  priority 0; an order → the order priority (60…69 by its rank, 70 when forced; for
  cleanup and load items `v` itself); otherwise
  `lerp(0, 59, clamp((dev + v × PM) / 100, 0, 1))` (rescue all may reach 90 when the bot
  itself is a target, §8.1).
- **Disallowed** context: an objective is allowed only when its hand requirement holds
  (both hands: not handcuffed and both hands present; one hand: not both hands disabled;
  ignored for characters that never had hands) and its sub context holds (outside any
  sub only if "allowed outside"; any sub if "allowed in any sub"; friendly-NPC subs if
  "allowed in friendly subs"; otherwise only subs of the bot's team or original team;
  the outpost-ignore rule first). A disallowed objective gets priority 0 and, unless it
  is a loop, is abandoned.
- **Sub-objective plumbing**: a child added "if missing" is created once and forgotten
  when it leaves the child list (completed or impossible); non-concurrent objectives act
  only when they have no children, concurrent ones (marked **concurrent** below) act every
  tick after their children; a non-concurrent objective's own completion test is also
  skipped while it has children. Every tick, before acting, each child's state is
  checked: completed children are removed; a child that was abandoned is removed and, by
  default, its parent is abandoned too (or reset, when the parent is itself one of the
  bot's orders). Loops, get item, go-to, combat and find diving gear opt out of that
  default. An abandon callback that already removed the child (the retry cases
  below) prevents the parent's abandonment.
- **Go-to** (`ai-pathfinding.md`, `ai-human.md`): default close-enough distance = for an
  item target `max(minimum, interact distance + max(rect w, rect h)/2)`, for a character
  target `max(minimum, 100)` when no minimum is given (else at least 50), otherwise the
  given minimum; a non-order go-to has priority 10.
- **Idle** has priority 1; an objective must beat it to run.
- **Reports**: every 1 s each bot in a hull of its own (or friendly) sub reports the
  problems it sees in its visible hulls (intruders, fires, leaks, injured characters,
  repairable items below **half** their repair threshold) to the crew; the report adds
  the target to **one** crew bot per call (the first, in character-list order, whose
  objective accepts it and did not already have it), so a problem spreads to one more bot
  per reporter per second (quirk; `ai-human.md` §5.3). Player report orders reach the
  crew directly (`ai-human.md` §5.4).
- **Order priority** query (`ai-human.md` §11.9) returns 70 for an objective that is not
  one of the bot's current orders (used by prepare, §14).
- Go-to stopping points also depend on the steering's walking reach
  (`ai-pathfinding.md`), so "close enough" positions below are approximate.

### 1.3 Shared helper rules

- **Distance factor** `DF(self, target, atMax, vMul = 3, maxDist = 10000, atMin = 1)`:
  `dy = |Δy|`, counted as `dy × vMul` only if `dy > 100` (else 0); `d = |Δx| + dy`;
  result `lerp(atMin, atMax, invlerp(0, maxDist, d))` clamped between the two ends.
- **Enemy in hull**: "a hull has an enemy" = some character in that hull is not friendly
  to the bot (`ai-human.md`) and is active (enabled and not unconscious). Many objectives
  refuse targets in such hulls.
- **Ignored by AI**: an item is ignored when it has the tag `ignorebyai`, or it was
  ordered to be ignored (`OrderedToBeIgnored`, saved) and the bot is on the player team.
  Wall sections have the same "ordered to be ignored" flag (`wall-damage.md` §3.3).
- **Degree of success** of an item component for a character (`DS`): 1 with no required
  skills; else `((mean over required skills of (level − required level)) + 100) / 200`,
  unclamped (`character-info.md` §4.5 for the level). Repairables use their own degree of
  success (`repair.md` §7.2).
- **Bot tool use has two paths.** Each human bot's AI update starts by clearing all its
  inputs (`ai-core.md`); objectives then set inputs (aim, shoot, use) as "held". The
  character's **control** step runs before the AI decision in the next tick
  (`game-loop.md` §4.2) and performs the normal held-item use from those inputs
  (`interaction.md` §10.1). Objectives that hold the shoot input **and** call a
  component's use directly (repair-tool leak welding §5.8, extinguishing §3.3) therefore
  use the tool **twice per tick** in steady state (repairing an item with a tool, §4.2,
  sets no shoot input and uses it once): once through the item (contained-item
  requirement checked, success effects applied: fuel and extinguisher condition are
  consumed) and once directly on the component (no contained-item check; on success no
  `OnUse` effects, on failure the component applies `OnFailure` and `OnUse` itself).
  Reproduce both.
- **Speech** lines are named by their text identifier; they are hooks to the chatter
  system (`ai-human.md`). A line with a "minimum interval" is not repeated by the same
  character within that time.

### 1.4 Tags and identifiers used

`weldingequipment` (welding tools), `weldingfuel` (welding fuel tanks), `fireextinguisher`,
`oxygensource`, `lightdiving` (masks), `deepdiving` (suits), `weapon`, `stunner`,
`mobilebattery`, `handlocker` (handcuffs), `reactorfuel`, `ballast`, `turretammosource`,
`donttakeitems`, `donttakeitemsunlessemergency`, `ignorebyai`, `provocativetohumanai`,
`allowcleanup`, `mobileradio`, `diving`. Item tags and identifiers match case-insensitively
(`xml-reading.md`).

## 2. Fix leaks

### 2.1 `AIObjectiveFixLeaks` (loop over gaps)

- Flags: forced run, keeps diving gear on, allowed in friendly subs, both hands required,
  requires reports. Created by the `fixleaks` order (optional prioritised hull = the
  order's target hull) and by autonomous objectives (§18).
- **Candidates**: the global gap list (`hull-water.md` §4), in list order.
- **Valid target** (gap `g`):
  1. `g` has a connected wall (a breach gap, `wall-damage.md` §6) and the wall section that
     owns `g` is not ordered to be ignored (player-team bots), and the wall's max health
     > 0;
  2. `g` is not a door gap, `g.open > 0`, and at least one linked entity exists;
  3. `g` and the bot are both in a submarine; `g`'s submarine belongs to the bot's team or
     original team (friendly-NPC subs and outposts are **not** valid here even though the
     objective is allowed there); and `g` is on the bot's submarine or one connected to it
     (docking, any sub type).
- **Leak severity** `S(g)`: `size factor = lerp(1, 10, invlerp(0, 200, g.size))` where
  `g.size` = the gap rect **height** for a horizontal gap, **width** for a vertical one
  (`hull-water.md` §4.1); `s = size factor × g.open`; room-to-room gaps → `min(s, 100)`;
  gaps to the outside → `clamp(10 s, 10, 100)` (an outside leak is never below 10).
- **Target value** (`n` = number of targets, `f` = number of **other** crew bots whose
  current objective is fix leaks and that are in the same submarine as this bot; "crew
  bots" = active, conscious bots of the same team with a human controller):
  - `n = 0` → 0.
  - Order: `ΣS × r`, `r = n / f` when `f > 0`, else 1.
  - Otherwise, `k` = number of outside leaks among the targets; `r = 1` when `k = 0`,
    else `k / f` when `f > 0`, else 1. If `f > 0` and (`r ≤ 1` or `f > 5` or
    `f / (all crew bots) > 0.75`) → 0 (fixer quota reached). Else `ΣS × r`.
- **Children**: one fix-leak objective (§2.2) per target, with the loop's `PM` and
  "is priority" = the gap's flow target hull equals the prioritised hull.
- On completion of a child: the gap is removed from every crew bot's reported set.
- No ignore-list clear interval: abandoned leaks stay ignored until the objective is
  reset (e.g. when it becomes the current objective again).

### 2.2 `AIObjectiveFixLeak` (one gap)

- Flags: forced run, keeps diving gear on, allowed in any sub, both hands required.
- **Completed** when the gap's open amount ≤ 0 or the gap was removed. As a non-concurrent
  objective this check is skipped while it has a child (§1.2), so in practice completion
  comes through the operate child (§2.3).
- **Priority** (if allowed):
  1. For every other active non-player bot of the same team: if its first active
     fix-leak objective targets this gap → priority 0 (that leak is taken); else if it
     targets a gap with the same flow target hull → cooperation multiplier `c = 0.1` and
     the scan **stops** (a later bot on exactly this gap is then not seen); else `c = 1`.
     Bots are scanned in character-list order.
  2. `max = 60 − (1 if is priority, else 2)`.
  3. If the operate child exists and this objective is the current child of the bot's
     active fix-leaks loop → priority = `max` (keep welding).
  4. Else: `dx`, `dy` = |bot − gap| per axis; distance factor `D = 1` if is priority or
     (`dx < 200` and `dy < 100`), else `lerp(1, 0.1, invlerp(0, 3000, dx + 3 dy))`; `D ×= 2`
     if one of the gap's linked hulls is the bot's current hull; severity
     `sev = 1` if is priority else `S(g)/100`; priority =
     `lerp(0, max, clamp(dev/100 + sev × D × PM × c, 0, 1))`.
- **Act** (each tick, in this order; returns early where a step adds a child):
  1. **Tool**: find in the bot's inventory (recursive) an item tagged `weldingequipment`.
     None → add (once) a get-item child (§11) for `weldingequipment`, equip, spawning
     allowed only if the bot may spawn missing items (not on the player team and not in a
     player-team outpost); when that child is abandoned: a player-team bot whose current
     order is fix leaks says `dialogcannotfindweldingequipment` (10 s), then this
     objective is abandoned. Return.
  2. The tool must have a repair-tool component (else abandon), and an own inventory if
     its repair tool requires contained items (else abandon).
  3. **Fuel**: if the tool has an inventory and none of its items is tagged `weldingfuel`
     with condition > 0 → add (once) a contain-item child (§13) for `weldingfuel` into the
     tool's container, "remove existing" on, spawning as in step 1. On completion or
     abandonment, if the bot is in the main sub: count main-sub items tagged `weldingfuel`
     with condition > 1 → 0: `DialogOutOfWeldingFuel`, < 4: `DialogLowOnWeldingFuel`
     (30 s). Abandonment also abandons this objective. Return. (Note: only `weldingfuel`
     counts; an oxygen tank in a welder, accepted by the tool's container, is treated as
     no fuel and is removed by the refuel.)
  4. If any child exists → return.
  5. `toLeak` = gap world position − the bot's **aim source** position (`ai-core.md`;
     the shoulder). If the bot is a humanoid not in water and `|toLeak.x| < 100` and
     `−150 < toLeak.y < 0` → crouch.
  6. `reach` = the tool's reach (§5.8). If `|toLeak| < reach` → add (once) an
     operate-item child (§5) for the repair tool with operate target = the gap,
     "require equip", and an end-node filter that accepts every node. Child abandoned →
     abandon. Child completed → completed if the gap is now fixed (open ≤ 0 or removed),
     else abandoned (treated as out of reach).
  7. Else add (once) a go-to child towards the gap with: distance measured from the aim
     source, close enough = `reach`, cannot-reach line `DialogCannotReachLeak` (only when
     the gap has a flow target hull, and only spoken when is priority and the leak is not
     fixed), end-node filter: the node's hull has the gap among its connected gaps, or the
     node's hull is linked to one of the gap's linked hulls; required condition: the gap
     is in the bot's submarine and one of its linked hulls is the bot's current hull, or
     linked to it, or its approximate distance (`ai-human.md`) from the bot is below
     `reach`. Go-to completed → forgotten. Go-to abandoned → completed if the leak is
     fixed; else abandoned if the gap is farther than `2 × reach` from the aim source;
     else the go-to is forgotten and recreated next tick.
  Deviation from steps 6–7 (2026-12-22, `tasks::ladder_slack`): a climber whose path is finished may be up
  to 10 px beyond `reach`. Standing at the lower end of a ladder its shoulder is ≈ 192 px above a leak
  right below, the reach is 186; by the rule alone it depended on chance movements whether it ever
  began to weld (measured: after 21–76 s, or not within 90 s, depending on the random stream).

### 2.3 What welding does (repair tool, leak target)

The operate child calls the repair tool's crew operation every tick (§5.8). Each weld use
that hits a wall section applies `−structurefixamount × DS` to it (`wall-damage.md` §4.5,
§5); the section's gap is removed once its damage falls below 10 % of the wall's max
health. The operation reports "done" only when the gap is fixed **and every section of
the wall** has damage < 0.1, or after 5 s of in-range welding (time-out), or when the bot
is farther than twice the reach.

**When welding really stops (a race after the gap is removed).** Fix leak's own
completion test (gap removed) is **not** evaluated while its operate child exists: it is
non-concurrent, and the framework runs a parent's completion test only when it has no
subobjectives (`ai-human.md` §9.4). So removing the gap does not stop the weld by
itself. Welding goes on until the first of:

1. **Wall done**: every section of the wall < 0.1 → the operation reports "fixed" (the
   leak-fixed line is spoken, §5.8 step 6), the operate child completes, fix leak has no
   child left, its completion test passes and it completes;
2. **Time-out**: 5 s of in-range welding since the operation started → "done", no line;
   fix leak then completes the same way (the gap is gone);
3. **Loop drop**: the fix-leaks loop refreshes its target list on its own timer
   (`1 / clamp(PM × U(0.75, 1.25), 0.1, 1)` s: 1 s half the time, otherwise up to
   1.33 s at PM 1, `ai-human.md` §10); the removed gap is no longer listed, and the next
   loop **sync** (every `min(U(0.9, 1.1), target timer)` s) removes the fix-leak child
   whose target is not listed → welding stops mid-way, no line.

So after the gap disappears welding continues for 0 to about 2.4 s (usually ≤ 1.33 s),
whatever the phase of the two loop timers is at that moment. In the Humpback example
(§20.1: about 20 damage left at removal, 1.28 per tick) the section reaches < 0.1 in
about 16 ticks (0.26 s), so the bot usually finishes it and speaks the line; only a drop
within those 0.26 s leaves between 0.1 and 20 damage. Slow welders (low skill, failed
rolls) stop part-way more often. Other damaged sections of the same wall are welded only
when the sweeping ray hits them, and only until 2 or 3 ends the operation. An
implementation that refreshes and syncs the loop every tick always stops at the gap
removal (≈ 19 left, no line): that is **not** the original behaviour.

## 3. Extinguish fires

### 3.1 `AIObjectiveExtinguishFires` (loop over hulls)

- Flags: forced run, allowed in any sub, both hands required, requires reports,
  ignore-list clear interval **30 s** (the objective resets itself every 30 s so that
  abandoned fires are reconsidered).
- **Candidates**: the global hull list.
- **Valid target** (hull `h`): `h` has at least one fire (`fire.md`); `h` and the bot are
  in submarines; `h` is on the bot's submarine or one connected to it (any type); `h` has
  no ballast flora, and no living ballast-flora branch of a flora in the bot's submarine is
  in `h`.
- **Fire severity** `F(h) = clamp(Σ fire widths in h / 500, 0, 1)` (real fires only).
- **Target value**: 100 if any target is the bot's current hull or one of its visible
  hulls (`ai-human.md`); otherwise `Σ 100 × F(h)`.
- **Children**: one extinguish-fire objective per hull (§3.2). Completion removes the hull
  from every crew bot's reported set.

### 3.2 `AIObjectiveExtinguishFire` (one hull) — priority

- Flags: forced run, **concurrent**, keeps diving gear on, allowed in any sub, both hands
  required. Completed when the hull has no fires.
- If disallowed → disallowed handling (§1.2).
- Unless the bot has an extinguish-fires **order**: if the hull has an enemy (§1.3) →
  priority 0 and abandon.
- `inRange` = some fire of the hull has the bot inside its character damage box
  (`fire.md` §6.3 form with margin = that fire's damage range `R`: x within
  `[left − R, right + R]`, y within `[top − h, max(hull top, top + flame height)]`, using
  the character's sub-local position).
- `sev = 1` if `inRange`, else `F(h)`.
- Distance factor `D`: 1 if `h` is the bot's current hull; 0.75 if `h` is visible; else
  `DF(selfPos, h world position, atMax 0.1, vMul 3, maxDist 5000)` where — **quirk** —
  `selfPos = (bot world Y, Y of the bot's current hull or of the bot)`: the bot's **Y** is
  used as the x coordinate. Reproduce.
- **Severe distant fires are skipped by the player crew**: if not `inRange`, `sev > 0.75`,
  `D < 0.75`, not ordered, the bot is on the player team, and the hull's room name
  identifier is set and contains none of `reactor`, `engine`, `command` (case-insensitive,
  tested on the raw identifier such as `roomname.engineroom`, not on the localised text)
  → priority 0 and abandon.
- Otherwise priority = `lerp(0, 100, clamp(dev/100 + sev × D × PM, 0, 1))`.

### 3.3 `AIObjectiveExtinguishFire` — act

1. Find in the inventory an item tagged `fireextinguisher`. If none, or its condition ≤ 0,
   or it is not equipped in the hands → add (once) a get-item child (§11): tag
   `fireextinguisher`, equip, stealing allowed, item priority factor 0.1 for items in an
   unsafe hull (`ai-human.md`) else 1. When it is created, a bot on the player team (or a
   player-outpost dweller) without an intact extinguisher in hand says
   `DialogFindExtinguisher` (2 s delay, 30 s). If the bot has an extinguish-fires order,
   abandoning the child makes it say `dialogcannotfindfireextinguisher` (10 s). Then this
   tick ends.
2. The extinguisher's **first** repair-tool component is used (vanilla `extinguisher`: the
   one with `extinguishamount 60`, `range 500`); none → abandon.
3. Take the **first** fire of the hull (fire list order) that is not removed; only one fire
   is handled per tick:
   - If the bot has no current hull → abandon.
   - `xDist = |bot x − fire x|` where the fire position is its **top-left** corner
     (`fire.md` §2); `yDist = 0` if the bot is not climbing and its current hull's world Y
     nearly equals the target hull's world Y, else `|current hull Y − fire top|`;
     `dist = xDist + yDist`.
   - `inRange = dist < range`; `inDamage` = the fire's character damage box contains the
     bot **and** the bot can see the target hull (`ai-core.md` visibility).
   - `moveCloser = !inDamage and (!inRange or cannot see the hull)`;
     `operate = !moveCloser or (dist < 1.2 × range and can see the hull)`.
   - **Operate**: cursor := the fire's top-left corner (sub-local, converted between the
     fire's and the bot's submarine) + a vector of length `|fire − bot| / 2` in the
     direction of the extinguisher body's rotation + `sin(t)/2` rad; if the item requires
     aim: aim held and `t += 10 dt`; shoot held (use held if the item is not shootable);
     then the component's use is called directly (§1.3: with the control-path use from
     the previous tick's held inputs this is **two uses per tick**). If the fire is gone
     from the hull afterwards → `DialogPutOutFire` with the hull's name (10 s). The current
     objective is set to walk for this tick (the bot does not rush at the fire).
   - **Move closer**: add (once) a go-to child towards the fire (target = the fire, whose
     position is its top-left corner) with minimum close-enough `0.8 × range`,
     cannot-reach line `DialogCannotReachFire`, and required condition "can see the
     target hull". Go-to abandoned → this objective abandoned; completed → forgotten.
   - Else, if not operating or `inDamage` → drop the go-to child and reset steering
     (the bot halts at the fire). (When operating while not in the damage box, an
     existing go-to child keeps running concurrently, so the bot keeps walking towards
     the fire until within `0.8 × range` while spraying.)
4. Reset, completion and abandonment reset steering.

Each extinguishing use shrinks every fire whose range box (margin 100) contains a sample
point of the spray ray by `60 × dt` (`fire.md` §6.2); with two uses per tick a bot puts
out 120 px of fire width per second against the fire's growth of 20 px/s. The control
path also applies the extinguisher's `OnUse` condition −2/s and runs its second
repair-tool component (burning removal on characters hit).

## 4. Repair items

### 4.1 `AIObjectiveRepairItems` (loop over items)

- Flags: multiple instances allowed (an order and an autonomous instance coexist: two
  instances are duplicates only if both are orders or both are not), allowed in friendly
  subs, one hand required, requires reports. Created by the orders `repairsystems`,
  `repairmechanical`, `repairelectrical` (relevant skill = the order's appropriate skill,
  prioritised item = the order's target item) and by autonomous objectives (§18).
- Constant: required success factor `0.4`.
- **Candidates**: all items with at least one `Repairable` (global list).
- **Base validity** (`valid(i)`, also used by other objectives): not ignored by AI; can be
  interacted with by the bot (`interaction.md`); not at full condition; item and bot in
  submarines; not claimed by ballast flora (the item is in the claimed set of the flora
  rooted in the item's **current** hull, `ballast-flora.md` §14; a claim by a flora rooted
  elsewhere is not seen); the item's submarine is of the bot's team or
  original team (any sub when "any sub" is requested); on the bot's submarine or a
  connected one (any team, any type); has a repairable.
- **Viable for repair**: `valid(i)`; and if the item is in a hull: the hull has no fire
  and no enemy (§1.3).
- **Valid target**: viable; unless an objective for it already exists or it is the bot's
  selected item: at least one repairable is below its repair threshold (`repair.md` §2.4,
  percentage relative to default max); with a relevant skill: some repairable requires
  that skill; and the item is not "repaired by another" (below).
- **Repaired by another** (for bot `b`, item `i`): any other active character of `b`'s
  team that is a player and is the current fixer of one of `i`'s repairables → yes. For
  another bot `o` whose repair-items objective's first child is a repair-item objective on
  `i`: let `bo` = `b`'s current order is repair items with prioritised item `i`, `oo` = the
  same for `o`: `!bo and oo` → yes; `bo and !oo` → no (ignore `o`); otherwise if `o`'s
  current objective is not repair items → ignore `o`, else yes iff `b`'s best repairable
  degree of success ≤ `o`'s.
- **Item target priority** `P(i, b, req)`: `damage = lerp(1, 0, c/M)` (condition over max
  condition); `succ` = mean over `i`'s repairables of their degree of success for `b`
  (`repair.md` §7.2 base form); `succ < req` → 0; else `100 × clamp(damage × succ, 0, 1)`.
- **Target value**: if the bot's selected item is being repaired by it (selected and the
  bot is a current fixer) and its condition is below 100 % → **100** (finish the job).
  Else `f` = other crew bots whose current objective is repair items (any sub), `n`
  targets: `n = 0` → 0; order → `Σ (100 − condition %)`; otherwise if `f > 0` and
  (`n/f ≤ 1` or `f > 5` or `f / crew bots > 0.75`) → 0; else `Σ P(i, b, 0.4) × r` with
  `r = n/f` if `f > 0` else 1.
- **Children**: one repair-item objective per target (created once per item even with
  several repairables), "is priority" = the item is the prioritised item. Completion
  removes the item from every crew bot's reported set.
- **Reports**: an autonomous instance only considers items in its reported set (§1.2);
  only an instance that is the bot's current order skips that test. Nothing else finds
  unreported items (no inspection behaviour); rooms behind closed doors are covered in
  `ai-human.md` §5.6 (Humpback JB 367 example).

### 4.2 `AIObjectiveRepairItem` (one item)

- Flags: allowed in friendly subs, one hand required; keeps diving gear on only when the
  item is outside any hull.
- Constants: wait before repair `0.5 s`; condition check interval `1 s`.
- **Priority**: disallowed → disallowed handling; ignored by AI → abandon. When abandoned:
  if the bot is repairing the item (selected and current fixer) it stops repairing all of
  the item's repairables; the cached priority is returned. If repaired by another (§4.1)
  → priority 0 and **completed**. If claimed by ballast flora → 0. Else:
  - `D = 1` if is priority or the item is in the bot's current hull, else
    `DF(bot, item, atMax 0.25, vMul 5, maxDist 4000)`;
  - `req = 0` if the bot has a repair-items order, else 0.4;
    `sev = 1` if is priority, else `P(i, b, req) / 100`;
  - `selected` = the bot is repairing it; bonus `90` (= 100 − max devotion 10) when
    selected; `dv = (dev + bonus) / 100`;
  - `max = 60 − (1 if is priority, 2 if selected, else 3)`;
  - weight `w` = the highest `ItemRepairPriorities` value (`Jobs.xml`) among the item
    prefab's tags, 1 if none (vanilla: `reactor` 5, `navterminal` 5, `engine` 4, `pump` 3,
    `junctionbox` 3, `oxygengenerator` 2, `supercapacitor` 2, `door` 0.5, `fabricator` 0.5,
    `medicalfabricator` 0.5);
  - priority `= lerp(0, max, clamp(dv + sev × D × w × PM, 0, 1))`.
- **Completed** when the item is at full condition. A player-team bot (or player-outpost
  dweller) that is still repairing it at that moment says `DialogItemRepaired` (10 s) —
  in practice never, because the repairable deselects the item and stops the fixer in
  the item update that reaches full condition (`repair.md` §7.5), before the bot's next
  check (quirk; reproduce the silence).
- **Act** (non-concurrent; nothing while a child exists):
  1. **Required items**: for each repairable (in order) that the bot does not satisfy
     (`repair.md` §2.2, without messages): for every required item entry of every
     relation type, add a get-item child (§11) for the entry's identifiers, equip, with
     variants allowed as the entry says; if the bot's current order is repair items and it
     is on the player team, abandoning such a child says
     `dialogcannotfindrequireditemtorepair` (10 s). Return after the first unsatisfied
     repairable. (Children are added directly, not "once": duplicates are possible across
     ticks only if the previous ones vanished.)
  2. **Repair tool**: if not yet found, look through every required-item entry of every
     repairable and every item in the bot's inventory; the **last** match that has a
     repair-tool component becomes the tool (welder-repaired items).
  3. **Tool fuel**: if that tool requires contained items: no own inventory → abandon;
     find for each contained requirement (in order) a contained item with condition > 0
     matching it; none for all → drop the go-to child and add (once) a contain-item child
     (§13) for the **last** requirement's identifiers into the tool, "remove existing" on,
     spawning per §2.2 step 1 (completed → forgotten, abandoned → abandon); return.
  4. **In reach** (the bot can interact with the item, `interaction.md` §3.4, linked items
     not counted): `wait += dt`. If climbing and the item is higher than the bot by more
     than its arm length (in pixels), steer up. If `wait < 0.5 s` → return. Face the item.
     Then for the **first** repairable only:
     - if another character is its current fixer: abandon if that fixer is a player or
       has a higher degree of success for it than the bot;
     - if not abandoned and the bot's selected item is not this item: interact with it as
       if pressing the use key, else as if pressing the select key (`interaction.md`);
       success → the bot's selected item := the item, "through the interface" := yes;
       failure → abandon. Then the condition check (below);
     - if abandoned: a player-team bot that was repairing says `DialogCannotRepair` (10 s);
       the bot stops repairing this repairable;
     - else if the bot is not the current fixer → **start repairing** with action Repair
       (`repair.md` §7.2: the success roll happens on every such call, so a failed start
       is retried the next tick);
     - else "through the interface" := yes.
     If not through the interface and a repair tool exists and not abandoned → **operate
     the tool**: cursor := the item position (sub-local); aim held if the tool needs aim;
     if the tool is closer to the item than `range/2` → steer away (half speed), else reset
     steering; if the angle between the tool's forward direction and the item is < 45° →
     call the tool component's use directly (no shoot input: one use per tick).
  5. **Not in reach**: `wait := 0`, drop the refuel child, add (once) a go-to child towards
     the item (cannot-reach line `DialogCannotReachTarget`, spoken only when is priority;
     close enough = the tool's reach when a tool is known); abandoned → abandon (with
     `DialogCannotRepair` if the bot was repairing).
- **Condition check** (every 1 s while the bot works on the item): if the item's condition
  is lower than at the previous check → abandon (it deteriorates faster than the bot
  repairs); else remember the condition. The first check happens immediately (the stored
  previous value starts at 0).

## 5. Operate item

### 5.1 `AIObjectiveOperateItem`

- Flags: automatic item unequipping allowed, **multiple instances** (two are duplicates
  when their option and their component are equal), allowed in any sub, one hand
  required, allowed outside only if the component allows it (no vanilla component does).
  "Prioritise when children are active" for reactors and turrets (an order with active
  children gets the highest order priority, §1.2).
- Parameters: component, option (order option), require equip, operate target (an entity
  the tool is used on: a gap for welding), use controller and controller (for turrets: the
  periscope, found from the item's links when not given), end-node filter, **override**
  (default true; orders set it only when the order giver is commanding, i.e. a player or
  the ship-command commander), **repeat** (never completes), completion condition,
  override priority.
- **Construction**: the operated target (controller if used, else the component) must
  exist and be interactable by the bot (hidden items allowed) — otherwise abandoned at once.
- **Can be completed** only if not abandoned and, when a controller is used, it exists.
- **Priority** (order or not):
  1. Disallowed → disallowed handling. Not an order and the item's condition ≤ 0 → 0.
  2. Start value: the override priority if set, else for an order the order priority.
  3. Target item missing → abandon, 0. Target claimed by ballast flora → 0.
  4. Option `blowup` → 0 if the item is broken, else the value from step 2 (all checks
     below skipped).
  5. Target in an unsafe hull (`ai-human.md`) → 0 (an ordered current objective of a
     player-team bot says `dialogoperatetargetroomisunsafe`, 1 s delay, 5 s).
  6. **Reactor** (the component's item has a reactor): not an order, the reactor's last
     user was a player and the bot is on the player team → 0. Option `shutdown` with the
     reactor already off → 0. Option `powerup` while another current order of the bot (or
     its forced order) is an operate objective on the same target with a different option
     → 0.
     **Steering** (not an order, the item has a steering component): autopilot already on,
     or another active crew member in connected subs is a captain → 0.
  7. 0 if the target item is in no hull, or (not an order and) the target item is in
     another submarine than the bot, or the item is operated by another (below), or the
     component's item or the controller is ignored by AI.
  8. Else unless an override priority exists: order → `clamp(dev + order priority × PM,
     0, order priority)`; not an order → `clamp(dev + 60 × PM, 0, 59)`, but 0 for option
     `powerup` on a reactor that is on with fission rate > 1 ("already running").
- **Operated by another** (target component `t` = the controller if used, else the component): for
  each other active character of the bot's team: a player with `t`'s item selected → yes. A bot `o`
  that gave itself (not by an order) an operate objective whose **component's** item is `t`'s item
  (so never for turrets, whose `t` is the periscope): with `bo`/`oo` = "current
  order is an operate objective on that item" for the bot and `o`: `!bo and oo` → yes;
  `bo and !oo` → ignore `o`; otherwise if `o`'s current objective is not operating that
  item → ignore; else for steering: yes if the bot's `helm` level ≤ `o`'s; for other
  components: yes if the bot's degree of success for `t` ≤ `o`'s.
- **Act**:
  1. Both hands disabled → abandon.
  2. Use controller but none → a player-team bot says `DialogCantFindController` (2 s
     delay, 30 s); abandon.
  3. With an operate target: if another crew bot's **active** objective is an operate
     objective with the same operate target → abandon (one welder per leak).
  4. Release any dragged character.
  5. **Selectable target** (machines, periscopes): if the bot can interact with the target
     item (linked items not counted, hidden allowed) and is not climbing: face the item
     unless it has a controller that controls the pose (then reset steering); select it if
     neither selected nor secondary-selected (interaction as with the select key); then
     **operate**. Otherwise add (once) a go-to child towards the operate target if any,
     else the target item: minimum close-enough 50 (for a repair tool with an operate
     target: `0.8 × reach`), cannot-reach line `DialogCannotReachTarget`, end-node filter
     = the given one or the get-item filter (§11.1), required condition "can interact with
     the target item", walking forced if this objective forces walking; abandoned →
     abandon; completed → forgotten. If the go-to exists while the bot can already interact
     but is climbing, its close-enough is set to that distance (get off the ladder first).
  6. **Not selectable** (hand tools): no pickable component → operate if the component can
     be operated remotely (none in vanilla) else abandon. Not in the bot's inventory → add
     (once) a get-item child for that specific item, equip (abandoned → abandon, completed
     → forgotten). In the inventory but "require equip" and not equipped → for each
     inventory slot that is not an `Any` slot and is allowed by the holdable: if occupied,
     move the occupant to an `Any` slot or drop it; put the item into the slot and equip
     it; stop at the first success; return (no operate this tick). Else **operate**.
  7. **Operate** = call the component's crew operation (§5.2–§5.8); when it returns
     "done", the objective is done if it has no completion condition or the condition
     holds. Completed when done and not repeating.

### 5.2 Component crew operations (overview)

| Component | Returns "done" | Summary |
|---|---|---|
| default | never | nothing |
| reactor | shutdown applied; or player keeps control | §5.3 |
| steering | never | §5.4 |
| sonar | never | §5.4 |
| turret | no battery / cannot load | §5.5 |
| battery (`PowerContainer`) | always | §5.6 |
| pump | always | §5.7 |
| repair tool | leak fixed, time-out, too far | §5.8 |

`AIUpdateInterval` = 0.2 s (component AI timer).

### 5.3 Reactor (`ReactorBase`)

Rules for the bot; numbers of the reactor itself in `reactor.md` (§4.4 automatic control,
§11 "need more fuel" / "too much fuel").

1. Multiplayer clients do nothing. Reset steering. Option `shutdown` / `blowup` noted.
   The reactor is set active.
2. Not shutting down: `s = min(DS(bot, reactor component), 1)` (required skills of the
   reactor component). If `s > 0.3` (refuel limit):
   - a 0.2 s timer gates the rest of this block (and returns "not done" while it runs);
   - **repair first**: if the reactor's condition % ≤ the AI repair threshold (0 for the
     vanilla reactor) and the item is a valid repair target (§4.1, any sub): if the mean
     repairable degree of success > 0.4 → add a repair-item child with "is priority" and
     return; else if broken → `DialogReactorIsBroken` (30 s);
   - **fuel**: `minCondition = fuel consumption rate × ((s − 0.3) × 2)²`; if "need more
     fuel"(0.5, minCondition): when the objective has no children, add a contain-items
     child (§13) for the reactor container's containable identifiers, count 1, equip,
     remove empty, spawning per §2.2 step 1, drop the carried item when the objective is
     deselected unfinished, removed items stored (`ai-human.md`), fetch priority 0 for
     items inside another reactor, 1 for items with the same identifier as an already
     contained item, else 0.5; abandoning it puts the reactor on the bot's ignored items;
     the bot says `DialogReactorFuel` (30 s); completion/abandonment (player team, main
     sub) counts main-sub `reactorfuel` items with condition > 1: 0 →
     `DialogOutOfFuelRods`, < 3 → `DialogLowOnFuelRods`. Return "not done" (the
     out-of-fuel flag that was meant to end the operation is only set later, in that
     callback, so it never does — quirk).
   - else if "too much fuel" → drop the first contained item with condition % in
     [0.1, 100] and store it; else drop the first contained item at exactly 0 % (spent
     rod) and store it.
3. **Who controls**: with override, a player-team bot taking over from another user that
   still has it selected (and is neither the bot nor its last AI user) says
   `DialogReactorTaken` (10 s). Without override: if the last user was a player of the
   bot's team → "done" (leave it to the player).
4. Last user := last AI user := the bot; "trying to blow it up" := option is `blowup`.
5. `blowup`: power on, target fission 100, target turbine 0, automatic control off; not
   done. `shutdown`: power off, both targets 0; done. Otherwise power on; if override or
   automatic control is off: `s < 0.5` → automatic control on; else automatic control off
   and one automatic-control step with speed 1 and dt 1 for this operator
   (`reactor.md` §4.4). Changes of power/auto/targets (> 1) flag a network update. Reset
   the 0.2 s timer; not done.

### 5.4 Steering (navigation terminal) and sonar

1. Reset steering. With override: a player-team bot taking over a terminal another user
   still has selected says `DialogSteeringTaken` (10 s). User := the bot.
2. Broken terminal (condition % ≤ 0) that is a valid repair target: mean repairable
   degree of success > 0.4 → add a priority repair-item child, return; else
   `DialogNavTerminalIsBroken` (30 s).
3. Autopilot on (flag a network update if it changes). Helm skill gain while the
   submarine moves (`engine-steering.md`, `character-info.md` §4.6), dt-scaled.
4. Options: `maintainposition` → set maintain position (only with override; the order
   mapping already stored the submarine's current position as the position to maintain
   when the objective was created); outside outpost levels: `navigateback` /
   `navigatetodestination` / `navigatetactical` → if any docking port of the terminal is
   docked, send `1` to its `toggle_docking` output; with override set the destination
   (level start / level end / tactical; `engine-steering.md`).
5. Run the connected sonar's crew operation: only when the sonar is active-mode and a
   ping check is pending: group the characters outside hulls within sonar range (not
   dead/removed/disabled, not hidden in sonar, and when the sonar detects sub walls and is
   itself inside, skip outside ones) by direction name and report each group (player team
   only) — `sonar.md` AI report.
6. Ice spire warning line when not maintaining position (60 s). Never "done".

The **autonomous** captain objective has override off (the bot is not commanding), so it
only switches the autopilot on; its priority drops to 0 once the autopilot is on (§5.1 step 6).

### 5.5 Turret

Bots operate turrets through the `operateweapons` order (controller = a linked
`periscope` or `nonswappableperiscope`); the go-to/selection is on the periscope, the crew
operation runs on the turret. Turret numbers in `turrets.md`.

1. User := the bot. If the bot's selected AI target is a dead character: it says
   `DialogTurretTargetDead` (5 s, keyed per target) when it or nobody else killed it, and
   clears the target.
2. "Keep aiming" = the turret keeps aiming while projectiles are active and some active
   projectile still has a positive deactivation timer.
3. **Power**: can shoot = the per-bot active-projectile limit not reached and enough
   power (`turrets.md` §10). If not and not keep-aiming: among the directly connected
   batteries that are interactable and output-enabled, pick the one with the lowest charge
   (first wins ties); while scanning, a broken battery that is a valid repair target gets a
   priority repair child (mean repairable degree of success > 0.4; return) or
   `DialogSupercapacitorIsBroken` (30 s). No battery → done. The chosen battery's recharge
   speed < 40 % of max → add an operate child for it (option empty, §5.6), return. Lowest
   charge ≤ 0 and the battery not broken → `DialogTurretHasNoPower` (30 s).
4. **Ammo**: count usable projectiles (condition > 0) and capacity in the turret itself
   (if tagged `turretammosource` and interactable) and in every linked item whose link is
   allowed by the prefab; the first usable projectile per container sets the aim-ahead
   speed (`turrets.md` §12.3; unknown or changed ammo → infinitely fast). With 0 usable
   and not keep-aiming: the loading container is the turret itself (if an ammo source not
   ignored by the bot) or the first linked interactable item with a container that is not
   on the bot's ignored list; none or no containable identifiers → `DialogCannotLoadTurret`
   (player team, 30 s) and done. With no children: add a contain-items child (count =
   usable + 1, equip, remove empty, drop on deselect, spawning for outpost NPCs of the
   start outpost's team with a 60 s spawn cooldown after each load), ignoring containers
   with the loader's own identifier; `DialogLoadTurret` (30 s); on completion/abandonment
   count main-sub items of the first containable identifier (fallback `ammobox`) with
   condition > 1: 0 → `DialogOutOf<id>` (fallback `DialogOutOfTurretAmmo`), < 3 →
   `DialogLowOn<id>`. Not done while any child exists.
5. **Target search** (squared distances; shoot distance = `AIRange × item's
   OffsetOnSelectedMultiplier`; search radius 10 000):
   - The current target is dropped (and the search timer set to 0.2 s) if invalid
     (characters: enabled, not removed, not dead, turret priority > 0; items: intact,
     turret-target prefab with priority > 0, not hidden, not inside a sub or an inventory),
     farther than 10 000, or an item beyond its prefab's targeting distance.
   - When the turret's search timer ≤ 0 (counted down by the turret update): scan
     characters: skip self, invalid, priority (`AITurretPriority`, or `AISlowTurretPriority`
     for turrets tagged `slowturret`) ≤ 0; × 0.5 if unconscious; when the bot is in a sub:
     skip enemies in the same sub, outposts it should not attack, subs it may not shoot at;
     skip non-humans inside a hull, friendly characters (husk disguise ignored), handcuffed
     characters; skip if `d² >` the current best; if within shoot distance, skip unless
     inside the aiming arc; the current target's priority × 10 while charging (winding
     up), else × `AICurrentTargetPriorityMultiplier`; accept: best := `d² / priority`
     (**quirk**: the next candidate's raw `d²` is compared with this quotient). Then turret
     target items: valid, priority > 0, `d²` ≤ best, within shoot distance, within the
     prefab's max targeting distance, within the arc; accepted items replace a character
     target. Timer := 1 s if no target, else 0.2 s.
   - Character target refinement: if the enemy is inside another sub's hull, the bot
     checks (cached for 0.5 s, per target) whether the target can see the turret; if it
     cannot, the aim point is the target's hull centre + hull size × (Perlin noise of
     unpaused time sampled at speeds 0.01 / 0.005, minus 0.5 per axis), and the target is
     dropped when beyond 10 000. Otherwise the closest visible, non-severed, in-arc limb is
     the aim point (the main limb's squared distance counts half); with a finite projectile
     speed the aim leads the target by its collider velocity × travel time (clamped to 10 m)
     scaled by `DS(bot, turret)` (lerp from the target to the predicted point); beyond shoot
     distance → the target is dropped and the timer set to 0.2 s.
   - No target and the turret is in a sub in a level: destructible ice spires within range
     are considered (closest point of damaging cell edges, or the barrel-line intersection,
     within the arc; ignored when farther than 1000 px unless the sub heads towards it,
     `dot ≥ 0.5`; heading towards it subtracts up to 1000 from the distance).
6. No aim point → not done. Else the objective's "force highest priority" is set (one
   second, `ai-human.md`). A newly selected enemy character makes a player-team bot speak
   `DialogNewTargetSpotted` / `DialogIdentifiedTargetSpotted` /
   `DialogUnidentifiedTargetSpotted` depending on the creature encounter records (hook),
   then the bot's selected AI target := that enemy. Ice spire → `DialogIceSpireSpotted`.
7. A bot with `AIMinAimDistance ≥ 0` and an aim point closer than that says
   `DialogTargetTooClose` (30 s), aims at that distance in the same direction and does not
   shoot.
8. Cursor := aim point (sub-local). If the barrel points at it (`turrets.md` §12 step 8
   tolerance, doubled while winding up): optionally allow shooting into empty space when
   leading a moving target (target velocity > 0, the barrel line crosses the target's
   lead segment of 10 m and the motion is roughly perpendicular, |cos| < 0.5); cast the
   line of sight along the barrel over the shoot distance (world, and in the enemy sub's
   frame when the enemy is in a sub); shoot only if the hit body is acceptable (not a
   friendly character, not an indestructible structure, not the own sub, not a wreck /
   beacon / ruin / non-attackable outpost, not a sub it may not shoot; empty space only
   when allowed above; level walls only if destructible). Then the player-team bot says
   `DialogFireTurret` (30 s) and the shoot input is held. Never "done" here.

### 5.6 Battery (`PowerContainer`)

Multiplayer clients do nothing. Override clears the battery's "tuned" flag. A tuned
battery → done. Target ratio: option empty or `charge` → 0.5; else the option parsed as a
number (the `setchargepct` order passes a fraction); unparsable (e.g. `stopcharging`) → 0.
If the target ratio > 0: when `|recharge speed − max × ratio| > 0.05` set the recharge
speed to `max × ratio` (the setter rounds to steps of max(10 % of max, 1) and marks the
battery tuned once it has run, `power.md`), flag a network event, player-team bots say
`DialogChargeBatteries` with the integer rate % (1 s delay, 10 s). Ratio 0: if charging,
set 0 and say `DialogStopChargingBatteries`. Always done.

### 5.7 Pump

Multiplayer clients do nothing. Option `pumpout`: active, flow −100 %; `pumpin`: active,
flow +100 %; `stoppumping`: inactive, flow 0 (the server sends a pump event when override
or the state differs). Always done. Flow and lock timers in `pumps-vents-oxygen.md`.

### 5.8 Repair tool (welding a leak)

Reach: `reach = Range + BarrelPos.x + 2 × ArmLength`, where `ArmLength` = upper arm +
forearm length of a humanoid in **simulation units** (metres; 0 for non-humanoids): the
term adds only ~1 px (unit mix-up; reproduce). Human: shoulder→elbow 28.4 px and
elbow→wrist 24.9 px after the ragdoll joint scale 0.5 → 0.533 m; vanilla welding tool
(`range 150`, `barrelpos 35,12`) → reach ≈ 186.07 px.

Crew operation with operate target `T` (gap, or a planter: §17.8):

1. No gap/planter target → reset, done. Gap not in the bot's submarine → reset, done. A
   new gap (≠ previous) → reset the tool's AI state (time-out timer, sweep phase).
2. `v = T − aim source`, `dist = |v|`; `dist > 2 × reach` → reset, done (go closer).
3. Reset steering and the path. Not in water and `|v.x| < 100` and `v.y < 0` → crouch.
4. Not climbing: `dist > 0.75 reach` (or `> 0.5 reach` while any limb is in water) → steer
   towards `T` (horizontal only when not in water); else if `dist < 0.25 reach` → steer
   away.
5. **In range** (`dist ≤ reach` or climbing): cursor := `T` (sub-local) + a vector of
   length `dist/2` in the tool body's rotation + `sin(t)/2` rad; in water the collider
   turns to face the cursor and, when the torso already faces the leak within 45°, the bot
   swims along the wall (perpendicular to a horizontal gap: vertical motion; else
   horizontal, times its facing direction). Aim held and `t += 5 dt` if the tool needs
   aim. If the tool's forward direction is within 45° of `T` (from the item position):
   - cast a ray from the item to `T` against walls: if it hits a door that cannot be
     traversed (closed): stuck > 90 → return "not done" (nothing more this tick); stuck > 50 →
     no weld use (a nearly jammed door is left alone);
   - if welding: cast for character bodies on the same line; if none is a friendly
     character other than the bot → shoot held and the component's **use** is called
     directly (second use path, §1.3);
   - the time-out timer += dt; > 5 s → reset, done.
   Out of range: the time-out timer := 0 (water forces may push the bot back).
6. **Leak fixed** = (open ≤ 0 or removed) and (no connected wall or every section's damage
   < 0.1). When fixed, a player-team bot says `DialogLeaksFixed` if the flow target hull has
   no other open outside gap, else `DialogLeakFixed` (10 s). Return "fixed". Under fix
   leak this is reached only if the wall is done before the loop drops the child (§2.3).

## 6. Pump water (`AIObjectivePumpWater`, loop over pumps)

- Flags: keeps diving gear on, automatic unequipping allowed, one hand required, **no
  reports needed**. Option: `pumpout` (autonomous), `pumpin`, `stoppumping`.
- Candidates (built once): the pumps of items of the bot's submarine and connected subs
  (any order of `GetItems`), with a hull and a submarine of the bot's team, **excluding
  items tagged `ballast`**.
- Valid pump: not removed, not ignored by AI, interactable and selectable, not
  auto-controlled (lock timers, `pumps-vents-oxygen.md`), condition % > 0, in a hull without
  fire and without enemy, on a connected sub, not claimed by ballast flora, and not ready.
- Ready: `stoppumping` → inactive or flow ≈ 0; otherwise (both `pumpout` **and** `pumpin`)
  → the pump is not in water, or it is active with flow ≤ −99.9 %.
- Target value: `stoppumping` → max over targets of `100 × |flow|/100`; otherwise
  `100 × (1 − |flow|/100)` max over targets (a stopped pump → 100; the same formula is used
  for `pumpin`, quirk).
- Children: an operate objective (§5.7) per pump with the option and completion condition
  "ready"; override defaults to true; the loop's `PM` is **not** passed to children
  (priority 60 × 1, capped 59).

## 7. Charge batteries (`AIObjectiveChargeBatteries`, loop over batteries)

- Flags: automatic unequipping, one hand required, no reports needed. Options `charge`,
  `stopcharging`.
- Candidates (built once): power containers of the items of the bot's submarine and
  connected subs.
- Valid: output not disabled; not ignored by AI; interactable; in a sub and a hull; the
  item's sub team = the bot's team; connected to the bot's sub; condition % > 0; not claimed
  by ballast flora; hull without enemy; not ready.
- Ready: tuned and the bot is dismissed → ready; `charge` → recharge ratio ≥ 0.5; else
  ratio ≤ 0.
- Target value: `charge` → max over targets of `lerp(100, 0, |0.5 − ratio|)`; else max of
  `100 × ratio`.
- Children: operate objectives (§5.6) with override = not dismissed, completion = ready,
  the loop's `PM`.

The `setchargepct` order (no loop) creates one operate objective with the order's option as
target ratio and completion "`|target − ratio| < 0.05`".

## 8. Rescue and treatment

### 8.1 `AIObjectiveRescueAll` (loop over characters)

- Flags: forced run, **inverse** target value (the loop uses 100 − value, §1.2), allowed
  outside and in any sub, requires reports (others' injuries reach the medic through the
  report system; the injured bot reports **itself** every second, and bots swimming
  outside their own subs add themselves when valid). Created by the `rescue` order and by
  autonomous objectives (every job has `rescue` with `PM` 1, §18). "Only treat
  automatically if medic or ordered" is on for every vanilla creation.
- Constants: vitality threshold **75**; **90** when the target is the bot itself or the
  bot has a rescue order.
- **Vitality factor** `VF(t)` (0…100): start at 100; subtract `2 × bleeding` (sum of all
  bleeding strengths on all limbs); add `min(oxygen, 0)` (negative oxygen lowers it);
  for each treatable affliction (below, ignoring treatment thresholds): subtract its
  vitality decrease at its **predicted** strength after 10 s (`character-health.md`
  §15.3 prediction: running duration status effects that add or reduce it, clamped to
  [0, max]) including the limb's vitality multiplier, divided by the target's max vitality
  × 100; additionally, if its **current** strength is above its treatment threshold and it
  does not require vitality loss for treatment (`afflictions.md`,
  `vitalitylossrequiredfortreatment` false: paralysis, poison, husk), subtract its
  strength. Clamp to [0, 100].
- **Treatable afflictions** of a character: every affliction that is not a buff, has
  treatments (`afflictions.md` §8), and is not ignored because of an
  `ignoretreatmentifafflictedby` match with any present affliction; when thresholds are
  checked, also `strength + 0.3 × Σ same-prefab strengths on other limbs` ≥ the treatment
  threshold.
- **Valid target** `t` for bot `b`:
  1. `t` exists, alive, not removed, not invisible, not an instigator, not a pet, and on
     the same team as `b` (friendly, same-team only, pacified creatures ignored).
  2. AI rules (`b` is a bot): unless `b` has a rescue order: `t ≠ b` and `b` not a medic →
     invalid (only medics treat others autonomously); `t` in an unsafe hull → invalid.
     If `b` is in a sub, `t`'s hull must be on `b`'s sub or a connected one; if `b` is
     outside, `t` must be outside too. Another conscious bot `t ≠ b` that is currently
     fighting, fleeing or rescuing (active combat, find safety or rescue objective) →
     invalid. `t`'s hull has an enemy → invalid. `t` has hurt `b` lately → invalid (the
     damage is forgotten at 1 per second, below 2 at half that).
  3. `VF(t) <` the threshold (75 / 90) **and** `t` has a treatable affliction with
     thresholds checked. Otherwise invalid; when it is only because the wounds are minor
     (treatable afflictions exist or `VF < 100`), a player-team bot that is not treating
     anyone says `dialogignoreminorinjuries` once per target `t ≠ b` (1 s delay, keyed per
     name, 10 s): it remembers for whom. In the first 5 s of the round it remembers without
     speaking.
- **Target value** (before inversion): no targets → 100; not ordered, `b` not a medic and
  another active medic in connected subs → 100 (leave it to the medic — this applies to
  `b` itself too); else `w` = min `VF` over targets; if `b` itself is a target: `w := 0`
  when `b`'s bleeding > 10, then `w := w/2`. After inversion the loop value is `100 − w`;
  when `b` itself is a target the non-order cap is **90** instead of 59.
- **Children**: one rescue objective per target with the loop's `PM`.

### 8.2 `AIObjectiveRescue` (one character)

- Flags: forced run, keeps diving gear on, allowed outside and in any sub, both hands
  required. Constants: treatment delay **0.5 s** (×4 = 2 s after applying a treatment),
  close enough to treat **100**, safe-hull search interval 1 s × U(0.9, 1.1).
- **Priority**: no target → abandon; disallowed → disallowed handling; abandoned → cached
  value. If the bot is in a hull and the target's hull has an enemy → 0 and abandon. Else
  `dx`, `dy` = |bot − target|, `dy ×= 2` when the bot's sub is not a ruin;
  `D = lerp(1, 0.1, invlerp(0, 5000, dx + dy))`, 1 when both are in the same hull;
  `v = 1 − VF(target)/100`; priority = `lerp(0, 90, clamp(dev/100 + v × D × PM, 0, 1))`.
- **Completed** when `VF(target) ≥` the threshold for this bot and target (75 / 90). A
  player-team bot then says `DialogTargetResuscitated` (if it did CPR) or
  `DialogTargetHealed` (1 s delay, 60 s). Completion and abandonment deselect the target.
- **Act**:
  1. Target missing, removed or dead → abandon. If another character holds (selected)
     the target: abandon if that one is a player or has a higher `medical` level; return.
  2. **Incapacitated other target**: if (not ignoring oxygen and the bot holds the target)
     or the bot can interact with it: on the target's equipped diving suit (or else
     equipped mask) remove empty contained items and contained `weldingfuel` items
     (`ai-human.md` unequip helpers); if the target's available oxygen is below the
     insufficient-oxygen threshold (`character-health.md` §9) and its hull has no lethal
     pressure → drop its suits; else if it wears a suit none of whose contained
     `oxygensource` items has condition > 0: take a spare tank (condition % > 1, not
     inside diving gear) from the target's inventory, else from the bot's, and add (once)
     a contain-item child to put it into the suit (abandoned → ignore oxygen from now on,
     and drop the suits if they should be removed); return while that runs.
     If the bot is in a sub and the target is in a hull whose safety for the target is
     below the safety threshold (`ai-human.md`): not yet holding it → speak
     `DialogFoundUnconsciousTarget` (if the hull is visible and named; 1 s delay, 60 s,
     keyed per target), then go to it (close enough 100, `DialogCannotReachPatient`;
     abandoned → abandon) or, when in reach, select (grab) it; holding it → find a safe
     hull with the find-safety best-hull search (`ai-human.md` §14.4; not one the bot sees;
     the sub may change; at most every ~1 s;
     unfinished → return) and drag
     it there with a go-to child (`DialogCannotReachPlace`; abandoned → the current hull
     counts as safe).
  3. If any child exists → return.
  4. Other target not in reach → go to it (close enough 100, `DialogCannotReachPatient`;
     abandoned → abandon).
  5. Else (in reach or self): if not yet holding the other target, say
     `DialogFoundWoundedTarget` (1 s delay, 60 s, keyed per target); **give treatment**
     (§8.3).
- Reset deselects the target.

### 8.3 Choosing and applying a treatment

Every call: reset steering; a bot target's steering is reset too (it stands still). While
the treatment timer > 0 count it down and stop. Else timer := 0.5 s and:

1. `cpr = −100 × oxygen` if the target's oxygen < 0, else 0.
2. For each affliction of the target **sorted by severity** (descending damage per second,
   then descending strength / max strength; buffs excluded): compute the suitable
   treatments for the affliction's limb with thresholds checked, suggestion thresholds not
   checked, prediction 10 s (`character-health.md` §15.3: per item, the sum over that
   limb's afflictions of `suitability × strength`, divided by
   `clamp(suitability / strength, 1, 10)` when the suitability exceeds the strength). For
   each item identifier with value `s > 0`: find a matching item (§8.4) in the bot's
   inventory, else — only when the target is incapacitated — in the target's inventory;
   none → next. `total = s × (this affliction's suitability for that item)` (the larger of
   the item's values for the affliction's identifier and type, `afflictions.md` §8). Keep
   the best `total` (strictly greater wins; affliction order then dictionary order break
   ties).
3. A best item with `total > cpr` → hold (select) the target if it is someone else, **apply
   the treatment** (§8.5) to the affliction's limb, timer := 2 s, stop.
4. Otherwise, if the bot is in a sub whose items it may use (`ai-human.md`): compute the
   suitable treatments for the whole body (same options). If any value exceeds `cpr`: list
   the item identifiers with value > `cpr` in descending value order whose prefab exists
   and of which at least one item exists anywhere in the world; when that list is not
   empty: a player-team bot treating someone else says `DialogListRequiredTreatments`
   with up to 4 item names joined by the "or" texts (2 s delay, 60 s, keyed per target);
   replace the get-item child with a new one (§11) for every identifier with value > 0
   that the bot does not carry, equip, spawning per §2.2 step 1, item priority = the
   identifier's treatment value (abandoned → abandon and, for player-team bots,
   `dialogcannottreatpatient` / `dialogcannottreatself`, 20 s). If the list is empty and
   `cpr ≤ 0` → abandon with that line.
   Not in such a sub and the target is conscious → abandon with that line; stop.
5. For another target: if `cpr > 0` → hold it and play the **CPR** animation
   (`cpr-and-dragging.md` §4; remembers that CPR was done); else release it.

### 8.4 Finding a medical item

First a matching item directly in the inventory's slots (not inside containers); then
the containers carried in the inventory, largest capacity first, searched recursively.

### 8.5 Applying a treatment (hook)

The bot calls the health-interface treatment `ApplyTreatment(healer = bot, patient = target,
limb = the limb that carries the chosen affliction)`, owned by `medical-treatment.md` §2.1
(per-component skill roll `U(0, 0.5) < DS` on the unsynced stream after the analytics draw;
`OnSuccess`/`OnFailure`, then `OnUse`, then `OnTreatment` at dt 1; broken guard §4.2). The
bot needs no health window and no cooldown.

Vanilla bandage (`antibleeding1`): `useinhealthinterface`, one melee-weapon component with
`medical` 40 required; `OnUse` sets its condition to 0 (then `OnBroken` removes it);
`OnSuccess`: for 20 s reduce bleeding 1.5/s and burns 0.75/s on that limb; `OnFailure`:
1.125/s and 0.6/s. `<SuitableTreatment type="bleeding" suitability="30">` (and burn 15).

## 9. Fight intruders (`AIObjectiveFightIntruders`, loop over characters)

- Flags: ignore-list clear interval 30 s, ignores unsafe hulls, target-update multiplier
  **0.2** (targets refreshed 5× as often), requires reports; "target characters in other
  subs" set only by the `assaultenemy` order (then also allowed in any sub).
- Candidates: the global character list.
- **Valid target** `t` for bot `b`: exists, not removed, alive, detectable; not
  unconscious unless it regenerates health (constant regeneration > 0); not `b`; `t` and
  `b` in subs, `t` in a hull; not friendly to `b` (`ai-human.md`); `t`'s sub connected to
  `b`'s; unless targeting other subs: `t`'s sub team equals `b`'s sub team or `b`'s
  original team; not flagged "ignored by enemy AI"; not handcuffed; not latched onto
  someone else (`ai-enemy.md`).
- **Target value**: no targets → 0; `b` not on (and never was on) the player team → 100;
  `b` is security → 100; ordered → 100; otherwise 0 if an active security officer is in the
  connected subs, else 100.
- **Children**: combat objectives (§10) in mode **Offensive**, or **Arrest** when `b` is on
  the player team and the target is escorted; `PM` of the loop. Friendly-NPC bots facing a
  player-team target in a hostile-faction campaign location get a "hold fire" condition
  (hold while the target is outside any hull or in an airlock module, unless the target has
  damaged the bot) and say `dialogenteroutpostwarning` (U(0.5, 1) s delay, 30 s).
- Note: independently, `ReportProblems` gives a bot that spots a valid intruder and is not
  yet fighting an immediate combat objective (`ai-human.md`), so the first reaction usually
  comes from that objective, not from this loop.

## 10. Combat (`AIObjectiveCombat`)

### 10.1 Data and modes

- Flags: keeps diving gear on, ignores unsafe hulls, allowed outside and in any sub,
  **concurrent**, does not abandon on failed children. Created by fight intruders, by the
  human AI reacting to attacks/threats (`ai-human.md`), and by event actions.
- Modes: **Offensive** (engage and keep attacking), **Defensive** (use weapons but retreat
  to safety), **Arrest** (stun and handcuff), **Retreat** (no attacks, flee). The initial
  mode is remembered. Constructed with no enemy or with both hands disabled → Retreat.
- Constants: weapon check interval 1 s; ignored weapons cleared every 10 s; good weapon
  priority **30**; default cool-down **10 s**; path-back check 1 s; visibility check
  0.2 s; max distance **2000**; distance check interval 0.2 s; close distance **300**;
  melee distance **125**; too close to shoot **100**; floor height ≈ **100**; arrest
  hold-fire time 10 s (× U(0.9, 1.1)); arrest target distance **100**; stand-up cool-down
  5 s; blocked distance `300 × U(1, 1.3)` (drawn once).
- Bot aim stats (`ai-human.md`): aim speed (≥ 0.01, default 1) and aim accuracy (0…1,
  default 1); NPC prefabs may change them; crew bots use 1 and 1.
- Construction: cool-down timer := the given cool-down; the find-safety objective's
  priority := 0 and unreachable hulls cleared; spread timer := U(−10, 10); aim timer :=
  max(aim timer, U(1, 1.5) / aim speed); the controller's sort timer := 0 (re-sort now).
- **Eliminated** target: missing, removed or dead; or unconscious without constant health
  regeneration; or (the bot is not an instigator and) handcuffed and knocked down; or
  knocked down while attached to a controller (e.g. a cage).
- **Close to the enemy** `close(m)`: inside, in different hulls and `|Δy| > 100` → no; in
  different hulls with the enemy's hull visible → `|Δx| < m`; otherwise Euclidean `< m`.
- **Cool-down allowed** = the flag set by outpost rules below, or the initial mode is not
  offensive/arrest, or the mode changed from the initial one, or the bot and the enemy are
  on the same team.

### 10.2 Priority

Eliminated → 0. Else `dx`, `dy` = |bot − enemy|, both halved if the enemy's hull is
visible; `D = invlerp(3000, 0, dx + 5 dy)`; priority =
`min((91 + lerp(0, 9, clamp(dev/100 + D, 0, 1))) × PM, 100)` (91…100); 0 if the enemy is
latched onto someone else.

### 10.3 Per-tick update (before priorities)

Count down the ignored-weapon and weapon-check timers (clear the ignored weapons each
10 s), and the reload timer. While the bot's current objective is fight intruders, keep
find safety at priority 0. Only for bots **not on the player team**, not fighting
intruders and without cool-down: refresh the squared enemy distance every 0.2 s
(otherwise it is refreshed only in the attack step, §10.8, and starts at 0).

### 10.4 Completion and abandonment

- In a friendly outpost with the enemy in the same outpost: a friendly-NPC bot that is not
  security gets "cool-down allowed".
- Otherwise: the enemy is outside any sub while the bot is inside, or the squared distance
  exceeds 2000² → abandon (friendly NPCs in offensive/arrest mark the enemy a criminal).
  Friendly-NPC bots in a sub whose enemy is in a sub of another team get cool-down allowed,
  unless the subs are connected and the bot can see the enemy (then the cool-down timer is
  reset to 10 s), and once per second check a path to each own-team docking port: any
  unreachable → no cool-down and reset; in offensive/arrest mark the enemy a criminal.
- **Completed** when the enemy is eliminated, or cool-down is allowed and the cool-down
  timer (counted down in act while allowed) ran out.
- On completion: Offensive with an unconscious enemy and a fight-intruders objective or
  order → `DialogTargetDown` (3 s delay, 30 s). Arrest completed: unless another crew bot
  is already arresting or approaching the same enemy, a root-level go-to (close enough
  100, ignoring a dead target) is added whose completion runs the arrest step (§10.9).
  Completion and abandonment: if the bot is in a sub of its own team and no active
  unfriendly character is in its visible hulls → unequip the weapon (unless it is still
  held — the rule unequips only weapons not in the hands); reset steering.
- Deselection of a friendly-NPC bot in offensive/arrest mode that aimed (and finished any
  hold-fire wait, or had none) marks the enemy a criminal.

### 10.5 Act

1. Enemy missing/removed/dead → completed.
2. Hold-aim delay > 0 → count down and keep aim held; else if the bot holds a rope
   (harpoon), snap it.
3. Cool-down allowed → count down cool-down and path-back timers. Stand-up timer > 0 →
   count down, else crouching is allowed again.
4. If neither a seek-ammunition nor a seek-weapon child exists: if the mode is not Retreat
   and **arming** (§10.6) succeeds → **operate the weapon** (§10.7); then, if still no seek
   child exists, **move** (§10.10). Children (go-to, get item, contain item) run
   concurrently.

### 10.6 Arming (`TryArm`)

- Both hands disabled or no enemy → no weapon, drop the seek-ammunition child, fail.
- **May seek weapons**: hostile escortees and prisoners always; others only when in no sub
  or a sub of a friendly team, the initial mode is offensive or arrest, the bot is not an
  instigator, and its current order is not a go-to (wait/follow).
- Every 1 s (weapon check):
  1. Weapon list = every component with combat priority > 0 of every inventory item and
     of every item inside those items (one level), skipping ignored components and items
     inside an unequipped prosthesis.
  2. Repeatedly pick the best weapon (§10.11) from the list; if it is no longer in the
     inventory or has no weapon component, remove it and retry; if loaded → done; else
     `seekAmmo = (may seek and no seek-ammunition child) or the weapon's containable
     identifiers include an item the bot spawns infinitely`, then
     `seekAmmo &= (mode is Arrest or not close(300))`; **reload** (§10.12): success → done;
     a seek-ammunition child now exists → done; else remove the weapon and retry.
  3. No weapon found: pick again from a fresh list and check it with ammo seeking; failing
     with a seek child → fail this tick; failing otherwise → no weapon.
  4. Not allowed to seek weapons and no weapon → `dialogcombatnoweapons` (only outside
     subs of the bot's team, player crew, 30 s) and mode := Retreat. Allowed, no
     seek-ammunition child, and (no weapon, or the weapon's **raw** combat priority < 30
     and not close(300)) → drop retreat and follow children and add (once) a **seek-weapon**
     get-item child (§11): tag `weapon`, equip, inventory not checked, stealing only when
     mentally unstable, aborted when close(150), item priority =
     - 0 for the current weapon or any item with the same identifier, and items owned by
       the bot;
     - else best weapon priority of the item's weapon component (§10.11, melee not
       preferred, ammo seeking allowed) / 100; ≤ 0 → 0;
     - 0 if the find-weapons range is finite and the item is farther than it, measured as
       `(Δx, 2Δy if |Δy| > 100 else 0)`;
     - × 0.5 if the item lies on the same side (sign of Δx) as the enemy;
     - × 0.75 if the item's hull is not visible, both `|Δy|` (to item, to enemy) exceed 100
       and the item is on the enemy's floor side (same sign of Δy).
     Completed → forgotten; abandoned → forgotten, and no weapon → line + Retreat, a
     weapon but no fight-intruders objective/order → mode := Defensive.
- Between weapon checks, with no seek children: if the weapon left the inventory or is
  empty and cannot be reloaded from the inventory → no weapon.
- A changed weapon that is ranged or a repair tool → aim timer := max(aim timer, 0.5 s).
- Success = a weapon is set.

### 10.7 Operating the weapon

Moving while climbing → clear aim and shoot inputs and stop. Offensive, Defensive and
Arrest: **equip** (below), then **attack** (§10.8). Retreat: nothing.

**Equip**: both hands disabled → fail. Empty and not usable when empty → fail. Not held
in a hand slot: clear aim/shoot inputs, interact with the weapon as with the select key,
put it into its allowed hand slots; if that fails while both hands are full, unequip both
held items, free the hands and try again. Success → aim timer := max(aim timer,
U(0.2, 0.4) / aim speed) and reload time set (§10.13); failure →
`dialogcombatnoweapons`, no weapon, Retreat.

### 10.8 Attacking

1. Cursor := the enemy's world position; with aim accuracy < 1: spread timer +=
   dt × U(0.01, 1); vertical cursor offset `sin(spread × U(0.95, 1.05)) × (1 − accuracy) ×
   U(300, 500) × invlerp(0, 1000², d²)` (`d²` = the stored squared distance). Then
   sub-local.
2. Every 0.2 s: "can see the enemy" (`ai-core.md`). Not visible → aim timer :=
   max(aim timer, U(0.2, 0.4) / aim speed), stop.
3. Aim held if the weapon requires aim. "Has aimed" := true. Hold-fire timer > 0 (arrest
   warnings) → count down, stop.
4. Store the squared distance (resetting the 0.2 s distance timer).
5. **Melee**: close enough = in water `d² ≤ range²`; on foot `|Δx| ≤ range` and
   `|Δy| ≤ max(range, 100)`; when close enough, the enemy is lower and `|Δy| > 25` →
   crouch and require 0.25 s of crouching first. Reload timer > 0 → stop; hold-fire
   condition → stop; aim timer > 0 → count down, stop. Close enough → **use** (§10.13) and
   reset steering; not facing the enemy → aim timer := max(…, U(1, 1.5) / aim speed).
6. **Ranged / repair tool / other**: aim timer > 0 → count down, stop. Repair tool: beyond
   its reach (§5.8) → stop. If the angle between the weapon's forward direction and the
   enemy is < 45° + 90° × (1 − accuracy): cast a character-body ray from the weapon to
   the enemy (ignoring the bot's own limbs); a limb of a friendly character other than the
   enemy blocks it → "aim blocked", crouching disallowed, stand-up timer 5 s, stop. Else
   **use**.

### 10.9 Arrest step (on reaching an arrest target)

Enemy not knocked down/ragdolled → drop the follow child. The bot lacks a hand → drop,
abandon. Friendly NPCs mark the target inspected (thief search hook) and confiscate
illegitimate items and, if the target acts offensively, weapons, poisons and items with a
combat priority (prosthetic tools excepted). If the enemy has both hands: use handcuffs
(`handlocker`) from the enemy's inventory, else the bot's; with some available, the enemy
conscious, knocked down, in reach and not already hand-locked: put them on the enemy
(worn) → `DialogTargetArrested` (3 s delay, 30 s); failing → take them back (or drop
them) and, when fighting intruders, abandon. Not fighting intruders → completed.

### 10.10 Moving

- Retreat mode → **retreat**.
- Player-team bot against a non-player enemy while its current order is a go-to: with a
  wait order, a melee weapon and the enemy within 300 → **engage**; else keep doing the
  go-to order (force-act it, no facing on completion); close to the enemy and not in
  water → face it, no automatic facing, walk unless the go-to wants to run.
- Defensive → retreat. Offensive with a good ranged weapon (§10.11), the enemy within 300
  and not "using a melee weapon at least as good as that ranged weapon" → **back off**:
  inside a hull, sum an escape vector over active unfriendly non-handcuffed enemies in the
  same or a linked hull: direction sign of `bot − enemy` in x (an exact tie picks a random
  side, unsynced, unless another enemy already set a side, in which case it is skipped),
  enemies on both sides cancel backing off; magnitude `clamp(125 / distance, 0.1, 10)` in x,
  and the same in y (sign of Δy) only while climbing. Back off only if the vector is
  non-zero and the bot is not within 50 px of the hull edge it moves to; backing off drops
  the follow child, walks unless within 125, faces the enemy, releases a secondary item
  and steers by the vector. Otherwise **engage**.
- Other modes → engage.

**Retreat**: say `dialogcombatretreating` (player crew, non-human enemy, not in an own-team
sub; U(0, 1) s delay, 20 s); drop follow and seek-ammo children; forget the retreat hull
when it is the bot's current hull and the enemy's hull is visible; drop a retreat go-to
whose target differs. Outside any sub within 2000 of the enemy: reset steering, release
the secondary item, steer away from the enemy and avoid obstacles. Otherwise find a hull
with the find-safety best-hull search (`ai-human.md` §14.4; not one the bot sees; the sub
may change except for friendly NPCs) at most
every U(0.9, 1.1) s (unfinished search → simple escape step); go there with a go-to (no
outside pathing, silent); go-to abandoned → stay and fight when the enemy's hull is visible,
else abandon this objective.

**Engage**: both hands disabled → Retreat. No weapon or no enemy → drop follow, reset
steering. Drop retreat, seek-ammo and seek-weapon children. Outside a sub with a melee
weapon: beyond its range → swim at the enemy (seek weight 10, avoid weight 15), else reset.
Friendly NPC in a sub of another team that cannot see the enemy (and is not climbing) →
stop following. Otherwise keep (or recreate, when the target changed) a repeating follow
go-to towards the enemy (minimum close enough 50, no outside pathing, ignore a dead target,
silent; abandoned → stay when the enemy's hull is visible, else abandon this objective).
Its close-enough distance is set each tick (until the arrest is registered): ranged →
1000 (the blocked distance when the aim is blocked), melee → its range, repair tool → its
range, else 50. Arrest mode with the enemy knocked down: a bot with both hands registers
the arrest (friendly NPCs without handcuffs get a pair spawned), and the follow go-to's
completion triggers the arrest step with close enough 100; without both hands → drop and
abandon. Aim blocked → walk. Not close enough → "moving".

### 10.11 Weapon priority (`GetWeaponPriority`) and choice

For a component `w` (combat priority `p > 0`, else 0):
1. Repair tools: 0 if unusable in the bot's current medium (air/water) or never usable.
2. Melee preferred (enemy within 100 or latched onto the bot) → melee `p × 5`.
3. Empty (`IsEmpty`) and not usable when empty: ranged without ammo seeking → 0; else
   `p × 0.75` if the bot holds its **current** weapon in a hand, `p × 0.5` otherwise
   (quirk: the factor depends on the current weapon, not on `w`).
4. Enemy stun-immune: stunners (`stunner`) `p / 2`. Else enemy knocked down and not
   arresting: with an attack, `L` = its total character damage; stunners → `L + 1`; others
   → `clamp(p − max(2 (stun − L), 0), 1, L + 1)` with `stun` = attack stun + stun
   afflictions of the attack + the largest stun of the unconditional `OnUse` effects
   (attack's own with required items present, and the component's). Else arresting:
   stunners `× 5`; others with an attack whose stun < lethal damage → `/ 2`. Else melee
   stunner that cannot stun (enemy stun-immune, or it has a `mobilebattery` container with
   no charged battery) → `p` := its attack's total character damage (`p / 2` without
   attack).
5. Skill reduction from `start` (the value now): for each `SkillRequirementHint` of the
   item prefab (or, without hints, each required skill of `w` × its skill multiplier):
   subtract `max(required − level, 0)`; result `max(value, start / 2)`.

**Choice** (`GetWeapon`): melee preferred as above; ammo seeking allowed when not close
(300) and not melee-preferred; the highest priority wins (strictly greater); a ranged weapon
or repair tool with priority ≥ 30 is remembered as the "good ranged weapon" (the last such
in list order). Best < 1 → no weapon. In Arrest mode remember whether the weapon is lethal
(non-stunner with total character damage > 1) and, with hold-fire allowed, start the
hold-fire timer (10 × U(0.9, 1.1)) on the first choice before aiming, and say the arrest
warnings at 80 % and 30 % of the hold-fire time (friendly security NPCs).

**Lethal damage** of a component (used by get item §11): melee → its attack's total
character damage; ranged → the attack of the projectile it would fire (first loaded); else 0.

### 10.12 Reloading

No weapon → fail. No own inventory → success. Not interactable → fail. Remove empty
contained items (destroying them for non-player teams). Needed ammo: the first
`Contained` requirement of the weapon that has no matching item with condition > 0 inside;
for melee weapons without requirements, their preferred contained items. If needed: take
the first matching item with condition > 0 from the bot's inventory (recursive, not inside a
headset, interactable) and put it into the weapon (clearing inputs and setting the reload
time), dropping it if that fails. Loaded now, or usable when empty → success. Offensive or
arrest with seeking allowed and the weapon's container drawn → **seek ammunition**: drop
retreat, seek-weapon and follow children; add (once) a contain-item child for the ammo into
the weapon with count = main capacity × max stack size, inventory not checked, whole stacks
moved, spawning for non-player bots that spawn the ammo infinitely (completed → forgotten;
abandoned → reset steering, ignore this weapon component, no weapon). Fail.

**Abyssal deviation** (user decision 2026-12-23, setting `recharge_unnamed_batteries`, on by
default): a ranged weapon that has no `Contained` requirement of its own but whose container
takes a `mobilebattery` (the arc emitter, whose requirement sits on its discharger) needs a
battery as its ammo when no charged one is inside. The original finds no needed ammo there
and drops the weapon from the choice.

### 10.13 Using the weapon and reload time

Use: crouch if allowed, not moving, not in water, not melee, humanoid; shoot held; call the
item's use (`interaction.md` §10.2) — the control step adds the held-input use, gated by
the weapon's own reload/fire timers (`handheld-weapons.md`); ranged → hold-aim delay :=
max(…, `AIHoldAimTimer`). Reload time: ranged → its reload time if its reload timer ≤ 0
and it is not hold-trigger, else 0; melee → its reload; reload timer :=
`max(r, r × U(1, 1.25) / aim speed)`. The reload timer only gates melee attacks.

## 11. Get item and get items

### 11.1 `AIObjectiveGetItem`

- Flags: multiple instances, one hand required, does not abandon on failed children.
  Priority: the framework default (dev for non-orders; as a child its parent decides).
- Two forms: a **specific item** (orders `getitem`, operate objectives fetching their tool),
  or **identifiers/tags** (entries starting with `!` are ignore tags, the rest are wanted).
- Options (defaults): equip (constructor), wear false, store unequipped true, check
  inventory true, spawn if not found false, allow stealing false, allow variants false,
  take whole stack false, require non-empty false, evaluate combat priority false,
  evaluate all items false, item count 1 (≥ 1), target condition **1** (absolute
  condition), allow dangerous pressure false, allow finding diving gear true, equip slot
  type none, item priority function, item filter, ignored items, ignored container
  identifiers, contain target, speak if fails false (min interval 20 s).
- Constants: default reach **100**, max reach **150**, abandon delay when nothing is found
  **5 s**.
- **End-node filter** used for go-to's towards items (also by operate, §5.1): a node is
  acceptable when it is not on a ladder (or is in water) and within 150 px of the target.
- **Item check** (identifier form): matches a wanted identifier/tag (or, with variants,
  its prefab is a variant of a wanted identifier); the bot has access (`Item.HasAccess`:
  not ignored by AI for bots, interactable, the item's own container and its parent
  container grant access — ID-card requirements, `character-info.md` §9.3 — not inside an
  unequipped prosthesis, pickable unless attached); not in the ignored items; no ignore
  tag; condition ≥ target condition; passes the filter; with "require non-empty", no
  component is empty.
- **Act** (identifier form):
  1. Check inventory (unless "evaluate all"): a matching item anywhere in the inventory
     (recursive) → target it (move target = its root owner) and stop seeking.
  2. Still seeking: not in a sub → abandon. Unless dangerous pressure is allowed: the bot
     is not protected from pressure and is outside or in a hull with lethal pressure →
     abandon. Then **search** (§11.2).
  3. No target yet: when seeking finished → **handle candidates** (§11.3). Wander with the
     idle objective unless the current order is a go-to. Stop.
  Specific-item form: outside any sub → abandon.
  4. Target missing/removed: abandon if (no identifiers) or (seeking finished and no
     candidates left); stop. No move target: same abandon test; stop.
  5. The target is in another living character's inventory (not the bot's) → for the
     identifier form ignore it and restart the search; for a specific item abandon.
  6. **Can interact**: move target is the bot → yes (and the move target is cleared);
     another character → temporarily grab it and test interaction; an item → interaction
     test without linked items.
  7. Can interact: the target needs a pickable component (else abandon). **Take it**
     (`ai-human.md` take-item helper: equip/wear into hand or worn slots, moving or
     dropping occupants, storing unequipped items when asked). Success: with "whole
     stack" also take the rest of the stack from the same slots and the dropped stack, up
     to the largest stack the inventory accepts. Completed when there are no identifiers,
     else when the inventory holds at least `item count` matching items (else restart the
     search). Failure: when not equipping, retry with equip (and wear, unless a cleanup or
     load-item objective is active); else remember if missing limbs prevent equipping, and
     abandon.
  8. Cannot interact: add (once) a go-to child towards the move target (not repeating,
     diving gear allowed per option, minimum close-enough 100, aborted when the target is
     gone or its root owner changed to someone other than the move target and the bot,
     silent, walking forced as on this objective, end-node filter §11.1). Abandoned: for
     the identifier form ignore the item (and its container) and restart; for a specific
     item abandon. Completed → forgotten.
- **Completed** when a target exists and: identifier form with count > 1 → the count is
  reached; else with equip and a slot type → equipped in those slots; else the bot has the
  item (equipped, if equipping).
- On abandonment, with "speak if fails", for friendly crew whose current order is the
  current objective (and the optional condition holds): `dialogcannotequipmissinglimbs`
  with the item name when limbs were missing, else `dialogcannotfinditem` (or the override
  identifier), every 20 s at most.

### 11.2 Search (`FindTargetItem`)

- `prio` = the bot's current priority (current objective or its highest child).
  `checkPath` = "evaluate all" or `prio ≥ 50` or item count > 1.
- The item list = all items on the bot's submarine and connected subs (same type), in the
  global item-list order (load order, then spawn order). A new pass starts (candidates
  cleared) when the search index is 0; if the list's first item left the bot's subs the
  pass restarts.
- Items per tick: `(int) lerp(30, 300, invlerp(10, 100, prio))`.
- For each item: skip if neither it nor its parent inventory owner is in a sub, or the bot
  is not in a sub; skip items owned by the bot when the inventory is not checked; skip
  **illegitimate** (stolen-marked) items for player-team bots unless stealing is allowed;
  skip on failed item check; skip if its container is tagged `donttakeitems`, or
  `donttakeitemsunlessemergency` (unless stealing allowed), or is an ignored item, or has an
  ignored container identifier; skip items in another living character's inventory; skip
  when the containing item's container requirements fail for the bot (locked) or the
  container matches an ignored identifier/tag.
- Item priority `q` = prefab `BotPriority` (default 1) × item priority function (if any);
  `q ≤ 0` → skip. If the root inventory owner is an item: it must be interactable; if the
  item is nested deeper (root ≠ direct container): the root's container requirements must
  pass, and `q := 0.95` when the contain target's identifier equals the direct container's,
  else `q × 0.1`.
- `q ×= DF(bot, root owner or item, atMax: 0.1 with combat evaluation else 0, vMul 5,
  maxDist 10000)`.
- Combat evaluation: melee/ranged components contribute their combat priority / 100
  (combat priority ≤ 0 → skip); other items `min(Σ lethal damage of components / 1000, 0.1)`.
  Without it: `q ×= condition / max condition`.
- `q <` the best so far → skip; with combat evaluation `q ≤ 0` → skip.
- `checkPath` → add to the candidates; else the item becomes the target at once (best so
  far, ties → the later item), and the move target its root owner (or itself) — the bot may
  start walking to an early best while the pass continues (a later better item replaces the
  target, but a running go-to keeps its old destination until it completes; quirk).
- The pass ends when the index reaches `count − 1` (**quirk**: when a tick's batch stops
  exactly at the last index, the last item is never examined); then candidates are sorted
  by descending `q` (.NET list sort: insertion sort — stable — for ≤ 16 entries,
  introspective sort otherwise; Abyssal must reproduce the tie order).

**Abyssal deviation** (user decision 2026-12-22, setting `dwellers_leave_players_items`, on by
default): a friendly NPC that nobody escorts finds nothing in a player's submarine it may not
use (`ai-human.md` §13.4: neither its team's nor an outpost), whatever it needs and also when
stealing is allowed. The original lets an outpost dweller who was washed aboard put on the
crew's suits and masks. What it carries itself, and what it may spawn, still counts; off = the
original's rule.

### 11.3 Handling candidates

When seeking is done: with candidates (and a path steering): find a path from the bot to the
first candidate (indoor nodes only, start hull = the bot's hull, `ai-pathfinding.md`);
unreachable → drop it (next tick tries the next); reachable → it becomes the target and its
root owner the move target, candidates cleared. One path query per tick. No target and no
candidates left: spawn if allowed — the item prefab matching the identifiers that the bot
spawns infinitely, else the purchasable one with the highest average availability at the
level difficulty (first match otherwise) — into the bot's inventory (spawned items in a
non-player outpost are marked as outpost items, stealing per the outpost's setting); else
count down 5 s, then abandon.

### 11.4 `AIObjectiveGetItems`

Flags: keeps diving gear on, multiple instances, one hand required. On its first act it
creates one get-item child per distinct wanted tag (item count = how often the tag repeats;
inventory checked only if the tag appears once), forwarding its options and an optional
per-tag filter; "speak if fails" = "require all items". Completed children add their item to
the achieved set; abandoned ones remove it and, with "require all items", abandon the
whole objective. Completed when its children were created and none remains.

## 12. Find diving gear (`AIObjectiveFindDivingGear`)

- Flags: forced run, keeps diving gear on, one hand required, no abandon on failed
  children. Created by go-to and find safety when the bot needs gear (`ai-human.md`).
  Gear tag: `deepdiving` (suit needed) or `lightdiving` (mask).
- Constant: minimum oxygen **10** (percent).
- **Suitable pressure protection**: for `deepdiving`, the wearable's pressure protection ≥
  the real-world depth at the bot + 500 (`Steering` pressure warning threshold); masks are
  always suitable.
- **Completed** when the target gear is equipped in an outer-clothes, inner-clothes or head
  slot.
- **Act**:
  1. Target := an inventory item with the gear tag and suitable protection (recursive); for
     a mask request, a suitable suit counts too. A new target recomputes its oxygen
     sub-slot (the container's sub-container index for `oxygensource`, if any).
  2. **Find gear** when there is no target, or the target is not worn but contains a
     usable oxygen source (condition > 0, in the oxygen sub-slot when there is one).
     "Must find more protection" = not previously failed for depth, and the bot carries an
     unsuitable suit. A mask request is satisfied by a worn suit without usable oxygen
     (target := that suit, no search).
     The search child (once): `DialogGetDivingGear` when there is no target (player crew,
     30 s); get item for the gear tag, equip, wear, slot types outer/inner/head, stealing
     when the bot's hull needs diving gear, no recursive diving-gear search, dangerous
     pressure allowed; for suits an item priority of 1000 for suitable protection, else 0
     when more protection is needed, else 1. Abandoned → remember the depth failure when
     more protection was needed; abandon. Completed → forgotten; after getting a suit, worn
     masks other than the target are moved to a free slot.
  3. **Oxygen** (when not searching gear) if the target's inventory has no usable oxygen
     source: (once) player crew say `dialogswappingoxygentank` when carrying a tank above
     the minimum (`dialoglastoxygentank` when it is the only one), else
     `DialogGetOxygenTank` (30 s); contain-item child: `oxygensource` into the target's
     container (its oxygen sub-slot), no diving-gear search, dangerous pressure allowed,
     condition level 10 %, remove existing only when needed and only items in the target
     slot, spawning for friendly NPCs, stealing as above. Abandoned → count tanks
     (`DialogOutOfOxygenTanks` at 0, `DialogLowOnOxygenTanks` below 10 in the main sub) and
     retry once with the default condition level of 1 % (an empty tank is never taken) and
     "remove existing"; that failing → abandon
     (`dialogcantfindtoxygen` if tanks exist but the bot has none above 0.01 %). Completed
     → count tanks as above.
- Minimum oxygen used for the lines: 10 % in the own-team sub unless the bot already
  carries a tank at ≥ 10 %, else 0.01 %.

## 13. Contain item (`AIObjectiveContainItem`)

- Flags: one hand required. Forms: a specific item or identifiers/tags. Options (defaults):
  item count 1, condition level **1 %** (percentage), equip false, remove empty **true**,
  remove existing false, remove existing when necessary false (+ predicate, max count),
  store removed items false, move whole stack false, allow stealing false, check inventory
  true, target slot none, fetch priority function, ignored container identifiers, diving
  gear and pressure options as for get item.
- **Item check**: matches the identifiers, condition % ≥ the level, accessible, the
  container should contain it (`item-containers.md`), and the fetch priority > 0 (when
  given).
- **Completed** (checked first): container or its item missing, or no access → abandon.
  Specific item → it is in the container; else the container holds ≥ count matching items
  (fetch priority not checked) in the target slot.
- **Act**: no container → abandon. Reset steering. Item to contain = the specific item, or
  an inventory item (recursive) that passes the check and is not already in this container
  (or not in the target slot).
  - Found: not in reach → abandon. In reach of the container (linked items not counted):
    remove existing contents (always, or when the item cannot be put — slot or any) through
    the unequip helper (destroying allowed when spawning is allowed), else with "remove
    empty" remove empty items; removed items that ended up nowhere are stored when asked;
    put the item into the target slot (no swap, no combine) or anywhere; success → also
    move the rest of its original stack if asked; completed when specific, else when the
    count is reached. Failure → drop the item if it is in the bot's inventory and the bot is
    in an own-team sub; abandon. Not in reach of the container → go-to child to the
    container (diving gear per option, `DialogCannotReachTarget`, aborted when the
    container is gone, inaccessible, its root container is locked, the item is gone or no
    longer the bot's, or the container is in another character's inventory; silent while
    cleaning up; end nodes within 150 px of the container); abandoned → abandon.
  - Not found: outside any sub → abandon. Else a get-item child (once): the identifiers,
    equip as configured, inventory checking as configured, spawning as configured, fetch
    priority as item priority, ignored containers, already-contained items ignored, target
    condition = the level (absolute, quirk: get item compares the absolute condition, this
    objective the percentage), filter: the container can contain it (or, without "remove
    empty", can take it now) and should contain it; count, whole stack, contain target,
    stealing forwarded. Abandoned → abandon; completed → its item is remembered as
    "contained" (ignored by later searches) and the child forgotten.

`AIContainItems` (component helper, used by reactor and turret, §5.3, §5.5): a contain-item
child for the container's containable identifiers with count, equip, remove empty, spawning,
and a fetch priority that is 0 for items inside another item with the same component type
and prefers (1 vs 0.5) items whose identifier is already in the container; its abandonment
puts the container item on the bot's ignored items; with "drop on deselect", deselecting
the parent drops the carried item when the child is unfinished.

## 14. Prepare (`AIObjectivePrepare`)

Flags: keeps diving gear on (also when inactive), prioritised when children are active,
one hand required. Created by the orders `prepareforexpedition` (keep active, check
inventory, wear, all items), `prepareforboarding` (same, not kept active) and `findweapon`
(specific item if the order targets a pickable item, else best combat item among the order's
target items with combat evaluation, non-empty required; equip; completion self-dismisses
the order). Priority: disallowed → handling; else the order priority query (70 when not an
order, §1.2), but 0 once its relevant child completed. Act (once): "all items" with no
specific item → a get-items child for the optional items and another (require all) for the
required items; completion of both (unless kept active) completes; abandonment abandons.
Otherwise one get-item child (the specific item, or the required items if any else the
optional ones, with combat/all-items evaluation forwarded); with combat and all-items
evaluation, items not better than the best combat priority already carried (non-empty
components) are filtered out. Failing to add a child abandons.

## 15. Inspect noises (`AIObjectiveInspectNoises`)

Autonomous for security officers (`PM` 0.5, §18); never completes. Constants: initial noise
priority **10**, +10 per further noise (cap 59), check interval 1 s (first check after
U(0, 1) s), expiry 60 s. Priority = the current inspect go-to's priority, else 0. Every
second (when the bot is in a hull): if an inspect go-to exists but is not the current child,
abandon it; then for each AI target (`ai-core.md`) that is not ignored, is within its sector,
belongs to an item tagged `provocativetohumanai` whose root owner is a valid intruder (§9,
same-sub rule): if the approximate path distance from the bot to that character (closed
doors × 2, `ai-human.md`) ≤ the target's sound range × the bot's hearing → say
`dialogheardenemy` (30 s); an existing inspect go-to gains +10 priority (cap 59) and, if
the bot has not started it and the hull differs, is recreated for the new hull with that
priority; else create a go-to towards the intruder's hull with priority 10. While the
go-to is not the bot's active objective, an expiry timer runs; after 60 s it is abandoned.
Completion/abandonment of the go-to forgets it and resets the timer. Its act does nothing.

## 16. Escape handcuffs (`AIObjectiveEscapeHandcuffs`, brief)

Autonomous for the `prisoner` job. Never completes. Priority 59 while handcuffed and not
watched, else 0. Every 4 s × U(0.75, 1.25): with team switching, an uncuffed bot gets a
willful team change to `None` ("escape"), a cuffed one loses it; "watched" = an active
player-team (`Team1`) character is in a visible hull (resets progress). Act: reset steering;
a timer (initially 60 s, or 7.5 s when starting instantly) counts down; at 0 progress +=
integer U[2, 5) and, above 15, held `handlocker` items are dropped; timer := 7.5 ×
U(0.75, 1.25). Random draws use the unsynced stream.

## 17. Carrying things about: cleanup, loading, deconstruction, thieves, trips outside

### 17.1 Move item (`AIObjectiveMoveItem`)

Moves one item into a container. The item is ignored by AI → abandon. Already in the container →
done. Not carried by the bot → a get-item child for exactly this item (equip, whole stack and
diving gear as asked; abandoned → abandon). Then a contain-item child (§13; empty items stay in
the container; "remove existing when necessary" with its predicate and maximum, whole stack and
storing of removed items as asked); completed → done, abandoned → abandon. Abandoning drops the item when the bot carries
it (on by default).

### 17.2 Cleanable items

An item is a cleanup candidate when it can be picked up, is not attached to a wall, its prefab has
at least one `<PreferredContainer>`, and it is loose or lies in a container tagged `allowcleanup`.
A candidate is **valid** for a bot when: some pick-up component other than a door can be picked
now; it is not marked `DontCleanUp`; not illegitimate for the player's teams; for other teams in an
outpost that no player team owns: it was spawned there; inside a container only when unloading is
allowed and the container is valid; not marked for deconstruction; the bot has access; it is in a
hull of a submarine whose items the bot may use (own team; friendly NPCs in a friendly outpost too)
and that is connected to the bot's; no ballast flora in its hull; not being eaten (1 s); no wire
connected (a wire's ends, or any wire in its panel); no taut rope; and (with the inventory check)
its hand slots or a general slot of the bot can take it. A **valid container** is tagged
`allowcleanup`, accessible, not inside another inventory, not empty, in such a submarine and not
claimed by ballast flora.

### 17.3 Cleanup items (loop) and cleanup item

- Loop: keeps diving gear on, no automatic unequipping, no reports, at most 100 targets. A target is
  valid (§17.2, inventory check), its hull burns nowhere and holds no active enemy; an item that
  already has a child stays valid while it is in a valid submarine. Value: ordered → the order
  priority **as the loop's value** (the loop does not force the order priority), walking while no
  child has a child of its own; else 49.5. Deselected → the item in hand is dropped.
- Child: both hands, keeps diving gear on, several at once, concurrent. Priority:
  `f` = 0.9 when prioritised or in the bot's hull, else `DF(item, vMul 5, 5000, 0.9 → 0)`;
  `s` = 90 when the bot carries the item, else 0; `r` = 1 (prioritised), 2 (carried), 3;
  `lerp(0, 60 − r, clamp((dev + s)/100 + f × PM, 0, 1))`, halved while nothing is being moved.
- Act (only without children): find a container (`ai-human.md` §7.5); none → abandon; still
  searching → wander like idle. Found → move item (whole stack; equipped when it is holdable, or when
  its slots are neither general nor worn ones); completed → done; both ends re-equip what was put
  away; abandoned → abandon.
- State check: abandoned when the item is ignored or marked for deconstruction, or lies in an
  inventory other than the bot's while the bot has no cleanup order or its container is not valid.

The `cleanupitems` order on an `allowcleanup` container makes the items in it priority targets, on
another item that item; all other targets stay targets.

### 17.4 Load items (loop) and load item

- Loop over the containers that match the order's target items for its option (searched again
  every 10 s) or over the one target container; ignore list cleared every 20 s without a reset; no
  reports; both hands. **Used up** means condition ≤ 0.1 for the options `turretammo` and
  `refuelableitem` and for the tag `refuelableitem`, full condition otherwise. Valid container: has an
  inventory; not full, or something in it is used up; in a valid submarine (§17.2); not carried by
  someone else; no ballast flora; accessible; powered when it needs power; no fire and no active
  enemy in its hull. Value: order priority (walking while no child works), else 49.5.
- Child: the **wanted kinds** of a container are the prefabs its containable entries that allow bot
  refills accept, narrowed to those that one of the container's effects (of its components, then of
  the containable entries) drains ("used up" = empty) or fills ("used up" = full); without such an
  effect all of them.
- A **valid item** is of a wanted kind; not ignored by this child; in a room of a connected submarine whose
  items the bot may use (`IsHomeSubmarine`: its own team's, for an outpost's people also a friendly outpost; so they
  never take things from a docked player submarine); legitimate for the player's
  teams; not carried by another character; nowhere inside something tagged `donttakeitems` or
  `donttakeitemsunlessemergency`; accessible; can be held; can be put into the container; not used
  up; not being filled right now; with "full": not in a container it prefers as primary with a
  condition limit; with "empty": not inside diving gear; and not in a container that is itself a
  target of this kind.
- Priority 0 without a chosen item or valid container; else `f` = `DF(item, vMul 5, 5000, 0.9 → 0)`,
  carried → devotion + 90 and maximum 59, else 58; `lerp(0, max, clamp(dev/100 + f × PM, 0, 1))`;
  the move is abandoned when the item is no longer valid or the container takes neither it nor a
  swap; ÷ 4 when the container is full.
- Act: choose an item (search §11.2 with the value = its condition fraction for "empty", 1 − that
  for "full", halved when the container holds nothing of its kind); none → abandon; wander while
  searching. Then move item (equipped; removes at most one item that is not of a wanted kind or is used
  up, which is stored; line `dialogcannotfindloadable[.<option>]`); completed → done; abandoned → ignore the item and
  search again.

### 17.5 Deconstruct items (loop) and deconstruct item

- Loop over the items marked with `deconstructthis`; reports not needed for an order; ignore list
  cleared every 30 s with a reset; at most 10 targets; both hands; friendly submarines too. On selection without
  an accessible deconstructor of a friendly team aboard: `orderdialogself.deconstructitem.nodeconstructor`
  (5 s delay, 30 s) and abandon. Valid: not a kind whose every product needs another item; carried
  by the bot, or valid as in §17.2 (unloading from any container, marks not looked at); no fire, no
  active enemy in the hull; no crew mate deconstructing it. Value: order priority, else 49.5.
- Child: closest deconstructor (`DF` down to 0.2 at 10 000) of a connected friendly
  submarine whose input takes the item and that can take it apart; none → abandon. Move item (equipped, removing existing when necessary) into its input; then,
  in reach (else after a go-to), switch it on; done. Deselected → the item in hand is dropped.

### 17.6 Find thieves and check stolen items

Guards of outposts (`outpostsecurityofficer`, outposts only). Loop over characters, no reports, ignore
list 30 s with reset, unsafe hulls ignored. Valid target: 30 s into the round; in the bot's submarine and a hull; of a
player team that is not the bot's; not incapacitated, handcuffed, climbing or in a conversation;
no other guard searches or fights it; within 200 px (400 px after "inspect everyone", 500 px for criminals);
last inspected over 120 s ago (criminals 30 s). A new target is searched with the
campaign's pat-down probability (lerp from maximum to minimum by the location's normalised reputation; 0.2 outside
a campaign; always for criminals), else it counts as inspected. Value 50 while a search
runs, 0 while climbing. Every 5 s, in a safe hull: a target that openly wears or holds an illegitimate item
in sight gets a search at once.

Search: priority 59, or 0 while either hull is unsafe. Go to the target; say
`dialogcheckstolenitems` (`.criminal`); hold it for 5 s (beyond the grab distance walk after it,
beyond twice that or out of sight go to it again; `…holdstill` when it moves); then nothing found →
`…nostolenitems` (`.criminal`), done; found → `…warn`, wait 5 s (criminals 3 s). Items still carried: a
bot drops them (`…comply`); a player → `…arrest` (`.criminal`), arrest objective that ends when nothing illegitimate is
carried, reputation loss per item. All gone → `…comply`. The guard fetches the items
(base priority 10).

### 17.7 Explore outside

Never given by the wheel; events use it. Priority 65 while allowed. Every 10 s in an outpost level: a mission that forbids trips (a
monster mission, or an encounter with a vessel of its own, that is not dealt with) →
`DialogNotSafeToGoOutside` (120 s) and nothing else. Start: outside → return; health under
90 % or anything to treat → done; else a random level waypoint outside every hull, 1000–10 000 px away, as a go-to
(up to 3 tries from inside); none → done. After 150 s outside it turns round, and no new fights are started. The way
back is a return (§ `ai-human.md` 16) to the submarine it left; inside again → done.

### 17.8 Gardening (`AIObjectiveGardening`, loop over planters, and one per plant)

Bots water, fertilize and pull out dead plants. They do **not** sow (switched off in the original,
which leaves the choice of plants to the player) and do not gather fruit: that lies on the floor and
is a matter of cleaning up (§17.3).

- Flags of the loop: walks, both hands, no reports needed, own team's submarines, ignore list
  cleared every 30 s. Of the objective for one plant: walks, submarines of friendly NPCs too.
- **Valid planter**: not ignored by AI, interactable, not in somebody else's inventory, placed, in a
  hull, in a submarine the bot may work in and that is connected to its own; for the player's crew
  not in an outpost; something is planted; no fire and no active enemy in the room.
- **Levels**: water level `w = (water fraction − too-dry) ÷ (overwater − too-dry)` and
  fertilizer level `f` alike, with the thresholds of the plant (`growables.md` §2.1).
- **Priority of a planter**: 0 without plants; the lowest order priority (60) as soon as a dead plant
  is met (slot order); else the largest over its plants of `lerp(100, 0, (w + 1) ÷ 1.5)` when
  `w < 0.5`, and the same with `f` (fraction clamped to 0…1). A plant that lives only under water
  (dryness damage > 0 and too-dry threshold > 0.95) is not watered: the bot says
  `dialoggardening.plantnotsubmerged` (30 s per kind). The objective multiplies it by
  max(1, devotion ÷ 10). The loop's target value is the sum.
- **Work** every 5 s (first after 5 s; standing still meanwhile). For each plant in slot order the
  first thing to do:
  1. dead → `dialoggardening.uproot` (10 s), get the seed item (§11) out of the planter; when the bot
     has it, the seed is destroyed and the objective is done;
  2. `w < 0.5` → with something tagged `wateringcan` in the inventory: go to the planter (close
     enough = 0.8 × reach of the tool, §5.8), say `dialoggardening.waterplant` (120 s), operate the tool on
     the planter (equipped) until `w > 0.75`; without: `dialoggardening.findwateringcan` (60 s) and get
     one, then work at once;
  3. `f < 0.5` → the same with `fertilizer`, `…fertilizeplant`, `…findfertilizer`.
  Nothing to do → done, but an order for one planter goes on.
  Lines about a plant have their own interval per seed item; `[plantname]` = the grown plant's name.
- **Tool on a planter** (§5.8 with these differences): too close is also `|v.x| < 0.2 × reach`; no
  crouching; the cursor swings over the planter: x = centre + sin(t) × half its width, 10 px above
  its top; the 45° test does not count. After each use the operation reports "done" unless the
  planter's **absolute** water (fertilizer) is below the plant's overwater (overfertilized)
  **fraction** (`growables.md` §25 item 13), so what ends the work is the completion condition above.
  A bot's spray always reaches the planter it tends (`repair-tool.md` §6.6).
- Quirk: the priority of a planter is 0 as soon as nothing is below 0.5, and with it that of the loop.
  So the last thing a bot does ends at about 0.5, not at 0.75, whenever the objectives are sorted.

## 18. Autonomous objectives and orders

### 18.1 Autonomous objectives (install `Content/Jobs.xml`)

Created when the objective manager (re)builds its autonomous list (`ai-human.md`), each
with a start delay U(0, 0.5) s; `PM` in brackets.

| Job | Autonomous objectives |
|---|---|
| captain | fightintruders (1), extinguishfires (1), rescue (1), steer `maintainposition` (1), operatereactor `powerup` (0.1), fixleaks (0.1), refuelitems (0.05, outposts only) |
| engineer | extinguishfires (1), repairelectrical (1), rescue (1), fixleaks (0.75), operatereactor `powerup` (0.5), refuelitems (0.4, outposts), repairsystems (0.5), pumpwater `pumpout` (0.1) |
| mechanic | fixleaks (1), repairmechanical (1), extinguishfires (1), rescue (1), refuelitems (0.6, outposts), repairsystems (0.5), pumpwater `pumpout` (0.5), operatereactor `powerup` (0.3) |
| securityofficer | fightintruders (1), rescue (1), extinguishfires (0.75), inspectnoises (0.5), operatereactor `powerup` (0.2), fixleaks (0.1), refuelitems (0.05, outposts) |
| medicaldoctor | rescue (1), extinguishfires (0.5), operatereactor `powerup` (0.2), fixleaks (0.1), refuelitems (0.05, outposts) |
| assistant | extinguishfires (1), pumpwater `pumpout` (1), rescue (1), repairsystems (0.5), fixleaks (0.5), refuelitems (0.5, outposts), operatereactor `powerup` (0.4) |
| prisoner | escapehandcuffs (1) |

Orders that need a target item (`operatereactor`, `steer`) get a random matching item of the
bot's sub (unsynced). Both `repairsystems` and `repairelectrical`/`repairmechanical` create
repair-items instances; they coexist (§4.1 duplicate rule).

### 18.2 Order → objective (summary of the manager's mapping used here)

| Order | Objective |
|---|---|
| `fixleaks` | fix leaks (prioritised hull = target hull) |
| `extinguishfires` | extinguish fires |
| `repairsystems`, `repairmechanical`, `repairelectrical` | repair items (relevant skill = the order's appropriate skill: none / `mechanical` / `electrical`; prioritised item = target) |
| `pumpwater` | with a target pump: operate (option, override when the giver commands; completion self-dismisses); else pump water loop |
| `chargebatteries` | charge batteries (option) |
| `setchargepct` | operate the battery (override unless dismissed, completion within 0.05) |
| `rescue` | rescue all |
| `fightintruders`, `assaultenemy` | fight intruders (assault: other subs too) |
| `steer` | stores the sub's position to maintain, then operate (repeat) |
| `operatereactor`, `operateweapons`, other item orders | operate (repeat; controller for weapons); not created if the item is not interactable |
| `getitem` | get the specific item, no equip |
| `findweapon`, `prepareforexpedition`, `prepareforboarding` | prepare (§14) |
| `cleanupitems`, `loaditems`, `refuelitems` | §17 |
| `inspectnoises`, `escapehandcuffs` | §15, §16 |

Every created objective gets the order's identifier and its outpost-ignore flags.

## 19. Constants

| Name | Value | Where |
|---|---|---|
| Priority scale: idle / run / lowest order / highest order / emergency / max | 1 / 50 / 60 / 70 / 90 / 100 | `ai-human.md`; §1.2 |
| Non-order loop cap | 59 (90 for rescue-all with the bot as target) | §1.2, §8.1 |
| Base devotion rate / max devotion | 5 per s / 10 | §1.1 |
| Leak severity size range / outside multiplier / outside min | 0–200 px → ×1–10 / ×10 / 10 | §2.1 |
| Fix-leak "close" box / distance range / vertical weight | 200 × 100 / 3000 / ×3 | §2.2 |
| Fix-leak cooperation multiplier | 0.1 | §2.2 |
| Fix-leak max priority | 59 (prioritised) / 58 | §2.2 |
| Fixer quota rule | ratio ≤ 1, > 5 fixers, > 75 % of crew bots | §2.1, §4.1 |
| Welding fuel warnings | 0 → out, < 4 → low (condition > 1) | §2.2 |
| Repair-tool reach | `Range + BarrelPos.x + 2 × ArmLength(m)`; welder ≈ 186.07 px | §5.8 |
| Weld steering bands | > 0.75 reach (0.5 in water) closer, < 0.25 reach away | §5.8 |
| Weld facing tolerance / door stuck limits | 45° / 50 (no weld), 90 (give up) | §5.8 |
| Weld time-out / too far | 5 s in range / > 2 × reach | §5.8 |
| Leak "fully fixed" (weld operation) | every section damage < 0.1; races with the loop's target refresh + sync after gap removal | §2.3, §5.8 |
| Fire severity divisor | 500 px total width | §3.1 |
| Extinguish fires ignore-list clear | 30 s | §3.1 |
| Fire distance factor | same hull 1, visible 0.75, else DF(max 5000, at max 0.1, ×3) | §3.2 |
| Severe-fire skip | severity > 0.75 and distance factor < 0.75 | §3.2 |
| Extinguisher operate range | `< range` (in range), `< 1.2 range` (spray while approaching), go-to `0.8 range` | §3.3 |
| Extinguisher sweep | ± 0.5 rad, phase += 10 dt | §3.3 |
| Repair required success factor | 0.4 | §4.1 |
| Repair distance factor | DF(max 4000, at max 0.25, ×5) | §4.2 |
| Repair selected bonus / max reductions | 90 / 1, 2, 3 | §4.2 |
| Repair wait / condition check | 0.5 s / 1 s | §4.2 |
| Item repair weights | reactor 5, navterminal 5, engine 4, pump 3, junctionbox 3, oxygengenerator 2, supercapacitor 2, door 0.5, fabricator 0.5, medicalfabricator 0.5 | `Jobs.xml` |
| Operate: non-order value | 60 × PM, cap 59 | §5.1 |
| Component AI update interval | 0.2 s | §5.3 |
| Reactor refuel skill limit / auto-temp skill limit | DS > 0.3 / DS < 0.5 | §5.3 |
| Reactor refuel thresholds | output ratio 0.5; min condition = consumption × ((DS − 0.3) × 2)² | §5.3 |
| Repair-first threshold (machines operated by bots) | mean repairable DS > 0.4 | §5.3–§5.5 |
| Fuel rod warning | < 3 | §5.3 |
| Turret search intervals | 0.2 s (target), 1 s (none); LOS cache 0.5 s | §5.5 |
| Turret search radius / max aim ahead | 10 000 px / 10 m | §5.5 |
| Turret battery assist | recharge < 40 % of max | §5.5 |
| Turret ammo spawn cool-down (outpost NPCs) | 60 s | §5.5 |
| Battery AI target ratio / tolerance | 0.5 / 0.05 | §5.6, §7 |
| Pump ready | flow ≤ −99.9 % | §6 |
| Rescue vitality thresholds | 75 / 90 (self or ordered) | §8.1 |
| Rescue bleeding self-emergency | bleeding > 10 | §8.1 |
| Rescue distance | DF-like lerp(1, 0.1) over 5000, vertical ×2 (not in ruins) | §8.2 |
| Treatment delays | 0.5 s / 2 s after applying | §8.3 |
| Treatment reach | 100 | §8.2 |
| Prediction window | 10 s | §8.1, §8.3 |
| CPR suitability | −100 × oxygen when oxygen < 0 | §8.3 |
| Fight intruders target-update multiplier | 0.2 | §9 |
| Combat priority band | 91–100 | §10.2 |
| Combat distances | max 2000, close 300, melee 125, too close 100, floor 100, arrest 100 | §10.1 |
| Combat timers | weapon check 1 s, ignored weapons 10 s, cool-down 10 s, visibility 0.2 s, stand-up 5 s, arrest hold fire 10 s | §10.1 |
| Good weapon priority | 30 | §10.6 |
| Get item reach / max reach / not-found delay | 100 / 150 / 5 s | §11.1 |
| Get item items per tick | lerp(30, 300, invlerp(10, 100, prio)) | §11.2 |
| Get item nested factor | × 0.1 (0.95 for the contain target's container type) | §11.2 |
| Diving gear depth margin / min oxygen | 500 / 10 % | §12 |
| Contain item condition level default | 1 % | §13 |
| Inspect noises priority | 10, +10 per noise, cap 59; expiry 60 s; check 1 s | §15 |
| Escape handcuffs | first 60 s, then 7.5 s × U(0.75, 1.25); progress U[2, 5) per step, > 15 escapes; check 4 s | §16 |
| Cleanup / load items autonomous value | 49.5 | §17 |

## 20. Worked examples

All positions are in the Humpback's own frame (sub position at the origin); hull and item
numbers are the `.sub` ids. Values are rounded; "≈" marks values that depend on the
animation pose or on random draws. The item placer (`initial-supplies.md`) runs at round
start in single player, including the sub-editor test mode; outside the campaign it uses the
`notcampaign` placement entries.

### 20.1 An engineer welds a hull breach in the bilge

**Setup.** Crew bots: an engineer (`mechanical` 30, no welder; job items wrench,
screwdriver, fuel rod) standing at its spawn point 620, (−1112, 32), in the engine room
(hull 573, rect −2096,184,1392,256). No other bot fixes leaks (e.g. the mechanic is the
player). The reactor runs with fission > 1 (so the engineer's operate-reactor objective is
0), nothing else is damaged.

**Where the welder is.** Placement (hook): the welding tool's entry
`primary="engcab" amount="1" spawnprobability="1" notcampaign` puts one welder into the
only `engcab` container, the medium steel cabinet 442 (rect −827,112,87,187, centre
(−783.5, 18.5), engine room); the welding fuel tank's entry
`primary="weldingtool,flamer" spawnprobability="1"` (amount defaults to 1) puts one tank
(condition 200) into it, and its `engcab` entry 4–6 more tanks into the cabinet; the
welder's `secondary="supplycab"` entry adds a welder to each of the four supplies cabinets
(418, 555, 1028, 1029) with probability 0.2.

**Damage.** Section 3 of the bilge floor shell `shella0deg` (rect −352,−454,1091,96, max
health 200; `wall-damage.md` §14.1) receives 90 damage through the per-section form (a test
harness; a hammerhead bite would damage sections 1–5 instead). Ratio 0.45 → gap
(−74, −444, 116, 92), vertical gap (water flows up/down), centre (−16, −490), open
`0.35 × invlerp(0.1, 0.7, 0.45) = 0.20417`; it links the bilge (hull 570) and the outside.

**Target collection.** The leak must be reported to the engineer (it does not see the
bilge from the engine room; a report by any crew member that sees it, `ai-human.md`). At
the engineer's next fix-leaks target update (`T_upd = 1 / clamp(0.75 × U(0.75, 1.25),
0.1, 1)` ≈ 1.07–1.78 s) the gap passes §2.1 (breach gap, wall max health 200, open > 0,
linked to hull 570, Humpback is the engineer's sub) and becomes the only target.

**Priorities.** `size = 116` (vertical gap → width), size factor `1 + 9 × 0.58 = 6.22`,
`s = 6.22 × 0.20417 = 1.2699`, outside → `S = clamp(12.699, 10, 100) = 12.699`. Loop value
(n 1, f 0, one outside leak) = 12.699 → fix-leaks priority `59 × (12.699 × 0.75)/100 =
5.62` (devotion then adds up to `59 × 10/100 = 5.9` after 2 s as the current objective).
Child: `dx = 1096`, `dy = 522` → `D = lerp(1, 0.1, invlerp(0, 3000, 1096 + 1566)) =
0.2014`; `58 × 0.12699 × 0.2014 × 0.75 = 1.11` (below 12.699, so the loop keeps 12.699).
Idle is 1 → fix leaks becomes the current objective; its child fix-leak runs.

**Getting the welder.** No `weldingequipment` in the inventory → get-item child. The bot's
current priority is 5.62 (< 10) → 30 items examined per tick, no path checks. Candidates
(item priority × distance factor, `vMul` 5, at-max 0): the engcab welder
`DF = lerp(1, 0, (328.5 + 0)/10000) = 0.967` (|Δy| 13.5 ≤ 100 counts 0); supplies-cabinet
welders, if placed: 1028 → 0.823, 418 → 0.689, 1029 → 0.687, 555 → 0.681. The engcab welder
wins (the engineer starts walking to cabinet 442 as soon as the scan reaches it). Go-to:
close enough `max(100, 120 + 187/2) = 213.5`, end nodes within 150 px of the cabinet and
not on ladders. In reach, the welder is taken and equipped (both hands, `Any,RightHand+
LeftHand`); the get-item completes.

**Fuel.** The welder's container holds the `weldingfueltank` (tag `weldingfuel`, condition
200 > 0) → no refuel child.

**Path.** `reach = 150 + 35 + 2 × 0.533 = 186.07`. The go-to child targets the gap with
close enough 186.07 measured from the aim source and end nodes in the bilge (the hull that
lists the gap); the route engine room → central access passage → engineering → bilge is the
path finder's (`ai-pathfinding.md`). On arrival `|toLeak| < 186.07` → the operate child is
added (repair tool, operate target = the gap, require equip, any end node).

**Welding loop.** Each tick the repair tool's crew operation: crouch (`|v.x| < 100`,
`v.y < 0`), steer closer while `dist > 139.6`, away while `dist < 46.5`; in range: cursor at
the gap centre plus the `dist/2` sweep vector, aim and shoot held, direct use. Fix-leak
priority is now 58 (operate child exists, it is the loop's current child), the loop ≈
`59 × clamp((10 + 58 × 0.75)/100) = 31.6`. `DS = (30 − 50 + 100)/200 = 0.40`: each use
succeeds with probability 0.8 (`U(0, 0.5) ≤ 0.4`) and removes `2.0 × 0.4 = 0.8` damage from
the section it hits. From the second welding tick on there are two uses per tick (§1.3): if
every ray hits section 3 (pose-dependent, see UNVERIFIED 2), the expected repair is
1.28/tick; the gap is removed when damage < 20 after ≈ 55 ticks (≥ 44 at best: 70/1.6)
≈ 0.9 s, well within the 5 s time-out. Welding goes on after that (§2.3): the section
is below 0.1 about 16 ticks later (≈ 70 ticks in all, ≥ 57 at best ≈ 1.2 s), unless the
fix-leaks loop's next target refresh and sync fall inside those 16 ticks (then welding
stops with 0.1–20 damage left and no line). Fuel: −1/s through the item path, plus
−1/s on each failed direct use → ≈ 1.2/s, ≈ 1.4 of 200 units. The welder's user gains `mechanical` from wall repair: 0.1 per repaired
damage point (base 9.0 for 90; `wall-damage.md` §5 step 9, `character-info.md` §4.6).

**Completion** (usual case, §2.3). With the gap removed and every section < 0.1 the crew
operation reports "fixed" and the engineer says `DialogLeaksFixed` ("bilge"; no other
outside gap open into hull 570). The operate child completes → fix leak has no child, its
completion test sees the gap removed → completed → the gap is removed from every crew
bot's reported set; no targets remain, the
fix-leaks priority falls to 0, and idle (or the next objective) takes over. The welder
stays in the engineer's inventory (unequipping is the idle/AI controller's business).

### 20.2 A mechanic puts out a fire in the medbay

**Setup.** Mechanic bot at (−40, −208) (spawn point 625, engineering hull 569). A fire in the
medbay (hull 581, rect −256,184,720,256, room `roomname.medbay`): left x 50, width 100,
height 50, base on the floor (−72): top-left (50, −22). `R = 10√100 = 100`, flame height
300. The fire is reported; the medbay is not among the mechanic's visible hulls.

**Priorities.** `F = 100/500 = 0.2` → loop value 20 (100 if visible) → loop priority
`59 × 0.2 = 11.8` (59 if visible). Child: not in the damage box; distance factor with the
Y-for-X quirk: self = (−208, −200) (the bot's Y, the Y of hull 569's centre), target = medbay
centre (104, 56): `|Δx| = 312`, `|Δy| = 256 → 768`, `d = 1080` → `lerp(1, 0.1, 0.216) =
0.806` → `100 × 0.2 × 0.806 = 16.1` (< 20, the loop keeps 20). Not severe (0.2 ≤ 0.75).

**Extinguisher.** None carried → get item `fireextinguisher` (stealing allowed, unsafe
hulls 0.1). Current priority 16.1 → `(int) lerp(30, 300, 6.11/90) = 48` items per tick, no
path check. Candidates: extinguisher 437 in bracket 436 (centre (−552, 53), hull 571):
`|Δx| 512`, `|Δy| 261 → 1305`, `DF = 1 − 0.1817 = 0.818`; extinguisher 439 in bracket 438
(centre (722, 284), docking port 562): `762 + 2460` → 0.678. → 437 (bracket close enough
`max(100, 120 + 51) = 171`). Taken into both hands.

**Approach and spray.** In hull 571 near x −552: `xDist = 602`, hull centres both at y 56 →
`yDist = 0`, `dist = 602 ≥ 500` → move closer (go-to towards the fire's top-left, close enough
400, requires seeing the medbay). Once `dist < 600` with the medbay visible the bot sprays
while walking (forced walk); from `dist < 500` it is "in range" and keeps walking with the
go-to until within 400. The ray (range 500 from the barrel) is sampled every 10 %; samples
inside the fire's box (x ∈ [−50, 250], y ∈ [−72, 278]) collect it. Two uses per tick →
−2 px width per tick (120 px/s) against +20 px/s growth (oxygen ≥ 20 %): the 100-px fire is
gone in ≈ 1.0 s of effective spraying; the use that removes it (width < 1) triggers
`DialogPutOutFire` ("Medbay"). The extinguisher loses 2 condition per second of item-path
use. The hull has no fire → the child completes; the target is removed from the reported
sets; the loop drops to 0.

### 20.3 A mechanic repairs a broken pump (cf. `repair.md` §15.3)

**Setup.** Humpback ballast pump 404 (`pump`, tags `pump,light,ballast`, centre (1705, −280),
ballast tank 1, hull 566) at **40 %**; the tank is drained. Mechanic bot (`mechanical` 50,
wrench in inventory, not equipped) at (−40, −208).

**Reports.** 40 % is not below the report threshold `80 / 2 = 40` (strict), so no bot reports
the pump and the mechanic's autonomous repair objectives never see it. (At 39 % it is
reported; the autonomous `repairmechanical` loop would then reach ≈ 19.7, see below.) The
player gives the mechanic the order **repairmechanical** (no target): order targets need no
reports.

**Priorities.** Order loop: value `Σ(100 − 40) = 60 ≥ 1` → the order priority (69 for the
top-ranked order, `ai-human.md`). Child repair-item: `D = lerp(1, 0.25, 1745/4000) = 0.673`
(|Δy| 72 ≤ 100 counts 0); required success 0 (ordered); `P = 100 × 0.6 × 0.475 = 28.5`
(`succ` = the pump repairable's degree of success at skill 50, `repair.md` §15.3); weight 3
(`pump`); not selected → `max 57`; priority `57 × clamp(0.285 × 0.673 × 3) = 32.8`.
(Autonomous at 39 %: loop value `100 × 0.61 × 0.475 = 29.0`, child `57 × 0.585 = 33.3` > 29 →
loop `59 × 0.333 = 19.7`.)

**Act.** The pump's repairable requires `wrench` *equipped* → get-item child for `wrench`:
found in the own inventory, taken into the hands the same tick, completed. No repair tool
(the wrench has none). Not in reach → go-to the pump (close enough `max(0, 120 + 200/2) =
220`; diving gear only if the tank floods, `ai-human.md`). In reach: wait 0.5 s (30 ticks),
face the pump, interact with the use key → selected; **start repairing** (action Repair):
the success roll fails with 5 % (lacerations 5 and stun 4 on both hands, nothing starts; the
bot calls start again on the next tick it can act). Once it is the fixer, progress follows
`repair.md` §7.4: **558 ticks (9.3 s)** from 40 to 100 %. While repairing, the child's
priority is `58` (selected bonus 90 → clamp 1); the condition check every second sees a
rising condition. At 100 % the repairable deselects the pump and stops the fixer
(`repair.md` §7.5; skill gain as there); the next AI check completes the child without the
`DialogItemRepaired` line (quirk §21). The target leaves the loop; the order objective stays
with value 0.

### 20.4 A security officer fights a crawler with a weapon from the armory

**Setup.** Security officer bot (`weapons` 45) at (872, 32) (spawn point 617, command room
564), inventory: handcuffs, diving knife (melee 25), stun baton (melee 35, stunner) whose
battery is flat (condition 0). A crawler (vitality 80, no health regeneration) is in the
medbay at (200, −30); the medbay is visible from the command room. Armory cabinet 417
(`armcab`, `secarmcab`; centre (919, 275), armory hull 563) holds, from the non-campaign
placement: SMG (empty), shotgun (empty), rifle, machine pistol, 1–2 stun guns, one SMG
magazine (filled), shells, rifle bullets, darts, grenades (no combat priority) and possibly a
flamer / grenade launcher (20 % each).

**Reaction.** The officer's report pass spots the crawler (valid intruder) and, not
fighting yet, gets a combat objective, Offensive because the bot has a fight-intruders
objective (`ai-human.md`); fight intruders (security →
value 100) also targets it. Combat priority: halved distances 336 / 31 →
`D = invlerp(3000, 0, 336 + 155) = 0.836` → `91 + 9 × 0.836 = 98.5`.

**Arming.** Weapons in the inventory: knife 25; baton: empty → `35 × 0.5 = 17.5`, then
"melee stunner that cannot stun" (no charged battery) → its attack damage ≈ 4; knife wins
(25). The knife's raw combat priority 25 < 30 and the crawler is not within 300 → seek
weapon (get item `weapon`). The knife is equipped this tick (operate step). Candidate
priorities (§10.6; the current weapon, the knife, is in a hand → empty candidates × 0.75):
SMG `80 × 0.75 = 60 − (50 − 45) = 55` → 0.55; shotgun 0.55; machine pistol `52.5 − 5` →
0.475; rifle `52.5 − 15` → 0.375; stun gun `30` → 0.30 (flamer 0.325, grenade launcher
0.4125 if present). No side or floor penalty (the cabinet lies right of the officer, the
crawler left; the crawler is on the same floor). × distance factor to the cabinet
`1 − (47 + 5 × 243)/10000 = 0.874` → SMG and shotgun 0.481. The bot's priority is ≥ 50 →
candidates with path checks; `(int) lerp(30, 300, 0.984) = 295` items per tick. Equal
values keep their item-list order (≤ 16 candidates: stable sort): the one the placer spawned
first wins — assume the SMG. Path to cabinet 417 (armory above, via the ladder) → take and
equip the SMG.

**Ammunition.** Next weapon check (≤ 1 s): the two-handed SMG pushed the knife out of the
hands, so SMG `80 × 0.5 − 5 = 35` beats the knife (25); it is
the good ranged weapon. Empty → reload finds no `smgammo` in the inventory → seek
ammunition: contain the ammo into the SMG, count `1 × 1`; get item `smgammo` (inventory not
checked) → the magazine in cabinet 417 (distance factor ≈ 1) → taken, put into the SMG.

**Engaging and firing.** Next check: loaded. Engage: follow go-to with close enough 1000 →
the officer is already within it (≈ 680 px). Attack: visible (0.2 s checks); the aim timer is
the largest of the construction value U(1, 1.5) s, the 0.5 s weapon switch and the equip
U(0.2, 0.4) s, counted down only in the attack step; then, with the SMG within 45° of the
crawler and no friendly limb on the line, the bot crouches (not moving), holds shoot and uses
the SMG; the gun's own fire interval (0.19 s, hold-trigger) limits it to ≈ 5.3 shots/s
(`handheld-weapons.md`). Each hit deals gunshot wound and bleeding 12.5 each scaled by the
weapon (`handheld-weapons.md`, `character-health.md` §5.5); the crawler (80) goes down after a
handful of hits (≈ 1 s). Eliminated → completed; `DialogTargetDown` only if it is unconscious
rather than dead; the SMG is held, so the "unequip after combat" rule does nothing (§21). The
fight-intruders target is removed.

### 20.5 A medic treats a bleeding crewmate

**Setup.** Medic bot (`medical` 45; inventory: one bandage, morphine, syringe gun) at
(136, 32) (spawn point 616, medbay). The mechanic bot at (−40, −208) (engineering) has
`bleeding` 30 on the torso and nothing else; bloodloss stays below its activation threshold
5 in this example (`character-health.md` §8).

**Vitality factor.** `100 − 2 × 30 = 40`; bleeding's predicted strength (no running effects)
30 → vitality decrease `lerp(2, 4, 0.5) = 3` × torso multiplier 2 = 6 → `VF = 34` (< 75,
bleeding 30 ≥ threshold 10 → valid for the medic; invalid for every non-medic bot, and the
mechanic's own rescue-all yields to the medic: value 100 → priority 0).

**Report.** The mechanic reports itself every second; each report adds it to one more crew
bot's reported set (its own first), so the medic receives it within a few seconds (§1.2), or
at once when it sees engineering.

**Priorities.** Medic loop: `100 − 34 = 66` → `59 × 0.66 = 38.9` (+ devotion). Child:
`|Δx| 176`, `|Δy| 240 × 2 = 480` → `D = lerp(1, 0.1, 656/5000) = 0.882`;
`90 × 0.66 × 0.882 = 52.4` (< 66, the loop keeps 66).

**Treatment.** Go-to the mechanic (close enough 100). In reach: `DialogFoundWoundedTarget`;
both bots stop steering. Treatment evaluation: `cpr = 0`; for bleeding on the torso the
bleeding prefab's treatment map gives the bandage `30 + 30 = 60` (its `type="bleeding"`
entry counts for both the identifier and the type, `afflictions.md` §8) →
`60 × 30 = 1800`, over-treatment `60/30 = 2` → 900; the bandage is in the medic's inventory;
`total = 900 × max(30, 30) = 27 000 > 0` → hold the mechanic and apply the bandage to the
torso: `DS = (45 − 40 + 100)/200 = 0.525 > 0.5` → always `OnSuccess`: bleeding −1.5/s for
20 s (plus its own −0.1/s decay); `OnUse` empties the bandage, which is removed. Timer 2 s.

**After 2 s.** Bleeding 26.8; predicted `26.8 − 1.5 × 10 = 11.8 ≥ 10` → still suitable, but
the medic has no bleeding treatment left and the mechanic is conscious. Whole-body
suggestions → `DialogListRequiredTreatments` with the treatments that exist somewhere
(bandages placed in supplies cabinets: entry `secondary="supplycab"` 1–2, probability 0.5
each) → a get-item child for every positive treatment the medic lacks, priority = its value.
**Outcome.** `B(t) = 30 − 1.6 t`; `VF ≥ 75` once `2B ≤ 25` (predicted strength already 0):
`t = 10.94 s`. At the loop's next target update (≤ 1.25 s later) the mechanic is no longer
a target and the sync (≤ 1.1 s) drops the rescue objective together with its get-item child —
so the medic usually stops mid-way without the `DialogTargetHealed` line (the rescue's own
completion test is skipped while a child exists). If no bandage exists anywhere
(nobody else carries one either), the list is empty and the get item is not
created; with `cpr = 0` the rescue is abandoned with `dialogcannottreatpatient` (the
probability is 1/16 when the four supplies cabinets are the only other source).

## 21. Edge cases and quirks (reproduce)

1. **Two tool uses per tick** (§1.3): welding and extinguishing bots use the tool through
   the held inputs (previous tick) and directly; the direct use skips the contained-item
   check and, on success, the `OnUse` effects (no fuel or extinguisher condition used).
   Repairing an item with a tool (§4.2) uses it once per tick (no shoot input).
2. Repair-tool reach adds the arm length in metres to pixel values (≈ +1 px).
3. Removing the gap does not stop welding: fix leak's completion test is skipped while
   its operate child exists. Welding ends when the whole wall is below 0.1 (line spoken),
   at the 5 s time-out, or when the loop's next target refresh + sync drops the child
   (0 to ≈ 2.4 s after the removal). Do not refresh/sync the loop every tick (§2.3).
4. A welder holding an oxygen tank (accepted by its container) counts as unfuelled for fix
   leak (only `weldingfuel` counts) and the tank is removed by the refuel child.
5. Extinguish-fire distance factor uses the bot's **Y** as its x coordinate (§3.2).
6. Fires are approached and aimed at by their **top-left** corner (fire position).
7. The "severe fire" skip tests the raw room-name identifier for `reactor`, `engine`,
   `command` (vanilla hull names are `roomname.*` identifiers).
8. `DialogItemRepaired` never plays in the normal flow (deselection happens first).
9. The reactor's "out of fuel → done" never fires (flag set later in a callback).
10. Turret crew search compares a candidate's raw squared distance with the previous
    winner's `d² / priority`.
11. Combat: the empty-weapon factor (0.75 / 0.5) depends on whether the **current**
    weapon is held, not the evaluated one; the seek-weapon test uses the weapon's raw
    combat priority (< 30), not the evaluated value.
12. Combat: the post-combat unequip skips weapons that are held in the hands (it only acts
    on non-held weapons), so bots keep their gun in hand.
13. Combat: for player-team bots (and anyone fighting intruders or with cool-down) the
    stored enemy distance is refreshed only in the attack step; before the first attack it
    is 0, so the 2000-px escape rule and the aim spread use a stale value.
14. Get item: when a batch ends exactly at the last list index, the last item is never
    examined; without path checks an early best target sends the bot walking and a later
    better item does not redirect the running go-to.
15. Get item compares the **absolute** condition with its target condition; contain item
    compares the **percentage** with its condition level and passes that number to get item.
16. Candidate sorting uses .NET's list sort: stable for ≤ 16 entries (insertion sort),
    unstable beyond (introspective sort) — ties must follow the same algorithm.
17. Pump water: `pumpin` uses the `pumpout` value formula and readiness; `ballast` pumps are
    never targets; the children do not get the loop's priority modifier.
18. Reports add a problem to **one** more crew bot per reporter per second (§1.2).
19. Repairable items are reported only strictly below half their repair threshold (40 % for
    the default 80): an item at exactly 40 % is invisible to autonomous repairers.
20. Rescue all: a non-medic bot does not even treat itself while an active medic is aboard.
21. Rescue: its own completion test does not run while it fetches items; the loop's sync
    usually drops it instead (no "healed" line).
22. Repair item: the first condition check happens immediately (previous value 0); the
    "required item" get-item children are added without the once-only guard; the repair
    tool chosen is the last matching inventory item.
23. Fix leaks never clears its ignore list by timer (only on reset, e.g. re-selection),
    unlike extinguish fires and fight intruders (30 s).
24. The autonomous captain steer objective never overrides (not commanding): it only turns
    the autopilot on and then has priority 0.
25. Operate `powerup`: priority 0 while the reactor is on with fission > 1, so bots do not
    stand at a running reactor.
26. Escape handcuffs and sonar reports draw from the unsynced stream; reports and speech are
    hooks and must not consume synced draws.

## 22. Test plan

Hand-written fixtures only (minimal sub with hulls, a wall with sections and breach gaps,
items with `Repairable`, `RepairTool`, `ItemContainer`, `Pump`, `PowerContainer`,
`Reactor`, `Steering`, `Turret`; minimal character and affliction prefabs; a fake objective
framework where `ai-human.md` is not implemented yet).

1. **Distance factor** helper: the 100-px vertical dead zone, `vMul`, both clamp directions.
2. **Fix leaks**: target validity (door gap, open 0, no links, foreign sub, ignored section,
   max health 0); severity table (room-to-room vs outside min 10, size by orientation);
   target value with 0/1/6 other fixers and order ratio; child priority (close box,
   doubling, cooperation 0 / 0.1, operating → max); act sequence (get tool, oxygen tank
   treated as no fuel, refuel abandon → abandon, crouch box, go-to abandon "too far" vs
   retry); completion only via the operate child.
3. **Weld crew operation**: reach value (186.07 with the human arm data); steering bands;
   door stuck 50/90; friendly in line; time-out 5 s; operation "fixed" only when all
   sections < 0.1; after gap removal welding continues until wall done / time-out / loop
   drop (§2.3): with fixed loop timers check both outcomes (line spoken and section < 0.1;
   drop with ≈ 19 left and no line);
   two uses per tick and fuel consumption only on the item path / failures (seeded
   unsynced stream).
4. **Extinguish**: severity, visible → 100, Y-for-X distance factor, severe-fire skip with
   room names, enemy in hull, damage box, move/operate matrix, two uses per tick → 120 px/s,
   `DialogPutOutFire` on removal, 30 s self reset.
5. **Repair items**: validity incl. "repaired by another" (player fixer, ordered/unordered
   bots, skill comparison); value 100 while repairing; required success 0.4; child priority
   with weights and selected bonus; required items → get item; tool fuel; 0.5 s wait; start
   repairing each tick until fixer; condition check abandon; no repaired line.
6. **Operate item**: priority rules (reactor last user player, shutdown when off, powerup
   conflicts, steering autopilot/captain, unsafe hull, operated by another incl. helm
   comparison); act (controller missing, operate-target conflict, select vs go-to, equip
   loop); repeat/completion condition.
7. **Component operations**: reactor (refuel limit 0.3, min condition formula, 0.2 s gate,
   repair first, auto temp below 0.5, blowup, shutdown, player keeps control); steering
   options and docking toggle; sonar grouping; turret power/battery assist, ammo loading
   counts and lines, target search (both quirks), lead aim scaled by DS, ice spires, fire
   gate; battery ratio/rounding/tuned; pump options.
8. **Pump water / charge batteries**: candidate lists, readiness, values, ballast exclusion.
9. **Rescue**: vitality factor (bleeding, oxygen, predicted decrease, non-vitality
   afflictions), validity matrix (medic only, unsafe hull, busy bot targets, enemies, own
   damage), thresholds 75/90, self emergency (bleeding > 10, halving, cap 90); treatment
   choice ordering, over-treatment factor, target inventory only when incapacitated,
   bandage map 60 vs max 30, CPR selection, item listing and get item, abandon lines;
   §20.5 timeline (`VF ≥ 75` at 10.94 s).
10. **Fight intruders / combat**: target validity; value with/without security; arrest for
    escorted; combat priority band; arming with the §20.4 inventory (knife 25, flat baton
    ≈ 4, seek weapon); candidate priorities 0.55 / 0.475 / 0.375 / 0.30 × 0.874; ammo seek
    count; engage close-enough per weapon; melee reach/crouch; ranged angle and friendly
    block; reload timers; retreat and back-off vector; arrest step; completion and
    abandonment (2000 px, outposts, cool-down).
11. **Get item**: inventory first; access and ignore rules; batch size; priority factors
    (nested 0.1 / 0.95, condition, combat evaluation); path checks one per tick; last-item
    quirk; spawn fallback; 5 s abandon; whole stack; equip retry.
12. **Find diving gear, contain item, prepare, inspect noises, escape handcuffs**: the rules
    of §12–§16 with seeded unsynced draws.
13. **Parity (install, `#[ignore]`)**: Humpback with the §20.1 setup: the engcab welder is
    chosen; the bot reaches the bilge and the gap is removed within ≈ 1 s of welding (range
    ≥ 44 ticks); §20.2 fire out within ≈ 1 s of spraying; §20.3 558 repair ticks after the
    0.5 s wait; §20.5 bandage chosen and the patient released at ≈ 10.9 s.

## UNVERIFIED (needs the running game)

1. **Double tool use by bots.** Check: in single player on the Humpback, damage a wall
   section to 90 (`damagewall`-style console or a debug command), let an engineer bot with
   `mechanical` 30 weld it with debug draw on and count the ticks from the first spark to
   the gap's removal: ≈ 55 ticks (two uses per tick) vs ≈ 110 ticks (one). Same for an
   extinguisher bot on a 100-px fire (≈ 1 s vs ≈ 2.5 s).
2. **Which section the sweeping weld ray hits** (pose-dependent): watch the section
   damages (wall debug draw) while a bot welds section 3 of the bilge floor shell; record
   whether hits land on sections 2/4 (wasted, they are undamaged).
3. **Tie order of equal weapon candidates** (SMG vs shotgun in the Humpback armory):
   check which one a security bot takes in a fresh non-campaign round; it should be the one
   created first by the item placer.
4. Welding after the gap is removed (§2.3, derived): damage a Humpback outer wall
   section, order the mechanic to fix leaks and watch the section with the wall debug
   view; expected mostly: welding continues after the leak stops, the section ends
   below 0.1 and the bot says the leak-fixed line; sometimes it stops with up to ≈ 20
   damage left and no line.

## Decisions for the user

None.

## Findings for other specs

- `ai-human.md`: (a) reports add a target to only one crew bot per report call (first in
  character-list order whose objective accepts it), so knowledge spreads one bot per
  second per reporter; (b) the order-priority query returns 70 for objectives that are not
  current orders (prepare relies on it); (c) the abandon-parent-on-failed-child default and
  which objectives opt out (§1.2); (d) `ShouldActOffensivelyAgainstTarget`: weak target
  while the bot is above half vitality, or a fight-intruders objective/order, or forced.
- `ai-core.md`: a human bot clears all its inputs at the start of its AI update; the inputs
  it sets stay held until the next tick's control step, which uses held items — the basis of
  the double use (§1.3).
- `interaction.md` §10.1: note that bots also call component use directly (weld,
  extinguish) in addition to the held-input use.
- `wall-damage.md` §4.5 (repair tool row): a direct component use (AI) skips the fuel
  requirement and consumes no fuel on success; only the item path checks and consumes it.
- `repair.md` §12: refine — targets need a report (strictly below half the repair threshold)
  unless ordered; child priority includes the distance factor (at-max 0.25, ×5 vertical,
  4000), the job repair weights and the selected bonus 90; the loop value is 100 while the
  bot is repairing; the repaired line never plays; "repaired by another" compares orders and
  degrees of success (§4.1 here).
- `reactor.md` §11: the bot's reactor logic runs behind a 0.2 s timer; repair first when the
  mean repairable degree of success > 0.4; spent rods (0 %) are dropped and stored when no
  refuel is needed; the out-of-fuel "done" never happens.
- `turrets.md` §12: the crew operation (§5.5 here) shares the raw-`d²` vs `d²/priority`
  comparison quirk; check whether the auto-operate search has it too.
- `fire.md` §9.5: bots use a fire's top-left corner as its position for distance and aiming.
- `engine-steering.md`: the steer order stores the submarine's current position as the
  position to maintain when the objective is created; bots only enable the autopilot unless
  commanding.
- `medical-treatment.md` §2.2: the "AI rescue" entry point is §8.3 step 3 here (limb = the
  limb of the treated affliction; items may come from an incapacitated patient's inventory).
- `ai-core.md` timer table: the "scooter / exosuit checks" row belongs to the go-to objective
  (`ai-human.md` §15), not to this file.
- `character-info.md` §4.6: wall repair by a welder gains `mechanical` 0.1 per repaired
  damage point for the target section (confirm apply vs increase there).
- `ragdoll.md`: the arm length (upper arm + forearm from joint anchors × joint scale, in
  simulation units) is read by AI reach; human ≈ 0.533 m.

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Objectives/AIObjectiveFixLeaks.cs`
  (studying): "Gap targets, validity, leak severity, enough-fixers rule and order ratio.
  (spec: docs/specs/ai-objectives.md §2.1, §20.1)"
- `.../Objectives/AIObjectiveFixLeak.cs` (studying): "Cooperation, distance factor, act
  sequence (welder get, weldingfuel-only refuel, crouch, operate vs go-to), completion via
  the operate child. (spec: docs/specs/ai-objectives.md §2.2–§2.3, §20.1)"
- `.../Objectives/AIObjectiveExtinguishFires.cs`, `AIObjectiveExtinguishFire.cs`
  (studying): "Hull targets, severity, 30 s reset, priority with the Y-for-X quirk, severe
  fire skip, extinguisher fetch, operate/move matrix, two uses per tick. (spec:
  docs/specs/ai-objectives.md §3, §20.2)"
- `.../Objectives/AIObjectiveRepairItems.cs`, `AIObjectiveRepairItem.cs` (studying):
  "Validity, repaired-by-another, item target priority, job weights, required items,
  tool fuel, wait, start-repair loop, condition check. (spec: docs/specs/ai-objectives.md §4,
  §20.3)"
- `.../Objectives/AIObjectiveOperateItem.cs` (studying): "Priority rules, operated by
  another, act (controller, selection, equip), completion. (spec:
  docs/specs/ai-objectives.md §5.1)"
- `.../Objectives/AIObjectivePumpWater.cs`, `AIObjectiveChargeBatteries.cs` (studying):
  "Candidates, readiness, values. (spec: docs/specs/ai-objectives.md §6–§7)"
- `.../Objectives/AIObjectiveRescueAll.cs`, `AIObjectiveRescue.cs` (studying): "Vitality
  factor, validity, thresholds, treatment choice and application, CPR, item fetch. (spec:
  docs/specs/ai-objectives.md §8, §20.5)"
- `.../Objectives/AIObjectiveFightIntruders.cs`, `AIObjectiveCombat.cs` (studying):
  "Intruder validity and value; combat modes, priority, arming, weapon priority, reload,
  attack, movement, retreat, arrest, completion. (spec: docs/specs/ai-objectives.md §9–§10,
  §20.4)"
- `.../Objectives/AIObjectiveGetItem.cs`, `AIObjectiveGetItems.cs` (studying): "Search,
  priorities, path checks, spawn fallback, take/equip, completion. (spec:
  docs/specs/ai-objectives.md §11)"
- `.../Objectives/AIObjectiveFindDivingGear.cs`, `AIObjectiveContainItem.cs`,
  `AIObjectivePrepare.cs`, `AIObjectiveInspectNoises.cs`, `AIObjectiveEscapeHandcuffs.cs`
  (studying): "(spec: docs/specs/ai-objectives.md §12–§16)"
- `.../Objectives/AIObjectiveCleanupItems.cs`, `AIObjectiveCleanupItem.cs`,
  `AIObjectiveLoadItems.cs`, `AIObjectiveLoadItem.cs` (todo): "Hook level only. (spec:
  docs/specs/ai-objectives.md §17)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Machines/ReactorBase.cs`
  (append): "Crew AI operation. (spec: docs/specs/ai-objectives.md §5.3)"
- `.../Items/Components/Machines/Steering.cs`, `Sonar.cs`, `Pump.cs`,
  `.../Items/Components/Turret.cs`, `.../Items/Components/Power/PowerContainer.cs`
  (append): "Crew AI operation. (spec: docs/specs/ai-objectives.md §5.4–§5.7)"
- `.../Items/Components/Holdable/RepairTool.cs` (append): "AI reach and leak welding
  operation; direct use path. (spec: docs/specs/ai-objectives.md §1.3, §5.8)"
- `.../Items/Components/ItemComponent.cs` (append): "Degree of success formula, AI contain
  helper, AI update interval. (spec: docs/specs/ai-objectives.md §1.3, §13)"

## Implementation status (2026-12-21)

**2026-12-22 (parity audit P1: A2–A6, A11, A12):**
- §5.5 turrets: `sim/weapons/gunner.rs` (power, ammunition, targets, aim, line of fire) and
  `objectives/gunnery.rs` (loading, charging, repairing, lines). The creature records of earlier
  sessions are not saved (`Simulation::set_known_creatures`). Ice spires count as breakable when
  they damage by touch.
- §5.6, §7 batteries; §8 rescue (`objectives/rescue.rs`, `characters/health/treatment.rs`):
  changing the tank happens within reach without a contain child.
- §13 contain form of get item: the item is **carried to** the container (it was put in from afar
  before).
- §14 (`prepare.rs`), §15 and §17.6 (`watch.rs`), §17.3 (`stowing.rs`), §17.4 (`loading.rs`; since 2026-12-22 also the tag
  conditions of an effect), §17.5 (`scrapping.rs`), §17.7 (`trip.rs`; the missions tell the
  simulation through `Simulation::forbid_trips` whether trips are too dangerous).
- §9 `assaultenemy` also looks for enemies in connected submarines of others (`LoopKind::FightIntruders`).
- §17.8 gardening (`objectives/gardening.rs`, 2026-12-22).
- §10.8, §10.13: crouching while shooting and to reach somebody who lies.
Tests: `abyssal-sim/tests/bots.rs`; install `a_gunner_hits_a_monster`,
`a_doctor_brings_a_crew_member_back` (`tests/ai_install.rs`).

**2026-12-22 (parity audit A7, combat):** `objectives/combat.rs` follows §10.5–§10.13: the weapon
list with priorities, ammunition, lethality and skills (`sim/ai/arms.rs`), loading from the
inventory, fetching rounds and weapons (get item with a weapon priority; NPC rounds marked
`infinite` appear in the inventory), aim, reload and accuracy timers of the human prefab, the 0.2 s
sight check, melee and ranged rules, no shot through friends, backing off with a good gun, retreat
to the best hull, swimming away outside, orders to follow or wait kept while fighting, handcuffs
for outpost guards. Tests `a_bot_loads_its_gun_and_shoots`, `a_bot_does_not_shoot_through_a_friend`,
`an_unarmed_bot_fetches_a_weapon` (`tests/outpost_npcs.rs`). Not yet: the root-level arrest
approach and the way back of guards (§10.4), crouching while shooting, loading more than one round
per check (one round of a stack at a time, repeated by the check). Approximation: a spawned
oxygen tank or round is the first prefab that fits.

Go-to (§15 of `ai-human.md`), return and swimming: see the S2 note there.

**2026-12-22 (nav terminal):** §5.4 steps 1–4 and 6: taking over a terminal, repair first, skill
gain, undocking before a departure, the level start / level end / tactical destinations, the
ice-spire line; the `steer` order stores the sub's position for every option, and its navigation
options are valid in levels that connect two locations. Not yet: step 5 (sonar report). Install
test `ordered_pilot_sets_the_destination`.

**2026-12-22 (outpost reactions):** combat has the Arrest mode (§10.1): a stunner is preferred
(§10.11), hold fire with the two warnings
(`dialogarrest.firstwarning`, `dialogarrest.lastwarning`, friendly security only), the arrest
step of §10.9 when the enemy is knocked down within 100 px (confiscation of illegitimate items
and, from an offensive enemy, weapons; handcuffs from the enemy's or the bot's inventory worn
by the enemy; `DialogTargetArrested`), "eliminated" includes handcuffed and knocked down, the
friendly-outpost cool-down rule and the abandonment of §10.4 (outside / beyond 2000 px, friendly
NPCs then mark the enemy a criminal), the abort condition and callback of `ai-human.md` §6.3
(theft arrests). Not yet: the root-level arrest
approach after completion (the arrest step runs from the follow), the criminal mark on
deselection (applied when a friendly NPC opens fire). Get item (§11.1–§11.2): the item
access check (`Item.HasAccess`: the item's and its container's ID-card rules), locked
containers (`HasRequiredItems` of the direct and the root container), `donttakeitems`
on the direct container, `donttakeitemsunlessemergency` unless stealing is allowed, and
illegitimate items skipped for player-team bots (user report 2026-12-21: bots tried to take
items from containers they could not open). Tests `get_item_skips_locked_containers`,
`get_item_skips_illegitimate_items` (`abyssal-sim/tests/outpost_npcs.rs`).

Code: `sim/ai/objectives/` — fix leaks / fix leak (§2.1–§2.2; weld §5.8 without the
facing test, door-stuck checks and the friendly ray), extinguish fires (§3, with the
Y-for-X quirk and two uses per tick), repair items (§4; required items fetched with
get-item, repair started through `repair::ai_start_repair`), operate (§5.1, reactor
§5.3 power and automatic control without refuelling/repair-first, steering §5.4
autopilot and maintain position, pump §5.7), pump water (§6), fight intruders (§9)
and combat (§10, see above), get item and the contain form for welding fuel (§11.1–§11.3,
§13; searched in one tick without path-checked candidates or spawning). Install tests: `tests/ai_install.rs`
(mechanic welds a bilge breach when ordered, engineer powers up the reactor, idle
crew).

**Done 2026-12-21** (the weld keeps the removed gap's wall and position; `DialogLeaksFixed`/`DialogLeakFixed` by the other open outside gaps; loops refresh on `target_interval`; install test: the section ends at 0 with the line). Spec note: §10.4's example "0.1 → 8–13.3 s" cannot come from the formula (the clamp at 0.1 caps it at 10 s; test `loop_target_intervals`). Was required: welding must not stop as soon as the
gap is removed (§2.3). The loop must refresh its targets on its own timer and sync on its
own timer (`ai-human.md` §10), not every tick, and fix leak's completion test must be
skipped while its operate child exists (`ai-human.md` §9.4). Then the bot usually keeps
welding the section below 0.1 and says the leak-fixed line; only a loop drop within that
time leaves some damage (< 20; the install test now accepts that for some seeds and
requires the full weld for at least one).
Fix leak and the weld measure from the aim source (§2.2 steps 5–7, §5.8 step 2); item
go-tos use the §15.1 close enough (get item: at least 100). Install test
`bilge_breach_is_welded_without_stalls`: full bilge breach with no level, seeds 5 and 6,
welded in 11–14 s and no bot standing still on a task for 10 s.

**Escape handcuffs done 2026-12-22** (`sim/ai/objectives/escape.rs`, §16): autonomous for the
`prisoner` job, added at once to terrorists (`missions.md` §7.8). "Interactable" of the held
cuffs is not tested.

Upkeep fixes (2026-12-21, from the machines audit): repair items skips the repair
threshold, skill and "repaired by another" tests for an item that already has an objective
or is the bot's selected item (§4.1), so repairs run to 100 % and the item leaves the
reported sets; the reactor operation implements §5.3 step 2 (0.2 s gate, repair first,
need more fuel with `r × ((s − 0.3) × 2)²`, spent rods dropped, a contain child for the
container's containables, too much fuel; s = the operator's degree of success for the
item's required skills). Install tests: `reported_junction_box_is_repaired_to_full`,
`engineer_refuels_the_reactor`, `humpback_thirty_minutes_maintained`.

Spec review 2026-12-21 (Humpback seed 7): §12 is implemented only in a reduced form (find
safety fetches and wears a `deepdiving` suit through get item). The missing rules and the
required code changes (mask vs suit, gaps to outside, the has-gear test with the oxygen
source and depth, the oxygen-tank step, priorities, retries, lines, taking gear off) are
listed once in `ai-human.md` Implementation status, item 3 of that review.

Find diving gear done (2026-12-21): `sim/ai/objectives/diving.rs` (§12: inventory target
with suitable protection, a suitable suit for a mask request, a worn suit without usable
oxygen for a mask request, the gear search through get item with wear and the suit
priority 1000 / 0 / 1, the depth-failure memory, worn masks moved to a free slot after a
suit, the tank step through contain item at 10 % with remove-existing and the retry at any
condition, all lines from the install texts: `DialogGetDivingGear`, `DialogGetOxygenTank`,
`dialoglastoxygentank`, `dialogswappingoxygentank`, `DialogOutOfOxygenTanks`,
`DialogLowOnOxygenTanks`, `dialogcantfindtoxygen`) and the move-item form of §13 (walk to
a container and put a specific item in) used for stowing gear (`ai-human.md` §7.4). Get
item gained the options §12 needs: wear (occupants of the worn slots are moved out and
re-equipped later, `ai-core.md` §3.9), target condition and percentage level, item
priority, dangerous pressure (step 2 now abandons under unprotected lethal pressure), no
gear search for the go-to, remove existing for the contain form (empty items are removed
first, §13). Not yet: stealing rules, spawning for friendly NPCs. Prefab `BotPriority` and the
nested-item rule: done 2026-12-22 (`ItemPrefab::bot_priority`; test `the_crew_says_when_rods_run_low`).
Open points are listed in `ai-human.md` Implementation status ("Spec questions found while
implementing").

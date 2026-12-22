# Item damage, deterioration and repair (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: the **condition model** of items, every way a submarine machine loses condition
(spontaneous deterioration, electrical overvoltage, water, fire, explosions/EMP,
attacks, impacts, status effects), what "broken" means per component, and the
`Repairable` component completely: repair, the success roll and its electric
shock/laceration effects, the quick-time boost, sabotage, tinkering, forced
deterioration, its signal, its network state and its save state. Wall repair, the repair
tools (welder, plasma cutter), the repair interface layout, skill gain, talents, AI and
rendering appear only as **hooks**.

Related specs (read for the parts referenced here): `game-loop.md` (§3.3 item update,
§3.4 condition setter, §6 power phase, §9.2 network events), `power.md` (§3.5 changed
connections, §4.2 voltage, §5.1 consumption, §7 junction boxes, §8.5 relays, §11 hooks),
`pumps-vents-oxygen.md` (§3.6 power draw and the repair threshold), `engine-steering.md`
(§4.6), `reactor.md` (§3.2, §8, §9), `turrets.md` (§7.2), `doors.md` (§5.3, §7.3),
`signals.md` (§13), `status-effects.md` (§4, §16), `attacks-and-explosions.md` (§6.2,
§9.4, §9.6), `fire.md` (§9.2), `wall-damage.md` (§4.5), `interaction.md` (§3.4, §3.8,
§6, §7.2, §13), `random.md` (unsynced stream), `campaign-setup.md` (`RepairFailMultiplier`),
`map-entity-prefabs.md` (`<BrokenSprite>`), `submarine-format.md` (item load/save).

## Sources

Reference source (paths relative to the reference repo root; `S/` =
`Barotrauma/BarotraumaShared/SharedSource/`, `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`):

- `S/Items/Components/Repairable.cs` (everything in §2–§4, §7, §10)
- `C/Items/Components/Repairable.cs` (interface, quick-time boost, particles, repair
  sound, debug readout, client event read/write)
- `V/Items/Components/Repairable.cs` (server event read/write, initial event)
- `S/Items/Item.cs` (condition fields and setter, `MaxCondition`, multipliers,
  `AddDamage`, impacts, water check, `InWater`/`NotInWater` effects, load of
  `conditionpercentage`)
- `S/Items/ItemPrefab.cs` (`Health`, `Indestructible`, `DamagedBy*`, damage
  multipliers, `OnDamagedThreshold`, `AddedRepairSpeedMultiplier`, `CannotRepairFail`)
- `S/Items/Components/ItemComponent.cs` (`RequiredSkills`, `RequiredItems`,
  `HasRequiredItems`, `DegreeOfSuccess`, `ShouldCauseDeterioration`, `UpdateBroken`,
  `UpdateWhenBroken`)
- `S/Items/Components/Quality.cs` (quality stats)
- `S/Items/Components/Power/Powered.cs`, `PowerTransfer.cs`, `PowerContainer.cs`,
  `PowerDistributor.cs`, `S/Items/Components/Signal/RelayComponent.cs`,
  `LightComponent.cs` (in-use predicates, overvoltage)
- `S/Items/Components/Machines/Pump.cs`, `Engine.cs`, `Reactor.cs`, `OxygenGenerator.cs`,
  `Fabricator.cs`, `Deconstructor.cs`, `S/Items/Components/Turret.cs` (in-use and stress
  predicates, last-active-time writers, broken updates)
- `S/Items/Components/Door.cs` (door pick diversion), `C/Items/Components/Door.cs`
  (broken sprite ratio)
- `S/Items/Components/Holdable/RepairTool.cs` (item hits — hook)
- `S/Map/Explosion.cs` (`itemrepairstrength`), `S/Map/SubmarineBody.cs` (submarine
  impacts on items)
- `S/GameSession/GameModes/CampaignMode.cs` (bought item repair, repair cost),
  `S/Networking/RespawnManager.cs` (respawn shuttle reset)
- `S/Characters/SkillSettings.cs`, `S/Characters/CharacterInfo.cs` (skill gain — hook)
- `S/Characters/AI/Objectives/AIObjectiveRepairItems.cs`, `AIObjectiveRepairItem.cs`
  (AI — hook)
- `S/Map/Levels/Level.cs` (friendly-outpost level test, beacon reactor speed 0),
  `S/Items/Components/Machines/Steering.cs` (`velocity_x_out`/`velocity_y_out` values used in
  the Humpback timeline, §15.5)
- `C/Characters/CharacterHUD.cs`, `C/Items/Item.cs` (repair icon threshold, broken
  sprites, interaction visibility — hooks)
- `Libraries/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (`NearlyEqual`,
  `Percentage`), `S/Networking/Primitives/Message/Message.cs` (ranged integers)

Install data (1.15.40.0, read only): `Content/Items/**` (every `<Repairable>`, every
`InWater`/`OnFire`/`OnBroken` effect on repairable items, tools), `Content/SkillSettings.xml`,
`Content/Upgrades/UpgradeModules.xml`, `Content/Submarines/Humpback.sub`.

---

## 1. The condition model

### 1.1 Values

| Value | Definition |
|---|---|
| prefab health `H` | Item prefab attribute `health`, default 100, capped at 1 000 000 on load. Never changes at run time. |
| health multiplier | Instance property `HealthMultiplier` (saved), default 1, clamped to ≥ 0. Written by upgrades (`increasemaxcondition`: +0.2 per level). Its setter keeps the condition **percentage**: condition := new max × old percentage. |
| campaign condition multiplier | 1, except, when the item is created while a campaign is running: × the campaign's `OxygenMultiplier` for items tagged `oxygensource`, × `FuelMultiplier` for items tagged `reactorfuel`. The creation-time condition is multiplied by it once. Not saved. |
| max repair condition multiplier `m` | Instance property `MaxRepairConditionMultiplier` (saved), default 1, clamped to ≥ 0. Written by repairs (§7.4). Its setter recomputes the max but does **not** rescale or clamp the condition. |
| quality modifier `q(stat)` | 0 without a `Quality` component; otherwise the component's value for that stat × the quality level (0–3). Vanilla machines have no `Quality` component, so every `q` is 0 for them. |
| max condition `M` | `H` × health multiplier × campaign multiplier × `m` × (1 + `q(Condition)`). Recomputed whenever a factor changes and after every effective condition change. |
| condition `c` | 0…`M` (§1.2). |
| condition percentage | `c ÷ M × 100` (cached; refreshed with `M`). |
| default max condition | `M ÷ m`. |
| percentage relative to default max | `c ÷ (M ÷ m) × 100`; can exceed 100 when `m` > 1. Every repair-threshold test uses this one. |
| full condition | `NearlyEqual(c, M)` with relative tolerance 10⁻⁴ (`|c − M| ÷ (|c| + |M|)` < 10⁻⁴; exact equality or both near 0 also count). Cached. |

Changing the quality level of an item that was in full condition and whose `Quality`
has a `Condition` stat sets its condition to the new max.

Flags:
- **Indestructible**: per instance if set, else the prefab attribute `indestructible`
  (default false). Blocks every condition write (§1.2) and every attack (§5.5).
- **InvulnerableToDamage**: instance property (saved, editable), default false. Blocks
  attacks and every write that does not increase the condition.

### 1.2 Writing the condition (the setter)

Rules in order (extends `game-loop.md` §3.4, which summarises them):

1. On a multiplayer client a direct write does nothing; clients receive the value from
   the server's condition messages (§10).
2. A non-finite value is ignored.
3. Indestructible → ignored. Invulnerable and the value is ≤ the current condition →
   ignored.
4. **Welded doors** (the item has a `Door` whose welded flag is set) and a decrease
   `d = current − new` > 0: the weld amount is lowered by `d` first (weld setter,
   `doors.md` §6.1; clamped to 0..100). If the door is still welded afterwards (weld
   amount > 0, hysteresis), the write ends here: the condition is unchanged. Otherwise
   (the weld reached 0) the new value is lowered **again** by `d − weld before`, so the
   condition drops by `2d − weld before`, not by `d − weld before` (the original
   subtracts the remainder instead of restoring the absorbed part; reproduce). Example
   §15.4.
5. The condition is stored, clamped to [0, `M`].
6. If the **unclamped** new value is nearly equal to the last *recorded* condition
   (relative tolerance 10⁻⁶, absolute when one side is 0), stop here: the value stays
   stored, but nothing below happens (no percentage refresh, no broken transition, no
   network message, the recorded value is not advanced). Consequence: many tiny writes
   still accumulate, and the bookkeeping catches up at the first write whose distance
   to the recorded value is large enough. Quirk: a drop from a value below 10⁻⁶ to 0
   stores 0 without running the broken transition.
7. Refresh `M`, percentage and the full flag.
8. Crossing from > 0 to exactly 0: flag the item's power connections and their
   recipients as changed (`power.md` §3.5); **[client]** play every component's OnBroken
   sounds and stop their OnActive sounds; record the condition; run every component's
   "item broken" hook (no vanilla component overrides it) and then the item's
   **OnBroken** effects once (character none). Crossing from ≤ 0 to > 0 flags the
   connections again.
9. **[client]** Refresh the active sprite (broken sprites, §9).
10. **[server]** Queue a condition message (`game-loop.md` §9.2) when the value reached 0
    or `M` and differs from the last sent value (sent at once), or when it differs from
    the last sent value by more than 1, or when the full flag changed.
11. Record the new condition and the time of the change ("condition increased recently"
    = increased within the last second).

### 1.3 Load and save (hook, `submarine-format.md`)

Saved per item: `conditionpercentage` (= condition percentage at save time),
`HealthMultiplier`, `MaxRepairConditionMultiplier`, `InvulnerableToDamage` and the
component elements. On load the condition is `conditionpercentage` ÷ 100 × `M`; files
without it use the legacy absolute `condition` attribute (raised to `M` if the old value
was ≥ the prefab health, then clamped). The recorded and last-sent values start equal to
it. The deterioration delay, stress multiplier, forced-deterioration timer, fixer and
tinkering state are **not** saved (§11).

### 1.4 Damage entry points (summary)

| Entry | Who calls it | Rule |
|---|---|---|
| Attack on an item | projectiles, melee weapons, monsters (each filtered by its prefab `damagedby*` flag, §5.5); level triggers and `TriggerComponent`s whose triggerer is the item (no flag filter) | Indestructible or invulnerable → nothing (result 0). Else `a` = attack `itemdamage` × attack damage multiplier × prefab `itemdamagemultiplier` (default 1), × dt only if the attack's `duration` ≠ 0 (per-dt rule, `attacks-and-explosions.md` §6.2; projectiles, melee and monsters pass dt = 1, triggers their update dt); condition −= `a` through §1.2; if `a` ≥ prefab `ondamagedthreshold` (default 0) → the item's **OnDamaged** effects once (dt 1). Result = `a`. Example §15.4. |
| Explosion | `attacks-and-explosions.md` §9.4 | §5.4 (not through the attack path: `itemdamagemultiplier` and `ondamagedthreshold` are not used, no OnDamaged effects). |
| Direct writes | components, status effects (`condition` property), console | §1.2 only. |
| Impacts | item's own collisions, submarine impacts | §5.6. |

---

## 2. `Repairable` data

### 2.1 Attributes

All are read case-insensitively from the component element; the saved instance value
overrides the prefab value (`submarine-format.md`).

| Attribute | Default | Saved | Editable (range) | Meaning |
|---|---|---|---|---|
| `DeteriorationSpeed` | 0 | yes | 0–100 | Condition points per second while deteriorating (§4.4). |
| `MinDeteriorationDelay` | 0 | yes | 0–1000 | Lower bound of the random delay (s). |
| `MaxDeteriorationDelay` | 0 | yes | 0–1000 | Upper bound of the random delay (s). |
| `MinDeteriorationCondition` | 50 | yes | 0–100 | Spontaneous deterioration only while the condition **percentage** is above this. |
| `MinSabotageCondition` | 0 | yes | — | Sabotage target, percent of max condition. |
| `SabotageDeteriorationDuration` | 60 | yes | — | Forced deterioration after a completed sabotage (s). |
| `RepairThreshold` | 80 | yes | 0–100 | Below this (percent relative to default max) the item counts as needing repair. |
| `MaxStressDeteriorationMultiplier` | 1 | yes | 0–1000 | Cap of the stress multiplier. |
| `StressDeteriorationThreshold` | 0.5 | yes | 0–1000 | Stress at or above which the multiplier rises. |
| `StressDeteriorationIncreaseSpeed` | 0.1 | yes | 0–1000 | Rise per second. |
| `StressDeteriorationDecreaseSpeed` | 0.1 | yes | 0–1000 | Fall per second. |
| `FixDurationLowSkill` | 100 | yes | 0–100 | Seconds for a full repair at degree of success 0. |
| `FixDurationHighSkill` | 10 | yes | 0–100 | Seconds for a full repair at degree of success 1. |
| `SkillRequirementMultiplier` | 1 | yes | — | Scales every required skill level in this component (upgrade `decreaselowskillfixduration`: −10 % per level, together with `FixDurationLowSkill` −10 %). |
| `CauseDeterioration` | false | no | — | Writing true marks the item "in use" for the next 1 s (§4.1). |
| `header` | — | no | — | Text id of the interface title. Lookup chain (each step with the usual English fallback, `texts.md` §3.1): this element's `header` id → the item element's `header` id → this element's `name` attribute as a literal → empty string. **Never** the item's display name. Vanilla: 44 `mechanicalrepairsheader` + 16 `electricalrepairsheader`; the 20 header-less `Repairable` elements are the wrecked variants (`variantof`), which inherit their base's header, so every vanilla title resolves. |
| `Description` | "" | no | — | **[client]** Text under the title. A **literal**, shown as written (not looked up as a text id). No vanilla item sets it. |
| `showrepairuithreshold`, `airepairthreshold` | — | — | — | Legacy names: when present on the prefab component element, the first one found (in that order) is parsed as an invariant float and becomes `RepairThreshold` (a saved instance value still wins). |

Inherited component attributes used here: `selectkey` (vanilla `Action` → the `Use`
input), `msg`, `hudpriority` (`interaction.md`). The constructor forces `canbeselected`
true and the component **active**; signals never deactivate it (it ignores every
received signal).

Values are written by the save writer as for other components: editable properties
always, other saveable properties only when they differ from the default (so vanilla saves
show `MinSabotageCondition` only for the reactor).

### 2.2 Child elements

- `<RequiredSkill identifier="…" level="…"/>` (also `requiredskills`): integer level; a
  `name` attribute instead of `identifier` is a content error and the element is skipped.
  `inheritrequiredskillsfrom` on the component copies another component's list.
- `<RequiredItem items="…" type="Equipped|Picked"/>`: the tools (`interaction.md` §3.8).
  Vanilla: `wrench` (mechanical) or `screwdriver` (electrical), `Equipped`.
- `<StatusEffect>`: vanilla uses `OnFailure` (shock or laceration) and, on batteries,
  supercapacitors, the ethanol generator and turret loaders, an `InWater` drain (§5.2).
  Like every component effect they are also registered on the item (`status-effects.md`
  §4.2).
- `<ParticleEmitter>` / `<Emitter>` with `mincondition` (default 0) and `maxcondition`
  (default 100): **[client]** emits while the percentage relative to default max is in
  [min, max] (§9). `max < min` is a content error; the two are swapped.
- `<GuiFrame>`: interface frame (§8).
- `<Upgrade gameversion="…" RepairThreshold="…"/>`: version upgrades of saved values
  (`submarine-format.md`); vanilla engines set 80 for saves older than 0.20.7.0.

### 2.3 Run-time state (not saved)

| State | Initial | Notes |
|---|---|---|
| deterioration timer | random in [min delay, max delay] (unsynced draw, `random.md`) when the item has loaded | Redrawn after every completed repair and by the respawn reset. |
| forced deterioration timer | 0 | Set by sabotage (§7.10). |
| deterioration tick counter | 0 | §4.2. |
| stress multiplier | 1 | §4.3. |
| last active time | 0 | "In use until" time stamp (§4.1). |
| current fixer, current action, current repair item | none / None / none | Actions: None 0, Repair 1, Sabotage 2, Tinker 3. |
| tinkering duration, strength, powers-devices flag, "is tinkering" | 0 / 0 / false / false | §7.11. |
| "was broken", "was in good condition" | false | Completion bookkeeping (§7.5, §7.10). |
| last sent condition value and its string | — | `condition_out` cache (§3 step 3). |

### 2.4 Derived predicates

- **Below repair threshold**: percentage relative to default max < `RepairThreshold`
  (strict). Used by the power draw factor (`pumps-vents-oxygen.md` §3.6: the item's
  **first** `Repairable` decides), the interface, AI, HUD hints.
- **Below repair icon threshold**: percentage relative to default max <
  `RepairThreshold` ÷ 2. Used by the HUD broken-item icons and AI reports.
- **Repair degree of success** `d` for a character: no required skills → 1; no character
  → 0; otherwise the mean over the required skills of (character skill level − required
  level × `SkillRequirementMultiplier`), then `d` = (mean + 100) ÷ 2 ÷ 100. **Not
  clamped**: skill 0 against 55 gives 0.225, skill 200 against 40 gives 1.3. Character
  skill levels include their temporary modifiers (character spec).
- **Tinkerable** for a character: the character has the ability flag `CanTinker` and the
  item has an `Engine` or a `Pump` component, or the tag `turretammosource`; or the
  character also has `CanTinkerFabricatorsAndDeconstructors` and the item has a
  `Fabricator` or `Deconstructor` component.
- **Can tinker**: tinkerable and the character has no `tinkerexhaustion` affliction
  (any present instance blocks, since its strength never exceeds its maximum).

### 2.5 Construction-time adjustments

When a campaign is running while the component is created, the strength of every
affliction in its **OnFailure** effects whose affliction **type** is not `stun` is
multiplied by the campaign setting `RepairFailMultiplier` (`campaign-setup.md`: 0.5–5,
default 1) — so `electricshock` (type `stun`) and `stun` are never scaled, only `burn` /
`lacerations`. Items created outside a campaign keep the content values.

---

## 3. The `Repairable` update

The component is always active and its broken update is its normal update, so it runs
every tick in the item phase at its place in the item's component order (`game-loop.md`
§3.3 step 5; vanilla prefabs list it after the machine component). Order inside the
update:

1. **[client]** Visual part (§9): fake-broken timer, single-player start requests, damage
   particles, repair sound, quick-time slider (skipped entirely for hidden items).
2. "Is tinkering" := false (if the fixer's "tinkering powers devices" flag is set, this
   clears "powered by tinkering" on every powered component except batteries; §7.11).
3. **`condition_out` signal**: value = truncate toward zero of (`c` ÷ (`M` ÷ `m`) × 100),
   as a decimal string (the string is rebuilt only when the integer changes); sent on
   the `condition_out` connection every update, broken or not (`signals.md`).
4. **Stress multiplier** (§4.3) — once per component that reports stress.
5. **Forced deterioration timer**: if > 0, subtract dt; **[server]** when it reaches ≤ 0,
   send the component state event (§10).
6. **No fixer**: tick counter += 1; when it reaches 10, reset it and run the
   deterioration step with dt × 10 (§4.2). End of update.
7. **Fixer present** (the counter is frozen):
   1. Fix animation (`animation.md` §12.1 "using an item"): hand target = the item's
      world position, extra hand movement (0, 100 × ((`c` ÷ `M`) mod 0.1)) px, and
      **movement not allowed**, always (climbing or not, any action). So while fixing,
      the fixer's movement target is zeroed, they face the item and step or swim
      toward it only when it is beyond arm reach; the only exception is the general
      one in §12.1 (a selected secondary item whose controller has a fixed direction).
      It runs on every peer that reaches this step, before sub-step 3, so multiplayer
      clients animate their own and remote fixers too. (The "movement allowed unless
      climbing" rule in §12.1 belongs to timed picking, not to repair.)
   2. If the fixer has this item selected but no longer has the required items, the
      selection is cleared (also on clients).
   3. Multiplayer clients stop here.
   4. If the fixer no longer has the item selected, can no longer interact with it
      (`interaction.md` §3.4) or is dead: stop repairing (§7.7). End.
   5. If the current repair item is no longer held, pick the best held item again
      (§7.3).
   6. Tinker → §7.11. Repair → §7.4. Sabotage → §7.10.

---

## 4. Deterioration (spontaneous wear)

### 4.1 "In use"

The item deteriorates spontaneously only while **in use**, i.e. any of:
- forced deterioration is running (timer > 0) — this one bypasses the next two rules;
- (not in a loaded friendly outpost level, and not in the tutorial game mode — the
  tutorial check exists only in the client build, so it applies in single player) and:
  - the last active time is later than the current total game time, or
  - any component of the item reports "causes deterioration":

| Component | Causes deterioration while |
|---|---|
| any other component | never |
| any powered component not listed below (steering, sonar, minimap/status monitor, turrets, dischargers, …) | it has power: voltage ≥ its min voltage (`power.md` §4.2). The min voltage reads 0 when the component's power consumption is ≤ 0, so such a component **always** counts as in use, powered or not; whether the component is active does not matter |
| `Pump` | \|flow %\| > 1 (the pump's flow setting; with a target level it is recomputed in the pump's update) **and** active **and** has power (voltage ≥ min voltage) |
| `Engine` | \|current force `f`\| > 1 — the **smoothed** force of `engine-steering.md` §4.1, not the target force f\*; power is not required, but an unpowered engine eases `f` towards 0, so it stops counting once \|f\| ≤ 1 even with f\* = 100 |
| `OxygenGenerator` | current flow > 0.1 |
| `Reactor` | temperature > 0.1 |
| `PowerContainer` (battery, supercapacitor) | \|current consumption\| > 0.1 or \|current output\| > 0.1 |
| `PowerTransfer` (junction box, power distributor, docking port) | voltage > 0.1 |
| `LightComponent`, `Fabricator`, `Deconstructor` | never (explicitly) |

Last-active-time writers (time stamps in total game time):
- `CauseDeterioration` written true (status effects): now + 1 s. No vanilla content does.
- Fabricator while fabricating, deconstructor while powered and deconstructing: now +
  10 s (fabricator spec).
- Turret firing: the `Repairable` of the container holding the launched projectile: now
  + 1 s (`turrets.md` §7.2 step 8). This is how vanilla loaders wear.

What does **not** matter: the game mode (campaign, mission, sandbox, test), the
submarine's team or type (player sub, enemy sub, wreck, outpost module in a non-friendly
level), whether a character is near, and server settings (there is no server option for
deterioration; the campaign setting `RepairFailMultiplier` only scales the OnFailure
afflictions, §2.5). The friendly-outpost exclusion covers the **whole level**, so the
player's own submarine does not deteriorate while an outpost level with a friendly
(FriendlyNPC or Team1) outpost is loaded. Generated beacon stations set their reactor's
`DeteriorationSpeed` to 0 (level generation). Wrecks deteriorate by the normal rules but
their machines are usually unpowered and therefore not in use.

### 4.2 The deterioration step (every 10th update, with dt × 10)

Runs only when the item has no fixer (§3 step 6). With `D` = dt × 10 (1/6 s at 60
ticks/s):

1. Broken (`c` ≤ 0) → nothing.
2. Not in use (§4.1) → nothing (the delay does not count down either).
3. **Delay**: if the deterioration timer > 0 and no forced deterioration is running:
   **[authority only]** timer −= `D` × delay multiplier; **[server]** when it reaches ≤ 0,
   send the component state event. End of the step (the step in which the delay runs out
   does not deteriorate).
4. **Wear**: if the condition percentage (relative to `M`, not to the default max) >
   `MinDeteriorationCondition`: condition −= rate × stress multiplier × `D`, where rate =
   `DeteriorationSpeed` adjusted multiplicatively by the item's talent stat
   "deterioration speed" (talent spec), raised to at least 1 while forced deterioration
   runs. The write goes through §1.2 (so it does nothing on clients). The floor is only
   a start condition: the last step may go below it (by at most one step's amount).

Delay multiplier: the **first** component in the item's component order that is an
engine, a pump or a reactor decides — engine: |`f`| ÷ 100 with `f` the current
**smoothed** force (not the target f\*); pump: |flow %| ÷ 100 (the pump's flow setting,
rewritten every pump update while a target level is set); reactor: (current fission rate
F + current turbine output t) ÷ 200 (the interpolated values of `reactor.md` §4, not the
targets). No such component → 1. So an engine or pump delay only runs down while it is
actually running, in proportion to its output: a pump at 50 % needs twice the drawn delay.
During forced deterioration the delay timer is ignored (and keeps its value).

The tick counter keeps its value between steps and while a fixer works; the first step
after load happens on the 10th update.

### 4.3 Stress multiplier

Updated every update (dt, not the 10-tick batch, also while broken or being repaired),
once for each component that reports a **current stress**:
- stress ≥ `StressDeteriorationThreshold` → multiplier := min(multiplier + dt ×
  increase speed, `MaxStressDeteriorationMultiplier`);
- else → multiplier := max(multiplier − dt × decrease speed, 1).

Stress reporters: `Pump`: |flow %| ÷ 100 while the pump component is active,
else 0 — **independent of power**; `Engine`: |`f` ÷ 100 × v| with `f` the current
smoothed force (not the target) and v = 1 if its min voltage ≤ 0 (min voltage reads 0
when the power consumption is 0), else min(previous voltage, 1), the previous voltage
being the engine's input-grid voltage recorded when the power phase last resolved that
grid (`engine-steering.md` §4.6). An engine reaches the vanilla threshold 0.9 only with
|f| ≥ 90 and voltage ≥ 0.9 (at f = 100 and voltage 0.85 the stress is 0.85: no rise).
Items without a reporter keep the multiplier at 1.

Ramp (f32, dt = 0.016666668, vanilla pump/engine values +0.05/s, cap 6): from 1 the
multiplier reaches exactly 6 on the **6000th** update under stress (100 s) and falls back
to 1 in 3001 updates (f32 accumulation; ≈ 50 s) at −0.1/s.

### 4.4 Effective rates

Seconds from delay end to a condition: (start % − target %) × `M` ÷ 100 ÷ (rate ×
stress multiplier), rounded up to whole 10-tick steps. Vanilla values (prefab data;
Humpback saves the same values):

| Item | Skill (level) | Tool | Speed /s | Delay (s) | Min cond % | Threshold | Stress (thr, max, +/s, −/s) | Fix low / high (s) |
|---|---|---|---|---|---|---|---|---|
| `junctionbox` | electrical 55 | screwdriver | 0.1 | 120–720 | 0 | 80 | — | 25 / 5 |
| `battery` | electrical 55 | screwdriver | 0.125 | 120–240 | 0 | 80 | — | 25 / 5 |
| `supercapacitor` | electrical 55 | screwdriver | 0.125 | 120–300 | 0 | 80 | — | 25 / 5 |
| `pump` | mechanical 55 | wrench | 0.125 | 60–270 | 0 | 80 | 0.9, 6, 0.05, 0.1 | 25 / 5 |
| `smallpump` | mechanical 55 | wrench | 0.2 | 60–240 | 0 | 80 | 0.9, 6, 0.05, 0.1 | 25 / 5 |
| `engine`, `largeengine` | mechanical 55 | wrench | 0.125 | 120–300 | 0 | 80 | 0.9, 6, 0.05, 0.1 | 25 / 5 |
| `oxygenerator` | mechanical 55 | wrench | 0.125 | 120–750 | 0 | 80 | — | 25 / 5 |
| `reactor1` | electrical 55 | screwdriver | 0.125 | 120–720 | 10 | **50** | — | 25 / 5 (min sabotage 10) |
| `navterminal` | electrical 40 | screwdriver | 0.125 | 180–720 | 0 | 80 | — | 25 / 5 |
| `statusmonitor` | electrical 40 | screwdriver | 0.15 | 120–480 | 0 | 80 | — | 25 / 5 |
| `fabricator`, `medicalfabricator`, `deconstructor` | mechanical 55 | wrench | 0.5 | 60–120 | 50 | 80 | — | 25 / 5 |
| `railgunloadersmall` | mechanical 55 | wrench | 20 | 5–15 | 0 | 50 | — | 25 / 5 |
| `coilgunloader` | mechanical 55 | wrench | 10 | 60–300 | 0 | 50 | — | 25 / 5 |
| doors, hatches, duct blocks | mechanical 40 | wrench | 0 | 0 | 50 | 80 | — | 25 / 10 |

Doors never deteriorate (speed 0); they lose condition only to attacks (`doors.md`).

---

## 5. Other sources of machine damage

### 5.1 Electrical overvoltage

Only **power-transfer** components can be damaged by voltage; no other powered item
(consumers, batteries, lights, monitors) takes overvoltage damage in this version.

- **Junction boxes and power distributors** (`PowerTransfer` and its distributor
  subtype): `power.md` §7.3 is the rule. In short: only if the item has at least one
  `Repairable` and `CanBeOverloaded` (default true); overloaded when its grid voltage >
  max(`OverloadVoltage` (default 2), 1) and the round has lasted ≥ 5 s (always when no
  game session); authority only. While overloaded and the post-break cooldown is 0: per
  tick a 1 % chance (unsynced draw) of condition −= dt × U(10, 500) × lerp(5, 1, `c` ÷
  `M`) (a second unsynced draw). Expected loss at 60 ticks/s: 2.55 × lerp(5, 1, `c` ÷
  `M`) per second; from full condition the mean-rate time to break is ln 5 ÷ (2.55 ×
  0.04) ≈ 15.8 s. On breaking: cooldown 5 s (it counts down only in non-broken updates
  while still overloaded, so a box repaired on an over-voltage grid is safe for its first
  5 s of overload), a fire source at the item (`fire.md` §3.2) with probability
  lerp(`FireProbability`, `FireProbability` × 0.1, current event intensity) (vanilla
  0.15; intensity 0.5 without an event manager → 0.0825), and, **in single player only**,
  the zap sound and 10 spark particles (multiplayer clients leave the routine before
  that point, a dedicated server has no client part). Upgrades `PowerTransfer`/
  `PowerDistributor`: `fireprobability` −10 %, `overloadvoltage` +10 % per level.
- **Relays**: if the input voltage > `OverloadVoltage` (strict, no max with 1, no
  randomness, no grace period), `CanBeOverloaded` and the item has a `Repairable`:
  condition := 0 at once (`power.md` §8.5); on multiplayer clients the write is ignored
  by the setter (§1.2). The vanilla relay has `canbeoverloaded="false"`.
- **Docking ports**: `CanBeOverloaded="false"`, `FireProbability="0"`.
- **EMP** (`attacks-and-explosions.md` §9.6, `power.md` §11): items within the effective
  range (centre distance, no body extent) whose first powered component is vulnerable to
  EMP (`VulnerableToEMP`, default true) and that have a `Repairable` lose `M` × EMP
  strength × (1 − distance/range, or 1 without falloff). Not authority-gated in the
  explosion code, but the setter (§1.2) ignores the write on clients. Example: strength
  0.5, range 500, junction box (`M` 100) 250 px away → −25.

### 5.2 Water

There is **no** engine rule that damages, shorts out or explodes powered items in
water: no `waterproof` check for machines, no "submerged" state in any machine
component, no battery explosion. Water damage exists only as **content**: `InWater`
status effects on the items listed below. Mechanism (`game-loop.md` §3.3 step 8,
`status-effects.md`):
- An item with any `InWater`/`NotInWater` effect (component effects count) checks every
  update whether it is in water: not inside a waterproof container chain (`waterproof`
  attribute — vanilla only on cabinets and crates), and either it has no hull, or its
  hull's water volume > 0 and the item's position (sub-local centre) is below the hull's
  **simulated (eased)** water surface (`hull-water.md`), not the instantaneous level
  water ÷ width; a depth under 1 px counts as 0. Any container up the chain with
  `waterproof="true"` keeps it dry.
- While its condition > 0 it applies its `InWater` effects (dt, so the `condition`
  deltas below are per second), otherwise its `NotInWater` effects.

| Item | Loss per second in water | Condition on the effect |
|---|---|---|
| `engine`, `largeengine` | 1.0 | — |
| `navterminal`, `shuttlenavterminal` | 0.5 | — |
| `battery`, `supercapacitor` | 0.5 | — (the ethanol generator also sets its charge to 0) |
| `ethanolpowergenerator` | 0.5 | — |
| `fabricator`, `medicalfabricator`, `deconstructor`, `op_researchterminal` | 0.5 | — |
| `reactor1` | 0.5 | only while condition > 10 (so it never breaks from water alone) |
| `junctionbox`, `powerdistributor`, `junctionbox_tutorial` | 0.25 | only while any of its property objects reads voltage > 0.1: a box on a grid with no supply is safe, an **unwired** box reads 1 and still corrodes |
| loaders (`railgunloadersmall`, `coilgunloader`, chaingun, flak, pulse laser) | 0.25 | — |

Not damaged by water: pumps, oxygen generators, sonar monitor, status monitor, shuttle
engine, doors, lights, signal components. A flooded machine therefore breaks after
`M` ÷ rate seconds (engine at full condition: 100 s; junction box: 400.07 s = 24 004
ticks in f32, only while powered; battery/supercapacitor/nav terminal/fabricators: 200 s;
the reactor stops at 9.993959 after 10 801 ticks).

### 5.3 Fire

Fires do no direct item damage; an item in a burning hull's range runs its own `OnFire`
effects (`fire.md` §9.2; explosions with fire effects run them too,
`attacks-and-explosions.md` §9.4). Among submarine machines only these have them:
`oxygenerator` and `shuttleoxygenerator` (duration effect −0.5/s, duration 10 s, not
stackable, tag `onfire`) and `ethanolpowergenerator` (−10/s, duration 1 s; when it breaks
while tagged `onfire` it explodes after 1 s). Each fire update re-applies them; a
non-stackable duration effect already running is only refreshed to max(remaining,
duration), so the loss is the plain rate while the item is in a fire's box plus the
duration after it leaves it, independent of fire size and of how many fires reach it
(oxygen generator: 0.5 × dt = 0.008333334 per tick; 100 condition last 200 s). Junction boxes, pumps, engines, the reactor
and monitors take **no** fire damage. Overvoltage fires (§5.1) and reactor overheating
fires (`reactor.md` §8) start fires; they do not damage the item by themselves.

### 5.4 Explosions

`attacks-and-explosions.md` §9.4 (authority only): for every item with condition > 0 and
not Indestructible, `dist` = max(0, distance(item world position, explosion) − the
item body's largest extent in px (0 without a body)); skipped if `dist` > the effective
range `R`. Items with `damagedbyexplosions="true"` (or `damagedbycontaineditemexplosions`
when the exploding item is directly inside them) lose `itemdamage` × the explosion's
damage multiplier (quality / attacker stats, `attacks-and-explosions.md` §9.2) ×
`explosiondamagemultiplier` (default 1) × cover multiplier (§9.8 there) × (1 − `dist`/`R`,
or 1 without distance falloff), written directly through §1.2 (so `InvulnerableToDamage`
still blocks it; no OnDamaged effects, `itemdamagemultiplier` unused). Example §15.4.
Vanilla machines (pumps,
engines, junction boxes, batteries, supercapacitors, monitors, nav terminals, loaders)
use multiplier 0.2; the oxygen generator and the ethanol generator 1; shuttle batteries
are not damaged. The OnFailure "explosion" of electrical repairs (§7.2) has no damage.

### 5.5 Attacks

An attack reaches an item only through the matching prefab flag: `damagedbyprojectiles`,
`damagedbymeleeweapons`, `damagedbyrepairtools`, `damagedbymonsters` (all default false;
any of the first three also moves the item's body into the character collision category
so weapons can hit it). No vanilla submarine machine sets any of them (only alien
structures and a few creature items do); doors are attacked through their own path
(`doors.md`). Repair tools hitting a flagged item run the tool's OnUse/OnSuccess effects
on it (repair-tool spec).

### 5.6 Impacts

Instance properties (saved, editable for items that receive submarine impacts):
`ImpactTolerance` (0, clamped ≥ 0), `ImpactDamage` (0), `ImpactDamageProbability` (1).
When an impact of strength s arrives (own body collisions after the first second of the
round; submarine impacts only for items without a dynamic body whose prefab has
`receivesubmarineimpacts`): **[client]** impact sound hook; then, on the authority, if
tolerance > 0 and |s| > tolerance and an unsynced draw < probability: condition −= s ×
`ImpactDamage` (signed `s`, if `ImpactDamage` ≠ 0) and the item's OnImpact effects run
with dt 1 (server: an event). Contained items **that have a body** receive the impact
recursively, except for submarine impacts. A submarine impact reaches an item at most
once per 0.1 s (unpaused time since its last submarine impact). Vanilla: only pipe
weak points (`pipeweakpoint2_water` instances: tolerance 6.5, damage 2, probability 0.2):
a submarine impact of 9 (`physics.md` §6.3) → with a draw < 0.2, condition −= 9 × 2 =
**18**; an impact of 6.5 does nothing (strict). All machines have tolerance 0, so
submarine collisions never damage machines.

### 5.7 Other writers

- Reactor: fuel rods lose condition by consumption; meltdown sets the reactor to 0
  (`reactor.md` §3.2, §8.2).
- Tinkering damages the tinkered item (§7.11); sabotage (§7.10).
- OnBroken chains: e.g. the reactor's and the ethanol generator's OnBroken effects set
  contained items to 0 (`status-effects.md` §16.6).
- Restorers: campaign "repair all items" purchase, respawn reset, explosion
  `itemrepairstrength` (§7.12).

---

## 6. What "broken" does

Broken = condition ≤ 0. Generic effects:
- The item phase runs each component's **broken update** instead of its update unless
  the component has `UpdateWhenBroken="true"` (`game-loop.md` §3.3). The generic broken
  update only stops the component's OnActive sounds **[client]**; so a broken component
  applies no OnActive effects and does none of its normal work.
- Power: a broken item drops out of grid building and its links are invalid
  (`power.md` §3, §7.4); grids are rebuilt because the setter flags the connections.
- Status effects: effects that are neither `allowwhenbroken` nor OnBroken are skipped
  (`status-effects.md`); connection effects too.
- Use: item use and controller selection refuse broken items unless they allow it
  (`interaction.md` §13).
- Signals: logic components keep forwarding (`signals.md` §13); the `Repairable` keeps
  sending `condition_out` (= "0").
- `InWater`/`NotInWater` effects stop (§5.2).

Per component:

| Component | Broken behaviour |
|---|---|
| `Repairable` | Runs its normal update (repair, signals, stress). Deterioration stops at 0. |
| `PowerTransfer` (junction box, distributor) | Overload flag cleared; first broken tick zeroes transfer load and consumption, flags connections, refreshes pass-through caches (`power.md` §7.4). No overvoltage damage while broken. |
| `RelayComponent` | Generic (no update). |
| `Pump` | Generic: no flow (`pumps-vents-oxygen.md` §3), except prefabs with `updatewhenbroken` (pipe weak points). |
| `Engine` | Force eases to 0 by 10 % per tick (not dt-scaled); no thrust (`engine-steering.md`). |
| `OxygenGenerator` | Current flow := 0 (`pumps-vents-oxygen.md` §5). |
| `Reactor` | `reactor.md` §9. |
| `LightComponent` | Light off. |
| `ConnectionPanel`, `CustomInterface` | Work normally (rewiring a broken item is allowed). |
| `ItemContainer` | Keeps updating while active (contained effects, positions). |
| `Door` | Broken door rules (`doors.md` §7). |
| `ElectricalDischarger` | Clears its nodes and characters in range. |
| `Turret` | **[client]** recoil timer still counts down. |

Content OnBroken effects of vanilla machines: oxygen generators — small explosion
(range 50, force 3, sparks and debris, no damage) and explosion sounds; reactor —
meltdown explosion only with fuel, rods destroyed; ethanol generator — explosion if on
fire, contents destroyed. Junction boxes, pumps, engines, batteries and monitors have
none (their broken look is the broken sprite and particles, §9).

---

## 7. Repair

### 7.1 Who can repair, and opening the interface

- Anyone may repair; skills never block, they only change speed and failure chance.
  The only hard gate is the **required items**: the character must hold (either hand)
  an item matching every non-optional `Equipped` rule, with condition > 0
  (`interaction.md` §3.8). Vanilla: wrench for mechanical items, screwdriver for
  electrical ones. A rule matches by identifier, by tag, or (unless the rule sets
  `allowvariants="false"`) by the item's `variantof` parent: the hardened, dementonite and
  heavy wrenches/screwdrivers are variants of `wrench`/`screwdriver`; the repair pack
  carries both tags.
- The component is selected with its select key (`interaction.md` §6, §13); selecting
  makes the item the character's selected item. Doors below full condition divert the
  crowbar pick when the character holds the repair tool (`doors.md` §5.3).
- **[client]** The interface is drawn for the selecting character only when: the item is
  not hidden, the character has the required items and has this item selected, and one
  of: the character is a traitor and the condition percentage > `MinSabotageCondition`;
  the item is below its repair threshold; the character is the current fixer and the
  condition < `M`; the item is tinkerable for the character. Otherwise selecting it shows
  nothing (no action can be started without the interface; AI starts actions directly).

### 7.2 Starting an action and the success roll

An action starts when (single player) the interface button is released — the request is
consumed at the start of the next `Repairable` update (§3 step 1) —, (multiplayer) the
server receives the request (§10), or a bot starts it (§12). Starting (for a living
character and an action other than None; otherwise a logged error and no start):

1. If the current action is Tinker and the new one is not: the current fixer's
   "stopped tinkering" talents run.
2. Best repair item := §7.3.
3. **Success roll**, only on the authority (server or single player) and only when the
   fixer or the action changes (re-requesting the same action does nothing):
   1. no status effects at all on this component → success, nothing applied (vanilla
      doors and hatches: they never fail);
   2. the best repair item's prefab has `cannotrepairfail` → success, nothing applied (no
      vanilla item sets it);
   3. **unpowered electrical items are safe**: if any required skill is `electrical`:
      when the item has a `Reactor`, success if |reactor current consumption| < 0.1;
      otherwise, when it has a powered component, success if the voltage of the **first**
      powered component in component order < 0.1 (junction box: its own grid voltage;
      nav terminal: the steering component; status monitor: its light). Nothing applied.
   4. otherwise success := unsynced U(0, 0.5) < `d` (§2.4). Failure chance = 1 − 2`d` for
      `d` ≤ 0.5, none above.
   5. Apply this component's **OnSuccess** or **OnFailure** effects (dt 1, the character
      as user), then its **OnUse** effects; then the same two types on the best repair
      item's holdable component (vanilla tools have none). **[server]** one "apply status
      effect" event for each of these that actually has effects.
   6. A failed roll ends the start: no action begins, the item stays as it is (the
      player must press again; bots retry every tick). **[server]** logs the attempt.
4. **[server]** for team 1/2 characters starting something new: server log and a
   component state event.
5. Current fixer := character, current repair item := best item, action := requested.
   Starting does not check whether someone else is fixing: callers guard that (§10,
   §12, the interface button).
6. Tinker only: strength := 1 + the character's `TinkeringStrength` stat; powers-devices
   := the character's `TinkeringPowersDevices` flag; duration := unlimited if the item
   has a `Fabricator` or (the character has `CanTinkerFabricatorsAndDeconstructors` and
   it has a `Deconstructor`), else the character's `TinkeringDuration` stat (seconds).

Vanilla OnFailure content (target the character, limbs both hands, allowed when broken):
- **Electrical** (junction box, power distributor, battery, supercapacitor, reactor, nav
  terminals, sonar and status monitors, surveillance centre, ethanol generator): electrocution sound (range 1000), a damage-less explosion of range
  100, force 1, sparks only (`attacks-and-explosions.md` §7), `stun` 4 with probability
  0.5, `electricshock` 60, `burn` 5, `ElectricShock` particles.
- **Mechanical** (pumps, engines, oxygen generators, fabricators, loaders): mechanical
  failure sound, `lacerations` 5, `stun` 4.
Afflictions follow `status-effects.md`/`afflictions.md`; non-stun strengths are scaled
by the campaign multiplier (§2.5).

### 7.3 Best repair item

Among the character's held items (right hand first, then left hand if different): items
that match any of the component's required-item rules first, then by the prefab's
`addedrepairspeedmultiplier` descending (default 0); ties keep hand order. None when the
hands are empty. Vanilla multipliers: plain `wrench`/`screwdriver` 0; `repairpack` 0.2;
`wrenchhardened`, `screwdriverhardened`, `wrenchdementonite`, `screwdriverdementonite`,
`heavywrench` 0.4.

### 7.4 Repair progress

Each update with action Repair (authority only, §3 step 7):

1. `s` := 1 if there are no required skills, else `d` (§2.4).
2. If below the repair threshold → "was broken" := true. If the condition percentage >
   `MinSabotageCondition` → "was in good condition" := true. (Both are set during every
   action, including sabotage.)
3. Talent factor `T` := the fixer's `RepairSpeed` stat, plus, **for each** required skill,
   `MechanicalRepairSpeed` (skill `mechanical`) or `ElectricalRepairSpeed` (skill
   `electrical`).
4. Fix duration `F` := lerp(`FixDurationLowSkill`, `FixDurationHighSkill`, `s`)
   (unclamped extrapolation for `s` outside 0–1); then `F` := `F` ÷ (1 + `T` + the current
   repair item's `addedrepairspeedmultiplier`) — **quirk**: when there is no current
   repair item the whole divisor is 0, so `F` becomes +∞ (no progress at all), NaN for
   `F` = 0 (the write is ignored, §1.2) or −∞ for negative `F` (instant full repair);
   then `F` := `F` ÷ (1 + `q(RepairSpeed)` of the **repaired item**) (vanilla 0; the
   `RepairSpeed` quality stat of wrenches, screwdrivers and the repair pack is therefore
   never used).
5. `m` := 1 + the fixer's `MaxRepairConditionMultiplierMechanical` stat if any required
   skill is mechanical, else 1 + `MaxRepairConditionMultiplierElectrical` if any is
   electrical, else 1. Written every repair/sabotage update (§1.1: recomputes `M`, does
   not touch `c`; a later fixer without the talent shrinks `M` back, and the next write
   clamps `c`). Clients compute the same value when they learn the fixer (§10).
6. If `F` ≤ 0: condition := `M`. Else condition += dt ÷ (`F` ÷ `H`) — scaled by the
   **prefab** health, so a full repair of an un-upgraded item takes `F` seconds whatever
   the start; upgraded items (`M` > `H`) take proportionally longer. **[server]** karma
   hook with the added amount. The f32 evaluation order is part of the rule: first
   `F` ÷ `H`, then dt divided by that. (dt × `H`) ÷ `F` differs in the last bit for about
   a quarter of the possible `F` values; e.g. `F` = 10.5 (skill 100 against 55, 25/5):
   dt ÷ (10.5 ÷ 100) = **0.15873018** per tick, (dt × 100) ÷ 10.5 = 0.15873016. Tick
   counts usually agree, but condition values and network messages would not.
7. If now full condition: completion (§7.5).

So a repair from `c₀` to full takes about (`M` − `c₀`) ÷ `H` × `F` seconds, in whole
ticks (examples in §15.3). With skill ≥ 205 against a level-55 requirement, or ≥ 190
against 40 with a 25/5 item (e.g. nav terminal at skill 200), `F` ≤ 0 and the repair
completes in one tick.

### 7.5 Completion

When full condition is reached during a repair:
1. If "was broken": for each required skill the fixer gains skill (skill hook: base
   `SkillIncreasePerRepair` = 40 from `SkillSettings.xml`, × `SingleRoundSkillGainMultiplier`
   5 outside campaigns, divided by max(level, 15)^1.5, capped at 2 per call; talents and
   assistant multipliers in the skills spec); achievement hook; talents "repair complete".
2. The fixer's selection is cleared if it is this item.
3. New deterioration delay drawn (unsynced); "was broken" := false.
4. Stop repairing (§7.7). **[server]** the logged-fixer memory is cleared.

### 7.6 Quick-time boost (repair only)

**[client]** Slider state per component, on every client:
- A slider value `t` starts at 0.5 s (interface creation). While **any** fixer exists
  (any action, local or remote) and has the item selected, every update (§3 step 1): if
  the cooldown > 0 it counts down by dt and, when it ends, `t` := 0.5; otherwise `t` −=
  dt × (`t` ÷ 0.5) (exponential approach to 0, ≈ 0.5 e^(−2·time); reset to 0.5 if it ever
  goes negative). While the fixer has the item deselected, `t` and the cooldown freeze.
  `t` := 0.5 and cooldown := 0 when repairing stops (§7.7, on the peer that stops it) and
  when a client receives a component state with no fixer (§10). So an observer sees the
  slider moving while someone else repairs; only the presses below are local.
- Pressing the repair button (button-down) while repairing: success := cooldown ≤ 0 and
  `t` ÷ 0.5 ≤ `c` ÷ (`M` ÷ `m`) (the slider has moved left of the progress bar's fill).
  UI sound "increase" on success, "decrease" on failure; a failure during the cooldown
  resets `t` to 0.5; cooldown := 0.5 s; the press is sent to the server (multiplayer) or
  applied at once (single player). Presses while not repairing do nothing.
- **Boost** (authority, for the current fixer — the server applies it for whichever
  client sent the press, using the current fixer's skill): success → condition += 3 × `d`
  (× −1 when the current action is not Repair); failure → with probability 1 − `d` ÷ 2
  (unsynced U(0, 2) > `d`) the component's **OnFailure** effects run on the fixer (no
  OnUse, no tool effects; **[server]** an event). There is **no** unpowered exemption
  here (unlike the start roll, §7.2): an unpowered electrical item still shocks on a failed
  boost. No vanilla interaction sends a boost for other actions. The server trusts the client's success flag.

### 7.7 Stopping

Stop repairing (only by the current fixer; any other character → no effect):
**[server]** a component state event; if there is a current repair item, the OnSuccess
effects of **all** its components run with the fixer as user (vanilla tools have none);
if the action was Tinker, the "stopped tinkering" talents run; the fixer's
item-use animation stops; fixer, repair item and action are cleared; **[client]** the
quick-time state resets and the repair sound fades out.

Triggers: completion; deselecting the item, losing the ability to interact, death
(§3 step 7.4); losing the required items (deselection, then the next update); sabotage
or tinkering end; bots abandoning (§12).

### 7.8 Mechanical vs electrical

The component treats skills only through their identifiers:
- the "unpowered → no failure" rule (§7.2 step 3.3) applies when any required skill is
  `electrical`;
- talent repair speed adds per skill (§7.4 step 3);
- the max-repair-condition talent checks `mechanical` before `electrical` (§7.4 step 5);
- everything else (shock vs laceration, wrench vs screwdriver, header text) is content.

### 7.9 Repair in water

Nothing in the repair rules depends on water: no speed change, no extra shock risk, no
need for the item to be dry. Constraints come from elsewhere: the character must be able
to interact (`interaction.md` §3.4), and the flooded item keeps losing condition from its
own `InWater` effects (§5.2), which competes with the repair. Repair tools (welders)
have their own air/water rules (repair-tool spec).

### 7.10 Sabotage

Only traitors (the server turns a non-traitor's sabotage request into Repair; the button
is shown only to traitors). Each authority update with action Sabotage:
- bookkeeping, `F` and `m` as §7.4 steps 1–5;
- `F` ≤ 0 → condition := `M` × `MinSabotageCondition` ÷ 100; else condition −= dt ÷
  (`F` ÷ `H`) (same speed and f32 order as repairing, §7.4 step 6);
- when the condition percentage ≤ `MinSabotageCondition`: if "was in good condition":
  skill gain (`SkillIncreasePerSabotage` 3 × the round multiplier ÷ max(level, 1), no
  exponent, through the plain increase hook), deterioration timer := 0, **forced
  deterioration timer := `SabotageDeteriorationDuration`** (60 s), condition := `M` ×
  min ÷ 100, "was in good condition" := false. Then stop.

Forced deterioration: for its duration the item counts as in use everywhere (§4.1),
ignores the delay, and wears at max(rate, 1) × stress per second **while its percentage
is above `MinDeteriorationCondition`** (§4.2). Consequences: an item sabotaged to 0 is
broken anyway; if it is repaired within the 60 s it is worn down again at ≥ 1/s. The
reactor (min sabotage 10 = min deterioration 10) does not wear further after sabotage
until repaired above 10 %. **[client]** a hint tells non-traitors who start repairing an
item under forced deterioration (hint hook).

### 7.11 Tinkering (talent feature)

Each authority update with action Tinker: duration −= dt; condition −= dt × (the fixer's
`TinkeringDamage` stat ÷ `H`) × 100; if the character can no longer tinker (§2.4) or the
duration ≤ 0 → stop; else "is tinkering" := true (set at the end of the update; step 2 of
§3 resets it at the start of the next one). While "is tinkering" and the powers-devices
flag is set, every powered component except batteries reads as **powered by tinkering**
(`power.md` §11: voltage 1, no load). Effects on machines (in their specs): engine force ×
(1 + 1.5 × strength), pump flow × (1 + 4 × strength), turret loaders (`turrets.md` §7.2
step 6), fabricator speed. The machines read the flag during their own update, i.e. the
value left at the end of the previous `Repairable` update (vanilla component order).
Quirk: multiplayer clients reset "is tinkering" every update and never set it (they
leave the update before the tinker branch).

### 7.12 Other restorers (hooks)

- Explosions with `itemrepairstrength` > 0: every item within the display range that has
  a `Repairable` gains strength × falloff (no vanilla content).
- Campaign "repair all items" purchase: at round start, every item with a `Repairable` in
  player subs that are the main sub or docked to it := `M`. Price: Σ
  `FixDurationHighSkill` × (1 − `c` ÷ `M`) × 1, truncated, capped at 2000.
- Respawn shuttle reset: condition := `M` and, via the component, a new delay and full
  condition (**[server]** event).
- Wall repair is separate (`wall-damage.md` §4.5).

---

## 8. Interface (hook)

Code-built inside the component's `<GuiFrame>` (machine-interface spec). General layout
rules (layout groups, stretch, text blocks that take their height from their text) are
the GUI layout spec's; this section lists what is built.

**Tree** (vertical layout group, 80 % × 75 % of the frame, centred, children anchored
top-centre, stretch on, relative spacing 5 %, focusable):

| # | Child | Size | Font / style | Notes |
|---|---|---|---|---|
| 1 | Header text | 100 % × **15 %** (relative) | `LargeFont` | top-centre aligned; text from §2.1 `header` |
| 2 | Description text | 100 % × 0 → height from its text | `SmallFont`, wrapped | `Description` literal (§2.1); empty → stays 0 high |
| 3 | "Required skills" heading | 100 % × 0 → height from its text | **`SubHeadingFont`** | text id `RequiredRepairSkills` |
| 4… | One line per required skill | 100 % × 0 → height from its text | **`SmallFont`** | "`   - `" (three spaces, dash, space) + the text `SkillName.<id>` and round(level × multiplier) joined by the language's ":" punctuation rule (`texts.md`); colour `gui.Red` when the viewer's skill level < level × multiplier (unrounded), else `TextColorNormal`, refreshed every HUD draw |
| n | Bar row (horizontal group) | 100 % × **20 %** | — | stretch on, relative spacing **2 %**; min size = the Repair button's min size at creation |
| n.1 | Progress bar | 60 % × 100 % | style `DeviceProgressBar`, initial colour `gui.Green`, fill 0 | child overlay text: whole bar, `SubHeadingFont`, centred, outside layout |
| n.2 | Repair button | 40 % × 100 %, anchor top-centre | **default button style** (`GUIButton`) | text `RepairButton`; text auto-scales horizontally; min width = 1.2 × the text's measured width (min height kept) |
| n+1 | Extra row (horizontal group) | 100 % × **15 %** | — | stretch on, absolute spacing 5 px × UI scale; min height = the Sabotage button's min height; takes part in the vertical layout only while visible |
| n+1.1 | Sabotage button | full row | `GUIButtonSmall` | text `SabotageButton`; in the row's layout only while visible |
| n+1.2 | Tinker button | full row | `GUIButtonSmall` | text `TinkerButton`; in the row's layout only while visible |

The text-sized children are not fixed-size: the stretch pass scales them with the header
and the rows to fill the group (layout spec). With both extra buttons visible they split
the row equally.

**Every HUD draw** (in this order; the frame and all its children are drawn **only** here,
by this component, never by the normal GUI pass):
1. D = `M` ÷ `m`. Bar fill = clamp(`c` ÷ D, 0, 1). Bar colour = 3-stop gradient
   (`gui.Red`, `gui.Orange`, `gui.Green`) at the fill.
2. Slider colour = white.
   - During the quick-time cooldown (§7.6): slider colour = `gui.Green` if the last press
     succeeded, else `gui.Red` × 0.5 (all four channels). Bar colour := 3-stop gradient
     (bar colour, slider colour, white) at cooldown ÷ 0.5, so the bar flashes white,
     passes through the slider colour and settles back.
   - Otherwise, when a press now would succeed by the client's check (`t` ÷ 0.5 ≤
     `c` ÷ `M`; a harmless mismatch with §7.6, which uses D): slider colour =
     lerp(white, `gui.Green`, 0.5).
3. Draw the frame with its children.
4. Draw the slider on top: a filled rectangle 2 px wide at x = inner.x + trunc(`t` ÷ 0.5 ×
   inner.width), y = inner.y − 5, height inner.height + 10, where *inner* is the bar's
   full-fill area: the bar rectangle minus its style padding, minus the fill sprite's
   9-slice left/right borders (scaled as drawn) in x. The slider is drawn whether or not
   anyone is repairing; with nobody fixing it rests at the right end (`t` = 0.5, §7.6).
5. If `c` > D: overlay text visible with "N%" (N = round(`c` ÷ D × 100)); else hidden.
   (The original also sets a "high reputation" colour here, after the draw; it is
   overwritten by step 1 before the next draw, so it never shows — §16. The bar above
   the default max is therefore full and `gui.Green`, or the cooldown tint. The overlay's
   visibility change also shows one frame late; not observable.)
6. Buttons:
   - Repair: enabled when (no action runs or the viewer is the fixer) and the item is not
     full; text "Repairing" (`Repairing`) + 1–3 dots (((total time × 2) as integer)
     mod 3 + 1) while the viewer is the fixer with Repair, else `RepairButton`.
   - Sabotage: visible to traitors; enabled when (no action runs, or the viewer is the
     fixer with another action) and `ConditionPercentage` (of `M`) >
     `MinSabotageCondition`; text `Sabotaging` + dots while the viewer sabotages.
   - Tinker: visible when tinkerable by the viewer (§7.11); enabled when (no action runs,
     or the viewer is the fixer with another action) and the viewer can tinker; text
     `Tinkering` + dots while the viewer tinkers.
   - Extra row visible when either button is.
7. Skill line colours (table above).

Input: Repair and Sabotage buttons start their action on click release (client event,
§10); button-down on either is a quick-time press (§7.6). Tinker has no press.

Texts: `RepairButton`, `Repairing`, `SabotageButton`, `Sabotaging`, `TinkerButton`,
`Tinkering`, `RequiredRepairSkills`, `SkillName.<id>`, all normal lookups with the English
fallback (`texts.md` §3.1). The original adds English literals behind `TinkerButton` and
`Tinkering` only, but both ids exist in all 13 vanilla languages, so the literals can only
show when neither the selected language nor English has them (a broken or replaced
English pack). Abyssal does not hard-code them; it shows the id in that case (AGENTS §6).
Changing `SkillRequirementMultiplier` rebuilds the interface.

## 9. Client visuals and sounds (hooks)

- Damage particles: §2.2 emitters, every update while the percentage relative to default
  max is within the emitter's [min, max] range, inclusive at both ends (also during
  psychosis "fake broken", which shows the item as broken: fake-broken timer, cleared
  when the controlled character has no psychosis). Each emit uses the particle spec's
  emitter step with: position = the item's **world position** (no offset), hull guess =
  the item's current hull, base angle **0** (so the direction comes only from the
  emitter's own angle range, unmirrored, not rotated with the item or flipped with it),
  particle rotation 0, velocity/size/amount multipliers 1, no colour multiplier, no
  base velocity. The emitter's own initial delay, emit interval and distance range
  apply as in the particle spec. Not run for hidden items (§3 step 1).
- Broken sprites (`map-entity-prefabs.md`, rendering spec): chosen by the percentage
  relative to default max (0 while fake broken). Vanilla machines have two: one at ≤ 80 %
  and one at 0 % (large engine: ≤ 1 %, coilgun loader: fade-in up to 99 %). Doors use the
  ratio health ÷ (min repair threshold × `M`).
- Repair sound: sound tag `repair` at the item, restarted whenever it is not playing
  while someone is fixing and has the item selected; faded out otherwise.
- OnBroken sounds of components (§1.2 step 8); the engine/pump "broken volume" sounds
  (machine specs); junction box zap (§5.1).
- HUD: broken-item icons for items below the icon threshold; hints; status monitor
  distortion 1 − `c` ÷ `M` while below the threshold (minimap spec).
- Debug readout (debug draw, focused item): delay / forced time / "deteriorating at
  speed × 60 units/min" (cyan when paused), condition, stress multiplier when its cap > 1.

## 10. Network (hooks; formats in the networking spec)

- **Condition**: the item's condition messages (§1.2 step 10, `game-loop.md` §9.2).
- **Component state, server → client** (sent when the map is loaded, on start/stop,
  when the delay or the forced timer runs out, on server-side reset, after every client
  request): deterioration timer (f32), forced deterioration timer (f32), tinkering
  duration (f32), tinkering strength (f32), powers-devices (bool), fixer entity id (u16, 0
  = none), action (ranged integer 0–2, i.e. 2 bits; Tinker = 3 still fits and decodes as 3).
  A client applies them and, when there is a fixer, recomputes `m` from the fixer's
  stats; with no fixer it resets its quick-time state.
- **Request, client → server**: action (ranged 0–2, 2 bits), quick-time success (bool).
  The server ignores it when the client has no character, cannot access the item or
  lacks the required items. Action ≠ None: non-traitor sabotage becomes Repair; start
  only when nobody fixes or the same character switches action; then a state event.
  Action None: boost (§7.6) and a state event.
- **Effects**: OnSuccess/OnFailure/OnUse applications as "apply status effect" events
  (§7.2, §7.6).

## 11. Save

Saved: the §2.1 attributes on the component element, the item's condition percentage,
`HealthMultiplier`, `MaxRepairConditionMultiplier`, `InvulnerableToDamage` (§1.3). Not
saved: delay (redrawn on every load, so reloading restarts the delay), forced timer
(sabotage effects end with a save/load), stress multiplier (back to 1), counter, fixer,
tinkering. Round-trip: values must be written back unchanged (`AGENTS.md` §5.1).

## 12. AI (hook)

Bots repair through `AIObjectiveRepairItems`/`AIObjectiveRepairItem`: targets are items
with a `Repairable` that are below their threshold (any of the item's repairables),
not in a burning hull or a hull with active enemies, not being repaired by another
character; priority from lerp(1, 0, `c` ÷ `M`) × the **base** degree of success (without
`SkillRequirementMultiplier`) × 100, clamped to 0–100; a bot keeps going until 100 %.
Further gates: a new target must not be at or above the threshold on **all** its
repairables (an item already in the bot's list, or its selected item, stays a target
until full condition); full-condition items are never targets; an **unordered** bot
ignores items whose mean base degree of success over the item's repairables is < 0.4
(i.e. mean skill < required − 20; with a repair order every target counts and the
objective priority is Σ(100 − condition %)). The bots' threshold is therefore the same
`RepairThreshold` the HUD uses; `airepairthreshold` is only a legacy name for it (§2.1).
It selects the item through
normal interaction and calls Start Repair directly each tick while it is not the fixer
(so failed rolls repeat every tick), never uses the quick-time boost, and stops on
abandon. Details: AI spec.

## 13. Order within the tick

In `game-loop.md` terms:
1. Network reads (before the tick): client requests start actions and boosts (§10).
2. Characters (step 9): bots start repairs; interaction updates selection.
3. Map entities (step 13): hulls (fires run items' OnFire effects, §5.3) → power solve
   (uses last tick's condition for the threshold draw factor and broken links) →
   condition message flush → items in list order. Inside an item: components in prefab
   order — the machine component (junction box overvoltage, pump/engine stress values,
   tinkering reads) before the `Repairable` in vanilla — then `InWater` effects (§5.2).
4. Status effect duration lists (step 10 of the next tick) continue OnFire/OnFailure
   duration effects.

Consequences: an item broken by overvoltage or deterioration in tick N leaves its grid in
the power solve of tick N + 1; a repair started by the UI in single player progresses in
the same update in which the request is consumed.

## 14. Constants

| Constant | Value | Where |
|---|---|---|
| Deterioration step interval | every 10 updates, dt × 10 | `Repairable` |
| Default delay range | 0–0 s | `Repairable` |
| Default min deterioration condition | 50 % | `Repairable` |
| Default repair threshold | 80 % (icon threshold: half) | `Repairable` |
| Default fix durations | low 100 s, high 10 s | `Repairable` |
| Default stress parameters | threshold 0.5, max 1, ±0.1/s | `Repairable` |
| Sabotage defaults | min condition 0 %, forced duration 60 s | `Repairable` |
| Forced deterioration minimum rate | 1 /s | `Repairable` |
| `CauseDeterioration` window | 1 s | `Repairable` |
| Fabricator/deconstructor/turret windows | 10 s / 10 s / 1 s | machines |
| Success roll | U(0, 0.5) < d | `Repairable` |
| Unpowered electrical safety | voltage < 0.1 (reactor: \|consumption\| < 0.1) | `Repairable` |
| QTE | duration 0.5 s, cooldown 0.5 s, boost 3 × d, failure U(0, 2) > d | `Repairable` (client) |
| Degree of success | ((mean(skill − req × mult)) + 100) / 200 | `Repairable` |
| Full-condition tolerance | relative 10⁻⁴ | `Item` |
| Setter no-change tolerance | relative 10⁻⁶ | `Item` |
| Prefab health cap | 1 000 000 | `ItemPrefab` |
| Overvoltage | 1 %/tick, dt × U(10, 500) × lerp(5, 1, c/M), cooldown 5 s, grace 5 s | `PowerTransfer` (`power.md` §14) |
| Skill gain per repair | 40 (× 5 outside campaign) ÷ max(level, 15)^1.5, ≤ 2 | `SkillSettings.xml`, `CharacterInfo` |
| Repair cost | FixDurationHighSkill × damage fraction, cap 2000 | `CampaignMode` |

## 15. Worked examples (Humpback machines)

All numbers from a float32 script of the rules above (dt = 1/60 f32), not from the game.

### 15.1 Junction box on an overloaded grid

Humpback `junctionbox` (health 100, `OverloadVoltage` 1.7 — the instance value saved in
`Humpback.sub`, not the prefab's 2 — `FireProbability` 0.15), grid voltage 2.4, round
older than 5 s (the first overloaded tick is tick 300, `power.md` §7.3).
- Overloaded (2.4 > max(1.7, 1)); with auto reactor control the Humpback grid sits at
  ≈ 1.0 and never overloads (`power.md` §7.7). Per tick: 1 % chance of a hit of 0.167…8.33 points at
  full condition (mean 4.25); expected loss 2.55/s, rising to 12.75/s near 0. Mean-rate
  time from 100 to 0 ≈ 15.8 s (random: single unlucky hits can take 40 points late in
  the process).
- Visual hooks on the way: broken sprite 1 at ≤ 80 %, smoke/bubbles at ≤ 50 %, sparks at
  ≤ 15 %.
- At 0: cooldown 5 s; fire with chance lerp(0.15, 0.015, intensity) (0.0825 at intensity
  0.5); the box becomes a cut in the grid next tick; zap and 10 sparks in single player
  only. Repairing it (screwdriver, electrical 55): no shock risk while its grid voltage <
  0.1 — but behind an overloaded grid its voltage is high, so the roll applies (§15.3
  numbers with fix 25/5). After the repair it is safe for 5 s of overload, then the
  damage resumes.
- In parallel it deteriorates normally (in use: voltage > 0.1; 0.1/s after a 120–720 s
  delay).

### 15.2 Pump deteriorating to the repair threshold

Humpback `pump` (speed 0.125, delay 60–270, min 0 %, threshold 80, stress 0.9 / 6 /
+0.05 / −0.1), powered and active. Suppose the delay draw was 120 s.
- **Flow 100 %**: delay multiplier 1; stress 1 ≥ 0.9, so the multiplier climbs 0.05/s and
  reaches 6 after 100 s. The delay runs out at tick 7210 (f32: 720 subtractions of
  0.16666667 from 120 leave a tiny positive rest, the 721st makes it −0.166); the first
  wearing step is tick 7220 (120.3 s) at 0.75/s (0.125 per step). Below 80 % (79.875) at tick 8820 (147.0 s);
  broken at tick 15 210 (253.5 s).
- **Flow 50 %**: delay multiplier 0.5 → the delay takes 240 s (first wear at tick 14 410);
  stress 0.5 < 0.9 → multiplier 1; 0.125/s (0.0208 per step). Below 80 % at tick 24 000
  (400 s); broken at tick 62 400 (1040 s).
- Below 80 %: draw × lerp(1.5, 1, c/M) (79.875 → × 1.10) and flow × lerp(0.5, 1, c/M)
  (`pumps-vents-oxygen.md` §3.6); smoke at ≤ 50 %, heavy smoke at ≤ 15 %.
- Quirk: a pump set to 100 % while unpowered builds stress (6×) without wearing; when power
  returns it wears at 0.75/s at once.

### 15.3 Repairing that pump from 40 % with a plain wrench

Mechanical 55, fix 25 / 5, `H` = `M` = 100, no talents, plain wrench (added multiplier 0),
pump quality 0. Per tick increase = (1/60) × 100 ÷ `F`.

| Mechanical skill | d | Start failure chance | F (s) | +/tick | Ticks 40 → 100 | Seconds | QTE success / QTE failure shock chance |
|---|---|---|---|---|---|---|---|
| 0 | 0.225 | 55 % | 20.5 | 0.0813 | 738 | 12.3 | +0.675 / 88.75 % |
| 50 | 0.475 | 5 % | 15.5 | 0.1075 | 558 | 9.3 | +1.425 / 76.25 % |
| 100 | 0.725 | 0 % | 10.5 | 0.1587 | 378 | 6.3 | +2.175 / 63.75 % |

A failed start applies lacerations 5 and stun 4 to both hands and starts nothing. With a
hardened wrench (0.4) at skill 50: `F` = 11.07 s, 399 ticks (6.65 s). Completion (the
pump was below 80 %): mechanical skill gain ≈ 40 ÷ 15^1.5 = 0.69 at skill 0 in a campaign
(3.44 → capped 2 outside), 0.11 at 50, 0.04 at 100; new random delay; the interface
closes.

### 15.4 Damage formulas (f32)

- **Monster bite on a door** (§1.4): hammerhead structure bite (`itemdamage 60`,
  `duration 0.25`, dt 1 → no × dt) on `doorwbuttons` (health 100, `damagedbymonsters`,
  `itemdamagemultiplier` 1, `ondamagedthreshold 2`), not welded: condition 100 → **40**;
  60 ≥ 2 → OnDamaged effects run once.
- **Same bite on a welded door** with weld 30 (§1.2 step 4): `d` = 60; weld 30 → 0, the
  welded flag clears; condition = 100 − 60 − (60 − 30) = **10** (not 70). With weld 100
  instead: weld 100 → 40, still welded, condition stays **100**.
- **UEX next to a junction box** (§5.4): UEX `itemdamage 500`, `range 500`, quality 0, no
  attacker stats; `junctionbox` (`explosiondamagemultiplier 0.2`, health 100, no body),
  100 px away, no cover: `500 × 0.2 = 100`, factor `1 − 100/500 = 0.8` → −**80.0**,
  condition **20.0**. Behind one closed door (cover × 0.01): −0.8.
- **EMP** (§5.1): strength 0.5, range 500, junction box 250 px away → −**25.0**.
- **Deterioration** (§4.2): `junctionbox` (0.1/s, no stress reporter) once its delay is
  over: −(0.1 × 1) × f32(f32(1/60) × 10) = −0.016666668 per 10-tick step; 100 → 0 after
  **6000** steps = 60 000 ticks (1000 s) of being in use.

### 15.5 Humpback deterioration timeline (no repairs, no other damage)

Humpback (`Content/Submarines/Humpback.sub`, saved with 1.15.24.0): every machine below
is saved at `conditionpercentage` 100, health 100, no health or max-repair multiplier
(`M` = 100), and its saved `Repairable` values equal the prefab values of §4.4. Machines:
12 `junctionbox` (ids 361–372), `oxygenerator` 541, `reactor1` 453 (one `fuelrod` 755),
`largeengine` 475 (`set_force` ← nav terminal `velocity_x_out`), ballast `pump` 404 and
405 (`set_targetlevel` ← nav terminal `velocity_y_out`, MaxFlow 300), `smallpump` 406
(`set_active` ← an AND gate), 407 and 408 (`set_active` ← water detectors' `water_%`),
4 `battery`, 2 `supercapacitor`, `navterminal` 254 (neutral ballast level 0.386),
`statusmonitor` 255.

Ticks are counted from the first item update (tick 1); steps fall on ticks 10, 20, …
"Delay" is the per-item draw `T₀` ∈ [min, max] (unsynced: compare a headless run with
the drawn value, or with the range). Assumes the item is in use from tick 1 with a
constant delay multiplier. Numbers from a float32 script of §4.2–§4.3:

| Item | In use while | Delay `T₀` (s) | First wear (tick) | < threshold | < icon (½ threshold) | End |
|---|---|---|---|---|---|---|
| `junctionbox` (0.1/s) | its grid voltage > 0.1 | 120 / 720 | 7220 / 43 210 | 19 210 / 55 200 (< 80 %) | 43 210 / 79 200 | broken at 67 210 / 103 200 (6000 wear steps, 1000 s) |
| `oxygenerator` (0.125/s) | current flow > 0.1 (powered, in a hull) | 120 / 750 | 7220 / 45 010 | 16 810 / 54 600 | 36 010 / 73 800 | broken at 55 210 / 93 000 (4800 steps, 800 s) |
| `navterminal` (0.125/s) | its `Steering` or `Sonar` has power (voltage ≥ 0.5) | 180 / 720 | 10 810 / 43 210 | 20 400 / 52 800 | 39 600 / 72 000 | broken at 58 800 / 91 200 |
| `statusmonitor` (0.15/s) | its `MiniMap` has power (voltage ≥ 0.5; the light never counts) | 120 / 480 | 7220 / 28 820 | 15 210 / 36 810 | 31 210 / 52 810 | broken at 47 210 / 68 810 (4000 steps, 666.7 s) |
| `reactor1` (0.125/s, floor 10 %) | temperature > 0.1 | 120 / 720, run down at (F + t) ÷ 200 | multiplier 1: 7220 / 43 210; at the §17.1 equilibrium of `reactor.md` (F ≈ 43.75, t ≈ 20 → 0.31875): 22 600 / 135 550 | on the 2400th wear step (400 s; < 50 %) | on the 3600th wear step (< 25 %) | stops at **9.997165** after 4320 wear steps (720 s); never breaks from wear |
| `largeengine` at full throttle (f → 100, voltage ≥ 0.9) | \|f\| > 1 | 120 / 300 | 7220 / 18 010 | 8820 / 19 610 | — | broken at 15 210 / 26 000 (stress 6 from 100 s on: 0.75/s) |
| ballast `pump` held at \|flow\| 100 | \|flow %\| > 1, on, voltage ≥ 0.3 | 60 / 100 / 165 / 270 | 3610 / 6020 / 9910 / 16 210 | 5590 / 7620 / 11 510 / 17 810 | — | broken at 12 000 / 14 010 / 17 900 / 24 200 |
| `smallpump` active at −100 % | as the pump | 60 / 150 / 240 | 3610 / 9020 / 14 410 | 4920 / 10 020 / 15 410 | — | broken at 9000 / 14 020 / 19 410 (stress 6: 1.2/s, 501 steps) |
| `battery`, `supercapacitor` | \|consumption\| or \|output\| > 0.1 | 120–240 / 120–300 | as `oxygenerator` (0.125/s) once in use | | | |

Notes for the comparison:
- Idle Humpback (nobody at the helm): the nav terminal sends force 0 → the engine never
  wears; it sends target level 38.6 % to both ballast pumps (hulls 566: 736 × 256,
  574: 1088 × 256). After the round-start ballast neutralisation
  (`pumps-vents-oxygen.md` §8) their hulls hold close to that level, so each pump runs at
  flow % = 10 × (38.6 − level %) for a few seconds and then holds |flow %| ≤ 1: it uses
  up only a few seconds' worth of its delay (× |flow %| ÷ 100) and then stops wearing
  until someone steers up or down.
  The small pumps are inactive while their hulls are dry (the detectors send "0"), so
  their stress stays 1 and they do not wear. The machines that wear at idle are the 12
  junction boxes on live grids, the oxygen generator, the nav terminal, the status
  monitor, the reactor once it runs (not powered up at round start) and batteries
  while they charge or discharge.
- The engine timeline gains ≈ 0.1 s of delay and ≈ 0.2 s of stress ramp because `f`
  eases towards 100 (f ≥ 90 after 13 ticks); the reactor timeline gains the warm-up of
  `reactor.md` §17.1 (multiplier below 0.31875 for ≈ 10 s).
- Output on the way (machine specs): oxygen generator output × (c ÷ `M`)² (0.64 at
  80 %, 0.16 at 40 %, 0 broken) and draw 1000 × lerp(1.5, 1, c ÷ `M`) below 80 % (1100
  kW at 80 %, 1300 kW at 40 %); pumps flow × lerp(0.5, 1, c ÷ `M`); engines thrust ×
  lerp(0.5, 2, c ÷ `M`) (2 at full, 1.6 at 80 %); junction boxes and the reactor have
  no condition factor on their output.

## 16. Edge cases and quirks (reproduce)

1. Divisor quirk (§7.4 step 4): no held item → no progress (only reachable for
   repairables without required items).
2. Degree of success is unclamped; very high skill gives instant repair (§7.4).
3. Repair speed is scaled by prefab health; health upgrades lengthen repairs.
4. The setter stores sub-tolerance changes without bookkeeping (§1.2 step 6).
5. Stress is updated per stress-reporting component (two reporters → double rate).
6. The first engine/pump/reactor component decides the delay multiplier.
7. `MinDeteriorationCondition` uses the percentage of `M`, the repair threshold uses the
   percentage of default max.
8. Deterioration and its delay are frozen while anyone is fixing or tinkering.
9. Electrical safety checks only the first powered component (a light on the status
   monitor).
10. Sabotage and tinkering also set "was broken"; a later repair to full can grant skill.
11. Junction box zap/sparks only in single player.
12. Multiplayer clients never see "is tinkering".
13. The server's boost uses the current fixer's degree of success regardless of which
    client pressed.
14. `RepairSpeed` quality on tools is dead data; only the repaired item's quality counts.
15. Reactor water damage stops at 10 %; junction box water damage needs voltage > 0.1.
16. A condition drop that ends a door's weld removes `2d − weld before`, not
    `d − weld before` (§1.2 step 4).
17. Explosions bypass the attack path for items: no `itemdamagemultiplier`, no OnDamaged
    effects (§5.4).
18. Engines wear, run down their delay and build stress from the **smoothed** force,
    not the target: an engine told to run at 100 % without power never reaches |f| > 1
    and does not wear; a broken engine's force decays 10 %/tick but it cannot wear at 0.
19. Repair and sabotage add dt ÷ (`F` ÷ `H`) per tick, in that f32 order (§7.4 step 6).
20. The interface's "above default max" bar colour (a gradient between the reputation-high
    colours) is set after the bar is drawn and overwritten before the next draw, so it
    never shows: above the default max the bar is full and green (§8 step 5).
21. The fix animation never allows movement, even for sabotage and tinkering (§3 step
    7.1).

## 17. Test plan

Hand-written fixtures only (minimal item XML with `<Repairable>`, a powered component,
`<RequiredSkill>`, `<RequiredItem>`, `<StatusEffect type="OnFailure">`).

1. **Condition model**: `M` from health × multipliers × `m` × quality; percentage vs
   relative-to-default; `m` setter does not rescale; health multiplier keeps percent;
   invulnerable blocks decreases only; indestructible blocks all; tiny-change rule
   (store without bookkeeping, catch-up), 1e-7 → 0 without OnBroken.
2. **Broken transition**: OnBroken once, connections flagged, rise above 0 flags again.
3. **Deterioration**: each in-use predicate (pump inactive/unpowered/flow 1 vs 1.01,
   engine without power, junction box at 0.1/0.11, battery thresholds, light/fabricator
   never); 10-update batching and counter persistence; delay × multiplier per first
   machine component; delay end step does not wear; floor as start condition with
   overshoot; friendly outpost blocks; `CauseDeterioration` 1 s window.
4. **Stress**: rise/fall/cap per tick (6000 updates up, 3001 down); pump stress without
   power; engine voltage factor; engine stress, in-use and delay multiplier follow the
   smoothed force (target 100 with voltage 0 → no wear and no delay progress; powered
   target 100 → delay runs at |f| ÷ 100 while `f` eases up).
5. **§15.2 pump** tick numbers (7220 / 8820 / 15 210 and 14 410 / 24 000 / 62 400) with a
   fixed delay.
5a. **§15.5 timeline** per item with a fixed delay (both ends of each range): first wear,
   threshold and icon crossings and break/settle ticks; reactor settles at 9.997165.
6. **Success roll**: no effects → no roll; electrical unpowered (voltage 0.09 vs 0.1;
   reactor consumption 0.09) → no roll; seeded unsynced stream → OnFailure + OnUse
   order and the holdable's effects; mechanical items always roll.
7. **Repair progress**: §15.3 table (ticks 738 / 558 / 378, 399 hardened); per-tick
   increase at `F` = 10.5 is exactly 0.15873018 (f32 order of §7.4 step 6); talent sums
   per skill; quality; `F` ≤ 0 instant; empty-hands quirk → no progress; completion
   resets delay, clears selection, gains skill only if it was below the threshold.
8. **QTE**: slider decay, success test against fill, cooldown, boost +3d, failure
   probability with a seeded stream, server boost for the current fixer.
9. **Sabotage**: speed, floor, forced timer 60 s, forced rate max(rate, 1) above the min
   deterioration condition only, reactor case, non-traitor request → repair.
10. **Tinkering**: duration, damage `TinkeringDamage` ÷ H × 100 per s, exhaustion block,
    powered-by-tinkering on all powered components except batteries, reset each update.
11. **Overvoltage**: seeded draws → damage sequence and fire chance; cooldown only in
    overloaded non-broken updates; relay immediate break; no damage without a
    `Repairable`.
12. **Water**: `InWater` effects from a component; waterproof container chain; condition >
    0 gate; junction box voltage conditional; reactor > 10 conditional.
13. **Impacts**: tolerance/probability/damage (§5.6: impact 9 → −18, impact 6.5 → none);
    submarine impacts only for flagged prefabs without dynamic bodies, 0.1 s cooldown;
    recursion only into contained items with a body.
13a. **Damage formulas** (§15.4): attack on an item (×`itemdamagemultiplier`, dt only
    with `duration` ≠ 0, OnDamaged at ≥ threshold); welded-door absorption (still welded →
    unchanged; weld ends → `2d − weld before`); explosion item damage (body extent,
    falloff, `explosiondamagemultiplier`, no OnDamaged); EMP; junction box deterioration
    6000 steps.
14. **`condition_out`**: truncation (99.99 → "99"), `m` = 1.1 at full → "110", broken →
    "0", sent every update including broken.
15. **Network**: state and request bit layouts (byte parity once the networking spec
    lands); Tinker = 3 in 2 bits.
16. **Save round trip**: attributes written per the default/editable rule; delay not
    saved; `MaxRepairConditionMultiplier` kept.
17. **Parity (install, `#[ignore]`)**: every vanilla `<Repairable>` loads with the values
    of §4.4; Humpback machines' saved values equal the prefabs'.

## UNVERIFIED (needs the running game)

1. **Shipped build equals the public source for `Repairable` and overvoltage.** Check: in
   single player on the Humpback, enable debug draw, focus a pump at 100 % flow and read
   the stress multiplier climbing 0.05/s to 6 and "deteriorating at 7 units/min" (speed ×
   60, truncated); time the drop from 100 to 79 % after the delay (expected ≈ 28 s).
2. **Quick-time feel**: start a repair at 40 % and confirm that the slider moves from the
   right end leftwards, slowing down, and that a press succeeds only once the slider is
   left of the bar's fill end; confirm +3 × d per success (debug draw condition readout).
3. **Empty-hands quirk**: with a test mod item whose `<Repairable>` has no
   `<RequiredItem>`, damage it below 80 % (`damageitem`/console), select it with empty
   hands, press Repair and confirm the condition does not rise; with any item in hand it
   rises.
4. **Multiplayer zap**: on a dedicated server overload a junction box until it breaks and
   confirm clients see no spark burst or zap sound at the moment of breaking (single
   player shows both).

## Decisions for the user

None.

## Findings for other specs (applied to `game-loop.md` §3.4 and `power.md` §7.3, §11)

- `game-loop.md` §3.4: "ignores changes below 10⁻⁶" — the value is stored anyway; only the
  bookkeeping is skipped, and the tolerance is relative to the last recorded condition
  (§1.2 step 6 here).
- `power.md` §7.3 step 6: the zap sound and sparks play only in single player.
- `power.md` §11 "Deterioration" row: the full list of in-use predicates is §4.1 here
  (pump also needs active and power; engine needs no power; oxygen generator current flow
  > 0.1; lights, fabricators, deconstructors never).

## Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Repairable.cs` (studying):
  "Condition model hooks, attributes/defaults/legacy thresholds, campaign fail multiplier,
  update order, condition_out, stress multiplier, 10-update deterioration with delay
  multiplier and floor, forced deterioration, success roll with unpowered-electrical
  safety, best repair item, fix duration formula with the no-item divisor quirk, prefab-
  health scaling, max repair condition multiplier, completion, QTE boost, stopping,
  sabotage, tinkering. (spec: docs/specs/repair.md §2–§7, §10–§11)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Repairable.cs` (studying):
  "Interface visibility and layout, QTE slider and press rule, damage particles, repair
  sound, fake broken, debug readout, client event read/write. (spec: docs/specs/repair.md
  §7.1, §7.6, §8–§10)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Components/Repairable.cs` (studying):
  "Initial state event, request validation (access, required items, non-traitor sabotage →
  repair, start guard), boost on request, state event fields. (spec: docs/specs/repair.md
  §10)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs` (append): "Condition model:
  max condition factors, multipliers' setters, flags, setter order incl. relative 1e-6
  no-change rule, AddDamage, impacts, water check for InWater effects. (spec:
  docs/specs/repair.md §1, §5.2, §5.6)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Power/PowerTransfer.cs`
  (append): "Overvoltage summary, cooldown only in overloaded non-broken updates, zap
  single player only. (spec: docs/specs/repair.md §5.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/RepairTool.cs`
  (append): "Item hits on damagedbyrepairtools items as hook. (spec: docs/specs/repair.md
  §5.5)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/CampaignMode.cs`
  (append): "Bought item repair (main + docked player subs, items with Repairable) and
  item repair cost Σ FixDurationHighSkill × damage fraction, cap 2000. (spec:
  docs/specs/repair.md §7.12)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Quality.cs` (append):
  "Condition stat in max condition; RepairSpeed read only from the repaired item. (spec:
  docs/specs/repair.md §1.1, §7.4)"

## Implementation status (Abyssal)

Friendly outpost level (2026-12-22): the round build sets `RepairConfig::friendly_outpost` for outpost levels
whose location type's outpost team is FriendlyNPC or Team1 (reputation ignored), so no item wears
spontaneously there (§4.1). Damage from attacks, explosions and overvoltage still applies in single player
(outposts are indestructible only in multiplayer, `outpost-generation.md` §13).

Interface, client visuals and the fix animation (2026-12-21, from this spec only):
- §7.1 should-draw rule and §8 contents: `Simulation::repair_interfaces` (per component:
  shown, header/description ids, skills with round(level × multiplier) and the viewer's
  level, c, M, M ÷ m, fixer and action, traitor/tinkerable/can-tinker, sabotage minimum);
  `abyssal-ui/src/hud/machines/repair.rs` builds the panel inside the component's
  `<GuiFrame>` (80 % × 75 % group, 5 % spacing; header `LargeFont`, description
  `SmallFont` wrapped, `RequiredRepairSkills`, skill lines red below the requirement; bar
  row 20 % with `DeviceProgressBar` 60 % and the Repair button 40 %; Sabotage/Tinker row
  15 % with `GUIButtonSmall`, hidden unless relevant). Fill gradient `Red` → `Orange` →
  `Green` (GUI colour slots); the "N%" overlay above the default max; "Repairing" with
  1–3 dots at 2 steps/s; the 2 px slider 10 px taller than the bar (details below).
- Buttons: release → `Simulation::request_component_repair` (consumed at the next
  update, §7.2); button-down on the enabled Repair button while the viewer repairs → the
  client's `QuickTime::press(c ÷ (M ÷ m))`, UI sound `Increase`/`Decrease`, then
  `component_repair_boost`. The client slider (`view/machines_repair.rs`) runs per frame
  while the controlled character is the fixer with Repair and resets otherwise.
- `interaction.md` §14.2 hudpriority: when any active interface has `hudpriority` > 0
  only the highest stay (a damaged machine shows only its repair frame); with a
  screwdriver the connection panel and the repair interface are active together.
- The viewer's `start_on_select` stand-in is removed; `RepairConfig::start_on_select`
  stays as a headless test convenience (off by default, documented as not the original's
  rule).
- §3 step 7.1 fix animation: `sim/characters/use_item.rs` (`animation.md` §12.1
  `UpdateUseItem`): UsingItem state with the 0.05 s timer, both hands pulled to the
  item's world position + (0, 100 × ((c ÷ M) mod 0.1)) px, clamped to 0.9 × arm length
  from the shoulder before and after the offset, crouch for low targets; the "movement
  not allowed" branch (stop, face, walk toward) exists but the fix uses movement allowed
  unless climbing (spec gap below). §7.7 stopping ends the UsingItem state. Bots get it
  through the same Repairable update (`ai_start_repair` → `fix::start`).
- §9: damage particles of the §2.2 emitters at the item's world position every tick
  while the percentage is in [min, max] (`view/repair_visuals.rs`); the `repair` tag loop
  at every item with a fixer, restarted when it ends, faded out when fixing stops
  (`view/audio/repair.rs`); HUD broken-item icons (`character-hud.md` §11.1, §11.4:
  `Simulation::broken_item_markers`, `abyssal-ui/src/hud/character/indicators.rs`);
  status monitor distortion was already in `sim/minimap.rs`; broken sprites by
  percentage were already in `view/items/` (items with broken sprites are drawn per
  frame).

Deviations and gaps of this part:
- Broken sprites use c ÷ M (`view/items/draw.rs` `condition_percent`), not c ÷ (M ÷ m);
  equal while `m` = 1 (they differ with the talent stat `MaxRepairConditionMultiplierMechanical`).
- Fake broken (psychosis) is not modelled (no psychosis yet).
- Broken-item icons: every loaded submarine counts as the character's team's (no teams or
  wrecks yet); render culling is the view rectangle.
- Spec gaps settled from the reference (2026-12-21) and **implemented** (same day):
  1. §3 step 7.1: the fix animation always uses movement not allowed (`fix::fix_animation`;
     test `fixing_allows_no_movement`). The fixed-direction secondary controller
     exception of `animation.md` §12.1 is not modelled.
  2. §8 tree: stretch on; header relative 15 %, `LargeFont`, top-centre; description
     `SmallFont` wrapped (always present, 0 high when empty); heading `SubHeadingFont`;
     skill lines `SmallFont` "   - name: N" with the language's punctuation rule, red
     below the unrounded level × multiplier; overlay `SubHeadingFont`.
  3. Bar row: relative spacing 2 %, Repair button anchor top-centre, min width 1.2 × the
     text width (row min size the same), text auto-squeezed horizontally (the earlier
     "fit to the longest variant" is gone); extra row absolute spacing 5 px × UI scale,
     Sabotage/Tinker and the row only in the layout while visible; "Sabotaging"/
     "Tinkering" get the dots too; button-down on Sabotage while repairing is also a
     quick-time press.
  4. No reputation colour: the fill is the clamped gradient; above the default max only
     the overlay shows.
  5. Slider colours and the bar flash of §8 step 2 (`bar_color`, `slider_color`).
  6. Slider geometry of §8 step 4: inner area = the bar minus its style padding (from the
     fill child); the fill sprite's slice borders are **not** subtracted yet (vanilla
     `DeviceProgressBar` fill has none, `gui-layout.md` §10.11). The slider is drawn at
     rest (right end) when nobody fixes.
  7. §7.6 sliders per component of the selected item run while any fixer (any action)
     works, reset on stop; presses count only while the viewer repairs.
  8. `Description` literal; header chain element id → item `header` id → element `name`
     literal → empty (`machines_repair::resolve_header`).
  9. §9 emitters get the item's current hull (hull at its world position) as the guess.
     Not run-for-hidden-items: not checked (snapshots carry no hidden flag).
  - `character-hud.md` §11.4: list rebuilt every 1 s with the visibility ray and render
    culling (view rectangle at the rebuild); per frame only `item_interactable_by`; the
    distance alpha from C (full to 500, 0 at 1000); indicator range [100, ∞) from the
    camera centre.

Tests: `crates/abyssal-ui/src/hud/machines/repair.rs` (button rules, overlay, dots, slider
geometry), `crates/abyssal-ui/src/hud/machines/tests.rs` (`repair_interface_layout`:
frame (568, 741, 400, 180), bar 192 × 27 at x 608, button 128 × 27 at x 800;
`repair_interface_buttons`: release starts, press while repairing is a quick-time press,
disabled when someone else works or full; `repair_fill_colours`),
`crates/abyssal-sim/tests/repair.rs` (`interface_should_draw_rule`,
`interface_buttons_repair`, `fix_animation_targets_the_item`),
`crates/abyssal/src/view/machines_repair.rs` (hudpriority filter, slider runs only while
repairing), `crates/abyssal/src/view/audio/repair.rs` (loop starts, follows, restarts,
fades), `crates/abyssal/src/view/repair_visuals.rs` (emitter range ends),
`crates/abyssal-ui/src/hud/character/indicators.rs` (§11.1 range, fade, clamp, arrow,
de-overlap); ignored install tests
`crates/abyssal-sim/tests/repair_install.rs::humpback_interface_repairs_pump_and_junction_box`
(Use key with wrench/screwdriver, interface shown, Repair requests, 441 ticks each from
30 % at skill 100) and `crates/abyssal/src/view/viewer.rs::the_repair_interface_repairs_a_pump`
(only the repair frame (400 × 180) shows; a click on Repair starts and completes it).

Machines audit fixes (2026-12-20): the engine's in-use test, delay multiplier and stress
use the smoothed force (§4.1–§4.3); the repair/sabotage increment is dt ÷ (F ÷ H) in this
f32 order (`math::repair_increment`, §7.4 step 6); power-net condition writes
(overvoltage, relays) go through the condition setter (Indestructible/Invulnerable,
OnBroken right after the component update); EMP follows the first powered component's
`VulnerableToEMP` (`attacks-and-explosions.md` §9.6). The failed quick-time boost already
shocked without an unpowered exemption (§7.6). Tests: `tests/machine_damage.rs`, unit tests
`repair_increment_f32_order`; ignored install test `humpback_timeline_start`
(`tests/repair_install.rs`: §15.5 first-wear ticks of the 12 boxes, the oxygen generator
and the status monitor over the first 125 s, plus `power.md` §7.7 box properties and one
grid). Still open: in-use only sees powered parts registered in the power net (audit item
"low": no vanilla case).

Implemented from this spec only (no reference reading) in `crates/abyssal-sim/src/sim/repair/`
(`mod.rs` state, API, snapshot; `wear.rs` §4; `fix.rs` §7; `damage.rs` §1.2, §1.4, §5;
`math.rs` formulas and the client quick-time slider) and
`crates/abyssal-content/src/prefabs/repairable.rs` (§2.1–§2.2 data, content errors).

Done:
- §1.1 max condition `M` = health (capped) × `HealthMultiplier` × `m` (campaign and quality
  factors are 1); `HealthMultiplier`, `InvulnerableToDamage` loaded from `.sub` items;
  `m` written by repairs recomputes `M` without touching `c`.
- §1.2 setter: non-finite ignored, indestructible / invulnerable, store-then-tolerance
  rule, 0 crossings flag the power net and run OnBroken at once
  (`repair::set_condition`, also behind `Simulation::set_item_condition`). Deviation: the
  10⁻⁶ test compares with the previous stored value, not the last *recorded* one (same for
  every write that is not itself below the tolerance).
- §2: every attribute, legacy threshold names, `inheritrequiredskillsfrom`, `name` instead
  of `identifier` and swapped emitter ranges reported as content errors; saved values win.
- §3 update order in the item loop at the component's place (every `Repairable`
  component, broken or not): interface request, tinkering reset, `condition_out`, stress,
  forced timer, 10-update deterioration or the fixer branch.
- §4 in-use predicates of the §4.1 table, last-active window
  (`Simulation::mark_item_in_use`), delay multiplier of the first engine/pump/reactor,
  stress per reporting component, floor as a start condition, forced deterioration.
- §5.1 junction box overvoltage and relays stay in `sim/power`; the zap/sparks hook is
  `RepairEvent::Zap` (single player). §5.2 water and §5.3 fire are the content effects
  run by `sim/effects`. §5.4–§5.5 `Simulation::damage_item` (flags, multipliers,
  OnDamaged), EMP `Simulation::emp_item`, restorers `Simulation::restore_item`.
- §7.2 start with the success roll on the unsynced stream (no effects / `cannotrepairfail`
  / unpowered electrical → no roll; OnSuccess|OnFailure then OnUse of the component, then
  of the tool's holdable), §7.3 best tool, §7.4 progress formula with the no-tool quirk,
  §7.5 completion (selection cleared, new delay), §7.6 boost (`Simulation::repair_boost`,
  slider in `math::QuickTime`), §7.7 stopping, §7.10 sabotage, §7.11 tinkering (pump
  boost and powered-by-tinkering; engine and fabricator boosts are hooks in their specs).
- API for interaction and AI: `request_repair` (interface button: consumed at the item's
  next update), `start_repair` (immediate, AI/network), `stop_repair`, `repair_progress`,
  `item_repair(_mut)`; `RepairConfig::start_on_select` turns the interaction's
  `RepairStarted` event into a Repair request (headless test convenience, off by default;
  the viewer uses the interface).
- `SimSnapshot::repairs`: condition, percent of default max, broken, needs repair, icon,
  fixer, action, deteriorating, delay, stress, forced time.

Stand-ins and hooks:
- Characters have no skills or talents yet: `RepairStats` (component, set with
  `Simulation::set_repair_stats` / `set_character_skill`); absent = every skill and stat 0,
  not a traitor. Skill gain, achievements and talents are `RepairEvent::Completed` /
  `Sabotaged` with the skills that gain (`SkillSettings.xml` values not read yet).
- Impacts (§5.6): `sim/item_impacts.rs` (2026-12-22), with the instance's saved properties.
- Not modelled: campaign multipliers (§1.1, §2.5 `RepairFailMultiplier`), `Quality`, network events (§10: state
  changes are reported as `RepairEvent`s). AI (§12) is in `sim/ai`; interface and client
  visuals (§8–§9): see the section above.
- Pump and oxygen generator draw use condition ÷ M for the repair threshold
  (`power::MachineDraw::repair_factor`), not the percentage of the default max; equal while
  `m` = 1.

Findings:
- §5.1 / §15.1: 15.8 s is the mean-rate estimate. The expected break time of the random
  process with the same rules is ≈ 18.6 s (Monte Carlo, 20 000 runs); the fixture test's
  40 fixed seeds give 19.5 s.

Tests: `crates/abyssal-sim/src/sim/repair/math.rs` (§15.3 table incl. the hardened
wrench, degree of success, divisor quirk, stress, slider),
`crates/abyssal-content/src/prefabs/repairable.rs` (parsing, errors, legacy names),
`crates/abyssal-sim/tests/repair.rs` (§15.2 pump ticks 7220 / 8820 / 15 210 and
14 410 / 24 000 / 62 400, §15.3 repair ticks 738 / 558 / 378 and 399, success roll and
effect order, unpowered electrical safety, empty-hands quirk, stopping, busy guard,
sabotage and forced wear, tinkering, boost, overloaded junction box statistics and zap,
condition model, attacks, last-active window), ignored
`crates/abyssal-sim/tests/repair_install.rs` (all 125 vanilla `Repairable`s load without
errors with the §4.4 values, Humpback's 54 saved values equal the prefabs', Humpback
machines wear with the reactor running, an overvolted Humpback junction box breaks, a
human with a wrench repairs a Humpback pump from 40 % in 558 ticks, a failed start on a
powered junction box gives electric shock and burns).

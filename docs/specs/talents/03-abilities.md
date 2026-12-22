# Talents, part 3: instances, ability groups, conditions, triggers

How a talent acts: the per-character instance, its ability groups, when they run, how
conditions and abilities are evaluated, and the full list of triggers. The individual
ability and condition types are in `04-catalogue.md`.

## Sources

- `T/CharacterTalent.cs`, `T/AbilityGroups/CharacterAbilityGroup.cs`,
  `T/AbilityGroups/CharacterAbilityGroupEffect.cs`,
  `T/AbilityGroups/CharacterAbilityGroupInterval.cs`
- `T/Abilities/CharacterAbility.cs`, `T/Abilities/AbilityInterfaces.cs`,
  `T/Abilities/AbilityObjects.cs`,
  `T/Abilities/AbilityConditionals/AbilityCondition.cs`,
  `.../AbilityConditionData/AbilityConditionData.cs`,
  `.../AbilityConditionDataless/AbilityConditionDataless.cs`
- `S/Enums.cs` (`AbilityEffectType`)
- Fire sites (§5): `S/Characters/Character.cs`, `S/Characters/CharacterInfo.cs`,
  `S/Characters/Limb.cs`, `S/Characters/Health/CharacterHealth.cs`,
  `S/GameSession/GameSession.cs`, `S/Events/Missions/Mission.cs`,
  `C/Events/Missions/Mission.cs`, `V/Events/Missions/Mission.cs`,
  `S/Items/Item.cs`, `S/Items/Components/Repairable.cs`,
  `S/Items/Components/ItemContainer.cs`, `S/Items/Components/Holdable/Pickable.cs`,
  `S/Items/Components/Holdable/RangedWeapon.cs`, `S/Items/Components/Holdable/RepairTool.cs`,
  `S/Items/Components/Machines/Fabricator.cs`, `S/Items/Components/Machines/Deconstructor.cs`,
  `S/Map/Structure.cs`, `S/Map/Explosion.cs`, `S/Map/Map/Map.cs`, `S/Map/Map/Location.cs`,
  `S/StatusEffects/StatusEffect.cs`
- `L/Utils/ReflectionUtils.cs` (element name → type lookup)

## 1. The talent instance

### 1.1 Construction

Built by GiveTalent (`02` §7.1) for one character from the prefab's element. Children,
names compared lower-case:

| Child | Result |
|---|---|
| `AbilityGroupEffect` | an effect group (§2.1) registered under its trigger type |
| `AbilityGroupInterval` | an interval group (§2.2) |
| `AddedRecipe itemidentifier` | recipe unlocked while the instance exists (`05` §6); empty → content error |
| `AddedStoreItem itemtag` | store access for items with that tag (`05` §6); empty → content error |
| anything else | ignored (`Icon`, `Description`, `Migrations` belong to the prefab) |

Effect groups are kept per trigger type in **file order** (the order inside one type is
the order they run). Interval groups are kept in file order.

### 1.2 Element names of conditions and abilities

The element name of each child of `<Conditions>`/`<Abilities>`/`<FallbackAbilities>` is a
type name, matched **case-insensitively** against the condition and ability types of
`04-catalogue.md`, or against a type's **previous name** (only one in 1.15.40.0:
`AbilityConditionItemInSubmarine` = `AbilityConditionInSubmarine`, used by vanilla
`scavenger` and `scrapsavant`). Unknown name → content error, element skipped (for a
condition: **the remaining conditions of that `<Conditions>` element are skipped too**, so
the group has fewer conditions). An ability name used inside `<Conditions>` or vice versa
is an error (Abyssal: content error and skip; the original fails with an unhandled
construction error).

### 1.3 Errors

Every error and warning in this part and in `04-catalogue.md` is raised while building an
instance (runtime), or while running it. Abyssal may parse each prefab's ability data once
at content load into an immutable description, but it must report the errors as console
errors at the times the original does (each time an instance is built) and must not treat
them as package load errors. Constructors that raise an error still produce the object
with defaults unless stated otherwise.

### 1.4 Mutable state

Everything below that "remembers" something (trigger counts, interval timers, last
state/values of stat modifiers, opened containers, the re-entrancy guard) belongs to the
instance. It is lost on a reset and on respawn (a new body gets new instances), never
saved. Abyssal: one ECS component on the character holding the instances.

## 2. Ability groups

### 2.1 Effect group (`<AbilityGroupEffect>`)

Attributes: `abilityeffecttype` (default `None`; parsed case-insensitively against §5; an
invalid name → content error and the group is filed under `Undefined`; the value
`Undefined` → content error; groups under `Undefined` never run), `maxtriggercount`
(int, default int max).

Children (names lower-case): `Conditions` or `Condition` → conditions (all must match;
several such elements append); `Abilities` → main abilities; `FallbackAbilities` →
fallback abilities; anything else → content error. Each child element of `Abilities` /
`FallbackAbilities` is one ability (§1.2); a failed one is skipped with an error.

Warning at construction: type `OnDieToCharacter` with any main ability that requires the
character to be alive (§3.1) — such abilities never run.

### 2.2 Interval group (`<AbilityGroupInterval>`)

Same children and `maxtriggercount`; plus `interval` (seconds, float, default 0 = every
update) and `effectdelay` (seconds, default 0). Its trigger type is `Undefined` (it never
reacts to triggers).

### 2.3 Activation (unlock and spawn)

When an instance is activated (GiveTalent step 5) every **effect** group (all types,
interval groups **excluded**) is activated with `addingFirstTime`:

1. Type `None` only: if any condition fails in the dataless form (§4.2) → this group is not
   activated at all (no initialisation). Other types skip the check.
2. Every main ability **and every fallback ability** gets its initialisation call with
   `addingFirstTime` (`04-catalogue.md`, column "Init").

So "passive" talents are effect groups of type `None` whose abilities do their work in the
initialisation (give stat, flag, resistance, permanent stat, item stats, …). A `None`
group never runs again after activation (nothing fires type `None`).

### 2.4 Triggering an effect group

`CheckTalents(C, type, object)` → for each instance of C in instance-list order, for each
effect group of that type in file order:

1. The group is inactive (§4.3) → skip.
2. times triggered ≥ `maxtriggercount` → skip.
3. applicable := every condition matches the object (§4.1). The list to run := main
   abilities if applicable, else fallback abilities.
4. Each ability of the list that is viable (§3.1) applies its effect with the object
   (§3.3).
5. If the list is non-empty (even if no ability was viable), times triggered += 1.

Crew variant `CheckTalentsForCrew(crew, type, object)` (only used for
`OnGainMissionMoney`): for each crew character, each instance; a talent whose prefab has
`abilityeffectsstackwithsametalent="false"` is checked only for the **first** crew member
that has it (vanilla: `affiliation`); then as above.

**Preview** (`PreviewTalentEffects`, used for mission reward texts): like triggering, but
step 4 runs only abilities that do nothing except modify the ability object
(`CharacterAbilityModifyValue`), and step 5 does not count.

### 2.5 Interval update

Every character update (`game-loop.md` §4.2: after "attackers", **before** the dead
check, so dead characters update too), for each instance in list order (a for-loop by
index, so instances added during the loop also update in this pass), for each interval
group in file order, with dt = the character update's delta time:

1. Inactive → skip.
2. t += dt; if t < `interval` → stop.
3. matched := times triggered < `maxtriggercount` **and** every condition matches in the
   dataless form (§4.2). If matched: delay timer += t; matched := delay timer ≥
   `effectdelay`. Else delay timer := 0.
4. If not matched and the group has fallback abilities → run the fallbacks; else run the
   main abilities. If the group has fallbacks, the "conditions matched" value passed on is
   **true** whichever list runs.
5. Each viable ability gets the interval call with (matched, t) (§3.2).
6. If the passed value is true → times triggered += 1.
7. t := 0.

Note: with no fallbacks and a failed condition the main abilities still get the call with
"false" — that is how state abilities (stat/flag/resistance modifiers) switch off.
`effectdelay` accumulates the whole elapsed time t of each successful check (vanilla
`nonthreatening`: flag after 2 s of being ragdolled, interval 0).

## 3. Abilities (common rules)

### 3.1 Viability

An ability runs only if (a) it allows client simulation or this machine is not a
multiplayer client (`07-multiplayer.md`), and (b) `requiresalive` (default **true**) is
false or the character is not dead.

### 3.2 Interval call

- Abilities of kind **"apply on interval"** (`04-catalogue.md` "Int" = A): if matched →
  apply the effect without an object (§3.3). Not matched → nothing.
- Abilities of kind **"state"** ("Int" = S): their state update with (matched, t) —
  each type defines it (e.g. add a stat while matched, remove it when not).
- Other abilities (no "Int" entry): console error "does not work in interval groups",
  every time.

### 3.3 Applying with an object

`apply(object)`: object absent → the type's object-less effect; else the type's
object effect. A type lacking the needed variant logs a warning ("used improperly")
each time. A type receiving an object of the wrong kind logs "incompatible ability"
(where the catalogue says so) or silently does nothing.

### 3.4 Effect delta time

Status effects applied by abilities use dt = the interval group's elapsed time t (§2.5)
when the ability belongs to an interval group, else **1.0**. (Vanilla status effects in
talents mostly set `disabledeltatime="true"`.)

### 3.5 Status effects inside talents

`<StatusEffects>` children of an ability (A.1–A.8, A.40, A.51 of `04-catalogue.md`) are
ordinary status effects (`status-effects.md`), parsed when the instance is built, with
the talent identifier as their parent name. Abilities apply them with the action type
**`OnAbility`**, so only effects declared `type="OnAbility"` do anything (vanilla talents
use nothing else). Their targets come from the effect's own target types as mapped by A.1;
`delay`, `duration`, `interval`, `stackable`, `disabledeltatime`,
`multiplyafflictionsbymaxvitality`, `<SpawnItem>`, `<ReduceAffliction>`, sounds and
particles all work as in any status effect. Most vanilla talent effects apply afflictions
of type `talentbuff` (`Content/Talents/*/Afflictions*.xml`, 64 generic prefabs) whose
`<StatValue>` / `<AbilityFlag>` / resistance entries carry the actual bonus while the
affliction is active (`afflictions.md`); a reset removes all `talentbuff` afflictions
(`01` §6.2).

The reverse direction — status effects outside talents acting on talents — is
`<GiveExperience>`, `<GiveTalentInfo>`, `<RefundTalents>` and `<TalentTrigger>`
(`status-effects.md` §11.6; trigger `OnStatusEffectIdentifier`, §5).

### 3.6 Crew-wide effects

A talent reaches other characters only through: abilities that target allies (A.2, A.3,
A.6, A.7, A.10 with `targetallies`, A.17 with `targetallies`, A.22, A.46, A.51); ally
triggers (`OnAlly…`, `OnCrew…`, `OnItemDeconstructedByAlly`; `03` §5), which run the
**ally's** talents with the actor's object; the crew-summed stats
`MissionExperienceGainMultiplier` and `MissionMoneyGainMultiplier` and the crew maximum of
store, reputation and hire stats (`05` §3); item talent stats on shared machines (`05`
§5); and campaign-wide effects (money, metadata, upgrades, reputation). There is no
"aura" mechanism besides interval groups that re-apply short `talentbuff` afflictions to
allies every ~0.9 s (vanilla `inspirationalleader`, `camaraderie`, `genetampering`, …).

## 4. Conditions

### 4.1 Common attributes and kinds

Every condition reads `invert` (default false). Two kinds:

- **Data conditions** need the ability object. With an object: result = specific test,
  inverted if `invert`. **Without an object** (from an interval group, a `None`
  activation, or a trigger that passes none): the dataless form logs the content error
  "data condition in a state-based ability" and returns **false** (not inverted); the
  object form with an absent object returns `invert`. A data condition receiving an object
  of the wrong kind logs an error and its test is false (then inverted).
- **Dataless conditions** ignore the object: result = test, inverted if `invert`.

Exceptions: `AbilityConditionCharacter` and its subclasses accept no object (they use the
talent owner), and `AbilityConditionInSubmarine` falls back to a dataless test
(`04-catalogue.md` C-entries).

### 4.2 Forms

- object form: used by effect-group triggering (§2.4) with the trigger's object;
- dataless form: used by `None` activation (§2.3) and interval groups (§2.5).

### 4.3 Client simulation

Every condition allows client simulation except `AbilityConditionServerRandom`. A group
with such a condition is **inactive** on multiplayer clients (set while building); single
player and servers are unaffected.

### 4.4 Target types (used by several conditions)

Values (case-insensitive; unknown → content error and `Any`): `Any`, `Enemy` (not
friendly to the talent owner by `ai-human.md` §6.1, without the same-team restriction),
`Ally` (friendly), `NotSelf`, `Alive`, `Monster` (not human and not a pet),
`InFriendlySubmarine` (the target is in a submarine whose team equals the owner's team).
A list matches when the target exists and every listed type matches; an empty list
matches any existing target.

## 5. Triggers (ability effect types)

Order = the original enum order, except that `OnAttackResult` stands before `OnAttacked`
there (the order is an interoperability fact for mods; the numeric values
are not saved or sent). "Recv" = whose talents are checked; "Obj" = ability object with
its fields; "Uses" = vanilla effect groups of that type (182 effect groups in total;
`None` 81).

| Type | Fires when (authority unless noted) | Recv | Obj | Spec of the site | Uses |
|---|---|---|---|---|---|
| `Undefined` | never | — | — | — | 0 |
| `None` | never (activation only, §2.3) | — | — | — | 81 |
| `OnAttack` | an attack data is built for a hit with an attacker (character attack on a limb; each damaged limb of an explosion), before the attack multipliers | attacker | attack data: source attack, target (Character), attacker, damage multiplier (1), added penetration (0), afflictions (none), implode (false) | `character-health.md` §5.5, `attacks-and-explosions.md` §9.3 | 20 |
| `OnAttacked` | right after `OnAttack`, same object | target | same object | same | 2 |
| `OnAttackResult` | after a character attack's damage is applied, with an attacker | attacker | attack result | `character-health.md` §5.5 | 0 |
| `OnAttackedResult` | same moment | target | same | same | 2 |
| `OnGainSkillPoint` | a skill's integer part rose (after the extra level gain) | the character | skill gain: value = max(increase, 1), skill id, the character, "gained from ability" | `character-info.md` §4.6 | 1 |
| `OnAllyGainSkillPoint` | same moment | each friendly crew member of the character (incl. itself) | same | same | 0 |
| `OnRepairComplete` | a repair brings a **broken** item to full condition | the fixer | item | `repair.md` | 12 |
| `OnItemFabricationSkillGain` | per required skill after fabricating, before the skill gain | user | value = gain, skill id | `fabricators.md` | 0 |
| `OnItemFabricatedAmount` | fabrication finished, before the quality roll (not for fixed-quality recipes) | user | value = amount, item prefab | `fabricators.md` | 0 |
| `OnItemFabricatedIngredients` | ingredients chosen, before they are removed | user | the ingredient item list (no interfaces) | `fabricators.md` | 1 |
| `OnAllyItemFabricatedAmount` | just before `OnItemFabricatedAmount` | each friendly crew member of the user | same as amount | `fabricators.md` | 0 |
| `OnOpenItemContainer` | an item container is selected (opened) by a character | the character | item | `item-containers.md` | 2 |
| `OnUseRangedWeapon` | a ranged weapon fired (after the reload timer is set) | user | item | `handheld-weapons.md` | 7 |
| `OnReduceAffliction` | an affliction reduction with an attacker, amount per matching affliction > 0 | the attacker | value = amount per affliction, the character being treated | `character-health.md` (reduce on limb) | 1 |
| `OnAddDamageAffliction` | per affliction while a limb takes damage with an attacker, after modifiers | attacker | affliction (replaceable), the damaged character | `character-health.md` §5.5 step 3 | 5 |
| `OnRagdoll` | a character starts ragdolling (not while hanging on a rope) | the character | none | `animation.md` | 0 |
| `OnRoundEnd` | round end, after missions | every session crew member | none | `round-flow.md` §9 step 3d | 4 |
| `OnLootCharacter` | the selected character changes (also to **none**) | the selecting character | character = the newly selected one (may be absent) | `cpr-and-dragging.md` | 3 |
| `OnAnyMissionCompleted` | round end, if any mission completed | every session crew member | none | `round-flow.md` §9 step 3c | 5 |
| `OnAllMissionsCompleted` | round end, if there were missions and all completed | same | none | same | 0 |
| `OnGiveOrder` | a new non-dismiss order is given to a character | the order giver | character = the ordered one | `crew-and-orders.md` | 0 |
| `OnCrewKillCharacter` | a character dies with a known killer | every friendly crew member of the killer | kill: character = victim, killer | `character-health.md` §11 | 0 |
| `OnKillCharacter` | same, after the crew variant | the killer | same | same | 4 |
| `OnDieToCharacter` | a character dies (cause ≠ disconnected), before the kill record | the dying character | character = the killer (may be absent) | same | 2 |
| `OnAllyGainMissionExperience` | mission completed, per receiving crew member | every **other** session crew member | value = individual multiplier (1), mission, character = the receiver | `missions.md` §6.6 | 3 |
| `OnGainMissionExperience` | same, after the ally pass | the receiver | same | same | 10 |
| `OnGainMissionMoney` | mission completed, final reward | session crew via the crew variant (§2.4) | value = money multiplier (1), mission | `missions.md` §3.3 | 4 |
| `OnCrewGainMissionReputation` | a positive mission reputation reward is given (or previewed) | every session crew member | value = multiplier (1), mission, character none | `missions.md` §6.6 | 1 |
| `OnLocationDiscovered` | a location is discovered with talent checks on | session crew | location | `campaign-map.md` | 0 |
| `OnItemDeconstructed` | per deconstructed item, with a user | user | item, character = user | `fabricators.md` | 0 |
| `OnItemDeconstructedByAlly` | same | each friendly crew member of the user | same | same | 0 |
| `OnItemDeconstructedMaterial` | same, after the ally pass | user | value = output multiplier (1; truncated to an integer after), item prefab | same | 3 |
| `OnItemDeconstructedInventory` | per product of a deconstructed item, before it spawns (corrected 2026-12-22: not once per item) | user | item = the deconstructor, item prefab = the deconstructed one | same | 0 |
| `OnStopTinkering` | tinkering ends | the fixer | none | `repair.md` | 0 |
| `OnItemPicked` | a pick with picking time > 0 starts | picker | value = picking time, item prefab | `inventory.md` | 1 |
| `OnItemSelected` | the primary selected item is set to an item | the character | item | `interaction.md` | 1 |
| `OnGeneticMaterialCombinedOrRefined` | genetic material combined/refined in a deconstructor | user | none | `genetics.md` §3 | 0 |
| `OnCrewGeneticMaterialCombinedOrRefined` | same | friendly crew of the user | none | same | 0 |
| `AfterSubmarineAttacked` | a structure of a submarine takes damage > 0 from an attacker | **every** character in the world | character = attacker, submarine | `wall-damage.md` | 1 |
| `OnApplyTreatment` | a medical item is applied to a character by a user | user | character = target, user, item, target limb | `medical-treatment.md` | 3 |
| `OnStatusEffectIdentifier` | a status effect with `<TalentTrigger>` hits a character | that character | the effect identifier | `status-effects.md` §11.6 | 0 |
| `OnRepairedOutsideLeak` | a weld stops a section leaking from outside | the welder | none | `repair-tool.md` | 1 |
| `OnLocationVisited` | first visit in person to a location | session crew | location | `campaign-map.md` | 2 |

Not authority-gated in the original: attack, skill, select, ragdoll and pick triggers run
on every machine that runs the site; most abilities then refuse to run on multiplayer
clients (§3.1). Mission, round-end and deconstruction triggers run only on the authority.

"Friendly crew" here is always `GetFriendlyCrew` (README Terms), which includes the
character itself — so `OnAllyGainSkillPoint`, `OnAllyItemFabricatedAmount`,
`OnItemDeconstructedByAlly` and `OnCrewKillCharacter` also reach the acting character's own
talents.

## 6. Re-entrancy and ordering notes

- Abilities that apply status effects guard against re-entering themselves (an effect that
  re-triggers the same ability is ignored while the first application runs).
- Triggers that modify a value or list in the object (attack data, afflictions, value
  objects, ingredient list) must run synchronously inside the fire site; the site reads
  the object afterwards.
- Iteration orders over "session crew" in the original come from hash sets with no defined
  order; they matter only for unsynced random draws and for which crew member's
  non-stacking talent wins (identical effects in vanilla). Abyssal: crew-list order.
- `CheckTalents` iterates the instance list directly; an ability that adds a talent while
  being triggered would fail in the original (no vanilla case). Abyssal: append and run the
  new instance only from the next trigger.

## Test plan

1. Activation: a `None` group with a failing condition does not initialise; with a
   passing one it initialises main and fallback abilities; `addingFirstTime` reaches the
   abilities.
2. Effect group: conditions all-or-fallback; trigger counting with an empty list (no
   count) and with non-viable abilities (counts); `maxtriggercount` 1.
3. Interval: `interval` 0.9 with dt 1/60 runs at the 55th update (t ≥ 0.9 in single
   precision: check the exact tick in the test); `effectdelay` 2 with interval 0; failing
   condition without fallbacks passes "false" to state abilities; with fallbacks passes
   true and counts.
4. Conditions: data condition without object in an interval group → error + false (also
   with `invert`); with an absent object in a trigger → `invert`; wrong object kind →
   error + false (+ invert).
5. Crew variant: two characters with a non-stacking talent → applied once.
6. Preview: modifies the value, does not count, runs no other ability.

# Talents, part 4: catalogue of abilities and conditions

Every ability type (A.n) and condition type (C.n) of 1.15.40.0, with its attributes,
behaviour per entry point (`03-abilities.md` §2–§4), how often vanilla talents use it, and
which Abyssal systems it needs.

## Sources

- `T/Abilities/*.cs`, `T/Abilities/CustomAbilities/*.cs`
- `T/Abilities/AbilityConditionals/AbilityConditionData/*.cs`,
  `T/Abilities/AbilityConditionals/AbilityConditionDataless/*.cs`
- Helpers read for the rules: `S/Characters/Character.cs` (`GetEquippedItem`, `HasJob`,
  `IsInSameRoomAs`, `GetFriendlyCrew`, `GiveMoney`, stat/flag/resistance stores),
  `S/Characters/Health/CharacterHealth.cs` (apply/reduce affliction),
  `S/Items/ItemStatManager.cs`, `S/Map/Outposts/AutoItemPlacer.cs` (`RegenerateLoot`),
  `S/GameSession/UpgradeManager.cs` (`AddUpgradeExternally`)
- Data: `Content/Talents/*/Talents*.xml` (usage counts below are numbers of talents)

## Legend

- **Init**: what the initialisation does on activation (`03` §2.3); "—" = nothing.
  "first" = only when `addingFirstTime`.
- **Int**: interval behaviour (`03` §3.2): **A** = apply the object-less effect when
  matched; **S** = state update; "—" = not usable in interval groups (error each update).
- **Obj** / **No obj**: effect when triggered with / without an ability object.
- **Sim**: allows client simulation (multiplayer clients run it). Default no.
- **Alive**: every ability reads `requiresalive` (default true) — not repeated.
- **Needs** (Abyssal, 2026-12-21, per `HANDOFF.md`): **now** = only phase-4 systems
  (health, afflictions, status effects, items, inventory, attacks, repair, fabricators,
  deconstructors, crew, orders, AI, skills) plus this spec's own data; **campaign** =
  wallet/money, missions, reputation/factions, locations/map, campaign metadata, upgrade
  manager, stores or hiring (specs partly written, not implemented); **level** = level
  content (wrecks, beacon stations, outposts in a level, level type); other names = a
  specific missing system.
- Attribute names are case-insensitive; defaults in parentheses.

## A. Abilities

### A.1 `CharacterAbilityApplyStatusEffects` (21 talents; Sim yes; Needs now)

Attributes: child `<StatusEffects>` (its children are status effects parsed with the
talent identifier as parent debug name; missing element → content error, no effects),
`applytoself` (false), `applytoselected` (false), `nearbycharactersappliestoself` (true),
`nearbycharactersappliestoallies` (true), `nearbycharactersappliestoenemies` (true),
`setuser` (true).

Applying to a target character T (and optional limb), per status effect in order (the
effect must have type `OnAbility` to do anything, `status-effects.md` §3; delta time per
`03` §3.4); a re-entrancy guard makes nested calls of the same ability do nothing:
- target types include `UseTarget` → user := T (if `setuser`); apply with entity T and
  target T;
- else include `NearbyCharacters` → targets := the effect's nearby targets around T's
  world position (`status-effects.md` §4.9); remove the owner unless
  `…appliestoself`; remove characters friendly to the owner unless `…appliestoallies`;
  remove non-friendly unless `…appliestoenemies` (friendly = `ai-human.md` §6.1 with the
  other character judging); user := owner; apply with entity T to that list;
- else include `Limb` and a limb is given → user := owner; apply with entity owner to the
  limb;
- else include `Character` → user := owner; entity owner, target T;
- else (e.g. `This`) → user := owner; entity owner, target owner.

Init —. Int A. No obj: T = the owner's selected character if `applytoselected` and one is
selected, else the owner. Obj: if the object carries a character and not `applytoself` →
T = that character (limb = the treatment's target limb for `OnApplyTreatment`); else as
no obj.

### A.2 `CharacterAbilityApplyStatusEffectsToAllies` (16; Sim = `allowclientsimulation` (true); Needs now)

A.1 plus `allowself` (true), `maxdistance` (float max), `insameroom` (false), `jobs`
(identifier list, empty). Applies (A.1 rules) to each friendly crew member of the owner in
list order, skipping: the owner unless `allowself`; members whose job is not in `jobs`
(when non-empty); members not in the same room (`insameroom`: same character, or both in
hulls of the same submarine and the member's hull is the owner's hull or linked to it);
members farther than `maxdistance` (squared world distance > max², only when a max is
given). Obj and no obj behave the same. Quirk: vanilla `steadytune` and `melodicrespite`
write `range="600"`, which this type does **not** read — they reach the whole friendly crew.

### A.3 `CharacterAbilityApplyStatusEffectsToApprenticeship` (3; Sim yes; Needs now)

A.1 plus `invert` (false). Applies to the **owner first**, then: no apprentice job
(`02` §10) → content error, stop; else to each friendly crew member (incl. the owner
again) whose job equals the apprentice job (or, with `invert`, differs). Obj = no obj.

### A.4 `CharacterAbilityApplyStatusEffectsToAttacker` (1; Sim yes; Needs now)

A.1; Obj: attack data with an attacker → apply to the attacker; otherwise nothing.
No obj: as A.1 (owner).

### A.5 `CharacterAbilityApplyStatusEffectsToLastOrderedCharacter` (0; Sim yes; Needs now)

No obj: apply to the owner's last ordered character if it exists, is not removed and is
not the owner; and, if the owner has flag `AllowSecondOrderedTarget`, likewise to the
second-last ordered character. Obj: A.1 rules (no override).

### A.6 `CharacterAbilityApplyStatusEffectsToNearestAlly` (0; Sim yes; Needs now)

`maxdistance` (float max; squared internally). No obj: nearest friendly crew member other
than the owner (strictly smaller squared distance wins; first in list order on ties); apply
if its squared distance < max². Obj: A.1 rules.

### A.7 `CharacterAbilityApplyStatusEffectsToRandomAlly` (0; Sim **no**; Needs now)

`maxdistance` (float max), `mustbeonsamesub` (true — read into a flag that **allows**
a different submarine; so the default allows any sub and `false` requires the same sub as
the owner: reproduce the inverted naming), `allowself` (true). Reference character R = the
object's character if any, else the owner. Candidates: friendly crew of R (excluding R
unless `allowself`), passing the sub rule, with squared distance to R < max²; one is
picked at random (unsynced); none → nothing.

### A.8 `CharacterAbilityApplyStatusEffectToNonHumans` (1; Sim yes; Needs now)

`maxdistance` (float max). Applies to every non-human character in the global list (dead,
pets and friendly ones included) within the distance. Obj = no obj.

### A.9 `CharacterAbilityApplyForce` (0; Int A; Needs now)

`force` (0), `maxvelocity` (10), `afflictionidentifier` (empty), `limbtypes` (list of
limb type names, exact-case enum parse; invalid → content error). No obj: strength 1, or
with an affliction id: the owner's affliction of that id (none → stop) strength / max
strength. For each limb not severed or removed (filtered by `limbtypes` when given), if the
movement target length² ≥ 0.001: apply force normalize(limb mass × target movement) ×
force × strength to the limb body, capped at `maxvelocity`.

### A.10 `CharacterAbilityGainSimultaneousSkill` (1; Needs now)

`skillidentifier` (empty → content error; `inherit` = the gained skill),
`ignoreabilityskillgain` (true), `targetallies` (false). Obj (skill gain only; other
objects → "incompatible ability" error): skip gains marked "from ability" when
`ignoreabilityskillgain`; increase the skill by the gain's value ("from ability" = true,
`character-info.md` §4.6) for every friendly crew member except the owner
(`targetallies`) or for the owner.

### A.11 `CharacterAbilityGiveAffliction` (2; Int S; Needs now)

`afflictionid` or `affliction` (empty → content error), `strength` (0),
`multiplystrengthbyskill` (skill id), `setvalue` (false). Applies a new instance of the
prefab (missing → content error) with strength × (owner's effective skill level of that
skill, if given) to a character with no limb and no attacker; `setvalue` → stacking off
(`character-health.md` §5). Obj: the object's character (objects without one → nothing).
No obj / S (when matched): the owner.

### A.12 `CharacterAbilityGiveExperience` (4; Int A; Needs now)

`amount` (int 0), `level` (int 0). Both 0 → content error; both > 0 → content error.
Target: kill object → the **killer**; other object with a character → that character;
else the owner. Effect: `level` > 0 → gain rule (`01` §3.1) with (experience still needed
for `level`) + `amount`; else `amount` ≠ 0 → gain `amount`. Note the "still needed"
amount is multiplied by the target's gain multiplier like any gain.

### A.13 `CharacterAbilityGiveFlag` (1; Needs now)

`flagtype` (ability flag name, case-insensitive; invalid → content error, `None`). Init:
add the flag to the owner (every activation). Nothing else.

### A.14 `CharacterAbilityGiveItemStat` (3; Int S; Needs now)

`stattype` (item talent stat, `None`), `value` (0), `stackable` (true), `save` (false).
Obj with an item: apply the item stat to that item (`05` §5). S (matched): calls the
object-less effect, which this type lacks → warning. Vanilla uses it with
`OnRepairComplete` and `OnItemSelected`.

### A.15 `CharacterAbilityGiveItemStatToTags` (6; Int S; Needs now)

As A.14 plus `tags` (identifier set). Init: first → apply. Obj: "used improperly"
warning (no object variant). S (matched) and no obj: for every item in the world whose
submarine's team equals the owner's team and that has one of the tags or whose prefab
identifier is in `tags`, apply the item stat. Vanilla pairs a
`None` group (on unlock) with a 60 s interval group (to catch new items) for the same
stats.

### A.16 `CharacterAbilityGiveMoney` (3; Int A; Needs campaign)

`amount` (int 0 → content error), `scalingstatidentifier` (empty). Multiplier 1, or with
a scaling stat: the owner's saved stat (type None) for that identifier (0 + value). Gives
truncate(multiplier × amount) to the target's money (object character, else the owner):
campaign only; amount ≤ 0 → nothing; single player: the campaign wallet; the client shows
the money message (`character-hud.md` §10.7).

### A.17 `CharacterAbilityGivePermanentStat` (29; Sim yes; Int A; Needs now)

`statidentifier` (empty → content error), `stattype` (empty → `None`; else parsed with
the legacy alias `MedicalItemDurationMultiplier` → `BuffItemApplyingMultiplier`; invalid →
content error, `None`), `value` (0), `maxvalue` (float max), `targetallies` (false),
`removeondeath` (false), `giveonaddingfirsttime` (default: the group type is `None`),
`setvalue` (false), `placeholder` (`None`/`LocationName`/`LocationIndex`),
`targetabilitytarget` (false). Init: if `giveonaddingfirsttime` and first → effect with no
object. Effect: identifier := placeholders applied (`05` §2.4); `targetallies` → change
saved stat of every friendly crew member (incl. owner); else the target (the object's
character if `targetabilitytarget` and present, else the owner; no info → warning) gets
"change saved stat" (`05` §2.3) with value, `removeondeath`, `maxvalue`, `setvalue`.

### A.18 `CharacterAbilityGiveReputation` (0; Needs campaign)

`identifier` (faction, empty → content error), `amount` (0 → content error). Adds the
amount to that campaign faction's reputation (missing faction → nothing). Obj = no obj.

### A.19 `CharacterAbilityGiveResistance` (8; Needs now)

`resistanceid` or `resistance` (empty → content error), `multiplier` (1; nearly 1 →
warning). Init: multiply the owner's ability resistance keyed (resistance id, talent id)
by the multiplier (`05` §4), every activation.

### A.20 `CharacterAbilityGiveStat` (40; Needs now)

`stattype` (parsed as A.17), `value` (0). Init: add value to the owner's temporary stat
(`05` §1), every activation.

### A.21 `CharacterAbilityGiveTalentPoints` (0; Needs now)

`amount` (int; 0 → content error). Init: first and the owner has info → additional
points += amount (clamped, `01` §1).

### A.22 `CharacterAbilityGiveTalentPointsToAllies` (1; Needs now)

As A.21 for every friendly crew member at that moment (owner included).

### A.23 `CharacterAbilityIncreaseSkill` (0; Int A; Needs now)

`skillidentifier` (empty → content error; `random` = a random skill of the target's job,
unsynced), `skillincrease` (0 → warning). Target: object character, else owner. Increase
skill ("from ability" = true).

### A.24 `CharacterAbilityMarkAsLooted` (2; Needs now)

`identifier` (empty → content error). Obj with a character: add the identifier to that
character's "marked as looted" set (runtime only, not saved). Vanilla: `bloodybusiness`,
`geneharvester` (one-time loot per corpse).

### A.25 `CharacterAbilityModifyAffliction` (5; Needs now)

`afflictionidentifiers` (list), `replacewith` (id), `addedmultiplier` (0). Obj with an
affliction (`OnAddDamageAffliction`): for each listed id equal to the affliction's
identifier, replace the object's affliction with a new one of the same prefab (or of
`replacewith` if that prefab exists, else the same) with strength × (1 + addedmultiplier).
Wrong object → "incompatible ability" error.

### A.26 `CharacterAbilityModifyAttackData` (13; Needs now)

Child `<Afflictions>` (each child: `identifier`, `amount`/`strength` (1), `probability`
(1); unknown prefab → content error, skipped), `addeddamagemultiplier` (0),
`addedpenetration` (0), `implode` (false). Obj attack data: if it has no affliction list,
**use this ability's own list object**; else append this ability's afflictions to the
existing list (quirk: with two such abilities firing on one attack, the first ability's
own list grows permanently — vanilla has no ability with afflictions, reproduce for mods);
damage multiplier += added; added penetration += added; implode := `implode` (overwrites,
last ability wins). Wrong object → error.

### A.27 `CharacterAbilityModifyFlag` (1; Sim yes; Int S; Needs now)

`flagtype`. S: when the matched value differs from the last one: add the flag (matched) or
remove it, remember the value (initially false).

### A.28 `CharacterAbilityModifyResistance` (4; Sim yes; Int S; Needs now)

`resistanceid`/`resistance`, `multiplier` (1; nearly 1 → warning). S: on change, matched
→ multiply into the keyed resistance (`05` §4); not matched → remove that key.

### A.29 `CharacterAbilityModifyStat` (8; Sim yes; Int S; Needs now)

`stattype`, `value`. S: on change of the matched value: add +value (matched) or −value
(not), remember. Init: S with matched = true (every activation) — so in a `None` group it
acts as a permanent stat for the instance (vanilla `egghead`, `gridmaintainer`).

### A.30 `CharacterAbilityModifyStatToFlooding` (0; Sim yes; Int S; Needs now)

`stattype`, `maxvalue` (0). S: remove the last added value; if matched and the owner is in
a submarine of its own team: fraction = Σ water volume / Σ volume over the hulls of the
owner's submarine (1 if the total volume is 0); add fraction × max and remember it;
else remember 0.

### A.31 `CharacterAbilityModifyStatToLevel` (0; Sim yes; Int S; Needs now)

`stattype`, `statperlevel` (0), `maxlevel` (int max). S: remove last; matched → add
statperlevel × min(level, maxlevel).

### A.32 `CharacterAbilityModifyStatToSkill` (0; Sim yes; Int S; Needs now)

`stattype`, `maxvalue` (0), `skillidentifier` (`all` = mean effective level of the job's
skills). S: remove last; matched → add skill / 100 × max.

### A.33 `CharacterAbilityModifyValue` (17; Sim yes; Needs now)

`addedvalue` (0), `multiplyvalue` (1); both neutral → content error. Obj with a value:
value := (value + added) × multiply. The only type run by preview (`03` §2.4).

### A.34 `CharacterAbilityPutItem` (2; Int A; Needs now)

`itemidentifier` (empty → content error), `amount` (int 1). No obj: prefab lookup (missing
→ content error). Repeat amount times: if the round is ending (or there is no session) →
create the item at the owner and put it into the owner's inventory in its allowed slots,
else into the first contained item inventory that accepts it; otherwise queue a spawn into
the owner's inventory (`game-loop.md` §3.7). Vanilla: `commendations`, `blooddonor`
(triggered at round end by "any mission completed").

### A.35 `CharacterAbilityReduceAffliction` (2; Int S; Needs now)

`afflictionid`/`affliction` (empty → content error), `amount` (0). Reduce that affliction
id or type on all limbs of the target by amount, attacker = owner (so the owner's
`OnReduceAffliction` talents fire). Obj: object character (none → nothing); no obj / S
(matched): the owner.

### A.36 `CharacterAbilityRemoveRandomIngredient` (1; Needs now)

Optional child `<AbilityConditionItem>` (C.12 attributes). Obj ingredient list with ≥ 1
item: candidates = items matching the condition's item test (or all); remove one at random
(unsynced) from the list (so it is not consumed).

### A.37 `CharacterAbilityReplaceAffliction` (1; Int S; Needs now)

`afflictionid`/`affliction` (empty → content error), `newafflictionid`/`newaffliction`,
`strengthmultiplier` (1). No obj / S (matched): the owner's affliction with that id (none
→ nothing): remember its strength and limb, reduce it on all limbs by its strength, then
apply the new prefab (if it exists) at that limb with strength × multiplier. Vanilla
`drunkensailor`: `drunk` → `drunknodebuffs` every second.

### A.38 `CharacterAbilityResetPermanentStat` (7; Sim yes; Int A; Needs now)

`statidentifier` (empty → content error). Both entry points: reset the owner's saved
stats matching the identifier to 0 (`05` §2.5).

### A.39 `CharacterAbilitySetMetadataInt` (2; Needs campaign)

`identifier` (empty → content error), `value` (int 0). Init (every activation) and both
entry points: set that campaign metadata key to the integer (no campaign → nothing).
Vanilla: `ironstorm` `tiermodifieroverride` = 3, `retrofit`
`tiermodifiers.increasewallhealth` = 1.

### A.40 `CharacterAbilitySpawnItemsToContainer` (1; Needs now)

Child `<StatusEffects>`, `randomchance` (1), `oncepercontainer` (false). Obj with an item:
with `oncepercontainer`, skip items seen before (instance memory); then a draw
(unsynced, uniform 0…1) > chance → stop; else apply each effect (`OnAbility`) with entity
and target = the item. Wrong object → error.

### A.41 `CharacterAbilityUpgradeSubmarine` (3; Sim yes; Needs campaign)

`upgradeprefab`, `upgradecategory` (unknown → content error each), `level` (int 1),
`giveonaddingfirsttime` (default: group type `None`). Init: first and flag → effect. Effect:
with both resolved and a campaign upgrade manager, add an upgrade of that level "externally"
(`upgrades.md`).

### Custom abilities

#### A.42 `CharacterAbilityAlienHoarder` (0; Needs now)

`addeddamagemultiplierperitem` (0), `maxaddedddamagemultiplier` (three d's; float max),
`tags` (lower-cased list). Obj attack data: damage multiplier += min(per item × count of
items in the owner's inventory having any of the tags, max). Wrong object → error.

#### A.43 `CharacterAbilityApprenticeship` (0; Needs now)

`ignoreabilityskillgain` (true). Obj skill gain of **another** character: unless ignored
(from ability), the owner gains 1.0 in that skill ("from ability").

#### A.44 `CharacterAbilityAtmosMachine` (0; Needs now)

`addedvalue` (0), `tags`, `maxmultiplycount` (int max). Obj value: count items in the
world whose prefab has one of the tags, stopping when the count reaches the max; value +=
added × count.

#### A.45 `CharacterAbilityBountyHunter` (0; Needs campaign)

`vitalitypercentage` (0). Obj with a character: give the owner truncate(percentage × that
character's max vitality) money.

#### A.46 `CharacterAbilityByTheBook` (1; Needs campaign)

`moneyamount`, `experienceamount`, `max` (ints, 0). No obj: for each character not
friendly to the owner (character-list order), that is human, alive, in a submarine (the
main sub if one exists), with hands locked (handcuffed): owner gains money; every friendly
crew member gains experience (`01` §3.1); count; stop when `max` > 0 is reached. Vanilla:
on "any mission completed", 1250 money and 200 XP, max 2.

#### A.47 `CharacterAbilityInsurancePolicy` (1; Int A; Needs campaign)

`moneypermission` (int 0). Obj (any): campaign bank += money per mission × the owner's
"missions completed since death" (`01` §1). Vanilla: on death (not to an ally), with
`requiresalive="false"`.

#### A.48 `CharacterAbilityMultitasker` (0; Needs now)

Obj with a skill identifier: if different from the remembered one, remember it and the
owner gains 1.0 in it ("from ability").

#### A.49 `CharacterAbilityPsychoClown` (1; Sim yes; Int S; Needs now)

`stattype`, `maxvalue` (0), `minvalue` (0), `afflictionidentifier`. S: remove last; matched
→ add min + (affliction strength / max strength, 0 if absent) × (max − min). Vanilla:
melee attack speed up to +150 % by `psychosis` while having `clownpower`.

#### A.50 `CharacterAbilityRegenerateLoot` (1; Needs now (loot placer exists); useful with level)

`randomchance` (1), `randomchanceperitem` (1). Obj with an item: once per item per
instance; draw (unsynced) > chance → stop; if the item has an item container: regenerate
its loot (`initial-supplies.md`, the loot regeneration entry) with skip probability
1 − per-item chance.

#### A.51 `CharacterAbilityTandemFire` (1; Sim yes; Needs now)

A.6 attributes plus `tag`. No obj: the owner must have a selected (primary or secondary)
item with the tag; find the nearest other friendly crew member (closest squared distance <
max², starting from max²) that also has such an item selected; none → stop; apply (A.1
rules) to the owner and to that member. Vanilla: both at periscopes.

#### A.52 `CharacterAbilityUnlockApprenticeshipTalentTree` (1; Sim **no**; Needs now)

Init: first, not a multiplayer client → `02` §10. Obj → "used improperly" warning (no
object-less variant is defined either, so a trigger with no object warns too).

#### A.53 `CharacterAbilityWarStories` (1; Needs now)

`target` (stat identifier; empty → content error), `item` (prefab; missing → content
error), `normalqualitythreshold` (4), `goodqualitythreshold` (10),
`excellentqualitythreshold` (20), `masterworkqualitythreshold` (30). Both entry points: v
= owner's saved stat (type None) for `target`; v < normal → nothing; quality = 3 (≥
masterwork), 2 (≥ excellent), 1 (≥ good), else 0; put one item of that quality into the
owner's inventory (directly during round end, else through the spawn queue, setting the
quality when spawned). Vanilla thresholds 3/7/12/18 for `skillbook_warstories`.

## C. Conditions

Kind: **D** = data condition, **L** = dataless (`03` §4.1). Every condition reads `invert`.

| # | Type | Kind | Attributes (defaults) | Test | Vanilla | Needs |
|---|---|---|---|---|---|---|
| C.1 | `AbilityConditionAffliction` | D (affliction) | `afflictions` (lower-cased list) | object affliction's identifier or type in the list | 0 | now |
| C.2 | `AbilityConditionAttackData` | D (attack data) | `itemidentifier`, `tags` (list), `weapontype` (flags: Any, Melee, Ranged, HandheldRanged, Turret, NoWeapon; invalid → error), `ignorenonharmfulattacks`, `ignoreownattacks` (false) | see C.2 below | 15 | now |
| C.3 | `AbilityConditionAttackResult` | D (attack result) | `targettypes`, `afflictions` (ids) | hit limb's character passes target types; with ids: the result has an affliction with one of them | 0 | now |
| C.4 | `AbilityConditionCharacter` | D, accepts no object | `targettypes` or `targettype`, `<Conditional>` children (`conditionals.md`), `targetabilitytarget` (true) | target = object's character if `targetabilitytarget` and present, else the owner; none → false; target types, every conditional, then the subclass test | 12 | now |
| C.5 | `AbilityConditionCharacterNotLooted` | C.4 subclass | `identifier` | target's looted set lacks the identifier | 2 | now |
| C.6 | `AbilityConditionCharacterUnconcious` | C.4 subclass | — | target is unconscious | 1 | now |
| C.7 | `AbilityConditionEvasiveManeuvers` | D (submarine + character) | — | object sub's team = owner's team, owner is in that sub, the attacker's team ≠ owner's team | 1 | now |
| C.8 | `AbilityConditionGeneHarvester` | D (kill) | — | killer not in a sub, or killer's team ≠ its sub's team | 0 | now |
| C.9 | `AbilityConditionInSubmarine` (old name `AbilityConditionItemInSubmarine`) | D with fallback | `submarinetype` (optional enum) | object item: item in a sub and (no type, or the sub's info type equals it); no item: owner in a sub whose info type equals the given type (**no type given → always false**) | 4 | level (wreck, beacon station types) |
| C.10 | `AbilityConditionIsAiming` | L | `weapontype` (`melee`/`ranged` exact lower case, else any), `hittingcountsasaiming` (false) | humanoid; for each held item: melee → item has a melee weapon and (aiming melee or (hitting and flag)); ranged → aiming and item has a ranged weapon; any → aiming or aiming melee | 1 | now |
| C.11 | `AbilityConditionItem` | D (item prefab or item) | `identifiers`, `tags` (lists), `category` (map entity category flags); all empty → error | category flag set (if given), identifier listed (if any), and (no tags or any tag on the prefab) | 19 | now |
| C.12 | `AbilityConditionItemIsStatic` | D (item) | — | item has neither holdable nor wearable component; non-item object → false | 1 | now |
| C.13 | `AbilityConditionLocation` | D (location) | `hasoutpost` (optional bool), `locationtype` (ids), `ispositivereputation` (false) | reputation > 0 (if asked; no reputation → false); type in list; outpost flag equal | 1 | campaign |
| C.14 | `AbilityConditionMission` | D (mission) | `missiontype` (set of mission type names), `isaffiliated` (false) | type in set (or empty); with `isaffiliated`: campaign only, some positive reputation reward whose faction (`location` = origin's faction) has positive player affiliation | 7 | campaign |
| C.15 | `AbilityConditionReduceAffliction` | D (affliction) | `allowedtypes` (lower-cased), `identifier` | affliction type in allowed list and (no id or id equal) | 0 | now |
| C.16 | `AbilityConditionSkill` | D (skill id) | `skillidentifier` | equal (lower-cased compare) | 0 | now |
| C.17 | `AbilityConditionStatusEffectIdentifier` | D (effect identifier) | `effectidentifier` | equal (lower-cased) | 0 | now |
| C.18 | `AbilityConditionAboveVitality` | L | `vitalitypercentage` (0) | vitality / max vitality > percentage | 5 | now |
| C.19 | `AbilityConditionAlliesAboveVitality` | L | `vitalitypercentage` | every friendly crew member's health percentage / 100 ≥ value | 0 | now |
| C.20 | `AbilityConditionAllyHasTalent` | L | `identifier` | some friendly crew member (incl. owner) has the talent | 1 | now |
| C.21 | `AbilityConditionAllyNearby` | L | `distance` (10), `truthywhen` (`OneCharacterMatches`/`NoCharacterMatches`) | another friendly crew member closer than distance → true for "one", false for "no"; none → the opposite | 1 | now |
| C.22 | `AbilityConditionCoauthor` | L | `jobidentifier` | owner's selected character has that job and is selecting the owner | 0 | now |
| C.23 | `AbilityConditionCrewMemberUnconscious` | L | — | some friendly crew member (alive) is unconscious | 1 | now |
| C.24 | `AbilityConditionCrouched` | L | — | humanoid and crouching | 1 | now |
| C.25 | `AbilityConditionHasAffliction` | L | `afflictionidentifier`, `minimumpercentage` (0) | owner has it, strength ≥ activation threshold and min ≤ strength / max strength; no id → false | 9 | now |
| C.26 | `AbilityConditionHasDifferentJobs` | L | `amount` (0) | number of distinct jobs (none counts as one value) in the friendly crew ≥ amount | 0 | now |
| C.27 | `AbilityConditionHasItem` | L | `tags`, `requireall` (false) | equipped item (any non-`Any` slot, hands included) with the tag or identifier; no tags → any equipped item; all/any per `requireall` | 3 | now |
| C.28 | `AbilityConditionHasLevel` | L | `levelequals`, `minlevel`, `maxlevel` (0 = absent; all absent → construction fails: content error, condition missing, §1.2 of `03`) | the first present one of equals / ≥ min / ≤ max | 2 | now |
| C.29 | `AbilityConditionHasPermanentStat` | C.4 subclass (but `targetabilitytarget` default **false**) | `statidentifier` (empty → error), `stattype` (None), `min` (0), `placeholder` | target info's saved stat (type, identifier with placeholders) ≥ min; no info → warning, false | 9 | now |
| C.30 | `AbilityConditionHasSkill` | L | `skillidentifier`, `minvalue` (0) | effective skill ≥ min | 0 | now |
| C.31 | `AbilityConditionHasStatusTag` | L | `tag` (empty → warning) | a running duration or delayed status effect with that tag targets the owner | 0 | now |
| C.32 | `AbilityConditionHasTalent` | L | `identifier` | owner has the talent | 3 | now |
| C.33 | `AbilityConditionHasVelocity` | L | `velocity` (0) | collider speed > velocity | 0 | now |
| C.34 | `AbilityConditionHoldingItem` | L | `tags` | an item in a hand slot with the tag or identifier (no tags → any held item) | 2 | now |
| C.35 | `AbilityConditionInFriendlySubmarine` | L | — | owner's submarine team = owner's team (no sub → false) | 0 | now |
| C.36 | `AbilityConditionInHull` | L | — | owner is in a hull | 1 | now |
| C.37 | `AbilityConditionInWater` | L | — | owner is in water | 1 | now |
| C.38 | `AbilityConditionLevelsBehindHighest` | L | `levelsbehind` (0) | some friendly crew member's level − owner's level ≥ value | 1 | now |
| C.39 | `AbilityConditionLowestLevel` | C.4 subclass | — | no other friendly crew member of the target has a lower level | 1 | now |
| C.40 | `AbilityConditionNearbyCharacterCount` | L | `distance` (10), `count` (1), `targettypes` | at least count characters (global list, same submarine as the owner, owner included if it passes) passing the target types within distance | 1 | now |
| C.41 | `AbilityConditionNoCrewDied` | L | `assistantsdontcount` (true) | no session casualty of the owner's team (assistants skipped if flag) died of a cause other than disconnect; no session → false | 2 | campaign (casualty list of the session) |
| C.42 | `AbilityConditionOnMission` | L | — | loaded level type ≠ outpost (no level → true) | 0 | level |
| C.43 | `AbilityConditionRagdolled` | L | — | (ragdolled and not hanging on a rope) or stunned or incapacitated | 1 | now |
| C.44 | `AbilityConditionRunning` | L | — | humanoid moving fast | 0 | now |
| C.45 | `AbilityConditionServerRandom` | L, client sim **no** | `randomchance` (1) | chance ≥ unsynced uniform 0…1 draw | 5 | now |
| C.46 | `AbilityConditionShipFlooded` | L | `floodpercentage` (0) | owner in a sub of its own team; Σ water / Σ volume over hulls of that sub (and team) > value (0/0 → NaN → false) | 1 | now |

Errors "No target types or conditionals defined" for a bare C.4 (not its subclasses) and
"No identifiers, tags or category" for C.11 are content errors; the condition still works
(matches anything / everything that passes the empty filters).

### C.2 `AbilityConditionAttackData` test (attack data object)

1. `ignoreownattacks` and the attacker is the owner → false.
2. `ignorenonharmfulattacks` and the source attack has no stun (≤ 0) and every affliction
   of it is a buff (no afflictions counts as all buffs) → false.
3. item := the source attack's source item. `itemidentifier` given and item's prefab
   identifier differs (or no item) → false.
4. `tags` given and the item lacks any of them (or no item) → false.
5. `weapontype` ≠ Any: for each flag set, in the order Melee, Ranged, HandheldRanged,
   Turret, NoWeapon: Melee — skip if the item has an **active** projectile; true if it has
   a melee weapon; Ranged — skip if the item has a melee weapon that is hitting; true if
   it has a projectile; HandheldRanged — true if its projectile's launcher has a holdable;
   Turret — true if the launcher is a turret; NoWeapon — true if no item. None true → false.
6. True.

## D. Vanilla usage summary

Ability types used by vanilla talents: 38 of 53. Unused (they must still work for mods):
A.5, A.6, A.7, A.9, A.18, A.21, A.23, A.30, A.31, A.32, A.42, A.43, A.44, A.45, A.48.
Condition types used: 31 of 46 (C.9 under both names). Unused: C.1, C.3, C.8, C.15,
C.16, C.17, C.19, C.22, C.26, C.30, C.31, C.33, C.35, C.42, C.44. Every vanilla element
name resolves to one of these types (install test, README test plan item 10).

Vanilla dependencies outside phase 4 ("campaign"/"level"): abilities A.16 (3 talents),
A.39 (2), A.41 (3), A.46 (1), A.47 (1); conditions C.9 (4), C.13 (1), C.14 (7), C.41 (2);
triggers of `03` §5 that need missions, round end, locations (`OnGainMission*`,
`OnAllyGainMissionExperience`, `OnCrewGainMissionReputation`, `OnAnyMissionCompleted`,
`OnRoundEnd`, `OnLocationVisited`). Everything else in vanilla talents runs on phase-4
systems.

## Test plan

One unit test per entry with a hand-written talent using it (fixture XML), checking the
rules above, plus: A.1 target branches (UseTarget, NearbyCharacters filters, Limb with a
treatment, This); A.2 `range` ignored; A.7 inverted `mustbeonsamesub`; A.12 kill object →
killer, level target; A.17 placeholders and `targetallies`; A.26 list aliasing quirk; A.29
in a `None` group; C.2 every weapon-type branch; C.9 dataless with no type → false; C.28
missing attributes → condition dropped (and the following conditions of that element);
C.46 empty sub → false.

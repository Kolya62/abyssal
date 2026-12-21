# Talents, part 5: stats, permanent stats, flags, resistances, item stats, recipes

The stores that talent abilities write into and the game reads from.

## Sources

- `S/Characters/Character.cs` (temporary stat values, wearable stat cache, `GetStatValue`,
  ability flags, ability resistances, `HasRecipeForItem`, `HasStoreAccessForItem`)
- `S/Characters/CharacterInfo.cs` (saved stat values: change, reset, remove on death,
  sums with identifiers, "with all", "with bots in multiplayer")
- `S/Utils/ToolBox.cs` (`StatIdentifierMatches`), `S/Tags.cs` (`all`),
  `L/Utils/Identifier.cs` (case-insensitive compare, `StartsWith`, `Replace`)
- `S/Enums.cs` (`StatTypes`, `ItemTalentStats`, `AbilityFlags`)
- `S/Items/ItemStatManager.cs`, `S/Items/Item.cs` (`itemstats` load/save)
- `T/Abilities/CharacterAbilityGivePermanentStat.cs` (placeholders),
  `T/AbilityGroups/CharacterAbilityGroup.cs` (stat type, flag and affliction parsing)
- Consumers listed in §3 (file per stat): `S/Characters/Health/CharacterHealth.cs`,
  `S/Characters/Health/Afflictions/Affliction.cs`, `S/Characters/Animation/Ragdoll.cs`,
  `.../AnimController.cs`, `.../HumanoidAnimController.cs`, `S/Characters/Limb.cs`,
  `S/Items/Components/Holdable/*.cs`, `S/Items/Components/Turret.cs`,
  `S/Items/Components/Repairable.cs`, `S/Items/Components/Machines/*.cs`,
  `S/Items/Components/Signal/…/Propulsion.cs`, `S/Items/ItemPrefab.cs`,
  `S/StatusEffects/StatusEffect.cs`, `S/Map/Explosion.cs`, `S/Map/Map/Location.cs`,
  `S/GameSession/Data/Reputation.cs`, `S/GameSession/CampaignSettings.cs`,
  `S/GameSession/HireManager.cs`, `S/Map/SubmarineInfo.cs`, `S/GameSession/UpgradePrefab.cs`,
  `S/Events/Missions/Mission.cs`, `S/Map/Creatures/BallastFloraBehavior.cs`,
  `S/Items/Components/GeneticMaterial.cs`

## 1. Temporary stat values (character)

A map stat type → float on the character, empty at spawn, filled by `GiveStat` (A.20) and
the state abilities (A.29–A.32, A.49). "Change stat" adds to the entry (creating it). A
character reset clears the map (`01` §6.2). Not saved, not sent.

**Stat value** of a character for type T (`character-info.md` §4.7, now complete):
0 without info; else temporary(T) + health's affliction stats(T) + **saved stats of type
T summed over all identifiers** (unless the consumer asks without saved stats) + wearable
stats(T) + each held item's holdable stats(T).

## 2. Saved (permanent) stat values (info)

### 2.1 Store

Per stat type, an ordered list of entries (identifier, value, remove-on-death). Types are
kept in a map whose iteration order is insertion order with freed slots reused (.NET 8
dictionary rules); entries within a type in insertion order. Identifiers compare
case-insensitively (exact identity is used to find "the" entry of an identifier).

### 2.2 Identifier matching (`StatIdentifierMatches(a, b)`)

True if a = b (case-insensitive). Otherwise true if one is a prefix of the other
**followed by `~`** in the longer one: walking the shorter one's characters, they must be
equal case-insensitively; when the shorter one ends, the longer one's next character must
be `~`. Examples: `all~networking` matches `all`; `tool~toolmaintenance` matches `tool`;
`all` does not match `allx`; `weapon` does not match `weapons`. The part after `~` only
keeps entries of different talents apart (they are different identities in §2.1).

Sums:
- **sum(T)** = Σ values of every entry of type T (no identifier filter);
- **sum(T, id)** = Σ values of entries of type T whose identifier matches `id` (§2.2);
- **sum with all(T, id)** = sum(T, `all`) + sum(T, id);
- **sum with bots in multiplayer(T, id)** = sum(T, id); in multiplayer the maximum of that
  and, for each bot of the session crew, truncate(bot's sum(T, id)).

### 2.3 Change (`ChangeSavedStatValue(T, v, id, removeOnDeath, max = float max, set = false)`)

1. Create the type list if missing.
2. An entry with identifier `id` exists → new := `set` ? v : min(old + v, max) (note: `set`
   ignores `max`); changed := not nearly equal (epsilon 1e-4: absolute when one side is 0, else relative,
   `conditionals.md` §5.1).
   The entry's remove-on-death flag is **not** updated.
3. Else append (id, min(v, max), removeOnDeath); changed := true.
4. Changed → per-type notification (server: "update permanent stats" event; nothing in
   single player).

### 2.4 Placeholders (`GivePermanentStat`, `HasPermanentStat`)

`placeholder` = `LocationName` → replace `[placeholder]` (ordinal, case-insensitive) in the
identifier with the current location's name identifier; `LocationIndex` → with the
current location's index (invariant integer text). No campaign map, or no current location
for `LocationName` → identifier unchanged. Vanilla uses none.

### 2.5 Reset by identifier (`ResetSavedStatValue(id)`)

For every type, every entry whose identifier equals `id`, or — when `id` contains `*` —
starts (case-insensitively) with the part before the first `*`: if its value is not nearly
0, set it to 0 (the entry stays, with value 0; zero entries are not saved). Notification
per changed type. (No `~` rule here.) Vanilla: `geneharvester_*`, quest flags.

### 2.6 Other operations

- **Clear all** (talent reset, `01` §6.1): the whole map is dropped (insertion order
  restarts).
- **Clear type T** (multiplayer client update): remove T's list, notify.
- **Remove on death** (server, after death / before respawn): set to 0 every entry with
  remove-on-death and a non-zero value (no notification).
- Load: `save-format.md` §5.9.3 (zero values skipped; each loaded value goes through
  "change" with `set` = false, so duplicate identifiers in a file add up).

### 2.7 Remove-on-death defaults

`GivePermanentStat` writes `removeondeath` = **false** unless set; values loaded from a save
without the attribute default to **true**; `AddStat` migrations default false. Only
multiplayer respawns act on the flag.

## 3. Stat types

Names are data-format names (XML `stattype`). Parsing: case-insensitive; the legacy name
`MedicalItemDurationMultiplier` means `BuffItemApplyingMultiplier`; unknown → content error
and `None`. "%" = fraction added to 1 by the consumer (0.2 = +20 %); "flat" = added as is.
"Saved id" = consumers read saved values per identifier (§2.2) and the generic sum excludes
saved values (`includeSaved` off) — other types see saved values through the generic sum.

| Stat type | Kind | Consumer (spec) |
|---|---|---|
| `None` | — | carrier type for plain permanent counters/flags (tracked stats, quests); also read by `GiveMoney` scaling and `WarStories` |
| `ElectricalSkillBonus`, `HelmSkillBonus`, `MechanicalSkillBonus`, `MedicalSkillBonus`, `WeaponsSkillBonus` | flat | effective skill (`character-info.md` §4.5 step 6) |
| `HelmSkillOverride`, `MedicalSkillOverride`, `WeaponsSkillOverride`, `ElectricalSkillOverride`, `MechanicalSkillOverride` | floor value | effective skill step 3 |
| `MaximumHealthMultiplier` | % | max vitality (`character-health.md` §4.1) |
| `MovementSpeed`, `WalkingSpeed`, `SwimmingSpeed` | % | movement speed (`character-health.md`, `animation.md`) |
| `PropulsionSpeed` | % | propulsion items (`misc-item-components.md`) |
| `BuffDurationMultiplier`, `DebuffDurationMultiplier` | % | affliction decay (`afflictions.md`) |
| `MedicalItemEffectivenessMultiplier`, `MedicalItemApplyingMultiplier`, `BuffItemApplyingMultiplier`, `PoisonMultiplier` | % | status effect affliction multiplier (`status-effects.md` §7.1) |
| `FlowResistance` | % (clamped 0…1 by the consumer) | water flow forces (`ragdoll.md`) |
| `AttackMultiplier`, `TeamAttackMultiplier` | % | attack data (`character-health.md` §5.5, `03` §5 `OnAttack`) |
| `RangedAttackSpeed`, `RangedAttackMultiplier`, `RangedSpreadReduction`, `DualWieldingPenaltyReduction` | % | `handheld-weapons.md` |
| `MeleeAttackSpeed`, `MeleeAttackMultiplier` | % | `handheld-weapons.md` §4.6 |
| `TurretAttackSpeed`, `TurretPowerCostReduction`, `TurretChargeSpeed` | % | `turrets.md` |
| `RepairSpeed`, `MechanicalRepairSpeed`, `ElectricalRepairSpeed`, `MaxRepairConditionMultiplierMechanical`, `MaxRepairConditionMultiplierElectrical`, `TinkeringDuration` (flat s), `TinkeringStrength`, `TinkeringDamage` | % | `repair.md` |
| `RepairToolStructureRepairMultiplier`, `RepairToolStructureDamageMultiplier`, `RepairToolDeattachTimeMultiplier` | % | `repair-tool.md`, `level-resources.md` |
| `DeconstructorSpeedMultiplier` | % | `fabricators.md` |
| `IncreaseFabricationQuality` | flat, **saved id** (item tags and identifier) | fabricator quality (`fabricators.md`) |
| `FabricationSpeed` | %, saved per item tag | `fabricators.md` |
| `GeneticMaterialRefineBonus`, `GeneticMaterialTaintedProbabilityReductionOnCombine` | flat / % | genetic material (not specified yet) |
| `SkillGainSpeed`, `ExtraLevelGain`, `HelmSkillGainSpeed`, `WeaponsSkillGainSpeed`, `MedicalSkillGainSpeed`, `ElectricalSkillGainSpeed`, `MechanicalSkillGainSpeed` | % / flat | `character-info.md` §4.6 |
| `ExperienceGainMultiplier` | % | `01` §3.1 |
| `MissionExperienceGainMultiplier`, `MissionMoneyGainMultiplier` | % (summed over the crew) | `missions.md` §3.3, §6.6 |
| `ReputationGainMultiplier`, `ReputationLossMultiplier` | %, **saved id** (faction) | reputation (`missions.md` appendix B, `event-actions.md`) |
| `ExtraMissionCount` | flat | `missions.md` |
| `ExtraSpecialSalesCount`, `StoreSellMultiplier`, `StoreBuyMultiplier`, `StoreBuyMultiplierAffiliated` | flat / %, **saved id** (item tags, factions, `all`) | `store.md` |
| `ShipyardBuyMultiplier`, `ShipyardBuyMultiplierAffiliated` | % | shipyard and upgrade prices (`upgrades.md`, campaign UI) |
| `MaxAttachableCount` | flat, saved id (prefab identifier), bots in MP | `holdable.md` §8.2 |
| `ExplosionRadiusMultiplier`, `ExplosionDamageMultiplier` | % | `attacks-and-explosions.md` |
| `BallastFloraDamageMultiplier` | % | ballast flora (not specified yet) |
| `HoldBreathMultiplier` | % | oxygen loss (`character-health.md` §9) |
| `Apprenticeship` | saved id (job) | `02` §10 |
| `CPRBoost` | % | `cpr-and-dragging.md` |
| `LockedTalents` | saved id (talent) | `02` §4 step 4 |
| `HireCostMultiplier` | %, saved "with all" (job) | `round-flow.md` §16.1 |
| `InventoryExtraStackSize` | flat, saved "with all" (item category) | `inventory.md` |
| `SoundRangeMultiplier`, `SightRangeMultiplier` | % | AI target ranges (`ai-core.md`) |
| `NaturalMeleeAttackMultiplier`, `NaturalRangedAttackMultiplier` | % | limb attacks (`attacks-and-explosions.md`) |
| `AimWobble` | 0…1 | `holdable.md`, `animation.md` |

Numeric values (an interoperability fact: multiplayer sends a stat type as a byte, `07`
§2; saves use names): 0 None, 1 ElectricalSkillBonus, 2 HelmSkillBonus, 3
MechanicalSkillBonus, 4 MedicalSkillBonus, 5 WeaponsSkillBonus, 6 HelmSkillOverride, 7
MedicalSkillOverride, 8 WeaponsSkillOverride, 9 ElectricalSkillOverride, 10
MechanicalSkillOverride, 11 MaximumHealthMultiplier, 12 MovementSpeed, 13 WalkingSpeed, 14
SwimmingSpeed, 15 PropulsionSpeed, 16 BuffDurationMultiplier, 17 DebuffDurationMultiplier,
18 MedicalItemEffectivenessMultiplier, 19 FlowResistance, 20 AttackMultiplier, 21
TeamAttackMultiplier, 22 RangedAttackSpeed, 23 RangedAttackMultiplier, 24
TurretAttackSpeed, 25 TurretPowerCostReduction, 26 TurretChargeSpeed, 27
MeleeAttackSpeed, 28 MeleeAttackMultiplier, 29 RangedSpreadReduction, 30 RepairSpeed, 31
MechanicalRepairSpeed, 32 ElectricalRepairSpeed, 33 DeconstructorSpeedMultiplier, 34
RepairToolStructureRepairMultiplier, 35 RepairToolStructureDamageMultiplier, 36
RepairToolDeattachTimeMultiplier, 37 MaxRepairConditionMultiplierMechanical, 38
MaxRepairConditionMultiplierElectrical, 39 IncreaseFabricationQuality, 40
GeneticMaterialRefineBonus, 41 GeneticMaterialTaintedProbabilityReductionOnCombine, 42
SkillGainSpeed, 43 ExtraLevelGain, 44 HelmSkillGainSpeed, 45 WeaponsSkillGainSpeed, 46
MedicalSkillGainSpeed, 47 ElectricalSkillGainSpeed, 48 MechanicalSkillGainSpeed, 49
MedicalItemApplyingMultiplier, 50 BuffItemApplyingMultiplier, 51 PoisonMultiplier, 52
TinkeringDuration, 53 TinkeringStrength, 54 TinkeringDamage, 55 ReputationGainMultiplier,
56 ReputationLossMultiplier, 57 MissionMoneyGainMultiplier, 58 ExperienceGainMultiplier,
59 MissionExperienceGainMultiplier, 60 ExtraMissionCount, 61 ExtraSpecialSalesCount, 62
StoreSellMultiplier, 63 StoreBuyMultiplierAffiliated, 64 StoreBuyMultiplier, 65
ShipyardBuyMultiplierAffiliated, 66 ShipyardBuyMultiplier, 67 MaxAttachableCount, 68
ExplosionRadiusMultiplier, 69 ExplosionDamageMultiplier, 70 FabricationSpeed, 71
BallastFloraDamageMultiplier, 72 HoldBreathMultiplier, 73 Apprenticeship, 74 CPRBoost, 75
LockedTalents, 76 HireCostMultiplier, 77 InventoryExtraStackSize, 78
SoundRangeMultiplier, 79 SightRangeMultiplier, 80 DualWieldingPenaltyReduction, 81
NaturalMeleeAttackMultiplier, 82 NaturalRangedAttackMultiplier, 83 AimWobble.

## 4. Ability flags and ability resistances

### 4.1 Flags

Names (case-insensitive; unknown → content error, `None`): `MustWalk`, `ImmuneToPressure`,
`IgnoredByEnemyAI`, `MoveNormallyWhileDragging`, `CanTinker`,
`CanTinkerFabricatorsAndDeconstructors`, `TinkeringPowersDevices`,
`GainSkillPastMaximum`, `RetainExperienceForNewCharacter`, `AllowSecondOrderedTarget`,
`AlwaysStayConscious`, `CanNotDieToAfflictions` (bits 0x1 … 0x800 in that order).

The character's own flag set: added by A.13 (every activation), added/removed by A.27,
cleared by a reset. **has flag** F = own set has F, or an active affliction effect gives F
(`afflictions.md`). Consumers: running, pressure, enemy AI targeting, dragging,
tinkering (`repair.md`), skill gain past 100 (`character-info.md` §4.6), multiplayer
respawn, A.5, consciousness and death (`character-health.md` §6.4, §11).

### 4.2 Resistances

A map (resistance id, talent identifier) → multiplier on the character. "Change" multiplies
an existing entry (or creates it); NaN/∞ values are ignored. "Remove" drops the key. Reset
clears the map.

**Ability resistance** for an affliction prefab P = product of every entry whose resistance
id equals P's type or P's identifier, clamped ≥ 0; 1 when none. For a plain identifier
(skill loss on death / on respawn, keys `skilllossdeath`, `skilllossrespawn`): product of
entries with that id. Used by `character-health.md` §5.4 (`A(P)`) and by the info's
last skill-loss multipliers on death (multiplayer). Keys use the talent identifier, so two
talents with the same resistance id stack multiplicatively, while one talent changing the
same key twice compounds (a talent activated twice on one body cannot happen, `02` §7.1).

## 5. Item talent stats

### 5.1 Types

`ItemTalentStats` names (case-insensitive enum parse; unknown → `None`, which no consumer
reads): `DetoriationSpeed` (sic), `BatteryCapacity`, `EngineSpeed`, `EngineMaxSpeed`,
`PumpSpeed` (legacy alias `PumpMaxFlow`), `ReactorMaxOutput`, `ReactorFuelConsumption`,
`DeconstructorSpeed`, `FabricationSpeed`, `ExtraStackSize`.

Consumers (multiplicative unless noted): repairable deterioration speed (`repair.md`),
battery capacity (`power.md`), engine force and max force (`engine-steering.md`), pump flow
(`pumps-vents-oxygen.md`), reactor max output and fuel consumption (`reactor.md`),
deconstructor and fabricator speed (`fabricators.md`), extra stack size inside the item's
own inventory (**additive**, `inventory.md`).

### 5.2 Store per item

Each item lazily owns a map key → value, key = (stat, talent identifier, character id or
none, save flag):

- **stackable** (`stackable="true"`, default): key carries the giving character's entity
  id; save flag false. Each character's talent sets its own entry (re-applying replaces
  the value).
- **not stackable**: key has no character id and carries the `save` attribute. If an entry
  exists with a **higher** value, the new value is ignored; else it replaces.

Adjusted value for stat X: start with the base, then for every entry with stat X (map
order): multiply (or add, for the additive consumer) by its value. So two engineers with
`unlimitedpower` (stackable ×1.1 batteries) give ×1.21; two captains with `helmsman`
(non-stackable ×1.2 engines) give ×1.2.

Entries are never removed (a reset or death does not undo them; respawned characters get
new entity ids, so stackable entries from a previous body stay and a new one is added —
reproduce). Server: each change sends the whole map to clients.

### 5.3 Who writes

A.14 (one item from the trigger object), A.15 (all items of the owner's team with matching
tags or identifiers; at unlock and from the vanilla 60 s interval groups). Vanilla saved
stat: `jengamaster` (`ExtraStackSize` 4, not stackable, `save="true"`, on selecting a static
container).

### 5.4 Saving and loading (`<itemstats>`)

- Write: after the item's components and upgrades, before stored swap states: if the
  item's stat map **exists** (it is created on first access by any consumer or writer),
  write `<itemstats>` with one `<Stat type="<stat name>" talent="<talent id>"
  value="<float>"/>` per entry whose save flag is true (map order). An existing but empty
  map writes an empty `<itemstats />` — common for machines, since consumers create it.
- Read (`submarine-format.md` §3.3 step 10): each child with a known non-`None` type and a
  non-empty talent becomes a non-stackable saved entry with its value (set directly);
  invalid children → content error and skip.

Abyssal must track "map exists" per item to write the empty element exactly when the
original would (a flag set by the first consumer or writer access), or keep the original
element when the item is otherwise unchanged (`save-format.md` §12.2).

## 6. Recipes and store items

- **Recipe access** for an item identifier: the campaign's unlocked recipes for the
  character (`save-format.md` §5.7), or any talent instance of the character listing it
  (`AddedRecipe`). Consumers: fabricator recipes marked "requires recipe"
  (`fabricators.md`). Instance-based: a reset removes them until re-unlocked; they work for
  NPCs with talents too.
- **Store access**: any instance's `AddedStoreItem` tag present in the item prefab's tags
  (`store.md`; vanilla `blackmarketgenes` → tag `blackmarketgenes`).

## Test plan

1. Identifier matching table (§2.2) incl. case and `~` at either side.
2. Change rules: add with max; set ignoring max; remove-on-death flag not updated on an
   existing entry; nearly-equal → no notification.
3. Reset with `*`; zero entries skipped on save; clear-all restarts order.
4. Generic stat sum includes saved values of all identifiers; fabricator quality excludes
   them and adds per tag (`fabricators.md` worked example with `weaponsmith`).
5. Flags from talents and afflictions; `ModifyFlag` toggling; reset clears own flags only.
6. Resistances: two talents same id → product; affliction type vs identifier keys; clamp
   ≥ 0.
7. Item stats: stackable per character, non-stackable highest wins, adjusted value order,
   `<itemstats>` written empty / with saved entries; load turns entries non-stackable.

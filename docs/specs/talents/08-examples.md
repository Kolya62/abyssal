# Talents, part 8: worked examples (vanilla 1.15.40.0 data)

Numbers come from `Content/Talents/*.xml` and `Content/Items/Jobgear/*/` of the install;
rules from parts 1–7. Single player, no `ExperienceGainMultiplier` unless stated.

## Sources

- `Content/Talents/TalentTrees.xml`, `Content/Talents/<Job>/Talents<Job>.xml`,
  `Content/Talents/<Job>/Afflictions<Job>.xml`,
  `Content/Items/Jobgear/Captain/captain_talent_items.xml`
- Rules: the other parts of this spec.

## 1. Levels and points

| E | Level | R_n → R_{n+1} | Footer text | Progress |
|---|---|---|---|---|
| 0 | 0 | 0 → 450 | "0 / 450" | 0 |
| 449 | 0 | 0 → 450 | "449 / 450" | 0.9978 |
| 450 | 1 | 450 → 1 400 | "0 / 950" | 0 |
| 1 399 | 1 | 450 → 1 400 | "949 / 950" | 0.9989 |
| 1 400 | 2 | 1 400 → 2 850 | "0 / 1450" | 0 |
| 7 250 | 5 | 7 250 → 10 200 | "0 / 2950" | 0 |
| 27 000 | 10 | 27 000 → 32 450 | "0 / 5450" | 0 |

A captain at level 5 with `additionaltalentpoints` 1 and 4 talents unlocked in the tree
plus 1 from an endocrine booster: total 6, available 2.

## 2. Talent reset

| E before | Level | Reset count before | Reduction steps | E after | Level after |
|---|---|---|---|---|---|
| 7 250 | 5 | 0 | none | 7 250 | 5 |
| 7 250 | 5 | 1 | 7 250 − 2 950 = 4 300 | 4 300 | **3** (two levels) |
| 1 400 | 2 | 1 | 1 400 − 1 450 < 0 → ignored | 1 400 | 2 (none) |
| 8 000 | 5 | 2 | 8 000 − 2 950 = 5 050 (L4); 5 050 − 2 450 = 2 600 | 2 600 | 2 |

The popup warned "[count]" = min(1, 5) = 1 for the second row and 2 for the last.

## 3. Mission experience with talents

Mission experience A = 1 000 (after the crew `MissionExperienceGainMultiplier`, `missions.md`
§6.6). Session crew: captain C (level 4, `camaraderie`, nobody died), assistant S (level 1,
`peerlearning`), mechanic M (level 3, no talents).

- S: ally pass — C's `camaraderie` (`OnAllyGainMissionExperience`, no-deaths condition) ×1.1;
  M nothing. Own pass — `peerlearning` (`OnGainMissionExperience`, `AbilityConditionLowestLevel`
  whose target is the object's character S: nobody is lower) ×1.5. Multiplier (single
  precision) 1.6500001 → truncate(1 000 × 1.6500001) = **1 650**.
- C: ally pass — S's `peerlearning` (`OnAllyGainMissionExperience`): target C is not the
  lowest → no change; M nothing. Own — `camaraderie` ×1.1 → **1 100**.
- M: ally pass — C ×1.1; S's `peerlearning` target M (level 3) is not the lowest → **1 100**.

Each amount then goes through the gain rule (`01` §3.1) and shows "+1650 EXP" etc.

## 4. Stage states (captain, single player, no campaign)

Level 2, nothing unlocked, S = {}:
- primary stage 0: not complete for the info; requirements met (none); not touched; first
  stage; points 2 − 0 > 0 → **Highlighted** (glow, `TalentTreeAvailable` corner);
- primary stage 1: previous stage not complete(S) → **Locked**;
- every specialisation stage: requires `captain_primary` complete(S) — no → **Locked**.

Click `bountyhunter` and `prodigy` (both viable: 2 − 0 > 0, then 2 − 1 > 0): S has 2,
footer "Talent Points: 2 (−2)". Stage 0 touched → Highlighted; stage 1: previous complete(S),
points 2 − 2 = 0 → Locked; icons of stage 0's other four talents: viability fails at step 2
→ Locked colour. Apply → both unlocked, stage 0 **Unlocked** (`TalentTreePurchased`),
footer "Talent Points: 0".

Later at level 5 with stages 0 and 1 of the primary complete and `quickdraw` (gunslinger
stage 0) unlocked: `skipper` and `politician` stay Locked (gunslinger is touched but not
full) until all four gunslinger stages are unlocked.

## 5. Captain

### 5.1 `figurehead` (politician stage 3) with the coalition medal

Talent: `OnAttack` group, condition `AbilityConditionAttackData itemidentifier="coalitionmedal"`,
ability `CharacterAbilityGiveExperience level="5" amount="-550"`. The medal is a melee
weapon with an empty attack and an `OnUse` effect on the use target with
`<GiveExperience amount="550"/>` (`captain_talent_items.xml`); `commendations` gives the
medal (with `figurehead`) or the commendation (275 XP) at "any mission completed".

The captain hits a crew member T (E = 3 000, level 3) with the medal:
1. The attack data is built (`handheld-weapons.md` §4.6 step 3) → the captain's `OnAttack`
   group passes; the object's character is T, so T gains (R_5 − 3 000) − 550 = 4 250 − 550
   = 3 700 → E = 6 700 (level 4).
2. Then the weapon's `OnUse` effect: +550 → E = 7 250 = exactly level 5.
If T is already level ≥ 5: step 1 gives −550 → ignored; step 2 gives +550.

### 5.2 `helmsman` (skipper stage 1): item stats, not stacking

`None` group: `GiveStat HelmSkillBonus 30` (every spawn) and `GiveItemStatToTags`
pump `PumpSpeed` 1.2 and engine `EngineSpeed` 1.2, both `stackable="false"` (first unlock
only); a 60 s interval group repeats the two item stats. Pump flow and engine force of own
team subs × 1.2; a second captain with `helmsman` writes the same non-stackable key, so
still × 1.2. The entries are not saved (`save` false): after loading a save the pumps and
engines run at × 1.0 until the first interval run, 60 s after the crew spawns.

## 6. Security officer

### 6.1 `bootcamp` (primary stage 1)

- Unlock: saved stat `bootcamp_receivedweaponbonus` := 1 (max 1).
- `OnGainMissionExperience` while level ≤ 4 (`AbilityConditionHasLevel maxlevel="4"`): ×1.5
  (a level-3 officer receives 900 of A = 600).
- `OnAnyMissionCompleted` with the flag ≥ 1 and level ≥ 5: saved `WeaponsSkillBonus`
  "bootcamp" := 15 (kept on death), flag reset to 0 — once per unlock. A reset clears both
  (all saved stats) and re-unlocking starts over.

### 6.2 `warlord` (gunner stage 3)

Five `OnAttack` groups, each `AbilityConditionAttackData weapontype="handheldranged"` and
`AbilityConditionNearbyCharacterCount distance="500" targettypes="Enemy" count="n"` for
n = 1…5, each adding 0.1 to the attack data's damage multiplier. With three enemies within
500 units in the officer's submarine, three groups pass: multiplier 1 + 0.3 = 1.3 (then
× (1 + `AttackMultiplier`) as usual). Dead enemies count too (the condition does not ask
for `Alive`); both outside any submarine counts as "same submarine".

## 7. Mechanic

### 7.1 `machinemaniac` (primary stage 0): tracked counter

`trackedstat="machinemaniac_counter" trackedmax="40"`. Unlock: flags `machinemaniac_30`,
`_50`, `_100` := 1. Each `OnRepairComplete` on an item tagged fabricator, door, engine,
oxygengenerator, pump, turretammosource, deconstructor, medicalfabricator or ductblock:
counter +1 (kept on death). The threshold groups come later in the file, so they see the new
count in the same trigger: counter 12 → +500 XP and saved `MechanicalSkillBonus`
"machinemaniac" := 10, flag 30 reset; 20 → submarine upgrade `increasemaxpumpflow` (+1 level,
campaign); 40 → saved `MechanicalRepairSpeed` "machinemaniac" := 0.5. Tooltip: "Progress:
12/40" (rounded counter), "Completed" from 40.

### 7.2 `engineengineer` (primary stage 0): level-scaled item stat

Eight 60 s interval groups, `AbilityConditionHasLevel levelequals` 1…7 and `minlevel 8`,
each giving own-team engines `EngineMaxSpeed` (non-stackable) 1.025, 1.05, …, 1.175, 1.2.
Non-stackable keeps the highest value, so after a reset lowers the level, engines keep the
old higher value until the save is reloaded (not saved). Level 0: nothing.

## 8. Engineer

### 8.1 `unlimitedpower` (electrician stage 1): stacking item stat

Unlock: saved `IncreaseFabricationQuality` "mobilebattery" +1; batteries and supercapacitors
of own team subs `BatteryCapacity` 1.1 (**stackable**, keyed by the engineer's entity id),
again every 60 s. Two engineers: capacity × 1.21.

### 8.2 `lightningwizard` (electrician stage 3)

- Every 1 s: affliction `guarded` +1.0 × max vitality / 100 on self (`talentbuff`, max 10, no
  decay) → full after 10 s for a human.
- `OnAttacked`, if `guarded` ≥ 100 % and the attack is harmful, not self-inflicted, and
  unarmed or melee: damage multiplier −0.8 (the hit does 20 %) and the attacker gets, 0.1 s
  later on the torso, stun 4 and `electricshock` 60 with spark particles and a discharge
  sound.
- `OnAttackedResult` (every hit taken): `guarded` −10 → recharge starts again.

## 9. Medical doctor

### 9.1 `nobodyimportantdies` (primary stage 0)

`OnReduceAffliction` (the doctor is the reducing user): condition `AbilityConditionCharacter
targetabilitytarget="true"` with `<Conditional jobidentifier="assistant"/>`; main ×0.8,
fallback ×1.1. A bandage reducing bleeding by 15 (one matching affliction) heals 16.5 on a
mechanic or on the doctor, 12 on an assistant.

### 9.2 `healthinsurance` (primary stage 0)

Unlock: saved `StoreBuyMultiplier` "medical" := 0.1 (store discount on items tagged medical,
`store.md`). Every 1 s: if saved stat `healthinsurance` < 1 and the doctor's vitality ≤ 30 %
of max → `healthinsurance` := 1. `OnAnyMissionCompleted` with it ≥ 1: +100 money (campaign)
and reset it.

## 10. Assistant

### 10.1 `peerlearning` (primary stage 1)

See §3: one condition type serves both the own and the ally trigger because
`AbilityConditionLowestLevel` looks at the object's character.

### 10.2 `graduationceremony` (apprentice stage 3)

An assistant with `apprenticeship_mechanic` (saved `Apprenticeship` "mechanic" = 1) unlocks
it: the `None` group's condition (`graduationceremony` < 1) passes; abilities in file order:
`CharacterAbilityUnlockApprenticeshipTalentTree` picks one of the mechanic specialisations
at random — e.g. `machinist` → `hullfixer`, `tinkerer`, `quickfixer`, `letitdrain`, `robotics`
are given (first time, so `letitdrain` writes its `MaxAttachableCount` "portablepump" 2),
marked resettable, free (outside the assistant's tree); then `graduationceremony` := 1, so
later spawns do not activate the group again.

## 11. Tree contents (stage lists, file order)

| Sub-tree | Stages |
|---|---|
| captain_primary | [bountyhunter, logisticsexpert, prodigy, inspirationalleader, veteran, travelingtradesman] [emergencymaneuvers, sailorwithnoname, camaraderie, downwiththeship, gunsmith, steadytune] |
| gunslinger | [quickdraw] [lonewolf, deputy] [drunkensailor] [bigguns] |
| skipper | [leadingbyexample] [helmsman] [inspiringpresence, trickledown] [family] |
| politician | [commendations] [yourreputation, affiliation] [campaigning, networking] [figurehead] |
| security_primary | [protectandserve, warstories, firstaidtraining, physicalconditioning, swole, buff] [weaponsmith, bythebook, dontpushit, bootcamp, munitionsexpertise] |
| frogman | [boardingparty] [scavenger, slayer] [easyturtle, daringdolphin] [specops] |
| enforcer | [pacificationkit] [beatcop, stonewall] [crustyseaman, inordinateexsanguination] [implacable] |
| gunner | [rifleman] [tandemfire, commando] [gunrunner, extrapowder] [warlord] |
| assistant_primary | [playingcatchup, mailman, skedaddle, crewlayabout, starterquest, mule] [revengesquad, inspiringtunes, bagitup, peerlearning, indenturedservitude, jengamaster] |
| grayshirt | [thewaitinglist] [nonthreatening, tastytarget] [insurancepolicy, anappleaday] [thefriendswemade] |
| apprentice | [showcase apprenticeship: apprenticeship_captain, _doctor, _security, _mechanic, _engineer] [logisticssystems, journeyman] [loyalassistant, disloyalscum] [graduationceremony] |
| clown | [enrollintoclowncollege] [waterprankster] [psychoclown, chonkyhonks] [truepotential] |
| engineer_primary | [stationengineer, junctionjunkie, egghead, grounded, remotemonitor] [funwithfission, melodicrespite, submarineofthings, aggressiveengineering, samplecollection] |
| weaponsengineer | [militaryapplications] [heavyhitter, armsrace] [weaponartisan] [nuclearoption] |
| electrician | [gridmaintainer] [pyromaniac, unlimitedpower] [betterthannew] [lightningwizard] |
| physicist | [unstoppablecuriosity] [cruising, buzzing] [dangerzone] [phdinnuclearphysics] |
| mechanic_primary | [salvagecrew, machinemaniac, safetyfirst, multifunctional, engineengineer, ballastdenizen] [modularrepairs, oiledmachinery, pumpndump, ironman, retrofit] |
| scrapper | [miner] [residualwaste, massproduction] [scrapsavant, toolmaintenance] [ironstorm] |
| machinist | [hullfixer] [tinkerer, quickfixer] [letitdrain] [robotics] |
| brawler | [iamthatguy] [heavylifting, mudraptorwrestler] [foolhardy, berserker] [powerarmor] |
| medical_primary | [healthinsurance, nobodyimportantdies, exampleofhealth, laresistance, selfcare, stayinalive] [firemanscarry, medicalcompanion, dontdieonme, nopressure, blooddonor] |
| xenologist | [geneharvester] [bloodybusiness, genesplicer] [blackmarketgenes, genetampering] [geneticgenious] |
| medic | [medicalexpertise] [medicalassistance, emergencyresponse] [drsubmarine, vitaminsupplements] [miracleworker] |
| scientist | [plaguedoctor] [deliverysystem, labcontacts] [supersoldiers, whatastench] [macrodosing] |

(Identifiers are data-format names; the menu sorts each row by identifier, `tab-menu.md`
§8.3.)

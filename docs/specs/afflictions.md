# Afflictions: prefab format and per-affliction behaviour (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the **content format**
of afflictions (`afflictions.xml` and the other affliction files), what one affliction
**instance** stores, how its strength selects an **effect**, what an effect yields
(vitality loss, speed, resistances, stats, flags, visuals, status-effect hooks), periodic
effects, treatments, and the five special affliction classes (bleeding, husk infection,
psychosis, space herpes, buff duration increase). How afflictions are attached to a
character, summed into vitality, updated each tick, sent and saved is owned by
`character-health.md`; this spec is referred to from there.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§13 says how).
Status effects themselves (conditionals, targets, intervals, `<Affliction>` and
`<ReduceAffliction>` children, durations) belong to the later status-effect spec; here
they are only **hooks**: when an affliction triggers its status effects and with which
action type, delta time and targets.

Related: `character-health.md` (owner of the health container, the tick, network and
save), `content-packages.md` (§6 errors refuse the package, overrides), `xml-reading.md`
(lenient case-insensitive names), `random.md` (§3.1 streams, §3.3 helpers),
`game-loop.md` (§4.2 character update, §8 random streams), `texts.md` (text lookup).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Characters/Health/Afflictions/AfflictionPrefab.cs` (CPR settings, husk prefab,
  prefab attributes, `Effect`, `Description`, `PeriodicEffect`, built-in identifiers,
  effect selection, treatment suitabilities)
- `S/Characters/Health/Afflictions/Affliction.cs` (instance state, strength setter,
  vitality decrease, visual getters, resistance, speed, stats, flags, update, status
  effect application)
- `S/Characters/Health/Afflictions/AfflictionBleeding.cs`
- `S/Characters/Health/Afflictions/AfflictionHusk.cs`
- `S/Characters/Animation/Ragdoll.cs` (appendages at spawn, adding and removing limbs)
- `S/Characters/Character.cs` (a player's limb attack)
- `S/Characters/Health/Afflictions/AfflictionPsychosis.cs`,
  `C/Characters/Health/AfflictionPsychosis.cs` (client hallucinations), with the parts
  they drive: `C/Map/Hull.cs` (drawn surface clamp and relaxation),
  `S/Map/Hull.cs` (fake fire update and removal), `S/Map/DummyFireSource.cs`,
  `C/Items/Components/Repairable.cs` (fake broken timer), `C/Sounds/SoundPlayer.cs`
  (flow sound override), `S/Characters/Character.cs` (invisible timer, interaction check)
- `S/Characters/Health/Afflictions/AfflictionSpaceHerpes.cs`
- `S/Characters/Health/Buffs/BuffDurationIncrease.cs`
- `S/ContentManagement/ContentFile/AfflictionsFile.cs` (file parsing, class selection,
  duplicates and overrides)
- `S/Prefabs/PrefabCollection.cs`, `S/Prefabs/PrefabWithUintIdentifier.cs`,
  `L/Utils/ToolBoxCore.cs` (network uint identifier)
- `S/Items/ItemPrefab.cs` (`SuitableTreatment` elements, only as the source of
  treatment suitabilities)
- `S/StatusEffects/StatusEffect.cs` (only: default action type, how `<Affliction>`
  children are read; the rest is the status-effect spec)
- `S/Characters/Animation/HumanoidAnimController.cs` (only: CPR uses `CPRSettings`)
- Install data (read, not copied): `Content/Afflictions.xml`,
  `Content/AfflictionsGeneticMaterial.xml`, `Content/Talents/*/Afflictions*.xml`,
  `DLC/Home & Harbor/Content/Afflictions/Afflictions.xml`

## 1. Content files

An affliction file is a content file of type `Afflictions` (`content-packages.md`). It is
required by the core package. Root and children are matched case-insensitively
(`xml-reading.md`). Elements, recursively:

| Element | Meaning |
|---|---|
| `<Afflictions>` | container; its children are parsed with the same rules |
| `<Override>` | container; its children are parsed as **overriding** (§1.2) |
| `<CPRSettings>` | one CPR settings prefab (§9); identified by the file path |
| `<DamageOverlay>` | **[client]** the screen damage overlay texture (`texture`); identified by the file path; UI only |
| anything else | one **affliction prefab**; the element name selects its class (§1.1) |

### 1.1 Element name → class

The element name is compared case-insensitively against the names of the affliction
classes, with or without a leading `Affliction`. The classes are:

| Class | Matching element names | Behaviour |
|---|---|---|
| `Affliction` | `Affliction` (and any unknown name) | generic (§3–§6) |
| `AfflictionBleeding` | `Bleeding`, `AfflictionBleeding` | §7.1 |
| `AfflictionHusk` | `Husk`, `AfflictionHusk` | §7.2; its prefab is the husk prefab (§2.3) |
| `AfflictionPsychosis` | `Psychosis`, `AfflictionPsychosis` | §7.3 |
| `AfflictionSpaceHerpes` | `SpaceHerpes`, `AfflictionSpaceHerpes` | §7.4 |
| `BuffDurationIncrease` | `BuffDurationIncrease`, `AfflictionBuffDurationIncrease` | §7.5 |

Any other element name (vanilla uses `InternalDamage`, `Burn`, `AcidBurn`, `OxygenLow`,
`Bloodloss`, `Stun`, `Slow`, `Pressure`, `Infection`, DLC `Nourished`, …) gives a
**generic** affliction: the name is only a label. Do not infer behaviour from it.
Mods may define more classes only through code mods (the compat layer, later).

### 1.2 Identifier, duplicates, overrides

- `identifier` is required. Missing → error ("no identifier"), element skipped.
- An identifier already defined by an earlier package: inside `<Override>` it replaces the
  active prefab (logged); otherwise it is an error ("duplicate affliction") and the new
  element is skipped. Errors refuse the package per `content-packages.md` §6.
- Identifiers compare case-insensitively.
- Loading is two-phase: the prefab (§2) is built while the file loads; its `<Effect>` and
  `<PeriodicEffect>` children are parsed **after all content is loaded**, together with
  the treatment suitabilities (§8), because status effects inside them reference items
  and other afflictions. Unloading a package clears and later re-parses them.

### 1.3 Network identifier

Each affliction prefab has a 32-bit **uint identifier** used on the wire
(`character-health.md` §16). Computed when the first prefab with that identifier is
added: take the identifier **lower-cased (invariant)**, encode as UTF-8, MD5 it, then fold
the 16 digest bytes in order into a 32-bit key starting at 0: rotate the key left by 5
bits, then XOR the byte. If another prefab with a **different** identifier already has the
same key, increment the key until it is unique (a warning is logged). An overriding
prefab takes the key of the prefab it overrides. Compatibility-critical (both sides must
agree); the collision increment depends on load order.

## 2. Prefab attributes

All attribute names are case-insensitive. Defaults are the values used when the
attribute is absent.

### 2.1 Identity, texts, UI data

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `identifier` | id | required | §1.2 |
| `type` | id | empty | the **affliction type**; many rules match "identifier or type" |
| `translationoverride` | id | identifier | key used for text lookups below |
| `name` | text | — | fallback when `AfflictionName.<key>` is missing |
| `nameidentifier` | id | — | if present: name = text `<value>`, else `AfflictionName.<value>`, else the name above |
| `description` | text | — | fallback when `AfflictionDescription.<key>` is missing |
| `causeofdeathdescription` | text or text id | "" | fallback of `AfflictionCauseOfDeath.<key>`: tried as a text id, then literally |
| `selfcauseofdeathdescription` | text or text id | "" | same for `AfflictionCauseOfDeathSelf.<key>` |
| `showdescriptionintooltip` | bool | true | UI |
| `iconcolors` | color list | none | icon tint gradient by strength (UI) |
| `showbarinhealthmenu` | bool | true | UI |
| `hideiconafterdelay` | bool | false | UI |
| `showiconthreshold` | float | max(activationthreshold, 0.05) | icon shown to the afflicted player at strength ≥ this |
| `showicontoothersthreshold` | float | showiconthreshold | same for other viewers |
| `showinhealthscannerthreshold` | float | max(activationthreshold, X) where X = +∞ (float max) if type is `talentbuff`, else showicontoothersthreshold | health scanner HUD |
| `damageoverlayalpha` | float | 0 | limb damage overlay per strength (§6.3) |
| `burnoverlayalpha` | float | 0 | limb burn overlay per strength (§6.3) |
| `afflictionoverlayalphaislinear` | bool | false | screen overlay alpha = strength / max strength (§6.2) |
| `grainburst` | float | 0 | seconds of screen grain burst when the strength rises (§6.2) |
| `damageparticles` | bool | true | **[client]** hit particles and blood particles for this affliction |
| `achievementonreceived`, `achievementonremoved` | id | empty | achievement hooks |

Child elements: `<Icon>` (sprite), `<AfflictionOverlay>` (sprite) or
`<AfflictionOverlayAnimated>` (sprite sheet, `animspeed` default 1): UI data only.
`<Description>` (§2.5). `<Effect>` (§3), `<PeriodicEffect>` (§4). A `<StatValue>` directly
under the prefab is an **error** (it must be inside an effect). Any other child → warning
("unrecognized element"), ignored.

### 2.2 Simulation attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `limbspecific` | bool | false | stored per limb health (true) or once for the whole body (false) |
| `indicatorlimb` | limb type | `Torso` | only when not limb-specific: the limb whose health slot shows it (UI, treatment matching). Parsed **case-sensitively** as a limb type name; an unknown name is an error and leaves `None` |
| `isbuff` | bool | false | positive affliction |
| `affectedbyattackmultipliers` | bool | not isbuff | attack/status-effect damage multipliers apply |
| `affectmachines` | bool | true | can be applied to characters flagged as machines |
| `maxstrength` | float | 100 | strength clamp |
| `activationthreshold` | float | 0 | below this strength the affliction has **no** effect (no vitality loss, no resistances, stats, flags, speed); forced to 0 for the identifier `stun` (warning) |
| `duration` | float | 0 | > 0: removed after this many seconds since the last strength increase (`character-health.md` §7.2) |
| `targets` | id list (trimmed) | empty | species it can be applied to; empty = all. A husk prefab without it defaults to `human` (warning) |
| `resetbetweenrounds` | bool | false | not saved for whole-body afflictions (`character-health.md` §17) |
| `treatmentthreshold` | float | max(activationthreshold, 10) | AI/HUD treat only at or above this (§8) |
| `treatmentsuggestionthreshold` | float | treatmentthreshold | HUD suggestions |
| `vitalitylossrequiredfortreatment` | bool | false if type is `paralysis` or `poison` or the class is husk; else true | AI treatment rule (AI spec) |
| `ignoretreatmentifafflictedby` | id list | empty | §8 |
| `healableinmedicalclinic` | bool | not isbuff and type not `geneticmaterialbuff`/`geneticmaterialdebuff` | campaign clinic |
| `healcostmultiplier` | float | 1 | clinic |
| `basehealcost` | int | 0 | clinic |
| `karmachangeonapplied` | float | 0 | karma system (server) |
| `flatkarmachangethreshold` | float | 0 | strength at which `flatkarmachange` is applied once (`character-health.md` §7.4) |
| `flatkarmachange` | float | 0 | |
| `medicalskillgain` | float | 0 | skill gain per vitality point dealt/healed (`character-health.md` §15.4) |
| `weaponsskillgain` | float | 0 | same for weapons skill |

Load-time checks (errors): `flatkarmachangethreshold` < 0; > 0 without `flatkarmachange`;
greater than `maxstrength`. Overlapping effect strength ranges → warning only (§3.2).

### 2.3 Husk prefab attributes (class `AfflictionHusk` only)

| Attribute | Default | Meaning |
|---|---|---|
| `huskedspeciesname` | `husk` (warning when missing) | suffix of the husk species; the literal text `[speciesname]` is removed (legacy) |
| `dormantthreshold` | maxstrength × 0.5 | see §7.2 |
| `activethreshold` | maxstrength × 0.75 | |
| `transitionthreshold` | maxstrength | strength of the final stage |
| `transformthresholdondeath` | activethreshold | minimum strength to turn into a husk on death |
| `transferbuffs` | true | buffs move to the husk |
| `sendmessages` | true | HUD messages / bot lines |
| `causespeechimpediment` | true | |
| `needsair` | false | false: the character stops needing air in the active stage |
| `controlhusk` | false | player keeps control of the husk |
| child `<AttachLimb>` | none | `id` (int, −1), `name` (string), `type` (limb type): where the husk appendage attaches; preference id, name, type |

Errors: dormant > active; active > transition.

### 2.4 Values in vanilla `Content/Afflictions.xml` (1.15.40.0)

79 prefabs. The ones the engine references by identifier (§2.6) and the special classes:

| Identifier | Class | Type | Limb-spec. | Max | Activation | Effects (min–max strength: vitality decrease; strength change /s) |
|---|---|---|---|---|---|---|
| `internaldamage` | generic | damage | yes | 200 | 0 | 0–200: 0→2 ×MaxV |
| `blunttrauma`, `lacerations`, `bitewounds`, `gunshotwound`, `explosiondamage` | generic | damage | yes | 200 | 0 | same as internaldamage |
| `organdamage` | generic | damage | **no** (Torso) | 200 | 0 | same; `affectmachines` false |
| `bleeding` | bleeding | bleeding | yes | 100 | 0 | 0–20: 0→2; 20–40: 2→4; 40–60: 4→6; 60–100: 6→10 (absolute); −0.1 in all; above 20 each effect has a Limb status effect (interval 5 s, no delta time; humans in a world hostility ≥ high only) adding `infection` 5 with probability 0.025 / 0.05 / 0.08 |
| `bleedingnonstop` | bleeding | bleeding | yes | 100 | 0 | 0–100: 0→10; change 0 |
| `burn` | generic | burn | yes | 200 | 0 | 0–30: 0→0.3; 30–60: 0.3→0.6; 60–200: 0.6→2 (×MaxV); no decay; above 30 the same `infection` 5 status effect as bleeding with probability 0.015 / 0.03 |
| `oxygenlow` | generic | oxygenlow | no (Torso) | 200 | 1 | 1–50: none; 50–200: 0→2 ×MaxV; treatment threshold 100 |
| `bloodloss` | generic | bloodloss | no (Torso) | 100 | 5 | 0–5: −0.1; 5–45: 0→0.75 ×MaxV, −0.1; 45–100: 0.75→2 ×MaxV, −0.1 |
| `stun` | generic | stun | no (Head) | 30 | 0 | 0–100: none, −1.0 |
| `pressure` | generic | pressure | no | 1 | 0 | 0–1: 10→10 ×MaxV |
| `huskinfection` | husk | alieninfection | no | 100 | 0 | 0–75: +0.3; 75–100: +0.3, tag `huskinfected`; thresholds 50/75/100, on death 75; targets human, crawler |
| `husksymbiosis` | husk | alieninfection | no | 100 | 0 | buff; full resistance to huskinfection; transition/on-death 1000 (never) |
| `psychosis` | psychosis | psychosis | no (Head) | 100 | 0 | 0–100: −0.1; two periodic sound effects (30–120 s, 100–200 s) |
| `spaceherpes` | space herpes | spaceherpes | no | 100 | 0 | 50–100: speed ×0.6 |
| `invertcontrols` | generic | invertcontrols | no | 100 | 0 | 50–100: −1.0, speed ×0.7 |
| `durationincrease` | buff duration | durationincrease | no | 600 | 0 | buff, 0–600: −1, buff multiplier 1→2 |
| `radiationsickness` | generic | (none) | no | 200 | 0 | strength bands of 25 apply burn/organdamage/nausea/bleeding every 0.1 s; `grainburst` 3 |
| `jovianradiation` | generic | (none) | no | 100 | 0 | bands of 25 add radiationsickness every 10 s; −1 |

Notes taken from the data, relevant to the formulas of `character-health.md`:
- All "damage" and "burn" afflictions lose **1 vitality per strength point per 100 max
  vitality** (×MaxV effects with slope 2/200, 0.3/30, 0.3/30, 1.4/140); combined with the
  100/MaxV scaling at application (`character-health.md` §5.3) a hit of strength `s`
  costs `s` vitality on any species (before limb vitality multipliers).
- Bleeding's vitality loss is **absolute** (not ×MaxV): 0.1 vitality per strength point
  over the whole range (the four effects are one straight line 0→10 over 0–100), so a
  high-vitality character loses the same HP per point of bleeding but receives fewer
  points (100/M scaling). Examples: bleeding 7.5 → 0.75; 25 → 2.5; 100 → 10; on a human
  torso (×2 `bleeding` vitality multiplier) 25 → 5.
- `oxygenlow`: no loss up to 50, then (s − 50)/150 × 2 × M: s = 125 → M; s = 200 → 2M
  (human 200, i.e. exactly min vitality −100 from 100).
- `bloodloss`: s = 21 → lerp(0, 0.75, 16/40) × M = 0.3M; s = 45 → 0.75M; s = 100 → 2M.
- `pressure` (max 1): any active strength → 10 × M (human 1000).
- `CPRSettings` in vanilla: revive chance per skill 0.007, exponent 2, min 0.05, max 0.5;
  stabilization per skill 0.02, min 0.5, max 2; damage skill threshold 50, multiplier
  0.05, insufficient-skill affliction `internaldamage` (§9).
- Other vanilla files: `AfflictionsGeneticMaterial.xml` (21 generic + 2 husk),
  talent files (64 generic), Home & Harbor (4 generic + 1 `Nourished`, generic).

### 2.5 `<Description>`

| Attribute | Default | Meaning |
|---|---|---|
| `textidentifier` | empty | text id |
| `text` | "" | fallback text |
| `minstrength` | 0 | |
| `maxstrength` | 100 | |
| `target` | `Any` | `Any`, `Self`, `OtherCharacter` |

Error: neither text nor text id; `minstrength ≥ maxstrength`. The description shown for a
strength is the **first** description (document order) with
`minstrength ≤ strength ≤ maxstrength` whose target fits the viewer (`Self` descriptions
are skipped for other viewers and vice versa); none → the default description.

### 2.6 Identifiers the engine requires

The engine looks up these identifiers directly (a missing one is a hard failure the first
time it is needed; Abyssal reports a content error at load instead):
`internaldamage`, `bitewounds`, `blunttrauma` (impact damage), `bleeding`, `burn`,
`oxygenlow`, `bloodloss`, `pressure`, `organdamage`, `stun`, `radiationsickness`,
`huskinfection`, `jovianradiation`, plus `invertcontrols` (space herpes, §7.4).

Types the engine tests by name: `damage`, `burn`, `bleeding`, `paralysis`, `poison`, `stun`,
`emp`, `spaceherpes`, `alieninfection`, `invertcontrols`, `disguiseashusk`, `talentbuff`,
`geneticmaterialbuff`, `geneticmaterialdebuff`.

## 3. Effects

### 3.1 `<Effect>` attributes

Enum-valued attributes here and in §2.5 (limb types, stat types, ability flags,
description targets) are parsed case-insensitively and also accept an integer; an invalid
value is an error and gives the default. Exception: `indicatorlimb` (§2.2) is
case-sensitive and an unknown name leaves the limb type `None`.

Every numeric pair is "value at the effect's lowest strength" / "at its highest strength";
the value used is interpolated linearly by the **strength factor** (§3.3).

| Attribute | Default | Meaning |
|---|---|---|
| `minstrength`, `maxstrength` | 0, 0 | strength range of this effect |
| `minvitalitydecrease`, `maxvitalitydecrease` | 0, 0 | vitality lost |
| `multiplybymaxvitality` | false | the two values above are fractions of max vitality |
| `strengthchange` | 0 | strength change per second while active (§5.2) |
| `minspeedmultiplier`, `maxspeedmultiplier` | 1, 1 | movement speed multiplier |
| `minskillmultiplier`, `maxskillmultiplier` | 1, 1 | multiplier of all skill levels |
| `resistancefor` | empty | ids or types of afflictions resisted |
| `resistancelimbs` | empty | limb types the resistance applies to; empty = whole body |
| `minresistance`, `maxresistance` | 0, 0 | resistance (fraction; not clamped, may be negative or > 1) |
| `minbuffmultiplier`, `maxbuffmultiplier` | 1, 1 | only class `BuffDurationIncrease` (§7.5) |
| `blocktransformation` | empty | husk affliction ids whose death transformation this effect blocks (§7.2) |
| `dialogflag` | empty | AI conversation flag |
| `tag` | empty | tag enemy AI may target (e.g. `huskinfected`, `poisoned`) |
| `convulseamount` | 0 | random ragdoll impulses (§5.3) |
| `minfacetint`, `maxfacetint` | `0,0,0,0` | face tint (alpha = amount) |
| `minbodytint`, `maxbodytint` | `0,0,0,0` | body tint |
| `minscreenblur`, `maxscreenblur` | 0, 0 | **[client]** |
| `minscreendistort`, `maxscreendistort` | 0, 0 | **[client]** |
| `minradialdistort`, `maxradialdistort` | 0, 0 | **[client]** |
| `minchromaticaberration`, `maxchromaticaberration` | 0, 0 | **[client]** |
| `graincolor` | `255,255,255,255` | **[client]** |
| `mingrainstrength`, `maxgrainstrength` | 0, 0 | **[client]** |
| `screeneffectfluctuationfrequency` | 0 | **[client]** fluctuation of screen effects (§6.2) |
| `minafflictionoverlayalphamultiplier`, `max…` | 1, 1 | **[client]** |
| `thermaloverlayrange` | 0 | **[client]** thermal goggles overlay |
| `thermaloverlaycolor` | `255,0,0,255` | **[client]** |

Children of `<Effect>`:

| Child | Meaning |
|---|---|
| `<StatusEffect>` | status effect applied while the effect is active (§5.4); default action type **OnActive** |
| `<StatValue stattype=… value=… minvalue=… maxvalue=…>` | stat bonus; `minvalue`/`maxvalue` default to `value` (default 0). `stattype` missing/`None` or the same stat twice in one effect → error |
| `<AbilityFlag flagtype=…>` | ability flag on while active (e.g. `ImmuneToPressure`, `AlwaysStayConscious`, `CanNotDieToAfflictions`); missing/`None` → error, child skipped |
| `<Affliction>` | not allowed (warning: put it in a status effect); ignored |

### 3.2 Active effect selection

Given a strength `s` (the instance's current strength, §5.1):

1. The **first** effect in document order with `minstrength < s ≤ maxstrength`
   (exclusive below, inclusive above).
2. Otherwise, if `s` is above the range of some effects: the effect with the largest
   `maxstrength` among those with `maxstrength < s`; on ties the first one.
3. Otherwise none.

Consequences: at `s = 0` (and at `s = minstrength` of the lowest effect) **no effect is
active**, even if an effect starts at 0. An affliction stronger than all its effects keeps
the strongest effect. Overlapping ranges: the first matching effect wins (load warning).
The selection is cached and recomputed only when the strength changes (exact for the
setter, `NearlyEqual` tolerance for the per-tick update, §5.2).

### 3.3 Strength factor and interpolation

`factor = InverseLerp(minstrength, maxstrength, s)` = `(s − min) / (max − min)` **clamped
to 0..1**; for an empty range (`max = min`) the factor is 1 if `s ≥ max`, else 0
(`L/Utils/MathUtils.cs`). So an affliction above all its effects (§3.2 rule 2) uses the
strongest effect's maximum values. Every min/max pair yields `Lerp(min, max, factor)`.

### 3.4 Vitality decrease of one affliction

For an instance with strength `s` evaluated for a character with max vitality `M`:

1. `s < activationthreshold` → 0.
2. The active effect (§3.2, selected by the **current** strength even when another `s`
   is passed in for a prediction) is none, or its range is empty
   (`maxstrength − minstrength ≤ 0`) → 0.
3. `d = Lerp(minvitalitydecrease, maxvitalitydecrease, factor(clamp(s, 0, maxstrength)))`.
4. If the effect multiplies by max vitality: `d × M` (`M` = 100 when no character is
   given, e.g. when computing an attack's nominal damage).

Limb vitality multipliers are applied by the health container
(`character-health.md` §6.2).

## 4. Periodic effects

`<PeriodicEffect>`: every child is a status effect (any element name is loaded as a status
effect). Attributes:

| Form | Rule |
|---|---|
| `interval="x"` present | min = max interval = max(x, 1) (default 1); **minstrength and maxstrength are not read** (both 0) |
| otherwise | `mininterval` = max(value, 0.1) (default 1); `maxinterval` = max(value, mininterval) (default 1); `minstrength` = max(value, 0) (default 0); `maxstrength` = max(value, minstrength) (default minstrength) |

Per instance, each periodic effect has a **timer**, initialised at instance creation with
`Range(mininterval, maxinterval)` from the **unsynced** stream (`random.md` §3.3), in
the prefab's periodic-effect order.

Per tick (§5.2 step 1), for each periodic effect in order:
- skip if `s ≤ minstrength`, or if `maxstrength > 0` and `s > maxstrength`;
- decrease the timer by dt; when it reaches ≤ 0:
  - **multiplayer client**: set the timer to 0 and wait (the server's health message
    triggers it, `character-health.md` §16.3);
  - otherwise: request an immediate health network update of the character; then, for
    each status effect of the periodic effect in order, apply it (action type OnActive,
    **delta time 1.0**, §5.4) and re-roll the timer with `Range(min, max)` (unsynced).
    The re-roll happens once per status effect, so a periodic effect with N status
    effects draws N values and keeps the last; one with **no** status effects never
    re-rolls and fires (doing nothing but the network request) every tick.

## 5. Affliction instance

### 5.1 State

| Field | Saved | Meaning |
|---|---|---|
| prefab | id | |
| strength | yes | 0..maxstrength (§5.1.1) |
| non-clamped strength | no | the first positive value set through the property, or set by `SetStrength`; used when an attack/status-effect template is multiplied (`CreateMultiplied` uses it), so template strengths above max strength survive scaling |
| probability | template | chance to apply (attacks, status effects); default 1 |
| divide-by-limb-count | template | default **true** for templates read as serialisable properties (attacks), **false** for status-effect children (§10) |
| multiply-by-max-vitality | template | default false: when true, limb damage scales the strength by `M / 100` (`character-health.md` §5.5 step 3), which the 100/M admission scaling then cancels: the admitted strength equals the template strength on any species (a "damage" affliction then costs `M/100` HP per point, i.e. a fixed fraction of max vitality) |
| penetration | template | armour penetration (0..1) |
| source | no | character that caused it (kill credit, karma) |
| duration | no | seconds left (§2.2 `duration`); reset to the prefab's duration whenever strength increases |
| periodic timers | network | §4 |
| damage-per-second, its timer, previous vitality decrease | no | UI/AI estimate (`character-health.md` §6.3) |
| strength-diminish multiplier (value, source) | no | from a buff-duration affliction (§7.5); default (1, none) |
| karma threshold reached | no | `character-health.md` §7.4 |
| treatment timestamps (success, failure) | no | AI/HUD |
| grain values, fluctuation timer | no | **[client]** visuals |

#### 5.1.1 Setting the strength

- **Property setter** (used by most code): ignores NaN/∞. If the non-clamped value is
  still unset and the new value is positive, records it. Clamps to 0..maxstrength. If the
  clamped value is **greater** than the current strength: starts a grain burst and resets
  the duration to the prefab's. Marks the active effect for reselection. (The husk class
  overrides this setter, §7.2.)
- **`SetStrength(x)`** (network read, attack copies): ignores NaN/∞; sets both strength
  and non-clamped strength to `x` **without clamping** and without touching duration.
- **Creation** with a strength: stored **unclamped**; duration = prefab duration; grain
  burst pending; periodic timers rolled (§4).

### 5.2 Update (once per tick, called by `character-health.md` §7.2)

Inputs: the health container, the **target limb** (for limb-specific afflictions, chosen
by the container; none for whole-body ones), dt.

1. Periodic effects (§4).
2. Active effect for the current strength; none → stop.
3. **[client]** Advance the fluctuation timer by `dt × screeneffectfluctuationfrequency`,
   modulo 1.
4. Strength change `c = strengthchange`:
   - `c < 0`: `s += c × dt × diminish × 1 / (1 + D)`, where `diminish` is the
     strength-diminish multiplier (§7.5) and `D` the character's stat
     `BuffDurationMultiplier` for buffs or `DebuffDurationMultiplier` otherwise;
   - `c > 0`: `s += c × dt × (1 − R)`, where `R` is the character's total resistance to
     this prefab for the target limb's type (`character-health.md` §5.4; whole body if no
     limb). With `R > 1` the strength **decreases**.
   - Clamp to 0..maxstrength **directly** (not through the property: no duration reset,
     no husk override). Reselect the effect if the strength changed by more than the
     `NearlyEqual` tolerance.
5. Apply each status effect of the active effect (OnActive, **delta time dt**, §5.4).
   Note the active effect used here is the one selected in step 2 (before step 4).
6. If `convulseamount > 0`: for every limb that is neither severed nor hidden, in limb
   order: `f = Value() × limb mass × convulseamount` (unsynced), impulse =
   `Vector(f)` (unsynced; one draw each, `random.md` §3.3), applied as a linear impulse
   with max velocity 0.5 × 64 = 32 sim units/s.
7. **[client]** grain: `a = dt` (divided by `grainburst` if > 0); while the pending burst
   is ≥ 0: grain += a, pending −= dt; else if grain > 0: grain −= a.

### 5.3 Other getters

All return the neutral value when `s < activationthreshold` or no effect is active.

| Getter | Neutral | Value |
|---|---|---|
| speed multiplier | 1 | lerp of min/max speed multiplier |
| skill multiplier | 1 | lerp of min/max skill multiplier |
| resistance to prefab P for limb type L | 0 | if `resistancefor` contains P's identifier or P's type, and (L is none, or `resistancelimbs` is empty, or contains L): lerp of min/max resistance |
| stat value for stat T | 0 | lerp of the stat's minvalue/maxvalue |
| has ability flag F | false | effect's flags contain F |
| tags | — | effect's `tag` if not empty (active effect even below activation threshold) |
| face / body tint | transparent | color lerp |
| screen blur, distort, radial distort, chromatic aberration | 0 | lerp × fluctuation; 0 also when max − min < 0 |
| grain | 0 | 0 if max grain ≈ 0; lerp × fluctuation; during a burst (grainburst > 0 and grain value > lerp) min(grain value, 1) |
| affliction overlay multiplier | 0 | if alpha-is-linear: s / max strength (regardless of threshold); else lerp (0 when max − min < 0) |
| strength text | — | index ⌊s / max × 3⌋ clamped to 0..2 of the texts `AfflictionStrengthLow/Medium/High` |
| show icon | — | s ≥ show-icon threshold (self) or show-to-others threshold |

Fluctuation = `(sin(2π × fluctuation timer) + 1) / 2`, or 1 when the frequency ≤ 0.

### 5.4 Status effect hooks

An affliction applies one of its status effects as follows (the status-effect spec owns
what `Apply` does):
- action type OnDamaged: skipped unless the status effect's required afflictions match
  the character's last attack result;
- the status effect's user = the affliction's source;
- target types: Character → the character; Limb → the target limb (if any); AllLimbs →
  all limbs of the character; NearbyItems/NearbyCharacters → targets found around the
  character's world position. Several target types apply in this order.

Call sites and their action types:

| When | Action type | Delta time |
|---|---|---|
| per tick, active effect (§5.2 step 5) | OnActive | dt |
| periodic effect fires (§4) | OnActive | 1.0 |
| `Character.ApplyStatusEffects(type)` for any type **other than OnActive** (Always, InWater, NotInWater, OnDamaged, OnDeath, OnFire, OnEating, OnSevered, …) | that type | **1.0** |

The last row means an affliction effect's status effect with `type="Always"` or
`type="InWater"` runs **every tick with delta time 1.0** (from the character update,
`character-health.md` §7.1). Status effects without `type` default to OnActive.

## 6. Visual data (client; Abyssal reads it for the renderer later)

### 6.1 Tints

The health container picks, among all afflictions, the face tint with the largest alpha
and the body tint with the largest alpha (only if the character's health params enable
affliction colors), refreshed every 0.5 s while the character is visible (first refresh at
a random phase, unsynced). Husk transformation blends the head skin color toward the
body tint by its alpha (§7.2).

### 6.2 Screen effects

Blur, distortions, chromatic aberration, grain, overlay multiplier: per affliction §5.3;
the client combines them for the controlled character (UI/renderer spec). `grainburst`
makes the grain flash for that many seconds after any strength increase.

### 6.3 Limb overlays

Every 0.5 s (and on death): limb burn and damage overlay strengths are reset to 0; each
severed joint adds 0.5 damage overlay to both limbs; then for every affliction with a
non-zero burn or damage overlay alpha: `b = s / min(maxstrength, 100) × burnoverlayalpha`,
`d = s / min(maxstrength, 100) × damageoverlayalpha`; every limb whose health index is
valid gets `+b` and `+d` if it belongs to the affliction's limb health or the affliction
is not limb-specific, else only `+b/2`.

Example (vanilla human): `blunttrauma` 20 on the head health (`damageoverlayalpha` 0.5,
max 200 → divisor 100): the head gets d = 20/100 × 0.5 = 0.1, no other limb gets damage
overlay. `burn` 30 on the left-arm health (`burnoverlayalpha` 1): LeftArm, LeftForearm and
LeftHand get b = 0.3, every other limb 0.15. `bitewounds` 50 (alpha 2): 1.0 on its health's
limbs. Values are not clamped here (the renderer clamps).

## 7. Special classes

### 7.1 Bleeding

After the generic update (§5.2), the bleeding instance adds to the character's
**bloodloss** (`character-health.md` §8):
`bloodloss += s × (1 − R_bl) / 60 × dt`, where `R_bl` is the resistance to the bloodloss
prefab for the target limb's type. If the bleeding has a source, the bloodloss
affliction's source becomes it. **[client]** Blood particles (`character-health.md` §8.3).
The strength used is the one **after** this tick's decay, and the bloodloss is written
through its setter (clamped 0..100).

Example (human, R_bl = 0, dt = 1/60, no stats): bleeding 30 → after the generic update
29.998333 → bloodloss += 29.998333 / 60 / 60 = 0.0083329 (0.5 per second at 30). With a
bloodloss resistance of 0.5 on that limb: 0.0041664. Bleeding 100 adds 1.667/s; at
`bleedingreduction` 0 and no treatment it takes 1000 s to decay to 0.

Bleeding is not added to characters that do not bleed (`character-health.md` §5.2).

### 7.2 Husk infection

State: an infection stage (Initial, Dormant, Transition, Active, Final), the highest
strength reached, a "stun on activation" flag, the attached appendage limbs, whether it
listens to the character's death.

**Strength setter override** (used by attacks, status effects, network, saves — not by
the per-tick change): the new value is clamped to `[0, cap]` with
`cap = max(current, current > active ? active + 1 : dormant − 1)`. So external sources can
raise the infection only to `dormant − 1` (49 in vanilla) or, once above the active
threshold, to `active + 1` (76); higher strengths come only from the per-tick
`strengthchange`. Setting it from > 0 to ≤ 0 deactivates the husk (below) and resets the
highest strength. The flag "stun on activation" becomes true if no game session exists or
it is running. Marks the effect for reselection. (The duration reset of §5.1.1 does not
happen for husk.)

**Update** (after the generic update; skipped if the prefab is not a husk prefab):
1. highest = max(highest, s). Remember the character. Messages (below).
2. Subscribe to the character's death once.
3. By strength:
   - `s < dormant`: deactivate; if `s > min(1, dormant)` → stage Dormant (the stage is
     otherwise left unchanged).
   - `dormant ≤ s < active`: deactivate; speech impediment 30 (if the prefab causes it);
     stage Transition.
   - `active ≤ s < transition`: if the stage was not Active and the stun flag is set →
     stun `Range(2, 3)` (unsynced; `Character.SetStun`, `character-health.md` §10);
     speech impediment 100; stage Active; activate.
   - `s ≥ transition`: stage Final; activate; final damage (below); stun 5.
4. **Activate**: if not attached and the species uses a husk appendage → attach it (the
   appendage file from the husked species' `<HuskAppendage affliction="<id>" path=…>`;
   ragdoll details belong to the ragdoll spec); if the prefab's `needsair` is false →
   the character no longer needs air; speech impediment 100.
5. **Deactivate**: only if the character exists and is not removed. If this prefab
   removed the need for air and no **other** husk affliction with `needsair=false` is
   present → restore "needs air" from the character file's main element. Remove the
   appendage limbs.
6. **Final damage**: every 0.1 s (a cooldown timer; the first call deals damage):
   `n` = number of limbs that collide and are neither severed nor hidden; for each such
   limb in order: `r = Value()` (unsynced); if `r = 0` skip; `dmg = r / n × 2`; deal
   `internaldamage` of strength `dmg` to that limb with impulse
   `Vector(dmg × limb mass × 5)` (unsynced), no stun, no sound, no damage overlay, no
   vitality recalculation, last damage source cleared; afterwards recalculate vitality
   once (which may kill). Each hit is an ordinary limb hit (`character-health.md` §5.5:
   one more unsynced probability draw, the limb's and armour's matching modifiers — none
   for `internaldamage` in vanilla — then the 100/M admission scaling).
   Timing: the cooldown is set to 0.1 and then lowered by dt on each following call while
   it is > 0; with dt = 1/60 in f32 it needs 7 decrements to reach ≤ 0, so damage lands
   on every **8th** tick (0.1333 s), not every 6th. Expected strength per hit = n × E[r]
   × 2/n = 1 in total, so a human in the final stage takes about 7.5 HP/s on average
   (before the head/arm/leg `damage` vitality multipliers), plus stun 5 every tick.

Messages: if `sendmessages` and the stage changed since the last message and
`highest ≤ s` (not decreasing): Dormant (only once `s ≥ dormant/2`, and only if the
campaign setting "show husk warning" is on or there is no campaign) → HUD text
`HuskDormant` for the controlled player, or a bot line `dialoghuskdormant` after a delay
`Range(0.5, 5)` (unsynced); Transition (if speech impediment) → `HuskCantSpeak` /
`dialoghuskcantspeak`; Active → **[client]** `HuskActivate` with the attack key, if the
species uses an appendage.

**On death** (not on multiplayer clients): if `s < transformthresholdondeath`, or the
character is removed, or any affliction's active effect lists this identifier in
`blocktransformation` → unsubscribe, nothing. Otherwise, on the next coroutine step:
- abort if the character is already queued for removal, or if any severed joint could not
  be severed on a living character (beheaded, torn apart);
- disable the character, queue it for removal, unsubscribe;
- species = the character's `huskedspecies`, or `<species><huskedspeciesname>` (e.g.
  `human` + `husk`); prefab missing → error, abort;
- copy the character info (if any), tint the head skin toward the body tint;
- create the husk character at the same world position with an 8-character random seed
  (`Int(62)` per character from the **unsynced** stream), with AI; copy the
  "ignored by enemy AI" flag, team none, play-dead permission;
- sever the same joints (matched by both limb types), without effects;
- if `controlhusk`: the owning client (server) or the local player (client) controls the
  husk;
- move husk limbs to the matching limbs' positions, rotations and velocities (limbs of type
  None to the character's position);
- if `transferbuffs`: re-apply every buff at its strength to the matching limb;
- move inventory items slot by slot (as far as both capacities allow);
- stun the husk 5 s; wait 5 s; **[client]** play its idle sound.

Species name helpers: husked = `huskedspecies` or species + suffix; non-husked =
`nonhuskedspecies` or species with the suffix removed.

#### 7.2.1 Husk appendages

A husk species' file may hold several `<HuskAppendage>` elements: `affliction` (the husk
affliction it belongs to), `path` (a file with `<limb>` and `<joint>` elements as in a
ragdoll file, limb ids of its own, joints whose `limb1` may name a limb of the host), and
`onlyfromafflictions` (false).

- **At spawn**: a character that is a husk and uses the appendage gets every appendage of
  its own file that is not `onlyfromafflictions`, after its ragdoll is complete and before
  its AI looks for attacks (`character-params.md` §4.4 step 5). Vanilla Humanhusk shares the
  human ragdoll, which has no attack at all: its only attack sits on the first appendage
  limb.
- **By an infection** (step 4 above): the appendage of the husked species' file whose
  `affliction` is this one. No prefab, no such element or no file → an error, nothing
  attached. The file is read only then: a missing one is no load error (vanilla's Crawlerhusk names a
  `Huskappendage.xml` that the install does not have); Abyssal reads it at load and warns.
- **Attaching**: a character facing left turns right first. For each joint in file order
  whose `limb2` is a limb of the file: the host limb is found by the affliction's
  `<AttachLimb>` (`id`, else `name`, else `type`), else by the joint's `limb1`; severed limbs
  do not count; none → this joint is skipped. A limb of the file is created once, at the
  host limb's position and rotation, and appended to the character's limbs, so its id in the
  file shifts by (number of limbs before the first one − that limb's id); both ends of a
  joint shift with it. The mass of the character grows by the limb. Limbs and joints use the
  scales of the host's ragdoll.
- **Detaching**: the limbs of this appendage and every joint on them go; the ids of later
  limbs move down.
- A player with an attached appendage strikes with it: `character-health.md` has no part in
  that; see §7.2.2.

#### 7.2.2 Striking with a limb (player)

While the Attack key is held and the player is not attached to a machine: a cooldown of the
character (1 s, set when an attack has ended) must have run out. The point aimed at is the
cursor; the first character or wall on the line from the character to it (own limbs left
out; a wall of a submarine is looked for in its frame) becomes the target and the point.
Among the character's limbs with an attack that are neither severed nor cooling down, fit the
surroundings (`ai-enemy.md` §8.2.1), accept the target and pass their conditionals — attacks
with a root force only when there are no others — the one closest to the cursor strikes
(`ai-enemy.md` §9), with the distance to the nearest limb of a target character. Without a
target the attack runs into nothing. Human limbs have no attacks, so only an appendage (or a
gene) gives a human player one.

#### 7.2.3 What the crew does

The husk has no team, so everybody treats it as an enemy (`ai-human.md` §6.1 step 3: husks are
friendly only to somebody disguised as one). The dead crew member is gone from the crew like
any other casualty. A husk is an ordinary character of the enemy AI from the moment its 5 s
stun ends.

### 7.3 Psychosis

Shared behaviour = generic. **[client]**, only while the afflicted character is the
controlled one, five sub-updates run per tick in this order: floods, sounds, fires,
invisible characters, fake broken items. All draws use the unsynced generator (§11).
"Interval" values lerp from the long value at strength 0 to the short value at 100 by
`s/100` (unclamped; strength never exceeds 100). Each instance keeps its own timers,
created at 0.

1. **Floods** (interval 240 → 60 s).
   - While a flood is running (duration > 0): duration −= dt; flood state += dt; every
     hull's drawn water surface is set to `floor + 15 × state/10` px, where the lerp is
     **not clamped** but the hull clamps the drawn surface to [floor, ceiling]; every fake
     fire in every hull is extinguished by 50 × dt. Nothing else runs this tick in this
     sub-update.
   - Otherwise, while the flood timer is below the interval: the current flood type is
     cleared and the timer += dt.
   - Otherwise: draw `Range(0, 100) < s`; on success draw a second `Range(0, 1)` (both
     outcomes give a **minor** flood — the "hide flooding" and "major" variants are dead
     in 1.15.40.0, so the second draw only consumes a value) and set the duration to
     `Range(20, 100)` s. The timer resets to 0 whether or not a flood started.
   - The flood state is **never reset**: the first flood rises 1.5 px/s, so after its
     20–100 s it stands 30–150 px above the floor (unless the ceiling is lower), and each
     later flood starts from that accumulated height and keeps rising. Reproduce this.
   - The hull's own client update pulls the drawn surface back toward the real water
     level each frame (`hull-water.md`), and the psychosis update overrides it while the
     flood runs; when the flood ends, the surface relaxes back by itself.
   - While the flood type is minor, the ambient flow sound slot 0 (the quietest flow
     sound) is forced to at least full target volume on both channels (audio hook).
2. **Sounds** (interval 240 → 60 s). While the sound timer is below the interval it
   grows by dt; otherwise: play the blunt structure damage sound with damage
   `Range(10, 1000)` at the character's world position + `Vector(500)`; camera shake =
   `lerp(0.1, 1, s/100) × 10`; camera angular velocity = `Range(−i, i)` with
   `i = lerp(0.1, 1, s/100)`; timer = 0. The first sound comes one full interval after
   the affliction appears.
3. **Fake fires** (interval 240 → 30 s, at most 10 alive per instance). The timer always
   grows by dt (also while the cap is reached). Removed fakes are dropped from the list
   first. When below the cap, the character is in a submarine and the timer exceeds the
   interval: pick a random hull of the character's submarine (unsynced); if one exists,
   spawn a dummy fire there (max size 500×500, x uniform across the hull's world rect,
   y = hull centre + 1, harms neither items nor characters, no spread to other hulls,
   flagged "caused by psychosis") and reset the timer. With no such hull the timer is
   not reset.
   - Fake fires are updated with the hull's fake fire list; every hull removes its
     psychosis fakes as soon as the controlled character has no psychosis (strength ≤ 0
     or no controlled character). Fake fires are client-only and never networked.
4. **Invisible characters** (every 30 s; the first check runs on the first tick). For
   each living character other than the controlled one whose world position is inside
   the camera's world view: with `Range(0, 500) < s` its invisible timer = 60 s.
   - An invisible character draws only severed limbs, no name/health bar, no blood
     particles, no light occlusion, and no character can interact with it (the interaction
     check refuses it; on the client only, since the timer is client-side). Its timer
     counts down each tick and is capped at 1 s whenever there is no controlled character,
     it is the controlled character, or the controlled character has no psychosis
     (strength ≤ 0).
5. **Fake broken items** (every 30 s; first check on the first tick). For each repairable
   item: with `Range(0, 1000) < s` its fake-broken timer = 60 s. While the timer is > 0
   and the item is not hidden, the item displays condition 0 (repair UI, condition bars,
   damage particle emitters); the timer is cleared at once if the controlled character
   has no psychosis.

None of this changes the simulation; Abyssal implements it in the client view layer,
reading the affliction's strength from the snapshot.

### 7.4 Space herpes

After the generic update; **not on multiplayer clients**. Timers start at 60 s (invert
cooldown, stun cooldown); invert duration and toggle timers at 0.
- invert cooldown −= dt; when ≤ 0: cooldown = `(180 − s) × Range(0.7, 1.3)`,
  invert duration = `lerp(10, 60, s/100) × Range(0.7, 1.3)`;
- otherwise while the invert duration > 0: toggle timer −= dt; when ≤ 0: toggle = 5 s and
  with `Range(0, 1) < 0.5` reduce `invertcontrols` by 100 on all limbs, else apply a new
  `invertcontrols` of strength 5 (whole body); then invert duration −= dt;
- if `s > 50`: stun cooldown −= dt; when ≤ 0: cooldown = `(180 − s) × Range(0.7, 1.3)`,
  stun `lerp(3, 10, s/100) × Range(0.7, 1.3)` s.

All draws unsynced. These timers are per instance and not saved or sent.

### 7.5 Buff duration increase

After the generic update:
- `s ≤ 0`: every other buff whose diminish source is this instance gets (1, none);
- otherwise: `m = 1 / max(lerp(minbuffmultiplier, maxbuffmultiplier, factor), 0.001)` (1
  if below activation or no effect); every other buff gets (m, this) unless its current
  value is smaller than `m` and its source is not this instance (no source counts as "not
  this"; the strongest slowdown wins, and a buff that already holds a stronger slowdown
  from another instance keeps it). A buff's negative strength change is multiplied by its
  diminish value (§5.2 step 4).

Vanilla `durationincrease` (one effect, 0–600, `strengthchange` −1) has
`minbuffmultiplier` 1 and `maxbuffmultiplier` 2.0. No talent or other content sets these
attributes; the only vanilla source of the affliction is a medical item that adds 300
per use (`disabledeltatime`). Talent stats (`BuffDurationMultiplier`) act on the buffs'
own strength change instead (§5.2), independently of this class.

Example: one use on a character with max vitality 100 → strength 300 (admission
scales by 100/M, `character-health.md` §5.3). Factor = 300/600 = 0.5 → multiplier
lerp(1, 2, 0.5) = 1.5 → `m` = 0.667: every other buff now loses strength at 2/3 of its
normal rate. The slowdown fades with the strength (100 s later: 200, factor 0.333,
m = 0.75); in general `m(t) = 600 / (900 − t)`. A buff of strength 60 with
`strengthchange` −1 applied at the same moment therefore lasts T with
`∫₀ᵀ 600/(900 − t) dt = 60` → T = 900 × (1 − e^−0.1) ≈ 85.6 s instead of 60 s. After 300 s
the strength reaches 0 and every buff whose diminish source is this instance is reset to
(1, none).

## 8. Treatments

- Items declare `<SuitableTreatment identifier="<affliction id or type>" suitability="x">`
  (`type` accepted as the attribute name too; legacy `name` → error).
- After loading, each affliction prefab builds a map item → suitability, where the
  suitability is the item's value for the prefab's identifier **plus** its value for the
  prefab's type, keeping non-zero entries. "Has treatments" = any positive entry.
- For one item, the treatment suitability of an affliction is the **maximum** of the
  item's values for the identifier and for the type (used by item use; note the
  asymmetry with the map above).
- Suggested treatments for a character (AI and HUD; `character-health.md` §15.3) combine
  these per affliction.

## 9. CPR settings

`<CPRSettings>` (one active prefab; later packages override by file):

| Attribute | Default | Clamp |
|---|---|---|
| `revivechanceperskill` | 0.01 | ≥ 0 |
| `revivechanceexponent` | 2 | ≥ 0 |
| `revivechancemin` | 0.05 | 0..1 |
| `revivechancemax` | 0.9 | min..1 |
| `stabilizationperskill` | 0.01 | ≥ 0 |
| `stabilizationmin` | 0.05 | ≥ 0 |
| `stabilizationmax` | 2 | ≥ min |
| `damageskillthreshold` | 40 | 0..100 |
| `damageskillmultiplier` | 0.1 | 0..100 |
| `insufficientskillaffliction` | "" | missing id → `internaldamage` |

Used by CPR (`character-health.md` §11.3).

## 10. Afflictions inside attacks and status effects (templates)

- **Attacks**: each `<Affliction identifier=…>` child creates a template instance with
  strength 0, then its serialisable properties are read (`strength`, `probability`,
  `dividebylimbcount` default true, `multiplybymaxvitality` default false; legacy
  `amount` is used when `strength` is absent). Reading goes through the strength
  setter, so the strength is clamped to max strength but the non-clamped value keeps
  the written number. An unknown identifier → error, child skipped. Legacy attack
  attributes `damage`, `bluntdamage`, `burndamage`, `bleedingdamage` → error.
- **Status effects**: `<Affliction identifier=… amount|strength=…>` (default 1, **not
  clamped**), `probability` (1), `multiplybymaxvitality` (false), `dividebylimbcount`
  (false), `penetration` (0). Legacy `name` → error. `<ReduceAffliction>` belongs to
  the status-effect spec.

What happens to a template when it hits a character: `character-health.md` §5.

## 11. Randomness summary

All affliction randomness uses the **unsynced** stream (`random.md` §3.1): periodic timers
at creation and re-roll, convulsions, husk stun and final damage, husk bot-line delays,
husk species seed, space herpes, psychosis (client). Every instance creation draws one
value per periodic effect — including copies made for attack results and merged health
views (`character-health.md` §5.5, §11.1) — so the number of unsynced draws depends on how
often afflictions are copied. Nothing here needs bit-exact reproduction across machines;
the server's health messages correct clients.

## 12. Edge cases and errors

- Unknown element name → generic class (no error). Unknown child → warning.
- `indicatorlimb` is parsed case-sensitively: `torso` (lower case) is an error in the
  original. Abyssal reports the same error (it refuses the package like the original).
- Effects with an empty range (`min = max`) never give vitality loss; vanilla
  `disguised` (100–100) is such an effect and also never becomes active by §3.2 rule 1
  (only by rule 2 above 100, impossible with max strength 100): it has no effect at all.
- `strengthchange` on an effect that starts at 0 does nothing at strength 0 (no active
  effect): afflictions never grow from 0 by themselves.
- Negative resistances (`acidreaction` up to −1, `drunkweakness` up to −5) amplify; sums
  above 1 (`paralysisresistance` up to 3) reverse: applying the resisted affliction then
  lowers it (`character-health.md` §5.3).
- A periodic effect written with `interval` ignores `minstrength`/`maxstrength`.
- Strength NaN/∞ is ignored by both setters.

## 13. Test plan

Unit tests (hand-written fixtures):
1. Class selection: `<Bleeding>`, `<AfflictionHusk>`, `<buffdurationincrease>`,
   `<InternalDamage>` → bleeding, husk, buff duration, generic.
2. Defaults: a bare `<Affliction identifier="a"/>` → max 100, activation 0, show icon
   0.05, treatment 10, `affectedbyattackmultipliers` true; with `isbuff="true"` → false
   and not clinic-healable; stun identifier with activation 5 → 0.
3. Effect selection table: effects 0–20, 20–40, 40–60: s = 0 → none; 0.01 → first;
   20 → first; 20.001 → second; 70 → third (above all); overlapping ranges → first.
4. Vitality decrease: internaldamage s = 30, M = 100 → 30; M = 150 → 45 (before the
   100/M scaling of application); burn s = 45, M = 100 → 45; bleeding s = 30 → 3.
5. Strength change: bleeding 20 → after 1 s at dt 1/60 → 19.9; with
   `DebuffDurationMultiplier` 1 → 19.95; huskinfection 10 with resistance 0.5 →
   10.15 after 1 s.
6. Periodic: interval form ignores min/max strength; `mininterval="0.05"` → 0.1.
7. Husk setter cap: s = 0 set to 80 → 49; s = 77 set to 90 → 77 (cap max(77, 76));
   per-tick growth past 50 and 75 changes stages Dormant → Transition → Active.
8. Uint identifier: compute for `bleeding`, `internaldamage`, `oxygenlow` and compare
   with values logged by the original (probe below); collision handling with two
   synthetic identifiers forced to collide (mock hash).
9. Status effect hook: an effect status effect with `type="Always"` runs with delta time
   1.0 when the character applies Always effects.
10. Buff duration (§7.5): `durationincrease` 300 with max multiplier 2 and another buff
    of 60 (`strengthchange` −1) → the other buff reaches 0 after ≈ 85.6 s (±1 tick);
    with the slowdown removed (strength 0) its diminish value returns to (1, none).
11. Psychosis floods (§7.3, client view tests with a mocked unsynced generator): two
    consecutive minor floods of 20 s each → the value the psychosis update writes is
    30 px above the floor at the end of the first and 60 px at the end of the second
    (state not reset), clamped to the hull ceiling; a failed `Range(0, 100) < s` draw
    still resets the flood timer.

Parity (need the install, `#[ignore]`):
12. Load every vanilla affliction file; compare prefab count (79 + 23 + 64 + 5), classes,
    and the table of §2.4.
13. Probe (needs a .NET runtime and the original assemblies): dump uint identifiers of all
    vanilla afflictions; dump active effect and vitality decrease for strengths
    0, 0.5, 1, 10, 20, 50, 199, 200 of every prefab with M = 100 and 250.

## Open questions / UNVERIFIED

None open. Everything above was derived from the reference source and the install's
data; the probes of §13 (tests 12–13) confirm it against the shipped build.


## Ledger notes (to apply)

Ledger `ledger/characters.toml` (and `contentmanagement` for the file loader), status
`studying`, `source = "reference"`:

- `S/Characters/Health/Afflictions/AfflictionPrefab.cs` — "Prefab attributes and
  defaults, effects, descriptions, periodic effects, active effect selection, CPR settings,
  husk prefab, treatment suitabilities. (spec: docs/specs/afflictions.md §2–§4, §8, §9)"
- `S/Characters/Health/Afflictions/Affliction.cs` — "Instance state, strength setters,
  vitality decrease, per-tick update (periodic, strength change, convulse), getters,
  status effect hooks. (spec: docs/specs/afflictions.md §3.4, §5)"
- `S/Characters/Health/Afflictions/AfflictionBleeding.cs` — "Bleeding adds strength/60 per
  second to bloodloss. (spec: docs/specs/afflictions.md §7.1)"
- `S/Characters/Health/Afflictions/AfflictionHusk.cs` — "Husk stages, setter cap, final
  damage, appendage hooks, transformation on death. (spec: docs/specs/afflictions.md §7.2)"
- `S/Characters/Health/Afflictions/AfflictionPsychosis.cs` — "Generic plus client hook.
  (spec: docs/specs/afflictions.md §7.3)"
- `C/Characters/Health/AfflictionPsychosis.cs` — "Client hallucinations: sounds, floods,
  fires, invisible characters, fake broken items. (spec: docs/specs/afflictions.md §7.3)"
- `S/Characters/Health/Afflictions/AfflictionSpaceHerpes.cs` — "Server-side inverted
  controls and stuns by timers. (spec: docs/specs/afflictions.md §7.4)"
- `S/Characters/Health/Buffs/BuffDurationIncrease.cs` — "Buff decay slowdown through the
  diminish multiplier. (spec: docs/specs/afflictions.md §7.5)"
- `S/ContentManagement/ContentFile/AfflictionsFile.cs` — "Element dispatch, class by element
  name, duplicates and overrides. (spec: docs/specs/afflictions.md §1)"
- `S/Prefabs/PrefabCollection.cs` — "(partial) uint identifier from MD5 fold, collision
  increment, override keeps the key. (spec: docs/specs/afflictions.md §1.3)"

## Implementation status (Abyssal)

Implemented from this spec only (no reference source read):

- `crates/abyssal-content/src/afflictions/`: the registry (`AfflictionPrefabs`,
  `build_from_reports`): §1 element dispatch (`<Afflictions>`, `<Override>`,
  `<CPRSettings>`, `<DamageOverlay>`), class by element name (§1.1), duplicates as
  errors, overrides replacing in place and keeping the network id, the §1.3 uint id
  (MD5 fold, collision increment with a warning), every §2 attribute with its default
  and load-time check, husk parameters (§2.3), descriptions (§2.5), the §2.6 required
  identifiers (a missing one is a content error of package 0), effects (§3.1, status
  effects stored as raw elements), effect selection and factor (§3.2–§3.3), vitality
  decrease (§3.4), periodic effects (§4), treatments (§8: item `<SuitableTreatment>`
  read from `Item` files, identifier + type sum, item-use maximum), CPR settings (§9).
  The husk ragdoll step (`character-params.md` §4.4) now reads its husk afflictions
  from this registry (`HuskAffliction::from_registry`); `CharacterPrefabs::afflictions`
  carries the registry to the simulation.
- `crates/abyssal-sim/src/sim/characters/health/instance.rs`, `tick.rs`: instances
  (§5.1: unclamped creation, property setter with duration reset, `SetStrength`,
  cached active effect reselected with the `NearlyEqual` tolerance in the tick),
  per-tick update (§5.2: periodic timers drawn from the unsynced stream, strength
  change with diminish and buff/debuff duration stats, resistance for positive
  changes, convulsion impulses), getters (§5.3), bleeding (§7.1), husk stages, setter
  cap, needs-air switching, final damage and the on-death transformation check
  (§7.2), space herpes (§7.4), buff duration increase (§7.5).

Husks (§7.2–§7.2.3, 2026-12-22): appendages in `sim/characters/limbs.rs`, the transformation
in `sim/husks.rs`, messages in `view/hud.rs` and `sim/effects/triggers.rs`, the player's strikes
in `sim/ai/enemy/player.rs`. Psychosis (§7.3): `sim/psychosis.rs`, called by the view for the
controlled character; the view shows what it says.

A transformed husk keeps the "ignored by enemy AI" flag of the dead one (2026-12-22).

Not yet: karma (flag only), achievements.

Assumptions and gaps:

- Stat types and ability flags are stored as lower-cased names; without the
  original's enum lists an unknown name cannot be reported as invalid (only a
  missing/`None` one is), and integer values are kept as their digits.
- `<CPRSettings>`: the last one in load order wins.
- Treatments of item variants are not inherited from the parent item yet.
- The amputable-limb preference of the target limb (`character-health.md` §7.2
  step 4.2) is not modelled: the last visible, non-severed limb of the limb health
  is used, else the main limb.

Tests: `afflictions/tests.rs` (§13 tests 1–8, 10 parts: classes, defaults,
`indicatorlimb`, selection table, vitality examples, periodic forms, errors,
overrides, uint collisions via a birthday search, treatments, CPR clamps,
descriptions); `health/tests.rs` (strength change, husk cap and stages, buff duration
example 85.6 s and reset); install: `cargo test -p abyssal-content --test
real_install afflictions -- --ignored` (170 prefabs = 79 + 23 + 64 + 5 elements
minus the Home & Harbor `nausea` override, zero errors, §2.4 table values).
Not done: §13 test 13 (probe of uint ids and decreases against the original).

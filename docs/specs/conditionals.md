# Property conditionals (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the original's
`<Conditional>` rules: how a conditional element becomes a list of single comparisons, the
comparison operators and value types, the condition kinds (property or affliction, skill,
tags, status tags, entity and limb type, species, world hostility, level difficulty, …), the
target modifiers (container, grandparent, contained item, component, self), and how each
user of conditionals combines them and picks the target. How a status effect evaluates its
conditionals against its target list is in `status-effects.md` §5.7; this spec owns what one
conditional says about one target.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§12 says how).

Related: `status-effects.md` (§5.7 evaluation for effects, §6.2–§6.3 property tables and
reads, §8–§9 duration and delay lists read by `HasStatusTag`), `character-health.md`
(affliction collection, skill levels), `afflictions.md` (identifiers, types),
`content-packages.md` (file-level conditions reuse the operator words, §3), `xml-reading.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/StatusEffects/PropertyConditional.cs` (element parsing, operator words, condition kinds,
  matching, number and value comparison, `CheckConditionals`, `LoadConditionals`)
- `S/StatusEffects/StatusEffect.cs` (effect-level combination; `status-effects.md` §5.7)
- `S/Items/Item.cs` (`ConditionalMatches`: container, grandparent, component comparison;
  component `IsActive` conditionals in the item update; `HasTag`; `ContainedItems`)
- `S/Items/Components/ItemComponent.cs` (`<IsActive>` elements,
  `isactiveconditionalcomparison`)
- `S/Items/Components/Wearable.cs` (wearable sprite conditionals)
- `S/Events/EventActions/CheckConditionalAction.cs`, `CheckItemAction.cs`,
  `CountTargetsAction.cs` (event users)
- `S/Characters/Attack.cs`, `S/Characters/AI/EnemyAIController.cs`,
  `S/Characters/Character.cs`, `S/Items/Components/Holdable/MeleeWeapon.cs` (`TargetSelf`)
- `S/Characters/Params/CharacterParams.cs` (target params conditionals, tags, group compare)
- `S/Characters/Talents/Abilities/AbilityConditionals/AbilityConditionData/AbilityConditionCharacter.cs`
- `S/Items/Components/TriggerComponent.cs`, `S/Map/Levels/LevelObjects/LevelTrigger.cs`
  (`LoadConditionals`)
- `S/Sprite/ConditionalSprite.cs`, `C/Sprite/DecorativeSprite.cs`, `C/Map/Lights/LightSource.cs`,
  `C/Characters/Limb.cs`, `C/Map/Structure.cs` (visual users)
- `S/Traitors/TraitorEventPrefab.cs`, `S/Events/EventActions/CheckDataAction.cs`,
  `S/ContentManagement/ContentPackage/ContentPackage.cs` (users of the operator words only)
- `S/Characters/Health/CharacterHealth.cs` (`GetAffliction`), `S/Characters/Character.cs`
  (`GetSkillLevel`), `S/Enums.cs` (`WorldHostilityOption`)
- `Libraries/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (`NearlyEqual`),
  `Utils/Identifier.cs`, `Extensions/StringExtensions.cs` (`IsTrueString`)
- `Barotrauma/BarotraumaTest/PropertyConditionalTests.cs` (operator parsing tests; read for
  the expected behaviour only)

Install data: 1 015 `<Conditional>` children of status effects (survey script over
`Content/`), plus `<IsActive>` elements of components, wearable sprites, attacks, AI target
params, events.

---

## 1. Users and how they combine

| User | Element(s) | Combination | Target(s) |
|---|---|---|---|
| status effect | `<Conditional>` children (several elements concatenate) | effect `comparison` / `conditionalcomparison`, default **Or**, short-circuit (`status-effects.md` §5.7) | the effect's target list, with container handling per `status-effects.md` §5.7 |
| item component active state | `<IsActive>`, `<IsActiveConditional>`, `<ActiveConditional>` children of a component | component attribute `isactiveconditionalcomparison`, default **And** | the item via §7 (item matching) |
| wearable sprite | `<Conditional>` / `<IsActiveConditional>` children of a wearable sprite | **And** (all) | the wearable's item via §7 |
| item event checks (`CheckItemAction`) | `<Conditional>` | **And** | each candidate item via §7 |
| `CheckConditionalAction` (events) | the action's own attributes (minus the action's settings) or `<Conditional>` children | action `logicaloperator`, default **Or** | each event target; items via §7 with a component pre-check (§8.2) |
| `CountTargetsAction` | `<Conditional>` | **Or** (a target counts if any conditional matches) | each target directly (§4) |
| attacks (AI attack choice, melee hit validity) | `<Conditional>` in `<Attack>` | **And**; `targetself` conditionals tested on the attacker, others on the target | §8.3 |
| enemy AI target params | `<Conditional>` in `<Target>` params | **And**, `targetself` split as attacks | target via §8.2 rules; self directly |
| talent character conditions | `<Conditional>` in `AbilityConditionCharacter` | **And** (all) | the ability's character target (talent spec) |
| trigger component, level trigger | `<Conditional>` children, element attribute `comparison`, default **And** | `CheckConditionals` (§6) | each triggerer |
| conditional sprites, light sources | `<Conditional>` children, element `comparison`, default **And** | `CheckConditionals` (§6) | the owning entity (client visuals) |
| decorative sprites | `<Conditional>`/`<IsActiveConditional>` and `<AnimationConditional>` | **And** | item: §7; structure: directly, component conditionals always fail; limb: the limb (client visuals) |
| traitor events, event data checks, file conditions | — | — | reuse only the operator words (§3) and float comparison (§5.1) |

Trigger component quirk (derived): with **And**, the trigger is deactivated if any triggerer
fails the conditionals (combined with And); with **Or**, it is deactivated only if **no**
triggerer fails them (combined with Or) — i.e. it stays active as soon as one triggerer fails.
Reproduce as written; owned by the trigger component spec.

A `<Conditional>` placed directly under a component element other than a wearable (e.g. the
heavy machine gun's `<Holdable><Conditional recoilstabilized="lte 0"/>`) is **not read**:
only the wearable loader reads `conditional` children of a component; the generic component
loader tries to load the element as a component type named `Conditional`, finds none and drops
it without a message. So the machine gun's `Always` speed multiplier 0.75 applies to its
holder unconditionally.

---

## 2. Element format

### 2.1 Settings attributes (not comparisons)

| Attribute | Default | Meaning |
|---|---|---|
| `targetitemcomponent` | empty | compare against the item's component(s) with this **element name** (case-sensitive string, §7, `status-effects.md` §5.7) |
| `targetself` | false | attacks / AI target params: test the attacker (§8.3) |
| `targetcontainer` | false | test the container of the target (§7, `status-effects.md` §5.7) |
| `targetgrandparent` | false | with `targetcontainer`: the container's container / owner |
| `targetcontaineditem` | false | test the items contained in the target (§4.10) |
| `skillrequirement` | false | every comparison of this element is a skill check (§4.5) |
| `targetslot` | — | ignored by conditionals (consumed so it is not a comparison) |
| `itemcomponentcomparison` | Or | how several matching components combine (§7); **also** becomes a comparison (§2.2) |

### 2.2 Comparisons

Every other attribute of the element becomes **one comparison**, in attribute order:
- **name** = the attribute name (identifier, case-insensitive);
- **kind** = `SkillRequirement` if the element has `skillrequirement="true"`; else the kind
  whose name equals the attribute name ignoring case (`Name`, `SpeciesName`, `SpeciesGroup`,
  `HasTag`, `HasStatusTag`, `HasSpecifierTag`, `EntityType`, `LimbType`, `WorldHostility`,
  `LevelDifficulty`, and also `PropertyValueOrAffliction`); else `PropertyValueOrAffliction`;
- **operator and value** from the attribute's text (§3); an empty or white-space value after
  the operator → error, the comparison is skipped;
- derived values: the **tag list** = the value split on `,` into identifiers (no trimming:
  `"a, b"` gives `a` and ` b`); the **number** = the value parsed as an invariant float
  (`Float` style: white space, sign, decimal point, exponent; no thousands separators), or
  none; for WorldHostility the value parsed as the hostility enum ignoring case (Low, Medium,
  High, Hellish = 0..3; .NET 8 enum parsing: leading white space is skipped, a value starting
  with a digit or sign is read as an integer — any integer, also undefined ones such as `7`,
  which then compares above Hellish — and a comma list of names gives the OR of their values;
  failure → Low).

Unknown attribute names are not errors: they become property comparisons on a property that
usually does not exist (§4.2). Vanilla has such cases: `targetitemcomponentname` (7 uses, a
misspelling of `targetitemcomponent`) and `target="This"` inside a conditional (3 uses). They
evaluate to "false" (unless the operator is NotEquals), which is harmless only under an Or
combination where another comparison decides.

### 2.3 Vanilla usage (status-effect conditionals, survey)

Attribute counts: `targetcontainer` 147, `entitytype` 124, `isdead` 99, `condition` 95,
`hastag` 91, `targetgrandparent` 67, `targetitemcomponent` 56, `inwater` 51, `speciesname` 48,
`needsair` 46, `decreasedoxygenconsumption` 43, `healthpercentage` 40, `ishuman` 39,
`voltage` 27, `hasstatustag` 23, `huskinfection` 22, `isactive` 17, `snapped` 15, `mass` 14,
`stun` 14, `incrementalstun` 11, `health` 11, … (§11 lists all with owners).
Operators: none (Equals) 725, `eq` 185, `lt` 128, `gt` 96, `lte` 83, `gte` 35, `neq` 34,
`!` 7, `!eq` 5, `!equals` 5.

---

## 3. Operator words

The attribute text is split at its **first space**. If the part before it (lower-cased) is an
operator word, the operator is taken and the value is the rest after that single space;
otherwise the operator is Equals and the value is the **whole** text (including the space).
Text without a space → Equals, value = text.

| Words | Operator |
|---|---|
| `e`, `eq`, `equals` | Equals |
| `ne`, `neq`, `notequals`, `!`, `!e`, `!eq`, `!equals` | NotEquals |
| `gt`, `greaterthan` | GreaterThan |
| `lt`, `lessthan` | LessThan |
| `gte`, `gteq`, `greaterthanequals` | GreaterThanEquals |
| `lte`, `lteq`, `lessthanequals` | LessThanEquals |

Examples: `"gt 0"` → (>, `0`); `"eq Structure"` → (=, `Structure`); `"Team1"` → (=,
`Team1`); `"! acidcooldown"` → (≠, `acidcooldown`); `"gt  5"` → (>, ` 5`, number 5);
`"foo bar"` → (=, `foo bar`); `"GT 1"` → (>, `1`).

---

## 4. One comparison against one target

Let `T` be the target (may be none). `C` = the character behind it: `T` itself if it is a
character, the limb's character if `T` is a limb, else none. "NE" below means "the result is
true iff the operator is NotEquals" (the neutral answer when nothing can be compared).

### 4.1 With `targetcontaineditem`

The comparison is true iff **any** item contained in `T` matches it directly (§4.2–§4.9):
an item → the items in its own inventories (direct contents; all containers); an item
component → its item's contents; a character with an inventory → every item in it; anything
else → no items. No items → **false** (also for NotEquals).

### 4.2 PropertyValueOrAffliction

1. If an affliction prefab with identifier = name exists (checked at evaluation time, so mods
   adding afflictions change the meaning of property names):
   - if `C` exists (with health): strength = the strength of the **first** affliction with that
     identifier in `C`'s affliction collection (whole-body and limb afflictions, in the
     collection's order: insertion order with freed slots reused most-recent-first,
     `character-health.md` §3), or 0 if none — not the sum or the maximum over limbs;
     compare as a number (§5.1);
   - otherwise → NE. (The property tables are **not** consulted: an item has no "stun".)
2. Else if `T` has a property with that name (`status-effects.md` §6.2) → compare it (§5.2).
3. Else if `C` has it → compare `C`'s property (limb targets fall back to their character).
4. Else if `C`'s ragdoll/animation controller has it → compare that.
5. Else → NE.

Names that are both a property and an affliction identifier resolve to the affliction:
`stun` (vs `Character.Stun`), and the vanilla affliction identifiers used in conditionals:
`decreasedoxygenconsumption`, `huskinfection`, `stun`, `incrementalstun`, `amputation`, `emp`,
`recoilstabilized`, `bleeding`, `oxygenlow`, `inflamedlung`.

### 4.3 SkillRequirement

If `C` exists: skill level = `C`'s effective skill for the identifier = name (job skill, raised
by stat overrides, then multiplied by affliction skill multipliers — `character-health.md` /
talent spec), compared as a number. Else NE.

### 4.4 HasTag

- `C` exists → count the listed tags present in `C`'s **species** tags (character params
  tags);
- else `T` is an item → count the listed tags the item has (instance tags or prefab tags);
- else → NE.
Equals (and every non-NotEquals operator) → true iff **all** listed tags are present;
NotEquals → true iff **none** is present.

### 4.5 HasStatusTag

`T` none → NE. Otherwise for each listed tag: found if some duration entry whose stored target
list contains `T` (same object) belongs to an effect with that tag; else if some delayed
entry whose stored targets contain `T` does. Equals → true iff **all** tags are found;
NotEquals → true iff **at least one** is missing. (Note the asymmetry with HasTag's NotEquals.)

Only entries matter: effects without `duration` or `delay` are never "running". A delayed
effect counts while it waits. Because item entries store the item **and** its components,
both match.

### 4.6 HasSpecifierTag, Name, SpeciesName, SpeciesGroup, EntityType, LimbType

These are equality-only: compute `eq` as below; the result is `eq` for every operator except
NotEquals, which gives `not eq` (so `gt`/`lt` behave as Equals).

| Kind | `eq` |
|---|---|
| Name | `T` exists and its **display name string** equals the value exactly (case-sensitive). Item = its (localised) name; character = its info name, else species name; limb = limb params name; component = element name; hull = `Hull`; gap = `Gap`. Language-dependent for items. |
| HasSpecifierTag | `T` is a character with info, and every listed tag is in its head preset's tag set (gender, head index…) |
| SpeciesName | character (or limb's character): species name equals the value, ignoring case; else false |
| SpeciesGroup | character (or limb's character): both its group and the value are non-empty and equal ignoring case; else false |
| EntityType | value lower-cased: `character` → `T` is a character; `limb` → a limb; `item` → an item (not a component); `structure` → a structure; `null` → `T` is none; other → false |
| LimbType | `T` is a limb and the value parses (ignoring case) as a limb type equal to its type |

### 4.7 WorldHostility

Only in a campaign: compare the campaign's world hostility setting with the parsed value using
the enum order Low < Medium < High < Hellish and the operator (Equals for unknown operators).
No campaign → **false** (for every operator).

### 4.8 LevelDifficulty

A level is loaded → compare its difficulty as a number (§5.1). No level → **false**.

### 4.9 Contained items

See §4.1.

---

## 5. Value comparison

### 5.1 Numbers

No parsed number → NE. Otherwise with the operator:
- Equals → `NearlyEqual(actual, value)`; NotEquals → its negation;
- `>`, `>=`, `<`, `<=` → plain float comparison;
- `NearlyEqual(a, b)` (ε = 1e-4): true if `a == b` (also equal infinities); else if either is
  0 → `|a − b| < ε`; else if `|a| + |b| < ε` → true; else `|a − b| / (|a| + |b|) < ε` (relative).
  So `condition="0.0"` matches only conditions within 1e-4 of 0; `charge="0"` the same; a value
  of 50 matches 49.995..50.005.
- NaN compares false for ordering operators; `NearlyEqual(NaN, x)` is false.

### 5.2 Properties

By the property's type:
- float or int → read as a float (`status-effects.md` §6.3), compare as a number (§5.1);
- other types and operator Equals/NotEquals:
  - bool → `actual == (value is exactly "true" ignoring case, 4 characters, no trimming)`;
  - otherwise the property's value object: none → equal iff the value is `null` (ignoring
    case); else its **text form** compared with the value **exactly** (ordinal,
    case-sensitive). Text forms: string as is; identifier → its stored text (case as
    written in content); enums → member name (`Team1`, `Hiding`); the XNA-type library's
    formats: Vector2 `{X:<x> Y:<y>}`, Vector3 `{X:… Y:… Z:…}`, Vector4 `{X:… Y:… Z:… W:…}`,
    Point `{X:<x> Y:<y>}`, Rectangle `{X:… Y:… Width:… Height:…}`, Color
    `{R:<r> G:<g> B:<b> A:<a>}` (bytes); floats inside are written with the runtime's default
    float text (invariant culture, shortest round-trip, `signals.md` number text rules);
    objects without a custom text form → their full type name (e.g. an inventory reference).
- other types with an ordering operator → error logged ("couldn't compare"), **false**.

Integer-like types other than int (e.g. `ushort`, `byte`, `double`) are **not** numbers here:
they compare by text and reject ordering operators.

---

## 6. `CheckConditionals(target, list, operator)` (generic combination)

No list or an empty list → true. And → false at the first comparison that does not match the
target (§4), else true. Or → true at the first that matches, else false. The target is used
directly (no item/component expansion, no container handling).

---

## 7. Item matching (`Item.ConditionalMatches`)

Used by component active states, wearable sprites, item event checks, decorative sprites of
items, `CheckConditionalAction` for items.

1. If the comparison has `targetcontainer`: use the item's **container item** (the item whose
   inventory holds it; a character inventory does **not** count) — or with `targetgrandparent`
   the container's container item; none → **false** (regardless of the operator); then
   continue with step 2 on that item, without container handling.
2. No `targetitemcomponent` → match the item itself (§4).
3. With `targetitemcomponent`, over the item's components in order, those whose element name
   equals it exactly (case-sensitive):
   - `itemcomponentcomparison` Or → true iff any matches;
   - And → true iff at least one such component exists and all of them match.

Differences from the status-effect path (`status-effects.md` §5.7): there, the container is
the **inventory owner** (characters included), a missing container yields NE, and a
`targetgrandparent` owner may be a character; here only container items count and a missing
container is always false.

---

## 8. Other evaluation rules

### 8.1 Component active state

Each item update, for each updateable component that has active-state conditionals and whose
parent component (when it inherits the parent's active state) is active: the component's
active flag = combination (And default / Or) of item matching (§7) over its conditionals,
short-circuiting. This runs before the component's own update in the same tick, so the
component updates (and runs OnActive effects) according to the new flag. Components with such
conditionals are always in the item's update list.

Example (`reactor.xml`): `<LightComponent>` with `<IsActive targetitemcomponent="Reactor"
temperature="gt 2"/>` → the light is active iff the `Reactor` component's `Temperature` > 2.

### 8.2 `CheckConditionalAction.ConditionalMatches`

For an item target: if the comparison names a component and the item has no component with
that element name → false; else item matching (§7). Other targets → §4 directly. The action's
own attributes are taken as comparisons except its settings; events spec owns which.

### 8.3 Attacks and AI targeting (`targetself`)

An attack (or AI target param set) is usable/valid for a target only if every comparison
**without** `targetself` matches the target (as an `ISerializableEntity`; for AI target
params with item targets, via §8.2) **and** every comparison **with** `targetself` matches the
attacking character. A target that is not a property bag counts as none.

---

## 9. Worked examples (vanilla)

1. Welding tool: `<Conditional HasTag="neq weldable"/>` on `OnSuccess targettype="UseTarget"
   targets="item" Condition="-3.0"`: the repair tool builds the targets itself
   (`status-effects.md` §4.7): the welded item and all its components; only the item is valid
   (`item` is listed, components are not items and the item has no `item` tag); the item has
   tags → true iff it lacks `weldable`. So welding damages every non-weldable item
   (3 condition per second) and never a weldable door (which gets `Stuck` from the sibling
   effect instead).
2. Diving suit oxygen use: `comparison="And"` with three `TargetContainer="true"
   TargetGrandparent="true"` comparisons (`IsDead="false"`, `DecreasedOxygenConsumption="lt
   99"`, `NeedsAir="true"`) on a Contained target (the tank): container owner = suit, then its
   owner = the wearer → `IsDead` bool equality, `decreasedoxygenconsumption` is an affliction
   identifier → its strength < 99, `NeedsAir` bool. Unworn suit in a locker → grandparent is
   the locker item → `IsDead` is not a property of the locker or its components → NE = false →
   And fails → no oxygen use.
3. Oxygen tank: `HasStatusTag="onfire"` true while the tank is a target of an entry of the
   `statuseffecttags="onfire"` duration effect.
4. Medical syringe sound: `entitytype="eq Character"` → only when the use target is a
   character.
5. Reactor meltdown: `AvailableFuel="gt 1"` → `Reactor.AvailableFuel` > 1.
6. Detonator: `<Conditional attached="false" targetitemcomponentname="Holdable"/>` → two
   comparisons; `attached` matches on the `Holdable` component's `Attached`; the second never
   matches; under the effect's default Or the first decides.
7. Monsters: `<Conditional emp="lte 25"/>` (portal/fractal guardians): `emp` is an affliction
   identifier → the guardian's `emp` strength ≤ 25.
8. Skill check: `<Conditional skillrequirement="true" weapons="lt 90"/>` → the user's weapons
   skill < 90.
9. World hostility: `WorldHostility="gte high"` → campaign hostility High or Hellish; false
   outside a campaign.
10. Not-null check: `parentinventory="! null"` → `Item.ParentInventory` is a reference
    property → none ↔ `null` → true when the item is in an inventory.

---

## 10. Abyssal design notes (non-normative)

Compile each comparison at load into {kind, name identifier, operator, raw value, number,
tags, hostility, flags}. Resolve `PropertyValueOrAffliction` per target kind at first use
(affliction table lookup first, then the target's property registry, then the character's,
then the ragdoll's) and cache the resolution per (comparison, target kind), invalidated when
the affliction prefab set changes (content reload). Keep evaluation order and short-circuits
exactly, because property getters can have side effects only in reflection-error cases (logged
errors) — the observable difference is the error log.

---

## 11. Vanilla comparison names and their targets

Affliction identifiers (§4.2 step 1): `decreasedoxygenconsumption`, `huskinfection`, `stun`,
`incrementalstun`, `amputation`, `emp`, `recoilstabilized`, `bleeding`, `oxygenlow`,
`inflamedlung`.

Kinds: `entitytype`, `hastag`, `speciesname`, `hasstatustag`, `hasspecifiertag`,
`worldhostility`, `speciesgroup`.

Properties (owner: type): `isdead` (Character/Limb: bool), `condition` (Item: float),
`inwater` (Character/Item/Limb: bool), `needsair` (Character: bool), `healthpercentage`
(Character/Limb: float), `ishuman` (Character/Limb: bool), `voltage` (Powered: float),
`isactive` (ItemComponent: bool), `snapped` (Rope: bool), `mass` (Character/Limb: float),
`health` (Character/Limb/Item: float), `isincapacitated` (Character: bool), `islatched`
(Character: bool), `isstucktotarget` (Projectile: bool), `scale` (Item/Limb: float), `charge`,
`chargepercentage` (PowerContainer: float), `attached` (Holdable: bool), `physicsbodyactive`
(Item: bool), `motiondetected` (MotionSensor: bool), `jobidentifier` (Character: identifier),
`hideface` (Character: bool), `state` (Controller: bool), `quality` (Item: int), `removed`
(entities/limbs: bool), `islocalplayer` (Character: bool), `teamid` (Character: enum),
`hulloxygenpercentage` (Character/Item: float), `currentspeed` (Character: float),
`maxhealth` (Character: float), `blinktimer` (Limb: float), `inplayersubmarine`
(Character/Item: bool), `group` (Character: identifier), `doesbleed` (Character: bool),
`ishusk` (Character: bool), `stressdeteriorationmultiplier` (Repairable: float),
`oxygenpercentage` (Hull: float), `powerconsumption` (Powered: float), `isbot` (Character:
bool), `issevered` (Limb: bool), `needsoxygen` (Character: bool), `maxperceptiondistance`
(Character: float), `isunconscious` (Character: bool), `aistate` (Character/Limb: enum),
`conditionpercentage` (Item: float), `jamtimer` (WifiComponent: float), `reload` (weapons:
float), `speed` (Item/ItemComponent: float), `iscontained` (Item: bool), `parentinventory`
(Item: reference), `flowpercentage` (Pump: float), `istraitor` (Character: bool),
`availablefuel` (Reactor: float), `scantimer` (Scanner: float), `ison` (light/pump/relay:
bool), `temperature`, `temperaturecritical` (Reactor).
Skills (with `skillrequirement`): `weapons`, `mechanical`, ….
Non-names (always false unless NotEquals): `targetitemcomponentname`, `target`.

---

## 12. Test plan

Unit tests (hand-written fixtures; mock targets with property tables):
1. Operator words (§3): every word, upper case, no space, double space, unknown prefix.
2. Element parsing (§2): settings excluded; `itemcomponentcomparison` also a comparison;
   `skillrequirement` turns every comparison into a skill check; kind by name ignoring case;
   empty value → error and skipped; tag split without trimming.
3. PropertyValueOrAffliction (§4.2): affliction name on a character (first instance strength),
   on an item (NE), property on target, limb falling back to character, ragdoll fallback,
   unknown name (NE).
4. Numbers (§5.1): `NearlyEqual` cases (0 vs 5e-5 true, 0 vs 2e-4 false, 50 vs 50.004 true,
   infinities); unparseable number → NE.
5. Properties (§5.2): bool `"True"`/`" true"`; enum text case-sensitive; identifier case;
   `null`; ordering on a string → false + error.
6. HasTag vs HasStatusTag NotEquals asymmetry with two tags, one present.
7. Equality-only kinds with `gt` behave as Equals.
8. EntityType values incl. `null`; LimbType parse.
9. Contained items (§4.1): no contents with NotEquals → false.
10. Item matching (§7): container item vs character inventory (false), grandparent, component
    Or/And with zero/one/two matching components.
11. Trigger component combination quirk (§1).
12. Status-effect combination (`status-effects.md` §5.7): Or/And short-circuit, container
    owner character, missing container with neq, skipped "other owner" result.

Parity (need the install, `#[ignore]`):
13. Parse all vanilla conditionals; compare the comparison lists (kind, operator, value,
    flags) with a dump from the original (probe), especially the misspelled ones.
14. Probe scenarios: diving suit worn vs. in locker (tank condition after 10 s), welder on a
    door, oxygen tank burning then breaking (explosion or not), reactor light active state vs
    temperature.

---

## 13. Settled questions, UNVERIFIED points and decisions for the user

Settled from the sources:
- text forms of non-string values (§5.2): XNA-type library sources and .NET number text;
- affliction lookup order (§4.2): `character-health.md` §3;
- the ignored `<Conditional>` under `<Holdable>` (§1): component loaders;
- WorldHostility value parsing (§2.2): .NET 8 enum parsing.

UNVERIFIED (needs the running game): none; the probes of §12 test 13–14 check the
implementation.

Decisions for the user: none.

## Implementation status (Abyssal)

`crates/abyssal-content/src/status_effects/conditional.rs`: §2 element parsing (settings,
`itemcomponentcomparison` also a comparison, `skillrequirement`, kinds by name ignoring
case, empty values reported and skipped, tag lists split without trimming, .NET-style
world hostility parsing), §3 operator words, §4 one comparison against one target over a
`ConditionalEnv` (property-or-affliction order, contained items, HasTag/HasStatusTag
asymmetry, equality-only kinds, EntityType, LimbType, WorldHostility, LevelDifficulty), §5
number and property comparison (`NearlyEqual`, bool text, `null`, ordering errors), §6
`check_conditionals`, §7 item matching (`item_matches`, `item_matches_all`), and the
status-effect combination of `status-effects.md` §5.7 (`effect_conditions_pass`). Unit
tests: `status_effects/tests.rs` (§12 tests 1–10 and 12). Install test: every conditional
element of `Content/` and `DLC/` parses without errors
(`crates/abyssal-content/tests/status_effects_install.rs`).

The ECS environment is `crates/abyssal-sim/src/sim/effects/env.rs`; status effects use it.
Its current limits: skill levels are 0 (no jobs/talents), head-preset specifier tags are
absent (no character info), no campaign (WorldHostility → false) and no level
(LevelDifficulty → false), item display names are the prefab `name` attribute, and the
ragdoll fallback knows `onground` and `inwater` only.

Component active-state conditionals (§8.1) are wired (2026-12-20) in the item loop
(`sim/items.rs` `ActiveConditionals`, parsed from `<IsActive>`, `<IsActiveConditional>`,
`<ActiveConditional>` children with `isactiveconditionalcomparison`): they set the
component's powered part (e.g. a light) and signal part active before the item's components
update. Simplifications: all components of an item are evaluated before the first one
updates, and the parent-component inheritance condition is not modelled.

Not wired yet: wearable and
decorative sprites, attacks and AI target params (§8.3), triggers (§1 quirk), events
(§8.2), talents.

Readable since 2026-12-22 (`effects/props.rs`): characters `AIState`, `IsLatched`, `IsBot`, `IsLocalPlayer`, `TeamID`,
`CurrentSpeed`; items `Quality`, `Indestructible`, `Speed`; controllers `State`; holdables `Attached`; triggers
`TriggerActive`.

## Ledger notes (to apply)

Ledger `ledger/statuseffects.toml`:
- `S/StatusEffects/PropertyConditional.cs` — status `studying`, `source = "reference"`,
  notes: "Element parsing, operator words, kinds, matching, number/property comparison,
  CheckConditionals, LoadConditionals. (spec: docs/specs/conditionals.md §2–§6)"

Ledger `ledger/items.toml` (append notes, status `studying`):
- `S/Items/Item.cs` — "ConditionalMatches (container item, grandparent, component
  comparison); component active-state conditionals in the item update. (spec:
  docs/specs/conditionals.md §7, §8.1)"
- `S/Items/Components/ItemComponent.cs` — "`<IsActive>` elements and
  isactiveconditionalcomparison. (spec: docs/specs/conditionals.md §1, §8.1)"
- `S/Items/Components/Wearable.cs` — "Wearable sprite conditionals (And). (spec:
  docs/specs/conditionals.md §1)"
- `S/Items/Components/TriggerComponent.cs` — "Conditional combination quirk. (spec:
  docs/specs/conditionals.md §1)"

Ledger `ledger/events.toml`:
- `S/Events/EventActions/CheckConditionalAction.cs` — "(spec: docs/specs/conditionals.md §8.2)"
- `S/Events/EventActions/CheckItemAction.cs`, `CountTargetsAction.cs` — "(spec:
  docs/specs/conditionals.md §1)"

Ledger `ledger/characters.toml`:
- `S/Characters/Attack.cs`, `S/Characters/AI/EnemyAIController.cs` — "targetself split of
  attack/target conditionals. (spec: docs/specs/conditionals.md §8.3)"
- `S/Characters/Talents/Abilities/AbilityConditionals/AbilityConditionData/AbilityConditionCharacter.cs`
  — "(spec: docs/specs/conditionals.md §1)"

Ledger `ledger/sprite.toml`:
- `S/Sprite/ConditionalSprite.cs`, `C/Sprite/DecorativeSprite.cs` — "(spec:
  docs/specs/conditionals.md §1)"

Ledger `ledger/map.toml`:
- `S/Map/Levels/LevelObjects/LevelTrigger.cs` — "Conditionals via LoadConditionals (And
  default). (spec: docs/specs/conditionals.md §1)"

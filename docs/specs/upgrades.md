# Submarine upgrades (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes upgrade categories
and upgrade modules loaded from the install's `UpgradeModules` files, how an upgrade
level stored on an item or wall in a `.sub` file or save changes that entity's
properties when it loads, how the stored values are written back, and the per-submarine
maximum levels. The campaign side — the upgrade store, prices, resource costs, pending
purchases, round-start application, item swaps — is phase 5 and appears here as
**hooks** with the rules already read from the reference, so phase 5 needs no new study.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§17 says how).

Not this spec: the **legacy version upgrades** — `<Upgrade gameversion="…">` children of
item and structure **prefabs** that fix values of subs saved by old game versions — are
`submarine-format.md` §8.3. They share the element name `Upgrade` and nothing else.

Related: `submarine-format.md` (§3.2 structure loader, §3.3 item loader, §2.4
properties, §8.2 errors), `map-entity-prefabs.md` (§4.7 decorative sprites, §2.5 texture
paths), `content-packages.md` (§2 types, §5.2 overrides, §6 errors), `wall-damage.md`
(§2 max health, §7.2 body rebuild), `repair.md` (`HealthMultiplier`,
`SkillRequirementMultiplier`, `FixDurationLowSkill`), `power.md` (§7 junction boxes),
`reactor.md` (§2.4), `engine-steering.md` (`MaxForce`), `pumps-vents-oxygen.md`
(`MaxFlow`), `turrets.md`, `sonar.md` (`HasMineralScanner`), `campaign-setup.md` (sub
`tier` and `class`), `signals.md` (§15.2 float text), `xml-reading.md` (§4 attribute
values, §4.8 identifiers), `texts.md` (text lookup).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/Upgrades/UpgradePrefab.cs` (`UpgradePrice`, `UpgradeContentPrefab` collection,
  `UpgradeCategory`, `UpgradeMaxLevelMod`, `UpgradeResourceCost`, `UpgradePrefab`,
  `ParsePercentage`, `GetMaxLevel`, `IsApplicable`, `IsDisallowed`, crush-depth and
  wall-health statics)
- `C/Upgrades/UpgradePrefab.cs` (sprite and decorative sprites of a module)
- `S/Upgrades/Upgrade.cs` (`PropertyReference` modifier maths and saved values,
  `Upgrade` targets, reset of no-longer-affected properties, `Save`, `ApplyUpgrade`)
- `S/ContentManagement/ContentFile/UpgradeModulesFile.cs`,
  `S/ContentManagement/ContentFile/GenericPrefabFile.cs` (file dispatch)
- `S/Prefabs/Prefab.cs` (identifier required)
- `S/Map/MapEntity.cs` (`DisallowedUpgrades`, `GetUpgrade`, `SetUpgrade`, `AddUpgrade`)
- `S/Map/MapEntityPrefab.cs` (`AllowedUpgrades`, `GetAllowedUpgrades`)
- `S/Map/Structure.cs` (`AddUpgrade`, `MaxHealth`, `CrushDepth`, `Load` `upgrade`
  children, `Save`)
- `S/Items/Item.cs` (`Load` upgrade children, swapped-item handling,
  `CreateSwappedItemElement`, final re-application, `Save` order, `HealthMultiplier`,
  `OffsetOnSelectedMultiplier`)
- `C/Items/Item.cs` (`AddUpgrade` override: decorative sprites; client read of the
  upgrade event)
- `V/Items/Item.cs`, `S/Items/ItemEventData.cs` (upgrade event write; never created)
- `C/Items/ItemPrefab.cs` (`<UpgradeOverride>`, `<UpgradePreviewSprite>`)
- `S/Items/Components/ItemComponent.cs` (component name = element name, component type
  lookup)
- `S/Map/SubmarineInfo.cs` (`Tier`, default tier from price, `HighestTier` = 3,
  `SubmarineClass`)
- `S/Map/Submarine.cs` (`RealWorldCrushDepth` from walls)
- `S/GameSession/UpgradeManager.cs` (phase-5 hooks: purchases, pending upgrades, save
  format, `ApplyUpgrades`, `BuyUpgrade`, `SanityCheckUpgrades`, metadata keys, item
  swaps)
- `S/DebugConsole.cs` (`maxupgrades`), `S/DisembarkPerks/PerkBehaviors/UpgradeSubmarinePerk.cs`,
  `S/Characters/Talents/Abilities/CharacterAbilityUpgradeSubmarine.cs` (hooks)
- Property declarations of the vanilla targets: `S/Items/Components/Power/PowerContainer.cs`,
  `.../Power/PowerTransfer.cs`, `.../Power/Powered.cs`, `.../Machines/Fabricator.cs`,
  `.../Machines/Deconstructor.cs`, `.../Machines/Pump.cs`, `.../Machines/Engine.cs`,
  `.../Machines/ReactorBase.cs`, `.../Machines/Reactor.cs`, `.../Machines/Sonar.cs`,
  `.../Turret.cs`, `.../Repairable.cs`, `.../Signal/LightComponent.cs`
- Install data: `Content/ContentPackages/Vanilla.xml` (`<UpgradeModules
  file="Content/Upgrades/UpgradeModules.xml"/>`), `Content/Upgrades/UpgradeModules.xml`,
  item prefabs (`allowedupgrades`), the 301 `.sub` files under `Content/` (**no** stored
  `<Upgrade identifier=…>` anywhere; no non-empty `DisallowedUpgrades`).

## 1. Terms

- **Upgrade module** (upgrade prefab): a content element `<UpgradeModule>` naming the
  properties it changes and how. **Category**: `<UpgradeCategory>`, the set of entities a
  module may be applied to.
- **Upgrade** (instance): one module applied to one entity (item or structure) with an
  integer **level** and, per changed property, the property's **original value** (its
  value before this upgrade).
- **Target**: the entity itself ("root") or one of an item's components.
- **Modifier**: the text of a target attribute in the module, e.g. `+20%`.
- **Stored upgrade**: an `<Upgrade identifier level>` child of an `<Item>` or
  `<Structure>` in a sub file or save.
- Sub **tier** (1…3) and **class** (`Undefined`, `Scout`, `Attack`, `Transport`) come from
  the sub header (`campaign-setup.md`: `tier` default from price: > 20 000 → 3,
  > 10 000 → 2, else 1; class only for player subs, `DeepDiver` = Scout).
- Numbers: modifier maths is in 32-bit float in the stated order (§5.3).

## 2. Content: `UpgradeModules` files

### 2.1 Dispatch

Content type `UpgradeModules` (required in a core package; multiplayer-synced and hashed
like every type not marked otherwise, `content-packages.md` §2.1). A generic prefab file: elements are classified by name,
case-insensitively:

- `Override` → its children are loaded as overrides (at any depth);
- `Clear` → marks the file as a clearing file for this collection (`content-packages.md`
  §5.2);
- `UpgradeModule` → an upgrade module; `UpgradeCategory` → a category;
- `UpgradeModules` → container, its children are processed;
- anything else → console error "Invalid … element" (fails a mod package,
  `content-packages.md` §6). Comments are skipped.

Modules and categories live in **one** collection keyed by identifier (so a module and a
category may not share an identifier without an override) and are mirrored into a module
list and a category list. Overrides work for both (the file comment in vanilla claims
categories cannot be overridden; the code allows it). The `identifier` attribute is
required: empty → the prefab constructor throws → the package fails to load.

### 2.2 Vanilla

One file, `Content/Upgrades/UpgradeModules.xml`, 15 categories and 18 modules (§3.3,
§4.5). No other package in the install has upgrade modules.

## 3. Categories

### 3.1 Attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `identifier` | id | required | |
| `items` | id list | empty | item **prefab tags or identifiers** this category accepts |
| `wallupgrade` | bool | false | the category targets structures (walls) only |
| `name` | string | empty | display name; ignored when `nameidentifier` is set |
| `nameidentifier` | id | empty | display name = text `<nameidentifier>` |
| `showincustomizetab` | bool | true for identifiers `weapons` and `swappablemechanicaldevices`, else false | store UI (phase 5) |

Display name when neither is given: text `UpgradeCategory.<identifier>`.

### 3.2 Can a category accept an entity? (`CanBeApplied(entity, module)`)

In this order (derived):

1. If a module is given and the entity belongs to a submarine: the module's **max level
   for that sub** (§4.3) must be > 0, else **no** (a submarine without sub info counts as
   not applicable; loaded subs always have one).
2. Wall category → yes iff the entity is a structure. Non-wall category and the entity is
   a structure → no.
3. If a module is given and the entity's `DisallowedUpgrades` (§6.4) contains the module
   identifier or the identifier of **any** of the module's categories → no.
4. Yes iff the item's **prefab** lists this category in `allowedupgrades` (§6.4), or any
   identifier in `items` equals the item **prefab's** identifier or one of the **prefab's**
   tags. Instance tags (the saved `Tags` property) are not consulted.

### 3.3 Vanilla categories

| Identifier | `items` | Wall | Customize tab |
|---|---|---|---|
| `walls` | — | yes | no |
| `electricaldevices` | junctionbox, supercapacitor, battery, reactor, sonarmonitor, statusmonitor, navterminal | | |
| `mechanicaldevices` | pump, fabricator, medicalfabricator, deconstructor, turretammosource, engine, oxygengenerator | | |
| `swappablemechanicaldevices` | largeswappabledevice | | yes |
| `junctionboxes` | junctionbox | | |
| `pumps` | pump | | |
| `supercapacitors` | supercapacitor | | |
| `batteries` | battery | | |
| `fabricators` | fabricator, medicalfabricator | | |
| `deconstructors` | deconstructor | | |
| `weapons` | turret | | yes |
| `loaders` | turretammosource | | |
| `engines` | engine | | |
| `reactors` | reactor | | |
| `monitors` | sonarmonitor, statusmonitor, navterminal | | |

`electricaldevices` and `mechanicaldevices` use `nameidentifier` (`electricalrepairsheader`,
`mechanicalrepairsheader`); the others have `name=""`. Vanilla items with a non-empty
`allowedupgrades`: `deconstructors` 1, `engines` 2, `junctionboxes` 1, `monitors` 3,
`pumps` 2, `oxygengenerators` 1 (no such category: no effect), plus the commented example
`XXX`.

## 4. Upgrade modules

### 4.1 Attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `identifier` | id | required | |
| `categories` | id list | empty | category identifiers; unknown ones are skipped silently when the categories are resolved (every time they are used) |
| `maxlevel` | int | 1 | base maximum level (§4.3) |
| `name`, `description` | string | empty | display texts; replaced by `nameidentifier` / `descriptionidentifier` |
| `nameidentifier` | id | empty | name = text `UpgradeName.<nameidentifier>`; else if `name` empty: `UpgradeName.<identifier>` |
| `descriptionidentifier` | id | empty | description = text `UpgradeDescription.<…>`; else `UpgradeDescription.<identifier>` |
| `increaseontooltip` | float | 0 | store tooltip number (phase 5) |
| `suppresswarnings` | bool | false | silences the overlap and missing-original warnings and the missing-price default (§13.1) |
| `hideinmenus` | bool | false | store UI (phase 5) |

**Wall module** = every one of its resolved categories is a wall category (a module with
**no** resolved category counts as a wall module: "all of none" is true).

### 4.2 Children

Names compared lowercase, document order:

| Child | Meaning |
|---|---|
| `Price` | §13.1 (phase 5). At most the last one counts |
| `MaxLevel` | one max-level modifier (§4.3), kept in document order |
| `ResourceCost` | §13.2 (phase 5) |
| `Sprite` | store icon **[client]** |
| `DecorativeSprite` | sprites drawn on upgraded items **[client]** (§10) |
| anything else | a **target element**: its name selects the target (§6.1), each attribute is `property="modifier"` |

Load-time check (warning only, unless `suppresswarnings`): when a **non-override** module
is added and another non-override module shares a target item tag/identifier and a target
element name **and** a property name with it (names compared case-sensitively here), a
warning says both affect the same property. Nothing else happens.

### 4.3 Maximum level for a submarine (`GetMaxLevel(sub info)`)

1. `level` = `maxlevel`.
2. `tier` = sub tier + campaign metadata int `tiermodifiers.<module identifier>` (0 without
   a campaign), clamped to [1, 3].
3. For each `<MaxLevel>` modifier in document order that **applies**: `Set` → `level =
   value`; `Increase` → `level += value`.

A modifier applies when: it is valid; if it names a `class`, the sub's class equals it;
otherwise its `tier` equals `max(tier, campaign metadata int tiermodifieroverride)` (0
without a campaign). A module is **applicable** to a sub iff its max level is > 0.

Parsing a `<MaxLevel>` element:

- `class`: enum value (`xml-reading.md` §4 enum rules); `Undefined` or absent → it is a
  tier modifier with `tier` (int, default 0; a tier of 0 never matches).
- `level` (string): absent or empty → the original indexes an empty string and **throws**
  while loading the module (fails the package). Abyssal: content error, modifier ignored
  (the package fails like the original, `AGENTS.md` §5).
- `level` parsed as an integer (any number style, invariant): failure → invalid modifier
  (no effect). First character `+` or `-` → `Increase` by the parsed value (so `-1`
  lowers by 1); otherwise `Set`.

The maximum level is **not** enforced when a stored upgrade loads (§7.4): only applicability
(> 0) matters there.

### 4.4 Wall-module statics

Two values are read from the module `increasewallhealth` when first needed: its `maxlevel`
(default 6 without the module) and the percentage of `crushdepth` on its `<Structure>`
element (default 15). Only the level editor uses them (crush-depth preview). Hook only.

### 4.5 Vanilla modules

Every vanilla module has `Price increaselow="+0%"` and `increasehigh` `+200%` (walls
`+400%`); max level per tier is 1 / 2 / base, plus class bonuses:

| Module | Categories | Base max | Tier 1 / 2 | Class bonus | Targets |
|---|---|---|---|---|---|
| `increasewallhealth` | walls | 6 | 2 / 4 | — | `<Structure maxhealth="+20%" crushdepth="+15%"/>` |
| `increasefabricationspeed` | fabricators | 3 | 1 / 2 | transport +1 | `<Fabricator fabricationspeed="+30%" powerconsumption="+5%"/>` |
| `decreasedeconstructiontime` | deconstructors | 3 | 1 / 2 | transport +1 | `<Deconstructor deconstructionspeed="+30%" powerconsumption="+5%"/>` |
| `turretdecreasepowerconsumption` | weapons | 3 | 1 / 2 | attack +1 | `<Turret powerconsumption="-8%"/>` |
| `turretincreaserotationlowskill` | weapons | 3 | 1 / 2 | attack +1 | `<Turret rotationspeedlowskill="+20%"/>` |
| `turretincreaseoffsetonselected` | weapons | 3 | 1 / 2 | attack +1, scout +1 | `<Item offsetonselectedmultiplier="+4%"/>`, `<LightComponent range="+16%"/>` |
| `increasereactoroutput` | reactors | 3 | 1 / 2 | — | `<Reactor maxpoweroutput="+3%"/>` |
| `decreasefuelconsumption` | reactors | 3 | 1 / 2 | transport +1 | `<Reactor fuelconsumptionrate="-20%" meltdowndelay="+20%"/>` |
| `increasemaxpumpflow` | pumps | 3 | 1 / 2 | — | `<Pump maxflow="+10%" powerconsumption="-5%"/>` |
| `increaseenginemaxforce` | engines | 3 | 1 / 2 | scout +1 | `<Engine maxforce="+8%"/>` |
| `increasebatterycapacity` | batteries | 3 | 1 / 2 | — | `<PowerContainer capacity="+20%"/>` |
| `increasesupercapacitorcapacity` | supercapacitors | 3 | 1 / 2 | — | `<PowerContainer capacity="+10%"/>` |
| `increasebatteryrechargespeed` | batteries | 3 | 1 / 2 | — | `<PowerContainer maxrechargespeed="+10%"/>` |
| `increasesupercapacitorrechargespeed` | supercapacitors | 3 | 1 / 2 | — | `<PowerContainer maxrechargespeed="+10%"/>` |
| `increaseovervoltageresistance` | junctionboxes | 3 | 1 / 2 | — | `<PowerTransfer fireprobability="-10%" overloadvoltage="+10%"/>`, `<PowerDistributor …same…/>` |
| `decreasedeteriorationspeed` | electricaldevices, mechanicaldevices | 3 | 1 / 2 | — | `<Item healthmultiplier="+0.2"/>` (name and description texts `increasemaxcondition`) |
| `decreaselowskillfixduration` | electricaldevices, mechanicaldevices | 3 | 1 / 2 | — | `<Repairable fixdurationlowskill="-10%" skillrequirementmultiplier="-10%"/>` |
| `enablemineralscanner` | monitors | **0** | — | scout +1, transport +1 | `<Sonar hasmineralscanner="True"/>` |

The tier modifiers are `Set` and come before the class `Increase` ones, so e.g. a tier-1
transport sub may take 2 levels of `increasefabricationspeed`. Tier 3 keeps the base
maximum (plus class bonuses). `enablemineralscanner` is applicable only to scout and
transport subs (max 1). No vanilla module uses `ResourceCost` except `increasewallhealth`
(steel 5 for levels 1–2, titanium-aluminium alloy 5 for 3–4, physicorium 5 for 5–6). All
`DecorativeSprite` children are commented out.

## 5. Modifiers

### 5.1 Syntax

A modifier is the attribute's text. With `v` = the original value as a float, `n` = the
upgrade level:

| Form | Result (level `n` ≠ 0) |
|---|---|
| ends with `%` | `(1 + p / 100 × n) × v` with `p` = §5.2 (an integer) |
| `+m` | `v + m × n` |
| `-m` | `v − m × n` |
| `*m` or `xm` | `v × (m × n)` — **not** `v × mⁿ` |
| `/m` | `v / (m × n)` |
| `=m` | `m` |
| anything else (no prefix, not ending with `%`) | **0** |

- `m` (non-`%` forms): if the text is longer than one character and starts with one of
  `= / * x - +`, the rest (trimmed) is parsed as a float (number style: optional
  surrounding white space, leading sign, decimal point, group separators; invariant);
  a parse failure makes `m = v`. Otherwise `m = 1` (e.g. a bare `+`).
- Level 0: numeric originals are returned **unchanged**, whatever the modifier.
- Empty modifier text: the original indexes the empty string and throws when the upgrade
  is applied. Abyssal: content warning at module load; such a property is left unchanged.
- **Bool originals**: if the modifier parses as a bool (`true`/`false`, any case, white
  space trimmed) the result is that bool, **at every level including 0**. Otherwise a
  console warning and the result is the number 0, which converts to `false`.
- Any other original type (vector, colour, string, …): console warning, result 0; the
  conversion to the property type then throws in the original. Abyssal: warning,
  property left unchanged.

### 5.2 Percentages (`ParsePercentage`)

1. Empty or white space → **1** (not 0).
2. The whole text parsed as an integer (number style, invariant; a decimal point with
   only zero digits after it is accepted, `5.0` → 5) → that value.
3. Else: strip one leading `+` (if the text is longer than 1), then one trailing `%` (if
   still longer than 1), and parse the rest as an integer (integer style: white space and
   a leading sign) → that value.
4. Else → **1** (a warning only when called with an attribute name, i.e. for prices).

Examples: `+20%` → 20; `-8%` → −8; `20%` → 20; `+0%` → 0; `+2.5%` → **1**; `%` → 1.

### 5.3 Float order

Percent form: `t = (float)p / 100f`, `t = t × n` (float), `t = 1f + t`, result `t × v`
(float). Additive forms: `m × n` first (float), then added. All in 32-bit floats, as
written; Abyssal must not fuse or reorder (examples §16).

### 5.4 Writing the result

The result is converted to the **runtime type of the property's current value**
(invariant conversion) and assigned through the property's setter, so the setter's own
clamps and side effects run (§8). Float → integer conversion rounds to nearest with ties
to **even** (`4.5` → 4, `5.5` → 6); out-of-range → the original throws (Abyssal: clamp
and warn). Float → float and bool → bool are exact.

## 6. Targets

### 6.1 Element names

For an upgrade on entity `X` the module's target elements are visited in document order:

- Name (case-insensitive) `item`, `structure`, `base`, `root` or `this` → target = `X`
  itself (for items and structures alike; the name does not have to match the entity
  kind: `<Structure>` on an item targets the item). Its properties are `X`'s
  serializable properties.
- Any other name, **items only**: target = every component of `X` whose component kind
  is exactly the built-in kind with that class name (case-insensitive), in the item's
  component order; each such component is a separate target with its own originals.
  Kinds are exact: `<PowerTransfer>` does not reach a `PowerDistributor` component (hence
  vanilla lists both). Component kinds defined by plugin assemblies (Home & Harbor DLC)
  are never found. A name that is not a component kind (including `MaxLevel` and
  `ResourceCost`, which also reach this branch) or a kind the item lacks → no target,
  silently.
- On a structure, non-root elements are ignored.

Each target element contributes, per attribute in attribute order, a **property
reference** (property name as written, modifier text).

Two root elements in one module, or the same component kind twice, give the same target
twice: the original throws (duplicate key) while building the upgrade, aborting that
entity's load (`submarine-format.md` §8.2). Abyssal: content warning at module load;
merge the attribute lists, the later attribute winning for a repeated property.

### 6.2 Property lookup

Properties are found by name among the target's serializable properties,
case-insensitively — any serializable property, saveable or not, editable or not (e.g.
`Turret.RotationSpeedLowSkill` is neither saved nor publicly settable, `Pump.MaxFlow` and
`Sonar.HasMineralScanner` are not saved). Missing property → console error naming the
closest property name (edit distance) and the reference is skipped (it keeps no original
value; §9).

## 7. Stored upgrades in a sub or save

### 7.1 Format

```xml
<Item identifier="battery" …>
  <PowerContainer Capacity="700" … />            <!-- upgraded value, as saved -->
  …
  <Upgrade identifier="increasebatterycapacity" level="2">
    <PowerContainer>
      <capacity value="500" />                    <!-- original (pre-upgrade) value -->
    </PowerContainer>
  </Upgrade>
</Item>
```

- `identifier` (identifier), `level` (int, default **1**; `xml-reading.md` §4 int rules).
- One child per target: `This` for the entity itself, otherwise the component's **name**
  (the element name the item prefab used for that component, case as in the prefab).
  Inside, one element per property reference, named as the module's attribute (case as in
  the module), with `value` = the original value.
- The upgraded values themselves are the entity's ordinary saved property/component
  attributes.

### 7.2 Where they are read

- **Structures** (`submarine-format.md` §3.2 step 5): each `upgrade` child (name
  case-insensitive), in document order with the `section` children, after the
  structure's properties. Unknown identifier → console **error**, element skipped.
- **Items** (`submarine-format.md` §3.3 step 10): each `upgrade` child, in document order
  among the component elements (vanilla saves put them after the components). Unknown
  identifier → console **warning**, element skipped. Item swaps: §13.4.

### 7.3 Building an upgrade from a stored element

1. Targets and property references from the module (§6).
2. **Saved originals**: for each target, the saved child is the first child of the stored
   `<Upgrade>` whose name equals `This` (root) or the component's name
   (case-insensitive). For each property reference, every grandchild with the same name
   (case-insensitive) sets the original from its `value` text, the last one winning:
   float if it parses as a float (any number style, invariant), else bool, else the raw
   string. When an item has two components of one kind, **both** read the first saved
   child of that name (reproduce).
3. **Reset of dropped properties**: every grandchild property element (under any saved
   child) whose name matches **no** property reference of this upgrade (any target) gets
   a console warning, and the property is set back to the saved value: under `This` on
   the entity, otherwise on every component of the kind named by the saved child's name
   (§6.1 rule) that has that property; the text is converted to the property's current
   value type (invariant). A text that does not convert throws in the original (Abyssal:
   warning, skip). This undoes an upgrade whose module no longer touches a property.

### 7.4 Admission and application (`AddUpgrade`)

**Items**: the upgrade is refused (dropped, not applied) unless

1. at least one of the module's resolved categories accepts the item (§3.2, with the
   module given: applicability to the item's sub, disallowed list, allowed list / tags);
2. and the item's `DisallowedUpgrades` does not contain the module identifier.

(The client build additionally refuses wall modules first; that changes nothing because
no wall category accepts an item.)

**Structures**: refused unless the module is a wall module (§4.1). No category, tier,
max-level or `DisallowedUpgrades` check.

Then, for both:

- If the entity already has an upgrade with the same identifier: its level **+=** the new
  level, it is re-applied (its originals unchanged), and the new one is discarded (so two
  stored elements with one identifier stack).
- Else the new upgrade is applied (§7.5) and appended to the entity's upgrade list.
- Structures, afterwards: if the wall is not disabled, its sections/bodies are rebuilt
  (`wall-damage.md` §7.2; damage is not rescaled).

The stored level is **not** clamped to the module's max level for the sub, and negative or
zero levels are accepted (level 0: numeric properties unchanged, bools still set; a
negative level applies the formulas with a negative `n`).

### 7.5 Applying (`ApplyUpgrade`)

For each target in order, each property reference in order: if the property exists, take
its **current** value, set the reference's original value to it **if it has none yet**,
compute the modifier with the upgrade's current level from the original (§5), convert and
assign (§5.4). So the original is the saved value when there is one, otherwise the value
the property had when the upgrade was first applied.

### 7.6 Order inside the item loader

1. Attributes and component elements are loaded (`submarine-format.md` §3.3 steps 7–10);
   component properties take the saved (upgraded) values, or the prefab values when "use
   prefab values" applies (`isoverride` mismatch).
2. Each stored `<Upgrade>` is built (§7.3) and added (§7.4), i.e. applied once, at its
   document position — an upgrade placed **before** a component element would be
   overwritten by that component's load, which is why step 3 exists.
3. After all children (§3.3 step 11): **every** upgrade of the item is applied again, in
   list order.
4. Legacy version upgrades (§8.3 there), then condition from `conditionpercentage`
   (step 14) — so a `HealthMultiplier` upgrade scales max condition before the condition
   percentage is applied.

Result: each upgraded property = modifier(saved original, level), independent of the
saved upgraded value, of the element order and of `isoverride`.

Several upgrades on the same property (not in vanilla; the module load warns): each keeps
its own original; the one applied last in the list wins on every load. An upgrade added
later took the earlier upgrade's result as its original, so raising the earlier one's
level later has no visible effect. Reproduce.

### 7.7 Structures: order

Properties first (`MaxHealth`, `CrushDepth` with their saved upgraded values), then the
`upgrade` children are added in document order (each applied once at that point), then
flips (`submarine-format.md` §3.2). No re-application pass.

## 8. Vanilla target properties and their side effects

Setters run on assignment (§5.4); details belong to each component's spec.

| Target | Property | Default | Saved | Setter / effect | Spec |
|---|---|---|---|---|---|
| Structure | `MaxHealth` | 100 | yes | plain; sections/bodies rebuilt after the upgrade is added | `wall-damage.md` §2 |
| Structure | `CrushDepth` | 3500 | yes | `max(value, 3500)`; resets the sub's cached crush depth = min over walls with a body that are not indestructible | sub body / pressure |
| Item | `HealthMultiplier` | 1 | yes | clamped ≥ 0; keeps the condition **percentage** | `repair.md` |
| Item | `OffsetOnSelectedMultiplier` | 1 | yes | plain | `turrets.md` |
| `Fabricator` | `FabricationSpeed` | 1 | yes | plain | fabricators |
| `Deconstructor` | `DeconstructionSpeed` | 1 | yes | plain | fabricators |
| `Fabricator`, `Deconstructor`, `Turret`, `Pump` | `PowerConsumption` | 0 | yes | plain | `power.md` |
| `Turret` | `RotationSpeedLowSkill` | 1 | **no** (prefab each load) | plain | `turrets.md` |
| `LightComponent` | `Range` | 100 | yes | clamped to [0, 4096]; light range updated **[client]** | `world-rendering.md` §4.1 |
| `Reactor` | `MaxPowerOutput` | 10000 | yes | `max(0, value)` | `reactor.md` §2.4 |
| `Reactor` | `FuelConsumptionRate`, `MeltdownDelay` | 0.2, 120 | yes | `FuelConsumptionRate`: a non-finite value is ignored (old value kept), else `max(0, value)`; `MeltdownDelay` ≥ 0 | `reactor.md` |
| `Pump` | `MaxFlow` | 80 | **no** (prefab value on every load) | plain | `pumps-vents-oxygen.md` |
| `Engine` | `MaxForce` | 500 | yes | `max(0, value)` | `engine-steering.md` |
| `PowerContainer` | `Capacity` | 10 | yes | `max(value, 1)`; adjusted capacity recomputed | `power.md` |
| `PowerContainer` | `MaxRechargeSpeed` | 10 | yes | `max(value, 1)` | `power.md` |
| `PowerTransfer`, `PowerDistributor` | `FireProbability`, `OverloadVoltage` | 0.15, 2.0 | yes | plain | `power.md` §7 |
| `Repairable` | `FixDurationLowSkill`, `SkillRequirementMultiplier` | 100, 1 | yes | plain (the multiplier refreshes the repair UI **[client]**) | `repair.md` |
| `Sonar` | `HasMineralScanner` | false | **no** | plain | `sonar.md` |

The `Charge` of a battery is not touched by a capacity upgrade.

## 9. Saving

`Upgrade` elements are written by the entity's save after its component elements (items)
or section elements (structures), one per upgrade in list order (§7.1 format):

- `identifier` = module identifier; `level` = current level.
- One child per target in target order (an empty child is written when no reference of
  that target has an original).
- One grandchild per property reference **with** an original value: name = the module's
  attribute name, `value` = the original as text: float → float text (`signals.md`
  §15.2) except infinities, written `INF` / `-INF` (which load back as strings, §5.1:
  result 0 — reproduce); bool → `true` / `false`; a string as is. References without an
  original (missing property) are left out with a console warning (unless the module
  suppresses warnings).

Abyssal save policy (`AGENTS.md` §5.1):

- An `<Upgrade>` whose identifier matches no module is unknown content: keep the element
  verbatim and write it back in its place among the entity's children. (The original
  drops it on its next save, which bakes the upgraded values in as the new base values.)
- An upgrade refused by §7.4 is dropped, as the original does; the entity keeps whatever
  values its own attributes had (the upgraded ones, for saved properties).
- Unknown attributes or children inside a known `<Upgrade>` are kept and written back.

## 10. Decorative sprites **[client]**

When an item upgrade is added as a **new** entry (not merged into an existing one), the
item gets the upgrade's decorative sprites: the item prefab's `<UpgradeOverride
identifier="<module>">` list if the prefab has one for this module (its `DecorativeSprite`
children; an override with none hides the module's sprites), else the module's
`<DecorativeSprite>` list. They are added to the item's decorative sprites and drawn and
animated like the prefab's own (`map-entity-prefabs.md` §4.7; texture paths get no folder,
§2.5 there). Merging a level into an existing upgrade adds nothing. Vanilla uses none
(all commented out). `<UpgradePreviewSprite>` (item prefab) is store UI (phase 5).

## 11. Network

- No upgrade message is ever sent in 1.15.40.0: the item event for upgrades exists, and
  clients can read it (module identifier; level as a byte; target count as a byte; per
  target a property count byte and per property the original as a 32-bit float; then the
  upgrade is added), but nothing creates it. Abyssal implements the reader as a hook and
  never sends.
- Clients get upgrades by loading the same sub (the server's sub file carries the
  `<Upgrade>` elements) and, in the campaign, by applying the same pending upgrades at
  round start (§13.3). Upgraded properties that are network-synced travel as ordinary
  property values.

## 12. What a test sub with stored upgrades must apply (phase 4)

1. Load the vanilla `UpgradeModules.xml` into categories and modules (§2–§4).
2. Structures: after properties, each `<Upgrade>`: find the module (unknown → error, keep
   verbatim), require a wall module, build with saved originals from `<This>`, reset
   dropped properties, add (stacking), apply, rebuild the wall's bodies if not disabled.
3. Items: in document order among components, each `<Upgrade>`: find (unknown → warning,
   keep verbatim), admission with categories, tier/class applicability of the item's sub,
   `DisallowedUpgrades`; build, reset, add, apply; then re-apply all upgrades; then
   condition percentage.
4. Show the result in the observable state: wall `MaxHealth` and the sub's crush depth,
   battery `Capacity`, junction box `OverloadVoltage`, etc.
5. Write the sub back byte-compatible with §7.1/§9 (`<Upgrade>` after the components).

Nothing else of the campaign is needed. With **no** `<Upgrade>` elements (all vanilla
subs) nothing changes.

## 13. Phase-5 hooks (campaign)

Read from the reference so phase 5 can be specified without new study; implement later.

### 13.1 Prices

`<Price baseprice increaselow increasehigh>`: `baseprice` int, default −1 → if the module
does not suppress warnings: warning and **1000**; with `suppresswarnings` it stays −1.
`increaselow` / `increasehigh` via §5.2 (missing → 1). Buy price for level `n`: the store
and the purchase pass the **current** (displayed) level `n`, not the level being bought,
so the price of the next level uses `lerp` = `n / maxlevel` (the base `maxlevel`; `n`
itself when `maxlevel` is 0) — the first level costs `baseprice` × (1 + `increaselow`/100)
before adjustments (`campaign-ui/03-upgrades-shipyard.md` §3.4, applied 2026-12-21); multiplier = `lerp(low, high, lerp)`;
`price += price × multiplier / 100`; then the location's mechanical cost adjustment of
the truncated price; × campaign `ShipyardPriceMultiplier`; × (1 − max crew stat
`ShipyardBuyMultiplierAffiliated`) when the location's faction is positively affiliated;
× (1 − max crew stat `ShipyardBuyMultiplier`); truncated to int. A module without `<Price>`
has price 0.

### 13.2 Resource costs

`<ResourceCost item="<tags/ids>" amount="<int, default 0>" levels="<range, default 0-99>">`:
applies when the **level being bought** (current + 1) lies in `levels` (inclusive range):
both the affordability check and the removal on purchase pass the new level
(`campaign-ui/03-upgrades-shipyard.md` §3.7, applied 2026-12-21); needs `amount` items
matching any of `item` (identifier or prefab tag) among the items on the player and in
allowed subs; taken (removed) on purchase.

### 13.3 Purchases and round start

- Campaign save: `<upgrademanager><PendingUpgrades><PendingUpgrade category="…"
  prefab="…" level="…"/>…` (entries with unknown category/module or level < 0 skipped).
  Real purchased levels live in campaign metadata under `upgrade.<category>.<module>`.
- At round start (not in outpost levels), each pending upgrade is applied to the main sub:
  wall modules → every wall of the sub and connected subs gets `AddUpgrade(level)`;
  others → every item of the sub and connected subs accepted by the category gets
  `AddUpgrade(level)`; then linked player subs (a `LinkedSubmarine` with `location`
  whose `originallinkedto` docking port is in this sub) recursively; metadata level
  += level. MP clients use the pending list from the save they received.
- Sanity check: for every applicable entity, the level is set (not added) to
  min(metadata level, max level for the sub) where it differs, skipping 0.
- Store level shown = min(metadata + pending, max level for the current sub).
- Other sources: `maxupgrades` console command, the disembark perk "upgrade submarine"
  (adds a level to walls/items directly), the talent ability "upgrade submarine"
  (`AddUpgradeExternally`).

### 13.4 Item swaps

Customize-tab swaps (`swappablemechanicaldevices`, `weapons`) replace an item by another
prefab via `pendingswap` / `availableswaps` / `previousswapstate` (`submarine-format.md`
§3.3 step 3). When an item is loaded **as a swap**: its component values are taken from a
copy of the old element in which every saved component attribute that some stored
upgrade lists an original for is replaced by that original (the first upgrade listing it
wins); the stored upgrades are rebuilt **without** saved originals, and added only after
the swappable parameter overrides were applied (unless a previous swap state is being
restored), so the new item's originals are its own post-override values. Then the normal
final re-application runs.

**What the exchanged item is made of** (added 2026-12-22, from the item loader):

- Item properties come from the new prefab, except sprite depth and colour, rotation, flips,
  `AllowSwapping`, links, available swaps, the condition percentage and the deconstruction
  mark, which are the old item's. Scale = new prefab scale × (old scale ÷ old prefab scale);
  size = the new sprite at that scale.
- Place: the `origin` point of the old item (from the sprite's top left, scaled, turned with
  the item) and that of the new one coincide; without swap data on both, the top left corner
  stays.
- Components of the same name are matched in order. Only properties that always use instance
  values and those marked for transfer (the turret's targeting, tint and turning settings) are
  taken over, plus wires and contained items. Required items are the new prefab's. Lights are
  matched only when both items have the same number of them.
- `<PreviousSwapState identifier>` elements remember the editable component properties of the
  kinds an item was before, without what upgrades did to them. One for the current kind is
  written while a swap is pending. If there is one for the new kind it is applied first, and
  the parameter overrides of the submarine type are skipped.
- `spawnwithid` of the new item's swap data is put into its container when the swap was bought
  just now (`PurchasedNewSwap`, cleared afterwards).
- When saving, items connected to one with a pending swap get their own: linked items with the
  tag of a `<SwapConnectedItem>`, and, except for turret ammunition sources, items with it that
  its wires lead to.

## 14. Edge cases

| Case | Behaviour |
|---|---|
| Unknown module identifier | structure: console error; item: warning; not applied; Abyssal keeps the element (§9) |
| Module not applicable to the sub (max level 0 for its tier/class) | item upgrade refused; the item keeps its saved (upgraded) attribute values; non-saved properties (e.g. `HasMineralScanner`) come from the prefab |
| Item outside any sub (e.g. a campaign character inventory) | applicability check skipped |
| Level above the sub's maximum | applied as stored |
| Two `<Upgrade>` with the same identifier | levels add up |
| Saved original missing for a property | original = current value at first application (the loaded, already upgraded value if components came first): the upgrade is applied **on top** — the original's behaviour for hand-made files, reproduce |
| Saved original for a property the module no longer has | reset to the saved value with a warning (§7.3) |
| Original text not a number or bool (e.g. `INF`) | treated as a string → result 0 |
| Modifier without prefix and without `%` | result 0 |
| `+2.5%` | parsed as 1 % |
| Integer property | rounded half to even |
| Disabled wall | upgrade applied, no body rebuild until it is re-enabled |
| `DisallowedUpgrades` on a structure | ignored by structure admission |
| Module with no categories | counts as a wall module: accepted by **every** structure, refused by items |
| Category id in `categories` that does not exist | skipped; if none remains, previous row |

## 15. Tick stages (Abyssal)

Upgrades act only at load time (sub load, save load) and, in phase 5, at round start and
on purchase. No per-tick work. Implementation lives in the content loader (modules) and
the submarine loader (application), before the first tick; parallel loading must apply
an entity's upgrades in document order on that entity (entities are independent).

## 16. Worked examples

No `.sub` in the install stores an upgrade, so the examples use hand-made elements on
Humpback items (`Humpback.sub`: tier 2, class `Attack`, `gameversion 1.15.24.0`).

### 16.1 Battery capacity, level 2

Battery saved as `<PowerContainer Capacity="700" MaxRechargeSpeed="500" …/>` with
`<Upgrade identifier="increasebatterycapacity" level="2"><PowerContainer><capacity
value="500"/></PowerContainer></Upgrade>`.

1. Admission: category `batteries` accepts the prefab tag `battery`; Humpback tier 2 →
   max level 2 > 0 → applicable; not disallowed. (Level 2 = the tier-2 maximum; level 3
   would be applied too.)
2. Target `PowerContainer` (one component), reference `capacity` / `+20%`, saved original
   500.
3. `p = 20`: `t = 0.2f × 2 = 0.4f`, `1 + t = 1.4f`, `× 500 = 700.0`. Setter: max(700, 1).
4. Final pass: same. Capacity 700; `MaxRechargeSpeed` untouched (500).
5. Saved back unchanged.

### 16.2 Junction box overvoltage resistance, level 2

`<PowerTransfer OverloadVoltage="2.0400002" FireProbability="0.120000005" …/>` with
originals 1.7 and 0.15:

- `OverloadVoltage = 1.7f × (1 + 0.1f × 2) = 2.0400002` (f32; float text `2.0400002`).
- `FireProbability = 0.15f × (1 + (−0.1f) × 2) = 0.120000005` (f32; float text
  `0.120000005`, not `0.12`: the f32 nearest 0.12 is a different value).
- The `<PowerDistributor>` target finds no component on a vanilla junction box (its
  component is `PowerTransfer`) and adds nothing.

### 16.3 Wall health and crush depth, level 2

A `y_wallwpipes` structure saved with `MaxHealth="75"` (no `CrushDepth` attribute, so the
default 3500) and a hand-made `<Upgrade identifier="increasewallhealth" level="2"/>`
**without** saved originals:

1. Wall module → accepted (no tier check for structures).
2. Originals taken from the current values: 75 and 3500.
3. `MaxHealth = 75 × 1.4 = 105`; `CrushDepth = 3500 × (1 + 0.15f × 2) = 4550` → sub crush
   depth recomputed (min over walls). Bodies rebuilt.
4. Saved as `MaxHealth="105" CrushDepth="4550"` and
   `<Upgrade identifier="increasewallhealth" level="2"><This><maxhealth value="75"/>
   <crushdepth value="3500"/></This></Upgrade>`. Reloading gives the same values.
   Level 6 on a 1000-health wall: `1000 × (1 + 0.2f × 6) = 2200`, crush depth
   `3500 × 1.9f = 6650.0005` (f32).

Had the same upgrade been written on an item before its component elements without
originals, the item path would still be consistent: the first application snapshots the
prefab default, the component load overwrites, the final pass re-applies from the
snapshot.

### 16.4 Mineral scanner on an attack sub

Humpback (class Attack) has no `sonarmonitor`; its `monitors`-category items are one
`navterminal` and one `statusmonitor`. The navigation terminal carries the `Sonar`
component, so the example uses it.

`<Upgrade identifier="enablemineralscanner" level="1"/>` on Humpback's `navterminal`:
max level = 0 (base) with no matching class bonus (Attack) → not applicable → refused and
dropped on save. `HasMineralScanner` is not saved, so it stays the prefab's `false`.

The same element on the `navterminal` of a Scout sub (Dugong, Azimuth, Orca) or a
Transport sub (Camel, Mule) is accepted: max level 1, and the bool modifier sets
`HasMineralScanner` to `true`. On that sub's `statusmonitor` it is also accepted (same
category, same max level), but the item has no `Sonar` component, so it changes nothing
and is kept on save.

### 16.5 Modifier maths (hand-made module)

- `*1.1` at level 3 on 100: `100 × (1.1f × 3) = 330.00003` (not 133.1).
- `+50%` at level 1 on an int property of 3: 4.5 → **4** (half to even); on 5: 7.5 → 8.
- `+0.2` (`healthmultiplier`) at level 2 on 1: `1 + 0.2f × 2 = 1.4` (f32 1.39999998);
  condition keeps its percentage.

## 17. UNVERIFIED (running-game checks)

1. **Load of a hand-made stored upgrade**: copy a vanilla sub, add §16.1 and §16.3
   elements by hand, load in the editor's test mode, read the values with the property
   editor / console; expect the numbers of §16.
2. **Order without originals on items**: put an `<Upgrade>` without children **after**
   the component elements of an item whose saved value is already upgraded; expect the
   upgrade applied on top (double) after load.
3. **Rejected upgrade persistence**: give an attack sub a `enablemineralscanner` element,
   load and save in the original; expect the element gone.
4. **Integer rounding**: a test mod with `amounttofabricate="+50%"` at level 1 on 3;
   expect 4.

## 18. Test plan

Hand-written fixtures only:

1. **Module parsing**: categories and modules with every attribute, defaults
   (`maxlevel` 1), `Override`, `Clear`, invalid element, empty identifier (package
   fails), unknown category ids, the overlap warning.
2. **Max level**: tier 1/2/3 × class Scout/Attack/Transport/Undefined for all vanilla
   modules (§4.5 table), `Set` after `Increase` order, invalid and missing `level`,
   campaign modifiers as hooks (0).
3. **Modifiers**: every form of §5.1 at levels 0, 1, 3 and −1; bools at level 0; `m`
   parse failure (m = v); `ParsePercentage` cases of §5.2; f32 order (§16.5);
   int conversion ties.
4. **Admission**: tag vs identifier vs `allowedupgrades`; prefab vs instance tags;
   `DisallowedUpgrades` by module and by category; wall modules on items and item modules
   on structures; module with no categories.
5. **Load**: §16.1–§16.4 as fixtures (hand-written sub fragments); stacking of two
   elements; saved originals by component name, duplicate component kinds; reset of a
   dropped property; unknown identifier kept verbatim; element order before/after
   components; `isoverride`.
6. **Save round trip**: load → save → load gives identical values and elements (float
   text, `This`, attribute-name case).
7. **Parity (`#[ignore]`, install)**: parse the install's `UpgradeModules.xml` and compare
   with §3.3/§4.5; load a copy of a vanilla sub with injected upgrades in memory (never
   committed) and compare property values with values read from the original (§17 item 1).

## 19. Decisions for the user

None. (The save policy of §9 follows `AGENTS.md` §5.1.)

## 20. Ledger notes (to apply)

`ledger/upgrades.toml`:

- `Barotrauma/BarotraumaShared/SharedSource/Upgrades/UpgradePrefab.cs` → `studying`;
  note "spec: docs/specs/upgrades.md §2–§5, §13.1–13.2 (categories, modules, max level,
  percentages, prices)".
- `Barotrauma/BarotraumaShared/SharedSource/Upgrades/Upgrade.cs` → `studying`;
  note "spec: upgrades.md §5–§7, §9 (modifiers, targets, stored upgrades, save)".
- `Barotrauma/BarotraumaClient/ClientSource/Upgrades/UpgradePrefab.cs` → `studying`;
  note "spec: upgrades.md §10 (decorative sprites; store icon is phase 5)".

Also referenced (entries owned by other ledgers; add a note "upgrades:
docs/specs/upgrades.md §…" where they exist): `S/Map/MapEntity.cs` (§7.4),
`S/Map/Structure.cs` (§7.4, §7.7, §8), `S/Items/Item.cs` (§7.2, §7.6, §13.4),
`C/Items/Item.cs` (§10, §11), `C/Items/ItemPrefab.cs` (§10),
`S/Map/MapEntityPrefab.cs` (§3.2), `S/GameSession/UpgradeManager.cs` (§13, phase 5;
status stays `todo`), `S/ContentManagement/ContentFile/UpgradeModulesFile.cs` (§2).

## 21. Implementation status (Abyssal)

Implemented from this spec only (no reference source read):

- **Content** (`abyssal-content/src/prefabs/upgrades.rs`, in `MapPrefabs::upgrades`): §2
  dispatch (`Override`, `Clear`, container, invalid elements and empty identifiers are
  package errors), §3 categories, §4 modules (all children, merged duplicate targets with a
  warning, empty modifiers warned, the overlap warning, `GetMaxLevel` with the campaign
  values as parameters), §5 `ParsePercentage` and every modifier form in f32 order,
  §13.1–13.2 data (prices with the 1000 default, resource costs). Item prefabs keep
  `<UpgradeOverride>` sprites (`ItemPrefab::upgrade_overrides`); `allowedupgrades` and
  `DisallowedUpgrades` are read from the prefab and instance attributes.
- **Loading** (`abyssal-sim/src/upgrades.rs`, called from the item and structure loaders of
  `submarine.rs`): §7.2–§7.7 and §12. Upgrades act on the **records** before the simulation
  is built: an upgraded component property is written into the item's component element
  (created when the item saved none), `HealthMultiplier` into `Item::health_multiplier`,
  other item-level properties into `Item::upgraded_properties`, a wall's `MaxHealth` and
  `CrushDepth` into `Structure`; every system then reads the upgraded value through its own
  load path and setters. Document order is reproduced: an upgrade without saved originals
  takes the value of a component element only if that element came earlier; the final
  re-application pass runs after all children. Stacking, reset of dropped properties,
  admission (§3.2, §7.4) with the sub's tier and class (`SubContext::from_root`), level not
  clamped, bool modifiers at level 0, ties-to-even for int properties.
- **Saving** (§9): `UpgradeEntry::to_element`; the simulation keeps the entries
  (`sim/upgrades.rs`, `EntityUpgrades`) and writes them with `Simulation::save_upgrades`.
  Unknown modules are kept verbatim in place; unknown attributes and non-target children of
  a known `<Upgrade>` are kept; refused upgrades are dropped.
- Also: `upgrades::crush_depth` (the sub's crush depth, min over walls with a body that are
  not indestructible), `upgrades::decorative_sprites` (§10 list per item).
- Tests: content unit tests (parsing, max levels, percentages, modifier forms, §16.5),
  `abyssal-sim/tests/upgrades.rs` (§16.1–§16.4, admission, stacking, order, dropped
  properties, health multiplier, save → load round trip), install tests
  `abyssal-content/tests/decals_upgrades_install.rs` (§3.3, §4.5 tables: every vanilla
  module's max level per tier and class) and `abyssal-sim/tests/decals_upgrades_install.rs`
  (upgrades injected into Humpback in memory apply in the simulation and survive a save →
  load round trip).

Deviations and gaps:

- Property lookup (§6.2): the original finds any serializable property; Abyssal knows the
  property when the saved element, the prefab element or the table of §8 defaults has it.
  A property found nowhere is reported as missing (the original would use its code
  default). Types come from the §8 table, else they are inferred from the text (bool,
  float, text). Setter clamps are those of §8 (`FuelConsumptionRate`: NaN and ±∞
  ignored, else `max(0, v)`). Defaults the §8 table leaves open: `MaxPowerOutput` 10 000,
  `FuelConsumptionRate` 0.2, `OverloadVoltage` 2.0.
- A non-numeric property (vector, colour, string) is left unchanged with a warning (§5.1:
  the original throws).
- Decorative sprites of upgrades (§10) are listed by `upgrades::decorative_sprites` but the
  scene builder does not draw them yet (vanilla has none).
- The store, purchases, pending upgrades, the round-start application with its sanity check and
  item swaps (§13) are implemented since 2026-12-22 (`abyssal-world/src/services/refit/`,
  `campaign-ui/03-upgrades-shipyard.md` status).
- Not implemented: the network reader (§11), `maxupgrades`, the perk and talent sources, the
  wall-module statics (§4.4).

Spec answers to the implementer's questions (2026-12-21), with the code changes they need:

- §8 defaults filled from the reference: `MaxPowerOutput` 10000, `FuelConsumptionRate` 0.2,
  `OverloadVoltage` 2.0. These match the values the code already uses. **Code change**:
  add the `FuelConsumptionRate` setter rule (a non-finite value is ignored, else
  `max(0, value)`) to the setter clamps.
- §16.4 rewritten: Humpback's sonar is in its `navterminal`, and Humpback has no
  `sonarmonitor`. **Test change**: the §16.4 test must put the upgrade on the
  `navterminal`. It should also cover the accepted case on a Scout/Transport `navterminal`
  (`HasMineralScanner` = true) and the accepted no-op on a `statusmonitor` (kept on save).

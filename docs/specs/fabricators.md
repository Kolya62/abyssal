# Fabricators and deconstructors (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the recipe data of
items (`<Fabricate>`, `<Deconstruct>`), the `Fabricator` and `Deconstructor` item
components (state, ingredients, timing, power, outputs, saving, network), the vanilla
devices built on them (fabricator, medical fabricator, deconstructor, research station,
vending machine, Home & Harbor workstations) and the code-built contents of their two
interfaces. Talents and recipe unlocks are in `talents/`: they appear here only as hooks
(§10).

Written in our own words; no code copied. "Derived" = follows from reading the
reference source; nothing has been compared with the running game yet (open points:
§15).

Related: `inventory.md` ("INV": stacks §3, prefab probes §3.5, locking §11, spawner
§10.2, combine §9), `item-containers.md` ("IC": the two containers, `removecontaineditemsondeconstruct`),
`power.md` (voltage §4.2, has power and overvoltage §5.2), `repair.md` (deterioration
"in use" §4.1, last-active time, tinkering §7.11, power adjustment), `interaction.md`
(select/pick §6, interface boundary §14, deconstructor `Controller` §9), `status-effects.md`
(`OnActive`, `OnDeconstructing`, `OnDeconstructed`, `InWater`), `world-audio.md` (looping
`OnActive` sounds, `RelativeVoltage` volume), `map-entity-prefabs.md` (prefab elements,
categories §1.6, decorative sprites §4.7), `content-packages.md` §5.3 (variant merge),
`xml-reading.md` (§4.8 identifier hash, invariant number format), `random.md` (streams,
weighted pick §3.5), `level-resources.md` Appendix A (the runtime's unstable list sort),
`gui-layout.md` ("GL"), `ui-style.md`, `inventory-hud.md` ("HUD": slot grids §3.1,
window placement §4.3), `machine-interfaces.md` (in progress by another session: outer
frame, placement, dragging), `character-info.md` (in progress: skills, skill gain),
`game-loop.md` (component update only while active, spawner stage).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`, `L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Items/Components/Machines/Fabricator.cs`, `C/Items/Components/Machines/Fabricator.cs`,
  `V/Items/Components/Machines/Fabricator.cs`
- `S/Items/Components/Machines/Deconstructor.cs`, `C/Items/Components/Machines/Deconstructor.cs`,
  `V/Items/Components/Machines/Deconstructor.cs`
- `S/Items/ItemPrefab.cs` (`DeconstructItem`, `FabricationRecipe`, `RequiredItem*`, the
  `<Deconstruct>`/`<Fabricate>` parsing, variant warnings)
- `S/Items/Components/LinkedControllerCharacterComponent.cs` (characters put into the
  deconstructor)
- `S/Items/Components/Power/Powered.cs` (voltage, has power, overvoltage cap, default
  consumption), `S/Items/Components/Repairable.cs` (last-active time, tinkering)
- `S/Items/ItemStatManager.cs` (item talent stats), `S/Characters/SkillSettings.cs`,
  `S/Characters/CharacterInfo.cs` (`ApplySkillGain`)
- `S/Items/Inventory.cs` (`LastOrDefault`, `AllItems` order), `S/Map/MapEntity.cs`
  (`linkedTo` from saved links), `S/Utils/ToolBox.cs` (`SelectWeightedRandom`,
  `SecondsToReadableTime`), `L/Utils/ToolBoxCore.cs` (string → uint32 hash),
  `L/Utils/Identifier.cs` (process-randomized hash), `S/Prefabs/PrefabCollection.cs`
  (prefab enumeration), `L/Extensions/EnumExtensions.cs` (`GetIndividualFlags`),
  `C/GUI/RectTransform.cs` (`SortChildren` = list sort)
- `S/Characters/Talents/Abilities/CharacterAbilityRemoveRandomIngredient.cs`,
  `S/Events/EventActions/WaitForItemFabricatedAction.cs`,
  `S/Characters/AI/Objectives/AIObjectiveDeconstructItem(s).cs` (hooks only)
- Build: `Barotrauma/BarotraumaClient/LinuxClient.csproj` (`InvariantGlobalization`);
  install `Barotrauma.runtimeconfig.json` (`System.Globalization.Invariant: true`).
- .NET 8 runtime (behaviour of `ImmutableDictionary` enumeration, `List<T>.Sort`,
  invariant-mode string comparison, `float.ToString()`), as used by the shipped build.
- Install data: `Content/Items/Fabricators/fabricators.xml`, `Content/Items/Genetic/genetic.xml`,
  `Content/Items/Legacy/legacyfabricators.xml`, `Content/Map/Outposts/OutpostItems.xml`,
  `Content/Upgrades/UpgradeModules.xml`, `Content/Items/Tools/tools.xml` (welding fuel
  tank), `Content/Items/Materials/materials.xml` (scrap), `Content/Items/CreatureLoot/creatureloot.xml`
  (`unidentifiedbiologicalmaterial`), `Content/SkillSettings.xml`, `Content/UI/style.xml`,
  `Content/Submarines/Humpback.sub`, `DLC/Home & Harbor/Content/Items/{DescendantDevices,Workstations,PowerItems}.xml`;
  survey of every `<Fabricate>` and `<Deconstruct>` element in vanilla + Home & Harbor
  item XML (§1.8, §2.4).

---

## 0. Terms

- **Recipe**: one `<Fabricate>` element of an item prefab; its **target** is that prefab.
- **Fabricator**: an item with a `Fabricator` component; **deconstructor**: an item with a
  `Deconstructor` component. Both use the item's first `ItemContainer` as **input** and
  the second as **output** (§3.3, §4.2).
- **Authority**: single player or server. **[client]**: multiplayer client only.
- `H` = the target prefab's `health` (max condition of a fresh item without quality).
- Condition **percentage** of an item = condition ÷ max condition × 100.
- Times are seconds; one tick is 1/60 s (`game-loop.md`); floats are 32-bit unless noted.

---

## 1. Recipe data (`<Fabricate>`)

### 1.1 Elements

Children of an item prefab named `Fabricate`, `Fabricable` or `FabricableItem`
(case-insensitive) each define one recipe; an item may have several. A recipe element
inside the **fabricator's** component element (`<FabricableItem>` under `<Fabricator>`)
is an old format: error "recipes belong to the craftable item", and it is ignored.

### 1.2 Recipe attributes

| Attribute | Type, default | Meaning |
|---|---|---|
| `suitablefabricators` | identifier list, empty | Fabricators that offer the recipe: matches a fabricator item's identifier or any of its tags. Empty = every fabricator. |
| `requiredtime` | float, 1 | Base fabrication time (s). |
| `requiredmoney` | int, 0 | Price; > 0 makes it a purchase (§3.7, §3.11). |
| `outcondition` | float, 1 | Condition fraction of the output. > 1 → warning (kept). |
| `amount` | int, 1 | Output items per fabrication. |
| `requiresrecipe` | bool, false | Needs an unlocked recipe (§3.7, §10). |
| `hideifnorecipe` | bool, false | Interface: hide the row when nobody has the recipe (§8.4). |
| `fabricationlimit` | int, −1 | Default for both limits below. |
| `fabricationlimitmin`, `fabricationlimitmax` | int, = `fabricationlimit` | Per-fabricator stock: max ≥ 0 enables a limit drawn uniformly from [min, max] (§3.2). |
| `quality` | int, absent | Fixed output quality; absent = skill/talent based (§3.12). |
| `hidefornontraitors` | bool, false | Only traitors see and can fabricate it. |
| `movetoslot` | `InvSlotType`, `None` | After spawning, try to put the output into the user's inventory in that slot type. |
| `displayname` | identifier, empty | Row name: text `DisplayName.<value>` with `[itemname]` = the target's name; empty = the target's name. |

Attribute names are case-insensitive (`xml-reading.md`). Numbers use the invariant format.

### 1.3 Required items

Child elements named `RequiredItem` or `Item` (case-insensitive) are ingredients; every
other child name except `RequiredSkill` is ignored.

| Attribute | Type, default | Meaning |
|---|---|---|
| `identifier` | identifier | A specific prefab. |
| `tag` | identifier | Any prefab with that tag (used only if `identifier` is empty). |
| `amount` (alias `count`, `count` wins) | int, 1 | How many items. |
| `mincondition` | float, **1** | Lowest acceptable condition fraction. |
| `maxcondition` | float, **1** | Highest acceptable condition fraction. |
| `usecondition` | bool, true | See §3.11 step 4 (partial consumption). |
| `defaultitem` | identifier, empty | Tag requirements: the prefab whose icon the input slot shows (§8.5). |
| `description`, `header` | text ids, empty | Tooltip overrides for the input slot (§8.5). |
| `name` | — | Old format: error, element skipped. |

- Neither `identifier` nor `tag` → error, element skipped.
- **Merging**: an element whose identifier (or tag) and min/max condition (nearly equal,
  `NearlyEqual` tolerance) match an earlier requirement of the same kind replaces it: the
  earlier one is **removed** and a new one with the summed amount is **appended** at the
  end (this changes the order, and so the hash, §1.5). Identifier and tag requirements
  never merge with each other.
- **Final order**: identifier requirements first, then tag requirements, each group in
  the order produced above (stable).
- **Condition test** for an item with percentage `p`: `p`/100 nearly equal to min or to
  max → suitable; otherwise suitable iff min ≤ `p`/100 ≤ max. With the defaults (1, 1)
  only full items are suitable. Recycling recipes use `usecondition="false"`,
  `mincondition="0"`, `maxcondition="0.1"` (an empty tank or ≤ 10 %).
- **Matching** an item: identifier requirements match the item's prefab identifier
  (resolved prefab's identifier when the prefab exists, else the written one); tag
  requirements match any item having the tag.
- **Candidate prefabs** of a requirement: identifier → the prefab with that identifier
  (if none, a prefab whose name matches, `map-entity-prefabs.md` §1.7 lookup); tag → all
  item prefabs with the tag, in prefab-collection order (§1.7). Recomputed when the set
  of enabled packages changes.
- Numeric id of a requirement: identifier → uint32 hash of the identifier (lowercased,
  `xml-reading.md` §4.8, without the collision bump); tag → the same hash of the string
  `tag:<tag>`.

### 1.4 Required skills

`RequiredSkill` children: `identifier` (skill), `level` (read as an **integer**, default
0). A `name` attribute is the old format: error, element skipped. Order kept.

### 1.5 Recipe hash

Each recipe gets a uint32 hash used as its key everywhere (fabricator dictionaries,
network, fabrication limits). Input string, invariant culture, fields joined by `|`:

1. `amount` (integer);
2. the target identifier's uint32 hash (decimal);
3. `requiredtime` formatted with the runtime's default float formatting (shortest
   round-trip: `10`, `5`, `0.5`);
4. `requiresrecipe` as `True`/`False`;
5. the required items in final order, each as `<numeric id>:<amount>`, all joined by `:`
   (so `id1:amt1:id2:amt2`; empty when there are none);
6. the required skills, each `<skill identifier as written>:<level>`, joined by `:`.

Hash = the string → uint32 function of `xml-reading.md` §4.8 (MD5, rotate-left-5/XOR),
applied to the string **as is** (not lowercased); a result of 0 becomes 1. The money,
limits, condition range, quality, display name and suitable fabricators are **not**
part of the hash.

Duplicate hashes within one prefab: warning ("identical, duplicate recipes"), the later
recipe is not added to the prefab's recipe table (but it was counted). The warning names
the parent's package when the prefab is a variant of a non-vanilla item.

### 1.6 Variants and overrides

Recipes come from the merged XML of a variant (`content-packages.md` §5.3): the n-th
`<Fabricate>` of the variant merges with the n-th of the parent; inside it the n-th
`<RequiredItem>` merges with the n-th `<RequiredItem>` (attributes of the variant win,
so overriding only `identifier` keeps the parent's `amount`); extra elements are
appended; an **empty** `<RequiredItem/>` (no attributes, no children) deletes the
parent's n-th requirement — the intended way to drop inherited ingredients. During the
merge the loader warns (no effect on the result):

- a variant that defines its own `<RequiredItem>` elements inherits an extra
  requirement from the parent (`x<amount> "<identifier>"`);
- the parent requires more than 1 of an item and the variant overrides only the
  identifier, not `amount`;
- parent `<Deconstruct>` uses `<Item>` and the variant `<RequiredItem>` or vice versa.

Overrides (`<Override>`) replace the whole prefab, recipes included. 33 vanilla
variants define their own `<Fabricate>`.

### 1.7 Prefab collection order

"Prefab-collection order" is the enumeration order of the item prefab collection. In the
original it is the order of a concurrent hash map keyed by identifiers whose hash codes
are **randomized per process** (case-insensitive string hashing), so it differs between
runs. Every observable use of it (§3.7 tie-breaking among tag candidates, §8.5 icon
cycling and tooltip order, §3.2 which of two duplicate recipes errors) is therefore
unspecified in the original. **Abyssal**: load order of the prefabs (any fixed order
reproduces some run of the original).

### 1.8 Vanilla survey (1.15.40.0 + Home & Harbor)

**Counting rule.** A fabricator's effective recipe list is its table (§3.2): every recipe
of every item prefab **after variant merging** (§1.6, `content-packages.md` §5.3) and
overrides, whose suitable fabricators name the fabricator's identifier or one of its tags,
whose requirements all have a candidate prefab, and whose hash is not already in the
table. Raw `<Fabricate>` elements in the files are **not** recipes: an empty
`<Fabricate/>` in a variant deletes the parent's recipe at that position, a variant's
non-empty `<Fabricate>` merges into the parent's (often without its own
`suitablefabricators`), and a variant without `<Fabricate>` inherits all of the parent's.
Counting raw elements (with an absent `suitablefabricators` read as "every fabricator")
overcounts; the numbers below are on merged prefabs.

Merged, vanilla + H&H: 434 recipes on 365 items (303 with one recipe, 58 with two, 1 with
three — `weldingfueltank` —, 3 with four: `depletedfuel`, `grainbowlmeat`, `potroast`).
Raw files hold 14 empty `<Fabricate/>` elements (all in variants). Every merged recipe has
`suitablefabricators`. Attributes: `requiredtime` 433, `requiresrecipe` 157,
`displayname` 65, `amount` 47 (values 1–12), `requiredmoney` and
`fabricationlimitmin/max` 14 (all `vendingmachine`), `quality` 3, `movetoslot` 2
(`Any`), `hidefornontraitors` 2, `outcondition` 2 (`oxygentank` 0.0, `oxygenitetank`
1.0). Children: `RequiredItem` 965, `RequiredSkill` 321, `Item` 12. Requirement
attributes: `identifier` 836, `amount` 329, `tag` 144, `description` 138,
`mincondition`/`usecondition` 51, `maxcondition` 49, `header` 31, `defaultitem` 30,
`count` 10. Suitable fabricators: `fabricator` 284 (+14 with `electricianfabricator`, +1
with `medicalfabricator`), `descendantfabricator` 46, `medicalfabricator` 43,
`chefsworkstation` 31, `vendingmachine` 14, `biofuelfabricator` 1.

Table sizes (no recipe is dropped by §3.2 steps 2–3 in vanilla): `fabricator` **285**
vanilla / **299** with H&H; `medicalfabricator` **43** / **44**.

---

## 2. Deconstruction data (`<Deconstruct>`)

### 2.1 Element

A `<Deconstruct>` child of an item prefab makes the prefab deconstructable
(`AllowDeconstruct`; items without the element pass through the deconstructor, §4.7). If
several exist, the last one's attributes win and all their outputs accumulate.

| Attribute | Type, default | Meaning |
|---|---|---|
| `time` | float, 1 | Base deconstruction time (s). Prefabs without the element also have 1. |
| `timeinoutposts` | float, = `time` | Used when the deconstructor is in an outpost submarine. |
| `chooserandom` | bool, false | Pick `amount` distinct outputs at random (§4.6). |
| `amount` | int, 1 | Number of random picks; clamped to the number of outputs. |
| `requireddeconstructor` | identifier list | Default for the outputs' attribute of the same name. |

### 2.2 Outputs

**Every** child element is an output, whatever its name (`Item` normally; one vanilla
item, `seedbag`, uses `RequiredItem`, which works the same). A `name` attribute → error,
skipped; empty `identifier` → error, skipped.

| Attribute | Type, default | Meaning |
|---|---|---|
| `identifier` | identifier | Output prefab (looked up at processing time; unknown → error then, §4.6). |
| `amount` | int, 1 | Items per output. |
| `mincondition` | float, −0.1 | Output skipped when the input's condition fraction < this. |
| `maxcondition` | float, 1 | Output skipped when the input's condition fraction > this. |
| `outconditionmin`, `outconditionmax` | float, = `outcondition` (default 1) | Output condition fraction range. |
| `copycondition` | bool, false | Output condition = input fraction × prefab health × `outconditionmax`. |
| `commonness` | float, 1 | Weight for `chooserandom`. |
| `requireddeconstructor` | identifier list, = parent's, else `deconstructor` | Deconstructors (identifier or tag) that produce it; an explicitly empty list = any. |
| `requiredotheritem` | identifier list, empty | Another input item (identifier or tag) must be present (research station). |
| `activatebuttontext`, `infotext`, `infotextonotheritemmissing` | text ids | Interface texts (§9). |

The condition window is therefore inclusive at both ends (input fraction exactly equal
to `mincondition` or `maxcondition` passes). Unknown attributes (one vanilla output has
`multiplier="5"`) are ignored.

### 2.3 Validity for a deconstructor

An output is valid for deconstructor item `D` when its required-deconstructor list is
empty or any entry equals `D`'s identifier or one of `D`'s tags. With the default list
(`deconstructor`), only items tagged `deconstructor` (vanilla and Descendant
deconstructors) produce it; the research station (`geneticresearchstation`) does not.

### 2.4 Vanilla survey

Counted on merged prefabs, as in §1.8 (variants inherit and merge `<Deconstruct>`), vanilla
+ H&H: 652 elements. `time`: 10 (298), 5 (97), 20 (85), 0.5 (68), 15 (44), 30 (30), 1
(9), 35 (9), 40 (7), 2 (2), 25 (2), 45 (1). `chooserandom` 5 items (`scrap` amount 2 of
9, `diversremains` 2 of 5, `brokendivingsuit` 1 of 4, `geneticmaterial_unresearched` 1 of
36, `alienblueprint` 1 of 3); `requireddeconstructor` on the element 14 (the genetic
items, most of them inherited by variants, and the alien blueprint); `timeinoutposts` 1
(`unidentifiedbiologicalmaterial`, 40/60 s, no outputs). Output attributes: `identifier`
1030, `amount` 101, `mincondition` 82, `commonness` 57, `activatebuttontext` / `infotext`
51, `requiredotheritem` / `infotextonotheritemmissing` 48, `outconditionmin/max` 36,
`copycondition` 10, `multiplier` 1 (ignored, §2.2).

---

## 3. The `Fabricator` component

A powered component (`power.md`). It does **not** use the generic powered update or the
generic "in use" deterioration rule (it never counts as in use itself; it writes the
`Repairable` last-active time instead, §3.10).

### 3.1 Attributes

| Property | Default | Saved | Notes |
|---|---|---|---|
| `fabricationspeed` | 1 | yes (editable, range 0.1–1000) | Divides the time (§3.8). Upgrades change it (§10). |
| `skillrequirementmultiplier` | 1 | yes | Scales required skill levels in §3.8 and the interface. |
| `amounttofabricate` | 1 | yes | Clamped to 1..99 on every write. |
| `powerconsumption`, `minvoltage` | 0, 0.5 | yes | Powered (`power.md` §2.2). Vanilla 500 kW. |
| `createbuttontext` | `FabricatorCreate` | yes, client | Text id of the start button. |
| `fabricationlimitreachedtext` | `vendingmachine.outofstock` | yes, client | Text id shown on sold-out rows. |
| `showsortbydropdown`, `showavailableonlytickbox`, `showcategorybuttons` | true | no, client | Interface parts (§8). |

Child elements of the component: `<GuiFrame>` (interface frame), `<sound>` and
`<poweronsound>` (`world-audio.md`), `<StatusEffect>` (vanilla: `InWater`, condition
−0.5, applied by the generic item rules).

### 3.2 Creation: the recipe table of one fabricator

When the component is created, for every item prefab (collection order) and every recipe
in that prefab's table:

1. if the recipe has suitable fabricators and none equals this item's identifier or one
   of its tags → skip;
2. if any requirement has no candidate prefab → error "could not find the ingredient",
   skip the recipe;
3. if the table already has the hash → error "duplicate recipe in <other target>", skip;
4. add; if `fabricationlimitmax` ≥ 0, draw the limit = uniform integer in [min, max]
   (inclusive) from the **unsynced** stream (`random.md` §3.3) and store it by hash.

The table is an immutable hash map keyed by the hash. Its enumeration order — which is
the initial order of the interface rows (§8.4) and the order of the save lookup (§3.16)
— is **ascending by the hash reinterpreted as a signed 32-bit integer** (the runtime's
immutable dictionary keeps entries in a balanced tree ordered by the key's hash code,
and a uint's hash code is its bit pattern as an int). Limits are not saved: they are
redrawn whenever the item is created or loaded (vending machines restock each round).

Tutorials may later restrict the table to a list of target identifiers (then the rows
are rebuilt) — tutorial hook.

### 3.3 Item loaded

Input = the item's first `ItemContainer`, output = its second. Fewer than two → error
"must have two ItemContainer components" and the component stays without containers
(**Abyssal**: the component is disabled; the original would fail on first use). Each
recipe with more requirements than the input capacity → error (kept). **[client]**
builds the interface (§8).

### 3.4 State

- **state**: Stopped (0), Active (1), Paused (2); on the server every change also
  increments a server event counter and creates a component event (§3.17).
- fabricated recipe (none when idle), user (character or none), required time, time
  until ready, progress = (required − remaining) ÷ required (0 when idle), has power
  (cached), amount remaining (0..99), chosen ingredients, available ingredients (map
  prefab identifier → ordered item list), linked inventories, refresh timer.
- Constants: refresh interval 1 s; tinkering speed factor 2.5; amount max 99.

### 3.5 Available ingredients (refresh)

Done at start, at completion, every 1 s while active (§3.10), and **[client]** every 1 s
while the interface is open and idle (§8.8). "User" = the fabricating user; **[client]**
when there is none, the controlled character.

1. Item list := all items of the input inventory (INV §2.1 order: slots, then stack
   order).
2. For each item linked to the fabricator (`linkedTo`, in link order) that has an
   `ItemContainer`: skip it if there is a user and the container's *has required items*
   fails for that user (locked cabinets, `interaction.md` §3.8, no message); if that
   linked item has a `Deconstructor`, use the deconstructor's **output** container
   instead; add the inventory to the linked inventories and append its items.
3. Expand containers: walk the list by index while appending; for each item that has an
   `ItemContainer`, append the items of its **first** container's inventory. This
   recurses to any depth, but only over the items gathered so far.
4. If the user has an inventory and has **this** fabricator selected: append the user's
   inventory items (not expanded: items inside bags or toolbelts in the user's inventory
   are not available) and add it to the linked inventories.
5. For every character (character list order) whose selected item's own inventory is a
   linked inventory and whose inventory is not yet linked: append its inventory items and
   link it (someone standing at a linked cabinet).
6. Group by prefab identifier (first appearance order), then sort each group (§3.6).

Note: links come from the item's own `linked` attribute in the `.sub`
(`submarine-format.md`); links made in the editor are stored on both items, links
written on one side only work in that direction.

### 3.6 Ingredient order

Stable sort by, in order:
1. container priority, **descending**: in the fabricator's input inventory 3, in any
   character inventory 2, elsewhere 1;
2. the prefab's default price, ascending (no price → 0);
3. condition, ascending (non-finite → 0);
4. index of the slot in its parent inventory, **descending** (no parent → 0).

So the input container is used first, cheap and worn items before expensive and full
ones, and later slots first.

### 3.7 Can a recipe be fabricated (by a character)

False when any of:
1. the recipe requires an unlocked recipe and there is a character and nobody qualifies:
   the character has it, or (single player) any crew character has it, or (multiplayer)
   any **bot** crew character has it (§10). Without a character the check passes;
2. `hidefornontraitors` and the character is not a traitor (or none);
3. `requiredmoney` > 0 and: multiplayer campaign → the using client cannot afford it
   (campaign wallet rules); single-player campaign → bank balance < price; any other
   mode → always false;
4. the recipe has a limit ≤ 0;
5. the ingredient check fails.

**Ingredient check** (greedy, no backtracking):
- flexibility of a candidate prefab := number of requirements of this recipe whose
  candidates include it;
- requirements are processed in order of (number of candidate prefabs ascending, then
  amount descending), stable;
- for each requirement, its candidate prefabs in order of (flexibility ascending, then
  available item count descending), stable over the candidate order (§1.7); for each
  prefab, its available items in §3.6 order: skip items already used by an earlier
  requirement; an item whose condition passes the requirement's test is marked used and
  counted; when the count reaches the amount the requirement is satisfied;
- all requirements satisfied → true. A requirement that runs out → false (later ones are
  not checked).

### 3.8 Required time

- **Degree of success** `d` for a character and the recipe's skills: no skills → 0.5;
  no character → 0; else the **minimum** over the skills of
  (character skill level − level × `skillrequirementmultiplier` + 100) ÷ 2 ÷ 100
  (skill levels include temporary modifiers, character spec). Unclamped.
- `t` := `d`² if `d` < 0.5, else 2 × `d`. Note the jump at 0.5: `d` = 0.49 → 0.2401,
  `d` = 0.5 → 1.
- time := `requiredtime` ÷ (`fabricationspeed` × item talent multiplier for
  fabrication speed, §10) ÷ clamp(`t`, 0.01, 2).
- If the user has character info: time ÷= 1 + Σ over the target's tags of the user's
  saved stat `FabricationSpeed` for that tag (talents; 0 without).

So a recipe without skills takes exactly `requiredtime` ÷ speed; a character at the
requirement takes the same; 50 points above halves it (cap at `d` = 1); below the
requirement it grows quadratically (up to 100×).

### 3.9 Start fabricating (recipe, user)

Requested by the interface (§8.7), by a client event (§3.17), by the save loader
(§3.16) or by the repeat rule (§3.11 step 11). Steps:

1. No recipe → nothing. If the output inventory cannot probably take the target with
   condition `outcondition` × `H` (INV §3.5) → nothing (the interface flashes the output
   slot red, §8.7).
2. Active := true (the item then updates the component every tick); user := user;
   fabricated recipe := recipe; refresh ingredients (§3.5).
3. **[client]** disable the recipe list and the amount slider; refresh the button text.
4. Authority: **move ingredients into the input** (below).
5. Required time := §3.8 for this user; time until ready := required time.
6. Lock the input and output inventories (INV §11).
7. Authority: state := Active. Server log "started fabricating" (with a user, not for
   repeats, and only when the price is 0 — purchases are never logged; the purchase
   branch of the log is unreachable).

**Moving ingredients**: chosen := empty; candidates := for each requirement, for each
candidate prefab, the available items of that prefab that pass the condition test,
concatenated, then sorted again by §3.6 (duplicates possible when an item matches two
requirements). For each requirement, `amount` times: take the first candidate that
matches the requirement and is not chosen; if it is not already in the input inventory:
if the input cannot take it (INV §4), drop the first input item that is not chosen
(`dropper` none, falls out at the fabricator); then put it into the input (no user);
add it to chosen. Then refresh ingredients again. (A put that still fails leaves the
item where it was; it is nonetheless chosen.)

### 3.10 Update (every tick while active)

1. Refresh timer: when ≤ 0 refresh ingredients and reset to 1 s; then subtract dt.
2. Authority: if no recipe or §3.7 fails for the user → cancel (§3.13), stop.
3. Progress := (required − remaining) ÷ required (0 without a recipe).
4. Power: **[client]** has power := state ≠ Paused; without it stop here. Authority:
   has power := voltage ≥ min voltage (`power.md` §5.2; min voltage reads 0 when the
   consumption ≤ 0, and voltage reads 1 for such devices); without it state := Paused and
   stop; else state := Active.
5. Tinkering: if the item has a `Repairable`, set its last-active time to now + 10 s
   (deterioration, `repair.md` §4.1); tinkering strength := its strength when it is
   tinkering (`repair.md` §7.11), else 0.
6. Apply the component's own `OnActive` status effects with dt.
7. While a level is being generated → stop (no progress).
8. Remaining −= dt × (1 + 2.5 × tinkering strength) × min(`powerconsumption` ≤ 0 ? 1 :
   voltage, 2). The `powerconsumption` tested is the configured value.
9. Authority: if any chosen ingredient has been removed from the world → cancel, clear
   chosen (the update continues).
10. **[client]** refresh the required-time text (§8.6).
11. If remaining ≤ 0 → complete (§3.11).

A broken fabricator (condition ≤ 0) is not updated at all (`repair.md` §6): it keeps
its state, recipe, locks and power draw, makes no progress and resumes when repaired.

### 3.11 Completion

1. Refresh ingredients; if no recipe or §3.7 fails → cancel, stop. (This runs on clients
   too: a client whose view says "cannot" cancels locally; otherwise it does nothing and
   repeats this every tick until the server's event arrives.)
2. Price > 0: without a user → stop (nothing happens; the step repeats every tick).
   Multiplayer campaign (server): the using client pays through the campaign purchase
   rule, or the user's wallet is debited when no client controls the user. Single-player
   campaign: the bank pays. (Clients do not pay.)
3. The rest is authority only.
4. Choose ingredients: candidates as in §3.9 (sorted again); for each requirement,
   `amount` times, the first matching unchosen candidate:
   - stolen flag of the outputs |= candidate stolen during round; "allow stealing" of the
     outputs := false if any candidate disallows stealing;
   - **partial use**: if `usecondition` and the candidate's percentage − `mincondition`
     × 100 > 0: its condition −= `H_ingredient` × `mincondition` and it is **not**
     consumed (with the default min 1, a full item has percentage − 100 = 0, so it is
     consumed; only items above 100 % or requirements with min < 1 and `usecondition`
     true are drained instead). Stop looking for this unit;
   - otherwise, if it has an own inventory: each contained item is removed (spawner
     removal) when the candidate's first container has `removecontaineditemsondeconstruct`,
     else dropped;
   - add it to chosen.
5. Talent hook "fabrication ingredients" (may change the list, e.g. remove one at
   random, §10). Each listed item is queued for removal (entity spawner) and removed
   from the input inventory.
6. Fitting := how many targets the output can take with condition `outcondition` × `H`
   (INV §3.5, inventory-wide).
7. Amount := `amount`; quality: the recipe's `quality` if set; else, with a user that has
   character info: talent hooks "ally fabricated amount" (each friendly crew member) and
   "fabricated amount" (user) may change the amount; quality := §3.12 (rolled for
   non-stackable targets, deterministic for stackable ones); else 0. Amount :=
   truncate(amount value).
8. Limit: if the recipe has a limit: amount > limit → amount := limit, limit := 0; else
   limit −= amount.
9. For i in 0..amount: queue a spawn (entity spawner, INV §10.2) of the target with
   condition `H` × `outcondition` and the quality — into the output inventory while
   i < fitting, else at the fabricator's position in its submarine. When spawned:
   Wi-Fi components get the user's team (or the submarine's when there is no user;
   none → unchanged); if the recipe has a `movetoslot`, try to put it into the user's
   inventory in that slot type; event hook "item fabricated" (event actions,
   `OnItemFabricated`); quality := quality; stolen/allow-stealing flags as above;
   condition := max condition × `outcondition` (max condition includes quality bonuses).
   Vanilla content: 5 % of vanilla targets send an analytics event (Abyssal: no).
10. Skill gain: if the user has info and is not removed, for each required skill:
    gain := level × `SkillIncreasePerFabricatorRequiredSkill` (install value 2, × 5
    outside campaigns: `SingleRoundSkillGainMultiplier`), talent hook "fabrication skill
    gain", then the character's skill-gain rule (`character-info.md`: divided by max(skill,
    15)^1.5, capped at 2, further multipliers there).
11. Remember recipe and user; cancel (§3.13); amount remaining −= 1; if it is still > 0
    and §3.7 passes for the remembered user → start again (§3.9, no server log).

### 3.12 Quality of the output

Only targets with a `<Quality>` child element get quality; otherwise 0.

1. Base := truncate(the user's stat `IncreaseFabricationQuality` + Σ over the target's
   tags of the saved stat of that name for the tag + the saved stat for the target's
   identifier when the identifier is not among its tags). Talents; 0 without.
2. Bonus chances, walking the recipe's skills in order with the user's level `L` and the
   skill's **unscaled** level `r`:
   - if `L` < 50 → stop the walk;
   - +1 chance := clamp((`L` − lerp(`r`, 100, 0.2)) ÷ (100 − lerp(`r`, 100, 0.2)) × 100,
     0, 100); keep the **smallest** over the skills seen;
   - if `L` ≥ 75: +2 chance := same with lerp(`r`, 125, 0.4); keep the smallest; else
     stop the walk.
   No skills → both 0.
3. Non-stackable target (`maxstacksize` ≤ 1): roll on the **unsynced** stream with
   **integer** draws in 0..99 (`random.md` §3.3 int range): +1 if the +1 chance ≥ the
   draw, and only then +1 more if the +2 chance ≥ a second draw. Quirk: a chance of 0
   still succeeds when the draw is 0, so every non-stackable fabrication rolls +1 with
   at least 1 % probability (and +2 with 0.01 %), even with skills below 50. (It also
   rolls for targets without `<Quality>` — base 0, chances 0 — but the value is then
   ignored: an item without a quality component has quality 0. Users without character
   info get quality 0 with no draw, §3.11 step 7.) Stackable target:
   no roll; +1 if the +1 chance > 0, and +1 more if also the +2 chance > 0. Quality is
   clamped by the item's quality component (quality spec).
4. The interface shows the "real" chances: total +1 = clamp(p1 × (100 − p2) ÷ 100),
   total +2 = clamp(p1 × p2 ÷ 100) (§8.6).

### 3.13 Cancel

Active := false; user := none; current consumption := 0; progress := 0; remaining := 0;
**[client]** refresh the time text; unlock both inventories; authority: state :=
Stopped; then, if there was a recipe: server log "cancelled" (with a user); **[client]**
enable the list and the slider (slider only when its max text is enabled), refresh the
button text; recipe := none.

### 3.14 Power consumption

Current consumption for the grid (`power.md` §5.1): 0 unless asked for the power-in
connection while active; then `powerconsumption` adjusted by the `Repairable` (×
lerp(1.5, 1, condition ratio) below the repair threshold, `repair.md`). It draws while
paused for low voltage (still active). Upgrades raise it (§10).

### 3.15 Selection and picking

Pick succeeds whenever there is a picker (it is how the interface opens with the select
key). Select: **[client]** for the controlled character rebuild sorting/filtering of the
rows (§8.4); then the generic rule (`interaction.md` §6). The component's skill
multiplier for generic skill displays = `skillrequirementmultiplier`.

### 3.16 Save and load

Saved attributes on the component element, besides the generic saveable properties:
while a recipe is set, `fabricateditemidentifier` (target identifier),
`savedtimeuntilready`, `savedrequiredtime` (round-trip `G` format, invariant).

On map loaded, if an identifier was saved: let both containers finish their own map
loading; find the **first** recipe of this fabricator's table (§3.2 order) whose target
has that identifier — none → error "can't continue fabricating", nothing else.
Otherwise **[client]** select it in the interface with the saved required time; start
(§3.9) with no user; then remaining := saved remaining, required := saved required.
Quirk: with several recipes for the same target, the save does not say which one was
running; the first in table order is resumed (e.g. `weldingfueltank`: always the
aluminium recipe, §12.1). The amount remaining is not saved (one item is made).

### 3.17 Network

- **Client → server** (component event): recipe hash (uint32; 0 = cancel / none
  pending), amount to fabricate (ranged integer 1..99). Sent by the start/cancel button
  (pending recipe := the selected one when idle, none when running) and on every move
  of the amount slider (pending := none, i.e. a cancel request — harmless because the
  slider is disabled while fabricating).
- **Server reads**: always answers with a server event; ignores clients without access
  to the item (`interaction.md`); sets the amount; hash 0 → cancel with the client's
  character; otherwise, if already fabricating that hash → nothing; else amount
  remaining := amount, start with the client's character. An unknown hash makes the
  original fail while reading the event (**Abyssal**: ignore and log).
- **Server → client**: state (byte), amount to fabricate (ranged 0..99), amount remaining
  (ranged 0..99), time until ready (float32), recipe hash (0 = none), user id (uint16;
  0 when no recipe or no user), count of recipes whose limit is ≤ 0 (uint16) followed by
  their hashes (uint32 each, in the limit table's insertion order, i.e. the §3.2 creation
  order). Each event carries a unique counter so
  the event manager never treats two as identical.
- **Client applies**: every listed hash gets limit 0; state := received; amount to
  fabricate := received only when another character is the user or the state is not
  Stopped (so the local slider is not reverted); amount remaining := received; state
  Stopped or hash 0 → cancel; Active/Paused with a different hash → select the recipe in
  the interface for that user and start; finally time until ready := received.
- Bit layout of ranged integers and float/uint writes: networking spec.

---

## 4. The `Deconstructor` component

### 4.1 Attributes

| Property | Default | Saved | Notes |
|---|---|---|---|
| `deconstructionspeed` | 1 | yes (editable, 0.1–1000) | Divides the time. Upgrades change it. |
| `deconstructitemssimultaneously` | false | yes | Research-station mode (§4.5). |
| `powerconsumption`, `minvoltage` | 0, 0.5 | yes | Vanilla 500 kW. |
| `activatebuttontext` | `DeconstructorDeconstruct` | yes, client | Text id. |
| `infotext` | "" | yes, client | Text id (raw text as fallback). |
| `infoareawidth` | 0 | yes, client | Width fraction of the info area (§9). |
| `showoutput` | true | yes, client | Output preview strip (§9). |

Run-time: user, progress timer, progress (0–1), user speed multiplier (1 + the user's
stat `DeconstructorSpeedMultiplier` at activation; 1 without user), "relocate output to
main sub" flag (AI, reset on each activation).

### 4.2 Item loaded

Input = first `ItemContainer`, output = second; fewer → error (as §3.3). **[client]**
registers a handler on input changes that rebuilds the output preview (§9.3); binds the
two inventories to the interface holders; locks the input when active.

### 4.3 Activation (`set active`, value, user)

1. Move the output to linked containers (§4.8).
2. User := user; relocate flag := false.
3. Empty input → value := false.
4. Active := value; user speed multiplier := 1 + user's `DeconstructorSpeedMultiplier`
   stat (1 without user).
5. Server: log activated/deactivated (with a user); component event when asked.
6. Inactive → progress timer and progress := 0. **[client]** active → hint hooks
   (start deconstructing; bot in an outpost → relocation hint).
7. Input inventory locked := active.

The interface (§9.4) refuses to start in sequential mode when the input contains an
item that is not deconstructable (red border on that slot), but the server-side
activation does not check this.

### 4.4 Update, sequential mode (default; every tick while active)

1. Move the input queue (§4.10).
2. No input container or empty input → set inactive (§4.3 with no user), stop.
3. No power (voltage < min voltage) → stop (keeps the timer).
4. Set the `Repairable`'s last-active time to now + 10 s (assumes a `Repairable`:
   **Abyssal** treats a missing one as "not tinkering"; every vanilla deconstructor has
   one).
5. Apply the component's own `OnActive` effects with dt.
6. While a level is being generated → stop.
7. Progress timer += dt × min(`powerconsumption` ≤ 0 ? 1 : voltage, 2).
8. Speed modifier := user speed multiplier × (1 + 2.5 × tinkering strength (0 when not
   tinkering)); speed := `deconstructionspeed` × item talent multiplier for deconstructor
   speed (§10). The modifier is recomputed every tick (stopping tinkering changes the
   remaining time).
9. Target := the **last** item of the input (last non-empty slot, last item of its
   stack, INV §2.2). None → stop.
10. Apply the deconstruction effects of type `OnDeconstructing` with dt (§4.9).
11. Valid outputs := the target prefab's outputs valid for this deconstructor (§2.3), in
    XML order.
12. Base time := `timeinoutposts` when this deconstructor is in an outpost submarine,
    else `time`. Time := base ÷ (speed × modifier) when the prefab has no outputs at all
    or has valid ones; otherwise (outputs exist but none valid) **1 s flat**. If the
    target has a `LinkedControllerCharacterComponent`, time ×= its deconstruct time
    multiplier (§4.9).
13. Progress := min(timer ÷ time, 1). If timer **>** time: process the target (§4.6)
    with the remove permission = (valid outputs exist or the prefab has no outputs);
    server: component event; timer := 0, progress := 0.

### 4.5 Update, simultaneous mode (research station)

Steps 1–8 as above, then:
- time := Σ over **all** input items of (their base time ÷ (speed × modifier) × their
  linked-character multiplier); each input item gets `OnDeconstructing` effects (dt);
  (no 1 s rule here);
- progress := min(timer ÷ time, 1); when timer > time: snapshot the input items; for
  each item still in the input and not queued for removal: valid outputs := outputs
  valid for this deconstructor whose `requiredotheritem` list is empty or is met by
  **another** snapshot item (identifier or tag); process it (§4.6) with remove
  permission as above; then server event, timer and progress := 0.

### 4.6 Processing one item (authority; clients skip it entirely)

1. Amount multiplier := 1. With a user that is not removed: talent hooks "item
   deconstructed" (user), "deconstructed by ally" (each friendly crew member),
   "deconstructed material" (may change the multiplier), multiplier := truncate.
2. Products: `chooserandom` → `n` = the prefab's random amount; pick up to `n`
   **distinct** valid outputs by weighted selection (`random.md` §3.5, **unsynced**
   stream, weights = commonness), removing each pick before the next. Otherwise all
   valid outputs in order.
3. For each product, count := truncate(multiplier × output `amount`), then:
   1. fraction := input condition ÷ input max condition; outside the output's
      [mincondition, maxcondition] (strict comparisons) → skip this product;
   2. output prefab not found → error, skip;
   3. condition := `copycondition` ? fraction × output health × `outconditionmax` :
      output health × uniform(`outconditionmin`, `outconditionmax`) (unsynced; drawn
      even when min = max);
   4. simultaneous mode with a `requiredotheritem`: for every other input item matching
      it: if both have a `GeneticMaterial` component → genetic combine/refine (genetic
      spec hook: refine removes the other item and destroys the returned one; combine or
      refine fires the "genetic material combined" talent hooks), the remove permission
      becomes **false**, and this product is abandoned (no spawn); otherwise the other
      item is removed from both inventories and queued for removal, talent hooks fire,
      and processing continues;
   5. with a user: talent hook "deconstructed inventory" (may spawn extras);
   6. queue `count` spawns of the output into the **output** inventory with that
      condition (no quality). When spawned: copy from the input the stolen flag, allow
      stealing, original location seed, "spawned in non-player outpost or sub", "allow
      selling if spawned in current outpost"; AI relocation hook when the relocate flag
      is set and the user is an AI human; then **try to combine** it into the output
      (§4.8).
4. Vanilla targets: analytics sample (Abyssal: no).
5. **Removal or pass-through** (§4.7).

### 4.7 Removal or pass-through

- If the item is deconstructable (`<Deconstruct>` present) **and** removal is permitted:
  apply `OnDeconstructed` effects (strength 1, §4.9); for each of its containers without
  `removecontaineditemsondeconstruct`, move each contained item to the output slots
  (below; AI relocation hook); remove the item from the input, queue it for removal,
  move the input queue (§4.10), move the output to linked containers (§4.8).
- Otherwise: an item already queued for removal is dropped; else it is moved to the
  output slots. So non-deconstructable items and items with no output for this
  deconstructor go to the output unchanged (after `time` 1 s ÷ speed, resp. 1 s flat).

**No room**: nothing checks the output before or while deconstructing. A product that fits no
slot lies on the floor at the machine, and the queue goes on (only the fabricator refuses to
start, §3.9). Condition and quality are set before a new item is placed, because they decide
which stack takes it.

**Output slots** placement of an item: for each output slot in order, if the slot's
first item has an own inventory and no `GeneticMaterial` and accepts the item (put, no
user) → done; else put it into the output inventory (no user); failing that, drop it.

### 4.8 Output handling

- **Combine into output** (each spawned output): for each output slot in order: if the
  slot's first item has an own inventory, try to combine the new item with each of the
  contained items (INV §9, no user) — a success ends that slot's attempt but **not** the
  loop (later slots try again with the same item); if none combined, try combining with
  the slot's first item itself, and a success there ends the loop. Then move the output
  to linked containers.
- **Move to linked containers** (authority; output not empty): for every linked item
  (link order) that is not a fabricator and has an `ItemContainer`: try to put every
  output item into it (no user, with network events). This is how a deconstructor linked
  to a cabinet empties itself. A deconstructor linked to a fabricator is skipped here;
  the fabricator instead reads the deconstructor's output as an ingredient source (§3.5).

### 4.9 Deconstruction status effects and characters inside

**Effects** (`status-effects.md` row OnDeconstructing/OnDeconstructed), for a target item
and a type:
- character := the target's linked character (`LinkedControllerCharacterComponent`) when
  present and not removed; limb := a random limb of it (unsynced);
- with a user: every effect of that type on the deconstructor and on the target gets the
  user as its user;
- the deconstructor applies its effects of the type with the character/limb and the
  target as use target; the target applies its own with the character/limb;
- if there is a character: for `OnDeconstructed` first move the character's items to the
  output; then the character applies its own effects of the type; for `OnDeconstructed`,
  0.1 s later (coroutine): unless removed, move its items again, kill it (cause unknown)
  and queue it for removal.
- "Move the character's items": each item of its inventory that is not removed and is
  player-team interactable is put into the output (else dropped) and then combined
  (§4.8).

**Characters put inside** (vanilla deconstructor `Controller`, `interaction.md` §9):
selecting the deconstructor with a dragged character puts the character in and spawns
`unidentifiedbiologicalmaterial` into the input (`SpawnItemOnSelected`). That item's
`LinkedControllerCharacterComponent` keeps the character, removes itself when the
character is gone or the item leaves the container, and has deconstruct time multiplier
= max(`maxdeconstructtimemultiplier` (default 0.5, vanilla 0.25), non-severed limbs ÷
all limbs) × the character's `deconstructtimemultiplier` (`character-params.md`),
recomputed when the linked character changes. Vanilla: time 40 s (60 s in outposts), no
outputs; `OnDeconstructing` effects make bleeding/laceration damage, gore sounds and
particles (`DoesBleed` conditional). Completion kills the character (its corpse items go
to the output).

### 4.10 Input queue

For slot i from capacity − 2 down to 0: while the **first** item of slot i (the
lowest-condition one, INV §2.2) can go into slot i + 1 (INV §3.4) and the put succeeds
(no swapping, no combining, no user, network event), move it. Items therefore slide
towards the **last** slot, which is the one being processed — but **one slot per call**:
because the loop runs from the high slots down, an item moved from slot i to i + 1 is
not looked at again in the same call. With the vanilla capacity 3, an item put into
slot 0 is in slot 1 after the first update and in slot 2 after the second. This does not
delay processing: the target (§4.4 step 9) is the last item of the last **non-empty**
slot, so the item is the target from the first update on, and the progress timer does
not depend on the slot. When slot i + 1 can take only part of a stack, the
lowest-condition items move and the highest-condition ones stay.

### 4.11 Power, wear, broken

Default powered consumption (active → `powerconsumption`; **no** repair adjustment,
unlike the fabricator). Counts as never "in use" itself; last-active time drives wear
while powered and active. Broken → not updated (no progress, stays active).

### 4.12 Save and network

Nothing beyond the generic saveable properties is saved. `IsActive` of powered components is one
of them: a deconstructor that was running runs again after loading, without a user and with its
input unlocked, and starts the item from the beginning, because the progress is not saved. The
input keeps its items; `unidentifiedbiologicalmaterial` in it goes at the first update, because
nobody is in the machine any more (§4.9).

- **Client → server**: requested active state (bool). Server: always answers with an
  event; with access → activate (§4.3) with the client's character.
- **Server → client**: user id (uint16, 0 = none), active (bool), progress timer
  (float32). Client: activate with that user (or none), then timer := received.
- Server events: on activation requests and after each processed item / batch.

---

## 5. Signals

Neither component reads or writes signals. The vanilla connection panels have only
`power_in` and `condition_out` (the latter from `Repairable`). There is no `activate` or
`set_target_item` input in 1.15.40.0.

## 6. Effects, sounds, sprites (hooks)

- `OnActive` component effects: §3.10 step 6, §4.4 step 5 (only while powered and
  active). Vanilla devices have none besides sounds.
- Sounds (`world-audio.md` "Fabricator, deconstructor"): looping `OnActive` sound with
  `volumeproperty="RelativeVoltage"`, range 1000; power-on sound range 600.
- Decorative gears (`map-entity-prefabs.md` §4.7): animated while voltage > 0.5 and the
  component is active; visible while condition > 0.
- `InWater` effect −0.5 condition (generic item rule).
- Repair particles and broken sprites: `repair.md` §9.

---

## 7. Vanilla devices

| Item | Component | Containers (in / out) | Frame (`relativesize`, `minsize`) | Notes |
|---|---|---|---|---|
| `fabricator` | Fabricator 500 kW | 5 / 1 | 0.4×0.6 | tags `fabricator`; links: deconstructor, locker |
| `medicalfabricator` | Fabricator 500 kW | 5 / 1 | 0.4×0.6 | tags `medicalfabricator`; links also medcontainer, toxcontainer |
| `deconstructor` | Deconstructor 500 kW | 3 / 5 | 0.25×0.37, 320×266 | `Controller` for characters (§4.9) |
| `op_researchterminal` | Deconstructor 500 kW, simultaneous, `showoutput=false`, `infoareawidth=0.5` | 2 / 3 (stack 1, genetic items) | 0.3×0.3 | tag `geneticresearchstation`; electrical `Repairable`, no wear |
| `op_vendingmachine1` | Fabricator 0 kW, buy button text, no sort/tick/category | 0 / 1 | 0.4×0.5 | recipes with price and limits; works without power |
| legacy fabricator / medical / deconstructor | 500 / 100 / 500 kW | 5/1, 5/1, 3/5 | 0.4×0.45, 0.25×0.25 | `<AlternativeLayout>` on the fabricator |
| H&H `descendant*` (variants) | speed 1.2, 600 kW | inherited | inherited | inherit the parent's tags, so also offer `fabricator` / `medicalfabricator` recipes |
| H&H `chefsworkstation`, `electriciansworkstation` | 0 kW workstations | 5/1, 3/1 | 0.4×0.5 | custom button text; chef shows the tick box only |
| H&H `biofuelprocessor` | 300 kW | 5 (stack 16) / 1 | 0.4×0.5 | `biofuelfabricator` recipes |

Swappable devices: in outpost submarines a parameter override sets the fabricators'
`fabricationspeed` and the deconstructor's `deconstructionspeed` to 4 (swap/upgrade
spec). Upgrade modules: `increasefabricationspeed` / `decreasedeconstructiontime`: +30 %
speed and +5 % consumption per level (upgrade spec).

**Humpback** (`Humpback.sub`): `fabricator` ID 498 linked with `steelcabinet` 420 (both
directions), `medicalfabricator` 496 linked with `medcabinet` 423, `deconstructor` 497
unlinked; all 500 kW, min voltage 0.5, speed 1, empty containers.

---

## 8. Fabricator interface (client)

Outer frame: the component's `<GuiFrame>` (`interaction.md` §14.1; placement, dragging
and overlap rules: `machine-interfaces.md`, HUD §4.3). Contents are built when the item
loads and rebuilt on resolution change (the inventories are re-bound then). Relative
sizes are of the parent (GL §2.2); "LG" = layout group (GL §3).

The title is the item's prefab name only; neither the fabricator nor the deconstructor
(§9) shows the hull (room) name or a container type line. Their `ItemContainer`s have no
`<GuiFrame>` and fewer than 8 slots, so the container window label and type line of
`inventory-hud.md` §4.2/§4.5 never appear for them.

### 8.1 Widget tree

```
frame (GuiFrame, style ItemUI)
└ padded: LG vertical, 0.95×0.9, centred, child anchor TopCenter
  ├ title: text 1×0.05, item name, sub-heading font, centred, auto-scale vertical
  └ inner: LG horizontal 1×0.95, spacing 0.01, stretch
    ├ [category column: LG vertical 0.05×1, spacing 0.01]  (§8.2)
    └ main: LG vertical 1×1, spacing 0.02, stretch, child anchor TopCenter
      ├ top: frame 1×0.8, style InnerFrameDark
      │ ├ list half: LG 0.5×1, child anchor Center
      │ │ └ list padding: LG vertical 0.9×0.95, stretch
      │ │   ├ filter row: LG horizontal 1×0.15, stretch, spacing 0.03
      │ │   │   label "serverlog.filter" 0.4×1 (sub-heading, left), text box 0.8×1 with clear button
      │ │   │   (row height fixed to the text box height)
      │ │   ├ sort row (hidden and ignored when showsortbydropdown=false): same shape,
      │ │   │   label "campaignstore.sortby", dropdown with fabricator.sortby.{Category,Alphabetical,SkillRequirement,Price}, Category selected
      │ │   ├ tick row (hidden/ignored when showavailableonlytickbox=false): label "fabricator.onlyshowavailable" 0.4×1,
      │ │   │   tick box square (height-based), tooltip "fabricator.onlyshowavailable.tooltip"
      │ │   └ recipe list: list box 1×0.8, no style, plays the select sound
      │ ├ separator: frame 0.01×0.9, centred, style VerticalLine
      │ └ output half: LG 0.5×1, anchor TopRight, child anchor Center
      │   └ output padding: LG vertical 0.95×0.95, stretch
      │     ├ output top: LG horizontal 1×0.5 (max height later = output slot height)
      │     │ ├ output slot: frame 0.4×0.4 of width (scale basis BothWidth)
      │     │ │   └ output holder 1×1 (output inventory grid) + overlay (§8.6)
      │     │ └ description area: frame 0.6×1 (§8.6)
      │     └ requirements area: frame 1×0.5 (§8.6)
      └ bottom: frame 1×0.2
        ├ (input capacity > 0)
        │ ├ separator row: LG horizontal 0.95×0.15, TopCenter, stretch, spacing 0.03:
        │ │   label "fabricator.input" (fallback "uilabel.input"), sized to its text; HorizontalLine
        │ └ input row: LG horizontal 0.95×1, BottomCenter, child anchor BottomLeft
        │   ├ input holder 0.7×1 (input inventory grid) + overlay (§8.5)
        │   └ button column: LG vertical 0.3×0.9, stretch, spacing 0.05
        │     ├ amount row: LG horizontal 1×0.4, stretch: "1" (0.15, centred),
        │     │   slider 0.7 (style GUISlider, bar size 0.1), max text (0.15, centred)
        │     ├ start button 1×0.6, style DeviceButton, disabled
        │     └ spacer 1×0.01
        └ (input capacity 0: bottom becomes 1×0.1) start button 0.3×1, CenterRight,
            style DeviceButtonFixedSize, disabled
   no-power warning: text over the start button (1×1 of it), "FabricatorNoPower",
   orange on black, style OuterGlow, wrapped, ignored by layout, hidden
```

### 8.2 Category buttons

Categories := every `MapEntityCategory` flag except None (enum order: Structure,
Decorative, Machine, Medical, Weapon, Diving, Equipment, Fuel, Electrical, Material,
Alien, Wrecked, ItemAssembly, Legacy, Misc) that at least one recipe's target has. The
column exists only when `showcategorybuttons` and there are **more than 2** such
categories (vanilla fabricator: 10 — Machine, Medical, Weapon, Diving, Equipment, Fuel,
Electrical, Material, Alien, Misc; medical fabricator: 4). Button size := min(column
width, column height ÷ category count), square at creation; first `CategoryButton.All`
(tooltip `MapEntityCategory.All`), then one per category (style
`CategoryButton.<name>`, tooltip `MapEntityCategory.<name>`). On every size change a
button's height becomes width × (its style sprite's height ÷ width). Clicking a button
that is not selected selects that category and clears the filter text; clicking the
selected one (or All, whose data is none) clears the category. The button whose data
equals the current category is shown selected.

### 8.3 Recipe rows

Built from the table in table order (§3.2): per recipe a frame of (list content width,
truncate(40 × y scale)) px, no style, hover colour gold × 0.2, selected gold × 0.5
(colour × factor = alpha only, GL §1), tooltip = the target's description (rich text);
for `requiresrecipe` recipes the description plus a blank line and, in green,
`unlockedrecipe.true` or, in red, `fabricatorrequiresrecipe` depending on §3.7 rule 1.
Inside: LG horizontal, child anchor CenterLeft, spacing 0.02: icon (row height square,
the target's inventory icon or else its sprite, scaled to fit, coloured with the
inventory icon colour resp. sprite colour) and the name text (0.85×1, small font,
auto-scale vertical): the display name, or `fabricationrecipenamewithamount` with
`[name]`, `[amount]` when `amount` > 1. A hidden "sold out" text
(`fabricationlimitreachedtext`, small font, bottom-right, 0.85×1 anchored BottomRight).
After the rows: one hidden category label per category (1×0.15, bright text colour,
`MapEntityCategory.<name>`), the red "requires recipe" heading (`fabricatorrequiresrecipe`,
sub-heading font, auto-scale horizontal) and the hidden "nothing to show" text
(`noitemsheader`, 1×0.8, centred, dim colour).

### 8.4 Sorting and filtering

**Sort** (on build, on select by the controlled character, on dropdown change) — the
runtime's unstable list sort (`level-resources.md` Appendix A) over the list children
with this comparison:
1. two non-recipes → equal; a non-recipe sorts before any recipe;
2. recipes missing their unlock (§3.7 rule 1 for the character) sort after the others;
3. by the selected key: **Category** — the lowest set category flag of each target,
   ascending; ties by display name; **Alphabetical** — display name; **Skill
   requirement** — sum of the required levels, ascending (ties when nearly equal → name);
   **Price** — default price, **descending** (no price = 0; nearly equal → name).
   Names compare **ordinally** (UTF-16 code units; the shipped build runs with
   invariant globalization, where culture comparisons are ordinal).

Then, in Category mode, each category label is moved to the end and re-inserted just
before the first recipe whose lowest category flag is that category (visible), or hidden
when there is none; in other modes all labels are hidden. The "requires recipe" heading
is moved before the first recipe missing its unlock (visible), else hidden. Finally empty
labels are hidden (below).

**Filter** (on select, typing in the filter box, category click, tick box, dropdown):
for every recipe row: `hidefornontraitors` and the controlled character is not a traitor
→ hidden; `requiresrecipe` + `hideifnorecipe` and there is a controlled character and
nobody qualifies → hidden; `requiresrecipe` otherwise → refresh its tooltip. Else
visible iff (filter blank or the display name contains the filter, case-insensitive)
and (no category or the target has the category flag) and (tick box off or §3.7 passes
for the controlled character). Then category buttons' selection is refreshed, empty
labels hidden, "nothing to show" visible iff no row is visible.

**Hide empty labels**: walk the children from last to first; a non-recipe child that is
enabled becomes visible iff some recipe after it (before the next non-recipe) is
visible; outside Category mode all category labels are hidden. If any visibility
changed, the scroll bar is resized and scrolled to the top.

**Select by click** (list box selection): the selected recipe := the row's recipe;
rebuild the selected-recipe panel for the controlled character (§8.6).

### 8.5 Input overlay (drawn over the input holder, last child)

Target := the running recipe, else the selected one. If any:
1. Missing := each requirement with its amount; for each item in the input inventory,
   the first requirement (by insertion) that matches it loses 1 (removed at 0).
2. Every 1 s (`ingredient highlight timer`): in each linked inventory with visible
   slots, every slot whose highlight is not running and whose item matches a missing
   requirement gets a green border highlight (0.5 s, 0.5 fade, 0.2 …); else, if that
   item has an own inventory, it checks the contained item at **the same index as the
   outer slot** (a quirk: the inner index is not used) and highlights the outer slot on
   a match.
3. For each missing requirement (dictionary order), find the next empty input slot from
   left (stop when none): if its highlight is idle and some available ingredient group's
   first item matches the requirement → green border highlight. Draw a ghost icon centred
   in the slot: the `defaultitem` prefab when set and among the candidates; else, with
   several candidates, cycle through them at 0.75 per second (index = truncate(T × 0.75)
   mod count, T = total time) with alpha min(|sin(T × 0.75 × π)| × 2, 1); else the first
   candidate. Colour = inventory icon colour × 0.3 × alpha, scaled to 90 % of the slot.
   Count > 1 → "x<n>" in the small font at the slot's bottom right (inset (4, 2) px,
   black shadow offset 1). A condition bar when `usecondition` and min < 1 (fill = min) or
   else when max < 1 (fill = max): black 0.8 background, green 0.8 fill, inset 4 × GUI
   scale, height 10 × GUI scale, at the slot bottom.
4. Tooltip on hover: the header override, or the candidate names (not hidden in menus,
   by price ascending, distinct) joined with `DialogRequiredTreatmentOptionsFirst` /
   `…Last` (truncated with `ellipsis` past 50 characters); a condition suffix " N%"
   (min, when used and < 1) or " N%" / " 0-N%" (max < 1, ≤ 0 or > 0); an empty-item name
   (`displayname.emptyitem`) when max ≤ 0 and no suffix applies; in white; then a new line
   and the description override or the first candidate's description.

### 8.6 Output overlay and selected-recipe panel

**Output overlay** (over the output holder, last child): target as above; on the first
output slot: while fabricating, a filled rectangle from the bottom, height = slot height
× clamp(progress, 0, 1), green × 0.5. If the output inventory is empty: the target's
icon centred, colour lerp(icon colour, transparent, 0.5), scale 90 % of the slot fit.
Then the pending tooltip is drawn.

**Selected-recipe panel** (rebuilt on selection, when the viewing character changes,
and when the player's skills change):
- Amount slider: max := max(target max stack size in the output inventory (INV §3.2) ÷
  recipe `amount`, 1); range (1, max) keeping the bar position; max text := max;
  slider and max text enabled iff max > 1; amount to fabricate := min(truncate(bar
  value), max); step := 1 ÷ max(range − 1, 1) on move; moving sets the amount to
  round(bar value) and (multiplayer) sends §3.17.
- Button text: no slider → `FabricatorCancel` while active else the create text;
  with slider → "<FabricatorCancel> (<amount remaining>)" or "<create text> (<amount>)".
- Description area (LG 1×0.9 centred, spacing 0.03): the name in aqua, sub-heading font,
  auto-scale horizontal — the recipe name, or `itemname.quality<min quality>` with
  `[itemname]` = name + newline (fallback `itemname.quality3`) when the minimum quality
  > 0 or a roll chance exists; minimum quality = recipe `quality` ?? §3.12 base (raised
  to +1/+2 when the corresponding total chance ≥ 100). With a roll chance, a
  notification icon (in a 0.4×1 top-right frame) with tooltip `meetsbonusrequirement`
  or, when both chances > 0 and the two qualities differ, `meetsbonusrequirementtwice`
  (`[chance]`, `[quality]`, `[chance2]`, `[quality2]`; chances with one decimal; quality
  names `quality1..3`, clamped to 3). If the name scales below 0.7: fixed 0.7, wrapped.
  "Large UI" = frame height > 500 × GUI scale: the description goes to the requirements
  area, else under the name; small font, wrapped, shortened line by line ("..." replacing
  the last 4 characters) until name + description ≤ half the parent height (tooltip =
  full text).
- Requirements area (LG 1×0.9 centred, spacing 0.03): if skills: heading
  `FabricatorRequiredSkills` (red if the viewer is below round(level × multiplier) in any,
  else green; tooltip `fabricatorrequiredskills.tooltip`) and one line per skill
  "<SkillName.x> <lvl lowercased> <round(level × multiplier)>"; if truncate(required
  time) > 0: heading `FabricatorRequiredTime` coloured by the gradient red → yellow →
  green over `d` (§3.8, 0 without viewer; values > 0.5 shown as 1) and the time text
  (`SecondsToReadableTime`: whole seconds under 60 s, else hours/minutes/seconds parts);
  the time shown is the override (save resume), else the base `requiredtime` without a
  viewer, else §3.8; while running the text shows the remaining time each tick. Price:
  heading `subeditor.price` (same colour) and the formatted price. Missing unlock: red
  `fabricatorrequiresrecipe`.

### 8.7 Start button

Click: nothing without a selected recipe. Idle and the output cannot probably take the
target (§3.9 step 1) → flash the output slot red, refuse. Amount remaining := amount to
fabricate. Multiplayer: send §3.17 (pending := selected when idle, none when running).
Otherwise start with the controlled character or cancel.

### 8.8 Per-frame HUD update (while the interface is active)

- Start button disabled first; the no-power warning visible iff active and not powered.
- Idle: the first output slot gets a green border highlight when the output has items
  and its highlight is idle; if a recipe is selected and the viewing character changed,
  rebuild the panel; refresh ingredients every 1 s.
- For each recipe row that is the selected one or lies (partly) within the list's
  visible rectangle: can := §3.7 for the character; the selected row enables the start
  button iff can; text colour = red (missing unlock) / normal (d ≥ 0.5) / orange, × 1 or
  × 0.5 alpha when not can; icon colour × the same alpha; "sold out" text visible iff
  not can and its limit ≤ 0.

### 8.9 Layout at 1920×1080 (vanilla fabricator, derived; the screenshot test decides)

GUI scale 1, y scale 1. Frame 768×648 at (576, 216). Padded (596, 249, 729, 583). Title
(596, 249, 729, 29). Inner (596, 278, 729, 553). Category column ≈ 34 px wide at x 596
(11 buttons of 36 px at creation); main ≈ (637, 278, 688, 553); top ≈ 688×434 at y 278;
bottom ≈ 688×109 at y ≈ 723. List half ≈ 344×434; output half ≈ 344×434 at x ≈ 981;
recipe rows 40 px high. Stretch and rounding follow GL §3; values marked ≈ may differ by
1 px.

---

## 9. Deconstructor interface (client)

### 9.1 Widget tree

```
frame (GuiFrame, style ItemUI)
└ padded: LG vertical 0.9×0.88, centred, child anchor TopCenter, stretch, spacing 0.08
  ├ title: text 1×0.07 (min height 25 × GUI scale), item name, sub-heading, centred, auto-scale horizontal
  ├ top: frame 1×0.375
  │ ├ label row: LG horizontal 0.95×0.15, TopCenter, child anchor CenterLeft
  │ │ ├ LG 0.43×1 stretch spacing 0.05: "deconstructor.inputqueue" (sized to text) + HorizontalLine
  │ │ └ LG 0.57×1 stretch spacing 0.05: "deconstructor.input" (fallback "uilabel.input") + HorizontalLine
  │ └ input row: LG horizontal 1×1, CenterLeft, child anchor BottomLeft, stretch, spacing 0.05
  │   ├ input holder 0.7×1 (input grid) + progress overlay (§9.2)
  │   └ button column: LG 0.4×0.8, child anchor CenterLeft
  │     └ activate button 0.95×0.8, style DeviceButton, text auto-scale horizontal
  │         └ no-power warning ("DeconstructorNoPower", as the fabricator's, auto-scale horizontal)
  ├ bottom: frame 1×0.375
  │ ├ label row: LG horizontal 0.95×0.15, TopCenter, stretch, spacing 0.05: "uilabel.output" + HorizontalLine
  │ └ output row: LG horizontal 1×1, CenterLeft, child anchor BottomLeft, stretch, spacing 0.05
  │   ├ output holder (1 − infoareawidth)×1 (output grid)
  │   └ info area: LG infoareawidth×0.8, CenterLeft; text 0.95×0.95 wrapped (when infoareawidth ≥ 0)
  └ (showoutput) preview: LG 1×0.25, TopCenter
      ├ LG horizontal 0.95×0.2: "deconstructor.output" (sub-heading)
      └ LG horizontal 0.975×0.8: horizontal list box, no style (§9.3)
```

Layout at 1920×1080 (vanilla deconstructor, derived): frame 480×399 at (720, 341);
padded (744, 365, 432, 351); title 25 px; top ≈ 99 px at y ≈ 411; bottom ≈ 99 px at
y ≈ 545; preview ≈ 66 px at y ≈ 651.

### 9.2 Progress overlay

Sequential mode: on the **last** input slot; simultaneous: on every occupied input
slot. A filled rectangle from the bottom, height = slot height × progress, green × 0.5.

### 9.3 Output preview

Rebuilt when the input's contents change: for each input item: a prefab with
`chooserandom` adds a "?" entry (once); otherwise each output valid for this
deconstructor whose condition window contains the item's fraction adds `amount` to its
identifier's count. Existing entries no longer present are removed; new ones are
created: frame 0.1×1 with the prefab's tooltip (its name in `TextColorBright`, below it the
description), icon (square, smallest basis, centred,
inventory icon or sprite with its colour) and a count text (0.5×0.5 bottom-right, normal
font, shadow, white) showing `campaignstore.quantity` with `[amount]`; the "?" entry is a
`GUIFrameListBox` square with "?" in the large font and tooltip
`deconstructor.unknownitemsoutput`. (Talent multipliers are not reflected.) The list is
horizontal; Abyssal narrows the entries when there are more than ten instead of scrolling.
A press on a slot is the inventory's: it takes the item and never moves the window.

### 9.4 Button and info text (each frame the button is in the update list)

1. Enabled; info := `infotext` (text id, raw fallback) or empty.
2. Active → text `DeconstructorCancel`, info empty, done.
3. For each (input item, output) pair available (§4.5's other-item rule, genetic
   compatibility checked): if the output has `activatebuttontext` → button text := it,
   info := its `infotext` (both may be rewritten by the item's genetic component),
   done.
4. Text := `activatebuttontext` of the component; enabled iff some output was found or
   the input is not empty.
5. If none found and there is an info area: for each pair ignoring the other-item rule:
   info := `infotextonotheritemmissing` with `[itemname]` = `entityname.<first required
   other item>` when it has both; genetic rewrite; the last pair wins.

Click: idle in sequential mode with a non-deconstructable item in the input → red
border highlight on its slot (0.1, 0.9), no activation. Otherwise toggle (multiplayer:
send §4.12; else §4.3 with the controlled character).

Select: when exactly one linked item is *display side by side when linked* and it has a
container window without `allowuioverlap`: the linked window moves to offset
(−(this frame width ÷ 2) − 8 × GUI scale, 0) and this frame to (linked width ÷ 2 + pad,
0). Vanilla Humpback: no such link.

---

## 10. Hooks to other systems

- **Talents** (`talents/`; implemented 2026-12-22): ability effects `OnItemFabricatedIngredients` (e.g. remove a
  random ingredient), `OnItemFabricatedAmount`, `OnAllyItemFabricatedAmount`,
  `OnItemFabricationSkillGain`, `OnItemDeconstructed`, `OnItemDeconstructedByAlly`,
  `OnItemDeconstructedMaterial`, `OnItemDeconstructedInventory`,
  `OnGeneticMaterialCombinedOrRefined`, `OnCrewGeneticMaterialCombinedOrRefined`; stats
  `IncreaseFabricationQuality` (plain and saved per tag/identifier), `FabricationSpeed`
  (saved per tag), `DeconstructorSpeedMultiplier`; item talent stats `FabricationSpeed`,
  `DeconstructorSpeed` (product of factors, 1 without); ability flag
  `CanTinkerFabricatorsAndDeconstructors`; unlocked recipes (character "has recipe").
  Phase 4: all neutral (multipliers 1, additions 0, no unlocks — `requiresrecipe`
  recipes are unavailable whenever a character is involved).
- **Campaign**: money (bank/wallet), `unlockrecipes` campaign upgrades, outposts
  (`timeinoutposts`, swap overrides), stolen flags, relocation of outpost output.
- **Upgrades**: `fabricationspeed`/`deconstructionspeed`/`powerconsumption` property
  modifiers.
- **Events/tutorials**: "item fabricated" callback, recipe restriction, UI highlight of
  recipes and the deconstruct button, inventory highlight.
- **AI**: deconstruct objectives (put items in, activate), order `deconstructthis`
  (`inventory-hud.md` §5.6).
- **Genetic material**: combine/refine and the deconstructor texts (`genetics.md`).
- **Server log, analytics, hints**: text only; Abyssal keeps the server log lines.

---

## 11. Constants

| Name | Value | Where |
|---|---|---|
| Max amount to fabricate | 99 | §3.1 |
| Ingredient refresh interval | 1 s | §3.5 |
| Tinkering speed factor | 2.5 (× strength) | §3.10, §4.4 |
| Overvoltage cap | 2 | §3.10, §4.4 |
| Last-active extension | 10 s | §3.10, §4.4 |
| Degree-of-success clamp of `t` | [0.01, 2] | §3.8 |
| Quality thresholds | skill 50 (+1), 75 (+2) | §3.12 |
| Quality targets / lerp | 100 / 0.2, 125 / 0.4 | §3.12 |
| Wrong-deconstructor time | 1 s flat | §4.4 |
| Character kill delay | 0.1 s | §4.9 |
| Default `maxdeconstructtimemultiplier` | 0.5 (vanilla item 0.25) | §4.9 |
| `SkillIncreasePerFabricatorRequiredSkill` | 0.5 default, install 2; × 5 outside campaign | §3.11 |
| Recipe row height | truncate(40 × y scale) | §8.3 |
| Icon cycle speed | 0.75 /s | §8.5 |
| Ingredient highlight period | 1 s | §8.5 |

---

## 12. Worked examples (Humpback)

### 12.1 Welding fuel tank on the Humpback fabricator

Recipes of `weldingfueltank` (tools.xml), with hashes computed by our script from §1.5
(confirm in the parity test):

| # | Fabricator | Time | Skills | Ingredients | Hash string | Hash (uint / int) |
|---|---|---|---|---|---|---|
| 1 | `fabricator` | 10 | mechanical 20 | aluminium ×2, ethanol ×1 | `1\|78600712\|10\|False\|1431152953:2:35207561:1\|mechanical:20` | 4003955798 / −291011498 |
| 2 | `fabricator` (`recycleitem` name) | 5 | mechanical 15 | weldingfueltank 0–10 % (no use of condition), ethanol | `1\|78600712\|5\|False\|78600712:1:35207561:1\|mechanical:15` | 1740014172 |
| 3 | `vendingmachine` (190 mk, limit 0–4, quality 0) | 1 | — | — | `1\|78600712\|1\|False\|\|` | 2062382660 |

(uint32 hashes of the identifiers: `weldingfueltank` 78600712, `aluminium` 1431152953,
`ethanol` 35207561.) Table order on the fabricator: #1 before #2 (signed order). A save
made while #2 runs resumes #1 (§3.16).

Setup: fabricator 498, voltage 1, 2 aluminium and 1 ethanol in the linked steel
cabinet 420, mechanic with mechanical skill 50 selects the fabricator.

1. Ingredients (§3.5): input empty; cabinet 420 is linked (no required items) → its
   items; the user's inventory; both aluminium in one group sorted by §3.6.
2. §3.7: requirements ordered (aluminium: 1 candidate, amount 2; ethanol: 1 candidate,
   amount 1) → both satisfied → row enabled, start button enabled.
3. Output check: output empty → can take 1 tank at condition 200 (`H` = 200).
   Amount slider max = 8 (tank `maxstacksize` 8; the fabricator has no `Holdable`, so
   INV §3.2 base = 8; container slot limit 64) → slider 1..8.
4. Start: the two aluminium and the ethanol are moved into the input in requirement
   order; the container's find-slot rule stacks first (IC §5.1), so slot 0 holds both
   aluminium (stack limit 32) and slot 1 the ethanol; inventories locked; state Active.
5. Time: `d` = (50 − 20 + 100) ÷ 200 = 0.65 → `t` = 1.3 → 10 ÷ 1 ÷ 1.3 = 7.6923 s.
   At 60 Hz with float32 subtraction the timer first reaches ≤ 0 on tick **462**.
   (Mechanical 20: `d` = 0.5, 10 s, 600 ticks; mechanical 10: `d` = 0.45, `t` = 0.2025,
   49.383 s, 2963 ticks; mechanical 100: 5.556 s, 334 ticks.)
6. Power: 500 kW drawn while active. At voltage 0.6 the tick decrement is ×0.6; at
   voltage 0.4 (< 0.5) the state becomes Paused, the warning shows, the timer holds.
7. Completion: 3 ingredients consumed (full condition, `usecondition` default → percentage
   − 100 = 0 → consumed). Fitting = 1. Quality: the tank has `<Quality>`; `L` = 50 ≥ 50,
   +1 chance = (50 − 36) ÷ (100 − 36) × 100 = 21.875 % (> 0); `L` < 75 → walk stops; the
   tank is stackable (8) → no roll, quality **1** deterministically. With mechanical 10:
   quality 0. Spawned into the output at condition max condition × 1.
8. Skill gain (campaign): 20 × 2 = 40, ÷ 50^1.5 (353.55) = 0.113 mechanical (outside a
   campaign × 5 → 0.566), before the character spec's multipliers.
9. Amount 1 → done; cancel unlocks the inventories; the output slot gets the green
   border highlight while the window is open.

### 12.2 Recycling an empty tank

Input: an empty tank (condition 0) and ethanol in the user's inventory. Recipe #2: the
tank passes the condition test (0 ≤ 0 ≤ 0.1); `usecondition="false"` → consumed. The
output slot holds nothing, so the new full tank goes there. Mechanical 15 required:
mechanic at 50 → `d` = 0.675, time 5 ÷ 1.35 = 3.704 s.

### 12.3 Deconstructing scrap on the Humpback deconstructor

Deconstructor 497 (unlinked), voltage 1, user without talents, input: 1 `scrap`
(materials.xml: time 10, `chooserandom`, amount 2; outputs iron 0.8, thorium 0.2, steel
0.6, aluminium 0.6, titaniumaluminiumalloy 0.3, copper 0.8, rubber 0.5, carbon 0.6, lead
0.7; total weight 5.1).

1. The scrap put into slot 0 moves to slot 1 on the first update and to slot 2 on the
   second (§4.10: one slot per update). It is the target from the first update on (the
   last item of the last non-empty slot), so the timer below starts on tick 1.
2. Valid outputs: all 9 (default required deconstructor `deconstructor` = tag of 497).
   Time = 10 ÷ (1 × 1) = 10 s; progress timer += 1/60 per tick; first > 10 on tick
   **600** (float32 sum 10.000019). At voltage 0.6: 1000 ticks; above 2: 300 ticks.
3. Processing: multiplier 1; two distinct picks by weight (first: iron 0.8/5.1 =
   15.7 %, thorium 3.9 %, …; the second from the remaining 8 with renormalised
   weights); each spawns 1 item into the output at full condition (unsynced draw
   uniform(1, 1)).
4. Scrap removed (`OnDeconstructed` effects: none in vanilla), queue moved, output not
   moved (no links). Input now empty → next update sets the deconstructor inactive.
5. A stack of 5 scrap in one slot: processed one at a time from the stack's end, each
   10 s, 2 outputs each; outputs of the same identifier stack in the output slots
   (INV placement), overflow beyond the 5 slots drops at the deconstructor.

### 12.4 A non-deconstructable item

An item whose prefab has no `<Deconstruct>` (pass-through) put in while another item is
being processed: in sequential mode the interface refuses to start while it is in the
queue. If started anyway (server), it reaches the last slot, waits 1 s ÷ speed and is
moved to the output unchanged.

---

## 13. Error handling (summary)

| Situation | Original | Abyssal |
|---|---|---|
| Recipe inside `<Fabricator>` | error, ignored | same (report) |
| Required item without identifier/tag; skill with `name` | error, skipped | same |
| `outcondition` > 1 | warning | same |
| Duplicate recipe hash in a prefab / in a fabricator | warning / error, later skipped | same |
| Ingredient prefab missing | error, recipe skipped for that fabricator | same |
| Fewer than 2 containers | error; later null use | error; component disabled |
| Input capacity < requirement count | error | same |
| Deconstruct output with `name` / empty identifier | error, skipped | same |
| Output prefab unknown at processing | error, output skipped | same |
| Unknown recipe hash from a client | exception while reading | ignore, log |
| Deconstructor without `Repairable` | null use every update | treat as not tinkering, warn once |
| Saved recipe identifier unknown | error, not resumed | same |

Broken content never panics (AGENTS §3).

---

## 14. Test plan

Unit tests (hand-written fixtures):
1. Recipe parsing: defaults, `count` alias, merge-and-append of duplicate requirements,
   identifier-before-tag order, `fabricationlimit` defaulting, skill `level` as int.
2. Recipe hash: our fixture items with known strings; compare with an independent
   MD5-based reference implementation in the test; 0 → 1.
3. Table order = ascending signed hash; save-resume picks the first matching target.
4. Condition test edges (nearly-equal bounds), partial use (`usecondition` with min < 1).
5. Ingredient gathering: input → links (locked container skipped, deconstructor output
   used) → nested expansion → user inventory not expanded → characters at linked
   containers; §3.6 ordering.
6. Greedy can-fabricate including a case where the greedy order fails although an
   assignment exists (must return false like the original).
7. Time formula incl. the 0.5 jump; power pause/resume; overvoltage cap; tinkering ×3.5.
8. Completion: limit clamp, overflow spawns in the world, quality (stackable vs roll with
   a seeded unsynced stream), skill gain numbers of §12.1.
9. Deconstructor: queue sliding, last-item target, 1 s flat rule, pass-through,
   condition windows, `chooserandom` distinct weighted picks (seeded), copy condition,
   simultaneous mode with `requiredotheritem`, linked-container emptying, character kill
   after 0.1 s.
10. Network bodies: byte-exact serialisation of both components' events (parity tests
    per AGENTS §5.2).

Parity tests (`abyssal-parity`, install, `#[ignore]`):
- Load all vanilla + H&H recipes: counts of §1.8, per-fabricator recipe counts on merged prefabs (285/299,
  43/44), hashes compared against values extracted from the original (debug console /
  network capture), category sets of §8.2.
- Humpback: §12.1 and §12.3 tick counts and outputs (with the unsynced stream seeded).
- Saves: a campaign save made by the original mid-fabrication resumes in Abyssal
  (identifier, times) and round-trips.

Screenshot parity (1920×1080, HUD/inventory/text scale 1, English):
- Fabricator window on Humpback (fabricator 498) idle with nothing selected; with the
  welding fuel tank selected (skill 50, ingredients in the cabinet: green highlights,
  ghost icons, x2 count); while fabricating at 50 % progress; Paused at low voltage
  (warning); each sort mode; filter "tank"; category "Fuel"; tick box on.
- Medical fabricator window (4 category buttons). Vending machine (no input area,
  buy button). Deconstructor window empty, with 3 queued items mid-progress, output
  preview with "?" (scrap). Research station (info area).
- Compare whole-window crops; tolerance as in `machine-interfaces.md`.

---

## 15. UNVERIFIED (needs the running game)

1. Pixel layout of §8.9 and §9.1 (rounding of the stretched layout groups, category
   button heights from the sprite aspect): check with the screenshot tests above.
2. Recipe row order for ties (same display name and category, e.g. items with two
   recipes and no `displayname`): open the fabricator in the original and compare the
   order with Abyssal's unstable sort over the signed-hash initial order.
3. Loop sound behaviour while Paused (`world-audio.md`: generic OnActive sound plays
   while active): listen at voltage 0.4.

## 16. Decisions for the user

None. (Where the original is undefined — prefab collection order §1.7 — Abyssal uses
load order, which matches some run of the original.)

---

## Ledger notes (to apply)

- `S/Items/Components/Machines/Fabricator.cs` → studying, source reference: "Recipe table
  per fabricator (signed-hash order), limits from unsynced RNG, ingredient gathering and
  greedy check, time formula with degree of success, completion (partial use, limit,
  overflow, quality, skill gain), save/resume quirk. (spec: docs/specs/fabricators.md
  §3)"
- `C/Items/Components/Machines/Fabricator.cs` → studying: "Interface tree, sort/filter,
  overlays, selected-recipe panel, client event. (spec: docs/specs/fabricators.md §3.17,
  §8)"
- `V/Items/Components/Machines/Fabricator.cs` → studying: "Server read/write of the
  fabricator event (state, amounts, time, hash, user, reached limits). (spec:
  docs/specs/fabricators.md §3.17)"
- `S/Items/Components/Machines/Deconstructor.cs` → studying: "Sequential and simultaneous
  modes, 1 s rule, random distinct outputs, condition windows, pass-through, linked
  output, characters inside. (spec: docs/specs/fabricators.md §4)"
- `C/Items/Components/Machines/Deconstructor.cs` → studying: "Interface, output preview,
  button/info texts. (spec: docs/specs/fabricators.md §9)"
- `V/Items/Components/Machines/Deconstructor.cs` → studying: "Event: user id, active,
  timer. (spec: docs/specs/fabricators.md §4.12)"
- `S/Items/ItemPrefab.cs` → add to notes: "`<Fabricate>`/`<Deconstruct>` parsing, recipe
  hash, variant warnings. (spec: docs/specs/fabricators.md §1, §2)"
- `S/Items/Components/LinkedControllerCharacterComponent.cs` → studying: "Deconstruct
  time multiplier, removal when the character is gone. (spec: docs/specs/fabricators.md
  §4.9)"
- `S/Characters/SkillSettings.cs` → add note: "Fabrication skill gain constant (spec:
  docs/specs/fabricators.md §3.11)."
- `S/Events/EventActions/WaitForItemFabricatedAction.cs`,
  `S/Characters/AI/Objectives/AIObjectiveDeconstructItem(s).cs`,
  `S/Characters/Talents/Abilities/CharacterAbilityRemoveRandomIngredient.cs`: note
  "hook in docs/specs/fabricators.md §10" (status unchanged).

---

## Implementation status (Abyssal)

Saves (§3.16, §4.12) and people in a deconstructor (§4.9), 2026-12-22: `fabricators::resume`,
`sim/occupant.rs` (the linked item, its picture, time and effects; the 0.1 s before the end run in
`occupant::update`), tests `tests/saved_state.rs`, `tests/occupants.rs`, `abyssal-world/tests/occupant_install.rs`.
The time in outposts (§2.1) is used now. Difference: for the
0.1 s between the end of the item and the end of the person the original keeps them in the machine
and may make the item once more; Abyssal lets go of them. Nothing of it remains either way.

Code:
- Content (`crates/abyssal-content/src/prefabs/recipes.rs`): `<Fabricate>` recipes (§1.1–§1.5:
  defaults, `count` alias, merge-and-append of repeated requirements, identifier-before-tag
  order, `fabricationlimit` defaults, integer skill levels, old-format errors, the recipe
  hash string and hash with 0 → 1, duplicate hashes dropped with a warning), the identifier
  hash of `xml-reading.md` §4.8, `<Deconstruct>` outputs (§2.1–§2.3, inherited and explicit
  empty `requireddeconstructor`), category flags (§8.2) and the default price. `ItemPrefab`
  gained `recipes`, `deconstruct`, `categories`, `default_price`, `has_quality`,
  `recipe_errors` (added to the package errors) and `recipe_warnings`.
- Simulation (`crates/abyssal-sim/src/sim/fabricators/`): `logic.rs` (degree of success and
  time §3.8, ingredient order §3.6, greedy check §3.7, quality chances and roll §3.12,
  distinct weighted picks §4.6), `mod.rs` (library of prefab facts, per-fabricator table in
  ascending signed-hash order with unsynced limits §3.2, component states and their saved
  attributes), `run.rs` (ingredient gathering §3.5 incl. links, deconstructor outputs,
  nested containers, the user's inventory and characters at linked cabinets; start §3.9
  with ingredient moves and inventory locks; update §3.10 with power pause, overvoltage cap,
  in-use time, removed-ingredient cancel; completion §3.11 with partial use, limits,
  overflow into the world, quality, skill gain through `info::skills::apply_skill_gain` with
  `GainKind::FabricatorRequiredSkill`; cancel §3.13; deconstructor §4.3–§4.10 sequential and
  simultaneous modes, 1 s flat rule, random distinct outputs, condition windows, copy
  condition, pass-through, contents to the output, linked-container emptying). The power
  rule of §3.14 (repair factor) is in `sim/power/device.rs`. `Simulation` API:
  `fabrication_library`, `fabricator_view`, `fabricator_recipe_states`,
  `fabricator_available`, `start_fabrication`, `cancel_fabrication`, `deconstructor`,
  `set_deconstructor_active`, `take_fabrication_events`, `fabricator_resume_recipe`.
- Interfaces (`crates/abyssal-ui/src/hud/machines/fabricator.rs`, `deconstructor.rs`) and
  the client (`crates/abyssal/src/view/machines.rs`): §8.1 tree (category column, filter
  text box with clear button, sort dropdown, "only available" tick box, recipe list, output
  and input holders with the inventory grids of the two containers laid out in them, amount
  slider, start/cancel button, no-power warning), §8.3 rows, §8.4 sort/filter/labels,
  §8.5 ghost icons, counts and condition bars, §8.6 output progress and target ghost,
  description and requirement panel, §8.7–§8.8; §9.1–§9.4 for the deconstructor (progress
  overlay, preview, refused start highlight). Sounds: the fabricator's and deconstructor's
  `OnActive` loops follow the powered component's active flag (`world-audio.md`), UI sounds
  of buttons, list and tick box.

Tests: `recipes.rs` unit tests (hashes of §12.1 incl. 4003955798, 1740014172, 2062382660;
merging; deconstruct outputs), `fabricators/logic.rs` (7.69 s / 462 ticks at mechanical 50,
600 / 2963 / 334 ticks, 600-tick scrap timer, greedy order, quality 1 for the stackable
tank, distinct picks), `crates/abyssal-sim/tests/fabricators.rs` (signed-hash table and
suitability, fabrication from a linked cabinet in exactly 600 ticks, locks and unlocks,
cancel, crowbar → 2 steel in 600 ticks, scrap → 2 distinct outputs, empty deconstructor),
ignored `fabricators_install.rs` (every vanilla + H&H recipe and deconstruct entry loads with
zero errors, tank hashes, table order; Humpback: a human with mechanical 50 fabricates a
welding fuel tank from its own inventory and deconstructs a crowbar).

Assumptions and deviations:
1. Talents, money, recipe unlocks, traitors, stolen flags, network events, saving/resume of a
   running fabrication and the analytics are hooks (§10): `requiresrecipe` recipes are never
   available to a character; purchases never pass §3.7 rule 3.
2. Locked linked cabinets (required items) are not checked in §3.5 step 2.
3. Outputs spawn at once in the item stage instead of the spawn queue; items spawned into the
   world get no physics body (spawner gap). Quality is stored in an `ItemQuality` component;
   its max-condition bonus is not applied (no quality system yet).
4. The fabricators run in one system after the item loop of `TickSet::Items` (not in
   component order).
5. Tinkering strength is 0 (no tinkering yet); the last-active time is written.
6. `SecondsToReadableTime` is rendered as "N s", "N min N s", "N h …" (UNVERIFIED text form).
7. The ingredient tooltip joins candidate names with ", " (the
   `DialogRequiredTreatmentOptionsFirst/Last` formats are not used yet).
8. Row sort ties use a stable sort over the table order (§15 item 2).
9. §4.10 moves an item one slot per update (slots from capacity − 2 down to 0); the
   crowbar of the test reaches the last slot on the second update. This matches the
   original (§12.3 step 1 was wrong and is fixed).

Settled spec questions (no change needed unless listed below):
- §1.8 counts: the effective lists are the merged tables; `fabricator` 285 / 299 with H&H,
  `medicalfabricator` 43 / 44. The 299 and 44 of Abyssal's tables are right; the old
  303/329 and 66/82 counted raw elements.
- §12.3 step 1 vs §4.10: §4.10 is right (one slot per update).

Code changes required by this revision:
- `run.rs` `move_queue`: take the **first** item of slot i (`slots[i].first()`, the
  lowest-condition one, INV §2.2), not `last()`. With `last()` a partly fitting stack moves
  its highest-condition items instead of the lowest ones, and equal-condition stacks end up
  reversed in slot i + 1, so a different item becomes the next target. Add a test: slot 0
  holds two items of different condition and slot 1 has room for one → the
  lower-condition one moves.

The research station (2026-12-22): genes are mixed as `genetics.md` §3 says, pairs whose other item
is missing or already used up make nothing, and the panel shows the button and info texts of §9.4.
The simultaneous mode of §4.5 works on every input at once, without the 1 s rule.

Combining into the output slot (2026-12-22, `combine_into_output`: spawned outputs and a person's
belongings); `timeinoutposts` and the `OnDeconstructing`/`OnDeconstructed` effects were there already.
Tests `half_used_outputs_are_combined`, `outposts_take_things_apart_slower`.

Not yet: characters inside the deconstructor
(`LinkedControllerCharacterComponent`), `movetoslot`, the side-by-side linked window
placement (§9.4 select), fabricator save/resume, network bodies, the 1 s linked-inventory
ingredient highlight of §8.5 step 2 (the output highlight and refused-start flash exist),
screenshot parity against the original.

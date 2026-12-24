# Submarine files and loading (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the `.sub` file
format and how the original turns one into entities: element dispatch, per-type
attributes, coordinates, **entity id assignment**, the load sequence and the post-load
steps, error handling and legacy upgrades. Covers what phase 3 (submarine view) needs
to load and draw a sub; simulation behaviour of the entities and how they are drawn are
left to their own specs. Written in our own words; no code copied. "Derived" = follows
from reading the code, not yet observed in the running game. "Observed" = checked
against the install's data (§9).

Related: `xml-reading.md` (attribute names §2, value parsing §4),
`content-packages.md` (submarine file types §2.1, path equality §4.3, error channel
§6.3), `campaign-setup.md` §2.1 (root header attributes as shown in menus; implemented
in `crates/abyssal-formats/src/sub_info.rs`), `save-list.md` (the `.save` container
that embeds campaign subs), `world-rendering.md` (how the loaded
entities are drawn).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Map/SubmarineInfo.cs` (opening a file, root attributes, type-specific info)
- `S/Map/Submarine.cs` (constructor = load sequence, hidden position, recentring,
  submarine entity id, `Load`, `Unload`, save order in `SaveToXElement`)
- `S/Map/MapEntity.cs` (`LoadAll`, `MapLoaded`, `InitializeLoadedLinks`,
  `ParseLinks`, `ResolveLinks`, position/rect conventions, flips, `InsertToList`)
- `S/Map/Entity.cs` (id space, reserved ids, free-id search, entity dictionary)
- `S/Utils/IdRemap.cs` (id remapping)
- `S/Map/Structure.cs`, `S/Map/StructurePrefab.cs` (structure loading, prefab lookup,
  scale, rotation, sections)
- `C/Map/Structure.cs` (legacy texture-offset upgrade)
- `S/Items/Item.cs` (item loading, scale, rotation, flips, condition, `Save`)
- `S/Items/ItemPrefab.cs`, `S/Map/MapEntityPrefab.cs` (prefab lookup by identifier,
  legacy name, aliases)
- `S/Items/Components/ItemComponent.cs` (component state loading, component naming)
- `S/Items/Components/ItemContainer.cs`, `S/Items/Components/Door.cs`,
  `S/Items/Components/Signal/Wire.cs`, `S/Items/Components/Signal/Connection.cs`,
  `S/Items/Components/Signal/ConnectionPanel.cs`,
  `S/Items/Components/Signal/LightComponent.cs`,
  `S/Items/Components/Holdable/Holdable.cs`, `S/Items/Components/DockingPort.cs`,
  `S/Items/Components/Machines/Engine.cs` (component state relevant to loading/drawing)
- `C/Items/Components/Signal/Wire.cs` (wire drawing inputs only)
- `S/Map/Hull.cs`, `S/Map/Gap.cs`, `S/Map/WayPoint.cs`, `S/Map/LinkedSubmarine.cs`
- `S/Map/Outposts/OutpostGenerator.cs`, `S/Map/Outposts/OutpostModuleInfo.cs` (only
  how module ids are offset)
- `S/GameSession/GameSession.cs` (order of sub loading at round start)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (property
  deserialisation, `UpgradeGameVersion`)
- `S/Serialization/XMLExtensions.cs` (rect parsing)
- `S/Utils/SaveUtil.cs` (gzip decompression limit)
- `S/Physics/Physics.cs`, `Libraries/Farseer Physics Engine 3.5/ConvertUnits.cs`
  (unit ratios)
- `L/Utils/MathUtils.cs` (vector → point truncation)
- Install: all 301 `.sub` files under `game/` (vanilla `Content/Submarines`,
  `Content/Map/{Outposts,Wrecks,BeaconStations,EnemySubmarines,RuinModules,...}`,
  `Content/Tutorials`, `DLC/Home & Harbor`), and `Content/Items/**/*.xml` (prefab
  `<Upgrade gameversion>` elements).

## 1. The file

### 1.1 Container and detection

- A submarine file is an XML document. The **extension decides** how it is read:
  - `.sub` (compared case-sensitively: `.SUB` is "anything else"): the whole
    file is gzip-decompressed (no magic-byte sniffing; a plain XML file named `.sub`
    fails with "Loading submarine ... failed!") and then parsed. Decompressed output is
    capped at **512 MiB**; exceeding it is an error.
  - `.xml`: read uncompressed (the path's case is checked against the disk).
  - no extension: `.sub` is appended and the file is read as `.sub`.
  - anything else: error "Unrecognized file extension", nothing loaded.
- Parsing uses the content reader settings of `xml-reading.md` §1. A failure to open
  or parse, or a missing root, marks the sub info "corrupted"; it loads nothing. Opening
  is retried up to 4 times (250 ms apart) only for I/O errors while the file exists.
- Observed: every `.sub` in the install is gzip (magic `1f 8b`), root element
  `Submarine`.
- Abyssal: opening goes through the case-insensitive resolver (`AGENTS.md` §5);
  decompression must enforce the same size cap and report, not panic.

### 1.2 Root element

The root element's name is not checked by the loader (vanilla writes `Submarine`; a
linked sub embedded in another file is stored under `LinkedSubmarine`, §3.7). Its
attributes are the header documented in `campaign-setup.md` §2.1 (`name`,
`description`, `price`, `tier`, `type`, `class`, `tags`, `dimensions`,
`cargocapacity`, crew size/experience, `requiredcontentpackages`, `gameversion`,
`previewimage`, `checkval`, …). Only these affect loading the entities:

| Attribute | Effect on loading |
|---|---|
| `name` | Sub name (else the file name). Seeds the hidden-container RNG (§3.3.1). |
| `gameversion` | Version `a.b[.c[.d]]`, default `0.0.0.0`. Drives every legacy upgrade (§8.3). A value that is not a version (e.g. `abc`) makes the header load throw: the sub cannot be loaded (derived). |
| `type` | `Player`, `Outpost`, `OutpostModule`, `Wreck`, `BeaconStation`, `AIControlled` (also legacy `EnemySubmarine`, any case), `Ruin`. Outpost types (`Outpost`, `OutpostModule`) and `Ruin` get a static body; outposts change item flags (§6.4); wrecks get no AI targets on hulls/walls; the vent conversion (§3.3.1) only applies to `Player`. |
| `tags` | `Shuttle` disables the vent conversion. |
| `initialsuppliesspawned`, `ismanuallyoutfitted` | Bools (default false), not used by the entity loader: the automatic item placer's "already supplied" and "skip as a player sub" flags; every save writes both (`initial-supplies.md` §3). |
| `layerhiddenbydefault` | Comma list of layer names disabled after load outside the editor (§6.5). |
| `outposttags`, `triggeroutpostmissionevents` | Read; for `gameversion` < 1.8.0.0 and `outposttags` containing `PvPOutpost`, the event tag `deathmatchweapondrop` is added (legacy). Not used by the entity loader. |
| `SoldByFaction`, `MinReputationToBuy` | General header attributes (player subs offered in outpost shipyards; `campaign-ui/03-upgrades-shipyard.md` §8.2–§8.3), not type-specific. Not used by the entity loader. |
| Type-specific: `flags`/`moduletypes`, `allowattachto`, `allowedlocationtypes`, `MaxCount`, `Commonness`, gap positions (outpost modules); `MinLevelDifficulty`, `MaxLevelDifficulty`, `MissionTags` (shared by wrecks, beacon stations **and** AI subs); `WreckContainsThalamus` (wrecks); `AllowDamagedWalls`, `AllowDamagedDevices`, `AllowDisconnectedWires`, `Placement` (beacons); `Reward`, `PreferredDifficulty`, `Commonness` (AI subs) | Read into type-specific info; used by level/outpost generation, not by the entity loader. Specified with those systems; the editor's view of them is `sub-editor/05-sub-info-and-load.md` §5.4–§5.6, §9. |

**Content packages are not checked when loading** a sub: `requiredcontentpackages`
only drives UI warnings (`campaign-setup.md` §4.4). Missing prefabs are handled per
entity (§8.1).

### 1.3 Child elements and dispatch

Every **direct child** of the root is one entity, processed in **file order** (no
sorting, no grouping by type). The element name is resolved **case-insensitively**
against the game's own type names:

| Element name (any case) | Loader |
|---|---|
| `Structure` | §3.2 (may turn into an item, see there) |
| `Item` | §3.3 |
| `Hull` | §3.4 |
| `Gap` | §3.5 |
| `WayPoint` | §3.6 (spawn points are waypoints with `spawn` ≠ `Path`; there is no `Spawnpoint` element) |
| `LinkedSubmarine` | §3.7 |

Other names:

- A name that is not a type of the game: console error "Error in `<file>`! Could not
  find a entity of the type "`<name>`"." and the element is skipped.
- A name that happens to match some other class of the game (e.g. `Submarine`,
  `Character`): silently skipped (derived). Abyssal cannot reproduce the full class
  list; it treats every other name as unknown, reports it, and skips it. The only
  difference is that the original is silent for those names.
- Skipped elements still take part in id remapping if they carry an `ID` (§4.2).

Observed element census (all 301 files): `Structure` 59 179, `Item` 56 051,
`WayPoint` 30 522, `Gap` 4 359, `Hull` 3 117, `LinkedSubmarine` 9. No other names.

Nested children are interpreted by the entity's loader (components, sections, decals,
the embedded sub of a `LinkedSubmarine`).

## 2. Conventions

### 2.1 Coordinates

- **Display units** (≈ pixels at zoom 1). **X grows right, Y grows up** (screen
  drawing flips Y).
- A `rect="x,y,w,h"` gives the **top-left corner** `(x, y)`; the entity covers
  `x … x+w` horizontally and `y-h … y` vertically (`y` is the **top** edge; the bottom
  is `y - h`). `y` is usually negative for the lower half of a sub.
- An entity's **position** is the rect centre `(x + w/2, y - h/2)` (real division).
  Items with an active physics body use the body's position instead (initially that
  centre).
- File coordinates are **sub-local**, relative to the sub's origin (§7.1). Wire nodes
  (§3.3.4) are in the same space.
- Rect components are parsed as plain integers (optional whitespace and sign); a
  component that is not an integer (`8.5`) becomes 0 silently; fewer than 2
  components → console error and an empty rect (observed: every rect in the install
  has 4 integer components).

### 2.2 Units

- Physics ("sim") units: **1 sim unit = 100 display units** (Farseer conversion ratio).
- "Real world" metres shown to the player: display × 0.01 (same factor).
- Grid: 16 × 16 display units (used for recentring §5 step 6, waypoint size §3.6).

### 2.3 Scale, rotation and flips

- **Scale** (`Scale`/`scale`, float): for axes the prefab does **not** allow resizing,
  the entity's real size is the file size × (`Scale` ÷ prefab scale), truncated to an
  integer, anchored at the top-left corner (`x`, `y` unchanged). Axes that are
  resizable keep the file size. The file stores the size at prefab scale for
  non-resizable axes (the game saves it that way), so a vanilla file with
  `Scale` = prefab scale yields exactly the file rect. Clamps: structures 0.1–10, items
  the prefab's min/max scale.
- **Rotation** (`Rotation`, degrees): converted to radians and wrapped; the two entity
  kinds use different half-open ranges: **structures** (−π, π] (−180° excluded),
  **items** [−π, π) (+180° excluded, so a written 180 reads back as −180). Positive =
  **clockwise on screen** (the shape is rotated by −angle in the Y-up space). Items
  ignore it unless the prefab allows rotation in the editor. Flipping a rotatable item
  negates its rotation: a horizontal flip wraps the result to [−π, π), a **vertical**
  flip wraps it to [0, 2π) (so after a vertical flip in the editor the saved value can
  lie in [180°, 360°); `sub-editor/02-entity-editing.md` §7.1).
- **Flips** (`flippedx`, `flippedy`, bool): mirror the sprite (and component-specific
  state) in place; the position does not move when loading. For items the stored
  rotation is kept as written (it is restored after flipping). Loading applies an
  item's flip even if its prefab normally cannot be flipped; whether the sprite is
  actually mirrored depends on the prefab's sprite-flip permission (derived). How flips
  combine with rotation when drawing belongs to the renderer spec (structures negate
  the rotation when flipped on exactly one axis).

### 2.4 Attribute lookup and properties

- Attribute names are looked up case-insensitively (`xml-reading.md` §2). Observed:
  vanilla mixes cases (`Scale` and legacy `scale`, `HiddenInGame` and `hiddeningame`).
- Many attributes map to "serializable properties" of the entity. When an entity is
  built from its element this way, **every** such property is first reset to its
  declared default and then the attributes present are applied in file order
  (`xml-reading.md` §4, `[Serialize]` forms). So a missing attribute gives the
  property default, **not** the prefab's value, unless a type below says otherwise.
- Items are different: they start from the prefab's values and only attributes of
  properties marked "saveable" override them (§3.3).

## 3. Entity types

### 3.1 Attributes shared by all map entities

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `ID` | int (permissive form, `xml-reading.md` §4.2) | none | Source id; remapped (§4). Missing/≤ 0 → id chosen at creation (§4.4). |
| `linked` | comma list of ints | none | Links to other entities by source id (structures, items, hulls; gaps ignore it; waypoints and linked subs use their own attributes). Each item is parsed strictly: a non-integer aborts this entity's load (§8.2). |
| `Layer` | string | `""` | Editor layer; layers can be disabled (§6.5). |
| `HiddenInGame` | bool | false | Not drawn in game (still simulated). |
| `IsDisabled` | bool | false | Disabled: invisible and inactive. After load, disabled entities get the full "set disabled" treatment (§5 step 10). |
| `SpriteDepth` | float | unset | Draw depth override, clamped 0.001–0.999999 (items ≤ 0.9); unset → the sprite's own depth. |
| `Scale` | float | 1 | §2.3. |
| `DisallowedUpgrades` | comma list | `""` | Upgrade restrictions. |
| `RemoveIfLinkedOutpostDoorInUse` | bool | true | Outpost generation. |

An entity is **hidden** when `HiddenInGame`, disabled, or hidden by a linked entity
(§6.1).

### 3.2 `Structure`

Loader steps:

1. Prefab: `identifier` (identifier) and `name` (string). See §8.1 for the lookup and
   the structure → item fallback. Not found → error "Error loading structure -
   structure prefab "`name`" (identifier "`identifier`") not found." and skipped.
2. `rect` (§2.1). A rect with width or height 0 creates a broken entity that holds an
   id but is not listed (derived; never observed).
3. Properties (§2.4, defaults reset): `Indestructible`, `DisableCollision`,
   `CastShadow`, `MaxHealth` (100), `CrushDepth`, `SpecialTag`, `SpriteColor` (white
   `1,1,1,1`; a legacy file without it gets white, not the prefab colour — derived),
   `UseDropShadow`, `DropShadowOffset` (`0,0` = automatic), `Rotation`, `TextureScale`
   (`1,1`), `TextureOffset` (`0,0`), `NoAITarget`, `Scale`, `SpriteDepth`,
   `HiddenInGame`, `Layer`, `DisallowedUpgrades`, `IsDisabled`, … Exceptions when the
   attribute is **absent**: `CastShadow` ← prefab; `Indestructible` ← prefab config;
   `UseDropShadow` ← "has a physics body"; `NoAITarget` ← prefab.
4. Legacy upgrades by `gameversion` (§8.3).
5. Children (names case-insensitive):
   - `section i="<index>" damage="<float>" OrderedToBeIgnored="<bool>"`: damage of wall
     section `i`; `i` missing/−1 → ignored; out of range → console error "Section damage
     index out of bounds", ignored. Damaged sections affect drawing (damage overlay) and,
     from damage ≥ 10 % of max health (not only when fully broken), create breach gaps
     whose ids are freed immediately (§4.4); full damage makes a hole
     (`wall-damage.md` §5–§7).
   - `upgrade identifier level`: applied; unknown upgrade → console error.
6. `flippedx`, `flippedy` (§2.3).
7. `linked` (§3.1).

Observed: all structures carry `name`, `identifier`, `ID`, `rect`, and almost all the
property attributes; 24 old ones use lowercase names; 8 871 `flippedy`, 10 178
`flippedx`; `Rotation` on 58 673. Only 3 `section` children in the whole install.

### 3.3 `Item`

Loader steps:

1. `name` (must exist, may be empty) and `identifier`. Both empty → error "Failed to
   load an item (both name and identifier were null)", skipped. `name` missing entirely
   → the load throws, reported as "Error while loading entity of the type Item.",
   skipped (derived).
2. Vent conversion (§3.3.1) may replace `identifier` before lookup.
3. `pendingswap` (identifier): a purchased item swap; outside outpost levels the new
   prefab is loaded instead and the old element's values are adapted (campaign
   feature; specified with upgrades/swaps, out of scope here).
4. Prefab lookup (§8.1). Not found → error, skipped.
5. `rect` (missing → `0,0,0,0`). If width and height are both 0 the size becomes the
   prefab size × prefab scale.
6. The item is created with its remapped id (§4) and the prefab's values.
7. Attributes that match a **saveable** item property override the prefab value
   (case-insensitive): `Tags`, `SpriteColor`, `InventoryIconColor`, `ContainerColor`,
   `Rotation`, `Scale`, `SpriteDepth`, `HiddenInGame`, `Layer`, `NonInteractable`,
   `NonPlayerTeamInteractable`, `AllowSwapping`, `DisplaySideBySideWhenLinked`,
   `InvulnerableToDamage`, `ImpactTolerance`, `ImpactDamage`,
   `ImpactDamageProbability`, `OffsetOnSelectedMultiplier`, `HealthMultiplier`,
   `MaxRepairConditionMultiplier`, `HasBeenInstantiatedOnce`,
   `OnInsertedEffectsApplied`, `SonarLabel`, `AllowStealing`, `OriginalLocationSeed`,
   `DescriptionTag`, `ProstheticSwappableIndex`, `PurchasedNewSwap`,
   `OrderedToBeIgnored`, `DisallowedUpgrades`, `RemoveIfLinkedOutpostDoorInUse`,
   `IsDisabled`. Non-saveable properties in the file (e.g. legacy `Condition`) are not
   applied here.
8. `linked` (§3.1).
9. `isoverride` (bool): "use prefab values" = (`isoverride` ≠ "the prefab currently
   comes from an `<Override>`"). When true, component attributes are ignored except
   those marked "always use instance values" (turret `BaseRotation`, `RotationLimits`;
   light `IsOn`, `LightColor`, `CastShadows`, `DrawBehindSubs` — not `Range`), and the
   scale is taken from the prefab.
10. Children, in order (names compared lowercase for the special ones):
    - `upgrade identifier level` → applied (unknown → warning).
    - `itemstats` → item stat values (talent item stats; `talents/05-stats-and-effects.md`
      §5.4). The writer emits `<itemstats>` after the item's components and upgrades and
      before stored swap states whenever the item's stat manager **exists**, even when
      empty; the manager is created lazily on first use (any read of an adjusted value
      by an engine, pump, reactor, battery, fabricator, deconstructor or repairable, or
      the stack size inside the item's inventory), so many machine items of a saved sub
      carry an empty `<itemstats />`. Only saved stats (`save="true"`; vanilla:
      `jengamaster`) are written inside it, as `<Stat type talent value/>`. Byte-exact
      regeneration must reproduce when the element exists (§4.7).
    - `previousswapstate` → stored for swaps.
    - anything else → a **component** element (§3.3.2).
11. Upgrades applied; `availableswaps` (identifier list); `markedfordeconstruction`.
12. `flippedx`/`flippedy` (§2.3).
13. Legacy upgrades by `gameversion` (§8.3).
14. Condition: if `conditionpercentage` exists, condition = value ÷ 100 × max
    condition. Else legacy `condition` (absolute); if > 0 and the prefab-default
    condition was full, it becomes full max condition; clamped to 0…max. The active
    sprite (broken sprites etc.) is chosen from the condition.
15. Each component's "item loaded" hook runs (e.g. doors size their door rect; nothing
    spawns while the sub is loading, see §6.3).

Observed: every item has `name` (often empty), `identifier`, `ID`, `rect` and the
saveable property attributes; `conditionpercentage` on 55 896, legacy `Condition`
only on 155; `linked` on 4 530.

#### 3.3.1 Hidden-container vent conversion

Before loading items, the loader checks whether any `Item` child has the tag
`hidden` in its `tags` attribute. If none does, the sub is of type `Player` and not
tagged `Shuttle`, then the **first** `Item` (in file order) whose identifier is `vent`
(case-insensitive) is loaded as `loosevent` instead, with the warning "There are no
hidden containers such as loose vents or loose panels in the submarine "`name`". …".
Only one vent is ever converted (the second-chance random roll in the code is never
reached because the "has hidden containers" flag is set by the first conversion). The
random generator seeded from the sub name is therefore never consumed (derived).
Observed: every vanilla campaign sub has at least one `hidden` item; only
`PowerTestSub` (not in any package) would be converted.

#### 3.3.2 Component elements

**The item's component list** (order matters for matching). It is built when the item is
created from the prefab (after the variant merge), depth-first, **children before their
parent**:
1. For each child element of the prefab `<Item>` in document order that is not one of the
   item's own special elements (sprites, `Body`, `Deconstruct`, `Fabricate`, `Price`,
   `Upgrade`, `trigger`, `aitarget`, …, `map-entity-prefabs.md` §1–§4): if its name equals
   (ignoring case) the name of a component class, that component is constructed.
2. While a component is constructed, each of **its** child elements that is not one of the
   generic component children (`requireditem(s)`, `requiredskill(s)`, `statuseffect`,
   `isactive`/`isactiveconditional`/`activeconditional`) and not consumed by the
   component itself (client: `guiframe`, `sound`, `itemsound`, `hudoverlay`, …; turret
   sprites, propeller sprite, …) is tried as a component class name the same way; a match
   is constructed (recursively, same rule), marked as a child of the component, and
   **appended to the item's list immediately**. Other names are dropped silently.
3. The component itself is appended when its construction has finished, i.e. **after** all
   of its nested components.
4. Plugin components of DLC extension prefabs (for the item's identifier and tags, tags
   sorted) are appended last (none in vanilla 1.15.40.0).

A component's **name** is its element name **as spelled in the prefab XML** (case kept).
Example lists: `coilgun` (prefab `<Turret>` containing `<LightComponent>`, then
`<ConnectionPanel>`) → [`LightComponent`, `Turret`, `ConnectionPanel`]; `searchlight` the
same; `singularityreactor` (H&H: `<SingularityReactor>` with two nested lights, then two
top-level lights) → [`LightComponent`×2 (nested), `SingularityReactor`,
`LightComponent`×2 (top level), `ConnectionPanel`, `ItemContainer`, `Repairable`];
`pipeweakpoint1_water`: a `TriggerComponent` nested in a `TriggerComponent`.

**Saving** writes one element per component in this list order (so nested lights come
before their turret: every vanilla turret with a light is saved as `LightComponent`,
`Turret`, `ConnectionPanel`; 23 vanilla subs checked). Properties written: editable ones
always, other saveable ones when they differ from the property default.

**Loading** (component child elements of the saved `<Item>`, in document order):
- Each element is matched to the **first not-yet-loaded** component **of the whole list
  above** (nested components included) whose name equals the element name **exactly,
  case-sensitively**. Two `LightComponent` elements fill the item's light components in
  list order; matching by the prefab's top-level children only is wrong (it drops or
  misplaces the values of nested components: Humpback coilgun 584 saves its turret light
  with `Range="2048"`, which must replace the prefab's 2500). Only the order among
  components of the same name matters.
- Unmatched elements are ignored; components without an element keep prefab values.
- Every attribute whose name (case-insensitive) is a serializable property of the
  component is applied — **whether or not the property is flagged saveable** (the flag
  only controls writing). So `Reload`, `RecoilDistance`, `Spread`, `BarrelPos` of a saved
  `<Turret>` replace the prefab values (R-29 flak cannon: `Reload="1.7"` vs prefab 2;
  `turrets.md` §2.1). If "use prefab values" applies (§3.3 step 9), only properties marked
  "always use instance values" are applied (turret `BaseRotation`, `RotationLimits`;
  light `IsOn`, `LightColor`, `CastShadows`, `DrawBehindSubs`); in an item swap, also editable properties marked
  "transfer to swapped item".
- Child `requireditem` elements replace the prefab's required items (not on item swaps;
  not drawing-relevant).
- Component legacy upgrades by `gameversion` (§8.3) run after the attributes.
- Item swaps (campaign): if the old element has a different number of `LightComponent`
  elements than the new item has light components, saved lights are skipped.
- Observed component elements (top 10): `Holdable` 27 988, `ConnectionPanel` 21 193,
  `LightComponent` 16 447, `Wire` 16 300, `Repairable` 5 453, `ItemContainer` 5 015,
  `Door` 2 763, `Vent` 1 884, `MotionSensor` 1 559, `Controller` 1 258; 80+ kinds in
  total.

#### 3.3.3 Component state that affects loading or drawing

| Component | File state | Effect |
|---|---|---|
| `Door` | `IsOpen` (bool) | Open state 1 or 0 at load (no animation). The door's gap gets `Open` = open state (1 if the door is broken, condition ≤ 0). Broken doors disable their body. Window rect, sprite sizes from the prefab. |
| `LightComponent` | `LightColor` (RGBA; alpha = brightness), `Range`, `IsOn`, `CastShadows`, `DrawBehindSubs`, `Flicker`, `FlickerSpeed`, `PulseFrequency`, `PulseAmount`, `BlinkFrequency`, `PlantLight` | Light source parameters. `Range`, `IsOn`, `LightColor` always use the file values. Old-sub halving: §8.3. |
| `ItemContainer` | `contained`: slots separated by `,`, items stacked in one slot separated by `;`, each a source id (remapped §4.2; non-numbers skipped). `ExtraStackSize`, `AlwaysContainedItemsSpawned` (only for containers that spawn once). | Items are put into slots after all entities exist (§6.3); a slot index beyond the capacity (legacy) is not filled: those items stay loose (`item-containers.md` §10.2). Contained items are separate top-level `Item` elements; their own `rect` is overridden by the container's item positions. |
| `ConnectionPanel` | Child `input`/`output` elements (`name` attribute) each with `link w="<wire source id>" i="<0|1>"` children; `disconnectedwires` (comma list of wire ids). | Saved connections are matched to the prefab's connections **by index** among `input`/`output` elements, not by name. `w` is remapped; `i` = which end of the wire (0 = first) this connection is; missing `i` → the wire picks a free end. A connection keeps at most max(prefab `maxwires` (default 5), number of `link` children) wires. Wiring is initialised after load (§6.2). |
| `Wire` | `nodes="x1;y1;x2;y2;…"` (floats, sub-local, `;`-separated, odd trailing value ignored, bad numbers → 0), `Width`, `Hidden`/`HiddenInGame`, `NoAutoLock`, `UseSpriteDepth` | Drawn as straight segments between consecutive nodes, coloured with the wire item's colour; a wire with nodes but an unconnected end draws a hanging end. Draw depth depends on the item id (`id mod 100`) — another id dependency. A wire with no nodes and not active is not drawn. |
| `Holdable` | `Attached` (bool) | Attachable items: attached → fixed to the wall at the rect, no free body; not attached → free physics body at the rect centre. An attachable item whose `Holdable` element is missing (mod made it attachable later) uses the prefab's "attached by default". `Attached` is read even when prefab values are used. |
| `Turret` | `BaseRotation`, `RotationLimits`, … | Barrel angle and limits (drawing of turrets: renderer spec). |
| `ItemLabel` | `Text`, `TextColor`, `TextScale`, `Padding`, `IgnoreLocalization` | Text drawn on the item. |
| `DockingPort` | `MainDockingPort`, `ForceDockingDirection`, … | Docking of linked subs (§3.7). A wire on a docking port item is locked and hidden. |
| `Engine` | `RotationAffectsThrustDirection` | Forced false for subs older than 1.15 (§8.3). |

Item-level state that affects drawing: `SpriteColor`, `SpriteDepth`, `Rotation`,
`Scale`, flips, condition (broken sprites), `HiddenInGame`, disabled, container
membership.

### 3.4 `Hull`

1. Rect: `rect`; if absent, legacy `x`, `y`, `width`, `height` (each strict integer;
   missing/invalid → the entity fails to load, §8.2).
2. `water` (float, default 0): water volume in display units² (area). Clamped to
   0 … `w × h × 1.05` (over-pressure margin); NaN/infinite ignored. Water surface =
   bottom + volume ÷ width.
3. `linked` (other hulls of the same room, etc.).
4. `originalambientlight` (colour) when not blank.
5. Children: `decal id pos scale timer alpha` (decal prefab, position relative to the
   hull's top-left corner, defaults scale 1, timer 1, alpha 1); `ballastflorabehavior
   identifier …` (ballast flora state, `ballast-flora.md` §18; ids inside remapped).
6. `backgroundsections="<index>:<colour>:<strength>;…"`: painted background cells. The
   hull is divided into 16 × 16 cells, `floor(w/16)` × `floor(h/16)`, numbered row by
   row from the top-left (index = column + row × columns). Entries without exactly 3
   parts are skipped; an index out of range makes the hull's load fail after it was
   created (§8.2).
7. Properties (§2.4, defaults reset): `RoomName` (text key, e.g. `roomname.electrical`;
   display name = translated text or the raw value), `AmbientLight` (colour, default
   `0,0,0,0`), `Oxygen` (clamped 0…volume), `IsWetRoom`, `AvoidStaying`, `Scale`,
   `SpriteDepth`, `HiddenInGame`, `IsDisabled`, `DisallowedUpgrades`, `Layer`.
   `IsWetRoom` is forced true when the room name contains `ballast`, `bilge`,
   `airlock` or `dockingport` (any case); `AvoidStaying` reads true for wet rooms.
8. `oxygen` absent → oxygen = volume (full).

Observed: water > 0 in 287 of 3 117 hulls, and 215 have water above the volume (up to
exactly ×1.05); `backgroundsections` always present and always empty; `RoomName`
present on 3 114.

### 3.5 `Gap`

1. Rect: `rect` or legacy `x`/`y`/`width`/`height` (as hulls).
2. Orientation: `horizontal` present → true only if the value is exactly `true`
   (case-sensitive; `True` is false). Absent → horizontal when the rect is taller than
   wide. A "horizontal" gap is an opening in a vertical wall: water and characters move
   **horizontally** through it.
3. `Layer`, `HiddenInGame`, `IsDisabled` (bool). Legacy `Disabled` is **ignored**.
4. `linked` is **not** read. The gap finds its hulls itself (§6.2): for a horizontal
   gap, the points 1 unit left and right of the rect at mid-height; for a vertical gap,
   1 unit above and below at mid-width. Up to two hulls; a disabled gap does not
   register with its hulls. Lookup rule, link order and when linking reruns:
   `hull-water.md` §4.3–§4.4.
5. Open state is not stored: 1 (fully open) unless a door is linked (§3.3.3).

Observed values of `horizontal`: only `true`/`false`; 44 gaps carry the ignored legacy
`Disabled`.

### 3.6 `WayPoint`

1. `x`, `y` (strict integers, required): rect = `x, y, 16, 16` (so the position is
   `(x+8, y-8)`). Missing/invalid → the entity fails to load (§8.2).
2. `spawn`: spawn type, parsed **case-sensitively** as a flag set: `Path`, `Human`,
   `Enemy`, `Cargo`, `Corpse`, `Submarine`, `ExitPoint`, `Disabled`, comma-combinable,
   numbers accepted; invalid → `Path`. `Path` → a waypoint, anything else → a spawn
   point.
3. `Layer`, `IsDisabled` (legacy `Disabled` ignored), `idcarddesc`, `idcardtags`
   (comma list), `exitpointsize` (point), `tags` (identifier list), `job` (job prefab
   identifier).
4. Links: `ladders` (item id of a ladder), `gap` (gap id), `linkedto0`, `linkedto1`, …
   read in sequence until the first missing index (each strict integer). All remapped.
   Quirk: ladder/gap links are only resolved when the waypoint also has at least one
   `linkedtoN` (derived).

Observed spawn values: `Path` 29 075, `Human` 1 022, `Enemy` 189, `Corpse` 133,
`Cargo` 99, `ExitPoint` 2, `Submarine` 2.

### 3.7 `LinkedSubmarine`

A linked sub (shuttle, drone, elevator) is stored **inline**: the element is the
complete root of the linked sub (its header attributes and all its entity children),
renamed `LinkedSubmarine`, plus:

| Attribute | Meaning |
|---|---|
| `filepath` | Original file. Used only in the editor/when no inline data exists; in game the **inline** data is loaded, including its own `gameversion`. |
| `pos` | Vector; position of the placeholder in the parent's local space (truncated to integers). |
| `linkedto` | Int list: parent entities (docking ports, ammo sources), remapped by the parent. |
| `originallinkedto` | Parent docking port in the original file (remapped by the parent). |
| `originalmyport` | Own docking port id (stored raw; remapped by the child's own remap later). |
| `location`, `worldpos`, `posrelativetomainsub`, `purchasedlostshuttle` | Campaign: sub left behind in a level, absolute position, relative position, restored lost shuttle. |
| `cargocapacity` | Cargo crates. |

Loading:

1. A placeholder entity is created with an id from the parent remap's **"next free
   after the maximum"** counter (§4.3), never from an `ID` attribute.
2. In game it is loaded only if `location` is empty, or there is no level, or it equals
   the current level seed — or lost shuttles were purchased — and no sub switch is
   pending. Otherwise the placeholder still exists (it holds its id) but is not part of
   the loaded set (derived).
3. The child sub is loaded in the parent's post-load phase (§5 step 10) as a separate
   sub (§4.5). Errors: no child elements → "Failed to load a linked submarine (empty XML
   element)…"; no `Hull` child → "… (the submarine contains no hulls)."; both skip it.
4. Positioning: `worldpos` if set (mirrored levels mirror X), else the placeholder's
   world position. Then docking: the parent docking port is the first `linkedto` entity
   with a docking port, else any port already docked to the child; the child port is
   `originalmyport` (child-remapped), else the nearest child port with the same
   orientation and a compatible forced direction. The child is moved so the ports touch
   at the docked distance and they dock and lock. If the parent port is already taken,
   the child is placed below the parent instead.
   A shuttle that was bought back looks for the port in `originallinkedto` when `linkedto`
   names none. While the campaign's bought-back flag is set, every linked sub that finds its
   port is also made whole: walls mended, hulls dry with full oxygen, ballast flora gone.
5. Without any docking port: `posrelativetomainsub` is applied later, or an error
   "Something went wrong when loading a linked submarine…" if nothing is known. One with a
   `worldpos` stays there; every other one keeps its place beside the main sub when that is
   placed in the level.

Observed: 9 linked subs, none with `ID`; Remora, Kastrull, TutorialOutpost, two
beacon stations, NewIapetus, H&H DAVDisproportionateEscalation (`linkedto="147,171"`),
DSVMoralCompass, EmptyMine_01.

## 4. Entity ids (compatibility-critical)

Ids are 16-bit and must match the original exactly: the multiplayer protocol refers to
entities by id and clients load subs from their own files, and saves store ids.

### 4.1 Id space

- 0: "no entity".
- 65 535: entity spawner; 65 534: respawn manager; 65 533: dummy.
- **Submarine entities**: the n-th sub currently loaded (n = number of already loaded
  subs, from 0) gets **65 532 − n**. The first sub is 65 532, its linked shuttle 65 531,
  etc. (The count drops when a sub is removed, so ids can repeat; a collision throws.)
- Everything else lives in 1 … 65 531. At most 65 531 entities may exist; creating more
  throws "Maximum amount of entities (65531) exceeded!" with a top-10 prefab count.
- Creating an entity with an id that is already taken throws "ID `<n>` is taken by
  `<entity>`".

### 4.2 Remapping of file ids

For one entity list (a sub root, a `LinkedSubmarine` element, an outpost module), a
remap is built with an **offset** O (§4.3):

1. Collect the `ID` of **every direct child** (any element name, including skipped and
   failing ones and `LinkedSubmarine` elements) whose value is > 0. A duplicate value
   throws ("Duplicate ID: `<n>`") and aborts the whole load (the sub is not loaded).
2. Sort the distinct values. The k-th smallest (k from 0) maps to **O + k**. So ids
   are compacted: holes in the file disappear, relative order is kept.
3. Any other value (≤ 0, missing, or not present among the children) maps to 0
   ("unmapped").
4. The remap also keeps a **"maximum"** M = O + n − 1 where n is the number of distinct
   ids. Special cases: no children at all → M = O; children but none with a positive id
   → M = 0 (quirk, derived). Each request for a "next id after the maximum" increments
   M and returns it (used only by linked subs, §3.7).
5. A remap with a negative offset maps **everything** to 0 (used for outpost hallways,
   §4.6).

Every id reference inside the list goes through the same remap: `linked`,
`ItemContainer.contained`, `ConnectionPanel` `link w` and `disconnectedwires`,
waypoint `ladders`/`gap`/`linkedtoN`, linked-sub `linkedto`/`originallinkedto`,
ballast-flora ids. A reference that maps to 0 is either dropped or (for `linked` and
`linkedtoN`) kept as "unresolved" for cross-sub resolution (§4.5).

The remapped id is truncated to 16 bits; offsets near the top of the range can
overflow (derived; never happens with real data).

### 4.3 Choosing the offset

When a sub is created, after its submarine entity got its id: O = **1 + the largest id
of any existing entity**, ignoring submarine entities and ids above 65 532 (spawner,
respawn manager, dummy). With nothing loaded, O = 1.

Consequences:
- The first sub loaded in a round (entity list cleared by unloading) gets O = 1. For a
  game-saved file with ids 1…N (all vanilla player subs, §9) the runtime ids equal the
  file ids.
- Every later sub starts right after whatever exists at that moment, including entities
  created during earlier subs' post-load steps (§4.4) and linked-sub placeholders.

### 4.4 Creation order and ids from other sources

- Entities are created in **file order** (§1.3); their ids come from the remap, so the
  order of creation does not change the ids of entities with valid `ID`s.
- An entity created with "unmapped" (0) gets, **at creation time**, the first free id
  searching upward from the sub's offset O (stopping at 65 532). Within a sub load this
  can collide: if an id-less element comes **before** an element whose remapped id is
  O, the id-less one takes O and the later one fails with "ID … is taken" (it is then
  skipped as a failing entity, §8.2) (derived). Id-less elements after all others take
  the first hole (from a skipped element) or the first id above the sub's range.
- Entities that **fail** after creation keep their id (§8.2); entities whose prefab is
  missing are never created, so their remapped id becomes a hole that later "first
  free id" searches fill.
- Entities created during a load **besides** the file's own:
  - Linked-sub placeholders: "next after maximum" (§4.2).
  - A door with no linked gap creates a gap in its post-load hook (first free from O).
    Never in vanilla (all 2 763 doors link a gap).
  - Breach gaps on damaged walls and docking hulls/gaps take an id and free it at once;
    they do not consume ids permanently.
  - Containers that spawn their default contents (`SpawnWithId`) during post-load in
    single-player when no entity spawner is active: the new item has no sub, so it takes
    the first free id **from 1**. In multiplayer, and when the round's spawner exists,
    they are queued instead. Outposts and ruins defer this to their first update.
    Whether this happens for a given vanilla sub depends on its container contents
    (UNVERIFIED for each sub; check by dumping ids after load in the original).
- Ids are also consumed later by characters, spawned items, etc.; not part of loading.

### 4.5 Linked subs and cross-sub links

1. The parent loads; its placeholders get ids O_p + n_p, O_p + n_p + 1, … (in file
   order).
2. Parent post-load hooks run for all non-placeholder entities first (§5 step 10);
   then each placeholder, in order, loads its child sub. The child sub's submarine entity
   gets 65 532 − (subs loaded so far); its offset O_c follows §4.3 (so right after the
   parent's placeholders and anything spawned meanwhile).
3. Child entities whose `linked`/`linkedtoN` references were unmapped in the child's own
   remap are then resolved against a remap of the **parent's** element with the
   parent's offset (cross-sub links, e.g. a shuttle's port to the main sub's port); a
   resolved link is added in both directions when the target is linkable. References
   that resolve to a non-existent entity crash the load (derived). Remaining unresolved
   references are dropped.
4. Child subs load recursively (a linked sub's own linked subs follow the same rule).

### 4.6 Outposts and other subs in a round (summary)

Round start order (derived, `GameSession`): unload everything → main sub (with its
linked subs) → second main sub in PvP → mission subs → level generation, which creates
outposts, wrecks, beacon stations and ruins in its own order. Each follows §4.3 at its
own creation time.

Outposts generated from modules use one sub entity and offset O; each module is loaded
with its own remap at the current offset, and the next module's offset is 1 + the
largest id among the entities actually created for the previous module. Hallways are
loaded with a discarding remap (all ids "first free from O", all `linked` dropped).
The full generation (module choice, RNG) belongs to a future outpost spec.

### 4.7 Saving (for round trips)

The game saves entities sorted by **runtime id**, each with its runtime id as `ID`
(placeholders write no `ID`). Hence game-written files are in ascending id order, and
loading them again compacts the ids (§4.2). Observed: every vanilla file is in
ascending `ID` order; player subs use 1…N without holes except Berilia (2 599 ids up to
2 600); 50 files (mostly outpost modules) have holes.

### 4.8 Worked examples

- **Dugong** loaded alone: sub entity 65 532; O = 1; entities 1…880 = file ids.
- **Humpback**: 65 532; 1…1029.
- **Remora**: sub 65 532; entities 1…1413 = file ids; the `LinkedSubmarine` placeholder
  1414; the drone sub entity 65 531; drone O = 1415 → its 179 entities 1415…1593 in the
  order of their inline ids — assuming nothing was spawned during Remora's post-load
  (§4.4, UNVERIFIED).

### 4.9 Writing items (original) and regenerating the current submarine (Abyssal)

**Original item element** (an item writes itself the same way into a `.sub` file and into a
character inventory of the session document, `save-format.md` §5.9.4): attributes `name`
(the prefab's original name), `identifier`, `ID` (runtime id), `markedfordeconstruction`
(bool), then when applicable `pendingswap`, `rotation` (≠ 0), `isoverride`, `flippedx`,
`flippedy`, `availableswaps`, `healthmultiplier` (≠ 1), then `rect` = "x,y,w,h" with x, y the
item rectangle's top-left relative to its submarine's hidden position (0 without a
submarine) truncated to integers and w, h the current size for resizable axes else the
prefab default size, then `linked`, then the item's serializable properties (editable ones
always, other saveable ones when they differ from their default; `Tags` holds the
**instance** tags, so ID-card access tags and `name:`/`jobid:` tags live here), then one child
element per component in component-list order (§3.3.2), upgrades, `itemstats` (§3.3 step 10),
stored swap states, and finally `conditionpercentage` (G format) with any legacy `condition`
attribute removed. The `IdCard` component's element carries the §9.1 properties of
`character-info.md`; `ItemContainer` carries `contained` (§3.3.3).

**Abyssal regeneration** (`save-format.md` §6.3, §12.7). Abyssal does not serialise every
property and component from scratch. It regenerates the current submarine's document as a
lossless edit of the document the round loaded:

1. **Ids.** Every entity that came from the document keeps the `ID` it had in the document
   (so every id reference inside unchanged elements stays valid). Every other written entity
   (spawned during the round, or carried into the submarine from an outpost) gets a fresh id:
   the largest numeric `ID` in the document + 1, + 2, … in runtime id order. The two id
   spaces never overlap. The original writes runtime ids instead; both load to the same
   entities because the loader remaps every id (§4.2). The id map (runtime → written) is the
   one every other reference of the same save uses (`save-format.md` §6.4).
2. **Which items are written**: every live item whose submarine is that of the document (for an
   item inside containers: its root container's submarine), except items anywhere inside a
   character inventory (crew, creatures, NPCs; they are written into the session document)
   and removed items. Items of the document that are no longer written are dropped with their
   elements. Non-item entities (structures, hulls, gaps, waypoints, linked-submarine
   placeholders) are kept, with the state of step 3c.
   **Each linked submarine that is loaded is a document of its own** (its `LinkedSubmarine`
   element): all steps apply to it with its own ids, coordinates and version. One that is not
   loaded (left in another level) keeps its element with everything in it.
3. **Kept items**: the source element with these values regenerated from live state:
   `conditionpercentage` (live condition ÷ max condition × 100, float text G; `condition`
   removed), `rect` x and y for free items with a physics body (live position, the source
   width and height kept), `tags` (instance tags joined with `,`; written only when they
   differ from the source's tag set), the `contained` attribute of each `ItemContainer`
   child (live contents, slots joined with `,`, stacked items with `;`, written ids; created
   when the element is missing and the container holds items), and the `IdCard` element's
   properties when the item has one.
4. **New items** that have an element elsewhere (carried over from the main submarine to a
   shuttle or back, or taken out of somebody's inventory) are written from that element: without
   `linked`, `i` and nested `inventory` children, with the new id and place, then like step 3.
   Others get a fresh element with the original's attribute order but only the values
   that matter for loading: `name`, `identifier`, `ID`, `markedfordeconstruction="False"`,
   `rect` (live position, prefab size), `tags` when the instance tags differ from the
   prefab's, one `ItemContainer` element with `contained` per container component (in
   container order) when the item has containers, an `IdCard` element when it is an ID card,
   then `conditionpercentage`. Every other property loads from the prefab (§3.3 step 7 applies
   only present attributes), which equals the original's result for items whose properties
   were never changed at runtime.
5. **Order**: the document's elements in source order (dropped ones removed), new items
   appended at the end in runtime id order. The header keeps the source attributes except
   `gameversion` (`save-format.md` §12.6: the higher of the target version and the loaded
   one), `lowfuel` (the condition of all `reactorfuel` items aboard and in docked player
   submarines adds up to less than 200), `cargocapacity` (slots of the cargo containers of the
   submarine and the docked ones of its type, plus the `cargocapacity` the linked elements were
   loaded with) and `initialsuppliesspawned` (true once the placer ran). Before anything else,
   values that a newer version overrules (§8.3 item 1) are changed in the document: its version
   is raised, so the original would not do it any more.
   **3b. Component state.** For each component element of an item (matched to the component as
   the loader does, §3.3.2) the state a round changes is compared with what loading the element
   would give (attribute, else the prefab's, else the property's default) and written only when it
   differs, so an untouched submarine keeps its text. State is: `Door` IsOpen, Stuck, IsStuck;
   `LightComponent` IsOn, LightColor; `Pump` FlowPercentage, IsOn, Disabled; `PowerDistributor`
   its `PowerGroup` children (a group without a name of its own is written without one, and none
   are written while all are as new); `PowerContainer`
   Charge, RechargeSpeed; `RelayComponent` IsOn; `Reactor` PowerOn, AutoTemp, LastUserWasPlayer,
   Temperature, fission and turbine rates with their targets, CorrectTurbineOutput; `Steering`
   AutoPilot and the three destination flags; `Sonar` UseMineralScanner; `MemoryComponent` Value;
   `ItemLabel` Text, TextColor; `WifiComponent` Channel, channelmemory; `CustomInterface`
   ElementStates, Signals; `Terminal` history; what signals set: Output and FalseOutput of the
   gates, comparisons, signal checks and regular expressions, TargetSignal, Modulus, Exponent,
   Delay, Frequency, OutputType, SelectedConnection; `ItemContainer` AlwaysContainedItemsSpawned of
   containers that fill once; `Fabricator` AmountToFabricate, IsActive and the item being
   made; `Deconstructor` mode, IsActive; `Quality` level; `Holdable` Attached; `ConnectionPanel` Locked,
   links, disconnectedwires; `Wire` nodes; `CircuitBox` contents; `Planter` water, fertilizer,
   salinity and the wanted water; `Growable` health and the properties of the plant, with its vines
   as children (`growables.md` §19; these replace the vines the element had); `GeneticMaterial`
   taint and drawback. `IsActive` of lights and pumps
   repeats IsOn and is applied after it: corrected where the element has it, never added. Tuning
   values (MaxFlow, Capacity, …) are never written: they read back with upgrades applied.
   Components without an element get one only when the prefab alone would load a wrong state.
   The same is done for the elements of items inside character inventories, where no wire leads
   anywhere. The item itself: `OrderedToBeIgnored` and `markedfordeconstruction` as the crew was
   ordered.
   **3c. Other entities.** `Hull`: water and Oxygen (differences below one unit are rounding),
   `backgroundsections` (the painted cells), `decal` children, `BallastFloraBehavior` (item ids mapped, claims of items outside the document
   dropped); `Structure`: `section` children of damaged or ignored sections.
   **3d. Linked submarines.** For each loaded one, in placeholder order: left behind by the
   main submarine (`round-flow.md` §7.4) → `location` = the level's seed and `worldpos` = its
   position (X turned over in a mirrored level); otherwise both are removed and
   `posrelativetomainsub` = its offset from the main submarine. `purchasedlostshuttle` goes in
   both cases. One that was not loaded keeps its element unchanged.
   **3e. Property of an outpost.** Items that belong to an outpost of this level carry
   `AllowStealing` (false unless everybody may take them) and `OriginalLocationSeed` (the level's
   seed). When a round in an outpost level starts, items aboard or in inventories with
   `AllowStealing="False"` and the seed of this level are illegitimate again
   (`reputation.md` §4.3).
6. `checkval` (a random number that only multiplayer compares) and `description` are kept.

**Reused ids (Abyssal).** An id that became free during the round can belong to an item made later. Such an item is new to the document
whatever its id: the element with that id described the one that is gone. Items that are switched off (`IsDisabled`) are not in the
round's item list; their elements stay as they are.

### 4.10 What the original writes, and what Abyssal does with it

"Kept": the source text stays. "State": written from the running round when it differs (§4.9).
"—": cannot change in a single-player round.

| Element | Attributes and children | Abyssal |
|---|---|---|
| root, `LinkedSubmarine` | `gameversion`, `lowfuel`, `cargocapacity`, `initialsuppliesspawned` | state (step 5) |
| | `noitems` | state when the crew changes the submarine and takes its things along |
| | `checkval`, `description`, `dimensions`, everything else | kept |
| | `previewimage` | kept (the original drops it) |
| `LinkedSubmarine` | `location`, `worldpos`, `posrelativetomainsub`, `purchasedlostshuttle` | state (step 3d) |
| | `pos`, `linkedto`, `originallinkedto`, `originalmyport`, `filepath` | kept |
| | contents | state, like the main submarine |
| `Structure` | `section` (damage, OrderedToBeIgnored) | state |
| | everything else, `Upgrade` | kept; upgrades and exchanges by `upgrades.md` §13 |
| `Hull` | `water`, `Oxygen`, `backgroundsections`, `decal`, `BallastFloraBehavior` | state |
| | `originalambientlight`, `AmbientLight`, `RoomName`, … | kept |
| `Gap`, `WayPoint` | all | kept |
| `Item` | `ID`, `rect`, `tags`, `conditionpercentage`, `OrderedToBeIgnored`, `markedfordeconstruction`, `AllowStealing`, `OriginalLocationSeed`, `pendingswap`, `PurchasedNewSwap` | state |
| | `rotation`, `Scale`, flips, `Layer`, `healthmultiplier`, `availableswaps`, `SonarLabel`, `ProstheticSwappableIndex`, … | kept |
| | `MaxRepairConditionMultiplier`; `DescriptionTag`, `SpriteColor`, `SpriteDepth`, `NonInteractable`, `InvulnerableToDamage` when a status effect set them | state |
| | `HasBeenInstantiatedOnce`, `OnInsertedEffectsApplied` | kept; absent on new items (one vanilla use: none) |
| | `itemstats`, `Upgrade`, `previousswapstate` | state, kept, kept |
| component elements | the state of step 3b | state |
| | tuning values, `requireditem` children, `Msg`, `GuiFrameOffset`, `LockGuiFramePosition` (Abyssal remembers moved windows for the session only) | kept |
| | `Controller` limb positions and `PermanentSaveId` | kept; nobody sits in a machine after loading |
| | `DockingPort` `WasDocked` | kept |
| | `Wearable` `variant` | kept; vanilla items have one variant |
| | `SwappableProsthetic` mode | kept (the component has no behaviour yet) |
| | properties changed by hand in the wiring interface (`InGameEditable`) | Abyssal has no such interface yet; what signals change is state |
| unknown elements and attributes | | kept |

## 5. Load sequence

Creating a sub from a header + root element:

1. Create the submarine entity (id §4.1); add it to the loaded list.
2. Copy the header (§1.2).
3. **Hidden position** H: start at (−50 000, 10 000), plus the level height on Y if a
   level is set; then for every loaded sub (including this one, whose borders are still
   empty) negate X and add that sub's border height + 5 000 to Y. (First sub: X =
   +50 000.) Internal: entity rects live at local + H (§7).
4. Offset O (§4.3).
5. Load the entities (§1.3, §3) — or, for generated outposts, the module loader.
   Each new map entity is inserted into the global map-entity list by the ordering rule
   of `sub-editor/02-entity-editing.md` §1.2 (spriteless entities appended, damageable
   walls sorted by descending sprite depth, others after the first entry with the same
   prefab, else after the first with the same texture); that order decides hit testing
   and draw batching.
6. For linked children: cross-sub link resolution (§4.5 step 3).
7. **Recentring**: if the sub has hulls, take their bounding box (left = min x, right =
   max right edge, top = max y, bottom = min (y − h)); centre = midpoint; each
   coordinate is truncated toward zero to a multiple of 16. Move every entity of the
   sub (rect, integer-truncated; wire nodes as floats) by −centre; outpost module
   offsets too. Observed: vanilla subs are already centred (offset 0 for Humpback,
   Dugong, Azimuth, Remora).
8. Build the sub's physics body from its walls and hulls at H; outposts/ruins are
   static. Build the entity grid.
9. Move every entity of the sub by +H.
10. Loading ends. **Post-load** (on the list of entities this load created, in order):
    a. Initialise links (§6.1).
    b. For each entity except placeholders, skipping removed ones: its post-load hook
       (§6.2, §6.3); then, if disabled, apply "disabled".
    c. All items find their hull, all gaps find their hulls, all waypoints find their
       hull (global, all subs).
    d. Linked subs load (§3.7, §4.5).
    e. Dropped stacks: loose stackable items of the same prefab within 10 units on both
       axes, with an enabled body and not hidden, are merged into one dropped stack.
11. Exit points (waypoints with `ExitPoint`) collected; editor-only placeholder links.
12. Outpost flags (§6.4).
13. Hulls without a room name get one generated (§6.6).
14. Layers hidden by default disabled (§6.5).
15. Client: lighting and wall convex hulls rebuilt.
16. Old-light halving (§8.3).
17. Outdoor path nodes built from waypoints outside hulls (no entities created).

A load that throws (duplicate id, missing `name` on a structure, bad cross-link,
§8.2) aborts the sub; entities already created stay registered until the next unload
(derived).

## 6. Post-load steps

### 6.1 Links

- For each entity with stored link ids, the targets that exist are put in its link
  list in order; missing targets are dropped silently. Links are **one-directional** as
  stored (the game normally stores both sides).
- For each link, the linking entity's prefab may hide the target (prefab
  `hidelinkedentity`/`hidelinkedentities` rules) — such targets are hidden (§3.1).
- Waypoints then resolve their `gap` and `ladders` (quirk §3.6).

### 6.2 Structural relations

- Gaps: find their two hulls (§3.5) and register with them (not if disabled).
- Doors: find the first linked gap (creating one if none, §4.4), set its open state,
  orientation (prefab `autoorientgap`) and whether it passes ambient light (doors with a
  window). Client: build the door's convex hulls. Broken doors: body disabled.
- Connection panels: wires from `link`s are connected (skipped if the wire item is
  missing); the wire's free body is disabled; node ends are fixed up to the connection
  positions. Disconnected wires are registered.
- Docking ports: wires locked/hidden; ports linked to other ports dock.
- Items attach to walls or get free bodies (§3.3.3 `Holdable`).

### 6.3 Containers

Contained items are inserted into their slots (no swapping or combining, condition
ignored) with the container rules; items the rules refuse, and items listed at a slot
index beyond the capacity (legacy saves), stay loose where the file put them
(`item-containers.md` §10.2). Default contents may spawn (§4.4). Contained item
positions are updated.

### 6.4 Outposts

For outposts (and subs docked to them): items become stealable or not, may become
indestructible (multiplayer setting, not for player-owned outposts or when a mission
forces destructible outposts), connection panels are locked against rewiring and
attached items cannot be detached (unless the generation parameters allow it); walls
marked "indestructible in outposts" become indestructible. Not drawing-relevant.

### 6.5 Layers

Outside editors, every layer named in `layerhiddenbydefault` is disabled: all entities
of the sub whose `Layer` equals it (case-insensitive identifier comparison) are set
disabled (invisible and inactive). Observed: AI subs such as `Dugong_NPC` hide
faction layers (`Coalition, Separatists, Pirates`).

### 6.6 Room names

A hull with an empty `RoomName` gets `RoomName.ReactorRoom` (contains a reactor),
`RoomName.EngineRoom` (engine), `RoomName.CommandRoom` (steering and sonar),
`RoomName.Ballast` (item tagged ballast), or `RoomName.Airlock` (has a gap to the
outside with a door; for a sub of type `Outpost` or `OutpostModule` whose module flags
are non-empty, only if those flags include airlock), checked in that order. Otherwise
the name is `RoomName.Sub` + a position name from the hull centre and the sub's borders
(`Borders`: top-left corner, y-up, top = `Y`):

- vertical band: `Top` if centre y > borders top + 0.66 × borders height, else `CenterY`
  if > top + 0.33 × height, else `Bottom`;
- horizontal band: `Left` if centre x < borders left + 0.33 × width, `CenterX` if <
  left + 0.66 × width, else `Right`;
- the combined name is one of `TopLeft`, `TopCenter`, `TopRight`, `CenterLeft`,
  `Center`, `CenterRight`, `BottomLeft`, `BottomCenter`, `BottomRight` (all nine
  `roomname.sub…` text keys exist in the install).

The vertical test adds fractions of the height to the **top** edge in a y-up frame,
which looks inverted (in a single consistent frame every hull would land in `Bottom`);
the hull rectangle at this point is at the hidden position (§5 step 9) while the borders
are sub-local, so the actual band depends on that offset. **UNVERIFIED**: load a sub with
unnamed hulls in the original and read the generated names (expected test: the same sub
gives the same nine-way names in Abyssal). Rule and keys: `sub-editor/04-hulls-gaps-waypoints.md`
§4 (applied 2026-12-21 from its findings).

### 6.7 Not done at load

No content-package checks, no validation that `dimensions` or `checkval` match, no
removal of entities whose prefab is missing (they were never created; §8.1 reports
them).

## 7. Placement in the world

### 7.1 Local, hidden and world positions

- **Local**: file coordinates after recentring (§5 step 7). The origin is the snapped
  centre of the hull bounding box.
- **Hidden**: local + H. This is where entity rects are stored internally; inside-sub
  physics runs there (relevant for the physics spec).
- **World**: local + the sub body's world position. The sub's "position" is body
  position − H. Drawing uses the body's interpolated draw position the same way.
- Placing a sub at world position P sets its body to P; entities follow. Linked subs
  are positioned by docking (§3.7).

Abyssal's renderer only needs local coordinates and the sub's world position; H matters
only for internal state that must match the original (physics, network positions).

### 7.2 Horizontal flip of a whole submarine (`FlipX`)

Sources: `S/Map/Submarine.cs` (`FlipX`, `SetPosition`), `S/Map/SubmarineBody.cs` (constructor,
`FlipX`), `S/Map/MapEntity.cs` (`FlipX`, `Move`), `S/Map/Structure.cs`, `S/Map/Hull.cs`,
`S/Map/Gap.cs` (`Move`), `S/Items/Item.cs` (`FlipX`, `Move`, `Position`), item components
`DockingPort`, `TriggerComponent`, `ItemContainer`, `Engine`, `Turret`, `Holdable`,
`Controller`, `Signal/Wire`, client `LightComponent`, `RangedWeapon`; callers
`S/Map/Levels/Ruins/RuinGenerator.cs`, `C/DebugConsole.cs` (`flipx`),
`S/Events/Missions/CombatMission.cs`, `S/Events/Missions/SubmarineEncounterMission.cs`,
`S/Networking/RespawnManager.cs`. Derived, not yet checked in the running game.

**Callers.** Alien ruins in mirrored levels, right after positioning
(`level-ruins-wrecks.md` §2.1 step 7); the `flipx` console cheat (single player only: online
it prints an error; flips the main sub if it has a body); combat missions (the second sub,
after it is placed, when the mission says so); submarine encounter missions (after the
mission sub is moved into place, before its crew is created); the respawn manager (team 2's
respawn shuttle right after loading, while still at its hidden position). Wrecks, outposts
and beacon stations are never flipped.

**Effects on ids and randomness.** The flip creates and removes no map entity of its own and
draws from no stream. Docking ports re-dock (steps 7–8); dock/undock create and remove the
docking hulls and gap, which take an id and free it again (§4.4), so ids end where they
started. Undocking in step 8 applies the undock effects (sounds, status effects; any draw they
make is theirs, `docking-port.md` §9).

**Mirror rule for one entity** ("mirror"): toggle its flipped-X flag; then, if it belongs to a
sub and is mirrored relative to it, rel = (entity world position − sub world position) with
y := 0, computed in single precision as written (entity world position = (sub body position −
H) + entity position, where entity position is the rect centre (x + width/2, y − height/2) in
float, or the body position for items with a body); move the entity by −2 × rel, each axis
**truncated toward zero** before it is added to the integer rect. (So the mirror is about the
sub's local x = 0, to within one pixel; the float rounding at large coordinates must be
reproduced.) Moving a hull also re-finds all item hulls and gap links and resets its water
surface from its volume; moving a gap re-finds its hulls (unless it skips rechecks); moving an
item moves its body (ignoring contacts) and its components, and re-finds its hull if it has a
body; moving a structure moves its sections and bodies.

Steps, for sub S (a list of subs already being flipped is passed down; it starts as [S]):

1. Add S to the list; toggle S's flipped flag. Re-find the current hull of every item.
2. Snapshot: items of S that have a body ("body items"); all map entities of S (list order).
3. **Non-item entities** of the snapshot, in order:
   - linked-sub placeholder without a loaded sub: new rect top-left := (mirror of its centre
     about S's body position: (centre − body) with x negated, + body), truncated, size kept
     (the centre value becomes the top-left corner — quirk; the placeholder's centre is in the
     hidden frame while the body position is in the world frame, also a quirk; reproduce);
   - placeholder whose loaded sub is not in the list: that sub := position (its body position −
     S's body position with x negated + S's body position), moving its docked subs except
     those in the list (§7.1, `docking-port.md` §11); then flip that sub recursively with the
     list;
   - everything else (structures, hulls, gaps, waypoints, other map entities): mirror.
     Structures additionally: the sprite flip toggles if the prefab sprite can flip (client);
     stairs swap direction and rebuild their stair bodies; walls with a body that are not
     disabled re-split into sections and rebuild their section bodies with the flipped rules
     of `wall-damage.md` §3.5 (damage kept by section index, §10.1). A structure's rotation is not
     negated (its body rotation formula depends on the flag, `wall-damage.md`). Hulls, gaps and
     waypoints have no further flip state.
4. Move every snapshot entity by −H (into the local frame).
5. Rebuild S's body: remember the body type and the body's world position; remove the old
   body; build a new one (`physics.md` §3.3) — this recomputes the convex hull, the
   fixtures and the borders (`outpost-generation.md` §16.5.1). Items are still at their
   **unflipped** positions here: their door "outside" fixtures and static fixtures are placed
   at the item position with x negated because S is now flagged flipped, but the borders'
   extents use the unflipped item quads (quirk: borders after a flip mix mirrored walls/hulls
   with unmirrored item static bodies). Restore the body type; set S's position to the
   remembered one, passing the list minus S (docked subs follow; docked **static** subs are
   undocked without effects — the default of `SetPosition`). Rebuild the entity grid;
   recompute the convex hull again (no change).
6. Move every snapshot entity by +H.
7. **Items**, two passes over the global item list (all items; pass 1 skips items with a
   docking port, pass 2 handles only them, because ports read the already flipped doors):
   - a body item of the snapshot: re-assign it to S; if S's position is exactly (0, 0) (the
     body still at H, e.g. the freshly loaded respawn shuttle) first move the item by −H;
   - otherwise skip items not in S;
   - flip the item (below); then, if its prefab cannot flip but allows editor rotation:
     rotation (degrees) := −rotation.
   **Item flip**: mirror (but an item in any inventory — container or character — is not
   moved, only its flag toggles). If the prefab cannot flip: clear the flag again and stop
   (nothing else). Else: if editor rotation is allowed, rotation := wrap to (−π, π] of
   −rotation; client: toggle the sprite flip if the sprite can flip; flip every component (in
   component order); reposition contained items (`item-containers.md`).
   **Component flips**:
   - docking port: if docked: horizontal ports recompute their direction from the target
     (`docking-port.md` §4.1, own dir reset to 0 first) and give the target the opposite;
     undock without effects, dock, lock as a network message without effects and **without
     moving subs**;
   - trigger: re-place its physics body (body offset × scale, x negated when flipped);
   - item container (with a body): every contained item whose body is enabled and faces a
     different direction than the container's body is flipped as well (contained items of S
     are also visited by the item pass itself, so their flag can toggle twice — order
     dependent; reproduce);
   - engine: propeller position x negated;
   - turret: unless the rotation range is the full circle (min ≈ 0 and max ≈ 2π, near
     equality): min := π − min, max := π − max, swapped; barrel position x := width / scale −
     x; both limits raised by 2π while min < 0; target and current barrel rotation := the
     middle of the range. Always: fixed firing position x := width / scale − barrel position
     x; transformed barrel position and turret lights refreshed (`turrets.md`);
   - holdable: both hand positions x negated; its body's facing direction negated;
   - controller: facing direction Left ↔ Right (None kept); user position x negated; each
     limb position mirrored about the item's integer rect centre in scaled item space;
   - wire: skipped while in an inventory; when flipped relative to the sub (always here) every
     node's x is negated (nodes are in the sub's local frame); sections rebuilt;
   - light (client): toggle the light sprite flip if the prefab sprite can flip; recompute
     the light transform;
   - ranged weapon (client): crosshair refresh timer;
   - all others: nothing.
8. For every docking port in the **world** (not only S's) that has a docking target: undock
   (with effects) and dock again (soft phase only — they lock again through their normal
   update, `docking-port.md` §6–§7).
9. Re-find item hulls and every gap's hulls (`hull-water.md` §4.3; the linked-hull order of
   mirrored gaps follows the new geometry). Client: recompute the light convex hulls of S.

Not flipped: characters inside S (they keep their world positions), S's own flag is not
saved (items and structures save their own `flippedx`, §2.3), and the level is not involved.

Edge cases: an item that cannot flip still moves (step 7); a placeholder whose sub is already
in the list is left alone; a flip of a sub with no hulls rebuilds the 1×1 fallback body.

Test plan: hand-written sub with an asymmetric wall layout, a stair, a door with a gap, a
hull pair, a ladder with waypoints, a turret with limited rotation, an engine, a controller,
a wire with nodes and a container with an item: after one flip, every rect, node, rotation
and flag matches hand-computed values (including the truncation of −2 × rel at an odd rect
width); after two flips the sub equals the original except for the documented quirks (border
mix, placeholder corner). Ruin parity: mirrored levels from the probe — ruin entity rects
after flip and the `Ruins`/`Voronoi` equality values.

## 8. Errors and legacy

### 8.1 Prefab lookup

- **Structures**: by `identifier` (case-insensitive). Empty identifier (legacy files):
  by `name`, compared case-insensitively with each map-entity prefab's display name,
  original name or alias; when several match, prefer one not hidden in menus, then a
  non-variant item; only a structure prefab counts. An empty identifier **and** empty
  name makes the lookup throw and aborts the sub (derived). Structure aliases do not
  include the structure's own name (quirk: the code drops it).
- **Structure → item**: if no structure prefab is found but an item prefab matches
  (§ below), warning "Could not find a structure with the identifier … Converting to an
  item." and the element loads as an `Item`.
- **Items**: identifier empty → use the legacy identifier `legacyitem_` + `name` with
  spaces removed. Look up by identifier; if not found and `name` is not empty, any
  prefab whose aliases contain the lowercased name; then any prefab whose aliases
  contain the identifier **as written** (aliases are lowercase, so only a lowercase
  identifier matches). Item aliases include the prefab's original name, lowercased.
  Not found → error "Error loading item - item prefab "`name`" (identifier
  "`identifier`") not found." and the item is skipped.
- There is no `replacementidentifier` attribute in the format; the only identifier
  replacement is the vent conversion (§3.3.1).
- Abyssal: report every missing prefab with the file and identifier; skip the entity
  like the original. A missing prefab does not refuse the sub.

### 8.2 Malformed data

| Problem | Original behaviour |
|---|---|
| Unknown element name | Error, skipped (§1.3). |
| Duplicate positive `ID` among the children | Exception: the whole sub fails to load. |
| `Structure` without a `name` attribute (exact lowercase name required here) | Exception: the whole sub fails to load (derived; vanilla always has `name`). |
| Item without `name` attribute | Error "Error while loading entity of the type Item.", skipped. |
| Hull/Gap legacy `x`/`y`/`width`/`height` or waypoint `x`/`y` missing or not an integer | Error "Error while loading entity of the type …", skipped (before creation, no id taken). |
| `linked`/`linkedtoN` item not an integer, hull `backgroundsections` index out of range, other exceptions after the entity exists | Error "Error while loading entity of the type …". The entity **stays registered** with its id but is left out of the loaded set: no post-load hook, not in containers (derived). |
| Rect component not an integer | That component 0 (§2.1). |
| Attribute value unparsable | Per `xml-reading.md` §4: helper getters log an error and use the default; `[Serialize]` properties silently keep the default. |
| Section index out of range | Error, ignored. |
| Unknown upgrade | Structures: error; items: warning. Not applied. |
| Unknown component element | Ignored silently. |
| `gameversion` not a version | Exception while reading the header: sub unusable (derived). |

Abyssal never panics on any of these; aborting cases become a reported load failure of
that sub, matching the original's outcome.

### 8.3 Legacy upgrades by `gameversion`

Let V = the sub's `gameversion` (the inline one for linked subs; for outpost modules
the module's own version while it loads; campaign character inventories use the save's
version — out of scope).

1. **Prefab version upgrades** (structures, items, item components): every
   `<Upgrade gameversion="X" …>` child of the entity's **prefab** config with V < X is
   applied in prefab order: each other attribute sets the same-named property of the
   entity (items: also of any component); a value starting with `*` multiplies the
   current value (int, float, vector, point), `+` adds; `refreshrect="true"` resets
   non-resizable axes to the prefab size; `unlockrecipe(s)` unlocks recipes in the
   campaign. With `campaignsaveonly="true"` the comparison uses the campaign save's
   version instead of V. A container child of the upgrade replaces the containables entry by
   entry, and from then on that list holds for every slot, those of sub-containers too;
   `<ClearSubContainerRestrictions>` gives the last slots, as many as there are main ones, the
   container's stack size and takes their icons. Elements without `gameversion` are ignored (error if they have
   content). Unknown properties → warning (client only). Observed in vanilla items: 44
   files, e.g. `0.10.0.0 scale="*0.5"` (101×), `0.10.0.0 scale="0.5"` (100×),
   `1.15.2.0 lightcolor=…`, `1.15.5.0 VulnerableToEMP="false"`,
   `1.15.34.1 allowingameediting="true"`.
2. Structures, V < 0.19.10 and a level is loaded: crush depth raised to at least the
   level's initial depth (real-world) + 500.
3. Structures, client, V ≤ 1.2.7.0: the old tiled-sprite texture-offset behaviour is
   re-created by recomputing `TextureOffset` from the flips, scale, source rect and
   size (renderer detail; specify with structure drawing).
4. Engines, V < 1.15: rotation does not affect thrust.
5. Lights, V < 0.8.9.0 (or no version), only when loaded outside the editor through
   the path that shows errors (round start, not via the plain load used for linked
   subs): error "The submarine "`name`" was made using an older version…", and every
   light component of items not in an inventory and without a body gets its colour
   alpha halved.
6. Items: `conditionpercentage` vs legacy `condition` (§3.3 step 14).
7. Header: PvP outpost event tag (§1.2), `DeepDiver` class, crew experience names
   (`campaign-setup.md` §2.1).

Observed `gameversion` spread: 1.15 (179 files), 1.7 (48), 1.10 (21), 1.8 (20), 1.6
(17), 1.0 (6), 1.4 (3), 1.11 (2), 1.2, 1.13, 0.16, 0.19, 0.14 (1 each).

## 9. Survey of real data

| File | `gameversion` | Structure | Item | Hull | Gap | WayPoint | Linked | Ids |
|---|---|---|---|---|---|---|---|---|
| Humpback | 1.15.24.0 | 348 | 396 | 18 | 26 | 241 | 0 | 1…1029, contiguous |
| Dugong | 1.15.9.0 | 269 | 375 | 16 | 23 | 197 | 0 | 1…880 |
| Azimuth | 1.15.12.0 | 310 | 408 | 16 | 25 | 219 | 0 | 1…978 |
| Orca | 1.15.35.0 | 401 | 437 | 18 | 27 | 262 | 0 | 1…1145 |
| Typhon | 1.15.12.0 | 577 | 587 | 31 | 47 | 347 | 0 | 1…1589 |
| Remora | 1.8.0.0 | 327 | 661 | 27 | 40 | 358 | 1 (RemoraDrone, inline v1.7.7.0, 179 entities ids 1…179) | 1…1413 |

Findings:
- 301 files: 222 outpost modules, 35 player, 13 wrecks, 12 outposts, 10 beacon
  stations, 9 AI subs (`Ruin` type: none as `.sub`).
- Elements are interleaved by type in id order (e.g. Dugong has 207 type runs).
- Only `LinkedSubmarine` elements lack `ID`; no non-positive or duplicate ids; max id
  4 294.
- Every door links a gap; 31 861 wire links carry `i`, 442 do not.
- No decimals in any `rect` or waypoint coordinate; linked-sub `pos` uses `.5`.
- Hull water can exceed the volume (up to ×1.05); `backgroundsections` is always empty.
- Contained items are top-level `Item` elements referenced from `contained`, e.g.
  Humpback's circuit box `contained="297,298,…,759,,,…"` (empty slots = empty strings).
- Wire nodes are sub-local floats (`nodes="1512;-81;1512;-98.5"`); the wire item's own
  `rect` is unrelated to where the wire is drawn.
- Item `name` is usually empty (`name=""`); structures store a display name.

## 10. Test plan

Fixtures (hand-written, tiny, under `crates/abyssal-formats/tests/fixtures/`, gzip
made by the test or stored as `.xml`):

1. Container: gzip `.sub`, plain `.xml`, plain XML named `.sub` (fails), no extension,
   unknown extension, oversize stream (cap), missing root.
2. Dispatch: `item`/`ITEM`/`WayPoint` case variants; unknown `Spawnpoint` element (error,
   skipped, but its `ID` participates in remapping).
3. Ids: ids `5, 9, 7` with offset 1 → 1, 3, 2; a hole; a duplicate (load fails); an
   id-less item first followed by an item whose id remaps to the offset (collision);
   id-less item last; a `LinkedSubmarine` placeholder getting O + n; a remap with no
   positive ids (maximum 0 quirk); negative offset discards.
4. Offsets: second sub loaded after a first → O = previous max + 1, sub entity
   65 531; placeholders before child; cross-sub link resolution (child port → parent
   port, both directions).
5. Geometry: rect top-edge convention, recentring (hull box centred at (8, −6) → no
   move; at (40, 25) → move by (−32, −16)); wire nodes moved as floats; scale with a
   non-resizable axis; rotation wrap; flips keep rotation.
6. Per type: hull water clamp and oxygen default, background section parsing and
   out-of-range failure; gap `horizontal="True"` is false, orientation from rect; waypoint
   spawn flags and invalid → Path, `linkedtoN` stops at the first gap in numbering;
   structure absent-attribute exceptions (`CastShadow`, `UseDropShadow`, ...); item
   `conditionpercentage` vs `condition`; component matching by exact name and order,
   connection matching by index.
7. Prefab lookup: identifier, legacy name (`legacyitem_` rule), alias, structure →
   item conversion, missing prefab (reported, skipped, id hole).
8. Vent conversion: only the first vent, only for non-shuttle player subs without
   `hidden` items.
9. Legacy: a prefab `<Upgrade gameversion>` with `*` and `+` values applied only when
   V is older; light halving for V < 0.8.9.0.

Parity checks (`crates/abyssal-parity`, `#[ignore]`, need `ABYSSAL_GAME_DIR`):

- Load every vanilla `.sub` without error reports except known ones; element counts
  match §9.
- **Id lists**: for Dugong, Humpback, Azimuth, Remora: the list (id, type, identifier,
  rect after recentring) must equal a dump from the original game (load the sub alone in
  a fresh session, dump entity ids). Expected per §4.8; the Remora drone range and any
  spawned contents are the UNVERIFIED parts this test settles.
- Round trip: load → save → load gives the same entity list and ids (§4.7).
- Later (multiplayer phase): a recorded server round's entity ids match ours for the
  same sub and level.

## Open questions / UNVERIFIED

1. Whether vanilla subs spawn container contents during post-load in single-player
   (§4.4) and so shift the ids of later subs. Verify with an id dump in the original.
2. Exact ids of linked-sub contents (Remora drone, §4.8). Same verification.
3. Silent skipping of element names that match other game classes (§1.3) is not
   reproduced; confirm nobody relies on it (no vanilla occurrence).
4. Fallback room names after the listed ones (§6.6).
5. Rect parsing: `xml-reading.md` §4.4 said all compound values use the permissive
   number form; rectangles actually use the plain integer form (fixed there).

## 11. Implementation status (Abyssal)

Writer (§4.9, 2026-12-21): `crates/abyssal-world/src/campaign/capture.rs` regenerates the
current submarine as a lossless edit of the loaded document (ids kept, new items from max + 1,
removed and character-held items dropped, `conditionpercentage`, moved free items' `rect`,
instance `tags`, `ItemContainer@contained`, `IdCard` properties; header `gameversion` per
`save-format.md` §12.6), and writes crew inventory items with the same element rules. The
loaded submarine records its id offset (`Submarine::id_offset`) so the writer rebuilds the
loader's remap; waypoints read `exitpointsize` (`WayPoint::exit_point_size`). Tests:
`campaign::tests::an_unchanged_submarine_regenerates_byte_for_byte`,
`regeneration_updates_drops_and_adds_items`, `tests/campaign_rounds.rs`. Since 2026-12-22 also the
linked submarines with everything in them, items that change the submarine, items in inventories,
the header values, the marks of the crew and of outposts, and old values (§4.10 is the whole list):
`campaign/{capture,live,orders,origins,header}.rs`, `abyssal-sim` `sim/{live_save,saved_items}.rs`,
`sim/crew/saved.rs`, `legacy.rs`; tests `campaign/capture_tests.rs`, `abyssal-sim/tests/saved_state.rs`,
`tests/live_save_install.rs`, `tests/shuttle_save_install.rs`. A docked shuttle's port gets the wire
between the ports as a link of its own item, like in the original.

Implemented (`crates/abyssal-formats/src/sub_file.rs`, `crates/abyssal-sim/src/ids.rs`,
`entities.rs`, `submarine.rs`; ignored tests `abyssal-sim/tests/real_subs.rs`):

- §1.1 extension rules (case-sensitive `.sub`, gzip required, 512 MiB cap).
- §1.3 dispatch, unknown elements reported and skipped (their `ID` still remapped).
- §3.2–§3.7: structures, items (component matching by exact name, lights, doors,
  holdables, containers, wires, connection-panel links, turret limits), hulls, gaps,
  waypoints (position and spawn type), linked sub placeholders and inline child subs.
- §4 ids: id space, submarine entity ids, remap, maximum quirks, offsets, "first free"
  for unmapped ids, linked-sub placeholders. Verified on the install: Dugong 1…880,
  Humpback 1…1029, Azimuth 1…978, Remora placeholder 1414 and drone 1415…1593 (§4.8).
- §5 recentring, §6.1 links, §6.3 container contents, door → gap open state, §6.5
  layers hidden by default, §8.1 lookups incl. structure → item conversion, §8.2 abort
  cases (duplicate ids, structure without `name`, bad `gameversion`), §8.3 items 1
  (`crates/abyssal-sim/src/legacy.rs`: every value the element has; `campaignsaveonly` for containers,
  recipes and carried items, not for plain values of a submarine's entities, which vanilla does not
  have; install test `an_old_campaign_keeps_what_it_could_do`), 3 (texture offsets) and 6.
- Connection panels (§3.3.3): each item keeps its prefab connections (name, direction,
  power flag, max wires) with the saved links matched by index, `w` remapped and kept
  only when it names a wire item, `i` kept (0/1, else "free end"); item `Tags`
  override the prefab's. Wiring itself is done by the power net (`power.md` §16).
- All 301 install subs load; the only reports are the 19 expected structure → item
  conversion warnings.
- §6.3 container contents go through the container rules at load
  (`crates/abyssal-sim/src/sim/inventory/load.rs`, `item-containers.md` §10.2); every
  container's `contained` is read, `Item::containers` keeps all of them and
  `Item::contained` the first; `Submarine::containers` reports what happened. Install:
  5065 containers, 2846 contained items, all inserted (no legacy slots, no refusals).
  Legacy container upgrades (`maxstacksize`, containables) apply by `gameversion`.

Component list and matching (§3.3.2, done 2026-12-20): the prefab's component list is built
depth-first with nested components before their parent (`abyssal-content`
`prefabs/item.rs::add_component`; nested elements are tried against a list of component
class names, other nested names are the component's own data; nested lights carry their
parent, `LightDef::parent`); saved elements match the first not-yet-loaded component of
that list with exactly the element's name. Humpback coilgun 584's light loads
`Range="2048"`. Saved component elements are kept whole, so every attribute naming a
property is available to the component's reader (the turret's instance parameters,
`turrets.md` §2.1; lights, doors, containers, wires as before). §3.3 step 9 "use prefab
values": `isoverride` ≠ the prefab coming from an `<Override>` (`ItemPrefab::from_override`)
→ the item scale is the prefab's and component elements keep only the "always use instance
values" attributes (turret `BaseRotation`, `RotationLimits`; light `IsOn`, `LightColor`,
`CastShadows`, `DrawBehindSubs`) plus holdable `Attached`, container `contained` and wire
`nodes`; child elements (connections) are kept. Tests: `content` `nested_components_come_
before_their_parent`, `abyssal-sim/tests/turret_lights.rs` (order, exact-name matching,
"use prefab values"), `tests/turret_lights_install.rs` (Humpback 584, R-29 flak cannon).

Not yet: hidden position H (§5 step 3, physics), cross-sub link resolution (§4.5 step
3) other than the placeholder's `linkedto` (docking placement of linked subs is done:
`docking-port.md` §2.4, §24), vent conversion (§3.3.1),
room name generation (§6.6), waypoint links, backgroundsections, decals, upgrades and
swaps, light halving for subs older than 0.8.9.0, dropped stacks, the
parity id dump against the original (§10).

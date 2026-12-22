# Level resources: minerals and harvestable flora (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the harvestable items
that level generation sticks onto level walls (minerals, alien ores, wild plants, the
piezo crystals of the Great Sea): which item prefabs take part and how their placement data
is read, how many clusters are placed and where (fixed-quantity resources, the abyss, path
"spawn points" along tunnels and caves), every synced random draw in order, how one
resource is positioned, rotated and attached to a wall, how players detach and collect
it, and what the network and saves carry. Mineral missions, the sonar mineral scanner and
other users appear only as hooks.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source. Nothing here has been compared with the running game yet (§17 says how). Three
points were checked against the shipped 1.15.40.0 files without running the game, as
described in §18.1: the runtime sort (Appendix A), the numeric prefab ids (§2.6), and the
shipped build's methods against the reference.

Related: `random.md` (§2 MT generator, §3.3 helpers, §3.4 `GetRandom`, §3.5 weighted
pick, §4.1 `StringToInt`, §6.1 reseeds and equality check values), `game-loop.md` (§8.2
synced draws by wearables), `xml-reading.md` (§4.8 numeric prefab ids, float parsing),
`content-packages.md` (§5.3 variant merge), `map-entity-prefabs.md` (item prefabs),
`physics.md` (§3 body shapes from XML, unit ratio), the planned level generation spec
(`level-generation.md`: tunnels, Voronoi cells and edges, caves, abyss area, wrecks,
beacon station, extra walls, positions of interest — inputs to this spec), and the planned
item component specs for `Holdable`/`Pickable` and `RepairTool`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`,
`X/` = `Libraries/XNATypes/` (MIT), `F/` = `Libraries/Farseer Physics Engine 3.5/`.

## Sources

- `S/Items/Components/Holdable/LevelResource.cs` (component: properties, trigger body,
  update, item loaded, deattach timer setter)
- `C/Items/Components/LevelResource.cs` (client event read)
- `V/Items/Components/Holdable/LevelResource.cs` (server event write, last sent value)
- `S/Items/Components/Holdable/Holdable.cs` (attach/deattach, `CanBeDeattached`, `Pick`,
  `OnPicked`, `Drop`, `RefreshAttachedState`, `OnItemLoaded`, `OnMapLoaded`,
  `CheckAttachTargets`, `GetAttachTargetCell`, `Save`)
- `S/Items/Components/Holdable/Pickable.cs` (picking time, `float.MaxValue` refusal)
- `S/Items/Components/Holdable/RepairTool.cs` (deattach timer increment, ray filter)
- `S/Items/ItemPrefab.cs` (`CommonnessInfo`, `FixedQuantityResourceInfo`, `levelresource`
  parsing, `GetCommonnessInfo`, `Size`, damage flags)
- `S/Map/Levels/Level.cs` (`Generate` stage order, `GenerateItems`, `PathPoint`,
  `ClusterLocation`, `GetAllValidClusterLocations`, `PlaceResources`,
  `GenerateMissionResources`, `AbyssArea`, `ResetRandomSeed`/`RandomHash`, equality check
  values, `GetAllCells`, `Difficulty`)
- `S/Map/Levels/LevelGenerationParams.cs` (resource parameters and defaults)
- `S/Map/Levels/Biome.cs` (min/max difficulty, adjusted max)
- `S/ProcGen/VoronoiElements.cs` (`GraphEdge` centre, length, normal, flags;
  `VoronoiCell` centre, `IsPointInside`)
- `S/Items/Item.cs` (constructor rect from a position, body creation, `Move`, `Rotation`,
  `Position`), `S/Map/MapEntity.cs` (`Move` truncation, rect centre), `S/Map/Entity.cs`
- `S/Physics/PhysicsBody.cs` (`GetMaxExtent`)
- `S/Utils/Rand.cs`, `S/Utils/ToolBox.cs` (`SelectWeightedRandom`),
  `S/Extensions/IEnumerableExtensions.cs` (`GetRandom` with predicate)
- `S/Events/Missions/MineralMission.cs`, `C/Events/Missions/MineralMission.cs`,
  `V/Events/Missions/MineralMission.cs` (hooks only)
- `C/Items/Components/Machines/Sonar.cs` (mineral scanner, hook)
- `S/Map/Submarine.cs` (`AbsRect`; outpost rule that leaves level resources detachable)
- `S/Characters/AI/HumanAIController.cs` (theft exemption, hook)
- `S/Items/Components/Wearable.cs`, `S/Items/Components/Quality.cs` (only to confirm
  which constructions draw from the synced stream)
- `C/Sprite/DecorativeSprite.cs` (unsynced visual randomness)
- `S/Map/Outposts/OutpostGenerator.cs` (`PowerUpOutpost`, only to confirm it makes no
  synced draws), `S/Map/MapEntity.cs` (`MapLoaded`, `UpdateAll` item update order)
- `S/GameSession/GameSession.cs` (when the entity spawner is created, §15 item 19)
- `C/Networking/ClientEntityEventManager.cs` (a failing event read is fatal, §12)
- `S/Map/Levels/LevelData.cs` (stores no item state, §13)
- `L/Utils/ToolBoxCore.cs` (numeric prefab id hash, checked in §2.6)
- `L/Utils/MathUtils.cs` (`InverseLerp`, `VectorToAngle`, `WrapAnglePi`, `NearlyEqual`,
  `IsValid`, `GetLineWorldRectangleIntersection`, `GetAxisAlignedLineIntersection`),
  `L/Extensions/VectorExtensions.cs` (`NearlyEquals`)
- `X/Vector2.cs`, `X/MathHelper.cs`, `X/Rectangle.cs` (arithmetic semantics only),
  `F/ConvertUnits.cs` (unit ratio)
- Install data (read at runtime, values quoted in §2.6): `Content/Items/Materials/minerals.xml`,
  `materials.xml`, `medmaterials.xml`, `Content/Items/Misc/traitor_items.xml`,
  `Content/Map/Biomes/Biomes.xml` and the per-biome level generation parameter files,
  `Content/Items/Tools/tools.xml` (plasma cutter tags)

## 1. Units, conventions, constants

- **Coordinates**: level world space in display units (px), **Y up**. Level walls are the
  edges of Voronoi cells (`level-generation.md`). A level resource lives outside every
  submarine (its `Submarine` is none), so its position is a world position.
- **Rects** (`Item.Rect`) are integer `(X, Y, W, H)` with `Y` the **top**; the centre is
  `(X + W/2.0, Y − H/2.0)` (float).
- **Sim units**: 1 sim unit = 100 px; display→sim multiplies by the float `0.01f`
  (reciprocal of 100 computed in float), sim→display multiplies by `100f` (`physics.md`).
- **Arithmetic**: 32-bit float unless stated. Vector helpers have these exact semantics
  (they matter for bit-exact positions):
  - vector ÷ scalar = multiply both components by `(1 / scalar)` computed once in float
    (not two true divisions);
  - `Distance(a, b)` = float square root of `dx·dx + dy·dy` (computed in float, root taken
    in double and rounded to float — equal to a correctly rounded float root);
    `DistanceSquared` = `dx·dx + dy·dy`;
  - `Lerp(a, b, t)` = `a + (b − a)·t` per component, no clamping;
  - `Normalize(v)` = `v · (1 / sqrt(x² + y²))` (reciprocal once, float);
  - `ToDegrees(x)` / `ToRadians(x)` multiply in **double** by the double constant and
    round to float once;
  - `InverseLerp(min, max, v)`: if `max − min == 0` → 1 when `v ≥ max`, else 0; otherwise
    `clamp((v − min)/(max − min), 0, 1)`;
  - `NearlyEqual(a, b)` (ε = 0.0001): equal → true; if either is 0 → `|a − b| < ε`;
    if `|a| + |b| < ε` → true; else relative test `|a − b| / (|a| + |b|) < ε`.
    Vector version: both components. **Relative**: at level coordinates of ~50 000 px two
    points up to ~10 px apart count as equal.
- `int` products such as `Y·Y` of interval ranges are 32-bit integer multiplications
  (wrapping) before any conversion to float. Integer rect fields divided by 2 use integer
  division where marked "(int)". Float→int conversions truncate toward zero.
- **Random draws**: all generation draws in this spec use the **server-and-client** stream
  (`random.md` §3.1, "synced"). Helper formulas (`random.md` §3.3–3.5):
  - `RangeF(a, b)` = `(float)(NextDouble()·((double)b − (double)a) + (double)a)` (1 draw,
    can return exactly `b`);
  - `RangeI(a, b)` = `(int)(NextDouble()·(b − a)) + a` (1 draw, `[a, b)` for `a < b`);
  - `Pick(list)` = `list[RangeI(0, count)]`, no draw when the list is empty;
  - `PickWhere(list, pred)` = evaluate `pred` on every element in list order, keep the
    matching ones in order, then `Pick` (no draw if none match);
  - `Weighted(objs, weights)` = `random.md` §3.5 (sum in double rounded to float,
    `r = (float)(NextDouble()·total)`, walk with `r ≤ w` and float subtraction; empty list →
    nothing, **no draw**; total 0 → the first object is returned because `0 ≤ 0`).
    Lists passed here are already in their final order; the object/weight overload used by
    this spec does **not** re-sort.

### 1.1 Constants

| Name | Value | Where | Meaning |
|---|---|---|---|
| Max overlap (path, fixed, missions) | 0.4 | §5.8, §6 | fraction of a resource's width two neighbours may overlap |
| Max overlap (abyss) | 0.0 | §5.3 | abyss clusters never overlap (but may pile up, §6.3) |
| Edge capacity divisor | `(1 − 0.4f)·Size.X` | §5.8 | float `1f − 0.4f` = 0.6000000238… |
| Next-cluster weights | 5.0 / 2.5 / 1.0 / 0 | §5.6 | path point with 1 / 2 / 3 / other cluster counts |
| Max clusters per path point | 4 | §5.6 | follows from the weights |
| First-cluster reach | `3.0f·(Y·Y)` | §5.5 | squared distance limit, `Y` = interval max of the path type |
| Exclusive resource tags | `ore`, `plant` | §5.7 | a path point keeps one family |
| Wall offset base | `0.7 ×` body max extent | §6.2 | how far the item centre is pushed off the wall |
| Random wall offset factor | `RangeF(−0.5, 0.5) × RandomOffsetFromWall` | §6.2 | per item |
| Wreck/beacon padding | 4000 px each side | §4 | no resources near wrecks and the beacon |
| Extra wall probe | 100 px | §4 | point behind the edge tested against extra walls |
| Attach cell probe | 150 px | §8.2 | distance used to find the wall cell a resource sits on |
| `DeattachDuration` default | 1.0 s | §2.4 | |
| `RandomOffsetFromWall` default | 1.0 px | §2.4 | |
| Deattach event threshold | > 0.1 s change | §12 | server resend condition |
| `RepairTool.DeattachSpeed` default | 1.0 | §9.2 | no vanilla tool overrides it |
| Biome adjusted max difficulty | `MaxDifficulty − 0.1f` | §5.3 | float |
| Default `SpriteDepthWhenDropped` | 0.55 | §9.3 | client draw depth after deattaching |

`LevelGenerationParams` resource attributes (attribute names are data-format names,
matched case-insensitively; defaults when absent):

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `ItemCount` | int | 100 | cap on resources placed at path points (§5.5–5.7); fixed and abyss resources do not count |
| `ResourceIntervalRange` | int pair | 19200,38400 | spacing of path points on main/side paths, and the first-cluster reach (§5.4–5.5) |
| `CaveResourceIntervalRange` | int pair | 9600,19200 | same for cave tunnels |
| `ResourceClusterSizeRange` | int pair | 3,6 | cluster size bounds (§5.3, §5.7) |
| `ResourceSpawnChance` | float | 0.3 | chance that a main/side path point holds resources |
| `CaveResourceSpawnChance` | float | 1.0 | same for cave path points |
| `AbyssResourceClustersMin` / `Max` | int | 10 / 40 | abyss cluster count range, by difficulty (§5.3) |

## 2. Which items are level resources

### 2.1 Placement data on the item prefab

Read by the **item prefab** (not the component) from the prefab's merged XML (after
variant merging, `content-packages.md` §5.3), from every child element whose name
lowercases to `levelresource`, and inside it every child named `commonness`
(case-insensitive). Several `<LevelResource>` elements are all read, in order.

For each `<Commonness>` element:

- key = attribute `leveltype` as an identifier (case-insensitive), empty when absent;
- if attribute `fixedquantity` is true → a **fixed-quantity** entry (§2.3) under that key;
  otherwise a **commonness** entry (below). Two separate dictionaries.
- Within each dictionary the **first** element for a key wins; later duplicates are
  ignored silently.

Commonness entry fields:

| Field | Attribute | Parsing |
|---|---|---|
| commonness | `commonness` | float, default 0, then `max(value, 0)` |
| abyss | `abysscommonness`, else `abyss` | absent → "unset"; present → `max(float(value, default 0), 0)` |
| cave | `cavecommonness`, else `cave` | absent → "unset"; present → `max(float(value, default 0), 0)` |

"Unset" is distinct from 0 and matters for inheritance (§2.2).

The key is compared against two kinds of identifiers (§2.2): a **level generation
parameters identifier** (e.g. `plateaugarden`) and a **biome identifier** (e.g.
`europanridge`). Vanilla uses both.

Variants: a variant whose XML contains an empty `<LevelResource/>` deletes the inherited
element (`content-packages.md` §5.3 rule 3), so it has no placement data. Vanilla:
`dementonite_mindsunraveled` (variant of `dementonite`) — not a level resource.

### 2.2 Effective commonness for a level

Given a level with generation parameters `P` (identifier) and biome `B` (identifier):

1. `L` = entry for key `P`, `Bi` = entry for key `B`, `D` = entry for the empty key (each
   may be missing).
2. If `L` exists: start from `L`, fill its unset abyss/cave from `Bi`, then fill what is
   still unset from `D`. Else if `Bi` exists: start from `Bi`, fill unset fields from `D`.
   Else if `D` exists: `D` as is. Else: **no commonness info**.
3. Only abyss and cave are inherited; `commonness` always comes from the chosen entry.
4. Read-out: `Commonness` = commonness; `AbyssCommonness` = abyss, or 0 if still unset;
   `CaveCommonness` = cave, or **`Commonness`** if still unset.
5. `CanAppear` = any of the three read-outs > 0.
6. Commonness for a path point of tunnel type `t`: `CaveCommonness` if `t` is Cave,
   else `Commonness`.

### 2.3 Fixed-quantity entries

Fields (attributes, case-insensitive): `ClusterQuantity` (int, default 0), `ClusterSize`
(int, default 0), `IsIslandSpecific` (bool, false), `AllowAtStart` (bool, true),
`AllowAtEnd` (bool, true). Lookup for a level: entry for `P`, else for `B`, else for the
empty key; first hit, **no field inheritance**. Used only when the prefab has no
commonness info for this level **or** its info has `CanAppear` false (§5.1).

### 2.4 The `LevelResource` component

The same `<LevelResource>` element also creates an item component on every item instance.
Properties (none saved; all read from the prefab XML):

| Property | Default | Meaning |
|---|---|---|
| `DeattachDuration` | 1.0 | seconds of cutting needed (§9.2); `Infinity` parses as +∞ (`xml-reading.md`) |
| `DeattachTimer` | 0.0 | progress, setter with side effects (§9.2) |
| `RandomOffsetFromWall` | 1.0 | amplitude of the random push off the wall (§6.2); may be negative |
| `RequiredItem` children | — | standard component required items (relation + item tags/identifiers); here: what the cutting tool must be (§9.2) |

On item load (`OnItemLoaded`): find the item's `Holdable`. None → the component goes
inactive and does nothing else ever (piezo crystal). Otherwise: force the holdable's
`Reattachable` to false, and if the component has **any** required items, set the
holdable's picking time to `float.MaxValue` (cannot be picked by hand while attached,
§9.4). The component starts active (§9.1).

### 2.5 Biome difficulty

Biome attributes `MinDifficulty` (default 0) and `MaxDifficulty` (default 100);
adjusted max = `MaxDifficulty − 0.1f`. The level's difficulty is the forced difficulty if
one is set, else the level data's difficulty (float).

### 2.6 Vanilla data (1.15.40.0 install)

**Level generation parameters** (resource attributes; all `LocationConnection` types. Every
`Outpost` type has `ItemCount` 0; most give no abyss attributes, i.e. defaults 10/40;
`coldcavernsoutpost_pvp` says 10–40 and `endlocationoutpost` 10–50 explicitly):

| Params id | Biome | ItemCount | Interval | Cave interval | Cluster size | Spawn chance | Cave chance | Abyss clusters |
|---|---|---|---|---|---|---|---|---|
| coldcavernstutorial | coldcaverns | 200 | 19200–38400 | 9600–19200 | 3–4 | 0.3 | 0.6 | 0–0 |
| coldcavernsbasic, coldcaverns_pvp | coldcaverns | 300 | same | same | 3–4 | 0.2 | 0.35 | 3–5 |
| coldcavernsadvanced, coldcavernsmaze | coldcaverns | 400 | same | same | 3–4 | 0.3 | 0.5 | 10–20 |
| coldcavernstransition | europanridge | 450 | same | same | 3–4 | 0.4 | 0.5 | 10–20 |
| ridgebasic, ridgeadvanced, ridge_pvp | europanridge | 400 | same | same | 3–5 | 0.3 | 0.6 | 20–30 |
| plateaubasic, plateauadvanced, plateau_pvp | theaphoticplateau | 400 | same | same | 3–6 | 0.3 | 0.6 | 30–40 |
| plateaugarden | theaphoticplateau | 500 | same | same | 3–6 | 0.4 | 0.7 | 30–40 |
| ridgetransition | theaphoticplateau | 400 | same | same | 3–5 | 0.3 | 0.6 | 30–40 |
| greatseabasic, greatseavertical, greatseaopen, greatsea_pvp | thegreatsea | 400 | same | same | 3–5 | 0.3 | 0.6 | 40–50 |
| plateautransition | thegreatsea | 400 | same | same | 3–6 | 0.3 | 0.6 | 30–40 |
| wastesbasic, wastesabyss, wastes_pvp | hydrothermalwastes | 400 | same | same | 4–6 | 0.3 | 0.6 | 50–60 |
| greatseatransition | hydrothermalwastes | 400 | same | same | 3–5 | 0.3 | 0.6 | 40–50 |
| endlocationbasic | endzone | 400 | same | same | 4–6 | 0.3 | 0.6 | 10–50 |

**Biomes** (min–max difficulty): coldcaverns 0–15, europanridge 15–35, theaphoticplateau
35–50, thegreatsea 50–65, hydrothermalwastes 65–80, endzone (no attributes) 0–100.

**Resource items** (`Size` = prefab size = sprite source rect size, **unscaled**; all have
item `scale` 0.5; body dimensions as written, scaled by 0.5 at creation; "extent" = wall
offset base `0.7 × max extent` in px, ≈, §6.2):

| Items | Size (px) | Body (XML) → shape | Extent | Deattach | Offset | Required item | Holdable |
|---|---|---|---|---|---|---|---|
| 28 minerals of `minerals.xml`: titanite 118×123, brockite 109×117, thorianite 111×114, amblygonite 119×122, sphalerite 121×126, pyromorphite 119×123, quartz 128×128, diamond 123×122, hydroxyapatite 106×119, uraniumore 107×116, ilmenite 113×121, stannite 103×115, chalcopyrite 101×113, esperite 112×119, galena 114×123, triphylite 120×127, langbeinite 115×119, chamosite 120×121, ironore 128×120, polyhalite 105×120, graphite 126×121, sylvite 120×119, lazulite 119×123, bornite 108×115, cassiterite 116×121, cryolite 120×119, aragonite 125×120, chrysoprase 120×120 | as listed | r 40, w 20 → horizontal capsule | 17.5 | 4 | 80 (amblygonite **−50**) | `cuttingequipment`, Equipped | attachable, not reattachable, pickingtime 5 |
| incendium 52×61 | | r 20, h 10 → capsule | 8.75 | 4 | 20 | same | attachable, not reattachable |
| fulgurium 59×67, physicorium 58×71, dementonite 60×54 | | r 25 → circle | 8.75 | 4 | 20 | same | same |
| paralyxis 45×76 (`medmaterials.xml`) | | r 25 → circle | 8.75 | 4 | 20 | same | same |
| fiberplant 54×78 | | r 30, h 50 → capsule | 19.25 | 1 | 40 | none | attachable, not reattachable, pickingtime 1 |
| elastinplant 28×54 | | w 120, h 120 → rectangle | 29.7 | 1 | 40 | none | same |
| aquaticpoppy 53×53 | | r 22, w 5 → horizontal capsule | 8.575 | 1 | 40 | none | same |
| yeastshroom 42×63 | | r 40, w 50 → horizontal capsule | 22.75 | 1 | 40 | none | same |
| slimebacteria 61×47 | | r 20, w 10 → horizontal capsule | 8.75 | 1 | 40 | none | same |
| piezocrystal 1024×1020 | | w 500, h 500, static → rectangle | 123.74 | +∞ | 1 (default) | `nonexistentitem` | **no Holdable** |

Tags: minerals `ore` (+ biome tags like `plateauore`), alien ores `ore,alienore`,
paralyxis `ore`, plants `plant` (+ `seed,plantitem,…`), piezocrystal none. The plasma
cutter (`plasmacutter`) and the ancient weapon carry the `cuttingequipment` tag.

**Piezocrystal** has only a fixed-quantity entry: key `thegreatsea`, 23 clusters of 1,
island specific, not at start, not at end.

**Prefab order by numeric id** (computed with `xml-reading.md` §4.8 from the vanilla
identifiers; no collisions among the 1.15.40.0 item identifiers; all 39 ids match the hash
function of the shipped `BarotraumaCore.dll`, §18.1): quartz, pyromorphite, brockite, fiberplant, fulgurium, yeastshroom,
physicorium, paralyxis, triphylite, cassiterite, elastinplant, polyhalite, incendium,
titanite, slimebacteria, cryolite, langbeinite, galena, thorianite, stannite,
chalcopyrite, graphite, ilmenite, hydroxyapatite, chamosite, diamond, aquaticpoppy,
amblygonite, chrysoprase, bornite, esperite, aragonite, lazulite, piezocrystal,
sphalerite, uraniumore, ironore, dementonite, sylvite. This is the order of the
resource lists of §5.1 and therefore of every weighted pick.

**Effective commonness** (§2.2) — `C / cave / abyss`, for items with `CanAppear`; the
only level-parameter keys in vanilla are `plateaugarden` (plants) — everything else
resolves by biome or the default row:

| Item | coldcaverns | europanridge | theaphoticplateau | thegreatsea | hydrothermalwastes |
|---|---|---|---|---|---|
| quartz | .7/.7/1 | .6/.6/1 | .4/.4/1 | .3/.3/0 | .1/.1/0 |
| pyromorphite | .2/.2/5 | .3/.3/3.33 | .5/.5/2 | .3/.3/0 | .2/.2/5 |
| brockite | — | .4/0/5 | .6/0/0 | .4/0/0 | .2/0/0 |
| fiberplant | .8/.6/0 | .8/.5/0 | .8/.4/0 (garden 1/.7/0) | .8/.4/0 | .8/.4/0 |
| fulgurium | — | — | 0/.05/50 | 0/.5/125 | 0/1/125 |
| yeastshroom | 1/.5/0 | 1/.5/0 | 1/.6/0 (garden 1.2/.8/0) | 1/.5/0 | 1/.5/0 |
| physicorium | — | — | 0/.05/50 | 0/.5/125 | 0/1/125 |
| paralyxis | — | .1/0/25 | .2/.1/50 | .25/.1/5 | .2/.1/5 |
| triphylite | .1/.1/10 | .4/.4/50 | .3/.3/10 | .3/.3/10 | .1/.1/10 |
| cassiterite | .3/.3/10 | .5/.5/5 | .65/.65/0 | .5/.5/0 | .3/.3/10 |
| elastinplant | .6/0/0 | .6/.2/0 | .8/.5/0 (garden 1/.7/0) | .8/.5/0 | .8/.5/0 |
| polyhalite | .2/.2/25 | .4/.4/25 | .5/.5/15 | .4/.4/10 | .3/.3/5 |
| incendium | — | — | 0/.05/30 | 0/.5/100 | 0/1/100 |
| titanite | — | .1/.15/100 | .5/.6/50 | .75/.8/10 | .65/.8/10 |
| slimebacteria | .2/.4/0 | .2/.4/0 | .2/.4/0 | .2/.4/0 | .2/.4/0 |
| cryolite | .1/.4/30 | .3/.5/20 | .5/.4/10 | .65/.4/0 | .6/.4/0 |
| langbeinite | .15/.15/100 | .3/.3/50 | .5/.5/25 | .65/.65/5 | .5/.5/5 |
| galena | .9/.9/0 | .9/.9/0 | .85/.9/50 | .85/.8/50 | .8/.7/0 |
| thorianite | — | .3/0/50 | .5/.5/25 | .75/.6/0 | .5/.5/0 |
| stannite | .75/.75/20 | .65/.65/0 | .5/.5/0 | .45/.45/0 | .25/.25/0 |
| chalcopyrite | .25/.2/20 | .25/.2/20 | .3/.2/10 | .3/.2/0 | .35/.2/0 |
| graphite | .3/.3/0 | .4/.4/5 | .6/.6/0 | .6/.6/0 | .4/.4/0 |
| ilmenite | — | .4/.7/50 | .6/.6/0 | .3/.2/0 | .1/.1/0 |
| hydroxyapatite | .45/.45/25 | .55/.55/10 | .5/.5/0 | .4/.4/0 | .3/.3/0 |
| chamosite | .4/.4/50 | .5/.5/25 | .4/.4/5 | .3/.3/5 | .35/.35/5 |
| diamond | .6/.6/50 | .6/.6/2 | .5/.5/2 | .4/.4/0 | .3/.3/0 |
| aquaticpoppy | 1/.5/0 | 1/.5/0 | 1/.5/0 (garden 1.5/.8/0) | 1/.5/0 | 1/.5/0 |
| amblygonite | — | .8/.1/10 | .9/.1/10 | .9/.1/0 | .6/0/0 |
| chrysoprase | .65/.65/5 | .5/.5/5 | .4/.4/5 | .2/.2/5 | .1/.1/0 |
| bornite | .8/.8/10 | .7/.7/5 | .5/.5/0 | .2/.2/0 | .15/.15/0 |
| esperite | .4/.4/0 | .4/.4/0 | .4/.4/0 | .4/.4/0 | .2/.2/0 |
| aragonite | .15/.1/0 | .1/.1/0 | .05/0/0 | .05/0/0 | .05/0/0 |
| lazulite | .5/.5/15 | .45/.45/10 | .3/.3/5 | .15/.15/0 | .1/.1/0 |
| sphalerite | .2/.2/0 | .2/.2/0 | .15/.1/0 | .1/0/0 | .05/0/0 |
| uraniumore | .45/.1/25 | .5/.1/10 | .3/.1/0 | .25/.1/0 | .2/.1/0 |
| ironore | .65/.65/10 | .5/.5/5 | .5/.5/0 | .4/.4/0 | .3/.3/0 |
| dementonite | — | — | 0/.05/30 | 0/.5/100 | 0/1/100 |
| sylvite | .1/.1/30 | .25/.25/20 | .5/.5/10 | .7/.7/5 | .75/.75/0 |

The endzone has no biome rows: every item resolves to its default row (same as the
coldcaverns column except elastinplant `.8/.5/0`). "—" = no commonness info with
`CanAppear` (default row all zero); such items are not in the level's resource list. The
alien ores have `C = 0` but appear through cave and abyss weights.

## 3. Where placement runs in level generation

`GenerateItems` is one stage of level generation (`level-generation.md`), in this order:

1. … outposts, sea floor, wrecks, beacon station; equality check value `TopAndBottom`.
2. Reseed (`SetSyncedSeed(StringToInt(level seed))`, `random.md` §6.1); place level
   objects; equality check value `PlaceLevelObjects`.
3. **`GenerateItems`** (§5). Its **first action is another reseed** with the same level
   seed hash, so its whole draw sequence depends only on its inputs, not on how many
   draws earlier stages made.
4. Every outpost submarine is "powered up" (skipped in the tutorial on clients). Its
   reactors are switched on with automatic temperature control. Then 600 fixed steps run:
   each step solves power and updates every item of that outpost that has a `Powered`
   component. The details belong to the outpost spec. **No synced draws** in vanilla:
   - Item component updates use only the unsynced stream.
   - Item code draws from the synced stream in only two places: the `Wearable` variant
     pick at construction (§7.2) and the spawn quality in the auto item placer, which the
     power-up never calls.
   - A synced draw could therefore only come from an update that creates an item with a
     `Wearable`. No vanilla outpost item does that during the power-up (derived). The
     probe still checks it (§17).
5. Equality check value `GenerateItems` (`Int(int.MaxValue)`, 1 draw).
6. (client) background creatures; graph edge site references cleared; **map-loaded
   initialisation of every entity outside submarines** — this includes every level
   resource (§8.3); entity count recorded; server discards entity events created during
   generation; equality check value `Finish`.

`Level.Loaded` already points at the level being generated (it is set at the start of
generation), so wall lookups during attachment (§8.2) see the new level.

Inputs from level generation that this spec reads: `Tunnels` (list order; each with
`Type` ∈ {MainPath, SidePath, Cave}, optional `ParentTunnel`, integer `Nodes`), the cell
grid (`GetAllCells`: grid columns x ascending, rows y ascending, each bucket's cells in
list order), each cell's `CellType`, `Edges` (list order), `Center` (= site coordinate as
float + translation), `Translation`, `Island`, `IsDestructible`; each edge's `Point1`,
`Point2`, `Cell1`, `Cell2`, `IsSolid`, `OutsideLevel`, `NextToMainPath`, `NextToSidePath`,
`NextToCave`; `ExtraWalls` (with their own cells); `Wrecks`, `BeaconStation` (world
position, borders size); `AbyssArea` (integer rect; `AbyssArea.Bottom` = `Y + H` is the
abyss **top** in Y-up space, called `AbyssStart` elsewhere); `startPosition` (integer
point, after the mirror swap and outpost adjustment); `Size` (level size); the biome,
generation parameters and difficulty; `PositionsOfInterest` and `Caves` (missions only).

## 4. Candidate wall edges

A **cluster location** is a pair (solid cell, one of its edges), with the edge centre
cached when the pair is made. The candidate list is built fresh each time it is needed
(once per `GenerateItems`, once per mission resource request):

1. Blocking rects: for each wreck (list order), then the beacon station (if any): a rect
   made from the submarine's world position as **corner** and its borders size
   (`AbsRect`: negative sizes flipped; all four values truncated to int), then inflated by
   4000 px on every side (X −4000, Y −4000, W +8000, H +8000).
2. For every cell of `GetAllCells` (order of §3) whose type is Solid, for every edge in
   the cell's edge order, add the pair if the edge is valid:
   - `IsSolid` and not `OutsideLevel`;
   - not blocked by a wreck/beacon rect: for each rect in order, blocked if it contains
     `Point1`, `Point2` or the edge centre (containment test `X ≤ x < X+W` and
     `Y ≤ y < Y+H`, i.e. the rect extends **upward** from its corner), or if the segment
     `Point1–Point2` crosses any of the four sides of the rect taken as a **world rect**
     (sides at `Y` and `Y − H`, i.e. extending **downward**: top, bottom, left, right in
     that order; a side is crossed when the endpoints are not on the same side of the
     side's line by sign comparison and the crossing coordinate lies within the side,
     ends inclusive). Note the two tests use differently placed boxes; reproduce both.
   - not blocked by an extra wall: for each extra wall, for each of its cells: blocked if
     the cell contains the edge centre, or contains `centre − 100 × normal(edge, that
     cell)` (§6.1 normal rule, with the extra wall's cell), or the cell's edge list holds
     this very edge object.
   Cell containment (`IsPointInside`): inside the cell's edge bounding box (translated),
   and the segment from the point to the cell centre crosses none of the cell's edges.
3. The same edge can appear twice only if both adjacent cells are solid and the edge is
   still marked solid; vanilla generation marks an edge solid only when the neighbour is
   missing or not a level cell (`level-generation.md`), so normally each edge appears
   once.

The list order (cell order × edge order) is the starting order for §5. It changes later
only by removals and by the sorts of §5.5.

## 5. `GenerateItems` step by step

### 5.1 Resource lists

1. Reseed (§3).
2. Walk all item prefabs **sorted by numeric id ascending** (`xml-reading.md` §4.8). For
   each: compute the effective commonness info (§2.2). If it exists and `CanAppear`:
   append `(prefab, info)` to the **level resources** list and widen two ranges:
   `commonnessRange` over every `Commonness > 0`, `caveRange` over every
   `CaveCommonness > 0` (min/max; both start at `(+MAX_FLOAT, −MAX_FLOAT)`). Else, if a
   fixed-quantity entry exists for the level (§2.3): append `(prefab, entry)` to the
   **fixed resources** list.
3. Build the candidate list (§4). Set `itemCount = 0` (path-point resources only).

### 5.2 Fixed-quantity resources

For each fixed resource in list order, repeat `ClusterQuantity` times:

1. `loc = PickWhere(candidates, ok)` where `ok(l)`:
   - the location has a cell and an edge;
   - if `IsIslandSpecific`: the cell is an island cell;
   - if not `AllowAtStart`: reject when `centre.Y > startPosition.Y` **and**
     `centre.X < Size.X × 0.25`;
   - if not `AllowAtEnd`: reject when `centre.Y > startPosition.Y` **and**
     `centre.X > Size.X × 0.75`;
   - `edge length ≥ prefab Size.X` (length = `Distance(Point1, Point2)`);
   - `centre.Y ≥ AbyssArea.Bottom` (not inside the abyss);
   - `ClusterSize ≤ capacity(prefab, l)` (§5.8).
2. No match → stop this resource's loop (`break`; later fixed resources still run).
3. Place `ClusterSize` items on `loc` with max overlap 0.4 (§6).
4. Remove `loc` from the candidates (first index with the same cell and edge objects).

### 5.3 Abyss clusters

Let `abyss` = the level resources with `AbyssCommonness > 0`, in list order. If empty,
skip. Otherwise:

1. `count = (int) Lerp(AbyssResourceClustersMin, AbyssResourceClustersMax,
   InverseLerp(biome MinDifficulty, biome adjusted max, difficulty))` (ints as floats,
   float arithmetic, truncation).
2. Repeat `count` times:
   1. `prefab = Weighted(abyss prefabs, their AbyssCommonness)` (1 draw).
   2. `loc = PickWhere(candidates, ok)` with `ok(l)`: has cell and edge;
      `centre.Y ≤ AbyssArea.Bottom`; `edge length ≥ prefab Size.X`. (The original also
      tests "0 placed resources ≤ capacity", always true.)
   3. No match → stop the abyss loop (the prefab draw has already happened).
   4. `size = RangeI(ClusterSizeRange.X, ClusterSizeRange.Y + 1)` (1 draw).
   5. Place `size` items on `loc` with max overlap **0** (§6; the capacity of the edge is
      not checked, §6.3).
   6. Record an abyss cluster (cell, edge, placed items) in `AbyssResources`; remove
      `loc` from the candidates.

### 5.4 Path points

`PathPoints` is cleared and a path point counter reset to 0. For each tunnel in
`Tunnels` order:

- `interval` = `CaveResourceIntervalRange` if the tunnel's type is Cave, else
  `ResourceIntervalRange` (an **int** pair).
- `spawnChance` = `CaveResourceSpawnChance` if the tunnel's type is Cave **or its parent
  tunnel's type is Cave**, else `ResourceSpawnChance`.
- `pos` = first node (as float), `next = 1`, `last` = last node.
- Repeat:
  1. `d = RangeI(interval.X, interval.Y)` — an **integer** distance in `[X, Y)` (1 draw).
  2. Walk `d` along the polyline from `pos` (recursive with an accumulated distance
     `acc`, starting 0): if `next ≥ node count` → walk fails; else `dn = Distance(pos,
     node[next])`, `t = ((float)d − acc) / dn`; if `t ≤ 1` → `pos = Lerp(pos, node[next],
     t)`, walk succeeds; else `pos = node[next]`, `next += 1`, `acc += dn`, continue.
     (`dn = 0` gives ±∞ or NaN; neither is `≤ 1`, so the node is skipped.)
  3. `reachedLast` = walk failed (then `pos` is the last node).
  4. Id = tunnel index (in `Tunnels`) + ":" + counter (counter += 1); ids are unique and
     used only for identity.
  5. `contains = true`; if `spawnChance < 1`: `contains = RangeF(0, 1) ≤ spawnChance`
     (1 draw). With `spawnChance ≥ 1` there is **no draw**.
  6. Append a path point (id, `pos`, `contains`, tunnel type = the tunnel's **own** type —
     a cave parent changes the spawn chance but not the stored type).
  7. Continue while not `reachedLast` **and** `DistanceSquared(pos, last) > (float)(Y·Y)`
     (`Y·Y` in 32-bit int).

The first path point is one interval away from the first node; the first node itself never
gets one. A path point can sit exactly on the last node. Path points are made even when
`ItemCount` is 0 (their draws always happen).

### 5.5 First cluster of every path point

For each path point in `PathPoints` order:

1. If `itemCount ≥ ItemCount` → stop the whole loop.
2. If the point does not contain resources → skip.
3. `R` = interval of the point's tunnel type (Cave → cave interval). **Sort the candidate
   list** by `DistanceSquared(point, location centre)` ascending using the runtime's
   unstable sort (Appendix A). The candidate list stays in this order afterwards.
4. Scan the sorted candidates in order and take the **first** location that passes:
   - its edge is next to the point's tunnel type (`NextToMainPath` for MainPath,
     `NextToSidePath` for SidePath, `NextToCave` for Cave);
   - `centre.Y ≥ AbyssArea.Bottom`;
   - `dist² ≤ 3.0f × (float)(R.Y·R.Y)`;
   - `dist² ≤ DistanceSquared(point, cell centre)` (the edge is not farther than its
     cell's centre);
   - no other path point (any, including ones without resources) is **strictly** closer to
     the location centre than this point.
   (The original runs a second check against existing clusters of this same point; for a
   first cluster that list is always empty, so it never rejects anything.)
5. If a location was taken: create a cluster there (§5.7) and **remove that location
   from the candidates whether or not creation succeeded**. Only the first passing
   location is tried.
6. If the point still has no cluster afterwards (nothing passed, or creation failed), it
   is **disabled**: after the loop, every disabled point is removed and re-appended at the
   end of `PathPoints` with "contains resources" false (sharing its lists). This
   reordering has no effect on placement.

### 5.6 Additional clusters

`excluded` = empty. While `itemCount < ItemCount`:

1. `available` = path points (in `PathPoints` order) that contain resources, are not
   excluded, and have weight > 0, where weight = 5.0 / 2.5 / 1.0 for 1 / 2 / 3 existing
   clusters and 0 otherwise. Empty → stop.
2. `p = Weighted(available, weights)` (1 draw).
3. Neighbour search, building `valid` (ordered, no edge twice):
   - Pass 1: for each existing cluster `c` of `p` (creation order), for each edge `e` of
     `c.cell` (edge order) other than `c.edge`: if `e` shares an endpoint with `c.edge`
     (any of the four endpoint pairs `NearlyEqual`, §1) → try `(c.cell, e)`.
   - Pass 2, only if pass 1 found nothing: for each cluster `c`, for each edge `e` of
     `c.cell` other than `c.edge`: `n` = the cell on the other side of `e` (none → skip);
     for each edge `f` of `n` other than `e`: if `f` shares an endpoint with **`c.edge`**
     → try `(n, f)`.
   - "Try (cell, edge)": skip if `valid` already has this edge; skip if the pair is not in
     the candidate list (same cell and edge objects); skip if `p` already has a cluster on
     this edge; else append.
4. `valid` empty → exclude `p`, continue.
5. `loc = Pick(valid)` (1 draw). Create a cluster (§5.7). Success → remove `loc` from the
   candidates (if present). Failure → exclude `p`.

### 5.7 Creating a cluster

Input: path point `p`, location `loc`. Let `t` = `p`'s tunnel type.

1. Prefab:
   - `p` has no cluster yet: `prefab = Weighted(level resources, commonness for t)`
     (1 draw; no draw if the list is empty → fail). Then every tag of the prefab that is
     `ore` or `plant` is added to `p`'s resource tags (also when step 3 later fails).
   - otherwise: `pool` = level resources whose prefab has any tag in `p`'s resource tags
     (or all level resources when `p` has none); `prefab = Weighted(pool, commonness for
     t)` (1 draw; empty pool → no draw, fail).
2. `w` = the prefab's commonness for `t`; `lerp = InverseLerp(range.X, range.Y, w)` with
   `caveRange` when `t` is Cave, else `commonnessRange`.
3. `max = (int) Lerp(ClusterSizeRange.X, ClusterSizeRange.Y, lerp)`;
   `max = min(max, capacity(prefab, loc))` (§5.8, also yields `edgeLength`);
   if `itemCount + max > ItemCount` → `max = ItemCount − itemCount`.
4. `max < 1` → fail (no size draw).
5. `min = min(ClusterSizeRange.X, max)`; `n = 1` if `max == 1`, else
   `n = RangeI(min, max + 1)` (1 draw).
6. Place `n` items on `loc` with max overlap 0.4, passing `edgeLength` (§6).
   `itemCount += n`. Record the cluster (location + placed items) on `p`, and the prefab
   identifier in `p`'s resource ids. Success.

Consequence: rarer resources (lower weight) get smaller clusters; the most common one in
the level gets up to `ClusterSizeRange.Y`.

### 5.8 Edge capacity

`capacity(prefab, loc)` = 0 if the location lacks a cell or edge; else
`edgeLength = Distance(Point1, Point2)` and
`capacity = (int) floor(edgeLength / ((1.0f − 0.4f) × prefab Size.X))` (float division,
floor of the float value).

## 6. Placing a cluster on an edge

Inputs: prefab, count `n ≥ 1`, location (cell, edge), optional `edgeLength` (default:
`Distance(Point1, Point2)` — the same value), max overlap `m` (0.4 or 0).

### 6.1 Spacing and positions

1. `dir = (Point2 − Point1) / edgeLength` (vector ÷ scalar, §1); if either component is
   NaN or infinite → `dir = (0, 0)`.
2. `minOverlap = clamp(−((edgeLength − n·S) / (n·S)), 0, m)` with `S = Size.X` (float;
   `n·S` is int × float). With `m = 0` this is 0.
3. `lerps[0] = 0`, `acc = 0`; for `i = 1 … n−1`: `o = RangeF(minOverlap, m)` (1 draw);
   `acc = clamp(acc + ((1 − o)·S) / edgeLength, 0, 1)`; `lerps[i] = acc`.
4. `start = RangeF(0, 1 − acc)` (1 draw; `acc` = the last value, 0 when `n = 1`).
5. End points `A = Point1 + dir·S/2`, `B = Point2 − dir·S/2` (`dir·S` then `÷ 2`).
6. Normal of the edge relative to the cell: `u = Normalize(Point1 − Point2)`,
   `nrm = (u.Y, −u.X)`; `mid = (Point1 + Point2) / 2`; if
   `Dot(nrm, Normalize(mid − (cell.Center − cell.Translation))) < 0` → `nrm = −nrm`. The
   normal points from the cell's site through the edge, i.e. out of the rock into open
   water. (`cell.Center − cell.Translation` is computed as written: site + translation,
   then minus translation, in float.)

For each item `i = 0 … n−1`, in order:

1. Position `q` = `edge centre` if `Distance(Point1, Point2) < S`, else
   `Lerp(A, B, start + lerps[i])`.
2. **Create the item** at `q` outside any submarine (§6.2).
3. Push off the wall (§6.2), rotate, attach (§8.1).
4. Append to the placed list.

So every placement of `n` items makes exactly **`2n` draws**: `n − 1` overlaps, 1 start
offset, and one wall offset per item (§6.2) — interleaved with item creation.

### 6.2 Creating, pushing and rotating one item

1. Create the item from its prefab at `q`: the item rect is
   `X = (int)(q.X − SpriteW/2·scale)`, `Y = (int)(q.Y + SpriteH/2·scale)`,
   `W = (int)(SpriteW·scale)`, `H = (int)(SpriteH·scale)` (float products, truncation);
   its position is the rect centre; it gets the next free entity id; a body (if the
   prefab has one) is created at the rect centre; every component's "item loaded" hook
   runs (`Holdable`: §8.1, `LevelResource`: §2.4). Vanilla resource items make **no**
   synced draws while being created (§7.2).
2. `ext` = `Rect.H / 2` (int) if the item has no body; otherwise
   `100 × (body max extent × 0.7f)` where max extent (sim units) = `H/2 + r` (capsule),
   `W/2 + r` (horizontal capsule), `r` (circle), `length(W/2, H/2)` (rectangle), body
   dimensions already scaled and converted (`physics.md` §3).
3. `ext += off × RangeF(−0.5, 0.5)` (1 draw) where `off` = the item's
   `LevelResource.RandomOffsetFromWall`, or 0 if it has no such component — **the draw is
   made either way**.
4. Move the item by `nrm × ext`: the rect moves by the **truncated** integer parts of the
   vector; the body (if any) moves by the exact amount (converted to sim units) without
   contact processing; components are moved too.
5. Rotation: `item.Rotation = ToDegrees(−atan2f(nrm.Y, nrm.X) + π/2)` (π/2 as the float
   constant); the setter (only when the prefab allows rotating in the editor, default
   yes) stores `WrapAnglePi(ToRadians(value))`. With the game's clockwise-positive item
   rotation, the sprite's top faces along the normal, away from the wall. `atan2f` comes
   from the platform C runtime; last-bit differences only affect visuals (§16).
6. If the item has a `Holdable`: attach it (§8.1). Otherwise, if it has a body: set the
   body's transform to its current position with angle `atan2f(nrm.Y, nrm.X) − π/2`
   (radians, counter-clockwise) without contact processing (piezocrystal).

### 6.3 Spacing behaviour

- Path clusters never exceed the edge capacity (§5.7), so `minOverlap` stays small and the
  items fit; `start` slides the whole group along the edge.
- Abyss clusters use `m = 0`: every overlap draw is `RangeF(0, 0) = 0` (still a draw),
  items are spaced exactly one `S` apart along the edge, and once `acc` clamps at 1 the
  remaining items all sit at `B` (and `start = RangeF(0, 0) = 0`). Abyss edges only need
  `length ≥ S`, so piles at the far end are normal for long clusters on short edges.
- Note that spacing uses the **unscaled** sprite width (`Size.X`) while the items are
  drawn at half that width (scale 0.5): neighbouring minerals look spread out, about one
  drawn width apart at overlap 0.

## 7. Random draw summary

### 7.1 Order inside `GenerateItems`

All draws on the server-and-client stream after the reseed of §5.1. "PR(n)" = one
placement of `n` items = `2n` draws as in §6.1.

| # | Step | Draws |
|---|---|---|
| 1 | §5.2 for each fixed resource (prefab id order), up to `ClusterQuantity` times | `PickWhere` (1 if any match, else 0 and stop), PR(`ClusterSize`) |
| 2 | §5.3 if any abyss resource, `count` times | `Weighted` (1), `PickWhere` (1 if any match, else 0 and stop), `RangeI` size (1), PR(size) |
| 3 | §5.4 for each tunnel, for each path point | `RangeI` distance (1), then `RangeF` roll (1) only if the chance is < 1 |
| 4 | §5.5 for each path point with resources until the cap | if a location passes: `Weighted` prefab (1), size `RangeI` (1, only if `max > 1`), PR(n) (only if `max ≥ 1`) |
| 5 | §5.6 until the cap or no point is available | `Weighted` path point (1); if neighbours exist: `Pick` (1), `Weighted` prefab (1), size (1 if `max > 1`), PR(n) |

After `GenerateItems`: outpost power-up (§3 step 4), then the `GenerateItems` equality
check value (1 draw).

### 7.2 Draws that item creation could add

Item creation consumes the synced stream only through components that draw on
construction: a `Wearable` picks a sprite variant with one synced draw per construction
(`game-loop.md` §8.2). No vanilla level resource has a `Wearable`, `Quality` is not applied
by placement, decorative sprites use the **unsynced** stream (random offset, rotation and
scale factors per sprite, client only), and the body density draw (only with
`mindensity < maxdensity`) uses a separate generator seeded with the entity id
(`random.md` §6.3). A modded resource item with a `Wearable` would add one synced draw per
item, between that item's creation and its wall-offset draw. Abyssal must run the same
construction hooks in the same order.

## 8. Attachment to the wall

### 8.1 Attach state during placement

1. **Construction**: the `Holdable` constructor only attaches or detaches items that
   belong to a submarine; a resource has none, so nothing happens there. Then the
   "item loaded" hooks run in component order: `LevelResource` (§2.4) and `Holdable`,
   which — because the item was not loaded from a save — refreshes its attach state: the
   saved "attached" flag is false, so it restores the item's own body (moved to the item
   position, enabled) and **detaches**: attached false, the holdable's own required items
   cleared, display message set to the "when dropped" message (or empty), pick key =
   Select, lights refreshed.
2. **Attach** (§6.2 step 6), for a non-"attach as another item" holdable:
   - the original body is **disabled** and its angle set to 0 at its current position
     (no contact processing);
   - if the item's body was flipped (direction < 0) the item is flipped back; direction
     reset; the item **loses its body reference** (`item.body` = none). From now on the
     item's position is its **rect centre** (integer rect), not the body position — the two
     differ by up to one pixel because of the truncated move (§6.2 step 4);
   - lights are moved to the static position;
   - attach targets are looked up (§8.2);
   - contained items (none for resources) are moved to the item;
   - display message, pick key and the holdable's required items are restored to their
     prefab values; in-game sprite depth / flip properties applied (only for fully
     initialised items — not during generation);
   - attached = true. (No "attached" event is raised from this path.)
   A holdable that is attachable but has no body cannot be attached: the original throws
   an error, which aborts generation (§15).

### 8.2 Attach targets

For an item outside hulls and submarines:

1. A structure under the item's world position is looked for first (none in open water
   normally). If one belongs to a submarine, the item is re-parented to it.
2. Otherwise the **attach cell**: among the cells near the item's world position (cell grid
   lookup with search depth 1, `level-generation.md`), in that order, the first **solid**
   cell such that the point `item position + normalize(cell centre − item position) ×
   150` lies inside the cell (`IsPointInside`, §4). (If the cell centre is within 0.01 px²
   of the item, the direction is not normalised.)
   The lookup returns, in this order:
   1. The cell grid buckets around the item's grid cell. The grid cell is
      `floor(position / 2000)`. The range is ±1 bucket, clamped to the grid. Buckets are
      taken **row by row** (y outer, x inner); this is the opposite of `GetAllCells`.
   2. The extra walls, in list order, each with all of its cells:
      - The sea floor is included only if its top is at or above `position.Y − 2000`.
      - A destroyed destructible wall is skipped.
      - Any other wall is included only if one of its cells has an edge bounding box,
        grown by 2000 px, that contains the position.
   3. Every abyss island whose area, grown by 2000 px, contains the position. Its cells
      are already in the grid, so they appear twice.
3. If that cell is **destructible**, the item subscribes to the cell's "destroyed"
   notification: when it fires and the cell is no longer solid, the item is **dropped**
   (§9.3: body restored and enabled, detached), i.e. it falls free.

Only extra-wall cells are destructible: the cells of destructible wall chunks. Grid cells
come first in the lookup, so the host cell of the item's edge normally wins.
- The item sits `0.7 × max extent ± RandomOffsetFromWall/2` (about 40–120 px in vanilla)
  out from its edge.
- The 150 px probe toward the host cell's centre therefore normally lands inside the host
  cell.
- Candidate edges next to extra walls are already excluded (§4).
- So a destructible attach cell needs unusual geometry: the probe misses a thin host
  cell, and no other grid cell in the 3×3 buckets contains its own probe point. Derived;
  the probe dump (§17) reports the attach cell of every resource.

### 8.3 Map loaded

At the end of generation every entity outside submarines gets its "map loaded" hook. For
the holdable: since it was not loaded from a save and `AttachedByDefault` is true (default),
it **attaches again** (§8.1 step 2 repeated: body stays disabled, attach cell looked up
again; a destructible cell would get a second, harmless subscription).

## 9. Harvesting

### 9.1 The trigger body

The real body of an attached resource is disabled, so the component makes a stand-in for
tools to hit:

- `LevelResource` starts **active**. On its first update (normal item update order during
  the round): if the holdable is no longer attached → disable the trigger (if any) and go
  inactive. Otherwise, if no trigger exists, create one — only when the item (or its
  holdable) has a body and the holdable is attached: a **static sensor** body with the
  same width, height, radius and density as the item body, collision category "wall",
  colliding with nothing, no contact search on creation, user data = the item; then, if
  the trigger is more than 0.1 sim units from the item's sim position (squared distance >
  0.01), move it there with angle 0. Go inactive either way.
- When the item moves (by more than a tiny amount, squared length > 0.00001), the trigger
  follows (angle 0; with or without contact processing as the move asks).
- The trigger is removed with the component.
- It is not rotated with the item (a capsule trigger stays horizontal).

Repair tools cast rays that accept sensors unless they are trigger-component sensors or
belong to other excluded kinds, so the trigger is hit like a wall (repair tool spec).

### 9.2 The deattach timer (cutting)

A repair tool's ray that hits the trigger (or the item) of an item with a
`LevelResource` makes progress only if all hold: the resource is **attached**, the
component **has required items**, and either the tool itself matches the "Equipped"
required items (vanilla: has tag `cuttingequipment`) or the user has the required items
(standard required-item check, no message). Then, per tool use with time step `dt`:

`DeattachTimer += dt × DeattachSpeed × (1 + user's RepairToolDeattachTimeMultiplier stat,
0 without a user) × (1 + tool quality modifier for RepairToolDeattachTimeMultiplier)`

and the tool skips its normal hit effects for this target. (Client: progress bar
`DeattachTimer / DeattachDuration` if the item shows a health bar.) Plants have no
required items, so tools never cut them; they are picked by hand (§9.4).

Timer setter (everything below only on the authority — single player and the server;
**multiplayer clients ignore writes** and wait for the server, §12):

1. No holdable → ignore.
2. `timer = max(0, value)`.
3. Server: if `timer ≥ DeattachDuration`: if still attached, queue a network event; then
   detach (§9.3). Else, if `|lastSent − timer| > 0.1`: queue an event and set
   `lastSent = timer`.
4. Single player: if `timer ≥ DeattachDuration`: if still attached, (a random 1-in-N
   analytics sample is logged — no gameplay effect) and detach; then disable the trigger.

The server does **not** disable its trigger when detaching (the client and single player
do). Harmless: the repair tool requires "attached" before making progress.

Vanilla: minerals, alien ores and paralyxis take 4 s of plasma cutter time (no stat or
quality bonuses); piezocrystal (+∞, no holdable) can never be detached.

### 9.3 What detaching does

Detaching (`DeattachFromWall`, also used by picking and dropping): attached = false;
attach cell and target structure forgotten; (client) draw depth offset reset and then set
to `SpriteDepthWhenDropped − SpriteDepth`; the holdable's required items cleared;
display message = "when dropped" message (localized, input names substituted) or empty;
pick key = Select; light components re-checked; if it was attached, the "deattached"
event fires.

Detaching does **not** restore or enable the body. A cut resource stays where it was,
without physics, until a character picks it up (§9.4). Derived from the reference (§18.1);
in-game confirmation is still pending (§18.2). Only a drop (§8.2 step 3, or after being picked and dropped) restores the body:
the original body becomes the item body and is enabled.

### 9.4 Picking

- Attached resources can always be detached by picking as far as the holdable's
  "can be detached" check goes (the level resource exception skips the connection panel,
  hull and attach-target conditions; a temporary "detaching disabled" flag still blocks).
- Attached + picking time `float.MaxValue` (resources with required items, §2.4): picking
  is refused outright. So minerals must be cut first.
- Attached plants (no required items): normal timed picking with the holdable's picking
  time (vanilla 1 s, talent/held-item modifiers apply, `Pickable` spec); on completion the
  item goes to the inventory and is detached (server: holdable event + log line).
- Not attached (cut or dropped): picked **instantly**, ignoring picking time.
- Once detached, a resource can never be attached again (`Reattachable` false).

### 9.5 Condition and damage

`LevelResource` does not touch condition. Vanilla minerals, ores and plants have the
default item damage flags (not damaged by explosions, projectiles, melee, repair tools or
monsters). Piezocrystal is damaged by explosions, projectiles, melee weapons and repair
tools (health 60) and its broken effect (explosion, removal) and periodic discharge are
ordinary status effects (item/status effect specs).

## 10. Mission resources (hook)

Mineral missions place extra resources at mission start, **on the authority only**
(clients receive them, §12), with the same placement routine (§6, overlap 0.4) and the
synced stream — at that point the stream has drifted on the server, so these draws are not
reproducible from the seed alone and need no parity. Outline (mission spec owns details):
fresh candidate list (§4); drop locations that hold a cluster of a path point whose items
are still attached or have no holdable; fall back to another valid position type if the
level has no positions of interest of the requested type; keep only locations of that type
(main path: next to main path; side path: next to side path; cave: next to cave and
`centre.Y ≥ AbyssStart`; abyss cave: `centre.Y < AbyssStart`); optionally keep only
locations inside the mission's target caves; pick a position of interest of that type
(`PickWhere`, synced); sort candidates by distance to it (Appendix A); take the first that
is not outside the level, has a non-destructible cell on either side, and has capacity ≥
the required amount; else the longest edge; none → error. The mission then tracks those
items and the level resources of the same prefabs that are outside submarines, not in an
inventory and attached (or without a holdable).

## 11. Other hooks

- **Sonar mineral scanner** (client): once per sonar instance that has the scanner, on
  its first HUD update with a loaded, generated level (`sonar-level-content.md` §3.2,
  §8.6; corrected from "once per level"), collects every
  path point cluster and abyss cluster whose items include at least one live `ore`-tagged
  item, at the mean world position of the cluster's items, plus mission resource groups;
  later drops groups whose items are all gone. Fixed-quantity resources are not shown.
- **AI theft**: taking a level resource is never treated as stealing.
- **Outposts**: when an outpost is loaded, attached holdables get "detaching disabled",
  except items with a `LevelResource` (plants growing inside outpost modules stay
  harvestable).
- **Ballast flora** (`ballast-flora.md`): has no level resource logic and drops nothing;
  its only spawned item is the toxin emitter (§12 there). Other sources of resource items (stores, fabricators, container spawns
  via `PreferredContainer`, console spawns) create **free** items: outside a submarine the
  constructor does nothing and the "item loaded" refresh detaches (§8.1 step 1).
- **Rendering** (client, `world-rendering.md` later): while attached, sprites marked "use
  when attached" (the rock base) are used; decorative sprites with random groups,
  rotations, scales and offsets come from the unsynced stream and differ between clients;
  the light component gives the glow.

## 12. Network

- **No spawn messages** for generated resources: server and clients generate the same
  level and create the items in the same order, so entity ids match (entity id parity is
  compatibility-critical; mineral missions send the ids of level resources, §10).
- **`LevelResource` server event**: payload = `DeattachTimer` as one 32-bit float. Sent
  per §9.2 step 3 (change > 0.1 since the last sent value, or reaching the duration while
  attached; the value written is the timer at send time). Client read: store the timer;
  if `≥ DeattachDuration`: detach (§9.3) and disable the trigger. The client does not
  check that the trigger exists. The trigger is created by the item's first update while
  it is attached.
  - The failure case: an event with `timer ≥ DeattachDuration` is read before that
    update. The read then fails, and a failed event read is fatal on the client
    ("failed to read event", so it disconnects).
  - In normal play this cannot happen. The server needs 4 s (plants 1 s) of cutting, and
    the client updates every active item every frame; the component starts active.
  - The only plausible path is a mid-round joiner whose first frame reads backlog events
    before the first item update (UNVERIFIED, §18).
  - Abyssal skips the missing trigger instead. The bytes on the wire are the same.
- Clients never send deattach progress; their repair tool writes are ignored (§9.2).
- Picking sends the usual holdable/inventory events (holdable spec: attach state flag and
  related data).
- Entity events created during generation are discarded by the server (§3 step 6).
- Mission initial data: per mission resource prefab, the item count, one rotation (the
  first item's) and each item's spawn data; clients attach each spawned item and set that
  rotation. Then, per prefab, the ids (`u16`) of the tracked level resources.

## 13. Saves

- Level resources are **not saved**. The level is not stored in the save; it is
  regenerated from its seed whenever it is entered. The level data kept in the campaign
  has no item or resource state. So every resource is placed again, including ones cut
  on an earlier visit. Derived from the reference; in-game confirmation is still pending
  (§18).
- A resource item carried into a submarine is saved like any item. `LevelResource`
  properties are not saved; the holdable saves `attached` (with its prefab display message
  and required items, not the current ones). A saved, detached resource loads detached.

## 14. Order and determinism checklist

- Prefab order: numeric id ascending (§5.1), affects every weighted prefab pick and the
  fixed resource order.
- Candidate list: grid/cell/edge order (§4), then removals and the unstable sort of §5.5
  (ties resolved by Appendix A, depending on the order left by the previous sort).
- Tunnel order and node order (level generation).
- Float vs double: `RangeF` uses double internally then one float rounding; capacity uses
  a float division and floor; weighted totals are summed in double and rounded to float;
  everything else is float.
- Path distances are **integers** (`RangeI`), converted to float only in the walk.
- One wall-offset draw per item even without a `LevelResource` component.
- `PickWhere` predicates have no side effects (the abyss predicate's list initialisation
  works on a copy) — Abyssal may evaluate them lazily only if the matching set and order
  are the same.

## 15. Edge cases

1. **No candidate edges** (or none matching): fixed and abyss loops stop at their first
   failed `PickWhere`; first clusters fail and disable their points; additional clusters
   then have no available points.
2. **Weighted total 0**: the first object of the list is returned (§1). Possible for a
   cave path point if every listed resource has cave commonness 0 (not in vanilla); that
   resource then spawns with `lerp = 0` → smallest clusters.
3. **`commonnessRange` never widened** (no resource with commonness > 0): range
   `(+MAX, −MAX)`; `InverseLerp` gives 0 (the difference overflows to −∞).
4. **Fixed `ClusterSize` 0** (attribute missing): `capacity ≥ 0` passes, then placement
   of 0 items indexes an empty array — the original throws and generation fails.
   Abyssal: report a content error and skip that entry after the `PickWhere` draw.
5. **Attachable holdable without a body** on a resource: attaching throws in the original
   (generation fails). Abyssal: report a content error; do not attach.
6. **Resource without a body** (non-holdable): wall offset base = rect height / 2 (int).
7. **Edge shorter than `Size.X`**: all items at the edge centre (draws still made). Path
   clusters cannot hit this (capacity 0 → fail), fixed and abyss filters require
   `length ≥ Size.X`; only the mission longest-edge fallback can.
8. **Interval max > 46340** (mods): `Y·Y` overflows to a negative int; the path loop
   then only stops at the last node, and the first-cluster reach test rejects everything.
9. **Tunnel with one node**: one path point at that node (1–2 draws). Zero nodes: the
   original throws.
10. **Boundary `centre.Y == AbyssArea.Bottom`**: eligible for abyss clusters **and** for
    fixed/path clusters.
11. **Same key twice** in `<Commonness>` rows: first wins (§2.1). A commonness row and a
    fixed row may share a key; the fixed row is used only if the commonness info cannot
    appear.
12. **Disabled path point** keeps any tags added by its failed first prefab pick; it is
    never considered again.
13. **`ItemCount` reached during a cluster**: the cluster is shortened to the remainder;
    reaching it exactly ends both loops.
14. **Outpost levels** (`ItemCount` 0): path points are still generated (draws happen),
    no path clusters, and fixed resources still apply. Vanilla outpost levels have **no
    abyss edges**:
    - All 12 vanilla `Outpost` parameter sets have `AbyssIslandCount` 0, so no islands.
    - The main Voronoi graph is clipped to the level borders, so every edge centre has
      `Y ≥ 0`.
    - The abyss top is `−5000` for all of them. The sea floor is at −300000 (end location
      −100000), so the fallback that moves the abyss top to the border (`Y = 0`) is never
      taken.
    - Result: if the abyss list is non-empty, the abyss loop makes exactly one `Weighted`
      draw, finds no location (no draw) and stops.
    - With a fallback abyss top of 0 (mods with a shallow sea floor), edges lying on the
      bottom border (`Y = 0`) would qualify.
15. **Piezocrystal**: no holdable → body rotated instead of attaching; component inactive;
    never detachable; the trigger never exists.
16. **Negative `RandomOffsetFromWall`** (amblygonite −50): same distribution of offsets,
    but a given draw pushes the opposite way compared with +50.
17. **Resource in an inventory**: `Attached` reads false whenever the item has a parent
    inventory, so tools ignore it.
18. **Multiplayer client**: cannot advance the timer locally; the progress bar shows the
    last server value.
19. **Resource whose holdable has `attachas`** (mods only; no vanilla resource sets it).
    Attaching then does something else on the server and in single player:
    - It constructs another item of that prefab at the same position. That is a new
      entity, and a `Wearable` on it adds a synced draw.
    - The new item gets the spawn network event and is attached.
    - The original item is queued for removal through the entity spawner.

    Problems with this path:
    - Clients do nothing on this path, so client and server levels diverge.
    - During level generation the entity spawner is still the previous round's. Before
      the first round of a session it does not exist, so the original fails.
    - A holdable with `attachas` also turns off "attached by default", so the map-loaded
      re-attach (§8.3) does not happen.

    Abyssal reports such a resource as a content error and does not try to reproduce
    this.

## 16. What Abyssal must reproduce exactly vs. may change

- **Exactly** (generation parity, multiplayer content, entity ids): §2.1–2.3 parsing and
  inheritance; prefab order; §4 candidate list order and filters (including the two
  differently placed wreck boxes); §5 control flow, every draw and its helper (§7),
  float/int/double rules, the unstable sort (Appendix A), `NearlyEqual` tolerance; §6
  positions, rect truncation, push and the draw interleaving; item creation order and
  construction hooks (entity ids, §7.2); §9.2 timer rule and §12 event payload and
  thresholds.
- **May change**: how lists are stored (as long as orders match); lazy predicate
  evaluation; the analytics sample; the server keeping its trigger enabled (Abyssal may
  disable it on all sides — nothing observable depends on it); last-bit differences of the
  rotation angle (visual only; rotation is not fed back into any draw or decision).
- **Must not**: re-sort the weighted lists; use a stable sort in §5.5 without proving no
  ties; skip draws whose results are unused (start offset on short edges, `RangeF(0, 0)`
  overlaps, wall offset draw without a component, the abyss prefab draw before a failed
  location pick).

## 17. Test plan

Unit tests (hand-written fixtures only, made-up identifiers):

- Parsing: rows with/without `leveltype`, aliases `abyss`/`cave`, negative values clamped,
  duplicate keys, `fixedquantity` rows, variant with empty `<LevelResource/>`.
- Inheritance (§2.2) for all combinations of level/biome/default rows and unset fields;
  `CanAppear`; cave fallback to commonness.
- Capacity (§5.8) at exact multiples (float division and floor).
- Placement (§6) on synthetic edges with a seeded MT stream (`random.md` §2): positions,
  rects, pushes, `2n` draw count, `m = 0` clamping and piles, short edge, invalid `dir`.
- Path walk (§5.4) on synthetic polylines: integer distances, `t ≤ 1` rule, duplicate
  nodes, one-node tunnel, stop condition, cave parent spawn chance, no draw at chance 1.
- First cluster (§5.5) and neighbour search (§5.6) on hand-made cell graphs, including
  `NearlyEqual` endpoints ~5 px apart at large coordinates, and pass 2.
- Cluster size (§5.7): ranges, cap by capacity and by `ItemCount`, `max == 1` without draw.
- Appendix A sort: vectors with ties against a recorded runtime output (regenerate with a
  tiny .NET 8 program as in §18.1; the expected permutations are our own data).
- Harvest: timer clamp, threshold events, detach effects, picking refusal, instant pick
  after detaching, no progress without required items or when detached.

Parity (`crates/abyssal-parity`, `#[ignore]`, needs the install and Wine):

- **Probe** (planned `tools/parity-probe`, under Wine with the game's .NET runtime): generate
  levels with the original for a set of seeds and level parameters (each vanilla biome,
  plus `plateaugarden`, a Great Sea level for piezocrystals, an outpost level), and dump as
  JSON: the equality check values `PlaceLevelObjects` and `GenerateItems`; the inputs of
  §3 (cells, edges with flags, tunnels, abyss area, start position, size, wreck/beacon
  rects, extra wall cells, difficulty); and the outputs: path points (id, position,
  contains, cluster edges), abyss clusters, and every resource item in creation order
  (prefab, entity id, rect, position, rotation, attached). Dumps stay outside the
  repository (generated locally), like other install-derived data.
- **Isolated stage test**: because `GenerateItems` starts with a reseed (§3), feed the
  dumped inputs into Abyssal's placement and compare outputs and the number of draws
  (a fresh MT seeded with the level seed hash, then the `GenerateItems` equality value
  after the stage; the outpost power-up makes no synced draws, §3 step 4). This works
  before the full level generator exists.
- **Full test** (phase 5): Abyssal's own level generator + placement against the same
  dumps.
- **Harvest**: a scripted round in the original (dedicated server log or probe) cutting a
  mineral with a plasma cutter: event count and payloads vs Abyssal's server.

## 18. Open questions / UNVERIFIED

### 18.1 Resolved without running the game

- **Appendix A sort**: checked against the real runtime.
  - A throwaway .NET 8 console program (runtime 8.0.34; the game ships 8.0.0) sorted
    4009 float vectors with heavy ties (sizes 0–3000) using `List<T>.Sort` with a
    comparison, keeping the original index of every element.
  - An independent implementation of Appendix A produced the same permutation in all
    4009 cases. The heapsort fallback was reached 16 times.
  - Residual risk: a servicing release changing the sort. None is known.
- **Numeric ids (§2.6)**: the shipped `BarotraumaCore.dll` hash function, called through
  reflection on the 39 lowercase identifiers, gives exactly the ids computed from
  `xml-reading.md` §4.8.
- **Shipped build vs commit 0ff1b79**: the call sequence in the IL was listed from the
  shipped `Barotrauma.dll` and `DedicatedServer.dll` for these methods:
  - `Level.GenerateItems` (2684 bytes in both builds) and its local functions (path walk,
    first cluster, additional cluster);
  - `Level.PlaceResources`, `Level.GetAllValidClusterLocations`;
  - `LevelResource` (deattach timer setter on client and server, update, item loaded,
    event read and write);
  - `Holdable.AttachToWall`, `Holdable.GetAttachTargetCell`.

  It matches the reference in call order, `Rand` calls and float constants (0.4, 0,
  ±0.5, 0.7, 3.0, 0.1, 0.01, 1e-4). Only the call sequence was compared, not full bodies.
  Ledger: `source = "decompiled"`, reason "confirm shipped build equals the public
  source".
- **Outpost power-up**: makes no synced draws in vanilla (§3 step 4).
- **Map-loaded hooks**: they run after the `GenerateItems` equality check value, so they
  cannot change it; they affect only `Finish`.
- **`GetAllCells` contents**: every cell of the level's cell list at the time the grid is
  filled.
  - That is the main Voronoi cells (caves are carved from them) plus the abyss island
    cells, minus island cells of type Path. Each cell is bucketed by
    `floor(site / 2000)`, clamped to the grid, in list order.
  - Cells later turned into Removed by the connecting paths to caves and ruins are taken
    out of the grid.
  - Extra walls (destructible chunks, ice spires, sea floor) are **not** in the grid.
  - Iteration: x outer, y inner (§3).
  - The "cells near a position" lookup is in §8.2.
- **Abyss edges in outpost levels**: none in vanilla (§15 item 14).
- **Destructible attach cell**: possible only in unusual geometry (§8.2). The probe
  reports it if it happens.
- **Detaching keeps the item in place**: confirmed in the reference (§9.3); picking or
  dropping are the only ways the body comes back.
- **Revisits**: the campaign's level data stores no item state (§13).

### 18.2 Still open (need the game or the probe)

- In-game confirmation:
  - a cut mineral visibly stays on its wall until picked (§9.3);
  - resources are back after leaving and re-entering a level (§13);
  - the sprite rotation sign (§6.2 step 5): compare one attached mineral's orientation
    with its wall in a screenshot.
- Mid-round join: can a backlog deattach event be read before the client's first item
  update (§12)? Test: cut a mineral, then join a second client and watch for "failed to
  read event".
- Vanilla outpost items creating a `Wearable` item during the power-up: none found
  (§3 step 4). The probe's `GenerateItems` equality value confirms it per outpost.

## Appendix A. The runtime's unstable list sort

`List<T>.Sort` with a comparison (used in §5.5 and §10) is the .NET 8 introspective sort. The
description below was checked against the real runtime (§18.1).
Comparison: `a.CompareTo(b)` on floats (−1/0/+1; no NaN here). On the array `k[0..n)`:

1. `n ≤ 1`: nothing. Otherwise run *intro*(whole range, depth limit
   `2 × (floor(log2 n) + 1)`).
2. *intro*(range of size `s`, limit): loop while `s > 1`:
   - `s ≤ 16`: if `s == 2`: *order*(0, 1); if `s == 3`: *order*(0, 1), *order*(0, 2),
     *order*(1, 2); else *insertion*(range); then stop.
   - limit 0: *heap*(range); stop.
   - limit −= 1; `p` = *partition*(range); recurse *intro*(elements `p+1 … s−1`, limit);
     then continue the loop with `s = p` (the left part, same start).
   *order*(i, j): swap `k[i]`, `k[j]` if `cmp(k[i], k[j]) > 0`.
3. *partition*(range of size `s`): `hi = s − 1`, `mid = hi / 2` (integer);
   *order*(0, mid), *order*(0, hi), *order*(mid, hi); `pivot = k[mid]`; swap `k[mid]` and
   `k[hi−1]`; `l = 0`, `r = hi − 1`; while `l < r`: advance `l` (pre-increment) while
   `cmp(k[l], pivot) < 0`; retreat `r` (pre-decrement) while `cmp(pivot, k[r]) < 0`; if
   `l ≥ r` break; swap `k[l]`, `k[r]`. Finally, if `l ≠ hi − 1`, swap `k[l]` and `k[hi−1]`.
   Return `l`.
4. *insertion*(range): for `i` from 0 to `s − 2`: `t = k[i+1]`; `j = i`; while `j ≥ 0`
   and `cmp(t, k[j]) < 0`: `k[j+1] = k[j]`, `j −= 1`; `k[j+1] = t`.
5. *heap*(range of size `s`): for `i = s/2` down to 1: *down*(i, s); then for `i = s`
   down to 2: swap `k[0]`, `k[i−1]`; *down*(1, i − 1).
   *down*(i, m): `d = k[i−1]`; while `i ≤ m/2`: `c = 2i`; if `c < m` and
   `cmp(k[c−1], k[c]) < 0` then `c += 1`; if not `cmp(d, k[c−1]) < 0` break;
   `k[i−1] = k[c−1]`; `i = c`. Then `k[i−1] = d`.

With all keys distinct any correct sort gives the same result; the algorithm matters only
for equal distances (exactly equal floats), which symmetric geometry can produce.

## Worked examples

### W1. Effective commonness

- titanite in `ridgebasic` (biome europanridge): no `ridgebasic` row; biome row
  `0.10 / cave 0.15 / abyss 100` (all set) → C 0.10, cave 0.15, abyss 100.
- pyromorphite in europanridge: biome row `C 0.30, abyss 3.33`, cave unset → inherit from
  the default row (`C 0.20, abyss 5`, cave unset) → still unset → cave = C = 0.30.
- fiberplant in `plateaugarden`: level row `1.0 / 0.7 / 0` wins over the default row.
- brockite in coldcaverns: only the default row `C 0`, abyss and cave unset → 0/0/0 →
  cannot appear.

### W2. Abyss cluster count

`ridgebasic`, difficulty 25: `InverseLerp(15, 34.9, 25) = 10 / 19.9 ≈ 0.50251`;
`Lerp(20, 30, 0.50251) ≈ 25.025` → **25** clusters (if enough abyss edges exist).

### W3. Path cluster size

Level resources of a cave path point with `caveRange = [0.05, 1.0]` and
`ClusterSizeRange = 3,6`: a prefab with cave weight 0.5 → `lerp = 0.45/0.95 ≈ 0.4737` →
`max = (int)(3 + 3 × 0.4737) = (int) 4.42 = 4`; on a 300 px edge with a 118 px wide
mineral, capacity = `floor(300 / 70.8) = 4`; `min = 3`; `n = RangeI(3, 5)` ∈ {3, 4}.

### W4. Placing four titanite on one edge

Edge `P1 = (1000, 2000)`, `P2 = (1300, 2400)` → length 500; `S = 118`; `n = 4`, `m = 0.4`.
(Rounded values; the implementation computes in float as §6.)

- `minOverlap = clamp(−(500 − 472)/472, 0, 0.4) = 0`.
- Overlap draws (assume) 0.1, 0.2, 0.3 → `lerps = 0, 0.2124, 0.4012, 0.5664`.
- Start draw `RangeF(0, 0.4336)` (assume 0.2) → parameters 0.2, 0.4124, 0.6012, 0.7664.
- `dir = (0.6, 0.8)`; `A = (1035.4, 2047.2)`, `B = (1264.6, 2352.8)`.
- Item 0 at `q = (1081.24, 2108.32)`: rect `X = (int)(1081.24 − 29.5) = 1051`,
  `Y = (int)(2108.32 + 30.75) = 2139`, `W = 59`, `H = (int) 61.5 = 61`; position
  `(1080.5, 2108.5)`.
- Normal: `u = (−0.6, −0.8)`, `nrm = (−0.8, 0.6)`; with the cell site at `(1400, 2000)`,
  `mid − site = (−250, 200)`, dot = 320 > 0 → keep.
- Push: extent 17.5 (horizontal capsule r 20, w 10 px after scale); wall-offset draw
  (assume 0.25) → `ext = 17.5 + 80 × 0.25 = 37.5`; move `(−30, 22.5)`: rect moves by
  `(−30, 22)` → position `(1050.5, 2130.5)`; the (disabled) body ends at about
  `(1050.5, 2131.0)`.
- Rotation: `atan2(0.6, −0.8) ≈ 2.4981`; `−2.4981 + 1.5708 = −0.9273` rad →
  **−53.13°**.
- Draws for this cluster: 3 overlaps, 1 start, then 4 wall offsets (one after each item's
  creation) = 8 = `2n`.

### W5. Abyss pile-up

Abyss cluster of 5 minerals (`S = 118`) on an edge of 300 px: overlaps all 0 →
`acc` = 0.393, 0.787, 1 (clamped), 1 → parameters `start + lerp` with
`start = RangeF(0, 0) = 0` → items at 0, 0.393, 0.787, 1, 1 of `A→B`: the last two share
the position `B`.

## Ledger notes (to apply)

- `S/Items/Components/Holdable/LevelResource.cs` — studied; spec level-resources.md §2.4, §9.1–9.2, §12.
- `C/Items/Components/LevelResource.cs` — studied; client deattach event read (§12).
- `V/Items/Components/Holdable/LevelResource.cs` — studied; server event payload (one float) and 0.1 threshold (§12).
- `S/Items/Components/Holdable/Holdable.cs` — studied for attach/deattach, map-loaded re-attach, attach cell, pick rules (§8, §9.3–9.4); full holdable spec still todo.
- `S/Items/Components/Holdable/Pickable.cs` — studied only for the `float.MaxValue` picking refusal (§9.4).
- `S/Items/Components/Holdable/RepairTool.cs` — studied only for the deattach timer increment and sensor ray filter (§9.1–9.2).
- `S/Items/ItemPrefab.cs` — studied: levelresource parsing, commonness inheritance, fixed quantity, `Size` = unscaled sprite size (§2.1–2.3).
- `S/Map/Levels/Level.cs` — studied: `GenerateItems`, path points, clusters, candidate edges, `PlaceResources`, mission resource placement (§3–§7, §10); rest of level generation todo (level-generation.md).
- `S/Map/Levels/LevelGenerationParams.cs` — studied resource attributes and defaults only (§1.1).
- `S/Map/Levels/Biome.cs` — studied difficulty range and adjusted max (§2.5).
- `S/ProcGen/VoronoiElements.cs` — studied edge centre/length/normal and cell point test (§4, §6.1).
- `S/Items/Item.cs`, `S/Map/MapEntity.cs` — studied constructor rect from a position, truncating move, rect-centre position, rotation setter (§6.2).
- `S/Physics/PhysicsBody.cs` — studied `GetMaxExtent` (§6.2).
- `S/Utils/ToolBox.cs`, `S/Extensions/IEnumerableExtensions.cs`, `S/Utils/Rand.cs` — helpers as in random.md; overloads used by placement (§1, §7).
- `S/Events/Missions/MineralMission.cs` (+ `C/`, `V/`) — hooks only (§10, §12); mission spec todo.
- `C/Items/Components/Machines/Sonar.cs` — mineral scanner hook only (§11).
- `S/Map/Submarine.cs` — `AbsRect` (§4) and outpost detaching exception (§11).
- `S/Characters/AI/HumanAIController.cs` — theft exemption hook (§11).
- `C/Sprite/DecorativeSprite.cs` — unsynced random factors (§7.2, §11).
- `L/Utils/MathUtils.cs`, `L/Extensions/VectorExtensions.cs` — `InverseLerp`, `NearlyEqual`, rect/line intersection, `WrapAnglePi` semantics (§1, §4).
- `X/Vector2.cs`, `X/MathHelper.cs`, `X/Rectangle.cs` (MIT) — arithmetic semantics only (§1).
- `S/Map/Outposts/OutpostGenerator.cs` — `PowerUpOutpost` studied only for synced draws (§3 step 4); outpost spec todo.
- `S/Map/MapEntity.cs` — `MapLoaded` timing and `UpdateAll` item update order (§3, §12).
- `S/GameSession/GameSession.cs` — entity spawner creation after level generation (§15 item 19).
- `C/Networking/ClientEntityEventManager.cs` — a failing event read throws (§12); network spec todo.
- `S/Map/Levels/LevelData.cs` — no item state kept (§13).
- `L/Utils/ToolBoxCore.cs` — numeric id hash; matches the shipped `BarotraumaCore.dll` for all vanilla resource ids (§2.6, §18.1).
- Shipped `Barotrauma.dll` / `DedicatedServer.dll` 1.15.40.0 — IL call sequences of `Level.GenerateItems`, `PlaceResources`, `GetAllValidClusterLocations`, `LevelResource`, `Holdable.AttachToWall`/`GetAttachTargetCell` compared with the reference: they match (`source = "decompiled"`, reason: confirm the shipped build equals the public source; nothing new learned from it, §18.1).

## Implementation status (Abyssal)

2026-12-21: `<LevelResource>` is a component (removed from the content loader's
not-a-component list), so the 35 vanilla resource items have the original's component
indices (test `prefabs::item::tests::level_resource_is_a_component`); saved `<LevelResource>`
elements now match it by name instead of being kept as unknown elements.

2026-12-22: placement (§3–§8, stage 22) in `crates/abyssal-world/src/level/resources.rs`: path
points, clusters, abyss clusters, plants, piezo crystals, item creation with ids outside every
submarine. The component (§2.4, §9) and the open level's items in
`crates/abyssal-sim/src/sim/level_items.rs`: attached until cut or detached, tool triggers,
falling from destroyed walls, moving between the water and submarines (`item_bodies.rs`).
Scanner (§11): `Simulation::mineral_clusters`, drawn by `view/machines.rs`. For missions (§10):
the clusters of mineral missions are placed by `crates/abyssal-world/src/missions/mineral.rs`
(`missions.md` §7.6).
Tests: `level/resources.rs`, `level/resources_tests.rs`, `sim/level_items.rs`; install test
`resources_follow_the_tables`. An item that falls into a hull's water makes a wave
(`item_bodies.rs`). Not yet: §12 network.

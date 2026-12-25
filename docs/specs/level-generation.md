# Level generation by seed (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how a level is
generated from its level data with **seed parity**: the level data (seed, difficulty,
biome, generation parameters, size, initial depth), every synced random draw and reseed in
order, the main path, side paths and caves, the Voronoi graph and the wall cells built from
it, the abyss area and its islands, the sea floor and the barriers, the wall geometry
(rounding, polygons, triangulation, physics bodies and render meshes), floating ice
chunks, ice spires and destructible walls, the waypoints the generator creates, the
start/end positions and the slots where outposts, ruins, wrecks and beacon stations go, and
the queries other systems use afterwards.

Written in our own words; no code copied. Constants and formulas are reproduced because the
behaviour depends on them. "Derived" = follows from reading the reference source. Nothing
here has been compared with the running game yet (§29 test plan, §30 open checks).

Related: `random.md` (MT generator §2, helpers §3.3–§3.5, `StringToInt` §4.1, reseed list
§6.1, equality check values), `level-resources.md` (`GenerateItems` stage, §1 arithmetic
conventions reused here), `sonar-level-content.md` §2 (what the sonar reads from the level),
`ai-pathfinding.md` §2.7 (level waypoints), `physics.md` (§1.1 units, §2 categories, §3.6
level bodies, §4 Farseer details), `repair-tool.md` §5.1 (`PickBody` ray rules),
`xml-reading.md` (§2 `[Serialize]` attribute order, §4.8 numeric prefab ids),
`content-packages.md` (prefab collections, overrides), `submarine-format.md` (entity ids,
hidden sub positions), `world-audio.md` (§2.1 generic sound tags, §4.1 positional playback),
`particles.md` (particle prefabs), `engine-steering.md` §10 (depth display).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`,
`X/` = `Libraries/XNATypes/` (MIT), `F/` = `Libraries/Farseer Physics Engine 3.5/`.

## Sources

- `S/Map/Levels/Level.cs` (whole generation pipeline: `Generate`, `GenerateVoronoiSites`,
  `RandomHash`/`ResetRandomSeed`, `GeneratePathNodes`, `CreateHoles`, `EnlargePath`,
  `GenerateWaypoints`, both `ConnectWaypoints`, `FindClosestWayPoint`, both
  `GetTooCloseCells`, `GenerateAbyssPositions`, `GenerateAbyssArea`,
  `GenerateAbyssGeometry`, `GenerateSeaFloorPositions`, `GenerateSeaFloor`,
  `GenerateCaves`, `GenerateCave`, `GenerateRuin` (cell removal only),
  `ObstructBlockedTunnelWaypoints`, `FindPosAwayFromMainPath`,
  `CalculateTunnelDistanceField`, `GetDistToTunnel`, both `CreateIceChunk`,
  `CreateIceSpire`, `GetBottomPosition`, `GetAllCells`, `GetCells`, `GetClosestCell`,
  `CreatePathToClosestTunnel`, `IsCloseToStart/End`, `SpawnSubOnPath`, `CreateWrecks`,
  `HasStartOutpost`, `HasEndOutpost`, `CreateOutposts`, `CreateBeaconStation` (slots and
  RNG boundaries only), `SetLinkedSubCrushDepth`, `IsModeStartOutpostCompatible`,
  `GetRealWorldDepth`, `IsPositionAboveLevel`, `IsPositionInAbyss`, `Update`, `Remove`,
  constants, `PositionType`, `Tunnel`, `Cave`, `AbyssIsland`, `LevelGenStage`)
- `C/Map/Levels/Level.cs` (client event read; debug draw only)
- `V/Levels/Level.cs` (server event write)
- `S/Map/Levels/LevelData.cs` (all constructors, `CreateRandom`, crush depth, save
  attributes)
- `S/Map/Levels/LevelGenerationParams.cs` (attributes, defaults, clamps, `GetRandom`)
- `S/Map/Levels/Biome.cs` (fields used by generation)
- `S/Map/Levels/CaveGenerationParams.cs` (attributes, commonness, `GetRandom`)
- `S/Map/Levels/CaveGenerator.cs` (`GraphEdgesToCells`, `GeneratePath`, `RoundCell`,
  `GeneratePolygons`, `CreateRandomChunk`)
- `C/Map/Levels/CaveGenerator.cs` (`GenerateWallVertices`, `ConvertToTextured`,
  `GenerateTextureCoordinates`, `GenerateWallEdgeVertices`)
- `S/Map/Levels/LevelWall.cs`, `C/Map/Levels/LevelWall.cs`
- `S/Map/Levels/DestructibleLevelWall.cs`, `C/Map/Levels/DestructibleLevelWall.cs`
- `S/ProcGen/Voronoi.cs`, `S/ProcGen/VoronoiElements.cs` (third-party Fortune sweep-line
  code; see "Decisions for the user")
- .NET 8 runtime (MIT): `List.Sort` introsort (via `outpost-generation.md` §2.4.1) and the
  x86-64 double-to-int conversion; install: `Barotrauma.runtimeconfig.json`,
  `Barotrauma.deps.json` (bundled runtime pack `win-x64/8.0.0`)
- `S/ContentManagement/ContentFile/LevelGenerationParametersFile.cs`,
  `S/ContentManagement/ContentFile/CaveGenerationParametersFile.cs`
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (default-then-attribute
  order, which matters for the clamped setters)
- `S/GameSession/GameSession.cs` (`StartRound`: the main sub is loaded before generation)
- `S/Map/Submarine.cs` (hidden sub position during generation; `PickBody` via
  `repair-tool.md`)
- `S/Map/Entity.cs` (id assignment), `S/Map/MapEntity.cs` (`Position`, `Move`),
  `S/Map/WayPoint.cs` (constructors, `SpawnType`, `ConnectTo`)
- `S/Items/Components/Machines/Steering.cs` (`AutopilotMinDistToPathNode`)
- `S/Physics/Physics.cs` (`DisplayToRealWorldRatio`, categories)
- `S/Extensions/IEnumerableExtensions.cs` (`ForEachMod`, `GetRandom`)
- `L/Utils/MathUtils.cs` (`Round`, `Distance`, `DistanceSquared`,
  `LineSegmentToPointDistanceSquared`, `LineSegmentsIntersect`, `GetLineIntersection`,
  `GetAxisAlignedLineIntersection`, `GetLineRectangleIntersection`,
  `GetLineWorldRectangleIntersection`, `TriangulateConvexHull`, `GiftWrap`,
  `VectorOrientation`, `GenerateJaggedLine`, `NearlyEqual`, `InverseLerp`, `Pow`,
  `PositiveModulo`, `Contains(Rectangle, double, double)`, `CompareCW`, `CompareCCW`,
  `WrapAngleTwoPi`, `VectorToAngle`, `IsValid`), `L/Extensions/VectorExtensions.cs`
  (`NearlyEquals`), `L/Extensions/RectangleExtensions.cs` (`IntersectsWorld`,
  `ContainsWorld`)
- `X/Rectangle.cs`, `X/Vector2.cs`, `X/MathHelper.cs` (arithmetic semantics only),
  `F/ConvertUnits.cs`, `F/Dynamics/Body.cs` (`ResetMassData`, `BodyType`, `Mass` setter)
- Install data (read only, nothing copied): `Content/ContentPackages/Vanilla.xml` (file
  list), `Content/Map/Biomes/Biomes.xml`, the six per-biome parameter files
  (`ColdCaverns/ColdCaverns.xml`, `EuropanRidge/EuropanRidge.xml`,
  `AphoticPlateau/AphoticPlateau.xml`, `TheGreatSea/TheGreatSea.xml`,
  `HydrothermalWastes/HydrothermalWastes.xml`, `EndBiome/EndBiome.xml`),
  `Content/Map/Biomes/CaveGenerationParameters.xml`, `Content/Sounds/sounds.xml`
  (`icebreak`), `Content/Particles/ParticlePrefabs.xml` (ice particles)

## 1. Conventions

- **Coordinates**: level world space in display units (px), **Y up**. The level's main
  area is the rectangle `borders` = (0, 0, W, H): x ∈ [0, W], y ∈ [0, H]. y = H is the
  **top** of the level (subs enter from above), y = 0 its nominal bottom; the abyss and
  the sea floor are at negative y.
- **Rectangles** are integer (X, Y, Width, Height). This spec writes `x0 = X`,
  `x1 = X + Width`, `y0 = Y`, `y1 = Y + Height`; in level space `y0` is the **lower** edge
  and `y1` the **upper** edge (the original calls `y1` "Bottom"). Containment tests differ
  and are named where used:
  - **half-open**: x0 ≤ x < x1 and y0 ≤ y < y1 (integer or float point);
  - **strict**: x0 < x < x1 and y0 < y < y1 (used when the point has double
    coordinates, holes §13 step 4);
  - **overlap**: two rectangles overlap when each one's x0 < the other's x1 and each one's
    y0 < the other's y1 (touching edges do not overlap).
  - Centre = (X + Width / 2, Y + Height / 2) with **integer** halving.
  - Inflating by (a, b): X −= a, Y −= b, Width += 2a, Height += 2b; with float amounts each
    amount is truncated to int first.
- **Arithmetic**: as `level-resources.md` §1 (float vector helpers, `Distance`,
  `Normalize`, `Lerp`, `NearlyEqual` with relative ε = 0.0001, vector ÷ scalar as one
  reciprocal). Integer division truncates toward zero; integer arithmetic wraps; casts
  from float/double to int truncate toward zero. `Lerp(a, b, t)` = a + (b − a)·t in float
  unless stated. Doubles appear where stated (sites, distances, the Voronoi solver).
- **Units**: sim = display × 0.01 (float), display = sim × 100 (`physics.md` §1.1).
- **Random draws**: all generation draws use the **server-and-client** stream (`random.md`
  §3.1) unless marked *unsynced*. Notation (`random.md` §3.3):
  - `R(a, b)` int = `Range(int a, int b)` → a + trunc(u·(b − a)), so **b is excluded**;
  - `Rf(a, b)` float = `Range(float a, float b)` (double product, one float rounding);
  - `I(n)` = `Int(n)` → trunc(u·n) (consumes a draw even for n = 0 or 1);
  - `V()` = `Value()` = `Rf(0, 1)`;
  - `Pick(list)` = `GetRandom` (no draw for an empty list, else `R(0, count)`);
  - `WPick(objs, weights)` = weighted selection (`random.md` §3.5);
  - `Reset` = reseed the synced streams with `SH(level seed)` (`random.md` §6.1), where
    `SH` = `StringToInt`. The hash is cached per seed string.
  - `Check(stage)` = one equality check value draw `I(int.MaxValue)` stored for that stage
    (§3.2).
- **Lists keep insertion order.** Every list, set and "distinct" operation below keeps
  first-insertion order (the original's hash sets are only ever added to during
  generation, so their enumeration equals insertion order). Where the original enumerates
  a prefab collection without sorting, the order is the .NET per-process string hash and
  is **not** stable between runs (`character-info.md` §3.6); Abyssal uses numeric-id order
  there and says so.
- **Cell, edge, site** (Voronoi elements, §10.3): a *site* is a point with double
  coordinates; a *cell* has a site, an ordered edge list, a type (Solid, Empty, Path,
  Removed; new cells are Solid), a translation (zero for grid cells), a body reference,
  a list of body vertices and flags (island, destructible, damaging). A cell's **centre**
  = (float site.x, float site.y) + translation. An *edge* has two float end points, two
  site references, two cell references (cell 1, cell 2), and flags: solid, outside level,
  next to cave, next to main path, next to side path. `Adjacent(edge, c)` = the other cell
  of the edge if c is one of its cells, else none.

## 2. Inputs

### 2.1 Level data

A level is generated from a **level data** record:

| Field | Meaning |
|---|---|
| seed | text; all synced generation randomness derives from `SH(seed)` |
| type | `LocationConnection` (a route between two map locations) or `Outpost` (a location's own level) |
| difficulty | float 0–100 |
| biome | biome prefab |
| generation parameters | a level generation parameter set (§2.2) |
| size | integer point (W, H) |
| initial depth | int, display units of depth at the level's top (y = H) |
| has beacon station, beacon active | flags (connections) |
| has hunting grounds, originally had hunting grounds | flags (connections) |
| forced outpost parameters / beacon / wreck / ruin parameters / start and end outposts | optional, set by missions or debug commands; hooks for the outpost, wreck, beacon and ruin specs |
| allow invalid outpost | flag (outpost spec) |
| min main path width | written by generation (§4.1); unset before |
| event history, non-repeatable events, finished events, exhausted event sets | event-system data, not used by generation (events spec) |

**Crush depth** (used by §7): in display units, `max(H, 3500 ÷ 0.01) − initial depth`,
computed in float (3500 ÷ 0.01f rounds to 350 000). Real-world crush depth (metres) =
`max(H × 0.01, 3500)`.

Ways a level data is made:

1. **From a location connection** (campaign map; the map spec provides the inputs):
   - seed = first location's level seed followed by the second location's level seed
     (string concatenation);
   - type `LocationConnection`; biome = the connection's biome; difficulty = the
     connection's difficulty;
   - parameters = `GetRandom(seed, LocationConnection, difficulty, biome, transition)`
     (§2.3), where *transition* = the two locations' biomes differ;
   - size factor = `InverseLerp(small connection length, large connection length,
     connection length)` from the map generation parameters (map spec);
     width = trunc(Lerp(MinWidth, MaxWidth, factor)); W = trunc(`Round(width, 2000)`),
     H = trunc(`Round(Height, 2000)`), where `Round(v, d)` rounds toward zero to a
     multiple of d (floor for v ≥ 0, ceiling for v < 0) computed in float;
   - a dedicated generator `MTRandom(SH(seed))`: initial depth =
     trunc(Lerp(InitialDepthMin, InitialDepthMax, (float)NextDouble()));
   - end biome → no hunting grounds, no beacon station, no further draws. Otherwise
     hunting grounds = `NextDouble() < InverseLerp(threshold, 100, difficulty) ×
     max probability` (map generation parameters `HuntingGroundsDifficultyThreshold`,
     `MaxHuntingGroundsProbability`); "originally had" = the same value; if no hunting
     grounds, beacon station = `NextDouble() <` the larger `BeaconStationChance` of the
     two locations' types (this second draw happens only without hunting grounds);
     beacon active = false.
2. **From a location** (outpost levels): seed = the location's name identifier text
   followed by the decimal index of the location in the map's location list; type
   `Outpost`; biome = the location's biome; difficulty given by the caller; parameters =
   `GetRandom(seed, Outpost, difficulty, biome, false)`; with `MTRandom(SH(seed))`:
   width = trunc(Lerp(MinWidth, MaxWidth, (float)NextDouble())), then initial depth as
   above (second draw); size as above.
3. **Random** (mission mode, quick start, server lobby; `CreateRandom(seed, difficulty?,
   parameters?, biome id, require outpost, pvp only)`):
   1. If the seed text is empty it becomes the decimal text of `R(0, int.MaxValue)`,
      drawn from the synced stream **before** the next step.
   2. Reseed with `SH(seed)`.
   3. Type = the given parameters' type if any, else `Outpost` when an outpost is
      required, else `LocationConnection`.
   4. Difficulty = the given value, else `Rf(30, 80)`.
   5. Biome = the biome with the given id if the id is non-empty and not `Random` (and
      exists).
   6. If no parameters were given: `GetRandom(seed, type, difficulty, biome id, pvp only,
      false)` — which **reseeds again** with `SH(seed)` (§2.3).
   7. If no biome yet: the first biome (collection order) that the parameters allow;
      else `Pick(biomes)` on the prefab collection sorted by numeric id. Collection order
      is per-run in the original; in vanilla every parameter set allows exactly one biome
      or `any`, so the result is deterministic. Abyssal uses numeric-id order.
   8. Size factor = `Rf(0, 1)`; width, size and initial depth = trunc(Lerp(…, factor))
      for both (no dedicated generator; both use the same factor).
   9. Connections only: one draw `b = Rf(0, 1)`: has beacon = b < 0.5, active = b > 0.25.
   10. Every mission of the current game mode may adjust the level data (missions spec).
4. **From XML** (campaign saves; the save format spec owns reading and writing): element
   `Level` with `seed` (default empty), `size` (point, default 1000,1000), `type` (enum
   name, default `LocationConnection`), `hasbeaconstation`, `isbeaconactive`,
   `hashuntinggrounds`, `originallyhadhuntinggrounds` (default = has hunting grounds),
   `generationparams` (identifier; matched against identifier or `oldidentifier`;
   missing → error, then the first parameter set of the same type, else the first at
   all), `initialdepth` (default the parameters' `InitialDepthMin`), `biome` (identifier
   or old identifier; missing → error and the first biome), `difficulty` (default 0;
   optionally forced or clamped to the biome's [min, adjusted max]), plus event fields.
   The saved size is used as is (not re-rounded).

### 2.2 Level generation parameters (data format)

Files of content type `LevelGenerationParameters`. The root element's name is not checked.
Each child element is, in document order: an `<Override>` (its children load as
overrides), a `<Clear>` (marks the file as clearing both collections), a `<Biomes>`
element (each child is a biome, §2.4), or a **parameter set** (any other name). A
parameter set's identifier is its `identifier` attribute, else the element name. Optional
`oldidentifier`, `nameidentifier`, `descriptionidentifier` (display texts: `levelname.<id>`
/ `leveldescription.<id>` by default). `biomes` is an identifier list split on `,` and the full-width `，`, each
entry trimmed (`xml-reading.md` §4); the entry `any` sets "any biome allowed" and is removed from the
list. Child elements read: `Background`, `BackgroundTop`, `Wall`, `WallEdge`,
`DestructibleWall`, `DestructibleWallEdge`, `WallDestroyed`, `WaterParticles` (sprites),
`FlashSound` (client sound).

Attributes are `[Serialize]` properties: every property first takes its default, then
the element's attributes are applied **in document order** (`xml-reading.md` §2). Several
setters clamp against **other** properties' values **at that moment**, so attribute order
matters (vanilla files always set widths and height before the intervals; mods may not):

| Attribute (case-insensitive) | Default | Clamp / note |
|---|---|---|
| `Type` | `LocationConnection` | enum |
| `IsPvPLevel` | false | |
| `Commonness` | 100 | |
| `TransitionFromPreviousBiome` | false | |
| `MinLevelDifficulty`, `MaxLevelDifficulty` | 0, 100 | inclusive |
| `StartPosition`, `EndPosition` | (0, 0), (1, 0) | each component clamped to [0, 1]; x = fraction of width, y = fraction **from the top** |
| `ForceOutpostPosition` | (0, 0) | clamped to [0, 1]; (0, 0) = automatic |
| `CreateHoleNextToEnd` | true | |
| `BottomHoleProbability` | 0.4 | clamped [0, 1] |
| `MinWidth`, `MaxWidth`, `Height` | 100 000, 100 000, 50 000 | each clamped [2000, 1 000 000] |
| `InitialDepthMin` | 80 000 | max(v, 0) |
| `InitialDepthMax` | 80 000 | max(v, current `InitialDepthMin`) |
| `NoLevelGeometry` | false | |
| `VoronoiSiteInterval` | (3000, 3000) | x clamped [100, current `MinWidth` ÷ 2], y clamped [100, current `Height` ÷ 2] (integer halving) |
| `VoronoiSiteVariance` | (700, 700) | each component clamped [0, current interval component] |
| `CellSubdivisionLength` | 5000 | max(v, 10) |
| `CellRoundingAmount` | 0.5 | clamped [0, 1] |
| `CellIrregularity` | 0.1 | clamped [0, 1] |
| `MinTunnelRadius` | 6500 | none (the editor range is not enforced) |
| `SideTunnelCount` | (0, 1) | (min, max) |
| `SideTunnelVariance` | 0.5 | |
| `MinSideTunnelRadius` | (2000, 6000) | (min, max) |
| `MainPathNodeIntervalRange` | (5000, 10000) | x clamped [100, current `MinWidth` ÷ 2]; y clamped [new x, current `MinWidth` ÷ 2] |
| `MainPathVariance` | 0.5 | |
| `LevelObjectAmount` | 1000 | `level-objects.md` |
| `BackgroundCreatureAmount` | 80 | background creatures (client) |
| `CaveCount` | 5 | clamped [0, 100] |
| `ItemCount`, `ResourceIntervalRange`, `CaveResourceIntervalRange`, `ResourceClusterSizeRange`, `ResourceSpawnChance`, `CaveResourceSpawnChance`, `AbyssResourceClustersMin/Max` | see `level-resources.md` | |
| `FloatingIceChunkCount` | 0 | |
| `IslandCount` | 0 | |
| `IceSpireCount` | 0 | |
| `CreateHoleToAbyss` | true | |
| `AbyssIslandCount` | 5 | |
| `AbyssIslandSizeMin`, `AbyssIslandSizeMax` | (4000, 7000), (8000, 10000) | |
| `AbyssIslandCaveProbability` | 0.5 | |
| `SeaFloorDepth` | −300 000 | clamped [−1 000 000, 0] |
| `SeaFloorVariance` | 1000 | |
| `MountainCountMin`, `MountainCountMax` | 0, 0 | max(v, 0) each (no min ≤ max clamp) |
| `MountainHeightMin`, `MountainHeightMax` | 1000, 5000 | max(v, 0) each |
| `RuinCount`, `MinRuinCount`, `MaxRuinCount`, `RuinSpawnProbability` | 1, 0, 0, 1.0 | random count used when min ≥ 0 and max > 0 |
| `MinWreckCount`, `MaxWreckCount`, `MinCorpseCount`, `MaxCorpseCount`, `HuskProbability`, `ThalamusProbability`, `WreckHullFloodingChance`, `WreckFloodingHullMin/MaxWaterPercentage` | 1, 1, 1, 5, 0, 0, 0.5, 0.1, 1.0 | `level-ruins-wrecks.md` §4 |
| `ForceBeaconStation` | empty | `level-ruins-wrecks.md` §7 |
| `WaterParticleScale` | 1 | max(v, 0.01) |
| `WaterParticleVelocity` | (0, 10) | rendering |
| `WallTextureSize`, `WallEdgeTextureWidth` | 2048, 2048 | render mesh §19 |
| `FlashInterval`, `FlashColor` | (0, 0), transparent | rendering |
| `WallEdgeExpandOutwardsAmount`, `WallEdgeExpandInwardsAmount`, `WallTextureExpandInwardsAmount` | 120, 1000, 1000 | render mesh §19; the last is also rounding's minimum thickness §18.2 |
| `AmbientLightColor`, `BackgroundTextureColor`, `BackgroundColor`, `WallColor`, `WaterParticleColor` | (27,30,36), (20,40,50), (20,40,50), white, white | rendering |
| `PlayNoiseLoopInOutpostLevel`, `WaterAmbienceVolume` | false, 1 | audio spec |

The parameter set also has a 32-bit **numeric id** (`xml-reading.md` §4.8) used for
sorting and as the `LevelGenParams` check value.

Vanilla 1.15.40.0 (for orientation; read at runtime, not copied): 6 biome files with 40
parameter sets (basic/advanced/maze/vertical/open/garden variants, one `…Transition`
set per biome with `TransitionFromPreviousBiome`, outpost sets with commonness 1, PvP
sets, a tutorial set with commonness 0, and an unused `outpostlevel` set with
`biomes="Any"` and commonness 0). All of them write `minwidth`, `maxwidth` and `height`
before `voronoisiteinterval` and `mainpathnodeintervalrange`.

### 2.3 Choosing the parameters (`GetRandom`)

Inputs: seed text, level type, difficulty, biome id (may be empty or `Random`), pvp only,
biome transition.

1. Reseed the synced streams with `SH(seed)`.
2. No parameter sets at all → error (generation cannot proceed).
3. Candidates = all sets sorted by numeric id ascending, keeping those with the requested
   type, that allow any biome or list at least one biome, and whose list does not contain
   `None`.
4. Transition requested: if any candidate has `TransitionFromPreviousBiome` and lists the
   biome, return `WPick` of those by commonness (end of selection). Otherwise (no such
   set) continue with all candidates. Transition **not** requested: drop sets with
   `TransitionFromPreviousBiome`.
5. Pvp only: keep pvp sets if there are any (else warn and keep all). Otherwise drop pvp
   sets.
6. Biome id empty or `Random`: drop sets that do not allow any biome and whose listed
   biomes are **all** end biomes (a listed biome that does not exist makes the original
   throw here; Abyssal reports an error and treats it as not an end biome). Otherwise: if the biome is an end biome and some
   candidate lists it, keep only sets listing it; else keep sets that allow any biome or
   list the biome.
7. No candidates left → error; then, if a biome id was given, candidates = all sets of
   the requested type (sorted), or all sets if none.
8. If any candidate has MinLevelDifficulty ≤ difficulty ≤ MaxLevelDifficulty, keep only
   those; else log an error and keep all.
9. Return `WPick` by commonness (sorted by numeric id; `random.md` §3.5: no draw when
   empty; with all weights 0 the walk returns the last positive one, i.e. none → the
   level cannot be generated; report an error).

### 2.4 Biomes (fields used here)

A biome element (inside `<Biomes>`): `identifier` (missing → error and `name` is used),
`oldidentifier`, `endbiome` (bool), `endbiomelocationcount` (≥ 1), `AllowedZones`
(int list, default 1–9), `MinDifficulty` (default 0), `MaxDifficulty` (default 100;
"adjusted max" = max − 0.1). Other children (submarine availability, mission experience)
belong to the campaign specs. Generation uses only the identifier, the end-biome flag and,
through the level data, the difficulty range.

### 2.5 Cave generation parameters

Files of content type `CaveGenerationParameters`; prefab elements are named `Cave`
(singular) inside `CaveGenerationParameters` (plural), standard prefab-file rules
(`content-packages.md`). Identifier from `identifier`. Attributes (`[Serialize]`, same
order rule as §2.2):

| Attribute | Default | Clamp |
|---|---|---|
| `Commonness` | 1.0 | |
| `MinWidth` | 8000 | max(v, 1000) |
| `MaxWidth` | 10000 | max(v, current `MinWidth`) |
| `MinHeight` | 8000 | max(v, 1000) |
| `MaxHeight` | 10000 | max(v, current `MinHeight`) |
| `MinBranchCount` | 2 | max(v, 0) |
| `MaxBranchCount` | 4 | max(v, current `MinBranchCount`) |
| `LevelObjectAmount` | 50 | `level-objects.md` |
| `DestructibleWallRatio` | 0.1 | |

Children: `Wall`, `WallEdge` (sprites for this cave's wall batch, §19.1),
`overridecommonness` with `leveltype` and `commonness` (default 1.0; the first entry per
key wins).

**Commonness in a level** (`abyss` = for an abyss island cave): if the level's parameter
set has a non-empty identifier and there is an override keyed by `abyss` (abyss caves) or
by the parameter set's identifier (other caves), use it; else an override keyed by the
level's biome identifier; else `Commonness`.

**Pick**: sort all cave parameter sets by numeric id; if every commonness ≤ 0 return the
first (no draw); else `WPick` by commonness (one draw).

## 3. Pipeline overview

### 3.1 Before generation

- The round start (game session spec) loads the main submarine **before** generating the
  level. Its docked borders feed the main path width (§4.1). Its body and interior live in
  the hidden space far above the level (`physics.md` §6.5), so generation rays never hit
  it (derived).
- The level is an entity (§26) created first; generating it unloads the previously loaded
  level. A "generating" flag is true until the end (`sonar-level-content.md` LV-5).
- Generation is refused (error) when the biome is missing or W ≤ 0 or H ≤ 0.
- Forced outposts: the start outpost is the level data's forced start outpost, else the
  start location type's forced outpost parameters if they name an outpost file; the same
  for the end outpost, except that the end is not taken from the location type for outpost
  levels (outposts spec).
- An outpost level is never mirrored.

### 3.2 Stage order, reseeds and check values

The **equality check values** are 19 ints, one per stage, all zero at the start. Two are
set directly: `LevelGenParams` = the parameter set's numeric id reinterpreted as a signed
int; `Size` = W XOR (H shifted left by 16) (wrapping int). The other 17 are `Check` draws.
The server sends them to clients, which compare them (networking spec); they are also the
parity oracle (§29).

| # | Stage (section) | Reseed at start | Draws (summary) | Check after |
|---|---|---|---|---|
| 1 | start (§4) | **Reset** | — | `GenStart` |
| 2 | positions, main path, special tunnels, side tunnels (§4–§5) | — | path nodes, side tunnels | `TunnelGen1` (drawn **before** the path nodes, right after the positions) |
| 3 | distance field, sea floor positions (§5.6, §6) | **Reset** (sea floor) | mountains, subdivisions | `TunnelGen2` |
| 4 | abyss area (§7) | — | none | `AbyssGen` |
| 5 | caves (§8) | **Reset** | per cave | `CaveGen` |
| 6 | Voronoi sites (§9) | **Reset** | per site | `VoronoiGen` |
| 7 | Voronoi graph, cells (§10); retries reset again (§10.5) | (Reset per retry) | none | — |
| 8 | abyss islands and caves (§11.1–§11.3) | **Reset** | per island | — |
| 9 | abyss positions (§11.4) | — | per position | — |
| 10 | carving tunnels, positions of interest, waypoints, islands (§12) | **Reset** | island picks | `VoronoiGen2` |
| 11 | border cells, holes (§13) | — | one per candidate cell | — |
| 12 | ruin slots (§14) | **Reset** | ruin count, spawn chances | — |
| 13 | mirroring, grid, cave connections, destructible cave walls (§15–§16) | — | one per cave cell | `VoronoiGen3` |
| 14 | ruins (`level-ruins-wrecks.md` §2) | `SH(seed) + i` per ruin i | ruin generator | `Ruins` |
| 15 | floating ice chunks (§17) | — (continues the last ruin's stream) | per chunk | `FloatingIce` |
| 16 | solid edges, rounding, polygons, bodies, meshes (§18–§19) | — | rounding | `LevelBodies` |
| 17 | ice spires (§20) | **Reset** | per spire | `IceSpires` |
| 18 | ruin waypoints, tunnel connections, outposts, obstruction (§21) | outposts: **Reset** | outpost generator | `Outposts` |
| 19 | top barrier, sea floor wall, bottom barrier (§22) | — | none | — |
| 20 | start/end swap and outpost override, wrecks, beacon station (§23) | wrecks: **Reset**; beacon: **Reset** | wreck and beacon placement | `TopAndBottom` |
| 21 | level objects (`level-objects.md`) | **Reset** | object placement | `PlaceLevelObjects` |
| 22 | level resources (`level-resources.md`), outposts powered up | **Reset** (inside `GenerateItems`) | resources | `GenerateItems` |
| 23 | background creatures [client], clean-up, map-loaded init (§23) | — | — | `Finish` |

**Parity consequence**: stages 15 and 16 continue the stream of the **last ruin**. The
shape of every rounded wall (§18.2) therefore depends on the ruin generator consuming
exactly the original's number of draws. With no ruin generated they continue from the
`VoronoiGen3` draw.

## 4. Start state and positions

### 4.1 Main path width

1. `minMainPathWidth` = min(`MinTunnelRadius`, 16 000); `minWidth` = 500.
2. If a main sub exists: take its docked borders (bounding rectangle of the sub and every
   sub docked to it, `docking-port.md`), inflate by (0.15 × width, 0.15 × height) (float
   amounts truncated per §1); `minWidth` = max(inflated width, inflated height);
   `minMainPathWidth` = min(max(`minMainPathWidth`, `minWidth`), 16 000).
3. `minMainPathWidth` = min(`minMainPathWidth`, W ÷ 5). Store it in the level data.

The constant 16 000 is the "max submarine width" above which the path is not widened.

### 4.2 Path area

`pathBorders` = `borders` inflated by (−min(min(2·w, 16 000), W ÷ 5), −min(2·w, H ÷ 5))
with w = `minMainPathWidth`. Width or height ≤ 0 → generation error (exception in the
original).

### 4.3 Start and end positions

With w = `minMainPathWidth`, `topY` = H − max(w, 9000) (float; 9000 = 1.5 × the exit
distance 6000), `lowY` = 0 + w:

- start = (trunc(Lerp(w, W − w, StartPosition.x)), trunc(Lerp(topY, lowY, StartPosition.y)));
- end likewise with `EndPosition`;
- start exit = (start.x, H); end exit = (end.x, H).

So parameter y = 0 puts the position near the top, y = 1 near the bottom.

### 4.4 Has start/end outpost

- **Start**: a preselected start outpost (§3.1) → yes. For connection levels: no if the
  game mode is not start-outpost compatible (client builds: campaign, tutorial, test
  mode, or the level editor screen; server: campaign only). No if a start location exists
  and its type has no outpost. Otherwise yes.
- **End**: a preselected end outpost → yes; outpost levels → no; no if an end location
  exists and its type has no outpost; otherwise yes (no game-mode test).

In mirrored levels (§15) the two are swapped wherever "start side" is asked during
generation (§5.2, §5.6), because the geometry is built unmirrored and flipped later.

## 5. Tunnels

A **tunnel** has a type (main path, side path, cave), an ordered node list (integer
points), a minimum width, an optional parent tunnel, and later its cell list (§12) and
waypoint list. The level keeps a tunnel list in creation order.

### 5.1 Path nodes (`GeneratePathNodes`)

Inputs: start point s, end point e, `pathBorders` P, parent tunnel (none for the main
path), variance v. Interval range (a, b) = `MainPathNodeIntervalRange` (also for side
tunnels).

1. Nodes = [s]. x starts at s.x + a.
2. While x < e.x − a:
   1. node = (x, `R(P.y0, P.y1)`).
   2. If there are already more than 2 nodes **or** a parent exists: node.y = trunc of
      node.y clamped (float) to [last.y − P.height·v·0.5, last.y + P.height·v·0.5] (last =
      the previous node). So for the main path the first two generated nodes may be at any
      height.
   3. If this is the first generated node (nodes = [s]): node.y = s.y + |node.y − s.y| ×
      (−sign(node.y − P.centre.y)) (integer arithmetic, sign of 0 is 0), then clamped to
      [P.y0, P.y1]. The path heads away from the vertical centre of the path area.
   4. Avoid crossing existing tunnels: for every tunnel in the level's tunnel list (in
      order; for the main path the list is still empty), for each segment (n1, n2) of its
      nodes in order: skip it if n1.x ≥ node.x, if n2.x ≤ last.x, or if n1.x nearly equals
      last.x (relative test). Skip it also if both |n1.y − node.y| and |n2.y − node.y|
      exceed that tunnel's minimum width **and** the segment last→node does not intersect
      n1→n2 (float segment test, §10.6). Otherwise move the node: if node.y < last.y,
      node.y = min(max(n1.y, n2.y) + 2·width, P.y1); else node.y = max(min(n1.y, n2.y) −
      2·width, P.y0); then stop examining **this** tunnel and continue with the next one.
   5. Append the node. Then x += `R(a, b)`.
3. If no node was generated, append (P.centre.x, P.y0).
4. Append e.

Draw order per generated node: its y draw, then the interval draw for the next x (the last
interval draw happens and then the loop ends).

### 5.2 Main path and special tunnels

In this order (stage 2):

1. `Check(TunnelGen1)`.
2. **Main path**: nodes from start to end with variance `MainPathVariance`, width
   `minMainPathWidth`, no parent. Added to the tunnel list.
3. **Start path** (side path, width `minWidth`, parent main path, nodes [start exit,
   start]): only if `StartPosition.y` < 0.5 and the start side has no outpost (mirrored:
   ask "has end outpost"). Otherwise start exit = start.
4. **End path** (nodes [end, end exit]) likewise with `EndPosition.y` and the end side
   (mirrored: "has start outpost"). Otherwise end exit = end.
5. **End hole** if `CreateHoleNextToEnd`: side path, width `minWidth`, parent main path;
   nodes [end, (W, end.y)], or when mirrored [start, (0, start.y)].
6. **Abyss tunnel** if `CreateHoleToAbyss`: the main path node with the lowest y (first
   one on ties) = p; side path [p, (p.x, 0)], width `minWidth`, parent main path.

### 5.3 Side tunnels

1. count = `R(SideTunnelCount.x, SideTunnelCount.y + 1)`.
2. For each: stop if the main path has fewer than 4 nodes. Candidates = all tunnels in
   the list that are not caves and are not the start path, end path, end hole or abyss
   tunnel (so earlier side tunnels can be branched from). Branch parent = candidate
   `I(count)`. Branch start = parent node `R(0, n ÷ 3)`; branch end = parent node
   `R(n ÷ 3 × 2, n − 1)` (n = the parent's node count, integer arithmetic). Nodes = §5.1
   from start to end with `SideTunnelVariance` and that parent. Width =
   `R(MinSideTunnelRadius.x, MinSideTunnelRadius.y)`. Append a side path tunnel.

### 5.4 Distance to a tunnel

Distance from a point to a tunnel = the square root of the smallest squared distance from
the point to any segment of its nodes, computed in double: projection parameter
t = ((p − a)·(b − a)) ÷ |b − a|², clamped by cases (t < 0 → a, t > 1 → b, else
a + t(b − a)); a zero-length segment uses the distance to a. Points are integer (a float
position is truncated first).

### 5.5 Distance field

Rebuilt after the side tunnels, after each cave (§8.1), at the ruin slots (§14) and after
mirroring (§15.2). Samples every 1000 px: x from 0 up to
< W, y from 0 up to < H (x outer, y inner); **in a mirrored level** (every rebuild, also
before the geometry is flipped) x runs from W − 1 down to ≥ 0 in steps of 1000 (different
sample points and tie order; derived). Each sample stores the
point and its distance to the nearest of:

- every tunnel in the list (§5.4, squared distances compared, root at the end);
- each ruin slot r (if a ruin list is given): 0 when |dx| < 10 000 and |dy| < 10 000,
  else the squared distance (dx² + dy² in double);
- the start position, (start exit.x, H), the end position, (end exit.x, H);
- if the start side has an outpost: the segment start → (start.x, H); likewise the end
  side. Not when `ForceOutpostPosition` ≠ (0, 0). Mirrored: sides swapped (§4.4).

### 5.6 Finding a position away from the main path

Inputs: minimum distance d (double), "as close as possible", optional limit rectangle.

1. Above-floor samples = those with y > `BottomY(x)` + d (§6.2).
2. None → error, return a random sample `I(count)` of the whole field.
3. Valid = above-floor samples with distance ≥ d and, if limits exist, inside them
   (half-open).
4. None valid → warning; valid = above-floor samples inside the limits (if limits exist);
   if still none, valid = all above-floor samples; return the one with the **largest**
   distance (first wins on ties).
5. As close as possible: return the valid sample with the **smallest** distance (first
   wins). Otherwise return valid `I(count)`.

All callers here ask "as close as possible", so normally no draw happens.

## 6. Sea floor

### 6.1 Sea floor positions (`GenerateSeaFloorPositions`, stage 3)

1. Reset. `BottomPos` = `SeaFloorDepth`.
2. Floor points = [(0, B)]. Mountain count m = `R(MountainCountMin, MountainCountMax +
   1)`. For i in 0..m: add (W ÷ (m + 1) × (i + 1), B + `R(MountainHeightMin,
   MountainHeightMax + 1)`) (integer arithmetic). Add (W, B).
3. Subdivide: `interval` = float(W ÷ 2). While interval > 5000: walk the list; between
   each pair (i, i + 1) of the list as it was before this pass insert
   ((xᵢ + xᵢ₊₁) ÷ 2, (yᵢ + yᵢ₊₁) ÷ 2 + `R(0, SeaFloorVariance + 1)`), left to right
   (one draw per inserted point); interval = interval ÷ 2.
4. `SeaFloorTopPos` = the largest y of the floor points.
5. Then `Check(TunnelGen2)` (stage 3).

### 6.2 Bottom height at x (`BottomY`)

`interval` = W ÷ (point count − 1) with **integer** division, as float. index =
floor(x ÷ interval). If index < 0 or index ≥ count − 1 → `BottomPos`. Else t =
clamp((x − pointᵢ.x) ÷ interval, 0, 1) and y = Lerp(pointᵢ.y, pointᵢ₊₁.y, t). (Because of
integer halving the stored x of a point need not equal index × interval; reproduce the
formula as is.) After mirroring (§15) the points are mirrored and reversed, and the same
formula applies.

## 7. Abyss area (stage 4)

1. start = 0 − 5000; end = max(start − 100 000, `BottomPos` + 1000); height = start − end.
2. height < 0: start = 0, end = `BottomPos`; if start − end < 1000 → warning only.
3. Else if height > 30 000: if end + crush depth < 0 (float) **and** start > −crush
   depth, then end += min(−(end + trunc(crush depth)), height ÷ 2). Then if start − end
   < 10 000, start = 0.
4. Abyss area = (0, end, W, start − end). **Abyss start** (its upper edge) = start;
   **abyss end** = end. `Check(AbyssGen)`.

## 8. Caves (stage 5)

### 8.1 Placement (`GenerateCaves`)

1. Reset. Count = `CaveCount`; at least 1 if any current mission requires a cave.
2. Per cave: parameters = cave pick (§2.5, `abyss` = false); size =
   (`R(MinWidth, MaxWidth)`, `R(MinHeight, MaxHeight)`) (max excluded); padding =
   trunc(size.x × 1.2); allowed area = (padding, padding, W − 2·padding, H − 2·padding);
   radius = max(size.x, size.y) ÷ 2; centre = §5.6 with d = (main path width + radius) ×
   1.25 (float), as close as possible, limits = allowed area. Build the cave (§8.2) with
   parent = the main path. Recompute the distance field (§5.5).
3. `Check(CaveGen)`.

### 8.2 One cave (`GenerateCave`, also used for abyss caves)

Inputs: parameters, parent tunnel, centre c, size, abyss flag.

1. Area = (c.x − size.x ÷ 2, c.y − size.y ÷ 2, size.x, size.y).
2. Closest parent node = the parent node (outside the area, half-open test) with the
   smallest squared distance (double) to c, first wins; if every node is inside, the
   parent's first node.
3. Entrance point: the first intersection of the segment closest node → c with the
   area's sides, tested in this order: upper side (y = y1), lower side (y = y0), left
   side, right side (§10.6 axis-aligned test). None → the area's lower-left corner
   (x0, y0). Truncated to integers. Exit point = c − (entrance − c).
4. Record the cave: parameters, area, start = entrance, end = exit, abyss flag, empty
   tunnel list, empty "missions to show on sonar" set. Appended to the level's cave list.
5. Main cave tunnel: jagged line (§8.3) from entrance to exit with 3 iterations, offset
   = 0.75 × the distance between them, bounds = the area. Nodes = each segment's start
   point truncated, then the last segment's end. Tunnel type cave, width **150**, parent
   = the given parent. Appended to the tunnel list and to the cave's branch list.
6. Branch count = `R(MinBranchCount, MaxBranchCount + 1)`. Per branch: parent branch =
   `Pick(branches so far)`; start = its node `I(n ÷ 2)`; end = its node `R(n ÷ 2, n)`;
   jagged line as in 5 between them (offset 0.75 × their distance, bounds = area); a new
   cave tunnel (width 150, parent = that branch) appended to both lists.
7. For each branch (in order): add a position of interest at its last node, type
   **abyss cave** if node.y < abyss start, else **cave**, linked to the cave; add the
   tunnel to the cave's tunnel list.

### 8.3 Jagged line

Start with one segment start→end. For each iteration (offset halves after each): replace
every segment, left to right, by two halves split at its midpoint moved along the
segment's left normal (normalize(end − start) rotated by +90°: (−dy, dx)) by
`Rf(−offset, offset)` (one draw per segment, drawn from the server-and-client generator).
With bounds: if the moved x < x0 it is reflected to x0 + (x0 − x); else if > x1 to
x1 − (x − x1); same for y with y0/y1 (one reflection, may still be outside). 3 iterations
give 8 segments and 7 draws.

## 9. Voronoi sites (stage 6)

1. Reset. Interval (ix, iy) = `VoronoiSiteInterval`, variance (vx, vy) =
   `VoronoiSiteVariance`. Site list empty (double coordinates).
2. For gx from ix ÷ 2 while gx < W − ix ÷ 2 step ix (outer), gy from iy ÷ 2 while
   gy < H − iy ÷ 2 step iy (inner):
   1. site = (gx + `R(−vx, vx + 1)`, gy + `R(−vy, vy + 1)`).
   2. For every tunnel (list order, all tunnels existing at this point: main, special,
      side and non-abyss cave tunnels): limit = max(2 × tunnel width, max(ix, iy))
      (float). For each segment: skip if the site is outside the segment's bounding box
      grown by the limit; else if the distance (§5.4) < limit the site is *close to a
      tunnel* (and *close to a cave* if the tunnel is a cave); stop this tunnel's segments.
   3. Not close to any tunnel: draw `R(0, 10)`; anything but 0 skips this grid point
      (90 % thinning far from tunnels).
   4. Add the site unless an existing site is within distance 10 (squared double
      distance < 100).
   5. Close to a cave: for x2 from gx − ix while x2 < gx + ix step 500 (outer), y2 from
      gy − iy while y2 < gy + iy step 500 (inner): sub-site = (x2 + `I(250)`, y2 +
      `I(250)`); add unless an existing site is within distance 500.
3. `Check(VoronoiGen)`.

Debug assertions only (no effect): finite, inside the level, not closer than √10.

## 10. Voronoi graph and cells

**Implementation status.** The third-party solver part of §10.1 is ported (decision §31
item 1 (b)) in `crates/abyssal-core/src/voronoi/`: `Voronoi::new(min_distance)` (1.0 for
levels, 0.5 for the campaign map) and `Voronoi::generate(sites, bounds) ->
Result<Vec<GraphEdge>, VoronoiError>`, with `sites` as double points in input order,
`bounds` the box (`Bounds { min_x, max_x, min_y, max_y }`, swapped when reversed) and each
`GraphEdge { p1, p2, site1, site2 }` holding **double** end points and the two sites as
**input indices**; an empty site list gives `VoronoiError::NoSites`. The game's own
additions are implemented from this section in `crates/abyssal-world/src/level/graph.rs`
and `queries.rs` (2026-12-21): the rounding of every end point coordinate to float at
emission (§10.1 Emission), the area variant (§10.1), the game's graph-edge record (float
points, sites, cell 1 / cell 2, the flags solid, outside level, next to cave / main path /
side path), the cell record (site, edges, cell type, translation, island, destructible,
does damage, body vertices; the body comes with §18) and §10.2–§10.4. See §33.

### 10.1 The solver (Fortune's sweep line)

The graph is computed by Fortune's sweep-line algorithm in the form of the public
C → C++ (O'Sullivan) → Java (Pan) → C# (Joukhadar) lineage, with the game's additions.
**Seed parity needs the same edge output, in the same order, with the same float
rounding**, so Abyssal must reproduce this exact formulation (see "Decisions for the user"
for how it may be obtained). Behaviour:

- **Input**: arrays of site x and y (double) and a box [minX, maxX] × [minY, maxY]
  (swapped if given reversed). For the main graph the box is [0, W] × [0, H]. A minimum
  site distance of **1.0** is used (below). The campaign map passes a list of float points,
  each coordinate widened to double (`campaign-map.md` §4.5).
- **Empty input**: the original reads the first site while computing the extent, so an
  empty site list throws (index out of range) out of the graph call, and the level or map
  generation that called it fails with that exception. The callers keep the list non-empty
  in practice: the main level sites (§9) always include grid points next to the main path
  (never thinned) and the §2.2 clamps keep the interval at most half the level size, so the
  grid has points; abyss island cave sites (§11.1 step 3.4) exist whenever the island size
  is positive on both axes (only a modded `AbyssIslandSizeMin`/`Max` of 0 or less on an
  axis gives none); the campaign map has 180 sites in vanilla and none only with degenerate
  map parameters (`campaign-map.md` §4.2–§4.3). Abyssal's solver returns an error for an
  empty list; the caller reports it as a level (or map) generation error and produces no
  level (or map), like the original, without a panic. A single site is valid and gives no
  edges.
- **Preparation**: one site record per input (with its input index), sorted ascending by
  y, then by x (comparison of doubles; equal coordinates compare as equal) with the .NET 8
  `List.Sort` introsort (unstable; `outpost-generation.md` §2.4.1), so the relative order of
  exactly duplicated sites is that introsort's, which is deterministic. Duplicates cannot
  occur in the level's site sets (main sites are at least 10 apart, §9 step 4; island cave
  sites are integers jittered by [−200, 199] on a 500 grid, so at least 101 apart); the
  map's sites could coincide only by an exact float coincidence. xmin/xmax/ymin/ymax over
  the input, deltax = xmax − xmin, deltay = ymax − ymin, q = trunc(√(n + 4)).
- **Site identity**: the solver makes exactly one site record per input entry; graph edges
  refer to these records, nothing merges records with equal coordinates (no value equality
  is defined on them), and every later consumer compares sites by record identity (§10.2
  cell lookup, the area variant's shift-back below). Record identity is therefore the same
  thing as the input index: Abyssal's port, which reports an edge's sites as input indices,
  is equivalent, and two inputs with equal coordinates stay two distinct sites. A site's
  coordinate as seen through an edge is its input coordinate (for the area variant, after
  the shift-back below).
- **Priority queue** of circle (vertex) events: 4·q hash buckets; bucket index = the double
  (priority y − ymin) ÷ deltay × size converted to int (rule below) and clamped to
  [0, size − 1]; the lowest non-empty bucket is tracked (lowered whenever a bucket index is
  computed, on insert and on delete, and raised past empty buckets when the minimum is
  read). Each event stores the vertex and `priority y` = vertex.y + distance from the
  vertex to the site it was found against. Within a bucket events are ordered by priority y
  ascending, ties by vertex x ascending: an insert walks past the entries whose priority y
  is smaller, or equal with a strictly smaller vertex x, and stops at the first other one, so
  a new event equal to existing ones in **both** priority y and x goes **before** them. The
  minimum is the head of the lowest non-empty bucket.
- **Bucket index conversion** (event queue and beach line): the scaled double is converted
  to a 32-bit int the way the shipped runtime (.NET 8 on x86-64, see below) does: truncation
  toward zero when the value lies inside the int range; NaN, ±infinity and every value
  outside the int range give **int.MinValue**, which the clamp then sends to bucket 0.
  Where this matters:
  - beach line when all sites share x (deltax = 0): every lookup computes 0 ÷ 0 = NaN →
    bucket 0. (A saturating conversion also maps NaN to 0, so there is no runtime
    difference here.) Lookups are made only at site positions, which lie in [xmin, xmax],
    so the beach-line index cannot overflow otherwise;
  - event queue when all sites share y (deltay = 0) or all share x: never reached, because
    all bisectors are then parallel, no two half-edges intersect and no event is queued;
  - event queue with an event far above the sites (nearly collinear sites give a huge
    circle; a small deltay makes it easier) whose scaled value exceeds 2³¹ − 1: the shipped
    runtime puts it in **bucket 0**, so it is popped before the events in higher buckets,
    which changes the output. A saturating conversion (.NET 9 and later on x86-64, any .NET
    on ARM64) would put it in the last bucket instead. Abyssal reproduces the int.MinValue
    rule. The shipped Windows build of 1.15.40.0 runs its own bundled .NET 8.0.0 runtime for
    win-x64 (`Barotrauma.runtimeconfig.json`: `net8.0`; `Barotrauma.deps.json`: runtime
    pack `win-x64/8.0.0`). That the JIT uses the truncating conversion in these two
    formulas, and which runtime and architecture the Linux and macOS builds ship, is
    UNVERIFIED (§30 item 8).
- **Beach line**: a doubly linked list of half-edges between sentinels; 2·q
  hash buckets indexed by (x − xmin) ÷ deltax × size, converted (rule above) and clamped. Lookup of the
  half-edge left of a point: take the bucket's entry (deleted entries are cleared and
  treated as empty), else search outward at distance 1, 2, … (left first, then right) for
  a non-empty bucket. If the found half-edge is the left sentinel, or is not the right
  sentinel and the point is right of it: step right repeatedly while the current one is
  not the right sentinel and the point is right of it, then step back one to the left.
  Otherwise step left repeatedly until reaching the left sentinel or a half-edge the point
  is right of. Store the result in the bucket if the bucket is not the first or last.
- **Bisector** of sites s1, s2: dx, dy = s2 − s1; c = s1.x·dx + s1.y·dy + (dx² + dy²)·0.5;
  if |dx| > |dy|: a = 1, b = dy ÷ dx, c ÷= dx; else a = dx ÷ dy, b = 1, c ÷= dy. Lines
  satisfy a·x + b·y = c. Edges are numbered in creation order.
- **Sites of a half-edge**: a half-edge is of the left or right kind. Its left site is the
  edge's first site for the left kind, the second for the right kind; its right site is
  the other one. A sentinel (no edge) answers the **bottom site** for both: the first site
  in sorted order, which is taken out before the loop and never gets a site event.
- **Right-of test** (point p vs half-edge with edge (a, b, c), t = the edge's second
  site): right of t = p.x > t.x. A left-kind half-edge with p right of t → true; a
  right-kind one with p not right of t → false. Otherwise "above" is decided:
  - a = 1: dxp = p.x − t.x, dyp = p.y − t.y. If (not right of t and b < 0) or (right of t
    and b ≥ 0): above = dyp ≥ b·dxp, and the answer is final when above. Else: above =
    p.x + p.y·b > c, inverted when b < 0, final when not above. When not final:
    dxs = t.x − (first site).x; above = b·(dxp² − dyp²) < dxs·dyp·(1 + 2·dxp ÷ dxs + b²),
    inverted when b < 0.
  - otherwise (b = 1): yl = c − a·p.x; above = (p.y − yl)² > (p.x − t.x)² + (yl − t.y)².
  Result = above for a left-kind half-edge, not above for a right-kind one. All double.
- **Intersection** of two half-edges: none if either has no edge, if both edges share the
  same second site, or if |a1·b2 − b1·a2| < 1e−10; otherwise the line intersection; it is
  rejected when it lies on the wrong side of the edge whose second site is lower (y, then
  x) according to that half-edge's side.
- **Main loop**: the next event is the next unprocessed site if there is no queued event
  or the site is lower (y, then x) than the queue minimum (x of the vertex, priority y);
  otherwise the queue minimum.
  - Site event: find the half-edge left of the site and its right neighbour; bisect the
    left half-edge's right site and the new site (in that order);
    insert a left half-edge then a right half-edge of the new edge; if the left half-edge
    and the new left half-edge intersect at a point p, re-queue the left half-edge at p
    (removing its old event first) with offset = distance(p, new site); if the new right
    half-edge intersects the right neighbour at p, queue the new right half-edge at p with
    the same kind of offset. Then take the next site.
  - Vertex event: pop the minimum half-edge; take its left and right neighbours and the
    right neighbour's right neighbour; bottom site = left site of the popped half-edge,
    top site = right site of its right neighbour; number the vertex; set the vertex as an
    end point of the popped half-edge's edge and then of the right neighbour's edge (each
    on its half-edge's side), either of which may **emit** that edge (below), in that
    order; delete both half-edges from the beach line (the right one is also dequeued); if
    bottom.y > top.y swap them and use the right side, else the left side; create the
    bisector of bottom and top, insert one half-edge of that side after the left neighbour,
    and set the bisector's end point on the opposite side to the vertex; if the left
    neighbour and the new half-edge intersect at p, re-queue the left neighbour at p with
    offset = distance(p, bottom site); if the new half-edge and the right-right neighbour
    intersect at p, queue the new half-edge at p likewise.
  - End: for every half-edge still in the beach line from left to right, emit its edge.
    An edge whose two half-edges are both still present (an edge that never got a vertex)
    is therefore emitted **twice**.
- **Emission (clipping)**, done when an edge gets its second end point and for the
  beach-line leftovers: skipped entirely when the edge's two sites are closer than 1.0.
  Let s1, s2 = (end point 1, end point 0) when a = 1 and b ≥ 0, else (end point 0, end
  point 1); either may be unknown. If a = 1: y1 = s1.y if known and > minY, else minY,
  then at most maxY; x1 = c − b·y1; y2 = s2.y if known and < maxY, else maxY, then at least
  minY; x2 = c − b·y2; drop the edge if both x are > maxX or both are < minX; then each x
  beyond a side is set to that side and its y recomputed as (c − x) ÷ b. Otherwise the
  same with the axes exchanged: x1 from s1.x (> minX) else minX, at most maxX; y1 = c −
  a·x1; x2 from s2.x (< maxX) else maxX, at least minX; y2 = c − a·x2; drop if both y
  beyond the same side; clamp each y and recompute x = (c − y) ÷ a. All in double (IEEE
  semantics, including division by zero). The result becomes a **graph edge** with float
  end points (each coordinate rounded from double once), site 1 = the edge's first site,
  site 2 = its second site. Graph edges are appended in emission order.
- **Zero-length border edges**: the drop test looks only at the axis that is computed from
  the line, never at the clamped axis. In the a = 1 case, when both y values end up clamped
  to the same side (both end points known and beyond the same y side, or one known end point
  beyond the side its unknown partner defaults to: point 1 defaults to minY, point 2 to
  maxY), y1 = y2 and therefore x1 = x2; unless that x is outside [minX, maxX] (then both are,
  and the edge is dropped) the edge is **emitted** as a zero-length edge, a single point on
  the line y = minY or y = maxY. The other case is the same with the axes exchanged (a point
  on x = minX or x = maxX). Such edges are part of the output (order and count) and are
  skipped only by the consumers: §10.2 step 2 (squared length < 0.001, before any cell is
  made for their sites) and `campaign-map.md` §4.6 step 1 (equal end points, before any
  draw).
- **Area variant** (abyss islands, §11.1 step 3.4): sites are first shifted by
  −(area.x, area.y) (double), the box is [0, area.width] × [0, area.height], and afterwards
  every graph edge's points are shifted back by +(area.x, area.y) (float addition to the
  float points) and every site that appears in at least one emitted edge is shifted back
  once (double), i.e. once per distinct site record — once per distinct input index —
  however many edges carry it. Sites that appear in no edge keep the shifted coordinates,
  but nothing can reach them (cells are made only from edge sites, §10.2). The original
  subtracts in place in the caller's coordinate arrays and never restores them; its only
  caller (§11.1) passes fresh copies of its site lists and never uses them afterwards (and
  the solver copies its input again before sorting), so the in-place shift has no visible
  effect: Abyssal must leave the caller's sites unchanged and needs no restore step. The
  island sites are integers, so (x − area.x) + area.x is exact in double and every cell's
  site equals its input site; in general the round trip is computed as written, in double.

### 10.2 Cells from graph edges (`GraphEdgesToCells`)

Inputs: graph edges, borders rectangle B, grid cell size 2000.

1. A grid of ceil(B.width ÷ 2000) × ceil(B.height ÷ 2000) buckets (float division).
2. For each graph edge in order: skip it if its squared length < 0.001 (float); this drops
   the zero-length border edges of §10.1 before anything is done for their sites. For site
   1 then site 2: bucket = (floor((site.x − B.x0) ÷ 2000), floor((site.y − B.y0) ÷ 2000))
   clamped into the grid; look for a cell with that site (same site record, i.e. same input
   index, §10.1 Site identity; equal coordinates are not enough) in the bucket;
   if none, create a cell for the site and append it to the bucket and to the cell list.
   Fill the edge's cell 1, or cell 2 if cell 1 is taken; append the edge to the cell's
   edge list.
3. **Border edges**: for each cell (list order) walk its edges in order and collect up to
   two border points (a point is on the border when its x nearly equals B.x0 or B.x1 or
   its y nearly equals B.y0 or B.y1, relative test):
   - point 1 of the edge, if on the border: becomes `p1` if `p1` is unset; else, if `p2` is
     unset: if it nearly equals `p1`, **skip the rest of this edge** (its point 2 and the
     "both set" check below are not done for this edge); otherwise it becomes `p2`;
   - point 2 of the edge, if on the border: becomes `p1` if `p1` is unset; else, if it
     nearly equals `p1`, skip the rest of this edge (including the check); otherwise it
     becomes `p2` (even if `p2` was already set);
   - after each edge, if both are set: if exactly one of them lies on a vertical side
     (x nearly B.x0 or B.x1), add two edges `p1`→corner and `p2`→corner, where corner =
     (B.x0 if `p1`.x < centre.x else B.x1, B.y0 if `p1`.y < centre.y else B.y1)
     (centre with integer halving); otherwise add one edge `p1`→`p2`. Added edges have
     cell 1 = the cell, site 1 = its site, solid, outside level. Stop scanning this cell.

### 10.3 Cell geometry helpers

- **Point inside a cell**: false unless the point passes the bounding test below (with
  margin 0); then, with the point moved by −translation, inside when the segment from it
  to the untranslated centre crosses **no** edge (§10.6 segment test; touching counts as
  crossing).
- **Bounding test with margin m** (point moved by −translation): outside if all edges
  have both x < p.x − m, or all have both y < p.y − m, or all have both x > p.x + m, or
  all have both y > p.y + m.
- **Edge normal relative to a cell** (and for any two points): d = normalize(p1 − p2),
  n = (d.y, −d.x); if dot(n, normalize(midpoint − untranslated centre)) < 0, use −n. The
  cell may be absent (then no flip).
- **Cell from a vertex list** (walls, chunks, islands): one edge per consecutive pair
  (last → first), site = the mean of the vertices (float, then stored as double), no
  cells or sites on the edges unless set by the caller.

### 10.4 Grid queries

The level keeps the main grid of §10.2 (2000 px buckets; dims from W, H). Its content
changes during generation (§15.3).

- **All cells**: every bucket's cells, x outer, y inner.
- **Cells near p, depth k** (`GetCells`, also LV-6 of `sonar-level-content.md`): buckets
  from max(floor(p ÷ 2000) − k, 0) to min(floor(p ÷ 2000) + k, last) per axis, **y outer, x
  inner**: beyond an edge the range is empty, not the edge row (the abyss lies below the grid);
  then the extra walls (§22, §24) in list order: the sea floor wall is included unless its
  top (`SeaFloorTopPos`) < p.y − k·2000; any other extra wall is skipped when it is a
  destroyed destructible wall, else included when at least one of its cells passes the
  bounding test with margin (k + 1) × 2000 ÷ 2 (integer arithmetic: (k+1)·1000); then
  every abyss island whose area is not entirely beyond p ± k·2000 on either axis (tests:
  area x0 > p.x + k·2000, area x1 < p.x − k·2000, y0 > p.y + k·2000, y1 < p.y − k·2000
  exclude it). Included walls and islands add all their cells. Note: island cells are also
  in the main grid after §15.3, so they can appear twice.
- **Closest cell** (`GetClosestCell`): for depth 2, 3, 4: among the cells near p, the one
  whose site has the smallest squared double distance to p (strict <, first wins); stop at
  the first depth that yields a cell.
- **Too-close cells** of a point p and distance d: cells near p with depth
  max(ceil(d ÷ 2000), 3); a cell qualifies when p is inside it, or when any edge has
  an end point within d of p (squared float distance), or the squared distance from p to
  the edge (§5.4 with truncated integer points) < d². Result without duplicates, in
  encounter order. Of a list of cells: the union over the distinct cells' centres, in
  encounter order. No result when d ≤ 0.

### 10.5 Building the main graph (stage 7)

Up to 5 attempts: run the solver on the sites with box [0, W] × [0, H], build cells and
the grid (§10.2). The original then checks every pair of cells for one cell's centre
lying inside another; on failure it regenerates the sites (§9, which **resets**) and
retries, and after the last attempt logs an error and continues. Because the regeneration
reseeds, a retry produces the identical graph, so the retries never change the result;
Abyssal may run the check once for a diagnostic and must not change anything else. The
retry's reseed does not matter either, because stage 8 resets.

### 10.6 Geometry primitives (float)

- **Segment intersection** a–b vs c–d: den = (b.x − a.x)(d.y − c.y) − (b.y − a.y)(d.x −
  c.x); n1 = (a.y − c.y)(d.x − c.x) − (a.x − c.x)(d.y − c.y); n2 = (a.y − c.y)(b.x − a.x)
  − (a.x − c.x)(b.y − a.y). den = 0: collinear (n1 = n2 = 0) segments intersect when their
  bounding ranges overlap on both axes (inclusive), else no. Otherwise r = n1 ÷ den,
  s = n2 ÷ den, intersect when both in [0, 1].
- **Line intersection** (`GetLineIntersection`): b = a2 − a1, d = b2 − b1, k = b.x·d.y −
  b.y·d.x; k = 0 → none; t = ((b1 − a1).x·d.y − (b1 − a1).y·d.x) ÷ k; for segments t and
  u = ((b1 − a1).x·b.y − (b1 − a1).y·b.x) ÷ k must be in [0, 1]; point = a1 + t·b.
- **Axis-aligned intersection** of segment a1–a2 with a horizontal (or vertical) side from
  q1 to q2: no hit when sign(line − a1) equals sign(line − a2) (with sign 0 as its own
  value, so both ends on the line is no hit); else the crossing coordinate by slope; it
  must lie between q1 and q2 inclusive (either order).
- **Rectangle intersection** of a segment (world form, `y1` upper): sides tested upper,
  lower, left, right; the first hit wins. The "screen form" (`GetLineRectangleIntersection`,
  used for ruins) first moves the rectangle's Y up by its height and then does the same.

## 11. The abyss

### 11.1 Islands (stage 8)

1. Reset. Island size = trunc each component of Lerp(`AbyssIslandSizeMin`,
   `AbyssIslandSizeMax`, `Rf(0, 1)`) (float per component).
2. If the abyss height < island height: no islands.
3. For i in 0..`AbyssIslandCount`:
   1. Up to 20 tries: position = (`R(area.x0, area.x1 − size.x)`, `R(area.y0, area.y1 −
      size.y)`); y = max(y, trunc(`BottomY(x)`) + 500); y = max(y, trunc(`BottomY(x +
      size.x)`) + 500). Accept when the island rectangle overlaps no earlier island and its
      y1 ≤ abyss start. After the loop, if 20 tries were used, **stop creating islands**
      (also when the 20th try was the accepted one — quirk).
   2. Cave decision: if this is the last island and no cave was created yet → cave (no
      draw); else `Rf(0, 1)` < `AbyssIslandCaveProbability`.
   3. No cave: rv = min(w, h) × 0.1 (float); a random chunk (§11.3) of width
      w − trunc(rv × 2), height h − trunc(rv × 2), 16 vertices, variance rv, moved by the island's centre (integer centre). A wall cell
      from these vertices (§10.3), **without** a physics body; the island = (rectangle,
      [that cell]).
   4. Cave: sites for x from area x0 while < x1 step 500 (outer), y from y0 while < y1
      step 500 (inner): (x + `R(−200, 200)`, y + `R(−200, 200)`) (200 excluded; no
      closeness filter; the sites are integers at least 101 apart, so never duplicated). Solver
      area variant (§10.1, minimum site distance 1.0) over the island rectangle; the site
      lists are not used again afterwards, and every cell's site equals its drawn site; cells
      (§10.2) with the island rectangle as borders and a local grid. Shape it: from the
      last cell to the first, with xd = (site.x − centre.x) ÷ (w × 0.5) and yd =
      (site.y − centre.y) ÷ (h × 0.5) in double, if yd < 0 then xd += xd·|yd|; remove the
      cell (type Removed, out of the list) when √(xd² + yd²) > 0.95 or any edge's **point
      1** nearly equals the island's x0, x1 (x) or y0, y1 (y). Then cave parameters = cave
      pick with `abyss` = true; cave (§8.2) with parent = the **first** tunnel (main path),
      centre = (centre.x, centre.y + trunc(h × 0.3) ÷ 2), size = (trunc(w × 0.7),
      trunc(h × 0.7)), abyss flag. Then the island = (rectangle, remaining cells).
4. Abyss caves are built after the Voronoi sites, so they never influence the main graph.

### 11.2 Abyss islands later

Island cells that become path cells (§12, the abyss cave tunnels are carved through them)
are removed from the island at §13 step 6, and the remaining island cells are appended to the
level's solid cell list (so they get bodies and meshes in §18).

### 11.3 Random chunk

Vertices for i in 0..count: angle starts at 0 and is advanced by the float step 2π ÷ count
(float constant) after each vertex (accumulated in float); dir = (float cos(angle), float
sin(angle)) using **double** cosine/sine of the float angle; vertex = (dir.x·width ÷ 2,
dir.y·height ÷ 2) + dir × `Rf(−variance, variance)`. A circular chunk of radius r uses
width = height = 2r.

### 11.4 Abyss positions (stage 9)

For i in 0..10: x = Lerp(0, W, i ÷ 9) (float); f = `BottomY(x)`; skip when f > abyss
start (no draw); y = Lerp(abyss start, max(f, abyss end), `Rf(0.2, 1)`). For each island
whose rectangle contains (trunc x, trunc y) (half-open): draw `I(1)` (always 0) and set
x = island centre.x + trunc(island width × −0.6). Add a position of interest of type
**abyss** at (trunc x, trunc y).

## 12. Carving tunnels (stage 10)

### 12.1 Path through cells (`GeneratePath`)

Reset first (once, before the first tunnel). For each tunnel in list order (main path,
special tunnels, side tunnels, non-abyss caves in creation order, then the abyss caves):

1. Targets = the closest cell (§10.4) of each node, skipping cells already in the target
   list.
2. Walk: current = target 0, marked Path, path = [current]; budget = (count of all grid
   cells) ÷ 2; visits = {target 0: 1}; target index t = 0. Repeat:
   1. For each edge of the current cell (in order) with an adjacent cell a: score =
      dist(a.site, target t site) + dist(a.site, current.site) × 0.5 (double);
      score ×= 1 + visits(a); if the edge's squared length (float) < 150², score ×= 10 ÷
      max(visits(current), 1) (float quotient). Keep the lowest score (strict <; the first
      edge wins ties; index 0 if no edge has a neighbour).
   2. current = that neighbour; mark Path; append (repeats allowed); budget −= 1;
      visits(current) += 1. If current is target t: t += 1; stop when all targets are
      reached.
   3. Continue while current is not the last target and budget > 0.
3. Not reaching the last target logs an error (no other effect).
4. The tunnel's cells = the path (with repeats).

### 12.2 Per tunnel, in the same loop

After its path:

1. **Positions of interest** (main and side path tunnels except the start path, end path
   and end hole; the abyss tunnel is included): distinct cells of the path; every third
   one starting with the first (indices 0, 3, 6, …) adds a position of interest at
   (trunc site.x, trunc site.y), type main path or side path.
2. **Waypoints** (§12.3), connected to the parent tunnel when the tunnel is not a cave or
   its parent is a cave (so main cave tunnels are not connected to the main path here).
3. **Enlarge**: if the tunnel width > 0, every too-close cell (§10.4, list form, distance =
   tunnel width) of the tunnel's cells that is not already Path is appended to the
   tunnel's cells and marked Path.
4. **Edge flags**: every edge of every tunnel cell gets "next to main path" / "next to side
   path" / "next to cave" by tunnel type.
5. The cells are appended to the level's **path cell** list if not already in it.

### 12.3 Tunnel waypoints

For each tunnel cell i (repeats included), in order:

1. Mark it Path. A waypoint (no submarine, spawn type Path, tunnel = this tunnel) with
   rectangle (trunc site.x, trunc centre.y, 10, 10), i.e. position (trunc site.x + 5,
   trunc site.y − 5).
2. For i > 0: if any edge of cell i whose adjacent cell is **Solid** intersects the segment
   between the new and the previous waypoint positions, find the first edge of cell i whose
   adjacent cell is cell i − 1; if found, add a waypoint at (trunc edge centre.x, trunc
   edge centre.y) with rectangle size 10 (position + (5, −5)), link previous ↔ it, and it
   becomes the previous one. Link previous ↔ new.
3. Look back: for j from i − 2 down to 1 while j > i − 5: for each edge of cell i of
   squared length ≥ 30² that is not solid and whose adjacent cell is cell j: add a waypoint
   at that edge's centre (rectangle form), link (waypoint of cell j) ↔ it ↔ new; stop
   examining edges for this j.
4. The new waypoint becomes the previous one.

The tunnel's waypoint list = the cell waypoints only (one per cell entry). If connected to a
parent: link the first waypoint to the parent's waypoint closest to it (smallest squared
float distance, strict <, first wins), and likewise the last waypoint.

Links are symmetric and never duplicated (`ai-pathfinding.md`).

### 12.4 Islands, enemy spawn points, start x

1. **Island candidates**: path cells (path cell list order) whose centre (truncated) is at
   least `minMainPathWidth` from the main path and from the start path, end path and end
   hole (when they exist), all of whose edges have an adjacent cell of type Path and are
   not next to a cave, and that contain no position of interest. For i in
   0..`IslandCount`: stop if no candidates; pick = `Pick(candidates)`; make it Solid,
   island, and remove it from the path cell list (it stays a candidate and may be picked
   again).
2. **Enemy spawn points**: one waypoint (spawn type Enemy, no sub, position as given,
   rectangle (trunc x − 3, trunc y + 3, 6, 6)) for every position of interest existing now,
   in order, carrying its cave and ruin links.
3. start.x = trunc(site.x of the first path cell); start exit.x = start.x.
4. `Check(VoronoiGen2)`.

## 13. Removing cells (stage 11)

1. `NoLevelGeometry`: every cell is set to Removed and the solid list is emptied (path
   cells were already taken out).
2. Solid list = the cell list of §10.2 (creation order) minus the path cells.
3. **Border cells**: every cell with an edge that has no adjacent cell and whose point 1
   y does not nearly equal H is set to Removed and dropped (the original iterates over a
   copy). So walls never touch the left, right or lower side of the main area.
4. **Holes**: limits = (W ÷ 5, 0, W − 2·(W ÷ 5), H ÷ 2). For each solid cell (in order):
   skip cells with an edge next to a cave (no draw); draw `Rf(0, 1)`; skip if it is >
   `BottomHoleProbability`; skip if the site is not strictly inside the limits; find the
   tunnel node (any tunnel, list order) with the smallest |centre.x − node.x| (strict <,
   first wins); skip if that node's y < the cell's centre y; otherwise the cell becomes a
   hole and is appended to the path cells. (The draw count depends on the cell count,
   which differs between mirrored and unmirrored levels — hence the reset in §14.)
5. Solid cells with site.y ≥ H ÷ 2 get every edge marked "outside level".
6. Abyss islands: drop island cells of type Path; append the rest to the solid list.

## 14. Ruin slots (stage 12)

1. Reset. Ruin count = `R(MinRuinCount, MaxRuinCount + 1)` when min ≥ 0 and max > 0,
   else `RuinCount`. If any current mission requires a ruin, count = max(count, 1) and
   the spawn probability is not rolled.
2. If count > 0, rebuild the distance field with an (empty) ruin list.
3. For each i in 0..count: unless missions force ruins, draw `Rf(0, 1)`; ≥
   `RuinSpawnProbability` skips this slot. Otherwise: ruin size 5000 × 5000; limits =
   (max(start.x, 2500), 5000, min(end.x, W − 2500) − max(start.x, 2500), H − 5000);
   position = §5.6 with d = (5000 + main path width) × 1.2, as close as possible, those
   limits; append; rebuild the distance field with the ruin list.

The ruins themselves are generated later (stage 14) at these positions.

## 15. Mirroring and the final cell sets (stage 13)

### 15.1 Final path cells

Every path cell (tunnel cells, holes) gets all edges' "outside level" cleared, type Path,
and is removed from the solid list. The grid is emptied.

### 15.2 Mirror (when requested)

For x' = W − x:

1. Every edge of every solid and path cell, once per edge: both points mirrored. Each of
   its sites, once per site: if (site.x mod 2000) ∈ [0, 1) (double remainder) add 1 first,
   then mirror. (The +1 keeps sites on a grid line in the same bucket as unmirrored.)
2. Abyss islands: rectangle x = W − old x1; each cell's site not yet mirrored: same rule.
3. Ruin slots, caves (area x = W − old x1, start and end points), all tunnel nodes,
   positions of interest (keeping their links) mirrored.
4. Every waypoint without a submarine is moved by trunc(2 × (W ÷ 2 − position.x)) along x
   (integer W ÷ 2; the move is truncated to int).
5. Floor points mirrored and the list reversed.
6. Start, end and both exits mirrored (x only). Distance field rebuilt with the ruins.

### 15.3 Grid

Every solid cell (now including island cells) is put into the main grid bucket of its
site (floor(site ÷ 2000) per axis, clamped into the grid; island sites below 0 land in
row 0). Path cells are **not** in the grid from now on.

## 16. Cave connections and destructible cave walls (stage 13, continued)

ratio = Lerp(0.2, 1.0, difficulty ÷ 100) (level data difficulty). For each cave (list
order, abyss caves included):

1. If the cave's area y0 > 0 (not an abyss cave): carve a passage (§16.1) from the cave's
   start point; then waypoints: previous = the first waypoint of the cave tunnel whose
   parent is not a cave. For each passage cell i: if i > 0 and cell i has an edge whose
   adjacent cell is cell i − 1, add a waypoint (spawn Path, cave link) at that edge's
   centre and connect previous → it with intermediate points (§21.3, interval 500);
   then a waypoint at cell i's centre, connected the same way. Finally connect the last one
   to the closest waypoint of that tunnel's parent (the main path) the same way.
2. For each cell of each of the cave's tunnels (repeats included): skip if it contains a
   position of interest (no draw); draw `Rf(0, 1)`; if < ratio × the cave's
   `DestructibleWallRatio`, create an ice chunk (§16.2) from the cell's edges at the cell's
   centre with health 50; if created, make its body **static** and append it to the extra
   walls.
3. `Check(VoronoiGen3)`.

### 16.1 Passage to the closest tunnel (`CreatePathToClosestTunnel`)

Input: a point q.

1. Closest path cell: over all non-cave tunnels' cells, the one whose site has the
   smallest squared double distance to q (first wins).
2. Candidates = solid-list cells whose type is neither Empty nor Removed (a snapshot).
3. Passage = [closest]. For each candidate: if any edge intersects the segment from the
   closest cell's centre to q: set it Removed, drop it from every grid bucket and from the
   solid list, append it to the passage; then for each edge of it whose adjacent cell
   exists and is not Solid and whose squared length < 500²: for each other edge e2 of the
   cell that shares an end point with it — tested as: its point 1 nearly equals e2's point 1,
   or its point 2 nearly equals e2's point 1, or its point 2 nearly equals e2's point 2
   (point 1 vs e2 point 2 is **not** tested) — the adjacent cell of e2, if any and not
   Removed, is set to Removed and dropped from the grid and the solid list (not added to the
   passage; this can also hit Path cells). Stop examining that candidate's edges.
4. Sort the passage by the squared float distance of each cell's centre to q ascending
   (stable sort is not guaranteed in the original; ties are practically impossible).

### 16.2 Ice chunk from a cell

Collect vertices from the cell's edges in order: the first edge adds point 1; later
edges add point 1 if no collected vertex nearly equals it, else point 2 if no vertex
nearly equals that (at most one per edge). Fewer than 3 → no chunk. Otherwise a
destructible wall (§24.2) from the vertices relative to the centre, gift-wrapped (§18.6),
health as given; body moved to the centre (sim units), cell translation = the centre, made
dynamic, fixed rotation, linear damping 0.5, gravity ignored, mass × 10.

## 17. Floating ice chunks (stage 15)

Only when `FloatingIceChunkCount` > 0. Candidates = positions of interest of type main or
side path whose x lies within [pathBorders x0 + w, pathBorders x1 − w] (inclusive), whose
|x − start.x| and |x − end.x| are ≥ 2·w, and that have no too-close cell (§10.4) within
0.7·w (w = main path width). For each chunk: stop if no candidates; p = candidate
`I(count)`; radius = `Rf(500, 1000)`; vertices = random chunk (§11.3) with 8 vertices,
radius r, variance 0.8·r; a dynamic ice chunk (§16.2 from these vertices at p, health from
mass); move amount (0, 0.7·w); move speed `Rf(100, 200)`; append to the extra walls; remove
the **first** candidate equal to p. Positions repeat (tunnels share cells), so that need not be
the picked entry, and the order of the rest decides the next pick (found against a real server's
moving wall positions, 2026-12-24). Then `Check(FloatingIce)`.

## 18. Wall geometry (stage 16)

### 18.1 Solid edges

For each solid cell and edge: solid = no adjacent cell, or the adjacent cell is not in the
solid list.

### 18.2 Rounding (`RoundCell`)

Only when `CellRoundingAmount` > 0.01 or `CellIrregularity` > 0.01. For each solid cell in
solid-list order, with min edge length = `CellSubdivisionLength`, rounding r =
`CellRoundingAmount`, irregularity g = `CellIrregularity`, min thickness =
`WallTextureExpandInwardsAmount`. Build a new edge list; for each edge in order:

1. Non-solid or outside-level edges are kept as they are (same object).
2. Otherwise: dir = normalize(p2 − p1). **Max extrusion** = ∞, but if the adjacent cell
   exists and is not Solid: look for the first edge (q1, q2) of that adjacent cell, other
   than this one, whose own adjacent cell is Solid and whose direction is roughly
   parallel (|dot of the unit directions| > 0.7); if found, max extrusion =
   max(0, min(|p1 − q1|, |p1 − q2|, |p2 − q1|) − 200). The original lists |p1 − q2| twice
   and never considers |p2 − q2| (quirk; reproduce).
3. normal = the edge normal relative to the cell; L = |p2 − p1|; n = max(ceil(L ÷ min
   edge length), 1) (double ceil of the float quotient). Points = [p1]; for k in 1..n − 1:
   1. c = 0.5 − |0.5 − k ÷ n|; c = sin(c × π) (single precision).
   2. **Draw** `Rf(−0.5, 0.5)` → v = g × draw (always drawn, even if the point is rejected
      below).
   3. e = L × (r × 0.25 × c + v × 0.25); e = min(e, max extrusion).
   4. base = p1 + (p2 − p1) × (k ÷ n); next = p1 + (p2 − p1) × ((k + 1) ÷ n).
   5. If e < 0 and min thickness > 0: for every other edge of the cell, with margin =
      min thickness × sign(e): if the segment base → base + normal × (e + margin)
      intersects that edge (§10.6 line intersection, segment form), e = min(e, |p1 −
      intersection|) − margin, then e = min(e, L ÷ 2).
   6. point = base + normal × e.
   7. Reject the point if, among the cells near it (depth 2), any other **Solid** cell
      contains it, or if, for any edge of such a cell, the segment from that edge's point 1
      to the centroid of (p1, p2, point) crosses none of the three segments p1–point,
      p2–point, p1–p2.
   8. Reject if the normal of (last point → point) or of (point → p2), relative to the
      cell, has a negative dot with the edge normal.
   9. Reject if the counter-clockwise order (§18.6) of (last, base) differs from (last,
      point), or that of (base, next) from (point, next), around the cell centre.
   10. Otherwise append the point.
4. Append p2; replace the edge by new edges between consecutive points, copying cells,
   solid, sites and all flags.

The cell's edge list becomes the new list. Edges shared with path cells keep the old
(unrounded) object on the path side.

### 18.3 Bodies and render triangles (`GeneratePolygons`)

**Batches**: a server build makes one batch of all solid cells. A client build (the game
the player runs, and Abyssal's game) makes a main batch of all solid cells and then, per
cave (list order), a batch of the solid cells adjacent to that cave's tunnel cells through
edges marked next to a cave (cell 1 and cell 2 of such edges, if Solid); a cell claimed by
a cave batch is removed from every earlier batch, so it belongs to the last cave that
claims it. Empty batches are dropped. The batch split changes the fixture order and the
body count, so Abyssal follows the client form in the game and the server form in a
dedicated server.

Per batch, one static body (sleeping not allowed, category Level) added to the world
without searching contacts. Cells are processed **from last to first**:

1. Vertices: walk the edges in order, skipping edges with squared length < 0.01; add point
   1, then point 2, each only if no collected vertex is within distance 1 (squared < 1).
2. Fewer than 3 vertices → the cell is removed from the batch list and gets no body.
3. Render triangles: the vertices sorted counter-clockwise around the cell centre
   (§18.6), then a fan (centre, vᵢ, vᵢ₊₁) for each i including the wrap-around.
4. Body vertices (display units, in edge order) are stored on the cell; the sim-unit copy
   is sorted counter-clockwise around the sim centre and fanned the same way.
5. Empty cells stop here. Otherwise each fan triangle whose area (|cross| ÷ 2 in sim
   units², float) ≥ 1 becomes a polygon fixture (density 5, category Level, collides with
   all, user data = the cell); the body's user data is overwritten with each processed cell
   (ends up as the last processed). The cell's body = this body.
6. After all cells the body's mass data is computed once. `physics.md` §3.6 and §4.3
   (polygon construction).

### 18.4 After bodies

For each solid cell and edge: a cell reference whose cell has no body and is not Empty is
cleared (this drops the references to path and removed cells, and to solid cells that got
no body); then the edge's points are swapped when the counter-clockwise comparison of
(point 1, point 2) around the cell centre returns −1. A shared edge is visited by both of
its cells and may be swapped twice.

### 18.5 Render meshes [client]

For each batch, §19. Then `Check(LevelBodies)`.

### 18.6 Ordering and hulls

- **Clockwise comparison** of a and b around c: equal points → 0; a.x − c.x ≥ 0 and
  b.x − c.x < 0 → 1; the reverse → −1; both x differences 0 → sign(a.y − b.y); else
  det = (a − c) × (b − c) (2D cross); det < 0 → 1, > 0 → −1; else sign(|a − c|² −
  |b − c|²). **Counter-clockwise** = the negation. For distinct points this is a total
  order, so any correct sort gives the original's result.
- **Gift wrap**: start at the leftmost point (smallest x, first wins); repeatedly choose
  the next point by scanning all points from index 0: candidate = point 0; for each later
  point not nearly equal to the current one, replace the candidate if the candidate equals
  the current point or the orientation (current, candidate, point) is "clockwise" (negated
  sign of the cross product = −1); stop when the chosen point is the start.

## 19. Render meshes [client]

How these meshes are drawn (grouping by texture pair, order relative to the extra walls,
materials, colours, textures at draw time, culling): `level-rendering.md` §7 (applied
2026-12-21).

### 19.1 Level wall batches

Per batch, with that batch's cave (if any), three vertex sets (z = 0.9 for all):

1. **Inner wall** (textured): edge strips (§19.2) with outward 0, inward
   `WallTextureExpandInwardsAmount`, outer colour `WallColor`, inner colour black, "do not
   expand through the cell"; texture coordinates = position ÷ `WallTextureSize`.
2. **Wall edge**: edge strips with `WallEdgeExpandOutwardsAmount`,
   `WallEdgeExpandInwardsAmount`, both colours `WallColor`.
3. **Solid fill**: the batch's render triangles in black.

Textures: the cave parameters' `Wall`/`WallEdge` sprites when the batch belongs to a cave
that defines them, else the level's `Wall`/`WallEdge`. Drawing is the level rendering
spec's job.

### 19.2 Edge strips (`GenerateWallEdgeVertices`)

Per cell: bounding box of all edges' point 1 → box centre; circumference = sum of edge
lengths. For each **solid** edge:

1. Left neighbour: the first other edge of the cell sharing (nearly) point 1; if that edge
   has an adjacent cell, prefer that cell's first other **solid** edge sharing point 1.
   Right neighbour likewise for point 2.
2. Inward thickness t1 = t2 = min(inward, edge length).
3. Left normal: if the left neighbour is not solid → the unit direction along it away from
   point 1, and t1 = min(t1, its length ÷ 2); if solid → −normalize(this edge's normal +
   its normal relative to its own cell (or this cell)), invalid → −this normal, and t1 =
   min(t1, its length, this cell's own left neighbour's length); no neighbour →
   normalize(cell centre − point 1) — the cell's own centre, not the bounding-box centre of
   step 0 (settled 2026-12-21, applied 2026-12-21). Then t1 = min(t1, |point 1 − cell
   centre|). Right side likewise with point 2.
4. An invalid (NaN) normal: remove the cell's **body** from the world (the whole batch
   body) and clear the cell's body reference; stop processing this cell's edges. This is a
   client-only change to physics (UNVERIFIED how often it happens, §30).
5. UV: u1, u2 = angle of (point − box centre) wrapped to [0, 2π); if u1 − u2 > π, u1 −=
   2π; repeat count = max(trunc(circumference ÷ 2 ÷ `WallEdgeTextureWidth`), 1); u ← u ÷
   2π × repeat; if (u2 − u1) × texture width < 0.1 × edge length, u2 = u1 + length ÷ 2 ÷
   texture width. "Texture width" is the level parameter set's `WallEdgeTextureWidth`
   (also for cave batches), never the edge texture's pixel width (settled 2026-12-21,
   applied 2026-12-21).
6. "Do not expand through": for every other edge whose normal does not point the same
   way (dot ≤ 0): unless it is the left (right) neighbour — the neighbour as finally chosen
   in step 1, which may belong to the adjacent cell; this cell's own neighbour edge is then
   **not** skipped and can clamp t to 0 at the shared point before step 7 raises it again
   (literal behaviour confirmed 2026-12-21, applied 2026-12-21) — clamp t1 (t2) to the
   distance to where the segment point → point + normal × t crosses it.
7. t1 = max(t1, min(100, inward)), t2 likewise.
8. Two triangles: (p1 − nL·out, p2 − nR·out, p1 + nL·t1) and (p1 + nL·t1, p2 − nR·out,
   p2 + nR·t2), outer vertices with the outer colour and v = 0, inner ones with the inner
   colour and v = 1; u = u1 at point 1 vertices, u2 at point 2 vertices.

### 19.3 Extra walls

Each extra wall with a body builds: wall triangles in its colour (z 0.9) with texture
coordinates position ÷ `WallTextureSize`; edge strips with the edge amounts, its colour,
z = 0.9, or for destructible walls a z drawn *unsynced* from [0.9, 1.0); textures = the
level's `Wall`/`WallEdge` sprites as stored with the mesh — at draw time destructible walls
use `DestructibleWall`/`DestructibleWallEdge` instead (`level-rendering.md` §7.4, applied
2026-12-21). Coordinates are relative to the wall's body (drawn with its transform).

## 20. Ice spires (stage 17)

Reset. For i in 0..`IceSpireCount`:

1. m = `Pick` among positions of interest of type main path (no draw if none: m is then
   the default (0, 0) position).
2. Over all solid cells (type Solid) and their solid edges not already used and not next
   to a cave: skip edges whose centre.y > H ÷ 2 while centre.x < 0.3·W or > 0.7·W; skip
   edges within 15 000 of the start or end position (squared float distance); skip edges
   with squared length > 1000² or < 100²; skip when dot(normalize(m) − edge centre, edge
   normal) < 0.5 — note: the **position vector of m** is normalized and the edge centre
   subtracted (quirk; reproduce); keep the edge whose centre has the smallest squared
   double distance to m.
3. None → no spire.
4. Mark the edge used. length = min(√(that squared distance), 15 000) × Lerp(0.3, 1.5,
   difficulty ÷ 100) (the level's difficulty, honouring a forced debug difficulty).
   e1 = p1 + normal × length × `Rf(0.8, 1.0)`; e2 = p2 + normal × length × `Rf(0.8,
   1.0)`; vertices = [p1, e1 + (e2 − e1) × `Rf(0.3, 0.45)`, e2 + (e1 − e2) × `Rf(0.3,
   0.45)`, p2] (draws in this order: e1, e2, then the two tip fractions).
5. Centre = mean of the four; a destructible wall (§24.2) from the vertices relative to
   the centre, health 100, gift-wrapped. **Client**: its base edge (the one between the
   original p1 and p2) is made non-solid and its mesh rebuilt. Body at the centre, static,
   fixed rotation, gravity ignored (mass × 10 has no effect on a static body); cell
   translation = centre; damage on touch 50 (cells marked damaging). Append to the extra
   walls.

Then `Check(IceSpires)`.

## 21. Waypoint connections, outposts, obstruction (stage 18)

### 21.1 Ruin waypoints

For each ruin: `level-ruins-wrecks.md` §2.3 (waypoints around the ruin area and its entrances).

### 21.2 Tunnels to parents

For each tunnel with a parent, except cave tunnels whose parent is the main path: for each
of its waypoints, find the parent's closest waypoint; if a ray between them (sim units)
against categories Level | Wall hits nothing (`repair-tool.md` §5.1), connect them with
intermediate points (§21.3) at interval 3000 × 0.8 = 2400 px (the autopilot's 30 sim-unit
node distance in display units × 0.8), the new points carrying the tunnel.

### 21.3 Connecting two waypoints with intermediate points

d = |b − a|; for s = interval while s < d − interval, step interval: a new waypoint (spawn
Path, no sub) at a + (b − a) ÷ d × s, linked to the previous one; finally link the last to
b. Returns the new points.

### 21.4 Outposts

`CreateOutposts` (outposts spec): **Reset** first; places the start and end outposts
(order depends on mirroring: the first processed is the start outpost unless mirrored), using
§4.4, `ForceOutpostPosition`, the main sub's docking ports, and a preferred position = the
current start position for the first processed outpost and the end position for the second
(with the end-hole adjustment). It adds outpost waypoints around the outpost and positions
of interest of type outpost for the outpost's non-path waypoints.
Full rules (placement, spawn search `FindSpawnPos`, waypoint ring, ids; no random draws):
`outpost-generation.md` §16.1, §16.5–§16.7.

### 21.5 Obstruction

For each tunnel and each consecutive pair of its waypoints: if a ray between them hits a
Wall-category body (rays starting inside a fixture count), mark the connection obstructed
both ways (`ai-pathfinding.md` §2.8). Then `Check(Outposts)`.

## 22. Barriers and the sea floor wall (stage 19)

- **Top barrier**: a static edge body from (0, 0) to (W, 0) in sim units, moved to
  (0, H); category Level. User data "topbarrier".
- **Sea floor wall**: an extra wall made of one cell per pair of consecutive floor points:
  the quad (pᵢ, pᵢ₊₁, pᵢ₊₁ + (0, −2000), pᵢ + (0, −2000)), type Solid, all four edges'
  cell 1 = the cell, only edge 0 (the top) solid; for i > 1 (not i > 0 — quirk) edge 3 of
  cell i and edge 1 of cell i − 1 point at each other as cell 2. One body for all cells
  (§18.3, single batch), category Level; meshes as §19.3. Appended to the extra walls.
- **Bottom barrier**: a static edge (0, 0)–(W, 0) moved to (0, `BottomPos`), category
  Level, user data "bottombarrier".

## 23. Finish (stages 20–23)

1. If mirrored, swap start ↔ end and start exit ↔ end exit.
2. If a start outpost exists: start = start exit = trunc(its world position); likewise
   the end outpost.
3. Wrecks (`level-ruins-wrecks.md` §3–§4; **Reset** first; candidates are main-path tunnel waypoints, shuffled
   on the synced stream, with level-wall ray tests) and the beacon station (`level-ruins-wrecks.md` §7;
   **Reset** first). Both add positions of interest of type wreck / beacon station.
4. `Check(TopAndBottom)`.
5. **Reset**; level objects (`level-objects.md`, amount `LevelObjectAmount`).
   `Check(PlaceLevelObjects)`.
6. Level resources (`level-resources.md` §3; it resets first). Every outpost sub is
   powered up (outposts spec; not in the tutorial on clients). `Check(GenerateItems)`.
7. Client: background creatures (amount `BackgroundCreatureAmount`; drawn from the
   client-only stream, not the synced one): `level-creatures.md` §12 (spawning §12.3).
8. Every solid cell's edges drop their site references (sites are no longer needed).
9. Map-entity "map loaded" initialisation for all entities without a submarine (e.g. ruin
   items).
10. Server: entity events created during generation are discarded (with a warning).
11. `Check(Finish)`; the generating flag is cleared.

## 24. Level walls at runtime

### 24.1 Extra walls (`LevelWall`)

An extra wall owns a list of cells and a body; static walls never update. Each update of
a non-static wall: every cell's translation = the body position (display); the first
update records the original position. If the move amount and move speed are both > 0:
state += speed ÷ |move amount| × dt, modulo 2π; target = original + move amount ×
sin(state); apply force (target − body position in sim units, length clamped to 1) ×
body mass. The move state is also settable (clamped to [0, 2π]) for network sync.
"Damage on touch" > 0 marks every cell as damaging (used by submarine collisions,
`physics.md` §6.3; the steering avoidance reads the flag, `sonar-level-content.md` LV-6).
A point is inside the wall when it is inside any of its cells.

### 24.2 Destructible walls

A destructible wall is an extra wall whose cells are marked destructible, with damage
(starts 0), max health (given, else clamp(body mass × 0.5, 50, 1000) using the static
body's mass at construction — this Farseer fork keeps the fixtures' mass on static
bodies, `F/Dynamics/Body.cs`), destroyed flag, fade-out duration and timer.

- **Damage** (amount, world position): clients show particles (below); on a client in
  multiplayer nothing else happens (the server is authoritative). Destroyed walls ignore
  damage. A non-zero amount sets "network update pending". Damage += amount; reaching max
  health creates fragments and destroys the wall. A character attack applies its
  `LevelWallDamage` and reports its `StructureDamage` as the result (attacks spec).
- **Set damage** (client, from the network): damage = value; reaching max health destroys
  with fragments (once).
- **Update**: as §24.1; with a fade-out duration > 0 the timer advances and the wall is
  destroyed once it exceeds the duration.
- **Destroy**: once; drop from the unsynced walls list; every cell becomes Removed and its
  "on destroyed" callbacks run once; the body leaves the world.
- **Fragments**: sound `icebreak` at the wall's world position [client] (generic sound tag,
  `world-audio.md` §2.1 / §4.1; vanilla `IceCreak1/2.ogg`, range 10 000). Triangles: per
  cell, per edge, (p1 + translation, p2 + translation, cell centre). Split: repeatedly find
  the longest triangle side (first max wins, sides v0v1, v1v2, v2v0); stop when it is <
  1000; else replace that triangle by (a, mid, c) and append (mid, b, c) (a→b the long
  side, c the third vertex); repeat while there are fewer than 32 triangles (checked after
  each split). Each triangle becomes a destructible wall (gift-wrapped, relative to its
  centroid) with damage = its max health, dynamic, rotation free, linear damping
  `Rf(0.2, 0.3)`, angular damping `Rf(0.1, 0.2)`, gravity scale 0.1, mass × 10,
  category None, colliding with Wall only, fade-out 20 s, velocity = (its sim centre −
  the wall's sim position + random vector of length 0.5) clamped to length 15, angular
  velocity `Rf(−0.5, 0.5)` — all of these draws **unsynced**; appended to the unsynced
  walls (decorative, never on the sonar). Client: per fragment 5 particles
  `iceexplosion` at a random point on a random side (`I(3)`, lerp `Rf(0, 1)`), velocity =
  random vector of length `Rf(50, 1000)` + fragment velocity × 100, size × `Rf(1, 5)`,
  colour multiplier × `Rf(0.7, 1)` (all unsynced).
- **Hit particles** [client], amount > 0: position = the hit point; direction = from the
  wall's position to it (normalized if long enough); if the point is not inside any cell,
  the first cell edge crossed by the segment hit point → cell centre gives the position and
  that edge's normal the direction. clamp(trunc(amount), 1, 10) times: `iceexplosionsmall`
  at position + random vector 5 with velocity dir × `Rf(30, 500)` + random vector 20, and
  `iceshards` at position + random vector 5 with velocity dir × `Rf(100, 500)` + random
  vector 100 (unsynced).
- Alpha [client]: 1 until the last second of a fade-out, then fades to 0.

### 24.3 Network (multiplayer spec owns the framing)

The level is a server-serializable entity. Event kinds (one byte): 0 = single destructible
wall, 1 = all moving walls.

- Single: u16 index of the wall in the extra walls list (65535 when absent); one byte
  damage = clamp(trunc(InverseLerp(0, max health, damage) × 255), 0, 255). The client
  sets damage = max health × byte ÷ 255 (when the index is valid and the wall
  destructible).
- All moving walls: for each non-static extra wall in list order: body x, y (float, sim)
  and move state as a 16-bit ranged float over [0, 2π]. The client sets the move state
  and, when the squared sim distance > 0.5 and the wall is not destroyed, teleports the
  body (ignoring contacts).
- The server sends a single event for each wall with an update pending (then clears it),
  and the all-walls event every 5 s if any extra wall is not static.
- Both are done (`net-client-simulation.md`, "The map" §2).

## 25. What other systems read from the level

Drawing of the level (ambient with depth, background, walls, barriers at the top and bottom,
flash, water scroll): `level-rendering.md` (applied 2026-12-21).

- **Size** W, H; `IsPositionWithinBounds` (0 ≤ x ≤ W and 0 ≤ y ≤ H); **above the level**
  = y > H.
- **Start/end positions and exits** (§23); exit distance 6000; "close to start/end" =
  squared distance from the point (truncated) to the segment start → start exit (end →
  end exit) < d².
- **Bottom**: `BottomPos`, `SeaFloorTopPos`, `BottomY(x)` (§6.2); the sea floor wall.
- **Abyss**: area, start, end; **in abyss** = end < y < start; abyss islands (rectangle +
  cells).
- **Depth**: real-world depth of y (metres) = (−(y − `Height` param) + 80 000) × 0.01
  outside campaigns, (−(y − `Height` param) + initial depth) × 0.01 in a campaign. Note:
  it uses the parameter set's `Height`, not the rounded level height H (they differ when
  `Height` is not a multiple of 2000; `sonar-level-content.md` LV-3 says so).
  Crush depth (§2.1).
- **Cells**: the grid (§10.4), all cells, cells near a point, closest cell, "position
  inside a wall" (= inside the closest cell), too-close cells; the extra walls and the
  unsynced walls; the top and bottom barrier bodies. The extra walls list (its index is
  the network id of a wall, §24.3) holds, in order: the destructible cave walls (§16),
  the floating ice chunks (§17), the ice spires (§20), the sea floor wall (§22); nothing
  else adds to it.
- **Tunnels** (type, nodes, width, parent, cells, waypoints), **caves** (area, start, end,
  tunnels, parameters, abyss flag, missions shown on sonar), **positions of interest**
  (point, type, sub/ruin/cave link, valid flag; types main path, side path, cave, ruin,
  wreck, beacon station, abyss, abyss cave, outpost — "enclosed" = cave, abyss cave,
  ruin, outpost, beacon station, wreck; "indoors" = outpost, beacon station, ruin, wreck).
- **Mirrored** flag, generation parameters, difficulty (forced debug value or the level
  data's), level type, end biome, biome.
- **Noise**: level generation itself uses no noise; only the level object stage does
  (`perlin-noise.md` §4).
- Constants: grid cell 2000; max entity depth −1 000 000 (world y; entities are disabled below it, `physics.md` §6.8.4);
  shaft height 1000; outside-bounds current margins 30 000 / 150 000 / hard limit 200 000
  (the last two measured beyond the first, i.e. 180 000 and 230 000 px from the level's
  side edge; `physics.md` §6.8.2); default real-world crush depth 3500 m.

## 26. Entities created by generation (id order)

Every entity created without an explicit id takes the first free id counting up from 1
(level-generated entities have no submarine; `submarine-format.md` §4). Creation order is
therefore compatibility-critical:

1. the level itself (created before the previous level is removed);
2. the level object manager;
3. tunnel waypoints (§12.3, per tunnel in order, cell and edge waypoints interleaved as
   created);
4. enemy spawn points (§12.4);
5. cave passage waypoints (§16);
6. ruins and their entities (`level-ruins-wrecks.md` §2);
7. ruin waypoints (§21.1), tunnel-to-parent intermediate points (§21.2);
8. outposts and outpost waypoints (outposts spec);
9. wrecks, beacon station (`level-ruins-wrecks.md` §9);
10. level resources (items; `level-resources.md`). Level objects are **not** entities (only
    the level object manager of item 2 is, `level-objects.md`).

Level walls, cells and bodies are not entities.

## 27. Exact vs free

- **Exactly**: every draw, its order and its formula; every reseed; integer vs float vs
  double arithmetic and the truncations; the Voronoi solver's output order and float
  rounding; list orders; all quirks marked in this spec; entity creation order; batch
  form (client/server) of the wall bodies.
- **May differ**: how buckets and lists are stored, as long as orders match; the solver's
  validity check (§10.5) beyond logging; unsynced visual draws (z of destructible meshes,
  fragments, particles); log texts.
- **Must not**: replace the Voronoi solver with another implementation; "fix" the quirks
  (max extrusion set, spire facing test, sea floor cell links, island try limit, abyss
  position offset, border point scan); sort prefab collections differently from numeric id
  where the original sorts.

## 28. Left for later specs

- **Background creatures** (client-only visuals; stage 23) — specced in
  `level-creatures.md` §12: content, commonness, spawning from the client-only stream
  (§12.3), update (§12.5) and drawing (§12.6).

- **Level objects and triggers** — specced in `level-objects.md`: placement
  (`LevelObjectManager`, prefabs, spawn positions on edges, clustering noise, nest
  objects), triggers and currents, object grid, sonar flags — stage 21 and
  `sonar-level-content.md` LV-7–LV-9. The noise it uses is `perlin-noise.md`.
- **Ruins on the level side** — specced in `level-ruins-wrecks.md` §2: parameter pick,
  location type, cell removal around the ruin and the passage (§16.1 here), ruin
  waypoints and entrance waypoints. The ruin generator itself (module layout) is its own
  later spec.
- **Outposts** (`outposts.md` / outpost generation spec): which outpost, generation,
  placement (`FindSpawnPos`), outpost waypoints, teams, names, power-up.
- **Wrecks, Thalamus, corpses and beacon stations** — specced in
  `level-ruins-wrecks.md` §3–§7: `SpawnSubOnPath` placement, wreck selection, flooding,
  wreck AI creation draws, corpses, beacon creation and preparation.
- **Level rendering** — specced in `level-rendering.md` (2026-12-21): background, wall
  materials, water particles, flashes, ambient light, destructible wall sprites, barriers.
- **Background creatures**, **creatures and events** (monster spawns use positions of
  interest; events spec), **missions** (`AdjustLevelData`, resources for missions).
- **Campaign map** (location seeds, connection length, biome, difficulty), **save
  format** (level data XML round trip), **multiplayer** (event framing, check value
  message).

## 29. Test plan

### 29.1 Hand-written fixtures (unit tests)

- Parameter parsing: a minimal `LevelGenerationParameters` XML written by us with one
  biome and two parameter sets; check defaults, clamps and the attribute-order dependence
  (`voronoisiteinterval` before and after `minwidth`).
- Parameter choice (§2.3): fixtures with transition / pvp / end-biome sets; expected picks
  computed from the MT vectors of `random.md` §9.1.
- Level data from connection/location/random (§2.1) with fixed seeds: sizes, initial
  depth, hunting grounds and beacon flags from known `MTRandom` outputs.
- Formulas: §4 positions and path borders for given params and sub sizes; §6.1 floor
  points with a scripted RNG; §6.2 `BottomY` incl. the integer interval; §7 abyss cases
  (height < 0, > 30 000 with and without the crush-depth shift, < 10 000 after it).
- Path nodes (§5.1) with a scripted RNG: first-node direction, the "first two nodes
  unclamped" rule, the crossing avoidance.
- Jagged line, random chunk, gift wrap, counter-clockwise sort, segment/line/rectangle
  tests including the edge cases (collinear, touching).
- Voronoi solver (§10.1) on hand-made site sets: empty list → error (no panic), one site →
  no edges; the event-queue tie rule (an event equal in priority y and x goes before the
  existing ones); the int.MinValue bucket rule for NaN, ±infinity and out-of-range values;
  all sites on one row or one column; a site set whose clipped edges collapse to points on
  the border (emitted, then skipped by §10.2); two inputs with equal coordinates staying
  distinct sites; the area variant shifting each distinct site back once and leaving the
  caller's sites unchanged.
- `GraphEdgesToCells` border handling on hand-made graph edges: corner cells, the
  "skip rest of edge" and "overwrite p2" cases; zero-length edges skipped.
- `GeneratePath` on a small hand-made cell graph (scores, short-edge penalty, revisits).
- `RoundCell` on a square cell with a scripted RNG (draw count = interior points; rejected
  points still consume draws).
- Fragments split (§24.2): triangle counts and the 32 cap.
- Network event encoding (§24.3).

### 29.2 Seed parity (needs the install)

1. **Voronoi parity** (no game state needed): the probe (below) calls the shipped
   solver with fixed site sets (regular grid — many cocircular events with equal priority
   and x, which exercises the tie rule —, jittered grid, collinear on a row and on a column,
   nearly collinear with a far event (§30 item 8), near-duplicate and exact duplicate,
   sites whose edges collapse on the border, 2-site and 3-site cases, an area-variant case)
   and stores the graph edges (points as
   float bit patterns, site indices) as JSON fixtures written by our tool. Abyssal's solver
   must match edge for edge, in order.
2. **Stage oracle**: for a list of (seed, parameter set, size, mirror, with/without main
   sub) the probe generates the level headless and records the 19 equality check values,
   the site list, tunnel nodes, floor points, cave rectangles, positions of interest,
   solid cell count, per-cell vertex hashes and the waypoint list (position, links). The
   first diverging check value localises the stage.
3. **Seed sets**: vanilla parameter sets of each biome (`coldcavernsbasic`,
   `ridgeadvanced`, `plateaugarden`, `greatseavertical`, `wastesabyss`,
   `endlocationbasic`, an outpost set), seeds `"a"`, `"0"`, `"testseed"`, `"1537834231"`,
   a 12-character random seed, empty-seed `CreateRandom` with a fixed outer seed.
4. **Mirror** pairs: the same seed mirrored and not: wrecks/outposts/spires positions
   must correspond as the resets intend; check values may differ only from the stages the
   original lets differ.

**Getting vectors without running the game**: `random.md` §9.4 plans a .NET 8 probe that
loads the shipped assemblies by reflection. For the Voronoi solver this is a pure call
(construct the solver, call the graph method with arrays). For full generation the probe
would host the dedicated server assembly headless: load content packages, create the
physics world, set a level data and call the generation entry point, then read the check
values (they are a public read-only map on the level). Feasibility (static
initialisation, Steam, content loading without the game loop) is UNVERIFIED (§30). No
game data is stored: fixtures hold only numbers produced by our tool.

### 29.3 In-game checks

- Generate the same seed in the original (single player, mission mode with a fixed seed
  via the server lobby, or the level editor) and in Abyssal; compare screenshots of the
  level overview and the sonar.
- Multiplayer: an original client joining an Abyssal server must not report a level
  desync (the check values are compared on join).

## 30. UNVERIFIED

1. Whether the shipped 1.15.40.0 build matches reference commit 0ff1b79 in `Level.cs`,
   `CaveGenerator.cs`, `Voronoi.cs`, `LevelData.cs`, `LevelGenerationParams.cs`. Check:
   compare method IL (probe) or the check values against the probe.
2. (Settled.) Exactly duplicated sites are ordered by the .NET 8 `List.Sort` introsort
   (§10.1 Preparation), which is deterministic and reproduced by Abyssal; they cannot occur
   in level site sets at all (island cave sites are integers at least 101 apart). The
   duplicate case of §29.2.1 stays as a regression check.
3. How often the client's invalid-normal branch (§19.2 step 4) removes a batch body in
   vanilla levels. Check: probe on the client assembly over many seeds, count removals.
4. `sinf` vs correctly rounded single sine in rounding (§18.2 step 3.1) and double cos/sin
   in chunks (§11.3): last-bit differences could flip a rejection test. Check: run the
   oracle seeds; if a mismatch appears, compare with .NET's `MathF.Sin` results.
5. Whether `PickBody` rays during §21.2 and §21.5 ever hit something other than level
   cells, extra walls and outposts (e.g. ruins). Check: probe logging hits.
6. Probe feasibility for full headless generation (§29.2).
7. Whether a client that joins with a different numeric id order of mod prefabs fails the
   check values — expected yes (the `LevelGenParams` value is the numeric id). Check:
   multiplayer test with mods.
8. **Bucket index conversion** (§10.1): that the shipped .NET 8.0.0 win-x64 JIT converts the
   two bucket formulas with the truncating instruction (NaN and out-of-range values →
   int.MinValue → bucket 0), and which runtime and architecture the Linux and macOS builds
   of 1.15.40.0 ship (if one of them runs on ARM64 or on .NET 9+, its conversion saturates
   and the original's own platforms can disagree on far events). Checks: (a) build a site
   set with ordinary events spread over the middle buckets (sites over a y range of about
   100) plus a nearly collinear triple at the bottom, e.g. (0, 0), (100, −1e−7), (200, 0),
   whose event priority (about 10¹¹) scales past 2³¹ − 1 while those events are queued;
   first confirm with Abyssal's solver that the int.MinValue rule and a saturating rule
   give different edge lists for it (otherwise adjust the set), then have the probe call
   the shipped solver on it: its output must equal the int.MinValue variant;
   (b) read the runtime pack and `tfm` in `Barotrauma.deps.json` /
   `Barotrauma.runtimeconfig.json` of the Linux and macOS depots, and whether the macOS
   build has an arm64 slice.

## 31. Decisions for the user

1. **The Voronoi solver's source.** `S/ProcGen/Voronoi.cs` and `VoronoiElements.cs` are a
   third-party Fortune sweep-line implementation (AT&T/Fortune permissive notice, plus
   O'Sullivan, Pan, Joukhadar notices and a BSD-2 notice by James Humphreys on the
   element types) living inside the game source, not under `Libraries/`, with the game's
   own additions (cells, graph edges with game flags, area wrappers). Seed parity requires
   the identical algorithm and output order. Options:
   - (a, recommended) implement it from the **public upstream** code under its permissive
     licence (Fortune's original C `sweep2` and the O'Sullivan C++ / Pan Java versions),
     with attribution in `THIRD_PARTY_NOTICES.md`, and add the game's behaviour from §10
     of this spec; verify against the probe (§29.2.1);
   - (b) treat the two files' third-party parts as portable under AGENTS.md §2.2 like an
     MIT/BSD library (the Fortune notice is not one of the named licences, so this needs
     your decision), excluding the game's own additions;
   - (c) clean-room from §10 only (highest risk of an ordering mismatch).

   **Decided by the user 2026-12-21: (b).** The third-party parts of the two files are ported
   closely under their permissive notices (Fortune/AT&T, O'Sullivan, Pan, Joukhadar; BSD-2
   James Humphreys), every notice kept verbatim in the ported files and listed in
   `THIRD_PARTY_NOTICES.md`, the licences recorded in the ledger. Because the reference
   repository has no per-file history, the third-party parts are identified by comparing
   the two files with the public upstream versions (the Joukhadar C# port and its
   ancestors); everything not in upstream counts as the game's own code and is **not**
   ported: its behaviour is specified in §10 in our own words and implemented from the
   spec like any other game code.
2. **Probe scope.** Running the shipped dedicated-server assembly headless in a developer
   probe to obtain level vectors (§29.2) goes beyond the `random.md` §9.4 reflection calls.
   It is a test tool, never part of Abyssal's runtime; confirm it is acceptable.

## 32. Ledger notes (applied 2026-12-21)

- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Level.cs` — studying; append:
  "Generation pipeline, stage order, reseeds and check values, positions, tunnels,
  distance field, sea floor, abyss area/islands/positions, caves, Voronoi sites, carving,
  waypoints, holes, ruin slots, mirroring, cave passages, ice chunks/spires, barriers,
  finish, runtime queries, network events; outposts/wrecks/beacon/ruins as slots only.
  (spec: docs/specs/level-generation.md)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelData.cs` — studying:
  "Constructors (connection, location, random, XML), crush depth. (spec:
  docs/specs/level-generation.md §2.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelGenerationParams.cs` —
  studying: "Attributes, defaults, order-dependent clamps, GetRandom. (spec:
  docs/specs/level-generation.md §2.2–§2.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Biome.cs` — studying: "Fields used
  by generation. (spec: docs/specs/level-generation.md §2.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/CaveGenerationParams.cs` —
  studying: "Attributes, commonness overrides incl. abyss key, pick. (spec:
  docs/specs/level-generation.md §2.5)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/CaveGenerator.cs` — studying:
  "GraphEdgesToCells, GeneratePath, RoundCell, GeneratePolygons, CreateRandomChunk. (spec:
  docs/specs/level-generation.md §10.2, §12.1, §18, §11.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/CaveGenerator.cs` — studying:
  "Wall edge strips, wall vertices, texture coordinates. (spec:
  docs/specs/level-generation.md §19)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelWall.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/LevelWall.cs` — studying: "Extra
  walls, sea floor quads, moving walls, meshes. (spec: docs/specs/level-generation.md §22,
  §24.1, §19.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/DestructibleLevelWall.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/DestructibleLevelWall.cs` —
  studying: "Health, damage, destroy, fragments, icebreak sound, particles. (spec:
  docs/specs/level-generation.md §24.2)"
- `Barotrauma/BarotraumaServer/ServerSource/Levels/Level.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/Level.cs` — studying: "Level wall
  network events (server write, client read). (spec: docs/specs/level-generation.md
  §24.3)"
- `Barotrauma/BarotraumaShared/SharedSource/ProcGen/Voronoi.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/ProcGen/VoronoiElements.cs` — studying;
  licence: third-party Fortune/AT&T permissive notice (+ BSD-2 Humphreys notice in
  `VoronoiElements.cs`) with game additions. Third-party solver part ported under §31 item
  1 (b) to `crates/abyssal-core/src/voronoi/` (implemented); game additions (float points,
  area variant, cells, edge flags) still to implement from the spec. "(spec:
  docs/specs/level-generation.md §10)"
- `Barotrauma/BarotraumaShared/SharedSource/ContentManagement/ContentFile/LevelGenerationParametersFile.cs`,
  `.../CaveGenerationParametersFile.cs` — studying: "File structure (biomes, sets,
  override, clear; Cave/CaveGenerationParameters). (spec: docs/specs/level-generation.md
  §2.2, §2.5)"
- `Libraries/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` — append: "Round,
  segment/line/rectangle intersections, TriangulateConvexHull, GiftWrap, GenerateJaggedLine,
  CompareCW/CCW, LineSegmentToPointDistanceSquared. (spec: docs/specs/level-generation.md
  §5.4, §8.3, §10.6, §18.6)"
- `docs/specs/sonar-level-content.md` LV-3 (finding for that spec): the real-world depth
  uses the parameter set's `Height`, not the rounded level height. (Applied 2026-12-21 to
  LV-3 and `engine-steering.md` §10.)

## 33. Implementation status (Abyssal)

Code: `crates/abyssal-world/src/level/` (2026-12-21), written from this spec only.
`generate_geometry` runs stages 1–13 of §3.2 and stops after `Check(VoronoiGen3)`;
`build_level` (`round.rs`) runs the whole pipeline (stages 1–23) and is the API of the round
flow (ADR 0021): `build_level(&RoundContent, &RoundRequest, &mut World, &mut SyncedStreams) ->
BuiltLevel` (level with geometry, body descriptions, meshes, waypoints with entity ids,
positions of interest, start/end; the start/end outposts; the main sub placed per
`outpost-generation.md` §16.2). The round creates the level bodies in its physics world with
`abyssal_sim::PhysicsScene::add_level_body` (`abyssal-sim/src/level_bodies.rs`) in
`Level::bodies` order; runtime walls are `level::runtime::LevelWalls`.

§16.2, §17 (corrected 2026-12-22): every edge of an extra wall is solid and belongs to its cell, as
the original's wall constructor sets it. Before, floating ice and cave chunks had no edge strips
and gave no sonar echo. §24.2 hits and fragments reach the client as `LevelWallEvent`s.

Implemented: §2.1 level data (connection, location and `CreateRandom` constructors, crush
depth; the campaign map uses the same constructor fields and parameter choice; the XML form is
read and written by `map::save`, `map::LevelData::to_generation_data` resolves it per item 4),
§2.2 parameter sets with defaults, document-order clamps and numeric ids (`LevelGenContent`,
incl. `<Override>`, `<Clear>`, `<Biomes>`; shared with the campaign map), §2.3 `GetRandom`
(one implementation for both, generic over the stream), §2.4 biome fields (incl. the map's
zones and end-location count), §2.5 cave parameters and the cave pick, §3.2 every stage, reset
and check value, §4–§16 as before, stage 14 (ruins, `level-ruins-wrecks.md` §2.1, with the
outpost generator of `abyssal-sim`), §17, §18 (solid edges, rounding, client/server batches,
`GeneratePolygons` for batches and extra walls, §18.4), §19 (batch and extra wall meshes,
client only), §20, §21 (ruin waypoints, tunnels to parents, outposts per
`outpost-generation.md` §3.1–§3.3/§16.1/§16.6, obstruction; rays with the game's `PickBody`
rules on a physics world of the placed subs and level bodies, `rays.rs`), §22 (barriers, sea
floor wall with the link quirk, the `GetCells` sea floor rule), §23 steps 1–2, 4–5 (level
objects, `level-objects.md` §4.2–§4.7), 8, 11, §24 (moving walls, damage, destroy, fragments
with the split rule, hit points, the §24.3 values: wall index and damage byte, 16-bit move
state, the 5 s timer; framing is the network layer's), §25 queries incl. "inside a wall" and
the real-world depth, §26 entity ids (assigned in creation order before every other entity
creation or removal; removed ring waypoints free theirs).

**In rounds** (2026-12-21): `abyssal-world/src/round/level.rs` builds the level on the round's
staging world (campaign rounds and the test mode's `play --level`), then installs it into the
simulation: every enabled body of `Level::bodies` through `PhysicsScene::add_level_body`, in
order interleaved with the generated submarines' bodies as the original creates them (see
"Body creation order" below), `LevelInfo` (W, H, the
parameter `Height`, `BottomPos`, the campaign's initial depth; real-world depth §25), and the
§24 runtime walls as the simulation's level-stage hook (`RuntimeWalls`, its own copy of the
level whose cell translations follow the bodies). The client draws the §19 meshes
(`abyssal-render/src/level/`, `abyssal/src/view/level.rs`): their order,
textures and blending are those of `level-rendering.md` §7 (status there, §20). Destructible
walls' mesh vertices are white, the others have the parameter set's `WallColor`.

Since 2026-12-22 stage 20 places wrecks and the beacon station (`level-ruins-wrecks.md` §17) and
stage 22 the level resources (`level-resources.md`, status). Compared over all 36 vanilla
parameter sets (two seeds each) with the version before, the check values up to `Outposts` and
`PlaceLevelObjects` are the same; `TopAndBottom` differs exactly where a beacon station is wanted
(level data, or `ForceBeaconStation` in `endlocationbasic`), `GenerateItems` and `Finish`
everywhere. No value has been compared with the original game yet.

Not yet: background creatures, map-loaded init, teams of outposts (§16.4).

Tests: unit tests in the module (§29.1 items for parameters, choice, level data, §4, §6.1,
§6.2, §7, path nodes, jagged line, random chunk, gift wrap, CCW order, segment / line /
rectangle tests, `GraphEdgesToCells` border cases, the area variant, `GeneratePath`,
`RoundCell` draw count, fragments split, the §24.3 value encoding, the sea floor wall links
and the `GetCells` rule), fixture pipeline tests that derive every check value from the MT
stream and the traced draw counts of each stage (stages 1–13 and 14–23 incl. a level object
placement), determinism, mirroring and invariants, batch/mesh consistency. Install tests:
`tests/level_install.rs` (stages 1–13, every vanilla set), `tests/level_round_install.rs`
(the whole pipeline with Humpback over every vanilla parameter set, three seeds, mirrored
and not: no errors, every check value drawn, bodies and meshes, objects placed, entity ids
unique, tunnels connected, outposts reachable from the main path, main path passable for
the sub, determinism). Debug output: `cargo run --release -p abyssal-world --example
level_dump -- --seed S --params ID [--sub Humpback] [--geometry-only] --out level.svg`
(walls, extra walls, tunnels, waypoints with obstructed links, ruins, outposts, start/end).
Seed parity with the original (§29.2) is UNVERIFIED: no probe vectors exist.

**Body creation order (2026-12-21)**: generation records for every submarine it loads
(ruins at stage 14, outposts at stage 18) the number of level bodies that existed then
(`Level::submarine_body_slots`); `abyssal_sim::level_bodies::body_order` turns that into the
creation order (subs loaded before the level, then level bodies with the generated subs
between them) and `Simulation::with_level` (via `round::level::build_simulation`) builds the
physics world in that order: main sub → stage-13 destructible cave walls → ruins → floating
ice → wall batches → spires → outposts → top barrier, sea floor wall, bottom barrier. Tests:
`body_order_interleaves_generated_submarines`, `level_bodies_are_created_in_the_original_order`
(abyssal-sim), install test `body_creation_order_interleaves_outposts`. The older
`round::level::install` (level bodies after every sub body) remains for tools only.

Points the spec leaves open at the float level (implementation choice, UNVERIFIED; check
with the stage oracle of §29.2): the jagged-line midpoint is `(a + b) × 0.5` (§8.3); the
axis-aligned crossing is `a1 + (line − a1) × slope`, slope = Δother ÷ Δaxis (§10.6); the
mean of a vertex list is the float sum times the reciprocal of the count (§10.3); an edge
centre is `(p1 + p2) × 0.5`; "within d" in §10.4 is a strict `<`; the `[Serialize]` type of
each §2.2/§2.5 attribute (int, float, point, vector) is inferred from its use; a waypoint
"at a position" (§16, §21.3) has the 6 × 6 rectangle (trunc x − 3, trunc y + 3), and the
intermediate points of §16 carry no cave link; §18.2's interior point fraction is
`k as f32 / n as f32` and the triangle centroid of step 7 is `(p1 + p2 + point) × (1/3)`;
§19.2 "no neighbour" uses the cell's (untranslated) centre and "texture width" is
`WallEdgeTextureWidth`; the destructible z of §19.3 uses a local generator (unsynced, free
per §27); fragment centroids and their random vector of length 0.5 are drawn as an angle.

Spec questions raised by the implementation (for the spec author; implemented as stated):

1. §2.3 step 9 says all-zero weights give "none"; `random.md` §3.5 says r = 0 ≤ 0 returns
   the first object. Implemented as `random.md`.
2. §5.3 "candidate `I(count)`": read as the candidate count (the side tunnel count could
   index past the list).
3. §7 step 3: "Then if start − end < 10 000, start = 0" inside the > 30 000 branch can never
   fire (the shift is at most half the height). Implemented inside the branch as written;
   if it belongs after the whole chain it fires for `SeaFloorDepth` in (−16 000, −6 000].
4. §13 steps 1–2 with `NoLevelGeometry` (vanilla `endlocationoutpost`, which also has
   `BottomHoleProbability` 1): implemented as "all §10.2 cells Removed, empty solid list,
   so no hole draws and no holes"; the other order would turn many cells into holes.
5. §16.1 step 3: "Stop examining that candidate's edges" read as ending the intersection
   scan after the first hit, while the short-edge neighbour removal visits all edges; the
   candidate snapshot is not re-filtered.
6. §11.1 step 3.1: an island accepted on the 20th try is not created (the loop stops).
7. §2.2: the 1.15.40.0 install has 36 parameter sets (6 biome files and `Biomes.xml`), not
   40.
8. §19.2 step 3: "no neighbour → normalize(centre − point 1)" does not say which centre (the
   bounding box centre of step 0 or the cell centre used two lines later); step 5's
   "texture width" may be the `WallEdgeTextureWidth` parameter or the edge sprite's texture.
   Implemented with the cell centre and the parameter (client meshes only). **Answered
   2026-12-21** (`level-rendering.md` §7.6, §19.2 here): both are right.
9. §19.2 step 6 skips "the left (right) neighbour" — when the neighbour was taken from the
   adjacent cell, this cell's own neighbour edge is not skipped and clamps t to 0 at the
   shared point (then raised to min(100, inward) by step 7). Implemented literally; confirm.
   **Answered 2026-12-21**: literal is right (§19.2 step 6).
10. §18.3: the original overwrites the batch body's user data with each cell; Abyssal tags
    batch bodies `LEVEL_CELL_TAG | last processed cell` and extra wall bodies with their wall
    index (`abyssal-sim/src/level_bodies.rs`), which only changes what the user data holds.
11. Not a spec issue, a test note: with unknown start/end locations, §3.2 step 4 of
    `outpost-generation.md` draws the outpost parameters from every set, so a connection
    level can get `endoutpostentrance` (a 27 000 × 34 000 px end-level structure) as its start
    outpost and an outpost level a unique outpost (`tormsdale`, 156 000 px wide borders for
    seed `1537834231`, which looks too large and should be checked in `abyssal-sim`'s outpost
    generator). `level_round_install` therefore passes plain `outpost` locations.



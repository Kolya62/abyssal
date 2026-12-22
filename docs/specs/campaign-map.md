# Campaign map (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79, .NET 8 runtime in
globalization-invariant mode (the install's `Barotrauma.runtimeconfig.json`). Describes the
campaign map: generating it from the map seed (locations, connections, biomes, biome gates,
location types, names, factions), the level data the map hands to level generation, the start
of a campaign, how the map changes over the campaign (discovery, visits, location type
changes, stores, round ends, the end of the campaign) and the `<map>` element of the campaign
save. Written in our own words; no code copied. Constants and formulas are reproduced because
behaviour depends on them.

"Derived" = follows from reading the reference source. "Observed" = checked against the
single-player save on this machine (`~/.local/share/Daedalic Entertainment GmbH/Barotrauma/`,
written by 1.13.4.0, seed `bGkV2dbh`, read only, inflated in the scratchpad; nothing copied
into the repository), see §15.3.

Related specs: `random.md` (generators, `SH` = the string hash of §4.1 there, streams, weighted
selection, shuffles), `campaign-setup.md` (map seed, campaign settings), `level-generation.md`
(level layout from a `LevelData`; written in parallel), `xml-reading.md` (attribute parsing,
prefab numeric ids §4.8), `content-packages.md` (prefab overrides), `texts.md` (lookup),
`save-list.md` (the `.save` container), `level-resources.md` §2.5 (biome difficulty),
`tab-menu.md` (factions and reputation display), `initial-supplies.md` §4 (start outpost seed).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Map/Map/Map.cs` (generation, start, selection, world steps, discovery and visits, save
  and load)
- `C/Map/Map/Map.cs` (client part: connection crack lines drawn from the synced stream,
  map editor regenerate button, notifications; map screen drawing)
- `S/Map/Map/Location.cs` (location record, creation, names, type change, factions, stores,
  population, taken items, killed characters, missions list, save and load)
- `S/Map/Map/LocationType.cs` (location type prefab: area settings, names, gates, factions,
  stores, hireables, random choice)
- `S/Map/Map/LocationTypeChange.cs` (type change rules, probabilities, modifiers)
- `S/Map/Map/LocationConnection.cs` (connection record, length, centre)
- `S/Map/Map/MapGenerationParams.cs` (map parameters)
- `S/Map/Map/MapLocationTypeGenerator.cs` (counted, positioned and forced location types)
- `S/Map/Map/Radiation.cs`, `S/Map/Map/RadiationParams.cs`, `C/Map/Map/Radiation.cs`
- `S/Map/Levels/LevelData.cs` (level data from a location, a connection or XML; save)
- `S/Map/Levels/LevelGenerationParams.cs` (choice of level generation parameters only)
- `S/Map/Levels/Biome.cs`
- `S/Map/Outposts/OutpostGenerationParams.cs` (end-location index, location types, stores)
- `S/GameSession/GameModes/CampaignMode.cs` (factions, random faction, transitions, world
  steps per round, round end bookkeeping, end of campaign)
- `S/GameSession/GameModes/CampaignSettings.cs` (level difficulty multiplier)
- `S/GameSession/GameModes/MultiPlayerCampaign.cs`, `V/GameSession/GameModes/MultiPlayerCampaign.cs`
  (who generates the map in multiplayer)
- `C/GameSession/GameModes/SinglePlayerCampaign.cs` (new campaign, load, first level, level
  transitions)
- `S/GameSession/GameSession.cs` (start and end location of a round, store recreation at
  round end)
- `S/GameSession/Data/Factions.cs` (faction prefab, reputation recovery per world step)
- `S/GameSession/HireManager.cs` (hireable characters)
- `S/Events/Missions/AutomaticMission.cs`, `S/Events/Missions/Mission.cs` (only where the map
  calls them)
- `S/Prefabs/PrefabCollection.cs` (ordered enumeration), `S/Extensions/IEnumerableExtensions.cs`
- `L/Utils/Identifier.cs` (identifier comparison), `L/Utils/MathUtils.cs` (jagged line,
  inverse lerp, rounding), `Libraries/XNATypes/MathHelper.cs` (lerp, clamp; MIT)
- `S/ProcGen/Voronoi.cs`, `S/ProcGen/VoronoiElements.cs` (only the interface the map uses;
  the algorithm belongs to `level-generation.md`)
- `S/Serialization/XMLExtensions.cs`, `S/Serialization/SerializableProperty/SerializableProperty.cs`
  (value formats in the save)
- `S/Text/TextManager.cs` (name lookups)
- Install: `Content/Map/MapGenerationParameters.xml`, `Content/Map/locationTypes.xml`,
  `Content/Map/factions.xml`, `Content/Map/Biomes/Biomes.xml` and the biome files,
  `Content/Map/Outposts/OutpostGenerationParameters.xml`, `Data/campaignsettings.xml`,
  `Content/Texts/*/*.xml`; Home & Harbor: `DLC/Home & Harbor/filelist.xml`,
  `…/Content/Map/locationTypes.xml`, `…/Content/factions.xml`,
  `…/Content/Map/Outposts/OutpostGenerationParameters.xml`

## 1. Overview and vocabulary

The map is a graph on a rectangle `Width × Height` (map units). Nodes are **locations**,
edges are **connections**. The x axis is progress: difficulty grows to the right, the map is
cut into `DifficultyZones` vertical **zones**, each zone has a **biome**, and the right end is
the **end biome** with the **end locations**. Each location owns a `LevelData` of type
`Outpost` (its own level, used when the location has an outpost); each connection owns a
`LevelData` of type `LocationConnection` (the level travelled between its two locations).
Connections between zones are restricted to a few **gates**: the left location of a gate is
a **biome gate location**, the gate connection starts **locked**.

Terms used below:

| Term | Meaning |
|---|---|
| synced stream | the server-and-client Mersenne-Twister stream of `random.md` §3.1 |
| unsynced stream | the process-wide non-reproducible stream (`random.md` §3.1) |
| `SH(s)` | `random.md` §4.1 string hash |
| reseed(s) | replace the synced stream by a new generator seeded with `SH(s)` (`random.md` §6.1) |
| draw | one call of the generator as defined in `random.md` §2.4 / §3.3 |
| numeric-id order | ascending prefab numeric id (`xml-reading.md` §4.8) |
| identifier order | ascending identifier text, compared case-insensitively; see §2.7 |
| collection order | enumeration order of a prefab collection: differs per process (§2.7) |
| zone width `zw` | `Width / DifficultyZones` computed in **integer** division, then used as a float (8000 / 6 = 1333) |
| `zone(x)` | `floor(x / zw) + 1` clamped to `1…DifficultyZones` |

All arithmetic on positions, difficulties and sizes is single-precision float unless stated;
integer conversions truncate toward zero.

## 2. Content inputs

### 2.1 Map generation parameters (`MapGenerationParameters` content type)

One active prefab (the last loaded override wins, `content-packages.md`). Attributes read
(case-insensitive) and the vanilla values:

| Attribute | Default | Vanilla | Used for |
|---|---|---|---|
| `DifficultyZones` | 6 | 6 | zone count |
| `Width`, `Height` | 8000, 500 | 8000, 800 | map size |
| `VoronoiSiteInterval` (point) | 20,20 | 300,150 | site grid step |
| `VoronoiSiteVariance` (point) | 5,5 | 200,10 | site jitter |
| `MinConnectionDistance` | 10 | 60 | short connections removed (§4.7) |
| `MinLocationDistance` | 5 | 80 | close locations merged (§4.9) |
| `SmallLevelConnectionLength`, `LargeLevelConnectionLength` | 20, 200 | 100, 1000 | level width (§5.2) |
| `HuntingGroundsDifficultyThreshold` | 25 | (default) | §5.2 |
| `MaxHuntingGroundsProbability` | 0.3 | (default) | §5.2 |
| `GateCount` (int list) | `DifficultyZones` ones | 2,2,2,2,2,1 | gates per zone border (§4.12) |
| `ConnectionIndicatorIterationMultiplier`, `…DisplacementMultiplier` | 0.1, 0.1 | 0.07, 0.1 | crack lines (§4.15) |
| child `RadiationParams` | — | see §12 | Jovian radiation |

The client also reads drawing parameters (zoom, icon size, colours, sprites, map tiles per
biome); only §14 needs them. `GateCount` is looked up as `gatecount` and then `GateCount`;
missing → a list of `DifficultyZones` ones. It is indexed by the **1-based** zone number of
the left side of a border (§4.12), so entry 0 is never used and entry `DifficultyZones − 1`
is the last border. A list too short for an index used: the original throws; Abyssal reports
an error and treats the missing entries as 1.

### 2.2 Location types (`LocationTypes` content type)

Prefabs with numeric ids; identifier from `identifier`, else the element name. Fields the map
uses (names case-insensitive; vanilla values in §2.8):

- `hasoutpost` (default true), `outpostteam` (default `FriendlyNPC`; parsed as the team enum;
  a failed parse leaves the enum's zero value).
- `BiomeGate`: `Allow`, `Deny` or `Force`; default from the legacy `allowasbiomegate`
  (true → `Allow`, false → `Deny`). A type may be a gate only if it has an outpost, its
  identifier is not `abandoned` and it is not `Deny` ("gate-capable").
- `ForceAsStartOutpost` (false), `AllowInRandomLevels` (true), `DisallowLocationTypeChanges`
  (false), `beaconstationchance` (0), `Faction`, `SecondaryFaction` (identifier, empty =
  random, `None` = none), `missionidentifiers`, `missiontags`, `forcedstoreidentifiers`,
  `forceoutpostgenerationparams`, `ReplaceInRadiation`, `DescriptionInRadiation`
  (default `locationdescription.abandonedirradiated`), `ReplaceKilledCharactersAfter` (5),
  `InsufficientPopulationThreshold` (0.25), `SubmarineTierLocationType`,
  `UseOutpostModulesOfLocationType`, `SellSubmarinesSoldByAnyFaction` (true),
  `MissionDestinationPreferability` (1), `TryToGuaranteeAsMissionDestination` (false),
  `ShowOffScreenIndicator`, `showsonarmarker`, `IgnoreGenericEvents`, `EventLocationType`,
  `BackgroundMusicLocationType`, `AlwaysRefuseAutoDocking`, `RefuseAutoDockingOnFirstVisit`,
  `AutoDockingRefuseText`, `IsValidForAnyOutpostEventOrMission` (default from legacy
  `IsAnyOutpost`, default `hasoutpost`). Only the first group matters for generation.
- **Names.** If the element has `ForceLocationName` or the legacy `name` attribute, every
  location of the type gets that forced name: an identifier that is looked up as a text key,
  the identifier text itself as fallback (`ForceLocationName` wins over `name`). Otherwise the
  legacy `namefile` (raw name lines from text files) or `nameidentifiers` (default: the type
  identifier) gives the name pool (§3.5).
- Display name `LocationName.<identifier>` (fallback "unknown"); `ForceLocationTypeName` and
  `ForceLocationTypeDescription` replace it with another type's text if that exists.
- **Area settings** (the list order matters, §3.4):
  - each `<AreaSettings>` child: exactly one of `biome` (identifier) or `zone` (int ≠ 0),
    else an error and the child is skipped. `count` sets both min and max; else `mincount`,
    `maxcount` (each optional); `commonness` (default 0); `desiredposition` (optional float).
    Both min and max present and both ≤ 0 → warning, child skipped. A comma inside a count
    attribute is logged as an error; the value is still read by the integer rules of
    `xml-reading.md` (a present but unparsable value counts as 0, not as absent). A biome
    setting whose biome does not exist is kept but ignored for counts (§4.4).
  - legacy `commonnessperzone="z: c, …"` adds or updates a zone setting with that
    commonness (entries with c ≤ 0 skipped); legacy `mincountperzone="z: n, …"` adds or
    updates a zone setting with min = max = n (entries with n ≤ 0 skipped). A malformed entry
    logs an error and stops reading that attribute. These run before the `<AreaSettings>`
    children, so their settings come first in the list.
  - a setting **has counts** only if **both** min and max are present and at least one is
    > 0. (Vanilla quirk: Home & Harbor's `DescendantOutpost` zone 5 has `MinCount="1"`
    without a max, so it has no counts and only its commonness acts.)
- `<ChangeTo>` children: type changes (§9.4). `<Hireable identifier commonness=1
  AlwaysAvailableIfMissingFromCrew=false>`: hireable jobs. `<Store …>`: store modifiers
  (§9.2). `<Symbol>`, `<RadiationSymbol>`, `<Portrait>`: drawing only.

### 2.3 Biomes (from `LevelGenerationParameters` files)

Fields used by the map: identifier (`identifier`, else `name` with an error),
`oldidentifier`, `endbiome` (false), `endbiomelocationcount` (default 1, at least 1),
`AllowedZones` (int list, default 1…9), `MinDifficulty` (0), `MaxDifficulty` (100). Derived:
**adjusted max** = `MaxDifficulty − 0.1` (float); **max zone** = largest allowed zone.
Vanilla: `coldcaverns` 1 (0–15), `europanridge` 2 (15–35), `theaphoticplateau` 3 (35–50),
`thegreatsea` 4 (50–65, old id `thegreatvoid`), `hydrothermalwastes` 5 (65–80), `endzone` 6
(end biome, 2 end locations, 0–100).

### 2.4 Factions (`Factions` content type)

Fields used: identifier, `controlledoutpostpercentage` (primary weight),
`secondarycontrolledoutpostpercentage` (secondary weight), `startoutpost` (bool),
`initialreputation`, `menuorder`. A campaign creates one faction record per faction prefab,
in collection order (§2.7). Vanilla: `coalition` 60 (start outpost), `separatists` 40,
`huskcult` secondary 40, `clowns` secondary 40; Home & Harbor adds `descendants` (primary 0).

### 2.5 Level generation parameters (choice only)

For the choice in §5.3 the map reads, per parameter set: identifier, `oldidentifier`, `Type`
(`LocationConnection` or `Outpost`), `biomes` (list; `any` = any biome; `None` excludes the set),
`commonness` (100), `TransitionFromPreviousBiome`, `IsPvPLevel`, `MinLevelDifficulty` (0),
`MaxLevelDifficulty` (100), `MinWidth`, `MaxWidth`, `Height` (each clamped to 2000…1 000 000;
defaults 100 000, 100 000, 50 000), `InitialDepthMin` (80 000, at least 0), `InitialDepthMax`
(80 000, at least the min). Everything else belongs to `level-generation.md`.

### 2.6 Other inputs

- **Campaign settings** (`campaign-setup.md` §2.2): `WorldHostility` gives the level
  difficulty multiplier `m` from the `LevelDifficultyMultiplier` definition (vanilla `low`
  0.6, `medium` 1, `high` 1.6, `hellish` 10; missing → error and 1); `TutorialEnabled`;
  `RadiationEnabled`.
- **Campaign metadata** key `campaign.endings` (int, default 0): number of finished
  campaigns (§10.6).
- **Outpost generation parameters**: `ForceToEndLocationIndex` (default −1),
  `AllowedLocationTypes`, store identifiers (for store lists, §9.2).
- **Texts** (§3.5).
- **Map seed** (string, `campaign-setup.md` §2.5). An empty seed is valid: it hashes like any
  string (`SH("")` = 757 602 046) and generation proceeds normally.

### 2.7 Orderings

Three orderings of prefabs appear, and using the wrong one changes the random sequence:

1. **Numeric-id order** (`xml-reading.md` §4.8): used by the random location type (§3.4), the
   end biome and end location type (§4.21), level parameter choice (§5.3) and every random
   pick from a prefab sequence (`random.md` §3.4).
2. **Identifier order**: an explicit "ordered" enumeration of a collection. For location
   types and biomes it sorts by **identifier**, not by numeric id: the original's check for
   numeric ids is written the wrong way round (it asks whether the generic base type can be
   assigned to the concrete type), so it falls back to identifiers. Comparison: the
   identifier comparer uses an invariant-culture case-insensitive compare, which in
   invariant globalization mode is an ordinal comparison of the upper-cased UTF-16 units.
   Consequence: `_` (0x5F) sorts after letters. Stable. Used for: counted location types
   (§4.3), biome lookup and assignment (§3.2, §4.16), forced gate types (§4.18), factions
   (`GetRandomFaction` and gate factions sort faction records by identifier the same way).
3. **Collection order**: the plain enumeration of a prefab collection, a concurrent hash map
   keyed by identifiers whose hash codes are randomised per process. The original's result
   therefore differs between runs wherever this order matters. It is used by: positioned
   location types (§4.20), the end outpost parameters when several share an end index
   (§4.21), the start outpost faction when several factions have `startoutpost` (§6.1), the
   faction list itself, fallback "first biome"/"first location type" picks on load errors,
   and the order of loaded event history (§13.4). **Abyssal**: use content load order (any
   fixed order reproduces some run of the original); for vanilla data none of these choices
   is ambiguous.

### 2.8 Vanilla location types (1.15.40.0)

| Type | Outpost | Gate | Area settings (zone: commonness, counts) | Names |
|---|---|---|---|---|
| `None` | no | Deny | 1: 1.5, 2: 3, 3: 4, 4: 5, 5: 5, 6: 0 | generic, alien; 1 format |
| `City` | yes | Allow | 1: count 1 (commonness 0), 2: 0.5 | city; 4 formats |
| `Outpost` | yes | Allow | 1: 1.5, 2: 2.5, 3: 1, 4: 0.75 | generic, city; 2 formats |
| `Abandoned` | yes, team None | Deny | 1: 0, 2: 0.8, 3: 0.8, 4: 0.5, 5: 0.5, 6: 0 | alien; 1 format; mission tag `abandonedoutpost` |
| `Military` | yes | Allow | 1: 0.6, 2: 1.75, 3: 1, 4: 0.75 | city; 4 formats |
| `Research` | yes | Allow | 1: 0, 2: 1.75, 3: 1, 4: 0.75 | generic, city; 4 formats |
| `Mine` | yes | Allow | 1: 0.6, 2: 1.75, 3: 1, 4: 0.75 | generic, city; 4 formats |
| `EndLocation` | yes, team None | Deny | 1–5: 0, 6: 1 | forced `eyeofeuropa` |
| `TutorialOutpost` | yes | Deny | none | forced `location.TutorialOutpost` |
| `uusi-turcu` | yes, faction coalition | Allow | 1: count 1, desired position 0.7 | forced |
| `newiapetus` | yes, faction coalition | Allow | 2: count 1, desired position 0.5 | forced |
| H&H `DescendantOutpost` | yes, faction descendants | Deny | 4: 0.2, 5: 2.5 (min only, no counts) | generic, city |
| H&H `BuddingOutpost`, `PlayerOutpost`, `DescendantOutpost_Custom1`, `tormsdale`, `tormsdale_saved`, `DescendantOutpost_EscalationEvent` | various | not gate-capable or no settings | none | — |

No vanilla type uses `BiomeGate="Force"` or `ForceAsStartOutpost`. Format counts are equal in
every shipped language (checked for English, Russian, German, French, Japanese, Polish,
Turkish, Simplified Chinese). Enabling Home & Harbor changes the candidate list of §3.4 in
zones 4 and 5, so the same seed gives a different map with and without the DLC.

## 3. Rules shared by several steps

### 3.1 Distances on the graph

- **Hop distance** from a location to the nearest location matching a predicate (optionally
  also stopping at a connection matching a second predicate): breadth-first over connections
  in each location's connection-list order; the start location is distance 0; a connection
  match returns the distance of the location being expanded. Searching stops with "none"
  (largest int) once the current distance exceeds the limit. Used by type changes (§9.4)
  and the end-path check (§6.1).
- **Locations within n hops** (start included): breadth-first, optional connection filter.
- **Path** to a destination within n hops: breadth-first over whole paths; returns the first
  path found, empty if none.

### 3.2 Biome at a map x

Zone index `floor(x / zw) + 1`, clamped to `1…DifficultyZones − 1` (note: **minus one**, so
the last zone answers with the biome of the zone before it); the first biome in identifier
order whose allowed zones contain that index, or none. Used only while creating locations
(§4.6).

### 3.3 Difficulty at a map x

`difficulty(x, biome)`:

1. `d = x / Width × 100` (float).
2. If a biome is given: `d = d × (1 − (1 / maxZone(biome)) × (1 − m))` with `m` from §2.6
   (each operation in float, `1 / maxZone` as float), then clamp `d` to
   `[biome MinDifficulty, biome adjusted max]`.
3. Without a biome: clamp to `[0, 100]`.

A location's difficulty uses its x and biome; a connection's uses the x of its centre (mean
of its two current location positions) and the connection's biome. Observed: matches every
non-gate connection and every location of the observed save except the two forced to 0 and
the end connection (§6.1, §16 item 1), for `m` = 1 only.

### 3.4 Random location type for a zone and biome

Candidates: every location type for which at least one area setting matches the zone (zone
setting equal) or the biome (biome setting equal), sorted in numeric-id order. Weight of a
candidate: the commonness of the **first** area setting in its list that matches the zone or
the biome, else 0. Pick with weighted selection (`random.md` §3.5) on the given generator:
**one draw**. No candidates → the original logs an error and the weighted pick returns
nothing (then fails); Abyssal reports an error and aborts generation.

A missing biome (no biome for that zone) makes the original throw while computing a weight
whose zone does not match; Abyssal reports an error and treats the biome as matching nothing.

### 3.5 Location names

A location has a **name identifier**, a **name format index** and, for legacy content, a
**raw name**; the display name is derived.

**Random name** for a type, drawing from a generator `g`:

1. Forced name (§2.2) → name identifier = the forced identifier, display = its text (fallback:
   the identifier); **no draw**; the format index is not changed.
2. Otherwise build the pool: for each entry `n` of `nameidentifiers` in order, the keys
   `LocationName.<n>.0`, `.1`, … while the key exists in the **English** texts (`texts.md`
   §1; the language currently selected does not matter here). The key keeps the casing of
   `n` as written in the data (`LocationName.generic.88`), which matters because it becomes
   part of a seed (§5.1). An `n` with no key 0 logs an error.
3. Unused = pool entries not equal (case-insensitively) to the name identifier of any location
   currently in the map's location list. If unused is non-empty pick `unused[g.Next() mod
   count]`, else `pool[g.Next() mod count]` (`random.md` §2.4 `Next()`; one draw, rarely two).
4. Formats = every text with key `LocationNameFormat.<type identifier>` in the **current**
   language (no English fallback; override packs as `texts.md` §3). If there is at least one,
   format index = `g.Next() mod count` (one more draw) and display = the format with `[name]`
   replaced by the name text; else no draw and display = the name text.
5. Empty pool (legacy `namefile` types): pick a raw name from the file lines the same way
   (unused = not equal to any existing display name), then the format draw as in step 4;
   the name identifier is the raw name. No lines at all → raw name `none` and an error.

**Display name** after load or type change: format `[format index mod format count]` of the
current type with `[name]` replaced, or the plain name text when the type has no formats
(or the stored index is negative). Raw names use the raw text instead of a text lookup.

Seed-parity consequence: the number of draws depends on whether the current language has any
format for the type. All shipped languages agree (§2.8); a mod adding formats in only some
languages makes the map depend on the language (UNVERIFIED in the original, see §16 item 5).

### 3.6 Changing a location's type

Used by generation and by the campaign. Inputs: new type, whether to create stores (default
yes), whether to unlock initial missions (default yes).

1. Same type as now → nothing at all. A missing type → error, nothing.
2. Set the type. Recompute the display name with the stored format index (§3.5). If the new
   type has a forced name, the name identifier becomes it and the display its text. The
   **level data is not touched** (its seed keeps the old name, §5.1).
3. Fixed factions: if the type names a faction, set it (`None` → no faction; unknown → error,
   no faction); the same for the secondary faction.
4. Previous faction := current faction (after step 3).
5. If the type has an outpost and team `FriendlyNPC`: if the type names no faction and the
   location has none, pick a random faction on the **unsynced** stream (§3.7); if it names no
   secondary faction and the location has none, pick a random secondary faction on the
   **unsynced** stream. (Plugin candidates may replace this; no vanilla effect.) Otherwise:
   clear the faction unless the type names one, and the same for the secondary faction.
6. Initial population and base population := unknown (−1).
7. If unlocking initial missions and the location is not critically radiated (§12): unlock
   initial missions with the **unsynced** stream (§3.8).
8. Every mission available anywhere on the map re-checks that its destination is still valid
   (missions spec).
9. Stores: if creating stores, rebuild them now (§9.2) — or, while a round is running, mark
   them for rebuilding at round end; else clear them.
10. Discard the hireable characters (they are regenerated on demand, §9.3).

### 3.7 Random faction

Faction records sorted by identifier (§2.7). Weights: primary or secondary percentage. If the
weights sum to less than 100, a "no faction" entry with weight `100 − sum` is appended. One
weighted pick (`random.md` §3.5) on the given stream: **one draw**. Vanilla primary: coalition
60, separatists 40 (+ descendants 0 with H&H); secondary: clowns 40, coalition 0, (descendants
0,) huskcult 40, separatists 0, none 20.

### 3.8 Initial missions of a location

If the type lists mission identifiers: pick one (`random.md` §3.4 pick on the given stream,
one draw) and unlock it; if it lists mission tags: pick one tag (one draw) and unlock a mission
with that tag. Unlocking (choice of the mission prefab among the tag's, destination choice,
instantiation) uses the unsynced stream and dedicated generators, not the synced stream
(missions spec; derived). Vanilla: only `Abandoned` has a tag.

## 4. Generating a new map

Input: map seed, campaign (settings, faction records), content. Output: the location list,
the connection list, end locations; then §6 finishes the start. The **order of the lists is
part of the result**: it is the order saved (§13) and the indices used everywhere.

Steps run in this order. "Stream" means the synced stream unless stated.

### 4.1 Reseed

reseed(map seed). Size = `Width × Height` from the parameters.

### 4.2 Jittered sites

For x = 10, 10 + interval.X, … while x < `Width − 10`; for each x, y = 10, 10 + interval.Y, …
while y < `Height − 10` (x outer loop, y inner): site = (x + variance.X × r1, y + variance.Y ×
r2) with r1 then r2 each `Range(−0.5, 0.5)` (`random.md` §3.3: one draw each, double
arithmetic, one rounding to float); the products and sums in float. Vanilla: 27 × 6 = 162
sites, 324 draws.

### 4.3 Border sites

For each zone k = 1…`DifficultyZones` and y = 10, 10 + 2 × interval.Y, … while y <
`Height − 10`: site (k × zw, y). No draws. Vanilla: 6 × 3 = 18 sites, the last column at
x = 7998.

### 4.4 Counted location types

For each location type in identifier order, for each of its area settings in list order that
has counts (§2.2) and valid data (a biome setting needs an existing biome; otherwise warning,
skipped): amount = `Next(min, max)` on the stream (`random.md` §2.4; one draw; **the max is
exclusive**, so `mincount=1 maxcount=3` yields 1 or 2, and min = max yields min). Amount ≤ 0 →
nothing else. Otherwise add the amount to the type's existing count record for the same zone
(zone setting) or the same biome (biome setting), or create one. Records keep creation
order per type, and the types keep the order in which their first record was created.
Vanilla: three draws (`City` zone 1, `newiapetus` zone 2, `uusi-turcu` zone 1), each giving 1.

### 4.5 Voronoi graph

Graph of the sites (4.2 then 4.3, in that order) on the rectangle `0…Width × 0…Height` with a
minimum site distance of 0.5, by the Voronoi generator of `level-generation.md` §10.1 (the same
Fortune-sweep implementation levels use; Abyssal: `Voronoi::new(0.5)` in `abyssal-core`, the
float rounding of the end points done by the caller). The float sites are widened to double;
the input index of a site is its position in that list. Its output is a list of edges, each
with two float end points; **the edge order and the exact float coordinates must match the
original's** (they decide location order and equality tests below). The output can contain
zero-length edges on the map border and edges emitted twice (`level-generation.md` §10.1);
§4.6 step 1 and §4.11 deal with them. No edges → error, generation fails. An empty site list
(not possible with vanilla parameters, 180 sites; only with degenerate `Width`, `Height` or
`DifficultyZones`) makes the original throw inside the generator before that check; Abyssal
reports it as the same map generation error, without a panic.

### 4.6 Locations and connections from edges

Margin = (min(10, 0.1 × Width), min(10, 0.2 × Height)). For each edge in output order:

1. Skip it if its two end points are equal (this includes the zero-length border edges of
   `level-generation.md` §10.1; no draw is made for a skipped edge), or if either end point lies outside
   `[margin.x, Width − margin.x] × [margin.y, Height − margin.y]` (inclusive).
2. First location = the first location in the list placed exactly at either end point;
   second = the first other location placed exactly at either end point (float equality).
3. For each of the two that is missing, in order first then second: make one draw
   `Int(1)` (always 0, still consumed); the position is the edge's first point, unless the
   other location of this edge already sits there, then the second point. Create a location
   there (§4.6.1) and append it to the location list.
4. Append a connection (first, second) to the connection list. Its **length** is the
   distance of the two positions now and is never updated afterwards (§4.7, §4.9 move
   connection ends without updating it; observed: 52 of 180 connections of the observed save
   have a narrower level than their final end points would give, none wider).

**4.6.1 Creating a location** at position p: zone = `zone(p.x)`, biome hint = §3.2 at p.x.
Type = §3.4 with the stream (one draw). Name = §3.5 with the stream (0–2 draws). Portrait id
= `SH(name identifier)` (never updated later; drawing only). Biome: unset yet. The original
also records the location under its zone for later use; nothing reads it.

### 4.7 Short connections

For i from the last connection down to the first: if the squared distance between its two
locations (current positions) is **greater** than `MinConnectionDistance²`, keep it.
Otherwise remove it, and in every remaining connection replace references to its first
location by its second location (the removed connection's first location usually becomes
an orphan). Connections are not yet registered at the locations.

### 4.8 Registration

Every connection (list order) is appended to the connection list of its first location, then
of its second location.

### 4.9 Close locations

For i from the last location down to 0, for j from the last location down to i + 1: if the
squared distance of locations i and j is **at most** `MinLocationDistance²`, merge j into i:

- for each connection in j's list (in order): if its first end is j, make it i, else make its
  second end i. If the two ends now differ, append the connection to i's list; otherwise
  remove it from the connection list (it stays in i's list for now).
- remove from i's list every connection whose other end (seen from i) is j;
- remove j from the location list.

### 4.10 Connection list order per location

Sort each location's connection list by the connection's index in the connection list
(connections no longer in it sort first; they are dropped in §4.13).

### 4.11 Duplicates

Remove every connection that has a later connection (higher index) whose two ends include
both of its ends; keep the later one. (The original's backward loop re-visits shifted
entries but the result is exactly this rule, including the corner case of a connection
whose two ends are the same location.)

### 4.12 Choosing gates

1. Copy the connection list and shuffle the copy on the stream (`random.md` §3.4 game
   shuffle: count − 1 draws).
2. For each connection in shuffled order: z1, z2 = zones of its two ends; skip if equal;
   order them so z1 < z2. Skip if `GateCount[z1]` = 0. Let L / R be its left / right end
   (L = the first end if its x is smaller, else the second). Skip if L has no connection to a
   location with smaller x than L, or R has no connection to a location with larger x than R
   (dead ends cannot be gates). Then, for border z1:
   - no gate chosen yet → choose it;
   - else if `GateCount[z1]` = 1 → replace the chosen one if this connection's centre is
     strictly closer in y to `Height / 2` (integer division);
   - else if fewer than `GateCount[z1]` are chosen and no chosen one shares an end with this
     connection → add it.
3. A border that got no gate logs an error ("no connections between zones"); generation
   continues and the end may be unreachable (§6.1 check).

### 4.13 Removing other crossings

For i from the last connection down to the first: zones z1, z2 of its ends; skip if equal;
skip if either is the **last** zone (connections into the last zone are never removed and
never gates, so `GateCount[last − 1]` only affects the shuffle walk); left zone = min; skip if
`GateCount[left]` = 0. If the connection is not a chosen gate of that border, remove it.
Otherwise: L = its left end; if L's type is not gate-capable (§2.2) remember L as **to be
retyped** (append; the same location can appear twice); mark L as a biome gate location; lock
the connection; if the campaign has factions with a primary percentage > 0 (sorted by
identifier), set L's faction to `gateFactions[gate index within its border mod count]`
(even when L has no outpost yet: it is retyped later and keeps the faction).

Then drop from every location's connection list the connections no longer in the connection
list.

### 4.14 Dead ends behind gates

For each connection in list order (including ones appended here): if locked, R = its right
end (the first end if its x is larger, else the second). If every connection of R leads to a
location with smaller x than R: find the location (in list order, not R, x ≥ R's x) with the
smallest squared distance to R (first one wins ties); append a new connection (R, that
location) to the connection list and both locations' lists. No such location → the
original throws; Abyssal reports an error and aborts. **Client builds** also generate the
new connection's crack line here, which draws from the stream (§4.15); dedicated servers
do not.

### 4.15 Crack lines (client builds only)

A connection's crack line (map drawing) is a jagged line from its first to its second
location with `iterations = min(trunc(sqrt(length × iterationMultiplier)), 5)` (length = the
current distance, float; the square root in double) and offset `length ×
displacementMultiplier`. It subdivides every segment once per iteration, drawing one
`Range(−offset, offset)` per subdivided segment: **2^iterations − 1 draws** in total. The
geometry is the jagged line of `level-generation.md` §8.3 without bounds: each segment is split
at its midpoint moved along its left normal by the drawn offset, and the offset halves after each
iteration. The points are only drawn on screen; only the draw count matters for parity. Generated on the
synced stream in §4.14 and for every connection in §6.1 step 11, and for every connection
when a map is loaded (§13.5). See §16 item 2.

### 4.16 Orphans and biomes

1. Remove every location that is an end of no connection in the connection list.
2. Biomes, with the stream: for each zone k = 1…`DifficultyZones` (boundary `k × zw`): the
   allowed biomes = biomes whose allowed zones contain k, in identifier order; every location
   (list order) still without a biome and with x < `k × zw` gets
   `allowed[Next() mod count]` (one draw each, even with one candidate). No candidates while
   a location needs one → the original divides by zero; Abyssal reports an error. A location
   right of the last boundary would get no biome (cannot happen with vanilla margins).
3. Each connection without a biome takes the biome of its end with the larger x (the second
   end on a tie).

### 4.17 Retyping gates that cannot be gates

For each remembered location (§4.13, in that order): candidates = gate-capable types in
identifier order; choose, each time with one pick on the stream only if the candidate set is
non-empty (`random.md` §3.4 prefab pick: numeric-id order):

1. types with an area setting matching the location (its biome, or its zone by `zone(x)`)
   with commonness > 0; else
2. types with an area setting matching the location with min count > 0; else
3. types none of whose area settings has commonness > 0 or counts.

None → error, skip. Otherwise change the type (§3.6) **without** stores and **without**
initial missions; the name is not re-rolled. Then subtract one from the counts (§4.19
"subtract").

### 4.18 Forced gate types

For each biome gate location (in location list order), for each type in identifier order with
`BiomeGate = Force`: skip if the type has counts and none left for this location's zone or
biome; skip if the type names a faction different from the location's faction; if the
location already has this type: mark it filled, subtract one, stop; else if the location is
not filled and the type is valid for its zone or biome: mark filled, **change type and
rename** (§4.19), subtract one, stop.

### 4.19 Helpers of the type assignment

- **Filled**: a set of locations that later passes must not retype.
- **Change type and rename**: change type (§3.6) without stores and initial missions; then a
  random name on the stream (§3.5) unless the type has a forced name (then the forced name,
  no draw). The location's own old name counts as used in the "unused" test.
- **Subtract one** for (type, location): in the type's count records, decrement the first
  record with a positive amount for the location's zone, and also the first with a positive
  amount for its biome.
- **Remaining for an area setting**: the amount of the type's first record matching that
  setting's zone or biome.

### 4.20 Connection difficulty, start outpost, positioned types

1. Difficulty of every connection: if either end is a biome gate location, `min(min over both
   ends of the end's biome MaxDifficulty, connection biome adjusted max)`; else
   `difficulty(centre x, connection biome)` (§3.3). Observed for the gates of the observed
   save: 15, 35, 50, 65.
2. Start outpost: the location with the smallest x (first on ties); if a type `outpost`
   exists, change type and rename it to `outpost` (§4.19; renamed even if it already was an
   outpost) and mark it filled.
3. Positioned types, in **collection order** of location types (§2.7), for each area setting
   with a desired position and a remaining amount > 0: area = locations matching the setting
   (biome, or zone by `zone(x)`) that are not biome gate locations; none → skip. Target x =
   `lerp(min x, max x, desired position)` over the area. Unfilled area locations sorted by
   |x − target| (stable, list order on ties); take the first `remaining` of them in turn:
   change type and rename (§4.19), mark filled, subtract one for the location's new type.

### 4.21 Level data and factions of locations

For each location in list order:

1. Level data = §5.1 with difficulty `difficulty(x, location biome)`. (Reseeds the stream.)
2. Fixed factions from the type (§3.6 step 3).
3. If the campaign exists and the type has an outpost with team `FriendlyNPC`: if the type
   names no faction and the location has none, faction = random faction (§3.7) on the
   **synced** stream (one draw); if the type names no secondary faction and the location has
   none, secondary = random secondary faction on the synced stream (one draw).

The draws of step 3 come right after the level data's reseed, so a location's random
factions are a function of its level seed. Factions already set (gate factions, or set by an
earlier type change on the unsynced stream) are kept.

Then, for each remembered location of §4.17 (with repeats), unlock initial missions (§3.8) on
the **synced** stream.

### 4.22 Counted types

Locations = the location list without the location just before the end (§4.23 step 2),
copied and shuffled on the stream (count − 1 draws). For each in shuffled order: skip if
filled; skip if it is a biome gate location whose current type is `Force`; stop if no count
record has a positive amount; pick a type: collect (type, record) pairs with a positive amount
— types in record-creation order, skipping types with `BiomeGate = Deny` when the location is
a biome gate — then zone matches (record zone = `zone(x)`) and biome matches (record biome =
location biome); none → keep the location's type; if both exist, the first zone match whose
type also has a biome match; else the first zone match, else the first biome match. Subtract
one for (type, location), then change type and rename (§4.19) and mark filled. Afterwards, if
amounts remain, log a warning listing them.

### 4.23 Connection level data and the end of the map

1. Every connection (list order): level data = §5.2 (reseeds the stream).
2. **End location**: target = (`Width − 0.7 × zw`, `Height / 2` integer); the end-biome
   location with the smallest squared distance to it (first wins; if there is none, the first
   location of the list). **Before-end location**: the non-end-biome location with the largest
   x (first wins). Either missing → stop here.
3. End locations = [end location]; if the end biome wants more (vanilla 2), walk depth-first
   from the end location over connections whose biome is the end location's biome (each
   location's connection-list order), appending unseen other ends until the wanted count is
   reached. (A connection's biome is its right end's biome, so a location of the previous
   zone can be picked; step 7 fixes its biome.)
4. Force the before-end location to type `none` if it exists (§3.6, without stores) and
   forbid type changes for it (a flag that is not saved; re-applied on load, §13.5).
5. For every end-biome location (from the last to the first): remove all its connections
   from both ends' lists and from the connection list; remove the location unless it is an
   end location. The end locations are thus left without connections.
6. If the before-end location has no connections left: connect it to the non-end-biome
   location with the largest x other than itself (first wins; none → error) with a new
   connection of the end biome, difficulty 100, level data §5.2. Then append the **end
   connection** (before-end location, end location): end biome, difficulty 100, level data
   §5.2, registered at both. End locations are linked to each other only through the
   campaign flow (§10.3), not by connections.
7. **End location setup** (also run on every load, §13.5): end biome = first end biome in
   numeric-id order; end type = first location type in numeric-id order with an area setting
   of commonness > 0 matching the end biome or the last zone (missing either → the original
   throws; Abyssal reports an error and refuses the map). For each end location k: if its
   biome is not the end biome, set it and rebuild its level data (§5.1, same difficulty);
   change its type to the end type (§3.6 with stores and initial missions; usually already
   that type, then nothing); apply the type's forced name; re-choose the level parameters of
   its level data with the **map seed** as seed (§5.3, reseeds the stream with the map seed);
   force the outpost generation parameters of the first parameter set (collection order) whose
   end index is k.

## 5. Level data handed to level generation

`level-generation.md` turns a level data record into a level; this section owns the record.

| Field | Meaning |
|---|---|
| seed | string; hashed by the level generator |
| type | `Outpost` or `LocationConnection` |
| difficulty | float 0…100 |
| biome | biome prefab |
| generation parameters | level parameter set (§5.3) |
| size | width, height (multiples of 2000) |
| initial depth | int, depth of the level top in game units |
| beacon station, beacon active | bools (connections only) |
| hunting grounds, originally had hunting grounds | bools (connections only) |
| forced outpost parameters | set for end locations (§4.23) and by missions; not saved |
| event history, non-repeatable events, finished events, exhausted event sets | event spec; saved (§13.4) |

Rounding to the grid: `trunc_to(v) = floor(v / 2000) × 2000` for v ≥ 0 (division in float,
result float, then int).

### 5.1 Level data of a location

- seed = the location's name identifier text (original casing) followed by the decimal index
  of the location in the location list **at the moment of creation** (observed:
  `LocationName.generic.881` for location 0, created as index 1). Later renames and index
  shifts do not change it.
- type `Outpost`, biome = location biome, difficulty as given.
- parameters = §5.3 (seed, `Outpost`, difficulty, biome, no transition).
- A dedicated generator `MT(SH(seed))`: d1, d2 = two `NextDouble` draws, each converted to
  float; width = `trunc(lerp(MinWidth, MaxWidth, d1))`, initial depth =
  `trunc(lerp(InitialDepthMin, InitialDepthMax, d2))`, with `lerp(a, b, t) = a + (b − a) × t`
  in **float**. Size = (`trunc_to(width)`, `trunc_to(Height)`).
- No beacon, no hunting grounds.

Observed: the initial depth of every location and connection of the observed save (299 values)
equals this rule with float arithmetic (computing in double is off by one for 3 of them).

### 5.2 Level data of a connection

- seed = level seed of the connection's first location followed by that of its second
  location, as they are at that moment.
- transition = the two locations' biomes differ.
- type `LocationConnection`, biome = connection biome, difficulty = connection difficulty.
- parameters = §5.3 (seed, `LocationConnection`, difficulty, biome, transition).
- size factor = `clamp((length − Small) / (Large − Small), 0, 1)` with the connection's
  stored length (§4.6; if Large = Small: 1 when length ≥ Large, else 0); width =
  `trunc(lerp(MinWidth, MaxWidth, factor))`; size = (`trunc_to(width)`, `trunc_to(Height)`).
- dedicated generator `MT(SH(seed))`: initial depth = `trunc(lerp(min, max, (float)d1))`.
- End biome: no hunting grounds, no beacon, no more draws. Otherwise hunting grounds =
  `d2 < inverse_lerp(threshold, 100, difficulty) × MaxHuntingGroundsProbability` (the
  product in float, the comparison in double; `inverse_lerp` clamped to 0…1); "originally
  had" = the same; beacon = not hunting **and** `d3 < max(beaconstationchance of both ends'
  types)` (d3 drawn only when not hunting). Beacon active = false.

### 5.3 Choice of level generation parameters

Inputs: seed, type, difficulty, biome, transition flag.

1. reseed(seed) — **the synced stream is replaced**, which shapes every later draw of map
   generation.
2. Sets in numeric-id order with the given type, that allow any biome or name at least one,
   and that do not name `None`.
3. Transition: those with `TransitionFromPreviousBiome` that allow this biome; if any, pick by
   weight (commonness) and stop. Not a transition: drop the transition sets.
4. Drop PvP-only sets (map levels are never PvP).
5. Biome is the end biome and some set names it → only sets naming it; else sets that allow
   any biome or name it.
6. Nothing left → error; fall back to all sets of the type, else all sets.
7. Keep sets whose difficulty range contains the difficulty (inclusive), unless none does
   (then error, keep all).
8. Weighted pick by commonness on the synced stream (one draw; `random.md` §3.5).

### 5.4 Level of a round

The round's level is generated from (level data, mirror flag, start location, end location),
where start = current location and end = selected location:

- first round of a session (§10.1): the selected connection's level data if a connection is
  selected, else the current location's; the mirror flag is "the current location is not the
  selected connection's first location" — with nothing selected this compares against
  "nothing" and is **true**.
- later rounds: the transition's level data (§10.3); the mirror flag is set when a connection
  is selected and the current location is not its first location.

The map only hands the flag over. Level generation ignores it for `Outpost` levels (an outpost
level is never mirrored, `level-generation.md`), so the true flag of the first round has no
effect; only connection levels are mirrored.

### 5.5 Level data from the save

§13.4. Loading never recomputes size, depth, beacon or hunting grounds.

## 6. The campaign start

### 6.1 After generation (new map)

1. Generation (§4); no locations → error, the campaign cannot start.
2. Start location = the location of type `outpost` with the smallest x (first on ties); none
   → the leftmost friendly-team outpost of any type. It is also the current location and the
   furthest discovered location.
3. Start location: secondary faction := none; faction := the first faction record (collection
   order) whose prefab has `startoutpost`, if any.
4. For each connection of the start location (list order), other = its other end: if other
   has no outpost (§9.1 "has outpost") and a type `outpost` exists, change other's type to it
   (§3.6, no stores; random factions on the unsynced stream). Then if other has an outpost,
   team `FriendlyNPC` and its type names no faction, faction := the start outpost faction
   (may be none).
5. If `campaign.endings` = 0 and world hostility is `Low` or `Medium`: start location level
   data := §5.1 with difficulty 0 (seed with the **current** index; observed
   `LocationName.generic.63117` for location 117); every start connection with difficulty
   > 0 gets difficulty 0 and new level data (§5.2) (observed: connection 176).
6. Single-player with the tutorial enabled and a type `tutorialoutpost` present: change the
   current location to it (§3.6 with stores and missions; forced name; random secondary
   faction on the unsynced stream). Otherwise: types with `ForceAsStartOutpost` (numeric-id
   order), one pick on the synced stream if any, and change the current location to it.
7. Plugin hook "map generation finished" (no vanilla effect).
8. Discover and visit the current location (§8); create its stores (§9.2).
9. For every location: original faction := faction; original type := type; unlock initial
   missions (§3.8) on the **synced** stream.
10. Checks (errors only, no effect): the first end location is reachable from the start
    (§3.1, unbounded); some location of type `outpost` lies in zone 1.
11. Client: crack lines for every connection (§4.15), on the synced stream.

### 6.2 Who generates

- Single player: the client builds the map (crack-line draws included).
- Multiplayer campaign: only the server builds it; clients receive the save. A dedicated
  server makes no crack-line draws, so **the same seed gives a different map in single
  player and on a dedicated server** whenever §4.14 adds a connection (everything after that
  point shifts). Abyssal: emulate the client draws when it runs a single-player campaign,
  and not when it acts as a dedicated server (§17 decision 2).

### 6.3 Synced-stream ledger of a new campaign

| Step | Draws / reseeds |
|---|---|
| §4.1 | reseed(map seed) |
| §4.2 | 2 per jittered site |
| §4.4 | 1 per counted area setting |
| §4.6 | per created location: 1 (`Int(1)`) + 1 (type) + 0–2 (name, format) |
| §4.12 | connections − 1 (shuffle) |
| §4.14 | client only: 2^it − 1 per added connection |
| §4.16 | 1 `Next()` per location |
| §4.17 | ≤ 1 per remembered location (first non-empty tier) |
| §4.18 | name draws of retyped forced gates |
| §4.20 | start outpost name draws; positioned types' name draws (forced names: none) |
| §4.21 | per location: reseed(level seed) + 1, then 0–2 faction draws; then initial missions of retyped gates |
| §4.22 | locations − 2 (shuffle of all but one) + name draws |
| §4.23 | per connection: reseed + 1; new end connections: reseed + 1 each; per end location: reseed(map seed) + 1 (and a level-data rebuild if its biome was wrong) |
| §6.1 | step 5: reseeds + 1 each; step 6: ≤ 1; step 9: initial-mission picks; step 11: crack lines |

Draws on the **unsynced** stream (not reproducible, never affect the synced stream) during
generation: random factions and secondary factions inside every type change (§3.6 step 5),
stores of changed end locations and of the start location, initial missions unlocked by type
changes, mission choices inside unlocks. Consequence: the faction and secondary faction of
locations retyped by §4.17, §4.18, §4.20 (start outpost, positioned types), §4.22 and §6.1
steps 4 and 6 are not a function of the seed in the original (§17 decision 1). Everything
else — positions, list order, types, names, biomes, gates, difficulties, level data — is.

## 7. Locations: the record

| Field | Saved as (§13.2) | Notes |
|---|---|---|
| type, original type | `type`, `originaltype` | original type set at the end of §6.1 |
| name identifier, format index, raw name, display name | `nameIdentifier`, `nameFormatIndex`, `rawName`, `name` | §3.5 |
| map position | `position` | float pair |
| biome | `biome` | |
| level data | `<Level>` | §5 |
| biome gate flag | `IsGateBetweenBiomes` | |
| faction, secondary, original, previous | `Faction`, `SecondaryFaction`, `OriginalFaction`, `PreviousFaction` | identifiers; absent = none |
| price multiplier, mechanical price multiplier | `PriceMultiplier`, `MechanicalPriceMultiplier` | clamped 0.1…10 when set; changed by events |
| times visited, world steps since visited | `TimesVisited`, `WorldStepsSinceVisited` | §8 |
| turns in radiation | `turnsinradiation` | §12 |
| initial population, base population | `InitialPopulation`, `BasePopulation` | −1 = unknown; set by outpost generation |
| killed characters (id, world steps since killed) | `<KilledCharacter>` | §9.3 |
| taken items (identifier, original id, container index, module index) | `takenitems` | items removed from the outpost on next visit |
| type change state: time since last change, cooldown, pending change (rule or mission, delay), proximity timers, last change message | §13.2 | §9.4 |
| stores, lifetime stock | `<store>`, `<lifetimestock>` | §9.2 |
| available missions (+ selected) | `<missions>` | missions spec |
| "forbid type changes" flag | not saved | set for the before-end location |
| portrait id | not saved | `SH(raw name or name identifier)` on load |
| hireable characters | not saved | §9.3 |

Derived values: **has outpost** = type has an outpost and the location is not critically
radiated (§12). **Type changes blocked** = the flag, the type's `DisallowLocationTypeChanges`,
or an available mission that blocks type changes. **Population** = base population minus
killed characters with fewer world steps since death than the type's replace delay (−1 /
0 pass through); **population fraction** = population / base (1 when unknown, 0 when base is
0); **below threshold** = initial population known and fraction < the type's threshold.
**Displayed type**: when critically radiated and the type has `ReplaceInRadiation`, that type
(and its radiation description).

## 8. Discovery and visits

The map keeps three ordered collections: **discovered** (list), **visited** (list) and
**visited remotely** (set, a subset of visited), plus the furthest discovered location (largest
x; initially the start location).

- **Discover(l)**: if not yet discovered, append; update the furthest discovered location;
  talents with "location discovered" effects run for the crew (optional suppression).
- **Visit(l, reset time = yes, count = yes, remote = no)**: reset world steps since visited
  (if asked); increment times visited (if asked); a non-remote visit removes l from the remote
  set; if not yet visited, append it, add it to the remote set when the visit is remote, and
  clear fog of war around it (client); talents with "location visited" effects run on the
  first visit in person.
- **Discovery index / visit index**: positions in the lists; the visit index can skip
  locations without an outpost. Both are "unknown" when the save predates order tracking
  (§13.5).
- **Highest visited difficulty**: largest location level difficulty among visited locations
  not visited only remotely.
- Discovery also comes from events and missions (they call Discover); visits from round
  transitions (§10.3).

## 9. Locations over time

### 9.1 Outposts and hostility

A location's faction gives its **reputation** (the faction record's reputation) and whether
it is hostile (faction-defined). Reputation itself lives in the campaign's faction records,
not in the map; the map's hooks are: who owns a location (faction, secondary faction, original,
previous), the per-world-step faction recovery (§10.4 step 4: a faction below its recovery
threshold gains `reputationrecoveryperworldstep`, capped at the threshold), and the end of
campaign reset (§10.6). Reputation changes from missions, stealing (§10.5) and talents are
specified with those systems.

### 9.2 Stores (data only)

- **Store identifiers** of a location: the store identifiers of every outpost parameter set
  that allows the location's type, plus the type's forced store identifiers (a set).
- **Store record**: identifier (may join several pool identifiers with `;`), merchant
  faction, balance, price modifier (percent), steps since specials updated, stock (item
  identifier, quantity), daily specials (item list), requested goods (item list), optional
  custom store type. A new record: balance = the type's initial balance (default 5000), stock =
  every item that can be bought from it with a random quantity in its price-info range
  (unsynced), plus world steps since visited, capped; specials and requested goods drawn
  unsynced; price modifier = unsynced int in `−range…range` (default 5).
- **Create stores** (also "rebuild"): only when none exist unless forced; on a forced rebuild,
  remove stores whose identifier is no longer a store identifier of the location (unless a
  custom store keeps itself), refresh the kept ones (balance raised to at least the initial
  balance, new stock keeping the larger old quantities, new specials and price modifier) and
  add missing ones. Clients never create stores (multiplayer).
- **Update stores** per world step (§10.4): balance recovers by a tenth of the initial balance
  up to it; every buyable item not in stock is added, stocked items grow by one up to the
  maximum (lifetime limits respected), items no longer buyable are removed; new price
  modifier; steps since specials +1; missing stores added.
- **Specials** are regenerated when 3 steps have passed, their count is wrong, or one of them
  is marked up.
- **Clear stores**: drop all store records (they are recreated on the next visit).
- **Lifetime stock**: per store, per item, how many can still be sold in total; kept outside
  the store records so it survives rebuilds.
- Prices, buying and selling: store spec (later phase).

### 9.3 Hires, killed characters, taken items

- **Hireable characters** (not saved): generated on demand, 6 at most: one per hireable job
  of the type marked "always available if missing from the crew" that the crew lacks, the
  rest by weighted job choice; then every hireable character of the faction and of the
  secondary faction (with their minimum reputation). All unsynced. Discarded on type change.
- **Killed characters**: outpost NPCs found dead or removed at round end are registered by
  their character identifier (unless a "reset killed characters" event ran this round); they
  "expire" after the type's replace delay, but their counters do not advance while the
  location is below its population threshold.
- **Taken items**: items that came from the outpost and left it at round end are registered
  (once per original id) so outpost generation removes them next time; stolen illegitimate
  items cost reputation once (`HumanAIController` stealing rule, AI spec).

### 9.4 Location type changes

Each `<ChangeTo>` rule of a type: target type (`type`, legacy `to`), `probability` (0),
`requirediscovered`, `disallowedadjacentlocations` with `disallowedproximity` (default 1, at
least 1), `requireddurationrange` (point, default 0,0; legacy `requiredduration` = both),
`cooldownafterchange` (≥ 0), `messagetag` (default `LocationChange.<from>.ChangeTo.<to>`),
root requirements (`RequiredLocations` / legacy `requiredadjacentlocations`,
`RequiredProximity` default 1, `RequireBeaconStation`, `RequireHuntingGrounds`,
`MinPopulation` 0, `MaxPopulation` 1), and `<Modifier>` (or `<Requirement>`) children with
the same requirement attributes plus `Function` (`Add` default / `Multiply`),
`ProbabilityModifier` (alias `probability`; default 0 for Add, 1 for Multiply),
`RequiredProximityForProbabilityIncrease` (−1), `ProximityProbabilityIncrease` (0).

**Probability** of a rule for a location: 0 if it requires discovery and the location is not
discovered, if the location is critically radiated, its cooldown is > 0, it is a biome gate,
a disallowed type lies within the disallowed proximity (hop distance, §3.1), or the root
requirements fail (population outside min…max, or nearby requirements not met within
`RequiredProximity`; a nearby requirement is met by a location of a required type that is not
critically radiated, or a connection with an active beacon (`RequireBeaconStation`) or
hunting grounds (`RequireHuntingGrounds`)). Else start from `probability` and apply each
modifier whose population range contains the location's: if it has no nearby requirement or
it is met, add or multiply its modifier; then, if the location has a proximity timer for the
modifier and the requirement is met within `RequiredProximityForProbabilityIncrease`, add
`increase × timer` (Add) or multiply by `1 + increase × timer` (Multiply).

**Per world step**, for each location that is not the current location and not right of the
furthest discovered location (§10.4 step 3): time since last change +1, cooldown −1; then

- pending change present: if its rule's probability is now ≤ 0 drop it; else delay −1, and
  at ≤ 0 apply it;
- otherwise (and only if the location is not the selected destination and not a gate):
  collect rules with probability > 0; if an unsynced `Range(0, 1)` is below their sum, pick
  one by weight (unsynced); if its duration range min > 0, set it pending with delay =
  unsynced `Range(min, max)` (**int range, max exclusive**: `1,2` always gives 1), else apply
  it; if no change was picked, update proximity timers: for each rule's modifier, +1 when its
  requirement is met within `RequiredProximityForProbabilityIncrease`, else removed.

**Applying** a change: blocked if type changes are blocked; if the new type differs in outpost
team or outpost existence, clear the location's missions; change type (§3.6, no stores — they
are cleared); time since last change := 0; cooldown := the rule's; pending := none; the
client shows a notification (one of the rule's messages, faction-specific variant first) and
stores it as the last change message; the rule's modifiers' proximity timers are removed.
Missions can also change types (pending change with a parent mission).

## 10. Progression

### 10.1 Loading a level

- New campaign or loaded save: the first level is §5.4 "first round".
- Selecting a destination: the selected location and selected connection (the connection
  between the current — or, mid-round, the displayed — location and the selected one).
  Selecting a locked connection is an error (cannot happen through the UI). Selecting by
  index −1 clears both. A random selection (multiplayer only) picks among unlocked
  neighbours, preferring undiscovered ones, unsynced.

### 10.2 Transitions available at a round's end

From a connection level: at the end exit → `ProgressToNextLocation` (next level = the end
location's level, if it has an outpost and the level has an end outpost), else
`ProgressToNextEmptyLocation` (next = the selected connection's level, or none); at the start
exit → `ReturnToPreviousLocation` (current location has an outpost and the level a start
outpost), else `LeaveLocation` (an empty current location with another location selected),
else `ReturnToPreviousEmptyLocation`. From an outpost level: at the last end location → `End`;
at an earlier end location's end exit → `ProgressToNextLocation` to the next end location;
otherwise `LeaveLocation` with the selected connection's level (none → no transition). A
pending teleport wins (`TeleportToLocation`). Which submarine leaves and exit detection are
in the game-loop/campaign specs.

### 10.3 Map effects of a transition (single player)

When the player confirms leaving: a progress to an empty location first sets the current
location to the level's end location (set-location rule below). The transition then
remembers the round's location and missions and ends the round; ending the round registers
taken items at the current location, applies the round's purchases and sales to its store
stock (when there is a transition), registers killed outpost NPCs, and rebuilds stores marked
by a mid-round type change (§10.5). Then:

| Transition | Map effect |
|---|---|
| `ReturnToPreviousLocation` | visit the current location; clear the selection |
| `ProgressToNextLocation` | move to the next location (below); passed levels +1 |
| `ProgressToNextEmptyLocation` | visit the current location; passed levels +1 |
| `End` | end of campaign (§10.6) |
| `TeleportToLocation` | select the teleport target, move directly; clear the target |
| others | none |

then world steps (§10.4) with the remembered round location and missions; then the save
(save format spec).

**Move to the next location**: if nothing is selected and the loaded level has an end
location, select it. Without a selected connection this is an error unless the current
location is an end location. Without a selected location at an end location: select the next
end location, or the start location after the last one. Mark the selected connection
passed; current := selected; create its stores; discover and visit it; clear the selection;
store campaign metadata `campaign.location.id` (index), `campaign.location.name` (name
identifier, or display name if empty), `campaign.location.biome`, `campaign.location.type`.

**Set location (index)**: −1 → no current location. Otherwise current := that location,
discover it, create its stores; if it changed, mark the connection between the old and new
current location passed (if any).

### 10.4 World steps

Steps of a round = `floor(min(max(duration / 600 s, 1 if progressing to a next location), 5))`
(at least one step for `ProgressToNextLocation` and `ProgressToNextEmptyLocation`, none forced
for teleports). For each step:

1. Every location's available missions advance (their expiry advances unless the location is
   the round's location or the mission was played this round).
2. Visited locations: world steps since visited +1, clear stores after more than 10; not
   visited: clear stores. Reset every location's and connection's exhausted event sets and
   finished events. Update the furthest discovered location. Killed characters age unless the
   location is below its population threshold.
3. Every location except the current one and those right of the furthest discovered:
   type changes (§9.4, not for the selected location or gates); if the type did not change
   and the location is discovered, update its stores without creating missing ones.
4. Factions recover reputation (§9.1).
5. Automatic missions are created across the map (missions spec).
6. The current location's stores are updated (created if missing) and its world steps since
   visited := 0.
7. Plugin hook; world step count +1.

After the steps: update daily specials of discovered locations `max(1, steps)` times; then
radiation advances by the number of steps (§12).

### 10.5 Round-end hooks

Every round end (and save-and-quit): stores marked for rebuilding by a mid-round type change
are rebuilt. Single-player save-and-quit updates the store stock when in a friendly outpost.

### 10.6 End of campaign

1. Crew negative afflictions removed (health spec); plugin hook.
2. Every connection, in list order: difficulty := its biome's adjusted max; new level data
   (§5.2: the seeds of the two locations' **old** level data, the stored connection length
   (§4.6; the length is only computed when a connection is created), so the beacon station is
   drawn again) keeping the forced outpost parameters; hunting grounds := "originally had";
   beacon inactive; not passed. Locks stay as they are: opened gates stay open.
3. Every location, in list order: new level data (§5.1 with the biome's adjusted max, seed
   with the current index and the name the location has **now**, before its type changes back)
   keeping forced outpost parameters; reset: back to the original type if it differs and
   changes are allowed (§3.6; unsynced draws; its initial missions and stores are dropped
   again right away) and drop the pending change; clear the last change message, stores,
   missions and event history; unlock initial missions (synced stream). Not reset: visits
   counted, world steps since visited, taken items, killed characters, price multipliers,
   the cooldown and the proximity timers.
4. Clear discovery, visit and remote-visit history (the furthest discovered location is the
   start location; the client also drops the news and covers the map with fog again except
   around the start); set location to the start location; clear the selection; radiation back
   to its starting amount; turns in radiation 0; faction reputations to their initial values;
   campaign metadata except keys starting with `campaign.`, `upgrade.`, `tiermodifier`
   (letter case ignored) removed; event log cleared; save (single player). The reputations are
   metadata too (`reputation.md`), so the save has no entry for them: a missing entry means
   the initial value.
5. `campaign.endings` +1; tutorial disabled.

The end locations' generation parameters and forced outposts of §4.23 step 7 are not chosen
again here; loading the save runs that step anyway.

## 11. Synchronisation in multiplayer

Clients never generate or mutate the map on their own: they load it from the server's save and
apply changing properties (§13.5 "changing properties") with notifications. Map generation
and world steps run on the server. (Network messages: networking spec.)

## 12. Jovian radiation (map part)

State: amount (float), enabled. Parameters (`RadiationParams`, vanilla): starting radiation
−200, step 40, damage delay 10, damage amount 1, multiplied per 250 map units, critical
threshold 10 turns, minimum outposts 3, max −1 (none).

- New map: amount = starting radiation; enabled = campaign setting and no plugin disables it.
- **Depth in radiation** of a location = amount − x.
- **Step(n)**: nothing if disabled or n ≤ 0. Increase = step × n, capped so the amount does not
  exceed the max (if the max is > 0). Count outposts that are not critically radiated. For
  each location with positive depth (list order): a biome gate location unlocks all its
  connections and is skipped; stop when the outpost count ≤ the minimum; skip the current
  location and its neighbours; turns in radiation +1; an outpost that becomes critical (turns
  > threshold) loses its missions and the count drops by one.
- **Critically radiated** = turns in radiation > threshold (only when the map has radiation).
- **In a level** between two locations, while the start or the end location is in the
  radiation (enabled): every damage delay (s) each living character, monsters included,
  gets the affliction `jovianradiation` (missing: `radiationsickness`). Its map x = the
  locations' x interpolated by how far it is between the level's start and end position
  (clamped); depth = amount − that x; ≤ 0 → nothing. Added strength = (damage amount −
  the affliction's first strength change) × delay, but the affliction never exceeds 25 ×
  ⌈depth ÷ 250⌉ this way. Not in outpost levels. (`campaign/radiation.rs`. The data's
  `radiationdamagemultipliedperpixeldistance` is not the name the original reads; its
  default is the same 250.)

## 13. The map in the campaign save

The `<map>` element is a child of the campaign element (single player: `SinglePlayerCampaign`)
inside `gamesession.xml` (`save-list.md`). The session root also repeats the current location
(`currentlocation` name identifier, `currentlocationnameformatindex`, `locationtype`) and
`mapseed`; that root belongs to the save format spec.

### 13.1 `<map>`

Attributes in write order:

| Attribute | Value |
|---|---|
| `version` | game version text (`1.15.40.0`); required on load (§13.5) |
| `currentlocation` | index of the current location, −1 if none |
| `worldstepcount` | int |
| `currentlocationconnection` | optional: if the campaign's next level is a connection level, the index of the current location's connection whose level data is that level; else if the loaded level is a connection level and the current location has no outpost, the index of the connection whose level data is the loaded one; −1 when not found |
| `width`, `height` | ints |
| `selectedlocation` | index or −1 (written, **never read**) |
| `startlocation` | index |
| `endlocations` | indices joined by `,` |
| `seed` | map seed |

Children in order: `location` × all (list order), `connection` × all (list order),
`Radiation` (when the parameters have radiation), `discovered` (if any), `visited` (if any).

### 13.2 `<location>`

Attributes in write order: `type`, `originaltype`, `name` (display name in the language at save
time; informational), `biome` (empty if none), `position` (`x,y`), `PriceMultiplier`,
`IsGateBetweenBiomes`, `MechanicalPriceMultiplier`, `TimeSinceLastTypeChange`,
`LastTypeChangeMessage`, `turnsinradiation`, `WorldStepsSinceVisited`, `TimesVisited`,
`InitialPopulation` (if ≥ 0), `BasePopulation` (if ≥ 0), then either `rawName` (if a raw name
is set) or `nameIdentifier` and `nameFormatIndex`, then `Faction`, `SecondaryFaction`,
`OriginalFaction`, `PreviousFaction` (each only if set), `proximitytimer<i>-<j>` for each
rule i and modifier j of the type that has a timer, `locationtypechangecooldown` (if > 0),
`takenitems` (if any: entries `identifier;originalId;containerIndex;moduleIndex` joined by
`,`), and finally `i` (the index).

Children in order: `Level` (§13.4); `pendinglocationtypechange` (`timer`, and either
`missionidentifier` or `index` of the rule; a rule index of −1 is not written, with a
warning); one `KilledCharacter` (`id`, `WorldStepsSinceKilled`) per killed character; one
`store` per store record (`Identifier`, `MerchantFaction`, `Balance`, `PriceModifier`,
`StepsSinceSpecialsUpdated`, optional `CustomStoreType`; children `stock` (`id`, `qty`),
optional `dailyspecials` and `requestedgoods` with `item` (`id`) children); `lifetimestock`
(if any: `store` (`identifier`) with `item` (`id`, `left`)); `missions` (if any: `mission`
with `prefabid`, `destinationindex`, `TimesAttempted`, `origin`, `worldstepssinceunlocked`,
`selected`, optional `WorldStepsUntilExpiry` (if > −1) and `PathLocationIndices`); plugin
additions.

### 13.3 `<connection>`

Attributes: `passed`, `locked`, `difficulty`, `biome`, `i`, `locations` (`a,b` indices of the
first and second location). Child `Level`.

### 13.4 `<Level>`

Attributes in write order: `seed`, `biome`, `type` (`Outpost` / `LocationConnection`),
`difficulty`, `size` (`w,h`), `generationparams`, `initialdepth`, `exhaustedEventSets`
(identifiers joined by `,`, always written, possibly empty), then `hasbeaconstation` and
`isbeaconactive` (only if it has a beacon), `hashuntinggrounds` (only if true),
`originallyhadhuntinggrounds` (if hunting grounds now or originally). Outpost type only:
`eventhistory`, `nonrepeatableevents` (if non-empty, joined by `,`) and a `FinishedEvents`
child holding `FinishedEvents` children (`set`, `count`).

Load: `seed` (empty), `size` (1000,1000), `type` (`LocationConnection`; an unparsable value
leaves an invalid zero type — Abyssal: error, treat as `LocationConnection`), beacon and
hunting flags (false; "originally" defaults to the current value), `generationparams` (by
identifier or old identifier; missing → error, first set of that type, else the first set),
`initialdepth` (default the set's min), `biome` (identifier or old identifier; missing → error,
first biome), `difficulty` (connections: forced to the connection's difficulty), event
history and non-repeatable events (only identifiers of existing event prefabs, **in prefab
collection order** — §2.7), finished events (set found directly or nested; count ≥ 1),
exhausted sets, legacy `EventsExhausted` (all sets exhausted until the next world step).

### 13.5 Loading

1. Read `seed` (default `a`) and reseed(seed). `width`, `height` (default the parameters).
2. For each `location` child (any order): index `i` (default 0), growing the list with
   empties; build the location (below). Note whether any type was `lair`. `radiation` child:
   radiation from it (enabled forced to the campaign setting here).
3. For each `connection` child: `locations` (default `0,1`); equal indices → skipped. Create
   it (length from the loaded positions), `passed`, `locked`, `difficulty` (0); register at
   both ends; biome by identifier, old identifier, else the first biome; level data from the
   exact-name child `Level`. Missing child → the original crashes; Abyssal: error, refuse.
4. Old saves without location biomes: assign biomes (§4.16 step 2–3) with a dedicated
   `MT(SH(seed))`.
5. Start location: `startlocation` if valid, else warning and the leftmost location with an
   outpost type. End locations: legacy `endlocation` (one index) if present, else
   `endlocations`; invalid indices warned and skipped; none → warning, the rightmost location.
6. Too few end locations for the end biome: create the missing ones at x =
   `lerp(first end x, Width, lerp(0.2, 0.8, k / missing))`, y = `Height × lerp(0.2, 1,
   d)` with d from the dedicated generator, type = the first end location's type, end biome,
   level data §5.1 difficulty 100; append them.
7. Lairs found and no connection has hunting grounds: each connection gets hunting grounds
   with probability difficulty / 100 × max probability (unsynced `Range(0, 1)`), and the
   attribute is written back into the loaded element.
8. End location setup (§4.23 step 7) — reseeds the stream with the map seed and re-chooses
   the end locations' level parameters, overriding the saved ones.
9. Width/height grow to `trunc(max x + 10)` / `trunc(max y + 10)` if a location lies outside.
10. Client: crack lines for every connection (§4.15).
11. **State** (also used for multiplayer updates): set location `currentlocation` (default
    0); `worldstepcount`; `version` must parse as a version, else error "incompatible" and
    stop (Abyssal: refuse the save); clear discovery and visit history; then for each child:
    - `location` with a valid `i`: clear its proximity timers and refill **every** modifier
      of every rule of its current type from `changetimer<i>-<j>` (default 0) — the writer
      uses `proximitytimer…`, so after a load every timer is 0 and every modifier has a timer
      (quirk); type change state; changing properties; legacy `discovered="true"` → discover
      and visit (no count, no reset) and mark order tracking unknown; change type to `type`
      (missing → first type in identifier order) — normally the same type; stores again;
      missions again; plugin hook.
    - `connection` with an `i`: `passed`, `locked`.
    - `radiation`: radiation from it (only a plugin can disable it; the saved `Enabled`
      wins over the setting).
    - `discovered`: discover `indices` in order; legacy `location` children (`i`) discovered,
      and without `trackedvisitedemptylocations` also visited when they have no outpost, order
      tracking unknown.
    - `visited`: visit `indices` in order (no count, no reset); `visitedRemotelyIndices` that
      are visited become remote; legacy `location` children visited.
    Then instantiate loaded missions; pre-1.0 saves with no factions anywhere: reseed(seed)
    and give every friendly outpost a random faction and (except the start) a random
    secondary faction on the synced stream; `currentlocationconnection` ≥ 0 → unlock that
    connection and select its other end; otherwise, a current location without an outpost
    type and nothing selected → warning and select its first connection's other end; finally
    force the before-end location to `none` and forbid its type changes.

**Building a location from XML**: type (missing → `lair` becomes `Abandoned`, else `None`,
else the first type; the element's `type` is rewritten); original type (default `type`);
name identifier (attribute `nameIdentifier`); without one: display `name`, raw name `rawname`,
else `basename`, else the display name, and the raw name becomes the identifier; otherwise
format index and display name (§3.5); changing properties; `position`; `IsGateBetweenBiomes`;
`biome` (unknown → error, no biome); proximity timers `proximitytimer<i>-<j>` (only for known
types); type change state; legacy `killedcharacters` id list; level data from `Level`;
portrait id; stores; missions; plugin hook. (The lair rule means to unlock the abandoned
type's initial missions, but it records the type before it is set, so nothing is unlocked —
quirk.)

**Changing properties**: `PriceMultiplier` (1), `MechanicalPriceMultiplier` (1),
`turnsinradiation`, `WorldStepsSinceVisited`, `TimesVisited` (0), `InitialPopulation`,
`BasePopulation` (−1), `Faction`, `SecondaryFaction`, `OriginalFaction`, `PreviousFaction`
(unknown identifiers → none), `KilledCharacter` children (replace), `takenitems` (entries
with 4 `;` parts, ids as unsigned 16-bit, container index int, module index unsigned 16-bit;
bad entries → error, skipped), store `StepsSinceSpecialsUpdated` for existing stores.

**Type change state**: `timesincelasttypechange`, `locationtypechangecooldown`,
`lasttypechangemessage`; child named exactly `pendinglocationtypechange`: `timer`; with
`index` → that rule of the current type (out of range → warning, skipped); else the mission
named by `missionidentifier` and its completion change (unknown mission → warning).

**Stores from XML**: lifetime stock first; then each `store` with an identifier becomes a
record (duplicates → error, first kept; no identifier → discarded); if any store element
existed, stores missing for the location's store identifiers are created.

### 13.6 Value formats

- Float attributes written from a float value (`PriceMultiplier`, `MechanicalPriceMultiplier`,
  connection `difficulty`): XML schema float text — shortest round-trip form, `.` decimal
  point, `INF`/`-INF`/`NaN` for special values (derived from .NET `XmlConvert`).
- `position`, level `difficulty`, radiation `Amount`: shortest round-trip invariant text
  (.NET "G" for float). Observed: `3440.7993,90.441444`, `43.00999`, `-200`.
- Booleans written as XML booleans: `true`/`false` (`passed`, `locked`,
  `IsGateBetweenBiomes`, `selected`, `hashuntinggrounds`, `originallyhadhuntinggrounds`,
  `trackedvisitedemptylocations`). Written through text conversion: `True`/`False`
  (`hasbeaconstation`, `isbeaconactive`, radiation `Enabled`). Reading accepts both.
- `<Radiation Amount Enabled>`: both always written, names in this casing.
- Reading is case-insensitive for attribute names (`xml-reading.md`), except the exact-name
  children noted above (`Level` under `connection`, `pendinglocationtypechange`).

### 13.7 Round trip (Abyssal rules)

- Write what the original 1.15.40.0 writes, in its order and formats (§13.1–§13.6).
- Keep unknown attributes and child elements of every element above and write them back
  (`AGENTS.md` §5.1); e.g. a 1.13.4.0 save carries `pricemultiplier`,
  `mechanicalpricemultipler` (sic), `StepsSinceSpecialsUpdated` on `<location>` (observed):
  the 1.15.40.0 reader takes `pricemultiplier` case-insensitively and ignores the other two.
  Abyssal reads what the original reads and preserves the rest verbatim; the original would
  drop them on its next save, which is harmless.
- Keep event identifiers that name no loaded event prefab in the stored lists (the original
  drops them on load); behaviour ignores them.
- Things the original recomputes on load (end location parameters, portrait ids, proximity
  timers, the before-end flag) are recomputed the same way, not stored.

## 14. Map screen (data view only)

Only what the data needs to explain; the map screen's layout, drawing, view, hover overlay,
selection and animations are specified in `campaign-ui/01-campaign-map.md` (applied
2026-12-21).

- Locations are drawn only where discovered; fog of war is cleared around visited locations.
- Connections show passed / not passed (sprites from the map parameters), locked gates, and
  icons for beacon stations, hunting grounds and missions; the crack lines of §4.15.
- A location's icon comes from its displayed type (§7); the type change icon shows a pending
  or recent change with the last change message as tooltip.
- The parameters' client attributes (`MinZoom`, `MaxZoom`, `MapTileScale`, `LocationIconSize`,
  `LocationConnectionWidth`, colours, `MapPixelsPerKilometer`, `<MapTile biome=…>`,
  `<ConnectionSprite>`, `<PassedConnectionSprite>`, `<FogOfWarSprite>`,
  `<CurrentLocationIndicator>` / `<LocationIndicator>`, `<SelectedLocationIndicator>`,
  `<DecorativeGraphSprite>`, `<MissionIcon>`, `<TypeChangeIcon>`) are drawing inputs only.
- The map editor's "Generate" button (debug builds) reseeds and regenerates in place; not
  reproduced.

## 15. Test plan

### 15.1 Unit tests with hand-written fixtures

Fixtures written by us: a parameters file with a small map (e.g. width 1200, height 300,
3 zones, interval 200,100, variance 0,0 so positions are exact), three biomes (one end biome
with 2 end locations), 4–6 location types (counts, a positioned type, a forced name, a
`Deny` gate type, a namefile-less name pool), two factions, two level parameter sets per type
and biome, an English text file with a handful of `LocationName.*` and `LocationNameFormat.*`
keys.

- zone width with integer division; `zone(x)` and the biome lookup clamp (§3.2).
- difficulty formula for `m` = 0.6, 1, 1.6, 10 and the clamps (§3.3).
- random location type: candidate filter, first-matching weight, numeric-id order (§3.4).
- names: unused filter, `Next()` mod, format draw present/absent, forced names, raw names
  (§3.5); draw counts.
- counted types: exclusive max, min = max, comma warning, min-only settings (§2.2, §4.4).
- graph clean-up on hand-built graphs (bypassing the Voronoi step): short connections, close
  locations, duplicates including the self-loop case, gate choice with `GateCount` 1 and 2,
  crossing removal sparing the last zone, dead-end fix, orphans (§4.7–§4.16).
- gate retyping tiers and forced gate types (§4.17–§4.18).
- level data: seeds, size rounding (truncation), float lerp, beacon/hunting draws, the
  parameter choice filters including transition and end biome (§5).
- start: start-neighbour conversion, difficulty-0 rule only for endings = 0 and Low/Medium,
  tutorial type (§6.1).
- type change probability with each requirement and modifier kind; pending changes;
  `RequiredDurationRange` max exclusive (§9.4).
- world step bookkeeping order (§10.4), transition table (§10.3), end of campaign (§10.6).
- save writer: exact attribute order and value formats on a fixture map; reader: every legacy
  path of §13.5 with small hand-written XML; round trip preserves unknown attributes.

### 15.2 Seed parity (needs the install and a working Voronoi generator)

1. For a set of seeds (`a`, empty, `bGkV2dbh`, 8 random 8-character seeds) and each world
   hostility, generate with Abyssal (client mode) and compare against `<map>` elements
   written by the original: start a new single-player campaign with that seed (tutorial off
   and on, with and without Home & Harbor), quit at the first outpost, read the save. Compare
   everything except the unsynced fields (§6.3 last paragraph), stores, missions and hires.
2. The same seeds through a dedicated server (multiplayer campaign save) to check the server
   variant (§6.2).
3. The synced stream's state after generation: compare the first values of a probe draw
   (`tools/parity-probe`, `random.md` §9.4) after `new Map` in the original.
4. Load the original saves in Abyssal and write them back: the `<map>` element must be
   identical apart from the documented recomputed values; then load Abyssal's output in the
   original (manual check).

### 15.3 Checks already done against the observed save

Inflated read-only copy of the single-player save on this machine (1.13.4.0, seed `bGkV2dbh`,
`WorldHostility` Medium, tutorial off, first round): 119 locations, 180 connections, 8 locked
gate connections (2 per border for borders 1–4, none into zone 6), gate difficulties 15, 35,
50, 65; every location's biome equals the biome of `zone(x)`; every non-gate connection
difficulty and location difficulty follows §3.3 except the start location and its connection
(0, §6.1 step 5) and the end connection (§16 item 1); every level seed follows §5.1/§5.2,
including a renamed location whose seed keeps its old name (`LocationName.generic.39135` for
a `City` named `LocationName.city.31`) and the end locations' forced name
(`…eyeofeuropa54`); all 299 initial depths follow §5.1/§5.2 with `SH` and the game's MT;
128 of 180 connection sizes follow §5.2 from the final positions and the other 52 are
narrower (stale length, §4.6). These become `#[ignore]` tests that read the user's save path
from an environment variable (no save data in the repository).

## 16. UNVERIFIED

1. **End connection difficulty.** The reference sets 100 (§4.23 step 6); the observed
   1.13.4.0 save has 99.9 (the end biome's adjusted max) for the end connection and its level.
   Check: start a new 1.15.40.0 campaign and read the end connection's `difficulty`.
2. **Client vs server generation** (§6.2): derived from the client-only crack-line draws.
   Check: generate the same seed in single player and on a dedicated server where §4.14 adds a
   connection, compare the `<map>` elements.
3. **Voronoi output** (§4.5): equality of edge order and float coordinates with the original
   generator, owned by `level-generation.md`. Check: dump the edges for the vanilla site set
   of a seed with the probe.
4. **Identifier order** (§2.7): invariant-mode case-insensitive comparison as upper-cased
   ordinal; only matters for identifiers differing in non-letter characters vs letters
   (`_`, digits). Check with the probe: sort `a_b`, `aa`, `aB`, `a-b`.
5. **Language-dependent draws** (§3.5): with a mod giving a type formats in one language only,
   confirm the map differs between languages. Check: two campaigns with the same seed in two
   languages under such a mod.
6. **Float text** (§13.6): exact text of non-trivial `PriceMultiplier` values and special
   values. Check: set a price multiplier by event, save, read.
7. **Mission unlocks during generation** use no synced draws besides the identifier/tag pick
   (§3.8). Check: probe draw after `new Map` with a modded type that has mission
   identifiers.
8. (Removed: the first outpost level's mirror flag is overridden by level generation, §5.4;
   settled from the reference.)
9. **Border sites and 1.13.4.0** (§4.3, found by the implementation's install test). The
   observed 1.13.4.0 map (§15.3) is reproduced exactly — all 119 positions in list order, 180
   connections, names, biomes, gates, factions, difficulties, level seeds, parameter sets and
   depths — only **without** the border sites of §4.3 and without the counted-type draws of
   `uusi-turcu` and `newiapetus` (the save has no such locations, so 1.13.4.0 content lacked
   them). With the border sites, the 20 locations near zone borders differ. Either 1.15.40.0
   added the border sites after 1.13.4.0 or §4.3 is wrong. Check: dump a new 1.15.40.0
   campaign's map for a seed and compare the locations near x = k × 1333.
10. **Retyped gate types** (§4.17). In the same reproduction, 3 of the 4 retyped gates have
    other types in the save (Research, Mine, Research where §4.17 gives Mine, Outpost,
    Outpost); names and everything drawn later agree, so one draw per retyped gate is right,
    but no ordering (numeric id, identifier, either direction) or weighting of the candidates
    explains the saved picks. May be a 1.13.4.0 content difference. Check: the same 1.15.40.0
    dump as item 9, comparing gate locations' types.
11. **Outpost level sizes in 1.13.4.0.** Every outpost level of the observed save is square
    (`40000,40000`; end locations `60000,60000`), unlike §5.1 with the 1.15.40.0 parameter
    sets (e.g. `coldcavernsoutpost` height 30 000). Presumably older parameter sets; initial
    depths match. Check: the 1.15.40.0 dump of item 9.

## 17. Decisions for the user

**Decided 2026-12-21 by the coordinator on the user's standing instruction:** item 1 (a),
item 2 (reproduce both). Item 3 is a licence question; the user decided it (see item 3).

1. **Unsynced factions at generation** (§6.3). In the original the factions and secondary
   factions of retyped locations are drawn from the non-reproducible stream, so two original
   runs with the same seed differ there. Options: (a) Abyssal draws them from its own
   unsynced stream too and parity tests ignore those fields (recommended: same distribution,
   honest about the original); (b) draw them from a deterministic stream seeded by the map
   seed (reproducible in Abyssal, matches no original run more than (a)).
2. **Client vs server map** (§6.2). Recommended: reproduce both — single-player generation
   makes the client's crack-line draws, Abyssal as a dedicated server does not — so a seed
   gives the same map as the matching original mode.
3. **Voronoi code licence** (shared with `level-generation.md`). The original's Voronoi file
   is a C# port of Steven Fortune's sweep (with later C++/Java/C# ports) under a permissive
   "permission to use, copy, modify and distribute … provided this notice is included"
   licence, not one of MIT/BSD/Zlib named in `AGENTS.md` §2.2. Bit-exact edges are easiest
   with a close port of that algorithm with the notice kept in `THIRD_PARTY_NOTICES.md`;
   otherwise a clean-room implementation must reproduce its event order and float rounding.
   Decide together with the level generation spec.
   **Decided by the user 2026-12-21** (`level-generation.md` §31 item 1 (b)): the third-party
   solver is ported closely with its notices (`crates/abyssal-core/src/voronoi/`).

## 18. Coordination

- `level-generation.md`: owns the Voronoi generator (§4.5 needs edges with identical order
  and float coordinates; minimum site distance 0.5; sites as doubles), the level parameter sets
  and everything after a `LevelData`. This spec owns `LevelData` construction (§5), the seed
  strings, difficulty, size, depth, beacon, hunting grounds and the parameter choice (§5.3),
  including its reseed of the synced stream.
- Save format spec: owns the session root and the campaign element; `<map>` is §13.
- `campaign-setup.md` §2.5: an empty seed is valid (§2.6 here); the start of a campaign
  continues at §6.1.
- Missions/events specs: initial missions, automatic missions, mission-driven type changes,
  discovery from missions, event history fields of `LevelData`.
- Outpost generation spec: population, taken items, killed characters, forced outpost
  parameters, store identifiers from outpost parameters, the start outpost seed
  (`random.md` §6.1, `initial-supplies.md` §4).

## 19. Implementation status (Abyssal, 2026-12-21)

`crates/abyssal-world/src/map/` (implemented from this spec only):

- `content.rs`: §2 inputs — map parameters (incl. `RadiationParams`), location types (area
  settings with the legacy attributes, gates, factions, names, `ChangeTo` rule/modifier
  counts), biomes, the choice fields of level parameter sets (document-order clamps),
  factions (through `abyssal-content`), outpost end indices; numeric ids with the collision
  bump; identifier order (§2.7). `MapContent::from_reports` reads the load reports.
- `names.rs`: §3.5 (pools from English keys, unused filter, `Next() mod`, formats from the
  current language only, forced and raw names); `MapTexts` over `TextStore`s.
- `rules.rs`: §3.3, §3.4, §3.6, §3.7, §3.8 (the pick; `missions.rs` `settle` unlocks it at
  the end of generation, loading or a type change), §4.15 draw counts.
- `missions.rs` (2026-12-22): available and selected missions per location, their world step
  (§10.4 step 1) and `<missions>` (§13.2); `missions.md` "Implementation status".
- `level_data.rs`: §5.1–§5.3 (`initial_depth` is shared with the parity test).
- `generate.rs`: §4.1–§4.23 and §6.1, client and dedicated-server variants (§17 item 2);
  unsynced draws on a caller-supplied stream (§17 item 1 (a)); the Voronoi solver is
  `abyssal_core::voronoi` (§17 item 3), end points rounded to float here.
- `save.rs`: §13 load (all steps of §13.5 incl. legacy forms) and write (§13.1–§13.6), with
  unknown attributes/children and unchanged value text kept; legacy attributes
  (`endlocation`, `discovered`, `killedcharacters`, `basename`, `changetimer…`,
  `EventsExhausted`) are migrated, not kept (save-format.md §12.5); map `version` written as
  the higher of 1.15.40.0 and the loaded stamp (save-format.md §12.6).

Choices where this spec is silent (to confirm with item 9's dump): a new location's format
index is 0 (observed for forced names); `LastTypeChangeMessage` is written as empty text when
there is none; `eventhistory`, `nonrepeatableevents` and `FinishedEvents` only when
non-empty (observed); `discovered` is written as `trackedvisitedemptylocations="true"
indices=…` and `visited` as `indices` plus `visitedRemotelyIndices` when non-empty
(observed); §13.5 step 6 uses k = 0…missing − 1 and copies the first end location's name;
§4.23 step 6 gives the new connections the end location's biome; §4.18 "has counts" = any
area setting with counts; §6.1 step 3 keeps the faction when no faction has `startoutpost`;
§5.3 step 3 takes transition sets that **name** the biome (as `level-generation.md` §2.3
step 4; differs from "allow" only for an `any` transition set, none in vanilla).

Tests: unit tests in `map/tests.rs` and `map/generate_tests.rs` (§15.1: zones, difficulty,
random type and faction, names and draw counts, counted types, graph clean-up on hand-built
graphs, gates with `GateCount` 1 and 2, last-zone crossings, dead ends, orphans, gate
retyping tiers, forced gate types, level data and parameter choice, the start rules, save
layout, legacy reads, round trips). Install tests (`tests/map_install.rs`, `#[ignore]`,
`ABYSSAL_GAME_DIR` and `ABYSSAL_SAVE_DIR`; the save is read from a copy): all 299 initial
depths of the observed save; load → write → load of the observed map; generation of 11 seeds
× client/server × with/without Home & Harbor; the observed seed reproduced as in §16 item 9.

Progression (2026-12-21, campaign chain step 1b): `crates/abyssal-world/src/map/type_change.rs`
(§9.4: `<ChangeTo>` rules and modifiers parsed into `LocationTypeDef::change_rules`, the
probability with the original's breadth-first distance walk and its quirks, pending changes
with the int range, proximity timers keyed (rule, modifier), applying a change with
`rules::change_type`), `crates/abyssal-world/src/campaign/transition.rs` (§10.1 selection,
§10.2, §10.3 map effects incl. move to the next location and set location; the selected
connection stays set after a move, as in the original), `campaign/world_step.rs` (§10.4 steps
1–7, specials after the steps, §12 radiation step), `campaign/reputation.rs` (§9.1 faction
recovery; factions now carry `reputationrecoverythreshold` / `reputationrecoveryperworldstep`).
Stores (§9.2) were done with `store.md`. The session writes `currentlocationconnection` from
the next level, else from the loaded connection level when the current location has no
outpost (the original's map save rule). Tests: `campaign::tests` (transition table, map
effects, world steps with a type change after its delay, recovery), `tests/campaign_rounds.rs`.

Mission-driven pending type changes advance and apply since 2026-12-22 (kept as they are when
the mission's prefab is missing). Automatic missions in the world steps (§10.4 step 5): `map/automatic.rs`,
since 2026-12-22. The campaign end (§10.6): `campaign/ending.rs`, since
2026-12-22. Teleports: `campaign-ui/01-campaign-map.md` §3.5. Not implemented yet: hires (§9.3). Map screen: `campaign-ui/01-campaign-map.md` status. The level data and
parameter choice duplicate `level/data.rs` and `level/params.rs` (written in parallel from
`level-generation.md`); to be merged.

## Ledger notes (applied 2026-12-21)

- `Barotrauma/BarotraumaShared/SharedSource/Map/Map/Map.cs` → studying, source reference:
  "Map generation from seed, start, selection, world steps, discovery/visits, save/load.
  (spec: docs/specs/campaign-map.md §4, §6, §8, §10, §13)"
- `Barotrauma/BarotraumaClient/ClientSource/Map/Map/Map.cs` → studying: "Crack lines drawn from
  the synced stream (generation parity); map screen drawing not specified yet.
  (spec: campaign-map.md §4.15, §14)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Map/Location.cs` → studying (keep the existing
  TakenItem note): "Location record, names, type change, factions, stores data, save/load.
  (spec: campaign-map.md §3.5–§3.8, §7, §9, §13.2, §13.5)"
- `…/Map/Map/LocationType.cs` → studying: "Prefab fields, area settings, random type, names.
  (spec: campaign-map.md §2.2, §3.4, §3.5)"
- `…/Map/Map/LocationTypeChange.cs` → studying: "(spec: campaign-map.md §9.4)"
- `…/Map/Map/LocationConnection.cs` → studying: "Stale length. (spec: campaign-map.md §4.6)"
- `…/Map/Map/MapGenerationParams.cs` → studying: "(spec: campaign-map.md §2.1)"
- `…/Map/Map/MapLocationTypeGenerator.cs` → studying: "Counted, positioned and forced types.
  (spec: campaign-map.md §4.4, §4.18–§4.22)"
- `…/Map/Map/Radiation.cs`, `…/Map/Map/RadiationParams.cs` → studying: "(spec:
  campaign-map.md §12)"
- `…/Map/Levels/LevelData.cs` → studying: "Construction, seeds, save/load. (spec:
  campaign-map.md §5, §13.4)"
- `…/Map/Levels/LevelGenerationParams.cs` → studying: "Parameter choice only. (spec:
  campaign-map.md §5.3)"
- `…/Map/Levels/Biome.cs` → add to notes: "Zones, end biome. (spec: campaign-map.md §2.3)"
- `…/GameSession/GameModes/CampaignMode.cs` → studying: "Random faction, transitions, world
  steps per round, end of campaign. (spec: campaign-map.md §3.7, §10)"
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/SinglePlayerCampaign.cs` →
  studying: "New campaign, first level, transitions. (spec: campaign-map.md §5.4, §10.3)"
- `…/GameSession/HireManager.cs` → studying: "(spec: campaign-map.md §9.3)"
- `…/GameSession/Data/Factions.cs` → add to notes: "Faction fields used by the map, recovery
  per world step. (spec: campaign-map.md §2.4, §9.1)"
- `…/Prefabs/PrefabCollection.cs` → add to notes: "Ordered enumeration sorts location types
  and biomes by identifier (inverted type check). (spec: campaign-map.md §2.7)"

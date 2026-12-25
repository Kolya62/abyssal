# Outpost generation (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79 (.NET 8 runtime). Covers how the
game builds an outpost (and an alien ruin, which uses the same generator) from outpost-module
`.sub` files by seed: the generation parameters, module data, module selection and
attachment, loading the modules into one submarine, overlap resolution, hallways, door and
gap clean-up, entity ids, placing the outpost in the level, docking the player sub at round
start, powering the outpost up, and spawning the outpost NPCs. Seed parity is the goal: every
draw from the synced stream is listed in order (§19).

Written in our own words from the reference source and the install's data; no code, comments
or code-only identifiers copied. XML element/attribute names and content identifiers are
data-format facts. "Derived" = follows from reading the source; nothing here has been checked
against the running game yet (UNVERIFIED items: §23).

Related specs: `random.md` (generators, `Range`, `GetRandom`, weighted pick, `Randomize`,
reseeds), `submarine-format.md` (`.sub` loading, id remaps §4, recentring §5, outpost post-load
flags §6.4), `docking-port.md` (dock/lock), `hull-water.md` §4.3 (gap linking, linked-hull
order), `character-info.md` (character infos, jobs, ID cards, job items), `ai-human.md` (NPC AI,
idle behaviours), `level-generation.md` (level stages, ruin slots, mirroring),
`level-ruins-wrecks.md` (ruin placement, entrance waypoints, crush depth, wrecks, beacons), `campaign-setup.md` /
`initial-supplies.md` (round start, outpost supplies), `xml-reading.md` §4.8 (MD5 32-bit hash).

`SH(x)` = the game's string-to-seed hash `StringToInt` (`random.md` §4.1). "Synced" = the
server-and-client stream (`random.md` §3.1).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Map/Outposts/OutpostGenerator.cs` (generator, placed module record, hallways, door
  locking, ladders, power-up, NPC spawning, commander)
- `S/Map/Outposts/OutpostGenerationParams.cs` (parameters, module counts, NPC collections)
- `S/Map/Outposts/OutpostModuleInfo.cs` (module data in `.sub` files, gap sides)
- `S/Map/Outposts/NPCSet.cs`, `S/Characters/HumanPrefab.cs` (NPC prefabs, item sets)
- `S/Map/Outposts/ExtraSubmarineInfo.cs` (beacon/wreck data, only to delimit scope)
- `S/Map/Levels/Ruins/RuinGenerator.cs`, `S/Map/Levels/Ruins/RuinGenerationParams.cs`
- `S/Map/Levels/Level.cs` (`Generate` order, `CreateOutposts`, `HasStartOutpost`,
  `HasEndOutpost`, `GenerateRuin`, `SpawnNPCs`, power-up call, `CreateWrecks` /
  `CreateBeaconStation` openings only)
- `S/Map/Levels/LevelData.cs` (`GetSuitableOutpostGenerationParams`,
  `OutpostGenerationParamsExist`, forced outposts)
- `S/Map/Map/LocationType.cs` (forced params, outpost team, hidden subcategories,
  module location-type alias), `S/Map/Map/Location.cs` (population fields, outpost hook)
- `S/Map/Submarine.cs` (constructor with entity loader, hidden position, recentring,
  `RepositionEntities`, faction layers, `SetOutpostTeam`), `S/Map/SubmarineInfo.cs`
  (module info, outpost tags, unnamed sub name), `S/Map/MapEntity.cs` (`LoadAll`,
  `RemoveIfLinkedOutpostDoorInUse`), `S/Map/Gap.cs` (`UpdateHulls`), `S/Map/Hull.cs` (module
  tags, room names), `S/Map/WayPoint.cs` (ladder interval), `S/Items/Components/Door.cs`
  (`UseBetweenOutpostModules`), `S/Items/Components/DockingPort.cs`
  (`GetSubPositionForDockingFromBelow`)
- `S/GameSession/GameSession.cs` (`PlaceSubAtInitialPosition`, docking-port extension, NPC
  spawn call, sub-editor module test), `C/GameSession/GameModes/TestGameMode.cs`
- `S/Events/EventActions/SpawnAction.cs` (spawn point choice, position offset)
- `S/ContentManagement/ContentFile/SubmarineFile.cs` (file numeric id),
  `S/ContentManagement/ContentFile/OutpostConfigFile.cs`
- `S/Utils/ToolBox.cs`, `S/Extensions/IEnumerableExtensions.cs`, `S/Utils/Rand.cs`
- `L/Utils/MathUtils.cs` (segment/rectangle tests, near-equality), `L/Utils/ToolBoxCore.cs`
  (MD5 hash), `L/Extensions/EnumExtensions.cs`, `Libraries/XNATypes/Rectangle.cs`,
  `Libraries/XNATypes/Vector2.cs` (MIT, Mono.Xna: `Intersects`, `Inflate`, `ToPoint`)
- .NET 8 runtime (MIT, tag `v8.0.0`): `System/Collections/Generic/ArraySortHelper.cs`,
  `List.cs`, `Array.cs` (introsort, §2.4.1); `System.Linq/.../OrderedEnumerable.cs` and
  `OrderedEnumerable.SpeedOpt.cs` (stable `OrderBy`/`ThenBy`, key evaluation, §6.4)
- Install data (read only, 1.15.40.0): `Content/Map/Outposts/OutpostGenerationParameters.xml`,
  `Content/Map/RuinConfig.xml`, `Content/NPCPrefabs/*.xml`, `Content/Map/locationTypes.xml`,
  all 160 active `OutpostModule` and 13 `Outpost` files of `Vanilla.xml` (survey §2.6)

---

## 1. Scope

| Structure | Built by | Owner spec |
|---|---|---|
| Full outpost of an **outpost level** (campaign location) | this generator, from modules | this spec |
| Start/end outpost of a **connection level** | a pre-built "entrance" outpost file (§3.3) unless the params ask for a full outpost | this spec (choice), `submarine-format.md` (loading) |
| Pre-built outposts (`OutpostFilePath`, tutorial, Uusi-Turcu, New Iapetus, PvP, fallback) | loaded as one `.sub` | this spec (choice), `submarine-format.md` |
| **Alien ruins** | this generator with ruin parameters (§3.4) | this spec (generator); `level-ruins-wrecks.md` §2 (params pick, position, flip, cell removal, waypoints) |
| Wrecks, beacon stations | pre-built `.sub` files picked by the level generator; never this generator | `level-ruins-wrecks.md` §3–§7 (pick, placement, Thalamus, corpses, beacon) |
| Docking-port extension under the airlock | a module file loaded as its own sub at round start (§16.3) | this spec |

Home & Harbor (DLC): a location may carry an outpost-loading hook that replaces generation
(§4 step 2). Vanilla never sets it; the DLC behaviour is out of scope here (phase 8).

---

## 2. Data

### 2.1 Generation parameters (`OutpostConfig` / `RuinConfig` content)

Content types: `OutpostConfig` files (root `OutpostGenerationParameters`, children
`OutpostConfig`) and `RuinConfig` files (root `RuinGenerationParameters`, children
`RuinConfig`). Each child is one prefab with an `identifier`; prefabs have a numeric id
(`xml-reading.md` §4.8) used for sorted random picks. Ruin parameters are a separate
collection of the same shape plus `ismissionready`.

Attributes (case-insensitive names; defaults in brackets):

| Attribute | Default | Meaning |
|---|---|---|
| `identifier`, `name` | —, identifier | |
| `allowedlocationtypes` | empty | location type identifiers; empty = any. Stored as given (an `any` entry is kept) |
| `allowedgamemodes` | empty | game mode preset identifiers; empty = all |
| `leveltype` | none | `LocationConnection` or `Outpost`; invalid → error, attribute ignored |
| `forcetoendlocationindex` | −1 | campaign map end locations (campaign-map spec) |
| `preferreddifficulty` | −1 | used by ruin param weighting (`level-generation.md`) |
| `totalmodulecount` | 10 | target module count |
| `appendtoreachtotalmodulecount` | true | fill with generic (`none`) modules |
| `minhallwaylength` | 200 | min distance used when pushing modules apart |
| `alwaysgeneratehallways` | true | offset every door-to-door join by `minhallwaylength` (§10.4) |
| `alwaysdestructible`, `alwaysrewireable`, `allowstealing` | false | post-load flags (`submarine-format.md` §6.4; §13) |
| `enableaitargetforallstructures` | false | AI target hook (AI spec) |
| `spawncrewinsideoutpost` | true | crew spawn choice (campaign spec) |
| `lockunuseddoors` | true | §12.6 |
| `removeunusedgaps` | true | §12.6 |
| `drawbehindsubs` | false | §12.7 |
| `minwaterpercentage`, `maxwaterpercentage` | 0, 0 | §12.9 |
| `replaceinradiation` | empty | params identifier used when the location is critically irradiated |
| `alwaysshowstructuresonsonar` | false | sonar hook |
| `outpostfilepath` | empty | content path of a pre-built outpost |
| `outposttag` | empty | use a pre-built outpost with this tag |
| `entrancetag` | empty | tag of the entrance outpost for connection levels (§3.3) |
| `generatefulloutpostinsteadofentrance` | false | §3.3 |
| `spawnnpcs` | true | §18 |
| `triggerevents` | empty | event identifiers (events spec) |

Children (element names case-insensitive):

- **`ModuleCount`** (one per entry, kept in file order): `flag` (else legacy `moduletype`) =
  module flag identifier; `count` [0]; `order` [0]; `mindifficulty` [0]; `maxdifficulty`
  [100]; `probability` [1]; `outpostsidetoattachto` [None; side flags, §2.2];
  `requiredownwardsvisibility` [false]; `requiredfaction` [empty]. The **first** entry is the
  initial (docking) module: if its probability is < 1 a warning is logged and it becomes 1.
  Any later entry with probability ≤ 0 only logs a warning.
- **`npcs`** (zero or more; each is one **NPC collection**): each child is either a reference
  (`from` = NPC set identifier, `identifier` = NPC identifier inside it) or, when `from` is
  absent, an inline human prefab (same attributes as an NPC set entry, §2.4). Every child also
  has `faction` [empty], `factiontype` [`Either`; `Primary`, `Secondary`], `spawnpriority`
  [0]. See §2.4.1 for the order the entries end up in.

### 2.2 Module data in a module `.sub` file

A module is a `.sub` listed as `OutpostModule` content whose root `type` is `OutpostModule`
(`submarine-format.md` §1.2; any other type → the file is ignored as a module). Root
attributes read for the module:

| Attribute | Default | Notes |
|---|---|---|
| `flags` (else legacy `moduletypes`) | empty | identifier list, normalised below |
| `allowattachto` | empty | identifier list, normalised below |
| `allowedlocationtypes` | empty | identifier list, kept as given |
| `maxcount` | 100 | max instances of this file in one outpost |
| `commonness` | 10 | weight in module picks |
| `gappositions` | None | sides with connection gaps (written by the editor) |
| `canattachtoprevious` | Right, Left, Top, Bottom | which of the module's own sides may join the module it attaches to |

Also used: root `outposttags` (pre-built outposts, §3.3/§4), `layerhiddenbydefault`
(`submarine-format.md`), `gameversion` (legacy upgrades while loading, §10.1).

**Sides** are a flag set: Right = 1, Left = 2, Top = 4, Bottom = 8, None = 0. Parsed as a .NET
flags enum string ("Right, Left, Top"); unparsable → default. "Has side s" for s = None is
always true (flag test with 0), which matters only in the error path of §9 step 4.

**Flag normalisation** (identifiers compare case-insensitively): the result is an ordered set
built by: if the list contains `hallwayhorizontal`, add it (and `ruin` if present); same for
`hallwayvertical`; if the list is empty, add `none`; then add every listed flag in order,
skipping `none` when the list has more than one entry (duplicates ignored). So a module never
has an empty flag set; an unflagged module has `{none}`.

**Allow-attach-to normalisation**: empty list → `{any}`; else the listed entries, skipping
`any` when there is more than one.

**Location-type rules** for a module and a location type T (T may be absent):

- *generic*: the allowed list is empty or contains `Any`.
- *allowed in T* (lenient): T absent → yes; generic → yes; else T's identifier is in the list,
  or T has a module alias (`UseOutpostModulesOfLocationType`) that is in the list.
- *allowed specifically in T* (strict): T absent → yes; else T's identifier or alias in the
  list (generic modules do **not** qualify unless they list T).

**Can attach to** (candidate C after previous module P): C's allow list is `{any}` (or empty)
→ yes; else yes iff any entry of C's allow list is among P's flags. Only C's list is checked.

### 2.3 Module file list and its order

All `OutpostModule` files of all enabled packages are collected and **sorted ascending by
the file's numeric id** = the MD5-based 32-bit hash of `xml-reading.md` §4.8 applied to the
file **name without extension, case preserved** (not lowercased; no collision fix). Ties keep
package/file order (stable sort). If two files have the same numeric id, generation throws an
exception (the outpost is not generated; round start fails). Each generation run re-reads the
module infos from these files (fresh data, no state carried between runs).

**Available modules** for a parameter set, in that order:
- outpost parameters: every module whose flags do **not** contain `ruin` (exactly; e.g.
  `ruinvault` modules stay available but are never requested by vanilla outposts);
- ruin parameters: modules whose flags contain `ruin` or any flag named by one of the
  parameter set's module counts.

### 2.4 NPC sets and human prefabs

`NPCSets` files: root with `npcset` children (`identifier`), each holding NPC entries
(`npc` elements). An entry is a **human prefab** (numeric id from its identifier) with the
NPC set's identifier attached. Attributes used here (defaults): `identifier`; `job` [`any` =
random job]; `commonness` [1]; `healthmultiplier`, `healthmultiplierinmultiplayer`,
`aimspeed`, `aimaccuracy`, `skillmultiplier` [1]; `experiencepoints`, `basesalary` [0];
`salarymultiplier` [1]; `tags`, `moduleflags`, `spawnpointtags` (comma lists, split without
trimming); `requirespawnpointtag` [false]; `campaigninteractiontype` [`None`; `Store`,
`Crew`, `Upgrade`, `PurchaseSub`, `MedicalClinic`, …]; `storeidentifier` (`;`-separated,
trimmed); `behavior` [`Passive`; `StayInHull`, `Patrol`]; `hearing` [1]; `reportrange`,
`findweaponsrange` [+∞]; `preferredoutpostmoduletypes` (identifier list); `faction`, `group`;
`allowdraggingindefinitely`. Children: `itemset` (`commonness` [1]; `item` children,
recursive) and `character` (custom info, `commonness` [1]).

Lookup by (set, NPC id): the first NPC with that identifier among all sets with that set
identifier, in collection order; missing → error naming the content package, entry skipped
(it yields nothing).

**Merchant/clerk roles** are data only here: `campaigninteractiontype` and
`storeidentifier` are carried to the spawned NPC (§18.6) for the campaign/store specs.

#### 2.4.1 Order of an NPC collection (compatibility-critical)

Entries are appended in file order and the whole list is **re-sorted after every append**
with .NET 8 `List.Sort` (introsort, **unstable**) by spawn priority, highest first (the
comparison returns the sign of "b's priority minus a's priority"). Abyssal must reproduce
the exact algorithm, because the order decides which NPCs exist when the population is
capped and the order of synced draws (§18):

- length ≤ 1: nothing. Otherwise depth limit = 2 × (⌊log2 n⌋ + 1).
- Loop on a range of size m: m = 2 → compare-swap (0,1); m = 3 → compare-swaps (0,1), (0,2),
  (1,2) in that order; 4 ≤ m ≤ 16 → insertion sort (shift while the new element compares
  strictly less); m > 16 with depth 0 → heap sort; else depth − 1, partition, recurse into the
  right part, continue the loop on the left part.
- Compare-swap (i, j): swap only when comparing i with j gives > 0.
- Partition of a range [0, hi]: middle = hi / 2 (integer); compare-swap (0, middle), (0, hi),
  (middle, hi); pivot = value at middle; swap middle with hi − 1; left = 0, right = hi − 1;
  repeat: advance left (pre-increment) while its element compares < pivot; move right
  (pre-decrement) while pivot compares < its element; stop if left ≥ right, else swap them;
  finally swap left with hi − 1 if different; the pivot index is left.
- Heap sort (1-based heap over the range): build by sifting down nodes n/2 … 1; then for i = n
  … 2 swap first with i-th and sift down within i − 1. Sift-down of node i: take its value d;
  while i ≤ n/2: child = 2i, use child + 1 if it exists and child compares < child + 1; stop if
  d does not compare < child; move child up; finally store d.

Resulting vanilla orders (derived with a model of the above; UNVERIFIED, §23) — entry
numbers are file positions (0-based) inside the `npcs` element:

- `outpost`: 0, 3, 6, 7, 1, 4, 8, 12, 13, 14, 11, 9, 10, 5, 18, 17, 2, 20, 16, 19, 15, 23, 26,
  21, 22, 25, 24.
- `miningoutpost`: 0, 3, 6, 7, 1, 4, 8, 9, 12, 13, 10, 11, 19, 2, 15, 16, 17, 14, 5, 18, 23,
  27, 20, 22, 21, 26, 25, 24.
- `researchoutpost`: 0, 3, 6, 7, 1, 4, 8, 14, 12, 13, 9, 10, 11, 17, 2, 18, 5, 15, 19, 16, 20,
  24, 28, 21, 23, 22, 27, 26, 25.
- `militaryoutpost`: 0, 4, 8, 9, 1, 5, 10, 14, 2, 6, 15, 12, 11, 13, 22, 20, 17, 18, 7, 16,
  19, 3, 21, 26, 30, 23, 25, 24, 29, 28, 27.
- `city`: 0, 5, 11, 12, 1, 2, 6, 7, 13, 18, 19, 15, 16, 20, 17, 14, 21, 10, 28, 8, 22, 25, 26,
  9, 24, 3, 4, 23, 27, 33, 38, 29, 32, 31, 30, 37, 36, 35, 34.
- `uusiturcu` (15 entries, insertion sort only, stable): 0, 1, 4, 5, 6, 7, 8, 9, 10, 2, 3, 11,
  12, 13, 14.
- `newiapetus`: 0, 1, 4, 5, 6, 10, 7, 9, 8, 11, 2, 3, 14, 12, 13, 15, 17, 19, 16, 18.
- `tutorialoutpost`: file order (all priority 0, ≤ 16 entries).

### 2.5 Location type attributes used

`hasoutpost` [true], `outpostteam` [FriendlyNPC], `forceoutpostgenerationparams` [none],
`UseOutpostModulesOfLocationType` [none], `hideentitysubcategories` [none],
`ReplaceKilledCharactersAfter` [5]; population thresholds and the critical-radiation test
belong to the campaign spec. Vanilla: `None` has no outpost; `Abandoned` and `EndLocation`
use outpost team `None`; `Abandoned` hides entity subcategories `abandonedhuman`,
`abandonedmonster`; `TutorialOutpost`, `uusi-turcu`, `newiapetus` force parameter sets.

### 2.6 Vanilla survey (1.15.40.0)

- 160 module files (`Vanilla.xml` lists 162 `OutpostModule` entries, but two ruin dead ends,
  `Alien_DeadEndL/R`, are inside an XML comment; checked by the install test
  `outpost_install::vanilla_survey`): 37 ruin modules (two of them the commented-out dead ends) (`ruin`, `ruinvault`, `RuinEntrance`, `RuinWorkshop`,
  `RuinShrine`, `RuinMaze`, ruin hallways), 2 docking-port extensions, 3 end-outpost modules,
  the rest normal and abandoned outpost modules. No module contains a hidden item container
  (so the per-load hidden-container generator of `submarine-format.md` §3.3.1 never draws).
- Hallway modules: `test_HallwayModuleHorizontal/Vertical` (generic, allow-attach `any`,
  **commonness 0**), `HallModuleHorizontal/Vertical_Abandoned` (abandoned only, 10), alien
  ruin hallways (`ruin`, 10). Normal outposts therefore always use the zero-weight test
  hallways (a weighted pick of one zero-weight candidate still returns it, §7.1).
- 14 outpost parameter sets (checked by the install test): `fallback` (6 modules, appends fillers), `outpost`,
  `miningoutpost`, `militaryoutpost` (13), `researchoutpost` (14), `city` (16) — all with
  `appendtoreachtotalmodulecount=false`, `minhallwaylength=200`,
  `alwaysgeneratehallways=false`; `abandonedoutpost` (6, no NPCs); `tutorialoutpost`,
  `uusiturcu`, `newiapetus` (pre-built files); `endoutpostentrance`, `endoutpostmid`,
  `endoutpostfinal` (one module each, full water, `leveltype` set); `colonypvp` (pre-built by
  tag `PvPOutpost`, game mode `pvp`). 15 ruin parameter sets (3–16 modules, hallway length 300,
  full water, `removeunusedgaps=false`); in most of them the **first** module count is `Ruin`
  (so the initial ruin module is a generic ruin module, not the entrance).
- Outpost files: only `Checkpoint_01` carries `OutpostEntrance`; `FallbackOutpost` carries
  `fallback`; three PvP outposts carry `PvPOutpost`.
- All vanilla module counts have count 1 except ruin `Ruin` entries; only `OptionalModule`
  has probability < 1 (0.1, city 0.3); `ClownModule`/`HuskModule` require factions; turret
  modules are edge modules (`Left`, `Right`, city also `Bottom` ×2) with downward visibility.

---

## 3. Callers and choice of parameters

### 3.1 Level outposts (`CreateOutposts`, inside level generation)

Runs after ruins and before wrecks/beacons (`level-generation.md` owns the stage order and
the equality value `Outposts` drawn right after this step and the tunnel-waypoint
obstruction pass).

1. Reseed the synced stream with the level seed (`random.md` §6.1).
2. Outpost files = all `Outpost` content files sorted by file numeric id (§2.3 rule),
   excluding tutorial outposts (files named as a tutorial's outpost path). If there are no
   outpost files, no outpost parameters and no forced parameters → error, no outposts.
3. Two passes i = 0, 1. Pass i is the **start** outpost when (i = 0) ≠ mirrored, else the end
   outpost. So a mirrored level generates the end outpost first (draw order changes with
   mirroring; outposts themselves are never flipped).
   - Start outpost exists when: a pre-selected start outpost exists; else, for non-outpost
     levels, only in the campaign, tutorial or sub-editor test game modes (client build; the
     level editor also qualifies) or the campaign (server build); and, if the start location
     is known, its type has an outpost. Outpost levels always have one (unless the type has
     none).
   - End outpost exists when pre-selected; never in outpost levels; else if the end location
     type has an outpost (unknown location → yes).
   - Pre-selected outposts: the level data's forced start/end outposts; else, for a location
     whose type forces parameters that name an `outpostfilepath`, that file (start always,
     end only for non-outpost levels), carrying those parameters.
4. `onlyEntrance` = level type is not `Outpost`.
5. If there is a pre-selected outpost and not (onlyEntrance and its parameters have an
   entrance tag): load it as a normal `Outpost` sub; every entity's original module index is
   0. No draws. Go to step 9.
6. If no outpost parameters exist at all (none loaded and none forced): legacy path — pick
   one outpost file with `GetRandom` (1 draw), load it as an outpost. Go to step 9.
7. Choose the parameters (§3.2), then the location type:
   location type = the location's type; if the location is unknown: `GetRandom` over all
   location types (prefab-sorted, 1 draw) and, if the parameters list allowed types, a second
   `GetRandom` over the types matching them (`any` matches all) — both draws happen.
8. Build:
   - onlyEntrance and the parameters do not ask for a full outpost: entrance (§3.3); the
     entrance sub carries the chosen parameters (its NPCs, §18; checked in the reference
     2026-12-21), as a pre-selected outpost carries its forced ones (step 4).
   - otherwise: `Generate` (§4) with the location if known (location-type variant if not),
     passing onlyEntrance and the level's "allow invalid outpost" flag.
   - Then every entity of the outpost whose prefab has a subcategory listed in the location
     type's `hideentitysubcategories` is disabled.
9. Placement, steering refresh, outpost waypoint ring, crush depth and interesting positions
   (§16.1 steps 1–11, all owned here), then: start outpost → team = start location type's outpost team for the outpost and its
   connected outpost parts (§16.4), sub name = start location's display name **in the active
   language**; end outpost likewise with the end location.

### 3.2 Choosing the parameter set

In this order (first that applies):
1. A mission of the current game mode forces parameters (mission-mode-specific identifier in
   mission mode if set, else the general one; first mission that has one) and a parameter set
   with that identifier exists.
2. The level data's forced parameters.
3. The location type's forced parameters, unless onlyEntrance and they name an
   `outpostfilepath`.
4. Otherwise `GetRandom` (prefab-sorted by numeric id, 1 draw) over the suitable sets:
   a. sets allowed for the current game mode preset (no game mode → all);
   b. of those, sets whose `leveltype` is absent or equals the level type;
   c. of those, sets whose allowed types contain the location type (location unknown → all of
      b); if none: sets allowing the location type's module alias; if none: sets with no
      allowed types; if none: error, use a.
   (If a. is empty the pick returns nothing and the next step fails with an exception —
   edge case only reachable with broken mods.)

### 3.3 Entrance outposts (connection levels)

When onlyEntrance and the parameters do not ask for a full outpost: entrance tag = the
parameters' `entrancetag`, default `OutpostEntrance`; load every outpost file's info (§3.1
order) and `GetRandom` among those with the tag (list pick, 1 draw when non-empty). None →
error and the legacy file `Content/Map/Outposts/Outpost.sub` (through the case-insensitive
resolver). The outpost is loaded as a normal sub and carries the chosen parameters. Vanilla:
always `Checkpoint_01`.

When the parameters do ask for a full outpost (`endoutpostentrance`), `Generate` runs with
onlyEntrance = true (§5.1: only the first module count is used).

### 3.4 Alien ruins

Level generation (owner `level-ruins-wrecks.md` §2.1) reseeds with `SH(level seed) + ruin index`,
picks ruin parameters and a location type, then calls `Generate` (§4) with the ruin
parameters, the location **type** only (no location: no faction filter, no difficulty filter
unless a forced difficulty is set) and onlyEntrance = false. Differences from outposts, all
inside this spec: available modules (§2.3), downward growth allowed (§8.1), no below-airlock
check (§11.1). Afterwards the ruin sub is renamed "Ruin (<level seed>)", typed `Ruin`, team
None, positioned, possibly flipped, and registered (owner `level-ruins-wrecks.md` §2.1, flip: `submarine-format.md` §7.2; its
interesting-position fallback uses a synced `GetRandom` over waypoints).

### 3.5 Other callers

- **Sub editor test mode** (client): parameters = the chosen ones or a random set
  (**unsynced**), location type likewise unsynced; generate, set position to the origin,
  dock the tested sub's upper port (port choice as §16.2 step 3 but the outpost port is the
  last vertical undocked one) and lock, and teleport the controlled character to a random
  human spawn point (unsynced). Not reproducible in the original; Abyssal's `play --sub` may
  offer it.
- **Sub editor "test module in an outpost"** (`ForceOutpostModule`): editor-only; forces a
  module into a generated outpost. Phase 8. In normal play the forced module is always
  absent; every rule below assumes that (the forced branches change no draw when absent).

---

## 4. Generate (top level)

Inputs: parameters, location type, optional location, onlyEntrance, allow-invalid flag.

1. If a location is given: if it is critically irradiated and a parameter set named by
   `replaceinradiation` exists, use that set instead; location type := the location's type.
2. If the parameters name neither `outposttag` nor `outpostfilepath`:
   - DLC hook: if the location has an outpost-loading hook, use its result if not null.
   - Generate from modules (§5). Success → return it.
   - Failure → fall back to a pre-built outpost (step 3, marked "fallback outpost").
3. Pre-built: choose a file (§4.1), load it as type `Outpost`, attach the parameters, remove
   the location's taken items (campaign hook), enable faction layers (§14 step 6). Note: a
   set with `outpostfilepath` but no tag reaches this step too and picks by tag rules, **not**
   by the path (the path is honoured only through the pre-selection of §3.1 step 3).

### 4.1 Choosing a pre-built outpost

Candidates = outpost file infos (§3.1 order, tutorial outposts excluded).
1. Missions of the game mode: any mission allowing procedurally generated outposts sets a
   flag; missions with an outpost-selection tag collect the candidates with that tag (no
   duplicates, mission order then candidate order).
2. Multiplayer server setting "selected outpost" (not `Random`): the generated-outpost
   pseudo-name with the flag set → return nothing (caller generates); else the candidate with
   that name, if mission-suitable or no mission restricts → return it.
3. Mission-suitable candidates exist → `GetRandom` among them (1 draw).
4. Parameters without a tag: candidates tagged `fallback` if any exist, else untagged ones.
   With a tag: candidates with the tag; none → error and keep all.
5. None → exception (round start fails). Else `GetRandom` (1 draw).

---

## 5. Generating from modules (retry loop)

Constants: retries R = 6.

1. Available modules (§2.3) for these parameters. None → skip to failure.
2. `remaining` = 6. Loop while `remaining` > −1 (and modules exist):
   a. If an outpost sub from a previous attempt exists: remove all entities of it and of its
      linked subs, then the subs themselves (server: drop the network events this created).
      If `remaining` ≤ 0 → failure.
   b. **Module list**: if the parameters have module counts: onlyEntrance → just the first
      count; else §6. (No counts → empty.)
   c. **Availability check**, for each entry of a snapshot of the list, skipping `none`: n =
      occurrences of that entry; available = sum of `maxcount` over modules having the flag
      (0 if none). If available < n: error, remove n − available occurrences (first ones).
   d. Empty list → error, return nothing at once (no further attempts); `Generate` treats
      this as a failure and falls back to a pre-built outpost (§4 step 2).
   e. Initial flag = first entry's flag (default `airlock`); remove the first entry.
   f. Initial module = the three-argument pick (§7.2) over the **full** available list with the
      initial flag and the location type. None → exception "no airlock modules" (round start
      fails).
   g. If `remaining` = 1: remove duplicate entries (same entry object; filler entries are
      distinct objects and stay).
   h. Placed list = [initial module record: index 0, no previous, own side None], which
      fulfils the initial flag.
   i. Split the list (keeping order) into **any-position** entries (side None) and **edge**
      entries (side set). If `remaining` = 1 and edge entries exist: warn and drop them all.
   j. Attach any-position entries (§8) starting from the initial module, with a copy of the
      available list, "extend below initial module" = ruin parameters, "allow other location
      types" = (`remaining` = 1).
   k. Attach edge entries (§9) with another fresh copy of the available list and the same
      location-type allowance.
   l. Leftover edge entries other than `none` → warning only.
   m. Leftover any-position entries other than `none`: if invalid outposts are not allowed:
      `remaining` − 1; if still > 0 → next attempt (step 2); else log an error and continue
      with the incomplete layout. If allowed: log and continue.
   n. Create the outpost sub (§10–§14). The sub info is new and unnamed (§14), type
      `Outpost`, display name = the location's display name if known, parameters attached.
      If the build reports failure (§10.6, §11) → `remaining` − 1, next attempt. Else
      finish (§14) and return the sub.
3. Failure: error "trying a pre-built outpost", return nothing (§4 step 2 falls back).

The synced stream is **not** reseeded between attempts: each attempt continues the sequence.
The first attempt is the only one with the below-airlock rule (§11.1); the last one
(`remaining` = 1) relaxes duplicates, edge modules and location types.

---

## 6. Selecting module counts (§5 step 2b, not onlyEntrance)

Inputs: parameters, available modules, optional location.

1. total = `totalmodulecount`; mandatory target = total − (number of module counts with
   probability < 1).
2. List = [first module count].
3. Repeat **passes** while list length < mandatory target and the previous pass added
   something. A pass walks all module counts in file order; for each:
   - difficulty = forced level difficulty if set, else the location's own level data
     difficulty if available; if known and outside [min, max] → skip (no draw);
   - if probability < 1: draw `Range(0, 1)` (synced, 1 draw); skip if the value > probability;
   - required faction set and it is neither the location's primary nor secondary faction (no
     location → skip);
   - skip if the list already holds `count` occurrences of this entry;
   - skip with an error if no available module has the flag;
   - else append it (and mark the pass as having added).
   Note: a pass is never cut short when the target is reached mid-pass, and the probability
   draw happens before the count check (so an optional entry draws once per pass even if
   already present).
4. Sort the list stably by `order` ascending, then by a key `Value()` (synced) drawn **once per
   entry, in list order, after all orders are read** — one draw per entry, even for a
   one-entry list (§6.4).
5. While length < total and the parameters append fillers: insert a new filler entry (flag
   `none`, count 1, a new object each time) at index `Int(length − 1)` (synced; with length 1
   that is `Int(0)`, still one draw). Fillers therefore never go last.
6. Move the first module count (the object) to the front (remove its first occurrence, insert
   at 0).
7. If length > total: error, remove entries from the end until length = total.

### 6.1 Vanilla consequence

`outpost`/`miningoutpost`/`militaryoutpost` (13 total, 12 mandatory, 14 counts): pass 1
appends every count except the first and except faction modules whose faction is absent; the
optional module draws once per pass. A location with one special faction plus a successful
optional draw yields 14 entries → one removed from the end (an order-4 turret). Without a
special faction and without the optional module: 11 entries after pass 1 → a second pass
(optional draw again) → stop.

### 6.2 Draw count summary

passes × (counts with probability < 1 that pass the difficulty check) + list length (sort
keys) + fillers inserted.

### 6.3 Ruins

Same procedure with ruin parameters; the location is absent, so faction-bound counts are
always skipped and difficulty is filtered only by a forced difficulty.

### 6.4 Sort key detail

The order sort is the .NET stable ordered sort: keys are computed for all elements before
comparing — first all `order` values, then all random keys in element order — and ties
fall back to the original index. Random keys are floats (`Value` = `Range(0,1)`,
`random.md` §3.3).

---

## 7. Picking a module

### 7.1 Weighted pick

All picks below use `SelectWeightedRandom` on the synced stream (`random.md` §3.5) over
module infos (not prefabs: **no** sorting; list order = §2.3 order after filtering and after
removals/re-adds by §8.3), weights = `commonness`. Empty list → nothing, no draw; otherwise
exactly one draw. All-zero weights return the first candidate (the walk takes `r = 0 ≤ 0`).

### 7.2 Three-argument pick (initial module, hallways)

Inputs: module list, flag, location type.
1. Flag empty or `none`: modules with no flags or with `none` among their flags. Else:
   modules having the flag; if the flag is not a hallway flag, drop modules having either
   hallway flag.
2. None → nothing (no draw).
3. Candidates = those allowed specifically in T **and not generic**; none → the generic ones;
   none → message, weighted pick among all of step 1; else weighted pick among candidates.

### 7.3 Attachment pick (five arguments)

Inputs: previous module's info P (may be absent), module list, flag, the new module's own
joining side s, location type T, "allow other location types", "allow ignoring
allow-attach-to".
1. Flag empty or `none`: modules whose flag set is exactly `{none}` (or empty). Else modules
   having the flag (hallway modules are not excluded here).
2. Keep modules that have side s **and** whose `canattachtoprevious` has s → F.
3. A = F allowed specifically in T and attachable to P (P absent → no attach filter).
   B = F allowed in T (lenient, so specific ∪ generic) and attachable to P.
4. Suitable = A; if empty: B; if still empty and ignoring is allowed: F allowed specifically
   in T (no attach filter); if still empty and ignoring is allowed: F allowed in T leniently
   (no attach filter).
5. Suitable empty: if other location types are allowed and F is not empty → message, weighted
   pick over F (1 draw); else nothing (no draw).
6. Otherwise weighted pick over Suitable (1 draw).

(The editor force-module branch sits after step 6 and is inert in play, §3.5.)

---

## 8. Attaching modules to any position

Grid offsets: during selection each placed record has an integer **grid offset** (initial
module (0, 0)); a module attached on side s of module M gets M's grid offset plus the unit
step of s (Right +x, Left −x, Top +y, Bottom −y — i.e. the direction of the new module's own
joining side as defined in §10.4). Real offsets replace them at load
(§10.4); the edge step (§9) reads the grid values.

Side order constant: Right, Left, Top, Bottom.

### 8.1 Append to a module (recursive)

Inputs: current module, available list (mutable copy), pending list (mutable), placed list,
T, "try replacing" (default true), "extend below initial module", "allow other location
types".

1. No pending entries → success (no draws).
2. Shuffle the four sides with `Randomize` (synced; **4 draws**, stable sort by key,
   `random.md` §3.4). For each side g in that order:
   a. Skip if the current module already uses g.
   b. Skip if g = Bottom, downward growth is not allowed and the current module's grid y ≤ 1
      (float compare; "≤ 1", so the initial module and grid rows 0 and 1 can't grow down).
   c. If the current module has a gap on g: try **append one** (§8.2) on the current module
      with joining side = opposite of g, "ignore allow-attach-to" = false.
   d. If that gave a module: remember it. Otherwise, two passes (first respecting
      allow-attach-to, then ignoring it): for each other placed module M (placed-list order,
      skipping the current), for each side h in side order that M has and has not used, not
      excluded by rule b for M: try append one on M with joining side opposite of h; stop at
      the first success (remember it).
   e. If the pending list is now empty → success.
3. If nothing was placed in step 2, "try replacing" is set, the current module has a
   previous module and no placed module hangs on the current one: **replacement** (§8.3).
4. Otherwise, for each remembered module in order: append to it recursively (try replacing =
   true, same flags). Return whether anything was remembered.

### 8.2 Append one

Inputs: module M to attach to, joining side s of the new module, lists, T, flags.
1. No pending entries → nothing.
2. Walk the pending entries ordered **stably** with entries whose flag is in M's allow-attach
   list first (others after, original order within each group). For each: attachment pick
   (§7.3) with P = M's info. Stop at the first non-empty pick (each attempted pick may draw).
3. None found → nothing.
4. New record: index = current length of the placed list, previous = M, own side = s, used
   sides = {s}; M's used sides gain the opposite of s; grid offset = M's + step.
5. For each flag of the chosen module in its flag-set order: if no pending entry has that
   flag → skip; if the flag ≠ `none` or the entry being placed is a filler: record the entry
   as fulfilled by this module and remove **the entry being placed** (its first occurrence)
   from pending. (A module with several requested flags can remove the same entry object
   more than once if it occurs several times.)
6. Append the record to the placed list. If the placed list now holds `maxcount` or more
   records of this module file, remove the file from the available list.

### 8.3 Replacement (step 3 of §8.1)

Up to 10 times:
1. Remove the current module's record from the placed list (its previous module keeps the
   side marked as used).
2. Append its fulfilled entries back to the **end** of the pending list; if its file is not
   in the available list, append it to the **end** of the available list (this changes the
   order of later weighted picks).
3. Append one (§8.2) on the previous module with the removed module's own side, with "allow
   other location types" = true and "ignore allow-attach-to" = true. Nothing → stop with
   failure.
4. Append to the new module (§8.1) with "try replacing" = false; success → success.
5. Otherwise the new module becomes the current one; repeat.
After 10 tries → failure. Record indices are not renumbered after removals, so indices can
repeat or skip (they are stored on items as the original module index, §15).

---

## 9. Attaching edge modules

Inputs: edge entries (list order from §6), placed list, available list (fresh copy), T,
"allow other location types".

1. Bounds of the grid: minimum and maximum grid x and y over the placed list, computed once.
2. For i from the last edge entry down to the first:
   1. For each placed record (placed-list order, including records added by earlier
      iterations of this loop, whose grid offset is (0, 0)): priority p, starting at 0, for
      the entry's side set S:
      - Left in S, the record has an unused Left gap and grid x = min x → p += 1 (horizontal);
      - Right in S, unused Right gap, grid x = max x → p += 1 (horizontal);
      - Top in S, unused Top gap, grid y = max y → p += 1;
      - Bottom in S, unused Bottom gap, grid y = min y → p += |truncated grid x| + 1;
      - if horizontal: p −= min(grid y × 0.1, 0.1) (float).
      Skip p ≤ 0. Take the record if p > best, or if p = best and a synced `Range(0, 1)` < 0.5
      (the draw happens only on an exact tie with an earlier positive best).
   2. No record → warning; the entry stays in the edge list (reported by §5 step 2l) and the
      loop continues with the previous entry (no further draws for this one).
   3. Sides of S in enum order (Right, Left, Top, Bottom) that the chosen record **has** (used
      or not) → `GetRandom` (synced; 1 draw if non-empty). Empty → side None (error logged).
   4. Joining side of the new module = opposite of that side.
   5. Attachment pick (§7.3) with P = the record, "ignore allow-attach-to" = false; if
      nothing, again with true.
   6. Nothing → error. Else append a record: index = placed length, previous = the chosen
      record, own side, fulfilled entry; the chosen record's used sides gain the opposite. The
      grid offset stays (0, 0); `maxcount` is not checked and the available list is not
      reduced here. In both cases the entry is removed from the edge list.

---

## 10. Loading the modules into the outpost submarine

### 10.1 Creating the submarine

The outpost submarine is created like any sub (`submarine-format.md` §5) except that the
entity list comes from the generator: id offset O = 1 + largest existing entity id (§15);
hidden position as usual (the n-th loaded sub); then the generator loads each placed record
in placed-list order (§10.2), resolves layout (§11), places entities and builds hallways
(§12), and returns all module and hallway entities; every returned entity's submarine is set
to the outpost; the generic steps follow (recentring, body, post-load, §14).

### 10.2 Loading one module

Running id offset starts at O.
1. The outpost's game version is set to the module's `gameversion` while its entities load
   (legacy upgrades per module), then cleared.
2. Load the module's root children with a remap at the running offset
   (`submarine-format.md` §4.2): the hidden-container generator (if any) is seeded with the
   outpost sub's current name (§14 step 1: the unnamed-sub text, language dependent). Every
   wearable component of the created items makes one synced draw (`Range(1, variants + 1)`,
   also without variants): a module with two diving suits moves the stream on by two. The same
   goes for hallway modules (§12) and pre-built outposts.
3. Initialise the module's entities: resolve links among them; for each item: original
   module index := the record's index; doors refresh their linked gap and the gap joins the
   module's entity list if missing; connection panels, containers and circuit boxes run
   their map-loaded link step.
4. Remember every gap (id and rect). Items get a replacement hook so a replaced item stays in
   the module's list.
5. Running offset := 1 + the largest id in the module's entity list (empty list → exception,
   build failure).
6. Hulls get the module's flags as **module tags** (used by NPC spawning and AI).
7. Outside editors, the module's layers hidden by default are disabled.
8. Bounds (all in the module's file coordinates; rectangles stored as x = left, y = bottom,
   width, height):
   - visible bounds: structures, hulls and items without a parent inventory that are not
     wires; none → (0, 0, 16, 16);
   - hull bounds: hulls; none → (0, 0, 16, 16);
   - wall bounds ("bounds"): structures with a body; none → (0, 0, 16, 16).
9. Joining (records with a previous module): §10.3–§10.4. A missing gap throws (build
   failure).

During loading the outpost sub has no body yet, so world positions equal local positions,
which equal the module file's own coordinates plus any moves applied so far.

### 10.3 Choosing the joining gaps

**Gap on a side** of a module entity list: among gaps that are not tied to a door that
forbids use between modules (`UseBetweenOutpostModules` false; default true):
- Right: horizontal gaps; keep the one with the largest centre x (strictly larger replaces;
  first wins ties) such that no hull of the list has its centre x greater than the gap's
  centre x while vertically overlapping the gap (closed intervals);
- Left: smallest x, no hull centre further left overlapping vertically;
- Top: vertical gaps (not horizontal), largest centre y, no hull centre higher overlapping
  horizontally;
- Bottom: smallest centre y, no hull centre lower overlapping horizontally.
(Gap orientation: `submarine-format.md` §3.5.)

Previous gap = gap on the opposite of the record's own side in the previous module's list.
This gap = gap on the record's own side in the module's own list (no stored gap id is used
during generation).

### 10.4 Real offset

Direction of a side ("from the gap toward the module"): Right → (−1, 0), Left → (1, 0),
Bottom → (0, 1), Top → (0, −1), None → 0.

Offset := (previous gap centre + previous record's offset) − this gap centre. If
`alwaysgeneratehallways` and either gap has a door: offset += direction(own side) ×
`minhallwaylength`. The initial module's offset is (0, 0).

### 10.5 Hidden position note

Offsets are module-relative; the hidden sub position is added in §12.1.

### 10.6 Exceptions

Any exception while loading a module: logged, the build is marked failed and returns an
empty entity list (the sub is still created, then removed by the retry step §5 2a).

---

## 11. Resolving overlaps

Constants: max moves M = max(2000, largest width or height of any record's wall bounds)
(integer); move step 50; tries per module 10; passes 21 (fail when the pass counter exceeds
20); adjacent tolerance 16; hull shrink 32.

### 11.1 Main loop

Repeat passes until a pass finds nothing:
- For each record in placed-list order except the initial one:
  1. Its **subtree** = the record plus, recursively, records whose previous is in it
     (depth-first, placed-list order); "others" = all records not in the subtree (order kept).
  2. Up to 10 times while an overlap exists between a subtree record and an other record
     (§11.2; first pair found, subtree order outer, others inner): mark "found"; look for a
     solution (§11.3); apply it (add the move to the offsets of the records it moves) or stop
     trying for this record if none.
  3. **Below-airlock rule** (outposts only, first attempt only): if the record's wall bounds
     (plus offset) start left of x = 5000 and end right of x = −5000, and its bottom is lower
     than the initial module's bottom → mark "found" (nothing is moved; this just keeps the
     loop going until it fails, forcing a new attempt).
- Pass counter + 1; above 20 → build failure (stop).

Then the turret fix (§11.4) runs even after a failure.

### 11.2 Overlap test between two records

Position of a record = its offset + temporary move. Wall bounds and hull bounds are moved by
the position converted to integers by truncation toward zero (each axis). For a record pair
where one is the other's previous, wall bounds shrink by 16 on every side (x += 16, y += 16,
width −= 32, height −= 32). Hull bounds always shrink by 32 the same way. Overlap = hull
bounds intersect, or either hull bounds intersects the other's wall bounds; "intersect" is
the strict open-interval test on both axes (touching edges do not count).

**Hallway crossing test** of a module X against a set of records H: X's rectangle = wall
bounds moved by its position, then treated with y as the **top** edge (y += height). For
each record Y in H with a previous module, Y ≠ X, and Y's previous ≠ X: for both edges
e = −1, +1 of Y's joining gap (offset along the gap by half its height for a horizontal gap,
else half its width — integer halving of the gap rect size — × e × 0.9): segment from Y's gap centre + Y's position + edge offset to Y's
previous gap centre + previous position + same edge offset. Crossing if either end is
strictly inside X's rectangle, or the segment crosses one of X's four edges (each edge test:
the endpoints must lie on different sides of the edge line, by sign of the coordinate
difference — equal signs, including both zero, mean no crossing; the crossing point must lie
within the edge, inclusive). Also crossing if X has a previous module, neither segment is
degenerate (ends nearly equal, §11.5) and the segment intersects X's own joining segment
(gap centres without edge offset): standard segment intersection with parameters in [0, 1];
parallel segments intersect only when collinear and their boxes overlap (inclusive).
"Any module crosses a hallway" = this test for every record X against all records.

### 11.3 Solution search

Inputs: movable set (the subtree), the overlapping pair, all records, minimum move =
`minhallwaylength`, M.
- Best = none, shortest = (+max, +max).
- For each movable record R (subtree order) whose own gap or previous gap has a door:
  direction = direction(R's own side); move = direction × max(minimum, 50); R's subtree
  within the movable set; while |move|² < M²: give every record of R's subtree this
  temporary move; if the pair no longer overlaps and no module crosses a hallway and |move|² <
  |shortest|²: shortest = move, solution = R's subtree records get move, all others zero;
  stop increasing; else move += direction × 50. Then reset all temporary moves to zero.
- Found → apply (offsets += solution); else stop for this record.

### 11.4 Turret fix (downward visibility)

For each record (placed order) that fulfils an entry with downward visibility and whose own
side is Left or Right:
- direction = direction(own side) (away from the outpost), moved = 0, step 200.
- Repeat while the previous round found something under the module and the limit was not
  reached:
  - For each other record (placed order): its wall bounds at its position (truncated). While
    the vertical segment from the turret record's position (its offset + temporary move —
    the module origin, not its bounds) straight down by 100 000 crosses an edge of that box:
    found; moved += 200; temporary move += direction × 200; if moved + 200 > M → limit reached,
    stop. Then: if the turret module now crosses any other module's hallway (§11.2 test with
    the turret as X against the others) or overlaps any other module → warning, temporary move
    := 0, stop checking others this round. If the limit is reached → temporary move := 0, stop.
  - Note "moved" is never reset, so repeated resets end once the limit is hit.
- Offset += temporary move; temporary move := 0.

### 11.5 Near equality

Two floats are nearly equal when identical; else, if either is 0, when their difference is
< 1e-4; else when the sum of magnitudes is < 1e-4; else when the difference divided by the sum
of magnitudes is < 1e-4. Vectors: both axes.

---

## 12. Placing entities and building hallways (only when the build has not failed)

### 12.1 Moving modules into place

For each record: move amount = offset + the outpost's hidden position; move all its entities
(wires also move their nodes); its position relative to the sub += the move. (A move with
squared length < 1e-5 is skipped.) Then every gap of the world re-finds its hulls
(`hull-water.md` §4.3; links to removed entities are dropped first; gaps flagged to skip
rechecks keep theirs).

### 12.2 Hallways (one per record with a previous module, placed order)

Constants: two-door minimum 32; waypoint spacing 100; waypoint height above the hallway's
hull bottom 110.

For record X with previous P, gaps g (X's) and q (P's):
1. **Junction boxes**: the first powered power-transfer device (global powered-list order)
   linked to g (the box links the gap or its door, or the gap or its door links the box), and
   likewise for q. If both exist: for i over the common connection count: create a wire item
   (`redwire` for power connections, else `bluewire`) at the first box's position in the
   outpost; add it to connection i of the first box, then of the second (each failure →
   warning, wire left as is); connect both ends without nodes; clear nodes; the wire joins
   X's hallway entities.
2. Orientation: horizontal if X's own side is Left or Right.
3. g or q without linked hulls → error, skip this record.
4. Hulls: left = first linked hull of whichever gap is further left (q's when equal); right =
   the gap further right (q's when equal): its second linked hull if it has two, else its
   first; top = first linked hull of the higher gap (q's when equal); bottom = the lower
   gap's second (or only) hull.
5. Length = horizontal: right hull's left edge − left hull's right edge; vertical: top hull's
   bottom edge − bottom hull's top edge.
6. Walls marked "remove if linked outpost door in use" (default true) that have a body, are
   not platforms and contain the gap centre (strictly) are disabled when that gap has no door
   (enabled otherwise) — for g in X's entities and q in P's entities.
7. Door/gap reduction (both gaps exist): the gap to disable = g if g has no door, else q; the
   gap to use = the other. disable = (length ≤ 32). Structures linked to the disabled side's
   door get disabled = disable; ladders linked to that door are enabled together with their
   ladder waypoints; wires on that door's connections get disabled = disable. Waypoints of the
   two gaps (first waypoint, in waypoint-list order, whose connected gap is that gap): both
   found and no hallway will be generated (length ≤ 32) → link every waypoint linked to the
   disabled one to the used one (if not already), then disable the disabled waypoint; a
   missing waypoint → error naming the module. The disabled gap's door item gets disabled =
   disable; the gap itself is disabled only when length ≤ 1.
8. Length ≤ 1 → done with this record.
9. Hallway module: candidates = available modules (the full list of §2.3, not the depleted
   copies) with the hallway flag (`hallwayhorizontal` / `hallwayvertical`) whose allow list
   shares an entry with X's flags **and** with P's flags; none → those whose allow list is
   `{any}`. Pick with §7.2 (1 draw if non-empty). None → error, stop building hallways (later
   records get none).
10. Load the hallway file with a **discarding** remap (every id "first free from O",
    `submarine-format.md` §4.2 step 5, §4.4). Remove (and delete) items without a door whose
    width (horizontal) or height (vertical) exceeds the length.
11. Hull frame: centre = the world position of the largest-volume hull (strictly larger
    wins); hull box built from the rectangle (0, 0, 0, 0) by taking minimum left, minimum
    bottom, maximum right, maximum top together with those zeros (**the origin is always
    included**), then converted to width/height. Scale = length / box width (horizontal) or
    / box height (vertical).
12. Initialise links among the hallway entities; move them by (midpoint of the two gap
    centres − hull centre); move the hull box by that amount truncated to integers. They
    join X's hallway entities.
13. Fit each hallway entity:
    - Hull, length ≤ 32 (short): stretch the neighbours instead — horizontal: mid =
      (left hull right + right hull left) / 2 (integer division); left hull right edge := mid;
      right hull left edge := mid; vertical: mid = (top hull bottom + bottom hull top) / 2; top
      hull bottom := mid, bottom hull top := mid; then delete the hallway hull.
      Every hull that changes its size here (the long case below too) keeps its *percentage*
      of oxygen, not its amount.
    - Hull otherwise: horizontal → spans from the left hull's right edge to the right hull's
      left edge (own y and height); vertical → spans from the bottom hull's top to the top
      hull's bottom (own x and width; top edge at the top hull's bottom).
    - Structure, or item without a door: horizontal and not horizontally resizable: x =
      truncate(left hull right + (centre x − box left) × scale), left edge := x − width/2
      (integer division), keep size; resizable: left =
      truncate(left hull right + (left − box left) × scale), right likewise from its right
      edge, width = max(right − left, 16). Vertical and not vertically resizable: y = truncate
      (top hull bottom + (centre y − box **top**) × scale), top edge := y + height/2 (integer
      division) (the box "bottom" in screen terms is the world top; reproduce); resizable:
      bottom = truncate(bottom hull top + (bottom − box bottom) × scale), top = truncate(bottom
      hull top + (top − box bottom) × scale), top edge := top, height = max(top − bottom, 16).
    - Doors are not moved.
14. Waypoints when a hallway is generated (length > 32): start = waypoint of g, end =
    waypoint of q (missing → error, skip); swap so start is the left one (by world x); enable
    both. If length > 100:
    - horizontal: from x = left hull right + 50 while x < right hull left − 50, step 100: new
      path waypoint at (x, hull box bottom + 110) in the outpost, linked in a chain from the
      start; first new links to start, last to end; each joins X's hallway entities;
    - vertical, start has no ladder: from y = bottom hull top + 100 while y < top hull bottom −
      100, step 100: new path waypoint at (start x, y), chain as above;
    - vertical with a ladder: nothing here (§12.8), skip the rest of this record.
    Else link start and end directly. Then for both directions: remove links from the end
    waypoint to waypoints (other than the start) when a wall body (not a gap; ignoring the
    end waypoint's door body and its outside fixture) lies between them (physics ray, wall
    category; `physics.md` PickBody).
15. Record X's hallway entity ids.

### 12.3 Oxygen links

Over all module and hallway entities in order: each vent item is linked from the oxygen
generator with the smallest squared distance (strictly smaller wins; generator list order),
unless already linked.

### 12.4 Order of the steps

§12.1 move → gap re-linking → §12.2 hallways (all records) → §12.3 oxygen links → §12.6
unused doors (if enabled) → §12.7 draw behind (if enabled) → §12.8 ladders → §12.9 water.

### 12.5 Entities handed back to the submarine

All module entities (records in placed order, each module's list order, including gaps added
by doors) followed by the hallway entities in hallway order (removed short-hallway hulls stay
in the list as removed entities; misfit items are not in it). Junction-box wires and new
waypoints are created in the outpost directly and are not in this list (they still belong to
the outpost and are post-loaded by their own creation).

### 12.6 Unused doors and gaps (if `lockunuseddoors`)

For each record, each gap of its entity list, skipping gaps whose door forbids use between
modules:
- **In use** (it is some record's joining gap): if the gap has no door, disable overlapping
  walls (§12.2 step 6 rule); if it has a door, disable the door's linked entities that "should
  be disabled when in use" (below).
- **Not in use**:
  - door inside a docking port's rectangle (any port, strict containment of the door centre)
    → leave;
  - gap linking two hulls of this module → leave;
  - door with any structure linked: each linked entity disabled = "should be disabled when not
    in use"; door waypoints disabled; the door item disabled; next gap;
  - door without linked structures: stuck = 100, non-interactable, its connection panel
    temporarily locked;
  - no door and `removeunusedgaps`: disable the gap and its waypoints.
- "Should be disabled": ladders linked to more than one door: if the ladder is "remove if
  linked door in use" → never; else only when none of those doors' gaps is in use. Other
  ladders, structures and items: their "remove if linked outpost door in use" flag equals
  "in use". Power-transfer items: never.
- Disabling a linked entity: item → its wires disabled likewise; a ladder also reconnects,
  for each of its waypoints, every pair of linked non-ladder waypoints (pairs i < j), then
  disables its waypoints; a door item's gap (or the gap itself) gets its links to hulls
  outside this module dropped when disabling.

### 12.7 Draw behind subs

If set: every structure's sprite depth := lerp(0.999, 0.9999, depth) (float); client: its
lights become background lights.

### 12.8 Ladder alignment

Waypoint list = all waypoints (including disabled ones). Tolerance 30, margin 100, ladder
waypoint interval 75 (`WayPoint`).
For each record X: top module = X's previous if X joins on its Top side, else the first
record whose previous is X and that joins on its Bottom side; none → next. Top gap / bottom gap
= the joining gaps of that pair; the hallway owner = the module that attached to the other.
For each ladder item in X's entities whose horizontal extent overlaps the top gap's:
1. Top ladder = first ladder in the top module within 30 horizontally (centres); its bottom
   edge, else the lowest hull bottom of the top module.
2. New ladder rect (local): same x and width, top = that bottom (minus the sub's position y,
   truncated), height = that bottom − the ladder's current world bottom.
3. Test rect = from 90 above the new rect's bottom to 30 above its top (the original moves the
   rect up by 30 and shortens it by 60 at the bottom); height ≤ 0 → skip. Any wall body (not
   platform) of X overlapping it (inclusive) → skip; a disabled wall has no body, so the hatch
   cover that §12.6 switched off for the used door does not count. So the floor a ladder stands on or goes
   through at its lower end does not stop it.
4. Apply the rect. If both gaps' waypoints exist: enable them and their ladders; delete every
   waypoint of this ladder strictly between the two gaps' y (unlinking first); create path
   waypoints with this ladder from bottom gap y + 100 while ≤ top gap y − 100, step 75, at the
   start waypoint's x, chained from the start and finally linked to the end; they join the
   hallway owner's hallway entities.

### 12.9 Water

If `maxwaterpercentage` > 0, for each hull among the entities (module then hallway order):
if max − min < 0.01 → water volume = 2 × volume (overfill on purpose); else volume ×
`Range(min, max)` (synced, 1 draw per hull) × 0.01.

---

## 13. Outpost flags from the parameters

Applied by the generic outpost post-load (`submarine-format.md` §6.4): stealing allowed
(parameters, missions, containers allowing it), items spawned in a non-player outpost,
indestructible in multiplayer unless the parameters say always destructible, wires locked
unless always rewireable, detaching disabled. Same for pre-built outposts carrying
parameters.

---

## 14. Finishing the sub

After the entity list is returned (generic constructor steps, `submarine-format.md` §5):
recentring on the hull box snapped to 16 (computed **after** the modules were moved by the
hidden position, so the snap depends on it; records' relative positions get the same
move), body creation, static body, outpost team FriendlyNPC (also for subs docked to it),
entity grid, hidden-position move, post-load hooks for all returned entities, exit points.
Then, if the build has not failed:
1. Name: the sub info was created **unnamed**: its name is the localized text
   `UnspecifiedSubFileName` in the active language (also used to seed per-load
   hidden-container generators, §10.2). The level later renames it (§3.1 step 9).
2. Hulls of the outpost without a room name get the generated one (reactor/engine/command/
   ballast rooms, airlock rule; no draws).
3. Outpost levels: remove the location's taken items (campaign hook).
4. Waypoints of the outpost without a hull look for one.
5. Records stay attached to the sub (position relative to the sub included).
6. Faction layers: for every faction prefab, the layer named after it is enabled only if it
   is the location's primary faction (no location → all disabled).

---

## 15. Entity ids (compatibility-critical)

Order of id consumption for one generated outpost (each step per `submarine-format.md` §4):
1. Outpost sub entity: 65 532 − (number of loaded subs). After a failed attempt the previous
   attempt's sub and entities are removed first, so the next attempt normally gets the same
   values again.
2. Offset O = 1 + largest existing non-sub id.
3. Modules in placed-list order: module k is remapped at its running offset (§10.2 step 5),
   so module k's ids are compacted file ids starting there. Entities created while
   initialising a module (a door creating its missing gap) take the first free id from O.
4. Then, per record in placed order: junction-box wires, hallway entities (file order; all
   "first free from O" — they fill holes left by skipped/removed entities first), new hallway
   waypoints. Deleted items/hulls free their ids for later creations.
5. Ladder waypoints (§12.8): first free from O; deleted ladder waypoints free ids.
6. Post-load: containers' default contents in outposts are deferred to the first update
   (`submarine-format.md` §4.4).

Ruins are generated before outposts in a level, so they take ids first. The docking-port
extension (§16.3) is loaded later at round start as its own sub.

Original module index on items = the record's index (§8.3 note); the campaign uses it for
taken items. Placed records can be saved by DLC/mods (`PlacedModule` element: entity ids,
hallway entity ids, category, module file name, index, previous index, own side, used sides,
offset, gap ids, position, bounds, gap infos) — vanilla saves never write it.

---

## 16. Placement and docking

### 16.1 Outpost position in the level (`CreateOutposts`, after §3.1 step 8)

Owned here in full (the spawn search §16.5 and the waypoint ring §16.6 included). Nothing in
§16.1–§16.7 draws from any random stream; the stage's synced draws are only those of §3 and
§4–§12. Inputs: the outpost sub O (already built), pass i (§3.1 step 3), "is start".

1. **Sizes and sub port** (only if a main sub M exists): sub size = M's docked borders size,
   outpost size = O's docked borders size (§16.5.1). Sub port = walking the global port list
   in order: vertical, not docked, on M, world y ≥ M's world y; distance = |port x − M x|;
   take it if (none chosen yet, or strictly closer, or it is a main port) and the current
   choice is not a main port. (So the first main port found is final.)
2. **Forced position** (level generation parameter `ForceOutpostPosition` ≠ (0, 0), fx, fy):
   p = (W × fx, H × (1 − fy)); then x clamped to [−B.x + 100, W − B.right − 100] and y to
   [(B.y − B.height) + 100, H − B.y − 100], with B = O's own borders (§16.5.1; B.y = top). The
   outpost port stays **none**. Go to step 8.
3. **Outpost port**: walking the global port list: vertical, not docked, on O, world y ≤ O's
   world y; the strictly smallest |port x − O x| wins (first on ties).
4. **Port offsets**: s = sub port x − M x (0 without sub port); |s| > 5000 → clamped to
   ±5000 with a warning. With an outpost port: t = 0 if there is no sub port, else outpost
   port x − O x, clamped the same way; without an outpost port t is "none".
5. **Preferred position** P = the level's current start position for pass 0 and end position
   for pass 1 (the unmirrored values at this stage, `level-generation.md` §21.4). Pass 1 only:
   if the generation parameters create a hole next to the end and P.x > 0.75 W and P.y <
   0.25 H: P.x := (P.x + W) / 2.
6. **Combined area**: c = s − t (0 when t is none). With M: sub half width hs = sub size x / 2,
   outpost half width ho = outpost size x / 2 (float); left = min(−hs, c − ho), right =
   max(hs, c + ho); centre k = (left + right) / 2; minimum size = (⌈right − left⌉, sub size y +
   outpost size y); P.x += k; c −= k. Without M: no minimum size (the search uses O's docked
   borders), c as computed.
7. **Search**: position = spawn search for O (§16.5) with P, the minimum size, offset c and
   vertical direction +1 (upward). Outpost-type levels: y := min(H − 0.6 × O's border height,
   y + O's border height / 2 (integer division)).
8. Set O's position (static subs docked to it are **not** undocked; docked subs follow,
   `docking-port.md` §11), then refresh the "maintain position" target of every steering item
   of O and its connected subs.
9. **Waypoint ring** (§16.6) with distance (3500, 2000) and, for the start outpost only, the
   predicted docked bounds of M (§16.6.1).
10. **Crush depth** of O and its connected subs (`level-ruins-wrecks.md` §2.2).
11. **Positions of interest**: for every waypoint of the global list whose sub is O and whose
    spawn type is not Path (the ring waypoints are Path), a position of type Outpost at its
    world position (truncated to integers), linked to O.
12. Team and name (§3.1 step 9).

After both passes the level runs the tunnel obstruction pass (`level-generation.md` §21.5)
and draws the `Outposts` equality value.

### 16.2 Docking the player sub at round start (`PlaceSubAtInitialPosition`)

Inputs: sub, level, start or end, force docking.
1. No level or sub → sub at the origin.
2. A waypoint with spawn type Submarine in the outpost → sub at that waypoint, neutralise
   ballast, enable maintain position. Done.
3. Outpost exists: put the sub below it: outpost position − (0, outpost docked height / 2 +
   sub docked height / 2) (integer halves). Ports, walking the global port list once:
   - outpost ports (vertical, not docked): take a port if it has no docking target, or if the
     current choice is not a main port and this one is (so normally the **last** such port in
     the list wins, while a later non-main port with a docking target cannot replace a main
     one);
   - sub ports (vertical, not docked, world y ≥ sub y): squared distance to the outpost
     position; take if none yet, closer, or main — unless the current choice is main.
4. Both ports found: target position = outpost port position − (sub port position − sub
   position) − (0, outpost port's docked distance) (unscaled). Refuse automatic docking in
   outpost levels when the location type always refuses, or refuses on the first visit
   (times visited ≤ 1 and no other location of that type visited), or the location's faction
   is hostile (client: message box with the type's text or the default). Dock when forced or
   (outpost level and not refused):
   - sub at the target position; docking-port extension if needed (§16.3); sub port docks with
     the outpost port and locks as a network message without effects (`docking-port.md` §5,
     §7); the outpost refreshes its connected subs.
   Not docking: outpost level → sub at the spawn position found near the level's end position;
   else target position − (0, 100); neutralise ballast; maintain position.
5. Ports missing: neutralise ballast, maintain position.
6. No outpost: sub at the spawn position near the start or end position; neutralise ballast;
   maintain position.
7. Always: refresh maintain-position targets of all steering items of the sub and connected
   subs; linked subs not docked to the sub (and not left behind, not saved with a position)
   are moved to keep their relative position.

### 16.3 Docking-port extension

Only for outposts generated from modules:
1. Sub world borders at its body position. Lowest outpost point: over all records except the
   initial one, all entities: items without static fixtures or inside a hull are skipped; every
   other entity contributes its bottom, and a turret also the end of its barrel: item top − y of
   the barrel position (× scale, from the top left corner, mirrored with the item) turned by the
   angle around the item's centre + firing offset y × scale − 20. The angle is π taken for
   degrees (quirk: 3.14° instead of half a turn).
2. Overlap = sub top − lowest point; ≤ 0 → nothing.
3. Extensions = loaded module infos flagged `DockingPortExtension`, sorted by name (ordinal);
   prefer those allowed specifically in the location type, else generic ones, else all
   (warning). Smallest by height that is ≥ overlap; none → the tallest (warning).
4. Load it as a separate sub (not unloading others), team = outpost team. Its first non-main
   port docks to the outpost port and locks (network message, no effects); its main port
   becomes the outpost port the player sub docks to. No main port → error.
(No draws. The extension sub takes the next sub entity id and id offset at that moment.)

### 16.4 Teams

"Connected outpost parts" = the outpost plus, recursively, subs docked to it, stopping at the
main sub and at player subs docked to the main sub. The location type's outpost team is set
on all of them (§3.1 step 9).

### 16.5 Spawn position search (`FindSpawnPos`)

Shared by outposts (§16.1), the player sub when it does not dock (§16.2) and mission subs
(`missions.md`). Inputs: sub S, preferred centre p, optional area size, horizontal offset o
(default 0), vertical direction v (default 0). Level width W, height H. No random draws.

#### 16.5.1 Borders

- **Own borders** B of a sub, in sub-local coordinates, rectangle with x = left, y = **top**,
  width, height (y down to y − height): computed when its body is built (load, flip) from
  extents that **start at (0, 0)** (so the local origin is always inside): the four corners of
  every structure's (rotated) quad, but only those with a collider (body, not platform, not
  stairs, collision not disabled) count; the quad turns by −rotation, or by +rotation when exactly
  one of the flips is set; both corners of every hull rect; for items: every item with a static
  body config of positive radius or positive width and height adds its quad corners (turned by
  −rotation), and the extents of its static shape around the item's centre, sizes times the item's
  scale, the first that applies: rectangle (width and height) ± (w/2, h/2); capsule with radius and
  width ± (w/2 + r, h/2); capsule with radius and height ± (w/2, h/2 + r); circle ± (r, r).
  The result is (truncate min x, truncate max y, truncate(max x − min x), truncate(max y −
  min y)). (The visible borders also count structures without a collider; client only.) A
  sub with no hulls has empty borders. The hidden-position stacking of `physics.md` §3.11 uses
  these borders. **They must be exact**: the main sub's borders set the tunnel widths of the level,
  and 22 px too little for one submarine gave a level that a real server's check values refuse.
  Every `.sub` file stores this size as `dimensions`; files saved by versions before 1.15.24 store
  the visible borders instead (test `borders_match_the_saved_dimensions`).
- **Docked borders** D: B, then for each sub docked to S (docked order, skipping subs already
  visited and, by default, outposts): its docked borders (recursively) moved by the expected
  dock offset (`docking-port.md` §4.2, truncated); the union is taken with Y flipped (the
  rectangles are united as y-down rectangles), keeping the y-top convention.
- A rectangle "Center" is the integer centre (x + width / 2, y + height / 2) with integer
  division; `Contains` of a point is half-open: x ≤ px < x + w and y ≤ py < y + h.

#### 16.5.2 Algorithm

1. D = docked borders of S. diff = (D.x + D.width/2, D.y − D.height/2) − (B.x + B.width/2,
   B.y − B.height/2), all halves integer divisions.
2. minW = max(size x, or D.width without size, 500) + 100; minH = max(size y, or D.height,
   1000) + 100 (integers).
3. Up to 5 iterations:
   1. q = p.
   2. **Inside another sub**: the first loaded sub other than S (load order) whose world
      borders — B of that sub moved by its world position truncated and down by its height
      (so the rectangle's y is its bottom), then inflated by 500 on every side — contain q
      (half-open). If found: cast two rays from q (sim units: one sim unit = 100 px) straight up
      and down by 100 sim units against the Level category (`physics.md` PickBody: nearest
      hit); space above = hit y − q y (sim) if hit, else +max; space below = q y − hit y if hit,
      else +max. Direction = +1 if above > below, −1 if below > above, else v. Direction < 0:
      q.y := min(q.y, other world y − other height / 2 (integer) − 100 − minH); otherwise (0
      included): q.y := max(q.y, other world y + other height / 2 + 100 + minH). Then p.y := q.y.
   3. **Vertical probe** (v ≠ 0): v := sign(v); end = (q.x, H if v > 0 else 0); best y = end y.
      For x = −1 while x ≤ 1, x += 0.2 in **float** (11 samples, the last 0.99999994): lateral
      offset = (minW as float) / 2 × x + o; ray from q + offset to end + offset against Level |
      Wall, rays starting inside a fixture allowed, ignoring destructible level cells; on a hit:
      y = hit y (display) − 10 v; best y = min (v > 0) or max (v < 0). q.y := best y.
   4. **Horizontal limits** around q (h = minH): reference r = q − (0, h × 0.5 × sign(v)).
      lo = float minimum, hi = float maximum. For every level cell, every edge: skip it if both
      end points are below r.y − h/2 or both are above r.y + h/2; if the cell's site x < r.x: lo
      = max(lo, max of the edge's x); else hi = min(hi, min of the edge's x). For every ruin:
      skip if |area centre y − r.y| > (h + area height) × 0.5 (integer centre); centre x < r.x →
      lo = max(lo, area right + 100); else hi = min(hi, area left − 100). Limits =
      (max(lo, q.x − minW − 100, 0), min(hi, q.x + minW + 100, W)).
   5. If limits.hi − limits.lo ≥ minW: n = (p.x, q.y − D.height × 0.5 × v); moved = sign(n.y −
      p.y) = sign(v); p := n with x := (lo + hi) / 2 (because the limits are already clamped to
      [0, W], the original's "no wall on one side" branches can never trigger: the midpoint
      is always used — reproduce); if not moved → stop iterating.
4. p.y := clamp(p.y, D.height/2 + 10, H − D.height/2 − 200) (integer halves).
5. Result = p + (o, 0) − diff.

### 16.6 Outpost waypoint ring

Inputs: O, distance d = (3500, 2000), optional predicted docked bounds of the main sub.

1. Enclosed box: O's world position ± O's own borders size / 2 (float); with predicted bounds:
   component-wise min/max with them. Centre c and half size h of the box.
2. For i = 0..19: angle = i / 20 × τ (float, `random.md` §3.3 `TwoPi` constant); dir =
   (cos, sin) in single precision; point = c + (dir.x h.x, dir.y h.y) + (dir.x d.x, dir.y d.y).
   Skip it if outside the level (0 ≤ x ≤ W, 0 ≤ y ≤ H) or inside a level wall
   (`level-generation.md` §25). Else create a Path waypoint with no sub there (its rect is
   ((int)x − 3, (int)y + 3, 6, 6), so its position is the truncated point) and connect it to
   the previously created one. More than 2 created → connect first and last.
3. For each created ring waypoint (snapshot, in order) with world y ≤ c.y: the closest
   waypoint (`level-ruins-wrecks.md` §2.5) among all tunnels' waypoints (tunnel order, then
   waypoint order) whose straight segment to it hits no Level/Wall body (sim units); if found,
   connect them with intermediate waypoints at interval 150 (`level-generation.md` §21.3,
   from the tunnel waypoint to the ring waypoint); the new ones join the list.
4. Entrances: `level-ruins-wrecks.md` §2.4 with the whole list so far as the ring, interval
   150, preferred directions (−1, 0), (−0.5, −0.5), (0, −1), (0.5, −0.5), (1, 0), including
   its outpost-only drop branch; the returned waypoints join the list.
5. Every waypoint of the list is moved by −(O's position) (into O's hidden frame, truncated
   per axis) and assigned to O; none is ever saved. O regenerates its outdoor path nodes
   (`ai-pathfinding.md` §2.8).

**Single precision counts here**: waypoints are cut off to whole pixels, so a position a hair below a
whole number loses a pixel, and one pixel decides whether a ray passes a wall's corner. A sub's world
position is not the position it was given but what the physics world has of it: `(p × 0.01) × 100` in
single precision, which puts about one whole number in six a hair below itself. The world
position of a thing in the sub is `(world position − H) + (H + local)`, with the sub's hidden position
H (`physics.md` §3.11): with H.x = 50 000 the hair survives the sum, with −50 000 it is rounded
away. This holds for O in steps 1 and 4 (gaps, rooms, the port of §16.6.1), for the positions of
interest at O's waypoints (§16.1 step 11), and for ruins (`level-ruins-wrecks.md` §2.1, §2.4).
Confirmed by a recorded round (2026-12-25): the outpost at x = 31 480, H.x = 50 000; the entrance
waypoint was one pixel further left, the nearest visible ring point was another one, and the path to it
had 19 points more. The same rule removes the one waypoint too many of another recorded round (level seed
`JNfrgi4e`, difficulty 40), and the other 61 recorded rounds agree with it.

#### 16.6.1 Predicted docked bounds

Only for the start outpost, and only with a main sub, a sub port and an outpost port (so never
with a forced position): docked position = outpost port position − (sub port position − M
position) − (0, outpost port's docked distance) (§16.2 formula); bounds = that position + (D.x,
D.y − D.height) and + (D.right, D.y), D = M's docked borders.

### 16.7 Entity ids of the placement

All waypoints created in §16.6 (ring, intermediate, entrance, drop and end points) are created
**without a sub**, so each takes the first free id searching from **1** (`submarine-format.md`
§4.4), in creation order: ring points (step 2), then per lower ring point its intermediate
points, then the entrance waypoints per gap. They usually fill holes left by removed entities
anywhere in the id space. No other entity is created or removed by §16.1.

---

## 17. Power-up

At the end of level generation (after level items, before the `GenerateItems` equality
value), for every loaded outpost sub (client: not in the tutorial mode): reactors of its items
are switched on with automatic temperature; then 600 iterations of: power solve with the
fixed step (1/60 s), then update every powered item of the sub (the item list is captured
before, so items created meanwhile are not updated). Fabricators and deconstructors do not
progress while the level is generating. Whether these updates draw from the synced stream is
UNVERIFIED (§23).

### 17.2 What visitors may not do

(`S/Map/Submarine.cs`, `S/Items/Components/Holdable/Holdable.cs`) When an outpost has loaded, for
its own items and those of what is linked to it (lifts, shuttles):

- connection panels are locked for the round, unless the generation parameters say
  `alwaysrewireable` (5 vanilla sets) or the outpost has no parameters (made by hand);
- attached holdables other than level resources cannot be taken off their walls (not in the
  tutorials). An item with a locked connection panel cannot be taken off anywhere;
- walls and devices become indestructible **in multiplayer only** (server setting, not in player
  outposts, not with `alwaysdestructible`): in single player an outpost can be destroyed, and what
  its people think of that is `ai-human.md` §6.7.

Abyssal: `sim/outpost_rules.rs`, called when the round is built. A mission that hands the outpost
over undoes both.

---

## 18. Outpost NPCs

### 18.1 When

- Single player: at round start after missions and events start, if no mission forbids
  outpost NPCs: for outpost-type levels, for every loaded sub that carries outpost
  parameters (vanilla: the start outpost), spawn its NPCs with the start location. In the
  sub-editor test mode (no level): same for every sub with parameters.
- Server: same call from the server's round start (`V/` `GameServer`); clients receive the
  characters over the network (no local spawning).

### 18.2 Steps (inputs: location, outpost sub)

1. No parameters → nothing. `spawnnpcs` false (and not overridden by the caller): if the
   outpost has no recorded NPCs, the location's base and initial population := 0; stop.
2. If a level is loaded: reseed the synced stream with `SH(level seed)`.
3. **Prefab list**: no NPC collections → empty. Else `GetRandom` over the collections (list
   pick; 1 draw even with one collection). Walk its entries in the sorted order of §2.4.1:
   skip entries with a faction that does not match (Either: primary or secondary faction;
   Primary; Secondary); skip entries whose prefab cannot be resolved; skip prefabs requiring a
   spawn point tag when no waypoint **of the outpost sub itself** carries one of its tags.
4. Initial population and base population: if −1, set to the list length.
5. For each prefab in order:
   a. Create a character info (§18.3) on the synced stream; identity hash
      (`character-info.md` §5.9).
   b. If the location has a killed character with that hash: if it was killed fewer than
      `ReplaceKilledCharactersAfter` world steps ago, or the location is below its
      insufficient-population threshold → skip this prefab. Else make **100** more infos with
      the prefab (synced; the original compares the old hash, so the loop never succeeds) and
      keep the original info (the killed character comes back; the 100 infos only consume
      draws).
   c. Add (prefab, info); stop the walk when the count reaches the base population.
6. Unregister killed characters whose hash was not generated in step 5.
7. Extra = location population − count (campaign spec owns the population formula). For each
   extra: `GetRandom` with a filter (no interaction type and job not `outpostmanager`, list
   pick after filtering, 1 draw); none → error, stop; else create an info (synced) and add.
8. For each (prefab, info) in order — §18.4.
9. Commander (§18.5).

### 18.3 Creating an NPC character info

1. Custom character element: weighted pick over the prefab's `character` children (synced;
   no draw when there are none). One chosen → info from that element (no random appearance).
2. Else a new human info (`character-info.md` §5.1, stream = synced) with the prefab's job:
   `any`/empty → a random non-hidden job (prefab-sorted `GetRandom`, synced, 1 draw; variant
   0); else the named job. NPC ids (set, NPC identifier) are attached.
3. Skill multiplier ≠ 1 (near equality): every skill raised by level × (multiplier − 1),
   capped at the default maximum.
4. Salary from base salary and multiplier; experience granted.

### 18.4 Spawning one NPC

1. Reseed the synced stream with `SH(info name)`.
2. Spawn point: the event spawn-point search (§18.7) for location "outpost", type Human,
   the prefab's module flags and spawn point tags. None → `GetRandom` over the outpost's hulls
   (including connected outpost subs; synced, 1 draw).
3. Team FriendlyNPC; create the character (human species of the info) at the point offset by
   §18.8 with radius 100, seed = 8 random characters (**unsynced** `RandomSeed`), with AI and
   a network event. Find its hull from the point. Team FriendlyNPC, prefab remembered, marked
   as spawned by the outpost generator, recorded on the outpost info's NPC table under the
   keys `outpostnpc`, the human prefab's identifier and every one of the prefab's tags (each
   key a list without duplicates; `npc-interactions.md` §1.3). Multiplayer with
   non-killable NPCs → unkillable.
4. Items: weighted pick over the prefab's item sets (synced; none → no items, no draw); for
   each `item` (×`amount`): create it at the character, equip into allowed equip slots if
   `equip` else any allowed slot; ID cards are initialised for the spawn point and owner, get
   the sub-specific id of outpost/wreck subs and the element's `tags`; wifi components take the
   character's team; child `item` elements are created and combined recursively; `infinite`
   items are remembered on the prefab. (Item creation may draw synced values, e.g. wearable
   variants: `character-info.md` §8.) Then every item in the inventory (recursive): stealing
   = the parameters' `allowstealing`, spawned in a non-player outpost, ID cards get the outpost
   NPC card tag.
5. Initialise: human AI idle behaviour = `StayInHull` with the spawn point's hull as target
   when the prefab says so and a point exists; else the prefab's behaviour plus preferred
   module types; hearing, report range, weapon search range, aim speed and accuracy. Prefabs
   with an interaction type get the campaign interaction — assigned **only in campaign game
   modes** (`npc-interactions.md` §2.1) — and, with a
   point, a forced repeating "wait at this position" go-to order (close enough 100, minimum
   close-enough 200, no diving gear, does not face the target).

### 18.5 Commander

The first spawned NPC with job `securityofficer`, else the one with the highest weapons skill
(first maximum), becomes the ship command manager for the main sub with all spawned NPCs; it
does not stop objectives when hostiles are aboard and requires job-appropriate orders
(`ai-human.md`). Vanilla outpost security NPCs use job `outpostsecurityofficer`, so the
weapons-skill rule decides.

### 18.6 Roles (data for later specs)

Merchant, clerk and service NPCs are ordinary entries with `campaigninteractiontype`
(`Store`, `Crew` = HR manager, `Upgrade`, `PurchaseSub`, `MedicalClinic`) and store
identifiers (default: the NPC identifier; several joined by `;`). Stores, hiring and services
are campaign specs.

### 18.7 Spawn point search (outpost, Human)

Over all waypoints (list order):
1. Keep waypoints of outpost subs (any sub flagged as outpost); a waypoint outside hulls is
   kept only if it carries a requested tag; drop waypoints inside a hull of another sub;
   (outside-hull waypoints inside level walls dropped).
2. Drop door waypoints, ladder waypoints and non-traversable ones.
3. Keep those of spawn type Human if any.
4. Module flags given: keep those whose hull's module tags or own tags include a flag, if any
   (else warning unless all flags are `none`).
5. Spawn point tags given: keep tagged ones (no door, traversable) if any or if required;
   otherwise prefer untagged ones if any. No tags given: prefer untagged ones if any.
6. Empty → error (or a message when a required tag is missing), nothing.
7. Prefer non-path points; drop airlock-module points if that leaves some.
8. Prefer non-path points; without requested tags prefer untagged ones.
9. Pick with an **unsynced** random choice.
The position is therefore not reproducible in the original; in multiplayer the server's
choice is replicated. Abyssal may use any generator here (`random.md` §8).

### 18.8 Position offset

Hull at the point; position += unsynced random vector of length up to the radius (here a
fixed 100: `Vector(100)` unsynced); clamp inside the hull with a 50 margin on every side.

---

## 19. Synced draw order (summary)

Level outposts (after the `CreateOutposts` reseed), per outpost in pass order:
1. Parameter set pick (§3.2 step 4) — 0 or 1.
2. Location type picks when the location is unknown — 0, 1 or 2.
3. Entrance: 1 (file pick). Pre-built fallback/legacy: 1.
4. Modules, per attempt: §6 draws; initial module 1 (if any candidate); for every attach
   step: 4 (side shuffle) + 1 per attempted pick that found candidates (§7) + replacement
   picks; edge step: tie draws, side pick, picks; water `Range` per hull.
5. Hallway picks: 1 per generated hallway (length > 1).
6. Failed attempts consume their draws; the next attempt continues the stream.
Then the next outpost continues the same stream (no reseed between start and end outposts).

Ruins: per ruin, after `SH(level seed) + i`: ruin parameter and location-type picks
(`level-generation.md`), then the same module draws.

NPCs (round start): `SH(level seed)`, collection pick, per NPC info creation (and 100 extra
per revived killed character), extra NPC picks; then per NPC `SH(name)`, hull fallback pick,
item set pick and item creation draws.

---

## 20. Network and saves

- Clients generate levels (and so outposts and ruins) themselves from the round seed; the
  server compares equality values per stage (`random.md` §6.1). Outpost entity ids must match
  between server and clients (§15).
- Campaign saves store the outpost through the location (taken items by original module
  index, killed characters, population), not the generated layout: the outpost is regenerated
  from the level seed on every visit. Save formats are the save spec's.
- NPCs are network-spawned by the server.

---

## 21. Edge cases and quirks (reproduce)

1. Zero-commonness hallways are still picked (§7.1).
2. Unstable NPC entry sort (§2.4.1).
3. The killed-character replacement loop never replaces (§18.2 5b) but draws 100 infos.
4. Optional module draws happen every pass, before the count check (§6 step 3).
5. A filler is never inserted at the last position; one-entry lists still draw (§6 steps 4–5).
6. Over-long module lists are cut from the end, usually dropping a turret (§6.1).
7. Edge modules added in §9 keep grid offset (0, 0) and can serve later edge entries.
8. Edge side choice ignores whether the side is already used when the entry allows several
   sides.
9. Replacement leaves the previous module's side marked as used and re-adds the file to the
   end of the available list (§8.3).
10. Record indices can repeat after replacement (§8.3).
11. The below-airlock rule moves nothing; it only forces a failed first attempt (§11.1).
12. The turret fix's distance counter is never reset (§11.4).
13. Hallway hull boxes always include the origin (§12.2 step 11); vertical non-resizable
    hallway entities are placed relative to the box's world top (§12.2 step 13).
14. The recentring snap depends on the hidden position (§14).
15. The hidden-container seed of modules is the localized "unspecified" sub name (§10.2) —
    inert for vanilla.
16. `outpostfilepath` without the location pre-selection picks by tag, not by path (§4 step 3).
17. A pre-built outpost's tutorial filter is applied even when tutorials are requested (the
    "include tutorials" option has no effect).
18. Mirroring swaps the order the start and end outposts are generated in (§3.1 step 3).
19. Duplicate module file numeric ids throw (§2.3).

---

## 22. Test plan

Fixtures (hand-written, `crates/*/tests/fixtures/outposts/`): tiny module `.sub` XML files
(2–4 hulls, gaps with and without doors, waypoints, a ladder, a junction box) with flags
`airlock`, `a`, `b`, `none`, hallway modules (one zero-weight), and a parameter file.

Unit tests:
- Flag and allow-list normalisation; location-type rules (strict/lenient/generic, alias).
- Module file order by stem hash (case preserved); duplicate hash error.
- §2.4.1 sort: the vanilla-shaped priority sequences reproduce the orders listed (model
  values; confirm with the probe), including the 3-element case [0, 0, 10] → [10, 0(b), 0(a)].
- §6 with a scripted MT seed: pass count, draw count, `order` sort keys, filler positions,
  cut from the end.
- §7 picks: empty → no draw; zero weights → first; fallbacks in the documented order.
- §8/§9 with a fixed seed: placed records (file, previous, sides, grid offsets) and the
  number of synced draws consumed.
- §10.3 gap choice on side; §10.4 offsets; §11.2 overlap/hallway-crossing predicates
  (touching = no overlap; segment end exactly on an edge); §11.3 solution search distances.
- §12.2 hallway fitting arithmetic (integer truncation, origin-inclusive hull box), short
  hallway (≤ 32) hull stretching and door/gap disabling; §12.6 locking rules; §12.8 ladder
  waypoints count; §12.9 water.
- Ids: §15 order with a module that has a hole in its ids and a hallway filling it.
- NPCs: §18.2 with fixture NPC sets (faction filters, required spawn tag, base population
  cap, killed-character rule draw count), §18.5 commander choice.

Parity (install, `#[ignore]`, `ABYSSAL_GAME_DIR`; oracle data from the probe of
`random.md` §9.4 or a logging dedicated server, stored as our own JSON numbers/names only):
- For seeds × location types (`outpost`, `miningoutpost`, `researchoutpost`,
  `militaryoutpost`, `city`, `abandonedoutpost`) × factions (coalition, separatists, with and
  without clowns/husk cult): the chosen parameter set, module list (file names, index,
  previous, own side), real offsets, number of attempts, synced stream position after
  generation (next `NextDouble`), and the level equality value `Outposts`.
- Full outpost levels: entity id → (type, prefab, position rounded) dump of the outpost
  after generation; must match exactly.
- Ruins for several seeds: same comparison and the `Ruins` equality value.
- Round start in an outpost level: NPC prefab identifiers in spawn order, info names, job,
  and items (positions excluded — unsynced); docking: sub position and docked ports; extension
  chosen for deep outposts (Humpback vs Remora vs a tall mod sub).
- Power-up: the `GenerateItems` equality value on outpost levels (detects synced draws in the
  600 updates).

---

## 23. UNVERIFIED (needs the running game or the probe)

1. The NPC entry orders of §2.4.1 come from a model of .NET 8 introsort; check by dumping each
   parameter set's NPC collections through reflection in the probe.
2. Whether the 600 power-up updates (§17) draw from the synced stream: compare the
   `GenerateItems` equality value of an outpost level with Abyssal's once power and item
   updates exist; if it differs only there, the drawing component must be found.
3. Shipped 1.15.40.0 vs commit 0ff1b79 for `OutpostGenerator`, `Level.CreateOutposts`,
   `SpawnNPCs`: compare module lists and NPC lists for a few seeds (parity tests above).
4. Entity positions after generation depend on many float steps (truncations, hidden
   position, recentring snap); the id/position dump parity test of §22 is the check.

## 24. Decisions for the user

None. Everything above is either fixed by compatibility (seed parity, entity ids, the
unstable sort, the quirks of §21) or already allowed by `random.md` §8 (unsynced spawn
points and offsets may use any generator). The DLC outpost hook and the sub-editor forced
module are scheduled with phase 8 by `docs/ARCHITECTURE.md` §18.

## 25. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Map/Outposts/OutpostGenerator.cs` — status
  `studying`, source `reference`: "Outpost/ruin generation from modules: retry loop, module
  count selection, module picks, attachment and replacement, edge modules, module loading and
  gap choice, overlap resolution, below-airlock rule, turret fix, hallways (wires, fitting,
  waypoints), oxygen links, unused-door locking, ladders, water, power-up, NPC spawning,
  commander, pre-built fallback choice. (spec: docs/specs/outpost-generation.md §4–§12,
  §15, §17–§19)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Outposts/OutpostGenerationParams.cs` —
  status `studying`: "Parameters, module counts, NPC collections with per-append unstable
  priority sort, faction filters. (spec: outpost-generation.md §2.1, §2.4.1, §18.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Outposts/OutpostModuleInfo.cs` — status
  `studying`: "Module data, flag/allow-list normalisation, location-type rules, gap sides.
  (spec: outpost-generation.md §2.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Outposts/NPCSet.cs` — status `studying`:
  "NPC sets, lookup by set and id. (spec: outpost-generation.md §2.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/HumanPrefab.cs` — status `studying`:
  "Human prefab attributes, NPC info creation, item sets, AI initialisation. (spec:
  outpost-generation.md §2.4, §18.3–§18.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Ruins/RuinGenerator.cs` and
  `RuinGenerationParams.cs` — status `studying`: "Ruins use the outpost generator. (spec:
  outpost-generation.md §3.4; placement in level-generation.md)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Level.cs` — append: "CreateOutposts
  (parameter choice, entrance outposts, pre-selected outposts, placement math, teams,
  names), SpawnNPCs, power-up call. (spec: outpost-generation.md §3.1–§3.3, §16.1, §17,
  §18.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelData.cs` — append: "Suitable
  outpost parameters. (spec: outpost-generation.md §3.2)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameSession.cs` — append:
  "PlaceSubAtInitialPosition, docking-port extension. (spec: outpost-generation.md
  §16.2–§16.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventActions/SpawnAction.cs` — append:
  "Spawn point search and position offset used by outpost NPCs. (spec:
  outpost-generation.md §18.7–§18.8)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs` — append: "Constructor with
  generator-supplied entities, faction layers, SetOutpostTeam, docked borders, FindSpawnPos
  (spec: outpost-generation.md §10.1, §14, §16.4–§16.5); whole-sub FlipX (spec:
  submarine-format.md §7.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/SubmarineBody.cs` — append: "Borders from
  extents starting at the origin; body rebuild on flip. (spec: outpost-generation.md §16.5.1,
  submarine-format.md §7.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Level.cs` — append: "Outpost
  placement, GenerateOutpostWayPoints, PredictDockedMainSubWorldBounds. (spec:
  outpost-generation.md §16.1, §16.6)"
- Item components `DockingPort`, `TriggerComponent`, `ItemContainer`, `Engine`, `Turret`,
  `Holdable`, `Controller`, `Wire`, `LightComponent`, `RangedWeapon`, and `Item.cs`,
  `Structure.cs`, `MapEntity.cs`, `Hull.cs`, `Gap.cs` — append: "FlipX behaviour. (spec:
  submarine-format.md §7.2)"
- `Barotrauma/BarotraumaShared/SharedSource/ContentManagement/ContentFile/SubmarineFile.cs` —
  append: "Sub file numeric id = MD5 hash of the file stem, case preserved; module order.
  (spec: outpost-generation.md §2.3)"
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/TestGameMode.cs` — append:
  "Sub-editor test outpost. (spec: outpost-generation.md §3.5)"
- .NET runtime `ArraySortHelper` (MIT) — note in `random.md`'s ledger entry or a new utils
  entry: "Introsort reproduced for List.Sort parity. (spec: outpost-generation.md §2.4.1)"

## 26. Implementation status (Abyssal)

§17 power-up (2026-12-22): `Simulation::power_up_outpost` (`abyssal-sim/src/sim/machines/power_up.rs`), called by
the round build (`abyssal-world/src/round/mod.rs`) for the start/end and every generated outpost after the
round streams are in place. Reactors of the sub: `PowerOn`/`AutoTemp` true; then 600 runs of a reduced
schedule (draw sync and power solve, the item loop limited to the sub's items with a powered device —
captured before the first step — and deferred signals); the round clock does not advance. Most vanilla
modules save their reactor off (`EngineeringModule_*`, `Engineering_G*`), so this is what lights them.
Not modelled: the fabricator/deconstructor "no progress while generating" rule (they idle at generation).
Test: `abyssal-world/tests/outpost_npcs_install.rs` `outpost_is_powered_from_the_first_tick`.

- Data (§2): `crates/abyssal-content/src/outposts/` (parameters, module data and file order,
  NPC sets with the §2.4.1 sort in `abyssal-core/src/dotnet_sort.rs`, location-type fields).
  Install test `abyssal-sim/tests/outpost_install.rs::vanilla_survey` checks the survey and the
  NPC orders of `outpost`, `city` and `militaryoutpost` against §2.4.1.
- Generation (§3.2 step 4, §4, §4.1 without missions/server settings, §5–§12, §14, §15):
  `crates/abyssal-sim/src/outpost/` (`select.rs` §6–§9, `build.rs` §10–§12 and §14, `hallway.rs`
  §12.2, `mod.rs` §4–§5). Vanilla outposts of every type and all ruin parameter sets generate
  (`vanilla_outposts_generate`, `vanilla_ruins_generate`). No parity data yet (§22).
- Docking (§16.2 steps 2–5 and 7, §16.3), borders (§16.5.1) and the search of §16.5.2 behind
  the `SpawnLevel` trait: `outpost/dock.rs`. §3.1 (level outposts: passes, pre-selected
  outposts, legacy path, parameters and location type, entrance outposts), §16.1 (steps 1–9,
  11 and the name of 12), §16.5 on the generated level (`abyssal-world/src/level/rays.rs`
  implements `SpawnLevel` with `PickBody` rays), §16.6 (ring, tunnel connections, entrances
  with the drop branch) and §16.7 (ids in creation order): `abyssal-world/src/level/outposts.rs`
  (2026-12-21). Not there: §16.1 step 10 (crush depth), teams (§16.4), steering refresh, the
  location type's `hideentitysubcategories` (item prefabs carry no subcategory yet).
- NPCs (2026-12-21): §18.1–§18.4, §18.7–§18.8 in campaign rounds at the start outpost:
  `crates/abyssal-world/src/round/npcs.rs` (prefab list on `SH(level seed)`, infos on the synced
  stream with the job rule, skill multiplier, salary and `charactername.*`, killed characters
  with the 100-info replacement loop, populations written to the location, extra NPCs, the
  spawn point search) and `crates/abyssal-sim/src/sim/npcs.rs` (per NPC `SH(name)` reseed,
  hull fallback, unsynced offset clamped in the hull, team `FriendlyNpc`, the NPC table keys,
  the item set with ID cards and stealing flags, StayInHull hull, behaviour, campaign
  interaction, stay order). Not yet: custom `character` elements (the draw is made, then a
  random info), NPC ids on the info, experience, hearing/report/weapon ranges, aim values,
  health multiplier, `infinite` items, the outpost NPC card tag, the commander (§18.5),
  preferred module types in idle (`ai-human.md` §13.3), "traversable" in §18.7 step 2 (disabled
  waypoints are dropped instead), missions forbidding NPCs. §17 power-up not yet.
- Choices where this spec leaves room (to confirm with the probe): the §11.1 pass counter is
  checked after every pass, so a 21st pass always fails; "further left/right/higher" in §12.2
  step 4 compares gap centres; §12.6 "linked" means the door's own link list; side names
  (`gappositions`, `outpostsidetoattachto`) are parsed ignoring case; the docking-port
  extension "height" of §16.3 is the module's `dimensions` height; the hallway waypoint wall
  test of §12.2 step 14 uses wall rectangles instead of a physics ray.
- Not modelled on the records: door-created gaps (§10.2 step 3, never in vanilla), dropping a
  disabled door gap's hull links (§12.6), the connection panel's temporary lock, teams
  (§16.4), room names (§14 step 2), outpost post-load flags (§13).

Campaign rounds (2026-12-21, `round-flow.md` §28): the round builder
(`crates/abyssal-world/src/round/`) generates the start outpost of an outpost level with §3.1
steps 1 (level seed reseed), 7–9 (§3.2 parameters with the level data's and the location
type's forced sets and the `singleplayercampaign` filter, the location's name and factions)
and docks the sub with §16.2; the crew uses the outpost crew points (`round-flow.md` §5.3).
§16.1 placement in the level waits for level generation; `generate_into` (developer path)
moved to `abyssal_world::round::outpost`.

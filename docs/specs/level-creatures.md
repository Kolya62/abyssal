# Level creatures: who lives in a level, how vanilla data scales it, background creatures (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79 (`$ABYSSAL_REFERENCE_SRC`), .NET 8.
This spec ties together every way a creature (a non-human character, or a purely visual
background creature) appears in a level, and fills the gaps the engine specs leave: how the
vanilla event data scales monsters with difficulty, biome and level generation parameters;
what the standard "population" sets do per area (caves, beacon stations, ruins, wrecks, the
abyss, the main path waves, the end of the level); how living monsters hold back further
spawns through intensity; the per-area quirks of the set recursion; swarms, pets and passive
creatures; what is kept between rounds; and the client-only **background creatures**
(complete here, no other spec covers them). Written in our own words; no code copied.
Constants and formulas are reproduced because behaviour depends on them.

Markers: "Derived" = read from the reference source, not yet seen in a running game.
"Data" = read from the install (`$ABYSSAL_GAME_DIR`, read only; nothing copied into the
repository). **UNVERIFIED** = needs the running game; each has its check in "UNVERIFIED".
[client] = client builds only.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `C/` =
`Barotrauma/BarotraumaClient/ClientSource/`, `V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/`.

**This spec does not repeat** (and must not be read as overriding):

| Topic | Owner |
|---|---|
| Event manager, set selection (`CreateEvents`, weighted picks), gates, intensity formula, monster event attributes, spawn position choice, spawn waiting, scatter, reset, despawn timer | `events.md` §2–§8, §10 |
| Scripted spawns (`SpawnAction`), `TriggerEventAction` | `event-actions.md` §6, §10 |
| Mission monsters (monster, nest, abandoned outpost, eliminate targets, end mission), hunting-grounds and end-level missions | `missions.md` §5.2, §7.2, §7.5, §7.7, §7.11, §7.14 |
| Thalamus defence cells, wreck corpses and their husk chance | `level-ruins-wrecks.md` §5, §6 |
| Positions of interest, caves, ruins, abyss positions, exits | `level-generation.md` §8, §11, §12, §16 |
| Enemy AI after spawning (targets, swarms, pets, latching, abyss zone) | `ai-enemy.md` (§13.6 abyss zone, §16 swarms, §17 pets) |
| Character creation, params (`combatstrength`, `disabledistance`, `stayinabyss`) | `character-params.md` |
| Enabling/disabling by distance, spawn/remove queue | `game-loop.md` §3.7, §4.1 |
| Husk transformation | `afflictions.md` §7.2 |
| Pet eggs and other `<SpawnCharacter>` effects | `status-effects.md` §2.8, §10 |
| `creatures` save element (format) | `save-format.md` §5.8 |
| Campaign difficulty per map position, hunting-grounds flag | `campaign-map.md` §3.3, §5.2 |
| Random streams, weighted selection, `StringToInt` | `random.md` §2–§4 |
| Sprite deformation math, Perlin map | `character-rendering.md` §6.3–§6.9, `perlin-noise.md` §3 |
| Level object draw lists (where background creatures are inserted) | `level-objects.md` §6.4–§6.5 |
| Light map passes (where background creature lights are drawn) | `world-rendering.md` §4 |

## Sources

- `S/Events/EventManager.cs` (selected-event map, `CreateEvents` recursion, intensity loop,
  `SelectRandomEvents`), `S/Events/EventSet.cs`, `S/Events/MonsterEvent.cs`
- `S/Characters/AI/SwarmBehavior.cs` (`CreateSwarm`), `S/Characters/AI/SteeringManager.cs`,
  `S/Characters/AI/EnemyAIController.cs` (abyss zone, combat strength), `S/Characters/AI/PetBehavior.cs`
- `S/Characters/Character.cs` (`DisableCreatureSaving`, enable/disable by distance, removal of
  dead enemies), `S/Characters/Params/CharacterParams.cs` (`DisableDistance` default)
- `S/Characters/Health/CharacterHealth.cs` (`CalculateMaxVitality`: campaign vitality multipliers)
- `S/GameSession/GameModes/CampaignMode.cs` (`SaveCreatures`, `LoadCreatures`, hunting-grounds
  and end-level missions), `C/GameSession/GameModes/SinglePlayerCampaign.cs`,
  `V/GameSession/GameModes/MultiPlayerCampaign.cs` (save call sites)
- `S/Events/Missions/MonsterMission.cs` (`DisableCreatureSaving` on mission monsters)
- `S/Map/Levels/Level.cs` (`PositionType`, `InterestingPosition`, `IsIndoorsArea`, creation and
  update of the background creature manager, the `GenerateItems` reseed), `S/Map/Levels/LevelData.cs`
  (`CreateRandom`: difficulty and biome outside the campaign), `S/Map/Levels/LevelGenerationParams.cs`
  (`BackgroundCreatureAmount`), `S/Map/WayPoint.cs` (waypoint rectangle)
- `C/Map/Levels/BackgroundCreatures/BackgroundCreature.cs`, `BackgroundCreatureManager.cs`,
  `BackgroundCreaturePrefab.cs`; `S/ContentManagement/ContentFile/BackgroundCreaturePrefabsFile.cs`
- `C/Map/Levels/Level.cs`, `C/Map/Levels/LevelRenderer.cs`,
  `C/Map/Levels/LevelObjects/LevelObjectManager.cs` (insertion into the back list, drawing),
  `C/Map/Lights/LightManager.cs` (light sprites)
- `C/Sprite/DeformAnimations/SpriteDeformation.cs`, `NoiseDeformation.cs`, `Inflate.cs`,
  `CustomDeformation.cs` (phase draws)
- `S/Utils/ToolBox.cs` (`SelectWeightedRandom` overloads), `S/Utils/Rand.cs` (client-only stream)
- `L/XNATypes/Color.cs` (colour × float multiplies alpha only; `Lerp` clamps)
- .NET 8 runtime (MIT), `System.Collections.Generic.Dictionary<TKey,TValue>`: slot reuse after
  `Remove` (§3.10)
- Data: `Content/randomevents_campaign.xml`, `Content/randomevents_lineardifficulty.xml`,
  `Content/Events/EventSets.xml`, `Content/EventManagerSettings.xml`,
  `Content/Map/Biomes/Biomes.xml`, `Content/BackgroundCreatures/BackgroundCreaturePrefabs.xml`,
  `Content/Characters/*/*.xml` (`<ai combatstrength stayinabyss>`, `disabledistance`,
  `<swarmbehavior>`, `<petbehavior>`), `Barotrauma.runtimeconfig.json` (globalization-invariant
  mode); DLC `DLC/Home & Harbor/filelist.xml`, `Content/Events/RandomEventsCampaign.xml`,
  `RandomEventsLinear.xml`, `EventSets.xml`

---

## 1. Creature sources in a level

Every non-human character in a level comes from one of these paths. "Intensity" = counted by
the event manager's enemy danger (`events.md` §6 step 2; §5 here). "Saved" = can be written to
the campaign `creatures` element (§11).

| Source | When | Who runs it | Where specified | Notes |
|---|---|---|---|---|
| Monster events of the round's event sets | created at the first manager update, placed when their set has started and the spawn conditions hold | single player / server | `events.md` §10; data patterns §3–§9 here | the bulk of all monsters |
| Monster events started by `TriggerEventAction` or the next-round queue | when queued | same | `events.md` §5.8, §10.7 | uninitialised: they place **nothing** |
| `SpawnAction` of scripted events | when the action runs | same | `event-actions.md` §6 | pets (Orangeboy, Psilotoad), passive or hatchling species, story monsters |
| Missions | mission start or mission logic | same | `missions.md` §6.3, §7 | flagged "do not save" (§11) |
| Thalamus (wreck AI) defence cells | first wreck AI update, then reinforcements | same | `level-ruins-wrecks.md` §5.4 | defensive agent Leucocyte (combat strength 40); the offensive agent Terminalcell (20) is spawned by Thalamus items' own effects |
| Wreck corpses that turn into husks | round start | same | `level-ruins-wrecks.md` §6 step 8 | `HuskProbability` of the generation parameters |
| Husk transformation of an infected human | affliction threshold | same | `afflictions.md` §7.2 | |
| `<SpawnCharacter>` status effects (pet eggs, monster abilities) | effect application | same | `status-effects.md` §10 | Vanilla eggs: `Content/Items/Pets/PetEggs.xml` |
| Creatures carried over from the previous round | round start (campaign) | same | `save-format.md` §5.8; §11 here | |
| Debug console spawns | console | same | `debug-console.md` | |
| **Background creatures** | level generation (client) | every client, locally | **§12 here** | not characters; no gameplay effect |

Outpost NPCs and human enemies (pirates) are humans and are out of scope here.

---

## 2. How the event data scales monsters (vanilla 1.15.40.0)

The engine rules are in `events.md` §4.3–§4.5 (root set pick, allowed sets, `CreateEvents`).
This section states how the shipped data uses them; it is what decides "which monsters can
appear at difficulty d in biome b".

### 2.1 Root set families (Data)

Root sets that can hold monster events (collection order = content load order, `events.md`
§2.5):

| File | Roots | Level type | `campaign` | Selection key |
|---|---|---|---|---|
| `randomevents_lineardifficulty.xml` | `Difficulty level 0` [0, 1], `1` [1, 10], `2` [10, 20], …, `10` [90, 100] (bands of 10) | connection | false | difficulty only |
| `randomevents_campaign.xml` | `Caverns entry` [0, 1], `Caverns1`, `Caverns2`, `Caverns Transition` [0, 15], `Ridge`, `Ridge to Plateau` [15, 35], `Plateau1` [35, 40], `Plateau2` [40, 50], `Plateau to Sea` [45, 50], `GreatSea` [50, 65], `Wastes` [65, 100] | connection | true | difficulty and level generation parameters (§2.3) |
| `Events/EventSets.xml` | `outpostevents` (outpost levels), `transitevents` [0, 80] (additive, scripted stowaway only), three `endzone` select-always sets (scripted only) | | true | |
| DLC `RandomEventsCampaign.xml` | select-always additive biome sets (`Plateau_…`, `GreatSea_…`, `Wastes_…`: Pentalith, Mudraptor_cyborg), `Submarinepests` (scripted Scurrywag events) | connection | true | biome |
| DLC `RandomEventsLinear.xml` | `Difficulty level 5/6/7 - DLC` [40, 50], [50, 65], [65, 100] (select-always, additive) | connection | false | difficulty |
| DLC `EventSets.xml` | `dlcoutpostevents` (select-always, additive; outpost levels): edible passive fish per biome, monsters near player-owned outposts | outpost | true | biome, location type |

Every vanilla `MonsterEvent` is an inline event inside one of the two `randomevents_*` files
(2384 elements); no `MonsterEvent` has a `biome` attribute and no vanilla set below the root
has one. **So in vanilla (without the DLC) monster selection never depends on the biome**:
the biome only changes the level geometry (how many caves, ruins, wrecks, beacon stations and
abyss positions exist, through the level generation parameters) and the background creatures
(§12).

### 2.2 Difficulty

- Root bands are inclusive at both ends (`events.md` §4.4). A difficulty exactly on a band
  border (10, 20, …; campaign 15, 35, 50, 65) makes **two** roots valid; the weighted pick
  then chooses between them (one draw, §13.1).
- Child sets in vanilla have no difficulty range of their own (defaults 0…100, not
  inherited), so once a root is chosen all its children are eligible.
- Difficulty here is the level data difficulty (forced difficulty if set). The campaign's
  `ExtraEventManagerDifficulty` changes only the **pacing** settings (`events.md` §4.2), never
  the root band.
- Outside the campaign (mission mode, sandbox) the level difficulty and biome are chosen
  independently (`LevelData.CreateRandom`: difficulty given, else `Range(30, 80)` on the
  synced stream; biome given, else the first biome allowed by the generation parameters, else
  a random biome). In the campaign a location connection's difficulty is clamped into its
  biome's range (`campaign-map.md` §3.3; vanilla Cold Caverns 0…14.9, Europan Ridge 15…34.9,
  Aphotic Plateau 35…49.9, Great Sea 50…64.9, Hydrothermal Wastes 65…79.9; the end connection
  100).

### 2.3 Generation-parameter commonness (campaign)

Campaign roots in the same band are told apart by the level generation parameter set of the
level (`events.md` §4.4 "commonness of a set for the level": override for the level's
parameters identifier, else the start outpost's, else the end outpost's, else default):

| Root | Default | Overrides (Data) |
|---|---|---|
| `Caverns entry` | 1 | — |
| `Caverns1` | 0 | `ColdCavernsBasic` 1 |
| `Caverns2` | 0 | `ColdCavernsAdvanced` 1, `ColdCavernsMaze` 1 |
| `Caverns Transition` | 0 | `ColdCavernsTransition` 1 |
| `Ridge` | 0 | `RidgeBasic` 1, `RidgeAdvanced` 0.5 |
| `Ridge to Plateau` | 0 | `RidgeAdvanced` 1 |
| `Plateau1`, `Plateau2`, `GreatSea`, `Wastes` | 1 | — |
| `Plateau to Sea` | 0 | `PlateauBasic` 1 |
| `transitevents` | 1 | — (additive) |

A zero-commonness set is still an **allowed** set: it takes part in the "exactly one allowed
set → no draw" test and in the walk (it can only be returned when the scaled draw is exactly
0 and it comes first).

### 2.4 Pacing by difficulty

The event manager settings (`events.md` §2.7) are chosen by `clamp(difficulty +
ExtraEventManagerDifficulty, 0, 100)`: higher difficulty = higher starting threshold, faster
threshold growth and (from `Medium` up) a shorter freeze while the crew is away. Vanilla
cooldown is 60 s everywhere. Inside the data, each band also raises the waves' `maxintensity`
(§3.6 table), the abyss reset time falls (§7) and amounts grow.

### 2.5 Not scaled by difficulty

- Monster health: only the campaign setting `NonCrewVitalityMultiplier` (0.5…3, applies to
  every character not on the player team; `character-health.md` max vitality). Level
  difficulty does not touch character params.
- Character params (speed, damage, AI) do not depend on the level.

### 2.6 Hunting grounds

Sets with `disableinhuntinggrounds` create no events in a level with hunting grounds
(`events.md` §4.5 step 1). In vanilla only the `abyss` sets use it: **hunting-grounds levels
have no abyss monster events**; their danger comes from the hunting-grounds side mission
(`missions.md` §5.2 B4).

---

## 3. The standard population sets (Data)

The vanilla roots use one child layout, more or less complete: `Caverns Transition` and every
campaign root above it, and `Difficulty level 2`…`10`, have all of the children below;
`Difficulty level 1` has caves, ruins, both wreck sets and four **unnamed** waves (identifiers
`Difficulty level 1-<index>`), no beacon and no abyss set; `Caverns2` has caves, beacon and
three waves; `Caverns entry` and `Caverns1` have only waves; `Difficulty level 0` is empty.
Child sets inherit
`leveltype`, `allowatstart`, `exhaustible`, `ignorecooldown`, `ignoreintensity`,
`delaywhencrewaway`, `onceperlevel`, `triggereventcooldown`, `ResetTime` (`events.md` §2.4);
they do **not** inherit difficulty, intensity window, distance or time gates.

| Child (identifier) | Kind | Gates (Data) | Spawn type | Effect |
|---|---|---|---|---|
| `caves` (one or two) | random, `percave`; second one full | none; ignores cooldown (per-X default), not delayed when crew away, still waits for intensity ≤ threshold | `cave` | one pack per cave from 6–8 species; the second set adds independent Mantis rolls (p 0.2 each) |
| `beaconstation_populate` | random over child sets | none | `beaconstation` | encounter layer + husks/crawlers/mudraptors, bandits (`requiredspawnpointtag` `beacon_bandit`), nests (`beacon_crawler`, `beacon_mudraptor`), or empty |
| `ruins` | full, `perruin` | none | `ruin` with spawn point tags | swarmfeeders, guardians, husks per ruin; child sets for encounters and workshop guardians (§3.9) |
| `wreck_encounters` | random over child sets, `perwreck` | none | `wreck`, tag `encounter` | fights staged between two species, or empty (30 %) |
| `wrecks` | random over child sets, `perwreck` | none | `wreck` | husks playing dead (`playdeadprobability 1.0`), crawlers, mudraptors |
| `abyss` | random | `resettime`, `disableinhuntinggrounds` | `abyss` | one abyss monster (§7) |
| `first`, `second`, `third`, `fourth` | random over child sets | `mindistancetraveled`, `minmissiontime`, `maxintensity`, `allowatstart="false"` | `mainpath,sidepath` | the main-path waves (§3.6) |

`triggereventcooldown="false"` on every population set: starting them never starts the
cooldown, so only the waves pace each other.

### 3.1 When the population sets start

At the first manager update the root starts (it has no events of its own; `allowatstart`
true), all its children are appended, and in the extra pass of the same tick every
population set whose gates pass starts too (`events.md` §5.2). Their monster events become
active in that tick and choose their spawn positions at their first update; the creatures
appear later, when a player comes close (§4).

### 3.2 Caves

Per cave (filter "position belongs to cave i"): one entry of the random set (equal weights in
vanilla), probability 1. Positions: the cave's branch ends (`level-generation.md` §8.2 step 7;
type `cave`, or `abyss cave` below the abyss start — vanilla never spawns `abysscave`).
Default spawn distance 8000 px, no line-of-sight test (§4).

### 3.3 Beacon stations

`beaconstation_populate` is not per-beacon: its events use every beacon station position. In
a level without a beacon station they find no position and are disallowed at their first
update. Child sets that need a spawn point tag are not allowed when no waypoint carries it,
which changes the weights (§13.1 step 3).

### 3.4 Ruins

- Direct events of `ruins` get the per-ruin filter. Each names a spawn point tag
  (`swarmfeeder`, `fractalguardian`, `husk`, `workshopguardian`, `mazehusk`): the creature
  appears at a random `Enemy` waypoint with that tag inside **that** ruin's submarine; a ruin
  without such a waypoint disallows the event.
- Ruin positions belong to a ruin, not to a submarine, so **no line-of-sight test** applies:
  the creatures appear as soon as a player submarine or player character is within the spawn
  distance (default 5000 px; `entrance2` encounters 1500), visible or not (derived).
- Indoor area: no scatter.
- Fractal guardians (`Fractalguardian`, `Fractalguardian2/3`) stay in the ruin by their AI and
  hide in `guardianshelter` items (`ai-enemy.md` §4.3); swarmfeeders form one swarm per event
  (§6.1).

### 3.5 Wrecks

- `perwreck` counts only wrecks whose wreck AI is absent or dead at round start
  (`events.md` §4.5 step 2). A wreck with a living Thalamus gets **no** population events, and
  its positions are removed from every monster event while its brain lives
  (`events.md` §10.3); it is defended by Thalamus cells instead (`level-ruins-wrecks.md` §5.4).
- Default spawn distance 3000 px (vanilla `wrecks` children use 1500 for crawlers, mudraptors,
  prowlers). The positions belong to the wreck submarine, so the line-of-sight rule applies:
  seen from a player submarine → wait; seen from a player character → the event is disallowed
  for the rest of the round (`events.md` §10.4).
- Husks in `wrecks/husks` play dead on spawn (`playdeadprobability 1.0`) and are never counted
  as monster strength (§5.2).
- Independently of events, wreck corpses can be husks (`level-ruins-wrecks.md` §6;
  `HuskProbability` of the generation parameters).

### 3.6 Main-path waves

Each wave is a random set over child sets ("packs"); the chosen pack is a full set whose
events all spawn together. Gates of the wave set: it cannot start while **both** the travelled
distance is below `mindistancetraveled` (or there is no main submarine) **and** the round
time is below `minmissiontime` (`events.md` §5.5 step 3); it needs the reference entity at
least 50 m from the start and end exit segments; current intensity within [0,
`maxintensity`] and ≤ threshold; cooldown ≤ 0. The chosen pack then starts in the extra pass
of the same tick (its own gates are the defaults) and its monster events start the 60 s
cooldown.

Wave gates (Data; distance fraction / seconds / `maxintensity`):

| Root | first | second | third | fourth |
|---|---|---|---|---|
| `Caverns entry` | 0.5 / 300 / 0.10 | — | — | — |
| `Caverns1` | 0.3 / 180 / 0.10 | 0.6 / 900 / 0.10 | — | — |
| `Caverns2` | 0.25 / 180 / 0.15 | 0.5 / 600 / 0.15 | 0.75 / 1800 / 0.15 | — |
| `Caverns Transition` | 0.2 / 180 / 0.2 | 0.4 / 600 / 0.2 | 0.6 / 1800 / 0.2 | 0.8 / 100000 / 0.2 |
| `Ridge` | 0.15 / 120 / 0.3 | 0.3 / 600 / 0.3 | 0.5 / 1800 / 0.3 | 0.7 / 100000 / 0.3 |
| `Ridge to Plateau` | 0.15 / 120 / 0.4 | 0.3 / 600 / 0.4 | 0.5 / 1800 / 0.4 | 0.85 / 100000 / 0.4 |
| `Plateau1` | 0.15 / 120 / 0.45 | 0.4 / 600 / 0.45 | 0.6 / 1800 / 0.45 | 0.8 / 100000 / 0.45 |
| `Plateau2` | 0.15 / 120 / 0.5 | 0.3 / 300 / 0.5 | 0.6 / 1200 / 0.5 | 0.8 / 100000 / 0.5 |
| `Plateau to Sea` | 0.15 / 120 / 0.6 | 0.3 / 300 / 0.6 | 0.6 / 1200 / 0.6 | 0.8 / 100000 / 0.6 |
| `GreatSea` | 0.15 / 120 / 0.7 | 0.3 / 300 / 0.7 | 0.5 / 1200 / 0.7 | 0.7 / 100000 / 0.7 |
| `Wastes` | 0.1 / 120 / 0.8 | 0.3 / 300 / 0.8 | 0.5 / 1200 / 0.8 | 0.8 / 100000 / 0.8 |
| `Difficulty level 1` … `10` | 0.2 / 180 / m | 0.4 / 600 / m | 0.6 / 1800 / m | 0.8 / 100000 / m |

with m = 0.1, 0.15, 0.2, 0.3, 0.4, …, 0.9 for levels 1…10 (level 1: 0.1, level 2: 0.15,
level 3: 0.2, then +0.1 per level). `Plateau1` also has a separate `watcher` set (0.2 / 140 s / `maxintensity` 1.0).
A `minmissiontime` of 100000 s makes the fourth wave depend on distance alone.

### 3.7 Nested packs

A pack may itself contain events **and** a random child set (vanilla `watcher` in
`Difficulty level 4+`: a Watcher, `maxamountperlevel 1`, `triggereventcooldown="false"` on
the event, plus one of three escort packs). When it starts, the Watcher becomes active
without starting the cooldown; its unnamed child set (`watcher-1`) and then the chosen escort
pack start in further passes of the same tick, and the escort's events start the cooldown.

### 3.8 Identifiers that appear in history

Unnamed child sets get `<parent>-<index>` (vanilla `molochs-0`, `molochs-1`, `watcher-1`),
inline events `<set>-<index>` (`events.md` §2.4). Child set identifiers repeat across roots
(`first`, `crawlers`, `husks`). They matter only for outpost-level history and finished-event
counts.

### 3.9 Child sets of per-ruin/cave/wreck sets (derived; reproduce)

`CreateEvents` repeats the whole body once per ruin/cave/wreck, and the per-area filter is
given only to events created **directly** in the per-area set. Consequences of the recursion
rules of `events.md` §4.5:

1. **No filter for children**: events created by a child set (vanilla `ruin_encounters`'
   packs, `workshop_guardians`, every pack of `wreck_encounters` and `wrecks`) have no spawn
   filter. They use the positions of **all** ruins (all non-Thalamus wrecks) and pick one at
   random (unsynced) when they first update.
2. **Re-creation replaces**: each `CreateEvents(child)` first forgets that child's events. A
   full child set run once per area (DL4+ `workshop_guardians`) keeps only the events of the
   **last** area's run. A random child set keeps whichever grandchildren were picked: picking
   the same grandchild again (e.g. `wrecks/husks` for two wrecks) replaces its earlier events;
   different grandchildren accumulate.
3. **The draws still happen** for every area, in order, so the manager's generator advances
   exactly as if every run were kept.

So a level with two wrecks that both roll `husks` gets one husk group, placed at one of the
two wrecks at random — not one per wreck.

### 3.10 Order of the selected events (compatibility-critical)

The manager keeps the selected events in a .NET `Dictionary<EventSet, List<Event>>`.
Initialisation (`events.md` §5.1 step 2: creature creation, i.e. **entity ids**) walks it in
the dictionary's **slot order**, which is insertion order only while nothing has been removed:

- `CreateEvents(S)` removes S's entry first. If S had an entry, its slot becomes free.
- The next **new** key added to the dictionary (S again, or any other set) takes the most
  recently freed slot (LIFO free list), so it is enumerated at the removed set's old position.
  Adding events to an existing key never moves it.
- Clearing the dictionary (round start) resets all slots.

Usually S re-adds itself at once (same slot, no visible change). The order differs when S's
re-creation yields no event (every probability roll failed) and a **later** set adds the next
new key: that later set is then initialised before sets added between them. Abyssal must
model the selected-event map with this slot rule (a slot vector plus a LIFO free list), not
with an insertion-ordered map. (Derived from the reference and the .NET 8 runtime's
dictionary; `events.md` §3 calls the map "insertion ordered" — see "Findings for other specs".)

---

## 4. Spawn placement by area (summary)

The rules are `events.md` §10.3–§10.4; this table is the quick view per vanilla spawn type.
Min. distance = max(sub border width, height, 9000 px) (no 9000 floor in outpost levels),
doubled for `abyss`.

| Type | Position source | Choice | Waits until | Line of sight | Scatter |
|---|---|---|---|---|---|
| `mainpath,sidepath` | path positions not in walls, below the sea floor or in hulls | closest to the reference sub that is ≥ min. distance from every player/AI/respawn sub, preferring positions ahead (greater x); none within 15000 px → the closest one, and wait | every player sub ≥ min. distance (no proximity needed: spawn distance 0) | — | `scatter` (500), sight-checked |
| `cave` | cave branch ends (per-cave filter) | random (unsynced) | a player sub or player within 8000 px | — | `scatter`, must stay in a cave |
| `ruin` | ruin positions (per-ruin filter) → tagged enemy waypoint in the ruin | random | a player sub or player within 5000 px | none (§3.4) | none |
| `wreck`, `beaconstation` | positions in the sub → tagged enemy waypoint in it | random | a player sub or player within 3000 px | seen from a player sub → wait; seen by a player → disallowed | none |
| `abyss` | abyss positions ≥ 20000 px from every main sub at choice time | random | every player sub ≥ 2 × min. distance, and some player sub (not the respawn shuttle) below y = 0 | — | `scatter`, sight-checked |
| `outpost` | outpost waypoints → tagged enemy waypoint | random | — (no default distance) | — | none (unused in vanilla) |

---

## 5. Intensity and monster strength: how living monsters gate spawns

### 5.1 The gate

A set that does not ignore intensity starts only while **current intensity ≤ threshold** and
inside its own `[minintensity, maxintensity]`; vanilla waves use `maxintensity` 0.1…0.9
(§3.6), which is usually stricter than the threshold. The intensity rises by at most 0.2 per
5 s computation and falls by at most 0.0125 per computation (0.0025/s) (`events.md` §6
step 8). So any monster pressure delays the next wave long after the pressure ends.

### 5.2 What counts

Per 5 s computation, for every character that is enabled, not incapacitated, not
handcuffed, not a pet and not "untargetable" (`events.md` §6 step 2):

- enemy AI with combat strength ≥ 20:
  - **monster strength** m += strength, **except** species with `stayinabyss="true"` in their
    `<ai>` element — vanilla: Charybdis, Endworm, Latcher **and all husk species** (Husk,
    Humanhusk, Husk_chimera, Husk_exosuit, Husk_prowler; they set it together with
    `avoidabyss="true"`, so it has no movement effect for them);
  - danger e += strength / 500 if inside a hull of the main sub (or a sub docked to it), else
    += strength / 5000 if its selected AI target belongs to any submarine;
- afterwards e += m / 5000, plus hostile human subs, clamped to [0, 1].

Disabled creatures (beyond their `disabledistance`, default 25 000 px; Moloch and Watcher
30 000; abyss monsters 100 000; `game-loop.md` §4.1) and creatures not yet spawned (disabled
by event) do not count. Creatures below combat strength 20 never count (vanilla Molochbaby 1,
passive DLC fish 1, Swarmfeeder 10).

### 5.3 Combat strengths (Data, first `<ai>` element)

| Species | Strength | Species | Strength |
|---|---|---|---|
| Crawler | 100 | Hammerhead | 400 |
| Crawlerhusk | 150 | Hammerheadgold | 500 |
| Spineling | 120 | Hammerheadmatriarch | 550 |
| Mudraptor_unarmored | 160 | Bonethresher | 500 |
| Tigerthresher | 200 | Spineling_giant, Watcher | 600 |
| Mudraptor | 240 | Crawlerbroodmother | 800 |
| Mantis | 250 | Moloch | 1250 |
| Husk (not counted in m) | 90 | Molochblack | 2000 |
| Husk_prowler (not counted in m) | 300 | Fractalguardian, Fractalguardian2 | 550 |
| Latcher / Charybdis / Endworm (not in m) | 7000 / 8000 / 10000 | Leucocyte / Terminalcell | 40 / 20 |

### 5.4 Worked numbers

Healthy crew, no damage (all other intensity terms 0):

- A pack of 1 Bonethresher + 3 Tigerthreshers alive and idle: m = 1100 → e = 0.22 →
  intensity settles at 0.22. In `Difficulty level 3` (`maxintensity` 0.2) **no further wave
  can start** while all four live, even if they never attack. Killing the Bonethresher drops
  m to 600 → 0.12.
- Same pack, all four targeting the sub: each also adds strength / 5000, so e = 1100/5000 +
  1100/5000 = 0.44.
  After they die, the intensity falls 0.0125 per 5 s: from 0.44 to 0.2 takes 20 computations
  = 100 s.
- One crawler inside the main sub: 100/500 = 0.2 plus 100/5000 = 0.02 → 0.22: one boarding
  crawler alone blocks every `maxintensity ≤ 0.2` wave.
- A Charybdis circling far below (not targeting): contributes nothing (stays in the abyss);
  when it selects the sub as target: 8000/5000 = 1.6 → e clamped to 1.

Leaving a pack behind beyond its disable distance stops it counting (it is disabled), which
is the intended way the original lets the crew outrun pressure.

---

## 6. Swarms, pets and passive creatures

### 6.1 Swarms from monster events

When the last creature of one monster event has been placed, the creatures of **that event**
whose AI defines `<swarmbehavior>` become one swarm (`ai-enemy.md` §16.2 membership; members
without swarm behaviour are left out; an event with one creature forms a swarm of one).
Creatures of different events never share a swarm, even inside one pack (vanilla
`crawlerswarm`: the crawlers are one swarm, the broodmother is her own). Vanilla character
files declaring swarm behaviour (Data): Ancient, Bonethresher, Crawler, Crawlerbroodmother,
Crawlerhusk, Hammerhead, Hammerheadgold, Hammerheadmatriarch, Hammerheadspawn, Mudraptor,
Mudraptor_unarmored, Spineling, Spineling_giant, Spineling_morbusine, Swarmfeeder,
Tigerthresher (plus variants that inherit it, `character-params.md` variants). Swarms are not
saved.

### 6.2 Pets

A pet is any character whose AI has `<petbehavior>` (vanilla: Balloon, Orangeboy, Peanut,
Psilotoad, Huskcontainer, Defensebot, Mudraptor_pet). Pets never come from monster events.
They come from egg items (`<SpawnCharacter>` effects) and from scripted `SpawnAction`s. Pets
are skipped by the intensity computation, live and act by `ai-enemy.md` §17, and are carried
between rounds when inside a player submarine (§11).

### 6.3 Passive creatures

"Passive" is not an engine flag: it is a species whose target table makes it flee or ignore
humans and whose combat strength is below 20 (so it never counts for intensity). Vanilla
spawns passive or juvenile species only through scripted events (`mudraptor_passive`,
`Mudraptor_hatchling`, `Crawler_hatchling`, `orangeboy`, `psilotoad` via `SpawnAction`). The
DLC adds **edible fish** in outpost levels through monster events
(`outpostevents.dlc.ediblefish.<biome>`: Ferrulus, Illusoroid, Tatterfish, Charyb, Ashacle;
six or nine entries of 2–4 creatures, each with probability 0.5, on `mainpath,sidepath`;
Ferrulus: combat strength 1, flees humans). These DLC species share their names with
background creature prefabs but are real characters; the two never interact.

---

## 7. Abyss monsters

- **Sets**: every vanilla root from `Caverns Transition` / `Difficulty level 2` up has an
  `abyss` set: a random set of one entry among Latcher, Charybdis, Endworm (Data):

  | Root | Species (equal weight) | `resettime` (s) |
  |---|---|---|
  | `Caverns Transition`, `Ridge`, `Difficulty level 2` | Latcher | 0 (Caverns Transition, DL2), 1200 (Ridge) |
  | `Ridge to Plateau`, `Plateau1`, `Difficulty level 3` | Latcher, Charybdis | 900, 720, 1200 |
  | `Plateau2`, `Plateau to Sea`, `GreatSea`, `Wastes` | Latcher, Charybdis, Endworm | 600, 420, 300, 180 |
  | `Difficulty level 4` … `9` | Latcher, Charybdis, Endworm | 900, 720, 600, 480, 240, 120 |
  | `Difficulty level 10` | Charybdis, Endworm | 60 |

- **Start**: the set starts at the first update (allowatstart, no distance gate) when the
  cooldown is 0 and intensity ≤ threshold; the event chooses a random abyss position at least
  20 000 px from every main submarine **at that moment** (usually while the sub is still near
  the start, far above).
- **Spawn**: as soon as some player submarine is below y = 0 (`level-generation.md` §7:
  below the abyss start line is the abyss; y = 0 is the level's nominal bottom) and every
  player submarine is at least 2 × max(border size, 9000 px) away from the position. No
  proximity requirement. Scatter as for the main path.
- **Behaviour**: `stayinabyss` keeps them between the abyss start and end (`ai-enemy.md`
  §13.6); disable distance 100 000 px; not counted as monster strength (§5.2).
- **Respawn**: the event takes the set's `ResetTime` (it has none of its own). When the
  monster is dead the event waits `resettime` seconds, then **finishes**; the set is then
  recreated mid-round (`events.md` §5.6): new draws on the manager's generator (a new species
  pick), new characters (new entity ids, same seed text "0" + level seed), and the set waits
  for its gates again. With `resettime` 0 (Caverns Transition, DL2) there is one abyss monster
  per round at most.
- Hunting-grounds levels have none (§2.6). The end biome uses `Wastes` (difficulty 100).

---

## 8. Outpost levels

Vanilla outpost levels (`outpostevents`) hold no monster events. The DLC's
`dlcoutpostevents` adds the edible fish (§6.3) and, near player-owned outposts, one of
Swarmfeeder 4–5 (commonness 150), Crawler_hatchling 1–2, Tigerthresher_hatchling 1–2 (50 each),
probability 0.6. In outpost levels the min. distance to a submarine is only its border size
(no 9000 px floor), so these appear close to the outpost.

---

## 9. The end of a level and the end biome

- **Exit zones**: sets with `allowatstart="false"` (all waves) cannot start while the
  reference entity is within 50 m (5000 px) of the start **or** the end exit segment
  (`events.md` §5.5 step 1). The last wave (`fourth`, distance 0.7–0.85) therefore never starts
  in the final 50 m before the exit; a wave that already started still spawns there.
- Monster events already active keep running until the round ends; spawns scheduled with a
  delay are dropped when the round ends (`events.md` §10.4).
- **End biome** (`endzone`): connection levels have difficulty 100 → root `Wastes` plus the
  scripted select-always `outpostevent.endoutpostentrance`; the final creatures belong to the
  end-level missions (`missions.md` §5.2, §7.14).

---

## 10. After spawning

- Behaviour: `ai-enemy.md` (targets, latching, swarms, abyss zone, fleeing).
- **Disable/enable by distance** each tick (`game-loop.md` §4.1): beyond `disabledistance` a
  creature is disabled (frozen, not counted for intensity); dead **enemy-AI** creatures beyond
  it are removed at once (spawn/remove queue). Within 90 % it is enabled again.
- **Despawn of corpses** (`events.md` §10.8): corpse timer, faster for enemy AI and far away.
- **`maxamountperlevel`** counts every character of the species in the character list,
  **including corpses** until they are removed (e.g. Watcher limit 1: a second Watcher pack
  waits while the first Watcher's corpse exists, and without a reset time is disallowed).
- **Stall quirk** (derived): the event's "spawn ready" is set inside the delayed placement of
  its **last** creature. If that creature was removed before its delayed placement ran, the
  event never becomes ready: it never finishes and never resets. Reproduce (no visible effect
  except a set that never resets).

---

## 11. What is saved

- **Nothing of the event or level population is saved**: selected events, active events,
  spawn positions, unspawned creatures, swarms, abyss reset timers and background creatures
  are lost when the round ends; the next round regenerates everything. Per-level history only
  affects outpost levels (`events.md` §8).
- The campaign `creatures` element (`save-format.md` §5.8) stores every **living, non-human**
  character that is inside a **player** submarine at save time and is not flagged "do not
  save". This includes hostile monsters that boarded the sub (a crawler hiding in the
  ballast is carried into the next round), but not mission monsters (monster missions set the
  flag; `SpawnAction` can set it too) and not pets outside the sub (the original's
  "owned pets outside" branch is unreachable). Unspawned event creatures are not in the
  character list and are never saved. (UNVERIFIED U3.)
- Hunting-grounds flags and event history are level data (`campaign-map.md` §13.4).

---

## 12. Background creatures [client]

Purely visual fish, jellyfish, clouds and lightning drawn in the level background with
parallax. Not characters, no physics, no collisions, no sounds, no network, not saved, not
loaded by servers (the server build treats the content file as an unread file with a blank
hash, `content-hash.md`).

### 12.1 Content

Content type `BackgroundCreaturePrefabs`; root element `backgroundcreatures` (case-insensitive)
holds one prefab per child element; a file whose root is any other element is a single prefab
(generic prefab file rules, `content-packages.md`; overrides and `Clear` as usual).
Identifier: the `identifier` attribute, else the **element name** (vanilla uses element names:
`Irma`, `Ferrulus`, …). Name = element name.

Attributes (case-insensitive; defaults):

| Attribute | Default | Meaning |
|---|---|---|
| `speed` | 1 | px/s; also the weight of wander and obstacle steering |
| `wanderamount` | 0 | > 0 enables wandering (only the sign matters) |
| `wanderzamount` | 0 | depth wobble (§12.5) |
| `swarmmin`, `swarmmax` | 1, 1 | group size, max inclusive |
| `swarmradius` | 200 | spawn spread and group cohesion distance (px) |
| `swarmcohesion` | 0.2 | weight of the group's average velocity |
| `mindepth`, `maxdepth` | 10, 1000 | parallax depth range (0 = level plane, 10000 = far) |
| `fadeoutdepth` | 10000 | depth of full fade to the level background colour |
| `fadeout` | true | fade with depth |
| `disablerotation`, `disableflipping` | false, false | |
| `scale` | 1 | |
| `commonness` | 1 | default weight |
| `maxcount` | 1000 | see §12.3 step 5 |
| `flashinterval`, `flashduration` | 0, 0 | > 0 interval: invisible except during periodic flashes |

Children (names case-insensitive): `sprite`, `lightsprite`, `deformablesprite` (with
`<SpriteDeformation>` children, `character-rendering.md` §6.3), `deformablelightsprite`,
`overridecommonness` (`leveltype` identifier, `commonness` float default 1; first per key wins).
Sprites load lazily.

**Commonness in a level**: no level data, or its generation parameters have an empty
identifier → `commonness`. Else the override keyed by the generation parameters identifier,
else by their old identifier (if any), else by the level's **biome** identifier, else
`commonness`. (Vanilla keys overrides by biome identifiers, plus `ridgebasic`,
`ridgeadvanced`, `plateautransition`.)

### 12.2 Vanilla data (Data, 22 prefabs; commented-out ones excluded)

Sorted by identifier (the order used in §12.3):

| Prefab | speed | swarm | depth | other | weights (default; overrides) |
|---|---|---|---|---|---|
| Ashacle | 80 | 1–3, r 300 | 5000–8000 | | 0; plateau 100, great sea 40, wastes 20 |
| Behemoth | 20 | 1 | 6000–10000 | scale 10, `maxcount` 1, light sprite | 0; great sea 1 |
| BioluminescentAlgae | 10 | 1, r 1000 | 1000–10000 | scale 2, deformable + light | 0; great sea 100, `plateautransition` 20 |
| Charyb | 80 | 1–3, r 500 | 5000–8000 | | 0; great sea 100, plateau 20 |
| Crawless | 30 | 1–3, r 300 | 5000–8000 | | 0; ridge 100, plateau 40 |
| Decaporoid | 30 | 1–5, r 300 | 5000–8000 | | 0; ridge 100, cold caverns 20 |
| Devilstail | 20 | 1–10, r 500 | 5000–8000 | | 0; plateau 100, ridge 40, great sea 20, wastes 20 |
| Ferrulus | 20 | 1–20, r 600 | 5000–8000 | | 0; cold caverns 100, ridge 40 |
| Flutterfish | 200 | 1–10, r 500 | 5000–8000 | | 0; ridge 100, plateau 40 |
| GlowingJellyfish | 20 | 3–10, r 1000 | 5000–8000 | deformable + light | 10 |
| IceCloud | 10 | 1, r 1000 | 1000–10000 | scale 2, deformable + light | 0; great sea 100, `plateautransition` 20 |
| Illusoroid | 40 | 1–3, r 300 | 5000–8000 | | 0; ridge 100, cold caverns 40, plateau 20 |
| Irma | 200 | 2–10, r 500 | 5000–8000 | scale 0.25 | 10 |
| Lightning1/2/3 | 20 | 1 | 8000–10000 | flash 15/16/18 s, 0.5 s; no fade | 0; great sea 10 |
| Obsidianfish | 20 | 1–3, r 300 | 5000–8000 | | 0; cold caverns 100, ridge 60 |
| PaasselkaDevil1 | 20 | 1 | 3000–10000 | scale 5 | 0; `ridgebasic` 1, `ridgeadvanced` 1 |
| Punkfish | 30 | 1–3, r 300 | 5000–8000 | | 0; plateau 100, ridge 40 |
| Tatterfish | 200 | 1–10, r 500 | 5000–8000 | | 0; ridge 80, plateau 60 |
| Thistlefish | 80 | 1–10, r 500 | 5000–8000 | | 0; ridge 100, plateau 40 |
| ThunderCloud | 20 | 1 | 5000–7000 | scale 10 | 0; great sea 10 |

`BackgroundCreatureAmount` (generation parameters, default 80; vanilla 80 everywhere).

### 12.3 Spawning (end of level generation, client only)

Called once per level, after level resources and the outpost power-up (`level-generation.md`
§23 step 7). The manager is created with the level and cleared when the level is removed.

Stream: the **client-only** stream (`random.md` §3.1). It was reseeded together with the
synced stream at the start of item generation (`MTRandom(SH(level seed))`) and nothing else
draws from it in between (derived: the background creatures are its only user), so the
initial creatures are a pure function of the level seed, the prefabs, the generation
parameters and the level waypoints.

1. Clear the creature list. Available prefabs = all prefabs sorted by identifier text,
   ordinal (the game runs in globalization-invariant mode, `Barotrauma.runtimeconfig.json`;
   vanilla names give the same order under any comparison). None → stop.
2. count = min(`BackgroundCreatureAmount`, 100). Level waypoints W = the waypoints that belong
   to no submarine (main path, side paths, caves, abyss tunnels; ruins are submarines and
   excluded), in waypoint list order.
3. For i in 0…count − 1 (one **group** per iteration; client-only draws, in this order):
   1. Group centre: W non-empty → wp = W[`Int(|W|)`]; centre = (trunc(wp.x) − 3,
      trunc(wp.y) + 3) (the waypoint rectangle's corner) + `Vector(200)`. Else centre =
      `Vector(2000)`.
   2. Prefab = weighted pick (`random.md` §3.5, one draw, **no** numeric-id sorting) over the
      available prefabs with weights = commonness in this level (§12.1). Quirk: when every
      weight is 0 the draw is 0 and the walk returns the **first** prefab (`0 ≤ 0`); the
      "nothing picked → stop" branch is unreachable with a non-empty list.
   3. amount = `Range(swarmmin, swarmmax + 1)` (int).
   4. For each of the amount members: offset length = `Range(0, swarmradius)` (float), then
      offset = `Vector(length)`; create the creature at centre + offset (§12.4).
   5. amount > 1 → the members form a group (§12.5). Then if the number of creatures of this
      prefab now **exceeds** `maxcount` (strictly), remove the prefab from the available list;
      none left → stop. (So `maxcount 1` allows two Behemoths: the check runs after each
      group.)

Note the amount is the number of **groups**: vanilla spawns 80 groups, e.g. about 400
creatures in Cold Caverns (§13.4).

### 12.4 One creature

Construction (draws in this order):
1. A steering manager for it (its wander angle `U(0, 2π)` on the **unsynced** stream,
   `ai-pathfinding.md` §6.3).
2. Client-only: velocity x = `Range(−speed, speed)`, y = `Range(−speed, speed)`, z =
   `Range(0, wanderzamount)`; depth = `Range(mindepth, maxdepth)`; wall-check timer =
   `Range(0, 5)`.
3. Deformations: for `deformablesprite` and then `deformablelightsprite`, each
   `<SpriteDeformation>` child in order: if its `sync` ≥ 0 and this creature already has a
   deformation with the same lower-case `type` and sync, **reuse** it (so a light sprite's
   deformation with a matching type and sync shares the body's instance, ignoring its own
   parameters — vanilla IceCloud and GlowingJellyfish); otherwise create a new one (its random
   phase is unsynced, `character-rendering.md` §6.6) whose parameter set is the prefab's j-th
   body deformation's (j counts new deformations within the current sprite element; a light
   sprite with more new deformations than the body has would fail in the original — not in
   vanilla; Abyssal reports and skips). A deformation resolution above the sprite's
   subdivisions is a warning. The ragdoll-only flags (`stopwhenhostisdead`, `onlyinwater`) have
   no effect here.
4. Flash timer = `Range(0, flashinterval)` on the **unsynced** stream.

State: position (world px), velocity (x, y, z), depth, alpha 1, flipped false, group, timers.

### 12.5 Update (every simulation tick, client)

Driven from the level update (`game-loop.md` §2.2) with the game camera.

**Visibility** (manager): a timer starts at 0; each tick, if the timer < 0: rebuild the
visible list and set the timer to 1 s; else timer −= dt. (So the first rebuild happens on the
second tick.) Rebuild: for every creature, its extents E (below) against the camera's world
view V (left x, top y, width, height; Y up), margin 500: visible iff E.right ≥ V.x − 500 and
E.left ≤ V.x + V.w + 500 and E.top + E.height ≥ V.y − V.h − 500 and E.top ≤ V.y + 500 (E as
an integer rectangle, see below). Visible creatures are kept sorted by depth, **deepest
first** (insert before the first entry with a smaller depth). **Only visible creatures are
updated**; the others are frozen in place until visible again.

**Extents**: draw position D (below), scale s = max(1 − depth/10000, 0.05) × `scale`; box
min = max = D; for each present sprite in the order sprite, light sprite, deformable sprite,
deformable light sprite: min.x = min(min.x, min.x − w·ox·s), min.y = min(min.y, min.y −
h·oy·s), max.x = max(max.x, max.x + w·(1 − ox)·s), max.y = max(max.y, max.y + h·(1 − oy)·s),
where (w, h) = sprite size, (ox, oy) = relative origin. (Each sprite extends the box already
extended by the previous ones — reproduce.) Rectangle = (trunc(min), trunc(max − min)).

**Per visible creature, in order:**
1. position += (vx, vy) × dt; depth = clamp(depth + vz × dt, mindepth, maxdepth).
2. Flash (`flashinterval` > 0): timer −= dt; timer > 0 → alpha 0; else alpha =
   sin(−timer / `flashduration` × π) × M(T, T × 0.5) (M = cached Perlin map,
   `perlin-noise.md` §3.2; T = total time as float); if timer < −`flashduration`: timer =
   `flashinterval`.
3. Wall check timer −= dt; at ≤ 0 with a level loaded: timer = 5; obstacle direction o := 0;
   then the first that applies: y > level height → o = (0, 1); y < 0 → (0, −1); x < 0 →
   (−1, 0); x > level width → (1, 0); else the cells near the position at depth 1
   (`level-generation.md` "cells near p"): average of (cell centre − position) over the cells
   whose centre is within 5000 px; if any: obstacle distance := length of that average, o :=
   its unit vector. (The distance is **not** updated in the four boundary cases: it keeps its
   last value, initially 0.)
4. Group (if any): mid = average of the members' positions in sim units (÷ 100); d = distance
   to mid × 100; if d > `swarmradius`: seek mid with weight (d / `swarmradius` − 1) × speed;
   then add the members' average velocity (x, y) × `swarmcohesion`.
5. `wanderamount` > 0: wander with weight speed (no level-edge avoidance).
6. o ≠ 0: add −o × (1 − obstacle distance / 5000) × speed.
7. Steering update with speed (`ai-pathfinding.md` §6.1–§6.3: the accumulator persists
   between ticks and is clamped to speed; its result becomes the creature's steering S).
8. `wanderzamount` > 0: phase += `Range(−wanderzamount, wanderzamount)` (unsynced); vz =
   sin(phase) × speed.
9. velocity = velocity + ((Sx, Sy, vz) − velocity) × dt (unclamped lerp; z keeps vz).
10. If |vx| > 0.1 × speed: flipped = (not `disableflipping`) and vx < 0 (else unchanged).
11. Deformations: update every own deformation instance once; combine the body's and the light
    sprite's lists into their grids for the body / light deformable sprite size with the flip
    (`character-rendering.md` §6.5).

### 12.6 Drawing

- **Draw position** D: if depth ≥ 0: D = position − (position − camera centre) × depth /
  10000 (parallax toward the camera centre), else position.
- **Where**: inserted into the level objects' **back** list when that list is rebuilt
  (`level-objects.md` §6.4 step 5): the manager's current visible creatures, in its order
  (deepest first), each placed by z = depth among the back objects (after the last entry with
  z ≤ depth; not at index ≥ 600). Because the back list is rebuilt only when the camera's grid
  range changes (or a refresh is forced), a creature that becomes visible while the camera
  stays within the same 2000 px buckets is not drawn until the next rebuild, and one that
  stays in the list is drawn even after it left the visible set (UNVERIFIED U2). Drawn only
  when zoom > 0.05.
- **Colour**: `fadeout` → lerp(white, level background colour, depth / `fadeoutdepth`)
  (amount clamped to [0, 1], channels truncated), else white; then "× alpha", which in this
  colour type multiplies **only the alpha channel** (A = trunc(A × alpha), clamped to 0…255).
  A = 0 → not drawn.
- **Rotation**: 0 with `disablerotation`; else atan2(−vy, vx), minus π when flipped.
- **Sprite** (if any): at (D.x, −D.y), rotation, scale s, mirrored when flipped, layer depth
  min(depth / 10000, 1). **Deformable sprite** (if any): with its current deformation (or reset
  when none) at (D.x, D.y, min(depth/10000, 1)), its origin, rotation, scale (s, s), colour,
  mirrored when flipped. The batch is restarted (non-premultiplied, linear wrap, depth read)
  whenever drawing switches between objects with and without a deformable sprite.
- **Lights**: in the light map pass (`world-rendering.md` §4, additive "background creature
  lights"), every creature of the manager's visible list draws its light sprite and
  deformable light sprite the same way with colour white × alpha.

### 12.7 Not affected by

Game state (no reaction to submarines, sonar, explosions, characters), pause (they update
with the simulation tick; paused → no update), the server, other clients' cameras (each
client updates only what its own camera sees, so clients drift apart after spawning).

---

## 13. Worked examples

### 13.1 Mission mode, Cold Caverns, difficulty 30 (vanilla, no DLC)

Outside the campaign Cold Caverns can be combined with any difficulty (§2.2); in the campaign
Cold Caverns connections never exceed 14.9 (§13.2). Assume: event history empty (always so
outside the campaign), no hunting grounds, a level with 2 caves, 1 ruin, 1 wreck without a
living Thalamus, no beacon station. G = the manager's generator = `MTRandom(SH(level seed))`.

**Settings** (synced stream, authority only): d = 30 → only `Easy` [15, 35] → one draw,
`Easy` (threshold 0.3, +0.006/s, cooldown 60 s, crew-away freeze effectively unlimited).

**Root pick** (G): select-always none. Allowed roots: `Difficulty level 3` [20, 30] and
`Difficulty level 4` [30, 40] (campaign roots dropped, `transitevents` dropped as a campaign
set, `endzone` sets fail the biome). Draw g1: r = (float)g1 × 2 (single precision) → DL3 if
r ≤ 1, else DL4: **50 % / 50 %**.

**If DL3** — `CreateEvents(DL3)`, full set without entries; children in order, all valid
(draws on G; "p+f" = probability draw, then prefab pick draw when it passes):

| # | Child | Draws | Outcome (eligible monsters and weights) |
|---|---|---|---|
| 1 | `caves` (random, per cave) | per cave: entry pick, p (always passes), prefab pick = 3 | per cave one of: Crawler 2–3, Crawlerhusk 2–3, Spineling 2–3, Mudraptor_unarmored 2–3, Mudraptor 1–2, Tigerthresher 1–2, Mantis 1 (scatter 2000): 1/7 each |
| 2 | `caves` (full, per cave) | per cave, 2 entries: p+f | Mantis ×1 with p 0.2, twice per cave (≥ 1 extra Mantis: 36 %) |
| 3 | `beaconstation_populate` | 1 child pick (allowed: `beaconstation_encounters` 40, `empty` 30 — the three tagged sets are not allowed without their waypoints) | encounters 57.1 % (then the encounter layer and a pick husks 40 / crawlers 30 / mudraptors 30), empty 42.9 %. Without a beacon their monster events are disallowed at first update |
| 4 | `ruins` (full, per ruin) | 6 × p+f, then `ruin_encounters` pick (1) and its pack (2 × p+f) | Swarmfeeder 5–6 (p 1), Fractalguardian2 (0.5), Fractalguardian (0.2), Husk (0.5), Husk (0.25), Fractalguardian at `workshopguardian` (1); one encounter pack of Fractalguardian + Crawler at `encounter_entrance1/2/3` or `encounter_chambers1` (25 % each; unfiltered, §3.9) |
| 5 | `wreck_encounters` (random children, per wreck) | 1 pick + pack (p+f per entry) | crawler_vs_husk, crawler_vs_mudraptor, crawler_vs_thresher, mudraptor_vs_thresher 15 % each; husks 10 %; empty 30 % |
| 6 | `wrecks` (random children, per wreck) | 1 pick + pack | husks 50 % (2 Husk playing dead + Husk_prowler p 0.25), crawlers 30 % (3 single crawlers, the third p 0.75), mudraptors 20 % |
| 7 | `abyss` (random) | entry pick, p, prefab = 3 | Latcher 50 %, Charybdis 50 %; reset 1200 s |
| 8–11 | `first`…`fourth` | per wave: 1 pack pick, then the pack's draws (a random sub-pack adds 1 pick) | first–third: spinelings, crawlers, molochs, mudraptors, hammerheads, threshers at 1/6.5 = 15.4 % each, watcher 0.5/6.5 = 7.7 %; fourth: 7 packs at 1/7, `crawlers` appears twice (28.6 %), no watcher |

Pack contents in DL3 (amounts min–max): spinelings = Spineling 4–5 + Spineling_giant 0–1;
crawlers = (`crawlerswarm`: Crawler 3–4 + Crawlerbroodmother 0–1) or (Crawlerhusk 4–5), 50/50;
molochs = (Moloch, scatter 3000) or (Molochbaby 4–6 scatter 2000 + Moloch offset 10000), 50/50;
mudraptors = Mudraptor_unarmored 2–3 + Mudraptor 1–2; hammerheads = Hammerhead 2 +
Hammerheadgold 0–1; threshers = Bonethresher 1 + Tigerthresher 3–4; watcher = Watcher 1.
(The fourth wave's second `crawlers` set is Crawler 4–6 or CrawlerHusk 4–6.)

**If DL4**: same layout with bigger amounts, `maxintensity` 0.3, `abyss` Latcher / Charybdis
/ Endworm 1/3 each with reset 900 s, cave packs 2–4, ruins add a second swarmfeeder roll,
Husk_prowler and `mazehusk`, the `workshop_guardians` child set (unfiltered, last ruin wins,
§3.9), `mudraptors` = Mudraptor 3 + Mudraptor_veteran 0–1, and the `watcher` pack brings an
escort (§3.7).

**Round timeline (DL3, Easy)**: tick 1: all eleven population and wave sets are pending; the
population sets start; the abyss event picks a position ≥ 20 000 px from the sub. The `first`
wave starts once (distance ≥ 0.2 or round time ≥ 180 s) and the sub is ≥ 50 m from both exit
segments and intensity ≤ 0.2; its pack spawns at the main-path position closest ahead of the
sub that is ≥ 9000 px from it. The `second` wave additionally needs the 60 s cooldown to have
run out and the intensity back at ≤ 0.2 (§5.4). Caves spawn when the sub comes within 8000 px
of a cave end, the ruin within 5000 px, the wreck within 3000 px (1500 for `wrecks`
crawlers/mudraptors/prowler) and out of sight; the abyss monster when the sub dives below y = 0.

### 13.2 Campaign, Cold Caverns and Europan Ridge

**Cold Caverns, difficulty 10, parameters `ColdCavernsBasic`**: allowed campaign roots in
collection order: `Caverns1` (1), `Caverns2` (0), `Caverns Transition` (0), `transitevents`
(1, additive). Draw: total 2 → `Caverns1` 50 %, `transitevents` 50 %; in the latter case it
becomes the additive set and a second draw among the non-additive allowed roots (`Caverns1`
1, `Caverns2` 0, `Caverns Transition` 0) returns `Caverns1` (r < 1 ≤ 1). Either way the
monsters come from `Caverns1` only: two waves (0.3 / 180 s and 0.6 / 900 s, `maxintensity`
0.1), each one of Crawler 2–3 or Mudraptor_unarmored 1–2 (50/50). **No cave, ruin, wreck,
beacon or abyss population at all** in `ColdCavernsBasic` levels. (`ColdCavernsAdvanced`/`Maze`
→ `Caverns2`: caves (Crawler/Spineling/Mudraptor_unarmored), beacon, three waves at
`maxintensity` 0.15; `ColdCavernsTransition` → `Caverns Transition`: full population incl.
ruins, wrecks and a Latcher.) At difficulty ≤ 1 (`Caverns entry` [0, 1], commonness 1) the
first level is also eligible: total 3 with `Caverns1`.

**Europan Ridge, difficulty 30**: `RidgeBasic`: `Ridge` 1, `Ridge to Plateau` 0,
`transitevents` 1 → `Ridge` in 100 % of rounds (directly 50 %, via the second pick 50 %).
`RidgeAdvanced`: `Ridge` 0.5, `Ridge to Plateau` 1, `transitevents` 1 (total 2.5): first pick
`Ridge` 20 %, `Ridge to Plateau` 40 %, `transitevents` 40 % → second pick `Ridge` 1/3,
`Ridge to Plateau` 2/3. Overall `Ridge` 33.3 %, `Ridge to Plateau` 66.7 %. With the DLC
enabled `Submarinepests` (≥ 7.5, start location of an allowed type) is added in addition as a
select-always additive set (scripted Scurrywag events only).

### 13.3 Intensity pacing (DL3, Easy)

`first` starts at t = 180 s (distance still < 0.2): threshers (1100 strength) start the 60 s
cooldown (over at t = 240 s) and reset the threshold to 0.3. They spawn when the sub is clear
of them, attack at t ≈ 300 s; the intensity reaches 0.44 within 15 s; all dead at t = 400 s;
back to 0.2 at t ≈ 500 s (20 steps of 0.0125). `second` could not start before t = 600 s
anyway (distance < 0.4 assumed), so it starts at the first update after t = 600 s at which
the intensity is ≤ 0.2 and the reference entity is outside both exit zones. Had the
threshers stayed alive and enabled, `second` would wait until at least one died or they were
left beyond 25 000 px (§5.4).

### 13.4 Background creatures, Cold Caverns (any difficulty)

Weights (generation parameters have no override; biome `coldcaverns` overrides apply):
Decaporoid 20, Ferrulus 100, GlowingJellyfish 10, Illusoroid 40, Irma 10, Obsidianfish 100;
total 280 (Ferrulus and Obsidianfish 35.7 % each, Illusoroid 14.3 %, Decaporoid 7.1 %,
GlowingJellyfish and Irma 3.6 %). Walk order: Ashacle(0), Behemoth(0), BioluminescentAlgae(0),
Charyb(0), Crawless(0), Decaporoid, Devilstail(0), Ferrulus, Flutterfish(0), GlowingJellyfish,
IceCloud(0), Illusoroid, Irma, Lightning1–3(0), Obsidianfish, … Expected creatures per group:
Ferrulus 10.5, Obsidianfish 2, Illusoroid 2, Decaporoid 3, GlowingJellyfish 6.5, Irma 6 →
≈ 5.5 per group, ≈ 440 creatures for 80 groups.

---

## 14. Random number summary

| Draws | Stream | Exact? |
|---|---|---|
| Root pick, `CreateEvents` (entry picks, probability rolls, prefab picks, child set picks), in the order of `events.md` §4.3–§4.5 including the per-area repetitions of §3.9 | manager's `MTRandom(round seed)` | **exact** (decides the monsters) |
| Reset-time recreation of a set mid-round (§7) | same generator, at that moment | exact |
| Event manager settings pick | synced, authority only | exact on the authority |
| Monster counts, enclosed-area position pick, spawn waypoint pick, PvP sub pick, the 50 % remote-sub draw, scatter (length, then angle; up to 10 tries) | unsynced | free (`random.md` §8) |
| Creature appearance/AI choice | per character `MTRandom(SH("<i>" + level seed))` (`character-params.md`) | exact; note every event's i-th creature has the same seed text |
| Background creature spawning (§12.3–§12.4 step 2) | client-only, fresh `MTRandom(SH(level seed))` | exact for screenshot parity |
| Background creature wander angle, flash timer, depth wobble, deformation phases, steering wander | unsynced | free |

---

## 15. Sounds

None of the mechanisms in this spec plays a sound. Monster sounds come from the characters
(`character-params.md` `<sound>`, `world-audio.md`); monster music depends on spawned
creatures and the music intensity (`events.md` §15). Background creatures are silent.

---

## 16. Abyssal design notes

- Monster events and population: `abyssal-sim` event manager (`events.md` §16). The selected
  event map must follow §3.10 (slot vector + LIFO free list); add a debug dump of the selected
  events in initialisation order for parity checks.
- Background creatures are client presentation: their state lives with the level's client
  visuals (next to level object presentation, `level-objects.md` §6), is created from the level
  build (the client-only stream state after generation belongs to the level build result, so the
  spawn can run on the round-build job), updated in the client part of the tick from the camera,
  and passed to the renderer through the render snapshot (draw position, depth, scale,
  rotation, flip, colour, deformation grids). They never enter the ECS `World` of the authority.
- The combat-strength and `stayinabyss` lookups for intensity read the character's AI params
  already loaded for the enemy AI.

---

## 17. Edge cases and quirks (reproduce)

1. Per-area child sets: no filter, re-creation replaces, draws still consumed (§3.9).
2. Selected-event order follows dictionary slot reuse (§3.10).
3. Ruin events have no line-of-sight test (§3.4).
4. Husks never count as monster strength (`stayinabyss`), abyss monsters likewise (§5.2).
5. `maxamountperlevel` counts corpses (§10).
6. An event whose last creature was removed before placement never finishes (§10).
7. Background creature weighted pick: all-zero weights return the first prefab; `maxcount` is
   a strict "more than" check after each group (§12.3).
8. Background creature extents grow cumulatively per sprite; obstacle distance is stale in the
   boundary cases (§12.5).
9. Invisible background creatures are frozen; draw-list membership changes only on level object
   list rebuilds (§12.5, §12.6).
10. A light-sprite deformation with the same type and sync as a body deformation is shared
    (§12.4).
11. Hostile monsters inside the player sub are saved and come back next round (§11).
12. Zero-commonness root sets still count as allowed sets (§2.3).

---

## UNVERIFIED (needs the running game)

- **U1** Event selection parity, including the per-area child behaviour of §3.9 and the order
  of §3.10. Check: in mission mode with a fixed level seed containing two wrecks, start the
  round three times (`debugdraw` on, the event list in the debug HUD after round start) and
  compare the selected events and their order with Abyssal's dump for the same seed; repeat
  with two ruins at difficulty ≥ 30 (`workshop_guardians`). Also covered by `events.md` U1
  (root collection order).
- **U2** Background creature draw-list staleness (§12.6). Check: park the camera (free camera,
  no movement) in a Cold Caverns level and watch a school of Ferrulus swim into view; it should
  appear only when the camera moves to the next 2000 px bucket. Screenshot before and after a
  small camera move.
- **U3** Monsters inside the player sub saved between rounds (§11). Check: let a crawler board
  the sub in a campaign, kill nothing, dock at the outpost and save; open
  `gamesession.xml` inside the `.save` and look for a `creature` element with
  `speciesname="Crawler"`; load and see it in the sub.
- **U4** Background creature spawn determinism (§12.3): the shipped build draws nothing else
  from the client-only stream between the item-generation reseed and the spawn. Check: start
  the same mission-mode seed twice with the camera at the same spot and compare screenshots at
  the first frame (creatures frozen out of view do not matter; visible ones must match).

## Decisions for the user

None. (All quirks are original behaviour and compatibility-relevant or cheap; background
creatures reproduce the client-only stream so screenshots can match.)

## Findings for other specs

Items 1–3 (`events.md`) were handed to the events agent. Items 4–6 applied 2026-12-21:
`level-generation.md` §23 step 7 and §28, `level-objects.md` §6.4 step 5, `save-format.md` §5.8,
`game-loop.md` §2.2.

1. `events.md` §3 says the selected events map is "insertion ordered"; it is a .NET dictionary
   whose enumeration follows slot reuse (§3.10). Update `events.md` §3 and §5.1 step 2 to point
   here.
2. `events.md` §4.5: state explicitly that child sets of per-ruin/cave/wreck sets get no spawn
   filter and that their re-creation per area replaces earlier events (§3.9).
3. `events.md` §10.3/§10.4: ruin positions have no submarine, so the line-of-sight rule never
   applies to ruins (§3.4); add the "last creature removed → never ready" stall (§10).
4. `level-generation.md` §23 step 7 and §28 ("background creatures … later spec") and
   `level-objects.md` §6.4 step 5 ("later spec"): now `level-creatures.md` §12.
5. `save-format.md` §5.8: add that hostile monsters inside a player sub are saved (only the
   "do not save" flag excludes them; mission monsters set it).
6. `game-loop.md` §2.2: the background creature update is `level-creatures.md` §12.5.

## Test plan

Hand-written fixtures only (`crates/abyssal-content/tests/fixtures/events/`,
`…/fixtures/background_creatures/`).

1. **Per-area recursion** (§3.9): a root with a `perwreck` random set over two child sets, a
   `perruin` full set with a full child set; a fake level with 2 wrecks and 2 ruins; a scripted
   generator (a list of `NextDouble` values returned in order, failing the test if more or
   fewer are requested). Assert: the number and order of draws; the child events have no
   filter; the same child picked twice keeps one event list; the full child keeps the last run.
2. **Dictionary order** (§3.10): sets A, B, C where B is recreated with all probability rolls
   failing before C adds its first event; assert initialisation order A, C, B… exactly as the
   slot rule gives; plus the trivial case (re-add in place).
3. **RNG draw order for a whole root** (`random.md` §9): a hand-written copy of the DL3 layout
   (our own minimal XML, not the vanilla text) with 2 caves, 1 ruin, 1 wreck, no beacon;
   `MTRandom(12345)`; assert the exact sequence of draw kinds and the resulting event list.
   Same for a root pick at a band border (two allowed sets, one draw) and a single allowed set
   (no draw).
4. **Commonness by generation parameters** (§2.3): zero-commonness sets counted as allowed;
   additive first pick followed by the non-additive re-pick.
5. **Intensity gate** (§5): characters with given strengths, `stayinabyss`, pets, disabled,
   below 20; expected m, e and the start/no-start decision of a set with `maxintensity` 0.2
   over successive 5 s computations (the 100 s fall of §5.4).
6. **Background creature spawn** (§12.3–§12.4): prefabs out of identifier order in the file;
   commonness lookup chain (generation identifier, old identifier, biome, default); all-zero
   weights → first prefab; `maxcount` 1 → two creatures possible; waypoint corner offset
   (−3, +3); no level waypoints → `Vector(2000)`; with `MTRandom(SH("testseed"))` as the
   client-only stream assert the first group's prefab, amount, positions, velocities, depths
   and timers.
7. **Background creature update** (§12.5): visibility rectangle and margin, first rebuild on
   the second tick, deepest-first order, frozen invisible creatures, flash alpha over one
   interval, boundary obstacle with stale distance, group seek weight, flip threshold, velocity
   lerp, depth clamp; extents accumulation with two sprites.
8. **Drawing values** (§12.6): parallax position, scale floor 0.05, colour fade with the
   clamped lerp and alpha-only multiply, rotation with flip.
9. **Save** (§11): a crawler inside the player sub at save time is written; a monster with
   "do not save" is not; a creature outside any sub is not.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`):

10. Load the vanilla event files and assert the tables of §2.1, §2.3, §3.6 and §7 (bands,
    overrides, wave gates, abyss species and reset times) and the 2384 monster events.
11. For "mission mode, Cold Caverns, difficulty 30" (§13.1) assert the eligible roots and the
    per-child weights; for `ColdCavernsBasic` at 10 and `RidgeAdvanced` at 30 (§13.2) the root
    probabilities.
12. Load `BackgroundCreaturePrefabs.xml` and assert 22 prefabs, the sorted order and the Cold
    Caverns weights of §13.4.

Parity (`crates/abyssal-parity`, need the original): the selected-event dumps of U1; background
creature screenshots of U4.

## Ledger notes (applied 2026-12-21)

- `ledger/events.toml`, `Barotrauma/BarotraumaShared/SharedSource/Events/EventManager.cs` —
  append: "Selected-event dictionary slot order, per-area child recursion consequences,
  intensity exclusions (stayinabyss, pets, < 20). (spec: level-creatures.md §3.9, §3.10, §5)"
- `ledger/events.toml`, `…/Events/MonsterEvent.cs` — append: "Per-area placement summary, ruin
  LOS exception, swarm per event, last-creature stall. (spec: level-creatures.md §3.4, §4, §6.1,
  §10)"
- `ledger/events.toml`, `…/Events/EventSet.cs` — append: "Vanilla population layout and
  scaling. (spec: level-creatures.md §2–§3)"
- `ledger/map.toml`, `Barotrauma/BarotraumaClient/ClientSource/Map/Levels/BackgroundCreatures/BackgroundCreature.cs`
  — status `studying`, source `reference`, notes "Construction draws, update, extents,
  drawing. (spec: docs/specs/level-creatures.md §12.4–§12.6)"
- `ledger/map.toml`, `…/BackgroundCreatures/BackgroundCreatureManager.cs` — status `studying`,
  notes "Client-only spawn draws, groups, maxcount, visibility. (spec: level-creatures.md §12.3,
  §12.5)"
- `ledger/map.toml`, `…/BackgroundCreatures/BackgroundCreaturePrefab.cs` — status `studying`,
  notes "Attributes, children, commonness lookup. (spec: level-creatures.md §12.1–§12.2)"
- `ledger/contentmanagement.toml`, `…/ContentFile/BackgroundCreaturePrefabsFile.cs` — status
  `studying`, notes "Generic prefab file, root `backgroundcreatures`, blank hash, server
  ignores. (spec: level-creatures.md §12.1; content-hash.md)"
- `ledger/gamesession.toml` (or wherever `CampaignMode.cs` is tracked) — append: "SaveCreatures
  effective rule incl. hostile monsters in the player sub. (spec: level-creatures.md §11;
  save-format.md §5.8)"
- `ledger/levels.toml`, `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Level.cs` — append:
  "Background creature manager creation/spawn/update call sites, client-only stream state.
  (spec: level-creatures.md §12.3)"

## Implementation status (Abyssal, 2026-12-22)

- Creature sources (§1), scaling (§2) and the standard sets (§3) are data; the event manager that
  runs them is `events.md` §21. Every kind of level gets its events at the round start, areas and
  child sets included (`sim/events/round_start.rs`).
- §3.9, §4, §6.1, §7: `sim/events/monster.rs` (creatures made at the round start and held back,
  placement, swarms, abyss reset). §5: `sim/music.rs`. §10: `sim/creatures.rs`.
- Beacon stations: the layers of nests and ambushes (`LayerAction`, `event-actions.md` §10.10) are
  switched on, so their eggs and spawn points match the monsters.
- Destination requirements (`events.md` §9.1) are evaluated.
- Mission creatures: `missions.md` status. Creatures leave alone whom a mission marks with
  `ignorebyai`.
- §11: `crates/abyssal-world/src/campaign/creatures.rs` (`save-format.md` §5.8).
- §12 (2026-12-22): `abyssal-content/src/background_creatures.rs` (prefabs),
  `crates/abyssal/src/view/background_creatures.rs` (spawning from the level seed, motion,
  pictures), drawn between the back objects by `view/level_objects.rs`; install test
  `creatures_swim_behind_the_level`. Deviation: they are put between the objects in every frame,
  so the original's delay (§12.6: a creature that becomes visible is drawn only once the object
  list is rebuilt) does not happen. Their lights go through the map of the limb lights.
- Not implemented: appearance seeds are not the original's.

Tests: `cargo test -p abyssal-sim --test level_events`; install: `cargo test --release -p
abyssal-world --test level_events_install -- --ignored --nocapture --test-threads 1`
(`every_biome_chooses_its_monsters`).

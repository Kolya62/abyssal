# Events: event manager, event sets, monster and scripted events (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79 (`$ABYSSAL_REFERENCE_SRC`), .NET 8.
Describes the event system of a round: event content (event prefabs, event sets, event
manager settings, event sprites), how the event manager picks events for a level from its
own seeded generator, the intensity model that paces them, the timers and gates between
events, monster events (where creatures enter the level), artifact and malfunction events,
the scripted-event runner (actions, labels, targets, state), the event log, what the
campaign save keeps, the multiplayer messages and the music input. The individual actions of
scripted events are in the companion spec `event-actions.md`. Written in our own words; no
code copied. Constants and formulas are reproduced because behaviour depends on them.

Markers: "Derived" = read from the reference source, not yet seen in a running game.
"Data" = read from the install (`$ABYSSAL_GAME_DIR`, read
only; nothing copied into the repository). **UNVERIFIED** = needs the running game; each has
its check in §17.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `C/` =
`Barotrauma/BarotraumaClient/ClientSource/`, `V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`H/` = `DLC/Home & Harbor/SharedSource/`.

Related specs (not repeated here):

- `event-actions.md`: every action type, the action protocol, conversations, spawning.
- `missions.md`: missions (also spawn monsters themselves: `MonsterMission`, nests,
  abandoned outposts…), mission-triggered events (`TriggerEvent` elements, §6.4 there) and
  mission-owned actions. Missions **do not** go through the event manager's event sets; a
  monster spawned by a mission counts toward `maxamountperlevel` of monster events (§10.5).
- `round-flow.md`: when the event manager's round start, round-end actions, round-end
  registration and round end are called, and the loading-screen wait.
- `save-format.md` §5.5–§5.6, §5.10: where `eventmanager`, `eventlog` and `Metadata` sit in
  `gamesession.xml`. This spec owns their content and meaning (§13).
- `campaign-map.md` §13.4: the level data attributes that hold event history; §10.4 world
  steps (reset of exhausted sets and finished events); this spec owns their meaning (§8, §13.3).
- `level-generation.md`: positions of interest (§12.2, §16), caves, ruins, wrecks, beacon
  stations, start/end positions and exits; `outpost-generation.md` (outpost NPC table, spawn
  points, `triggerevents` of outpost generation parameters).
- `random.md`: `MTRandom` (§2), streams (§3.1), `SH` = `StringToInt` (§4.1),
  `IdentifierToInt` (§4.2), weighted selection (§3.5), seeds (§6.2).
- `game-loop.md` §2.1 (event manager position in the tick), §3.7 (spawn queue), §4.1
  (character disabling by distance).
- `world-audio.md` §14 (music uses the event manager's music intensity).
- `character-params.md` (`combatstrength`, `stayinabyss`, `disabledistance`),
  `ai-enemy.md` (enemy AI state, targets, swarms), `fire.md`, `hull-water.md`.

## Sources

- `S/Events/EventManager.cs`, `C/Events/EventManager.cs` (network reads, debug drawing),
  `V/Events/EventManager.cs` (network writes, conversation responses)
- `S/Events/EventManagerSettings.cs`, `S/ContentManagement/ContentFile/EventManagerSettingsFile.cs`
- `S/Events/EventSet.cs` (event sets, event sprites, all-prefab registry)
- `S/Events/EventPrefab.cs`, `S/Events/Event.cs`
- `S/ContentManagement/ContentFile/RandomEventsFile.cs`
- `S/Events/MonsterEvent.cs`, `S/Events/ArtifactEvent.cs`, `S/Events/MalfunctionEvent.cs`
- `S/Events/ScriptedEvent.cs`, `S/Traitors/TraitorEvent.cs` (boundary only)
- `S/Events/EventLog.cs`, `C/Events/EventLog.cs`, `V/Events/EventLog.cs`
- `S/Events/EventActions/EventAction.cs` (action instantiation, used by the runner)
- `S/Map/Levels/LevelData.cs` (event history, non-repeatable events, finished events,
  exhausted sets), `S/Map/Levels/Level.cs` (`PositionType`, positions of interest,
  `IsAllowedDifficulty`, `GetRandomItemPos` call), `S/Map/Map/Map.cs` (world step resets,
  discovery and visit order), `S/Map/Map/Location.cs` (`Reset`)
- `S/GameSession/GameSession.cs` (`StartRound`, `Update`, `EndRound` call sites),
  `S/GameSession/GameModes/CampaignMode.cs` (`DisableEvents`, save-and-quit registration,
  load of `eventmanager`/`eventlog`), `S/GameSession/GameModes/CampaignSettings.cs`
  (`ExtraEventManagerDifficulty`), `C/GameSession/GameModes/SinglePlayerCampaign.cs`,
  `V/GameSession/GameModes/MultiPlayerCampaign.cs` (round-end registration)
- `S/Characters/Character.cs` (`DisabledByEvent`, despawn timer), `S/Map/WayPoint.cs`
  (`GetRandom`), `S/Utils/ToolBox.cs`, `S/Extensions/IEnumerableExtensions.cs`
- `S/Events/Missions/Mission.cs` (event triggering by missions: boundary only)
- `S/Prefabs/PrefabCollection.cs` (enumeration order)
- Data: `Content/ContentPackages/Vanilla.xml` (13 `RandomEvents` files, one
  `EventManagerSettings` file), `Content/EventManagerSettings.xml`,
  `Content/randomevents_campaign.xml`, `Content/randomevents_lineardifficulty.xml`,
  `Content/Events/*.xml`, `Content/Tutorials/*Events.xml`; DLC
  `DLC/Home & Harbor/filelist.xml` and `Content/Events/*.xml`

---

## 1. Overview

- One **event manager** per game session (created with the session, in every game mode).
  It holds the round's chosen event sets and events, the active events, the intensity
  values, timers, the event log and the queue of events for the next round.
- **Event sets** (content) describe which events can happen in which levels: nested sets,
  random or full selection, gates (distance travelled, round time, intensity), commonness.
- **Events** are instances of **event prefabs**: `MonsterEvent` (spawns creatures),
  `ScriptedEvent` (runs actions), `ArtifactEvent`, `MalfunctionEvent`, and the multiplayer
  `TraitorEvent` (a scripted event run by the traitor manager).
- At round start the manager picks sets and events with its own Mersenne Twister seeded from
  the level seed and the level's event history (§4). During the round it starts pending sets
  when the cooldown, the intensity threshold and each set's own conditions allow (§5), and
  updates active events. At round end it registers history (§8).
- Only single player and the multiplayer **server** run events. A multiplayer client's
  manager only computes the intensity (for music) and applies the server's event messages
  (§14).

---

## 2. Content

### 2.1 Files and root elements

`RandomEvents` content files (any number, any package). The loader reads the root element:

| Element (case-insensitive) | Meaning |
|---|---|
| `RandomEvents` | container: each child is read with these rules |
| `Override` (any element that is an override element, `content-packages.md`) | each child read with override = true |
| `EventPrefabs` | each child is a **standalone event prefab** (§2.3); a `TraitorEvent` child is a traitor event prefab |
| `EventSprites` | each child is an **event sprite** (§2.6); client only |
| `EventSet` | one **root event set** (§2.4) |
| `Clear` | marks the file as clearing all earlier event prefabs, event sets and event sprites (`content-packages.md` override files) |
| anything else | error "invalid RandomEventsFile element", ignored |

`EventManagerSettings` content files: root `EventManagerSettings` with one child per
settings prefab (§2.7), or a single settings element as root.

After any `RandomEvents` file is loaded, unloaded or the collections are re-sorted, the
**all-event-prefab registry** is rebuilt (§2.5).

Vanilla (data): 13 `RandomEvents` files: `randomevents_lineardifficulty.xml` (11 root sets),
`randomevents_campaign.xml` (11 root sets plus prefabs), `Events/FactionEvents.xml`,
`Events/OutpostEvents.xml` (also event sprites), `Events/OutpostEventsLegacy.xml`,
`Events/TraitorEvents.xml` (35 traitor events, event sprites), `Events/EventSets.xml` (5 root
sets), `Events/MissionEvents.xml`, `Events/MainStoryEvents.xml`, `Events/ChainingEvents.xml`,
`Events/PvPEvents.xml`, `Tutorials/TutorialEvents.xml`, `Tutorials/CampaignTutorialEvents.xml`
(3 root sets). Event kinds used: `MonsterEvent` 2384 (all inline in sets), `ScriptedEvent`
468 (389 standalone, 79 inline), `TraitorEvent` 35. **No** `ArtifactEvent` or
`MalfunctionEvent` is used by vanilla or the DLC.

### 2.2 Event kinds

The event element's name (case-insensitive) chooses the kind: `MonsterEvent`,
`ScriptedEvent`, `ArtifactEvent`, `MalfunctionEvent`, `TraitorEvent` (standalone only; built
as a traitor event prefab). Any other name: error "could not find an event class"; the
prefab still exists but creating an instance fails (logged) and yields nothing.

### 2.3 Event prefabs

Attributes common to every event prefab:

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `identifier` | identifier | standalone: empty; inline in a set: `<set identifier>-<index of the element among its siblings>` | Prefab identifier. |
| `name` | text tag | "" | Display name: lookup of `name`, else `eventname.<identifier>`, else the identifier text. |
| `tags` | identifier set | empty | Used by tag lookups (§11.1). |
| `biome` | identifier | "" | Only in this biome. |
| `faction` | identifier | "" | Only where the level's start location has this faction as primary or secondary faction. |
| `commonness` | float | 1 | Weight among the events of the same set entry. |
| `probability`, alias `spawnprobability` | float, clamped to [0, 1] | 1 | Chance that the set entry produces an event (§4.6). The first attribute present wins. |
| `triggereventcooldown` | bool | true, **false for `ScriptedEvent`** | Whether starting it starts the event cooldown (§5.4). Note the default is decided by the element name (a traitor event is a scripted event subclass but not exactly `ScriptedEvent`, so it defaults to true). |
| `RequiredLayer` | identifier | "" | A loaded submarine must have this entity layer. |
| `RequiredSpawnPointTag` | identifier | "" | Some waypoint must carry this tag. |
| `unlockpathevent` | bool | false | Used to unlock locked map connections from outposts (§11.4). |
| `unlockpathtooltip` | string | `lockedpathtooltip` | Text tag of the tooltip on the locked path (campaign map UI). |
| `unlockpathreputation` | int | 0 | Reputation shown on the locked path. |
| `DifficultyIconCount` | int | −1 | Skulls shown in the event log (§11.2). |

Child `icon` (case-insensitive): a sprite (event log icon); its `color` attribute (default
245,105,105,255) is the icon colour. Kind-specific attributes: §10.1 (monster), §10.9
(artifact), §10.10 (malfunction), §9.1 (scripted).

### 2.4 Event sets

Attributes (names case-insensitive; "inherit" = when absent, the value of the parent set,
or the given default for a root set):

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `identifier` | identifier | see below | |
| `biome` | identifier | "" | Only in this biome (§4.4). |
| `minleveldifficulty` | float | 0 | |
| `maxleveldifficulty` | float | 100, raised to the minimum if lower | |
| `MinMapPosition` | float | 0 | Start location's x / map width, campaign only. |
| `MaxMapPosition` | float | 1, raised to the minimum if lower | |
| `Additive` | bool | false | §4.3. |
| `SelectAlways` | bool | false | §4.3. |
| `leveltype` | `LocationConnection`, `Outpost` (flags; case-insensitive name) | inherit, root default `LocationConnection` | Level types allowed. An unparsable value is an error and leaves the empty value (no level type matches; derived). |
| `Faction` | identifier | "" | Location faction (primary or secondary). |
| `MinPopulation` | int | 0 | Minimum known location population. |
| `locationtype` | identifier list | absent | Location types (or `anyoutpost`); absent = generic set. |
| `minintensity` | float | 0 | Start only while current intensity ≥ this. |
| `maxintensity` | float | 100, raised to the minimum if lower | Start only while current intensity ≤ this. |
| `chooserandom` | bool | false | Pick events/child sets randomly instead of all. |
| `eventcount` | int | 1 | Events to pick with `chooserandom`. |
| `setcount` | int | 1 | Child sets to pick with `chooserandom`. |
| `exhaustible` | bool | inherit, false | §8.2. |
| `mindistancetraveled` | float | 0 | Fraction of the level path travelled before the set may start. |
| `minmissiontime` | float s | 0 | Round time before the set may start. |
| `allowatstart` | bool | inherit, false | If false, the set waits until the reference entity is 50 m from the start and end paths (§5.5). |
| `perruin`, `percave`, `perwreck` | bool | false | Apply the set once per ruin / cave / dead wreck (§4.5). Only one should be set (warning otherwise). |
| `disableinhuntinggrounds` | bool | inherit, false | Skip in levels with hunting grounds. |
| `ignorecooldown` | bool | inherit, else true if any per-ruin/cave/wreck flag | |
| `ignoreintensity` | bool | inherit, false | Ignore the intensity threshold. |
| `delaywhencrewaway` | bool | inherit, else true unless a per-ruin/cave/wreck flag | |
| `onceperlevel`, legacy `onceperoutpost` | bool | inherit, false | §8.3. `onceperlevel` wins when both are present. |
| `triggereventcooldown` | bool | inherit, true | Whether starting the set's events starts the cooldown. |
| `campaign` | bool | true if the level type is `Outpost` (exactly), else inherit, else false | Campaign set (§4.4). |
| `ResetTime` | float s | inherit, 0 | §5.6. |
| `CampaignTutorialOnly` | bool | inherit, false | |
| `RequiredLayer` | identifier | "" | |
| `RequiredSpawnPointTag` | identifier | "" | |
| `ForceAtDiscoveredNr` | int | −1 | §4.4. Error if both forced numbers are set. |
| `ForceAtVisitedNr` | int | −1 | |
| `commonness` | float | 1 | Default commonness. |

A `probability` attribute on a set is a warning ("not supported in event sets"), ignored.

Children, in order:

- `Commonness` (case-insensitive): its `commonness` replaces the default commonness; its
  `Override` children (`leveltype` identifier, `commonness` float default 0) add commonness
  overrides keyed by that identifier (first one per key wins). Despite the attribute name the
  key is compared with **level generation parameter** and **outpost generation parameter**
  identifiers (§4.4).
- `EventSet`: a child set (built recursively with this set as parent).
- `OverrideEventCount` (`locationtype` identifier, `eventcount` int default the set's
  `eventcount`): event count when the level's start location has that type (first per type
  wins).
- Any other element: if it has **no child elements** and its **first attribute** is named
  `identifier` (case-insensitive), it is a **reference entry**: `identifier` is a comma list
  of standalone prefab identifiers; optional `commonness`, `probability` (negative or absent
  = take them from the prefabs, below) and `Faction`. Otherwise it is an **inline event
  prefab** (§2.3) whose default identifier is `<set identifier>-<element index>`, forming an
  entry of one prefab with the prefab's own commonness, probability and faction.

Entry values: commonness = the entry's own, else the **largest** commonness of its existing
prefabs, else 0; probability likewise. Reference identifiers that do not resolve to a
standalone prefab are skipped silently here and reported as errors when the set is used
(§4.5 step 1).

**Identifier**: the `identifier` attribute. If absent: a root set in a core package is a
**fatal load error** for that file (the original throws); in another package a warning, and
the identifier becomes `<package name>-<file path>` followed by `-<i>` for the set element and
for each of its ancestors below the document root, outermost first, where `<i>` is that
element's index among its sibling elements. A child set without identifier gets
`<parent identifier>-<index among its siblings>`. Child set identifiers are **not unique**:
vanilla reuses names such as `first`, `crawlers` under many parents. Only root sets are
registered in the set collection (and can be overridden by identifier); child sets are found
through their parents.

### 2.5 Prefab registries

- Standalone event prefabs: a prefab collection (override rules of `content-packages.md`).
- Root event sets: a prefab collection.
- **All-event-prefab registry**: identifier → prefab. Filled with every standalone prefab
  first (collection order), then the inline prefabs of every set (root sets in collection
  order, depth-first: a set's entries' prefabs, then its child sets); the **first** prefab
  registered under an identifier wins. Event lookups by identifier (triggering, history,
  network) use this registry, so standalone prefabs shadow inline ones with the same
  identifier.
- **Collection order**: the original enumerates prefab collections in a per-process hashed
  order (`campaign-map.md` §2.7). It decides the walk order of the weighted set pick (§4.3)
  and which `SelectAlways` set wins. **Abyssal**: content load order (package order, file
  order, element order), which reproduces one possible run of the original.

### 2.6 Event sprites

`EventSprites` children: a sprite with an `identifier`. Looked up by identifier by
conversation dialogs (`event-actions.md` §5.6). A missing sprite is silently ignored in
release builds.

### 2.7 Event manager settings

One prefab per child element; its identifier is the element name. Attributes (defaults):
`EventThresholdIncrease` (0.0005 per s), `DefaultEventThreshold` (0.2), `EventCooldown`
(360 s), `MinLevelDifficulty` (0), `MaxLevelDifficulty` (100), `FreezeDurationWhenCrewAway`
(600 s). Display name: text `difficulty.<identifier>`, fallback the identifier. Ordered
"by difficulty" = by (min + max) / 2 ascending, ties by numeric prefab id.

Vanilla (data): all with cooldown 60 s.

| Settings | Threshold | Increase /s | Difficulty | Freeze when crew away (s) |
|---|---|---|---|---|
| `Easiest` | 0.2 | 0.005 | 0–15 | 1 000 000 |
| `Easy` | 0.3 | 0.006 | 15–35 | 1 000 000 |
| `Medium` | 0.35 | 0.007 | 35–50 | 1800 |
| `Challenging` | 0.4 | 0.008 | 50–65 | 1200 |
| `Hard` | 0.45 | 0.009 | 65–80 | 600 |
| `Hellish` | 0.5 | 0.01 | 80–100 | 300 |

---

## 3. Manager state and lifecycle

State: the level; the settings in use; the generator and the **round seed**; pending event
sets (ordered list); selected events per set (map set → list with the .NET `Dictionary` slot
order, see the correction below); active
events (list); finished events (set); non-repeatable identifiers registered this round;
queued events (queue); queued identifiers for the next round (queue, saved); current,
target and music intensity; event threshold; cooldown; timers (intensity, distance), the
distance travelled, path length; crew-away flags and timers; the manager's own round
duration; cumulative monster strength per area (main path, ruins, wrecks, caves; debug and
statistics only); the event log; "enabled" (debug console toggle); "events initialised".

**Correction (source: `level-creatures.md` §3.10).** The selected-events map is a .NET
`Dictionary`: it is enumerated in slot order, which is insertion order only while nothing was
removed. Removing a key frees its slot; the next **new** key takes the most recently freed slot
(LIFO free list) and is enumerated at that position; adding events to an existing key never
moves it; clearing resets all slots. `CreateEvents(S)` removes S's entry first, so when S's
re-creation yields no event and a later set adds the next new key, that set is initialised (and
gets its entity ids) earlier than insertion order says. Reproduce with a slot vector plus a
LIFO free list.

Calls (owners in `round-flow.md` / `game-loop.md`):

| Call | When |
|---|---|
| round start (§4) | session round start, after missions started and the objective display was reset |
| update (§5) | every simulation tick, from the session update, after the round duration was advanced and before the game mode and missions |
| entity spawned (§9.4.3) | every time the spawner creates an entity |
| round-end actions (§9.3) | round end, after pending spawns/removals were processed, before missions end |
| register round data (§8.1) | campaign round end (full) or save-and-quit in an outpost (finished only) |
| round end (§8.4) | session round end |
| save / load (§13) | campaign save / load |

---

## 4. Round start

### 4.1 Steps

On a multiplayer client the manager only remembers the level and stops. Otherwise, in order:

1. Clear the time stamps (debug), pending sets, selected events, active events. Server only:
   clear the "missions unlocked this round" and "paths unlocked this round" lists
   (`event-actions.md` §8.5, `UnlockPathAction`).
2. Build a path finder over all waypoints (not ignoring disabled ones). Total path length =
   length of the steering path from the level's start position to its end position (sim
   units); 0 without a level. (Same path finder as `ai-pathfinding.md`; an unreachable end
   gives an infinite length.)
3. Select the settings (§4.2).
4. Round seed and generator (§4.2).
5. Select sets (§4.3) and create their events (§4.5).
6. Outpost levels: extra events (§4.7).
7. Next-round queue (§4.8).
8. Preload content of the selected events (creature files, and the defensive agents and
   status-effect creature spawns of wreck items; loading only, no behaviour).
9. Reset: manager round duration 0, events not initialised, crew not away, crew-away duration
   and reset timer 0, intensity timer 0; compute the intensity once (§6) and set current and
   music intensity to the target; cooldown 0; cumulative strengths 0; distance travelled 0.
   (The distance timer is **not** reset: it continues from the previous round; derived.)

### 4.2 Settings, seed and generator

**Settings**: no settings loaded → error (round start fails). Without a level: test mode on a
client picks one at random from the ordered list (synced stream); otherwise error.
With a level: d = clamp(level difficulty + campaign `ExtraEventManagerDifficulty`
(`campaign-setup.md`; 0 outside a campaign), 0, 100); suitable = settings with min ≤ d ≤ max,
in difficulty order; pick one with `Range(0, count)` on the **synced** stream (one draw even
for a single candidate). None suitable → error and the pick is made from all settings. The
threshold starts at the chosen `DefaultEventThreshold`. (This synced draw happens only on the
authority; clients never make it, so it does not need to stay aligned with clients.) Level
difficulty here = the forced difficulty if the level has one, else the level data's.

**Round seed** = `SH(level seed)`, then XOR `IdentifierToInt(e)` for every identifier `e` of
the level's **event history** (§8.1) in list order. Without a level: 0. The manager's
generator = `MTRandom(round seed)` (it seeds with the absolute value, `random.md` §2.1; the
round seed itself keeps its sign). Every event instance created by the manager (and by
`TriggerEventAction`, missions, outposts) receives the round seed as its seed.

### 4.3 Choosing the root sets

Let "campaign" = the game mode is a campaign.

1. **Select-always sets**: compute the allowed sets (§4.4, with the campaign filter) from all
   root sets (collection order), then keep those with `SelectAlways` (so the campaign filter's
   "any campaign set exists" test sees every allowed root set). For each, skip it if its commonness for this
   level (§4.4) is ≤ 0. Additive ones are all added (§4.5 "add a set"); the **first**
   non-additive one becomes the initial set and is added; later non-additive ones are ignored.
2. No initial set yet → weighted pick (§4.4) among **all** root sets with the campaign filter.
3. If the initial set is additive: it becomes the additive set, and a second weighted pick is
   made among the **non-additive** root sets (campaign filter) for the initial set.
4. Add the initial set, then the additive set (adding a set already pending does nothing).

"Add a set" = append it to the pending list and create its events (§4.5).

### 4.4 Allowed sets and the weighted pick

**Valid for the level** (`IsValidForLevel`):
- campaign map present: relative position = start location x / map width must be within
  [min, max map position] (without a map: 0);
- level data difficulty within [min, max level difficulty] (inclusive);
- the set's level-type flags include the level's type;
- required layer (some loaded submarine has an entity on it) and required spawn point tag
  (some waypoint has it) present when set;
- biome matches when set.

**Valid for the location** (`location` = the campaign's current location, else the level's
start location; none → valid):
- set faction (if any) is the location's primary or secondary faction;
- if the location's population is known (≥ 0), it must be ≥ `MinPopulation`;
- location type to display (`campaign-map.md`) = T. Generic events are included if the level
  is a location connection, or T does not have `IgnoreGenericEvents`;
- set without a location type list → valid iff generic events are included;
- list contains `anyoutpost` and the location has an outpost and T is valid for any-outpost
  events → valid;
- otherwise valid iff the list contains T's identifier or T's non-empty `EventLocationType`.

**Allowed sets** from a candidate list (empty without a level):
1. keep the valid-for-level sets;
2. campaign filter (only when asked): campaign → keep campaign sets if there is any (else a
   warning and keep all); not campaign → drop campaign sets;
3. keep the valid-for-location sets;
4. drop `CampaignTutorialOnly` sets unless single player with a campaign whose tutorial
   setting is on;
5. forced sets (campaign map only, while the map still tracks discovery order — maps of older
   saves do not): discovery index = position of the location in the map's discovery order;
   visit index = position in the visit order, minus the number of earlier visited locations
   without an outpost. If the discovery index is ≥ 0 and some set has
   `ForceAtDiscoveredNr` equal to it → keep only those; else if the visit index is ≥ 0 and
   some set has `ForceAtVisitedNr` equal to it → keep only those; else keep only sets with
   both forced numbers < 0.

**Commonness of a set for the level**: the override for the level's generation parameters
identifier, else for the start outpost's generation parameters identifier, else for the end
outpost's, else the default commonness.

**Weighted pick** (`SelectRandomEvents`):
- exactly one allowed set → that set, **no draw**;
- otherwise: total = sum of commonness over the allowed sets (single-precision values summed
  in double precision and rounded once, as in `random.md` §3.5); r = `(float)NextDouble()` from
  the manager's generator (one draw, **also when no set is allowed**), then r = r × total in
  single precision; walk the allowed sets in order: if r ≤ commonness return the set, else
  r −= commonness (single precision). Nothing returned → no set (no "last positive" fallback,
  unlike `random.md` §3.5).

### 4.5 Creating events for a set (`CreateEvents`)

1. Forget the set's selected events. No level → stop. Hunting grounds in the level and the
   set disables itself there → stop. Exhaustible set already exhausted in this level (§8.2) →
   stop. Report every reference identifier of the set that does not resolve (error per id).
2. Apply count and filters: per-ruin → count = number of ruins, filter i = "position belongs
   to ruin i"; per-cave → caves; per-wreck → loaded wreck submarines whose wreck AI is absent
   or dead (no living defence), filter = "position belongs to that wreck"; otherwise count 1,
   no filter.
3. Suitable entries = entries whose faction (if any) is the start location's primary or
   secondary faction and that contain at least one suitable prefab. **Suitable prefab**:
   biome (if set) equals the level's biome; required layer and spawn point tag present; not in
   the level's non-repeatable list (§8.3); faction (if set) as above.
4. Repeat count times (i = 0…count−1):
   - **Random set** (`chooserandom`):
     - If there are suitable entries: unused = all suitable entries;
       n = the set's event count for the level (the `OverrideEventCount` for the start
       location's type if any, else `eventcount`) **minus** the number of events of this set
       already finished in this level (§8.2). For j < n: stop if every prefab of every unused
       entry has adjusted commonness ≤ 0. Pick an entry with the weighted selection of
       `random.md` §3.5 using the manager's generator, weight = the largest adjusted commonness
       of its prefabs, where adjusted commonness = 0 if the prefab is non-repeatable in the
       level, else the entry's commonness × 0.1 if the prefab is in the level's event history,
       else the entry's commonness. Then draw `NextDouble()`; if it is ≤ the entry's
       probability: pick a prefab among the entry's **suitable** prefabs with the weighted
       selection weighted by each prefab's own commonness (manager's generator); create an
       instance with the round seed; if creation failed (§9.1 requirements, unknown kind),
       continue with the next j **without removing the entry**; otherwise set the spawn
       filter i (if any), append the event to the set's selected events and remove the entry
       from unused. If the probability test failed, nothing is removed (the entry can be
       picked again).
     - Child sets (if any): `setcount` > 1: unused = all child sets; repeat `setcount` times:
       weighted pick (§4.4, no campaign filter) among unused; none → stop; remove it from
       unused; create its events (recursively). Otherwise one weighted pick among all child
       sets and create its events.
   - **Full set**: for each suitable entry: draw `NextDouble()`; if it is > the entry's
     probability skip the entry; else pick a suitable prefab weighted by commonness
     (manager's generator), create an instance (failure → skip), set the filter, append.
     Then for each child set that is valid for the level and the location (§4.4), create
     its events (recursively, in order).

**Correction (source: `level-creatures.md` §3.9).** Per-ruin, per-cave and per-wreck sets
repeat the whole body once per area, but the spawn filter i is given only to events created
**directly** in that set. Events created by its child sets get **no** filter (they may appear
at any ruin/cave/non-Thalamus wreck, picked when they first update). Each recursive
`CreateEvents(child)` first forgets that child's events, so a child run again for the next
area **replaces** its earlier events (a random child keeps whichever grandchildren were
picked; picking the same grandchild again replaces it, different ones accumulate). The draws
of every run still happen, in order: two wrecks both rolling `husks` give one husk group,
placed at one of the two wrecks.

All draws in this section and §4.3 come from the manager's generator, in exactly this order;
they define which monsters appear and must match the original for parity.

Weighted selection details (`random.md` §3.5): event prefabs are not numeric-id prefabs, so
no sorting happens; entries and prefabs are walked in content order. An entry whose prefab
list is empty after the suitability filter cannot be chosen (filtered out in step 3); a
prefab pick among zero weights returns the last positive or nothing (instance creation on
nothing would fail in the original; not reachable with filtered entries).

### 4.6 Event instances

Creating an instance from a prefab: construct the kind with (prefab, seed); a construction
failure is logged and yields nothing; then if the instance's **level requirements** fail
(§9.1 for scripted events; others always pass) it yields nothing.

### 4.7 Outpost levels

If the level data is an outpost level (or a test mode whose main submarine is an outpost):

1. **Unlock path event**: if the start location has a **locked** connection to a location
   further right (greater map x): the unlock-path event prefab for the level's biome and the
   start location's faction (§11.4). Found → create an instance with the round seed and add
   it to the active events **without initialising it**. None → unlock all of the start
   location's connections.
2. Not a multiplayer client, and an outpost submarine (the level's start outpost, else the
   main submarine) exists:
   - for every tag in the outpost's `TriggerOutpostMissionEvents` (set by missions,
     `missions.md`): a random prefab with that **tag** (weighted by commonness, unsynced,
     §11.1); none → error; else create an instance and **activate** it (§11.2).
   - for every entry of the outpost generation parameters' `triggerevents`
     (`outpost-generation.md`): prefab by identifier, else by tag (both tried with the same
     text, identifier first); none → error; else create and activate.
3. Register non-repeatable events (§8.3) from the initial set.

### 4.8 Events queued for the next round

While the next-round queue is not empty: take an identifier; prefab = by identifier, else a
uniformly random prefab (unsynced) among all prefabs having it as a tag; none → error,
continue; create an instance (round seed); if it exists, append it to the **queued events**
(§5.8).

---

## 5. Update (every tick)

### 5.1 Order

1. Disabled (debug) → return. Campaign "disable events" → return (the original's condition is
   "first round and round duration < 0 s", which is never true in 1.15.40.0; Abyssal may omit
   it).
2. First update after round start: initialise every selected event (set by set in insertion
   order, events in list order) with its set (§9.1). Monster events create their creatures
   now (§10.2).
3. Intensity (§6) — on every machine.
4. Multiplayer client → return.
5. Manager round duration += dt.
6. No settings → error, try to select them again; still none → error (server: chat error to
   everyone), disable the manager for the round, return.
7. Crew away (§7.2): if away now: away flag on, reset timer = 60 s, away duration += dt. Else
   if the reset timer > 0: away flag off, reset timer −= dt. Else: away flag off, away
   duration 0, **threshold += increase × dt (capped at 1)**, **cooldown −= dt** (the cooldown
   can go negative; only "> 0" matters).
8. Distance timer −= dt; at ≤ 0: distance travelled = §7.1, timer = 5 s.
9. Pending sets (§5.2).
10. Active events (§5.7).
11. If the queued-event queue is not empty, move **one** queued event to the active events
    (not initialised).

### 5.2 Starting pending sets

Repeat while a pass added child sets:
- For i from the last pending set down to the first:
  - skip if cooldown > 0 and the set does not ignore the cooldown;
  - skip if current intensity > threshold and the set does not ignore intensity;
  - skip unless the set can start (§5.5);
  - remove it from pending. If it has selected events: for each of them in order, append it
    to the active events, set the threshold back to the settings default, and if the set
    triggers the cooldown **and** any of its selected events' prefabs triggers the cooldown,
    set the cooldown to the settings' `EventCooldown`; if the set has a reset time, attach
    the reset behaviour (§5.6) to the event's "finished" notification.
  - append every child set of this set (all of them, also the ones not chosen by a random
    parent; those have no selected events and only pass their own children on) to the
    pending list and request another pass.

(The newly appended child sets are not visited in the same pass; the extra pass sees them,
in the same tick.)

### 5.3 Threshold and cooldown

- **Event threshold**: starts at the settings default; grows by `EventThresholdIncrease` per
  second while the crew is not away (and after the 60 s crew-return delay), up to 1; reset to
  the default whenever a set's events start. A set (not ignoring intensity) starts only while
  current intensity ≤ threshold.
- **Cooldown**: set to `EventCooldown` when cooldown-triggering events start; decreases under
  the same conditions as the threshold grows; a set (not ignoring the cooldown) starts only
  while cooldown ≤ 0.

### 5.4 Cooldown flags

Set `triggereventcooldown` (inherited, default true) and prefab `triggereventcooldown`
(default true, false for plain scripted events) must both say yes for some event of the set.
Vanilla uses `triggereventcooldown="false"` on 594 sets (populate-type sets: caves, ruins,
beacon stations, wrecks) and on 34 monster events.

### 5.5 Set start conditions (`CanStartEventSet`)

1. `allowatstart` false: reference entity (§7.1) position p (truncated to integers); distance
   from p to the segment start-exit → start position and to the segment end-exit → end
   position (positions truncated to integers; the level's exit positions are the outer ends of
   the start/end paths, `level-generation.md`). If either distance × 0.01 (pixels to metres) is
   < 50 → cannot start. (Applies in every level type; derived.)
2. `delaywhencrewaway`: if (crew away and away duration < the settings'
   `FreezeDurationWhenCrewAway`) or the crew-return timer > 0 → cannot start.
3. If (no main submarine, or distance travelled < `mindistancetraveled`) **and** the manager's
   round duration < `minmissiontime` → cannot start (either condition met is enough).
4. Current intensity outside [`minintensity`, `maxintensity`] → cannot start.

### 5.6 Reset time

When an event of a set with `ResetTime` > 0 finishes: the set is appended to pending again,
its events are created again (§4.5, drawing from the manager's generator at that moment), and
every new event that is not yet initialised is initialised with the set. When the set starts
again (§5.2), the new events become active (the finished ones stay in the active list) and
get the reset behaviour attached again. The recreation runs through the child sets too, but only
the set's **own** new events are initialised: the new events of its child sets come without
creatures (§10.7; quirk, derived). Monster events also use the reset time themselves
(§10.6). Vanilla: 15 sets use `ResetTime`.

### 5.7 Active events

For each active event, in list order:
- not finished → update it;
- finished, with a prefab, and no event of the same prefab is in the finished set yet: on an
  outpost level, add its identifier to the level's event history if not present; add the
  event to the finished set.

So an event's finish is registered one tick after it finished (on its next visit), and at most
one event per prefab is registered per round.

### 5.8 Queued events

Queued events come from `TriggerEventAction` (`event-actions.md` §10), the next-round queue
(§4.8) and `TryTriggerEvent` callers. One per tick moves to the active list, **without
initialisation** (no parent set; a queued monster event therefore has no creatures and
finishes as soon as it would spawn, §10.7).

---

## 6. Intensity

Computed every 5 s (a timer counts down by dt; at ≤ 0 it is reset to 5 and the values are
recomputed; the first computation is at round start). All machines compute it; clients use
only the music intensity.

1. **Crew health** h: over all characters that are not dead and not on the `FriendlyNPC`
   team and that have a human AI or are remote players: vitality / max vitality, halved if
   unconscious. h = average; no such character → 0.5. (Single-player crew characters,
   including the controlled one, are created with a human AI and therefore count; remote
   players count as remote players.)
2. **Enemy danger** e and **monster strength** m: start at 0, hostile-sub danger s = 0. For
   every character that is not incapacitated, not handcuffed, enabled, not a pet and whose
   "disable targeting" timer is 0:
   - enemy AI with combat strength ≥ 20 (`character-params.md`): unless the creature stays
     in the abyss, m += strength. Then if a main sub exists and the character is in a hull of
     a player submarine that is the main sub or docked to it: e += strength / 500; else if its
     selected AI target belongs to a submarine: e += strength / 5000.
   - human AI not on the player team's friendly side (`IsOnFriendlyTeam(Team1)` false): if it
     is in a submarine with a dynamic body and the main sub exists and the two submarines are
     closer than the default sonar range (`sonar.md`): s += 0.1.
   Then e += m / 5000; e += min(s, 0.5); e = clamp(e, 0, 1).
3. **Hulls**: holes = 0, water = 0, dry volume = 0. For every hull of a player-type submarine
   belonging to the player team (PvP: Team1 or Team2; otherwise Team1): fire += sum of the
   widths of its fire sources; if the hull is not a wet room: for each connected gap that is
   not room-to-room, holes += its openness; water += water volume; dry volume += volume.
   If dry volume > 0: flooding = water / dry volume (otherwise flooding keeps its previous
   value).
4. Hull integrity = clamp(1 − holes / 10, 0, 1).
5. Fire = clamp(fire / 1000, (fire > 0 ? 0.2 : 0), 1). **Quirk**: the fire accumulator is
   not cleared between computations; the previous result (≤ 1) is carried into the next sum.
   So after the first fire of a round the value never falls below 0.2 again: the target
   stays at least 0.1 higher until the next round.
6. Flooding < 0.1 → 0; otherwise × 1.5. (Same carry-over quirk when there is no dry hull:
   the previous, already scaled value is scaled again.)
7. Target = ((1 − h) + (1 − integrity) + flooding) / 3 + fire × 0.5 + e, clamped to [0, 1].
8. If target > current: current = min(current + 0.04 × 5, target), music = min(music +
   0.05 × 5, target). Else: current = max(current − 0.0025 × 5, target), music = max(music −
   0.05 × 5, target). (Rises: 0→1 in 25 s; falls: 1→0 in 400 s; music both ways in 20 s.)

Vitality can be negative; (1 − h) can then exceed 1 before the final clamp.

---

## 7. Progress and crew presence

### 7.1 Reference entity and distance travelled

**Reference entity**: start with the main submarine. Single player: if there is a controlled
character: if it is inside a player submarine, the reference becomes the player submarine of
the controlled character if that one is further right (greater world x) than the current
reference; otherwise (not in a player sub) the reference is the controlled character itself.
Server: no main sub → none; otherwise for every connected client with a character, the
character's player submarine replaces the reference if it is further right. "Accept remotely
controlled subs" (used by monster spawning, §10.3) additionally considers the submarine the
character is viewing (camera target) and the submarine controlled by the steering item the
character has selected, the same way.

**Distance travelled** (fraction 0…1): no level or path finder or reference → 0. Path from the
reference's world position to the level end position. Unreachable, or an infinite total
length: clamp((ref x − start x) / (end x − start x), 0, 1). Else clamp(1 − path length / total
path length, 0, 1).

### 7.2 Crew away

Single player: the controlled character exists and is away. Server: among connected clients
with a living, non-incapacitated character, more than half are away.

A character is **away** if:
- it is in a submarine of type player, outpost or outpost module → not away; wreck, beacon
  station or ruin → away;
- else it is within 1000 px of a ruin's area or a cave's area (rectangles inflated by 1000) →
  away;
- else it is within 1000 px of the borders of a beacon station or wreck submarine → away;
- else not away.

---

## 8. Round end and per-level history

### 8.1 Registering round data (`StoreEventDataAtRoundEnd(only finished)`)

No level data → nothing. On an outpost level:
- for each finished event (§5.7) with a parent set: if the set is exhaustible, exhaust it
  (§8.2); add 1 to the level's finished-event count of that set;
- unless "only finished": add the identifiers of **all selected events** (every set, in
  insertion order) that are not yet in the level's event history; then trim the history from
  the front to the last **20** identifiers.

Unless "only finished" (any level type): add the round's non-repeatable identifiers (§8.3)
not yet present to the level's non-repeatable list.

Called (`round-flow.md`): at a successful campaign round end (full) and when saving and
quitting while in an outpost (only finished: unfinished events are not "used up").

### 8.2 Finished events and exhaustion

- The level's **finished events** map set → count. It lowers the set's event count (§4.5) in
  later rounds in this level. Saved with the level (§13.3); cleared on every world step.
- **Exhausted sets**: identifiers. Exhausting a set also exhausts its parent if the parent is
  exhaustible (recursively). An exhausted set creates no events in this level (§4.5 step 1).
  Cleared on every world step (`campaign-map.md` §10.4). A legacy save flag "all events
  exhausted" makes every set exhausted until the next world step.
- Both are only written on outpost levels (§8.1).

### 8.3 Event history and non-repeatable events

- **Event history** (per level, max 20, oldest first): identifiers of events selected or
  finished there. Effects: it changes the round seed (§4.2) and gives prefabs in it 10 % of
  their entry commonness (§4.5). Filled only on outpost levels. Cleared when the location is
  reset (campaign end / location reset, `campaign-map.md`).
- **Non-repeatable events** (per level, unbounded): prefabs listed there are never suitable
  again in that level. At round start on outpost levels, every set reachable from the
  **initial set** (itself and all descendants, chosen or not) that is once-per-level registers
  **all** prefabs of all its entries — whether or not they were selected. They are written to
  the level at round end (§8.1, full registration only) and never cleared.

### 8.4 Round end (`EndRound`)

Clear pending sets, selected events, active events, queued events, finished events,
non-repeatable registrations, preloaded sprites, time stamps; drop the path finder. The
round-end actions (§9.3) run before this, from the session.

---

## 9. Events in general and scripted events

### 9.1 Event base

Every event has: its prefab, its seed (the round seed when it was created), an optional
**triggering mission** (set when a mission triggered it), a parent set (set by
initialisation), "initialised", "finished", a spawn position filter (§4.5) and a "finished"
notification. Initialise(set) marks it initialised, remembers the set and runs the kind's
initialisation. Finish marks it finished and raises the notification. Update does nothing by
default. Level requirements pass by default.

**Scripted event level requirements**: attributes `requireddestinationtypes` (identifier
list), `requirebeaconstation` (bool, false), `RequiredDestinationFaction` (identifier). No
campaign map current location (or it has no connections) → passes. Otherwise for each
connection of the current location: skip if a beacon station is required and the connection's
level has none; other = the other location; skip if a faction is required and other's faction
differs; if the type list contains `anyoutpost` and other has an outpost and its type is valid
for any-outpost events → pass; if other's type is in the list → pass. After all connections:
pass iff no faction is required and the type list is empty. (So `requirebeaconstation` alone
never fails; derived.)

### 9.2 Scripted event structure

Built from the prefab element: each child element in order:
- `icon` → not an action (event log icon, §2.3);
- `OnRoundEndAction` (case-insensitive) → the event's round-end action (the last one wins),
  not part of the action list;
- `StatusEffect` → error ("configure status effects inside a StatusEffectAction"), skipped;
- anything else → an action (`event-actions.md` §1.1); actions that fail to build are
  dropped.

No actions → error "the event will do nothing". Traitor events also skip their own data
elements.

Load-time validation (warnings and errors; never changes behaviour): conversation options
without follow-ups (`event-actions.md` §5.9), labels without gotos, gotos without (or with
several) labels (`event-actions.md` §2.5).

State: action list, current action index (0), targets (tag → entity list), target predicates
(tag → list of (entity kind, predicate)), cached targets (tag → list), initial amounts
(tag → count), state (`Incomplete`, `Completed`, `Failed`; a change raises a notification),
change-detection counters (players, bots, controlled character), "invalidate" and "new entity
spawned" flags.

### 9.3 Round-end actions

At round end the manager runs, for every **active** scripted event (including finished and
cancelled ones still in the list; queued ones excluded), its `OnRoundEndAction` with one
update of dt = 1.0 (`event-actions.md` §10, `OnRoundEndAction`: up to 100 sub-steps,
processing the spawner between them). Multiplayer clients have no active events.

### 9.4 Targets

#### 9.4.1 Adding and removing

- **Add target(tag, entity)**: a null or removed entity is a programming error (the original
  throws). Append to the tag's explicit list if not present. If the tag has a cached list,
  append there too (if not present); otherwise cache a copy of the explicit list. If the tag
  has no initial amount yet, record the cached count.
- **Remove target(tag, entity)**: remove from the explicit and the cached list. (Entities that
  match the tag through a predicate, a waypoint tag or an outpost NPC table are still found.)
- **Add predicate(tag, kind, predicate)**: append; drop the tag's cache.
- **Remove tag(tag)** (non-empty): drop the explicit list, the cache and the predicates of the
  tag (initial amount kept).
- **Inherit tags(original, new)**: every tag whose explicit list contains the original also
  gets the new entity (used when an item is replaced, e.g. by deconstruction/fabrication
  hooks).

#### 9.4.2 Lookup (`GetTargets(tag)`)

1. If the tag is cached: if any cached entity is removed, clear the **whole** cache; else
   return the cached list (the live list: later additions to it are visible to holders).
2. Build: explicit targets that are not removed; then for each predicate of the tag, every
   entity of its kind (characters: character list; items: item list; structures; hulls;
   submarines: loaded submarines) not already included that matches; then every waypoint
   whose tags contain the tag (no duplicate check); then, if the level has a start outpost,
   its outpost NPCs registered under the tag (outpost NPC table, `outpost-generation.md`
   §18), not removed and not already included.
3. Cache it; record the initial amount if the tag has none; return.

**Initial target count(tag)**: the recorded initial amount, 0 if never resolved.

#### 9.4.3 Cache invalidation

At the start of each scripted event update: count players and bots in the character list; if
either count or the controlled character changed since the last update, or the cache was
invalidated, or a new entity was spawned that matters, or any cached entity is removed →
clear the whole cache (and the flags, and remember the counts).

**Entity spawned** (from the manager, for every active scripted event): if the flag is already
set, nothing. If the entity is a character in the start outpost's NPC table → set. Else if it
matches any stored predicate → set.

### 9.5 Running (update of a scripted event)

1. Cache check (§9.4.3).
2. No actions → finish, return.
3. Current action = actions[index]. If it cannot be finished (`event-actions.md` §2.1) →
   finish, return.
4. Ask the current action whether it is finished (with an optional label):
   - finished, no label → index + 1;
   - finished with a label → find the first `GoTo` in the action tree with that name (for its
     end-conversation flag; none → true); index = −1; reset every top-level action with the
     flag; the first top-level action that accepts the label (searching into its groups)
     becomes the current index; none → warning, the event will finish;
   - after either: index outside [0, count) → finish.
   - not finished → update the current action with dt.

The next action is not updated in the same tick in which the index advanced.

**Finish** (scripted): finish (base); every tagged (explicit target) character that is not
removed loses its unique name colour.

### 9.6 Text replacement in event texts

- **Replacement elements** (`eventtag:<tag>` / `location`): the first target of `<tag>`
  → item name, character name, hull display name, submarine display name, else its debug
  text (with a warning); no target → `[target "<tag>" not found]`. `location` → the loaded
  level's start location name, or `unknown`. Anything else → empty.
- **Variables**: `[location]` and `[location1]` → the session's start location display name,
  `[location2]` → the end location's (empty when missing). Traitor events add their own
  (`[traitor]`, `[target]`, `[codeword]`; traitor spec).

### 9.7 Traitor events

`TraitorEvent` is a scripted event subclass with its own prefab data (danger level, faction,
player counts, …) started by the multiplayer traitor manager, not by event sets. It belongs to
the multiplayer traitor spec; this spec only notes that it is a scripted event (same runner,
same actions; actions `CheckTraitorEventStateAction`, `CheckTraitorVoteAction`,
`SetEventStateAction` and `TagAction` criteria `traitor`/`nontraitor` interact with it).

---

## 10. Monster events

### 10.1 Attributes

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `characterfile` | string | "" | Species: if a character prefab is loaded from a file with this path, its identifier; else the text itself as species identifier (vanilla always writes the species name). Empty → construction fails. |
| `amount` | int | 1 | Default for `minamount`. |
| `minamount` | int | `amount` | |
| `maxamount` | int | 1, raised to `minamount` | (So `amount="3"` alone gives 3–3.) |
| `maxamountperlevel` | int | unlimited | Spawn nothing while that many characters of the species exist. |
| `spawntype` | `PositionType` flags (case-insensitive names, comma-combined) | `MainPath` | Where to spawn. `MainPath`=1, `SidePath`=2, `Cave`=4, `Ruin`=8, `Wreck`=16, `BeaconStation`=32, `Abyss`=64, `AbyssCave`=128, `Outpost`=256. |
| `spawndeep` | bool | false | Legacy: true forces `Abyss`. |
| `spawnpointtag` | string | "" | Tag of the enemy spawn point used inside a submarine/ruin. |
| `spawndistance` | float | 0 | Spawn only when a player sub or player is this close (§10.4). |
| `offset` | float | 0 | Move a main/side path spawn this far ahead (§10.3). |
| `scatter` | float clamped [0, 10000] | 500 | Random spread of individual monsters. |
| `delaybetweenspawns` | float s | 0.1 | Delay between monsters. |
| `resettime` | float s | 0 (then the set's `ResetTime`) | §10.6. |
| `playdeadprobability` | float | absent | Overrides the creature's play-dead probability when ≥ 0. |

Vanilla (data): `spawntype` values `mainpath,sidepath` (1187), `wreck` (466), `ruin` (349),
`beaconstation` (197), `cave` (144), `abyss` (41); `spawnpointtag` 712, `spawndistance` 283,
`scatter` 154, `offset` 58, `playdeadprobability` 48, `maxamountperlevel` 35.

Multiplayer server: if the server settings disable this species (monster toggles), the event
is **disallowed** (does nothing). PvP mode with "spawn monsters" off: disallowed at
initialisation.

### 10.2 Initialisation

1. PvP rule above.
2. If the event's reset time is 0 and it has a parent set, take the set's reset time.
3. Count = `Range(min, max + 1)` on the **unsynced** stream.
4. For i in 0…count−1: create a character of the species at (0, 0) with seed text = decimal i
   followed by the loaded level's seed, with AI, as a network-created entity (server), without
   an error when the species is unknown. Failure → warning, the event becomes disallowed,
   continue. Else: apply the play-dead override (if any), and mark it **disabled by event**:
   disabled and removed from the character list and the AI target list (its inventory items
   follow, `game-loop.md`), so it effectively does not exist until spawned. Keep it in the
   event's monster list.

The creatures therefore get their entity ids at the first manager update of the round, for
**every** selected monster event, in set order (§5.1 step 2), even if the set never starts.

### 10.3 Spawn position

**Available positions**: the level's positions of interest whose type is in the spawn flags,
minus: those rejected by the spawn filter (§4.5); those in a submarine whose wreck AI is alive
(positions in other submarines are kept without further checks); for main/side path positions
only: inside a level wall, below the level's bottom at that x, or inside any hull.

**Choosing** (`affect sub immediately` is always true when called from the update):
- If the flags contain none of ruin, wreck, cave, abyss cave, and not abyss:
  - no available positions → disallowed, done;
  - reference sub = the reference entity with remote control accepted (§7.1) if it is a
    submarine, else the main sub. If there are exactly two main subs and the second is a
    player sub (PvP), pick one of them at random (unsynced). If the reference sub is not the
    main sub: with probability 0.5 (unsynced `Range(0,1)` < 0.5) — the original then only
    replaces a **missing** reference sub by the non-remote reference, so in practice nothing
    changes (derived quirk; reproduce: one unsynced draw, no effect unless the reference is
    missing).
  - Walk the available positions; for each, d = squared distance from the position to the
    **reference sub**; for each loaded submarine that is a player sub, an AI-controlled sub or
    the respawn shuttle: minimum = its minimum distance (§10.3.1); skip if d < minimum²
    (note: d is the distance to the reference sub, not to this submarine). Otherwise: if
    nothing is chosen yet, choose it (closest = d); else if the chosen position is behind the
    reference sub (x < ref x): replace it when d < closest or the position is ahead (x > ref
    x); else if the chosen position is ahead: replace it when d < closest and the position is
    ahead. (A position can be compared several times, once per qualifying submarine.)
  - If closest > 15000²: choose the available position closest to the reference sub instead
    (the event then waits for the sub to come closer, §10.4).
- Otherwise (enclosed areas or abyss): unless ruin/wreck/cave/abyss-cave flags are set, drop
  positions within 20000 px of any main sub. None left → disallowed. Choose one at random
  (unsynced).
- Chosen position valid → spawn position = it. If it belongs to a submarine or a ruin: a random
  enemy spawn point (unsynced) of that submarine (the ruin's submarine) with the
  `spawnpointtag` (`WayPoint.GetRandom`: type `Enemy`, tag if given); none → disallowed;
  else its position. Else for main/side path positions with `offset` > 0: among level
  waypoints (no submarine, no ruin) in a tunnel of the same kind with x > the position's x,
  the one whose squared distance to the position is closest to offset² (first in waypoint list
  order on ties); none → warning; if it is not inside a hull, use it. Spawn pending = true.

#### 10.3.1 Minimum distance to a submarine

max(sub border width, sub border height); unless the loaded level is an outpost level, at least
0.9 × the default sonar range; doubled when the spawn flags include `Abyss`.

### 10.4 Waiting and spawning (update)

Disallowed → nothing. Reset timer running (§10.6) → count it down and return.

1. **No spawn position yet**: if `maxamountperlevel` is limited and the number of characters
   of the species in the character list (disabled-by-event ones are not in it) ≥ the limit:
   without a reset time the event becomes disallowed; return either way. Otherwise choose a
   spawn position (§10.3); disallowed or finished → return; spawn pending.
2. **Spawn pending**:
   - Main path, side path or abyss flags: if any player submarine is closer than its minimum
     distance (§10.3.1) to the spawn position → wait (return).
   - Spawn distance = `spawndistance`, or if ≤ 0: cave 8000, ruin 5000, wreck or beacon
     station 3000 (first matching flag in that order), else 0.
   - Spawn distance > 0:
     - for each player submarine closer than it: someone is near; if the chosen position
       belongs to a submarine, check the line of sight from the spawn position to that
       submarine (both in the chosen submarine's frame): visible → wait (return); not in a
       submarine → stop checking submarines.
     - for each character that is the controlled character or a remote player and is closer:
       someone is near; in a submarine position: visible → **disallowed** (the creatures must
       not appear in view), return; not in a submarine → stop checking.
     - nobody near → wait.
     - **Correction (source: `level-creatures.md` §4):** ruin spawn positions never get the
       line-of-sight checks above (a ruin is not a submarine position for this test).
     - Line of sight: physics ray from one point to the other against walls; bodies of other
       submarines are ignored; a non-platform structure that casts shadows, or a door item
       that is neither broken nor open, blocks.
   - Abyss or abyss cave flags: wait until some player submarine (not the respawn shuttle)
     has world y < 0.
   - Spawn: spawn pending = false. Scatter = 0 for indoor position types (`Outpost`,
     `BeaconStation`, `Ruin`, `Wreck` exactly), else `scatter`. For each monster i (list
     order), schedule after delay `delaybetweenspawns` × i (the first at once, through the
     delayed-call mechanism, i.e. in the next coroutine pass; derived):
     - skip if the round ended or the monster was removed;
     - position = spawn position; with scatter > 0: up to 10 tries of position = spawn
       position + random direction × `Range(0, scatter)` (unsynced: the length draw, then the
       direction draw); valid unless inside a hull, inside a ruin's area, inside a level wall,
       for cave/abyss-cave flags not inside any cave's area, or (otherwise) not visible from
       the spawn position (sight ray ignoring submarines). After 10 failures the exact spawn
       position is used;
     - enable it, clear "disabled by event", set the ragdoll position;
     - add its combat strength to the cumulative strength of its area (statistics);
     - for the last monster: spawn ready = true, and make all monsters a swarm if their
       species defines swarm behaviour (`ai-enemy.md`).
     - (Analytics event for vanilla monsters: not reproduced.)
3. **Spawn ready**: no monsters → finish. All monsters dead → with a reset time, start the
   reset timer; else finish.
   **Correction (source: `level-creatures.md` §10):** "spawn ready" is set only by the delayed
   spawn of the **last** monster. If that monster was removed before its delayed spawn ran,
   the spawn is skipped, the event never becomes ready and therefore never finishes or resets.
   Reproduce.

### 10.5 Interaction with missions

Monster missions spawn their own creatures (`missions.md`) without the event manager. They
interact with monster events only through `maxamountperlevel` (counts all living or dead
characters of the species in the character list) and through intensity (§6: enemies near the
sub raise the intensity and delay new sets).

### 10.6 Reset

When the reset timer reaches 0: if the parent set has a reset time, the event **finishes**
(the set then recreates its events, §5.6); otherwise the event becomes ready to spawn again
(spawn ready false, no spawn position). It then spawns the **same** monster list again (they
are dead: the original re-enables and moves the corpses; derived quirk, reproduce it).

### 10.7 Queued (uninitialised) monster events

A monster event activated without initialisation has an empty monster list: it chooses a
position and, when its conditions are met, "spawns" nothing. **Correction 2026-12-22**: it never
finishes, because "spawn ready" is only set by the placement of the last creature. The same holds
for an initialised event whose count came out as 0.

### 10.8 Afterwards: despawning

Spawned creatures are ordinary characters. They are disabled/enabled by distance
(`game-loop.md` §4.1, `disabledistance`). Dead ones despawn through the character despawn
timer (authority only; characters with despawning disabled never despawn):
- not dead (or a disconnected player in a campaign) → nothing; selected (dragged) by someone →
  timer 0;
- delay = the `CorpseDespawnDelay` setting (`settings.md`; PvP with respawning: the PvP
  delay, no other rules);
- in a submarine: only when the submarine holds at least `CorpsesPerSubDespawnThreshold`
  corpses; more corpses speed it up: priority = 1 + (count − threshold) / threshold;
- farther than `disabledistance` from every player → timer = max(timer, delay − 60);
- enemy AI → priority × 2;
- timer += dt × priority; at ≥ delay → despawn (items dropped into the species'
  `despawncontainer`, `character-params.md`).

### 10.9 Artifact events

Attributes: `itemidentifier` (item prefab; missing → error, the event finishes on its first
update), legacy `itemname` (error asking for the identifier, then looked up by name).

- Initialise: draw `Value()` on the **synced** stream (authority only); < 0.5 → position types
  main path | side path, else cave | ruin. Spawn position = the level's random item position
  for those types (`missions.md` Appendix A.2) with spread 500, minimum distance from the subs
  10000, wall offset 30 and the
  event's spawn filter (`level-generation.md`; same routine as level resources). Spawn
  pending.
- Update: on the first update spawn the item at the position, kinematic body; put it into the
  first item outside submarines tagged `artifactholder` whose container accepts it (item list
  order); server: spawn event. Then state 0: while the item is in an inventory its body becomes
  dynamic; when it is in a hull → state 1. State 1: when the main submarine is at either exit
  → finish (state 2).

### 10.10 Malfunction events

Attributes: `minitemamount` (1), `maxitemamount` (= min), `decreaseconditionamount` (0),
`duration` (0 s), `itemidentifiers` (identifier list).

- Initialise: matching = items with condition > 0 and one of the identifiers. n =
  `Range(min, max)` on the synced stream (max exclusive). n times: if matching is empty stop;
  add `matching[Int(count)]` (synced) — picks **with replacement**.
- Update: finished → nothing. No targets, or timer ≥ duration → finish. Drop removed or
  broken targets. Each target: duration ≤ 0 → condition 0; else condition −= amount / duration
  × dt. Timer += dt. (With duration 0 the event finishes before the first damage: it does
  nothing; derived.)

---

## 11. Other ways events start

### 11.1 Prefab lookup by identifier or tag (`FindEventPrefab`)

Identifier given → the all-prefab registry (§2.5); missing → error. Else tag given → a
weighted pick by commonness (unsynced) among all registered prefabs whose tags contain it;
none → error. Neither → error.

### 11.2 Activation

**Activate(event)**: append to the active events and initialise it (no parent set). Used by
mission trigger events (`missions.md` §6.4: the instance gets the round seed and its triggering
mission), outpost trigger events (§4.7) and the debug console. **Try trigger(id, tag)**: find
(§11.1), create an instance with the round seed, append it to the **queued** events (§5.8);
returns whether it worked. An instance that failed its requirements is not queued (activation
of a null instance is a crash in the original; Abyssal skips it with an error).

### 11.3 Debug console

`eventmanager` toggles the manager's enabled flag; `triggerevent` creates and activates an
event by identifier (`debug-console.md`).

### 11.4 Unlock-path events

Candidates = all prefabs with `unlockpathevent`, ordered by identifier. If the faction is
given and some candidate has that faction, keep only those. Result = the first with the biome,
else the first without a biome, else none. Vanilla (data): 9 scripted events with
`unlockpathevent` (with `unlockpathreputation` and `unlockpathtooltip`).

---

## 12. Event log

Paths in this section: Shared = `S/`, Client = `C/`, Server = `V/`.

Sources: Shared `Events/EventLog.cs`, Client `Events/EventLog.cs`, Server `Events/EventLog.cs`, Shared `Events/EventManager.cs`, Server `Events/EventManager.cs`, Client `Events/EventManager.cs` (ClientRead section), Shared `Events/EventActions/SetEventStateAction.cs`, Shared `GameSession/GameSession.cs`, Client `GameSession/GameSession.cs`, Client `GUI/TabMenu.cs`, Client `GameSession/RoundSummary.cs`, Shared `GameSession/GameModes/CampaignMode.cs`, Client `GameSession/GameModes/SinglePlayerCampaign.cs`, Server `GameSession/GameModes/MultiPlayerCampaign.cs`, Client `GameSession/GameModes/MultiPlayerCampaign.cs`, Shared `Events/EventPrefab.cs`.

### 12.1 Data model
- There is one log per `EventManager` (one per game session).
- The log is a dictionary from an event identifier (normally an event prefab id) to an *event record*. Enumeration order is the .NET Dictionary order: insertion order, except that slots freed by removals are reused.
- An event record has:
  - a `State`: `ScriptedEvent.State` = `Incomplete` (0) / `Completed` (1) / `Failed` (2); default `Incomplete`;
  - an ordered list of *entries*.
- An entry has:
  - an `Identifier` (entry id);
  - `Text` (a plain, already resolved string);
  - `IsPersistent`.

### 12.2 Core operations (shared)
- **Set state.** Creates the event record if it is missing, then sets its state. An event record can therefore exist with zero entries.
- **Try-add entry**, with arguments event id, entry id, text and persistent. Creates the event record if missing.
  - If there is no entry with that id, the entry is appended and the operation returns "changed".
  - Otherwise the existing entry's text is replaced if it differs (changed).
  - If the new call is persistent and the old entry was not, the entry becomes persistent (changed).
  - Persistence is never cleared by try-add.
  - The return value is whether anything changed.
- **Remove event.** Deletes the whole event record with all its entries. Returns whether it existed.
- **Clear(includePersistent = false).**
  - Removes every non-persistent entry, or every entry when `includePersistent` is set.
  - Then deletes event records left with no entries. This includes state-only records.
  - Called at round start, inside the shared `GameSession.StartRound`, after missions start, on both the server and the client.
  - Called with `includePersistent = true` when the campaign end is reached (`CampaignMode`, before the end-of-campaign save).

### 12.3 Persistence (campaign save)
- `Save()` produces an element named `eventlog`. For each event record with at least one persistent entry it writes a child `Event` with:
  - attribute `identifier`;
  - attribute `state` (enum name: `Incomplete`/`Completed`/`Failed`);
  - one child `Entry` per persistent entry, with attributes `identifier` and `text`.
- Non-persistent entries and records without persistent entries are not saved.
- The element is added to the campaign mode element (`SinglePlayerCampaign` / `MultiPlayerCampaign`) right after the `EventManager` save element.
- `Load(element)`:
  - Iterates all child elements regardless of their name. A child with an empty `identifier` is skipped.
  - Sets the state from `state` (default `Incomplete`; case-insensitive enum).
  - Adds every child of that element as a persistent entry, from `identifier` (default empty) and `text` (default "").
  - Load does **not** clear the log first; it merges.
- Load is dispatched from `CampaignMode.LoadSaveSharedSingleAndMultiplayer`, case `eventlog` (lower-cased element name match).
- The saved text is the already resolved, localized display text, frozen in the language active when the entry was added.

### 12.4 Client operations (Client `Events/EventLog.cs`)
- **AddEntry**, with arguments event id, entry id, text, sendMessage and persistent:
  - Calls try-add and ignores its result.
  - Always turns on the event-log notification icon and sets `UnreadEntries = true`.
  - If `sendMessage` is set **and** an event prefab with that id exists, it opens a message box:
    - type InGame;
    - header = the event prefab's `Name`;
    - body = text;
    - no buttons;
    - icon = the prefab's `Icon` sprite, tinted with the prefab's `IconColor`;
    - min size 512×128.
  - If no event prefab with that id exists, no box appears.
- **SetEventLogState** and **RemoveEvent** call the internal operations directly.
- **Notification icon** (Client `GameSession/GameSession.cs`, `EnableEventLogNotificationIcon`):
  - It is a small `TalentPointNotification`-style image at the top-right of the tab-menu button.
  - When it changes from hidden to visible it pulsates (scale 1 → 2 over 1 s).
  - It is hidden at round start and when the Mission tab is opened.
  - The tab menu's Mission tab button gets its own copy of the icon, visible when `UnreadEntries` is set (pulsating).

### 12.5 UI
Shown in two places:
- the tab menu's **Mission** tab, after the mission entries; this resets `UnreadEntries`;
- the round summary, with `showPersistentLogs = false`.

For each event record, in dictionary order:
- If persistent logs are hidden and **all** of its entries are persistent, the record is skipped. A record with zero entries also counts as "all persistent", so it is hidden in the round summary but shown with no lines in the tab menu.
- Header is the event prefab's `Name`, from:
  - prefab attribute `name` → text lookup;
  - fallback `eventname.<identifier>`;
  - fallback the raw identifier.
  If there is no prefab, the header is empty.
- Difficulty icon count:
  - for traitor event prefabs, `DangerLevel`;
  - overridden by the prefab attribute `DifficultyIconCount` when that is ≥ 0;
  - otherwise 0 (no icons).
- Icon: the prefab's `<Icon>` sprite, colour from its `color` attribute (default 245,105,105,255). If the sprite is missing, the UI style `TraitorMissionIcon` default sprite is used. The initial colour is red only when no prefab exists. **UNVERIFIED (U2):** a prefab without an `<Icon>` child gives `IconColor` = default (0,0,0,0), which would make the fallback icon invisible. Check in game with an event that logs but has no `<Icon>`.
- Lines: entry texts in order (persistent ones omitted if hidden), rendered as rich text. The layout is the same "mission entry" widget used for missions (`RoundSummary.CreateMissionEntry`).
- State icon:
  - In the round summary, if traitor results exist for this event id, the traitor result decides.
  - Else, if the state is not `Incomplete`, `MissionCompletedIcon` or `MissionFailedIcon` is shown over the icon. It fades in after a 0.5 s delay and pulsates.

### 12.6 Server operations (Server `Events/EventLog.cs`)
Each operation applies the internal operation to the server's own log. Only when it changed something does the server send one message to each target client:
- `TryAddEntry` → `EVENTLOG`. Returns whether it changed.
- `SetEventLogState` → `EVENTLOGSTATE`. This one is always sent; there is no change check.
- `RemoveEvent` → `EVENTLOGREMOVE`. Sent only if the record existed.

### 12.7 Network messages (server → client, Reliable)

| Message | Fields in order | Client handling |
|---|---|---|
| `EVENTLOG` (5) | `EventPrefabId` (identifier), `LogEntryId` (identifier), `Text` (string), `SendMessage` (bool), `IsPersistent` (bool) | Replaces the two-character sequence backslash + `n` with a newline in the text, then runs client AddEntry. |
| `EVENTLOGSTATE` (8) | `EventPrefabId`, `State` (enum 0..2) | Sets the state. |
| `EVENTLOGREMOVE` (11) | `EventPrefabId` | Removes the event record. |

In the bit-field, `EVENTLOG` carries 2 bits (the two bools) and `EVENTLOGSTATE` carries the ranged enum.

### 12.8 Who writes state
- `SetEventStateAction` (`event-actions.md` §10.29) sets the log state for its parent event's prefab id.
- On the server, an empty `TargetTag` means all clients. Exception: for a `TraitorEvent` while the round is not ending, it is replaced by the tag `anytraitor`.

### 12.9 Multiplayer quirks
- The server log holds every entry, targeted or not. The server saves persistent ones.
- Clients load the `eventlog` element of the transferred campaign save (`MultiPlayerCampaign.LoadState` → `Load` → shared load). So targeted persistent entries can reach every client after a save transfer. **UNVERIFIED (U3)** whether this happens in practice (§17).
- Late joiners receive no resend of the current round's non-persistent entries.

---

## 13. Save state

### 13.1 What is saved

The original saves only between rounds; **running events are never saved**. A save-and-quit
mid-round in an outpost registers finished events (§8.1) and the next load starts a new round
with new events. What persists:

| Data | Where | Owner of the format |
|---|---|---|
| next-round event queue | `eventmanager` element, attribute `QueuedEventsForNextRound` | `save-format.md` §5.5 |
| persistent event-log entries and event states | `eventlog` element | §12; `save-format.md` §5.6 |
| campaign metadata written by actions (`SetDataAction`, `PersistentTagCharacterAction`, objective completion keys, reputation) | `Metadata` | `save-format.md` §5.10; `event-actions.md` §9 |
| per level: event history, non-repeatable events, finished events, exhausted sets | `Level` element of each location and connection | `campaign-map.md` §13.4 |
| location changes made by actions (type, faction, name, price multipliers, unlocked connections, unlocked missions) | map | `campaign-map.md`, `missions.md` |

### 13.2 `eventmanager`

Written: `<eventmanager QueuedEventsForNextRound="a,b"/>` (identifiers in queue order, joined
with `,`; empty string when empty). Read: the attribute split on `,` (and the full-width comma),
trimmed; an empty value adds nothing; each identifier is appended to the queue (existing
entries are kept). The identifiers are resolved at the next round start (§4.8).

### 13.3 Level event data (meaning of the `campaign-map.md` §13.4 attributes)

- `eventhistory`, `nonrepeatableevents`: identifier lists (§8.3). On load only identifiers of
  existing **standalone** prefabs are kept (inline prefabs inside sets are dropped from the
  history on reload), in standalone prefab collection order (not save order) — this changes the
  round seed after a reload (§4.2). Abyssal: content load order (§2.5).
- `FinishedEvents` children (`set`, `count`): the set by root identifier, else the first child
  set found with that identifier searching root sets in collection order, depth-first; count
  < 1 or no set → skipped (§8.2).
- `exhaustedEventSets`: identifiers (§8.2); legacy `EventsExhausted`.

---

## 14. Multiplayer

### 14.1 Roles

- Server: runs everything in this spec and in `event-actions.md`.
- Client: its manager remembers the level, computes intensity (§6, from its own view of the
  world) and the music intensity, holds the event log, and applies event messages.

### 14.2 Messages

Server → client: header `ServerPacketHeader.EVENTACTION` (value in the networking spec), then
one byte event message type, then the payload; reliable.

| Type | Value | Payload / meaning | Spec |
|---|---|---|---|
| `CONVERSATION` | 0 | open or interrupt a conversation | `event-actions.md` §5.7 |
| `CONVERSATION_SELECTED_OPTION` | 1 | another player chose an option | `event-actions.md` §5.7 |
| `STATUSEFFECT` | 2 | apply an event's status effects on clients | `event-actions.md` §10 (`StatusEffectAction`) |
| `MISSION` | 3 | mission unlocked | `event-actions.md` §8.5 |
| `UNLOCKPATH` | 4 | map connection unlocked | `event-actions.md` §10 (`UnlockPathAction`) |
| `EVENTLOG` | 5 | event log entry | §12 |
| `EVENTOBJECTIVE` | 6 | objective change | `event-actions.md` §11 (`EventObjectiveAction`) |
| `MODIFYLOCATION` | 7 | location type/faction change | `event-actions.md` §10 (`ModifyLocationAction`) |
| `EVENTLOGSTATE` | 8 | event log state | §12 |
| `MESSAGEBOXACTION` | 9 | message box | `event-actions.md` §11 (`MessageBoxAction`) |
| `SETCAMPAIGNMETADATA` | 10 | campaign metadata operation | `event-actions.md` §9 (`SetDataAction`) |
| `EVENTLOGREMOVE` | 11 | remove an event's log entries | §12 |

Struct payloads (`EVENTLOG`, `EVENTLOGSTATE`, `EVENTLOGREMOVE`, `EVENTOBJECTIVE`,
`MESSAGEBOXACTION`, `SETCAMPAIGNMETADATA`) use the generic net-serialisable struct encoding
(networking spec): a bit block with every bool and enum (enums as ranged integers over the
enum's value range) in field order, then the byte-aligned fields in field order; strings and
identifiers as strings.

Client → server: `ClientPacketHeader.EVENTMANAGER_RESPONSE` (conversation responses,
`event-actions.md` §5.7).

### 14.3 Client receive timing

If the session is running and the loading screen is closed, a message is applied at once.
Otherwise it is held and retried once per second until both hold (then applied if a session
and a client connection still exist), because its targets may not exist yet.

---

## 15. Sounds and music

- **Music**: the event manager's **music intensity** (§6) × 100 is the intensity used to pick
  `default`, `intensity`, `monster` and `flooded` music (`world-audio.md` §14). On clients it is
  computed locally. Monster music also depends on spawned creatures (their `musictype`).
- **No event-owned sounds**: neither the manager nor the event kinds play sounds. Sounds caused
  by events come from what they create or change:
  - status effects run by `StatusEffectAction` play their own `<sound>` children (on clients
    through the `STATUSEFFECT` re-apply);
  - creatures, items, fires, explosions, breaches play their normal sounds;
  - HUD notifications triggered by actions (experience, skill gain, reputation change) play
    the `UIMessage` UI sound (`event-actions.md` §10);
  - conversation boxes and message boxes play no sound;
  - Home & Harbor's ending sets the music override type `dlcending` for 30 s, refreshed while
    the ending runs (`event-actions.md` §12, `DlcEndingAction`).

---

## 16. Abyssal design notes

- The event manager is an ECS resource of the simulation (`abyssal-sim`), updated in the
  session stage of the tick (`game-loop.md` §2.1). Content (prefabs, sets, settings) lives in
  `abyssal-content` registries built from loaded packages.
- Generators: the manager's `MTRandom` must reproduce the original sequence exactly
  (`random.md` §2): it decides the events of every level and, in the campaign, the round seed
  depends on history. Unsynced draws (§10.2 counts, §10.3 random picks, action draws) may use
  any generator (`random.md` §8). The two synced draws (settings pick, artifact/malfunction)
  happen only on the authority.
- Entity ids: monster events create characters at the first manager update; keep that point
  and order so ids match the original (`AGENTS.md` §5.2).
- Event actions are data-driven state machines over the protocol of `event-actions.md` §2;
  closures in the original (custom interactions, fabricator/use callbacks, spawn callbacks)
  become events/messages consumed by the action systems.

---

## 17. UNVERIFIED

- **U1** Event selection parity (§2.5, §4.3–§4.5): the original enumerates root sets in a
  per-process order, so a single run of the original may differ from content load order.
  Check: for five campaign level seeds, capture the original's selected events (debug HUD
  event list with `debugdraw` on, right after round start) over three game launches each, and
  compare with Abyssal's list; launches that agree with each other must agree with Abyssal.
- **U2** Event log icon colour for a prefab without `<icon>` (§12, UI): the code gives a fully
  transparent colour, which would hide the fallback icon. Check: trigger an event with an
  `EventLogAction` whose prefab has no `<icon>` and open the Mission tab.
- **U3** Targeted persistent event log entries after a multiplayer save transfer (§12): check
  by playing a multiplayer campaign round in which a persistent entry is targeted at one
  player, then reconnecting with another player and opening the Mission tab.

## 18. Decisions for the user

None. (Collection order is resolved as content load order, as in `campaign-map.md` §2.7;
Home & Harbor actions are native in phase 8 per `docs/ARCHITECTURE.md` §8.4 and run through
the plugin fallback until then.)

## 19. Test plan

**Scripted runs of a campaign round (Abyssal tooling, user note 2026-12-22).** A campaign round
usually opens an event conversation box at its start (the round-start events, `events.md` §4).
While a box is open the controlled character's controls are disabled every frame
(`event-actions.md` §5.6 step 8), so scripted keys and movement do nothing and screenshots show
the box. A scripted run closes every start box before its own steps: a box without options with
the Use key once 0.5 s have passed (`--step wait:40 --step key:e`, once per box); a box with
options by clicking an option (`--step click:X,Y`, position from a screenshot). Scripted runs
ignore the real mouse and wheel. Tests that check controls, HUD or world views in a campaign
round must assert that no conversation box is open before they judge the result.

Fixtures (hand-written XML under `crates/abyssal-content/tests/fixtures/events/`):

1. **Loading**: a `RandomEvents` file with `EventPrefabs` (scripted, monster, artifact,
   malfunction, unknown kind), `EventSprites`, nested `EventSet`s with every attribute,
   `Commonness`/`Override`, `OverrideEventCount`, reference entries (single, comma list,
   unknown id) and inline prefabs; check defaults, inheritance (exhaustible, allowatstart,
   ignorecooldown with per-ruin, delaywhencrewaway, campaign from level type), identifiers of
   unnamed sets and inline prefabs, the all-prefab registry precedence, the core-package
   missing-identifier failure, `Clear` and overrides.
2. **Settings selection**: difficulty 15 → two candidates, one synced draw; extra difficulty
   from campaign settings; clamping.
3. **Round seed**: `SH(seed)` XOR history hashes (vectors from `random.md` §9.3).
4. **Set selection**: select-always (additive and not), additive initial pick re-pick, campaign
   filter, location filters (generic events, `anyoutpost`, `EventLocationType`, population,
   faction), forced discovery/visit sets; weighted pick float arithmetic, single-candidate
   no-draw, zero-candidate draw.
5. **CreateEvents**: chooserandom with event count and finished-event reduction, history
   × 0.1, non-repeatable 0, probability failures (entry kept), setcount > 1, per-ruin/cave/wreck
   filters, full sets with child validity, hunting grounds, exhausted sets. Compare the
   selected event identifiers for a list of seeds with a recorded oracle.
6. **Update gates**: cooldown, threshold growth and reset, crew-away freeze and 60 s return
   delay, allowatstart distance, mindistancetraveled/minmissiontime OR rule, intensity window,
   child set pass-through, reset time recreation.
7. **Intensity**: scripted worlds (crew vitality, holes, flooding with ballast below 10 %,
   fire widths, enemies inside/outside/targeting, hostile sub) → expected target, current and
   music values over several 5 s steps, including the fire carry-over quirk.
8. **Monster events**: position filtering (walls, bottom, hulls, live wreck AI), choice ahead
   of the sub, 15000 px fallback, offset waypoint, spawn-distance waiting and line of sight,
   abyss y < 0 wait, scatter validity, delay between spawns, max amount per level, reset, PvP
   and server toggles.
9. **Scripted runner**: label/goto resets, missing label finishes, first-goto end-conversation
   flag, one-frame advance at top level, target cache invalidation (player count, removal,
   predicate spawn, outpost NPC).
10. **Round end**: history add/trim to 20, finished-event counts, exhaustion propagation to
    exhaustible parents, non-repeatable registration from the initial set's tree, save/load of
    `eventmanager`, level data round trip (with the standalone-prefab filter on load).
11. **Save round trip** (`AGENTS.md` §5.1): load a save written by the original with
    `QueuedEventsForNextRound` and level history; save; byte-compare the event parts.

Parity (`crates/abyssal-parity`, need the install, `#[ignore]`):

- For a set of campaign saves/level seeds: the selected sets and events at round start equal
  the original's (oracle: the original's debug HUD event list captured by the user, or a log
  from a dedicated server with verbose logging).
- Intensity time series for a scripted flooding scenario against the original's debug graph.

## 20. Ledger notes

Apply to `ledger/events.toml` (status → `studying`, note "spec: docs/specs/events.md §…"):

- `S/Events/EventManager.cs` — "Round start selection, update gates, intensity, round end
  registration, save element. (spec: events.md §3–§8, §13.2)"
- `C/Events/EventManager.cs` — "Client message dispatch and delayed apply; debug drawing not
  specified. (spec: events.md §14; event-actions.md §5.7)"
- `V/Events/EventManager.cs` — "Event log/objective writes, conversation responses. (spec:
  events.md §12, §14; event-actions.md §5.7)"
- `S/Events/EventManagerSettings.cs` — "(spec: events.md §2.7)"
- `S/Events/EventSet.cs` — "Event set data, identifiers, all-prefab registry, event sprites;
  debug statistics not specified. (spec: events.md §2.4–§2.6)"
- `S/Events/EventPrefab.cs`, `S/Events/Event.cs` — "(spec: events.md §2.3, §9.1, §11)"
- `S/Events/MonsterEvent.cs` — "(spec: events.md §10.1–§10.8)"
- `S/Events/ArtifactEvent.cs` — "(spec: events.md §10.9)"
- `S/Events/MalfunctionEvent.cs` — "(spec: events.md §10.10)"
- `S/Events/ScriptedEvent.cs` — "Runner, targets, text replacement, requirements. (spec:
  events.md §9)"
- `S/Events/EventLog.cs`, `C/Events/EventLog.cs`, `V/Events/EventLog.cs` — "(spec:
  events.md §12)"
- Every file under `…/Events/EventActions/` (shared, client, server) — "(spec:
  event-actions.md §<section of the action>)"
- `S/ContentManagement/ContentFile/RandomEventsFile.cs` (contentmanagement ledger) —
  "(spec: events.md §2.1)"
- `S/Map/Levels/LevelData.cs` (levels ledger) — append "Event history, non-repeatable,
  finished events, exhaustion semantics. (spec: events.md §8, §13.3)"
- `S/Traitors/TraitorEvent.cs` (traitors ledger) — append "Scripted-event base only. (spec:
  events.md §9.7)"
- `DLC/Home & Harbor/SharedSource/Events/*.cs` (if tracked) — "(spec: event-actions.md §12)"

## 21. Implementation status (Abyssal, 2026-12-22)

Code: content in `crates/abyssal-content/src/events/` (`mod.rs` registries and loading,
`prefab.rs`, `set.rs`, `actions.rs`); runtime in `crates/abyssal-sim/src/sim/events/`
(`mod.rs` manager and API, `runner.rs` §9.5 runner and the action protocol, `targets.rs` §9.4,
`world.rs` entity queries, `conversation.rs`, `actions.rs`). Placement follows §16 (the
manager is a resource of the simulation; content in `abyssal-content`), not the `abyssal-world`
line of `docs/ARCHITECTURE.md` §4: the actions need the simulation's crate-internal APIs, and
the level/campaign parts that belong to `abyssal-world` are left as inputs (below). The
`ARCHITECTURE.md` line should be reconciled by the coordinator.

Done:
- §2 content: `RandomEvents` and `EventManagerSettings` files, overrides and `Clear`, standalone
  and inline prefabs of every kind, sets with every attribute and inheritance, child set and
  inline prefab identifiers, unnamed root sets (fatal in a core package), reference entries,
  commonness overrides, event count overrides, the all-prefab registry (§2.5), event sprite
  identifiers, settings ordered by difficulty. Collection order = load order.
- §9 scripted events: structure (§9.2, `OnRoundEndAction` separately, `StatusEffect` errors,
  traitor data elements skipped), load-time label checks, the runner with the jump rules
  (§9.5), targets, predicates, the cache and its invalidation (§9.4), round-end actions
  (§9.3, `Simulation::run_round_end_actions`).
- §5.1 steps 10–11, §5.7–§5.8, §11.1–§11.3: active and queued events (one queued event
  activated per tick, uninitialised), finish registration per prefab, `TriggerEventAction`
  queueing, activation by identifier (`Simulation::start_event`, the console's
  `triggerevent`), cancel, the next-round queue (held by the manager, not saved yet).
- The manager runs at the start of every tick, before the schedule (module docs).

Round start (2026-12-21, outpost NPCs agent): `crates/abyssal-sim/src/sim/events/round_start.rs`
implements §4.2 (settings on the synced stream, round seed), §4.3–§4.5 (allowed sets, the weighted
set pick without fallback, select-always and additive sets, `CreateEvents` for random and full
sets with the adjusted commonness, event counts and finished counts, the slot-ordered selected
map), §4.7 step 2 (the outpost parameters' `triggerevents`) and §5.1 steps 5–9 with §5.2–§5.5
(pending sets, threshold and cooldown). Campaign rounds call it in outpost levels only
(`crates/abyssal-world/src/round/mod.rs` `events_round_start`, before the outpost NPCs), so the
mission events of `outpostevents` run with their outpost NPC speakers. Intensity (§6) is
`sim/music.rs`.

Levels (2026-12-22): campaign rounds run the manager in every level. `events/level.rs` holds what it
knows of the level (positions of interest, areas of ruins, caves and wrecks, the ends) and answers
§7 (distance travelled along the submarines' path, crew away); `round_start.rs` creates events per
area, resets and recreates them (§5.6), registers non-repeatable ones and starts the unlock-path
event (§4.7 step 1) and the queued ones. `events/monster.rs` is §10.1–§10.7, `events/things.rs` the
artifact and malfunction events (§10.9, §10.10). `sim/creatures.rs` is the presence of characters:
held by an event, switched off beyond their disable distance (`game-loop.md` §4.1), corpses that
disappear with their belongings in a container (§10.8). The history (§8) is written into the level
data at the round's end (`campaign/event_history.rs`).

Destination requirements (§9.1, 2026-12-22): `RoundEventInput::ways` carries the connections of
the current location; `EventManager::new_instance` refuses a scripted event that none of them
suits (logged as information; a mission that triggers such an event goes on without it).

Simplifications: `ExtraEventManagerDifficulty` 0; the husk replacement is not the original's; the
appearance seeds of creatures are not the original's; window glass blocks the line of sight of the
spawn check.

Not yet:
- §9.6 location variables (empty), §14 network.
- §12 event log UI and persistence (entries are kept by the manager and sent to the client).

Tests: `cargo test -p abyssal-content --lib events`, `cargo test -p abyssal-sim --lib events`,
`cargo test -p abyssal-sim --test events`, `--test level_events`; install: `cargo test --release -p
abyssal-world --test level_events_install -- --ignored --nocapture --test-threads 1` (what every
biome chooses, a journey, the cost of a tick) and `cargo test -p abyssal-content --test
events_install -- --ignored --nocapture` (every vanilla/DLC prefab loads; unsupported actions
per prefab) and `cargo test --release -p abyssal-sim --test events_install -- --ignored
--nocapture` (the 148 tutorial events: unsupported actions and unreadable properties per
event; `tutorial_basic_1` opens its first conversation on Selkie + BasicsTutorial).
Headless runs: `abyssal run-event --event <id> --sub <sub> [--sub <sub>…] [--ticks N]
[--auto]`; in the window: `abyssal play --sub <sub> --event <id>` (what the event shows is
logged with `RUST_LOG=abyssal_sim=info` until the HUD draws it).

The four `level-creatures.md` corrections (§3 slot order, §4.5 child-set filters, §10.3 ruin line of
sight, §10.4 last-creature stall) are followed.

Spec findings: the outpost NPC table key of §9.4.2 is not stated (Abyssal keys registered
NPCs by human prefab identifier); `TagAction` `humanprefabidentifier` uses the same table.

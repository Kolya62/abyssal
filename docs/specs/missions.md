# Missions (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79 (`$ABYSSAL_REFERENCE_SRC`), .NET 8
runtime. Describes missions in the single-player campaign and in mission mode: the mission
prefab data, how missions become available on the campaign map and are selected for a
round, the shared mission life cycle (start, update, result, rewards), the behaviour of
every vanilla mission class, the mission part of the campaign save, the data and texts the
mission UI shows, and the sounds missions play. Written in our own words; no code copied.
Constants and formulas are reproduced because behaviour depends on them.

"Derived" = follows from reading the reference source. "Data" = read from the install's
content (`$ABYSSAL_GAME_DIR`, read only; nothing copied
into the repository).

Related specs: `random.md` (streams, `SH` = string hash §4.1, weighted selection §3.5,
`GetRandom` on prefab collections sorts by numeric id §3.4), `campaign-map.md` (locations,
connections, location types incl. initial missions §3.8, type changes §9.4, world steps
§10.4, `<location>` save §13.2), `campaign-setup.md` (campaign settings: max mission count,
reward and XP multipliers), `level-generation.md` (level data, caves, ruins, positions of
interest), `level-resources.md` §10 (mineral mission resource placement),
`outpost-generation.md` (forced outpost parameters, mission-selectable outposts),
`save-format.md` (save container and when saving happens), `sonar-level-content.md` §8.5
(mission sonar markers), `tab-menu.md` §6 (Mission tab, mission entry layout),
`character-hud.md` §11.3 (mission HUD icons), `world-audio.md` §14 (mission music
overrides), `texts.md` (text lookup and fallbacks), `content-packages.md` (prefab
overrides, variants, load errors), `xml-reading.md` (attribute parsing, numeric prefab
ids). Written in parallel: `events.md` (event actions that unlock missions, set their
state, check them; spawn positions of event spawns), `level-objects.md` (nest objects),
`round-flow.md` (round start and end, transitions, the end-of-level exit tests).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `S/Events/Missions/MissionPrefab.cs`, `C/Events/Missions/MissionPrefab.cs` (prefab data,
  class resolution, allowed locations, client presentation data)
- `S/Events/Missions/Mission.cs`, `C/Events/Missions/Mission.cs`,
  `V/Events/Missions/Mission.cs` (shared instance state, texts, rewards, characters,
  start/update/end, result conditions, multi-level path, world steps; server parts only for
  the boundary)
- `S/Events/Missions/SalvageMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/MonsterMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/CargoMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/BeaconMission.cs` (+ `C/`)
- `S/Events/Missions/NestMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/MineralMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/AbandonedOutpostMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/EscortMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/SubmarineEncounterMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/ScanMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/EliminateTargetsMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/GoToMission.cs` (+ `C/`), `S/Events/Missions/CustomMission.cs` (+ `C/`)
- `S/Events/Missions/EndMission.cs` (+ `C/`, `V/`)
- `S/Events/Missions/CombatMission.cs`, `C/Events/Missions/CombatMission.cs`,
  `V/Events/Missions/CombatMission.cs` (PvP; summary only)
- `S/Events/Missions/AutomaticMission.cs` (faction-driven missions)
- `S/GameSession/GameModes/MissionMode.cs`, `C/Events/Missions/MissionMode.cs`,
  `V/GameSession/GameModes/MissionMode.cs` (mission mode)
- `S/GameSession/GameModes/CampaignMode.cs` (round mission list, extra missions, max
  mission count check), `S/GameSession/GameModes/CampaignSettings.cs` (mission count limits)
- `S/GameSession/GameSession.cs` (mission-driven level choice in mission mode, encounter
  submarine loading, mission start order, update, end, start-of-round messages)
- `S/Map/Map/Location.cs` (available/selected missions, unlocking, connection choice,
  mission save and load), `S/Map/Map/LocationConnection.cs` (missions in a connection),
  `S/Map/Map/Map.cs` (mission selection, world steps)
- `S/Events/EventActions/MissionAction.cs` (only the post-unlock steps shared with other
  callers; the action is `events.md`'s)
- `S/Events/EventActions/MissionStateAction.cs`, `CheckMissionAction.cs` (boundary only)
- `S/GameSession/Data/Reputation.cs` (reputation change rule, Appendix B)
- `S/Map/Levels/Level.cs` (position-of-interest queries, item positions, beacon check,
  mission flags used by generation — Appendix A)
- `S/Map/Levels/LevelData.cs`, `S/Map/Levels/Biome.cs` (`ExperienceFromMissionRewards`)
- `S/Map/Outposts/ExtraSubmarineInfo.cs` (mission tags, difficulty range, AI submarine
  reward/difficulty/commonness)
- `S/Map/Submarine.cs` (cargo containers, exit tests — boundary)
- `C/Screens/CampaignUI.cs` (mission list on the campaign map), `C/GameSession/RoundSummary.cs`
  (round summary), `C/Map/Map/Map.cs` (mission icons on the map; data only)
- `C/Sounds/SoundPlayer.cs` (music override hook, sound by tag; boundary)
- `S/AchievementManager.cs` (mission achievements; boundary)
- `S/ContentManagement/ContentFile/MissionsFile.cs`, `S/ContentManagement/ContentPackageManager.cs`
  (load-time mission checks)
- Data: `Content/Missions.xml`, `Content/MissionsPvP.xml`, `Content/Events/MissionEvents.xml`,
  `Content/Map/factions.xml`, `Content/Map/Biomes/Biomes.xml`, `Content/Texts/English/*.xml`,
  `DLC/Home & Harbor/Content/Missions.xml`, `MissionsPvP.xml`.

---

## 0. Scope and boundaries

In scope: everything a mission does itself, plus the campaign-mode code that decides which
missions a round has. Out of scope (owned elsewhere, referenced where needed):

| Topic | Owner |
|---|---|
| Event actions `MissionAction` (location search), `MissionStateAction`, `CheckMissionAction`, `CheckDataAction`, `SetDataAction`, the mission events of `MissionEvents.xml`, spawn-point search of `SpawnAction` | `events.md` |
| Location types' initial missions (when called), type changes, world-step loop, `<location>` XML | `campaign-map.md` §3.8, §9.4, §10.4, §13.2 |
| Level generation effects of mission flags (caves, ruins, wrecks, beacon, outposts) | `level-generation.md`, `outpost-generation.md`, later `level-submarines.md`, `ruins.md` |
| Nest decoration objects | `level-objects.md` |
| Mineral placement routine | `level-resources.md` §10 |
| Round start/end order, transitions, "at end/start exit" tests | `round-flow.md` |
| Sonar marker drawing | `sonar-level-content.md` §8.5 |
| Mission tab, mission entry layout | `tab-menu.md` §6.4–§6.6 |
| Mission HUD icons, progress bar | `character-hud.md` §11.3 (progress bar: later HUD spec) |
| Music override selection | `world-audio.md` §14 |
| AI: ship command manager, swarms, fight-intruders, escape-handcuffs, teams | AI specs |
| Multiplayer: mission network messages, client wallets, traitors, respawn, server lobby | multiplayer specs (§11 lists the hooks) |
| Steam achievements and Steam timeline markers | not implemented (debug-console decision, HANDOFF) |

---

## 1. Terms

- **Prefab**: one mission definition from a `Missions` content file.
- **Mission**: an instance of a prefab, tied to two locations. It lives in a location's
  **available** list between rounds and in the session's **round list** while played.
- **Locations**: an ordered pair (L0, L1). L0 = the location that offers it (its "start"),
  L1 = its destination. L0 = L1 means the mission takes place **in** that location (an
  outpost level); otherwise it takes place **in the connection** L0–L1.
- **Origin**: the location credited for "location" reputation rewards; defaults to L0.
- **Path to destination**: optional list of locations for multi-level missions (§3.9).
- **State**: an integer, starting at 0 each round; meaning per class (§7). Setting it to a
  new value has side effects (§6.4).
- **Completed** / **failed**: two flags. Not completing is not failing: a mission that is
  neither stays available (retry). Failed missions are removed unless the prefab allows
  retry (§3.7).
- **Side objective**: a prefab flag; does not count towards the mission limit and is
  always selected when available.
- **Selected automatically**: hidden from menus or side objective (§3.5).
- **Session crew**: the crew characters of the session (players and bots; in single player
  the crew manager's characters).
- **World step**: ≈ 10 minutes of campaign time, advanced between rounds
  (`campaign-map.md` §10.4).
- Stream names as in `random.md`: **synced** (server-and-client MT), **unsynced** (.NET).

---

## 2. Mission prefab data

### 2.1 Content file and loading

Content type `Missions` (`filelist.xml`). The root may be `Missions` (any case); children
named `Missions` are walked recursively, `Override` follows `content-packages.md`; **every
other element is one mission prefab**, whatever its name. Identifier = `identifier`
(required). Prefabs support `variantof` / `inherit` (`xml-reading.md`): a variant's element
is merged onto its parent's element and parsed once the parent is loaded. Prefabs have a
numeric id (`xml-reading.md` §4.8); several selections sort by it (§4, §5).

Errors while parsing a prefab that the original reports as console errors (class not
found, no constructor, a malformed attribute) fail the content package
(`content-packages.md` §6.3). Warnings (e.g. "`LoadSubmarines` off on a non-combat
mission") do not.

After all packages are loaded, a **consistency check** runs over every prefab that is not
campaign-only (errors are logged only; no package is refused, the check runs after
loading):
- if the prefab lists allowed location types (§2.4) and none of the location types allowed
  in random levels matches any of them (match = same identifier, or `any`, or `anyoutpost`
  and the type has an outpost) → error "mission is probably missing CampaignOnly";
- likewise for connection types: no random-level type matches any `from` (empty `from`
  counts as a match) → error; same for `to`.

### 2.2 Mission class

The class decides the runtime behaviour (§7). Resolution:

1. Take the element name; if it ends with `Mission`, remove that suffix. Look the result up
   (case-insensitive) in the class table below.
2. If not found (legacy content): take the `type` attribute; `OutpostDestroy` and
   `OutpostRescue` map to `AbandonedOutpost`, `clearalienruins` maps to
   `EliminateTargets`; look it up, then once more with `Mission` appended.
3. Still not found → console error, the prefab has no class and cannot be instantiated.

| Key | Class (§) | Notes |
|---|---|---|
| `Salvage` | salvage §7.1 | |
| `Monster` | monster §7.2 | |
| `Cargo` | cargo §7.3 | |
| `Beacon` | beacon §7.4 | |
| `Nest` | nest §7.5 | |
| `Mineral` | mineral §7.6 | |
| `AbandonedOutpost` | abandoned outpost §7.7 | |
| `Escort` | escort §7.8 | |
| `Pirate`, `SubmarineEncounter` | submarine encounter §7.9 | |
| `GoTo` | go-to §7.12 | |
| `ScanAlienRuins` | scan §7.10 | |
| `EliminateTargets` | eliminate targets §7.11 | |
| `End` | end mission §7.14 | |
| `Custom` | custom §7.13 | |
| `Combat` | combat (PvP) §7.15 | the only PvP class |

Co-op classes = all but `Combat`; PvP classes = `Combat`. Mission types `GoTo` and `End`
are **hidden types** (not offered in the server lobby).

The `type` attribute (identifier, default empty) is otherwise a free **mission type**
string used for grouping: "same type" rules (§4.3), mission mode type selection (§5.4),
the server lobby type list, the beacon side objective (`Beacon`, §5.3).

Vanilla element names and how they resolve (data, `Content/Missions.xml` +
`MissionsPvP.xml`):

| Element | Count | `type` values (count) | Class |
|---|---|---|---|
| `SalvageMission` | 15 | `Salvage` 2, `SalvageCave` 2, `SalvageRuin` 3, `SalvageWreck` 8 | salvage |
| `MonsterMission` | 28 | `Monster` 28 | monster |
| `CargoMission` | 13 | `Cargo` 13 | cargo |
| `BeaconMission` | 4 | `Beacon` 4 | beacon |
| `NestMission` | 6 | `Nest` 6 | nest |
| `MineralMission` | 13 | `Mineral` 13 | mineral |
| `AbandonedOutpostMission` | 17 | `OutpostDestroy` 3, `OutpostRescue` 3, `AbandonedOutpostAssassinate` 2, `AbandonedOutpostMonsters` 6, `jailbreak` 3 | abandoned outpost |
| `OutpostDestroyMission` | 2 | `AbandonedOutpost` 1, `OutpostDestroy` 1 | abandoned outpost (legacy path, step 2) |
| `EscortMission` | 15 | `Escort` 15 | escort |
| `SubmarineEncounterMission` | 11 | `Encounter` 6, `Pirate` 5 | submarine encounter |
| `AlienRuinScanMission` | 1 | `ScanAlienRuins` 1 | scan (legacy path) |
| `AlienRuinClearMission` | 2 | `ClearAlienRuins` 2 | eliminate targets (legacy path) |
| `EliminateTargetsMission` | 1 | `EliminateThalamus` 1 | eliminate targets |
| `GotoMission` | 5 | `GoTo` 5 | go-to (`Goto` matches `GoTo` case-insensitively) |
| `CustomMission` | 4 | `TimeTrial` 4 | custom |
| `EndMission` | 1 | `End` 1 | end |
| `CombatMission` | 3 | `SubVsSubCombat`, `OutpostCombat`, `KingOfTheHull` | combat |

Home & Harbor (`DLC/Home & Harbor/Content/Missions.xml`): 104 more prefabs using only the
classes above (57 submarine encounters, 18 monster, 10 mineral, 8 go-to, 3 each salvage,
abandoned outpost, nest, 1 cargo, 1 escort) plus 1 combat; it also overrides the vanilla
encounter missions to remove their tags. Its plugin code adds event actions that unlock
missions and set multi-level paths (§3.9; DLC behaviour is a later phase).

### 2.3 Attributes of the mission element

Attribute names are case-insensitive. "List" = comma-separated identifiers.
Defaults apply when the attribute is absent.

**Identity and texts**

| Attribute | Default | Meaning |
|---|---|---|
| `identifier` | — | prefab identifier |
| `textidentifier` | the identifier | key used to build text tags (§2.5) |
| `tags` | none | list; used by tag-based unlocks (§4.2), automatic missions (§4.6), side objectives (§5.3), end-level missions, cargo item tags |
| `type` | empty | mission type (§2.2) |
| `name`, `description` | empty | text tags (§2.5) |
| `successmessage`, `failuremessage`, `neutralresultmessage` | empty | text tags (§2.5) |
| `sonarlabel` | empty | text tag (§2.5) |
| `sonaricon` | empty | sonar icon identifier (`sonar-level-content.md` §8.5) |
| `progressbarlabel` | empty | text tag, else the raw value |
| `achievementidentifier` | empty | achievement unlocked on completion (boundary; not implemented) |
| `mapnotificationonunlock` | empty | text tag of the map news-crawl notification (§4.2 step "add") |

**Selection and availability**

| Attribute | Default | Meaning |
|---|---|---|
| `commonness` | 1 (int) | weight in weighted picks |
| `difficulty` | none | displayed difficulty, int clamped to 1…4; absent = no difficulty |
| `minleveldifficulty`, `maxleveldifficulty` | 0, 100 | level difficulty range (ints). Clamped in this order: min := clamp(min, 0, min(max, 100)); then max := clamp(max, max(min, 0), 100) |
| `campaignonly`, `multiplayeronly`, `singleplayeronly` | false | mode filters (§5.4) |
| `requiredlocationfaction` | empty | the location must be owned by this faction (location missions only, §2.6); in mission mode the dummy location gets it (§5.4) |
| `requireddestinationfaction` | empty | the destination must be owned by this faction (`None` = by no faction), checked when location types change (§4.7) |
| `issideobjective` | value of legacy `sideobjective`, else false | side objective (§1) |
| `showinmenusafterreachingstate` | −1 | if ≥ 0: hidden until the mission's state reaches it |
| `showinmenus` | true if the previous attribute is −1, else false | visible and player-selectable |
| `allowothermissionsinlevel` | true | if false: adding it clears the location's other missions, and nothing else can be unlocked in that location while it is available (§4.2) |
| `allowmultipleinsamelevel` | false | disables the duplicate check (§4.2) |
| `disallowmissionsofsametype` | false | §4.3 |
| `allowreplacingwithmissionofsametype` | false | §4.3 |
| `replaceothermissionsinlevel` | false | §4.3 |
| `allowreplacingwithothermissions` | false | §4.3 |
| `timelimitworldsteps` | −1 | world steps after unlocking until the mission fails (or completes, next row); −1 = none |
| `completewhentimelimitreached` | false | reaching the time limit completes instead of fails |
| `continuepathcondition` | `OnlyWhenCompleted` | multi-level missions: when to continue (§3.9). Values `Always`, `Never`, `OnlyWhenCompleted`, `OnlyWhenFailed`; also `True` = `Always`, `False` = `Never` |
| `discoverpathasprogressing` | false | §3.9 |
| `blocklocationtypechanges` | false | while not completed, its locations cannot change type (`campaign-map.md` §9.4) |

**Rewards and results**

| Attribute | Default | Meaning |
|---|---|---|
| `reward` | 1 (int) | base money reward; whether the attribute is present matters for encounters (§7.9) |
| `experiencemultiplier` | 1 | XP factor (§6.6) |
| `additionalexperiencegain` | 0 | flat XP (§6.6) |
| `allowretry` | false | a failed mission stays available (§3.7) |
| `failurecondition` | `Never` | result condition (§6.5) used by encounter and monster missions |
| `submarineincapacitatedwhencrewbelowthreshold` | 0.2 | §6.5 |
| `submarineincapacitatedwhensubfloodedthreshold` | 0.5 | §6.5 |
| `outpostdestroyedwhennpcsbelowthreshold` | 0.1 | §6.5 |
| `outpostdestroyedwhenfloodedthreshold` | 0.8 | §6.5 |

**Level and round effects** (consumers in §6.8)

| Attribute | Default |
|---|---|
| `requirecave`, `requireruin`, `requirewreck`, `requirethalamuswreck` (implies `requirewreck`), `requirebeaconstation`, `spawnbeaconstationinmiddle` | false |
| `loadsubmarines` | true (false is meant for outpost combat; a warning otherwise) |
| `allowoutpostnpcs` | true |
| `forceoutpostgenerationparameters`, `forceoutpostgenerationparametersinmissionmode` | empty |
| `allowoutpostselectionfromtag` (identifier), `allowoutpostselectionprocedurallygenerated` (false) | multiplayer outpost choice |
| `forcedestructibleoutposts`, `forceallowstealing` | false |
| `forceoutpostfactioninmissionmode` | empty |
| `forceoutpostteaminmissionmode` | none (an enum value only when the attribute exists; parse fallback `FriendlyNPC`) |
| `giveidcardtagstoeveryoneinmissionmode` | none (list) |
| `forcerespawnmode` | none (enum only when present; fallback `MidRound`) |
| `forcerespawninsideoutpost`, `forceteam1spawninsidesub`, `forceteam2spawninsidesub` | false |
| `disallowleavinglocation`, `disallowsaving` | false (both lapse once the mission is completed) |
| `unhideentitysubcategories` | none (list of strings) |

**Presentation**

| Attribute | Default | Meaning |
|---|---|---|
| `showsonarlabels` | true | sonar markers (`sonar-level-content.md` §8.5) |
| `showstartmessage` | true | start message box (§9.3) |
| `showstartmessagewhenhidden` | false | §9.3 |
| `showendmessage` | `Always` if shown in menus, else `Never` | round-summary entry for missions hidden in menus (§9.4); values as `continuepathcondition` |
| `showcompletionstate` | true | completed/failed overlay (§9.4, `tab-menu.md` §6.6) |
| `showonmap` | false | map icon (§9.5) |
| `showarrivaltime` | true | map tool tip arrival time (§9.5) |
| `showprogressbar`, `showprogressinnumbers` | false | HUD progress bar on state changes |
| `maxprogressstate` | 1 | progress bar maximum; go-to display rule (§7.12) |
| `displaytargethudicons` | false | client: HUD icons on targets (`character-hud.md` §11.3) |
| `hudiconmaxdistance` | 1000 | client |
| `progressbarcolor` | the UI style's blue | client |

Class-specific attributes are listed with each class (§7).

### 2.4 Child elements

Read in document order:

| Element | Meaning |
|---|---|
| `message` (any number) | in-round message n (counted over `message` elements from 0): `header` and `text` (text tags, §2.5) |
| `LocationType` / `ConnectionType` (same meaning) | with `identifier`: an **allowed location type** (appended). Without `identifier`: an **allowed connection type** (`from`, `to`; each an identifier, `any`, `anyoutpost` or empty). Vanilla uses only `LocationType`, both forms |
| `LocationTypeChange` | location type change applied on completion (`campaign-map.md` §9.4 rule format; `from` = the type that changes; probability default 1; change messages not required). Only the last one counts |
| `Reputation` / `ReputationReward` | reputation reward: `identifier` (a faction, or `location` = the origin's faction), `amount` (0), `amountforopposingfaction` (0) |
| `Metadata` | data reward: `identifier`, `value` (converted like `SetDataAction` values, `events.md`), `operation` (`SetDataAction` operation name, exact enum spelling; default `Set`). Skipped if identifier or value is empty |
| `TriggerEvent` | `eventidentifier`, `eventtag`, `state` (0), `probability` (1), `delay` (0 s), `campaignonly` (false) (§6.4) |
| `ActionsOnComplete` / `ActionsOnSuccess` | event actions run on completion (§6.6); attribute `CampaignOnly`. A later element replaces the flag but **appends** actions |
| `ActionsOnFailure` | event actions run on failure; `CampaignOnly` |
| `CompleteCheckDataAction` (instance, first one) | an extra completion condition evaluated like a `CheckDataAction` (`events.md`) at round end |
| `Characters` (instance, first one; a second one → warning, ignored) | characters to spawn; how they are used depends on the class (§6.3, §7) |
| `Icon`, `MapIcon`, `HudIcon`, `Portrait`, `OverrideMusic` | client presentation (§2.7) |
| Class-specific children (`Items`, `Target`, `ChooseRandom`, `Monster`, `Monsters`, `MonsterWave`, `SubmarineTypes`, `CharacterTypes`, `SubmarineWallModifier`, `TerroristItems`, …) | §7 |

Event actions inside `ActionsOn…` are instantiated without a parent event (`events.md`).
Unknown children are ignored.

### 2.5 Texts

All lookups follow `texts.md` (a tag that does not exist yields "not found"; `A, else B`
means B is used when A is not found).

- **Name**: if `name` is empty → `MissionName.<textid>`; else the tag `name`, else
  `MissionName.<textid>`, else the raw `name` value.
- **Description**: same pattern with `description` and `MissionDescription.<textid>`.
- **Success message**: `MissionSuccess.<textid>`, else (if `successmessage` is set) the
  tag, else its raw value; finally `missioncompleted`.
- **Failure message**: `MissionFailure.<textid>`, else tag / raw `failuremessage`; finally
  `missionfailed`.
- **Neutral result message**: `MissionResultNeutral.<textid>`, else tag / raw
  `neutralresultmessage` (if set); no final fallback (may be empty).
- **Sonar label**: `MissionSonarLabel.<sonarlabel>`, else tag `sonarlabel`, else
  `MissionSonarLabel.<textid>`; if `sonarlabel` is set, finally its raw value.
- **Messages**: first, for i = 0…99, if `MissionMessage<i>.<textid>` exists, append the
  pair (`MissionHeader<i>.<textid>`, that message) — the list is **compacted** (gaps in i
  are skipped). Then for the n-th `message` element (n from 0): extend the lists with empty
  pairs if needed and set header n := `MissionHeader<n>.<textid>`, else tag `header`, else
  raw `header`; message n := `MissionMessage<n>.<textid>`, else tag `text`, else raw
  `text`.
- **Progress bar label**: tag `progressbarlabel`, else raw.
- Mission name with package: for prefabs not from the vanilla core package, UI headers
  append a line `[<package name>]` in the package's accent colour (`tab-menu.md` §6.4).

**Variables in mission texts** (replaced in the description, success, failure and neutral
messages and in every in-round message, when the mission is created and again when a
multi-level path is set):

| Variable | Replaced by |
|---|---|
| `[location1]`, `[location2]` | display names of L0, L1, wrapped in the rich-text colour `gui.orange` |
| `[destination]` | display name of the final destination (§3.9), orange |
| `[reward]` | the current reward (§3.3) formatted with invariant thousands separators (`1,500`), orange. A second copy of the description is kept without this replacement so classes with changing rewards can refresh it |

Class-specific variables: monster `[monster]` (§7.2), mineral `[resourcename<i>]`,
`[resourcequantity<i>]`, `[handoverpercentage]` (§7.6), combat `[winscore]`, `[winner]`,
`[loser]` (§7.15).

### 2.6 Allowed locations and difficulty

**Allowed(from, to)**:
- from = to (a location mission): if `requiredlocationfaction` is set and the location's
  faction is not it → not allowed. Otherwise allowed if any allowed location type is
  `any`; or is `anyoutpost` and the location has an outpost (type with outpost and not
  critically radiated, `campaign-map.md`) and its type is valid for "any outpost" events
  and missions; or equals the location's type identifier. Connection types are ignored.
- from ≠ to: allowed if some connection type (f, t) matches: f is `any`, or f = from's
  type, or (f is `anyoutpost` and from has an outpost, its type is valid for any-outpost
  missions, and its type is not `abandoned`); and the same for t with `to`. Allowed
  location types are ignored. No connection types → not allowed.

**Allowed difficulty(d)**: min ≤ d ≤ max (inclusive), §2.3.

### 2.7 Client presentation data

| Element | Attributes |
|---|---|
| `Icon` | sprite (`texture`, `sourcerect`, …; a bare file name is relative to the defining file, or the parent prefab's file for variants), `color` (white) |
| `MapIcon` | sprite, `color` (white), `scale` (0.5), `rotate` (false), `pulsate` (false), `showoffscreenindicator` (false) |
| `HudIcon` | sprite, `color` (none = use the icon colour); none = the `Icon` |
| `Portrait` (any number, lazily loaded) | sprite; portrait for a seed s = portraits[\|s\| mod count] |
| `OverrideMusic` | `state` (0), `type` (music type identifier): while the mission is in that state, music of that type is forced (`world-audio.md` §14) |

### 2.8 Vanilla data summary (1.15.40.0)

`Content/Missions.xml`: 138 prefabs (counts in §2.2). Facts the implementation relies on:

- `commonness` is set on 135 prefabs; go-to missions, end-level salvage and story missions
  use 0 (never picked by weight unless alone; see `random.md` §3.5 for zero weights).
- `difficulty` is set on 133 (one go-to uses 5 → clamped to 4).
- Allowed types use `LocationType` only (219 elements): e.g. `from="AnyOutpost"
  to="Any"` for salvage/cargo, `identifier="Abandoned"` for abandoned-outpost missions.
- Reputation rewards (108 elements) mostly `identifier="location"` with an opposing-faction
  amount.
- Location type changes on completion: 15 (abandoned outposts: `Abandoned` → `Outpost` with
  a 2–3 step delay, `campaign-map.md` §9.4).
- Trigger events: 27 (story chains, abandoned-outpost side events, time trials).
- `timelimitworldsteps` on 6 (transport encounters, 4 steps), `showonmap` on 6.
- Side objectives: 8 prefabs (3 beacon missions, 3 hunting grounds, the 2 faction attack
  encounters).
- `Content/MissionsPvP.xml`: 3 combat prefabs (`multiplayeronly`).
- Unlocking in vanilla: `Content/Events/MissionEvents.xml` has 55 `MissionAction`s (mostly
  `expireafter="3"` with a tag such as `cargo`, `salvage`, `killmonster_set1`);
  `Content/Map/factions.xml` has 8 automatic missions (attack and encounter missions of
  the two main factions, §4.6); the `Abandoned` location type unlocks a mission tagged
  `abandonedoutpost` (`campaign-map.md` §3.8).
- `Content/Map/Biomes/Biomes.xml`: `ExperienceFromMissionRewards` 0.09, 0.11, 0.14, 0.18,
  0.25 for the five biomes (default when absent: 0.09 + biome min difficulty × 0.25 / 100).

---

## 3. Mission instances

### 3.1 State of an instance

| Field | Initial | Saved (§8) | Notes |
|---|---|---|---|
| prefab | — | yes (identifier) | |
| locations (L0, L1) | from the creator | yes (L0 = owning location, L1 = destination index) | never change |
| origin | L0 | yes (index) | §4.5 may change it |
| path to destination | none | yes (indices) | §3.9 |
| state | 0 | no | reset to 0 at every start |
| completed, failed | false | no | failed is kept in memory between rounds |
| force failure, force retry | false | no | set by `MissionStateAction` (`events.md`) |
| times attempted | 0 | yes | +1 at every end (§6.6) |
| world steps since unlocked | 0 | yes (load default −1, §8) | |
| world steps until expiry | −1 (never) | yes (if > −1) | set by `MissionAction` `expireafter` |
| level | none | no | the level of the round it was last started in |
| start message shown | false | no | **never reset**: a retried instance does not show its start message again in the same session (§9.3) |
| outpost destroyed reason | none | no | `ReactorDestroyed`, `TooManyNPCsKilled`, `TooFlooded` (§6.5) |
| final reward | none | no | set once on completion (§3.3) |
| shown messages | empty | no | client: in-round messages shown this round (round summary §9.4) |

### 3.2 Creation

A mission is created from a prefab, the two locations and the current main submarine
(may be absent, e.g. while a save loads). Creation:

1. origin := L0; read the result thresholds, the failure condition and the completion
   check (§2.3, §2.4); read the first `Characters` child.
2. Build the texts (§2.5) with variables replaced; `[reward]` uses the reward of §3.3 for
   the given submarine as far as the class can compute it at this point. Classes whose
   reward depends on the submarine or on other selections (cargo §7.3, escort §7.8,
   encounter §7.9) recompute and re-substitute later; only the final text matters.
3. Class-specific construction (§7).

Missions are created: when unlocked (§4), when loaded from a save (§8), as round extras
(§5.3), and in mission mode (§5.4). The level data the mission will be played in is
adjusted right after creation (§6.1).

### 3.3 Reward

- **Base reward**: per class; default = the prefab's `reward`.
- **Reward** = base × campaign `MissionRewardMultiplier` (only in a campaign), rounded to
  the nearest integer with ties to even (.NET `Math.Round` on a float).
- **Final reward** (computed once, when the mission completes in a campaign, §6.6): start a
  multiplier at 1; crew talents reacting to "gain mission money" may change it; then add
  the sum over the session crew of their `MissionMoneyGainMultiplier` stat; final =
  truncate(reward × multiplier). UI shows "reward (+ extra)" when final > reward (§9).
- **Difficulty XP factor** = lerp(1.0, 1.3, t) with t = clamp((difficulty − 1) / 3, 0, 1);
  a mission without difficulty uses 0 → t = 0 → 1.0. So 1 skull 1.0, 2 → 1.1, 3 → 1.2,
  4 → 1.3.

### 3.4 Visibility and automatic selection

- **Shown in menus** (instance): if the prefab's `showinmenusafterreachingstate` ≥ 0, the
  mission is shown once its state ≥ that value; otherwise the prefab's `showinmenus`.
  Note that most list filters use the **prefab** flag, not this instance rule (called out
  where it matters).
- **Selected automatically** (prefab): not shown in menus (prefab flag) or side objective.

### 3.5 Other derived flags

| Flag | Rule | Consumer |
|---|---|---|
| disallow leaving | prefab flag and not completed | the campaign "end round"/leave button is hidden; the navigation terminal refuses to leave (`round-flow.md`) |
| disallow saving | prefab flag and not completed | save and quit not offered (`save-format.md` §8.1) |
| blocks type changes | prefab flag and not completed (abandoned outpost: also not once its objectives are met, §7.7) | `campaign-map.md` §9.4 |
| allow undocking | true (abandoned outpost in mission mode: only after state > 0) | navigation terminal: "undock" refused with message `undockingdisabledbymission` |
| allow respawning | true (abandoned outpost: false; combat: prefab `allowrespawning`) | multiplayer respawn |
| disallow exploring outside the outpost | false (monster: state < 1; encounter: state < 2 and the sub exists) | bots' explore-outside objective in outpost levels (AI) |

### 3.6 World steps: time limit and expiry

Called once per world step for every mission in every location's available list
(`campaign-map.md` §10.4 step 1), with "count towards expiry" = false for missions of the
round's location and for missions played this round, true otherwise:

1. World steps since unlocked +1.
2. If counting expiry, the expiry counter is > 0 and the mission is not completed: expiry
   −1. When it reaches 0 the mission is **expired** (no other effect; it is removed when
   the list is next read, §3.7).
3. If completed → stop.
4. **Time limit reached** = limit ≥ 0 and steps since unlocked ≥ limit. If reached:
   - complete-on-time-limit prefabs: if already failed or completed → nothing; else
     completed := true and run the **completion step** of §6.6 (no location type change);
   - otherwise failed := true and run the **failure step** of §6.6.
   A failed mission that allows retry stays listed, so its failure actions run again at
   every later world step (quirk; vanilla time-limited missions do not allow retry).

**Steps until the destination is reached** (UI only): none if no time limit; else
max(limit − steps since unlocked, 0), plus limit × (remaining legs) for a multi-level
mission, remaining legs = path length − 1 − index of L1 in the path (when L1 is in it).

### 3.7 Removal from a location

A mission is removed from its location's available list (lazily, whenever the list is
read) when:
- force retry is set → **never** removed (overrides everything below);
- force failure → removed;
- completed → removed;
- failed and the prefab does not allow retry → removed;
- expired → removed.

Missions that are neither completed nor failed stay available and can be played again;
`times attempted` counts the attempts.

### 3.8 Destination validity

When any location changes type (`campaign-map.md` §3.6 step 8) every available mission on
the map re-checks: if `requireddestinationfaction` is set and the mission is not
completed, and the destination's faction does not match (`None` requires no faction;
otherwise the faction prefab identifier must equal it) → failed := true and the failure
actions run (quirk: the original intends a silent removal but does run the actions).

### 3.9 Multi-level missions (path to destination)

A path is an ordered list of locations that must contain L0 and L1 (otherwise an error and
nothing is set). Setting it refreshes the texts (§3.2 step 2). **Destination** = the
path's last location if the path has ≥ 2 entries, else L1. **More path remaining** = the
path has more than 2 entries.

When the completion actions (§6.6) or failure actions would run and the prefab's
`continuepathcondition` allows it (`Always` or `OnlyWhenCompleted` on completion; `Always`
or `OnlyWhenFailed` on failure) and more path remains, the mission **continues instead**
and nothing else of that step happens (no money, XP, reputation, data or actions):

1. Unlock the same prefab at path[1] towards path[2] (§4.2 "unlock in a connection", with
   the duplicate and blocking checks).
2. If one was created: its origin := this mission's origin (if any); its path := this
   path without the first entry; if `discoverpathasprogressing`, discover path[1] and
   path[2] on the map (`campaign-map.md`, no talent checks).
3. Client: this mission's map icon is removed immediately.

Vanilla content never sets a path; the Home & Harbor plugin does (later phase).

---

## 4. Availability: how missions get onto the map

### 4.1 Lists per location

Each location keeps an ordered **available** list and a **selected** list (a subset).

- Reading the available list first drops missions that should be removed (§3.7).
- Reading the selected list first drops entries no longer in the internal available list.
- Selecting appends (if absent) and re-sorts the selected list by available-list index.
- Selected indices (for the save and network) = available-list indices of the selected
  missions, in selected order.
- **Missions in a connection** C = (A, B): A's available missions whose L1 is B, then B's
  available missions whose L1 is A, without duplicates.
- A location's **missions in connection** C = its available missions whose L1 is the other
  end of C.

Missions are stored only in the list of the location that offers them (L0), never in the
destination's list.

### 4.2 Unlock operations

All "add" steps below use **Add** (end of this section). "Blocked" = any available mission
of this location has `allowothermissionsinlevel` = false.

**Unlock a prefab (optional connection)** — used by path continuation (§3.9) and network
sync: blocked → nothing; any available mission with the same prefab (unless
`allowmultipleinsamelevel`) → nothing; create it (with a connection: [this, other end];
without: [this, this]); replace/block check (§4.3) → nothing if blocked; add.

**Force unlock** — create and add with no checks (network sync only).

**Unlock by identifier (optional forced connection)**:
1. Blocked → nothing.
2. Find the prefab; missing → error, nothing.
3. Any available mission with the same prefab (unless multiple allowed) → nothing.
4. Create: without a forced connection choose per §4.4; with one, use it. No result →
   error, nothing.
5. Duplicate check on the new mission's locations (§4.2.1) → nothing.
6. Replace/block check (§4.3) → nothing if blocked.
7. Add.

**Unlock by tag (optional generator, optional forced connection, optional difficulty)**:
1. Blocked → nothing.
2. Candidates = prefabs with the tag. None → error, nothing.
3. Unused = candidates without an available mission of the same prefab (unless multiple
   allowed). None → log ("already has similar missions" if the location has any
   available mission, else a warning "no suitable missions"), nothing.
4. Suitable = unused prefabs for which **some** connection c of this location gives
   Allowed(this, other end of c) or Allowed(this, this) (§2.6; a location without
   connections has no suitable prefab).
5. With a forced connection: keep only prefabs that do not disallow same-type missions or
   whose type matches none of the forced connection's missions (§4.1). If none remain →
   nothing (no fallback).
6. Suitable empty → suitable := unused.
7. Difficulty d = the override, else the difficulty of **this location's own** level
   data. Keep prefabs whose allowed difficulty contains d; if none → warning, keep all.
8. Pick one weighted by commonness (`random.md` §3.5: prefabs sorted by numeric id) with
   the given generator, else the **unsynced** stream.
9. Create it: without a forced connection §4.4, else the forced one. No result → error,
   nothing.
10. Duplicate check on its locations (§4.2.1) → nothing.
11. Replace/block (§4.3) → nothing if blocked.
12. Add.

**Add**: if the new mission's prefab disallows other missions, clear the available list
first; append. Client: refresh the campaign UI; if the prefab has
`mapnotificationonunlock` and this location is the mission's L0, add a map notification
(news crawl, related location L0) with that text tag and variables `[location]` and
`[location1]` = L0's name, `[location2]` = the destination's name, both in the rich-text
colour `gui.yellow`.

#### 4.2.1 Duplicate check on locations

Skipped if the prefab allows multiple. Otherwise a duplicate exists if this location has an
available mission of the same prefab whose locations contain both of the new mission's
locations; for prefabs **selected automatically** (§3.4), the location at the other end
(of L0/L1, the one that is not this location) is checked the same way. (A selectable
mission from A to B and the same from B to A may coexist; automatic ones may not, since
both would be played in the same level.)

### 4.3 Replacing and blocking

For a new mission N in this location:

1. If N's prefab replaces other missions: remove every available mission (snapshot) whose
   prefab allows replacing by other missions and whose locations contain both of N's
   locations.
2. Walk the available missions (snapshot, in order). The first one whose prefab disallows
   same-type missions, has N's type, and whose locations contain both of N's locations:
   if **its** prefab allows replacing by the same type → remove it and stop; otherwise N is
   **blocked**. Only the existing mission's flags count, not N's.

### 4.4 Choosing where a new mission takes place

Used when no connection is forced:

1. Allowed(this, this) → a location mission [this, this].
2. Else, if the prefab has allowed location types but no connection types → **no
   mission** (it only works in locations).
3. Suitable connections = connections c (in the location's connection order) with
   Allowed(this, other end of c) and no mission in c (§4.1) whose prefab disallows same-type
   missions and has the same type. None → all connections.
4. Weighted pick (`random.md` §3.5, no sorting) on the **unsynced** stream with the weights
   below.
5. Mission [this, other end]; then the connection's level data is adjusted (§6.1).

Weight of connection c, destination D = other end of c:
- D absent → 0.
- v = number of this location's available missions that are shown in menus (instance rule
  §3.4) and whose locations contain D.
- If D's type tries to guarantee itself as a mission destination and v = 0 → weight
  **100000** (returned as is: no clamp, no preferability).
- w = 0.2 if c has been passed, else 1.0.
- If this location's biome allows zone 1: dx = D.x − this.x (map positions); dx < 0 →
  w × 0.1; otherwise w := lerp(w, 2.0, clamp(dx / 300, 0, 1)).
  Else, if D.x > this.x → w × 2.
- v > 0 → w / (2v).
- D radiated → w × 0.001.
- Weight = clamp(w, 0.0001, 2.0) × D's type's mission destination preferability.

### 4.5 Where unlocks come from

There is **no periodic refresh** of a location's missions. Missions appear through:

1. **Initial missions of a location type** (`campaign-map.md` §3.8): on generation, type
   change, load (pending), gate retyping: one identifier from the type's list → unlock by
   identifier; one tag from its tag list → unlock by tag (no generator → unsynced).
2. **Events** (`events.md`): `MissionAction` finds a location and unlocks by identifier or
   tag (with the action's own generator, `random.md` §6.2), then:
   - origin := the campaign's current location;
   - if asked, the unlock location is discovered on the map;
   - client: an in-game message box (no buttons, relative size 0.3 × 0.15, min
     512 × 128 px, icon and colour of the prefab) with `missionunlocked`, `[missionname]` =
     the name with package line;
   - the action may then override the origin (unlock in a level leading to a location:
     the other end; actions run by a mission: that mission's origin) and set the expiry
     (its `expireafter` when > 0 and the prefab has no time limit).
   Vanilla: outpost events in `MissionEvents.xml` (mostly expiring after 3 steps).
3. **Automatic missions** of factions (§4.6).
4. **Path continuation** (§3.9).
5. Debug console unlock commands (`debug-console.md`).

Round extras (side objectives, end-level missions, automatic missions of the current
level) are not unlocked into lists; they are created per round (§5.3).

### 4.6 Automatic missions (factions)

Each faction prefab may list `AutomaticMission` elements:

| Attribute | Default | Meaning |
|---|---|---|
| `missiontag` | empty | prefabs with this tag are candidates |
| `leveltype` | `LocationConnection` | `Outpost` (location missions) or `LocationConnection` |
| `minreputation`, `maxreputation` | 0, 0 | the faction's reputation must lie in [min, max]; min > max → error |
| `probability` | 0 | default for both of the next two |
| `minprobability`, `maxprobability` | `probability` | chance = lerp(min, max, clamp((rep − minrep) / (maxrep − minrep), 0, 1)); equal bounds → t = 1 if rep ≥ max else 0 |
| `MaxDistanceFromFactionOutpost` | unlimited | the place must be within this many steps of a location owned by the faction |
| `MaxDistanceFromCurrentLocation` | 0 | 0 = only the level being entered (§5.2); > 0 = anywhere within that distance, created between rounds |
| `DisallowBetweenOtherFactionOutposts` | false | connection missions: both ends must be owned by the faction |

**Distance** = breadth-first steps over connections from a start location (`campaign-map`
map distance): 0 for the start itself.

**Valid for a location L** (level type must be `Outpost`): within the faction-outpost
distance of L (if limited); distance from the current location to L ≤ max distance from
current location.

**Valid for a connection C** (level type must be `LocationConnection`): if
`DisallowBetweenOtherFactionOutposts`, both ends owned by the faction; if the faction
distance is limited, at least one end within it; if max distance from current is 0, C
must be the campaign's current connection (while a connection level is being entered:
the selected connection). Quirk: the original also asks for the distance from the current
location to C, but its search accepts the current location itself, so that distance is
always 0 and the test never rejects a connection. A connection mission with a max distance
from current above 0 therefore appears anywhere between discovered places (corrected
2026-12-22 from the reference).

**Creating one** for level data with seed S (both entry points use the same generator
seeding, one fresh `MTRandom(SH(S + decimal(total passed levels)))` per attempt —
`random.md` §6.2):
1. Draw x = `NextDouble`; x > chance → none.
2. Candidates = prefabs with the tag, ordered by numeric id; none → none.
3. Weighted pick by commonness (same generator).
4. If the prefab disallows same-type missions and a mission of its type was already created
   for this level in this pass, or (location) the location already has an available
   mission of that type, or (connection) the connection already has one → none.
5. Location: mission [L, L]. Connection (A, B) in its stored order: suitable for A = (the
   faction is A's faction) and Allowed(A, B); suitable for B likewise reversed. Only B →
   swap; neither → none; both → one more draw `NextDouble` < 0.5 → swap. Mission = the
   (possibly swapped) pair.

**Per level** (§5.2, max distance 0 only): one generator `MTRandom(SH(S + passed levels))`
shuffles each faction's list (faction order = faction prefab menu order); then for every
automatic mission valid for the faction's reputation and for the location/connection being
entered, attempt creation (each attempt with its own fresh generator as above). Created
missions are round extras, not stored in a list.

**Across the map** (world step 5, `campaign-map.md` §10.4; max distance > 0 only): factions
in menu order; each faction's list shuffled on the **unsynced** stream; for each automatic
mission valid for the reputation: every **discovered** location other than the current one
that is valid → attempt with that location's level data, add the result to the location;
then every connection with at least one discovered end that is valid → attempt with the
connection's level data, add the result to its (possibly swapped) L0.

Vanilla (`factions.xml`): each main faction has an "attack" mission (connection,
reputation −100…−50, chance 0.2 → 0.01, within 3 steps of its outposts, only between its
own outposts) and three encounter missions (transport/cave/wreck, chance 0.05, within 2
steps of its outposts and of the current location, only between its own outposts).

### 4.7 Location type changes

A location changes type for many reasons (`campaign-map.md` §9.4). Missions interact:
- a mission blocking type changes (§3.5) prevents changes of its L0 (via the location's
  blocked flag, which looks at that location's available missions);
- a completed mission with a location type change starts it (§6.6 step 1);
- every type change triggers the destination check (§3.8) and may unlock initial
  missions of the new type (§4.5 item 1).

---

## 5. Selection for a round

### 5.1 Player selection on the campaign map

On the campaign map the player picks a destination (`campaign-map.md`) and ticks missions
in the list of §9.1. Ticking selects the mission in the **current location's** selected
list, unticking deselects it. Rules:

- Tick boxes exist only for missions shown in menus (prefab flag), not side objectives,
  and not "missions in the next location" (location missions of the destination, listed
  for information).
- **Limit**: for destination D, count = selected missions of the current location whose
  locations contain D, that are not side objectives and are shown in menus (prefab flag).
  When count ≥ total max = campaign `MaxMissionCount` (default 2, clamped 1…10,
  `campaign-setup.md`) + max over the session crew of the `ExtraMissionCount` stat (0
  without crew), unticked boxes are disabled. The label next to the start button shows
  `Missions` + colon + "n/total max", with n = the same count but also excluding missions
  that are in the current round's list.
- Selections are **not** cleared when another destination is chosen: missions selected
  for other destinations stay selected (and saved) but are only played when their
  destination is the selected one (§5.2).
- Network form (selected indices): when applied, missions that are not location missions
  of the current location and whose L1 is not the selected destination are deselected; if
  no connection is selected the check stops at the first such mission. (Multiplayer; the
  single-player UI selects directly.)
- Start with nothing ticked while some selectable mission (shown in menus, not side
  objective) in the list involves the current location → a yes/no prompt `nomissionprompt`
  before leaving.

### 5.2 The round's mission list (campaign)

At round start, after the level data is known and before the submarine is created,
**extras** are rebuilt (cleared first) in this order:

**A. Outpost level**: every available mission of the current location that is a location
mission of it (L0 = L1 = current) is **selected**.

**B. Any other level** (a connection):
1. Deselect the current location's selected location missions (L0 = L1 = current).
2. If a destination is selected and differs from the current location: every available
   mission of the **destination** that is selected automatically (prefab) and whose
   locations contain the current location is added to the extras (unless already in the
   extras or in the current location's selected list).
3. **Beacon side objective**: if the level data has a beacon station that is not active,
   and the round list (as it stands, see below) has no mission of type `Beacon`:
   candidates = side-objective prefabs of type `Beacon`; keep those whose allowed
   difficulty contains the level difficulty (none → warning, keep all); pick weighted
   (`random.md` §3.5) with `MTRandom(SH(level seed))`; create it with the selected
   connection's two locations in their stored order and add it to the extras. No
   candidates → nothing.
4. **Hunting grounds**: if the level data has hunting grounds: candidates = side-objective
   prefabs tagged `huntinggrounds`, ordered by numeric id; none → warning. Weights:
   max(commonness, 1); prefabs tagged `easy`: × lerp(0.2, 2.0, inv(80, T, d)); tagged
   `hard`: × lerp(0.5, 1.5, inv(T + 10, 80, d)), where d = level difficulty, T = the map
   generation parameter `HuntingGroundsDifficultyThreshold`, inv(a, b, v) = clamp((v − a) /
   (b − a), 0, 1) (a = b → 1 if v ≥ b else 0). Pick with `MTRandom(SH(level seed))` (the
   draw happens in any case); add it (connection locations as in 3) unless the round list
   already has a mission tagged `huntinggrounds`.
5. **Automatic missions of this level** (§4.6 "per level") for the selected connection.
   (The original also has a branch for location levels here that cannot be reached.)

**C. Any level type, end biome**: if the level's biome is the end biome: tag =
`endlevel_locationconnection_<i>` with i = index of the selected destination in the map's
end locations (connection level), or `endlevel_location_<i>` with i = index of the current
location (outpost level); index −1 → none. Candidates with the tag, ordered by numeric id;
pick weighted with `MTRandom(SH(level seed))`; if no mission of the round list has the
same type → create it (connection: the selected connection's locations; outpost:
[current, current]) and add it to the extras.

**D.** Finally every available mission of the current location that is selected
automatically (prefab) is **selected** (also connection missions towards other
destinations; they are filtered out below).

**The round list** (read whenever needed, also during the steps above) = the current
location's selected missions in selected order, keeping those that are location missions
(L0 = L1) when the level is an outpost level, or whose locations contain the selected
destination when the level is a connection level; followed by the extras in insertion
order. "The level" = the loaded level's data, else the session's level data.

The session copies this list when missions start (§6.2) and keeps that copy for the round;
it is the **session order** used for start, update (reverse), end and the UI.

### 5.3 Side objectives, summary

| Kind | Created | Stored in a list? |
|---|---|---|
| Beacon (type `Beacon`, side objective) | per round, §5.2 B3 | no (extra) |
| Hunting grounds (tag `huntinggrounds`) | per round, §5.2 B4 | no |
| End-level (tags `endlevel_…`) | per round, §5.2 C | no |
| Automatic per level | per round, §5.2 B5 | no |
| Automatic across the map | world step, §4.6 | yes |
| Side-objective prefabs unlocked by events | §4.2 | yes; selected automatically |

Extras that are not stored in a list disappear after the round whatever their result;
completion effects (money, reputation, level data changes such as an activated beacon or
cleared hunting grounds) still apply.

### 5.4 Mission mode

Mission mode exists only on a multiplayer server in the original (co-op "Mission" and
"PvP" presets; the server lobby chooses mission types or specific missions, the level seed
and difficulty). Its rules, for a later multiplayer phase:

- The game mode creates its missions once, with the session's start and end locations
  (dummy locations when there is no map) and the current main submarine.
- **Specific prefabs**: one mission per prefab, in the given order; a prefab whose class is
  not allowed in the mode (co-op vs PvP classes, §2.2) is an error.
- **By types**: pick one prefab among those whose type is listed: drop campaign-only;
  drop single-player-only (in multiplayer; in single player the multiplayer-only ones);
  no location-type check; keep those whose allowed difficulty contains the server's
  selected level difficulty; weighted pick by commonness with `MTRandom(SH(seed))`
  (`random.md` §6.2). Nothing → retry without the difficulty filter (fresh generator); still
  nothing → warning, no mission.
- **Level**: for the first mission (session ∪ mode missions) whose prefab has allowed
  location types but no connection types, the round is an **outpost level**: location
  types ordered by numeric id, kept if allowed in random levels and (listed, or `anyoutpost`
  is listed and the type has an outpost); one is picked with `MTRandom(SH(level seed))`
  (none → error, no round); dummy locations of that type are created (`random.md` §6.2);
  their faction is the mission's required location faction (a new faction record) if it
  exists, else the type's faction and secondary faction; then random level data with an
  outpost (`level-generation.md` §2.1 item 3). Otherwise normal random level data.
  Missions then adjust that level data (§6.1).
- Start messages: every mission with a start message and a non-empty description shows its
  box (no visibility rules) (§9.3).
- No campaign: no money, XP, reputation, completion actions or data rewards (§6.6);
  failure actions still run unless campaign-only.
- Rounds may end automatically when a mission ends (server, per class §7).

Single player has no mission mode in the original (decision D1, §15).

### 5.5 Random number summary

Dedicated generators (seeded, reproducible; `random.md` §6.2 lists the seed texts):

| Use | Generator | Draws |
|---|---|---|
| Unlock by tag from an event | the event action's generator | 1 weighted pick |
| Initial missions of a location type | the caller's stream (`campaign-map.md` §3.8), then unlock by tag on the unsynced stream | 1 + 1 |
| Automatic mission attempt | fresh `MTRandom(SH(level seed + passed levels))` per attempt | 1 chance, + 1 weighted pick, + 1 direction (connection, both ends suitable) |
| Automatic missions per level: list shuffles | one `MTRandom(SH(level seed + passed levels))` for the pass | count − 1 per faction list |
| Beacon / hunting grounds / end-level side objectives | `MTRandom(SH(level seed))` each | 1 each |
| Mission mode by type | `MTRandom(SH(seed))` (fresh again for the retry) | 1 (+ 1) |
| Mission mode location type | `MTRandom(SH(level seed))` | 1 |
| Salvage target tree (at creation) | `MTRandom(SH(salvage text))` | 1 per `ChooseRandom`, 1 per amount range |
| Mission characters (§6.3, at start) | `MTRandom(SH(level seed, or "0" + id))` | 1 per element |
| Encounter submarine / `SubmarineTypes` pick | `MTRandom(SH(level seed))` | 1 per candidate |
| Encounter crew amounts | `MTRandom(SH(level seed))` | 1 per `Characters` element |
| Encounter character-type variant | fresh `MTRandom(SH(level seed))` per pick | 1 per candidate child |
| Wreck / beacon by tags | `MTRandom(SH(level seed))` | 1 |

**Synced stream** draws happen during mission start, in session order, after level
generation (so they continue the stream left by generation and the earlier missions):
position queries (Appendix A: salvage targets, monster spawn positions, nest position,
encounter positions), salvage/cargo/scan cargo spawn waypoints and x offsets (§6.9), nest
edge picks and positions, scan ruin and waypoint picks, eliminate-targets sub pick, and
the character info and items of every mission human (§6.3.1). The synced draws of an
encounter's crew and items happen in its start and first update.

**Unsynced** (free, §13): connection choice for unlocks, the per-map automatic shuffles,
trigger-event probabilities, type change delays, monster amounts and sonar offsets,
effect picks, spawn-point fallbacks, terrorist rolls, projectile volleys, random seeds of
created characters, tag-based item prefab picks.

---

## 6. Round life cycle (shared parts)

### 6.1 Before the level is generated

- **Level data adjustment**: a mission may adjust the level data it will be played in.
  This happens when a location creates it (with the connection's or the location's level
  data), when it is loaded from a save (the location's own level data if L1 is the owning
  location, else the data of the connection to L1), and when random level data is created
  in mission mode (for every mission of the mode). Only beacon missions adjust anything
  (§7.4). Missions created for a round (extras) and automatic missions are **not**
  adjusted.
- **Generation flags** read from the round list by level generation:
  - any mission requires a cave → at least one cave; any requires a ruin → at least one
    ruin and ruins forced (`level-generation.md` §8.1, §14);
  - wrecks: wreck count := max(rolled count, (missions requiring a specific wreck) + (1 if
    any mission requires a wreck without a specific one)); a thalamus wreck is required if
    any mission requires one; the **forced wreck** is the first non-empty specific wreck
    over the missions ordered by prefab numeric id (salvage with wreck tags, §7.1), unless
    a console or level-data forced wreck exists; wrecks with mission tags never appear
    otherwise (later `level-submarines.md`);
  - beacon: any mission requiring a beacon station forces one; in the middle of the level
    if such a mission also has `spawnbeaconstationinmiddle`;
  - outposts: forced generation parameters (`outpost-generation.md` §3.2, mission-mode
    variant first), mission-selectable outposts (§4.1 there; multiplayer).
- **Encounter submarines** are loaded right after the main submarine is created and
  before level generation (§7.9).
- If any mission does not load submarines, no main submarine is created (PvP outpost
  combat only).

### 6.2 Start

After the level is generated, the main submarine placed, waypoints obstructed by
outposts/wrecks/beacons disabled and the entity spawner created: the session copies the
round list (§5.2), starts the game mode, then **starts each mission in session order**,
then the event manager starts its round, then start messages (§9.3); in single player then
outpost NPCs are spawned (unless any mission has `allowoutpostnpcs` = false), corpses
placed and the beacon station prepared (`round-flow.md`).

Starting one mission:
1. state := 0 (silently, no side effects); outpost dweller count := unknown; shown
   messages cleared; delayed trigger events cleared.
2. For every sub-category in `unhideentitysubcategories`: every map entity whose prefab has
   that sub-category is enabled (un-hidden).
3. Remember the level.
4. Trigger events for state 0 (§6.4) — with state 0 they are always queued as delayed.
5. Mission mode only: in an outpost level with a start outpost, if the prefab forces an
   outpost team, set the outpost's team; if that team is `Team1`, make the outpost's devices
   detachable, unlock its wires, make its devices interactable for the player team and
   allow selling its items (`outpost-generation.md`).
6. If the level has a start outpost, remember its first item tagged `reactor` (§6.5).
7. Class start (§7).

### 6.3 Characters from `Characters`

Used by salvage (§7.1) and abandoned outpost (§7.7) with a **target submarine** chosen by
the class (escort §7.8 and encounter §7.9 use their own rules).

1. Clear the mission's character list and the map character → initial items.
2. Generator G = `MTRandom(SH(text))`, text = the loaded level's seed, or `"0"` followed by
   the prefab identifier when no level is loaded (`random.md` §6.2: the identifier is only
   appended in the fallback).
3. For each child element in order:
   - `multiplayeronly` = true in single player → skip (no draw).
   - default count = `count` if present and ≥ 0, else `amount` (1); min = min(`min`
     (default count), 255); max = min(max(min, `max` (default count)), 255);
     n = G.Next(min, max + 1) (one draw, also when min = max).
   - Element with both `identifier` and `from` → **human**: prefab = NPC set `from`, entry
     `identifier` (an element with `name` → error, nothing); not found → error, skip;
     n × load human.
   - Otherwise → **monster**: species = `character`, else `identifier`; unknown → error,
     skip; n × load monster.

**Load human**:
1. Spawn point = the event spawn-point search (`events.md`, `SpawnAction` static search)
   with location kind from the target submarine's type (outpost or outpost module →
   outpost, wreck → wreck, ruin → ruin, beacon station → beacon, player → main sub, other
   → any), spawn type `spawnpointtype` (default `Human`), module flags `moduleflags`
   (default: the human prefab's), spawn point tags `spawnpointtags` (default: the
   prefab's), `asfaraspossible` (false), no "require tag". None → a random hull of the
   target submarine (unsynced).
2. Team = `teamid` (default `None`); original team = the start outpost's team if the
   level has a start outpost, else team.
3. Create the human (§6.3.1) with the original team at the spawn point. If team ≠ original
   team: record the original team and switch to team immediately (so outpost-friendly
   NPCs can still act inside a friendly outpost).
4. `color` present → unique name colour (default red).
5. Target submarine is an outpost → register the character as an outpost NPC.
6. Spawn point is a waypoint → give the character that waypoint's ID card tags.
7. Common init (below).

**Load monster**: spawn point = the same search with spawn type `Enemy` and the element's
module flags / tags (no prefab defaults); none → random hull (unsynced). Create the species
there with a random 8-character seed (unsynced, `random.md` §3.4), no network event; add to
the list; record its inventory items (recursive); an enemy AI gets the target submarine as
"unattackable"; common init.

**Common init**: `ignorebyai` true → the character is ignored by enemy AI (ability flag);
`playdeadprobability` ≥ 0 → the AI evaluates playing dead with it; `huskprobability` > 0
and an unsynced `Value()` ≤ it → turn into a husk; otherwise `corpse` true → kill it (cause
unknown, not logged).

Attributes such as `requirespawnpointtag` in vanilla data are not read by missions.

#### 6.3.1 Creating a mission human

Shared by §6.3, escort and encounter: character info from the human prefab (synced
stream) with the team; position = the given spawn entity, else a random human spawn
waypoint for the character's job in the submarine, else any human spawn waypoint in it
(unsynced); create the character there (random 8-char seed, unsynced), remember its human
prefab, initialise it from the prefab (AI behaviour, stay position), give the prefab's
items (synced stream; `character-info.md` / `events.md` human prefab rules); add to the
mission's list; record its inventory items recursively.

### 6.4 Update, state changes, trigger events

Every simulation update of a running round the session updates its missions from **last
to first**. One mission:
1. If the outpost dweller count is unknown and a start outpost exists: count := number of
   living human characters of team `FriendlyNPC` (anywhere).
2. Delayed trigger events, from last to first: delay −= dt; ≤ 0 → trigger now and remove.
3. Class update (§7).

**Setting the state** to a different value: previous := state; state := value; trigger
events for the new state; client: show the progress bar if the prefab has one (unless
completed or failed, one per mission); show the start message if it has just become due
(§9.3); show the in-round message for the state (§9.3); notify listeners; class hook.
Setting the same value does nothing. Event actions may set or add to the state
(`MissionStateAction`, `events.md`).

**Trigger events for state s**: each `TriggerEvent` with state s, in order: campaign-only and
no campaign → skip; delay > 0 **or s = 0** → queue it as delayed (unless that entry is
already queued); else trigger now.

**Trigger now**: campaign-only and no campaign → nothing; one unsynced `Range(0, 1)` >
probability → nothing (the draw happens even at probability 1); multiplayer client →
nothing; find the event prefab by identifier or tag (`events.md`, preferring the mission's
package); none → error; create an instance with the event manager's seed, mark this
mission as the triggering mission and activate it (`events.md`).

### 6.5 Result conditions

Values of `failurecondition` / `wincondition`:

| Value | True when |
|---|---|
| `CrewEliminated` | every given character is dead or captured |
| `AnyoneFromCrewSurvived` | some given character is not dead or captured |
| `Never` | never |
| `Always` | never here; classes treat it at round end (§7.9) |
| `SubmarineIncapacitated` | the reference submarine is incapacitated (below) |
| `SubmarineNotIncapacitated` | it is not |
| `OutpostDestroyed` | the start outpost is destroyed (below) |

Combat missions (multiplayer) read `wincondition` with values of their own (`LastManStanding`,
`KillCount`, `ControlSubmarine`), not these.

**Dead or captured**: no character, removed, not in any submarine, handcuffed (hands
locked) inside the main submarine, or incapacitated.

**Submarine incapacitated** (uses the **mission's own** character list, not the given one):
- no submarine → yes;
- if the level has generation parameters: the submarine is at damage (crush) depth → yes;
  its world y < sea floor depth / 2 → yes; its y < min(main sub y, 0) − 100 000 (1000 m)
  → yes;
- alive = mission characters not dead or captured; none → yes;
- any alive character is inside a submarine of another team ("not in its own team's sub",
  i.e. boarding) → no;
- over the submarine's hulls including connected subs, skipping wet rooms: W = water
  volume, V = volume; ratio = alive / max(mission character count, 1); yes iff W > V ×
  flood threshold (0.5) and ratio < crew threshold (0.2).

**Outpost destroyed**: no start outpost → error (once), no. Remembered reactor with
condition ≤ 0 → yes, reason `ReactorDestroyed`. Initial dweller count known and > 0 and
current dwellers / initial < NPC threshold (0.1) → yes, `TooManyNPCsKilled`. Outpost
hulls incl. connected, non-wet: water > volume × flooded threshold (0.8) → yes,
`TooFlooded`. Else no.

### 6.6 End of a mission

At round end (and on save and quit, with transition "none") the session ends its missions
in session order (`round-flow.md` places this in the round end). For each mission
(authority = single player or server):

1. Authority: completed := not force failure **and** the class completion test (§7, given
   the transition type) **and** (no completion check, or the check succeeds).
2. If completed: if the prefab has a location type change → apply it (below); then the
   **completion step** (errors inside are logged, the round continues).
3. Times attempted +1.
4. Class end (§7; may set failed and clean up).
5. Force failure → failed := true.
6. Failed → **failure step**.
7. Clear the unique name colours of the mission's characters that still exist.

After all missions: if any completed, each session crew member's talents react to "any
mission completed"; if all completed (and there was at least one), to "all missions
completed".

**Location type change on completion** (campaign, authority): the first of L0, L1 whose
type identifier equals the change's `from`; none → nothing; that location blocks type
changes → nothing; if the change's required duration minimum > 0 → pending change with
delay = unsynced integer `Range(min, max)` (**max exclusive**, as in `campaign-map.md`
§9.4: vanilla `2,3` always gives 2) and this prefab as parent; else change the type now
(`campaign-map.md` §3.6 with stores and initial missions) and set its type change cooldown
to the change's cooldown.

**Completion step**:
1. Multi-level continuation (§3.9) → stop.
2. Not a campaign → stop (quirk: in mission mode completion actions and data rewards never
   run, whatever their campaign-only flag).
3. **Experience**: xp = base reward (main sub) × prefab XP multiplier × campaign
   `ExperienceRewardMultiplier` × (the level's biome `ExperienceFromMissionRewards`, 1
   without a level) × difficulty factor (§3.3) + `additionalexperiencegain` (float
   arithmetic). Crew multiplier m = 1 + Σ over the session crew of the
   `MissionExperienceGainMultiplier` stat. Amount A = truncate(xp × m). Each crew member
   then gets truncate(A × individual), where individual starts at 1 and is modified by
   every **other** crew member's talents reacting to "ally gains mission experience", then
   by the member's own talents reacting to "gains mission experience" (`character-info.md`
   §14, §16.3).
4. Final reward (§3.3).
5. Authority: final > 0 → campaign bank + final. Every session crew member's "missions
   completed since death" +1. Reputation rewards in order: amount' = amount if amount ≤ 0,
   else amount × talent multiplier (starts at 1; each crew member's talents reacting to
   "crew gains mission reputation"). Identifier `location` → the **origin's** faction
   reputation (if any) gains amount' (Appendix B), and the opposing amount goes to that
   faction's opposing faction; otherwise the campaign faction with that identifier (none →
   skip) gains amount' and its opposing faction the opposing amount. Opposing amount ≈ 0
   or no opposing faction → nothing; it is applied raw (no talent multiplier; the normal
   gain/loss multipliers of Appendix B apply).
6. Completion actions (unless the `ActionsOnComplete` campaign-only flag is set and there is
   no campaign — always a campaign here).
7. Data rewards: each `Metadata` operation on the campaign metadata (`events.md`
   `SetDataAction` operations), in order.

**Failure step**:
1. Multi-level continuation (§3.9) → stop.
2. Failure actions unless the campaign-only flag is set and there is no campaign.

**Running actions**: one budget of 100 iterations shared by the whole list; for each action
in order: reset it, set its parent mission; while the budget lasts and the action is not
finished: update it with dt = 1 s, budget −1.

### 6.7 After the round

- The session's mission list is cleared at round end. Completed, failed (without retry)
  and force-failed missions vanish from their location's list when it is next read (§3.7);
  extras simply disappear.
- A mission neither completed nor failed stays available, still selected, and is played
  again as the **same instance** next time (class state is rebuilt at start; times
  attempted counts up; the start message does not repeat within the session, §3.1).
- Single player: right after the round ends, the world progresses with the round's
  location and missions (§3.6, `campaign-map.md` §10.3–§10.4).

### 6.8 Effects of active missions on other systems

"Active" = in the session's round list.

| Prefab flag | Effect | Owner |
|---|---|---|
| `allowoutpostnpcs` false (any) | outpost NPCs are not spawned | `outpost-generation.md` |
| `forcedestructibleoutposts` (any) | outposts are destructible regardless of the server setting | `wall-damage.md` §2 |
| `forceallowstealing` (any) | taking outpost items is not stealing | AI / items |
| `forceoutpostgenerationparameters(…inmissionmode)` | outpost generation parameters | `outpost-generation.md` |
| `forceoutpostfactioninmissionmode` | the outpost's faction in mission mode | `outpost-generation.md` |
| `forcerespawninsideoutpost`, `forceteam1/2spawninsidesub` | spawn positions (respawns win) | `round-flow.md` / multiplayer |
| `forcerespawnmode` | server respawn mode | multiplayer |
| `giveidcardtagstoeveryoneinmissionmode` | extra ID card tags for spawned characters in mission mode | character spawning |
| `disallowleavinglocation`, `disallowsaving` | §3.5 | |
| `blocklocationtypechanges` | §3.5 (available missions, not only active ones) | `campaign-map.md` |
| `OverrideMusic` | music type by state | `world-audio.md` §14 |
| `showsonarlabels`, `sonaricon`, sonar labels | sonar markers | `sonar-level-content.md` §8.5 |
| `displaytargethudicons` | HUD icons on targets | `character-hud.md` §11.3 |
| class flags (§3.5) | undocking, respawning, bot exploring | |

Missions also receive two notifications: **character attacked** (every attack on any
character by another character) and **structure damaged** (every wall health change with
the attacker); only encounters use them (§7.9).

### 6.9 Shared helpers

- **Item prefab from an element**: `name` → error, then lookup by name; else `identifier`
  → lookup (missing → error); else `tag` → an unsynced random pick among item prefabs with
  that tag (no sorting; none → error).
- **Cargo spawn position** (target submarine, default the main sub): a random cargo spawn
  waypoint of that submarine on the **synced** stream; none → error, no position; the
  waypoint not in a hull → error, no position. Position (submarine-local) = (waypoint
  x + synced `Range(−20, 20)`, hull bottom + item prefab height / 2); the item's submarine
  = the hull's submarine.
- **Submarine by tags and difficulty** (wrecks §7.1, beacons §7.4): generator
  `MTRandom(SH(level seed))`; candidates = saved submarines (saved-submarine list order)
  of the wanted kind that have extra info and (no tags given, or share a tag with its
  mission tags); matching = those with min level difficulty ≤ level difficulty ≤ max;
  none → (error if tagged candidates existed) none; else matching[G.Next(count)].

---

## 7. Mission classes

Each class: configuration (extra attributes and children), start, update (state machine),
completion test, end, sonar labels, display flags (client: "display as completed / failed"
drives the round-summary and tab-menu overlays mid-round). "Authority" = single player or
server; multiplayer clients receive spawned entities instead (§11).

### 7.1 Salvage

**Configuration**: `requireddeliveryamount` (0.98, fraction of targets); `wrecktags`
(list); `pickedupmessage`, `partiallyretrievedmessage`, `allretrievedmessage` (text tag,
else raw; variables §2.5 replaced; absent → none). **Targets** are read from `Target` and
`ChooseRandom` children (recursively, below); if there are none, the mission element
itself is the single target.

Generator G (deterministic per connection) = `MTRandom(SH(text))` with the text of
`random.md` §6.2 (salvage row: first location's level seed, else its name identifier
followed by the second location's level seed).

**Loading a target element E with parent P** (document order, depth first):
- `ChooseRandom`: if it contains `StatusEffect` children it is not a target (ignored here);
  else E := one of its children picked with G (1 draw).
- amount = `amount` (1); `minamount`, `maxamount` default to it; if min < max →
  G.Next(min, max + 1) (1 draw).
- amount times: create a target from E with parent P, append it, then load E's `Target` /
  `ChooseRandom` children with the new target as parent.

**Target attributes** (defaults in brackets; "P's" = inherited from the parent target):

| Attribute | Default | Meaning |
|---|---|---|
| `itemidentifier` | — | item prefab; else `itemtag` → an unsynced random prefab with that tag; legacy `itemname` → error, lookup by name |
| `existingitemtag` | empty | use an existing item with this tag (start) |
| `containertag` | empty | put the item into a container with this tag |
| `spawntype` | P's, else `Cave, Ruin` | level position type flags (`MainPath`, `SidePath`, `Cave`, `Ruin`, `Wreck`, `BeaconStation`, `Abyss`, `AbyssCave`, `Outpost`, `None`) |
| `requireretrieval` | P's, else `RetrievedToSub` | `None`, `Interact`, `PickedUp`, `RetrievedToSub` |
| `allowcontinuebeforeretrieved` | true with a parent, else false | later targets proceed before this one is retrieved |
| `hidelabelafterretrieved`, `hidelabelwhenfound`, `hidelabelwhennotfound`, `pointtosub` | P's, else false | sonar label rules |
| `requireinsideoriginalcontainer` | false | completion needs the item back in its original container |
| `removeitem` | true | remove the item at round end |
| `sonarlabel` | none | `MissionSonarLabel.<v>`, else tag v, else raw v |
| children `StatusEffect` | — | one effect list each |
| child `ChooseRandom` with `StatusEffect` children | — | one effect list with all of them |

No item prefab and no existing-item tag → error.

**Retrieval states** (ordered): None 0 < Interact 1 < PickedUp 2 < RetrievedToSub 3.
**Target retrieved** = placing inside its parent failed, or required `None`, or required
Interact/PickedUp and state ≥ required, or required RetrievedToSub and state = RetrievedToSub.

**Start**:
1. Authority: find the first loaded submarine valid (below) for the **first** target's
   spawn type; if found, spawn `Characters` into it (§6.3).
2. For each target in order: state := None, no item. Authority:
   - min distance from subs = 0 if the spawn type is exactly `Ruin`, `Cave`, `Wreck` or
     `Outpost`, else 0.3 × level width (combined flags such as the default `Cave, Ruin`
     use 0.3 × width);
   - position = (0, 0) for spawn type `None`, else the item position query (Appendix A.2)
     with spread 100, that min distance, wall offset 30;
   - existing-item tag: candidates = items with the tag that are not a target of another
     salvage mission of the session; choose by spawn type: `Cave`, `MainPath`, `SidePath`,
     `AbyssCave` → the first within squared distance < 1000 of the position; `Abyss` → the
     first in the abyss; `Ruin`, `Wreck`, `Outpost`, `BeaconStation` → the first inside a
     valid submarine whose world bounding rectangle contains it; anything else (incl. `None`
     and combined flags) → the first candidate;
   - still no item: no prefab and no container tag → error, the target stays without an
     item; else create the prefab at the position (no submarine); client: orange outline
     highlight; if it is outside every hull and has a body, the body becomes kinematic (so
     it does not fall);
   - required `Interact` → interacting with the item marks the target "interacted";
   - for each non-empty status effect list: pick an index with an unsynced `Int(count)` and
     apply that effect to the item (its own effect type, dt 1, at the item);
   - mark the item as a salvage mission item;
   - container tag set and the item not in an inventory: valid containers = items with the
     tag, interactable by the player team, in a submarine valid for the spawn type, whose
     container accepts the item; pick one (unsynced) and put the item in.
3. Authority, then: for each target with a parent: item missing → error; parent item
   missing → error; else the item is never cleaned up; if the parent's item has a
   container: try to put the item in; failure → error and "placing failed"; the original
   container := the parent's item.

**Valid submarine for a spawn type**: without a submarine: false for `Ruin`, `Wreck`,
`BeaconStation`, `Outpost`, else true. With one: `Ruin` → it is a ruin; `Wreck` → it is a
wreck and (no wreck tags, or it has one of them in its mission tags); `BeaconStation` →
beacon; `Outpost` → outpost; anything else → false.

**Update**:
1. Every peer: for each target with an item that is in an inventory and has a body → body
   dynamic.
2. Authority: walk targets i = 0, 1, …: stop if i > 0 and target i−1 does not allow
   continuing and is not retrieved. A target without an item ends the **whole update**
   (nothing below runs this frame).
   - sub = the submarine of the item's hull, else of its root inventory owner; in player
     sub = sub is of type `Player` and team `Team1`.
   - state None: interacted → try Interact; the root container's (or item's) parent
     inventory belongs to a `Team1` character → try PickedUp (client: picked-up message);
     in player sub → try RetrievedToSub.
   - state PickedUp or RetrievedToSub: if the root inventory owner is a `Team1` character
     whose submarine is a `Player` submarine of `Team1` → in player sub. In player sub →
     try RetrievedToSub; else state := **PickedUp** (it can fall back from RetrievedToSub).
   - state Interact: no transitions (quirk: an interacted target never advances further).
   - try s: nothing if s ≤ state; else set it; if the target became retrieved → mission
     state := max(i + 1, mission state) and remember "some target retrieved".
3. Client: some target retrieved this frame → the all-retrieved message if the completion
   test (below, transition none) passes now, else the partial message.
4. All targets retrieved → mission state := target count + 1.

Each of the three messages is shown at most once per instance (then cleared), as an
in-game message box without header.

**Completion**: a target counts if state ≥ required and (if it requires its original
container) the item's parent inventory is the original container's own inventory. If the
required delivery amount < 1: counted / total ≥ amount; else all count.

**End**: failed := not completed and any target's state ≥ PickedUp. Removed targets = those
with `removeitem`, plus all targets if not completed and the prefab allows retry, plus
targets whose item sits directly in the item of a target with `removeitem`. For each: remove
its item (if present and not removed) and reset the target.

**Sonar labels**, for targets in order: skip if retrieved and hidden after retrieval; skip
if state None and hidden when not found; skip if state ≠ None and hidden when found. If
the item exists: if `pointtosub`, the item is in a submarine and the state is None → a label
at that submarine's position when the controlled character is not in it, then next target;
skip if the item sits in another target's item that has its own label; else a label (the
target's, else the prefab's) at the root inventory owner's position, else the item's. After
each target: stop if it does not allow continuing and is not retrieved.

**HUD icon targets** (client): items of targets not retrieved and not carried by the local
player. **Display**: never completed or failed mid-round.

**Specific wreck**: with wreck tags, the wreck to force = submarine-by-tags pick among
wrecks (§6.9) for the level data; none → error. "Requires a specific wreck" = has wreck
tags (§6.1).

### 7.2 Monster

**Configuration**:
- `monsterfile` (species) + `monstercount` (1, ≤ 255): if the species exists, a first wave
  with that species × count (force-spawn 0, delay 0); unknown → error.
- `Monster` children directly under the mission: one more wave (force-spawn 0, delay 0).
- `MonsterWave` children: one wave each, `ForceSpawnAfter` (10 s), `DelayAfterPreviousWave`
  (1 s), with `Monster` children.
- A `Monster` entry: `character` (species; unknown → error), count as §6.3 (`count`, else
  `amount`; `min`, `max`, ≤ 255), `multiplayeronly` (skipped in single player).
- `failIfMonstersNotKilled` (false), `startDelay` (0 s), `maxsonarmarkerdistance`
  (10000), `minDistFromSubs` (optional), `spawntype` (position type flags; missing or
  unparsable → `MainPath, SidePath`), `separateSpawnPositionForEachMonster` (false).
- Description `[monster]` := `character.<translation override species>`, else
  `character.<species>` of the first entry of the first wave (from that species' character
  params).

**Start** (all peers): spawn positions cleared, wave index 0, wave timers reset; leftover
monster or sonar lists → warning, cleared. Authority, for every wave and entry in order:
amount = unsynced `Range(min, max + 1)`; for each monster: if spawning separately or no
position yet → add a spawn position (below); create the species at the **last** spawn
position (random seed, no network event); add to the wave and to the monster list. Then
initialise all monsters:
- each monster is disabled; in outpost levels it stays enabled regardless of distance to
  players; if its AI parameters enforce aggressive behaviour for missions (default true):
  flee threshold := 0 and every target rule except tag `engine` in state Avoid, Escape,
  Flee or PassiveAggressive becomes Attack (per character, not the species);
- one swarm of all monsters (`ai-enemy.md`);
- per monster: sonar marker := its position + unsynced `Vector(maxsonarmarkerdistance)`;
  if a start delay is set → held disabled ("disabled by event"); flagged "spawned by a
  mission".

**Spawn position**: min distance from subs = `minDistFromSubs`, else 0.3 × level width;
synced position query (Appendix A.1) with the spawn type, that distance and a filter
rejecting positions closer than 10000 to any spawn position of another monster mission of
the session that already has positions (warnings suppressed); failure → the same query
without the filter. The result position is used even if the query failed (its fallback
position).

**Update**:
1. Start delay: while the timer < delay: (multiplayer: only while some client is in game)
   timer += dt; on reaching it with waves present → enable the first wave; return.
2. (server, non-`Never` failure condition: outpost-destroyed style checks with the start
   outpost or main sub and the session crew; end timer.)
3. State 0:
   - sonar markers (every peer): for each monster i that is not removed, dead or held
     disabled: d = marker − monster position; m = `maxsonarmarkerdistance`; with a
     reference submarine (the controlled character's, else the main sub) at R:
     s = |R − marker| / m, m := min(s² × m, m), then m := min(|R − monster|, m); if
     |d| > m → marker := monster + normalise(d) × m (the marker drifts towards the monster
     as the crew approaches). Then the shown positions = markers of those monsters in
     order, skipping a marker within 1000 of an already shown one;
   - authority: all killed = every monster not held disabled is eliminated (null, removed,
     dead, or its enemy AI is fleeing). All killed and the wave index is the last → state
     := 1. If more waves: next wave's forced timer += dt if it has a force-spawn time; if all
     killed, its after-previous timer += dt; when (forced time > 0 and forced timer > it)
     or (all killed and after-previous timer > its delay) → index := next, **enable** it.
   - enabling a wave: monsters are released (no longer held) one after another, spaced
     min(0.5, 2 / count) s apart.
4. State 1: (server, mission mode, outpost level, no failure → end timer.)
5. (server, not campaign: end timer > 5 s → end the round.)

Note: without a start delay nothing holds later waves back; they are disabled only until
the normal distance-based enabling picks them up, so all waves are effectively present at
once and the wave index only matters for completion (UNVERIFIED in game, §14).

**Completion**: state > 0. **End**: monsters not inside a player submarine are excluded from
creature saving; lists cleared; completed and the prefab is tagged `huntinggrounds` → the
level data loses its hunting grounds; not completed and `failIfMonstersNotKilled` → failed.
Wave index 0.

**Sonar**: state 0 → the shown positions with the prefab's label. **Display completed**:
state > 0. Disallows bots exploring outside an outpost while state < 1.

### 7.3 Cargo

**Configuration**: `Items` child; each child element = one crate kind with `identifier` /
`tag` (§6.9), `reward` (0, per crate), `maxcount` (10), nested `Item` children with
`amount` (1) for contents. `requireddeliveryamount` (0.98, min with 1).

**Planning the cargo** (for a submarine; needs `Items`, else reward := prefab reward):
- max = Σ `maxcount` over the crate kinds.
- **Pending submarine switch** to another submarine (campaign): max := min(max, the
  pending sub's cargo capacity); for every cargo mission in the start location's selected
  list **before this one** on the same route (same L1; or either has fewer than two
  locations), max −= its planned count. Then repeat max times: for each kind in order, skip
  if at its max; add copies (no container) until the total reaches max or the kind's max.
  max := max(0, max).
- **Otherwise**: containers = the submarine's cargo containers (items in it or connected
  subs of the same type, tagged `cargocontainer`, not `disallowcargo`, interactable, not
  hidden, with a container; free slots = empty slots), sorted by capacity descending
  (unstable sort, §12); every earlier selected cargo mission on the same route takes one
  free slot per planned crate in its container. Then for each container in order, for
  each kind: skip if at its max; while the container has free slots and probably accepts
  the kind's prefab (`inventory.md`): free slots −1, plan (kind, container), stop at the
  kind's max.
  Quirk: the plan is made again when the mission starts, after the earlier missions have put
  their crates on the shelves; those crates then count twice (occupied slots and planned
  crates), so a later cargo mission can start with fewer crates than the map promised (derived
  2026-12-22 from the reference).
- Nothing planned → one crate of the first kind, no container.
- Reward = Σ crate `reward` over the plan. If all crates have the same reward: per-crate
  reward = total / count (integer), times the campaign reward multiplier rounded; else
  none. The description's `[reward]` is refreshed.
- The cargo missions of the selected list seen during planning are remembered.

**Base reward**: if the session's start location is not L0 → the last computed value.
Otherwise re-plan when a pending submarine switch differs from the one planned for, or the
submarine differs, or the selected cargo missions differ from the remembered ones (count or
order).

**Start** (authority): sub := main sub; plan; for each planned crate: spawn it with its
container as parent:
- prefab (§6.9); cargo spawn position in the main sub (§6.9); none → skip (and its
  contents);
- create it in that submarine, flagged as spawned in a non-player submarine and not
  stealable; tags `cargomission`, the **mission** prefab's identifier and each of the
  mission prefab's tags; find its hull;
- parent has a container → put it in;
- contents: each child × `amount`, recursively with the crate as parent.
Required amount ≤ 0 → 1.

**Completion**: the main sub exists and is **at the end exit** (`round-flow.md`) and
delivered / total ≥ required (float). Delivered = not removed, condition > 0, and its
submarine (or its root container's) is the main sub or connected to it.

**End**: remove every spawned item; failed := not completed. **Display**: never.
**Reward text** (§9): with a per-crate reward `missionrewardcargopercrate`
(`[rewardpercrate]` = `currencyformat` of it, `[itemcount]` = planned crates,
`[maxitemcount]` = max, `[totalreward]` = orange `currencyformat` of the reward); else
`missionrewardcargo` (`[totalreward]`, `[itemcount]`, `[maxitemcount]`).

### 7.4 Beacon

**Configuration**: `beacontags` (list); monster sets: `Monster` children directly under the
mission form the first set (its commonness = the first such element's `commonness`, 100);
each `Monsters` child is a set (`commonness` 100) of its `Monster` children. Entries as
§6.3 counts (no `multiplayeronly`); duplicates within a set collapse.

**Level data adjustment**: has beacon := true, active := false; with beacon tags: the
submarine-by-tags pick among beacon stations (§6.9) becomes the forced beacon; none →
error.

**Update** (authority): once, when the beacon becomes **active** (the level's beacon sonar
is powered and in active mode, and with transducers every beacon transducer is powered and
connected — later `level-submarines.md`):
1. On the beacon station and its connected subs (except player subs): reactors (unless
   traitors are enabled, multiplayer), power transfer devices, power containers and sonars
   become invulnerable.
2. state := 1.
3. Spawn position: the beacon's position raised by 1.5 × its docked height; or, if any, the
   main/side path position of interest closest to the beacon that is neither inside an extra
   wall nor inside a submarine.
4. A set is picked weighted (unsynced); for each entry: amount = unsynced
   `Range(min, max + 1)`; each monster is queued for spawning after an unsynced
   `Range(0, amount)` seconds (float), skipped if the round has ended by then.

**Completion**: the beacon is active at round end. **End**: completed → the level data's
beacon becomes active. **Sonar**: state 0 and a beacon exists → a label (the prefab's, else
`beaconstationsonarlabel`) at the beacon. **Display completed**: state > 0.

### 7.5 Nest

**Configuration**: `Items` child (children with `identifier` and optional
`StatusEffectOnApproach`); `itemspawnradius` (800), `approachitemsradius` (2 × item
radius), `monsterspawnradius` (2 × approach radius), `nestobjectradius` (2 × item radius),
`nestobjectamount` (10), `requiredelivery` (false), `spawntype` (default `Cave, Ruin`);
`Monster` children (§6.3 counts, `multiplayeronly`).

**Start**: leftover items → warning, cleared. Authority:
1. min distance = 0 if the spawn type is exactly `Ruin`, `Cave` or `Wreck`, else 0.3 ×
   level width; nest position = item position query (Appendix A.2, spread 100, wall offset
   30).
2. Spawn type exactly `Cave`: the cave whose area centre is closest → selected cave; it
   shows this mission on the sonar; nest objects are placed in it (`level-objects.md`: nest
   position, nest object radius and amount). Candidate edges: edges of the cells near the
   nest (search depth 3) that border a cave and are solid, whose centre + normal × 100 is
   not inside an extra wall; keep those whose segment is within the item radius of the
   nest (distinct). None → the closest such edge (by centre, ignoring the extra-wall test),
   and item radius := max(radius, 1.5 × its distance).
3. For each item element: unknown identifier → error, skip. Position = nest; rotation 0.
   With edges: up to 10 tries: edge = synced pick, point = lerp along it by synced
   `Range(0.1, 0.9)`, normal = the edge's normal towards its first solid cell (else up),
   point += normal × 10, rotation = angle(normal) − 90°; stop when every existing item's
   squared distance to the point exceeds 30 (quirk: squared distance against 30). Create the
   item (no submarine), kinematic body at that rotation, find hull, tags `nestmission` and
   the mission prefab's identifier; remember its approach effect.

**Update**: clients only make carried items dynamic. Authority, state 0:
- items in an inventory → dynamic body; an item with a pending approach effect: if any
  player-controlled character (single player: the controlled character) is within the
  approach radius of the nest → apply the effect once (to the item) and drop it;
- monsters pending and a player-controlled character within the monster radius → spawn
  every entry once: amount = unsynced `Range(min, max + 1)`, each at nest + unsynced
  `Vector(100)` re-tried up to 10 times while inside a wall (then the nest itself), with a
  network event; warn if the nest is inside a wall; no more monsters afterwards;
- all items destroyed or retrieved (below) → state 1.
State 1: the main sub at either exit → state 2.

**Destroyed or retrieved**: with delivery required: every item is in a `Player`
submarine (hull's, or root owner's). Otherwise every item is removed, or broken, or carried
by a player-controlled character, or farther than max(2 × item radius, 3000) from the nest,
or in a `Player` submarine.

**Completion**: that test at round end. **End**: delivery required → remove the items;
clear; failed := not completed and state > 0. Client: from state > 0 the cave no longer
shows this mission. **Sonar**: state 0 → the nest position. **Display completed**: state > 0
and no delivery required.

### 7.6 Mineral

**Configuration**: `PositionType` (default `Cave`; only `Cave`, `SidePath`, `MainPath`,
`AbyssCave` accepted, else `Cave`); `ResourceHandoverAmount` (0, clamped 0…1);
`CompleteOnCollection` (false); `Items` child with `Item` children (`identifier`; each
element counts 1, so n elements with one identifier require n of it; order = first
appearance).

**Texts**: name, description, success, failure and neutral messages and sonar labels get
`[resourcename<i>]` (item prefab name, empty if unknown), `[resourcequantity<i>]` (count)
for i = 1, 2, … in resource order, and `[handoverpercentage]` = `percentageformat` with
`[value]` = round(amount × 100); values are orange except in the name and sonar labels.

**Start**: leftovers → warnings, cleared; caves cleared. Authority, for each resource
(identifier, n): unknown prefab → error, skip; place n mission resources
(`level-resources.md` §10) of the position type, restricted to the mission's caves found so
far; fewer than n → error; none → skip; remember them; every level cave (in order) whose
area contains one of them shows this mission on the sonar and joins the mission's caves.
Then cluster positions = per resource, the mean world position of its live items. Then the
**relevant resources** per identifier = every item of that prefab that is not in a
submarine, not in an inventory, and has no holdable or is attachable and attached (a
snapshot that includes the level's own minerals).

**Collected** item: exists and not removed, and its root inventory owner (the item itself
when not in an inventory) is in a `Player` submarine, or the owner is a character whose info
belongs to the crew. **Enough** = for every resource, collected relevant items ≥ n.

**Update** (authority): state 0 and enough → 1; state 1 and the main sub at either exit → 2.

**Completion**: `CompleteOnCollection` and state > 0 → yes; else enough at round end.
**End**: failed := not completed and state > 0. Completed (authority): for each resource in
order, k = round-half-even(amount × collected count); remove the first k collected relevant
items (relevant-list order) — handed over to the outpost. Then remove every mission-spawned
item that is not collected; clear everything. Client: from state > 0 the caves no longer show
the mission.

**Sonar**: one label per cluster whose resource still has an uncollected spawned item.
**Display**: never.

### 7.7 Abandoned outpost

Vanilla variants (by `type`): destroy (target item `reactor`), rescue (hostages),
assassinate (kill targets), monsters, jailbreak.

**Configuration**: `allowOrderingRescuees` (true), `hostageskilledmessage` (text tag, else
raw), `targetitem` (item tag), `submarineType` (default `Outpost`), `Items` child,
`Characters` child with extra attributes `requirekill`, `requirerescue`.

**Start**:
1. failed := false; end timer 0; kill set, rescue set and items cleared.
2. Target submarine = the first loaded submarine of the configured type, else the main sub.
3. Items (all peers): every item not in a `Player` submarine with the target tag (none →
   error). Authority: each `Items` child: prefab (unknown → error, skip); spawn point =
   the event spawn search for the outpost with spawn types Human or Enemy, the element's
   module flags and tags, `asfaraspossible`; none → random hull of the target sub
   (unsynced); position = the point; if it is a waypoint in a hull wider than 100: x =
   clamp(waypoint x + unsynced integer `Range(−200, 201)`, hull left + 50, hull right − 50),
   y = hull bottom + 16. Create the item there (no submarine).
4. Authority: characters (§6.3) in the target sub, with:
   - common init plus: `requirekill` → kill set, and a human AI gets a fight-intruders
     objective;
   - humans: `requirerescue` → rescue set, the AI cannot mark the player team hostile,
     (client) added to the crew list if ordering is allowed; otherwise, if the mission was
     attempted before, a human AI gets the order `fightintruders` (highest manual priority,
     from itself, silent);
   - then team := `teamid` (default `FriendlyNPC` for rescue targets, else `None`); if it
     differs, record the original team and switch (not immediately).
5. Remember whether the main sub is docked to the start outpost.

**Update**:
1. If state ≠ 5: any rescue target removed or dead → state := 5 (hostages killed), return.
   If state = 5: end timer += dt; > 5 s → (server, mission mode) end the round.
2. State 0: every target item removed or broken (condition ≤ 0), every kill target
   removed, dead or handcuffed inside the main sub, and every rescue target inside a
   `Player` submarine → state 1.
3. State 1 (server, mission mode only): main sub not at the start exit, or it was docked
   and is no longer docked to the start outpost → end the round, state 2.

**Completion** ("objectives completed"): state > 0 and ≠ 5. **End**: failed := not completed
and any rescue target removed or dead. Blocks location type changes only until the
objectives are completed. No respawning. Undocking (mission mode) only after state > 0.

**Sonar**: state 0 → with target items: live items, living kill targets and present rescue
targets; without: kill and rescue targets that are not removed. Client: entering state 5
shows the hostages-killed message (if set). **Display completed**: not failed-display,
state > 0 and no rescue targets; **failed**: state 5.

### 7.8 Escort

**Configuration**: `baseescortedcharacters` (1), `scalingescortedcharacters` (0),
`terroristchance` (0), `dialogterroristannounce` (fallback `terroristAnnounceDialogTag`,
empty), `TerroristItems` child, `Characters` child (`identifier`, `from`,
`escortidentifier`, `color`, `StatusEffect` children).

**Count per element** = round-half-even(base + scaling × (recommended crew min + max) / 2)
of the mission submarine's info; no submarine info → 1 (error during a round).

**Reward**: prefab reward × 1 (crew scaling is disabled in the original); recomputed and
re-substituted when the submarine changes.

**Start**: leftover characters → warning, cleared; no `Characters` → error, stop; mission
submarine := main sub if none. Authority:
1. Clear lists. Default stay position = a random human spawn waypoint of the main sub
   (unsynced). Stream choice: synced, or unsynced when the terrorist chance > 0 (it only
   affects the job pick below; the human creation of §6.3.1 always uses the synced stream).
2. For each element, count times: (human prefab from the element; a fresh status effect
   list from its `StatusEffect` children).
3. The first entry (in order) whose prefab has a job that is not empty or `any`: a random
   human spawn waypoint for that job in the main sub (unsynced); found → it becomes the stay
   position.
4. For each entry: create the human (§6.3.1) in the main sub, team `FriendlyNPC`, at the stay
   position; initialise its mental state; apply its status effects to itself.
5. Terrorists (chance > 0): n = clamp(ceil(chance × unsynced `Range(0.8, 1.2)` × count), 1,
   count); the **first** n characters become terrorists (flagged hostile escortees);
   trigger distance² = distance²(level start, level end) × unsynced `Range(0.35, 0.65)`.
6. Mark escorts: if count × element count ≠ characters → warning, nothing marked. Else for
   element index i and k < count: character [k + i] (quirk: not i × count + k) is escorted,
   cannot mark the player team hostile, `escortidentifier` `vip` makes it the VIP, name
   colour = `color` (light green).

**Update** (authority):
1. Terrorists: once they should act, every frame for each terrorist: flag hostile; skip if
   it already has the team change `terrorist`; if alive, conscious and not handcuffed: add
   the team change `terrorist` (team `None`, willful priority, aggressive); speak the
   announce dialog (if set) after unsynced `Range(0.5, 3)` s; give terrorist items: for each
   `TerroristItems` child, with d = level difficulty (0 without level): a `ChooseRandom`
   picks unsynced among children with `mindifficulty` (0) ≤ d; give the selected item if
   d ≥ its `mindifficulty` (human-prefab item rules, network events). Before that: once
   distance²(main sub, level end) < trigger distance², every terrorist with a human AI gets
   an escape-handcuffs objective (no team switch, at once) and they should act.
2. State: from 0: a non-terrorist dead or removed → 1; then (overriding in the same frame)
   terrorists exist and all are dead → 2. From 2: a non-terrorist dead → 1. 1 is final.

**Escorted** characters (step 6) are treated specially by the AI: the crew's fight-intruders
objective arrests them instead of killing them, an attack by the player's team counts as one
from their own team (`ai-human.md` §6.4), a hostile faction does not make them hostile, and they
report no problems. Two hostile escortees are friends (`ai-human.md` §6.1 step 4).

**Survived** = alive and in a hull of the main sub or of a submarine docked to it.
**Completion**: the main sub at the end exit, every non-terrorist survived and the VIP (if
any) survived. **End** (authority): items in an escortee's inventory that it did not spawn
with are dropped; then for each escortee: if it survived or the mission was not completed,
its initial items are removed (so players cannot keep them); lists cleared; failed := not
completed. The escortees themselves are not saved (humans never persist between rounds).
**Display failed**: state 1.

### 7.9 Submarine encounter (pirates, transports, encounters)

**Configuration**:

| Attribute / child | Default | Meaning |
|---|---|---|
| `EncounterType` | the prefab `type` read as one, else `Patrol` | `Patrol`, `Transport`, `Cave`, `Wreck` |
| `WinCondition` | `CrewEliminated` | §6.5 |
| `FailureCondition` | `Never` | §6.5 |
| `Team` | `None` | the encounter crew's and sub's team |
| `faction` | empty | faction of the sub and crew |
| `addedmissiondifficultyperplayer` | 0 | multiplayer crew scaling |
| `DisallowSubSpawnWithMissionsOfSameType` | true | "loading the submarine" step 1 |
| `ShouldSubmarineStartHidden` | false | spawn hidden until an event reveals it |
| `difficultyBasedOnFurthestExploredLevel` | false | |
| `minForcedDifficulty`, `maxForcedDifficulty` | 0, 100 | clamp of the mission difficulty |
| `denyBoarding` | true | boarding warnings |
| `lockConnectionPanels` | true | |
| `submarineSpecificIdCards` | false | |
| `ignoreFactionHostility` | true iff team is `FriendlyNPC` | crew AI ignores faction hostility |
| `sonarMarkerBehavior` | `Approximate` | `Hide`, `Approximate`, `Accurate` |
| `startDelay` | 0 s | delay before the crew starts acting |
| `EnableLayers` | none | submarine layers to enable |
| `SubmarineTypes` | none | children: `path`, `commonness` (100), `preferreddifficulty` (0), `alternatereward`, `faction` |
| `CharacterTypes` | none | children with `typeidentifier`, each with variant children (`identifier`, `from`, `commonness`, `preferreddifficulty`, `iscommander`) |
| `Characters` | — | `identifier`+`from` or `typeidentifier`, `minamount`/`maxamount` (0), `iscommander`, `color`, `StatusEffect` children |
| `Items` | none | items to spawn in the sub's cargo (below) |
| `SubmarineWallModifier` | none | `HealthMultiplier` (1), `Override` children (`MinDifficulty` 0, `MaxDifficulty` +∞, `HealthMultiplier`) |

Creation-time checks (errors): no `Characters`; a character with `typeidentifier` without a
matching `CharacterTypes` child; neither id; a variant whose NPC set entry is missing.

**Base reward**: the prefab reward if the `reward` attribute is present; otherwise the
submarine-based reward (0 until a sub is chosen).

**Loading the submarine** (before level generation, for each encounter of the round list
in order; level data = the data of the origin's first connection that contains L1, else
the origin's own level data, else the session's. Quirk: for a location mission whose
origin is L1, every connection of the origin contains L1, so its **first connection's**
level data is used, not the location's):
1. **Spawn disallowed** if the flag is set and another encounter mission of the round has
   the same type and (already has a sub, or has more world steps since unlocked, or does not
   have the flag) → log, stop (the mission has no sub this round).
2. Mission difficulty = level difficulty; the map's highest visited level difficulty if
   based on the furthest explored level; clamped to the forced range.
3. `[reward]` refreshed with the base reward.
4. Submarine info:
   - no `SubmarineTypes`: generator G = `MTRandom(SH(level seed))`; over saved submarines
     of type AI-controlled (saved order) with AI commonness > 0 sharing a mission tag with
     the prefab's tags: value = |difficulty − preferred difficulty + lerp(−15, 15,
     G.NextDouble())| / commonness (one draw per such sub); the smallest value wins (strict,
     first on ties); none → error and the first AI-controlled sub. Submarine-based reward =
     truncate(its AI reward (4000 default)).
   - with `SubmarineTypes`: element = difficulty-weighted pick (below, randomness 15);
     submarine-based reward = its `alternatereward` (default the prefab reward); faction :=
     its `faction` (default unchanged); `path` (content path) empty → error, stop; the
     enabled packages' non-player submarine file with that path, else a submarine file; none
     → error, stop.
   - **Difficulty-weighted element pick** (parent, d, r): G = a fresh `MTRandom(SH(level
     seed))`; for each child in order with `commonness` (100) > 0: value = |d −
     `preferreddifficulty` (0) + lerp(−r, r, G.NextDouble())| / commonness; smallest wins.
5. Create the submarine (it becomes the session's "other main sub" if none yet). Wall
   health: start from `HealthMultiplier`; the first `Override` whose range contains the
   **level** difficulty sets it; if ≠ 1, every wall of the mission sub with a body that is
   not indestructible gets max health × multiplier.

**Start** (all peers unless noted):
1. failed := false; leftover crew or patrol positions → warning, cleared; spawned items
   cleared, items not spawned.
2. Initialise the submarine (skipped if spawning was disallowed; no sub → error): compute
   the positions (below); move the sub to the spawn position; flip it horizontally unless
   the positions said not to; hide its own sonar marker; neutralise ballast
   (`pumps-vents-oxygen.md` §8); the first interactable item tagged `reactor` powers up
   immediately (`reactor.md`); maintain position (`engine-steering.md`); team := `Team`;
   crush depth := max(own, main sub's), then max with (real-world depth of each patrol
   position + 1000); immune to ballast flora; submarine-specific ID cards as configured;
   faction := faction; faction-specific entities enabled; `EnableLayers` enabled;
   connection panels of all its items (incl. connected subs) locked if configured; its cargo
   containers remembered (§7.3 list, in order).
3. Authority: crew (below).
4. If the sub spawned: every item of it (incl. connected) is made not stealable (and
   flagged as from a non-player sub) when the team is `FriendlyNPC`.
5. Outpost level with a start outpost and team `None`: every crew human AI marks
   `FriendlyNPC` as hostile.
6. Start hidden: move the sub to (level start x, level height + sub height + 1000); hidden.
   An event action reveals it (`events.md`): move to the spawn position, state := 1.

**Positions**:
- size = the sub's docked bounds; preferred := level end position; min distance from subs =
  max(0.3 × level width, size x); min distance from outposts = 5000; margin = 0;
  spawn position type: `Cave` → cave, `Wreck` → wreck, else main path.
- Cave type (and the level has caves): a random non-abyss cave (unsynced); preferred :=
  the main/side path position of interest closest to its start. Otherwise the synced
  position query (Appendix A.1) with the type and min distance; success → preferred := it;
  failure → warning (preferred stays the level end).
- **Patrol**: margin 500; patrol := main-path point near the level end (helper below, min
  5000); the synced "away from point" query (main path, min distance from subs, away from
  preferred by min(0.25 × level width, 10000)) → success: patrol := it, else warning;
  patrol := spawn-position search for the sub around it (`outpost-generation.md` /
  level-submarines spawn search). Patrol positions := [patrol, preferred]. Authority: path
  over all waypoints from patrol to preferred (`ai-pathfinding.md`); if reachable, its
  nodes not inside any extra-wall cell; any → preferred := one of them (unsynced).
- **Transport** (not in outpost levels): margin 500; min distance from the level start =
  default sonar range × 1.2; start/end := main-path points near the level start/end (min
  5000); if L0 is the level's end location → swap them (the sub travels end → start),
  otherwise do not flip the sub. Close to destination = no time limit, or steps since
  unlocked / limit ≥ 0.5. spawn := end if close, else start; if spawn is closer to the level
  start than the minimum: a main-path point near the level start at least that far; use it
  if it is far enough. preferred := spawn-position search around spawn. Patrol positions :=
  [end].
- **Cave**, **Wreck**: patrol positions := [preferred].
- Main-path point near (P, min): the main-path position of interest with the smallest
  squared distance to P that is > min² (P itself if none).
- Finally preferred := spawn-position search around it with size + margin on both axes,
  moving down when blocked. Spawn position := preferred.

**Crew** (authority): lists cleared; no config → error; no sub → nothing. Players = 1
(single player); d = mission difficulty + players × added difficulty per player. Generator
G = `MTRandom(SH(level seed))`. For each `Characters` child: n = 1 if `minamount` and
`maxamount` are both 0, else max(round-half-even(min + (max − min) × (d + lerp(−25, 25,
G.NextDouble())) / 100), min) (can exceed max). n times:
- with `typeidentifier`: its `CharacterTypes` child (none → error, **crew creation
  stops**); variant = difficulty-weighted pick (randomness 25; its own fresh generator, so a
  type always resolves to the same variant within a level); prefab and commander flag from
  the variant. Else `identifier`: prefab and commander flag from the element. No prefab →
  skip.
- create the human (§6.3.1) in the sub, team `Team`, default position; `color` → name colour
  (red); empty faction → the mission's; faction hostility setting applied to its AI; a
  commander becomes the desired commander (last wins); `StatusEffect` children loaded and
  applied to it; every ID card it carries gets tags `id_pirate` and `id_aicrew`, and with
  sub-specific cards the sub's ID tag (not restricted to that sub).
- A commander with a human AI gets the **ship command manager** (`ai-human.md` / later AI
  spec): enemy subs = the main sub and its connected subs (+ the start outpost in outpost
  levels); patrolling allowed for Patrol and Transport; patrol positions added; "close
  enough" = 1000 for Transport, 0 for Cave and Wreck. With a start delay > 0 (or on a
  multiplayer server) it starts disabled and waits. No commander → warning (the crew cannot
  operate the sub).

**Update**:
1. No sub → nothing.
2. Items not spawned and `Items` exists → spawn them (below), once.
3. (Server: failure condition `OutpostDestroyed` checked live; reason recorded.)
4. State ≥ 2 (or server failure) → (server, mission mode: end the round after 5 s) return.
5. In sonar range := distance(mission sub, main sub) < default sonar range.
6. Multiplayer clients stop here.
7. Waiting: manager disabled and (multiplayer) clients loaded or 30 s passed → timer −= dt;
   ≤ 0 → enable.
8. Win condition met (with the sub and the mission's crew) → state := 2 if not already;
   for `SubmarineIncapacitated` the manager stops fighting. Otherwise: repeat infinite item
   spawns; boarding checks; state 0: patrol positions within sonar range of the main sub
   are removed (last to first); not hidden and (in range or (Patrol and no patrol positions
   left)) → state 1. State 1: in range → last sighting := sub position, timer := 0; else a
   last sighting within sonar range of the main sub is forgotten; timer −= dt; < 0 → timer
   := 30, last sighting := sub position.

**Items**: for each child (recursively): `amount` (1), `minamount`/`maxamount` (amount):
n = unsynced integer `Range(min, max + 1)`; n times: spawn the item, then its children
(each again n' times). One item: prefab (§6.9; none → warning); `requireitemonsub` (list)
non-empty and the sub has no item with any of those identifiers or tags → skip; cargo spawn
position in the mission sub (none → skip); `infinite` (false). Queued spawn; when it
appears: submarine := mission sub, find hull, not stealable for friendly crews; parent = the
first spawned item of the **parent element** (quirk: matched by element, so contents of all
copies go into the first copy); top-level items go into the first remembered cargo
container that accepts them; others into the parent's own inventory; record it; infinite →
remember (item, its container); the mission prefab's tags are added to it.

**Repeat spawns** (infinite items): for each remembered pair whose item is broken or
removed: queue a new item of the same prefab at a cargo spawn position (or the sub's
position); when it appears: submarine, hull; put it into the remembered container, or (gone)
the first remaining cargo container that accepts it; tags; replace the pair. The check runs
every frame until the replacement exists (may queue more than one, §12).

**Boarding** (authority, deny boarding): the first player-controlled character inside the
mission sub; none → nothing; not friendly with `Team` → nothing (already hostile). Duration
+= dt (never reset). None → the closest crew member able to speak says
`dialog.boardingwarning.first`; then after 10 s `dialog.boardingwarning.second`; after 20 s
`dialog.boardingwarning.turnhostile` and every crew human AI marks `Team1` hostile.

**Structure damaged**: damage > 0, an attacker, and the wall belongs to the mission sub: the
first crew member able to speak says (radio, at most once per 60 s per tag)
`dialogsubunderattackbymonsters` if the attacker has an enemy AI, or
`dialogsubunderattackbysub` if the attacker is on the player team (else nothing), with
`[submarine]` = the sub's display name.

**Character attacked**: if the attacker is on the player team, alive and conscious, the sub
exists, the mission faction exists in the campaign, the total gained so far < 2, some crew
member lives, no crew AI treats `Team1` as hostile, and the attacked character has an enemy
AI whose current attack target is in the mission sub: gain = damage × 0.025; total += gain;
the faction's reputation gains it (Appendix B) (client hint if it rose).

**Completion**: spawning disallowed → no; no sub → no; failure condition met (with the sub
and the mission's crew) or failure `Always` → failed := true, no; win `Always` → yes; else
state = 2. **End**: crew, items, containers, patrol positions cleared; sub reference dropped
(the sub itself unloads with the level); flags reset; unless the prefab allows retry or
completes on its time limit: failed := not completed (time-limited transports stay
available while neither completed nor failed).

**Sonar**: none while in sonar range, with `Hide`, or without a sub. `Accurate` or
Transport → the sub's position. Else state 0 → patrol positions; state 1 → last sighting.
**Display completed**: state > 1. Disallows bots exploring outside while state < 2 and the
sub exists. Map icon colour (§9.5).

### 7.10 Scan (alien ruin scan)

**Configuration**: `Items` child (items to spawn in the main sub, like cargo contents);
`targets` (1); `mintargetdistance` (0).

**Start**: reset. Authority: no `Items` → error, stop. Spawn each item element (recursively,
`amount` children) at a cargo spawn position of the main sub (§6.9), in that submarine,
inside its parent's container. Scanners = spawned items with a scanner component; scan
started and (authority) scan completed are watched. Target ruin = a synced random ruin
(none → error, stop). Ruin waypoints inside hulls; fewer than `targets` → error, stop.
guaranteed = min(ruin area width, height) / (targets + 1). For try t = 0…14: f = (t /
14)²; min distance = lerp(`mintargetdistance`, guaranteed, f); targets cleared; available
:= the ruin waypoints; for i < targets: pick one (synced), add it unscanned, remove it; if
not the last: remove waypoints in the same hull and within min distance; none left → break.
Enough targets → stop trying. Still too few → error (keeps what it has).

**Scan started** (any peer): the first unscanned target in the scanner's submarine within the
scan radius → the scanner shows its progress bar. **Scan completed** (authority): every
unscanned target in the scanner's submarine within the radius becomes scanned.

**Update** (authority): state := max(state, scanned count) (events may raise it, never
lower it). **Completion**: state ≥ targets. **End**: every scanner item still present is
removed; reset; failed := not completed. **Sonar**: unscanned target positions (none when all
scanned). HUD icon targets: unscanned waypoints. **Display**: never.

**The scanner** (`Barotrauma/BarotraumaShared/SharedSource/Items/Components/Scanner.cs`): while it
hangs on a wall and is in no inventory it counts up to `scanduration` (s); taken off, it starts again
at 0. Its status effects read the time as `scantimer`. When the time is full, everything unscanned
within `scanradius` (px) counts as scanned. The progress bar (`progressbar.scanning`) shows with
`alwaysdisplayprogressbar`, or once an unscanned place is in reach. The sound range of its AI target
grows while it runs.

### 7.11 Eliminate targets (alien ruin clear, thalamus)

**Configuration**: `targetitems`, `targetenemies` (identifier lists), `minenemycount` (0),
`targetsub` (`Ruin`; `Wreck`, `BeaconStation` also handled); prioritise thalamus = the prefab
requires a thalamus wreck.

**Start**: lists cleared. Authority: target sub: `Wreck` → a synced pick among wrecks with a
wreck AI if prioritising and any exist, else among all wrecks; `Ruin` → a synced random
ruin's submarine; `BeaconStation` → the beacon; else none → error, stop. No target ids →
error, stop. Targets = items of the target sub with a listed prefab identifier (item list
order), then characters of the target sub with a listed species (character list order). Fewer
enemies than the minimum: enemy prefabs (set; unknown → error); none → error, stop; spawn
(min − found) enemies: prefab = unsynced pick from the set, position = an unsynced random
waypoint of the sub inside a hull (none → error, stop), random seed.

**Update** (authority): state 0 and every target eliminated (item removed or condition ≤ 0;
character removed or dead) → 1.

**Completion**: state > 0 and the crew is leaving: in a campaign a transition is available
(`round-flow.md`), otherwise the main sub is at either exit. **End**: failed := not completed
and state > 0. **Sonar**: state 0 → remaining targets. **Display completed**: state > 0.

### 7.12 Go-to

**Update**: in an outpost level, state := max(1, state). **Completion**: outpost level → yes;
otherwise the transition is "progress to the next location". **Display completed**: state ≥
`maxprogressstate` and (completed or no completion check). Vanilla: story steps
(`commonness` 0, often a `CompleteCheckDataAction` and trigger events), end-level goals.

### 7.13 Custom

Success and failure are decided by the state alone; events set it (`MissionStateAction`).
`SuccessState` (+1), `FailureState` (−1), `RequireDestinationReached` (false).
**Completion**: state = success state and (not required, or the transition is "progress to the
next location" or "progress to the next empty location"). The class never sets failed
itself. **Display**: completed when state = success, failed when state = failure.
Vanilla time trials: success 0, failure 1, campaign only; a trigger event fires after
300–1200 s and sets the state to 1, so the crew must reach the next location before it.

### 7.14 End mission (final boss)

**Configuration**: `bossfile` (species; unknown or missing → error), `minionfile`,
`minionCount` (0, ≤ 255), `minionScatter` (0, ≤ 10000), `projectile` (item prefab),
`spawnPointTag`, `destructibleItemTag`, `endCinematicSound`, `startCinematicDistance` (0).

**Phases** by state with N = number of destructible items: 0 initial; 1 no item destroyed;
2 … N some destroyed (state < N + 1); N + 1 all destroyed; ≥ N + 2 boss killed.

**Start**: boss spawn point = the first waypoint with the tag (none → error, stop).
Authority: create the boss there (random seed); create the minions on a circle of radius
scatter around it at angles 0, 2π/n, 4π/n, …; one swarm. Destructibles = all items with the
destructible tag (empty tag → error, stop; none found → error).

**Update**:
1. Client, boss present, phase ≤ "some destroyed": keep the boss asleep (limbs with a blink
   frequency: blink frozen at −hold time, limb lights on), every frame.
2. State 0: start distance ≤ 0, no boss, no main sub, or main sub within the start distance
   → state 1; return.
3. Authority, state > 0: state := max(state, destroyed count + 1).
4. Phase "all destroyed": with a projectile prefab and a living boss: timer (initially 30 s)
   −= dt; ≤ 0: f = min(distance(main sub, boss) / 10000, 1); k = unsynced integer
   `Range(3, 6)`; spread = radians(unsynced `Range(20, 180)`) × max(1 − f, 0.2); queue k
   projectiles at the boss, projectile i aimed at the main sub + (i / (k − 1) − 0.5) ×
   spread, launched with impulse factor lerp(0, 5, f); next timer: unsynced `Range(0, 1)` <
   lerp(0.9, 0.05, f) → unsynced `Range(3, 5)` s, else `Range(15, 30)` s. Without a living
   boss → state := max(N + 2, state).
5. Phase "boss killed": t += dt. Client: camera shake clamp(t³, 5, 200); camera rotation
   max((t − 5) × 0.05, 0) + (Perlin(0.1t, 0.05t) − 0.5) × 0.5 × t / 20; a level flash when
   unsynced `Range(0, 100)` < t; chromatic aberration 5t; collapse effect at the boss with
   strength t / 20. Authority: t > 5 → every character with an enemy AI that is not a pet
   gets damage set to 200 on all limbs; t > 20 → the campaign loads the next level (end of
   campaign, `round-flow.md` / `campaign-map.md` §10.6).

**State changes**: entering "all destroyed" → after 14 s the boss switches to its second
collider at the same position. Client: every change forces a music update; "no items
destroyed" → after 3 s a camera transition to the boss (pan 8 s, zoom 1 → 0.3 × UI y-scale,
wait 3 s); "all destroyed" → after 5 s a transition (pan 5 s, zoom 1 → 0.4 × y-scale, wait 7
s, no LOS fade), 7 s later the boss's frozen limbs blink again and their lights turn off;
"boss killed" → the end cinematic sound (§10) and after 3 s a transition (pan 3 s, zoom → 0.1
× y-scale, waits forever).

**Completion**: phase "boss killed". **Sonar**: destructibles with condition > 0. **Display**:
never. Vanilla: one prefab (boss `Jove`), music override `endbossfight` at states 4 and 5,
sound `endcollapse`.

### 7.15 Combat (PvP, multiplayer only)

Summary for completeness (multiplayer phase): starting it without a network session is an
error. Two teams (main sub `Team1`, the other main sub `Team2`, placed at the level end and
flipped if `FlipSecondSub` (true)); `AllowRespawning` (false) and `WinCondition`
(`LastManStanding` without respawning, else `KillCount`; also `ControlSubmarine`),
`PointsPerKill` (0), `TargetSubmarineType`, `targetSubmarineSonarLabel`; win score = the
server's PvP win score (10). Descriptions `MissionDescriptionNeutral/1/2.<textid>` (fallback
attributes `descriptionneutral`, `description1`, `description2`), team names
`MissionTeam1/2.<textid>` (fallback `teamname1/2`, default `missionteam1/2.pvpmission`),
variables `[location1/2]`, `[winscore]`, `[winner]`, `[loser]`. Completion = a winning team
exists. Server rules (kill counting, control timer, 5 s round end) belong to the multiplayer
spec.

---

## 8. Save state

Missions are saved only as **available missions of locations**, inside `<location>` of the
campaign map (`campaign-map.md` §13.2; `save-format.md` §5.11). Nothing of a running round
is saved: saves happen between rounds or after missions have been ended (save and quit,
`save-format.md` §8.2), so state, completed/failed flags, spawned entities and per-round
data are never written.

**Write** (per location, after pruning §3.7): if the available list is not empty, a child
`missions` with one `mission` per available mission in list order, attributes in this
order:

| Attribute | Value |
|---|---|
| `prefabid` | prefab identifier |
| `destinationindex` | map index of the owning location if both L0 and L1 are it, else of the first of L0, L1 that is not it |
| `TimesAttempted` | int (written with this capitalisation) |
| `origin` | map index of the origin (−1 if none) |
| `worldstepssinceunlocked` | int |
| `selected` | `true` / `false` (in this location's selected list) |
| `WorldStepsUntilExpiry` | only if > −1 |
| `PathLocationIndices` | only if a path is set: map indices joined by `,` |

**Read** (attribute names case-insensitive): `prefabid` (unknown prefab → the record is
skipped by the original; Abyssal keeps it as an unresolved record, `save-format.md` §12.2
class 2), `timesattempted` (0), `origin` (−1), `destinationindex` (−1), `selected` (false),
`worldstepssinceunlocked` (**−1** when absent), `worldstepsuntilexpiry` (−1),
`pathlocationindices` (int list, empty).

**Instantiation** happens after the whole map is loaded, location by location in map order
(`campaign-map.md` §13.5): destination = the location at the index if valid, else the other
end of the owning location's **first** connection; create [owner, destination] with the
current main submarine (possibly none yet); origin from its index if valid (else L0);
steps, expiry and attempts restored; path: indices are taken while valid (the first invalid
one → warning, the rest ignored); a non-empty path is set (§3.9); append to the available
list, and to the selected list if `selected`; adjust the level data (owner's own level data
if the destination is the owner, else the connection's) (§6.1). Then, if the location's type
changed during loading, its initial missions are unlocked with **unsynced** picks
(`campaign-map.md` §13.5).

Round trip: the original rebuilds this element from runtime state; Abyssal writes the same
attributes in the same order with invariant number formatting, plus extras per
`save-format.md` §12.

---

## 9. UI: data and texts

Layouts and pixel sizes belong to later UI specs (campaign map screen, round summary);
the mission entry is `tab-menu.md` §6.5. This section lists what is shown and from which
data.

### 9.1 Mission list on the campaign map

Shown in the location panel when a connection from the current (display) location is
selected:

- Level header extras (connection data, not missions): beacon station (icon, text
  `submarinetype.beaconstation`, fallback `beaconstationsonarlabel`; tool tip
  `BeaconStationActiveTooltip` / `BeaconStationInactiveTooltip`), hunting grounds (icon
  style `HuntingGrounds`, text `missionname.huntinggrounds`, tool tip `HuntingGroundsTooltip`).
- Entries, in this order:
  1. the current location's missions in this connection that are shown in menus (prefab
     flag);
  2. the connection's side objectives shown in menus (from either end) not yet listed;
  3. if nothing so far: one empty entry, text `NoMission`;
  4. the destination's location missions (L0 = L1) shown in menus ("missions in the next
     location"), introduced once by a header `outpostmissions` and a horizontal line;
  5. the whole list is then ordered with side objectives last (the original's sort is not
     guaranteed stable; it is stable for up to 16 entries, §12).
- Each entry: name (with package line for mods), tick box (only shown, non-side, not
  next-location missions; disabled when the limit §5.1 is reached or the player may not
  manage the campaign), difficulty icons (count = difficulty; colour on the gradient
  green → orange → red at (difficulty − 1) / 3; tool tip `missiondifficultyxpbonustooltip`
  with `[bonus]` = round((XP factor − 1) × 100)), reward text, reputation text (if any),
  description. Horizontal lines between entries. Clicking a row toggles its tick box.
- Reward text: `missionreward` with `[reward]` = orange `currencyformat` (`[credits]`) of
  the reward, plus " + extra" (invariant thousands separators) when the final reward is
  higher; cargo §7.3. Reward texts refresh when ticks change (cargo rewards depend on
  other selections).
- Reputation text (only with reputation rewards): `reputation` + colon rule + entries
  joined by ", ", each `reputationformat` with `[reputationname]` = faction name in its icon
  colour and `[reputationvalue]` = the signed rounded expected change ("+5", "-3", "0")
  coloured by the reputation colour of (change + 100) / 200. Expected change = amount ×
  talent preview multiplier (positive amounts only) × the faction's gain/loss multiplier
  (Appendix B); `location` = the origin's faction; a non-zero opposing amount adds the
  opposing faction's entry (raw amount × its multiplier).
- Footer: `Missions` + colon rule + "n/max" (§5.1); start button `StartCampaignButton`; with
  nothing ticked but selectable missions available: confirmation `nomissionprompt`
  (`yes` / `no`).

### 9.2 Start-of-round messages

Not in tutorials or test mode: an empty message (3 s), then with a destination and level
data: the biome name (colour lerp CadetBlue → DarkRed by difficulty / 100, 5 s),
`Destination` + colon rule + the end location's name, and the mission line: if more than one
session mission has a start message → `Mission` + colon rule + the names of **all** session
missions shown in menus (prefab flag) joined by ", " (quirk); else the name of the first
mission with a start message that is shown in menus (instance rule), or `None`. Without a
destination: `Location` + colon rule + the start location's name. Colour CadetBlue, no
sound.

### 9.3 Message boxes during a round

All in-game boxes (top centre, auto-closing, no buttons) with the prefab's icon and colour:
- **Start message** (campaign): at game mode start, missions ordered side objectives last
  (stable): if the prefab shows a start message, name or description is non-empty, the
  mission is shown in menus (instance rule) or shows its start message while hidden, and it
  has not been shown yet in this session → header = name (with package line), text =
  description. Re-checked when the state changes (a hidden mission becoming shown).
  Mission mode: every mission with a start message and a non-empty description.
- **State messages**: on a change to state s, pair index s − 1; nothing if < 0 or beyond
  both lists; header/text (empty when out of range); both empty → nothing; text gets the
  class's variables (mineral). Shown once no round-summary box is open (re-checked every
  1 s). The text is remembered for the summary and the tab menu.
- Class messages: salvage picked-up / partial / all retrieved (§7.1), hostages killed
  (§7.7), mission unlocked (§4.5), undocking refused (`undockingdisabledbymission`).

### 9.4 Round summary

Missions listed:
1. the round's missions shown in menus (instance rule) or whose **end message shows**;
2. the start location's selected missions and its available side objectives, not yet
   listed, passing the same filter, that are location missions or involve the selected
   destination;
3. in a campaign with a selected destination other than the start location: the
   destination's side objectives involving the start location, same filter.

End message shows = the mission's level is the loaded level and its `showendmessage` is
`Always`, or `OnlyWhenCompleted` and completed, or `OnlyWhenFailed` and failed.

Texts per entry. Played this round: outpost destroyed reason → `missionfailure.outpostcombat.<reason>`
(`ReactorDestroyed`, `TooManyNPCsKilled`, `TooFlooded`); if not failed: reputation text,
then (final reward > 0) the reward text; then the success message if completed, else the
failure message if failed or no neutral message exists, else the neutral message. Not
played (listed through 2–3): reputation text, reward text, description, shown messages.
Entry header = name with package line; difficulty icons; for played missions whose prefab
shows completion state: the completed/failed overlay (`tab-menu.md` §6.6), each next icon
0.25 s later. Nothing listed → a row with icon style `NoMissionIcon` and `nomission`
(`LargeFont`). A non-empty end message comes first; the event log follows (non-persistent
entries); then `Close`. Campaign: the world-step counter of `tab-menu.md` §6.3 heads the
mission panel.

### 9.5 Tab menu, HUD, map

- Mission tab: `tab-menu.md` §6.4 (entries as §9.4 "not played", plus overlays from the
  display flags of §7).
- HUD: progress bar for prefabs with `showprogressbar` (state / `maxprogressstate`, label,
  colour, numbers if configured; later HUD spec); target icons (`character-hud.md` §11.3)
  from each class's HUD targets.
- Campaign map: one icon per mission with `showonmap` in each connection's missions,
  placed from 15 % to 85 % along the connection in the mission's direction (at the start
  for time-limited missions, which move along with their remaining time; else in the
  middle; offset sideways when the connection has other icons); sprite `MapIcon` else the
  map's default mission icon; colour `MapIcon` colour, or for encounters with a faction and
  a white colour the faction's icon colour; tool tip with name and (if `showarrivaltime`)
  the arrival time from §3.6. Map notifications §4.2. Details: later campaign map UI spec.

---

## 10. Sounds

- **End mission**: when the boss is killed, the client plays the tag `endCinematicSound`
  (vanilla `endcollapse`, `Content/Sounds/sounds.xml`): one random entry with that element
  name (unsynced, `world-audio.md` §2.1), **non-positional**, gain 1.0 (this path does not
  apply the entry's `volume` attribute, so vanilla's `volume="2"` has no effect here;
  derived), default sound category, no muffling.
- **Music**: `OverrideMusic` per state (vanilla: end mission `endbossfight` at states 4
  and 5; PvP `pvp` at state 0) through the music selection of `world-audio.md` §14; the end
  mission forces a music re-evaluation on every state change.
- Mission message boxes and the start-of-round messages are silent. Reputation changes
  show a floating notification with the UI message sound (Appendix B).
- NPC lines (boarding warnings, terrorist announcements, under-attack radio) go through
  character speech (`chat.md`); spawned monsters, items and effects play their own sounds.
- Round-end music (`endround` / `crewdead`) belongs to `round-flow.md`.

---

## 11. Multiplayer hooks (not specified here)

For the multiplayer phase: the initial spawn data each class sends (characters, items,
target ids, caves, nest position, monsters, boss and minions), state updates (state as a
16-bit value; salvage target states; scan target states; combat scores and kill counts),
mission order enforcement, the client "failed state from server", campaign
map-and-missions update flags, mission unlock messages, the server's round ending in
mission mode (monster, encounter, abandoned outpost, combat; 5 s delays), waiting for
clients (monster start delay, encounter crew), player-count difficulty scaling,
distributing money to wallets by reward distribution (share text
`crewwallet.missionreward.get`), traitor experience stealing, too-many-missions checks,
forced respawn modes, mission-selectable outposts and the lobby's mission type list
(prefabs with commonness > 0, not campaign-only, not single-player-only, type not hidden,
sorted by type).

---

## 12. Quirks to reproduce

1. Character spawn generator: the level seed text alone, `"0" + identifier` only without a
   level (§6.3).
2. Trigger events for state 0 are always delayed (fire on the first update); every trigger
   draws one unsynced value even at probability 1 (§6.4).
3. Completion actions and data rewards never run outside a campaign (§6.6).
4. Location type change delays use an integer range with exclusive max (§6.6).
5. Destination-validity failure runs the failure actions (§3.8).
6. A failed, retry-allowed, time-limited mission re-runs its failure actions every world
   step (§3.6).
7. Unlock-by-tag uses the offering location's **own** level difficulty even for connection
   missions (§4.2).
8. The 100000 "guarantee" weight bypasses clamping and preferability (§4.4).
9. Salvage: a target in state Interact never advances; PickedUp/RetrievedToSub can fall
   back to PickedUp; a target without an item stops the whole update (§7.1).
10. Salvage/nest min distance: exact flag equality (combined flags use 0.3 × width).
11. Nest item spacing compares a squared distance with 30 (§7.5).
12. Escort: characters marked by index k + i; state 2 overrides 1 in the same frame
    (§7.8).
13. Encounter: crew type variants use a fresh generator per pick (same variant per type
    within a level); boarding duration never resets; items nested under repeated parents
    go into the first copy; repeat spawns may queue duplicates (§7.9).
14. Monster: later waves are not held back without a start delay (§7.2). Encounter level
    data for location missions comes from the origin's first connection (§7.9).
15. Round-start "Mission:" line lists all session missions shown in menus (§9.2).
16. The start message is never shown twice for one instance in a session (§3.1).
17. Cargo containers are sorted by an unstable sort (equal capacities may reorder); the
    campaign UI mission list sort is unstable above 16 entries. Abyssal: stable sort; see
    §14 item 4.
18. Saved missions without `worldstepssinceunlocked` load with −1 (§8).
19. Per-level automatic missions only ever run for connection levels (§5.2 B5).
20. Beacon side objective and end missions use the connection's stored location order,
    not current → destination (§5.2).

---

## 13. Exact vs free

- **Exactly**: every synced draw and its order (cargo spawn offsets, nest edges, scan
  targets, ruin/wreck picks, salvage/position queries, human creation), every dedicated
  generator and its seed text, weighted picks with numeric-id sorting, list orders (available,
  selected, session, extras), all quirks of §12, save attributes and their order, the
  numbers (thresholds, radii, delays, rewards, XP formula, reputation amounts), texts and
  their fallbacks.
- **May differ**: unsynced draws (sonar marker offsets, monster amounts, effects picks,
  projectile volleys, connection choice for unlocks — any value is a legal run of the
  original; tests must not depend on them), log texts, internal storage, how delayed
  callbacks are scheduled (must keep their delays).
- **Must not**: give rewards or run completion actions outside a campaign; let clients
  decide failure; reorder missions in lists; change which stream a draw uses.

---

## 14. UNVERIFIED

1. **Monster waves without start delay** (§7.2): derived that all waves are active at once.
   Check: start `killhammerhead2` (wave 1: one golden hammerhead; wave 2: hammerheads) in
   the original, watch the sonar/console (`debugdraw`) whether both waves move before the
   first one dies.
2. **Saved-submarine list order** used by encounter sub choice and wreck/beacon-by-tags
   picks (§6.9, §7.9): derived as content-package file order (enabled packages, then file
   order, first refresh). Check: with two AI submarines having equal applicability (same
   preferred difficulty, commonness, tags) compare which spawns for a fixed level seed.
3. **Text fallbacks for missing tags** (§2.5 headers loop, empty `name`) follow
   `texts.md`; check: a go-to mission with `name=""` shows no name in the round summary.
4. **Unstable sorts** (§12 item 17): the original's results for equal keys depend on
   .NET's introsort (insertion sort up to 16 elements, stable there). Check: a submarine
   with more than 16 cargo containers of equal capacity, compare which containers receive
   crates.
5. **Time-limit completion between rounds** (`completewhentimelimitreached`, unused in
   vanilla): which crew receives XP when it happens during the world step after a round.
   Check with a test mod: a mission with a 1-step limit completing on time.

---

## 15. Decisions for the user

**Decided 2026-12-21 by the coordinator on the user's standing instruction:** D1, mission mode
in single player only as a developer command (no menu entry); D2, saved missions with a missing
prefab are kept verbatim (`save-format.md` §16 item 2 was decided as "keep").

- **D1. Mission mode in single player.** The original offers mission mode only on a
  multiplayer server. Should Abyssal expose it in single player (e.g. a "quick mission"
  menu or `play --mission <id>` for testing)? Default if undecided: only a developer
  command for testing, no menu entry (no original UI to match).
- **D2. Unknown mission prefabs in saves.** The original drops a saved mission whose prefab
  is missing (e.g. a disabled mod). `save-format.md` §12.2 already proposes keeping such
  records (its decision item 2); this spec follows that decision.

---

## 16. Test plan

### 16.1 Unit tests (hand-written fixtures only)

- **Prefab parsing**: a minimal `Missions` XML written by us with one prefab per class and
  the legacy forms (`OutpostDestroyMission type="OutpostDestroy"`, `AlienRuinClearMission
  type="clearalienruins"`, `AlienRuinScanMission type="ScanAlienRuins"`, `GotoMission`, an
  unknown element → error). Check: class, every default of §2.3, `difficulty="5"` → 4, the
  level-difficulty clamp order (min 120, max 50 → min = clamp(120, 0, 50) = 50, max =
  clamp(50, 50, 100) = 50), `showinmenus` default from
  `showinmenusafterreachingstate`, `showendmessage` default, `requirethalamuswreck` →
  `requirewreck`, location vs connection types, `Reputation`/`Metadata`/`TriggerEvent`
  children, `ActionsOnComplete` appending.
- **Texts** with a fake text table: name/description fallbacks, success/failure finals,
  neutral without fallback, sonar label chain, message compaction (keys for i = 0 and 2
  only → two pairs) and `message` overrides, `[location1]`, `[reward]` formatting
  (`12,345`).
- **Allowed(from, to)** truth table: `any`, `anyoutpost` with and without outpost, the
  `abandoned` exclusion for connections only, required location faction, a connection with
  allowed location types only.
- **Unlocking** on a fixture map of 3–4 locations: duplicate checks (location-wide and on
  locations; automatic prefabs checking the other end), "other missions disallowed",
  replace/block (§4.3 both branches), unlock by tag with a forced connection (filter, no
  fallback), difficulty filter fallback, weighted pick with a scripted generator; Add with
  a disallow-others prefab clears the list.
- **Connection weights**: passed vs not, zone-1 dx < 0 / dx = 150 / dx ≥ 300, v = 1 and 2,
  radiated, guarantee → 100000 unclamped, preferability factor.
- **World steps**: expiry counting on/off, time-limit fail and complete, the retry re-fail
  quirk, completed missions unaffected; arrival steps for a 3-leg path.
- **Removal matrix** (§3.7) including force retry overriding force failure.
- **Rewards**: ties-to-even rounding (2.5 → 2, 3.5 → 4), final reward truncation, difficulty
  factor table, XP example: base 2000, XP multiplier 1, campaign XP 1, biome 0.09,
  difficulty 3, additional 0 → 216; crew stat +0.5 → 324.
- **Reputation** (Appendix B): gain/loss multipliers, per-round limit, clamping, the
  "nearly equal" no-op, opposing faction raw amount.
- **Round list** (§5.2) on a fixture campaign: outpost vs connection filtering, auto-selected
  missions from the destination, beacon / hunting grounds / end-level picks with fixed level
  seeds (expected picks computed from `random.md` §9.1 MT vectors), the "draw even if not
  added" hunting-grounds rule, final auto-selection.
- **Automatic missions**: chance interpolation (incl. min = max reputation), swap rule with
  a scripted generator, per-level (distance 0) vs across-map split, discovered filter.
- **Save**: write and read `<missions>` (attribute order, optional attributes, booleans),
  absent `worldstepssinceunlocked` → −1, invalid destination → first connection's other
  end, path truncated at the first invalid index, unknown prefab kept as unresolved and
  written back.
- **Classes** with stubbed world queries (positions, items, characters, submarines):
  salvage (target tree with `ChooseRandom` and amounts from a scripted G, retrieval
  transitions incl. the Interact and fall-back quirks, delivery ratio, end removal sets,
  sonar label rules), monster (waves, start delay, completion, hunting-grounds flag), cargo
  (planning with fixture containers, prior missions on the same route, pending switch,
  per-crate reward), beacon (level data adjustment, activation), nest (delivery vs not,
  distance rule), mineral (enough, handover rounding, texts), abandoned outpost (state 5,
  objectives), escort (count formula, state precedence quirk, survival, item cleanup),
  encounter (amount formula, element pick values, disallowed spawn rule, completion with
  `Always`), scan (target placement loop with scripted waypoints and min distances),
  eliminate targets, go-to and custom (transition rules), end mission (phases for N = 3,
  projectile timer rules with a scripted unsynced stream).
- **Result conditions** on fixture hulls and characters: incapacitated thresholds,
  boarding exception, outpost destroyed reasons in order.
- **Appendix A** queries with fixture positions of interest and a stub wall test: filters,
  invalid-position removal, fallbacks (random of all, furthest), draw counts per try in the
  item position query, the 10-try enclosed quirk.

### 16.2 Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`)

- Load `Content/Missions.xml` and `MissionsPvP.xml`: 138 + 3 prefabs, class and type counts
  of §2.2, no errors, the consistency check reports nothing; with Home & Harbor enabled:
  104 + 1 more and the overrides applied.
- Every vanilla prefab resolves its English texts (names non-empty except the go-to / end
  prefabs with `name=""`), message counts per prefab, sonar labels.
- `factions.xml` automatic missions parse (8), biome XP values (§2.8).
- `ABYSSAL_SAVE_DIR`: parse every location's `<missions>` of the real save and write it back
  identically.

### 16.3 Parity (`crates/abyssal-parity`, needs the original)

- Seeded picks: with a fixed campaign save, enter a connection with hunting grounds / an
  inactive beacon / an end-biome level and compare the chosen side objective (tab menu)
  with Abyssal's for the same level seed.
- Salvage target trees: the targets and amounts chosen for given location seeds.
- Encounter: the AI submarine and crew size chosen for a level seed (sonar label, crew list).
- Mission mode `LoadRandom`: the prefab chosen for a seed and type list (server lobby).
- UI screenshots (later UI specs): campaign map mission list, round summary, message boxes.

---

## 17. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Events/Missions/MissionPrefab.cs` → studying,
  source reference: "Prefab attributes, class resolution, texts, allowed locations,
  consistency check. (spec: docs/specs/missions.md §2)"
- `Barotrauma/BarotraumaClient/ClientSource/Events/Missions/MissionPrefab.cs` → studying:
  "Icon, map icon, HUD icon, portraits, music overrides. (spec: missions.md §2.7)"
- `Barotrauma/BarotraumaShared/SharedSource/Events/Missions/Mission.cs` → studying:
  "Instance state, texts, rewards, characters, start/update/end, result conditions, world
  steps, multi-level path, removal. (spec: missions.md §3, §6)"
- `Barotrauma/BarotraumaClient/ClientSource/Events/Missions/Mission.cs` → studying:
  "Messages, reward/reputation texts, XP distribution, start message. (spec: missions.md
  §6.6, §9)"
- `Barotrauma/BarotraumaServer/ServerSource/Events/Missions/Mission.cs` and the other
  `…/ServerSource/Events/Missions/*.cs` → studying: "Multiplayer boundary only (spec:
  missions.md §11); server end-of-round rules noted per class (§7)."
- `…/SharedSource/Events/Missions/SalvageMission.cs` (+ client file) → studying: "(spec:
  missions.md §7.1)"
- `…/MonsterMission.cs` (+ client) → studying: "(spec: missions.md §7.2)"
- `…/CargoMission.cs` (+ client) → studying: "(spec: missions.md §7.3)"
- `…/BeaconMission.cs` (+ client) → studying: "(spec: missions.md §7.4)"
- `…/NestMission.cs` (+ client) → studying: "(spec: missions.md §7.5)"
- `…/MineralMission.cs` (+ client; keep the existing level-resources note) → studying: "Mission
  logic. (spec: missions.md §7.6)"
- `…/AbandonedOutpostMission.cs` (+ client) → studying: "(spec: missions.md §7.7)"
- `…/EscortMission.cs` (+ client) → studying: "(spec: missions.md §7.8)"
- `…/SubmarineEncounterMission.cs` (+ client) → studying: "(spec: missions.md §7.9)"
- `…/ScanMission.cs` (+ client) → studying: "(spec: missions.md §7.10)"
- `…/EliminateTargetsMission.cs` (+ client) → studying: "(spec: missions.md §7.11)"
- `…/GoToMission.cs`, `…/CustomMission.cs` (+ client) → studying: "(spec: missions.md §7.12,
  §7.13)"
- `…/EndMission.cs` (+ client) → studying: "(spec: missions.md §7.14)"
- `…/CombatMission.cs` (shared + client) → studying: "Summary only; PvP rules in the
  multiplayer phase. (spec: missions.md §7.15)"
- `…/Events/Missions/AutomaticMission.cs` → studying: "(spec: missions.md §4.6)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/MissionMode.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Events/Missions/MissionMode.cs` → studying:
  "(spec: missions.md §5.4)"
- `…/GameSession/GameModes/CampaignMode.cs` → add to notes: "Round mission list, extra
  missions, selectable count. (spec: missions.md §5.1–§5.3)"
- `…/GameSession/GameModes/CampaignSettings.cs` → add to notes: "Max mission count limits
  and the extra-mission stat. (spec: missions.md §5.1)"
- `…/GameSession/GameSession.cs` → add to notes: "Mission start order, update, end, encounter
  sub loading, mission-mode level choice, start-of-round messages. (spec: missions.md §5.4,
  §6, §9.2)"
- `…/Map/Map/Location.cs` → add to notes: "Available/selected missions, unlocks, connection
  choice, mission save/load. (spec: missions.md §4, §8)"
- `…/Map/Map/LocationConnection.cs`, `…/Map/Map/Map.cs` → add to notes: "Missions in a
  connection; mission selection by indices. (spec: missions.md §4.1, §5.1)"
- `…/Events/EventActions/MissionAction.cs` → add to notes: "Post-unlock steps shared with
  other callers. (spec: missions.md §4.5; the action itself: events.md)"
- `…/GameSession/Data/Reputation.cs` → keep status, add to notes: "Gain/loss rule. (spec:
  missions.md Appendix B)"
- `…/Map/Levels/Level.cs` → add to notes: "Position-of-interest and item position queries,
  mission flags read by generation. (spec: missions.md Appendix A, §6.1)"
- `…/Map/Levels/Biome.cs` → add to notes: "ExperienceFromMissionRewards. (spec:
  missions.md §2.8, §6.6)"
- `…/Map/Outposts/ExtraSubmarineInfo.cs` → studying: "Mission tags, difficulty range, AI
  submarine reward/difficulty/commonness as used by missions. (spec: missions.md §6.9,
  §7.9)"
- `…/ContentManagement/ContentFile/MissionsFile.cs` → studying: "(spec: missions.md §2.1)"
- `Barotrauma/BarotraumaClient/ClientSource/Screens/CampaignUI.cs` → studying: "Mission list
  data and texts only. (spec: missions.md §9.1)"
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/RoundSummary.cs` → keep status, add
  to notes: "Mission panel data and texts. (spec: missions.md §9.4)"

---

## Appendix A. Level position queries used by missions

These runtime queries on a generated level are used by missions (and by events; if
`events.md` describes them too, both must agree).

### A.1 Position of interest

Inputs: stream (synced or unsynced), a set of position types (flags), min distance from
submarines, optional away point and min distance from it, optional filter, warning
suppression.

1. No positions of interest → failure, an empty result.
2. Suitable = positions of interest (in list order) whose type is in the set, then the
   filter.
3. If the set contains `MainPath`, `SidePath`, `Abyss`, `Cave` or `AbyssCave`: remove
   suitable positions that lie inside a level wall (the closest cell contains the point).
4. None suitable → failure; result = a random position among **all** positions of
   interest (`Int(count)` on the stream).
5. Far enough = suitable minus those within the min distance of any `Player`-type
   submarine (if min > 0), minus those within the away distance of the away point (if
   > 0).
6. None far enough → failure; result = the suitable position with the largest sum of squared
   distances to the main submarines (main sub and the other main sub); the first one if
   none is larger than 0.
7. Else success; result = far-enough[`Int(count)` on the stream].

"Away from point" is the same query with the away point and distance.

### A.2 Item position

Inputs: position types, spread, min distance from submarines, wall offset (default 10),
optional filter.

1. No positions of interest → the level centre (width / 2, height / 2).
2. Up to 10 tries:
   1. P = A.1 on the synced stream (its result is used even on failure);
   2. offset = synced `Vector(synced Range(0, spread))` (the range is drawn first);
   3. start = P; if the requested types are exactly `Wreck`, `BeaconStation` or `Outpost`:
      a random cargo spawn waypoint of P's submarine (synced; no waypoint → no draw) replaces
      start;
   4. start + offset not inside a level wall → start += offset;
   5. if P's own type is not enclosed (cave, ruin, outpost, beacon station, wreck, abyss
      cave): cast a ray from start straight down by the level height, ignoring dynamic and
      destructible extra walls and player-submarine bodies, against level and wall
      categories (`projectiles.md` §4.1 pick rules); if the first hit is a level cell →
      result = hit point + up × wall offset; done;
   6. on the 10th try the result is start.
   Quirk: for enclosed types step 5 never succeeds, so all 10 tries run (40 synced draws
   or more) and the 10th start is the result.

---

## Appendix B. Reputation changes

A faction's reputation value = min(max, the stored campaign metadata value
`reputation.faction.<identifier>`, default the faction's initial reputation); the range is
the faction prefab's min/max (`campaign-map.md` §9.1, `tab-menu.md` §7).

**Multiplier** for a change c: c > 0 → (1 + max over the session crew of the
`ReputationGainMultiplier` stat (current values)) × (1 + max over the crew of the saved stat
of that type for this reputation's identifier); c < 0 → the same with
`ReputationLossMultiplier`; c = 0 or no crew → 1.

**Adding** c (missions use no per-round limit; other callers pass one, L):
1. If |value − value at round start| > L and its sign equals sign(c) → nothing.
2. new = value + c × multiplier(c); if |new − round start| > L in the same direction →
   new = round start + L × sign(c).
3. Setting: if new is nearly equal to the current value → nothing; else store clamp(new,
   min, max) and notify listeners. Client: if trunc(new) − trunc(old) ≠ 0 and a character is
   controlled, it gets a floating message `reputationgainnotification` (`[reputationname]` =
   the location's name for location reputations, else the faction's name), green for gains,
   red for losses, carrying the change as a value that accumulates with an existing message
   of the same reputation, lifetime 5 s, with the UI message sound (or delayed when other
   messages are queued; `character-hud.md`).

The value at round start is captured for every faction when the campaign game mode starts
a round (before missions start, §6.2); the round summary keeps its own copy
(`tab-menu.md` §7.1).

---

## Implementation status (Abyssal, 2026-12-22)

Missions are offered, selected, **played, rewarded and summarised**: every class except combat
(§7.15, multiplayer only), which starts as `Runtime::Later`, does nothing, is neither completed
nor failed by itself and stays available.

- §2 prefabs: `crates/abyssal-content/src/missions/` (`prefab.rs` every attribute and shared
  child as data, the element kept for the class-specific children; `texts.rs` §2.5; `mod.rs`
  files, overrides, variants, numeric ids).
  Not done: the consistency check after loading (§2.1, log only), refusing packages with
  mission errors (reported), the class text variables of mineral and combat missions.
- §3, §4 `crates/abyssal-world/src/map/missions.rs`: instances, removal, world steps, unlock by
  identifier, tag and prefab, replacing and blocking, place choice and weights, beacon level data
  (§7.4, without the forced beacon), path continuation (§3.9). A mission that fails or completes
  on the map (time limit, §3.6; destination, §3.8) leaves an `Outcome`; the campaign layer runs
  its steps right after the world steps or the event that caused it. `map/automatic.rs`: §4.6.
  Not done: the news-crawl notification on unlock (§4.2 "Add").
- §5.1 selection: `map/selection.rs` (map screen). §5.2 `map/round_list.rs`: the whole list with
  every extra, beacons and faction attacks included. Extras of a class that cannot be played would
  be picked (same draws) but left out of the round.
- §6 `crates/abyssal-world/src/missions/`: `mod.rs` (start after the crew and before the event
  manager, update, state changes, trigger events, messages §9.3, end, sonar markers), `result.rs`
  (location type change, experience, money, reputation, data rewards, actions, the summary of
  §9.4), `texts.rs` (variables, reward and reputation lines), `positions.rs` (Appendix A).
  Missions end before the summary is built and also on save and quit.
  §6.8 done: `allowoutpostnpcs`, `forceallowstealing`, `disallowleavinglocation` (end-round
  button), `blocklocationtypechanges`, `requirecave`, `requireruin`, `unhideentitysubcategories`
  (items), `OverrideMusic`, sonar markers, name colours, `disallowsaving` (pause menu).
  `forceoutpostgenerationparameters`, wreck and beacon flags (§6.1, `level_requests`), target HUD
  icons and the progress bar (`abyssal-ui/src/hud/character/mission_bars.rs`), `Characters` of
  §6.3 (`people.rs`), §6.5 result conditions for encounters. The reason of a destroyed outpost
  (§9.4) is not kept: only servers record it, so single player never shows it.
  Not done: `forcedestructibleoutposts`.
  Talents change experience, money and reputation (`crates/abyssal-world/src/campaign/talents.rs`).
- Simulation side: `crates/abyssal-sim/src/sim/missions.rs` (cargo containers and items,
  creatures held for their wave and enabled by distance, mission humans, team changes).
- What a class knows of the round: `place.rs` (`Place`). Items of missions in the open level have
  a body that hangs still until somebody takes them (`Simulation::spawn_level_item`).
- §7.1 `salvage.rs`: every vanilla prefab, in caves, the abyss, ruins, wrecks and outposts, with
  containers and their contents, existing items found by tag, interaction, `Characters`.
- §7.4 `beacon.rs`, §7.5 `nest.rs` (its level objects are added after the level), §7.6
  `mineral.rs`, §7.7 `outpost.rs`, §7.11 `eliminate.rs`.
- §7.9 `encounter.rs`: `load` puts the submarine into the round before the level, the class places,
  crews and runs it; the commander is `ship-command.md`. `ShouldSubmarineStartHidden` with
  `UnhideSubmarineEncounterAction`, the crew's faction, `ignoreFactionHostility` and the
  reputation for helping the crew: 2026-12-22. The original reads the faction of a *submarine*
  only for turrets that shoot at outposts, so the vessel carries none. **Nobody boards yet** (`ship-command.md` §10).
- §7.10 `scan.rs`, `abyssal-sim/src/sim/scanner.rs`.
- §7.14 `end.rs`: phases, volleys, the boss's second collider, everything dying after 5 s and the
  campaign going on after 20 s. The client part (camera, shake, rotation, flashes, collapse,
  sound, lights of the lids out) is `crates/abyssal/src/view/end_scene.rs`; the reset of the
  campaign `crates/abyssal-world/src/campaign/ending.rs` (`round-flow.md` §15). The sleeping boss keeps its lids shut:
  `Simulation::keep_eyes_shut` (`animation.md` §3.8.1), called by `EndScenes::eyes`.
- §7.2: the server's failure conditions are not evaluated. Creatures are not saved in submarines.
- §7.3: a pending submarine switch does not exist yet (no submarine sales).
- §7.8: mental states are not modelled; hostile escortees do not look for weapons beyond the
  ones the mission gives them. Escape from handcuffs: `ai-objectives.md` §16.
- §8 save: `missions::instantiate_loaded` and `write`; records of missing prefabs, unknown
  attributes and children are kept in place, unchanged records are written back byte for byte.
  Records of older versions without `worldstepssinceunlocked` (seen in a 1.13.4.0 save) get it
  as −1, appended last, as 1.15.40.0 would write the value.
- §9.2 start-of-round lines are not shown (`round-flow.md` §6.1). §9.4: the round summary
  (`abyssal-ui/src/screens/round_summary.rs`; the marks appear one after the other). §9.5: the Mission tab (`view/tab_campaign.rs`) lists the round's missions with the
  messages shown so far and their display state.
- §10 sounds: message boxes are silent; reputation and money messages use the UI message sound;
  terrorists speak through `chat.md`; the end mission's sound comes with that class.

Tests: `cargo test -p abyssal-content --lib missions`, `cargo test -p abyssal-world --lib
mission`, `--lib round_list`, `cargo test -p abyssal-world --test mission_rounds` (every playable
class from selection to the reward, the summary and the save; nests, minerals, pirates; synced
draws) and `--test event_requests`; install (`#[ignore]`): `abyssal-content --test missions_install`,
`abyssal-world --test missions_install` (New Game: a manager's mission; cargo, monster and
escort missions played to the reward, a failed escort, prisoners, terrorists), `--test
mission_classes_install` (vanilla missions of §7.1, §7.4–§7.7, §7.10, §7.11 and §7.14, each won and
lost or left), `--test missions_pirates_install` (§7.9), `abyssal --bin
abyssal notice_tests`, `abyssal-world --test map_install
saved_missions_are_written_back_unchanged` (needs `ABYSSAL_SAVE_DIR`).

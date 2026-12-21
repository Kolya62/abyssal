# Running a tutorial (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes everything that happens
after the Start button of the main menu's Tutorials panel: the session and game mode that are
created, the level, submarine and outpost, the player character, how the scripted events drive
the tutorial, the tutorial-specific UI (objective list, tutorial message boxes, highlights,
icons, the reactor infographic, the obsolete info box and video player), completion and how it
is stored, death and failure, quitting and restarting, restrictions, sounds and music, and the
videos. It ends with a step-by-step walk through both vanilla tutorials.

Companion of `tutorials.md`, which owns the `Tutorials` content type, the menu list, the
completed-tutorial set in `config_player.xml` and the banner. Written in our own words; no code
copied. Constants the behaviour depends on are reproduced.

Markers: "Derived" = follows from the reference source and the install's data, not yet seen in
the running game. **UNVERIFIED** = needs the running game; each has its check in §13.

Out of scope: the campaign tutorial (event sets flagged `CampaignTutorialOnly` in
`Content/Tutorials/CampaignTutorialEvents.xml`, the `tutorialoutpost` location type, the
campaign's "tutorial" setting): it runs inside the campaign and belongs to `events.md` §4.4,
`campaign-setup.md` and `campaign-map.md`. Analytics: the original sends design events at many
points of a tutorial; Abyssal sends no analytics (ADR 0006), so they are not listed.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`, `A/` = `S/Events/EventActions/`.

Spec abbreviations: TU = `tutorials.md`, RF = `round-flow.md`, EV = `events.md`,
EA = `event-actions.md`, OH = `objectives-hud.md`, GL = `gui-layout.md`, LS =
`loading-screen.md`, CI = `character-info.md`, CO = `crew-and-orders.md`, CH = `character-hud.md`,
MI = `machine-interfaces.md`, OG = `outpost-generation.md`, LG = `level-generation.md`,
CAM = `camera.md`, AU = `audio.md`, WA = `world-audio.md`, GLP = `game-loop.md`.

## Sources

- `C/GameSession/GameModes/Tutorials/Tutorial.cs` (start, loader, per-tick update, death,
  completion, restart, stop, icon list)
- `C/GameSession/GameModes/Tutorials/TutorialMode.cs` (game mode: start, pause, update)
- `S/GameSession/GameModes/Tutorials/TutorialPrefab.cs` (runtime fields, character info)
- `S/GameSession/GameModes/GameModePreset.cs` (preset `tutorial`), `S/GameSession/GameModes/GameMode.cs`
  (start, update, pause hooks)
- `S/GameSession/GameSession.cs` (session constructor, game mode creation, round start with a
  level data or a seed, level initialisation with forced docking, dummy locations, start
  messages skipped), `C/GameSession/GameSession.cs` (tab menu refused)
- `S/Map/Levels/LevelData.cs` (level data from seed, difficulty, size factor, parameters, biome)
- `S/Map/Levels/Level.cs` (start outpost allowed in tutorial mode, outposts not powered up,
  NPC spawning only in outpost levels), `S/Map/Submarine.cs` (detaching allowed in tutorial
  outposts), `S/Map/WayPoint.cs` (random spawn point with a job)
- `S/Events/EventManager.cs` (`ClearEvents`, queued events), `S/Events/EventSet.cs` (event
  prefab lookup)
- `A/TutorialCompleteAction.cs`, `A/TutorialIconAction.cs`, `A/MessageBoxAction.cs`,
  `C/Events/EventActions/MessageBoxAction.cs`, `C/Events/EventActions/EventObjectiveAction.cs`
- `C/GameSession/ObjectiveManager.cs` (objective list, info box, video hook),
  `C/GUI/VideoPlayer.cs` (video panel)
- `C/GUI/GUIMessageBox.cs` (tutorial-type message boxes: layout, animation, close key,
  queueing), `C/GUI/GUI.cs` (pause menu entries), `C/GUI/GUIButton.cs` (click sound)
- `C/GameMain.cs` (pause rule with tutorial content, update while paused, quit to main menu)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (start button, return to main menu)
- `C/CameraTransition.cs` (end transition)
- `C/Characters/CharacterHUD.cs` (tutorial icons), `C/GameSession/HintManager.cs` (no hints),
  `C/GameSession/CrewManager.cs` (character switch, hidden crew list),
  `S/GameSession/CrewManager.cs` (no bot conversations)
- `S/Items/Components/Repairable.cs` (no deterioration), `C/Items/Components/Machines/Reactor.cs`
  (infographic trigger), `S/Items/Inventory.cs` (removing an item), `S/Items/Item.cs` (tag test)
- `S/CoroutineManager.cs` (coroutine stepping, waits during pause), `C/Sounds/SoundPlayer.cs`
  (music choice; nothing tutorial-specific)
- Install (read only): `Content/Tutorials/Tutorials.xml`, `Content/Tutorials/TutorialEvents.xml`,
  `Content/Tutorials/BasicsTutorial.sub`, `Content/Tutorials/TutorialOutpost.sub`,
  `Content/Tutorials/Dugong_Tutorial.sub`, `Content/Submarines/Selkie.sub`,
  `Content/Map/Biomes/ColdCaverns/ColdCaverns.xml` (`ColdCavernsTutorial`), `Content/Jobs.xml`
  (assistant items), `Content/NPCPrefabs/SpecialNpcs.xml` (`tutorialnpcs`),
  `Content/NPCPrefabs/OutpostNpcs.xml` (`outpostnpcs1`), `Content/Events/OutpostEvents.xml`
  (event sprites `captain`, `Receptiondude`, `Instructor`), `Content/UI/style.xml`,
  `Content/Texts/English/*.xml` (text keys only), `Content/ContentPackages/Vanilla.xml`

---

## 0. Short answers

- **Mode**: a single-player session with the game mode preset `tutorial` (its own mode, not a
  campaign and not the sub editor's test mode). Nothing is saved except the completion entry in
  `config_player.xml` (TU §4).
- **World**: the tutorial's submarine (`submarinepath`), a level generated from `levelparams`
  and `levelseed` (difficulty 0, smallest size), the tutorial's outpost (`outpostpath`) forced
  as the start outpost, the sub docked to it. Vanilla: both tutorials use `ColdCavernsTutorial`
  with seed `nLoZLLtza`; Basics uses the Selkie and `BasicsTutorial.sub`, Roles the
  `Dugong_Tutorial` and `TutorialOutpost.sub`.
- **Player**: one character built from the tutorial's `CharacterInfo` (vanilla: an assistant with
  fixed skills), spawned at the start outpost's human spawn point for that job, given job items,
  then stripped of every item without one of `startingitemtags`.
- **Driver**: one scripted event (`ScriptedEvent identifier`), queued in the event manager; it
  triggers the rest with `TriggerEventAction`. Everything a player sees is made by ordinary
  event actions (EA). Every action type the vanilla tutorials use is already specified in EA;
  **no action or conditional is missing** (§3.3). The only tutorial-only actions are
  `TutorialCompleteAction` (EA §10.32) and `TutorialIconAction` (EA §10.33).
- **Completion**: `TutorialCompleteAction` → 4 s without control → optional end message
  (Restart / Continue + Quit) → 3 s camera pan to the sub with a fade → completion saved at the
  start of the pan → main menu, restart, or the next tutorial.
- **Death**: 3 s later a "try again" box: Yes restarts, No returns to the main menu.
- **Videos**: the vanilla 1.15.40.0 tutorials use **no video at all** (there are no tutorial
  video files in the install and no event uses the obsolete info-box segment that can play
  one). Without video support nothing changes for vanilla; §9.

---

## 1. Dependencies

Running a tutorial needs, in Abyssal:

| Need | Spec | State (2026-12-21) |
|---|---|---|
| Round flow, session ownership, loading-screen round build | RF, ADR 0021 | ADR accepted, not implemented; has `Campaign` and `Test` modes only (§11.1 adds `Tutorial`) |
| Level generation from level data | LG | spec written; blocked on the Voronoi decision (HANDOFF P5) |
| Forced start outpost, docking at round start, end outpost | OG §3.1, §16 | outpost generation implemented |
| Event manager, scripted events, every action of §3.3 | EV, EA | specs written, **not implemented** |
| Conversation dialog | EA §5.6 | not implemented |
| Tutorial-type message boxes | this spec §4.2 | not implemented |
| Objective list | OH | list implemented; message-box segments missing (OH §11) |
| Item / structure / inventory / UI highlights, interaction icons | `item-sprites.md`, `inventory-hud.md`, GL §4.5, CH §11.6 | partly |
| Machine interfaces the tutorials use (sonar, steering, reactor incl. infographic, pumps, fabricator, deconstructor, supercapacitor, periscope/turret, junction box wiring, health window, CPR, docking) | MI, `fabricators.md`, `wiring.md`, `medical-treatment.md`, `cpr-and-dragging.md`, `docking-port.md` | mostly implemented in `play --sub` |
| Character from a `CharacterInfo` with job items | CI §8, §10 | implemented for the test mode |
| NPC sets for `SpawnAction` | OG §18, EA §6 | outpost NPC creation implemented |
| Writing `config_player.xml` | `settings.md` §8, TU §4.3 | implemented |
| Camera transition | CAM §10 | implemented for the campaign start (check) |
| Pause menu (tutorial row, toggle prevention, Escape chain) | `pause-menu.md` §2, §3.3, §6.1 | spec written; implementation in progress (HANDOFF) |

The tutorial itself adds little code: a game mode, a loader, a per-tick update, the end and
death flows and the icon list. Almost all of the work is in the event system and the UIs above.

---

## 2. Starting a tutorial

### 2.1 The tutorial object

When the Tutorials panel is built (TU §3), one runtime "tutorial" object is created per prefab
and kept as the list entry's data. Creating it:

- completion name `tutorial.<id>`, display name and description texts (TU §2);
- looks up the event prefab named by the prefab's `ScriptedEvent identifier` among all event
  prefabs (EV §11.1: identifier lookup over every `RandomEvents` file). A missing event is not
  an error here; it is reported when the tutorial runs (§2.9);
- per-object runtime state: a *completed* flag (false), a *paused* flag (false), the list of
  tutorial icons (empty), the handles of the state and completion coroutines, the current
  player character (none).

The same object is reused by every start from that list entry and by Restart (§5.4, §6), until
the panel is rebuilt. So the completed flag and the icon list survive between runs of the same
entry (derived; effects in §5.3 and §4.4).

### 2.2 Start (the Start button, Restart, Continue)

1. Open the loading screen with the loader of §2.3 and "wait for a key" on (LS §1, §2.3).
2. Reset the objective list (OH §2.3: clear and rebuild the empty list frame).
3. Door requirement clearing: every door in the **current** item list whose required-item lists
   do not contain a list made only of items named `locked` loses all its required items.
   Because this runs before the loader and the main menu has already unloaded every submarine
   (the main menu unloads all subs when it is selected; Restart and Continue return to the main
   menu first), the item list is empty here and the step has **no effect** (derived; the data
   agrees: the Basics tutorial teaches that the `lockeddoor` door needs an ID card, which would be
   pointless if its requirements were cleared). Abyssal omits the step.

### 2.3 Loader

The loader is a coroutine with two steps (LS §2.3; the screen freezes during step 2).

**Step 1**
1. Load the submarine description from `submarinepath` (content path, TU §1.3;
   `submarine-format.md`).
2. Look up the level generation parameters whose identifier equals `levelparams`
   (case-insensitive). Missing → no parameters (not an error yet).
3. Yield.

**Step 2**
1. Create the session (§2.4) with that submarine and the `tutorial` preset, no missions; attach
   this tutorial object to the session's tutorial mode.
2. Start the round (§2.5).
3. Event manager: clear its active events (a no-op: the round start has just cleared them,
   EV §4.1 step 1; derived) and turn its debug "enabled" switch on (EV §3).
4. Select the game screen.
5. The main submarine (if any) is put into **god mode** (`wall-damage.md` §2: its walls take no
   damage). Every wall structure that belongs to an outpost-type submarine becomes
   **indestructible**.
6. Player character (§2.6). On failure: error to the console, the loader ends with "failure"
   (§2.10).
7. Every door component of every item: "can be welded" := false (§3.4).
8. Start the state coroutine (§2.9).
9. Crew manager: "allow character switch" := the prefab's `allowcharacterswitch`; the crew list
   is hidden without changing the stored preference (CO §4: "auto hide").
10. Starting items filter (§2.7).
11. The loader ends with "success"; the loading screen waits for a key (LS §2.4).

### 2.4 Session and game mode

- Session: a non-campaign single-player session (RF §1 terms): event manager, crew manager in
  single-player mode, the game mode created from the preset, the owned-submarine list holding
  the starting sub (so initial supplies see exactly one owned sub, `initial-supplies.md` §4
  step 2). No save path; nothing is ever saved.
- Preset `tutorial`: identifier `tutorial`, single-player flag true, client build only (name
  text `GameMode.tutorial`). It is reached only through the Tutorials panel; the multiplayer
  mode lists never offer single-player presets (`host-server-menu.md`).
- Game mode start (inside the round start, RF §5.2 step 7): remember the start time; replace the
  session's crew manager with a new single-player crew manager (empty crew); every item that
  exists at that point gets "spawned in a non-player outpost or submarine" := false, so the
  stealing indicator never shows (`item-sprites.md`, CH) and nothing counts as stealing.
- Game mode "paused" = the tutorial object's paused flag (§3.2). Its "update while paused"
  does nothing.
- Game mode per-tick update: the crew manager update (CO), then the tutorial update (§3.1).

### 2.5 Round start

With level parameters found (vanilla):

1. **Biome**: the first biome prefab whose identifier is listed in the parameters' allowed
   biomes; none → the first biome prefab. ("First" is the prefab collection's enumeration order,
   which is a hash-map order in the original; with exactly one match, as in vanilla
   `biomes="coldcaverns"`, the result is defined. Abyssal uses content load order, as it does
   for event sets, EV U1.)
2. **Start outpost**: if `outpostpath` is not empty, its submarine description.
3. **Level data**: seed = `levelseed`, difficulty 0, size factor 0 (width = the parameters'
   minimum width, initial depth = the minimum initial depth, `LG` level data rules), level type
   = the parameters' type, biome from step 1; forced start outpost = step 2.
4. Round start with that level data (RF §5 with the differences below).

Without level parameters (mods only): round start "from a seed": a random level data from
`levelseed` (LG; the mission-dependent branch does not apply, the tutorial has no missions).
There is **no forced outpost** then; the start outpost is a randomly generated one (OG §3.1:
the tutorial mode allows a start outpost on connection levels), and the player spawn of §2.6
will usually fail for lack of a job spawn point.

Differences from the campaign round start of RF §5 (everything else as there):

- §5.1 step 4 extra missions: none. Step 5: the tutorial sub is loaded as the main sub, team 1.
- Level generation (LG): start and end locations are the session's **dummy locations** made from
  the level seed (`random.md` §6.2: two random locations that are required to have an outpost,
  with random factions). Start outpost = the forced one (OG §3.1 step 5: loaded as is, no
  draws). End outpost: the dummy end location always has an outpost, so a random outpost
  **entrance** is generated at the end (OG §3.1 steps 6–8; tutorial outpost files are excluded
  from that choice). Outposts are **not powered up** after generation in tutorial mode (OG §17;
  other modes switch outpost power on). Items attached to outpost walls stay detachable in
  tutorial mode (other modes temporarily forbid detaching them, OG §13,
  `submarine-format.md` §6.4).
- §5.2 step 3: placing the main sub uses **forced docking** (OG §16.2): the sub is docked to the
  start outpost whatever the location says.
- §5.2 step 7: the tutorial game mode start (§2.4); no crew is spawned.
- §5.2 step 9: the objective list is reset again; the event manager round start runs normally
  (EV §4): it **does** select random event sets for the level (non-campaign filter; difficulty
  0; Cold Caverns) and creates their events (§3.5).
- §5.2 step 10 and RF §6.1: no centred start messages (no biome, destination or location
  lines) and no mission messages.
- §5.2 step 11: outpost NPCs are spawned only in outpost-type levels; the tutorial level is a
  connection level, so none (the tutorial outposts have no outpost generation parameters
  anyway). Initial supplies run with no start item set (`initial-supplies.md` §1.2): the
  `Dugong_Tutorial` is manually outfitted and gets nothing; the **Selkie is not**, so in Basics
  it gets the default start items and a placement pass (derived; harmless, the player never
  enters it).
- RF §5.5: no item-relocation box, no diving-suit warning, no initial camera sequence (RF §6.2
  is campaign only); the camera starts at the main sub (no controlled character yet), then
  follows the player once it is created.

### 2.6 Player character

1. **Character info** from the prefab's `CharacterInfo` element (TU §1.4): species
   `speciesname` (default human), job `jobidentifier` (default `assistant`; an unknown job →
   the first job prefab), variant `variant` (default 0). The info is created like any new
   character info (CI: random name, appearance and job skill levels, unsynced); then every
   `Skill` child with a non-empty identifier sets that skill to `level` (CI "set skill level").
   No `CharacterInfo` element → the original fails with an exception at this point; Abyssal
   reports "tutorial `<id>` has no CharacterInfo" and fails the start (§2.10).
2. **Spawn point**: a random waypoint (unsynced pick) that belongs to the level's start outpost,
   is not disabled, has spawn type exactly `Human`, and whose assigned job is exactly the info's
   job. None → console error "a waypoint with the spawn type Human is required" (wording ours),
   failure. Vanilla: each tutorial outpost has exactly one `Human` spawn point with
   `job="assistant"`.
3. **Create** the character at the waypoint's world position, as a local player character
   **without AI** (CI §10.3; seed empty). Team `Team1`. It becomes the controlled character.
   It is **not** added to the crew manager.
4. **Job items** for a non-PvP game (CI §8, items with `GameMode="PvP"` skipped), with no spawn
   point (no ID-card tags from a waypoint). Vanilla assistant: ID card, assistant clothes,
   wrench, screwdriver, headset.
5. **ID card**: the first item with tag `identitycard` in the inventory; none → console error
   "ID card not found", failure. It gets the extra tags `com` and `eng`.

### 2.7 Starting items filter

For every item directly in the controlled character's inventory slots (not items inside
containers): if it has **none** of the prefab's `startingitemtags`, it is unequipped and removed
from the inventory. It is **not** deleted: it stays in the world outside any inventory
(derived; what this looks like is **UNVERIFIED**, T1). Vanilla:

- Basics (`clothing,mobileradio`): keeps the clothes and the headset; removes the ID card (with
  its new `com`/`eng` tags), the wrench and the screwdriver. The tutorial makes the player fetch
  an ID card, a screwdriver and a wrench from the outpost.
- Roles (`clothing,mobileradio,identitycard`): also keeps the ID card.

### 2.8 Order of the start (summary)

Start button → objective list reset → loading screen (frame drawn) → loader step 1 → step 2:
session, round start (level, outposts, sub docked, event manager round start), event manager
enabled, game screen, god mode, indestructible outpost walls, player, weld lock, state
coroutine, crew manager settings, item filter → 100 % → key → game screen runs → the state
coroutine queues the event (§2.9) → the event manager moves it to the active list on its next
update (EV §5.8).

### 2.9 State coroutine (starting the event)

1. Wait (re-checking every 0.1 s) while the loading screen is open, no level is loaded, or the
   level is still generating.
2. No event prefab (§2.1) → console error "no tutorial event defined for the tutorial `<id>`",
   the coroutine ends. The tutorial then runs with nothing happening; the player can only quit.
3. Create an instance of the event prefab with the event manager's round seed (EV §4.2) and put
   it into the manager's **queued** events (EV §5.8: moved to the active list one per tick,
   without set initialisation). If the prefab cannot make an event instance → console error,
   the coroutine ends.
4. Wait until that event instance is finished, then end. (The root events of the vanilla
   tutorials finish early, after triggering their follow-ups; the coroutine has no further
   role. Stopping it, §3.1, §6, §7, does **not** stop any event.)

### 2.10 Start failures (Abyssal)

In the original a failed loader leaves the player on a half-built game screen or a stuck
loading screen (derived). Abyssal follows its round-build error rule (ADR 0021 §6, RF §25): a
failure in §2.3–§2.6 (submarine file missing or broken, no level, no spawn point, no ID card,
no `CharacterInfo`, a panic) shows the error, drops the session and returns to the main menu.
The error box is the round-build error box of ADR 0021 §6 (its one Abyssal string, in every
language, `AGENTS.md` §6); no new string is needed. A missing event (§2.9 step 2) is reported
but the round keeps running, as in the original.

---

## 3. Running

### 3.1 Per-tick tutorial update

Runs in the game mode update (GLP §2.1) of every unpaused tick, and also while the game is
paused by tutorial content (§3.2). If there is a current player character:

1. If its oxygen amount is below 1, set it to 1 (`character-health.md` §9.2: `oxygenlow` is
   capped at 99, so the player can black out but never suffocate).
2. If it is dead → start the death flow (§6). (The death flow clears the current character in
   its first step, which runs in the same tick, so it starts once; derived from the coroutine
   order, GLP §1.6.)
3. Else if no character is controlled (completion §5.1, a camera transition, the console's
   free camera): stop the state coroutine; if no completion has been started, allow the pause
   menu again; clear the running tutorial content (§3.2: "content running" := false, the info
   box reference dropped).
4. Else the current player character := the controlled character. So with character
   switching (Roles), the tutorial follows whichever character the player controls: oxygen
   floor and death detection apply to it.

### 3.2 Pausing

The game is paused (GLP §1.4) while any of: the debug console is open or paused, the pause menu
or the settings menu is open, **tutorial content is running** (the obsolete info box or video of
§4.6 is open), or the game mode is paused (the end message box of §5.2 is open).

While paused by tutorial content, the game screen is not updated but the video player and the
game mode update (crew manager and §3.1) still run each tick. While paused for other reasons
only the camera may move (GLP §1.4). Coroutines run while paused (their waits count real
time), so the completion and death sequences keep their timing.

In vanilla only the pause menu, the settings menu, the console and the end message box can
pause a tutorial (no info box or video is ever opened).

### 3.3 Event actions and conditions used by the vanilla tutorials

`TutorialEvents.xml` defines 148 scripted events (38 Basics, 110 Roles) and no event sets: the
tutorial events are reached only through the tutorial prefab and `TriggerEventAction`. Every
`TriggerEventAction` target exists; only the two root events are never triggered by another
event. Action usage (element name → spec section; count):

| Action | EA | Count | Notes for tutorials |
|---|---|---|---|
| `ConversationAction` (+ `Option`) | §5 | 131 (138 options) | no speaker tag; `eventsprite` `captain`, `Receptiondude`, `Instructor` |
| `MessageBoxAction` | §11.4 | 216 | always the Tutorial style (§4.2); `type`: create, close ×97, connectobjective ×1, clear ×1 |
| `EventObjectiveAction` | §11.2 | 185 | types add, complete, completeandremove, remove; never `Trigger` |
| `TagAction` | §9.25 | 316 | criteria `player`, `itemtag`, `itemidentifier`, `humanprefabidentifier`, `hullname`, `structurespecialtag` |
| `TutorialHighlightAction` → `HighlightAction` | §11.3 | 88 | legacy name |
| `UIHighlightAction` | §11.6 | 39 | ids and order highlights (§4.4) |
| `InventoryHighlightAction` | §11.5 | 51 | |
| `TutorialIconAction` | §10.33 | 10 | |
| `TutorialCompleteAction` | §10.32 | 6 | §5 |
| `CheckConditionalAction` | §9.2 | 57 | conditionals listed below |
| `CheckItemAction` | §9.9 | 72 | one with a `Conditional condition="lte 0"` child |
| `CheckAfflictionAction` | §9.1 | 17 | |
| `CheckSelectedAction` | §9.16 | 13 | |
| `CheckOrderAction` | §9.14 | 5 | |
| `CheckConnectionAction` | §9.3 | 2 | |
| `CheckObjectiveAction` | §9.13 | 2 | |
| `SpawnAction` | §6 | 67 | NPC sets `tutorialnpcs`, `outpostnpcs1`; species `mudraptor`, `mudraptor_passive`, `husk`; items into inventories |
| `StatusEffectAction` | §10.21 | 38 | properties below |
| `AfflictionAction` | §10.2 | 15 | |
| `GodModeAction` | §10.9 | 16 | |
| `NPCChangeTeamAction` | §10.13 | 30 | teams `1` and `3` as numbers |
| `NPCWaitAction`, `NPCFollowAction`, `NPCOperateItemAction` | §10.16, §10.14, §10.15 | 46, 7, 5 | |
| `TeleportAction` | §10.22 | 9 | |
| `RemoveItemAction` | §10.18 | 1 | |
| `TriggerAction` | §7 | 32 | |
| `TriggerEventAction` | §10.30 | 151 | |
| `WaitAction`, `Label`, `GoTo` | §3 | 157, 98, 122 | |

Properties and conditionals read or written (the property registry must expose them on the
owners shown; `status-effects.md` §16.9 and `conditionals.md` §11 list most of them already):

- Character: `IsAssistant`, `IsCaptain`, `IsEngineer`, `IsMechanic`, `IsSecurity`, `IsMedic`
  (job tests; `IsMedic` = the job identifier contains `medicaldoctor`; `IsSecurity` = any of
  the security jobs `securityofficer`, `vipsecurityofficer`, `outpostsecurityofficer`,
  `ai-human.md` §6.9), `IsDead`, `Anim`
  (current animation, compared with `CPR`).
- Item: `ConditionPercentage`, `InWater`, `WorldPositionX`, `Tags` (written as a whole list),
  `Indestructible`, `condition` (on contained ammo).
- Structure: `Indestructible` (written; walls tagged `leak`).
- Door: `IsOpen` (read and written), `IsJammed` (written).
- Reactor: `PowerOn`, `AutoTemp` (read and written), `Temperature`, **client-only**
  `IsInfographicVisible` (read) and `TriggerInfographic` (written; §4.5).
- PowerTransfer: `Voltage`. PowerContainer: `ChargePercentage`. Pump: `IsOn`, `MaxFlow`.
  WaterDetector: `WaterDetected`. `IsOn` is also written on the hidden `tutorialbatterycontroller`
  item (whichever of its components has the property).
- Sonar: `CurrentMode` (`Active`), `UseDirectionalPing`, `UseAutoDocking` and `Zoom` (written).
- Steering: `AutoPilot` (read and written), `MaintainPos`, `DisableControls` (written).
- DockingPort: `Docked`, `AnotherPortInProximity`, `AtEndExit` (the port's sub is docked to the
  level's end outpost).
- Fabricator: `SkillRequirementMultiplier` (read and written), `FabricationSpeed` (written),
  `IsActive`, **client-only** `SelectedItemIdentifier` (the selected recipe's target item).
- ItemContainer: `Locked`, `KeepOpenWhenEquipped` (written).

Input names used by `CloseOnInput`: `Right`, `Down`, `Run`, `Aim`, `Shoot`, `Select`, `Use`,
`CrewOrders`, `Command` (`key-bindings.md`).

UI element ids used by `UIHighlightAction`: `RepairButton`, `PumpSpeedSlider`,
`PassiveSonarIndicator`, `ActiveSonarIndicator` (spelled `activeSonarIndicator`; the parse is
case-insensitive), `SonarModeSwitch`, `DirectionalSonarFrame`, `SteeringModeSwitch`,
`MaintainPosTickBox`, `AutoTempSwitch`, `PowerButton`, `FissionRateSlider`,
`TurbineOutputSlider`, `CloseButton`, `DeconstructButton`, `RechargeSpeedSlider`, `CPRButton`,
`MessageBoxCloseButton`; order highlights `operatereactor`/`powerup`, `fixleaks`,
`repairelectrical`, `repairmechanical`, `operateweapons` with order target tag `bottomcoilgun`;
entity highlights `antidama1`, `antinarc`, `antibleeding2`, `antipsychosis` (MI §2.8 assigns
the ids; the entity highlights find the treatment suggestions of the health window).

Data checks done for this spec: every text key used by the tutorial events (349: conversation
and option texts, message box texts and objective tags, objective identifiers) exists in the
English texts; every item tag, item identifier, hull name and structure special tag named by a
`TagAction` exists in the tutorial submarines; every UI style named by `iconstyle`
(`GUINotificationButton`, `GUITutorial*Description`, `GUITutorialCommand*`) and
`CampaignInteractionIcon.Talk` exists in `style.xml`.

### 3.4 Restrictions and world tweaks

| What | Where | Effect |
|---|---|---|
| Main sub god mode | §2.3 step 5 | the player sub's walls take no damage |
| Outpost walls indestructible | §2.3 step 5 | events switch single walls back (`leak` walls) and forth |
| Doors cannot be welded | §2.3 step 7 | welding tools do not raise a door's stuck value (`repair-tool.md`) |
| Oxygen floor 1 | §3.1 | no suffocation of the controlled character |
| No item deterioration | `Repairable` | items never deteriorate on their own in tutorial mode (`repair.md` §4.1); the damage the tutorials need is in the sub/outpost files or made by events |
| No outpost power-up, detachable wall items | §2.5 | |
| Character switching | §2.3 step 9 | Basics: off; Roles: on (`allowcharacterswitch="true"`) |
| Crew list hidden at start | §2.3 step 9 | can be opened with the `CrewOrders` input |
| No bot small talk | `disablebotconversations` (default true, both vanilla tutorials) | the crew manager's random NPC conversations do not run (`ai-human.md`) |
| Tab menu refused | session | the tab menu key/button never opens the tab menu in tutorial mode (`tab-menu.md`) |
| No hints | hint manager | hints are shown only in campaign and mission modes |
| No stealing | §2.4 | |
| Event-made restrictions | events | locked reactor container, disabled steering controls, jammed doors, god-mode NPCs, doors opened by script, etc. (§10) |

There are no "forced orders": the Roles captain path checks that orders were **given**
(`CheckOrderAction`), it does not force them.

### 3.5 Random events

The event manager runs normally besides the tutorial events (§2.5): the sets chosen at round
start can start when their conditions hold (EV §5), so monster events of the Cold Caverns
difficulty-0 sets may happen, typically while the Roles captain drives to the end outpost
(derived; **UNVERIFIED**, T3). Music intensity comes from the same manager (§8).

---

## 4. Tutorial UI

### 4.1 Objective list

The top-right objective list of OH, fed by `EventObjectiveAction` and by `MessageBoxAction`
with an `objectivetag` (EA §11.2, §11.4). Reset at the start (§2.2) and at the round start. The
death flow and quitting close the running content but do **not** clear the list (§6). A
message-box objective row is clickable and re-opens its message box (OH §3.1).

### 4.2 Tutorial message boxes

Every vanilla `MessageBoxAction` uses the default style `Tutorial`. Such a box (GL §10.10 gives
only the shared parts; the in-game/tutorial layout is specified here):

**Frame and layout** (types `InGame` and `Tutorial` share it):
- The full-canvas outer frame uses style `GUIMessageBox.Tutorial`: fully transparent (no dimming)
  and not focusable, so the game stays playable under it.
- Inner frame: width = default message-box width × 1.5 (GL §10.10; 600 px at 1920×1080),
  anchored `TopCenter`, styled by the style's `GUIFrame` child (vanilla: the sliced
  `GUIMessageBox.InGame` sprite, colour white, text colour 228,217,167).
- Inside, a horizontal layout group of 98 % × 95 %, centred, child anchor `CenterLeft`, stretch,
  relative spacing 0.02:
  1. icon (only when `iconstyle` is not empty): an image of 20 % × 95 % with that UI style,
     scaled to fit (vanilla `GUINotificationButton`, or a role/command picture);
  2. content: a vertical layout group, 65 % wide (85 % without an icon) × 100 %, spacing 0;
     a header text block (full width, wrapped, colour `TextColorBright`, minimum height = its
     own height; vanilla headers are always empty), then, if the body text is not blank, a
     body text block (rich text, wrapped, alignment `TopLeft`, fixed to its measured size,
     height at most the screen height); with an empty header the content's child anchor is
     `Center`;
  3. close-button holder (unless `hideclosebutton`): 15 % × 100 %, unstyled; in it a button of
     30 % × 50 %, centred, style `UIToggleButton`, user data "message box close button"
     (EA §11.6). (Its maximum size is computed from the button's y position instead of its
     height; with the box still off-screen that limit is never reached; derived, no visible
     effect.)
- Height, when no size is given: h = header height + body height; inner frame height =
  h + trunc(50 × UI y scale); content height = h.

**Text**: header = text lookup of `header` with the literal as fallback; body = text lookup of
`text` (literal fallback), `[InputType.X]` placeholders replaced by the bound keys **with colour
highlighting** (`texts.md`), as rich text.

**Position and animation** (per update while the box is the shown one, below):
- Opening: the inner frame's offset goes from (0, screen height) (below the screen) to the
  resting position (0, `InventoryAreaLower.y` − inner height − 20 × GUI scale) (CH §2) along
  smoothstep(open state), open state += 2 × Δt, capped at 1 (0.5 s).
- Closing: open state keeps growing by 2 × Δt; offset = smoothstep(resting, (screen width,
  resting y), open state − 1) with the argument clamped to [0, 1]; at open state ≥ 2 the box is
  removed. Smoothstep as in CAM §10.1.
- Quirk: a box closed before it finished opening jumps to the resting position and stays there
  until open state reaches 1, then slides out; a box closed while it was still waiting in the
  queue (below) shows at the resting position for 0.5 s once it becomes the shown box, then
  slides out (derived; **UNVERIFIED** T2).

**Queueing**: only the first open box of each message-box type is shown and updated (GL §10.10).
Tutorial boxes therefore appear one at a time in creation order; the next one starts sliding in
when the previous has been removed. Boxes of other types (conversation dialogs, in-game boxes)
are shown at the same time. Auto-close conditions are only checked for the shown box.

**Closing**:
- Tutorial boxes never close by timeout (unlike `InGame`, 15 s).
- The auto-close condition of `MessageBoxAction` (EA §11.4 table: input held, item selected,
  item picked up, item equipped, room left, room entered), checked each update while not
  closing; when it fires the box closes and its inner frame flashes green (GL §4.5).
- The close button (click), or a key: if the `Use` binding is not a mouse button, `Use`;
  otherwise if `Select` is not a mouse button, `Select`; otherwise no key. The key works only
  when the box is fully open and not closing; it presses the button and flashes it green. The
  button's tooltip is the text `Close` followed by ` ([InputType.<key>])` with the placeholder
  expanded. No key → no tooltip.
- `MessageBoxAction type="close"` closes every open box with that tag (shown or queued);
  `type="clear"` drops **all** message boxes at once, without animation (EA §11.4).

### 4.3 Conversations

Instructor and receptionist dialogs are `ConversationAction`s without a speaker tag (EA §5):
the conversation dialog with the event sprite as portrait, options as buttons. They do not pause
the game. `endconversation="true"` closes the dialog after the option; options without it chain
into the nested conversation.

### 4.4 Highlights and icons

- **Entities** (`TutorialHighlightAction`): orange external highlight on items, orange tint on
  structures (white when switched off), a highlight flag on characters (EA §11.3; drawing in
  `item-sprites.md`, `character-rendering.md`).
- **Inventory slots** (`InventoryHighlightAction`): pulsing orange slot borders (EA §11.5,
  `inventory-hud.md`). An empty `itemidentifier` highlights empty slots (used to show where to
  put a fuel rod, ammo or an oxygen tank).
- **UI elements** (`UIHighlightAction`): orange flash of the matching component added to the GUI
  update list in that frame (EA §11.6); the vanilla tutorials repeat these inside their wait
  loops, so the flash repeats while the player has the interface open.
- **Tutorial icons** (`TutorialIconAction`): the tutorial object keeps a list of (entity, style)
  pairs. The character HUD draws each pair as an interaction icon (CH §11.6: indicator sprite
  of the style, visible range 500…∞ in the same hull, else 100…∞, alpha by distance, the
  character's title as label; not drawn for dead or incapacitated characters or removed
  entities). The list belongs to the tutorial object (§2.1), so it survives Restart; the stale
  entries refer to removed entities and draw nothing. The vanilla `type="clear"` lines have no
  target and do nothing (EA §10.33, E2), so the instructor's Talk icon stays for the whole run.

### 4.5 Reactor infographic

Writing `TriggerInfographic` = true on the reactor (Roles engineer path) makes the reactor
interface open its infographic overlay the next time its HUD updates while its frame is
visible, then clears the flag (MI §5.6). `IsInfographicVisible` is true while the overlay exists
and is visible; the overlay closes with its close button (`closeinfographic`) or when the
controlled character deselects the reactor. The event highlights the overlay's close button
(`CloseButton`) until it is closed.

### 4.6 Obsolete info box and video panel

Reachable only through `EventObjectiveAction type="Trigger"`, which no vanilla content uses.
Kept for mods; Abyssal must parse it and behave as below without a video decoder (§9).

- The info box (OH §6, EA §11.2): opening it sets "content running" (the game pauses, §3.2) and
  clears any item being dragged. OK closes it. Without autoplay: OK adds the segment to the
  objective list (if its objective text is not empty) and ends the content; a `Video` button
  opens the video panel. With autoplay: OK opens the video panel; the segment is added when the
  video panel stops.
- The video path: the segment's `VideoFile` is split into a folder and a file name, and the
  player then concatenates the two **without a separator** (derived quirk: a file in a
  subfolder, e.g. `Content/Tutorials/x.webm`, is looked up as `Content/Tutorialsx.webm` and never
  found; only a bare file name relative to the game folder can work).
- Missing file → console error "No video found at: …", the panel stops at once and runs its
  stop callback (autoplay: the segment is added and the content ends; otherwise nothing, the
  info box stays open).
- Video panel (when a file is found): full-screen background black at alpha 0.8; a frame
  (`InnerFrame`) with the video at 55 % of the screen width, 16:9, border 20 × GUI scale; with
  text settings (autoplay) a text frame below it with the title (segment id text, large font,
  colour 253,174,0), the body text wrapped to half the video width, the objective title
  `Tutorial.NewObjective` and the objective text in green (4,180,108), and an `OK` button
  (120 × 30 × GUI scale) at its bottom right; without text settings a `Back` button at the
  video frame's top left. Either button stops the video and runs the stop callback. The video
  starts playing on load and is updated while the game is paused by the content.
- Clicking an info-box row in the objective list replays the video (autoplay) or reopens the
  text box (otherwise), only when no content is running.
- Escape while content runs (`pause-menu.md` §2 case 5): a playing video is stopped **without**
  its stop callback; otherwise an open info box is closed **with** its callback. Quirk
  (derived): with autoplay, Escape during the video leaves "content running" set with nothing
  on screen, so the game stays paused and every further Escape is consumed by case 5 (a soft
  lock). It cannot happen without video support (no video ever plays, §9).

### 4.7 Other HUD differences

The character HUD, crew list, command interface, chat and inventory are the normal ones (CH,
CO, `chat.md`, `inventory-hud.md`). In tutorial mode: the tab menu never opens (§3.4), no
hints (§3.4), no centred round-start messages (§2.5), the crew list starts hidden.

---

## 5. Completion

### 5.1 Completion sequence

`TutorialCompleteAction` (EA §10.32), when the session's game mode is the tutorial mode, starts
the completion coroutine of the tutorial object (in any other mode it does nothing). The
coroutine:

1. Waits while the pause menu is open.
2. Blocks the pause menu toggle; clears the controlled character's inputs; no character is
   controlled from now on (the camera becomes the free camera, CAM §3.1; §3.1 step 3 runs every
   tick from here). If no character was controlled at this moment the original throws and the
   coroutine dies silently (console error); Abyssal treats it as "no character to clear" and
   continues.
3. Waits 4 s (real time, also while paused).
4. End message (§5.2) if the prefab's end type is `Restart`, or `Continue` with a
   `nexttutorial` that names an existing tutorial prefab; then waits until a button was pressed.
   Otherwise no message; the end action is "return to the main menu".
5. Starts the end camera transition (§5.3) and, **at the same moment**, marks the tutorial
   completed (§5.3).
6. Waits until the transition has finished.
7. Stops the tutorial (§7.2), then runs the end action (§5.4).

### 5.2 End message box

- While it is open the tutorial's paused flag is set, so the game is paused (§3.2).
- A default-type message box (GL §10.10: centred, dimmed background) with an empty header, the
  body text `tutorial.<id>.completed` (TU §2) and two buttons:
  - first: `restart` when the end type is Restart (or Continue without a valid next tutorial —
    not reachable, see step 4), `campaigncontinue` when there is a next tutorial;
  - second: `pausemenuquit`.
- First button: end action := restart this tutorial, or "return to the main menu and start the
  next tutorial"; close the box; clear the paused flag.
- Second button: close the box; clear the paused flag (end action stays "main menu").
- Enter does nothing (no default action).

Vanilla: Basics → `campaigncontinue` (next `roles`) / `pausemenuquit`; Roles → `restart` /
`pausemenuquit`.

### 5.3 End transition and storage

- Camera transition (CAM §10.1) with the main sub as target, start = the current camera
  position (no start alignment), end = the centre of the sub's borders, wait 0, pan 3 s, fade
  to black over the last 10 % (default), no LOS fade-in, zoom from the current zoom to 0.5,
  default interrupt and control rules (control is already removed). It stops any other running
  transition.
- Completed: if the tutorial object's completed flag was false, it becomes true, the completion
  name is added to the completed set and the player config is saved at once (TU §4.4). If the
  flag was already true (same list entry completed earlier in this menu instance, or a
  Restart), nothing is added or saved (derived).

### 5.4 End actions

- **Main menu**: select the main menu screen (it unloads all submarines; the session object is
  not cleared in the original, Abyssal drops it, ADR 0021 `Quit`). The pause-menu block is
  lifted. Open message boxes are not closed by this path (derived; see T5).
- **Restart**: drop every open message box; return to the main menu; start the same tutorial
  object again (§2.2).
- **Next tutorial**: return to the main menu; create a new tutorial object for the next prefab
  and start it (§2.2). Message boxes still open from the finished tutorial are **not** dropped
  and appear again in the next one (derived; **UNVERIFIED** T5).

The main menu is selected for at most one tick before the loading screen covers it (derived).

---

## 6. Death

Triggered by §3.1 step 2 (the current player character is dead):

1. Block the pause menu toggle; no character is controlled; the current player character is
   cleared (so the update stops); stop the tutorial (§7.2: the state coroutine and the running
   content; **the scripted events keep running**, the objective list stays).
2. Wait 3 s.
3. Default-type message box: header `Tutorial.TryAgainHeader`, body `Tutorial.TryAgain`, buttons
   `Yes`, `No`.
   - `Yes`: Restart (§5.4) and close the box.
   - `No`: return to the main menu (§5.4 "main menu") and close the box.

The camera after death is the single-player free camera (CAM §3.1; no death prompt, no
spectating). The character's death sound plays as usual (§8). There is no other failure: the
vanilla tutorials have no failing objectives and no time limits.

Quirk (derived): if the player dies after `TutorialCompleteAction` (e.g. the Basics mudraptor
during the 4 s wait), both flows run: the try-again box appears 3 s after death and the
completion sequence continues with its own box and transition. Abyssal reproduces this.

---

## 7. Quitting

### 7.1 Pause menu

The pause menu of a tutorial (`pause-menu.md` §6.1, row "tutorial") has: the bug-report
button, `PauseMenuResume`, `PauseMenuSettings`, and `PauseMenuQuit` with the verification
prompt `PauseMenuQuitVerification` (`Yes`/`No`). There is **no** retry or restart entry (that
exists only in the single-player campaign) and no save entry. The pause menu cannot be opened
during the completion sequence and after death (toggle prevention, `pause-menu.md` §3.3).

### 7.2 Quit and "stop the tutorial"

Quit (pause menu, or closing the game): the round counts as interrupted (no achievements, no
save); the tutorial is stopped; every message box is dropped; the main menu is selected; the
session is dropped. Nothing about the tutorial is stored.

"Stop the tutorial" = stop its state coroutine; tutorial content off (§3.2), the info box
dropped, the video player's video released. It does not touch events, objectives or icons.

---

## 8. Sounds and music

The tutorial adds no sound of its own. What the player hears:

- Conversations: no sound of their own (EA §5.10); option buttons play the UI `Select` click
  (AU §4).
- Tutorial message boxes: no sound when they open or close (GL §10.10). Clicking the close
  button plays `Select`; closing with the `Use`/`Select` key plays nothing (the key path calls
  the button's action directly; derived). Auto-close plays nothing.
- Objective list: rows are silent; clicking a message-box row plays `Select` (OH §5).
- Highlights, icons, the infographic: silent.
- Obsolete info box: `UIMessage` when it opens (OH §6). Video panel: the video's own audio
  track (none without video support, §9); buttons `Select`.
- End message box, try-again box, pause menu: button clicks `Select`.
- Character and world sounds as everywhere (`world-audio.md`), e.g. the death sound, monster
  sounds, machine sounds of the interfaces the tutorials teach.
- Music: the normal in-game music choice (WA §14): the tutorial level is a connection level, so
  no outpost music; intensity music from the event manager; monster music when a hostile monster
  with its own music is near (Basics end: mudraptor; Roles security: the husk; the passive
  mudraptor counts only if its AI attacks humans or rooms, WA §14.1). No music override. The
  loading screen keeps the menu music running (LS §9).

---

## 9. Videos

- The original's tutorial video support is the obsolete info-box path of §4.6. In 1.15.40.0 no
  content uses it: no `EventObjectiveAction type="Trigger"`, no `VideoFile`, no `AutoPlayVideo`
  anywhere in `Content`, and the install has no tutorial video files. The install's only videos
  are the splash screens (`Content/SplashScreens/*.webm`, not played by Abyssal, LS §10), the
  campaign ending video (`Content/SplashScreens/Ending.webm`) and the Home & Harbor ending video
  (`DLC/Home & Harbor/Content/Video/DLC_end_video.webm`).
- So **vanilla tutorials need no video decoder**. `ARCHITECTURE.md` §5 lists "tutorial videos"
  as a reason for a later video ADR; that reason no longer applies to 1.15.40.0 (cross-spec
  finding).
- Video playback exists (ADR 0022, `video-playback.md` §9 for the panel's playback rules;
  2026-12-21). The video panel is implemented (`abyssal_ui::hud::events::video_panel`,
  viewable with `abyssal play --video-panel <FILE> [--video-panel-text]`); the simulation
  sends the `Trigger` segment to the client (`EventUi::InfoBox` with `VideoFile`,
  `AutoPlayVideo`, size). The info box itself (§4.6 first bullet) is not built yet: the
  submarine view reports it once as not drawn, so a mod's `Trigger` segment currently shows
  nothing and adds no objective row.

---

## 10. Vanilla walkthroughs

Conventions: `E:x` = scripted event `x` (prefix `tutorial_` omitted); "box" = a tutorial message
box (§4.2) with its text key; "obj" = an objective row with its id (and text key if different);
"⇒ E:y" = `TriggerEventAction`; "wait for" = a check-and-loop (`Label`/`WaitAction`/`GoTo`), the
loop period in brackets. Text keys starting `tutorial.basics.` are shortened to `b.` and
`tutorial.roles.` to `r.`. All objective ids/text keys exist (§3.3).

### 10.1 Basics (`basic`)

Setting: Selkie docked to `BasicsTutorial.sub`; the player is an assistant with the five skills
at 50, wearing clothes and a headset only (§2.7). Everything happens in the outpost.

1. **E:basic_1** (root): wait 1 s; spawn the instructor (`outpostnpcs1` / `captain`, tag
   `tutorial_instructor`, at spawn point `instructorspawn` in the outpost), god mode on, made to
   wait (priority 100); conversation `b.message.1` → `.2` → `.3` → `.4` (sprite `captain`, one
   option each, the last `tutorial.continue` ends it); box `b.wasd` (closes when `Right` is
   held); ⇒ E:basic_2.
2. **E:basic_2**: ⇒ E:basic_3 (runs in parallel); ⇒ E:basics_objective1; box `b.looking` (tag
   `closepressbutton`); wait until the player is within 40 of the `tutorialbutton`; then 3 s
   later, and every 33 s after that, while the `firstdoor` door is still closed: close and
   re-create box `b.cursor` (tag `closereachdispenser`). The event ends once the door is open.
   - **E:basics_objective1**: obj `tutorial.basics.objective1`; highlight the button; wait for
     the first door to be open (1 s) → close `closepressbutton`, complete-and-remove the obj,
     unhighlight, **drop all message boxes**.
3. **E:basic_3**: wait until within 240 of the `iddispenser`; close `closereachdispenser`; box
   `b.obtain` with obj `objective2` (`b.objective2`, tag `closeonobtain`); ⇒ E:basics_objective2,
   E:basic_4, E:basic_5, E:basic_stairs, E:basic_sprint.
   - **E:basics_objective2**: highlight the ID card in the dispenser (`identitycard` tag); wait
     for the player to hold an item tagged `identitycard` (0.5 s) → close the box, unhighlight,
     complete `objective2`, obj `tutorial.basics.objective3`, highlight the `lockeddoor` door,
     ⇒ E:basics_objective3 (wait for that door open → close `closeonopen`, unhighlight,
     complete).
   - **E:basic_4**: within 40 of the locked door, 3 s later, if it is still closed: box
     `b.lockeddoor` (tag `closeonopen`).
   - **E:basic_stairs**: near the `stairsdown` structure (90): remove `objective2` and
     `objective3`; box `b.stairsusage` (closes on `Down`).
   - **E:basic_sprint**: near the `sprint` structure (90): box `b.sprint` (closes on `Run`, tag
     `close_reachjb`).
4. **E:basic_5**: within 120 of the `screwdrivercontainer`: close `close_reachjb`; box `b.repair`
   (closes when the container is selected; tag `closein5`); box `b.containers` with obj
   `objective_opencontainer` (`b.objective_screwdrivercontainer`); ⇒ E:basic_closepopupin5s
   (closes `closein5` after 10 s — the name says 5); ⇒ E:basic_screwdriver1.
   - **E:basic_screwdriver1**: highlight the container; every 1 s: if the container is selected
     → complete `objective_opencontainer`, box `b.popup.obtainitems` with obj
     `objective_obtainscrewdriver` (`b.objective4`), ⇒ E:basic_screwdriver2; else if the player
     already has a screwdriver → complete, unhighlight, ⇒ E:basic_equip.
   - **E:basic_screwdriver2**: every 1 s pulse the screwdriver slot in the container; when the
     player has a screwdriver → close, box `b.popup.deselect` (tag `closeon_deselectcontainer`),
     complete `objective_obtainscrewdriver`, unhighlight, ⇒ E:basic_equip.
5. **E:basic_equip**: wait until the player has nothing selected (0.5 s) → close the deselect
   box; box `b.equip`; pulse the screwdriver slot until it is equipped (0.5 s) → close,
   ⇒ E:basic_jbplayerhurt and E:basic_6.
   - **E:basic_jbplayerhurt**: when the player has any burn (≥ 0.01; electrical shock from the
     junction box): box `b.repairouchie` (tag `closeonrepair`).
6. **E:basic_6**: ⇒ E:basic_weldingtool; box `b.repair2` with obj `objective5` (closes when the
   `tutorialjb` junction box is selected); highlight the junction box; every 0.5 s: flash the
   repair button; if burns ≥ 50 heal 100 burn; when the junction box condition > 60 %: close
   `closeonrepair`, task display 1 shows `tutorial.roomcompleted`, complete `objective5`,
   unhighlight, box `b.waitdrain` with obj `objective6` (tag `closedooropen`),
   ⇒ E:basics_objective6 (wait for the `jbdoor` door open → close, complete `objective6`).
7. **E:basic_weldingtool**: within 70 of the `weldingtoolholder`: remove objectives
   `objective_opencontainer`, `objective_obtainscrewdriver`, `objective5`, `objective6`; box
   `b.weldingtool` with obj `objective7` (closes on picking up a `weldingequipment` item);
   ⇒ E:basic_weldingtool2 (highlight holder and tool; pulse the welding tool slot; when the
   player has a welding tool → unhighlight, complete `objective7`, ⇒ E:basic_weldingfuel and
   E:basic_7).
8. **E:basic_weldingfuel**: highlight the fuel container and tanks; box `b.weldingfuel` with
   obj `objective_weldingfuel` (closes on picking up `weldingfueltank`); pulse the slot; when the
   player has a tank → close, unhighlight, complete, ⇒ E:basic_equipweldingtool.
   - **E:basic_equipweldingtool**: box `b.equip` with obj `objective_equipweldingtool`
     (`b.objective_weldingtoolequip`, closes on equipping `weldingequipment`); every 1 s: if the
     welding tool is equipped → complete, ⇒ E:basic_insertweldingfuel, done; else if the tool
     already holds a tank → close the fuel boxes, ⇒ E:basic_ladder.
   - **E:basic_insertweldingfuel**: box `b.insertweldingfuel` with obj
     `objective_fillweldingtool` (`b.objective_weldingtoolfill`); pulse tool and tank slots; when
     the tool contains a tank → complete, close, ⇒ E:basic_ladder.
   - **E:basic_ladder**: 2 s; remove `objective7`, `objective_weldingfuel`,
     `objective_equipweldingtool`, `objective_fillweldingtool`; highlight the `weldingladder`;
     box `b.ladders` (closes on `Down`).
9. **E:basic_7**: within 250 of the `weldingsensor`: box `b.aimandfire` with obj `objective8`
   (closes on `Aim`); ⇒ E:basic_8; 5 s later unhighlight the ladder.
   - **E:basic_8**: unhighlight the ladder; highlight the `leak` wall and make it destructible;
     box `b.holdaim2` (closes on `Shoot`); every 1 s: when the `weldinghatch` is open → task
     display 2 shows `tutorial.roomcompleted`, unhighlight the wall, indestructible again,
     complete `objective8`, ⇒ E:basic_9 and E:basic_divingsuit.
10. **E:basic_9**: within 250 of the outpost's `divingsuitcontainer`: remove `objective8`; obj
    `tutorial.basics.objective9`; highlight the cabinet; box `b.divingsuits` connected to that
    objective (`type="connectobjective"`: the existing row becomes clickable, EA §11.4; tag
    `closeonequip`).
    - **E:basic_divingsuit**: pulse the suit slot; when the player has a diving suit →
      unhighlight, close, complete obj 9, box `b.nooxygen` with obj `objective10` (tag
      `closeonoxygen`), ⇒ E:basic_oxygen1.
    - **E:basic_oxygen1**: highlight the outpost's oxygen tanks (`oxygensource`); pulse tank
      slots in the refiller and in the inventory and the suit; when the outpost's diving suit
      (`deepdiving`) contains an `oxygensource` → close, unhighlight, complete `objective10`,
      ⇒ E:basic_oxygen2, E:basic_10, E:basic_11.
    - **E:basic_oxygen2**: when `oxygenlow` ≥ 10: boxes `b.oxygen` (tag `closein5`) and
      `b.oxygen2` (tag `closein10`), closed by E:basic_closepopupin5s (10 s) and
      E:basic_closepopupin10s (20 s).
11. **E:basic_10**: spawn a wrench into the `wrenchcontainer`; within 180 of it: highlight it;
    box `b.righttool` with obj `objective11` (closes when the container is selected); box
    `b.wrenchrepair` with obj `objective12` (closes on equipping `wrenchitem`);
    ⇒ E:basics_objective11 (pulse; player has a wrench → unhighlight, complete `objective11`);
    keep pulsing the wrench slot every 0.5 s until it is equipped.
12. **E:basic_11**: within 180 of the `pumpleft`: highlight; ⇒ E:basics_objective12 (every 0.5 s
    flash the repair button; pump condition > 50 % → unhighlight, complete `objective12`,
    ⇒ E:basic_12).
13. **E:basic_12**: within 200 of the `pumpright`: remove objectives 9–12; highlight; box
    `b.interact2` with obj `objective13` (closes on `Select`); box `b.puzzle` (tag
    `closeonwaterreachlamp`); ⇒ E:basics_objective13 and E:basic_end; after 30 s and once within
    600 of the pump: box `b.puzzlehelp` (same tag).
    - **E:basics_objective13**: every 0.5 s flash the pump speed slider; when the `puzzlelight`
      is in water → close the puzzle boxes, obj `tutorial.basics.objective14`, unhighlight,
      complete `objective13`.
14. **E:basic_end**: within 300 of the `mudraptordoor` → ⇒ E:basic_end2: 0.5 s; remove
    `objective13` and objective 14; conversation `b.endmessage.1` → `.2` (sprite `captain`);
    on the last option: spawn a `mudraptor` at the outpost's `mudraptorspawn`, wait 2 s,
    **`TutorialCompleteAction`** → §5 with the Continue end message (next `roles`).

### 10.2 Roles (`roles`)

Setting: `Dugong_Tutorial` docked to `TutorialOutpost.sub`; the player is an assistant with the
five skills at 10, keeps the ID card; character switching on. The engineer, mechanic, security
and medic paths happen in the outpost; the captain path drives the Dugong to the end outpost.

**Common part**

1. **E:roles_start** (root): spawn the receptionist (`tutorialnpcs` / `receptiondude`, tag
   `tutorial_reception`, spawn `receptionspawn`), seat it at the `receptionchair` (operate its
   controller), god mode; spawn the five trainees (`captaintrainee`, `engineertrainee`,
   `mechanictrainee`, `securitytrainee`, `medictrainee`) at `traineespawn1`–`5`, each made to
   wait; 1 s; conversation `r.message.1` (sprite `Receptiondude`) with three branches: the full
   intro (`.2` → `.3` → `.4` → `.5` → `.6a` → `.6b` → `.6c` → `.6d`), a shorter one (`.2` → 
   `.3_skip`), or `tutorial.skiptotutorial`; each ends with box `r.popup.moveright` (no close
   button; closes when leaving the room `roomname.reception`) and ⇒ E:roles_1.
2. **E:roles_1**: within 200 of the outpost hull named `lounge`: the five trainees join team 1
   and the crew (`addtocrew`), 0.1 s, and are made to wait again; ⇒ E:roles_2.
3. **E:roles_2**: box `r.popup.creworders` (closes on `CrewOrders`) and box `r.popup.creworders2`
   (closes on `Select`; both tag `closewhenselectchar`); ⇒ E:roles_descriptions and
   E:roles_startprompt. The player now **chooses a role by switching control** to a trainee in
   the crew list.
4. **E:roles_descriptions** (loops every 1 s for the rest of the run): if the controlled
   character has an `idcard` and is an assistant → nothing; if it has **no** ID card (a trainee
   just taken over): by its job, box `r.<job>description` with the job's picture style
   (`GUITutorial<Job>Description`, tag `closeonleavelounge`), close `closeonrepeat` and
   `closewhenselectchar`, box `r.popup.moveright` (closes on leaving `roomname.lounge`, tag
   `closeonrepeat`), and spawn an ID card into its inventory with the tags `smallitem,
   identitycard, idcard, idcard_tutorial, idcard_<role>` (`captain`, `engineer`, `mechanic`,
   `security`, `medic`).
5. **E:roles_startprompt** (loop): wait until the player is within 150 of the outpost hull
   `subtopcenter`; close `closeonleavelounge`; by the controlled character's job a conversation
   `r.startprompt_<job>` (sprite `Receptiondude`): "yes" → `r.reception_notification` → close
   `closeonrepeat`, box `r.popup.start` (no close button, closes when entering the job's room:
   `roomname.commandroom`, `.reactorroom`, `.engineroom`, `.subbottomcenter`, `.medbay`; tag
   `find<job>`), ⇒ E:roles_<job>_start; "no" → teleport the player to `traineespawn4`, 1 s, loop.
   An assistant gets no prompt (the loop repeats).
6. **E:roles_<job>_start** (same shape for all five): open the job's door (`door_<job>`, hidden
   items allowed); spawn the job's instructor at its spawn point (`captaininstructor`,
   `engineerinstructor`, `mechanicinstructor`, `securityinstructor`, `medicalinstructor`), god
   mode, made to wait; Talk icon on it (`CampaignInteractionIcon.Talk`); the other four trainees
   go to team 3 and leave the crew, 0.1 s, made to wait; (medic only: spawn `patient1`–`3` and lay
   them on the `patient1bunk`–`patient3bunk`); wait until within 100 of the instructor; close
   `find<job>`; ⇒ the job's intro.

**Captain path** (completes at the end outpost)

1. **E:roles_captain_intro**: clear icons (no-op, §4.4); conversation `r.captaininstructor` →
   `r.commandroomdescription` → `…2` → `r.navigationterminal` (sprite `Instructor`) ⇒ sonar.
2. **E:roles_captain_sonar**: obj `r.captain.objective.sonar1`; box
   `r.popup.navigationterminal_sonar` (closes when the `sonarnavterminal` is selected);
   highlight it; its steering is locked (controls disabled, autopilot, maintain position — the
   effect is listed twice); when selected: complete, conversation
   `r.navigationterminal_sonar` … `_sonar6` with flashes of the passive sonar indicator, active
   sonar indicator and directional frame ⇒ E:roles_captain_sonar2 (obj `sonar2`; box
   `…_sonar2`; flash the mode switch until the sonar mode is `Active`) ⇒ sonar_directional (obj
   `sonar3`; flash the directional frame until directional ping is on) ⇒ sonar3 (box
   `r.popup.close_interface` until the terminal is deselected; unhighlight).
3. **E:roles_captain_steering**: conversation `r.navigationterminal_steering` … `_steering8`;
   remove sonar objectives 1–3; ⇒ steering_setup: boxes with objectives `droneobj_undock`
   (`r.captain.objective.drone1`), `droneobj_manual` (`drone2`), `droneobj_auto` (`drone3`),
   `droneobj_redock` (`drone4`); highlight the `steeringnavterminal`; wait for the
   `tutorialdronedock` door to close (the drone undocked) → complete-and-remove `droneobj_undock`,
   3 s ⇒ steering_manual (flash the mode switch until autopilot is off) ⇒ steering_auto (flash
   the mode switch and the maintain-position box until autopilot is on) ⇒ steering_redock (wait
   for the dock door open) ⇒ steering_unselectterminal (close-interface box until deselected;
   remove the drone objectives; unhighlight) ⇒ commanding.
4. **E:roles_captain_commanding**: conversation `r.navigationterminal_commanding`; on the first
   option: the instructor joins team 1 (not the crew) and gets an ID card; the
   `tutorial_submarinedoor` hatch opens; conversation `…commanding2` … `…6` ⇒ commanding2: box
   `r.popup.captain_follow`, obj `r.captain.objective.follow`; the instructor follows to the
   Dugong's `primarynavterminal`; the other four trainees get ID cards, are teleported into the
   main sub and wait; when the player is within 350 of that terminal: close, complete-and-remove;
   the trainees join team 1 and the crew; conversation `r.captaininstructor_start`
   ⇒ commanding3.
5. **Orders** (commanding3–9): boxes `r.popup.captain_command` (closes on `Command`), `…2` (style
   `GUITutorialCommandPowerUp`), `…3`, `…4` (closes on `CrewOrders`); then in turn, each with a
   box (styles `GUITutorialCommandFixLeaks`, `…RepairElectrical`, `…RepairMechanical`,
   `…OperateTurret`), an objective (`r.captain.objective.orders1`–`5`) and a flashing order
   button until `CheckOrderAction` sees the order on the right trainee with top priority: engineer
   `operatereactor`/`powerup`, mechanic `fixleaks`, engineer `repairelectrical`, mechanic
   `repairmechanical`, security `operateweapons` on the `bottomcoilgun`; conversations
   `r.captaininstructor_repairs` and `…_firearms` in between; then `…_end` ⇒ box
   `r.popup.captain_graduation` with obj `captainobjectiveend` (`r.captain.objective.station`,
   tag `reachoutpost`); remove orders 1–5.
6. **E:roles_captain_reach_outpost**: wait until the Dugong's `tutorialsubdock` is undocked
   (1 s), 5 s later turn off sonar auto-docking and set zoom 1 on the nav terminal; wait until
   the dock's world x > 35000 → close `reachoutpost`, auto-docking on; wait until another port is
   in range → 1 s, box `captain.docktext` (tag `dockinfo`); wait until docked **at the end
   outpost** → close, complete `captainobjectiveend`, 1 s, **`TutorialCompleteAction`**.

**Engineer path**

1. **E:roles_engineer_intro**: clear icons; conversation `r.engineerinstructor` →
   `r.reactorroomdescription` → `…fuelrods` … `…fuelrods5` ⇒ fuelrod.
2. **E:roles_engineer_fuelrod**: obj `r.engineer.objective.reactor1`; box
   `r.popup.engineer_fuelrods`; a fuel rod into the player's inventory; highlight the
   `tutorialreactor`; when it is selected: unhighlight, **trigger the infographic** (§4.5); flash
   the infographic close button every 0.5 s until it is closed; then pulse the fuel rod and the
   empty reactor slots until the reactor contains a fuel rod (1 s) → close, complete, lock the
   reactor's container, the event's `fuelrod` tag has no targets (no-op) ⇒ reactor.
3. **E:roles_engineer_reactor** / **reactor2**: conversation; box `r.popup.engineer_reactor` (no
   close button), objectives `reactor2`, `reactor3`; flash the power button until the reactor is
   on (complete `reactor2`), then the auto-temperature switch until automatic control is on
   (complete `reactor3`) ⇒ reactormanual (conversation, 7 steps) ⇒ reactormanual2 (box, obj
   `reactor4`; flash the switch until automatic control is **off**) ⇒ reactormanual3: box
   `r.engineer_reactormanual2`, objectives `reactor5`, `reactor6`; switch the hidden
   `tutorialbatterycontroller` on; three passes of: flash the fission and turbine sliders, 3 s,
   require the hidden `mainjunctionbox` voltage in (0.8, 1.2) and the reactor temperature < 75 %
   (any failure restarts from the first pass); complete `reactor5`, `reactor6` ⇒ transition.
4. **E:roles_engineer_transition**: remove `reactor1`–`6`; conversation
   `r.engineer_backtoauto`; obj `reactor3` again until automatic control is back on
   (complete-and-remove); conversation `r.engineer_followme`; the instructor follows to the
   `tutorialrewirebox`; when the player is within 150 ⇒ electrical.
5. **E:roles_engineer_electrical**: reactor automatic control forced on; conversation
   `r.electricaldescription` … `r.engineerinstructor_junctionboxes5`; a screwdriver into the
   inventory; ⇒ electrical_wounded, electrical_repair, electrical_equipscrewdriver in parallel:
   - equipscrewdriver: obj `r.engineer.objective.rewire1` until a screwdriver is equipped
     (complete-and-remove);
   - wounded: box `r.popup.engineer_junctionboxes`, obj `repair1`; when the player has a burn →
     complete, boxes `…junctionboxes2`, `…3` (tag `closeonrepair`); while the junction box is
     selected and `repair1` is incomplete, flash the message-box close button;
   - repair: highlight the junction box, obj `repair2`; pulse the screwdriver slot while it is
     not equipped; when the box's condition > 80 % → close, complete `repair1` and `repair2`
     ⇒ electrical4 (conversation `r.engineerinstructor_wiring` …).
6. **E:roles_engineer_rewiring** … **rewiring5**: box `r.popup.engineer_wiring`, objectives
   `rewire1`–`rewire4`; a red wire into the inventory; equip screwdriver (complete `rewire1`)
   and wire (`rewire2`); box `…wiring2` (closes on `Use`) until the junction box is selected; box
   `…wiring3` until its `power` connection has at least 2 wires (`rewire3`); highlight the
   `tutorialrewirelamp`, box `…wiring4` (closes on `Use`) until the lamp is selected; box
   `…wiring5` until the lamp's `power` connection has a wire → unhighlight both, complete
   `rewire4` ⇒ end: conversation `r.engineerinstructor_end`, **`TutorialCompleteAction`**.

**Mechanic path**

1. **E:roles_mechanic_intro**: clear icons; conversation (4 steps) ⇒ enginerepair: box
   `r.popup.mechanic_engine` (closes on equipping `wrenchitem`), obj
   `r.mechanic.objective.engine`, a wrench into the inventory; pulse the wrench slot until it is
   equipped ⇒ enginerepair2: box `…engine2` (closes when the `tutorialengine` is selected),
   highlight, flash the repair button until the engine condition > 50 % → complete, unhighlight,
   close ⇒ enginerepair3: the `door_bottomdeck` door closed and jammed; the `pump_out` effect has
   no targets in this event (no-op); conversation ⇒ fixleak.
2. **E:roles_mechanic_fixleak**: a welding tool with a fuel tank into the inventory; box
   `r.popup.mechanic_welding` (closes on equipping `weldingequipment`); obj `…leaks`; the `leak`
   walls become destructible; the hidden pumps `mechanicleakpump` (in) and
   `mechanicleakpump_out` switched on; pulse until the welding tool is equipped ⇒ fixleak2: box
   `…welding2` (tag `closeonrepair`); 0.3 s; wait until the `leaksensor` detects water ⇒ fixleak2b:
   out-pump max flow 150; wait until the sensor detects **no** water → close, walls
   indestructible, both pumps off, remove `engine`, complete-and-remove `leaks` ⇒ fixleak3
   (conversation) ⇒ ballast.
3. **E:roles_mechanic_ballast**: box `r.popup.mechanic_divingmask` (closes on equipping
   `lightdiving`); objectives `divingmask`, `ballast1`–`3`; highlight the
   `mechanicdivingmaskcontainer`; pulse until a diving mask is equipped → complete-and-remove
   `divingmask` ⇒ ballast_convo (conversation `r.ballastdescription` …) ⇒ in parallel
   ballast_diveobj (near the outpost hull `ballast` → complete `ballast1`) and ballast_pumprepair
   (box `…ballast`, highlight the `tutorialpump`, pulse the wrench while not equipped; pump
   condition > 80 % → complete `ballast2` ⇒ ballast_endconvo: back within 100 of the mask
   cabinet → complete `ballast3`, conversation ⇒ fabrication_transition).
4. **E:roles_mechanic_fabrication_transition**: remove the wrench from the player; the instructor
   follows to `engineeringtutorial`; within 200 ⇒ fabrication (conversation, 4 steps)
   ⇒ fabrication2: fabricator skill multiplier := 1; boxes `…fabrication` (closes when the
   `ironcabinet` is selected) and `…fabrication2` (closes when the deconstructor is selected);
   objectives `engineering1`–`3`; 2 iron ore into the cabinet; pulse the ore in the cabinet
   until the player has iron ore (the check's `itemcontainerindex="1"` has no effect on a
   character target, EA §9.9); unhighlight the cabinet; highlight the deconstructor; pulse its
   input slot until it holds iron ore; flash the deconstruct button until iron appears in its output (or the player has iron)
   → box `…fabrication3`, complete `engineering1`; pulse until the player has iron → box
   `…fabrication4`, complete `engineering2`; highlight the `tutfabricator`; if no iron exists
   anywhere (player, fabricator, deconstructor, cabinet), 5 s later 2 iron and 2 iron ore are
   put into the cabinet; when a wrench is in the fabricator and its skill multiplier is still 1 →
   multiplier 1.1 (marks this step as done), complete `engineering3`, obj `engineering4`, box
   `…fabrication5`; when the player holds a wrench → unhighlight, close, finish and remove
   `engineering1`–`4` ⇒ fabrication3 (conversation) ⇒ oxygen_transition.
5. **E:roles_mechanic_oxygen_transition** … **oxygen3**: the instructor follows to the
   `tutorialoxygen` generator; within 150: conversation (3 steps); boxes `…mechanic_oxygen`
   (closes when the generator is selected) and `…oxygen2`; obj `…oxygen`; highlight; 5 s; every
   1 s pulse oxygen-tank slots in the diving mask and the empty generator slots; while the mask is
   equipped its container stays open when equipped; when the generator contains an oxygen tank
   → (an effect on the undefined `reactor` tag: no-op), 1 s, unhighlight, close, complete, 1 s
   ⇒ oxygen3: conversation, **`TutorialCompleteAction`**.

**Security path**

1. **E:roles_security_intro**: clear icons; conversation (3 steps) ⇒ bodyarmor: box
   `r.popup.bodyarmor`, obj `r.security.objective.gearup1`, highlight the
   `officer_rangedweaponcabinet`, the instructor follows there; pulse until the player has body
   armour → box `…bodyarmorequip`, pulse until it is equipped → complete-and-remove ⇒ gun_convo
   ⇒ gun: box `r.popup.gun`, objectives `gearup2`, `gearup3`; highlight the shotgun; if neither
   the player nor the cabinet has shotgun shells, 6 shells into the cabinet and 3 s; when the
   player has the shotgun → complete `gearup2`, and when it also has shells → complete `gearup3`
   ⇒ shooting_convo (conversation) ⇒ in parallel checkloadedgun (box `…loadgun`, obj `gearup4`
   until the shotgun contains a shell) and shooting.
2. **E:roles_security_shooting**: spawn a `husk` at the outpost's `enemyinside`; the instructor
   follows to the `shootingrange`; 2 s; box `…shooting`, obj `…killtarget`; refill shells as
   above (4, after 5 s) when none are left; when the husk is dead → complete ⇒ shooting_end:
   remove `gearup2`–`4`, conversation ⇒ gunnery_transition: obj `r.captain.objective.follow`
   (reused), the `door_security2` door opens, the instructor follows to the hull
   `gunnerycompartment`; when she is within 50 of it and the player within 50 of her ⇒ gunnery:
   complete-and-remove the follow objective, conversation (3 steps).
3. **E:roles_security_gunnery2** … **killoutside2**: box `r.popup.loader`, obj `…turret1`;
   highlight the `tutorialammoshelf`; when the player holds a coilgun ammo box → highlight the
   `tutorialloader`; pulse until the loader holds an ammo box → complete ⇒ supercapacitor
   (conversation) ⇒ supercapacitor2: box, obj `…turret2`, highlight the
   `tutorialsupercapacitor`, flash the recharge slider until its charge > 5 % → complete
   ⇒ killoutside (conversation) ⇒ killoutside2: highlight the `tutorialperiscope`; spawn a
   `mudraptor_passive` at `enemyoutside`; box `…killoutsideenemy`, objectives `…turret3`,
   `…turret4`; every 1 s: if the loader's ammo box is empty (condition ≤ 0) and the shelf has no
   usable box, 10 s later a new box on the shelf; periscope selected → complete `turret3`;
   monster dead → unhighlight, close, complete `turret4` ⇒ completed: conversation,
   **`TutorialCompleteAction`**.

**Medic path**

1. **E:roles_medical_intro**: clear icons; conversation (3 steps) ⇒ morphine: box
   `r.popup.morphine` (closes when the `morphinecabinet` is selected), obj
   `r.medic.objective.morphine1`, highlight; when neither the player nor the cabinet has morphine
   (`antidama1`), 5 s later 2 into the cabinet; pulse until the player has morphine → complete
   ⇒ morphine2 (conversation `…healthui`) ⇒ morphine3: box `r.popup.healthui1`, obj
   `…healthinterface`; the instructor gets a 10-strength head concussion (god mode off for 3 s,
   then back on with affliction updates); wait until the player has the instructor selected (the
   health window) → 0.5 s, close, complete, box `hint.onshowhealthinterface` (tag
   `closeontreatment`); obj `morphine2`; refill morphine as above; pulse the morphine slot,
   flash the morphine suggestion; keep the concussion between 5 and 10 (topped up by 0.1 while
   below 10 and without opiate addiction ≥ 1); when it is below 5 → 1 s, close, complete
   ⇒ naloxone.
2. **E:roles_medical_naloxone** … **medfabricator3**: conversation; remove `morphine1`, `2`;
   box `…medfabricator1` (closes when the `naloxonecabinet` is selected), obj `medfabricator1`,
   highlight, ⇒ spawnnaloxoneingredients (forever, every 5 s: 2 opium / 2 stabilozine into the
   cabinet when neither the player nor the cabinet has any); pulse until the player has both →
   complete ⇒ conversation ⇒ medfabricator: the `tutorialmedfab` gets fabrication speed 10,
   highlight, obj `medfabricator2`; wait until it is selected; box `…medfabricator2` until the
   selected recipe makes `antinarc`; box `…medfabricator3` until it holds opium and stabilozine
   and is active; when `antinarc` is in its output → box `…medfabricator4`; when the player has
   `antinarc` → unhighlight, complete, close ⇒ conversation `…healthui2` ⇒ medfabricator3: box
   `…naloxone`, obj `medfabricator3`; the instructor gets opiate withdrawal 55 and addiction 30
   (god mode off, 3 s, on again); pulse and flash `antinarc`; keep withdrawal ≥ 55 and addiction
   ≥ 30 by +1 per pass while under; loop each 1 s while withdrawal ≥ 45 or addiction ≥ 20; then
   complete, close, god mode on ⇒ crewquarters.
3. **E:roles_medical_crewquarters** … **patient3**: conversation `…patients1`; the instructor
   stops waiting and lies on the `hospitalbed`; remove the medfabricator objectives (one of the
   ids, `…medfabricator`, was never added); ⇒ crewquarters2: obj `crewquarters1`, highlight the
   `crewquartersdoor`; within 125 of `patient1` → complete, unhighlight, conversation (2 steps),
   a health scanner into the inventory ⇒ equipscanner (box, obj `…healthscanner` until it is
   equipped) ⇒ patient1: box `r.popup.treatpatients`, obj `crewquarters2`, highlight the
   `crewquartercabinet`, ⇒ spawnmedicalitems (forever, every 5 s: 2 morphine / 2 antipsychosis /
   2 `antibleeding2` into the cabinet when neither the player nor the cabinet has that kind);
   within 90 of patient 1: conversation `…burns`, box `…burns`; burn 15 on its right arm; every
   2 s flash `antibleeding2`, top the burn up by 2.5 while below 15, until it is below 11 →
   close ⇒ patient2 and unhighlight the cabinet.
   - patient2: within 90: conversation `…psychosis`, box; psychosis 75; every 1 s flash
     `antipsychosis`; the top-up check reads **patient 1**'s psychosis (a data slip: patient 1
     has none, so patient 2 gets +2 every pass); loop while patient 2's psychosis ≥ 60 → close
     ⇒ patient3.
   - patient3: (the instructor's god mode is switched on again with affliction updates) blunt
     trauma 40 on the torso; 3 s; box `…damage`; every 2 s flash morphine, top
     up by 1 while below 40, until below 36 → close, complete `crewquarters2`, 0.5 s
     ⇒ patient4_convo.
4. **E:roles_medical_patient4_convo** / **patient4**: spawn `patient4` at the
   `medicalinstructor` spawn point, made to wait, `oxygenlow` 150, god mode; obj
   `r.medic.objective.cpr`; conversation `…cpr1` … `…cpr4`; wait until the player has the
   patient selected; box `r.popup.cpr`; every 1 s flash the CPR button until the player's
   animation is CPR → close, 3 s, god mode off, complete, `oxygenlow` −200, 3 s ⇒ completed:
   conversation, **`TutorialCompleteAction`**.

All five Roles paths end with the Restart end message; the completion name is the same
(`tutorial.roles`) whichever path completed it.

---

## 11. Abyssal design notes (not original behaviour)

### 11.1 Round flow

- ADR 0021 gets a third mode `Tutorial(tutorial id)` (an addition to the ADR before code; its
  state diagram is unchanged otherwise): `MainMenu` --`StartTutorial(id)`--> `LoadingRound
  { Tutorial }` (a build job: §2.3 step 1 and step 2 items 1–3, 5–7, 9 and 10 on the staging
  world, then hand-over; item 4 is the client's screen choice and item 8 starts after the
  hand-over; the job never saves) --`RoundShown`--> `Running { Tutorial }`.
- Exits from `Running { Tutorial }`: `Quit` (pause menu, §7.2) → `MainMenu`; the end actions of
  §5.4 → `MainMenu`, or straight to `LoadingRound { Tutorial }` for Restart / Next (the original's
  one-tick main menu is not reproduced; nothing visible depends on it); the death box's `No` →
  `MainMenu`, `Yes` → `LoadingRound { Tutorial }`.
- The completion sequence, the death flow and the state coroutine are session-side coroutines
  stepped like the other session coroutines (GLP §1.6), on the thread that owns the simulation;
  they send UI events (end message box, try-again box) and receive the button answers as
  commands, like the RF prompts.

### 11.2 Ownership

- Tutorial runtime state (prefab id, completed flag, paused flag, icon list, current player
  character, coroutine handles) is a session resource. The icon list is read by the HUD from the
  snapshot.
- The objective list, message boxes, highlights and the info box/video panel are client UI fed by
  events from the event actions (EV §16). "Content running" (§3.2) is client state that the
  pause rule reads; the client tells the flow when it changes.
- Completion: the flow emits "tutorial completed `tutorial.<id>`"; the client adds it to the
  player config and saves (`settings.md` §8) off the main thread.

### 11.3 Developer entry point

`abyssal play --tutorial <id>` starts a tutorial directly (skipping the menu), for tests and
screenshots; `--tutorial-event <event id>` may start a later event of the same tutorial
(debug only, `--dev`). Console and log messages are developer text (English, `tracing`); the
only player-visible Abyssal text is the error box of §2.10.

### 11.4 What Abyssal reproduces on purpose

The door-clearing step is omitted (no effect, §2.2). Everything else is reproduced, including
the quirks: removed starting items left in the world (§2.7), the no-op icon clear (§4.4), the
message-box close quirks (§4.2), boxes surviving into the next tutorial (§5.4), both flows after
a late death (§6), the data slips noted in §10.

---

## 12. Implementation checklist

1. Event system (EV, EA) and the conversation dialog — prerequisite.
2. Tutorial-type message boxes (§4.2) and message-box objective rows (OH §2.2).
3. Round flow tutorial mode (§11.1, ADR 0021 addition) with the round-start differences (§2.5).
4. Player creation and item filter (§2.6, §2.7); tutorial update (§3.1); restrictions (§3.4).
5. Tutorial icons (§4.4), reactor infographic trigger (§4.5), client-only properties (§3.3).
6. Completion, death, quit, end actions (§5–§7); config write.
7. Info box and video panel without decoder (§4.6, §9).

---

## 13. UNVERIFIED

- **T1** Removed starting items (§2.7): where they are and whether they are visible. Check:
  start Basics in the original, look at the spawn point and below it for an ID card, wrench and
  screwdriver; console `findentity`-style listing if available.
- **T2** Message boxes closed while queued or while opening (§4.2): check in Roles as captain:
  give the power-up order while the first command popup is still open; watch popups 2–3 (both
  tagged `powerupordergiven`) appear at the resting position for about 0.5 s and slide out.
- **T3** Random monster events during a tutorial (§3.5): play the Roles captain path to the end
  outpost several times (or list the event manager's pending sets with the original's
  `eventmanager`/debug overlay) and note any monster spawns.
- **T4** Tutorial-type message box geometry at 1920×1080 (§4.2): screenshot of `b.wasd` with its
  icon and close button; compare width 600 px, height h + 50, resting y.
- **T5** Message boxes surviving "Continue" (§5.4): finish Basics while a tutorial box is still
  open (e.g. trigger `b.puzzlehelp` late), press Continue, check whether the box shows in Roles.
- **T6** Death after `TutorialCompleteAction` (§6): in Basics stand next to the spawned
  mudraptor during the 4 s wait; check whether both the try-again box and the end message appear.
- **T7** Talk icon never cleared (EA §14 E2): in Roles, watch the instructor's Talk icon after
  the first conversation.

---

## 14. Test plan

Hand-written fixtures only (a tiny `Tutorials` file, a tiny event file, a two-hull outpost and a
one-hull sub written for the tests, minimal styles and texts).

1. **Start, happy path**: fixture tutorial with `CharacterInfo` (job `a`, two skills, tags `keep`)
   → session mode `tutorial`; level from the fixture parameters with difficulty 0 and size factor
   0; forced start outpost; sub docked; character spawned at the outpost's `Human` waypoint with
   job `a`, team 1, controlled, skills set, not in the crew; ID card has `com` and `eng`; items
   without `keep` removed from the slots but still existing; main sub god mode; outpost walls
   indestructible; doors not weldable; character switch as given; crew list hidden.
2. **Start failures**: no `CharacterInfo`; no job waypoint; no ID card in the job items; missing
   sub file; missing level parameters with a seed (random level, no forced outpost) → each gives
   the reported error and the main menu (strict) — except the missing event, which keeps the
   round running with a console error.
3. **Event start**: the root event is queued after the loading screen closed and moves to the
   active list on the next manager update; the state coroutine ends when the root event is
   finished; stopping it does not stop child events.
4. **Tutorial update**: oxygen floor (set −50 → 1 next tick); death → one death flow; with
   switching, the current character follows control; no controlled character → content cleared
   and pause menu allowed only without a completion.
5. **Pause rule**: end message box open → world paused, coroutines still timed; info box open →
   world paused, game-mode update still runs.
6. **Completion**: fixture events with `TutorialCompleteAction`; end type None → 4 s, 3 s pan,
   config saved at the pan start, main menu; Restart → box with `restart`/`pausemenuquit`, Restart
   restarts without a second save; Continue with a valid next → `campaigncontinue`, next started;
   Continue with an unknown next → no box. Completion while the pause menu is open waits.
7. **Death**: kill the player → 3 s → box `Tutorial.TryAgainHeader`; Yes restarts, No → main
   menu; events keep running in between; objective list unchanged.
8. **Message boxes**: layout numbers at 1920×1080 with and without icon/close button; slide-in
   0.5 s; queue of three tutorial boxes shown in order; auto-close conditions (each kind) with
   green flash; close key choice (Use/Select/none by binding); `close` by tag closes queued boxes;
   `clear` drops all; no sounds except the mouse click.
9. **Icons**: add/remove/remove-target/remove-icon/clear with and without a target; drawn
   ranges and alpha; survive Restart.
10. **Video path**: `Trigger` segment with `VideoFile="Sub/x.webm"` → "not found" path (separator
    quirk) and, without decoder, the same path for any file; autoplay adds the row after OK.
11. **Install (ignored, `ABYSSAL_GAME_DIR`)**: load `Tutorials.xml` and `TutorialEvents.xml`;
    all 148 events build with no dropped actions; every `TriggerEventAction` target exists; every
    text key of §3.3 resolves in English; every `TagAction` criterion finds at least one entity
    in the two tutorial outposts/subs; start Basics and Roles headless: player at the assistant
    spawn point, sub docked, the root event active after the first manager update.
12. **Scripted runs (ignored)**: drive Basics through its first stages with scripted inputs
    (walk to the button, press it, get the ID card) and check the objective rows and boxes of
    §10.1 steps 1–3; same for the Roles common part up to the captain prompt.
13. **Parity (later, needs the original)**: screenshots of the first Basics box and objective
    list (T4, OH O1/O3); end message box; try-again box.

## Decisions for the user

- **D1. Video playback.** Vanilla tutorials use no video (§9). (a) No video decoder for now: a
  mod's obsolete `Trigger` video behaves like a missing file (§4.6), the tutorial continues;
  decide on a decoder later together with the campaign ending video (ARCHITECTURE "later, ADR")
  — **recommended**. (b) Add a VP8/VP9 WebM decoder (pure-Rust or libvpx binding, licence to be
  checked) now, for mod tutorials only.

  **Decided by the user 2026-12-21: (b)** — build the video player now (it also serves the
  splash screens, the campaign ending and the Home & Harbor end video); ADR and spec to
  follow (decoder choice, packaging of native libraries).

## Cross-spec findings (applied 2026-12-21)

Applied 2026-12-21: `gui-layout.md` §10.10 (pointer to §4.2 and the shared queue), `objectives-hud.md`
§2.3, `pause-menu.md` §3.3 (section pointers). Already done elsewhere: `ARCHITECTURE.md` §5 no
longer mentions tutorial videos, and ADR 0021 has the tutorial-mode addendum.


- `gui-layout.md` §10.10 describes the `InGame`/`Tutorial` message boxes only as "animated
  slide-in boxes"; §4.2 here has the full layout and could move there.
- `ARCHITECTURE.md` §5 ("only a few cutscene/tutorial videos"): 1.15.40.0 has no tutorial
  videos; only the splash, campaign-ending and Home & Harbor ending videos remain.
- `ADR 0021`: needs the `Tutorial` mode of §11.1 before tutorial code is written.
- `objectives-hud.md` §2.3: the death flow and quitting do not clear the list (only the next
  start does).
- `pause-menu.md` §3.3 cites `tutorials.md` for the tutorial toggle prevention; the rules are
  now in §3.1, §5.1 and §6 here.

## Ledger notes (applied 2026-12-21)

`ledger/gamesession.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/Tutorials/Tutorial.cs`:
  stays `studying`; notes "Runtime: start, loader, update, completion, death, restart. (spec:
  docs/specs/tutorial-runtime.md)".
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/Tutorials/TutorialMode.cs`:
  `todo` → `studying`, source `reference`, notes "Tutorial game mode. (spec:
  docs/specs/tutorial-runtime.md §2.4, §3.2)".
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/Tutorials/TutorialPrefab.cs`:
  notes add "runtime fields: docs/specs/tutorial-runtime.md §2".
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/GameModePreset.cs`: notes
  "preset `tutorial` (tutorial-runtime.md §2.4)".
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameSession.cs` and the client file:
  notes add "tutorial-mode round start differences and tab menu (tutorial-runtime.md §2.5,
  §3.4)".
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/ObjectiveManager.cs`: notes add "info box
  and video hook (tutorial-runtime.md §4.6)".
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/HintManager.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/GameSession/CrewManager.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/GameSession/CrewManager.cs`: notes add "tutorial
  mode: no hints / no bot conversations / switch and hidden list (tutorial-runtime.md §3.4)".

`ledger/events.toml`:
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventActions/TutorialCompleteAction.cs`,
  `.../TutorialIconAction.cs`: `todo` → `studying`, source `reference`, notes "(spec:
  docs/specs/event-actions.md §10.32/§10.33, docs/specs/tutorial-runtime.md §4.4, §5)".
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventManager.cs`: notes add "tutorial event
  queued, ClearEvents (tutorial-runtime.md §2.9)".

`ledger/gui.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GUI/VideoPlayer.cs`: `todo` → `studying`, source
  `reference`, notes "Obsolete tutorial video panel; no vanilla use. (spec:
  docs/specs/tutorial-runtime.md §4.6, §9)".
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUIMessageBox.cs`: notes add "InGame/Tutorial
  layout, animation, close key, queue (tutorial-runtime.md §4.2)".
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUI.cs`: notes add "pause menu in tutorial mode
  (tutorial-runtime.md §7.1)".

`ledger/root.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GameMain.cs`: notes add "pause rule with tutorial
  content, quit stops the tutorial (tutorial-runtime.md §3.2, §7.2)".
- `Barotrauma/BarotraumaClient/ClientSource/CameraTransition.cs`: notes add "tutorial end
  transition (tutorial-runtime.md §5.3)".

`ledger/characters.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterHUD.cs`: notes add "tutorial
  icons (tutorial-runtime.md §4.4)".

`ledger/items.toml`:
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Repairable.cs`: notes add "no
  deterioration in tutorial mode (tutorial-runtime.md §3.4)".
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Machines/Reactor.cs`: notes add
  "infographic trigger (tutorial-runtime.md §4.5)".

`ledger/map.toml`:
- `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/Level.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/Map/Submarine.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/Map/Levels/LevelData.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/Map/WayPoint.cs`: notes add "tutorial mode: start
  outpost allowed, no outpost power-up, detachable items, level data from seed, job spawn point
  (tutorial-runtime.md §2.5, §2.6)".

`ledger/screens.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Screens/MainMenuScreen/MainMenuScreen.cs`: notes add
  "start button and return to main menu (tutorial-runtime.md §2.2, §5.4)".

## Implementation status (Abyssal, 2026-12-21)

The tutorial mode itself (§2, §3.1–§3.2, §5–§7: loader, player character, completion, death,
restart, end transition) is not implemented; it belongs to the round flow (ADR 0021). What
exists:

- **§3.3 properties**: every property the vanilla tutorials read or write resolves
  (`crates/abyssal-sim/src/sim/effects/props.rs`): character job tests (`IsMedic` = the job
  identifier contains `medicaldoctor`; the other five compare the job identifier with
  `assistant`, `captain`, `engineer`, `mechanic`, `securityofficer`), `Anim`; item
  `WorldPositionX`; docking port `AnotherPortInProximity` (`docking-port.md` §3 search),
  `AtEndExit` (the port's sub is docked to the sub set with `Simulation::set_end_outpost`;
  without a level nothing is); sonar `CurrentMode`, `UseDirectionalPing` (read and written);
  water detector `WaterDetected`; reactor `IsInfographicVisible` / `TriggerInfographic` and
  fabricator `SelectedItemIdentifier` as client states (the machine HUD writes them,
  `Simulation::set_reactor_infographic_visible`, `take_infographic_trigger`,
  `set_fabricator_selection`). The events install report
  (`cargo test --release -p abyssal-sim --test events_install -- --ignored --nocapture`) gives
  148 of 148 tutorial events with no known gap. Tests: `abyssal-sim/tests/tutorial_properties.rs`.
- **§4.1** objective list fed by the engine (`ObjectiveList::sync`); message-box rows reopen
  their box (`connect_message_box`, `clickable_at`; `Select` on click).
- **§4.2** tutorial boxes (`crates/abyssal-ui/src/hud/events/message_box.rs`): layout, slide,
  queue, close button (`Select`), close key (`Use`, else `Select`; flash, no sound), tooltip,
  auto-close conditions (input held on the client; world conditions through
  `Simulation::message_box_close_condition`), close by tag, clear. Default-style boxes are drawn
  as tutorial boxes (no vanilla tutorial uses them).
- **§4.3** conversation dialog (`conversation.rs`, client glue `crates/abyssal/src/view/events.rs`):
  box, shadow, event sprite, chat head, options, continue arrow, append, controls locked while
  a dialog exists, responses and closing sent back.
- **§4.4** item highlights join the highlight map; inventory highlights flash slots; UI
  highlights flash the named machine-interface components and the message box close button;
  tutorial icons and `Talk` markers are drawn (`markers.rs`).
- **§4.5** the reactor interface opens its infographic on the trigger and reports its visibility.

Not yet: structure tint and character highlight flags (§4.4), the orange sprite-colour pulse of
highlighted items, the `CPRButton` and entity/order UI highlights, icon labels (character
titles), the info box and video panel (§4.6), `FadeToBlack`, the tutorial mode (above).

Not specified (choices made, to settle against the running game): the colour of key names in
message box bodies (§4.2 "colour highlighting"; Abyssal uses `gui.Orange`); the default value
and meaning of `UseAutoDocking` (owner `Sonar` here, `Steering` in `status-effects.md` §16.9;
kept as a stored bool, default false); whether the five job tests other than `IsMedic` compare
exactly (vanilla job identifiers make both readings agree); the member order of the sonar mode
enum (`Active`, `Passive`; only text comparisons are used by vanilla).

Viewing it: `abyssal play --sub "$ABYSSAL_GAME_DIR/Content/Tutorials/BasicsTutorial.sub"
--event tutorial_basic_1` (the outpost as the main sub: the instructor's spawn point is there;
the test-mode crew stands in for the tutorial's assistant).


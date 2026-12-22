# Single-player campaign round flow and session lifecycle (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes how a single-player
campaign session is created (new campaign or loaded save), how every round starts (level,
outposts, submarine placement, crew, missions, events, NPCs, supplies, start messages,
camera), what the session checks every tick while a round runs (exits, transitions, the
end-of-round controls and prompts, the "crew dead" timer), how a round ends (missions,
money, reputation, deaths, the transition, the round summary, the save), how the next
round is prepared and started, crew management between rounds (hiring, firing, renaming,
crew limit), game over, restart from the last save, the end of the campaign, and the
sounds and music tied to these moments. Written in our own words; no code copied.
Constants that the behaviour depends on are reproduced.

Markers: "Derived" = follows from reading the reference source, not yet seen in the
running game. **UNVERIFIED** = needs the running game; each has its check in §24.

This spec **owns the order of the steps**. The content of each step belongs to the spec
named next to it and is not repeated:

- `campaign-setup.md` (New Game panel, hand-off §7.2), `save-list.md` (Load Game panel,
  load handler §3.12), `save-format.md` (archive, document, load sequence §7, save points
  and save procedure §8), `campaign-map.md` (map generation §4, §6, level data §5,
  progression and world steps §10, end of campaign map reset §10.6, radiation §12),
  `level-generation.md` (the level from a level data), `outpost-generation.md` (outposts,
  docking at round start §16, NPCs §18), `initial-supplies.md` (automatic item placement),
  `character-info.md` (crew spawn points in the sub §7.1, job items §8, spawning a crew
  member §10.3–§10.4, rename §12, experience §14), `crew-and-orders.md` (crew list,
  character switching), `upgrades.md` §13.3 (pending upgrades at round start),
  `wall-damage.md` §4.5 (bought hull repair), `camera.md` §10 (camera transitions),
  `loading-screen.md` §2.3 (in-game load), `world-audio.md` §14 (in-game music),
  `audio.md` §4 (UI sounds), `game-loop.md` §1.4 (pausing), §2.1 (session update order),
  `tab-menu.md` (mission entries and reputation display shared with the round summary),
  `docking-port.md` (dock and lock), `submarine-format.md` (left-behind subs §3.7).
- Written in parallel by other sessions: `missions.md` (which missions a round has, their
  start, completion, rewards), `events.md` (event manager start, update, end, event
  history), `level-objects.md`. This spec only names the calls into them.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `C/GameSession/GameModes/SinglePlayerCampaign.cs` (new and loaded campaign
  construction, initial level, initial camera, level transition, campaign end, per-tick
  mode update, game over, ending the round from the button and the map, save element)
- `S/GameSession/GameModes/CampaignMode.cs` (transition kinds, available transition,
  leaving submarine, subs left behind, world step count, extra missions entry point, mode
  start, mode end, save-and-quit handling, campaign end, hiring, creature save and load,
  sub switching, shared save loading)
- `C/GameSession/GameModes/CampaignMode.cs` (crew dead flag, end-round button and its
  label, fuel check, outpost safety check, summary screen and background round start,
  NPC menu interactions, transition overlay)
- `S/GameSession/GameSession.cs` (session construction for new and loaded games, round
  start, level initialisation, sub placement at round start, docking-port extension call,
  per-tick update, round end, mission end, save root, previous-save reload)
- `C/GameSession/GameSession.cs` (round summary holder, tab menu toggle in the update)
- `S/GameSession/GameModes/GameMode.cs` (per-tick update, start, end hooks)
- `S/GameSession/CrewManager.cs`, `C/GameSession/CrewManager.cs` (crew size limit,
  round init, outpost spawn points, initialising a spawned crew member, add/remove/fire/
  rename, kill and revive, single-player round init, crew save)
- `S/GameSession/HireManager.cs` (hireable count, salary with multipliers, rename of
  pending hires)
- `C/GUI/HRManagerUI.cs` (crew limit checks, fire rules, rename rules, hire validation)
- `C/GameSession/RoundSummary.cs`, `C/Screens/RoundSummaryScreen.cs` (summary content,
  header text choice, crew status, summary screen while the next round loads)
- `C/Screens/CampaignEndScreen.cs` (end slideshow, credits, music override)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (start and load handlers, main menu
  selection unloading subs)
- `C/Screens/CampaignUI.cs` (map Start button: outpost safety check, "no mission"
  prompt)
- `C/GameMain.cs` (pause rule with mode pauses, quit to main menu with and without save)
- `C/GUI/GUI.cs` (pause menu entries of a single-player campaign, centred messages and
  their sound)
- `S/Utils/SaveUtil.cs` (save and load entry points used here)
- `S/Map/Submarine.cs` (start and end exit tests, outpost exit points, closest sub)
- `S/Map/Levels/Level.cs` (exit distance, crew inside outpost rule, NPC spawn entry,
  friendly outpost test, outpost levels never mirrored)
- `S/Map/WayPoint.cs` (outpost crew spawn points)
- `S/Map/LinkedSubmarine.cs` (left-behind subs recorded when saving)
- `S/Characters/Character.cs` (death records the cause on the info; spawning clears the
  new-hire flag), `C/Characters/Character.cs` (character messages and their sound)
- `S/Events/Missions/Mission.cs` (only the order of reward steps at round end),
  `C/Events/Missions/Mission.cs` (start message box)
- `S/Events/EventManager.cs` (only the round start, end-of-round actions, round end and
  event-history registration calls)
- `S/GameSession/Data/Wallet.cs` (balance clamp, deduct rules)
- `S/GameSession/SlideshowPrefab.cs` (slideshow data), `C/Screens/SlideshowPlayer.cs`,
  `C/Screens/CreditsPlayer.cs` (only as hooks)
- `C/Sounds/SoundPlayer.cs` (music override at round end and campaign end)
- `S/Map/Map/Location.cs` (hireable characters on demand),
  `S/Map/Map/LocationType.cs` (portrait choice)
- Install (read only): `Content/Slideshows.xml` (slideshows `campaignstart`,
  `campaignending`), `Content/Texts/Credits.xml`, `Content/Texts/English/*.xml` (text
  keys listed in §19.3, all present)

## 1. Terms and session state

- **Session**: the running single-player campaign. It owns: the save paths (load path
  *L*, save path *P*, `save-format.md` §7), the game mode (the campaign), the crew
  manager, the event manager, the current submarine document and the owned submarine
  documents, the round duration, the round's mission list, the casualty set, the unlocked
  recipes, the round summary.
- **Round**: one level from its start (§5) to its end (§9). Exactly one level is loaded
  during a round.
- **Transition kinds** (the same kinds as `campaign-map.md` §10.2, named there after the
  original): *none*, *leave* (leave the outpost of the current location along the
  selected connection), *next* (enter the end location's outpost), *back* (return to the
  current location's outpost), *back-empty* (return towards an empty current location),
  *next-empty* (arrive at an empty end location), *teleport*, *same* (save and reload the
  same location; debug fast-forward only), *end* (campaign end), *end-custom* (plugins
  only, no end logic; not reachable in vanilla).
- **Main sub**: the player's current submarine in the round. **Connected subs**: subs
  docked to it, recursively.
- **First-round flag**: true for a campaign created in this session until its first
  level transition; false for a loaded save; set again at the campaign end (§15).
- **Saved-on-start flag**: false for a new campaign until its first round has started
  (then the on-load save is written, §5.4 step 3d); true for a loaded save.
- **Crew-dead flag** and **crew-dead timer** (§7.8). **Game-over flag** (§13).
- **Forced map** flag: the map must be used to pick a destination (§7.6); the campaign
  interface **shown** flag: a campaign menu (map, store, crew, …) is open.
- **Last controlled character**: remembered at each level transition (§8 step 7), written
  into the crew records when saving (§10).

Session lifecycle (client, single player):

```
main menu ──new game (§2)──► session created ──initial level (§4)──► round running (§7)
main menu ──load save (§3)──► session created ──initial level (§4)──┘        │
                                                                              ├─ transition (§8) ─► summary screen + next round loads (§11) ─► round running
                                                                              ├─ crew dead (§13) ─► game-over summary ─► reload (§13.2) or main menu
                                                                              ├─ end transition (§15) ─► end screen ─► initial level (§4) of the reset map
                                                                              └─ pause menu: retry (§14.2) / save and quit (§14.1) / quit (§14.3)
```

## 2. Starting a new campaign

Continues `campaign-setup.md` §7.2 after step 3, with (sub, save path *P*, seed text,
settings). Runs synchronously inside the menu's click handler, **before** any loading
screen opens (derived: the menu freezes while the map is generated; UNVERIFIED §24.2).

1. Create the temp folder if it does not exist. Copy the selected sub file to
   `temp/<sub name>.sub`, overwriting. A copy failure → console error, stop (the menu
   stays). Load the sub document from the copy; it becomes the session's current sub
   document.
2. Create the session:
   a. a new event manager; the session becomes the current session;
   b. paths (*P*, *P*);
   c. a new single-player crew manager (empty);
   d. the campaign game mode with the seed text (passed unchanged, also when empty;
      `campaign-map.md` §2.6) and the settings:
      1. wallet balance := the settings' initial money (`campaign-setup.md` §2.2);
         create the cargo manager, medical clinic and campaign metadata; register the
         money-change notification (§18.1);
      2. create the upgrade manager; store the settings;
      3. create one faction record per faction prefab (prefab order), each reading its
         reputation from the metadata;
      4. generate the map from the seed (`campaign-map.md` §4, §6.1);
      5. create a default crew: for every job prefab (prefab order), `initialcount`
         times, a new human info with that job and a random variant (unsynced). These
         infos are discarded in step 3; only their unsynced draws remain;
      6. create the end-round button and the campaign interface (UI); run the
         "campaign loaded" plugin hooks with no save element (none in vanilla);
   e. deduct the sub's price from the wallet **only if affordable** (no deduction
      otherwise), then clamp the balance at ≥ 0;
   f. owned subs := [the current sub document].
3. Clear the crew infos (and the reserve bench); add the setup's crew infos in column
   order (`campaign-setup.md` §6).
4. "Load a new level" (§7.5 entry rule): no level is loaded → initial level (§4).

## 3. Loading a campaign

From the Load Game panel (`save-list.md` §3.12), with load path *L* and save path *P*:

1. `save-format.md` §7 steps 1–5 (unload, extract to temp, read the document, version
   check, current and owned sub documents).
2. Create the session (paths (*L*, *P*), a new event manager, last save version from the
   root). For each root child (case-insensitive name):
   - `SinglePlayerCampaign` (or the legacy `gamemode`): create a single-player crew
     manager, then load the campaign element (below), then "load a new level" (initial
     level, §4 — the loader only runs after this step has finished, so the owned list
     below is ready), then owned subs := the loaded list plus the current sub document if
     no owned sub has its name;
   - `permadeaths`: per-account counts (multiplayer data, kept);
   - others: ignored here (`save-format.md` §5.1).
3. Loading the campaign element, in this order:
   a. first-round flag := false;
   b. the `Metadata` child first (so faction reputations can read it);
   c. faction records (as §2 step 2d.3);
   d. then, in document order: the campaign settings child, the `crew` child (a new crew
      manager replaces the session's; each `Character` child becomes an info, those
      marked as on the reserve bench go to the bench; the legacy crew-wide orders child
      is remembered), the `map` child (`campaign-map.md` §13.5);
   e. the parts shared with multiplayer saves (`save-format.md` §5.2): purchased-service
      flags of the latest save, cheats flag (when set: cheats enabled for the session and
      achievements disabled, with a message box), legacy `money` attribute (> 0 → a new
      wallet with that balance), then the children `cargo`, `upgrademanager` (legacy
      `pendingupgrades`), `creatures` (legacy `pets`, kept as an element until the round
      start), `Wallet`, `stats`, `eventmanager`, `eventlog`, `unlockedrecipe`;
   f. a default upgrade manager if none was loaded; create the UI;
   g. no map loaded → error "failed to load the campaign save file (older, incompatible
      version)"; the load fails (`save-list.md` §3.12 reports it);
   h. saved-on-start flag := true; "campaign loaded" plugin hooks with the element.

## 4. The initial level

Used for a new campaign (§2), a loaded save (§3), a reload (§13.2) and after the
campaign end screen (§15): whenever a level must be loaded and no level or no main sub
is loaded.

1. Level data := the selected connection's level data if a connection is selected, else
   the current location's (`campaign-map.md` §5.4). Mirror flag := the current location
   is not the selected connection's first location (true when nothing is selected).
   Outpost levels are never mirrored by level generation (`level-generation.md` §3.1),
   so the flag only matters for connection levels.
2. Open the loading screen with "wait for a key" (`loading-screen.md` §1, §2.3). Its
   loader does, in one step: start the round (§5) with that level data and flag; select
   the game screen; start the initial camera sequence (§6.2).

## 5. Starting a round

The same procedure starts every round: from the loading screen (§4) or in the
background behind the summary screen (§11). Inputs: level data (may be absent only
outside the campaign), mirror flag.

Order: §5.1, then §5.2 (its step 7 runs the game mode start §5.4, which runs the crew
spawn §5.3), then §5.5.

### 5.1 Before the level

1. Round duration := 0. Prepare every affliction prefab's effects and treatment
   suitabilities (afflictions spec; a cache, no behaviour).
2. Remember the mirror flag. Refuse (console error, the round does not start) when the
   session has no current sub document, the document is marked corrupted, or its root
   has no child elements.
3. Clear the submarine axis locks. Store the level data. Unload every loaded submarine
   (and with it everything in them).
4. Extra missions of the round (`missions.md`; the campaign's entry point selects
   outpost missions, deselects outpost missions when leaving, adds automatically selected
   missions of the destination, beacon, hunting-grounds, automatic and end-level
   missions).
5. Unless a mission of the round says "do not load submarines" (never in single player
   campaign content; then no main sub): load the main sub from the current sub document
   (`submarine-format.md`). Every sub connected to it gets team `Team1`, and every
   wireless component of their items gets that team. Submarine encounter missions load
   their enemy subs (`missions.md`).
6. Multiplayer-only wire locking: skipped.
7. Generate the level (`level-generation.md`) with the level data, the mirror flag, the
   current location as start and the selected location as end (`campaign-map.md` §5.4).
   Outposts are generated inside level generation (`outpost-generation.md` §3, §16.1,
   §17).

### 5.2 Level initialisation

1. Stop every running status effect (safety net; `status-effects.md`).
2. Line of sight on unless dev mode; LOS alpha 1; LOS mode from the config
   (`world-rendering.md`). Forced docking: only in the tutorial mode (false here).
3. Place the main sub (`outpost-generation.md` §16.2, "start" side). When the start
   location refuses automatic docking, a message box (no header) shows the location
   type's refusal text or `campaignenteroutpostprompt.cantdockwithhostile`; it is
   created during the load and stays open (`loading-screen.md` §8 lets message boxes
   update during loading; UNVERIFIED §24.7). The automatic dock and lock run **without
   effects**, so no docking sound or sparks (`docking-port.md` §7).
4. Every loaded outpost, beacon and wreck sub disables its obstructed waypoints
   (`ai-pathfinding.md`).
5. A new entity spawner (`game-loop.md` §3.7).
6. Round missions := the campaign's missions of this round (`missions.md`: selected
   missions of the current location that take place in this level, plus the extra
   missions of §5.1 step 4).
7. Game mode start (§5.4).
8. Start every round mission in list order (`missions.md`).
9. Reset the objective display (`objectives-hud.md`); event manager round start
   (`events.md`; its own processing waits until the loading screen has closed,
   `loading-screen.md` §2.5); achievement hook (Steam spec, later).
10. Mission start messages (§6.1 step 3).
11. Single player only:
    - level loaded: outpost NPCs (`outpost-generation.md` §18) unless a round mission
      forbids outpost NPCs; corpses and beacon station preparation (`level-submarines`
      spec, later);
    - automatic item placement with the campaign's start item set
      (`initial-supplies.md` §4).
12. Clear the "recently encountered creatures" metrics (hook, no behaviour).
13. Camera position := the controlled character's position, else the main sub's, else
    the first loaded sub's (`camera.md` §12.2). Round duration := 0. Reset the frame
    timer (`game-loop.md` §1.3). The round is **running**.

### 5.3 Crew spawn

Part of the game mode start (§5.4 step 3e). Infos in crew order (the crew manager's
list; `crew-and-orders.md` §4.7 sorts the UI later):

1. Clear the crew list UI and the crew character list. Close any open context menu.
2. Main-sub points := `character-info.md` §7.1 for the crew and the main sub.
3. **Spawn inside the outpost** when all of: the level is an outpost level with a start
   outpost; no round mission forces team 1 to start in the sub; the outpost's generation
   parameters ask for the crew to spawn inside and the outpost is connected to the main
   sub (or there is no main sub); and the current location's faction is not hostile.
   Then the spawn points are the **outpost crew points**:
   - candidates: waypoints of spawn type `Human` in the start outpost that lie in a
     hull whose water percentage is ≤ 50;
   - prefer those in an airlock (the hull's outpost module tags contain `airlock`, or the
     waypoint is tagged `airlock`); else those in the outpost's first placed module (its
     initial module); else those without any tag; none → no outpost points;
   - while there are more points than crew members, remove one at a random index
     (unsynced); while there are fewer (and at least one), append a copy of a random one
     (unsynced).
   With no outpost points the crew spawns at the main-sub points.
4. For each member *i*: team `Team1`; create the character at spawn point *i* with the
   info's name as seed and "loaded from save" when the info has saved state; initialise
   it with main-sub point *i* and spawn point *i* (`character-info.md` §10.4: saved
   health, saved inventory or job items, talents, ID card tags, saved orders); add it to
   the crew; it becomes the controlled character if none is controlled yet or its info is
   marked as last controlled (`crew-and-orders.md` §5).
5. Sort the crew list by saved crew list index (`crew-and-orders.md` §4.7).
6. NPC conversation timer := uniform 5–10 s (unsynced) (NPC conversation spec).

Spawning clears an info's "new hire" flag (§16.1).

### 5.4 Game mode start

1. Generic: remember the start time.
2. Campaign (shared): clear the "dialog lines last spoken" times; every faction's
   reputation-at-round-start := its current reputation; then purchased services from the
   latest save:
   - hull repair bought → every wall section of the main sub and of player subs directly
     docked to it set to 0 damage, without events or explosion effects
     (`wall-damage.md` §4.5); flag cleared;
   - item repair bought → every item with a repairable component in those subs gets
     full condition; flag cleared;
   - lost-shuttle flag cleared (the shuttle itself was restored by the sub loader,
     `submarine-format.md` §3.7);
   - "switched subs this round" := false; teleport target := none.
   In single player the "bought this round" flags and the "bought in the latest save"
   flags are the same values (buying a service sets the latter directly).
3. Single-player campaign:
   a. deliver purchased items (those not delivered immediately) to the main sub and
      clear the purchase list (store spec, later);
   b. apply pending upgrades, then the sanity check (`upgrades.md` §13.3);
   c. if not saved on start: show the saving indicator, write the **on-load save**
      (`save-format.md` §8.1 trigger 1, §8.3 with the on-load flag; §10 here),
      saved-on-start := true. This happens **before** the crew is spawned, before missions
      start and before NPCs and initial supplies (derived);
   d. crew-dead flag := false; crew-dead timer := 5 s;
   e. crew spawn (§5.3);
   f. creatures from the save (below);
   g. legacy crew-wide orders, if the save had them, are applied and the element dropped
      (`crew-and-orders.md`);
   h. purchased ID cards are initialised (store spec, later);
   i. hide the saving indicator after its delay.

**Creatures from the save** (`save-format.md` §5.8), each `creature` element in order:
create the character from the element (failures skipped). Spawn position: if the saved
sub name is empty or differs from the main sub's name: a pet whose owner is in a player
sub → the owner's position; else a random `Human` waypoint of the main sub (unsynced),
else a random `Human` waypoint of any player sub (unsynced), else the main sub's
position, else the origin. Otherwise the main sub's world position + the saved relative
position. A creature whose params force offensive combat and that has a human AI gets an
"assault enemy" order just below the highest order priority (not abandoned while
disallowed). Teleport there; select the controller by its saved id in the main sub.

### 5.5 After the level initialisation

Still inside the round start, after §5.2:

1. Clear the power grids (rebuilt on the next solve, `power.md`). Clear the casualty
   set.
2. Client: if an old round summary is still open, make its continue button visible.
   Clear boss progress bars (`character-hud.md`). Create the new round summary record
   with the round missions, the start location and the end location; it snapshots every
   faction's reputation **now** (after NPCs, missions and the mode start).
3. Client: centred start messages (§6.1 steps 1–2); the pause-menu toggle is allowed
   again; hint manager round start (hint spec); event log notification icon off.
4. Items relocated by the AI during the previous round (`ai-human.md`): message box
   (empty header) `itemrelocated`, flag cleared.
5. Clear the event log's non-persistent entries (`events.md`).
6. Diving-suit warning: if never shown in this campaign and the level's real-world depth
   at world y = 0 is > 4000 m (`level-generation.md`): after a 5 s delay a message box
   `warning` / `hint.upgradedivingsuits`; the "warning shown" flag (saved in `stats`)
   is set now.
7. Outpost level with a start outpost: "entered outpost" plugin hooks. Client: "round
   started" plugin hooks. (None in vanilla.)

## 6. Round-start presentation

### 6.1 Messages

1. A blank centred message (lifetime 3 s, no sound) — a spacer.
2. With an end location and a level: the biome's display name in a colour interpolated
   from `CadetBlue` to `DarkRed` by difficulty / 100, lifetime 5 s; then
   `Destination` + ": " + the end location's name (`CadetBlue`, default lifetime
   clamp(length / 5, 3, 10) s); then the mission line: when more than one round mission
   shows a start message, `Mission` + ": " + the names of all round missions shown in
   menus joined with ", "; otherwise the first start-message mission that is shown in
   menus, or `None`. Without an end location: `Location` + ": " + the start location's
   name. All without sound. A centred message whose text equals a message already shown is
   not added again.
3. Mission start message boxes: for every round mission, side objectives last
   (`missions.md`): an in-game message box with the mission's name, description and
   icon, once per mission, when the prefab asks for a start message and the mission is
   shown in menus (or the prefab shows it even when hidden).

### 6.2 Initial camera sequence (only after §4)

A coroutine that:

1. Waits until the loading screen has closed.
2. Remembers the controlled character, disables its AI controller, clears the controlled
   character and its inputs, hides the HUD.
3. First-round flag or "campaign reset" (§15): if a `campaignstart` slideshow exists,
   start it (the game is paused while it runs, §7.1); put the camera on the centre of the
   start outpost's (else the main sub's) docked borders with the intro zoom
   (`camera.md` §10.3); wait (pause-menu toggle blocked) until the slideshow's last text
   is shown; run the first-round camera transition (`camera.md` §10.2 row 1) to the end;
   clear the reset flag.
   Otherwise: the later-round transition to the remembered character, else the main sub
   (`camera.md` §10.2 row 2).
4. Restore: the remembered character's selected items cleared, its AI controller
   enabled, it becomes controlled again; HUD shown.

Level transitions (§11) have no initial camera sequence; the camera starts at the
controlled character (§5.2 step 13).

While the sequence runs no character is controlled, so the music rules that need one do not
apply (`world-audio.md` §14.1 rule 3): an outpost's own music starts only after the pan.

### 6.3 Slideshows

Content type `Slideshows`: `<Slideshow identifier>` with `<Slide>` children. A slide: `text`
(text key, else the text itself), an optional `<Portrait>` sprite, and times in seconds:
`fadeindelay` 0, `fadeinduration` 2, `fadeoutduration` 2, `textfadeindelay` 2,
`textfadeinduration` 3, `pressanykeydelay` (default twice `textfadeindelay`).

The player shows slide `s` (0 … n − 1) and a timer that starts at 0 with each slide:

1. Picture: fades in over `fadeinduration` after `fadeindelay`: slide 0 from black, later
   slides from transparent over the slide before, which stays opaque below. A slide with the
   same picture file as the one before draws nothing new. Without a portrait the screen is
   filled with the picture colour instead.
2. Text: fades in over `textfadeinduration` after `textfadeindelay`. `[submarine]` and
   `[location]` are replaced by the main submarine's and the start outpost's names.
3. Any key or a left click: before the text starts or while the timer is ≤ `textfadeindelay` +
   `fadeinduration` the timer jumps to the end of the text fade; later the next slide starts.
4. After the last slide ("last text shown") the last picture and its text fade out over
   `fadeoutduration`; then the slideshow is finished.

Drawing: the picture covers the screen at 1.1 × the covering scale and drifts inside its
margin by two samples of the raw noise (at t × 0.02, planes 0 and 0.5). Text: `Font`, wrapped
at a third of the screen width, centred, white with a black shadow one pixel down and right, on
the `CommandBackground` sprite (half the screen wide, twice the text's height, the text's
alpha). `pressanykey` fades in within one second after `pressanykeydelay`, centred 40 GUI
units below the text.

## 7. During a round

### 7.1 Pausing

`game-loop.md` §1.4. The single-player campaign itself requests a pause while any of:
the forced map is up; a level transition (§8) runs; the campaign interface shows the
map tab and no conversation dialog is open; a slideshow runs and has not shown its last
text. While paused, its "while paused" update runs instead (§7.3). Total play time and
the round duration only advance in unpaused ticks.

### 7.2 Per-tick session update

`game-loop.md` §2.1 gives the order (round duration, event manager, game mode, missions
from last to first, client extras). The game mode part:

1. Crew manager update: active orders fade out and are removed (order spec), NPC
   conversations, the crew list UI (`crew-and-orders.md` §4.4), report buttons.
2. Campaign (client part): medical clinic update (clinic spec, later); Escape removes
   every open round summary; the campaign interface updates when shown or forced.
   Single-player campaign part (§7.3) — the client part runs only when the
   single-player part does not return early (step 1 there).
3. "Game mode update" plugin hooks.

### 7.3 Single-player campaign update

1. Return at once while a level transition or a submarine transition runs, or after game
   over.
2. The client campaign part of §7.2 step 2; slideshow update; radiation update
   (`campaign-map.md` §12).
3. Secondary mouse button clicked or Escape hit: close the campaign interface; if the
   visible message box is a round summary whose continue button is visible, remove it.
4. Campaign interface shown or forced map → character controls disabled for this tick.
5. HUD and upper HUD visible: update the end-round button (input); if a level transition
   runs or the forced map is up, return.
6. Available transition (§7.5) → automatic triggers:
   - *teleport* → load a new level;
   - outpost level: end biome and *next* → load a new level (otherwise nothing; leaving
     an outpost needs the button or the map);
   - connection level: end biome and *next* → load a new level; else *next* and the
     leaving sub is docked to the end outpost → load a new level; else *back* and the
     leaving sub is docked to the start outpost → load a new level; else *none* while the
     campaign interface shows the map → close the campaign interface. Then the hint
     manager's transition hook.
7. Crew-dead check (§7.8).

**While paused** (§7.1) instead: nothing during a level or submarine transition or after
game over; else step 3, the slideshow update, the chat box and report buttons update.

### 7.4 Exits and the leaving sub

**At the start exit** (for a sub *S*, level loaded): if the level has a start outpost:
*S* is directly docked to it → yes; the start outpost has exit points → the exit point
test; otherwise the distance test. Without a start outpost: the distance test.
**At the end exit**: if the level has an end outpost: directly docked → yes; exit points
→ exit point test; else distance test. Without an end outpost, in an outpost level with a
start outpost: the exit point test against the start outpost (an outpost level's only
exit is its outpost's exit points; no exit points → never at the end). Otherwise the
distance test.

- Distance test: the sub's world position is within **6000** px of the level's start
  (end) exit position (`level-generation.md` §4.3), squared-distance strict less.
- Exit point test: the sub's docked borders in world space against each waypoint of spawn
  type `ExitPoint` of that outpost (collected when the outpost loads, waypoint order): a
  point with a size (`exitpointsize` ≠ 0, a rectangle of that size centred on the point)
  passes when the rectangles overlap (touching counts); a point without size passes when
  it lies strictly inside the borders. Rectangles are y-up (top edge at y, extending
  down).

**Leaving sub** (none without a level or main sub):

- Outpost level: always the main sub.
- Connection level: the *leaving players* are the controlled character if alive (single
  player). Team := the first leaving player's team, else `Team1`.
  - Candidate at the start: no start outpost → the closest sub to the start exit
    position (§7.4.1); with a start outpost → the first non-shuttle sub of that team
    directly docked to it (or the main sub if that sub is docked to the main sub); none
    docked → in a connection level, only if a leaving player is inside the start outpost,
    the closest sub to the outpost if it is at the start exit. Any candidate that is
    docked to the main sub is replaced by the main sub.
  - Candidate at the end: an end outpost with exit points → the closest sub to the
    outpost if at the end exit; outpost level → none; no end outpost → the closest sub to
    the end exit position; else as at the start with the end outpost.
  - Players at start := 0 unless the start candidate exists and is at the start exit;
    then the number of leaving players inside it, inside a sub docked to it, or inside the
    start outpost. Same for the end.
  - Both 0 → no leaving sub. Otherwise the start candidate if its count is strictly
    greater, else the end candidate.

§7.4.1 *Closest sub*: among loaded subs (load order), skipping subs of type outpost or
outpost module (beacons and wrecks are not skipped), subs above the level (hidden or
despawned), respawn shuttles and subs of another team; the smallest squared distance to
the given position, the first one on ties.

**Subs left behind** (relative to the leaving sub *L*): every loaded sub that is not *L*,
not directly docked to *L*, is a player-type sub of team `Team1`, is not a respawn
shuttle and does not belong to an outpost sub (a sub whose own parent is an outpost); in
an outpost level: farther than 6000 px from *L*; in a connection level: when *L* is at
the end exit, a sub whose "at end exit" differs; else a sub whose "at start exit"
differs.

### 7.5 Available transition

No level or no main sub, or no leaving sub → *none*. A teleport target set →
*teleport* (next level = the target's level data). The main sub would be left behind →
*none*. Then `campaign-map.md` §10.2 decides the kind and the next level data. Summary:

| Level | Leaving sub | Condition | Kind | Next level |
|---|---|---|---|---|
| connection | at end exit | end location has an outpost type and the level has an end outpost | *next* | end location's level |
| connection | at end exit | otherwise | *next-empty* | selected connection's level, or none |
| connection | at start exit | current location has an outpost type and the level has a start outpost | *back* | current location's level |
| connection | at start exit | a selected location ≠ current, current has no outpost, a selected connection whose level is not the loaded one | *leave* | selected connection's level |
| connection | at start exit | otherwise | *back-empty* | selected connection's level, or none |
| connection | neither | — | *none* | — |
| outpost | — | current location is the last end location | *end* | start location's level |
| outpost | at end exit | current is an earlier end location | *next* | next end location's level |
| outpost | — | other end locations | *none* | — |
| outpost | — | not an end location | *leave* if a location is selected and the selected connection has level data, else *none* | that level |

**Load a new level** (the entry every trigger uses): ignored while a level transition is
already running (console error). Run the "before level loading" listeners once (then
cleared). No level or no main sub → initial level (§4). Otherwise compute the available
transition; *none* or no next level → console error with the state, nothing happens.
Otherwise: close the campaign interface and the forced map; log the transition;
first-round flag := false; mirror := a connection is selected and the current location is
not its first location (computed **before** the transition changes the location); start
the level transition (§8).

### 7.6 End-round button and prompts

**Visibility and label** (evaluated in the draw pass, every frame): hidden when the HUD or
upper HUD is hidden, the forced map is up, a level transition runs, or a round mission
forbids leaving the location. Otherwise, by the available transition:

| Kind | Shown when | Label |
|---|---|---|
| *next*, *next-empty* | the leaving sub is not docked to the end outpost | `EnterLocation` (*next*) / `EnterEmptyLocation`, `[locationname]` = end location |
| *leave* | always | `LeaveLocation`, `[locationname]` = start location |
| *back*, *back-empty* | the leaving sub is not docked to the start outpost | `EnterLocation` / `EnterEmptyLocation`, `[locationname]` = start location |
| *none* | outpost level, not end biome, and the controlled character is in a sub of a friendly team or in a hull whose module tags include `airlock` | `LeaveLocation`; if a salvage mission still needs a target brought to the sub: tooltip `SalvageTargetNotInSub`, colour red × 0.7, hover red |

and only while the campaign interface is closed and the forced map is not up. In an
outpost level with unfinished tutorial objectives while the main sub is still connected
to the start outpost: hidden. Finally shown only if the controlled character exists and
is not incapacitated. The label is truncated to the button width − 5 (tooltip = full text
when truncated). Offset down by the suicide button's height when that button is visible.
The button (style `EndRoundButton`, text `EndRound` until labelled, pulsing, shadowed text)
is 450 × UI x-scale (× 3 on ultrawide) by 40 × UI y-scale, centred horizontally on the
top button area's centre line.

**Auto-open**: when the button is visible and the transition becomes *next-empty* for the
first time since the round start (remembered kind ≠ *next-empty*), the hint hook runs,
the destination selection is cleared and the button's click is invoked (opens the map).

**Click** → fuel check:

1. Check the main sub's fuel (`lowfuel` rule of the sub document, fuel spec). With a
   pending sub switch the low-fuel value is (current low and pending low) when items are
   transferred, else the pending sub's. In a friendly outpost level with low fuel and no
   purchased item tagged as reactor fuel: message box `lowfuelheader` / `lowfuelwarning`
   with `ok` (confirm) and `cancel` (Escape closes it). Otherwise confirm at once.
2. Confirm: with a controlled character and the transition *back* or *next* → end the
   round now (below). Otherwise open the campaign interface on the map tab.

**Map Start button** (campaign interface map tab, `StartCampaignButton`; hidden when the
selected connection is the loaded level and the displayed location is the current one):

1. Outpost safety check (only in an outpost level with a main sub): over the main sub's
   hulls and those of connected subs of the same type, excluding wet rooms: water volume /
   volume ≥ 0.25 → flooded; any living, non-removed, non-human, non-pet character whose
   group is not `pest`, not friendly to `Team1`, inside a hull of those subs → monsters.
   Either → message box `warning` with `leaveoutpostwarning.flooded` and/or
   `leaveoutpostwarning.monsters` (each followed by a newline), a blank line and
   `leaveoutpostwarning.confirm`; buttons `yes` (continue) / `no`.
2. If no mission tick box is selected in the mission list while the list contains a
   selectable main mission of the current location: message box `nomissionprompt`,
   `yes` (continue) / `no`.
3. End the round now (below).

**End the round now**: available transition and leaving sub; *none* or no leaving sub →
nothing. No next level → **forced map**: map tab selected, destination cleared; nothing
else (the forced map stays until a transition starts, §7.5). *next-empty* → set the
current location to the level's end location, else the current one (`campaign-map.md`
§10.3 "set location"). Subs left behind (§7.4) → message box `Warning` with
`LeaveSubBehind` (one) or `LeaveSubsBehind`, `Yes` → load a new level, `No` → close.
Otherwise load a new level.

### 7.7 Other prompts during a round

- Money changes (§18.1).
- Recipe unlock notifications (`fabricators.md`).
- Hints (hint spec), event conversations (`events.md`), mission state messages
  (`missions.md`).

### 7.8 Crew dead

After §7.3 step 6 every tick: if the crew-dead flag is false and no crew character is
both alive and still in the crew (fired members do not count) → flag := true. While the
flag is true: timer −= step; at ≤ 0 → game over (§13). The timer counts game time only
(not while paused) and is reset only by the next round start (5 s). Crew characters are
the crew manager's character list; dead characters have left it (`crew-and-orders.md`
§4.8), unconscious ones have not.

## 8. Level transition

A coroutine (the "level transition"; the game is paused while it runs, §7.1; coroutines
still step). Inputs: kind, next level data, leaving sub, mirror.

1. Next level := the input. Success := any crew character is alive.
2. Music override `endround` on success, else `crewdead`, for 18 s (`world-audio.md`
   §14.1). Saving indicator on when success. Crew-dead flag := false.
3. On success: register the round's event data at round end (`events.md`; the full
   registration, not only finished events).
4. Remember the round's location (the current location) and a copy of the round's
   missions (the round end clears them, and the transition may move the location).
5. End the round (§9) with the kind (this creates the round summary unless the kind is
   *end*).
6. Hide the summary's continue button; remember the summary if it is the visible message
   box.
7. Last controlled character := the controlled character; controlled := none.
8. Map effects by kind (`campaign-map.md` §10.3): *none* → error "no transitions
   available" (the coroutine fails); *back*, *next*, *next-empty* (passed levels + 1 for
   *next* and *next-empty*), *teleport*; *end* → the campaign end (§15), then first-round
   flag := true; *leave*, *back-empty*, *same*: no map effect.
9. World steps (`campaign-map.md` §10.4) with the round duration, the remembered location
   and missions.
10. Clear the centred messages.
11. Not *end*:
    a. camera transition to the main sub (`camera.md` §10.2, "SP campaign round end",
       bottom-centre alignment for *leave*, else centre, pan 5 s); overlay sprite := the
       portrait of the selected location, else the current location (the location type's
       portrait list indexed by |portrait id| mod count; none → no sprite);
    b. fade: each step t += step; overlay colour := transparent→white at t / 5 s; until
       t ≥ 5 s and the camera transition has ended; then overlay white for one more step.
       Drawn as a black rectangle with the overlay alpha, then the sprite tinted with the
       overlay colour scaled to cover the screen; without a sprite just the overlay
       colour;
    c. success: regenerate the current sub document from the live sub, then a normal save
       (§10). Failure: drop the pending sub switch; put the summary in the game-over state
       (§13.1);
    d. clear every crew info's current orders. The save of step c has written them
       (`save-format.md` §5.9.6), and that record is what the crew gets when it spawns in the
       next round (§5.3): the orders last from round to round, unless a target is gone;
    e. summary screen and next round (§11).
12. Saving indicator off.

## 9. Ending the round

Session-level end (also used by game over with kind *none*):

1. "Round ending" := true. Clear the power grids and changed connections; clear the
   thief-search references (AI cache).
2. Process every pending spawn and removal without network events (`game-loop.md` §3.7).
3. Inside a guard (an exception → console error "unknown error while ending the round",
   the remaining steps of this list are skipped, step 4 still runs):
   a. the event manager runs the round-end actions of active scripted events
      (`events.md`);
   b. crew characters := the crew manager's characters (players and bots); remember the
      money (single player: the wallet balance);
   c. end the round missions (`missions.md`): every mission in list order ends with the
      kind (completion check, location type change, rewards: crew experience, money into
      the wallet, missions-completed counters, reputation, data rewards, actions; or
      failure actions). Then, if any mission completed, the crew's "any mission
      completed" talents; if all completed, the "all missions completed" talents;
   d. every crew character's "round end" talents;
   e. client: close the pause menu and the tab menu; close the death prompt; block the
      pause-menu toggle; if the summary is wanted (not the test mode, the game screen is
      selected, a summary record exists, kind ≠ *end*): clear the centred messages,
      remove open round summaries, build the summary (§12) and show it as a message box;
      its continue button (`Close`) removes it. Clear the tab menu's round state; remove
      open conversation message boxes; reset the objective display; clear boss bars;
   f. achievement hook (round ended);
   g. game mode end (§9.1);
   h. event manager round end (clears its sets and events, `events.md`); stop every
      status effect; clear affliction effect caches; the round is **not running**;
   i. every location rebuilds stores marked by a mid-round type change
      (`campaign-map.md` §10.5);
   j. analytics: not reproduced; total play time += round duration;
   k. hint manager round end; clear the round missions.
4. "Round ending" := false; "round ended" plugin hooks.

### 9.1 Campaign end of round

With kind *k*:

1. Outpost level: for every crew character with an inventory, each item anywhere in it
   that is stolen (illegitimate), lies in a sub, and whose sub's team differs from the
   character's: the character drops it (log). Then **taken items**: every item spawned in
   a non-player outpost or sub, unless it is still in the inventory of a living outpost
   NPC (team ≠ `Team1`); it counts as taken when its root owner is not in an outpost or
   the item itself is not in an outpost. With a start outpost: "left outpost" plugin
   hooks.
2. With a map and a cargo manager: register the taken items at the current location
   (`campaign-map.md` §9.3); if *k* ≠ *none*: update the store stock (sold items added,
   bought items removed, sold list cleared).
3. Single player: clear the buy crate, sell crate and sell-from-sub crate.
4. With a start outpost: outpost NPCs that are dead or removed are registered as killed
   at the current location; the outpost's NPC record is cleared.
5. Every dead character: its info leaves the crew; it despawns at once (also those that
   normally stay, e.g. wreck corpses), without network events.
6. Remove every ID card lying in a container tagged as a despawn container (duffel bags).
7. Every crew info with a cause of death leaves the crew.
8. Close the door of every docking port of a player sub whose port is docked to an
   outpost sub.
9. Reactors of player subs of team 1 or 2 whose last user was an AI user: automatic
   temperature on.

So a crew member who dies in single player is gone for good once the round ends, unless
revived before (there is no permadeath setting in single player; the `permadeaths`
element stays empty).

## 10. Saving: when and in which order

Save points of the single-player campaign (`save-format.md` §8.1) in this spec's terms:

| Save | Where | Kind |
|---|---|---|
| on-load save of a new campaign | §5.4 step 3c, first round start | on-load (no backup, version not advanced) |
| round end with success | §8 step 11c, after world steps | normal |
| campaign end | §15 step 4, before the world steps of that transition | normal |
| save and quit | §14.1 | normal |

The save itself (`save-format.md` §8.2–§8.3) writes, inside the campaign element:
attributes (purchased services, cheats), settings, stats, event manager and event log,
unlocked recipes, creatures (`save-format.md` §5.8: living non-human characters in a
player sub, or outside and owned by a player-team pet owner, not marked to skip), then for
**every character with an info** in the world: dead → its info leaves the crew; its info's
"last controlled" := it is the last controlled character of §8 step 7; health captured;
inventory captured (stolen items removed when inside an outpost) and its items **deleted
from the world**; orders captured. Then the crew (only the crew infos; reserve-bench infos
are not written), metadata, map, cargo, upgrade manager, wallet; plugin hooks.

Consequences (derived): the on-load save of a new campaign contains crew infos without
inventories (they get job items again when that save is loaded); "last controlled" is
only correct for round-end saves — the on-load save and save-and-quit use the character
remembered at the previous transition (none in a fresh session), so after save and quit
the first crew member is controlled on load (UNVERIFIED §24.3).

## 11. Summary screen and the next round

After §8 step 11d:

1. Select the **summary screen**: it takes the round summary frame (re-parented to the
   screen), draws the overlay sprite scaled to cover the screen (centred), the GUI, and
   at 95 % of the height, centred by the width of the bare text, the text
   `campaignstartingpleasewait` + 1–3 dots (count = whole total seconds mod 3 + 1) in the
   large font, white.
2. Start the next round (§5) with the next level data and the mirror flag **in the
   background** (a worker task, the shared random generators bound to that task). An
   exception is stored and rethrown by the summary screen's next update (crash; §25
   decision 1).
3. When the task ends: overlay cleared; select the game screen; the summary's continue
   button visible again; HUD shown; cursor wait state cleared.

The new round runs as soon as the game screen is selected, with the summary still open
on top; nothing pauses it (derived, UNVERIFIED §24.1). The summary closes with its
continue button, Escape or the secondary mouse button (§7.3 step 3).

Leaving the summary screen returns the frame to its previous parent.

## 12. Round summary content

Built at round end from the summary record of §5.5 step 2 (start and end locations,
round missions, start reputations). Layout and the shared mission/reputation elements are
the tab menu's (`tab-menu.md` §6.5 and the reputation element); positions below are
relative.

- **Game over** (for the header) := every crew character is dead or incapacitated
  (vacuously true when no crew character is alive).
- **Header** text (large font, above the crew panel, wrapped), with `[sub]` = the current
  or pending sub's display name, `[location]`, `[worldsteps]` = whole world steps:
  game over → `RoundSummaryGameOver`; *leave* → `RoundSummaryLeaving` (start location);
  *next* → `RoundSummaryProgress` (end location); *next-empty* →
  `RoundSummaryProgressToEmptyLocation` (end); *back* → `RoundSummaryReturn` (start);
  *same* → `RoundSummarySaveAndReturnToSameLocation` (start); *back-empty* →
  `RoundSummaryReturnToEmptyLocation` (start); *teleport* →
  `RoundSummaryTeleportToLocation` (teleport target, else current location); otherwise
  without a main sub `RoundSummaryRoundHasEnded`, else `RoundSummaryProgress` when the
  main sub is at the end exit, else `RoundSummaryReturn` (location: the end location if
  the main sub is at the end exit, else the start). An end-biome start location fills a
  missing location name. Still missing → console error, `[UNKNOWN]`.
- **Crew panel** (0.35 × 0.4 of the screen, min 400 × 350, header `crew`): crew infos of
  any team but `Team2`, by crew list index; per row the job icon, the name in the job
  colour and a status: alive → `Unconscious` (dark orange) if unconscious, else
  `Injured` (dark orange) if vitality / max < 0.8, else `StatusOK` (green); no character
  and new hire (or active service) without cause of death → `CampaignCrew.NewHire`
  (blue); dead or absent without cause → `CauseOfDeathDescription.Unknown` (dark red);
  affliction cause → the affliction's cause-of-death text; other causes →
  `CauseOfDeathDescription.<type>` (dark red). Rows fade in one after another (0.25 s
  delay each step, 0.15 s fade).
- **Reputation panel** (campaign; right of the crew panel, header `reputation`): every
  faction by menu order then name, with its change since the round start snapshot and
  the path-unlock note (`tab-menu.md`).
- **Mission panel** (below, 0.5 × 0.4): if whole world steps > 0 a line
  `timeonmission.label` with `timeonmission.valuesingular`/`valueplural`; then the end
  message (none in single player); then the missions to display: the round missions shown
  in menus or whose end message must show, plus the start location's selected missions
  and side objectives that take place there or lead to the selected location, plus side
  objectives of the selected location that touch the start location (`missions.md`
  defines "shown", end-message conditions, reward and reputation texts). A round mission
  lists: outpost-destroyed reason, reputation and reward texts unless failed, then the
  success, failure or neutral message; others: reputation and reward texts, description,
  shown messages. Completion icons animate 0.25 s apart. No missions → `nomission` with
  the no-mission icon. Then the event log entries of this round (not the persistent
  ones, `events.md`).
- **Buttons**: `Close` (the continue button); in the game-over state also `QuitButton`
  and `LoadGameButton` (§13.1).

## 13. Game over and restart

### 13.1 Game over

When the crew-dead timer runs out (§7.8):

1. Game-over flag := true (the mode update stops, §7.3 step 1; the world keeps running,
   derived).
2. End the round (§9) with kind *none*: the summary is built with the game-over header;
   missions end with *none*; dead crew infos leave the crew; **nothing is saved**.
3. Game-over state of the summary: continue button hidden (and excluded from the
   layout); add `QuitButton` → select the main menu (which unloads the subs) and remove
   the summary; add `LoadGameButton` → reload (§13.2) and remove the summary. The summary
   cannot be closed with Escape (the mode update no longer runs).

The same game-over state is applied when a level transition happens without a living
crew member (§8 step 11c); the next round then still loads behind the summary screen
(quirk, reproduce; practically unreachable because the end-round button needs a living
controlled character).

### 13.2 Reload ("load previous save")

Achievement hook (round interrupted); unload every sub; load the save from the
session's **load path** (§3 with the session's current (*L*, *P*)). After any save in
this session *L* = *P*; a session loaded from a backup that has not saved yet reloads the
backup. Errors are reported like the Load Game panel's.

## 14. Pause menu exits (single-player campaign)

Entries of the pause menu (its layout, Escape handling and the other modes' entries are
`pause-menu.md`; its Settings button is `settings-menu.md`), single-player campaign part: `PauseMenuRetry` (verification
`PauseMenuRetryVerification`), `PauseMenuSaveQuit` (verification
`PauseMenuSaveAndReturnToMainMenuVerification`) only in a friendly outpost level, with
the crew-dead flag false and no round mission that forbids saving; `PauseMenuQuit`
(verification `PauseMenuQuitVerification`).

### 14.1 Save and quit

Only if still in a friendly outpost level when confirmed:
1. Saving indicator on.
2. Save-and-quit handling (`save-format.md` §8.2 step 1): listeners (once); friendly
   outpost → store stock update; end the missions with *none*; register only finished
   events; rebuild stores of locations whose type changed.
3. Regenerate the current sub document if the sub still exists.
4. Campaign end of round (§9.1) with kind *none* (not the full §9).
5. Normal save (§10).
6. Then as quitting (§14.3).

### 14.2 Retry

Remove the round summary if open and conversation boxes; reload (§13.2).

### 14.3 Quit

Creature metrics saved (hook). Clean up references to the session (lights, particles,
static lists, hints, speech bubbles, water renderer buffers). If the round is running:
achievement hook (interrupted), analytics (not reproduced). Close all message boxes;
select the main menu (unloads subs); the session is dropped.

## 15. Campaign end

Triggered by the *end* transition (§8 step 8; in vanilla the end mission loads a new
level after its cinematic, `missions.md`).

1. Every player-team character: negative afflictions removed. Campaign-end plugin hooks.
2. Map reset (`campaign-map.md` §10.6 steps 2–4, including radiation, reputations to
   their initial values, metadata cleared except keys starting with `campaign.`,
   `upgrade.`, `tiermodifier`; the event log cleared including persistent entries).
3. Regenerate the current sub document; **normal save** (§10).
4. Select the **campaign end screen**; HUD shown. Its finish action: "campaign reset" :=
   true; initial level (§4); first-round flag := true.
5. Back in the campaign end: metadata `campaign.endings` += 1; tutorial disabled in the
   settings; analytics (not reproduced).
6. Back in §8: first-round flag := true; world steps (§8 step 9) on the reset map;
   centred messages cleared; no camera fade; saving indicator off.

Steps 5 and 6 happen **after** the save of step 3, so the file written at the campaign
end has the old `campaign.endings` value, the tutorial setting unchanged and no world
steps for this transition; the next save writes them (derived, UNVERIFIED §24.5).

**Campaign end screen**: black background; on selection the `campaignending` slideshow
starts (§6.3, if defined) and the credits (`Content/Texts/Credits.xml`) restart hidden;
achievements `campaigncompleted` and `campaigncompleted_radiationenabled` /
`_radiationdisabled` (Steam spec).

- Every drawn frame: music override `ending` (no duration of its own); the slideshow while it
  is not finished, then the credits. The cursor lies over both (the slides of the campaign's
  start have none: the HUD is off there, §6.2).
- The credits: the list of `main-menu.md` §5.7 over the whole screen, without its frame, glow
  and blocker, without a scroll bar and deaf to the wheel; it does not start over. A `close`
  button lies at the bottom right: a tenth of the screen, at most 300 × 50 GUI units, 20 GUI
  units from both edges; a click jumps to the end of the list.
- Every update: the slideshow; when the credits have reached the end: the finish action, and
  the music override is cleared. Leaving the screen shows the cursor and clears the override.
- The pause menu opens here too (`pause-menu.md` §2 case 11: nobody is controlled, no
  window is open) and stops the slideshow and the credits; the key that opens it also counts as
  "any key" for the slideshow. Its entries are those of a level that is not a friendly
  outpost: retry (loads the save written in step 3) and main menu.

**What the player sees**, start to end: the boss dies → sound, three seconds later the camera
goes to it, shaking, turning, flashes and the collapse for 20 s (`missions.md` §7.14) → no
fade, no round summary (§9 step 3e: none for *end*) → three slides from black, a key each →
credits (between four and five minutes at 1080p, or `close`) → loading screen of the start
location with its key prompt → `campaignstart` slideshow and the intro camera (§6.2).

A dead crew does not stop the ending: *end* does not look at "success" (§8 step 1), it saves
and shows the end screen (only if the last one dies within the crew-dead timer's 5 s before
the transition; otherwise the game is over first, §7.8).

**Home & Harbor ending** (`video-playback.md` §8): the DLC's ending selects its own
screen instead (ended round, `dlcending` music). Abyssal: when this campaign-end state is
implemented, its Home & Harbor branch creates `abyssal_ui::screens::dlc_ending::DlcEndingVideo`
on selection, calls `update` each update (with "multiplayer client whose round still
runs") and `draw` while its phase is not `AfterVideo`, opens the video with
`play::video::Videos::open(<Home & Harbor folder>/Content/Video/DLC_end_video.webm, 1.0)`,
reports a failure with `video-dlc-ending-failed`, then runs the slideshow and credits as
above; dropping it on deselection disposes the video. `abyssal play --dlc-ending-test`
runs that video part alone (`video-playback.md` implementation status).

The new round after the end is the initial level of the reset map (start location), with
the loading screen, the `campaignstart` slideshow and the intro camera again (§6.2).

## 16. Crew management between rounds

Hiring, firing and renaming happen through the crew (HR) interface of an outpost NPC
(campaign interface tab `Crew`), only while a round runs; their UI is later work. Data
rules:

### 16.1 Hiring

- Hireable characters of a location: generated on first access, up to **6**
  (`campaign-map.md` §9.3), each with a salary (`character-info.md` §5.6).
- **Price** of a hire = trunc(salary × (1 + max(Σ, −1))), Σ = the sum over the session's
  crew characters of their saved stat value "hire cost multiplier" for the hire's job
  (talents).
- **Crew limit**: at most **16** infos in active service. Adding a pending hire is
  refused when (pending hires + crew infos) ≥ 16; the hire button is disabled with
  tooltip `canthiremorecharacters` while that holds. The crew header shows `crewsize`
  with `[current]` = crew infos, `[max]` = 16.
- **Minimum reputation**: a faction hire whose faction reputation (rounded) is below its
  minimum cannot be hired.
- **Affordability**: the crew tab's per-row hire button (adding a pending hire) does
  **not** check money; only the validate button and the purchase itself do. A row's text
  is dimmed when unaffordable only after a reputation change has refreshed the rows, and
  the button stays clickable (`campaign-ui/02-crew-hiring.md` §5.3; applied 2026-12-21).
- **Validate hires** (button; enabled when the total price is affordable and there are
  pending hires): skip pending hires whose original-name identity equals that of a crew
  info that is still a new hire (duplicates); refuse if the total of the rest is not
  affordable; hire one by one in pending order, stopping at the first failure: check the
  minimum reputation, pay the price from the wallet (refuse if not affordable; "money
  spent at location" plugin hooks), mark the info as a new hire, clear its title, remove
  it from the location's hireables, add it to the crew infos. At least one hired → the
  location view refreshes and a message box `newcrewmembers` / `crewhiredmessage`
  (`[location]`) with `Ok`.
- New hires do **not** spawn during the current round; they spawn at the next round start
  (§5.3), which clears their new-hire flag. Until then the round summary shows them as
  `CampaignCrew.NewHire`.
- Removing a pending hire resets its name to its original name and puts it back in the
  hireable list if the location still offers it.
- Sounds: hire and remove buttons play the `Cart` UI sound; message boxes have no sound
  (`audio.md` §4).

### 16.2 Firing

Fire button enabled when the info is in the crew infos and there are more than one of
them. Confirmation `FireWarningHeader` / `FireWarningText` (`[charactername]`), `Yes` /
`No`. Yes: the info leaves the crew infos. The character (if spawned) stays in the world
for the rest of the round but no longer counts for the crew-dead check and is not saved
(only crew infos are written) — UNVERIFIED §24.4 for what the crew list shows.

### 16.3 Renaming

Allowed for crew and pending hires. A dialog (`campaigncrew.givenickname`, a text box with
the player name length limit; CR/LF replaced by spaces as typed; `confirm`, `cancel`).
Confirm with the trimmed text: empty or unchanged → refused (the box flashes red);
crew info → rename (`character-info.md` §12: sanitised, ID card and duffel bag name tags
updated) and its crew list row refreshes; pending hire → the hire is renamed.

### 16.4 Other outpost services (data hooks only)

Each is applied at a defined point of this flow; the UIs come later:

| Service | Bought | Takes effect |
|---|---|---|
| store purchases | during the outpost round | delivered at the next round start (§5.4 step 3a), except "deliver immediately" items; stock updated at round end (§9.1 step 2) |
| sales | during the round | stock updated at round end |
| hull repair, item repair, lost shuttle recovery | during the round (flags) | next round start (§5.4 step 2, sub loader) |
| upgrades | pending list | next round start (`upgrades.md` §13.3) |
| submarine purchase / switch | owned list, pending switch | the switch is carried out when saving (`save-format.md` §8.2 step 4), the new sub loads at the next round start |
| medical clinic | during the round | immediately (clinic spec) |
| hires | §16.1 | next round start |

## 17. Money, reputation, experience and skills at the round end

- Money: mission rewards go into the wallet when missions end (§9 step 3c). The balance
  is clamped to [0, 1 073 741 823]; a deduction is refused when the balance is too low
  (except the plain deduct used by multiplayer).
- Reputation: mission reputation rewards at the same point (`missions.md`); reputation
  changes during the round come from NPC attacks, stealing and events (outside this
  spec). The summary shows the change since the round-start snapshot.
- Experience: mission completion grants experience to the crew (`missions.md`,
  `character-info.md` §14). Talents of types "round end", "any mission completed", "all
  missions completed" run at §9 step 3c–3d.
- Skills: there is **no** separate skill gain at the round end; skills grow during the
  round (`character-info.md` §4.6).

## 18. Notifications

### 18.1 Money change messages

Every wallet balance change ≠ 0 shows a message above the controlled character (single
player): `moneygainformat` (yellow) or `moneyloseformat` (red), `[money]` = the formatted
absolute amount; message identifier `money` (a newer message with the same identifier and
a value merges with an existing one younger than half its lifetime); with sound
(`UIMessage`, delayed when queued behind other messages). Mission rewards at the round end
of a transition therefore show and sound while the controlled character still exists (§8
step 5 precedes step 7). No message for the initial sub price deduction (no controlled
character).

### 18.2 Saving indicator

Shown during saves and level transitions; a HUD element (indicator spec, later).

## 19. Sounds and music

### 19.1 Music (`world-audio.md` §14.1)

| Moment | Music |
|---|---|
| loading screen | music keeps updating; the game screen is selected before the screen closes, so game rules apply (`loading-screen.md` §9) |
| campaign start slideshow, intro camera | game-screen rules: outpost location-type music in outpost levels |
| first 120 s of a connection level | `start` |
| main sub at the end exit | `levelend` |
| level transition and summary | override `endround` (success) / `crewdead` for 18 s (§8 step 2) |
| game over | the transition override does not apply (no transition); game-screen rules continue; `crewdead` comes only from the death prompt (multiplayer) |
| campaign end screen | override `ending` while drawn; cleared when the credits finish or the screen is left |

### 19.2 Sounds

- No sound for: the loading screen, the round-start centred messages, the start docking
  (no effects), the camera transitions, the overlay fade, the summary screen, message
  boxes (round summary, prompts, mission start boxes).
- `UIMessage` for money changes (§18.1) and for other character messages with sound.
- UI clicks: the end-round button, map Start, prompt buttons use their default click
  sound (`audio.md` §4.4); hire/remove buttons `Cart` (§16.1).
- World sounds of the new round start with the world (`world-audio.md`).

### 19.3 Text keys used here

`EndRound`, `EnterLocation`, `EnterEmptyLocation`, `LeaveLocation`,
`SalvageTargetNotInSub`, `LeaveSubBehind`, `LeaveSubsBehind`, `Warning`/`warning`, `Yes`,
`No`, `yes`, `no`, `ok`, `cancel`, `Ok`, `lowfuelheader`, `lowfuelwarning`,
`nomissionprompt`, `leaveoutpostwarning.flooded`, `leaveoutpostwarning.monsters`,
`leaveoutpostwarning.confirm`, `StartCampaignButton`,
`campaignenteroutpostprompt.cantdockwithhostile`, `Destination`, `Mission`, `None`,
`Location`, `itemrelocated`, `hint.upgradedivingsuits`, `campaignstartingpleasewait`,
`Close`, `QuitButton`, `LoadGameButton`, `crew`, `reputation`, `nomission`,
`timeonmission.label`, `timeonmission.valuesingular`, `timeonmission.valueplural`,
`RoundSummary*` (§12), `StatusOK`, `Unconscious`, `Injured`, `CampaignCrew.NewHire`,
`CauseOfDeathDescription.*`, `moneygainformat`, `moneyloseformat`, `newcrewmembers`,
`crewhiredmessage`, `canthiremorecharacters`, `crewsize`, `FireWarningHeader`,
`FireWarningText`, `campaigncrew.givenickname`, `confirm`, `PauseMenuRetry`,
`PauseMenuRetryVerification`, `PauseMenuSaveQuit`,
`PauseMenuSaveAndReturnToMainMenuVerification`, `PauseMenuQuit`,
`PauseMenuQuitVerification`. All come from the install (`abyssal-l10n`).

## 20. Random numbers

- Synced stream: level generation, outposts, NPCs, initial supplies reseed it themselves
  (`level-generation.md`, `outpost-generation.md` §19, `initial-supplies.md` §8); this
  flow adds no synced draws.
- Unsynced draws (not reproducible): default crew variants (§2), outpost crew spawn
  point trimming/duplication (§5.3), crew spawn point shuffle and picks
  (`character-info.md` §7.1), creature spawn waypoints, NPC conversation timer, music
  choice, hireable generation.
- Missions use generators seeded from the level seed (`missions.md`).
- The background round start (§11) runs on a worker with the generators bound to it;
  Abyssal's generators are per-simulation resources, so no binding is needed.

## 21. Edge cases and quirks (reproduce)

1. The initial mirror flag is true with nothing selected; harmless because outpost
   levels are never mirrored (§4).
2. Map generation of a new campaign runs before the loading screen opens (§2).
3. The sub price is not deducted when unaffordable (§2 step 2e).
4. The on-load save precedes crew spawn, missions, NPCs and supplies (§5.4).
5. "Last controlled" is stale for the on-load save and save-and-quit (§10).
6. The new round runs under the open summary (§11).
7. A transition without a living crew still loads the next round behind a game-over
   summary (§13.1).
8. The campaign-end save precedes the endings counter, the tutorial switch-off and the
   world steps (§15).
9. The forced map cannot be dismissed except by starting a transition (§7.6).
10. The end-round button's auto-open and its label are computed in the draw pass: with
    the HUD hidden it never auto-opens.
11. Game over's Quit selects the main menu without the quit clean-up (§14.3); Abyssal
    drops the session the same way as Quit (no visible difference).
12. Reserve-bench crew records in a single-player save are loaded but not written back
    (§10).
13. The summary header says game over when all living crew are incapacitated, even on a
    successful transition (§12).

## 22. Abyssal notes (not original behaviour)

- The session is a simulation-side state machine owned by `abyssal-world`, driven on the
  thread that owns the live simulation; the client shows the loading screen, summary
  screen and prompts from snapshot data and sends the player's choices back as commands.
  Where the original runs the next round start on a worker while the summary screen is
  up, Abyssal runs the whole §5 procedure as a background build job on a staging world
  and hands it to the simulation by move; the round's results must not depend on that
  timing (`AGENTS.md` §4). **Decided in `docs/adr/0021-round-flow-state-machine.md`**
  (states, transitions, build jobs, cancellation, the §25 error rule, save points, entry
  points, network-role hooks, crates); its "Decisions for the user" are open.
- Analytics are never sent. Achievements are hooks until the Steam spec.
- The "cheats enabled" message box of §3 step 3e has hard-coded English text in the
  original (not a text key). Abyssal shows its own string from `i18n/` (added to every
  language when this is implemented).
- Abyssal never writes into the install: the temp folder and saves live in the save
  folder (`save-format.md` §12.9).
- `abyssal play --save <file>` (ARCHITECTURE §3) should enter at §3; `play --new-campaign`
  with a seed and sub (test hook) at §2 step 1.

## 23. Test plan

**Scripted runs of a campaign round (Abyssal tooling, user note 2026-12-22).** A campaign round
usually opens an event conversation box at its start (the round-start events, `events.md` §4).
While a box is open the controlled character's controls are disabled every frame
(`event-actions.md` §5.6 step 8), so scripted keys and movement do nothing and screenshots show
the box. A scripted run closes every start box before its own steps: a box without options with
the Use key once 0.5 s have passed (`--step wait:40 --step key:e`, once per box); a box with
options by clicking an option (`--step click:X,Y`, position from a screenshot). Scripted runs
ignore the real mouse and wheel. Tests that check controls, HUD or world views in a campaign
round must assert that no conversation box is open before they judge the result.

### 23.1 Unit tests (hand-written fixtures, no install)

1. Available transition table (§7.5): fixture map with an outpost start, an empty end, an
   end-location chain; every row of the table including teleport precedence and "main sub
   left behind → none".
2. Exit tests (§7.4): distance 5999/6000/6001 at start and end; exit points with and
   without size (overlap touching counts, point on the border does not); docked to the
   outpost; outpost level without exit points never at the end.
3. Leaving sub: counts at both ends, ties go to the end, docked-to-main replacement,
   player inside the start outpost requirement in connection levels.
4. Subs left behind: outpost level 6000 px rule; connection level exit comparison;
   outpost-owned subs and shuttles excluded.
5. Outpost crew points (§5.3): airlock hull tag, waypoint tag, initial module, untagged
   fallback, hulls at 50 % and 50.1 % water, trimming and duplication counts.
6. Crew-inside-outpost rule: each condition flipped.
7. Crew-dead timer: fired members ignored, unconscious counts as alive, paused ticks do
   not count, 5 s → game over once.
8. End-round button table (§7.6) with label keys; tutorial-objective hiding; salvage
   tooltip.
9. Fuel check and outpost safety check (25 % threshold, pests, pets, wet rooms).
10. Hire rules: limit 16 with pending hires, duplicate skip, price with talent multiplier
    (Σ < −1 clamps), minimum reputation rounding, stop at first failure.
11. Fire enable rule; rename refusal (empty, unchanged).
12. Wallet: clamp, refused deduct, unaffordable sub price leaves the balance.
13. Round-end order (§9) with recording stubs: missions end before talents, summary
    before mode end, mode end before event end, store rebuild after.
14. Campaign end order: save before the endings increment and world steps.
15. Summary header choice for every kind and game-over; crew status choice.
16. Save point order: transition → world steps → regenerate sub → save; failure path
    saves nothing.

### 23.2 Integration (`#[ignore]`, `ABYSSAL_GAME_DIR`)

1. New campaign (fixed seed, Humpback): session created, first round starts, crew spawns
   at the expected points (outpost airlock when the outpost parameters ask for it), the
   on-load save exists, has no backup, has crew without inventories, and loads in
   Abyssal.
2. Load the real save of this machine (`save-format.md` §14): first level loads, crew
   comes from the save with inventories and health.
3. Scripted transition *leave* → connection level → *next*: world steps applied, save
   written with one backup, summary data correct, next round starts.
4. Game over: kill the crew, 5 s later the game-over summary; reload restores the last
   save.
5. Campaign end via a fixture map whose current location is the last end location:
   save written, map reset, initial level of the start location.
6. Round trip: the saves written in 1–5 load in Abyssal and are byte-compared at the XML
   level with the original's rules (`save-format.md` §13).

### 23.3 With the running game (parity)

Compare the original's save after each save point with Abyssal's for the same seed and
actions (map, crew, metadata, stats, sub documents); the UNVERIFIED checks of §24.

## 24. UNVERIFIED (needs the running game)

1. **World runs under the summary** (§11). Check: end a round with a transition, wait
   with the summary open for 30 s; observe water/NPC movement and compare the tab menu's
   round time with the wall clock.
2. **Menu freeze before the loading screen** (§2). Check: start a new campaign and time
   the gap between the click and the loading screen's first frame.
3. **Last controlled after save and quit** (§10). Check: control the second crew member,
   save and quit in an outpost, reload; note who is controlled; inflate the save and
   read `lastcontrolled` on the crew records.
4. **Fired character** (§16.2). Check: fire a bot in an outpost; is the body still
   there and is its row still in the crew list until the round ends?
5. **Campaign-end save content** (§15). Check: after finishing the campaign (or with a
   save edited to start at the last end location), inflate the save written at the end
   and read `campaign.endings` and the tutorial setting; compare with the next save.
6. **Money message sound at the transition** (§18.1). Check: complete a paid mission,
   trigger the transition and listen for the message sound before the fade.
7. **Docking refusal box during loading** (§5.2 step 3). Check: arrive at a hostile
   outpost; is the message box visible on top of the loading screen or only after it
   closes?
8. **Game over keeps the world running** (§13.1). Check: let the crew die; watch the
   world behind the game-over summary.

## 25. Decisions for the user

**Decided 2026-12-21 by the coordinator on the user's standing instruction:** item 1, the
proposal (show an error, return to the main menu, keep the round-end save).

1. **Exception while starting the next round behind the summary screen** (§11 step 2).
   The original rethrows it (the game crashes to its error handling). Proposal: Abyssal
   reports the error in a message box with the details, returns to the main menu and
   leaves the round-end save (already written) intact so the player can load it.
   Alternative: reproduce the crash. Needs one new Abyssal string (all languages) if the
   proposal is taken.

## 26. Findings for other specs (not edited here)

- `campaign-map.md` §5.4 says the first outpost level is mirrored (quirk). The flag is
  true, but level generation forces it off for outpost levels (`level-generation.md`
  §3.1), so the first outpost level is **not** mirrored; §16 UNVERIFIED item 8 there can
  be closed as derived.
- `campaign-setup.md` §7.2 step 4: the campaign also creates a default crew (unsynced
  draws) before the setup's crew replaces it, and the sub price is deducted only if
  affordable (§2 here).
- `save-format.md` §8.1: the on-load save happens inside the game mode start, before the
  crew spawns (§5.4 here); the "last controlled" staleness of §10 here.
- `loading-screen.md` §2.3: the in-game loader of a new campaign is preceded by
  synchronous map generation in the menu handler.

## 27. Ledger notes (to apply)

- `ledger/gamesession.toml`:
  - `…/ClientSource/GameSession/GameModes/SinglePlayerCampaign.cs`: `todo` → `studying`,
    source `reference`, notes "Session creation, initial level, initial camera, level
    transition, per-tick mode update, game over, campaign end, save element order.
    (spec: docs/specs/round-flow.md §2–§8, §10, §13, §15)"
  - `…/SharedSource/GameSession/GameModes/CampaignMode.cs`: notes += "Transitions,
    leaving sub, subs left behind, mode start and end, save-and-quit, campaign end,
    hiring, creatures at round start. (spec: docs/specs/round-flow.md §5.4, §7.4–§7.5,
    §9.1, §14.1, §15, §16.1)"
  - `…/ClientSource/GameSession/GameModes/CampaignMode.cs`: `todo` → `studying`,
    notes "End-round button, fuel and outpost safety checks, summary screen with
    background round start, transition overlay. (spec: docs/specs/round-flow.md §7.6,
    §8, §11)"
  - `…/SharedSource/GameSession/GameSession.cs`: notes += "Round start, level
    initialisation, round end, mission end order, previous-save reload. (spec:
    docs/specs/round-flow.md §5, §9, §13.2)"
  - `…/ClientSource/GameSession/GameSession.cs`: notes += "Round summary holder. (spec:
    docs/specs/round-flow.md §5.2, §12)"
  - `…/SharedSource/GameSession/GameModes/GameMode.cs`: notes += "Start/end hooks in the
    round flow. (spec: docs/specs/round-flow.md §5.4, §9)"
  - `…/SharedSource/GameSession/CrewManager.cs`: status stays `implemented` (partial),
    notes += "Campaign: crew limit 16, round init, outpost crew points, fire, rename
    todo. (spec:
    docs/specs/round-flow.md §5.3, §16)"
  - `…/SharedSource/GameSession/HireManager.cs`: `todo` → `studying`, notes "Hire price
    with talent multiplier, 6 hireables, pending-hire rename. (spec:
    docs/specs/round-flow.md §16.1)"
  - `…/ClientSource/GameSession/RoundSummary.cs`: status stays `implemented` (tab-menu
    parts), notes += "Round summary frame, header choice and crew status todo.
    (spec: docs/specs/round-flow.md §12)"
  - `…/SharedSource/GameSession/Data/Wallet.cs`: notes += "Clamp and deduct rules. (spec:
    docs/specs/round-flow.md §17)"
  - `…/SharedSource/GameSession/SlideshowPrefab.cs`: notes += "Used at campaign start
    and end. (spec: docs/specs/round-flow.md §6.2, §15)"
- `ledger/screens.toml`: `…/Screens/RoundSummaryScreen.cs` and
  `…/Screens/CampaignEndScreen.cs`: `todo` → `studying`, notes "(spec:
  docs/specs/round-flow.md §11, §15)"; `…/Screens/MainMenuScreen/MainMenuScreen.cs`:
  notes += "Start and load handlers continue in round-flow.md §2–§3."
- `ledger/gui.toml`: `…/GUI/HRManagerUI.cs`: `todo` → `studying`, notes "Crew limit,
  hire validation, fire and rename rules (data). (spec: docs/specs/round-flow.md §16)";
  `…/GUI/GUI.cs`: notes += "Pause-menu campaign exits. (spec: docs/specs/round-flow.md
  §14)"
- `ledger/map.toml`: `…/SharedSource/Map/Submarine.cs`: notes += "Start/end exit tests,
  exit points, closest sub. (spec: docs/specs/round-flow.md §7.4)";
  `…/SharedSource/Map/Levels/Level.cs`: notes += "Exit distance 6000, crew inside outpost
  rule. (spec: docs/specs/round-flow.md §5.3, §7.4)"; `…/SharedSource/Map/WayPoint.cs`:
  notes += "Outpost crew spawn points. (spec: docs/specs/round-flow.md §5.3)"
- `ledger/root.toml`: `…/ClientSource/GameMain.cs`: notes += "Mode pause and quit to
  main menu. (spec: docs/specs/round-flow.md §7.1, §14)"
- `ledger/utils.toml`: `…/Utils/SaveUtil.cs`: notes += "Save points in the round flow.
  (spec: docs/specs/round-flow.md §10)"
- `ledger/sounds.toml`: `…/Sounds/SoundPlayer.cs`: notes += "Round-end and campaign-end
  music overrides. (spec: docs/specs/round-flow.md §19)"

## 28. Implementation status (Abyssal, 2026-12-21)

ADR 0021's round flow and the campaign session, written from this spec:

- `crates/abyssal-world/src/flow/`: `RoundFlow` (states `MainMenu`, `PreparingSession`,
  `LoadingRound`, `Running`, `Leaving`; commands `NewCampaign`, `LoadSave`, `StartTest`,
  `RoundShown`, `Reload`, `SaveAndQuit`, `Quit`; events and snapshot), the build job on a
  `round-build` thread with the cancel token, stages and panic containment (`build.rs`),
  the `save-writer` thread (`save_writer.rs`). Generic over its builder; the transition
  table, the §25 error and panic paths, cancellation and waiting for writes are tested
  with a synchronous fake builder (`flow/tests.rs`).
- `crates/abyssal-world/src/session/`: §2 (new campaign: the sub file's bytes become the
  save's sub entry, wallet from the preset definition, map generation, the discarded
  default crew's unsynced draws, sub price only if affordable, owned subs) and §3 (load:
  the whole save model is kept, the map through `map::save::load`, §3 step 3g). The
  setup's crew members get their infos and records right before the on-load save.
- `crates/abyssal-world/src/round/`: §4 step 1 (initial level data and mirror flag), §5.1
  steps 3–5 and 7 (the level generated by `level::build_level` on the build thread with the
  session's synced stream, the current location as start and the selected one as end, the
  cancel token checked between stages; `round/level.rs`), §5.2 step 3 with the level's start
  outpost (`outpost-generation.md` §3.1 inside level generation, §16.2: docked in outpost
  levels, below the entrance outpost in connection levels), §5.4 step 3c (on-load
  save), §5.3 (crew from the saved records incl. outpost crew points, last controlled,
  crew list index; `character-info.md` §12.1–§12.2 reading, §10.4; saved health,
  `character-health.md` §17), §5.2 step 11 initial supplies; the test mode's round
  (`test_round.rs`, ADR §8).
- Client (`crates/abyssal/src/play/flow.rs`): one client program; the main menu, the
  in-game loading screen (`play/loading.rs` `round`) and the game screen (`view/viewer.rs`
  `run_round`) are driven by the flow. New Game Start and Load Game send commands; the
  pause menu's Retry, Save and Quit and Main Menu (§14) return the round to the flow.
  `abyssal play --save <file>` loads a save at start; `play --sub` goes through
  `StartTest`.

**Round end and transitions (campaign chain step 1b, 2026-12-21)**, written from §7–§13, §14.1,
`campaign-map.md` §9.4, §10, §12, `reputation.md` and `submarine-format.md` §4.9:

- `crates/abyssal-world/src/campaign/`: `transition.rs` (§7.4 exits incl. exit points and the
  closest sub, the leaving sub, subs left behind; §7.5 available transition; §7.6 button
  label; `campaign-map.md` §10.3 map effects, set location, move to the next location with
  the `campaign.location.*` metadata; world steps per round), `round_state.rs` (per-tick
  session update: round duration, NPC damage → reputation, the theft scan, the crew-dead
  timer §7.8, automatic transitions §7.3 step 6, the end-round button), `round_end.rs` (§8
  steps 1–11c, §9.1 steps 1–4, §10.5, §13.1 "nothing saved"), `summary.rs` (§12 content),
  `world_step.rs` (`campaign-map.md` §10.4 with type changes §9.4 and radiation §12),
  `reputation.rs`, `capture.rs` (sub regeneration, crew health/inventory/skills/XP capture).
- Flow (`flow/mod.rs`): states `Summary { ready }` and `GameOver`, commands `EndRound(kind)`
  and `CrewDead`; the next round builds on the build thread from the session (the old round
  dropped there, ADR 0021 §3); the round-end save goes to the save writer with a backup.
  Save and Quit (§14.1) and the round-end save now capture the live round.
- Client: the end-round button and the campaign map (`view/campaign.rs`, `view/campaign_map.rs`,
  `abyssal-ui/src/screens/round_summary.rs`, `screens/campaign_map/`), the summary screen and the game-over summary
  (`play/summary.rs`).

**Stubs and gaps** (in order of importance):

1. **Missions** (§5.1 step 4, §5.2 steps 6–10, §9 steps 3a and 3c, §14.1 step 2): done
   2026-12-22 for the classes `missions.md` "Implementation status" lists. Talents (3c–3d),
   achievements are hooks; hints: `hints.md`.
2. **Summary presentation** (§11 step 3): the next round starts under the open summary as soon as
   it is built (2026-12-22: `play/summary.rs` hands the summary to `view/viewer.rs`); rows, mission
   entries and their marks appear one after the other. A header too long for the screen is made
   smaller (Abyssal's own rule, `AGENTS.md` §5: the original lets it leave the screen).
   The opening slideshow and pan (§6.2–§6.3) and the closing pan with the destination's picture (§8
   step 11a–b) are `crates/abyssal/src/view/cinematics.rs` (2026-12-22); scripted runs skip the opening
   unless `ABYSSAL_OPENING` is set. Since 2026-12-22 crew rows have the job's icon and colour and
   the cause of death, the reputation panel is the tab menu's faction list, and when the crew died
   the summary opens over the world, which goes on (`round_end::game_over`, `view/viewer.rs`);
   the flow's `GameOver` screen remains for a transition without anybody alive.
3. **Leaving** (2026-12-22): the campaign map screen chooses the destination and the missions
   (`campaign-ui/01-campaign-map.md` status). Done: the fuel check, the auto-open on *next-empty*, the
   Start button's safety check and no-mission prompt, subs left behind, the forced map, the pause
   (§7.1), the button hidden by a mission that forbids leaving, the salvage reminder, the navigation
   terminal's prompts (`machine-interfaces.md` §6.5: `view/campaign.rs`), docking refused by a hostile
   outpost, and the campaign end (§15: flow state `CampaignEnd`, `campaign/ending.rs`,
   `play/ending.rs` with the slideshow and `abyssal-ui/src/screens/{campaign_end,credits}.rs`,
   `view/end_scene.rs`), a pending submarine in the fuel check (`leave::low_fuel`), the button's
   tutorial rule. *Teleport* comes from the console command
   `togglecampaignteleport` (`campaign-ui/01-campaign-map.md` §3.5). Not done: *same* has no caller in
   the original at all (checked 2026-12-22). The button moves down below the "Give in" button (`EndRoundUi::set_shift`).
4. **Save capture**: crew health, inventories (items with their source elements; ID cards
   and instance tags written and restored), skills, experience and last controlled are
   captured; orders are not written (dropped; the original writes the reachable ones);
   creatures (§10 `creatures`) keep the loaded element; §9.1 step 1's drop of stolen items
   carried inside a foreign outpost: `Simulation::drop_stolen_goods` (2026-12-22); §9.1 steps 5–9 beyond dead crew
   leaving the crew are not done (despawning dead characters, despawn-container ID cards,
   docking port doors, reactor automatic temperature) — they affect only the live world.
5. **Saved inventories** are restored partially: prefab, condition, instance tags and ID card
   only; prosthetic-slot items are not placed first (`save-format.md` §5.9.4).
6. Creatures of the save come back after the crew (`pets.md` §10, `campaign/creatures.rs`).
   Not yet: event manager round start in other levels, upgrades and
   services (§5.4 steps 2, 3b, 3f–3h), the initial camera sequence (§6.2), round-start
   messages (§6.1), crew management (§16), the
   crew-inside rule of docking, `hideentitysubcategories`, the "cheats enabled" box, the saving
   indicator on screen. Reputation and skill notices show as top-centre HUD messages with the
   message sound (the original floats them over the controlled character, merged by
   identifier); money messages come from the store screen.
7. The client builds the scene after the loading screen closes (ADR §5 asks for it behind
   the screen): the last loading frame stays up for that time.
8. Money at the round end: there is no round-end income or cost besides mission rewards
   (§17); purchases and sales change the wallet during the round (`store.md`).

**Settled (coordinator, 2026-12-21, from the reference):** §4 step 1 is right. The
single-player campaign's initial level is the selected connection's level when a connection is
selected, else the current location's level, mirrored when the current location is not the
connection's first location (`C/GameSession/GameModes/SinglePlayerCampaign.cs`, initial level
load). So the user's save (Orca at "Moytura Habitation Outpost" with a destination selected)
correctly starts in the connection level `coldcavernsbasic`, not at the outpost.

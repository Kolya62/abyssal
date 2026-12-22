# Initial supplies and automatic item placement (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the automatic item
placer: which submarines get supplies at round start and when (player submarines once,
wrecks, beacon stations, pirate submarines, ruins and the start outpost every time they
are loaded), the start item sets (the campaign's "Starting supplies" setting), the
`<PreferredContainer>` spawn data of item prefabs, the order of containers and prefabs,
every draw from the synced random stream, stacking and full containers, quality of spawned
items, the `initialsuppliesspawned` / `ismanuallyoutfitted` submarine flags, the outpost
"taken items" filter, loot regeneration (respawn shuttle, the `scavenger` talent) and the
suitable-container spawner used by disembark perks.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§15).

Related: `random.md` (MT generator, `Shuffle`, `Range`, `Value`, weighted selection,
`StringToInt`, §6.1 reseed table), `game-loop.md` §8 (synced draws, wearable variant draw),
`inventory.md` ("INV": stack sizes §3, prefab probes §3.5, is-full §2.4, spawner §10.2),
`item-containers.md` ("IC": `autofill`, containable rules, put wrappers §5.2, insertion
§6.1, `spawnwithid` §9, network spawn data §10.4), `submarine-format.md` (root attributes
§1.2, ids §4), `campaign-setup.md` (§2.2.2 start item sets, the "Starting supplies"
carousel), `content-packages.md` (`StartItems` file type, `<clearall>`), `xml-reading.md`
(identifier arrays, prefab numeric ids §4.8), `map-entity-prefabs.md` (item prefab
attributes), `ai-objectives.md` / `ai-human.md` (other users of preferred containers).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/GameSession/AutoItemPlacer.cs` (round-start entry, start items, placement pass, loot
  regeneration, suitable-container spawner)
- `S/Items/StartItemSet.cs`, `S/ContentManagement/ContentFile/StartItemsFile.cs` (start
  item sets)
- `S/Items/ItemPrefab.cs` (`PreferredContainer` parsing and defaults, container
  preference checks, `CargoContainerIdentifier`)
- `S/Items/Components/Quality.cs` (`GetSpawnedItemQuality`)
- `S/Items/Components/ItemContainer.cs` (`AutoFill`, `ShouldBeContained`, `SpawnWithId`
  on item load), `S/Items/ItemInventory.cs` (`IsFull`, prefab slot checks,
  `HowManyCanBePut`), `S/Items/Inventory.cs` (`CanProbablyBePut`)
- `S/Items/Components/Wearable.cs` (synced variant draw on creation)
- `S/Map/Submarine.cs` (`MainSubs`, connected subs, `FindContainerFor`, saving the flags),
  `S/Map/SubmarineInfo.cs` (`InitialSuppliesSpawned`, `IsManuallyOutfitted`, `Type`,
  copy constructor, default name)
- `S/GameSession/GameSession.cs` (`InitializeLevel`: single-player call, owned submarines),
  `V/Networking/GameServer.cs` (`StartGame`: server call, extra cargo)
- `S/GameSession/CargoManager.cs` (`GetOrCreateCargoContainerFor`, `GetCargoPos`,
  `DeliverItemsToSub`)
- `S/Map/Map/Location.cs` (`TakenItem`, `RegisterTakenItems`, `takenitems` save
  attribute, `DisplayName`), `S/Map/Levels/Level.cs` (start outpost name),
  `S/Map/Outposts/OutpostGenerator.cs` (generated outpost info)
- `S/Map/WayPoint.cs` (`GetRandom`)
- `C/Screens/SubEditorScreen.cs` (save dialog "Manually outfitted" tickbox, test mode),
  `C/Screens/CampaignSetupUI/CampaignSetupUI.cs` (start item set carousel),
  `S/GameSession/GameModes/CampaignSettings.cs` (`StartItemSet`),
  `S/GameSession/GameModes/GameModePreset.cs` (single-player flags),
  `C/GUI/SubmarineSelection.cs` (switch warning)
- `V/Networking/RespawnManager.cs`, `S/Networking/RespawnManager.cs` (respawn
  containers), `S/Characters/Talents/Abilities/CustomAbilities/CharacterAbilityRegenerateLoot.cs`
- `S/DisembarkPerks/PerkBehaviors/SpawnItemPerk.cs` (suitable-container spawner user)
- `S/DebugConsole.cs` (`autoitemplacerdebug`, `startitems`)
- Install data: `Content/Items/StartItems.xml`, all item files of the vanilla package and
  Home & Harbor, `Content/Submarines/Humpback.sub`, text keys `manuallyoutfitted`,
  `manuallyoutfittedtooltip`, `startitemset`, `startitemsettooltip`,
  `startitemset.<set>`, `unspecifiedsubfilename`

## 1. Overview

The placer is **authority-only**: single player, or the server. Clients never run it; they
receive the items as ordinary entity spawns. It runs once per round start, after the level
and all its submarines are loaded, NPCs and corpses are spawned and the beacon station is
prepared, and does three things in this order (§4):

1. **Player submarines** (`MainSubs`: the main sub, plus the second team's sub in PvP)
   that have not had their supplies yet: spawn the **start item set** (§5) into the main
   sub, then run the **placement pass** (§7) over the main sub and its docked subs of the
   same team, then mark them all as supplied. Happens once per submarine life (the flag is
   saved, §3).
2. **Other loaded submarines** (wrecks, beacon stations, AI-controlled/pirate subs,
   ruins) not marked: placement pass on each; mark it. These are loaded fresh every round,
   so they are filled every round.
3. **The start outpost** of an outpost level, if not marked: reseed the synced stream from
   its name, placement pass, mark it.

The placement pass reads `<PreferredContainer>` elements of item prefabs (§6): "spawn
this many of me, with this probability, into each container with this identifier or tag".
The same pass is reused for regenerating one container's loot (§9.1). A separate
"spawn N of X into suitable containers or crates" helper lives next to it (§9.2).

### 1.1 Where the player controls it

There is **no "spawn initial supplies" checkbox** in the original. What exists:

| Control | Where | Effect |
|---|---|---|
| "Starting supplies" carousel (text `startitemset`, options `startitemset.<set>`: English "Low" = `hard`, "Normal" = `normal`, "High" = `easy`) | campaign setup, both single-player and the multiplayer campaign settings (`campaign-setup.md` §2.2 `StartItemSet`, §5.1 carousel row 5) | chooses the start item set of §5 (campaign setting `StartItemSet`, default `normal`, saved and network-synced with the campaign settings). Affects pass 1 only; the placement pass is the same for every choice |
| "Manually outfitted" tickbox (texts `manuallyoutfitted`, tooltip `manuallyoutfittedtooltip`) | sub editor, save dialog, submarine settings (next to "Hide in menus") | sets `ismanuallyoutfitted` on the sub. A **ticked** box **disables** step 1 (start items and placement pass) for that sub in every mode. It is the inverse of the "checkbox" one might expect |
| "Extra cargo" (server settings) | multiplayer server settings | not the placer: a list of prefab × count delivered as cargo crates (`CargoManager.DeliverItemsToSub`, unsynced waypoint) to every main sub at the start of each non-campaign round and at the first round of a campaign (while the session's sub info is not yet marked, §3). Hook for the server-settings spec |
| `autoitemplacerdebug` / `outfitdebug` console command | debug console (release builds too) | toggles a log of every placed prefab × count per pass |
| `startitems` / `startitemset <set>` console command | debug console | replaces the **default** start item set used when the game mode supplies none (non-campaign rounds); process-wide, not saved |

The tickbox also suppresses one switch-submarine warning in the campaign: when switching
to a sub that is not owned and not manually outfitted without transferring items, the
game warns that the new sub has no supplies (`SubmarineSelection`; UI hook).

### 1.2 Game modes

| Mode | Placer runs | Start item set | Mode filters (§6.2) |
|---|---|---|---|
| Single-player campaign | yes (`InitializeLevel`) | campaign setting | campaign |
| Multiplayer campaign | yes, server (`StartGame`) | campaign setting | campaign |
| Sandbox, mission (co-op) | yes, server | default (`normal`) | not campaign |
| PvP | yes, server; both teams' subs | default | not campaign, PvP |
| Sub editor test mode (`testmode`) | yes, single-player path, no level | default | not campaign; level difficulty 0 |
| Tutorial | yes, single-player path | default | not campaign; the tutorial sub (`Dugong_Tutorial`) is manually outfitted, so step 1 skips it |
| Dev sandbox / quick start | yes, single-player path | default | not campaign |

"Single-player" for start items (§5.2) is the game mode preset's single-player flag:
true for single-player campaign, tutorial, dev sandbox and test mode.

## 2. Entry points

| Caller | When | What |
|---|---|---|
| Single player: end of level initialisation in round start (`InitializeLevel`), only when not networked, after missions started, the event manager started, start message shown, NPCs (unless a mission forbids outpost NPCs), corpses, beacon station prepared — or, without a level (test mode), outpost-module NPCs | every round start | §4 with the campaign's start item set (none outside campaigns) |
| Server: `StartGame`, after the respawn manager is created, purchased cargo created, NPCs, corpses, beacon station prepared; before crew spawning; extra cargo comes later | every round start | same |
| Respawn manager (server) | each respawn with a respawn shuttle | §9.1 on every respawn container of the shuttle |
| Talent ability `CharacterAbilityRegenerateLoot` (vanilla talent `scavenger`: `randomchance` 0.25, `randomChancePerItem` 0.3) | first time the character opens a given container in a life (the set of opened containers is not kept through death); then an **unsynced** `Range(0,1)` draw: nothing if `randomchance` < draw | §9.1 on that container with skip probability 1 − per-item chance (0.7) |
| Disembark perk `SpawnItemPerk` | campaign perks | §9.2 |

## 3. Submarine flags (`.sub` and saves)

Two root attributes of the submarine XML (`submarine-format.md` §1.2, header table in
`campaign-setup.md` §2.1):

| Attribute | Type | Default when missing | Written |
|---|---|---|---|
| `initialsuppliesspawned` | bool | false | always, by every submarine save (`true`/`false`) |
| `ismanuallyoutfitted` | bool | false | always |

Life cycle of `initialsuppliesspawned`:

- Each loaded submarine has its **own copy** of its info (loading copies the info), so
  setting the flag on a loaded sub does not touch the info it was loaded from (the sub
  editor's backup in test mode, the other PvP team's sub loaded from the same file).
- Set to true by §4 on: the main sub and every docked sub of the same team (step 1);
  every non-player, non-outpost sub filled (step 2); the start outpost (step 3).
- Persisted when the campaign saves the current and owned submarines (their XML is
  regenerated from the loaded sub: `save-list.md` §2.3, `<name>.sub` entries), so the next
  round of the campaign loads the sub with `true` and step 1 skips it. Outside campaigns
  nothing is saved; every round starts from the file (false) and fills again.
- All vanilla and Home & Harbor `.sub` files have `false` (install survey: 35 player,
  9 AI-controlled, 10 beacon, 12 outpost, 222 outpost-module and 13 wreck subs; none
  true). Vanilla subs with
  `ismanuallyoutfitted="true"`: `BeaconStation_HissihissShuttle`, `NewIapetus_Shuttle`,
  `Dugong_Tutorial` and, in Home & Harbor, `DAVEscalation_Turret`,
  `DSVMoralCompassShuttle`; every playable vanilla sub is `false`.
- The server also reads the **session's** sub info flag (not the loaded copy) at round
  start, before the placer runs, to decide whether to deliver extra cargo (§1.1).

Abyssal: the save writer must write the flag the placer set (round-trip rule
`AGENTS.md` §5.1); a save made by Abyssal after the first campaign round must carry
`initialsuppliesspawned="true"` on the current sub, or the original refills it.

## 4. Round-start run

Inputs: an optional start item set identifier (campaign setting; absent outside
campaigns).

1. If networked and not the server: return.
2. *Start items already given* = the session's owned-submarine list has **more than one**
   entry. (The session adds its starting sub to the list in every mode, so outside
   campaigns it has exactly one.) If true, skip to step 4: in a campaign where the player
   owns two or more subs, no player sub is filled, not even a never-filled one.
3. For each slot of `MainSubs` in order (index 0, then 1; empty slots skipped): skip the sub
   if its flag is set, it is manually outfitted, or its type is not `Player`. Otherwise:
   1. start items into this sub (§5);
   2. *group* = the sub's connected subs (itself plus everything docked to it, recursively,
      as refreshed at docking) whose team equals the sub's team — this excludes the
      outpost the sub is docked to (outposts have the NPC team) and includes drones and
      shuttles docked at start;
   3. placement pass over the group (§7);
   4. set the flag on every sub of the group;
   5. refresh the sub's low-fuel flag (hook; `campaign-setup.md` low-fuel warning).
4. For each loaded submarine in load order: skip types `Player`, `Outpost`,
   `OutpostModule`, and subs whose flag is set; otherwise placement pass over that one sub,
   then set its flag. This covers `Wreck`, `BeaconStation`, `AIControlled` (pirates,
   loaded by missions) and `Ruin`. Respawn shuttles and docked player drones are type
   `Player` and are skipped here.
5. If a level is loaded, it has a start outpost, and the level type is `Outpost`: if the
   start outpost's flag is not set, reseed the synced stream with
   `StringToInt(outpost submarine name)` (`random.md` §4.1, §6.1), placement pass over the
   outpost, set its flag. The **name** of a generated outpost is the start location's
   display name **in the active game language** (generated outposts are created unnamed —
   the localized `unspecifiedsubfilename`, English "Unnamed" — and renamed to the
   location's display name when placed in the level; without a start location they keep
   the unnamed text). Location display names come from the text files (except legacy
   saves that store a raw `name`), so the same campaign seeds outpost supplies differently
   in different languages. End outposts and outposts of non-outpost levels get nothing.

Steps 3–4 draw from the synced stream in whatever state it is at that point (round seed,
level generation, NPC spawning…). Only step 5 starts from a defined seed.

## 5. Start item sets (pass 1)

### 5.1 Data

File type `StartItems` (vanilla: `Content/Items/StartItems.xml`), loaded like every
generic prefab file (`content-packages.md` §5.2). Element names compare
case-insensitively; starting from the root element:

- `StartItems` (plural): each child is handled by these same rules (so plural elements
  may nest);
- `ItemSet` (singular): one set — the root itself may be a single `ItemSet`;
- `Override`: each child is handled by these rules as an override;
- `Clear`: marks the file as an override file for start item sets (§5.2 there);
- any other name: content error ("invalid element"), which fails the package
  (`content-packages.md` §6.3).

A set has `identifier` (the set id) and `order` (int, default 0: carousel order). **Every**
child of a set is an entry, whatever its name (vanilla uses `Item`): `identifier` (item
prefab), `amount` (int, default 1), `multiplayeronly` (bool, default false). Sets are
prefabs with numeric ids (override and load-order rules of `content-packages.md`).

Vanilla: three sets, `hard` (order 0), `normal` (order 1), `easy` (order 2). `normal` has
27 entries (61 items; 60 in single player, one entry being a multiplayer-only book); it
contains basic tools, 6 fuel rods, medicines, a plasma cutter, harpoon gun, stun baton,
diving knife, revolver, handheld sonar and flashlight. `hard` is smaller, `easy` larger.
The file's own comments say diving masks, suits, tanks, turret ammunition and revolver
rounds are left to preferred containers (§6) on purpose.

### 5.2 Algorithm

1. Set = the requested set if it exists, else (warning) the default set (`normal` unless
   changed by the console command), else (error) nothing happens.
2. Spawn point: a random waypoint of spawn type `Cargo` belonging to this sub, picked on the
   **unsynced** stream. If none (or it has no hull), a random hull of the sub that is not a
   wet room, unsynced; if none, warning and nothing happens. Abyssal may use any local
   RNG here.
3. For each entry in file order: unknown prefab → warning, next. Multiplayer-only entry in
   a single-player game mode (§1.2) → next. Otherwise create `amount` items of the prefab
   at the spawn point's position, in the sub, without running their "item loaded" hooks;
   set the team of every Wi-Fi component to the sub's team. (Each creation of an item with
   a wearable component draws its variant from the synced stream, `game-loop.md` §8.2.)
4. Then for each created item in creation order:
   1. server: queue an entity spawn event;
   2. run every component's "item loaded" hook (containers spawn their `spawnwithid`
      contents: queued through the round's entity spawner, which exists at this point —
      IC §9);
   3. **container** = the first item in the global item list order (creation order) that
      is: not removed, interactable, not hidden, in **this** sub, not the item itself,
      condition > 0, has an own inventory and is not inside another inventory (its root
      owner is itself), has an item container component, whose inventory can take the item
      in some slot (INV §4, real item), whose container "should contain" the item
      (`ShouldBeContained`: some slot accepts it, and if the container has containable
      restrictions the item matches one by identifier or tag), and for which the item's
      preferences say **primary**: some `<PreferredContainer>` of the item whose
      min/max-condition range contains the item's condition percentage lists the
      container's identifier or one of its tags in `primary`. Items without any
      `<PreferredContainer>` never match. `autofill` is **not** checked here;
   4. if there is none: cargo container (§5.3);
   5. put the item into the container's (first) inventory automatically (IC §5.2, user
      none, with a network event on the server). If there is no container or the put
      fails, the item stays loose at the spawn point.

No synced draws happen in pass 1 except wearable variant draws of created items and
crates.

### 5.3 Cargo crates

Per item prefab, attribute `cargocontaineridentifier` (default `metalcrate`). The legacy
attribute `cargocontainername` is not converted: it is a content error and otherwise
ignored (`map-entity-prefabs.md` §6). Empty →
no crate: the item stays loose. Otherwise, using a list of crates created in this pass:

1. Reuse the first crate in the list whose inventory can probably take the prefab (INV
   §3.5, no condition) and whose identifier, or prefab tag, equals the cargo container id.
2. Else find a prefab whose identifier equals the id or whose tags contain it (first in
   prefab collection order); none → warning, no crate.
3. Create it: if the spawn point is a hull, at the cargo position of that hull (random X
   between left + 20 and right − 20 if the hull is wider than 40, else its centre;
   unsynced; Y on the floor, raised to the floor structure found by a ray test, plus half
   the crate prefab's height), else at the waypoint's position. The crate runs its "item
   loaded" hooks immediately.
4. If the crate has no item container, or the container cannot contain the prefab at all:
   remove the crate (for the latter), no crate.
5. Add it to the list. If the spawn point is a hull, put the crate into the first item in
   that hull tagged `cargocontainer`, not tagged `disallowcargo`, interactable, not hidden,
   whose container accepts it. Server: spawn event for the crate.

With vanilla data and a cargo waypoint, the spawn point is a waypoint, so crates stand at
the waypoint and are not shelved.

## 6. Preferred-container data

### 6.1 Parsing

Child elements of an item prefab named `PreferredContainer` (any case). Attributes (names
case-insensitive, `xml-reading.md`):

| Attribute | Type | Default | Used by the placer |
|---|---|---|---|
| `primary` | identifier list | empty | yes |
| `secondary` | identifier list | empty | yes |
| `spawnprobability` | float | 0 (see rules) | yes |
| `minamount` | int | 0 | yes |
| `maxamount` | int | 0; stored as max(minamount, value) | yes |
| `amount` | int | 0; overrides min/max when non-zero | yes |
| `campaignonly` | bool | false | yes |
| `notcampaign` | bool | false | yes |
| `notpvp` | bool | false | yes |
| `minleveldifficulty` | float | −∞ (float min) | yes |
| `maxleveldifficulty` | float | +∞ (float max) | yes |
| `mincondition` | float | 0 | **no** (§5.2 start items, AI, transfers) |
| `maxcondition` | float | 100 | **no** (same) |
| `transferonlyonepercontainer` | bool | false | **no** (campaign item transfer on sub switch) |
| `allowtransfershere` | bool | true | **no** (same) |

Rules after reading:

- `spawnprobability` absent and (`maxamount` > 0 or `amount` > 0) → probability 1. Here
  and in §6.2, `maxamount` is the **stored** value, max(`minamount`, attribute): an
  element with only `minamount="2"` gets maximum 2 and probability 1. "Present" in the
  next rule means the attribute exists, whatever its value.
- `spawnprobability` present and none of `minamount`, `maxamount`, `amount` present →
  min = max = amount = 1.
- An element with neither `primary` nor `secondary` entries is dropped; for a non-variant
  prefab this is a content error (reported), for a variant it is the way to clear inherited
  elements (vanilla uses `<clearall><PreferredContainer/></clearall>`, `content-packages.md`
  §5.3).
- Attribute names not in the table are ignored. Vanilla Home & Harbor data uses
  `mindifficulty` on five blueprints: it is **not** a recognized attribute, so those
  elements have no difficulty limit (Abyssal must ignore it too, or results differ).

The order of elements is kept (it matters: §7.4 handles them in order).

### 6.2 Element filters (per round)

An element is skipped (no draws) when any holds:

- `campaignonly` and the game mode is not a campaign;
- `notcampaign` and the game mode is a campaign (single- or multiplayer);
- `notpvp` and the game mode is PvP;
- level difficulty < `minleveldifficulty` or > `maxleveldifficulty`, where level
  difficulty is the loaded level's difficulty (0–100), or **0** without a level (test
  mode);
- probability ≤ 0, or (`maxamount` ≤ 0 and `amount` ≤ 0).

### 6.3 Matching a container

A container (an item container component) matches an identifier list when the list
contains the container **item's** prefab identifier or any of the item's **current** tags
(instance tags: a `.sub` may override the prefab's tags; vanilla subs do, e.g. one
`steelcabinet` is `armcab,secarmcab`, another `storagecab,mineralcab`).

**Worked quirk (vanilla data, confirmed from the reference 2026-12-21):** the hidden variant
`coilgunharpoonbox_strong` (meant for NPC subs) clears its base's elements and declares
`primary="coilgunammoloader" amount="2"` and `primary="ammoboxcontainer" amount="2"` with no
probability → probability 1 (§6.1). The placer does not skip hidden (`hideinmenus`) prefabs or
variants, so a campaign start puts two of them into each player sub's coilgun loaders/ammo
shelves that have room (Dugong: shelf 149 gets two). Reproduce; UNVERIFIED in the running game
(start a campaign with the Dugong and open its ammo shelf).

## 7. Placement pass

Inputs: a set of submarines (*subs*), optionally one *regenerated container*, a *skip
probability* (default 0). Not allowed on clients (error, nothing).

### 7.1 Container pool

- With a regenerated container: the pool is just that container (no shuffle).
- Otherwise: walk the global item list in order; take every item whose submarine is in
  *subs*, whose root inventory owner is **not** a character, and that is interactable;
  append all of its item container components (in component order). Hidden items, items
  that only the player team cannot interact with, broken containers and containers inside
  other containers are **not** excluded. Then shuffle the pool on the synced stream
  (`random.md` §3.4: count − 1 draws).
- The pool changes during the pass: a container found full is removed (§7.5), and every
  item created appends its own container components at the end (not shuffled).

### 7.2 Prefab lists

Walk all item prefabs ordered by their numeric id (`xml-reading.md` §4.8, ascending).
Skip prefabs without any preferred-container element. A prefab goes to the
**container-first** list if its (variant-resolved) XML has a direct child element named
`ItemContainer` (any case) **and** some item prefab has a preferred-container element whose
`primary` list contains this prefab's identifier or one of its **prefab** tags (only
`primary`, any element, regardless of spawn data or filters). Every other prefab with
elements goes to the **single** list. Both lists keep the id order.

Vanilla: 554 prefabs have elements (673 with Home & Harbor); 36 are container-first (41):
diving masks and suits, tools and weapons that hold batteries, fuel tanks, oxygen tanks,
ammunition (`weldingtool`, `flashlight`, `revolver`, `harpoongun`, `plasmacutter`…), the
seed bag, the captain's pipe, the artifact transport case.

### 7.3 Order of work

1. Shuffle the container-first list (synced); handle each prefab (§7.4).
2. Then shuffle the single list (synced); handle each prefab.

So containers that other items want (masks, guns) exist before the items that fill them
(tanks, ammunition) are placed, and their containers are in the pool.

### 7.4 One prefab

1. Draw `Range(0, 1)` (synced, **always**, even when the skip probability is 0). If the
   draw < skip probability, the prefab is skipped entirely.
2. For each of the prefab's elements in order, unless filtered (§6.2):
   1. *valid containers* = pool containers, in current pool order, de-duplicated, with
      `autofill` true (IC §2.1; per container component, default true, editable per
      instance) that match the element's `primary` list;
   2. if there are none: the same with the `secondary` list instead. So `secondary` is a
      fallback used only when the pool has **no** autofill container matching `primary`
      (not when they are full); an element that has only `secondary` always uses it;
   3. for each valid container in that order: §7.5.

### 7.5 One container

1. Draw `Value()` (synced). If it is **greater than** the probability, nothing (a draw of
   exactly the probability passes; probability 1 always passes).
2. If the container's submarine has a wreck AI (Thalamus wrecks) and the prefab has the
   tag `explodesinwater`: nothing (after the probability draw, before the amount draw).
3. Count = `amount` if non-zero, else `Range(minamount, maxamount + 1)` on the synced
   stream (integer form: `Next(max + 1 − min) + min`, `random.md` §3.3).
4. Repeat count times:
   1. if the container's inventory is full **taking stacks into account** (INV §2.4: every
      slot non-empty and at its effective stack limit): remove the container from the
      pool (it is never offered again in this pass, to any prefab) and stop;
   2. quality: if the container's inventory already holds an item of this prefab
      (first in slot order), use that item's quality (no draw); else §7.6 (may draw);
   3. if no slot can probably take the prefab with that quality (INV §3.5 with quality,
      no condition, including the container's slot restrictions): stop (container stays in
      the pool);
   4. create the item at the container item's position, in the container's submarine,
      without its "item loaded" hooks (wearable variant draw happens here); copy from the
      container item: *spawned in a non-player outpost or submarine*, *allow stealing* =
      container's flag or the container prefab's `allowstealingcontaineditems`, the
      original module index; set *original container index* = the position of the
      container item among the items of the same submarine with the same original module
      index (global item list order; −1 if absent); set the quality (ignored if the
      item has no quality component); set every Wi-Fi component's team to the
      container's submarine team;
   5. put it into the container (IC §5.2 automatic put, user none, **no** network event;
      insertion effects run, IC §6.1). If the put fails the item stays loose at the
      container's position but is still part of the result;
   6. append the new item's container components to the pool.

Items that do not fit are simply not created: a full container ends the loop for that
container, the remaining count is dropped, and the prefab is **not** offered to other
containers for the shortfall. Spawned items have full condition (prefab `health`):
`mincondition`/`maxcondition` play no part.

### 7.6 Quality of a spawned item

0 without a draw when the container's submarine has no info, no level is loaded, or the
submarine is of type `Player`. Otherwise one weighted selection on the synced stream
(`random.md` §3.5) over qualities 0, 1, 2, 3 with weights:

| quality | weight |
|---|---|
| 0 | 1 |
| 1 | d |
| 2 | max(d − 0.15, 0) |
| 3 | max(d − 0.35, 0) |

d = clamp(level difficulty / 100, 0, biome's actual max difficulty / 100), and d = 0 in an
outpost level whose start location's outpost team is the friendly NPC team (still one
draw: weights 1, 0, 0, 0). Weights are the linear interpolations 0→1 of those terms
(`Lerp(0, 1, x)` = x).

The draw happens **before** the fit check of step 4.3, so a container that then refuses
the item still consumes it.

### 7.7 Finishing

1. Debug log (if enabled): each distinct item name × count.
2. **Taken items** (outposts): if a level is loaded, it is an outpost level and the start
   location has a taken-items list, then for each taken-item record in list order: find the
   first spawned item (creation order) that matches it (below); if found, remove it and
   every spawned item whose parent inventory's owner is that item (direct contents only),
   and drop them from the result. Removal happens after all draws, so it does not shift
   the stream. Match (the record against a **spawned** item): if the spawned item's own
   *original container index* — set at creation in §7.5 step 4.4 to the position of its
   container item — is not 0, the record's container index, module index and identifier
   must equal the spawned item's; if it is 0 (the container is the first item of its
   module in item-list order), the record's original entity id must equal the spawned
   item's entity id, plus module index and identifier. The comparison is with 0 (the null
   entity id), not with −1: items not created by the placer have index −1 (the default),
   which takes the container-index path. In §7.5 the container item is always found, so
   spawned items have index ≥ 0. Applies to every pass during an outpost level, not
   only step 5 (e.g. §9.1 in an outpost).
3. For each remaining spawned item in creation order: server: queue an entity spawn event;
   run every component's "item loaded" hook (`spawnwithid` contents are queued on the
   round's spawner, IC §9).
4. Return the spawned items.

Records are added when a round in an outpost ends: every item that has an original module
index ≥ 0 (outpost items) and is not a salvage mission item and that the players took,
unless an equal record exists; also the stealing reputation rule (hook). Save format: the
location attribute `takenitems` = comma-separated `identifier;originalid;containerindex;
moduleindex` (hook for the campaign map save spec). Because the same outpost is regenerated
from the same seed and step 5 reseeds from its name, the same items appear in the same
containers on each visit, and taken ones are removed again.

## 8. Random numbers

### 8.1 Draw sequence of one placement pass (synced stream)

1. Pool shuffle: pool size − 1 draws (none with a regenerated container).
2. Container-first list shuffle: its size − 1 draws.
3. For each container-first prefab: 1 skip draw; then per unfiltered element and valid
   container: 1 probability draw, [1 amount draw if `amount` is 0], then per created
   item: [1 quality draw (§7.6)], [1 draw per wearable component of the created item].
   An explosive prefab in a wreck-AI sub consumes the probability draw only (§7.5 step 2).
4. Single list shuffle: its size − 1 draws.
5. Same as 3 for each single prefab.

Nothing else in the pass draws from the synced stream. The start item pass (§5) draws
only wearable variants (and unsynced positions). The skip draw makes the number of draws
depend on the **number of prefabs with preferred-container elements** — enabling a mod
that adds or removes such prefabs shifts every later draw.

### 8.2 Seeds

- Player subs, wrecks, beacons, pirates, ruins: no reseed; the stream continues from the
  round's state (`game-loop.md` §8.1). Single player and server only, so nobody compares
  it; but in single player the stream state afterwards feeds later synced draws of the
  round.
- Start outpost: `StringToInt(name)` (§4 step 5), replacing the stream (`random.md` §3.1);
  the stream then continues from there for the rest of the round start.
- §9.1 (respawn, talent): current state, no reseed.

## 9. Other entry points

### 9.1 Regenerating one container's loot

The placement pass of §7 with *subs* = the container's submarine, the pool = that one
container, and a skip probability. Items created into it whose own containers are
preferred (a diving mask in a respawn container) are appended to the pool and filled
(its tank). Users:

- Respawn shuttle (server, every respawn with a shuttle): for each container of the
  team's shuttle tagged `respawncontainer` (at shuttle load the game also adds the tag
  `respawncontainer_<mission type>` for each mission), skip probability 0. Vanilla data
  targets these with `notcampaign` elements (diving masks 2, oxygen tanks 8…). The
  returned items are tracked as respawn items (respawn spec hook).
- Talent `scavenger`: skip probability 0.7, so on average 30 % of the prefabs are
  considered; the container keeps its normal rules (autofill, filters, full checks).

### 9.2 Spawning into suitable containers (disembark perks)

`SpawnInSuitableContainers(prefab, amount, submarine, priority tag, fallback tag, spawn in
crates, show cargo icon)`; no synced draws of its own.

1. Candidate containers: items of the submarine **and its connected subs**, in that
   enumeration order, skipping fabricators, deconstructors, planters, non-interactable,
   non-player-team-interactable, hidden, removed or queued for removal, inside a
   character, and items whose prefab has `allowstealingcontaineditems`. The item's
   (first) container must be able to contain the prefab (IC §4). Then by first match:
   identifier/tag equals the priority tag → *priority*; the prefab's `primary` of any
   element matches → *primary*; `secondary` → *secondary*; identifier/tag equals the
   fallback tag → *fallback*. `autofill`, probabilities and filters are ignored.
2. Primary and secondary lists are sorted (stable) by the index of the first element whose
   list matches the container (e.g. loaders before shelves).
3. No candidates at all: if crates are allowed, deliver `amount` as cargo
   (`DeliverItemsToSub`, cargo spec hook); else nothing.
4. Allocation: walk priority, then primary, secondary, fallback; for each container
   `n = min(how many can be put (INV §3.5, sum over slots), remaining)`, add to its
   allocation, stop when nothing remains. Then create the allocated items one by one (with
   their hooks, the cargo "item spawned" notification, server spawn events), and deliver any
   remainder as cargo if crates are allowed.

The disembark-perk spec owns the callers; this section only fixes the helper.

## 10. Network and save hooks

- Clients: never run the placer. They receive each created item (and crate) as an entity
  spawn event; the item's container and slot travel in the spawn data (IC §10.4). Order
  of events: creation order within each pass. Entity ids: each created item takes the
  first free id upward from its submarine's id offset at creation (`submarine-format.md`
  §4.4); removed taken items free their ids.
- An Abyssal server serving original clients must send these items like any server spawn;
  the client's own placer does nothing, so the wire format is unaffected.
- Saves: §3 flags; `takenitems` (§7.7); the placed items are ordinary items in the saved
  sub. Unknown attributes are preserved by the save writer as usual.

## 11. Install survey

Vanilla 1.15.40.0, counted with a throwaway script on the **active, merged** prefabs:
overrides applied (Home & Harbor overrides 21 vanilla items) and variants merged as in
`content-packages.md` §5.3 (children matched by position, an empty matching element
deletes, `<clearall>` removes). An earlier count (551 / 684) let a variant inherit only
when it had no elements of its own and ignored overrides; it was wrong both ways: e.g.
`divingknife_murdermystery` writes four `<PreferredContainer spawnprobability="0"/>`
that **merge** into the base's four elements (keeping their lists), while
`scooter_tier2and3` / `scooter_tier4` and `dirtybomb_showofstrength` clear theirs.

- Item prefabs (identifiers) in the vanilla package: 1 313 (1 629 with Home & Harbor);
  with at least one element that has a `primary` or `secondary` list: **554** (**673**
  with Home & Harbor); container-first (§7.2): 36 (41).
- Elements that actually spawn (probability > 0 and an amount): 677 on 349 prefabs
  (776 on 414 with Home & Harbor). Vanilla: 103 `notcampaign`, 1 `campaignonly`
  (`divingsuit`, max difficulty 35); over all vanilla elements 71 use `notpvp`,
  6 `minleveldifficulty`, 4 `maxleveldifficulty` (with Home & Harbor: 74, 21, 4, plus 5
  with the unrecognised `mindifficulty`).
- Probabilities (vanilla spawning elements): 1.0 ×103, 0.5 ×53, 0.3 ×22, 0.25 ×12,
  0.2 ×77, 0.1 ×117, 0.05 ×159, 0.03 ×9, 0.02 ×48, 0.01 ×38, a few others (0.005–0.8).
  Low probabilities are wreck, pirate, abandoned-outpost and ruin loot; 1.0 is mostly
  player-sub and outpost equipment.
- Amounts (vanilla spawning elements): `amount` 1 alone 391, probability-only (→ 1)
  98, ranges 1–2 (87), 1–3 (34); fixed 2, 3, 6 or 8 a few times each.
- Most targeted primaries: `outpostcrewcabinet`, `secarmcab`, `outpostmedcab`, `crewcab`,
  `wreckcrewcab`, ruin storages, `wreckstoragecab`, pirate/abandoned cabinets.
- Player-sub tags (`armcab`, `secarmcab`, `supplycab`, `divingcab`, `medcab`, `engcab`,
  `reactorcab`, `toxcab`, `divingsuitcontainer`, `oxygentankcontainer`,
  `extinguisherholder`, coilgun/railgun loaders and racks…) are targeted by 112 vanilla
  spawning elements, **96 of them `notcampaign`**: outside the campaign a sub gets weapons,
  explosives, wires, spare tools; in the campaign only about 16 element kinds fill a
  player sub (diving gear, oxygen, turret ammunition, one health scanner, one pair of
  electrician's goggles, extinguishers, revolver rounds, and the contents of start items).

## 12. Worked examples

### 12.1 Humpback, single-player campaign start, "Normal" supplies

Vanilla content only (with Home & Harbor the matching campaign elements are identical,
checked on the merged prefabs; only the number of prefabs, and so the shuffles, differ). First round, outpost level, difficulty
≤ 35. Humpback (`initialsuppliesspawned="false"`, not manually outfitted, no docked subs)
has 67 item container components; relevant ones by entity id and instance tags:

| id | item | tags (relevant) | autofill | state |
|---|---|---|---|---|
| 417 | `steelcabinet` | `armcab,secarmcab` | yes | empty |
| 418, 555, 1028, 1029 | `suppliescabinet` | `supplycab` | yes | empty, 6 slots |
| 556 | `opdeco_medcompartment3` | `supplycab` | yes | empty, 6 slots |
| 419 | `mediumwindowedsteelcabinet` | `divingcab` | yes | empty |
| 422 | `toxcabinet` | `toxcab` | yes | empty |
| 423 | `medcabinet` | `medcab,medfabcab` | yes | empty |
| 424–429 | `oxygentankshelf2` | `oxygentankcontainer` | yes | empty, 3 slots × 1 |
| 430–435 | `divingsuitlocker` | `divingsuitcontainer` | yes | empty, 1 slot |
| 436, 438 | `extinguisherbracket` | `extinguisherholder` | yes | 1 slot, holds an extinguisher |
| 440 | `mediumsteelcabinet` | `reactorcab` | yes | empty |
| 441 | `mediumsteelcabinet` | `storagecab` | **no** | holds 2 items |
| 442 | `mediumsteelcabinet` | `engcab` | yes | empty |
| 443 | `railgunshellrack` | `railgunammocontainer` | yes | 6 shells (full) |
| 450, 452 / 451 | `coilgunammoshelf` | `ammoboxcontainer` | **no** / yes | empty, 3 slots |
| 482 | `railgunloadersmall` | `railgunammoloader` | yes | 6 shells (full) |
| 492, 494 | `coilgunloader` | `coilgunammoloader` | yes | 1 box each (full) |

**Pass 1** (`normal`, single player: the multiplayer-only book is skipped; 60 items).
Each goes to the first primary container in item-list order: welding tools ×2, welding
fuel tank, wrench, crowbar, screwdriver → 442 (`engcab`); fuel rods ×6 → 440
(`reactorcab`); bandages, morphine, saline ×8 each, calyxanide, antipsychosis, antinarc,
antirad, antiparalysis, stabilozine ×5, ethanol ×2, opium ×2, antibiotics ×2 → 423
(`medcab`/`medfabcab`); sulphuric acid → 422; plasma cutter, handheld sonar, flashlight →
419 (`divingcab`); harpoon gun, stun baton, diving knife, revolver → 417. No crate is
needed.

**Pass 2** (campaign filters). Counts do not depend on the seed except the ammo shelf:

| prefab | where | count |
|---|---|---|
| `divingmask` | 419 ×2 (`divingcab`, amount 2), 418/555/556/1028/1029 ×1 (`supplycab`) | 7 |
| `divingsuit` | 430–435 (amount 1, `campaignonly`, max difficulty 35) | 6 |
| `oxygentank` | 424–429 ×3 (amount 3) = 18; 1 in each new mask (7), suit (6, tag `deepdiving`) and the start plasma cutter (element "`divingmask,plasmacutter,deepdiving`", probability 1 → amount 1) | 32 |
| `batterycell` | 1 in the start flashlight, handheld sonar, stun baton | 3 |
| `weldingfueltank` | 1 in each start welding tool | 2 |
| `revolverround` | 6 in the start revolver; 6 in 417 (`armcab`, `notpvp`) | 12 |
| `spear` | 6 in the start harpoon gun | 6 |
| `healthscanner` | 423 | 1 |
| `electriciansgoggles` | 442 | 1 |
| `coilgunammobox`, `coilgunharpoonbox_strong` | 451 only (loaders full → removed from the pool; 450/452 not autofill): amount 2 each, 3 slots; the one handled first gets 2, the other 1 | 3 |
| `extinguisher`, `railgunshell` | holders/racks already full → removed, nothing | 0 |

73 items in pass 2. The ammo shelf split depends on which of the two single prefabs comes
first after the single-list shuffle — i.e. on the stream state, which in a campaign start
depends on everything drawn before. The `notcampaign` oxygen tanks in the diving cabinet
(3–5), batteries (3), the spare fuel tanks in `engcab` (4–6), wires, weapons etc. do
**not** appear.

### 12.2 Humpback outside the campaign (sandbox, mission, sub editor test)

Same pass 1 (default set `normal`, minus the multiplayer-only book in single-player
modes), plus the `notcampaign` elements: 83 elements (vanilla, merged) match at least one
container, counting the containers of start items and of spawned masks and suits. Examples of expectations (probability × mean amount per container):
`weldingfueltank` 4–6 in 442 (5.0), `oxygentank` 3–5 in 419 (4.0) and 0.5 × 1 in each
supply cabinet (2.5), `batterycell` ×3 in 419, `flare` 2–5 (3.5), `glowstick` 3–5 (4.0),
`underwaterscooter` ×2 in 419 (the PvP scooter variants clear their elements), all six
wire colours ×1 in 442, in 417 `shotgunshell` 6–12 (9.0),
`riflebullet` 6–12, `spear` 3–6, grenades 0.75 × 1–3 each, `uex`/`c4block` 0.5 × 1–2,
`bodyarmor` ×3, helmets. The `divingsuit` element used is the `notcampaign` one (no
difficulty limit). In test mode the level difficulty is 0, so elements with a
`minleveldifficulty` above 0 never apply. Cabinet 417 receives many prefabs and can fill up;
whatever no longer fits is dropped (§7.5), so late prefabs in the shuffled order lose out.

### 12.3 Fixture trace with a fixed seed (test vector)

Hand-written fixture (no game files): a player-type sub (quality 0, no quality draws),
non-campaign, non-PvP, no level. Prefabs by ascending numeric id: `testmask` (has an
`ItemContainer`, capacity 1; element `primary="testcab" amount="1"`), `testtank` (no
container; elements `primary="testmask" spawnprobability="1"` and `primary="testshelf"
minamount="1" maxamount="3"`), `testflares` (no container; element `primary="testcab"
spawnprobability="0.4385" amount="2"`). Numeric ids (`xml-reading.md` §4.8):
`testmask` 2 087 036 165 < `testtank` 2 867 300 096 < `testflares` 4 234 127 556 (the
name `testflare` would hash to 956 603 607 and sort first, changing draw 6). No wearable
components. Sub items in list order:
`cab1` (`testcab`, 4 slots), `shelf1` (`testshelf`, 2 slots, stack 1), `cab2`
(`testcab`, 4 slots). Lists: container-first = [`testmask`] (a tank prefers it),
single = [`testtank`, `testflares`]. Synced stream seeded with `MTRandom(123)` right before
the pass (a test harness choice; computed with a model of `random.md`):

| # | draw | value | effect |
|---|---|---|---|
| 1 | pool shuffle `Next(3)` | 1 | swap 1↔2 → [cab1, cab2, shelf1] |
| 2 | pool shuffle `Next(2)` | 0 | swap 0↔1 → [cab2, cab1, shelf1] |
| — | container-first shuffle | none | one element |
| 3 | `testmask` skip | 0.5722787 | ≥ 0, kept |
| 4 | prob @cab2 | 0.8569419 | ≤ 1 → mask1 into cab2; pool += mask1 |
| 5 | prob @cab1 | 0.4537029 | → mask2 into cab1; pool += mask2 |
| 6 | single shuffle `Next(2)` | 0 | swap 0↔1 → [`testflares`, `testtank`] |
| 7 | `testflares` skip | 0.1026295 | kept |
| 8 | prob @cab2 | 0.4383006 | ≤ 0.4385 → 2 flares into cab2 |
| 9 | prob @cab1 | 0.4389379 | > 0.4385 → nothing |
| 10 | `testtank` skip | 0.9822379 | kept |
| 11 | element 1 prob @mask1 | 0.8462129 | → tank into mask1 |
| 12 | element 1 prob @mask2 | 0.5600555 | → tank into mask2 |
| 13 | element 2 prob @shelf1 | 0.9615284 | passes |
| 14 | amount `Next(3)` + 1 | 3 | 2 tanks fit; 3rd iteration: shelf full → removed from pool |

Result: cab1 = [mask2]; cab2 = [mask1, flare ×2]; shelf1 = [tank ×2]; mask1 = [tank];
mask2 = [tank]; 14 draws consumed. Floats shown rounded; the test compares exact f32 bits.

### 12.4 Start outpost

An outpost level at a location displayed in English as "Port Smith" (hypothetical name):
the stream is reseeded with `StringToInt("Port Smith")` before the outpost's pass, so two
visits with the same outpost layout produce the same items in the same containers;
playing the same save in German uses the German display name and a different seed.
Items whose `takenitems` record matches are removed after placement (§7.7).

## 13. What Abyssal must reproduce exactly vs. may change

Exactly:

- Which subs are filled and when (§4), the flags and their save behaviour (§3), the
  start item rules (§5), the element parsing and defaults (§6), filters, matching, order,
  full-container and fit rules, quality weights (§7).
- The synced draw sequence (§8.1) and the outpost reseed (§4 step 5), **bit-exact** for
  the start outpost: saves made by the original record taken outpost items by original
  container index and module index; if Abyssal places different items, loading such a
  save removes the wrong ones. For other subs the sequence should still match (parity
  tests, later synced draws in single player), though no network peer compares it.
- The start outpost's seed string = the start location display name in the active
  language (needs `abyssal-l10n` to produce the same string as the original).

May change:

- Unsynced choices (cargo waypoint, hull, crate X position): any local RNG.
- Debug logging format; computing *original container index* more efficiently (same
  result).
- Error reporting for broken data (unknown start item, missing set): reported through
  the content error path, never a panic (`AGENTS.md` §3).

## 14. Test plan

Unit tests (hand-written fixtures, no game files):

- §6.1 parsing: probability default 1 with only an amount; amount 1 with only a
  probability; `maxamount` < `minamount` raised; `amount` overrides; element without lists
  dropped (error for non-variants, silent for variants); `mindifficulty` ignored.
- §6.2 filters: campaign/not campaign/PvP/difficulty bounds inclusive; zero probability and
  zero amounts skip without draws.
- §7.2 classification: container-first needs both a direct `ItemContainer` and a primary
  reference by identifier or prefab tag; secondary references do not count.
- §7.4 primary/secondary fallback: secondary only when no autofill primary exists, also
  when the primaries are full.
- §7.5: full container removed from the pool for later prefabs; fit failure stops without
  removal; quality reused from an existing item (no draw); quality draw before the fit
  check; explosive item in a wreck-AI sub consumes the probability draw only; spawned
  containers appended to the pool and filled.
- §7.6 quality weights at difficulties 0, 20, 50, 100 and friendly outpost (draw still
  consumed); player sub and no level → 0 without a draw.
- §7.7 taken items: match by container index vs by id; contents removed with the item;
  removal does not change draws.
- §4: owned-sub count > 1 skips player subs; manually outfitted skipped; group excludes
  the docked outpost (other team) and includes a same-team drone; flags set on the group;
  start outpost reseed; flag prevents a second fill.
- §5: container choice by item-list order, primary only, condition range, autofill
  ignored; crate reuse; empty `cargocontaineridentifier` leaves items loose;
  multiplayer-only entries skipped in single-player modes; missing set falls back.
- §12.3 trace: draws, values (f32 bits) and final contents exactly as listed.

Parity (ignored, need the install, `crates/abyssal-parity`):

- Load all item prefabs; check the counts of §11 (554 / 36 container-first; 673 / 41 with
  Home & Harbor).
- Humpback campaign start (§12.1): with any seed, the contents of every container except
  shelf 451 equal the table; shelf 451 holds 3 boxes split 2/1.
- With the original (once a dump tool exists): seed the synced stream in both, run the
  outpost pass for a fixed outpost layout, compare item identifiers per container and
  entity ids.

## 15. UNVERIFIED (needs the running game)

1. Humpback campaign start (§12.1): open every container after the first round of a new
   single-player campaign with "Normal" supplies and compare with the table (expected
   73 placed items, shelf 451 split 2/1, extinguisher brackets and railgun racks
   unchanged). `autoitemplacerdebug` before starting prints the placed list.
2. Outpost supplies per language (§4 step 5, §12.4): start a campaign save in English,
   note the contents of a few outpost cabinets, reload the same save after switching the
   game language and compare; the derived rule predicts different contents.

Everything else is answered by the reference source and the install data.

## 16. Decisions for the user

1. **`abyssal play --sub` and supplies.** The original's sub editor test mode runs the
   placer (default set `normal`, non-campaign rules, level difficulty 0, unless the sub is
   manually outfitted), so a tested sub starts full of supplies — including the
   `notcampaign` weapons and explosives. Abyssal's `play --sub` is its counterpart. Options:
   (a) run the placer by default like the original, with a `--no-supplies` flag to get an
   empty sub and a `--supplies-seed <n>` flag for reproducible screenshots/tests;
   (b) off by default, `--supplies` to enable; (c) also offer a campaign-rules variant
   (`--supplies=campaign`), which the original's test mode does not have.
   Recommendation: (a), plus (c) as an extra for checking campaign starts.
2. **Language-dependent outpost seed.** Reproducing the original means outpost supplies
   depend on the game language (§4 step 5). Keep it (save parity) — recommended — or
   seed from a language-independent string (would break taken-item matching with saves
   made by the original and differ from original servers' outposts).

**Decided (user, 2026-12-20):** 1 — (a) the placer runs by default in `play --sub` like
the original's test mode, with `--no-supplies` and `--supplies-seed <n>`, plus (c)
`--supplies=campaign` as an extra; 2 — keep the language-dependent outpost seed.

## 17. Related spec updates (to apply)

- `item-containers.md` §9.3: "synced random stream seeded from the submarine name" is only
  true for the start outpost (§4 step 5 here); replace the bullet's detail with a pointer
  to this spec.
- `campaign-setup.md` §2.1 header table: `initialsuppliesspawned` and
  `ismanuallyoutfitted` are used by the placer (this spec §3–§4), not only "not used by
  the setup UI".
- `submarine-format.md` §1.2: list both attributes with a pointer to this spec §3.
- `random.md` §6.1 row "AutoItemPlacer…": the submarine name is the start location's
  localized display name (this spec §4 step 5).
- `ai-objectives.md` / `ai-human.md`: replace "AutoItemPlacer (hook)" with a pointer to
  this spec; `ai-human.md` UNVERIFIED item 2 ("which gear the suit lockers of Humpback hold after
  autofill") is answered by §12.1/§12.2: one diving suit with one oxygen tank in each
  locker, in every mode (campaign: the `campaignonly` element while difficulty ≤ 35;
  otherwise the `notcampaign` element), no masks.

## 18. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/GameSession/AutoItemPlacer.cs`: status
  `studying`, source `reference`: "Round-start run (player subs once, wrecks/beacons/
  pirates/ruins every load, start outpost reseeded from its localized name), start item
  sets with primary-container lookup and cargo crates, placement pass (shuffled autofill
  pool, container-first/single prefab lists by numeric id, skip draw, primary then
  secondary, full/fit rules, quality, taken-items filter), loot regeneration, suitable-
  container spawner. (spec: docs/specs/initial-supplies.md)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/StartItemSet.cs`: extend notes:
  "Entries (identifier, amount, multiplayeronly) and use at round start. (spec:
  docs/specs/initial-supplies.md §5)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/ItemPrefab.cs`: add "PreferredContainer
  parsing, defaults, which attributes the placer uses, container preference checks,
  cargocontaineridentifier. (spec: docs/specs/initial-supplies.md §5.2, §5.3, §6)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Quality.cs`: "Spawned item
  quality weights. (spec: docs/specs/initial-supplies.md §7.6)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/SubmarineInfo.cs` and `Map/Submarine.cs`:
  add "initialsuppliesspawned / ismanuallyoutfitted, FindContainerFor. (spec:
  docs/specs/initial-supplies.md §3, §5.2)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/CargoManager.cs`: "Cargo
  container lookup/creation and cargo position used by start items (hook for the cargo
  spec). (spec: docs/specs/initial-supplies.md §5.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Map/Map/Location.cs`: "TakenItem matching and
  takenitems save attribute. (spec: docs/specs/initial-supplies.md §7.7)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Talents/Abilities/CustomAbilities/CharacterAbilityRegenerateLoot.cs`:
  "Opened-container loot regeneration. (spec: docs/specs/initial-supplies.md §9.1)"
- `Barotrauma/BarotraumaShared/SharedSource/DisembarkPerks/PerkBehaviors/SpawnItemPerk.cs`:
  "Uses SpawnInSuitableContainers (hook). (spec: docs/specs/initial-supplies.md §9.2)"

## 19. Implementation status (Abyssal)

Code: data `crates/abyssal-content/src/prefabs/preferred.rs` (§6.1, cargo crate,
`allowstealingcontaineditems`), item prefab numeric ids (`MapPrefabs`, `xml-reading.md`
§4.8), start item entries `crates/abyssal-content/src/crew.rs` (`StartItem`,
`find_start_item_set`); flags `Submarine::initial_supplies_spawned` /
`manually_outfitted` (`abyssal-sim/src/submarine.rs`); per-instance `autofill` and
`containablerestrictions` on `ContainerState`; inventory probes
`abyssal-sim/src/sim/inventory/probes.rs` (is full with stacks, prefab fit with quality,
how many can be put, should contain); the placer `abyssal-sim/src/sim/supplies/`
(`mod.rs` §3–§4 and the API, `placement.rs` §7, `start_items.rs` §5, `suitable.rs` §9.2).
`play --sub` runs §4 in test mode after the crew is spawned (§16.1): `--no-supplies`,
`--supplies-seed <n>` (reseeds the synced stream first), `--supplies=campaign`
(campaign filters and the campaign setting's start item set).

Since 2026-12-22 campaign saves carry `initialsuppliesspawned` (`campaign/round_end.rs`), and the
round start gets the real number of owned submarines (§4 step 2, `round/mod.rs`); before that every
save and load filled the submarine again.

Tests: `crates/abyssal-sim/tests/supplies.rs` (§12.3 trace: 14 draws, contents and
draw values exact; §7.2 classification; §7.4 secondary fallback; autofill, full-container
removal with draw counts, fit failure without removal; §7.6 quality draw and reuse, player
sub without a draw; §7.5 step 2 explosives; §7.7 taken items by container index and by
id, draws unchanged; §5 primary container in item list order with autofill ignored,
crates created and reused, empty `cargocontaineridentifier`, multiplayer-only entries,
missing set fallback; §4 flag, manually outfitted, owned subs > 1, wreck pass, docked
group by team, start outpost reseed; §9.1; §9.2), unit tests in `preferred.rs`,
`crew.rs`, `supplies/mod.rs` (filters §6.2), `placement.rs` (weights §7.6). Ignored
install tests `crates/abyssal-sim/tests/supplies_install.rs`: §12.1 Humpback campaign
start matches the table for several seeds (60 start items without a crate, 73 placed,
shelf 451 split 2/1 either way); every install sub (301) runs the test-mode placer and
keeps ticking.

Observed: the merged prefabs have 554 vanilla prefabs with elements (673 with Home &
Harbor); §11 is corrected to these numbers (the earlier 551 / 684 came from a survey
script that did not merge variants or apply overrides).

Deviations and hooks:
- §5.3: the floor under the place is found by a ray (`start_items.rs` `cargo_position`,
  2026-12-22), and crates standing on shelves are used (§7.5).
- Wi-Fi team of created items, server spawn events, the low-fuel refresh, the
  `autoitemplacerdebug` toggle (the per-pass list is logged at debug level), extra cargo
  and cargo delivery of §9.2 leftovers (returned to the caller) are hooks.
- `spawnwithid` contents of created items are queued on the runtime spawn queue
  (processed in the next tick's spawn stage).
- Guard (Abyssal): one element × container, or one start item entry, creates at most
  1024 items (warning). Vanilla amounts are ≤ 32; the guard only stops broken mods
  whose items never fit from stalling the round start (test
  `absurd_amounts_are_bounded`). Placement on Humpback takes tens of milliseconds.
- Levels, outposts, respawn shuttles and talents do not exist yet: the level facts
  (`SupplyLevel`: difficulty, biome maximum, start outpost and its localized name,
  friendly outpost, taken items), the wreck AI flag and teams are inputs; §9.1 and §9.2
  are API calls without callers.
- Without `--supplies-seed`, `play --sub` continues the synced stream from its fixed
  start seed, so supplies are the same on every run of a sub.
- §5.1 done (2026-12-21): start item files are read like generic prefab files
  (`abyssal_content::crew::read_start_item_file`): `StartItems` recurses (nested plural
  elements too), the root may be one `ItemSet`, `Override` loads its children as
  overrides, `Clear` marks the file as an override file (`merge_start_item_files` hides
  sets of packages with a lower index than the highest-index clearing package,
  `content-packages.md` §5.2), and any other element name, or a set without an
  identifier, is a content error (logged with the package name; Abyssal still loads the
  rest). Tests: `crew::tests::start_item_files_are_read_like_generic_prefab_files`,
  `clear_hides_start_item_sets_of_lower_priority_indices`.
- §5.3 done (2026-12-21): `cargocontainername` is a content error on the item prefab
  (reported with the prefab errors, also for variants) and otherwise ignored: the item
  keeps `cargocontaineridentifier` or `metalcrate`; the crate lookup matches identifier,
  then tag, never a prefab name. Test:
  `preferred::tests::legacy_cargo_container_name_is_an_error_and_ignored`.
- §12.3 fixture: the spec now names the third prefab `testflares` (as the test does),
  with its numeric id; no code change.
- Variant `<clearall>` now removes the parent's elements before the variant's own
  children are matched (`abyssal-xml` merge fix: `coilgunharpoonbox_strong` lost its
  preferred containers before).

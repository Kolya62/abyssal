# Single-player campaign saves: format, loading and saving (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the single-player
campaign save as the original writes and reads it: the `.save` container byte by byte,
the `gamesession.xml` document element by element, the submarine files stored in the
archive, when and how the original saves and loads, how it treats older and unknown
data, and the rules Abyssal follows so that saves travel **both ways**
(`AGENTS.md` §5.1, `docs/ARCHITECTURE.md` §6.2). Written in our own words; no code
copied.

Markers: "Derived" = follows from reading the code, not yet seen in a running game.
"Observed" = checked against the real save on this machine (§14). **UNVERIFIED** =
needs the running game; each has its check in §15.

Related specs (not repeated here):

- `save-list.md`: save folders (§1), the container as far as listing needs it (§2.1–
  §2.5), root attributes used by the list (§2.4), save times (§2.8), the compatibility
  tests (§2.9), backups as listed (§2.10), the Load Game panel and the load handler
  (§3.12). This spec is the writer side and the full document.
- `campaign-map.md` (being written by another session): everything inside the `map`
  element (§5.12 here only fixes the boundary).
- `campaign-setup.md` §2.2: the campaign settings fields, their defaults and parsing.
- `submarine-format.md`: the submarine file format, entity ids (§4), saving order
  (§4.7), legacy upgrades by version (§8.3).
- `upgrades.md` §7, §9, §13: stored upgrades in entities, pending upgrades, upgrade
  levels in metadata.
- `character-health.md`, `afflictions.md`, `inventory.md`, `crew-and-orders.md`,
  `character-info.md`: the meaning of what the crew records hold.
- `xml-reading.md`: how values are parsed (§2 names, §3 culture, §4 values).
- `signals.md` §15.2: the float text format ("float text").
- `content-packages.md`: package names, `requiresfreshsave`, multiplayer-synced
  content.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `S/Utils/SaveUtil.cs` (save and load entry points, temp folder, archive writer and
  reader, owned-submarine lookup, compatibility test, backups and index choice, folder
  clearing)
- `S/Utils/SafeIO.cs` (document saving, invalid-character stripping before saving)
- `S/Serialization/XMLExtensions.cs` (value converters, colour and vector text,
  invalid-character stripping)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (property
  serialization, version upgrades with `campaignsaveonly`)
- `S/GameSession/GameSession.cs` (root attributes, owned submarines, permadeaths, the
  load constructor, last save version)
- `S/GameSession/GameModes/CampaignMode.cs` (shared campaign load, stats, creatures,
  save-and-quit handling, metadata kept at campaign end, maximum money)
- `S/GameSession/GameModes/CampaignSettings.cs` (settings element)
- `C/GameSession/GameModes/SinglePlayerCampaign.cs` (campaign element save and load,
  first-round save, round-end and campaign-end saves)
- `C/GameSession/CrewManager.cs` (crew element), `S/GameSession/CrewManager.cs`
  (reading character elements, reserve bench)
- `S/GameSession/Data/CampaignMetadata.cs`, `S/GameSession/Data/Wallet.cs`,
  `S/GameSession/Data/Reputation.cs`, `S/GameSession/Data/Factions.cs`
- `S/GameSession/CargoManager.cs` (purchased items), `S/GameSession/UpgradeManager.cs`
  (pending upgrades, upgrade-level metadata keys)
- `S/Events/EventManager.cs` (queued events), `S/Events/EventLog.cs`,
  `S/Events/ScriptedEvent.cs` (event states)
- `S/Characters/CharacterInfo.cs` (character element, orders, talents, saved stats),
  `S/Characters/Jobs/Job.cs`, `S/Characters/Health/CharacterHealth.cs`,
  `S/Characters/Character.cs` (inventory save, creature save and load)
- `S/Items/Item.cs` (version used for items loaded from the session document)
- `S/Items/Components/Machines/Controller.cs` (controller save id)
- `S/Map/Submarine.cs` (submarine save, which entities are saved),
  `S/Map/SubmarineInfo.cs` (writing a submarine file, version)
- `S/Map/Map/Map.cs`, `S/Map/Map/Location.cs`, `S/Map/Levels/LevelData.cs`,
  `S/Map/Map/Radiation.cs` (only to fix the `map` boundary)
- `S/Plugins/Services/HookDelegates.cs` (plugin save and load hooks)
- `S/Networking/ServerSettings.cs` (respawn mode names), `S/Characters/Character.cs`
  (team names)
- `C/GameMain.cs` (quit with save), `C/GUI/GUI.cs` (pause menu save rules),
  `S/DebugConsole.cs` (other save callers), `S/Events/Missions/MissionPrefab.cs`
  (missions that forbid saving)
- `Barotrauma/BarotraumaClient/LinuxClient.csproj` (and the other client `.csproj`):
  invariant globalization
- Install: `Barotrauma.runtimeconfig.json` (.NET 8 runtime, invariant globalization),
  `Content/Items/**/*.xml` (`<Upgrade … campaignsaveonly>` usage)
- Real data (read only, inflated in a scratch folder, nothing copied): the
  single-player save and its backup in the Linux save folder (§14)

## 1. Terms

- **Save**: one `.save` file. **Session document**: the `gamesession.xml` entry.
  **Campaign element**: the `SinglePlayerCampaign` child of the session root.
- **Current submarine**: the submarine the crew uses; **owned submarines**: every
  submarine the campaign owns (the current one included).
- **Save folder**: the configured single-player save folder (`save-list.md` §1.1,
  point 2). **Temp folder**: `<save folder>/temp`.
- **Target version**: `1.15.40.0`, the version Abyssal reproduces.
- **On-load save**: a save made while a campaign is being started for the first time
  (§8.1, trigger 1); it skips the backup and does not advance the last save version.

## 2. Files and folders

### 2.1 Where saves live

Single-player saves are `<save folder>/<name>.save`; the folders scanned and their
order are in `save-list.md` §1.1:

| OS | Default folder |
|---|---|
| Windows | `%LOCALAPPDATA%\Daedalic Entertainment GmbH\Barotrauma` |
| Linux | `$XDG_DATA_HOME/Daedalic Entertainment GmbH/Barotrauma` (normally `~/.local/share/…`, observed) |
| macOS | `~/Library/Application Support/Daedalic Entertainment GmbH/Barotrauma` (UNVERIFIED) |

The `savepath` config value replaces the default as the folder where new saves and
the temp folder go. A save is written back to the path it was loaded from (also
when that is a legacy `Data/Saves` folder inside the game folder; Abyssal: §12.9).

### 2.2 Multiplayer saves (details: `net-campaign.md` §15)

Multiplayer campaign saves live in the `Multiplayer` sub-folder of each save folder,
have `ismultiplayer="true"`, a `MultiPlayerCampaign` element instead of
`SinglePlayerCampaign`, and a companion `<name>_CharacterData.xml` next to the
`.save`. Their backups also back up the companion file as
`.<name>_CharacterData.xml.bk<N>`. The server uses `<save folder>/temp_server` as its
temp folder. The single-player client refuses to load a session whose campaign
element is multiplayer only by never listing it (`save-list.md` §1.2).

### 2.3 New save names

A new campaign's save path: invalid file-name characters are removed from the name
the player typed; the default name `Save_Default` becomes the text `SaveFile.DefaultName`
(`Save` if that text is empty); the folder is created if missing; if `<name>.save`
exists, the first free `<name> <i>.save` with *i* = 0, 1, 2, … is used.
(`campaign-setup.md` §2.4 covers the panel side.)

### 2.4 Temp folder

`<save folder>/temp` stages the archive's files during save and load. It is cleared
(files deleted, sub-folders removed) and deleted when the game exits normally
(`save-list.md` §1.3). Its use while saving is in §8.3, while loading in §7.

## 3. The `.save` container

### 3.1 Compression

The whole file is one gzip member (RFC 1952) holding one deflate stream:

- Header: `1F 8B 08 00 00 00 00 00 00 03` observed (method 8 = deflate, no flags,
  modification time 0, extra flags 0, OS byte 3). The OS byte written by the Windows
  build is UNVERIFIED; readers ignore it. Extra flags 0 is what zlib writes at its
  default level (6), which is what the runtime's "optimal" level maps to (derived).
- Trailer: CRC-32 and the uncompressed size modulo 2³², little-endian, as in RFC 1952.
- The original's reader accepts any valid gzip/deflate stream regardless of level or
  block layout; byte equality of the compressed data is never required. Only the
  decompressed bytes matter.
- Reading limit: 512 MiB decompressed (`save-list.md` §2.1).

### 3.2 Entry records (decompressed bytes)

The decompressed data is a plain sequence of records, without header, count, index or
padding. Each record:

| Offset | Size | Content |
|---|---|---|
| 0 | 4 | name length *n*: number of UTF-16 code units of the name, 32-bit little-endian. The writer stores *n* in the first byte and three zero bytes; it refuses *n* > 255 with an error (the save fails, §8.5) |
| 4 | 2·*n* | the name, UTF-16 little-endian, no BOM, no terminator |
| 4+2·*n* | 4 | content length *m*, signed 32-bit little-endian |
| 8+2·*n* | *m* | the file's bytes, unchanged |

- Names are paths relative to the temp folder with `/` as separator (the writer turns
  the platform separator into `/`; the reader also accepts `\`). Vanilla saves only
  hold flat file names.
- Reader checks and errors are in `save-list.md` §2.2 (name length 0…255, content
  length within the remaining bytes, end of data inside a length field, `:` in a name,
  names escaping the target folder). Duplicate names: the last one wins on full
  extraction.

Worked example (hand-made): an entry named `gamesession.xml` (15 code units) with 42
content bytes starts `0F 00 00 00`, then `67 00 61 00 6D 00 65 00 …` (30 bytes of
UTF-16LE), then `2A 00 00 00`, then the 42 bytes.

### 3.3 Entries of a single-player save

| Entry name | Content | Present |
|---|---|---|
| `gamesession.xml` | the session document (§4.1, §5) | always |
| `<sub name>.sub` | a gzip-compressed submarine file (§6), one per owned submarine, the current one included | one per distinct name |

- `<sub name>` is the submarine's name as stored in the session (`submarine` root
  attribute, `ownedsubmarines/sub/@name`), not a display name. Names are compared
  exactly by the loader (it builds a file path, so on Linux the case must match).
- Entry order = the order in which the temp folder lists its files (all files,
  recursively). Observed with one submarine: the `.sub` first, then `gamesession.xml`.
  With several submarines the order is file-system dependent (UNVERIFIED, §15).
  Nothing reads the order.
- No other entries are written by the single-player original, with one derived
  exception: the temp-folder clearing (§8.3 step 2) spares any file named like the
  current submarine's source file; if that name differs from `<sub name>.sub`, the
  spared file is archived too. Any other entry found
  when loading is extracted into the temp folder and then ignored; the original's next
  save drops it (§8.3 clears the folder first).

### 3.4 How the original writes the archive

See §8.3 for the full save sequence. Archive step: every file in the temp folder
(recursive listing) becomes one record, name = path relative to the temp folder,
content = the file's bytes as on disk; the output file is created (truncating any
existing file) and written through one gzip stream at the default ("optimal") level.
The write is not atomic: a failure midway leaves a truncated save; the previous
version survives only in the backup made just before (§8.4).

### 3.5 How the original reads the archive

Full extraction into the temp folder (`save-list.md` §3.12 step 4: the temp folder is
not emptied first; I/O errors are retried up to 5 attempts, 250 ms apart). Then the
session document is read from `temp/gamesession.xml` and the submarines from
`temp/<name>.sub` (§7).

## 4. Text conventions

### 4.1 The session document

- Encoding UTF-8 **with BOM** (`EF BB BF`), then the declaration
  `<?xml version="1.0" encoding="utf-8"?>` (exactly this text), then a line break,
  then the root. Observed.
- Indented: two spaces per nesting level, one element per line, all attributes of an
  element on its start-tag line, attribute values in double quotes.
- Line breaks: the platform's line break: `LF` on Linux (observed), `CR LF` on Windows
  (UNVERIFIED, §15). No line break after the root's end tag (observed).
- An element without children is written self-closing with a space before the slash:
  `<sub name="Orca" />` (observed).
- Before writing, every attribute value of the document is cleaned of characters that
  XML 1.0 forbids (control characters other than tab, LF, CR; lone surrogates); each
  cleaned attribute logs a console error. Valid characters (Cyrillic, CJK, emoji as
  proper surrogate pairs) are kept.
- Escaping in attribute values (the platform XML writer, derived from its documented
  behaviour, UNVERIFIED in a save): `&` → `&amp;`, `<` → `&lt;`, `>` → `&gt;`,
  `"` → `&quot;`; tab, LF and CR → `&#x9;`, `&#xA;`, `&#xD;`; `'` unescaped. The
  session document has no text nodes (observed; every value is an attribute).

### 4.2 Embedded submarine files

Each `.sub` entry is the gzip compression of the submarine document written as text
**without** XML declaration and **without** BOM, UTF-8, indented like §4.1, with the
platform line break (observed: LF, no declaration, no BOM, no final line break). The
gzip header is as in §3.1 (observed). Contents: §6.

### 4.3 Value text

All shipped builds run with invariant globalization (`xml-reading.md` §3): decimal
point `.`, no group separators, whatever the system locale. Three writing paths
produce slightly different text for the same type; which path an attribute uses is
given per attribute in §5 by the letter in the type column:

| Type | **X** (typed attribute value: the XML layer formats it) | **S** (text made by the game: `ToString`, "G", property serialization) |
|---|---|---|
| bool | `true` / `false` | `True` / `False` |
| int | decimal, `-` for negatives | same |
| float (32-bit) | float text (`signals.md` §15.2); special values `INF`, `-INF`, `NaN` | float text; special values `Infinity`, `-Infinity`, `NaN` |
| double (64-bit) | float text with the double threshold (17); specials as X | — |
| enum | the member name (`Medium`, `LocationConnection`) | same |
| version | `a.b.c.d` | same |
| identifier, string | the text as is | same |
| colour | — | `r,g,b,a` decimal bytes (the game's colour text) |
| vector2 | — | `x,y`, each float text |
| list | — | items joined with `,` (no spaces) unless stated |

The negative-zero, exponent and threshold rules of float text apply to both paths
(they share the runtime's shortest round-trip formatting, derived).

Reading uses the getters of `xml-reading.md` §4: booleans are case-insensitive, so
both `true` and `True` load; numbers are invariant.

### 4.4 Name case when reading

The original matches names in three ways; Abyssal must use the same per place, since
a save with differently cased names is valid for some lookups and not others:

- **Case-insensitive**: all child dispatch by element name inside the root, the
  campaign element, `crew` (`character`), `Metadata` (`data`), `eventlog`,
  `upgrademanager`, `Talents`, `health`, `LimbHealth`; every attribute read through
  the attribute getters (`xml-reading.md` §2).
- **Case-sensitive (exact)**: the root child `ownedsubmarines`; the root attribute
  `version` in the compatibility test (`save-list.md` §2.9); inside a creature
  element the children `characterinfo`, `petbehavior`, `health`, `inventory`; the
  `permadeaths` children `account` and their attributes `id`, `permadeathcount`.
- **The root element's own name** is never checked.

## 5. The session document (`gamesession.xml`)

Tables list attributes and children **in the order the original writes them**. "Read"
says what the loader does with it; "write-only" means 1.15.40.0 writes it but never
reads it back (Abyssal must still write it, freshly computed, for the original's
save list and for parity).

### 5.1 Root element `Gamesession`

| # | Attribute | Type | Value written | Read |
|---|---|---|---|---|
| 1 | `savetime` | int (X) | Unix time in seconds, UTC, at the moment of saving | list only (`save-list.md` §2.8) |
| 2 | `currentlocation` | identifier | the current location's name text key (`LocationName.…`); empty if no map/location or the location has a custom name without key | list only |
| 3 | `currentlocationnameformatindex` | int (X) | the location's name format index; −1 if none | list only |
| 4 | `locationtype` | identifier | the current location type identifier; empty if none | list only |
| 5 | `nextleveltype` | enum (X) | type of the next level if one is selected, else of the current level, else `Outpost` | list only |
| 6 | `accentcolor` | colour (X: `{R:r G:g B:b A:a}`) | only when the enabled set gives an accent colour (`save-list.md` §2.7) | list only |
| 7 | `ismultiplayer` | bool (X) | `false` | list filter |
| 8 | `version` | version | the writing game's version | compatibility (§9.1) and last save version (§9.4) |
| 9 | `submarine` | string | the current submarine's name; empty if none | yes: the current submarine entry (§7) |
| 10 | `mapseed` | string | the map's seed (only if a map exists) | list only |
| 11 | `selectedcontentpackagenames` | string | enabled packages with multiplayer-synced content, load order, joined with `\|`, a `\|` in a name escaped as `\\|` (`save-list.md` §2.4) | content check (`save-list.md` §2.9) |
| 12 | `respawnmode` | enum (X) | `None` in single player | list record only |

Children, in order:

1. `ownedsubmarines` (always written in a campaign): one `<sub name="…"/>` per owned
   submarine, in the owned list's order. Read (exact element name): each child's `name`
   locates `temp/<name>.sub`; any child element name is accepted.
2. `permadeaths`: always written; in single player always empty (`<permadeaths />`).
   Read: `account` children with `id` (an account id text) and `permadeathcount` (int);
   a child with a bad value logs a warning and is skipped. Multiplayer data.
3. `SinglePlayerCampaign` (§5.2). Read also under the legacy name `gamemode`.
   `multiplayercampaign` exists for multiplayer saves (`net-campaign.md` §15.1).

Any other root child and any other root attribute: ignored on load (derived), not
written back by the original.

### 5.2 Campaign element `SinglePlayerCampaign`

Attributes:

| # | Attribute | Type | Meaning | Read |
|---|---|---|---|---|
| 1 | `purchasedlostshuttles` | bool (X) | lost-shuttle retrieval bought for the next round | yes |
| 2 | `purchasedhullrepairs` | bool (X) | hull repair bought | yes |
| 3 | `purchaseditemrepairs` | bool (X) | item repair bought | yes |
| 4 | `cheatsenabled` | bool (X) | cheats were used in this campaign | yes: true enables console cheats and disables achievements until restart, with a message box |
| — | `money` | int | legacy (before wallets): if > 0, the bank balance | read only, never written (§9.3) |

Children, in the order written:

| # | Element | Section | Count |
|---|---|---|---|
| 1 | `campaignsettings` | §5.3 | 1 |
| 2 | `stats` | §5.4 | 1 |
| 3 | `eventmanager` | §5.5 | 1 (if an event manager exists; always in a campaign) |
| 4 | `eventlog` | §5.6 | 1 (same condition) |
| 5 | `unlockedrecipe` | §5.7 | 0…n |
| 6 | `creatures` | §5.8 | 1 |
| 7 | `crew` | §5.9 | 1 |
| 8 | `Metadata` | §5.10 | 1 |
| 9 | `map` | §5.11 | 1 |
| 10 | `cargo` | §5.12 | 1 |
| 11 | `upgrademanager` | §5.13 | 1 |
| 12 | `Wallet` | §5.14 | 1 |
| 13 | plugin children | §5.15 | 0…n |

Load order (matters, the element order in the file does not):

1. Pass 1 over the children: `metadata` (any case) is loaded first, because the
   factions' reputations read it.
2. Factions are created from the faction prefabs, bound to the metadata.
3. Pass 2: `campaignsettings`, `crew` (also keeps its `activeorders` child for
   legacy, §9.3), `map`. If no `map` was found, loading fails with an exception
   ("saved with an older, incompatible version").
4. Shared part: the four attributes above (and legacy `money`), then the children
   `cargo`, `pendingupgrades` (legacy) / `upgrademanager`, `pets` (legacy) /
   `creatures`, `wallet`, `stats`, `eventmanager`, `eventlog`, `unlockedrecipe`.
   A duplicated child is applied again (the later one wins or adds, derived).
5. An upgrade manager is created empty if none was loaded.
6. Plugin load hooks run with the campaign element (§5.15).
7. Back in the session: the next level is set up from the map (campaign spec) and the
   owned submarines are finalised (§7 step 6).

Any other child: ignored (derived), dropped by the original's next save.

### 5.3 `campaignsettings`

All 18 fields of `campaign-setup.md` §2.2, **always written** (also at their default),
as attributes named exactly like the fields, in this order: `PresetName`,
`TutorialEnabled`, `RadiationEnabled`, `MaxMissionCount`, `WorldHostility`,
`StartItemSet`, `StartingBalanceAmount`, `CrewVitalityMultiplier`,
`NonCrewVitalityMultiplier`, `OxygenMultiplier`, `FuelMultiplier`,
`MissionRewardMultiplier`, `ExperienceRewardMultiplier`, `ShopPriceMultiplier`,
`ShipyardPriceMultiplier`, `RepairFailMultiplier`, `ShowHuskWarning`,
`PatdownProbability` (observed). Values use path S (`True`/`False`, float text, enum
names). Read as in `campaign-setup.md` §2.2 (defaults first, then matching attributes;
`MaxMissionCount` clamped to 1…10). Note: a loaded save's settings element replaces
the settings completely; settings never come from the player config for a loaded
campaign.

### 5.4 `stats`

| Attribute | Type | Meaning | Default on read |
|---|---|---|---|
| `totalplaytime` | double (X) | seconds played in this campaign | 0 |
| `totalpassedlevels` | int (X) | levels passed | 0 |
| `divingsuitwarningshown` | bool (X) | the diving-suit hint was shown | false |

### 5.5 `eventmanager`

One attribute `QueuedEventsForNextRound` (exact casing written): identifiers of the
event sets queued for the next round, joined with `,`, in queue order; empty string
when none. Read: split into identifiers and appended to the queue.

### 5.6 `eventlog`

Persistent event-log entries, grouped by event:

```
<eventlog>
  <Event identifier="…" state="Incomplete|Completed|Failed">
    <Entry identifier="…" text="…" />
  </Event>
</eventlog>
```

- Written: only events that have at least one persistent entry; only persistent
  entries. `state` uses path X (enum name). `text` is the entry's text (as logged; may
  be a resolved localized string, derived).
- Read: children with an empty `identifier` are skipped; `state` default `Incomplete`;
  every child of an `Event` is an entry (its element name is not checked) with
  `identifier` and `text` (default empty), added as persistent.

### 5.7 `unlockedrecipe`

One element per recipe unlocked in this campaign: `identifier` (item identifier) and
`team` (enum name: `None`, `Team1`, `Team2`, `FriendlyNPC`). Read: unlocked again
without notifications; `team` default `Team1`.

### 5.8 `creatures`

Non-human creatures kept between rounds (pets and creatures inside a player
submarine). The original saves a living, non-human character only if creature saving
is not disabled for it, it is not marked to be saved with an outpost, it is inside a
submarine, and that submarine is a **player** submarine. (The code also has an
allowance for owned pets outside every submarine, but an earlier check already skips
every creature outside a submarine, so it never applies; derived. Reproduce the
effective rule.) Hostility does not matter: **hostile monsters inside a player
submarine are saved** too (e.g. a crawler that got aboard). Only the per-character "do
not save" flag excludes them; it is set on monsters spawned by monster missions, by
spawn event actions with `DisableCreatureSaving`, and by character prefabs with that
attribute (`level-creatures.md` §11). Each becomes:

| Attribute | Value | Condition |
|---|---|---|
| `speciesname` | species identifier | always |
| `seed` | the character's seed string | always |
| `team` | team enum name | always |
| `saveposition` | position relative to its submarine's world position (vector2, S) | inside a submarine |
| `savesubmarine` | that submarine's name | inside a submarine |
| `controllerid` | the selected controller's session save id (int) | inside a submarine and has a selected item (0 if that item has no controller) |
| `ownerhash` | the pet owner's character-info identifier (int; 0 if none) | is a pet |

Children: `petbehavior` (`hunger`, `happiness`, float text S; pets only),
`characterinfo` (wrapping one `Character` element as in §5.9.1, only for creatures
with a character info), `health` (§5.9.5), `inventory` (§5.9.4; only if it has an
inventory).

Read (exact child names, §4.4): species not found → console error, skipped; `seed`
default `123`; `team` applied unless `None`; pet owner found by identifier among the
loaded characters; `hunger`/`happiness` default 50; health is loaded **before** the
inventory (prostheses may need severed limbs). Placement at round start: if
`savesubmarine` is empty or not the main submarine's name, pets go to their owner if
the owner is in a player sub, others to a random human spawn waypoint of the main sub
(else of any player sub, else the main sub's position); otherwise main sub position +
`saveposition`. The controller is reselected by matching `controllerid` with the
controllers' save ids. Those ids are drawn at random each time a controller is created
and are not stored, so after reloading from disk no controller matches (derived).
Legacy element name: `pets` (§9.3).

#### 5.8.1 Creatures the player knows (not in the save)

Which species were met is not part of a campaign: `creature_metrics.xml` in the game's working
folder has a root `CreatureMetrics` with `UnlockAll` (bool) and three comma lists of species
identifiers in lower case: `Unlocked` (character editor), `Encountered`, `Killed`. Whoever was
killed counts as met, whoever was met as unlocked. A species is met when a gunner of the crew
sees it, or it and somebody of the player's team hurt each other; humans never count. Species met
for the first time in this round are remembered apart until the round ends; the gunner's words
depend on both (`ai-objectives.md` §5.5). Written when the game closes and when a session ends.

Abyssal never writes into the install: it has a file of the same name and form beside its settings,
which starts as a copy of the original's, and writes it when a new species comes in.

### 5.9 `crew`

One `Character` element per crew member (§5.9.1), in the crew list's order. Only
active-service crew is saved by the single-player writer. Reading: every child whose
name is `character` (any case) becomes a character info; an info with
`IsOnReserveBench="true"` goes to the reserve bench instead of the crew. Other
children are ignored except the legacy `activeorders` (§9.3).

Before the crew is written (only for characters that exist in the world when saving,
§8.2): dead characters are removed from the crew; each character's health is captured
into a fresh `health` element, its inventory into a fresh `inventory` element (and the
items are then deleted from the world, so they are not saved with the submarine as
well), its current orders into a fresh `orders` element, and the last-controlled flag
is set. A crew member without a live character (e.g. the save made when a new
campaign starts, or a character info never spawned) writes back the `inventory`,
`health` and `orders` elements it was loaded with, unchanged.

#### 5.9.1 `Character`

Attributes in write order:

| # | Attribute | Type | Value | Read (default) |
|---|---|---|---|---|
| 1 | `name` | string | current name | yes (empty → generated name) |
| 2 | `originalname` | string | name at creation | yes (missing/empty → `name`) |
| 3 | `speciesname` | identifier | `human` for crew | yes; empty → exception (the load fails) |
| 4 | `salary` | int (X) | salary | yes (1000) |
| 5 | `experiencepoints` | int (X) | XP | yes (0) |
| 6 | `additionaltalentpoints` | int (X) | extra talent points | yes (0) |
| 7 | `talentResetCount` | int (X) | talent resets used (exact casing written) | yes (0) |
| 8 | `startitemsgiven` | bool (X) | starting items were given | yes (false) |
| 9 | `personality` | identifier | personality trait; empty if none | yes; unknown → console error; also tried with spaces removed |
| 10 | `refundpoints` | int (X) | talent refund points | yes (0) |
| 11 | `lastrewarddistribution` | int (S) | last wallet reward share, −1 if never set | yes; ≥ 0 → set |
| 12 | `permanentlydead` | bool (X) | permadeath flag | yes (false) |
| 13 | `IsOnReserveBench` | bool (X) | on the reserve bench (exact casing written) | yes (false) |
| 14 | `renamingenabled` | bool (X) | renaming allowed | yes (false) |
| 15–22 | `tags`, `hairindex`, `beardindex`, `moustacheindex`, `faceattachmentindex`, `skincolor`, `haircolor`, `facialhaircolor` | `tags`: head preset tags joined with `,`; indices int (X); colours (S) | only if the character has a head | yes, when the species uses head tags; colours default transparent (then replaced by a valid random colour); indices −1 |
| 23–24 | `npcsetid`, `npcid` | identifiers | the human prefab the character came from | only if set; yes |
| 25 | `missionscompletedsincedeath` | int (X) | for talents | yes (0) |
| 26–27 | `factionId`, `minreputation` | identifier, float (X) | hiring reputation requirement | only if a faction is set; yes |
| 28 | `hull` | int (X) | runtime id of the hull the character stands in | only if the character exists and is in a hull; **write-only** |
| 29 | `crewlistindex` | int (X) | position in the crew list | yes (−1) |
| 30 | `lastcontrolled` | bool (X) `true` | the last controlled character | written only when true; yes |

Attributes 29–30 are added after the children (attribute order in the start tag still
follows this table). Legacy attributes read: `gender` and `headspriteid` (§9.3).

Children in order: `job` (§5.9.2, if the character has a job), `savedstatvalues`
(§5.9.3), `Talents` (§5.9.3), then, when present, `inventory` (§5.9.4), `health`
(§5.9.5), `orders` (§5.9.6).

#### 5.9.2 `job`

`name` (the job's display name in the current language at save time; write-only),
`identifier` (job prefab identifier; read), then one `<skill identifier="…"
level="…"/>` per skill, `level` float (X). Read: every `job` child builds the job
again, so with several the last one wins (the "first only" guard is reset for each
child; derived); skills by identifier with `level` default 0. Before writing, skill changes made on a temporary
job override are copied back to the real job.

#### 5.9.3 `savedstatvalues` and `Talents`

- `savedstatvalues`: one `savedstatvalue` per non-zero saved stat with `stattype` (stat
  type enum name), `statidentifier`, `statvalue` (float, X), `removeondeath` (bool,
  X). Read: stat type parsed case-insensitively (unknown → console error, skipped);
  zero values skipped; an empty `statidentifier` → console error and **the whole
  rest of the character's loading is skipped** (derived: the reader returns early):
  the remaining children, `refundpoints` and `lastrewarddistribution` (left at their
  defaults), and the head attachments; `removeondeath` default true.
- Write order of `savedstatvalues`: stat types in the order of the info's stat-type map
  (a .NET 8 dictionary: insertion order of stat types, except that a type added after a
  removal takes the most recently freed slot), and within one type in insertion order; a
  talent reset clears the whole map, so the order restarts (`talents/05-stats-and-effects.md`
  §2.6).
- `Talents`: attribute `version` = the writing game's version (S); one
  `<Talent identifier="…" resettable="true|false"/>` per unlocked talent, in the info's
  unlocked-talent set order (insertion order with the same freed-slot rule;
  `talents/02-trees-and-unlocking.md` §11). Read: child
  names compared case-insensitively to `talent`; empty identifiers skipped; for a known
  talent, its migrations run against the element's `version` (default: the running
  version); `resettable` default false.

#### 5.9.4 Inventories (crew and creatures)

```
<inventory>
  <Item … i="3">            ← an item as saved in a submarine file, plus i
    …component elements…
    <inventory>             ← one per item container component of the item, in component order
      <Item … i="0"> … </Item>
    </inventory>
  </Item>
</inventory>
```

- Each distinct item in the inventory, in the inventory's order of items, is written
  with the same element and attributes as in a submarine file
  (`submarine-format.md` §3.3, including its runtime `ID`), its submarine set to the
  owner's submarine first. The extra attribute `i` lists every slot index the item
  occupies, joined with `,` (an item spanning several slots lists them all).
- After the item's own children, one `inventory` child per item container component
  holds that container's contents, recursively, in the same form.
- A "remove stolen items" flag is passed down but has no effect in this version
  (derived).
- Read: each `Item` child is loaded as a new entity with **its id discarded** (a fresh
  id is assigned); items that can go in prosthetic slots are placed first; then the
  others in file order; nested `inventory` elements restore container contents. The
  container component's own `contained` id list refers to ids that no longer exist and
  does not restore anything on this path (derived). An item whose prefab is missing is
  skipped by the original.
- Version for legacy item upgrades: items read from the session document use the
  session root's `version` (default `0.0.0.0`), not the submarine's (§9.4).
- Abyssal reads the whole element like an item of a submarine (`submarine-format.md` §3.3): quality,
  channel, charge, label, memory, marks, circuit box (connected once its contents are in it), …;
  and writes it back from the element it came from with the state of now (§4.9 step 3b there).

#### 5.9.5 `health`

```
<health severedjoints="2,5">
  <Affliction identifier="…" strength="…" />      ← not tied to a limb
  <LimbHealth i="0">
    <Affliction identifier="…" strength="…" />    ← on limb health 0
  </LimbHealth>
  …
</health>
```

- Afflictions not bound to a limb come first; skipped when strength ≤ 0 or when the
  affliction type resets between rounds.
- Then one `LimbHealth` per limb-health slot with `i` = its index (always written, also
  when empty), holding that limb's afflictions with strength > 0 (no reset-between-
  rounds filter here, derived).
- `strength`: float text (S). `severedjoints`: indices of limb joints that are severed
  or whose limb is replaced by a prosthesis, joined with `,` (empty string when none).
- Read: `affliction` and `limbhealth` children (any case); limb index out of range →
  console error, skipped; unknown affliction → console error, skipped; an affliction
  that already exists as an irremovable one only sets its strength; then each severed
  joint index (out of range → console error) severs that joint without effects and
  without dropping prostheses.

#### 5.9.6 `orders`

The character's current orders, highest priority first:

| Attribute / child | When | Meaning |
|---|---|---|
| `id` | always | order identifier |
| `priority` | always | manual priority (+ the number of orders skipped before it, see below) |
| `targettype` | always | target type as a number (0 entity, 1 position, 2 wall section) |
| `option` | option not empty | order option identifier |
| `ordergiver` | has an order giver | the giver's character-info identifier (int) |
| `onmainsub` | target is on the main submarine | `true` |
| `linkedsubindex` | target on a linked submarine | index in the main sub's linked-submarine list |
| `targetid` | entity target that will still exist next round | entity id (unsigned) |
| child `ordertarget` with `hullid` (if in a hull) and `position` (vector2, relative to the hull if any) | position target that will still exist | |
| `structureid`, `wallsectionindex` | wall-section target that will still exist | |

An order that has no identifier, or a priority < 1, or whose target will not be
reachable next round and that cannot be generalised, is not written, and the following
orders get their priority raised by one per skipped order. A target counts as
reachable next round when it is inside the main submarine or a docked linked
submarine, and the campaign did not switch submarines this round (the switch is carried out
before the crew is written, §8.2 step 4). `linkedsubindex` counts all `LinkedSubmarine`
placeholders of the main submarine in entity id order, loaded or not. Ids refer to the
runtime ids of the submarine written in the **same** save (§6.4).

Read, when the character spawns, in document order: an unknown order is dropped and the ones after
it move up by one. The id is looked up in the remap of the submarine the order names. No such
submarine here: the order is given without a target if it can do without one, else dropped (those
after it move up); a position or wall section order is always dropped then. The submarine is here,
but the entity is not: dropped, nobody moves up. No id at all: no target. The orders are then given
like new ones, silently and without asking whether the giver is heard. A giver is found by its
character-info identifier among the living characters.

### 5.10 `Metadata` (campaign data, reputation, upgrade levels)

```
<Metadata>
  <Data key="…" value="…" type="System.Single" />
</Metadata>
```

- One `Data` per stored value, in the store's insertion order as long as no key was
  removed in this session (a removal frees a slot that a later key may take; derived). `key` =
  identifier; `type` = the full .NET type name of the value; `value` = its text: float
  as float text (S), everything else by its own text form (bool `True`/`False`, int
  decimal, string and identifier as is).
- Types written by vanilla: `System.Boolean`, `System.Int32`, `System.Single`,
  `System.String`, `Barotrauma.Identifier`. Event actions can store any of these.
- Read (`data` children, any case): a missing/empty key, or a value or type that is
  empty or whitespace-only → console error, skipped (so **empty string values are
  lost**); type name not resolvable → console error, skipped; `Barotrauma.Identifier`
  → identifier; anything else converted with invariant culture (failure → console
  error, skipped).
- Known key families (all live here; there is no separate reputation or faction
  element):
  - `reputation.faction.<faction id>`: the faction's reputation, `System.Single`,
    written whenever it changes, clamped to the faction's min/max; absent → the
    faction's initial reputation. Reading caps it at the maximum.
  - `upgrade.<category>.<module>`: bought upgrade level, `System.Int32`
    (`upgrades.md` §13.3).
  - `campaign.endings` (int, times the campaign looped), `campaign.location.id`,
    `campaign.location.name`, `campaign.location.biome`, `campaign.location.type`.
  - `tiermodifier…` keys set by talents; any key set by events (`SetDataAction`,
    persistent character tags) or by mods.
- At campaign end every key not starting with `campaign.`, `upgrade.` or
  `tiermodifier` is removed (campaign spec).

### 5.11 `map` (boundary)

The `map` element and everything inside it (locations, connections, levels, stores,
missions offered at locations, radiation, discovered and visited locations) belong to
`campaign-map.md`. Fixed here for the round-trip rules:

- Attributes written: `version` (writing game's version), `currentlocation`,
  `worldstepcount`, `currentlocationconnection` (only in some states), `width`,
  `height`, `selectedlocation`, `startlocation`, `endlocations`, `seed`.
- Children: `location` (with `i`) × n, `connection` (with `i`) × m, `Radiation`,
  `discovered` (if any), `visited` (if any). Locations hold `Level`, `store`,
  `missions`, killed characters, a pending type change, and location plugin data
  (§5.15).
- Map `version` is the map's own version stamp, separate from the root `version`.

### 5.12 `cargo`

One `item` per purchased item waiting for delivery:

| Attribute | Type | Read (default) |
|---|---|---|
| `id` | item prefab identifier | missing or unknown prefab → skipped silently |
| `qty` | int (X) | 0 |
| `storeid` | identifier of the store it was bought from | `merchant` |
| `deliverimmediately` | bool (X) | false; if true it counts as already delivered |
| `buyer` | int (X): buyer's character-info identifier | 0 |

Grouped by store in the store dictionary's order (derived).

### 5.13 `upgrademanager`

`<upgrademanager><PendingUpgrades><PendingUpgrade category="…" prefab="…"
level="…"/>…</PendingUpgrades></upgrademanager>`. Read: under `upgrademanager`, the
`pendingupgrades` child (any case); entries whose category or module is empty or
unknown, or whose level < 0, are skipped silently. Legacy: a `pendingupgrades`
element directly under the campaign element. Item swaps are not stored here; they
live on the items in the submarine file (`upgrades.md` §13.4).

### 5.14 `Wallet` (money)

`<Wallet balance="…" rewarddistribution="…"/>`: the campaign bank. `balance` int (X),
clamped to 0…1 073 741 823 (half the largest 32-bit int, rounded down) on read and on
every set; `rewarddistribution` int (X), clamped on read with the **same** money clamp (not
0…100; the 0…100 clamp applies only when set at runtime) — reproduce. Read under the
element name `wallet` (any case). Personal wallets of crew members are a multiplayer
feature and are not in single-player saves.

### 5.15 Plugin data

After the campaign element is complete, every registered campaign-save plugin hook may
add children to it; every location-save hook may add children to its `location`
element. Load hooks get the same elements back. In 1.15.40.0 the plugins are the DLC
assemblies (Home & Harbor). What the DLC writes is UNVERIFIED (§15); Abyssal keeps
such children verbatim (§12.2).

### 5.16 Where each piece of campaign state lives

| State | Location in the save |
|---|---|
| campaign settings | §5.3 |
| money | `Wallet/@balance` (§5.14) |
| current location, current/next level | `map` attributes (§5.11); copies on the root for the list (§5.1) |
| map, locations, stores, offered missions, level seeds and event history | `map` (§5.11) |
| crew: names, appearance, job, skills, XP, talents | `crew/Character` (§5.9.1–§5.9.3) |
| crew inventories, health, afflictions, severed limbs | `crew/Character/inventory`, `health` (§5.9.4–§5.9.5) |
| crew orders | `crew/Character/orders` (§5.9.6) |
| pets and creatures in the sub | `creatures` (§5.8) |
| owned and current submarines and their item states | `ownedsubmarines`, `submarine` attribute, `.sub` entries (§6) |
| bought upgrade levels | `Metadata` `upgrade.*` (§5.10) and the upgraded values in the subs (`upgrades.md` §9) |
| pending upgrades | `upgrademanager` (§5.13) |
| item swaps | items in the `.sub` (`upgrades.md` §13.4) |
| purchased items not yet delivered | `cargo` (§5.12) |
| reputation and factions | `Metadata` `reputation.faction.*` (§5.10) |
| events: queued sets, persistent log, data flags | `eventmanager`, `eventlog`, `Metadata` (§5.5, §5.6, §5.10); per-level history in `map` |
| missions | offered and selected missions per location in `map`; missions in progress are never saved (saves happen between rounds or after ending missions, §8.2) |
| unlocked recipes | `unlockedrecipe` (§5.7) |
| purchased services | campaign attributes (§5.2) |
| playtime, levels passed | `stats` (§5.4) |
| version and content metadata | root attributes (§5.1) |

## 6. Embedded submarine files

### 6.1 Which submarines

- The current submarine: written to `<current name>.sub`. Every owned submarine with
  the same name is replaced in the owned list by the current one first.
- Then every owned submarine whose target path differs from the current one's is
  written to `<its name>.sub` from its stored submarine document.
- A submarine that is owned but not current is written from the document it was
  loaded with (it does not change between rounds unless the campaign switched to or
  away from it).

### 6.2 The written document

Writing a submarine file from a stored submarine document: the root keeps its element
name; all its attributes except `previewimage` and `name` are copied in their order,
then the type-specific header data of outpost modules, beacon stations, AI-controlled
subs and wrecks is rewritten into it, then all children are copied, then `name` is
appended **last** (observed). No `previewimage` is ever written into a save. Then the
document's invalid characters are stripped (§4.1) and it is compressed (§4.2).
When the current submarine's document is regenerated (§6.3), items write `<itemstats>`
whenever their stat manager exists, often empty (`submarine-format.md` §3.3 step 10).

### 6.3 When the current submarine's document is regenerated

At round end (success), at campaign end and on save-and-quit the current submarine's
stored document is rebuilt from the live submarine before saving
(`submarine-format.md` §4.7 for the entity order and ids). The header written then:
`name`, `description` (the description text current at save time, which may be a
localized string; observed in Russian), `checkval` (a fresh random int),
`price`, `SoldByFaction`, `MinReputationToBuy`, `tier`, `initialsuppliesspawned`,
`noitems`, `lowfuel` (true when the fuel check fails), `type`, `ismanuallyoutfitted`,
`class` (player subs that are not shuttles), `tags`, `outposttags`,
`triggeroutpostmissionevents`, `gameversion` (writing game's version), `dimensions`,
`cargocapacity` (cargo containers + linked subs), `recommendedcrewsizemin`,
`recommendedcrewsizemax`, `recommendedcrewexperience`, `requiredcontentpackages`
(joined with `, `), `layerhiddenbydefault` (if any), wreck/outpost-module/extra
header data. Then the entities. Pending item swaps are propagated to connected items
before the entities are written.

Entities **not** in the submarine file: items anywhere inside a character's inventory
(crew, creatures and NPCs alike; they live in the session document, §5.9.4, §5.8);
items whose root container belongs to another submarine; removed entities; entities
whose id is duplicated (console error, skipped).

### 6.4 Cross-references between the session document and the submarine

These session values name entities of the current submarine **by the runtime id it
had when the save was written**, i.e. the `ID` written in the same save's `.sub`:
`Character/@hull` (write-only), `orders/order/@targetid`, `ordertarget/@hullid`,
`orders/order/@structureid`. (Inventory item `ID`s are discarded on load.) The
creature `controllerid` is not an entity id (§5.8). Saved subs left behind at a
location are `LinkedSubmarine` elements with a `location` attribute inside the main
submarine's file (`submarine-format.md` §3.7).

## 7. Load sequence (original)

From the Load Game panel (`save-list.md` §3.12), with load path *L* (the save or a
backup) and save path *P* (always the main save):

1. Unload any submarine; drop the current session.
2. Extract the archive at *L* into the temp folder (§3.5).
3. Read `temp/gamesession.xml` (content reader settings, `xml-reading.md` §1).
   Unreadable → stop (no session).
4. No `version` attribute (exact name) on the root → exception "not compatible with
   this version" (§9.1).
5. Current submarine: `temp/<submarine>.sub`. Owned submarines: each child of
   `ownedsubmarines` → `temp/<name>.sub`; a missing file → console error "could not
   find the submarine … removing it from owned submarines", left out. A missing
   current submarine file: the load fails later (derived, UNVERIFIED §15).
6. Session construction: last save version = root `version` (default: running
   version); the root children are dispatched (§5.1): the campaign element is loaded
   (§5.2 load order), the next level is set up, the owned list gets the current
   submarine added if no owned submarine has its name; `permadeaths` read.
7. The session's paths are (*L*, *P*): every later save goes to *P*.

Errors in 2–7 are reported by the panel as "loading save … failed" (`save-list.md`
§3.12).

## 8. Saving (original)

### 8.1 When the single-player client saves

1. **New campaign, first round start**: when a campaign created in this session starts
   its first round, after the purchased items and upgrades are applied: an **on-load
   save** (no backup; the last save version is not advanced). A loaded campaign does
   not save here.
2. **Round end with success**, after the end-of-round transition (map moved, world
   progressed): the current submarine's document is regenerated (§6.3), then a normal
   save. A failed round (crew dead) does not save; the round summary offers
   "load previous save" (reload from *L*) or quit.
3. **Campaign end** (the final location reached): regenerate the submarine document,
   normal save, then the end screen; the campaign restarts its map afterwards (next
   save writes that state).
4. **Save and quit** from the pause menu, offered only in a friendly outpost level,
   with the crew alive and no active mission that forbids saving (`DisallowSaving` on
   a mission prefab): save-and-quit handling (§8.2), regenerate the submarine document
   if the submarine still exists, end the game mode, normal save, back to the main
   menu.

Never: quitting without saving, closing the window, crashing (the temp folder may
then survive, `save-list.md` §1.3). The `fastforward` debug command saves only in
multiplayer. There is no periodic autosave.

### 8.2 State changes made by saving

Saving is not read-only; these happen as part of it, in this order (and belong to
the systems named):

1. Save-and-quit only: save-and-quit listeners run; in a friendly outpost the store
   stock is updated with sold and bought items; missions are ended without a
   transition; only finished events are registered in the event history; stores of
   locations whose type changed during the round are recreated.
2. The current submarine's document is regenerated (§6.3) for triggers 2–4 of §8.1.
3. Ending the game mode (save-and-quit, after step 2) drops stolen items that crew
   members carry inside an outpost that is not theirs.
4. If a different submarine is pending as a switch, the switch is carried out (item
   transfer if chosen, owned list refreshed) before the root `submarine` is written.
5. Creatures saved (§5.8); crew health, inventory (items then deleted from the world)
   and orders captured (§5.9); dead crew removed.

### 8.3 The save procedure

With save path *P* and the on-load flag:

1. Not on-load and *P* exists → back up *P* (§8.4).
2. Create the temp folder if needed; delete every file in it (recursively, sub-folders
   removed) **except** files whose name equals the file name of the current
   submarine's source file (it may be the file the current submarine is read from).
   Failure → console error, no save.
3. Write the session document (§5) to `temp/gamesession.xml`. Failure → console
   error, no save. If not on-load, the session's paths become (*P*, *P*).
4. Write the submarine files (§6.1). Failure → console error, no save.
5. Archive the temp folder into *P* (§3.4). Failure → console error.

### 8.4 Backups

- Name: `.<save name>.save.bk<N>` in *P*'s folder (`save-list.md` §2.10); a byte copy
  of the current *P*. The hidden attribute is then set (it matters on Windows; on
  Linux and macOS the leading dot already hides the file; failure → console error);
  an existing file of that name is deleted first.
- Index *N* (existing backups found as in `save-list.md` §2.10, including their save
  times):
  - no backup → 0;
  - fewer than 3 backups → highest existing index + 1, unless that index is taken, in
    which case the lowest free index in 0…2;
  - 3 or more → the index of the backup with the **oldest** save time (it is
    overwritten).
- Any failure while backing up → console error; the save continues.
- The players' characters of a multiplayer save are copied with it under the same index
  (`net-campaign.md` §15.3).
- Abyssal: §12.9.

### 8.5 Failure summary

A failed step leaves: an extra backup (made in step 1), the old *P* intact (steps 2–4
fail before *P* is touched) or a truncated *P* (step 5 fails midway). A submarine
name over 255 UTF-16 code units fails step 5.

## 9. Versions

### 9.1 Accepting a save

A session with a root attribute named exactly `version` (any value) is accepted;
without it the save is incompatible (`save-list.md` §2.9). There is no upper bound:
saves from newer versions load, with whatever the loader understands.

### 9.2 Unknown and extra data

The loader dispatches children by name and reads attributes by name; anything it does
not ask for is ignored without a message (derived) and is **not** written back: the
original rebuilds the whole document from its runtime state on every save. Unknown
`.sub` entries are dropped the same way (§3.3). Records naming content that does not
exist (unknown item, affliction, job, upgrade module, personality, metadata type) are
skipped, mostly with a console error, and are therefore also lost on the next save.

### 9.3 Legacy forms read by 1.15.40.0

| Legacy form | Handling |
|---|---|
| root child `gamemode` | same as `SinglePlayerCampaign` |
| root attribute `selectedcontentpackages` | package paths (`save-list.md` §2.7) |
| campaign attribute `money` | if > 0, bank balance (a later `Wallet` element overrides) |
| campaign child `pendingupgrades` | pending upgrades (no `upgrademanager` wrapper) |
| campaign child `pets` | same as `creatures` |
| `crew/activeorders` | crew-wide orders loaded once at round start, then discarded |
| `Character/@gender`, `@headspriteid` | added to the head tags (`<gender>`, `head<id>`) |
| item `condition` (absolute) | used when `conditionpercentage` is missing (`submarine-format.md` §3.3) |
| map `version` | map migrations (`campaign-map.md`) |

### 9.4 Version-driven upgrades

- **Last save version**: set from the root `version` when the session loads; advanced
  to the running version at every normal save (not at on-load saves).
- **Prefab `<Upgrade gameversion=…>` elements** (`submarine-format.md` §8.3 item 1):
  for entities of a submarine file the comparison version is the sub's `gameversion`;
  for items loaded from the session document (inventories of crew and creatures) it is
  the session root's `version`. With `campaignsaveonly="true"` the comparison uses the
  last save version instead (vanilla: storage containers, `1.1.0.0`).
- **Talent migrations** compare with `Talents/@version`.
- The written version stamps (root `version`, sub `gameversion`, map `version`,
  `Talents/@version`) are always the writing game's own version.

## 10. Observed differences between 1.13.4.0 and 1.15.40.0 output

The real save on this machine was written by 1.13.4.0. Compared with what 1.15.40.0
writes (derived from the code): `pets` instead of `creatures`; no `eventlog`; no
`unlockedrecipe`; `Character` attributes start `name, originalname, speciesname,
tags, salary, …` (head attributes earlier); `health` without `severedjoints`; no
`worldstepcount` on `map`. Everything else matched the 1.15.40.0 layout. Readers must
accept both.

## 11. Edge cases

| Case | Original |
|---|---|
| Root without `version` | incompatible; not loadable |
| `version` newer than the game | loads; unknown data ignored and lost on next save |
| Current submarine entry missing | load fails (UNVERIFIED) |
| Owned submarine entry missing | console error; dropped from the owned list |
| Extra `.sub` or other entries | extracted, ignored, dropped on next save |
| Duplicate entry names | last one wins on extraction |
| No `map` in the campaign | exception: "older, incompatible version" |
| `Character` without `speciesname` | exception; the load fails |
| Metadata with empty value | console error; value lost |
| `rewarddistribution` > 100 in the file | kept up to the money maximum on load |
| Inventory item of a missing prefab | skipped; lost on next save |
| Cargo item of a missing prefab | skipped silently; lost |
| Pending upgrade of a missing module | skipped silently; lost |
| `savedstatvalue` without identifier | console error; the rest of that character's loading is skipped (§5.9.3) |
| Name over 255 code units | save fails at the archive step |
| Invalid XML characters in a value | stripped with a console error |
| Save-and-quit outside a friendly outpost | not offered |
| Crash during archive step | truncated save; previous version in the newest backup |

## 12. Abyssal round-trip rules

These rules make every save that passes through Abyssal (1) loadable by 1.15.40.0
with the same result as if the original had made it, and (2) lossless: nothing Abyssal
does not understand is lost (`ARCHITECTURE.md` §6.2).

### 12.1 Reading

- Container: §3 (reader as in `save-list.md` §2.2, all failures reported, never a
  panic). Read the whole archive into memory; Abyssal does not use the original's temp
  folder (§12.9).
- Accept the session document with or without BOM and declaration, LF or CR LF,
  any attribute order, the name-case rules of §4.4, the value rules of
  `xml-reading.md` §4, and every legacy form of §9.3.
- Version check and refusal exactly as §9.1. A `version` above the target version:
  load, and log a warning that newer data is kept but not used.
- Missing owned submarine entry: as the original (report, drop from the list). Missing
  current submarine entry: report and refuse the load.
- Entry names are matched exactly first, then case-insensitively (an Abyssal
  convenience; the original on Windows matches case-insensitively, on Linux exactly).

### 12.2 The document model: known data, extras and opaque records

Abyssal keeps the parsed session document as a tree of typed records, one per
element the original reads (§5). Every record carries:

- its **known values** (what the original reads, plus the write-only attributes it
  regenerates);
- its **extras**: unknown attributes (name, value text, position) and unknown child
  elements (kept as raw XML subtrees, each anchored after the known child that
  preceded it in the source, or at the start);
- the **source text** of each known attribute value (§12.4).

Three classes of data:

1. **Unknown** (an element or attribute the 1.15.40.0 loader never reads, including
   plugin data of §5.15 and data from newer versions): kept verbatim in its record's
   extras and written back. Unknown root children and unknown campaign children are
   extras of the root / campaign record.
2. **Unresolved** (a record the original reads but cannot instantiate because content
   is missing: unknown item prefab in an inventory, affliction, talent, job, upgrade
   module, cargo item, metadata type, personality): reported once as a warning, kept as
   an opaque raw subtree at its position, and written back unchanged, so that it
   returns when the mod is enabled again. Exception: an unresolved inventory item whose
   slot (`i`) Abyssal has since filled is dropped with a warning (the original would
   have dropped it at load anyway). This is a deliberate deviation from the original,
   which drops these records (decision for the user, §16 item 2).
3. **Malformed** (a known value that does not parse, a required attribute that is
   empty): handled exactly like the original (default, skip, or fail, as §5 says),
   reported; not preserved.

A record that Abyssal deletes (a dead crew member, a delivered cargo item) is dropped
with its extras. A record Abyssal creates has no extras.

### 12.3 Order when writing

- Elements and attributes that exist in the source keep their source order. Extras go
  back to their anchors.
- New attributes of an existing element are appended after the existing ones, in the
  original's write order (§5 tables). Attributes the original would not write in the
  current state are removed (e.g. `lastcontrolled` once false, `hull` when the
  character is not in a hull).
- New elements and all elements of a newly created record follow the original's write
  order (§5 tables).
- Consequence: re-writing an unchanged 1.15.40.0 save reproduces its session document
  byte for byte (§13 test R2), and a fresh Abyssal save has the original's layout.

### 12.4 Value text

- An attribute whose value Abyssal did not change is written with its **source text**
  (so `1`, `1.0`, `True`, `true` all survive as they were).
- A changed or new value is formatted by §4.3, using the X or S path the original uses
  for that attribute.
- Strings are written as Unicode text; invalid XML characters are stripped as in §4.1
  (with a warning) before writing.

### 12.5 Legacy forms

Legacy forms of §9.3 are migrated on write exactly as the original does: `pets` is
written as `creatures`, `gamemode` as `SinglePlayerCampaign`, a direct
`pendingupgrades` as `upgrademanager/PendingUpgrades`, `money` is not written (the
`Wallet` carries the balance), `activeorders` is not written, `gender`/`headspriteid`
are folded into `tags`. Only genuinely unknown data is preserved (§12.2).

### 12.6 Version stamps written

- Root `version`, regenerated sub `gameversion`, map `version`, `Talents/@version`:
  the **higher** of the target version and the version the data was loaded with (for
  the root: the loaded root `version`; for a regenerated sub: that sub's loaded
  `gameversion`). For saves of the target version or older this equals the original's
  behaviour (it writes its own version); for newer saves it prevents a newer original
  from applying its legacy upgrades a second time to values Abyssal did not upgrade.
- The rule above applies only to data that Abyssal loaded through its own migrating
  loaders (items through the item loader with the `<Upgrade gameversion>` rules of §9.4,
  talents with their migrations). Data that passes through unchanged and unmigrated
  keeps the stamp it was loaded with: a pure read → write (tools, test U1) writes every
  stamp as loaded, and the opaque `map` (§5.11) always keeps its own `version` until the
  map model exists. Otherwise the original would skip its migrations for that data on
  the next load. Proven by real data: the save on this machine is `1.13.4.0`, and the
  install has prefab `<Upgrade gameversion="1.15.1.0">` … `"1.15.34.1"` elements that
  apply to items written by 1.13.4.0. A crew member without a live character writes
  its stored inventory back unchanged (§5.9) under the regenerated root `version`;
  that inventory must therefore have gone through the item loader once (the sim's
  load of the campaign does this), or the root keeps the loaded stamp.
- The last save version (§9.4) is tracked exactly like the original, including the
  on-load exception.
- `savetime`: Unix seconds (the original's current writer form), never the tagged
  form.

### 12.7 Submarine entries

- Owned submarines that Abyssal did not load or change: their entry bytes are written
  back **unchanged** (the original would re-compress them with `name` moved last and
  without `previewimage`; both load identically).
- The current submarine, when regenerated (§6.3): written by the submarine writer from
  the live world, with the per-entity lossless rules (each entity element starts from
  its source element; known values updated, extras kept; new entities fresh; removed
  ones dropped), and the header of §6.3. The submarine writer's per-entity rules belong
  to `submarine-format.md` (writer section, to be added); this spec only requires §6.
- Character-held items are never written into a submarine entry (§6.3).
- Unknown archive entries (§3.3) are written back unchanged, after Abyssal's own
  entries; an unknown entry whose name equals one Abyssal writes is replaced.
- Entry order Abyssal writes: submarine entries (current first, then owned in list
  order), then `gamesession.xml`, then unknown entries in source order.
- Compression: one gzip member, default level, header bytes as observed (§3.1: mtime
  0, OS byte 3); the original accepts any valid stream.

### 12.8 Entity id references

Whenever Abyssal regenerates the current submarine, every id reference of §6.4 is
regenerated from live state with the ids written in that same file; such references
are never copied verbatim from the source save. (Character `orders` are therefore
always regenerated for live characters, like the original.)

### 12.9 Files on disk

- Never write into the game install. Saves loaded from the legacy `Data/Saves` folder
  inside the install are handled per §16 item 1.
- No temp folder: Abyssal builds the archive in memory and never creates, clears or
  deletes the original's `temp` folder (the original may be running).
- Backup before overwriting, with the original's name and index rule (§8.4) and the
  hidden attribute on Windows (`AGENTS.md` §5.1).
- Atomic replace: write to `.<save name>.save.abyssal-tmp` in the same folder, flush
  it to disk, then rename it over *P*. The temporary name starts with a dot and does
  not match `*.save` or `.<name>.save.bk*`, so neither game lists it; a leftover one
  from a crash is deleted on the next save of that name. The result on disk equals the
  original's.
- On-load saves skip the backup as the original does.
- Abyssal writes no data of its own into a save (no extra elements, attributes or
  entries). Any future need goes through an ADR.

### 12.10 When Abyssal saves

Exactly the triggers of §8.1 with the state changes of §8.2, so that the backup
history and the save's content match what the original would have produced.

### 12.11 Implementation status (Abyssal, 2026-12-21)

`crates/abyssal-formats/src/save/` (`write.rs` container writer, backups and atomic
replace; `session/` the document model; `archive.rs` whole saves) and
`crates/abyssal-xml/src/lossless.rs` (byte-exact XML), `format.rs` (value text paths).
Done: §3 writer, §4, §5 (the `map` element is `abyssal-world`'s `map/save.rs`; its `missions`
are typed records since 2026-12-22, `missions.md` §8), §8.4 index rule, §9.3, §12.1–§12.7, §12.9; tests
C1–C4, D1–D7, R1–R4, R6, F1–F3, U1, U2. Not yet:

- §12.7 regeneration of the current submarine: done as the lossless edit of
  `submarine-format.md` §4.9 (`abyssal-world/src/campaign/capture.rs`), also for triggers
  2 and 4; §4.10 there compares every element. §12.8: orders and `Character/@hull` use the id maps
  of the regenerated documents, one for each submarine. Test R5 still open (needs the original's output for comparison).
- §12.10: trigger 1 (on-load save) is written by the round build; trigger 2 (round end
  with success, after the map effects and world steps) and trigger 4 (save and quit)
  capture the live round (crew health, inventories with their item elements, skills,
  experience, last controlled; dead crew leave the crew) and write through the save
  writer thread with a backup, trigger 3 (campaign end) likewise (`campaign/ending.rs`). Orders
  (`campaign/orders.rs`), `hull` and `crewlistindex` are captured since 2026-12-22; creatures by
  `campaign/creatures.rs`. The root keeps the version it was loaded with: members on the bench
  still have items nobody has brought up to date, and the original's upgrades set values, so doing
  them twice does no harm. Tests: `tests/campaign_rounds.rs` (round-end save loads; load → ticks
  → save and quit → load keeps crew, skills, inventories, wallet), install test
  `round_install::the_users_campaign_continues_into_the_next_round` (a copy of the user's
  save).
- Multiplayer saves (`net-campaign.md` §15) since 2026-12-25: both kinds of campaign elements, the players'
  characters (`session/players.rs`), their backups.
- §8.4 hidden attribute on Windows (needs a Windows file-attribute call).
- §16 item 1 (legacy `Data/Saves`): the writer takes any path; choosing the save folder
  path belongs to the hook.

### 12.12 What a round changes in the session document

| Element | What the original writes from the round | Abyssal |
|---|---|---|
| root, campaign element | §5.1, §5.2 | state (session, `campaign-map.md`, `store.md`, `events.md`) |
| `Character` | name, experience, points, talents, stats, skills, `startitemsgiven`, `crewlistindex`, `lastcontrolled`, `hull` | state |
| | salary, personality, head, `npcsetid`, `lastrewarddistribution`, `permanentlydead`, … | kept (cannot change in single player) |
| `inventory` | every item with all its components | state; unknown items kept (§12.2) |
| `health` | afflictions, severed joints | state |
| `orders` | current orders | state; kept while the order definitions are not loaded |
| `creatures` | §5.8 | state; `controllerid` is 0 (no controller matches after loading, §5.8) |
| dead crew | removed | removed |
| `activeorders` | not written | dropped |

## 13. Test plan

Fixtures are hand-written (`crates/abyssal-formats/tests/fixtures/`), minimal, made
from scratch; `.save` fixtures are built by the test from hand-written XML and the
container writer, never committed as copies of real saves.

Container:

- C1: write → read of a hand-made archive with two entries (one `.sub`, one session);
  names, lengths, contents equal; name length bytes `n 00 00 00`.
- C2: a name of 255 code units is written; 256 is refused with an error, no file
  touched.
- C3: reader errors of `save-list.md` §2.2 (bad lengths, truncation, `:` in a name,
  `../` names) are reported, never panic; duplicate names: last wins.
- C4: gzip header bytes as §3.1; the output inflates with a standard gzip tool.

Document (hand-written `gamesession.xml` fixtures, a few characters each):

- D1 minimal valid session: root with the §5.1 attributes, one owned sub, empty
  `permadeaths`, a campaign element with `campaignsettings`, `stats`, `eventmanager`,
  `eventlog`, `creatures`, `crew` (one character with job, skills, talents,
  inventory with a nested container, health with limb and non-limb afflictions,
  orders), `Metadata` (one value of each vanilla type including
  `reputation.faction.x` and `upgrade.a.b`), a tiny `map`, `cargo`, `upgrademanager`,
  `Wallet`. Parse, check every value.
- D2 value formats: X vs S booleans, float text incl. `1E-05`, `INF`/`Infinity`,
  negative zero, double `totalplaytime`, colours, vectors, lists.
- D3 name case: `ownedsubmarines` in another case is not found; `Metadata`/`DATA`
  found; creature `Health` in another case not loaded (§4.4).
- D4 legacy forms of §9.3 load and are written in the current form.
- D5 Metadata edge cases: empty value dropped with an error; unknown type reported.
- D6 `rewarddistribution="150"` loads as 150; `balance` above the maximum is clamped.
- D7 `savedstatvalue` without identifier skips the rest of that character's loading
  (later children, `refundpoints`, `lastrewarddistribution`).

Round trip:

- R1 unknown data: a fixture with unknown root attribute, unknown root child, unknown
  campaign child (as a plugin would add), unknown attribute on `Character` and on an
  inventory `Item`, unknown `.sub`-unrelated archive entry: read → write → read keeps
  all of them in place (§12.2, §12.3).
- R2 no-op: read → write with no state change gives a byte-identical session document
  (same BOM, declaration, indentation, line breaks, attribute order, value text) and
  byte-identical unchanged sub entries.
- R3 change: change the wallet balance, a skill level and an affliction strength;
  only those attribute texts change.
- R4 unresolved records: an inventory item and an affliction with unknown identifiers
  survive a round trip; the item is dropped once its slot is filled (warning).
- R5 entity references: after regenerating a small hand-made submarine, `orders`
  `targetid` and `Character/@hull` refer to ids present in the written `.sub`.
- R6 version stamps: loaded `1.13.4.0` → written `1.15.40.0`; loaded `1.16.0.0` →
  written `1.16.0.0` (§12.6).

Files:

- F1 backups: index choice of §8.4 for 0, 1, 2 backups, a taken next index, 3 backups
  with different save times; Windows hidden attribute (Windows CI only).
- F2 atomic write: an injected failure before the rename leaves *P* unchanged and the
  backup present; a leftover `.…abyssal-tmp` is removed by the next save.
- F3 nothing is written outside the given folder; no `temp` folder is created.

Install and user saves (`#[ignore]`, read-only on the source):

- U1 `ABYSSAL_SAVE_DIR=…`: for every `.save` and backup in the folder, copy it into a
  fresh temp directory, read it, write it to another temp path, read that back, and
  compare (session documents semantically equal: same element tree, same attribute
  sets and values, whitespace-only text ignored; sub entries byte-equal or, if
  regenerated, semantically equal after inflation). The source folder is never opened
  for writing; the test asserts the source files' size and modification time are
  unchanged afterwards.
- U2 with `ABYSSAL_GAME_DIR`: load the user save copy fully (campaign model, subs
  against the install's prefabs), report unresolved and malformed records, expect
  none for a vanilla save.

Parity with the original (`abyssal-parity`, needs the running game; see §15):

- P1 load an Abyssal-written save (from U1's output, under a test name in a separate
  save folder set via `savepath`) in 1.15.40.0: no console errors; probe dump of money,
  crew, skills, afflictions, inventories, owned subs, map position, metadata equals
  Abyssal's model.
- P2 the original saves that campaign again (save-and-quit at the outpost); Abyssal
  loads the result; the models are equal.

## 14. Observed real save (this machine)

Inflated in the scratchpad (nothing copied into the repository): the single-player
save in `~/.local/share/Daedalic Entertainment GmbH/Barotrauma/` (Cyrillic file name)
and its backup `.…save.bk0`.

- Container and header as in `save-list.md` §2.11; two entries (one `.sub`, then
  `gamesession.xml`).
- Session document: BOM, declaration, LF, two-space indent, ` />` for empty elements,
  no trailing line break, no text nodes, no character references except `&quot;`
  inside the sub file.
- Written by 1.13.4.0 (§10): `version`, `Talents/@version` and map `version` all
  `1.13.4.0`. Three crew members, each with job (five skills), empty
  `savedstatvalues`, empty `Talents`, inventory (nested containers), health (six
  `LimbHealth`, no afflictions), empty `orders`; `crew/activeorders` present and
  empty; `pets` empty; one `Metadata/Data` (an event flag, `System.Boolean`,
  `False`); map with 119 locations and 180 connections; empty `cargo`; empty
  `PendingUpgrades`; `Wallet` balance 1000.
- Booleans: `true`/`false` on typed attributes, `True`/`False` on serialized
  properties (both in the same document), matching §4.3.
- Sub entry: no declaration, no BOM, LF; root attributes in the §6.3 order with
  `name` last; `description` and structure `name` texts are Russian (localized text
  written at save time).

## 15. UNVERIFIED (checks with the running game)

All checks use a copy of a save under a new name in a separate folder (set `savepath`
in a test config); never the player's own save.

1. Windows output: CR LF line breaks in the session document and sub entries; gzip OS
   byte. Check: make a save with the Windows build, inflate, inspect.
2. Entry order with two or more owned submarines. Check: buy a second submarine, save,
   list the entries.
3. Home & Harbor plugin data in the campaign and location elements. Check: save with
   the DLC enabled, diff element names against a save without it.
4. Unknown root/campaign children and unknown attributes are ignored without error by
   1.15.40.0. Check: add them to a copy (test R1 output), load in the original, watch
   the console.
5. Missing current submarine entry: how the load fails. Check: remove the entry from a
   copy, load.
6. 1.15.40.0's full output layout (§5 tables, §10). Check: load a copy of the 1.13.4.0
   save in 1.15.40.0, save-and-quit, compare with §5.
7. Attribute escaping of `>`, tab and line breaks (§4.1). Check: rename a crew member
   to a name containing `>` (in-game rename), save, inspect.
8. A controller selected by a saved creature is not reselected after a reload (§5.8).
   Check: leave a pet in a controller, save-and-quit, reload.
9. The `remove stolen items` flag has no effect when saving inventories (§5.9.4).
   Check: save while holding an outpost item outside the outpost.
10. macOS default folder (`save-list.md` §1.1).

## 16. Decisions for the user

**Decided 2026-12-21 by the coordinator on the user's standing instruction:** item 1, the
proposal (save to the configured save folder under the same name, tell the player once,
switch the session's save path); item 2, the proposal (keep unresolved records verbatim).

1. **Saves in the legacy `Data/Saves` folder inside the game install.** The original
   writes them back in place; Abyssal must not write into the install (`AGENTS.md`
   §5). Proposal: such a save is saved to the configured save folder under the same
   file name (made unique as in §2.3 if taken), the player is told once, and the
   session's save path switches to it. Alternative: load such saves read-only (no
   saving).
2. **Unresolved records** (content of disabled or removed mods, §12.2 class 2). The
   original drops them on its next save. Proposal: Abyssal keeps them verbatim
   (lossless, `ARCHITECTURE.md` §6.2), so re-enabling the mod restores them.
   Alternative: drop them like the original (identical saves, but data is lost).

## 17. Ledger notes (to apply)

- `ledger/utils.toml`, `Barotrauma/BarotraumaShared/SharedSource/Utils/SaveUtil.cs`:
  notes += "Writer side, save sequence, backup index choice, temp folder:
  docs/specs/save-format.md §3, §8, §12.9." Status stays `implemented` (reader); the
  writer is todo.
- `ledger/utils.toml`, `…/Utils/SafeIO.cs`: notes += "Document saving form and
  invalid-character stripping: save-format.md §4.1."
- `ledger/serialization.toml`, `…/Serialization/XMLExtensions.cs`: notes += "Value
  text paths X/S: save-format.md §4.3."
- `ledger/gamesession.toml`, status `todo` → `studying`, spec
  `docs/specs/save-format.md`:
  - `…/SharedSource/GameSession/GameSession.cs` (§5.1, §7, §9)
  - `…/SharedSource/GameSession/GameModes/CampaignMode.cs` (§5.2, §5.4, §5.8, §8.2)
  - `…/SharedSource/GameSession/GameModes/CampaignSettings.cs` (§5.3)
  - `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameModes/SinglePlayerCampaign.cs`
    (§5.2, §8.1)
  - `Barotrauma/BarotraumaClient/ClientSource/GameSession/CrewManager.cs` and
    `…/SharedSource/GameSession/CrewManager.cs` (§5.9)
  - `…/SharedSource/GameSession/Data/CampaignMetadata.cs`, `Data/Reputation.cs`,
    `Data/Factions.cs`, `Data/Wallet.cs` (§5.10, §5.14)
  - `…/SharedSource/GameSession/CargoManager.cs` (§5.12),
    `…/SharedSource/GameSession/UpgradeManager.cs` (§5.13)
- `ledger/events.toml`: `…/Events/EventManager.cs` and `…/Events/EventLog.cs`: notes
  += "Save elements: save-format.md §5.5, §5.6."
- `ledger/characters.toml`: `…/Characters/CharacterInfo.cs` (§5.9.1–§5.9.3, §5.9.6),
  `…/Characters/Jobs/Job.cs` (§5.9.2), `…/Characters/Health/CharacterHealth.cs`
  (§5.9.5), `…/Characters/Character.cs` (inventory save §5.9.4, creatures §5.8): notes
  += the section numbers.
- `ledger/map.toml`: `…/Map/SubmarineInfo.cs` and `…/Map/Submarine.cs`: notes +=
  "Submarine files in saves, header at save time, excluded entities: save-format.md
  §6." `…/Map/Map/Map.cs`: notes += "Boundary of the map element:
  save-format.md §5.11 (details campaign-map.md)."
- `ledger/plugins.toml`, `…/Plugins/Services/HookDelegates.cs`: notes += "Campaign
  and location save hooks: data kept verbatim by Abyssal (save-format.md §5.15)."
- `HANDOFF.md` next steps: add "submarine writer section in `submarine-format.md`
  (per-entity lossless save rules), needed by save-format.md §12.7" and the two
  decisions of §16.

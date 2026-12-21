# Sub editor, part 6: saving submarine files (behaviour spec)

Part 6 of the sub editor spec; index: `docs/specs/sub-editor/README.md`. Covers what happens
after the save dialog's checks hand over (`05-sub-info-and-load.md` §7): the light limits and
file-name checks, the choice of target package, folder and file name, the content file type,
the `filelist.xml` rewrite, writing the `.sub` file, the validation warnings shown after
saving, the state of the editor afterwards, the preview image capture and encoding, the
complete `.sub` document **as written** (gzip, text form, root header per submarine type,
entity order, every entity element, value formatting, attribute order), round-trip rules for
data the writer does not know, and the autosave files (timer, file names, index file,
rotation, the "Autosaved" label).

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Not here** (owned elsewhere, linked): the save and load dialogs, the target package list,
the preview Create/Browse buttons, the dialog-side checks (name missing, duplicate file name,
undefined class prompt) and the autosave list in the load dialog (`05-sub-info-and-load.md`);
the top bar, the master key table, entering/leaving the editor and creating the autosave
folder and index (`01-screen.md`); reading `.sub` files, ids and remapping
(`submarine-format.md`); the header as read (`campaign-setup.md` §2.1); the save-file
container and text conventions (`save-format.md` §3, §4); per-component property tables
(component specs, e.g. `misc-item-components.md` §1.2, `signals.md` §12, `power.md`,
`signal-components.md`); circuit box element (`circuit-box.md` §9.1); package files as read
(`content-packages.md` §1–§2); `config_player.xml` (`settings.md` §8).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source. "Observed" = checked against the install's data (301 `.sub` files under `game/`, 179
of them written by 1.15.x; `Submarines/.AutoSaves/autosaves.xml` written by the Windows build
on this machine). Terms defined here: **target package** (the package the sub is saved into),
**save path** (the `.sub` path, relative to the working directory = the game folder),
**package file** (`filelist.xml`), **header** (the root attributes), **property attributes**
(attributes produced from an entity's serializable properties, §5.5), **X text / S text**
(value formatting paths of `save-format.md` §4.3).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `C/Screens/SubEditorScreen.cs` (lines 1715–2299: autosave timer, autosave writer, autosave
  label, save procedure, package reload, file type per sub type, target path rules; 2300–2330
  and 3370–3605: quick save entry and the target package list; 3225–3300: preview buttons;
  1530–1714: editor entry steps that touch autosave/preview; 4040–4180: autosave list and
  loading; 6215–6240: Ctrl+S; 6872–7008: image capture; constants `MaxLights`,
  `MaxShadowCastingLights`, `MaxItems`, `MaxStructures`, preview size)
- `C/Map/Submarine.cs` (validation warnings, light counting)
- `S/Map/Submarine.cs` (header writer, entity selection and order, save-as, dimensions,
  cargo containers, fuel check)
- `S/Map/SubmarineInfo.cs`, `C/Map/SubmarineInfo.cs` (copying header data, writing the file,
  `name`/`previewimage` handling, preview decoding, saved-sub list refresh, remote storage
  flag)
- `S/Map/SubmarineBody.cs` (where `dimensions` comes from)
- `S/Map/Outposts/OutpostModuleInfo.cs`, `S/Map/Outposts/ExtraSubmarineInfo.cs`
  (type-specific header data)
- `S/Map/MapEntity.cs` (linked-entity attribute, map entity properties)
- `S/Map/Structure.cs`, `S/Map/Hull.cs`, `S/Map/Gap.cs`, `S/Map/WayPoint.cs`,
  `S/Map/LinkedSubmarine.cs` (entity writers)
- `S/Items/Item.cs` (item writer, `Tags` property), `S/Items/RelatedItem.cs`
  (`requireditem`), `S/Items/ItemStatManager.cs` (`itemstats`), `S/Upgrades/Upgrade.cs`
  (`Upgrade` element)
- `S/Items/Components/ItemComponent.cs`, `ItemContainer.cs`, `Signal/ConnectionPanel.cs`,
  `Signal/Connection.cs`, `Signal/Wire.cs`, `Holdable/Holdable.cs`, `Machines/Engine.cs`,
  `Machines/Controller.cs`, `Machines/Fabricator.cs`, `Machines/OxygenGenerator.cs`,
  `Power/PowerDistributor.cs`, `Power/Powered.cs`, `Signal/CustomInterface.cs`,
  `Signal/WifiComponent.cs`, `Signal/Terminal.cs`, `Signal/MotionSensor.cs`, `Wearable.cs`,
  `Growable.cs`, `SwappableProsthetic.cs`, `Signal/CircuitBox.cs` (component writers)
- `C/Items/Components/LightComponent.cs` (light limit predicates)
- `S/Items/ContainerTagPrefab.cs` (container tag warning)
- `S/Serialization/SerializableProperty/SerializableProperty.cs` (property writing rule and
  formats), `S/Serialization/XMLExtensions.cs` (value-to-text, default comparison, invalid
  character stripping, colour parsing), `S/Serialization/Editable/ConditionallyEditable.cs`
- `S/Utils/SaveUtil.cs` (gzip writer), `S/Utils/SafeIO.cs` (XML file writer, invalid file
  name characters), `S/Utils/ToolBox.cs` (path clean-up)
- `C/ContentManagement/ContentPackage/ModProject.cs` (package file writer),
  `S/ContentManagement/ContentPackage/ContentPackage.cs` (package reload, local package
  colour, constants), `S/ContentManagement/ContentPath.cs` (`%ModDir%`)
- `S/Settings/GameSettings.cs` (autosave defaults), `C/GUI/GUIComponent.cs` (fade-out),
  `C/GUI/GUI.cs` (HUD messages), `C/GUI/GUIMessageBox.cs` (default button),
  `C/Utils/TextureLoader.cs`, `S/Steam/RemoteStorageHelper.cs`
- `Libraries/XNATypes/Color.cs`, `Libraries/XNATypes/Vector2.cs` (debug text forms)
- Install: all `.sub` files (gzip header bytes, text form, header attribute order per type,
  entity attribute order, escapes, preview images: size, PNG layout, background colour),
  `Content/Texts/English/*.xml` (text keys), `Content/UI/style.xml` (`TextColorBright`),
  `Content/Items/Command/command.xml` (prefab tag order example),
  `Submarines/.AutoSaves/autosaves.xml`; reference repo `Barotrauma/BarotraumaShared/LocalMods/*/filelist.xml`
  (older game-written package files).

---

## 1. Overview

A save writes two files, in this order: the target package's `filelist.xml` (§2.5), then
the `.sub` file (§2.6, §5). After that it runs the validation report (§3), shows the "saved"
HUD message, refreshes packages and the saved-sub list, and updates the editor's header
(§2.7). Autosaves (§7) write only a `.sub` file into a private folder and an index file;
they never touch packages.

Entry points:

| Entry | Effect |
|---|---|
| Save button of the save dialog | `05-sub-info-and-load.md` §7 steps 1–5, then §2.2 below. |
| Quick save: Ctrl+Shift+S | Builds the save dialog and, if the top bar's sub name is not the "unnamed" text (`unspecifiedsubfilename`), immediately presses Save with the dialog's default target (the first row of the target list: the owning local package if any, else "create new local package"; `05-sub-info-and-load.md` §6.3). Otherwise only opens the dialog. Condition: Ctrl held and no entity drag in progress (`01-screen.md` key table). |
| Autosave timer | §7. |

## 2. The save procedure

### 2.1 Inputs

- **Name**: the save dialog's name box text.
- **Target**: a local package (a `LocalMods` package, regular or core), or "none" = create
  a new local package. Release builds offer no other targets: the vanilla core package, DLC
  packages and Workshop packages are never in the list (they are offered only in debug
  builds of the original, and saving to the vanilla package throws "Cannot save to Vanilla
  package" in release). To change a Workshop sub the user saves it as a new local package
  or copies the mod to local first (`workshop-menu.md` §9.4).
- **Header and entities** of the edited sub (`05-sub-info-and-load.md` §9).

### 2.2 File-level checks (in order; each refusal ends the save)

| # | Condition | Result |
|---|---|---|
| 1 | Debug drawing off **and** light count > **600** (§2.2.1) | Message box `error` / `subeditor.lightcounterror` with `[max]` = 600. Refused. |
| 2 | Debug drawing off **and** shadow-casting light count > **100** | Message box `error` / `subeditor.shadowcastinglightcounterror` with `[max]` = 100. Refused. |
| 3 | Name empty or whitespace | HUD message `SubNameMissingWarning`, red (normally caught earlier by the dialog). Refused. |
| 4 | Name contains a character of the cross-platform invalid set: `"` `<` `>` `\|` `:` `*` `?` `\` `/` and code points 0–31 | HUD message `SubNameIllegalCharsWarning` with `[illegalchar]` = one offending character, red. Refused. |
| 5 | — | Name := name with surrounding whitespace trimmed. Continue with §2.3. |

The dialog is closed whatever the outcome (`05-sub-info-and-load.md` §7 step 5). Debug
drawing is the `debugdraw` console toggle (`debug-console.md`); with it on, the light limits
are not enforced.

#### 2.2.1 Light counts

Counted over every item that is not inside any inventory (container or character), over
each of its light components:

- **counts as a light** when the light colour's alpha > 0 **and** the range ≥ 1;
- **counts as shadow-casting** when it counts as a light **and** casts shadows **and** is not
  drawn behind subs.

The same counts feed the top bar counters (`01-screen.md`) and the 75 % warnings of §3.

### 2.3 Target folder and file name

Let *N* = the trimmed name, *F* = `N.sub`, *L* = `LocalMods/N` (`LocalMods` relative to the
working directory, i.e. inside the game folder).

**New local package** (target "none"):

1. If `L/F` already exists as a file → message box `warning` /
   `subeditor.packagealreadyexists` with `[name]` = *N*. Refused.
   Note: only the `.sub` file is checked; an existing folder *L* holding another package
   whose sub has a different name is **not** detected, and its `filelist.xml` is then
   overwritten by step 2 (derived; data loss, Decision 4).
2. Package file := a fresh one named *N* (§2.5.2) listing `%ModDir%/F` with the content type
   of §2.4; write it to `L/filelist.xml` (the folder is created), then write the sub to
   `L/F` (§2.6).

**Existing local package** *P* (package folder *D*, package file `D/filelist.xml`):

1. **Same file**: if *P* already lists a file whose path equals the edited sub's current
   file path (path equality of `content-packages.md` §4.3) **and** whose file name is
   exactly *F* (case-sensitive), the save path is that
   current file path. Save (§2.5.1, §2.6). (Saving under an unchanged name overwrites the
   loaded file in place, wherever inside *P* it lives.)
2. Otherwise look for a **same-type sub** of *P*: the first entry of the saved-sub list (all
   known subs, sorted by file path) whose type equals the edited sub's type and whose path is
   one of *P*'s submarine files (any sub content type). If found, let *R* = its folder
   relative to the folder of *P*'s package file:
   - *R* = `.` → save into the package root (step 3);
   - else a message box (no header) `subeditor.saveinexistingfolderprompt` with
     `[folder]` = *R*, buttons `subeditor.saveinexistingfolderprompt.yes` (with
     `[folder]`) and `subeditor.saveinexistingfolderprompt.no` ("Save in root"). First
     button → save path `R/F` inside *D*; second → root. Both continue with step 3's
     duplicate check. Closing the box otherwise saves nothing.
   If none is found → root.
3. **Duplicate check**: save path := `D/<chosen relative path>`. If that file exists, a message
   box `warning` / `subeditor.duplicatesubinpackage` with `yes`/`no` appears, **but the save
   proceeds immediately anyway** (derived: the original does not wait for the answer); `yes`
   saves a second time, `no` only closes the box. So an existing file is always overwritten.
   Abyssal: Decision 3.

Paths are cleaned (backslashes → `/`, repeated `/` collapsed; on non-Windows builds the
file-name case is corrected against the disk, `content-packages.md` §4.2) before use.

### 2.4 Content file type per submarine type

| Sub type | Content type (package file element name, `content-packages.md` §2.1) |
|---|---|
| `Player` | `Submarine` |
| `Outpost` | `Outpost` |
| `OutpostModule`, `Ruin` | `OutpostModule` |
| `Wreck` | `Wreck` |
| `BeaconStation` | `BeaconStation` |
| `AIControlled` | `NonPlayerSubmarine` |

### 2.5 The package file (`filelist.xml`)

#### 2.5.1 Updating the entry list

The writer starts from the package as currently loaded (not from the file text) and adds the
saved file:

1. The new entry's path is the save path made package-relative: when the save path starts
   with *D* (the folder of the package file), it becomes `%ModDir%/` + the rest, with
   repeated slashes collapsed (so `LocalMods/P/X.sub` → `%ModDir%/X.sub`).
2. An exact match (same content type, same path text) never occurs because of a doubled
   slash in the comparison (derived quirk), so the writer always looks for an entry of the
   **same content type** whose cleaned path equals the new path **ignoring case**. If found:
   the file that entry points to (with `%ModDir%` replaced by *D*) is **deleted from disk**,
   the entry is removed, and the new entry is added **into the same file group** as the old
   one (or at the end of the top-level files if it was top-level). The sub is written right
   after, so re-saving in place just recreates the file; an entry whose file name differs
   only in case is replaced by the new spelling.
3. No match → the new entry is appended at the end of the top-level files. Consequences
   (derived): changing the sub's type and saving under the same name adds a second entry
   for the same file with the new type (the old entry stays); an old entry written without
   `%ModDir%` (e.g. `LocalMods/P/X.sub`) is not matched and the file ends up listed twice.
4. Renaming a sub (saving under a new name) leaves the old file and its entry in place.

#### 2.5.2 Document written

Root element `contentpackage`. Attributes in this order:

| Attribute | Value | When |
|---|---|---|
| `name` | Package name with the invalid file-name characters of §2.2 removed (existing package: its name, so a name such as `A: B` becomes `A B`; new package: *N*) | always |
| `modversion` | New package: `1.0.0`. Existing: its mod version **incremented** (§2.5.3) | only if not empty |
| `corepackage` | `True` / `False` (S text) | always |
| `steamworkshopid` | the package's Workshop id | only if the package has one |
| `gameversion` | the running game's version (`1.15.40.0`) | always |
| `altnames` | alt names joined with `,` | only if any |
| `expectedhash`, `installtime` | — | never: both are discarded when a file is added |
| `AccentColor` | the package's accent colour in the colour debug text `{R:r G:g B:b A:a}`: new package `{R:0 G:0 B:0 A:0}`; existing local package `{R:255 G:255 B:255 A:255}` (`TextColorBright`) | always (attribute name exactly `AccentColor`; read back case-insensitively as `accentcolor`, `xml-reading.md` §4) |
| `steamappid` | the package's Steam DLC app id | only if set |

Children in this order: every `Dependency` (attributes `identifier`, `names` (`,`-joined),
`ids` (`,`-joined), `SteamAppIds` (`,`-joined), `isoptional` and `order` (S text)), then every
`FileGroup` (its `Conditional` children with `dependencies` (`,`-joined) and `operator`, then
its file entries), then the top-level file entries. A file entry is an element named after
its content type with one attribute `file` = the path as written in the source (raw text,
`%ModDir%` kept). Entries the package failed to load (unknown or legacy content types,
missing `file`) are **not** in the loaded package and are therefore **dropped**; so are
comments, unknown root attributes and `modicon`, `requiresfreshsave`,
`checksteamappownership` (derived; Decision 5).

Text form (generic XML file writer, observed for game-written files): UTF-8 **with BOM**,
declaration `<?xml version="1.0" encoding="utf-8"?>`, line break, two-space indentation,
self-closing ` />`, platform line break (CR LF on Windows, observed in `autosaves.xml`; LF
on Linux, `workshop-menu.md`), no line break after the root end tag, attribute values
cleaned of XML-invalid characters (`save-format.md` §4.1). The folder is created if
missing. Errors writing it are reported like any save exception (`05-sub-info-and-load.md`
§7 step 5).

Example (new package `Nautilus`, Player sub, Windows):

```text
<?xml version="1.0" encoding="utf-8"?>
<contentpackage name="Nautilus" modversion="1.0.0" corepackage="False" gameversion="1.15.40.0" AccentColor="{R:0 G:0 B:0 A:0}">
  <Submarine file="%ModDir%/Nautilus.sub" />
</contentpackage>
```

#### 2.5.3 Mod version increment

Take the longest run of decimal digits at the end of the string, **excluding the first
character** of the string; if that run is empty or does not parse as a 32-bit integer, the
version is unchanged; otherwise it is replaced by its value + 1 (no leading zeros kept).
Examples: `1.0.0` → `1.0.1`; `1.0.9` → `1.0.10`; `2.0` → `2.1`; `v7` → `v8`; `19` → `110`
(first digit never counts); `5` → `5`; `beta` → `beta`; `1.0.007` → `1.0.8`; empty →
empty (and the attribute is omitted).

### 2.6 Writing the `.sub` file

1. A new header is built from the edited sub (all header values copied; file path := the save
   path; **name := the save path's file name without extension**, i.e. *N*). It replaces the
   edited sub's header (§2.7). The old header's preview image moves to the new one.
2. The document is generated (§5.3–§5.11) and written (§5.1). The preview image (§4) is
   attached only when the sub type is `Player` and the dialog shows an image whose PNG
   encoding succeeded; a PNG encoding failure logs "Saving the preview image of the
   submarine "<name>" failed." and the file is written without `previewimage`. Outpost
   modules never get one (the dialog already cleared it, `05-sub-info-and-load.md` §7 step 3).
3. A write failure logs "Saving submarine "<path>" failed!" (console error). The procedure
   **continues anyway** (derived): the validation report, the green "saved" message and the
   refreshes still happen.

### 2.7 After writing

In this order:

1. **Validation report** (§3).
2. HUD message `SubSavedNotification` with `[filepath]` = the cleaned save path, green
   (plays the `UIMessage` sound unless the same text is already shown; lifetime
   clamp(length ÷ 5, 3, 10) s, `LargeFont`; `gui-layout.md`).
3. **New package only**: the local package list is rescanned; the first local package whose
   package file path starts with *L* (a prefix test, so `LocalMods/Foo` also matches
   `LocalMods/FooBar`; derived quirk) is **enabled** and the player config is saved
   (`settings.md` §8).
4. **Existing package only**: the package's submarine and item assembly files are reloaded
   from its package file and its hash recalculated (`content-hash.md`). If the package then
   has **no files at all**, its folder is **deleted recursively** and the package lists are
   refreshed (derived; reachable only if the entry could not be added).
5. The saved-sub list entry for the save path is re-read (lazily) and the list re-sorted by
   path. Subs of disabled packages are included until the next full refresh.
6. The edited sub's header gets the preview image of that re-read entry (decoded from the
   file just written; none for non-player types).
7. The linked-sub picker list is rebuilt (`04-hulls-gaps-waypoints.md`) and the top bar name
   label shows the new name (truncated, `01-screen.md`).
8. **Remote storage** (Steam Cloud): if the old header was flagged for cloud backup
   (`05-sub-info-and-load.md` §6.2), the new path is flagged and the file is uploaded to
   the cloud under its cleaned path, overwriting.

Editor state after a save (derived):

- The edited sub's header: name *N*, file path = save path, game version = running version,
  stored document = the generated document, `checkval` = the new value. Its content hash is
  **not** recomputed (it keeps the hash of the previously loaded file); the saved-sub list
  entry of step 5 has the right one.
- Entities, selection, undo history (`02-entity-editing.md`) and camera are untouched. There
  is no "unsaved changes" flag anywhere: the editor never warns about unsaved work except
  through the fixed texts of load/leave prompts (`05-sub-info-and-load.md`, `01-screen.md`).
- Side effects of document generation (§5.4): items without a submarine become part of the
  edited sub; pending item swaps are propagated; the header's low-fuel flag is updated.

## 3. Validation report (after saving)

Shown after every successful-or-not write of §2.6 (not after autosaves). Nothing here blocks
or undoes the save. The checks run **in this order**; each adds its text to a message list and
its warning type to a type list, unless that type is **suppressed** for this session (§3.2).
"Items", "hulls", "gaps", "waypoints" mean every such entity currently existing in the editor
(including items in containers and in the dummy character's inventory; `01-screen.md`).

| # | Type | Applies to | Condition | Text key (variables) |
|---|---|---|---|---|
| 1 | NoHulls | all | no hulls | `NoHullsWarning` |
| 2 | NoWaypoints | all except outpost modules whose module flags are all `hallwayvertical`/`hallwayhorizontal` (or empty) | no saved waypoint of spawn type exactly `Path` | `NoWaypointsWarning` |
| 3 | WaypointInLayer | all | any waypoint or spawn point with a non-empty layer (first one found) | `WaypointInLayerWarning` (`[layername]`) |
| 4 | WaterInHulls | all | any hull with water volume > 0 | `WaterInHullsWarning`; side effect: hulls are made visible and the "show hulls" toggle is ticked (`01-screen.md`) |
| 5 | NoSuitableBrainRooms | `Wreck` | no brain room candidate (`level-ruins-wrecks.md` §5.3) for a randomly picked wreck AI configuration with minimum size **204 × 204** | `NoSuitableBrainRoomsWarning` |
| 6 | NotEnoughContainers | all | some container tag (`Content/ContainerTags.xml`, prefab order) whose `category` matches the sub type (`Submarine`→Player, `AbandonedOutpost`/`Ruin`→OutpostModule, `Enemy`→AIControlled, otherwise the category must equal the type name) and `warnifless` (default true) has fewer items carrying the tag than `recommendedamount` (default 0) | `ContainerTagUI.CountWarning` with `[tags]` = lines `- <tag name>` (one line each, platform line break, at most 3; if more remain, one more line `upgradeuitooltip.moreindicator` with `[amount]` = remaining count) |
| 7 | DisconnectedVents | `Player` | any item with a vent component, no `LinkWithOtherVentsIdOrTag`, and no links at all (one message) | `DisconnectedVentsWarning` |
| 8 | LowOxygenOutputWarning | `Player` | for each oxygen generator item, for each hull reached by its linked vents: Σ flow < **700** (one person's consumption, `pumps-vents-oxygen.md`), where a vent's flow = generated amount × 100 × (vent hull volume ÷ total hull volume of all linked vents that are in a hull). One message per (generator, hull). | `LowOxygenOutputWarning` (`[roomname]` = hull display name) |
| 9 | NoHumanSpawnpoints | `Player` | no saved spawn point of type exactly `Human` | `NoHumanSpawnpointWarning` |
| 10 | NoCargoSpawnpoints | `Player` | no spawn point of type exactly `Cargo` | `NoCargoSpawnpointWarning` |
| 11 | NoBallastTag | `Player` | no item that has a pump component and the tag `ballast` | `NoBallastTagsWarning` |
| 12 | NoHiddenContainers | `Player` | no item tagged `hidden` | `NoHiddenContainersWarning` |
| 13 | TooLargeForEndGame | `Player` | header `dimensions` (§5.3) × 0.01 m: width > 80 or height > 32 | `TooLargeForEndGameWarning` |
| 14 | InsufficientFreeConnectionsWarning | `OutpostModule` | for each item with a power transfer component (junction box): *d* = its links to gaps or door items + items that link to it without being linked back; for each of its connections in order, if *d* + wires on that connection > that connection's max wires → message and stop checking this item | `InsufficientFreeConnectionsWarning` (`[doorcount]` = *d*, `[freeconnectioncount]` = max wires − wires) |
| 15 | NonLinkedGaps | all | any gap linked to no hull | `NonLinkedGapsWarning` |
| 16 | ItemCount | all | items > 0.75 × 5000 = **3750** | `subeditor.itemcountwarning` |
| 17 | StructureCount | all | (all map entities − items − hulls − waypoints − gaps) > 0.75 × 2000 = **1500** (linked-sub placeholders count) | `subeditor.structurecountwarning` |
| 18 | WallCount | all | structures whose prefab has a physics body > **1500** (the threshold uses the structure limit 2000, not the wall limit 500: quirk) | `subeditor.wallcountwarning` |
| 19 | LightCount | all | lights (§2.2.1) > **450** | `subeditor.lightcountwarning` |
| 20 | ShadowCastingLightCount | all | shadow-casting lights > **75** | `subeditor.shadowcastinglightswarning` |
| 21 | DisconnectedWaypointNetworks | all | starting from the first waypoint of type `Path` (list order) and following links between waypoints (any type) recursively, fewer `Path` waypoints were reached than exist | `subeditor.DisconnectedWaypointNetworksWarning` |

Check 5 draws from the unsynced random stream (`random.md`). Check 21's walk is recursive in
the original; Abyssal must use an explicit stack (deep waypoint chains).

### 3.1 Warnings box

If the message list is not empty: message box with header `Warning` and empty text, relative
size (0.25, 0), minimum size (650, 650) × GUI scale (integer scaling), default single button
"OK" (literal, Enter presses it; `gui-layout.md` §10.10). Its content:

1. a list box, relative (1.0, 0.75), holding one wrapped, non-focusable text block with all
   messages joined by a blank line (`\n\n`); the block's minimum height = its text height;
2. a tick box, relative (1.0, 0.33), text `editor.suppresswarnings` ("Suppress these warnings
   for this session."), unticked.

The box's height grows by the tick box's height. Pressing OK: if the tick box is ticked,
every warning type shown is added to the session's suppressed list; the box closes.

### 3.2 Suppression

The suppressed list is a plain in-memory list for the whole game session (all editor visits);
it is never written to disk and is emptied only by restarting the game.

### 3.3 Far-away entities

After the warnings box:

1. Every map entity farther than **20 000** units from the sub's origin whose item physics
   body exists but is disabled (wires, contained items) is moved to the sub's origin.
2. Then, if any map entity is still farther than 20 000 units (first in entity list order),
   a message box `Warning` / `FarAwayEntitiesWarning` with `Yes`/`No` opens (on top of the
   warnings box). `Yes` moves the editor camera to that entity's position and closes; `No`
   closes.

Both happen after the file was written, so they never affect the saved file.

### 3.4 Not checked

The original does not check, at save time: unconnected wires, items outside hulls, duplicate
names, price or crew values, entity ids (duplicates and removed entities are filtered while
writing, §5.4), or the required content packages.

## 4. Preview image

### 4.1 Which image is stored

- Only subs of type `Player` (shuttles included) store a preview; for every other type the
  dialog's preview buttons are disabled and nothing is written (`05-sub-info-and-load.md`
  §6.1).
- The image written is the one currently shown in the save dialog: a capture (§4.2), a
  browsed or dropped PNG/JPEG file, or the image decoded from the loaded file. It is
  re-encoded as PNG at **its own pixel size** (a browsed image is not resized; files larger
  than 2048 × 2048 = 4 194 304 **bytes** are refused by the dialog with
  `WorkshopItemPreviewImageTooLarge`, whose English text wrongly says 1 MB).
- A loaded sub's preview is therefore decoded and re-encoded on every save (pixels
  unchanged; PNG bytes may differ).

### 4.2 Capture ("Create")

Inputs: width *W* = **640**, height *H* = **368** (pixels, independent of resolution and GUI
scale).

1. The editor selection and highlighted entities are cleared (side effect).
2. Bounds *B* = the dimensions rectangle of the edited sub over **all** its map entities
   (not only hulls): skip hidden entities and items whose physics body is disabled (wires,
   contained items) unless they have a turret component; *B* = min/max over the remaining
   entity rects (rect left/right, rect top/bottom in the Y-up space); for turret items
   (except the first entity in the list: quirk) also extend by the rect edges shifted by
   2 × the transformed barrel position. Integer rectangle (truncated).
3. View centre *c* = the integer centre of *B*; scale *s* = min(*W* ÷ *B*.width, *H* ÷
   *B*.height). World point (x, y) maps to image pixel ((x − cₓ) · s + *W*/2,
   (−y + c_y) · s + *H*/2): the sub is fitted and centred, letterboxed on the other axis.
4. Render target *W* × *H*, 8-bit RGBA, no depth buffer, cleared to **(8, 13, 19, 255)**
   (observed in every vanilla preview's corner pixel).
5. Draw, as the **in-game** (non-editor) world pass draws them (`world-rendering.md`),
   sorted back to front by sprite depth, non-premultiplied alpha blending: the map entities'
   back pass, then their front pass (entities drawn over water), then wall damage overlays
   (depth-sorted, without the damage shader). Not drawn: lighting and the light map, water,
   line of sight, characters (the dummy character), particles, the grid, hulls, gaps,
   waypoints, linked-sub outlines, entities hidden in game or on a hidden layer, any editor
   overlay. Because the non-editor pass is used, the entity set is the world draw's culled
   list if one exists from an earlier visit to the game screen (e.g. after Test mode), else
   all map entities (derived; UNVERIFIED 5).
6. The render target is encoded to PNG; the dialog shows it and it becomes the header's
   preview image (not yet written: §2.6).

Observed vanilla previews: 640 × 368, 8-bit RGBA (colour type 6), not interlaced, chunks
`IHDR`, one `IDAT`, `IEND`, alpha 255 everywhere.

### 4.3 Encoding in the file

Root attribute `previewimage` = the PNG bytes in standard base64 (alphabet `A–Z a–z 0–9 + /`,
`=` padding, no line breaks), written **last** in the header (§5.3). Reading it back:
`campaign-setup.md` §2.1 (a decoding failure logs "Loading the preview image of the
submarine "<name>" failed. The file may be corrupted." and leaves no preview). Abyssal's PNG
encoder may produce different bytes than the original's; the decoded pixels must match.

## 5. The `.sub` document as written

### 5.1 Container and text

- **Gzip**: one member, deflate at the runtime's default ("optimal") level; header
  `1F 8B 08 00 00 00 00 00` + extra flags + OS byte. Observed: 284 vanilla files have extra
  flags 0 and OS byte `0A` (current Windows build), 17 older files `04 00`. Readers ignore
  both; Abyssal writes extra flags 0 and its platform's OS byte (`save-format.md` §3.1,
  `crates/abyssal-formats/src/save/write.rs`). The file is opened with create/truncate (not
  atomic).
- **Text**: UTF-8, **no BOM, no XML declaration** (observed in 300 of 301 vanilla files; one
  has a BOM from another tool), two spaces per nesting level, one element per line, all
  attributes on the start-tag line in double quotes, empty elements self-closing with ` />`,
  the **platform line break** (observed CR LF in all vanilla files, written on Windows; LF on
  Linux builds, as `save-format.md` §4.2 observed for subs inside Linux-written saves), no
  line break after the root end tag (observed).
- **Escaping** in attribute values: `&` `<` `>` `"` as `&amp;` `&lt;` `&gt;` `&quot;`; tab,
  LF, CR as `&#x9;` `&#xA;` `&#xD;`; `'` literal (all observed in vanilla files).
- Before writing, attribute values are cleaned of XML-invalid characters, each cleaned
  attribute logging "Invalid characters found in XML attribute …" (`save-format.md` §4.1).
  Autosaves skip this step (§7.3).

### 5.2 Value text

Every attribute is either **X text** (a typed value handed to the XML layer) or **S text**
(text made by the game), as defined in `save-format.md` §4.3 (bool `true`/`false` vs
`True`/`False`; float text from `signals.md` §15.2 with X specials `INF`/`-INF`/`NaN` vs S
specials `Infinity`/`-Infinity`/`NaN`). Additional forms used by the sub writer:

| Value | Text |
|---|---|
| Property of type float | S float text |
| Property int / ushort | decimal |
| Property bool | `True` / `False` |
| Property string / identifier | as is |
| Property enum | member name; flag combinations as names joined by `, ` (e.g. `Right, Bottom`); a flags value with no named member prints its number (`0`) |
| Property point | `x,y` (ints) |
| Property vector2 / vector3 / vector4 | components as S float text joined by `,` |
| Property colour | `r,g,b,a` bytes |
| Property rectangle | `x,y,w,h` |
| Property string array / identifier array | items joined by `;` |
| Other property types | not written; console error "Failed to serialize the property …" |
| Typed `Vector2` handed directly to the XML layer (only `requireditem` `ItemPos`) | debug form `{X:x Y:y}` (unparseable by the reader, which then logs a parse error and uses 0,0; derived quirk) |
| Colour debug form (only `filelist.xml` `AccentColor`) | `{R:r G:g B:b A:a}` |

### 5.3 Root element and header

Root element `Submarine`. Header attributes in this exact order (observed for every 1.15.x
file; "always" = present even when empty):

| # | Attribute | Value | Text | When |
|---|---|---|---|---|
| 1 | `description` | description text current at save time (may be a localized text when the sub has a translated description) | as is | always |
| 2 | `checkval` | fresh random integer in [0, 2³¹ − 2] from the unsynced stream; used by multiplayer to detect differing copies | decimal | always |
| 3 | `price` | int | X | always |
| 4 | `SoldByFaction` | faction identifiers joined by `,` (hash-set order, §5.12) | as is | always |
| 5 | `MinReputationToBuy` | int | X | always |
| 6 | `tier` | int | X | always |
| 7 | `initialsuppliesspawned` | bool | X | always |
| 8 | `noitems` | bool | X | always |
| 9 | `lowfuel` | true when the summed condition of the sub's items tagged `reactorfuel` (incl. contained) < 200; the header flag is updated too | X | always |
| 10 | `type` | `Player`, `Outpost`, `OutpostModule`, `Wreck`, `BeaconStation`, `AIControlled`, `Ruin` | name | always |
| 11 | `ismanuallyoutfitted` | bool | X | always |
| 12 | `class` | `Undefined`, `Scout`, `Attack`, `Transport` | name | only `Player` without the `Shuttle` tag |
| 13 | `tags` | `0` (no tag), `Shuttle`, `HideInMenus`, `Shuttle, HideInMenus` | enum text | always |
| 14 | `outposttags` | identifiers joined by `,` (hash-set order) | as is | always |
| 15 | `triggeroutpostmissionevents` | same | as is | always |
| 16 | `gameversion` | running game version, `1.15.40.0` | as is | always |
| 17 | `dimensions` | size of the sub body's borders (`outpost-generation.md` §16.5.1) as `w,h` (S floats of integer values) — computed when the edited sub was **built** (load, new sub, mirror), not at save time: a new sub saved before being reloaded writes `0,0` (derived; UNVERIFIED 2) | S | always |
| 18 | `cargocapacity` | Σ slot capacity of the cargo containers + Σ `cargocapacity` of the linked-sub placeholders of this sub. Cargo container = item of this sub or a connected sub of the same type, tagged `cargocontainer`, not tagged `disallowcargo`, interactable, not hidden, with an item container. | X | always |
| 19 | `recommendedcrewsizemin` | int | X | always |
| 20 | `recommendedcrewsizemax` | int | X | always |
| 21 | `recommendedcrewexperience` | `Unknown`, `CrewExperienceLow`, `CrewExperienceMid`, `CrewExperienceHigh` | name | always |
| 22 | `requiredcontentpackages` | package names joined by `, ` (comma + space), in the set's insertion order | as is | always |
| 23 | `layerhiddenbydefault` | layer names joined by `, ` | as is | only if any |
| 24+ | type-specific block (below) | | | |
| last−1 | `name` | *N* (the file name without extension) | as is | always |
| last | `previewimage` | §4.3 | base64 | `Player` with an image |

**Type-specific block** (the header writer writes it, then the file writer rewrites it once
more; every property attribute is removed and re-appended on each pass while `MissionTags`
and the three module lists are updated in place, which gives the observed orders):

| Type | Attributes, in final order |
|---|---|
| `OutpostModule` | `flags`, `allowattachto`, `allowedlocationtypes` (each identifiers joined by `,`, always), then `MaxCount` (int, always), `Commonness` (float, always), `GapPositions` (flags enum; only if not `None`), `CanAttachToPrevious` (flags enum; only if not all four sides) |
| `Ruin` | none (no module data is written for this type) |
| `BeaconStation` | `MissionTags` (`,`-joined, always), `AllowDamagedWalls`, `AllowDamagedDevices`, `AllowDisconnectedWires` (bools, always), `Placement` (enum, always), `MinLevelDifficulty`, `MaxLevelDifficulty` (floats, always) |
| `Wreck` | `MissionTags` (always), `WreckContainsThalamus` (`Yes`/`No`; omitted when the header's value is `Unknown`), `MinLevelDifficulty`, `MaxLevelDifficulty` (always) |
| `AIControlled` | `Reward`, `PreferredDifficulty`, `Commonness`, `MinLevelDifficulty`, `MaxLevelDifficulty` (floats, always), then `MissionTags` (always) |
| `Player`, `Outpost` | none |

`WreckContainsThalamus`: the header writer first computes it from the items present (any
item prefab that is a thalamus part for some wreck AI configuration), but the type block then
replaces it with the header's stored value (decided when the wreck data was created, from
the `thalamus` tag of item elements of the document loaded at that time; derived quirk: the
value can be stale).

Defaults that are **not** omitted: properties marked editable are written even when equal
to their default (`MaxCount="100"`, `Commonness="10"`, the beacon booleans). Only
`GapPositions`, `CanAttachToPrevious` and `WreckContainsThalamus` (saveable, not editable)
are omitted at default.

Embedded linked subs and campaign-regenerated documents use variants of this header:
`save-format.md` §6.2–§6.3 (`name` last, no `previewimage`) and §5.11 below.

### 5.4 Which entities, in which order

Before writing entities, pending item swaps are propagated to connected items
(`upgrades.md`). Then every map entity in **ascending runtime id** order (stable) is
considered:

- skipped silently: entities flagged "not saved" (docking-port hulls and gaps, wall breach
  gaps, generated level waypoints); entities that do not belong to this sub; items anywhere
  inside a character inventory (the dummy character's items are never saved); items whose
  root container belongs to another sub;
- a removed entity → console error "Error while saving the submarine. Attempted to save a
  removed entity ("<name> (<id>)"). The entity will not be saved to avoid corrupting the
  submarine file.", skipped;
- an id already written → console error "Error while saving the submarine. The entity
  "<name>" has the same ID as "<other>" (<id>). The entity will not be saved to avoid
  corrupting the submarine file.", skipped;
- in the editor, every item not inside a character inventory is first assigned to this sub
  (so stray items are saved with it).

Each entity writes its element (§5.6–§5.11) with `ID` = its runtime id. The ids are not
compacted: holes stay (`submarine-format.md` §4.7).

### 5.5 Property attributes (the general rule)

Every serializable property of the object is considered, in the order below:

- **written** when the property is marked editable (including "conditionally editable", which
  counts as editable whatever its condition) — always, whatever the value; or when it is
  marked saveable and its value differs from the declared default (defaults given as text are
  converted to the property's type before comparing);
- **not written** otherwise; if the element already carries an attribute of that name (any
  case) and the property is saveable, that attribute is **removed**;
- a null value is never written;
- writing first removes any existing attribute of the same name (case-insensitive) and then
  **appends** the new one at the end.

**Order** = the runtime's reflection order of the object's public properties: the
most-derived class's properties in declaration order, then its base class's, and so on;
a property that a derived class overrides sits at the derived class's position (derived;
every order observed in the install agrees with it). Abyssal's property registry must
therefore keep, per class, the declaration order and the class chain, and each component
spec's property table is the source for names, defaults and flags. Appendix A lists the
observed orders that serve as the test oracle.

### 5.6 `Structure`

Attributes in order: `name` (prefab's name), `identifier`, `ID`, `rect`, `flippedx` (`true`,
X; only if flipped), `flippedy` (same), `linked` (§5.6.1; only if the entity has links), then
the property attributes, then `CastShadow` is **removed** if it equals the prefab's
cast-shadow value.

`rect` = `x,y,w,h`: x, y = the world rect corner minus the sub's hidden position, truncated
to integers (sub-local, `submarine-format.md` §2.1); w, h = the rect size on resizable axes,
else the entity's default size (`submarine-format.md` §2.3).

Children in order: `section` for each wall section whose damage ≠ 0 or that is ordered to be
ignored, with `i` (index), `damage` (X float), and `OrderedToBeIgnored="true"` only when set
(`wall-damage.md` §9); then one `Upgrade` per applied upgrade (`upgrades.md`).

#### 5.6.1 `linked`

Written when the entity's link list is non-empty: the ids of linked entities that are saved,
have the same removed state, and either have no sub or a sub whose "is outpost" flag equals
this entity's sub's flag, joined by `,`. The attribute is written even when this filter leaves
nothing (`linked=""`).

### 5.7 `Item`

Attributes in order:

1. `name` = the prefab's original name (empty for most vanilla items), `identifier`, `ID`,
   `markedfordeconstruction` (X bool, always);
2. `pendingswap` (identifier; only with a pending swap);
3. `isoverride="true"` when the prefab currently comes from an `<Override>`;
4. `flippedx`, `flippedy` (`true`; only if flipped);
5. `availableswaps` (identifiers joined by `,`; only if any);
6. `rect` (as structures; non-resizable axes use the default size);
7. `linked` (§5.6.1);
8. property attributes (Appendix A); `Rotation` is always written by this step (a lowercase
   `rotation` and `healthmultiplier` that the writer adds earlier are replaced or removed by
   it, so they never survive);
9. `conditionpercentage` = condition ÷ max condition × 100 (S float), always; any
   `condition`/`Condition` attribute is removed (the item's `Condition` property is editable
   and would otherwise be written).

`Tags` holds the item's full tag set joined by `,`: the prefab's tags first (in the prefab
tag set's hash order, which varies between runs, §5.12), then tags added on the instance in
their order.

Children in order: one element per item component (§5.7.1) in the item's component order
(`submarine-format.md` §3.3.2); one `Upgrade` per upgrade; `itemstats` (always, when the item
has a stat manager; empty unless saved talent stats exist, each a child with `value`); stored
swap states; with a pending swap, a fresh swap state of the current item.

#### 5.7.1 Component element

Element name = the component's name as spelled in the prefab XML. Content in order:

1. one `requireditem` child per active requirement (in relation-type groups), then one per
   requirement disabled in the editor (an empty disabled one is skipped when any active
   requirement exists). `requireditem` attributes: `items` (identifiers joined by `,`),
   `type` (relation name, e.g. `Equipped`), `characterinventoryslottype` (e.g. `None`),
   `optional`, `ignoreineditor`, `excludebroken`, `requireempty`, `excludefullcondition` (X
   bools), `targetslot` (int), `allowvariants` (X bool), `rotation` (X float), `setactive` (X
   bool), then `Hide="true"` only if set, `ItemPos` only if set (§5.2 debug form),
   `excludedidentifiers` only if any, `msg` (the text tag if it has one, else the text) only
   if not blank;
2. the property attributes (the generic block of every component comes last, Appendix A);
3. component-specific extras:

| Component | Extra content | Spec |
|---|---|---|
| `ConnectionPanel` | one `input`/`output` child per connection in panel order with `name`, each with `link w i` children sorted by wire id; then attribute `disconnectedwires` (`,`-joined ids) only if any | `signals.md` §12.1 |
| `Wire` | attribute `nodes` = `x;y;x;y…` (S floats, sub-local) only if it has nodes | `signals.md` §12.2 |
| `ItemContainer` | attributes `contained` = per slot (capacity slots) the ids of the items in it joined by `;`, slots joined by `,` (empty slots empty: `297,298,,,`), `ExtraStackSize` (int), `AlwaysContainedItemsSpawned="true"` only for spawn-once containers that spawned | `item-containers.md` |
| `Holdable` (attachable) | the message and required items written are those of the **detached** state, whatever the current attach state | `holdable.md` |
| `Engine` | `PropellerPos` written with the item's flips undone | `engine-steering.md` |
| `Controller` | in the editor only: `limbposition` children (`limb`, `position` (S vector), `allowusinglimb` (X bool)), positions unflipped; always: attribute `PermanentSaveId` | `machine-interfaces.md` |
| `PowerDistributor` | `PowerGroup` children (`name`, `ratio`) | `power.md` |
| `CustomInterface` | `Labels`, `Signals`, `ElementStates` refreshed from the current interface elements before writing | `signal-components.md` |
| `Terminal` | per history entry *i*: `msg<i>`, `color<i>` (hex `#RRGGBB[AA]`), `welcomemessage<i>="true"` if it is the welcome message | `signal-components.md` |
| `WifiComponent` | `channelmemory` (`,`-joined) | `signal-components.md` |
| `Wearable` | `variant` (int) | `prosthetics.md`, wearables |
| `Fabricator` | while fabricating: `fabricateditemidentifier`, `savedtimeuntilready`, `savedrequiredtime` (S floats) | `fabricators.md` |
| `Growable` | `flowertiles` (`,`-joined), `decayed` (X bool), `Vine` children | `growables.md` §19 |
| `SwappableProsthetic` | `pendingModeSwitch` = current mode | `prosthetics.md` |
| `CircuitBox` | its node, component, wire and label children | `circuit-box.md` §9.1 |

### 5.8 `Hull`

A hull without a submarine is not written (console error "Error - tried to save a hull
that's not a part of any submarine."). Attributes in order: `ID`, `rect` (`x,y,w,h`,
sub-local, actual size), `water` (X float: water volume), `linked` (§5.6.1),
`originalambientlight` (`r,g,b,a`; only when set), `backgroundsections` (only when the hull
has a non-empty background section grid: entries with colour strength > 0.01 as
`index:r,g,b,a:strength` (S float) joined by `;`, so usually written as `""`; observed on
every vanilla hull and always empty), then property attributes (`RoomName`, `AmbientLight`, `Oxygen` (omitted when exactly
the default 100 000), `IsWetRoom`, `AvoidStaying`, `DisallowedUpgrades`, `SpriteDepth`,
`Scale`, `HiddenInGame`, `IsDisabled`, `RemoveIfLinkedOutpostDoorInUse`, `Layer` per §5.5).
Children: `decal` (`id`, `pos` (S vector, relative to the hull), `scale`, `timer`, `alpha` (S
floats)) per decal, then the ballast flora element if any.

### 5.9 `Gap`

Fixed attributes, in order: `ID`, `horizontal` (`true`/`false`), `HiddenInGame`, `IsDisabled`
(X bools), `Layer` (empty when none), `rect` (sub-local). No `linked`, no properties.

### 5.10 `WayPoint`

Fixed attributes, in order: `ID`, `x`, `y` (rect corner, sub-local, truncated), `spawn`
(spawn type name; flag combinations as `A, B`), `IsDisabled` (X bool), `Layer`; then only when
applicable: `exitpointsize` (`x,y`; exit points only), `idcarddesc` (non-blank),
`idcardtags` (`,`-joined; non-empty), `tags` (`,`-joined; non-empty), `job` (job
identifier), `gap` (connected gap id), `ladders` (ladder item id), then `linkedto0`,
`linkedto1`, … for each linked entity that is saved, has the same removed state and whose
sub has the same type as this waypoint's sub (numbering without holes).

### 5.11 `LinkedSubmarine`

In the editor a linked sub is a placeholder that holds the linked file's root element
(`04-hulls-gaps-waypoints.md`). Its element is **that stored element**, renamed
`LinkedSubmarine` and updated in place (existing attributes keep their position, new ones are
appended):

- `filepath` (the linked file's path; added when the placeholder was created);
- `previewimage` removed;
- `purchasedlostshuttle="true"` only in a campaign that purchased lost shuttles (never in
  the editor);
- `pos` = placeholder position minus the hidden sub position (S vector);
- `linkedto` = the ids of the linked entities (docking ports) joined by `,` (else the
  still-unresolved loaded ids that resolve to existing entities; omitted if none);
- `originallinkedto` = the parent docking port's id (or the loaded value), `originalmyport`
  (int).

No `ID` attribute. The linked sub's own header and entities are written **verbatim** as
stored (their own ids, `gameversion`, unknown data and all). Observed order:
`… name filepath pos linkedto originallinkedto originalmyport`.

### 5.12 Non-determinism of the original

Two saves of the same unchanged sub by the original differ in: `checkval` (random), the order
of `Tags` (prefab tags), `SoldByFaction`, `outposttags`, `triggeroutpostmissionevents` (sets
ordered by the runtime's per-process randomized string hash; derived, UNVERIFIED 4), PNG bytes
of the preview, and the gzip stream. Byte parity with the original is therefore not a
meaningful target; Abyssal targets **loader equivalence** (the original loads the file into
the same state) plus a deterministic layout of its own (§Abyssal notes).

## 6. Round trip: data the writer does not know

What the original's editor does (derived):

- The header is regenerated: unknown root attributes are **lost**; known ones are rewritten
  from the header values.
- Entities are regenerated from their in-memory objects: unknown attributes on `Structure`,
  `Item`, `Hull`, `Gap`, `WayPoint` elements, unmatched component elements, unknown children
  and legacy attributes (`Condition`, lowercase legacy names, legacy `Disabled` on gaps) are
  **lost**. Root children that are not entity types were skipped at load and are **lost**.
- Kept: `LinkedSubmarine` elements (verbatim, §5.11), stored item swap states, and every
  property attribute the object understands.

Abyssal's rule (AGENTS.md §5.1 "keep unknown XML"): Decision 2. Recommended: preserve
unknown data (unknown root attributes, unknown root children, unknown attributes and child
elements of entity and component elements) and write it back at its source position, as
`save-format.md` §12.2–§12.4 does for saves; data the 1.15.40.0 loader reads (including the
legacy names it still reads) is regenerated or dropped exactly like the original.

## 7. Autosave

### 7.1 Settings

From `config_player.xml` (`settings.md` §5): `enablesubmarineautosave` (default `true`),
`autosaveintervalseconds` (default 300; read when a timer starts), `maxautosaves` (default 8;
read at each rotation). No clamping.

### 7.2 Timer

- Started when the editor is entered with autosave enabled and the entry allows it (entering
  through the debug console from the game screen does not, `01-screen.md`); stopped when the
  editor is left. One timer at a time.
- Target = now + interval (wall-clock local time). Each frame while the editor is the
  current screen:
  - when the game becomes **paused** (pause menu) → autosave immediately (once per pause) and
    remember the pause start; when unpaused → push the target back by the paused duration;
  - when now ≥ target (and not paused) → autosave and start a new timer.
- Leaving the editor (e.g. Test mode) ends the timer without saving; re-entering starts a new
  one.

### 7.3 Writing an autosave

Skipped (silently) unless: there is at least one map entity, the setting is on, no autosave is
in progress, and an edited sub exists. Then:

1. Mark "in progress". If the folder `Submarines/.AutoSaves` (relative to the working
   directory) does not exist → stop; the in-progress mark is **never cleared** in this case,
   so no further autosave happens until the editor is re-entered (derived quirk).
2. Generate the document: root `Submarine` with the header of §5.3 **as produced by the
   header writer alone** — `name` is the **first** attribute, the type block is not
   rewritten a second time (so module/beacon/wreck attribute orders differ from §5.3), no
   `previewimage` — then the entities (§5.4). Same side effects as a normal save (§2.7).
3. On a background thread: file name `AutoSave_<ms>.sub` where `<ms>` = whole milliseconds
   since 0001-01-01 00:00 UTC (e.g. 63 933 451 200 000 at 2026-12-21 12:00 UTC); the text is
   produced **without** invalid-character cleaning (an invalid character makes the write fail
   with "Auto saving submarine failed!"), gzip as §5.1.
4. Back on the main thread: update the index (§7.4), then show the label (§7.5).
5. Clear "in progress" (also after a failure).

### 7.4 Index file `Submarines/.AutoSaves/autosaves.xml`

- Created when the editor is entered if missing: `<AutoSaves />` (observed: BOM,
  declaration, CR LF on Windows, root only). The folder is created then too, with the hidden
  attribute on Windows (`01-screen.md`). An unreadable index leaves no index in memory:
  autosave files are still written but never indexed.
- After each autosave (only if the index is loaded and the edited sub has a header):
  1. **Rotation**: while the number of entries > `maxautosaves`: take the entry with the
     smallest `time` (missing → 0; first such in document order); read its `file`; if blank,
     the loop repeats forever without removing anything (original: the game hangs; derived);
     else delete that file if it exists and remove the entry.
  2. Append `<AutoSave file="<path>" name="<sub name>" time="<s>" />`: `file` = the relative
     path joined with the platform separator (`Submarines/.AutoSaves/AutoSave_….sub`, or with
     `\` on Windows; UNVERIFIED 6), `name` = the edited sub's name, `time` = whole seconds
     since 0001-01-01 UTC (same clock as the file name).
  3. Write the index with the generic XML file writer (§2.5.2 text form); failure → console
     error "Saving auto save info to "<path>" failed!".
- Because rotation runs **before** appending, the steady state holds `maxautosaves` + 1
  entries (with `maxautosaves` = 0: one entry).
- The load dialog lists the entries newest first (`05-sub-info-and-load.md` §15).

### 7.5 "Autosaved" label

Shown on the main thread after each autosave, only if the editor is still the current
screen; any previous label is removed first.

- Horizontal layout group, absolute size (trunc(150 × GUI scale), trunc(32 × GUI scale)),
  parent = the entity menu, anchor TopRight, screen-space offset (−trunc(16 × GUI scale),
  −trunc(48 × GUI scale)) (above the menu's top-right corner), not focusable.
- Children: image (0.25, 1) style `MissionCompletedIcon`, scale-to-fit; text block (0.75, 1)
  `AutoSaved` ("Autosaved."), font `SubHeading` (style.xml), colour `Green` (style.xml colour 154, 213, 163, 255), zero padding,
  auto-scaled horizontally and vertically.
- The group, image and text each wait 1 s, fade alpha to 0 over 0.5 s, then are removed.
- No sound.

## Keyboard and mouse

| Input | Condition | Effect |
|---|---|---|
| Ctrl+Shift+S | editor, Ctrl held, no entity drag in progress | Quick save (§1): open the save dialog; if the sub has a name, save at once to the default target. |
| Ctrl+S | same | Opens the save dialog (`05-sub-info-and-load.md`; master table `01-screen.md`). |
| Enter | warnings box open | Presses OK (§3.1). |
| Mouse | message boxes of §2.3, §3 | Button clicks as described. |

## Sounds

- `UIMessage` (UI sound type, `audio.md`) for each HUD message: `SubSavedNotification`,
  `SubNameMissingWarning`, `SubNameIllegalCharsWarning` (not when the same text is already on
  screen).
- Button clicks in the message boxes use the generic button sound (`audio.md`).
- Message boxes, the preview capture, autosaves and the "Autosaved" label play nothing.

## Abyssal notes

- **Where files go** (AGENTS.md §5 "never write into the game install"): `LocalMods` and
  `Submarines/.AutoSaves` are inside the game folder in the original. Decision 1 (packages)
  and Decision 6 (autosaves). All paths go through the case-insensitive resolver
  (`abyssal-platform`); package files are found as in `content-packages.md` §3.1.
- **Threading** (`docs/ARCHITECTURE.md` §3): the simulation thread owns the World. Document
  generation (§5.3–§5.11) is a read of the World and runs on the simulation thread, producing
  an owned document; compression and file I/O run on a worker (never the main thread); the
  client thread owns the dialogs, message boxes, label and HUD messages and receives the
  result through a channel. The preview capture (§4.2) is a renderer job that reads a
  `RenderSnapshot` of the edited sub with the fixed transform of §4.2.
- **Writers to reuse**: gzip from `crates/abyssal-formats/src/save/write.rs`; the lossless
  XML model `crates/abyssal-xml/src/lossless.rs` (keeps source attribute order, value text
  and layout; generated parts use the original's indentation and the platform line break)
  is the natural base for Decision 2: each entity element starts from its source element
  (known values regenerated, extras kept), new entities are generated fresh. `.sub` reading
  stays in `crates/abyssal-formats/src/sub_file.rs`.
- **Deterministic layout**: write sets in a stable order instead of hash order: loaded items
  keep their `Tags` text order; new items use the prefab's declared tag order; the header
  sets keep their loaded order, new members appended. `checkval` stays random (it must change
  between saves so multiplayer notices differing copies).
- **`gameversion`**: the higher of the target version and the loaded file's version
  (`save-format.md` §12.6 reasoning: never let a newer original skip its migrations). The
  package file's `gameversion` is the target version.
- **Never hang or lose files silently**: the autosave rotation removes an entry with a blank
  `file` instead of looping (§7.4); the "in progress" mark is cleared on every exit path
  (§7.3); the new-package enable step matches the package folder exactly (§2.7 step 3);
  the "delete an emptied package folder" step (§2.7 step 4) is not reproduced (it can only
  follow a failed write; report the failure instead). These are deviations without effect on
  file compatibility.
- **Atomic writes**: write the `.sub` and `filelist.xml` to a temporary sibling and rename
  (as `save-format.md` §12.9); the result on disk equals the original's.
- **Validation** keeps the original's thresholds, order and texts (warning types are an
  Abyssal enum; session suppression lives in the editor's client state). The recursive
  waypoint walk becomes an iterative one.
- **Steam Cloud backup** (§2.7 step 8): only when the Steam integration (ADR 0019) provides
  remote storage; otherwise the tick box is hidden (`05-sub-info-and-load.md` §6.2).
- **Light-limit bypass**: Abyssal's equivalent of `debugdraw` (a debug console toggle) bypasses
  the limits the same way.

### Decisions for the user (summary; details below)

Packages folder (1), unknown data (2), duplicate prompt (3), new package into an existing
folder (4), package file rewrite (5), autosave folder (6).

## Test plan

Unit tests (hand-written fixtures only):

1. Value text: every row of §5.2 (S/X bools, float text incl. `1E+09`, `-0`, specials;
   vectors; colours; flag enums `0`, `Right, Bottom`; arrays with `;`; `{X:… Y:…}`).
2. Property rule (§5.5): a fixture class with editable, saveable and plain properties:
   editable at default written, saveable at default omitted and a pre-existing attribute of
   that name (other case) removed, re-write moves an attribute to the end, declaration and
   class-chain order, an override taking the derived position.
3. Header (§5.3) for each type with hand-made header values: exact attribute order incl. the
   double type-block pass (`OutpostModule`, `BeaconStation`, `Wreck`, `AIControlled`),
   `class` only for non-shuttle players, `tags="0"`, `name` then `previewimage` last, autosave
   variant with `name` first (§7.3).
4. Entities: one hand-built entity of each kind → exact element text (Structure with flips,
   a damaged section, `CastShadow` equal/unequal to prefab, `linked=""` after filtering; Item
   with `rotation`/`healthmultiplier`/`Condition` removal, `conditionpercentage`, components
   in list order, `requireditem` attributes, ConnectionPanel links sorted by wire id,
   ItemContainer `contained` with empty slots, Wire `nodes`; Hull `Oxygen` default omitted,
   decal; Gap; WayPoint with exit point and `linkedtoN` numbering after skips;
   LinkedSubmarine updated in place with unknown attributes kept).
5. Entity selection (§5.4): character-held items skipped, removed and duplicate-id entities
   skipped with the exact console texts, ascending id order with holes kept.
6. Target paths (§2.3–§2.5): new package paths; same-file overwrite; same-type sub in a
   subfolder → prompt data; `%ModDir%` path building; same-type case-insensitive replacement
   keeps the file group; type change adds a second entry; `filelist.xml` text for a new and an
   existing package (dependencies, file groups, `AccentColor` forms, `steamworkshopid`,
   dropped `expectedhash`/`installtime`).
7. Mod version increment table (§2.5.3).
8. Validation (§3): one fixture per check incl. the oxygen flow formula (one generator, two
   vents in hulls of different volume), container-tag message with 5 missing tags (3 lines +
   "2 more..."), threshold edges (3750/3751 items, 450/451 lights), outpost-module hallway
   exemption, wall threshold 1500, disconnected waypoint networks with a long chain (no stack
   overflow); suppression list.
9. Preview transform (§4.2): bounds with a hidden entity, a disabled-body item and a turret;
   scale and centring arithmetic; clear colour.
10. Autosave (§7): file name and `time` from a fixed clock; rotation steady state
    `maxautosaves` + 1; `maxautosaves` = 0; blank `file` entry removed without hanging; index
    text form; pause extends the target.

Install tests (`#[ignore]`, `ABYSSAL_GAME_DIR`):

11. **Semantic round trip**: for every 1.15.x vanilla `.sub`, load with Abyssal, write with the
    editor writer, load both into Abyssal and compare entity lists and every known value;
    compare attribute sets and orders per element with the source, ignoring `checkval`,
    `gameversion`, `previewimage` bytes, `Tags` order, `DescriptionTag` (§UNVERIFIED 1) and
    `dimensions` (rebuilt on load).
12. **Attribute-order oracle**: regenerate Appendix A from the install (a survey of
    attribute sequences per element path over all files with `gameversion` ≥ 1.15, merged
    into one order per element; zero conflicts observed) and check that Abyssal's property
    registry produces orders consistent with it.
13. Lossless mode (if Decision 2 = preserve): a vanilla file with injected unknown root and
    entity attributes/elements survives load → save unchanged apart from regenerated values.
14. Preview: capture Humpback with Abyssal and compare against the decoded vanilla preview
    with a perceptual tolerance (screenshot parity), size 640 × 368, background colour.

Parity checks with the running original (manual, recorded in the ledger):

15. Open an Abyssal-saved player sub, outpost module, wreck, beacon and AI sub in the
    original's editor and in a round: no console errors, identical entity count and wiring.
16. Load an original-saved sub (with every header option set) in Abyssal and save it: the
    original loads the result identically.
17. Screenshot parity: warnings box with several warnings and the tick box; "Autosaved" label
    at GUI scales 0.75, 1.0, 1.5.

## UNVERIFIED

1. **`DescriptionTag` on items**: no vanilla file is written by 1.15.40 (newest observed
   1.15.38.1); from the code the 1.15.40.0 editor writes `DescriptionTag=""` on every item
   (it counts as editable), right after `ProstheticSwappableIndex`'s position and before
   `NonInteractable`. Check: in 1.15.40.0, save any sub from the editor, decompress it,
   look at an `Item` element.
2. **Stale `dimensions`**: create a new sub, place a few walls and hulls, save without
   reloading, decompress and read `dimensions` (expected `0,0`); then add a hull outside
   the old bounds of a loaded sub and save (expected: old size).
3. **Line breaks and gzip OS byte of the Linux original**: run the native Linux build, save a
   sub, check line breaks (expected LF) and byte 9 of the file (expected `03`).
4. **Hash-ordered sets**: save the same sub in two separate game sessions; compare the
   `Tags` attribute of an item whose prefab has ≥ 3 tags (e.g. `navterminal`) and the
   `outposttags` of an outpost; expected: orders may differ between sessions.
5. **Preview after Test mode**: enter Test mode, return, zoom the camera onto one end of the
   sub, press Create in the save dialog; check whether parts outside the last game-screen
   view are missing from the preview.
6. **Autosave `file` separator on Windows**: wait for one autosave in the Windows build and
   read `Submarines/.AutoSaves/autosaves.xml` (expected `Submarines\.AutoSaves\AutoSave_….sub`).
7. **Positions of rarely written properties** (e.g. `IsDisabled`, `SonarLabel`,
   `HealthMultiplier`, structure `CrushDepth`): set them, save, check that each lands where
   §5.5's declaration-order rule (Appendix A notes) puts it.

## Decisions for the user

1. **Where the editor saves packages.** The original writes `LocalMods/<name>/` inside the
   game folder; AGENTS.md §5 forbids writing into the install (same question as
   `workshop-menu.md` §12.3). Options: (a) Abyssal's own local-mods folder in its data
   directory, scanned by Abyssal as an extra local source (subs made in Abyssal are then not
   visible to the original until copied); (b) write into the install's `LocalMods` as the
   original does (needs an AGENTS.md exception); (c) (a) by default, with an explicit opt-in
   setting for (b) and an Abyssal-own "Export to game folder" action. **Recommended: (c).**
2. **Unknown data in edited subs.** The original drops unknown attributes/elements (§6).
   Options: (a) drop like the original; (b) preserve them via the lossless model (output
   then differs from the original's, but the original loads it identically). **Recommended:
   (b)** — consistent with AGENTS.md §5.1; byte parity is impossible anyway (§5.12).
3. **Duplicate-file prompt** (§2.3 step 3): the original overwrites before the user answers.
   Options: (a) reproduce; (b) wait for the answer (`yes` saves, `no` cancels). **Recommended:
   (b)** — no compatibility effect, avoids data loss.
4. **New package into an existing folder** (§2.3): the original overwrites another package's
   `filelist.xml` when the folder `LocalMods/<name>` exists but has no `<name>.sub`. Options:
   (a) reproduce; (b) refuse with `subeditor.packagealreadyexists` when the folder already
   contains a package file. **Recommended: (b).**
5. **Package file rewrite** (§2.5.2): the original rewrites `filelist.xml` from the loaded
   package, dropping comments, unknown attributes, `modicon`, `requiresfreshsave`,
   `checksteamappownership` and entries it could not load. Options: (a) reproduce; (b)
   lossless edit: keep the file as is and only add/replace the sub's entry and update
   `modversion`, `gameversion`, `AccentColor` and drop `expectedhash`/`installtime` as the
   original does. **Recommended: (b).**
6. **Autosave folder.** Options: (a) the original's `Submarines/.AutoSaves` in the game
   folder (shared list with the original; writes into the install); (b) Abyssal's data
   directory (`~/.local/share/abyssal/autosaves/`, same file and index format).
   **Recommended: (b)** — autosaves are private recovery files; nothing needs to be shared.

## Findings for other specs

Items for specs outside `sub-editor/` applied 2026-12-21 (status per item: `README.md` §8).
Items addressed to other parts of this spec were not part of that pass.

1. `05-sub-info-and-load.md` §9 marks `MaxCount`, `Commonness`, `MinLevelDifficulty`,
   `MaxLevelDifficulty`, `Reward`, `PreferredDifficulty`, the beacon booleans and `Placement`
   as "prop, omitted when equal to its default". They are editable and therefore **always**
   written (observed `MaxCount="1" Commonness="10"` with default 10); only `GapPositions`,
   `CanAttachToPrevious` and `WreckContainsThalamus` are omitted at default (§5.3).
2. `signals.md` §12.2 says the wire's `Width` and `DropOnConnect` are not saved. `Width` is
   written on every wire element (observed `Width="0.3"` throughout Humpback) and
   `DropOnConnect` appears when not default (observed in 1.15.x files); the attribute order
   is in Appendix A.
   (Checked 2026-12-21: `DropOnConnect` is neither saveable nor editable in 1.15.40.0, so this
   writer never emits it; the observed files were saved by earlier builds, up to 1.15.12.0.
   `signals.md` §12.2 now says so.)
3. `05-sub-info-and-load.md` §9 lists `tags` values `Shuttle`, `HideInMenus`; the value
   written with no tag is `0` and with both `Shuttle, HideInMenus` (§5.3).
4. `content-packages.md` §1.1 says the game writes `contentpackage`; it should add that the
   editor's package writer emits `AccentColor="{R:… G:… B:… A:…}"` and drops `expectedhash`,
   `installtime`, `modicon`, `requiresfreshsave`, `checksteamappownership` (§2.5.2).

## Ledger notes (applied 2026-12-21)

| Ledger file | Entry (`original`) | Status | Note |
|---|---|---|---|
| `ledger/screens.toml` | `…/ClientSource/Screens/SubEditorScreen.cs` | studying | Sub editor: save procedure (target package/path, file type, filelist update), preview capture, autosave timer/files/index/label, quick save. (spec: docs/specs/sub-editor/06-saving.md §1–§4, §7) |
| `ledger/map.toml` | `…/ClientSource/Map/Submarine.cs` | studying | Sub editor: validation warnings after saving, light counts. (spec: docs/specs/sub-editor/06-saving.md §2.2.1, §3) |
| `ledger/map.toml` | `…/SharedSource/Map/Submarine.cs` | studying | Sub editor: header writer, entity selection/order, save-as, cargo capacity, fuel flag, dimensions. (spec: docs/specs/sub-editor/06-saving.md §5.3, §5.4) |
| `ledger/map.toml` | `…/SharedSource/Map/SubmarineInfo.cs` | studying | Sub editor: header copy on save, `name`/`previewimage` placement, type block rewrite, saved-sub refresh. (spec: docs/specs/sub-editor/06-saving.md §2.6, §5.3) |
| `ledger/map.toml` | `…/ClientSource/Map/SubmarineInfo.cs` | studying | Sub editor: preview image decoding. (spec: docs/specs/sub-editor/06-saving.md §4.3) |
| `ledger/map.toml` | `…/SharedSource/Map/SubmarineBody.cs` | studying | Sub editor: `dimensions` comes from body borders built at load. (spec: docs/specs/sub-editor/06-saving.md §5.3) |
| `ledger/map.toml` | `…/Map/Outposts/OutpostModuleInfo.cs` | studying | Sub editor: module header block writing. (spec: docs/specs/sub-editor/06-saving.md §5.3) |
| `ledger/map.toml` | `…/Map/Outposts/ExtraSubmarineInfo.cs` | studying | Sub editor: beacon/wreck/AI header blocks and `MissionTags`. (spec: docs/specs/sub-editor/06-saving.md §5.3) |
| `ledger/map.toml` | `…/SharedSource/Map/MapEntity.cs` | studying | Sub editor: `linked` attribute filter, map entity property order. (spec: docs/specs/sub-editor/06-saving.md §5.6.1, Appendix A) |
| `ledger/map.toml` | `…/SharedSource/Map/Structure.cs` | studying | Sub editor: structure element writer. (spec: docs/specs/sub-editor/06-saving.md §5.6) |
| `ledger/map.toml` | `…/SharedSource/Map/Hull.cs` | studying | Sub editor: hull element writer. (spec: docs/specs/sub-editor/06-saving.md §5.8) |
| `ledger/map.toml` | `…/SharedSource/Map/Gap.cs` | studying | Sub editor: gap element writer. (spec: docs/specs/sub-editor/06-saving.md §5.9) |
| `ledger/map.toml` | `…/SharedSource/Map/WayPoint.cs` | studying | Sub editor: waypoint element writer. (spec: docs/specs/sub-editor/06-saving.md §5.10) |
| `ledger/map.toml` | `…/SharedSource/Map/LinkedSubmarine.cs` | studying | Sub editor: linked-sub placeholder element (verbatim, in-place updates). (spec: docs/specs/sub-editor/06-saving.md §5.11) |
| `ledger/items.toml` | `…/SharedSource/Items/Item.cs` | studying | Sub editor: item element writer, `Tags` order, condition attribute removal. (spec: docs/specs/sub-editor/06-saving.md §5.7) |
| `ledger/items.toml` | `…/SharedSource/Items/RelatedItem.cs` | studying | Sub editor: `requireditem` attributes and `ItemPos` debug form. (spec: docs/specs/sub-editor/06-saving.md §5.7.1) |
| `ledger/items.toml` | `…/SharedSource/Items/ItemStatManager.cs` | studying | Sub editor: `itemstats` element. (spec: docs/specs/sub-editor/06-saving.md §5.7) |
| `ledger/items.toml` | `…/Items/Components/ItemComponent.cs` | studying | Sub editor: component element writer, requirement children, generic property block. (spec: docs/specs/sub-editor/06-saving.md §5.7.1, Appendix A) |
| `ledger/items.toml` | `…/Items/Components/ItemContainer.cs` | studying | Sub editor: `contained`/`ExtraStackSize` writing. (spec: docs/specs/sub-editor/06-saving.md §5.7.1) |
| `ledger/items.toml` | `…/Items/Components/Signal/ConnectionPanel.cs` | studying | Sub editor: panel children and `disconnectedwires`. (spec: docs/specs/sub-editor/06-saving.md §5.7.1) |
| `ledger/items.toml` | `…/Items/Components/Signal/Connection.cs` | studying | Sub editor: `input`/`output` with links sorted by wire id. (spec: docs/specs/sub-editor/06-saving.md §5.7.1) |
| `ledger/items.toml` | `…/Items/Components/Signal/Wire.cs` | studying | Sub editor: `nodes` writing. (spec: docs/specs/sub-editor/06-saving.md §5.7.1) |
| `ledger/items.toml` | `…/Items/Components/Holdable/Holdable.cs`, `Machines/Engine.cs`, `Machines/Controller.cs`, `Machines/Fabricator.cs`, `Power/PowerDistributor.cs`, `Signal/CustomInterface.cs`, `Signal/WifiComponent.cs`, `Signal/Terminal.cs`, `Wearable.cs`, `Growable.cs`, `SwappableProsthetic.cs`, `Signal/MotionSensor.cs` | studying | Sub editor: component-specific extras when writing. (spec: docs/specs/sub-editor/06-saving.md §5.7.1) |
| `ledger/items.toml` | `…/Items/Components/Machines/OxygenGenerator.cs` | studying | Sub editor: vent flow used by the low-oxygen warning. (spec: docs/specs/sub-editor/06-saving.md §3) |
| `ledger/items.toml` | `…/SharedSource/Items/ContainerTagPrefab.cs` | studying | Sub editor: container tag count warning. (spec: docs/specs/sub-editor/06-saving.md §3) |
| `ledger/upgrades.toml` | `…/Upgrades/Upgrade.cs` | studying | Sub editor: `Upgrade` children written after components/sections. (spec: docs/specs/sub-editor/06-saving.md §5.6, §5.7) |
| `ledger/serialization.toml` | `…/SerializableProperty/SerializableProperty.cs` | studying | Sub editor: property write rule, removal, order, type formats. (spec: docs/specs/sub-editor/06-saving.md §5.2, §5.5) |
| `ledger/serialization.toml` | `…/Serialization/XMLExtensions.cs` | studying | Sub editor: vector/colour/rect text, default comparison, invalid character stripping. (spec: docs/specs/sub-editor/06-saving.md §5.1, §5.2) |
| `ledger/utils.toml` | `…/Utils/SaveUtil.cs` | studying | Sub editor: gzip string writer (create/truncate, default level). (spec: docs/specs/sub-editor/06-saving.md §5.1) |
| `ledger/utils.toml` | `…/Utils/SafeIO.cs` | studying | Sub editor: XML file writer form, invalid file name characters. (spec: docs/specs/sub-editor/06-saving.md §2.2, §2.5.2) |
| `ledger/utils.toml` | `…/Utils/ToolBox.cs` | studying | Sub editor: path clean-up for save paths. (spec: docs/specs/sub-editor/06-saving.md §2.3) |
| `ledger/utils.toml` | `Libraries/XNATypes/Vector2.cs` | studying | Sub editor: `{X:… Y:…}` debug text written for `ItemPos`. (spec: docs/specs/sub-editor/06-saving.md §5.2) |
| `ledger/contentmanagement.toml` | `…/ContentPackage/ModProject.cs` | studying | Sub editor: package file writer, mod version increment. (spec: docs/specs/sub-editor/06-saving.md §2.5) |
| `ledger/contentmanagement.toml` | `…/ContentPackage/ContentPackage.cs` | studying | Sub editor: package reload after saving, local package colour. (spec: docs/specs/sub-editor/06-saving.md §2.5.2, §2.7) |
| `ledger/settings.toml` | `…/Settings/GameSettings.cs` | studying | Sub editor: autosave setting defaults. (spec: docs/specs/sub-editor/06-saving.md §7.1) |
| `ledger/gui.toml` | `…/GUI/GUIComponent.cs` | studying | Sub editor: fade-out used by the Autosaved label. (spec: docs/specs/sub-editor/06-saving.md §7.5) |
| `ledger/steam.toml` | `…/Steam/RemoteStorageHelper.cs` | studying | Sub editor: cloud upload after saving. (spec: docs/specs/sub-editor/06-saving.md §2.7) |
| `ledger/utils.toml` | `…/ClientSource/Utils/TextureLoader.cs` | studying | Sub editor: preview image decoding/encoding. (spec: docs/specs/sub-editor/06-saving.md §4) |
| — | `Libraries/XNATypes/Color.cs` | — | No ledger entry exists (MIT library); its debug text form is specified in §5.2. |

## Appendix A: observed attribute orders (test oracle)

Merged from every element of every install file with `gameversion` ≥ 1.15 (179 files); `[x]`
= written only when the §5.5 rule or the writer's own condition applies; items marked † are
not observed and placed by the declaration-order rule (UNVERIFIED 7). Attribute names are
data-format facts.

**Structure**: `name identifier ID rect [flippedx] [flippedy] [linked]` + `Indestructible
DisableCollision [CastShadow] MaxHealth SpecialTag [CrushDepth] SpriteColor UseDropShadow
DropShadowOffset Scale Rotation TextureScale TextureOffset NoAITarget` + map entity tail
`DisallowedUpgrades SpriteDepth HiddenInGame [IsDisabled]† [RemoveIfLinkedOutpostDoorInUse]
[Layer]`.

**Item**: `name identifier ID markedfordeconstruction [pendingswap] [isoverride] [flippedx]
[flippedy] [availableswaps] rect [linked]` + `[ProstheticSwappableIndex]† DescriptionTag†
NonInteractable NonPlayerTeamInteractable AllowSwapping [PurchasedNewSwap]† Rotation
ImpactTolerance ImpactDamage ImpactDamageProbability Scale SpriteColor InventoryIconColor
ContainerColor [SonarLabel]† [OnInsertedEffectsApplied] OffsetOnSelectedMultiplier
[HealthMultiplier]† [MaxRepairConditionMultiplier]† [HasBeenInstantiatedOnce]
InvulnerableToDamage [AllowStealing]† [OriginalLocationSeed]† Tags DisplaySideBySideWhenLinked
[OrderedToBeIgnored]†` + map entity tail (Scale excluded, it sits above) + `conditionpercentage`.

**Hull**: `ID rect water [linked] [originalambientlight] [backgroundsections]` + `RoomName
AmbientLight [Oxygen] IsWetRoom AvoidStaying DisallowedUpgrades SpriteDepth Scale HiddenInGame
[IsDisabled]† [RemoveIfLinkedOutpostDoorInUse] [Layer]`.

**Gap**: `ID horizontal HiddenInGame IsDisabled Layer rect`.
**WayPoint**: `ID x y spawn IsDisabled Layer [exitpointsize] [idcarddesc] [idcardtags] [tags]
[job] [gap] [ladders] [linkedto0 …]`.
**LinkedSubmarine** (after the linked file's own header): `… name filepath pos [linkedto]
originallinkedto originalmyport`.

**Component blocks** (component-specific attributes first, then these tails):

- Generic tail (every component): `PickingTime CanBePicked LockGuiFramePosition
  GuiFrameOffset [AutoActivateOnUse] AllowInGameEditing Msg [ManuallySelectedSound]`.
- Powered block (before the generic tail): `MinVoltage PowerConsumption [IsActive]
  [CurrPowerConsumption] [Voltage] VulnerableToEMP`; components that override the active flag
  write `IsActive` at their own position instead (e.g. light, power transfer).
- Holdable chain (holdable, melee, throwable before the generic tail):
  `DisallowAttachingOverTags DisallowAttachingOverSize HoldPos AimPos HoldAngle AimAngle
  EquipRotationDegrees EquipRotationDuration SwingAmount SwingSpeed SwingWhenHolding
  SwingWhenAiming SwingWhenUsing DisableHeadRotation SpriteDepthWhenDropped MsgWhenDropped
  CanBeUnheld`.

| Component | Own attributes (then blocks) |
|---|---|
| `Holdable` | `Attached [Aimable]` + Holdable chain + tail |
| `ConnectionPanel` | `Locked` + tail + `[disconnectedwires]`; children `requireditem`, `input`/`output` |
| `LightComponent` | `[LightSpriteScale] Range CastShadows DrawBehindSubs IsOn Flicker FlickerSpeed PulseFrequency PulseAmount BlinkFrequency LightColor [PlantLight] [IsActive]` + Powered + tail |
| `Wire` | `Width NoAutoLock UseSpriteDepth [DropOnConnect]` + tail + `[nodes]` (`DropOnConnect` only in files from builds before 1.15.40.0: it is not saveable and not editable there, so the 1.15.40.0 writer never emits it) |
| `Repairable` | `DeteriorationSpeed MinDeteriorationDelay MaxDeteriorationDelay MinDeteriorationCondition [MinSabotageCondition] RepairThreshold MaxStressDeteriorationMultiplier StressDeteriorationThreshold StressDeteriorationIncreaseSpeed StressDeteriorationDecreaseSpeed FixDurationLowSkill FixDurationHighSkill` + tail |
| `ItemContainer` | `QuickUseMovesItemsInside [AutoInteractWithContainedTags] ContainableRestrictions AutoFill` + tail + `contained ExtraStackSize [AlwaysContainedItemsSpawned]` |
| `Door` | `OpeningSpeed ClosingSpeed ToggleCoolDown IsOpen ToggleWhenClicked UseBetweenOutpostModules BotsShouldKeepOpen` + tail |
| `Vent` | `LinkWithOtherVentsIdOrTag` + tail |
| `Pump` | `FlowPercentage MaxFlow IsOn` + Powered + tail |
| `Controller` | `IsToggle Output FalseOutput State` + tail + `PermanentSaveId`; children `limbposition` (`limb position allowusinglimb`) |
| `PowerTransfer` | `CanBeOverloaded OverloadVoltage FireProbability IsActive` + Powered + tail |
| `RelayComponent` | `MaxPower IsOn CanBeOverloaded OverloadVoltage FireProbability IsActive` + Powered + tail |
| `Turret` | `RecoilDistance SpinningBarrelDistance BaseRotation [AIMaxActiveProjectiles] [AIRange] Reload ShotsPerBurst DelayBetweenBursts RetractionDurationMultiplier RecoilTime RetractionDelay RotationLimits SpringStiffnessLowSkill SpringStiffnessHighSkill SpringDampingLowSkill SpringDampingHighSkill RotationSpeedLowSkill RotationSpeedHighSkill HudTint AutoOperate AllowAutoOperateWithWiring RandomAimAmount RandomAimMinTime RandomAimMaxTime RandomMovement AimDelay TargetCharacters TargetMonsters TargetHumans TargetSubmarines TargetItems FriendlyTag FriendlyTeamType BarrelPos MaxChargeTime FiringOffset AlternatingFiringOffset LaunchImpulse Spread` + Powered + tail |
| `MotionSensor` | `Target TargetCharacters IgnoreDead RangeX RangeY DetectOffset UpdateInterval MaxOutputLength Output FalseOutput MinimumVelocity` + tail |
| `ItemLabel` | `Padding Text IgnoreLocalization TextColor TextScale Scrollable` + tail |
| `Reactor` | `MeltdownDelay FireDelay ExplosionDamagesOtherSubs PowerOn LastUserWasPlayer MaxPowerOutput FuelConsumptionRate AutoTemp` + Powered + tail |
| `Engine` | `MaxForce PropellerPos DisablePropellerDamage DisablePropellerParticles RotationAffectsThrustDirection` + Powered + tail |
| `WifiComponent` | `Range Channel AllowCrossTeamCommunication LinkToChat MinChatMessageInterval DiscardDuplicateChatMessages` + tail + `channelmemory` |
| `Terminal` | `WelcomeMessage UseMonospaceFont TextColor LineStartSymbol Readonly` + tail + `msg0 color0 [welcomemessage0] msg1 color1 …` |
| `DockingPort` | `MainDockingPort ApplyEffectsOnDocking ForceDockingDirection` + tail |
| logic gates (`And`, `Or`, `Xor`) | `TimeFrame MaxOutputLength Output FalseOutput` + tail |
| arithmetic (`Adder`, `Subtract`, `Multiply`, `Divide`) | `ClampMax ClampMin TimeFrame` + tail |
| `requireditem` | `items type characterinventoryslottype optional ignoreineditor excludebroken requireempty excludefullcondition targetslot allowvariants rotation setactive [Hide] [ItemPos] [excludedidentifiers] [msg]` |

Other components: regenerate with test 12.

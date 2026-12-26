# Content packages (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Written from reading the
reference source and checking the real install; no code or comments copied.

Path abbreviations used below:

- `S/` = `Barotrauma/BarotraumaShared/SharedSource/`
- `C/` = `Barotrauma/BarotraumaClient/ClientSource/`
- `L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`

## Sources

- `S/ContentManagement/ContentPackage/ContentPackage.cs`
- `S/ContentManagement/ContentPackage/CorePackage.cs`
- `S/ContentManagement/ContentPackage/RegularPackage.cs`
- `S/ContentManagement/ContentPackage/ContentPackageId/ContentPackageId.cs`, `SteamWorkshopId.cs`
- `S/ContentManagement/ContentPackageManager.cs`
- `S/ContentManagement/ContentPath.cs`
- `S/ContentManagement/ContentFile/*.cs` (every file type, incl. `ContentFile.cs`, `GenericPrefabFile.cs`, `HashlessFile.cs`, `DynamicallyLoadedFile.cs`, `ServerExecutableFile.cs`, `SubmarineFile.cs`, `TextFile.cs`)
- `S/Prefabs/PrefabCollection.cs`, `S/Prefabs/PrefabSelector.cs`, `S/Prefabs/IImplementsVariants.cs`
- `S/Serialization/XMLExtensions.cs` (`VariantOf`, `IsOverride`, `TryLoadXml`, `GetAttributeEnum`, `ParseEnumValue`)
- `S/Utils/ToolBox.cs` (`CorrectFilenameCase`, `CleanUpPath`, `CleanUpPathCrossPlatform`, `TryTopologicalSort`)
- `S/Serialization/StructSerialization.cs` (how `config` attributes such as `autoordermodlist` are read and written)
- `C/Steam/WorkshopMenu/Mutable/MutableWorkshopMenu.cs` (`ApplyButtonPressed`, `Apply`)
- `C/Steam/WorkshopMenu/Mutable/InstalledTab.cs` ("Auto Order" tick box)
- `C/Steam/WorkshopMenu/UiUtil.cs` (`CreateModErrorInfo`: order warnings)
- `C/Settings/SettingsMenu.cs` (apply button → mod menu apply)
- `S/Utils/SaveUtil.cs` (`DefaultSaveFolder`)
- `S/Utils/SafeIO.cs` (thin `File`/`Directory` wrappers)
- `S/Utils/SerializableDateTime.cs`
- `S/Settings/GameSettings.cs` (`SaveCurrentConfig`, `PlayerConfigPath`, `AutoOrderModList` and its default)
- `S/StatusEffects/PropertyConditional.cs` (operator words used by file-group conditionals)
- `S/Steam/Workshop.cs` (workshop install rewrites `filelist.xml`)
- `S/DebugConsole.cs` (`ErrorCatcher`)
- `C/Sprite/Sprite.cs` (texture path case check)
- `C/ContentManagement/ContentPackage/ModProject.cs` (how the game writes `filelist.xml`)
- `L/Utils/Identifier.cs`
- Install data: `Content/ContentPackages/Vanilla.xml`, `DLC/Home & Harbor/filelist.xml`, `config_player.xml`, `Content/Texts/English/EnglishDLCCompanionUpdateFinal.xml` (`workshop.autoorder*`, `workshop.orderabove.tip`, `workshop.orderbelow.tip`)

## 1. Package file

A package is described by one XML file: `Content/ContentPackages/Vanilla.xml` for
the built-in core package, and `filelist.xml` in the package folder for every other
package (`ContentPackage.FileListFileName`).

### 1.1 Root element

The root element name is **not checked**. Vanilla uses `contentpackage`, the DLC uses
`ContentPackage`, and the game writes `contentpackage` (`ModProject.ToXDocument`). A
document with no root element cannot be loaded at all (see §6).

The game's own package writer (used by the sub editor, the character editor and the
item-assembly save) writes only `name`, `modversion` (if not empty), `corepackage`,
`steamworkshopid` (if any), `gameversion`, `altnames` (if any), `expectedhash` and
`installtime` (the editors always discard both before writing, so they never appear),
`AccentColor` and `steamappid` (if set), in that order. `AccentColor` is written with that
exact name in the colour debug text form `{R:r G:g B:b A:a}` (read back case-insensitively
as `accentcolor`, which must therefore accept that form, `xml-reading.md` §4). It **drops**
`modicon`, `requiresfreshsave` and `checksteamappownership`, so re-saving a package from an
editor loses them. Full rules: `sub-editor/06-saving.md` §2.5.2.

Root attributes (looked up case-insensitively, see `xml-reading.md`):

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `name` | string, trimmed | `""` | Display name. If it is empty or whitespace and `altnames` is non-empty, the first alt name becomes the name. Still empty → fatal error "Name is null or empty". Part of the package hash. |
| `altnames` | comma list, each trimmed | empty | Extra names the package answers to (dependency matching, `%ModDir:<name>%`, config lookup, save compatibility). |
| `corepackage` | bool | `false` | Decides core vs regular (§1.3). |
| `steamworkshopid` | u64 | `0` | Non-zero → the package's UGC id (a Steam Workshop id). |
| `gameversion` | `System.Version` (2–4 dotted ints) | running game version | Game version the package was made for. Only used to gate the expected-hash check (packages older than 1.1.0.0 skip it) and old-path correction at workshop install. |
| `modversion` | string | `"1.0.0"` | Free-form version string. Part of the package hash. Empty value counts as missing. |
| `installtime` | date | none | When a workshop item was installed. Either a positive Unix time in seconds, or the tagged form `2024Y 05M 01D 13HR 07MIN 00SEC UTC+2` (parts in any order; tags case-insensitive; year, month and day must be > 0). Used to check for workshop updates and sent to clients. |
| `modicon` | content path | none | Icon image. |
| `requiresfreshsave` | bool | `false` | Package must be enabled from the start of a campaign; loading an older save shows a warning. Only meaningful if the package has multiplayer-synced content. |
| `accentcolor` | colour | `MediumPurple` | UI accent colour. Local packages and workshop packages are forced to fixed colours; only Vanilla/DLC colours are actually shown. |
| `steamappid` | u32 | `0` | Non-zero → the package belongs to a Steam DLC with that app id. |
| `checksteamappownership` | bool | `true` if `steamappid` is set, else `false` | Ownership gate for DLC content. Abyssal must honour it, never bypass it (AGENTS.md §2.3). |
| `expectedhash` | hex string | none | Hash the package must have (see `content-hash.md`). |

Unknown root attributes are ignored.

Note: when the game installs a workshop item it **removes all root attributes** of the
copied `filelist.xml` and writes back only `name`, `steamworkshopid`, `corepackage`,
`modversion`, `gameversion`, `installtime` (Unix seconds), `altnames` (only if the
original folder/name differs from the workshop title) and `expectedhash` (if the source
had one) (`S/Steam/Workshop.cs`). So installed workshop mods never carry `modicon`,
`accentcolor`, `steamappid` or `requiresfreshsave`.

### 1.2 Child elements

Each child of the root is classified by its **exact, case-sensitive** local name:

- `Dependency` → dependency declaration (§1.4).
- `FileGroup` → conditional group of content files (§1.5).
- anything else → a content file entry (§2).

Because the comparison is case-sensitive, `<dependency .../>` (lowercase) is *not* a
dependency; it is treated as a content file of unknown type `dependency` and fails
for lack of a `file` attribute (a fatal error).

Each content file entry needs a `file` attribute holding a content path (§4). The
element name selects the content type (§2).

### 1.3 Core vs regular

At load time the root's `corepackage` bool decides the class: `true` → core package,
otherwise regular. Additional checks:

- Core: must contain, among its **top-level** files (file groups do not count), at
  least one file of every "required" type (§2.2). Missing ones → one fatal error
  listing them.
- Core: must not declare any `Dependency` → fatal error.
- Only one core package is enabled at a time; any number of regular packages.
- Core packages found in the DLC folder are ignored (only DLC regular packages are
  offered).

### 1.4 `Dependency`

| Attribute | Meaning |
|---|---|
| `identifier` | Local identifier of this dependency. Used by file-group conditionals and as a `%ModDir:<identifier>%` alias. |
| `names` | Identifier list of package names (matched against name and alt names, case-insensitive). |
| `ids` | List of UGC ids; each is a decimal Steam Workshop id, optionally prefixed `STEAM_WORKSHOP_`. Zero/unparseable entries are dropped. |
| `steamappids` | List of u32 DLC app ids. |
| `isoptional` | bool, default `false`. Missing non-optional dependencies block enabling. |
| `order` | `None` (default), `Below`, `Above` (case-insensitive enum). |

A dependency is satisfied by a package if its DLC app id is listed, or any listed name
matches the package's name/alt names, or its UGC id string equals one of `ids`.
Dependencies are resolved against the list of packages being enabled.

`order` only matters for automatic mod ordering (§1.4.1).

#### 1.4.1 Automatic mod ordering

Terms: the *list* is the ordered list of enabled regular packages; position 0 is the
**top** (highest priority, written first in `config_player.xml`, index 1 in §5.1). "X
above Y" means X has a smaller position than Y.

**Meaning of `order`** (read from the declaring package P, about the package Q its
dependency resolves to):

| `order` | Wanted result | Edge added (see below) |
|---|---|---|
| `Above` | **P above Q** (P overrides Q) | Q must come after P |
| `Below` | **P below Q** | P must come after Q |
| `None` | no constraint | none |

So `order` describes where the *declaring* package goes. This is what the code does and
what the mod-list tooltips say ("needs to be placed above/below [PackageName]"). The
original's own doc comment on the enum describes it the other way round; the comment is
wrong, follow the behaviour above.

The value is parsed case-insensitively as an enum name; a plain integer is also
accepted (`0` None, `1` Below, `2` Above; any other integer gives no constraint). Any
other text is a console error while reading the package file (so a fatal load error,
§6.1) and the value becomes `None`.

**Setting.** `autoordermodlist` attribute on the root `config` element of
`config_player.xml` (attribute name = field name lower-cased; read case-insensitively;
parsed as a .NET bool, i.e. `true`/`false` in any case; anything unparsable or missing →
default). Default **`true`** (also when the file does not exist). The original writes it
on every config save. It is shared code, so it exists on dedicated servers too.

**When sorting happens.** Only in these two places, and only if the setting is `true`
at that moment:

1. **Startup**, while the enabled packages are being loaded from `config_player.xml`
   (§3.3), client and dedicated server. Order of steps: build the regular list from the
   config entries (dropping unknown ones and, on Steam release builds, uninstalled DLC);
   enable the core package; **sort the regular list**; then the usual enabling (warning
   prompts on the client, refusing packages with fatal errors or missing non-optional
   dependencies, loading). So the sort sees packages that are refused right after it;
   removing them afterwards keeps the relative order of the rest.
2. **Applying the mod list in the client's mod menu** ("Installed mods" tab). The
   settings menu's apply button calls the mod menu's apply only when that tab is the
   one open. After the plugin-unload prompt and the "files that need a warning" prompt
   (if any) are accepted, the list as shown in the UI's "enabled" column is sorted and
   passed to the normal enabling step; the UI is then rebuilt from the result, so the
   user sees the new order. The sort runs even if the user changed nothing (enabling
   an unchanged list is a no-op). If a prompt is cancelled, nothing is sorted or applied.

Nothing else sorts: ticking the "Auto Order" box in the mod menu only stores the setting
(and saves the config); it does **not** reorder anything until the next apply or
startup. Enabling a single package programmatically (sub editor, character editor:
appended at the bottom), reloading or updating a package (keeps its slot), disabling
packages, joining a server (the server's list and order are used as-is), going back to
the backed-up list after leaving a server, and loading a save never sort.

The sorted order is not written to `config_player.xml` by the sort itself; it gets there
the next time the config is saved (the mod menu saves it after apply). At startup the
file may therefore keep the old order; it is simply re-sorted on the next start.
UNVERIFIED whether some startup path saves the config anyway (check by starting the game
with an unsorted list and comparing the file before and after).

**Who takes part.** Exactly the packages in the list being sorted: enabled (or
about-to-be-enabled) regular packages, including DLC packages, local and workshop mods,
including ones with load errors or missing dependencies. Disabled/installed-only
packages and the core package are never in the list, so they are not moved and never
produce constraints.

**Step 1: constraints (edges).** An edge "X before Y" means X must end up above Y.
Edges form a set: adding the same pair twice has no effect.

1. Go through the list top to bottom. For each package P, go through its `Dependency`
   entries in file order.
2. Resolve the dependency against **the list being sorted, in its current order**: the
   first package in the list that the dependency matches (§1.4 matching: DLC app id in
   `steamappids`, or any of `names` equals the package name or an alt name, or a UGC id
   in `ids`). Only that first match is used, even if more than one package matches.
3. No match (missing, disabled, not installed, or the core package) → the dependency is
   ignored for ordering. No message. Whether it is optional makes no difference here;
   a missing non-optional dependency is reported later by the enabling step (§6.2).
4. Match Q found: `Above` → edge "P before Q"; `Below` → edge "Q before P"; `None` →
   nothing. Optional dependencies that are present give edges like any other.
5. The match may be P itself (e.g. a dependency lists one of P's own names). That gives
   the edge "P before P", which counts as a cycle (Step 3).

Two packages that agree (A says `Above` B, B says `Below` A) give the same single edge.

**Step 2: stable topological sort.** Let *pos(X)* be X's position in the input list.

1. A package is *ready* when every package that has an edge to it ("X before it") is
   already placed. Packages with no incoming edges are ready from the start.
2. Repeat: among all ready, not yet placed packages, take the one with the **smallest
   pos** and append it to the output. Placing it may make other packages ready.
3. Stop when no package is ready.

Ties are therefore always broken by input position, nothing else (no names, no ids).
The result is the unique "earliest-input-first" topological order. Properties that
follow:

- If the input already satisfies every edge, the output is identical to the input.
- Constraints are satisfied by **holding packages back**, never by pulling the other
  package up: a package that must come after something waits until that is placed and
  is then placed as soon as it is the smallest-pos ready package. If X was above Y in the
  input but ends up below it, X was still waiting for some predecessor (not necessarily
  Y) when Y was placed. So unrelated packages that were below a held-back package can
  move up past it (E2, E3), and packages can move up when the ones above them are held
  back (A in E5).
- When several packages become ready at once (e.g. they all wait for the same package),
  they come out in their input order.

**Step 3: cycles.** If at the end not every package has been placed, the edges contain
a cycle (including a self-edge). Then:

- One console error is reported, saying the mod list could not be rearranged because
  of a cyclic dependency, typically two packages each demanding to be above the other.
  The message does not name the packages involved (Abyssal may name them).
- The list is left **exactly as it was** — also the parts that are not in the cycle.
- Enabling carries on with the unsorted list (the callers ignore the failure).

Otherwise the input list is replaced by the output, and that is the order that gets
enabled.

**Duplicates.** The sort assumes each package appears once. If the same package object
appears twice (possible from a config with a repeated entry), a copy with no incoming
edges is output twice, while one with incoming edges is output once; the enabling step
then rejects any list with duplicates as an invalid operation. Abyssal should drop
repeated entries (keep the first) when reading the config, before sorting. UNVERIFIED
what the original does at startup with a repeated config entry (likely an unhandled
error); check with a config listing one mod twice.

**UI warning (client, independent of the setting).** In the mod menu, a package's name is
drawn yellow with a tooltip line for each dependency that is present and resolves (first
match, against the currently enabled regular list) to a package that breaks the
constraint: `Above` and the dependency is above the package → "needs to be placed above
[name]"; `Below` and the dependency is below the package → "needs to be placed below
[name]" (text ids `workshop.orderabove.tip`, `workshop.orderbelow.tip`). This is how
the user sees leftover violations after a cycle or with auto order off.

**Worked examples.** Notation: input list top → bottom; `A: Above B` means package A
declares a dependency matching B with `order="Above"`. Every package name is also its
`name`; all named packages are enabled regular packages unless said otherwise.

| # | Input | Declarations | Output |
|---|---|---|---|
| E1 | A, B, C | none | A, B, C (unchanged) |
| E2 | A, B, C | C: Above A | B, C, A |
| E3 | A, B, C | A: Below C | B, C, A |
| E4 | A, B, C | A: Above C; C: Below A (same edge) | A, B, C (already satisfied) |
| E5 (chain) | C, B, A, D | B: Below A; C: Below B | A, B, C, D |
| E6 (tie) | D, C, B, A | A: Above B, Above C, Above D | A, D, C, B |
| E7 (tie) | X, P, Y, Q, B | P: Below B; Q: Below B | X, Y, B, P, Q |
| E8 (mix) | Base, Patch, Lib, Other | Patch: Above Base, Below Lib | Lib, Patch, Base, Other |
| E9 (missing) | A, B | A: Above Z (non-optional, Z not enabled); A: Below B | B, A — then A is refused at enabling (missing Z), final enabled list: B |
| E10 (optional) | Addon, Other, Lib | Addon: Below Lib (`isoptional="true"`); Other: Below Absent (`isoptional="true"`, not enabled) | Other, Lib, Addon |
| E11 (cycle) | A, B, C, D | A: Above B; B: Above C; C: Above A; D: Above E (E not enabled) | A, B, C, D (unchanged) + one console error |
| E12 (2-cycle) | X, A, B | A: Below B; B: Below A | X, A, B (unchanged) + console error |
| E13 (self) | A, B | A: Below A (dependency names A itself) | A, B (unchanged) + console error |
| E14 (first match) | M, F2, F1 | M: Below, `names="F1,F2"` (both enabled) | F2, M, F1 (only F2, the first match in the list, constrains M) |
| E15 (independent groups) | A, B, C, D, E | E: Below A; B: Below D | A, C, D, B, E |
| E16 (DLC by app id) | DLC, M | M: Above, `steamappids="X"`; DLC package has `steamappid="X"` | M, DLC |
| E17 (`None`) | A, B | A: `order="None"` (or no `order`) on B | A, B |
| E18 (setting off) | any of the above | — | input unchanged, no error even for cycles |

Step-by-step for E8: edges "Patch before Base" and "Lib before Patch". Ready at start:
Lib (pos 2), Other (pos 3). Place Lib → Patch ready; ready = Patch (1), Other (3).
Place Patch → Base ready; ready = Base (0), Other (3). Place Base, then Other.

**Test plan.** Unit-test the pure function (list of packages with resolved
declarations → new list or "cycle") with E1–E17; one test that the edge resolution uses
the first match in the current list order (E14); one config test that
`autoordermodlist` missing/`True`/`false`/garbage gives true/true/false/true; one
integration test that startup with the setting on enables the sorted order and that a
cycle leaves the config order. Parity check (UNVERIFIED until done): put E8 and E11 as
real `filelist.xml` mods in `LocalMods`, list them in `config_player.xml`, start the
original with the mod menu open and press apply, and compare the resulting order and
console output.

### 1.5 `FileGroup` and `Conditional`

A `FileGroup` holds content file entries plus any number of `Conditional` children
(exact-case name). Each `Conditional` has:

- `dependencies`: identifier list of dependency identifiers (§1.4). An entry may be
  written `<op> <id>`, where `<op>` is one of the comparison words from
  `PropertyConditional`; only the "not equal" words (`ne`, `neq`, `notequals`, `!`,
  `!e`, `!eq`, `!equals`) matter: they negate the test.
- `operator`: `Or` (default) or `And`.

A conditional with `Or` is true if any listed dependency is present (respecting
negation); with `And`, if all are. A group is active only if **all** its conditionals
are true. A group with no conditionals is always active. Inactive groups are not
loaded, but their files still count for validation and for the package hash.

Within one package, overrides that come from a file group win over overrides from the
package's ungrouped files (§5.2).

## 2. Content types

### 2.1 Element name → type

The element name is compared case-insensitively against each type's names. A type's
names are its class name minus the `File` suffix, plus explicit alternative and legacy
names.

| Element name(s) | Required in core | Notes |
|---|---|---|
| `Afflictions` | yes | |
| `BackgroundCreaturePrefabs` | | not synced; hash blank |
| `BallastFlora`, `MapCreature` | yes | roots `BallastFloraBehavior` / `BallastFloraBehaviors` only (`ballast-flora.md` §1.1) |
| `BeaconStation` | yes | submarine file, raw-byte hash |
| `CaveGenerationParameters` | yes | |
| `Character` | yes | |
| `ContainerTag` | | |
| `Corpses` | yes | |
| `Decals` | | |
| `DisembarkPerk` | | |
| `EventManagerSettings` | | |
| `Factions` | yes | |
| `Item` | yes | |
| `ItemAssembly` | | not synced |
| `ItemExtensions` | | |
| `Jobs` | yes | |
| `LevelGenerationParameters` | | |
| `LevelObjectPrefabs` | yes | |
| `LocationTypes` | yes | |
| `MapGenerationParameters` | | |
| `Missions` | yes | |
| `NonPlayerSubmarine`, `EnemySubmarine` | yes | submarine file |
| `NPCConversations` | | not synced |
| `NPCPersonalityTraits` | | |
| `NPCSets` | yes | |
| `Orders` | yes | |
| `Other`, `None` | | hashless, not synced |
| `Outpost` | | submarine file |
| `OutpostConfig` | yes, or `Outpost` instead | |
| `OutpostModule` | | submarine file |
| `Particles` | yes | not synced; hash blank |
| `PluginInfo` | | at most 1 per package (see note); cannot be downloaded from servers |
| `RandomEvents` | yes | |
| `RuinConfig` | yes | |
| `ServerExecutable` | | hashless; path may omit extension (§4.4) |
| `SkillSettings` | | |
| `Slideshows` | | |
| `Sounds` | yes | hash blank |
| `StartItems` | | |
| `Structure` | yes | |
| `Submarine` | | submarine file, not synced |
| `Talents` | yes | |
| `TalentTrees` | yes | |
| `Text` | | not synced (but hashed) |
| `Tutorials` | yes | |
| `UIStyle` | | hashless, not synced |
| `UpgradeModules` | yes | |
| `WreckAIConfig` | yes | |
| `Wreck` | | submarine file |

Other names:

- `TraitorMissions` is a retired type: the entry is skipped with a warning, no error.
- Any other name is accepted as a *dynamically loaded* file: it must still have an
  existing `file`, and is resolved at load time against content types registered by
  plugins (e.g. the DLC's `EconomySettings`, `Technology`, `OutpostCatalog`,
  `PurchasableOutpostModules`…). If no plugin provides the type when the package
  loads, that is an error, which fails the package load (§6.3). Abyssal knows the types of the
  Home & Harbor plugin itself while the expansion is there, so mods with such files get no
  warning then.
- The PluginInfo "max 1" rule counts instances with a grouping that, as far as we can
  tell, never merges two different entries, so it probably never fires. UNVERIFIED.

"Not synced" = the type does not need to match between server and clients.
Server builds load `Particles`, `Sounds`, `BackgroundCreaturePrefabs` and `UIStyle` as
inert `Other` files. Quirk: on the client, `Sounds` is *not* marked not-synced, so a
package with only sounds counts as having synced content on the client but not on a
server. A package "has multiplayer-synced content" if any of its files (including file
groups) is of a synced type.

### 2.2 Required types for a core package

Afflictions, BallastFlora, BeaconStation, CaveGenerationParameters, Character,
Corpses, Factions, Item, Jobs, LevelObjectPrefabs, LocationTypes, Missions,
NonPlayerSubmarine, NPCSets, Orders, OutpostConfig (or Outpost), Particles,
RandomEvents, RuinConfig, Sounds, Structure, Talents, TalentTrees, Tutorials,
UpgradeModules, WreckAIConfig.

## 3. Discovery

### 3.1 Sources

| Source | Location | Kinds accepted |
|---|---|---|
| Vanilla | `Content/ContentPackages/Vanilla.xml`, relative to the working directory (= game folder) | the single built-in core |
| Local mods | `LocalMods/` relative to the working directory | core and regular |
| Workshop mods | `<save folder>/WorkshopMods/Installed/` | core and regular |
| DLC | `DLC/` relative to the working directory; on macOS (inside an `.app` bundle) the `DLC` folder next to the `.app` | regular only |

`<save folder>` is the platform "local application data" folder +
`Daedalic Entertainment GmbH/Barotrauma`:

- Windows: `%LOCALAPPDATA%\Daedalic Entertainment GmbH\Barotrauma`
- Linux: `$XDG_DATA_HOME/Daedalic Entertainment GmbH/Barotrauma`, normally
  `~/.local/share/...` (confirmed on this machine)
- macOS: `~/Library/Application Support/Daedalic Entertainment GmbH/Barotrauma`
  (.NET 8 mapping of LocalApplicationData; UNVERIFIED against a real Mac install)

For each folder source, only **immediate subfolders** are scanned. A subfolder counts
if it contains `filelist.xml`. The game looks the name up through its
case-correcting path helper, so `FileList.xml` is still found on Linux, but then logs
a console error asking for a lowercase file name (the package still loads). The
original creates each source folder if it is missing; Abyssal must not (we never write
into the install). Workshop folders that are being installed right now are skipped;
at startup the original deletes half-copied workshop folders (marked by a `.copying`
file), which Abyssal must not do either.

Abyssal also looks into the folder Steam itself downloads subscribed items to: `steamapps/workshop/content/602960/`, a
folder for each item, in the library the install lies in, or in all libraries of the machine when it lies in none
(`GameInstall::steam_workshop_dirs`). This is the same on Windows, Linux, macOS and the BSDs (user, 2026-12-26); where Steam itself is on each
system: `abyssal-platform/src/steam.rs`. On macOS the install is `Barotrauma.app/Contents/MacOS` (UNVERIFIED on a real Mac; BSD the same). The original copies them from there into
its own Workshop folder when it starts; Abyssal only reads them. That matters under Proton, where the original's folder is
inside the prefix. An item that is already in the Workshop folder is not listed twice.

### 3.2 Duplicates and conflicts

- Packages are kept per source in unordered sets; there is no deduplication by name or
  id. The same mod in LocalMods and WorkshopMods shows up twice.
- Lookup order when something asks "which package": Vanilla, LocalMods, WorkshopMods,
  DLC (core list: Vanilla, local, workshop; regular list: local, workshop, DLC). Order
  inside a source is not defined (hash-set iteration).
- Enabling the same package object twice is an invalid-operation error.
- Identifier conflicts between packages are handled at prefab level (§5), not here.

### 3.3 Enabled set and order: `config_player.xml`

Stored in `config_player.xml` in the working directory, under the root `config`:

```
<contentpackages>
  <!--Vanilla-->
  <corepackage path="Content/ContentPackages/Vanilla.xml" />
  <regularpackages>
    <!--Some Mod-->
    <package path="LocalMods/SomeMod/filelist.xml" />
    ...
  </regularpackages>
</contentpackages>
```

- Element names are matched case-insensitively (`ContentPackages`, `corepackage`,
  `regularpackages`, `package`).
- The game writes only `path` (the package's `filelist.xml` path as it knows it:
  relative for vanilla/local/DLC, absolute for workshop) and a comment with the name.
- When reading, each element may have `path` and/or `name`. The package is found by
  path (case-insensitive string compare after normalising separators), else by name
  (name or alt names).
- No `corepackage` element → warning, Vanilla. Not found → error, Vanilla.
- Regular entries that are not found are silently dropped. In release builds with
  Steam running, DLC packages whose DLC is not installed are skipped.
- List order = priority: the **first** `package` is the **top** of the mod list and has
  the **highest** priority.

On a fresh install (no config) Vanilla alone is enabled.

## 4. Path resolution (`file` attributes and other content paths)

A content path keeps the raw string and the owning package; it is resolved lazily:

1. `%ModDir%` (case-insensitive) → the owning package's folder (folder of its
   `filelist.xml`, as stored, usually relative to the working directory).
2. `%ModDir:<own name>%` and `%ModDir:<own UGC id>%` → the owning package's folder
   (case-insensitive).
3. Every other `%ModDir:<x>%` token (the token prefix is matched case-sensitively, the
   `<x>` part is trimmed) is resolved by trying, in order:
   1. a `Dependency` of the owning package whose `identifier` equals `<x>`, resolved
      against **all installed** packages;
   2. a package whose UGC id equals `<x>` parsed as a workshop id;
   3. a package whose name equals `<x>` (case-insensitive);
   4. a package whose name or alt name equals `<x>`.
   The search covers all installed packages (enabled or not) plus, on a client, mods
   just downloaded from a server. No match → "missing content package" exception,
   which makes that file entry fail.
4. The result is cleaned up (§4.2).

Abyssal does step 1 to 3 once, when it reads a file (`path::expand_folders`): every attribute that begins with such a
token gets the whole path, because later readers do not know the package any more. Tokens that name no installed
package stay as they are, and so does everything in text files.

Paths without `%ModDir%` are relative to the **working directory** (the game folder),
not to the package folder. Vanilla relies on this (`Content/Items/...`). Rooted
(absolute) paths are used as-is.

### 4.1 Separators

Backslashes become `/`, a leading `file:` is stripped, and repeated `//` are collapsed.

### 4.2 Case handling

- On Windows no case correction is done (the file system is case-insensitive).
- On Linux and macOS, **yes**, the game does case-insensitive lookup for relative
  paths: if the path does not exist as written, it walks the path segment by segment
  from the working directory, listing each directory; for each segment it takes an
  exact match if there is one, else the first case-insensitive match (directory listing
  order). Segment names are compared after trimming trailing whitespace. If any segment
  has no match at all, the original path is returned unchanged. Results are cached per
  input string for the whole session.
- Absolute paths are not corrected, **except** paths under the save folder (so
  workshop mods get corrected below `<save folder>/`).
- Wrong case is otherwise silent in release builds: the original runs a case check
  when opening XML files and textures but discards the result (textures only report it
  in debug builds). Abyssal may log it as a warning.

Abyssal implements this in the case-insensitive resolver of `abyssal-platform`.

### 4.3 Path equality

Two content paths are equal if their resolved full paths are equal ignoring case.

### 4.4 `ServerExecutable`

If the path does not exist, the extension is removed; if that does not exist either,
`.exe` is appended.

## 5. Load order and overriding

### 5.1 Order

- Core first, then regular packages. Each package has an index: core = 0, regular =
  1 + position in the list (top = 1).
- Regular packages are **loaded bottom-to-top** (last list entry first), so plugins of
  higher-priority packages load later. For XML content the load order does not matter,
  because conflicts are settled by index after loading (§5.2).
- Inside one package: `UIStyle` and `Text` files first (for the loading screen), then the
  rest; plugin files first within each of those phases. The original does not promise
  any other order among files (debug builds shuffle it on purpose).
- After every change to the enabled set, everything is re-sorted and the merged hash
  updated.

### 5.2 Prefabs, `<Override>` and `<Clear>`

For prefab-based files the root may be a plural container (e.g. `Items`), a single
prefab element, `Override` (case-insensitive) or `Clear`:

- Elements inside `<Override>` (at any depth of containers) are loaded as overrides.
- A prefab element outside `<Override>` is a "base" definition. A second base
  definition with the same identifier, from any package, is an error ("already exists;
  try overriding"), which fails that package's load (§6.3).
- For each identifier: the active prefab is the override from the package with the
  **lowest index** (highest priority, top of the list); within a package, overrides from
  a file group beat ungrouped ones. With no overrides the base is active. The order of
  two overrides of the same id from the same package (and same grouping) is not defined
  (unstable sort). UNVERIFIED in practice.
- An override needs no base: overriding an id that only exists as an override is fine.
- A `<Clear>` element in a file marks that file as an override file for that prefab
  type: prefabs from packages with a lower index than the highest-index clearing
  package are hidden. Note the original picks the clearing file whose package has the
  **highest** index, i.e. the lowest priority one. Effect: everything from the core (and
  higher mods) is hidden while the clearing mod and mods below it stay visible.
- Some non-prefab file types (Afflictions, Character, Jobs, LevelGenerationParameters,
  MapGenerationParameters, NPCConversations, Orders, RandomEvents, SkillSettings,
  UIStyle) handle `<Override>` themselves with the same meaning.
- Texts use their own override rules (see `texts.md`).

### 5.3 `variantof` / `inherit`

Supported by items, characters and missions. A prefab element names its parent with
`inherit` or, if absent, `variantof` (both identifiers; `inherit` wins). After every
add, remove or sort, variants are rebuilt from their parents along the inheritance
tree; cycles are an error. A variant whose parent does not exist is hidden and reported
in an error.

The variant's XML is the parent's XML with the variant's XML merged in:

1. Start with a deep copy of the parent element. If the parent comes from another
   package, every `%ModDir%` in its attributes (any depth) is rewritten to
   `%ModDir:<parent package name>%`, so inherited files still point into the parent's
   folder.
2. Attributes of the variant element replace same-named attributes (case-insensitive);
   new ones are added. A value starting with `*` multiplies the parent's number, one
   starting with `+` adds to it; the result is written as a float if either string has
   a `.`, else truncated to an int.
3. Child elements are matched by name (case-insensitive) and **position among siblings
   with the same name**: the n-th `<Sprite>` of the variant matches the n-th `<Sprite>` of
   the parent. A match is merged recursively by the same rules, except that a matching
   child with no attributes and no children deletes the parent's element.
4. Variant children with no match are appended.
5. `<clear/>` deletes all children copied from the parent and then adds the variant's
   elements that follow the `<clear>`; processing of that level stops there.
6. `<clearall>` containing empty elements `<X/>` deletes all children named `X` from the
   parent copy; the variant's own `X` children that follow are therefore appended, not
   merged into the deleted ones (vanilla `coilgunharpoonbox_strong` re-adds its
   `<PreferredContainer>` elements this way, `initial-supplies.md` §12.1).

The resulting element is owned by the variant's package. Variants of overridden parents
follow the active parent.

## 6. Errors

### 6.1 Package file

- Unreadable file, broken XML, DTD present, or no root element → the package is not
  listed. Local/DLC: silently skipped (console error). Workshop: the original **deletes
  the installed folder** to force a reinstall; Abyssal must not delete anything (we never
  write to the install or the user's mod folders).
- Otherwise the package is listed, collecting *fatal load errors*: missing `file`
  attribute, file not found, exception while creating a file entry, any console error
  printed while the package file was being read (e.g. an unparseable attribute value),
  empty name, core-specific checks (§1.3), expected-hash mismatch.
- A file entry that fails is dropped from the package (and from its hash); the other
  entries stay.

### 6.2 Enabling

- A regular package with any fatal load error or a missing non-optional dependency is
  **refused** (kept in a "failed" list and shown to the user); the rest are enabled.
- A custom core with fatal errors is replaced by Vanilla.

### 6.3 Loading content

- Files are loaded one by one. If loading a file throws, **or if any console error is
  printed while the package is loading** (e.g. an invalid attribute value, a duplicate
  base prefab), the whole package fails: everything it loaded is unloaded, it is
  removed from the enabled list (regular) or replaced by Vanilla (custom core).
- So the original does not skip a single broken item inside a mod; it rejects the
  whole mod. Warnings do not count. Abyssal may choose to be more lenient (skip the
  broken element and report it), but compatibility tests should know the original
  rejects such mods.
- Per-file XML loading: a missing or broken XML file used by a content type is a console
  error ("Couldn't load xml document"), which fails the package as above.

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
- `S/Serialization/XMLExtensions.cs` (`VariantOf`, `IsOverride`, `TryLoadXml`)
- `S/Utils/ToolBox.cs` (`CorrectFilenameCase`, `CleanUpPath`, `CleanUpPathCrossPlatform`)
- `S/Utils/SaveUtil.cs` (`DefaultSaveFolder`)
- `S/Utils/SafeIO.cs` (thin `File`/`Directory` wrappers)
- `S/Utils/SerializableDateTime.cs`
- `S/Settings/GameSettings.cs` (`SaveCurrentConfig`, `PlayerConfigPath`)
- `S/StatusEffects/PropertyConditional.cs` (operator words used by file-group conditionals)
- `S/Steam/Workshop.cs` (workshop install rewrites `filelist.xml`)
- `S/DebugConsole.cs` (`ErrorCatcher`)
- `C/Sprite/Sprite.cs` (texture path case check)
- `C/ContentManagement/ContentPackage/ModProject.cs` (how the game writes `filelist.xml`)
- `L/Utils/Identifier.cs`
- Install data: `Content/ContentPackages/Vanilla.xml`, `DLC/Home & Harbor/filelist.xml`, `config_player.xml`

## 1. Package file

A package is described by one XML file: `Content/ContentPackages/Vanilla.xml` for
the built-in core package, and `filelist.xml` in the package folder for every other
package (`ContentPackage.FileListFileName`).

### 1.1 Root element

The root element name is **not checked**. Vanilla uses `contentpackage`, the DLC uses
`ContentPackage`, and the game writes `contentpackage` (`ModProject.ToXDocument`). A
document with no root element cannot be loaded at all (see §6).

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
| `checksteamappownership` | bool | `true` if `steamappid` is set, else `false` | Ownership gate for DLC content. abyssal must honour it, never bypass it (AGENTS.md §2.3). |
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

`order` is used only when the "auto order mod list" setting is on (default on): the
enabled regular list is topologically re-sorted so that `Above` puts the *dependency*
above the declaring package (dependency has higher priority) and `Below` puts it below.
A cycle → console error, the list is left as it was.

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
| `BallastFlora`, `MapCreature` | yes | |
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
  loads, that is an error, which fails the package load (§6.3).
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
original creates each source folder if it is missing; abyssal must not (we never write
into the install). Workshop folders that are being installed right now are skipped;
at startup the original deletes half-copied workshop folders (marked by a `.copying`
file), which abyssal must not do either.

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
  in debug builds). abyssal may log it as a warning.

abyssal implements this in the case-insensitive resolver of `abyssal-platform`.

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
   parent copy.

The resulting element is owned by the variant's package. Variants of overridden parents
follow the active parent.

## 6. Errors

### 6.1 Package file

- Unreadable file, broken XML, DTD present, or no root element → the package is not
  listed. Local/DLC: silently skipped (console error). Workshop: the original **deletes
  the installed folder** to force a reinstall; abyssal must not delete anything (we never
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
  whole mod. Warnings do not count. abyssal may choose to be more lenient (skip the
  broken element and report it), but compatibility tests should know the original
  rejects such mods.
- Per-file XML loading: a missing or broken XML file used by a content type is a console
  error ("Couldn't load xml document"), which fails the package as above.

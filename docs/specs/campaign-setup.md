# Single-player campaign setup — the New Game panel (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the content of the
main menu's **New Game** panel: the two-page single-player campaign setup (save name,
map seed, submarine list and preview, campaign settings window, starting crew with
appearance customisation) up to the call that starts the campaign. Written in our own
words; no code copied. "Derived" = follows from reading the code and the data, not yet
seen on screen.

The panel frame, its size and position, the `InnerFrame` that hosts this UI and the
steps run when the New Game button is pressed are in **`main-menu.md` §5.2, §5.3 and
§5.9** and are not repeated. Generic GUI rules are in `gui-layout.md`; styles, fonts,
UI scale and named colours in `ui-style.md`; text lookup and placeholders in
`texts.md`; the config file in `settings.md`; attribute parsing in `xml-reading.md`;
content packages and content types in `content-packages.md`; the whitespace-stripping
text hash in `content-hash.md` §2.3. The Load Game panel (save list) is a separate
spec (not yet written).

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

## Sources

- `C/Screens/CampaignSetupUI/SinglePlayerCampaignSetupUI.cs` (pages, sub list, crew,
  settings window host, start validation)
- `C/Screens/CampaignSetupUI/CampaignSetupUI.cs` (shared: settings list builder,
  setting controls, presets, category filter enum)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (creation, opening steps, per-frame
  update, GUI update list, start-game handler)
- `S/GameSession/GameModes/CampaignSettings.cs` (settings fields, defaults, ranges,
  derived values, saving)
- `S/GameSession/GameModes/CampaignModePresets.cs` (presets and definitions file)
- `S/Settings/GameSettings.cs` (where `campaignsettings` is read and written)
- `S/Items/StartItemSet.cs` (start item sets: identifier, order)
- `S/Enums.cs` (`StartingBalanceAmountOption`, `WorldHostilityOption`,
  `PatdownProbabilityOption`)
- `S/Map/SubmarineInfo.cs`, `C/Map/SubmarineInfo.cs` (`.sub` header values, saved sub
  list, preview image, preview and specs windows)
- `S/ContentManagement/ContentFile/SubmarineFile.cs` and the other sub file types
  (`OutpostFile.cs`, `OutpostModuleFIle.cs`, `WreckFile.cs`, `BeaconStationFile.cs`,
  `NonPlayerSubmarineFile.cs`) (which files feed the saved sub list)
- `S/ContentManagement/ContentPackage/ContentPackage.cs` (accent colour, package tool
  tip, name matching)
- `S/Utils/SaveUtil.cs` (save folders, default save path and numbering, save listing)
- `S/Utils/ToolBox.cs` (random seed, invalid file-name characters), `S/Utils/SafeIO.cs`
  (the invalid character set), `C/Utils/ToolBox.cs` (string truncation)
- `S/Utils/Rand.cs` (random helpers), `S/Utils/Md5Hash.cs` (sub hash)
- `S/Characters/Jobs/JobPrefab.cs` (initial count, UI order, colour, variants)
- `S/Characters/CharacterInfo.cs` (creation: head, attachments, colours, name;
  rename), `C/Characters/CharacterInfo.cs` (icon, appearance customisation menu)
- `S/Networking/Client.cs` (name length limit and name sanitising)
- `C/GUI/GUINumberInput.cs`, `C/GUI/GUIListBox.cs`, `C/GUI/GUIDropDown.cs`,
  `C/GUI/GUITextBox.cs`, `C/GUI/GUIMessageBox.cs`, `C/Fonts/ScalableFont.cs`
  (strikethrough), `C/Screens/NetLobbyScreen.cs` (sub-header helper),
  `S/Serialization/SerializableProperty/SerializableProperty.cs` (value parsing),
  `Libraries/BarotraumaLibs/BarotraumaCore/Extensions/StringFormatter.cs` (float text)
- `C/GameMain.cs` (Escape handling, fixed update step), `S/Timing.cs`
- `S/Plugins/Services/HookDelegates.cs` (radiation-disable hook)
- Install: `Data/campaignsettings.xml`, `Content/Submarines/*.sub`,
  `DLC/Home & Harbor/Content/Submarines/*.sub`, `Content/ContentPackages/Vanilla.xml`,
  `DLC/Home & Harbor/filelist.xml`, `Content/Jobs.xml`, `Content/Items/StartItems.xml`,
  `Content/Characters/Human/Human.xml`, `Content/Characters/Human/names.xml`,
  `Content/UI/style.xml`, `Content/Texts/English/*.xml`, `config_player.xml`

## 1. Lifecycle

### 1.1 Creation

- The setup UI is created **once**, when the main menu is created, inside the New Game
  panel's `InnerFrame` (`main-menu.md` §5.9). It is never rebuilt afterwards (not on
  resolution change, not on language change, not on content change); only parts of it
  are rebuilt by the actions below.
- Creation builds the page container and both pages (§3–§4, §6.2 frame only) and shows
  page 0. The crew is **not** created yet; the sub list is empty.
- The seed box gets a random seed at creation (§2.5).

### 1.2 Opening the panel

Each time the New Game panel is opened (after the tutorial warning check,
`main-menu.md` §5.2), in this order:

1. randomise the crew (§6.1): the crew page columns and appearance menus are rebuilt;
2. go to page 0 (§3.2; the page switch is animated from wherever the container was);
3. fill the save name box with a new default name (§2.4);
4. fill the seed box with a new random seed (§2.5);
5. rebuild the submarine list (§4.4), which selects a random affordable submarine and
   shows its preview.

Not reset on opening: the category filter drop-down keeps its value; the search box
keeps its text but the rebuilt list shows **all** entries of the category (quirk §11);
the current campaign settings are kept.

### 1.3 Ownership of state

- **Current campaign settings**: one process-wide settings value (§2.2), loaded from the
  player config at startup, replaced when the settings window is confirmed, written to
  the player config at that moment.
- **Crew**: the character infos owned by the appearance menus of the crew page; they
  are handed to the new game on start.
- **Selected submarine**: the selected entry of the sub list.

## 2. Data

### 2.1 The saved submarine list and the `.sub` header

**Which files.** Every file of the enabled content packages registered with one of the
submarine-file content types — `Submarine`, `Outpost`, `OutpostModule`, `Wreck`,
`BeaconStation`, `EnemySubmarine`/`NonPlayerSubmarine` (`content-packages.md` §2.1) —
is read into the process-wide saved submarine list when its package loads, and again at
startup. Files that cannot be opened or have no root element are not listed. Which
content type registered a file does not matter later: the setup filters on the
submarine's own `type` attribute.

**File format.** A `.sub` file is a gzip-compressed XML document (a file with the
`.xml` extension is read uncompressed; no extension → `.sub` is appended). The root
element (named `Submarine` in all vanilla files) carries the header attributes below;
the children (structures, items, …) are not needed by the setup UI except for the
preview's crush-depth helper (not used here) and the hash (§7.1).

| Attribute | Value | Default | Meaning for the setup |
|---|---|---|---|
| `name` | string | file name without extension | Internal name. Used for sorting, for the text keys below, and as the copied file name on start. |
| `description` | string | `""` | Description if no text `Submarine.Description.<name>` exists |
| `price` | int | `1000` | Price; compared with the starting balance |
| `tier` | int | from price: > 20000 → 3, > 10000 → 2, else 1 | Shown in the class line |
| `type` | enum name, case-sensitive | `Player` | `Player`, `Outpost`, `OutpostModule`, `Wreck`, `BeaconStation`, `AIControlled`, `Ruin`; `EnemySubmarine` (any case) means `AIControlled`; an unparsable value leaves `Player` |
| `class` | enum name, case-sensitive | `Undefined` | Only read when the type is `Player` (any other type → `Undefined`). `Scout`, `Attack`, `Transport`; legacy `DeepDiver` (exact case) → `Scout`; unparsable → `Undefined` |
| `tags` | flag list | none | `Shuttle`, `HideInMenus`; comma-separated names (spaces allowed), or a number (vanilla writes `0`). Case-sensitive; unparsable → no tags |
| `dimensions` | vector `x,y` (`xml-reading.md` §4.4) | `0,0` | Size in display units; real size = value / 100 metres |
| `cargocapacity` | int | `-1` | Crates; negative = unknown |
| `recommendedcrewsizemin`, `recommendedcrewsizemax` | int | `0`, `0` | Crew size range (row hidden when max ≤ 0) |
| `recommendedcrewexperience` | identifier | `Unknown` | `CrewExperienceLow`/`Mid`/`High` (case-insensitive); legacy `Beginner`/`Intermediate`/`Experienced` map to them; anything else → `Unknown` (row hidden) |
| `requiredcontentpackages` | comma list (also the full-width comma `，`), trimmed | empty | Package names that must be enabled (§4.4) |
| `gameversion` | version `a.b.c.d` | `0.0.0.0` | Shown for non-vanilla subs |
| `previewimage` | base64 of a PNG | none | Preview image (§4.6). A decode failure logs an error and leaves no image. |
| `checkval`, `noitems`, `lowfuel`, `SoldByFaction`, `MinReputationToBuy`, `outposttags`, `triggeroutpostmissionevents`, `layerhiddenbydefault`, type-specific attributes | | | Not used by the setup UI |
| `initialsuppliesspawned`, `ismanuallyoutfitted` | bool | false | Not used by the setup UI; the automatic item placer reads and sets them (`initial-supplies.md` §3–§4) |

Attribute names are looked up as in `xml-reading.md` §2 (case-insensitive). Integer,
float and vector forms follow `xml-reading.md` §4.

Derived values:

- **Display name**: text `Submarine.Name.<name>`, else the internal name.
- **Description**: text `Submarine.Description.<name>`, else the `description`
  attribute.
- **Campaign-listable** ("ignore class"): type `Player` and neither `Shuttle` nor
  `HideInMenus`.
- **Campaign-compatible**: campaign-listable and class not `Undefined`. (A numeric
  `class` such as `7` parses to a value that is not `Undefined`, so it counts as
  compatible and shows the missing text key `submarineclass.7`; derived edge case.)
- **Vanilla submarine**: its path equals the path of a submarine-file entry of the
  vanilla core package (path equality: `content-packages.md` §4.3).
- **Owning package**: the first package among **all** known packages (enabled or not)
  that lists the file; may be none.
- **Required packages installed**: every required name matches an enabled package by
  name or alt name, case-insensitively.

**Checked against the install** (root attributes read from the decompressed files):

| File | `type` | `class` | `tags` | `price` | `tier` | listable / compatible |
|---|---|---|---|---|---|---|
| Barsuk | Player | Attack | `0` | 3999 | 1 | yes / yes |
| Dugong | Player | Scout | `0` | 5000 | 1 | yes / yes |
| Mule | Player | Transport | `0` | 6000 | 1 | yes / yes |
| Azimuth | Player | Scout | `0` | 12000 | 2 | yes / yes (requires `Vanilla`) |
| Hemulen, Selkie, Venture | Player | (absent) | `Shuttle` | 1859, 1299, 1714 | 1 | no |
| KastrullDrone, RemoraDrone | Player | (absent) | `Shuttle, HideInMenus` | 1000 | 1 | no |
| PowerTestSub | Player | Scout | `0` | 6266 | (absent → 1) | not in any package → not listed |
| Outpost module (`Content/Map/Outposts/Outpost.sub`) | OutpostModule | — | `0` | 2381 | 1 | no |
| H&H: DAVKnuckleduster, DTVLogisticalSupremacy, DAVDisproportionateEscalation, DSVMoralCompass | Player | Attack, Transport, Attack, Scout | `0` | 17000, 16000, 25000, 25000 | 2, 2, 3, 3 | yes / yes |
| H&H: ClownSelkie(HeavilyArmed) | AIControlled | — | `Shuttle, HideInMenus` | 1299 | 1 | no |
| H&H: MiningDrone_01, DSVMoralCompassShuttle, DAVEscalation_Turret | Player | (absent) | `Shuttle, HideInMenus` | 1000 | 1, 3, 3 | no |

All vanilla player subs have a `previewimage` (a PNG, base64 starting `iVBORw0KGgo`),
`dimensions`, `cargocapacity`, crew size and experience; vanilla `requiredcontentpackages`
is either empty or `Vanilla`. Root attribute order in the files is irrelevant.

### 2.2 Campaign settings

One value with these fields (attribute names as written in the config and in presets;
matched case-insensitively when read):

| Field | Type | Default | Range / options | Text keys (label / tooltip / option labels) |
|---|---|---|---|---|
| `PresetName` | string | `Normal` | a preset name, or empty for custom | — |
| `TutorialEnabled` | bool | true | | `CampaignOption.EnableTutorial` / `campaignoption.enabletutorial.tooltip` |
| `RadiationEnabled` | bool | false | | `CampaignOption.EnableRadiation` / `campaignoption.enableradiation.tooltip` |
| `MaxMissionCount` | int | 2 | clamped to 1…10 whenever set | `maxmissioncount` / `maxmissioncounttooltip` |
| `WorldHostility` | enum | `Medium` | `Low`, `Medium`, `High`, `Hellish` (hidden) | `worldhostility` / `worldhostility.tooltip` / `worldhostility.low` … `.hellish` |
| `StartItemSet` | identifier | `normal` | a start item set identifier (§2.2.2) | `startitemset` / `startitemsettooltip` / `startitemset.<identifier>` |
| `StartingBalanceAmount` | enum | `Medium` | `Low`, `Medium`, `High` | `startingfundsdescription` / `startingfundstooltip` / `startingfunds.low` … `.high` |
| `CrewVitalityMultiplier` | float | 1.0 | 0.5…2.0, step 0.1 | `campaignoption.maxvitalitymultipliercrew` (+ `.tooltip`) |
| `NonCrewVitalityMultiplier` | float | 1.0 | 0.5…3.0, step 0.1 | `campaignoption.maxvitalitymultipliernoncrew` (+ `.tooltip`) |
| `OxygenMultiplier` | float | 1.0 | 0.2…2.0, step 0.1 | `campaignoption.oxygensourcemultiplier` (+ `.tooltip`) |
| `FuelMultiplier` | float | 1.0 | 0.2…2.0, step 0.1 | `campaignoption.reactorfuelmultiplier` (+ `.tooltip`) |
| `MissionRewardMultiplier` | float | 1.0 | 0.5…2.0, step 0.1 | `campaignoption.missionrewardmultiplier` (+ `.tooltip`) |
| `ExperienceRewardMultiplier` | float | 1.0 | 0.5…2.0, step 0.1 | `campaignoption.experiencerewardmultiplier` (+ `.tooltip`) |
| `ShopPriceMultiplier` | float | 1.0 | 0.1…3.0, step 0.1 | `campaignoption.shoppricemultiplier` (+ `.tooltip`) |
| `ShipyardPriceMultiplier` | float | 1.0 | 0.1…3.0, step 0.1 | `campaignoption.shipyardpricemultiplier` (+ `.tooltip`) |
| `RepairFailMultiplier` | float | 1.0 | 0.5…5.0, step 0.5 | `campaignoption.repairfailmultiplier` (+ `.tooltip`) |
| `ShowHuskWarning` | bool | true | | `campaignoption.showhuskwarning` (+ `.tooltip`) |
| `PatdownProbability` | enum | `Medium` | `Off`, `Low`, `Medium`, `High` | `campaignoption.patdownprobability` (+ `.tooltip`) / `probability.off` … `.high` |

Matches original behaviour: the multiplier ranges are the original's constants (a
default range 0.2…2.0 step 0.1 applies to multipliers without their own entry, which
here are oxygen and fuel). The float ranges are enforced only by the settings window;
values read from the config or a preset are not clamped (only `MaxMissionCount` is).

Value parsing when reading (config element or preset element): first every field is
set to its default, then each attribute whose name matches a field (case-insensitive)
is applied. Booleans: true only for `true` (case-insensitive), anything else false.
Enums: name parsed case-insensitively (a number is accepted too); a failure logs an
error and keeps the default. Ints and floats: invariant culture (`xml-reading.md` §4).

#### 2.2.1 Storage in the player config

- Read at startup from the `campaignsettings` child of `<config>` in
  `config_player.xml` (`settings.md` §1); missing element → all defaults.
- Written as the last child `campaignsettings` whenever the player config is written
  (`settings.md` §8), with **every** field always written, in this order: `PresetName`,
  `TutorialEnabled`, `RadiationEnabled`, `MaxMissionCount`, `WorldHostility`,
  `StartItemSet`, `StartingBalanceAmount`, `CrewVitalityMultiplier`,
  `NonCrewVitalityMultiplier`, `OxygenMultiplier`, `FuelMultiplier`,
  `MissionRewardMultiplier`, `ExperienceRewardMultiplier`, `ShopPriceMultiplier`,
  `ShipyardPriceMultiplier`, `RepairFailMultiplier`, `ShowHuskWarning`,
  `PatdownProbability`.
- Observed value forms in the shipped config (differ from the other config groups):
  attribute names in mixed case as above; booleans `True`/`False`; enums by member name
  (`Medium`); identifier as stored (`normal`); floats in shortest form (`1`). Custom
  settings write `PresetName=""`. A float produced by repeated +0.1 steps may be
  written with float noise such as `1.3000001` (derived from the step arithmetic,
  §5.3; UNVERIFIED: step a multiplier three times in the original, press OK and read
  `config_player.xml`).

#### 2.2.2 Presets and definitions: `Data/campaignsettings.xml`

- A fixed path relative to the game's working directory (the install), **not** a
  content type: mods cannot add or change presets. Read once, the first time it is
  needed. Missing file or no root → no presets and no definitions.
- Root element (vanilla `CampaignSettingPresets`; its name is not checked). Children,
  names matched case-insensitively:
  - `campaignsettings`: one preset, parsed like the config element (§2.2); the preset
    name is its `presetname`. Presets keep file order. Vanilla: `Easy`, `Normal`,
    `Hard`, `Abyssal`.
  - `CampaignSettingDefinitions`: each child defines one derived value; the child name
    is the value's name and each attribute maps an option name (case-insensitive) to a
    number. Vanilla:

    | Definition | Options |
    |---|---|
    | `StartingBalanceAmount` | `low` 6000, `medium` 8500, `high` 10000 |
    | `ExtraEventManagerDifficulty` | `low` −15, `medium` 0, `high` 20, `hellish` 60 |
    | `LevelDifficultyMultiplier` | `low` 0.6, `medium` 1.0, `high` 1.6, `hellish` 10 |
    | `PatdownProbabilityMin` | `off` 0, `low` 0.2, `medium` 0.3, `high` 0.4 |
    | `PatdownProbabilityMax` | `off` 0, `low` 0.9, `medium` 0.9, `high` 1.0 |

  - Other children are ignored. A definition name appearing twice is a fatal error in
    the original (duplicate key while reading; derived). Abyssal: report an error and
    keep the first.
- **Initial money** (the starting balance) = the `StartingBalanceAmount` definition's
  value for the setting's `StartingBalanceAmount` option; missing → error logged and
  8000 (`DefaultInitialMoney`). Cached per settings value. The other derived values
  are used by the campaign, not by this UI (out of scope).
- Vanilla preset values (for tests):

  | Preset | Tutorial | Radiation | Funds | Item set | Missions | Hostility | Crew vit. | Non-crew vit. | O₂ | Fuel | Mission reward | XP | Shop | Shipyard | Repair fail | Patdown | Husk warning |
  |---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
  | Easy | on | off | high | easy | 2 | low | 1.1 | 1.0 | 1.2 | 1.2 | 1.0 | 1.0 | 0.9 | 0.9 | 1.0 | low | on |
  | Normal | on | off | medium | normal | 2 | medium | 1.0 | 1.0 | 1.0 | 1.0 | 1.0 | 1.0 | 1.0 | 1.0 | 1.0 | medium | on |
  | Hard | off | off | low | hard | 2 | high | 1.0 | 1.0 | 0.7 | 0.9 | 1.0 | 1.0 | 1.5 | 1.0 | 2.0 | high | off |
  | Abyssal | off | off | low | hard | 2 | high | 0.9 | 1.1 | 0.4 | 0.8 | 0.8 | 0.8 | 2.0 | 1.2 | 5.0 | high | off |

- Start item sets come from the `StartItems` content type (prefabs with `identifier`
  and `order`, default order 0). Vanilla (`Content/Items/StartItems.xml`): `hard`
  order 0 (label "Low"), `normal` order 1, `easy` order 2 (label "High").

### 2.3 Save folder

- Single-player save folder: the config's `savepath` if non-empty (created if missing,
  with a warning; if creating fails, an error and the default is used), else the
  platform default: the local application data folder +
  `Daedalic Entertainment GmbH/Barotrauma` (Linux:
  `~/.local/share/Daedalic Entertainment GmbH/Barotrauma`). Never inside the install
  (Abyssal rule, `AGENTS.md` §5).
- Save files have the extension `.save`.
- The **list of existing saves** (used by the start check, §7.2) is the union of
  `*.save` files directly in: the default folder (created if missing), the configured
  folder, the legacy folder `Data/Saves` under the working directory (read only), and on
  macOS a legacy Application Support folder; duplicates removed. Listing reads each
  save's session header (cost: every save is opened; see the Load Game spec).

### 2.4 Default save name

1. Base name = text `SaveFile.DefaultName` (English "Save"); if that text is empty,
   the literal `Save`.
2. If `<save folder>/<base>.save` does not exist, the name is `<base>`. Otherwise the
   name is `<base> <i>` for the smallest i ≥ 0 such that `<base> <i>.save` does not
   exist (so: `Save`, `Save 0`, `Save 1`, …; there is no `Save 1` before `Save 0`).
   Only the active save folder is checked (not the default or legacy folders when a
   custom folder is set). Existence follows the file system's case rules.
3. The save folder is created if missing.
4. The box shows the name; the box's character filter (§4.2) is applied to it.

The same numbering is applied to the name the user typed when starting (§7.2).
Special case: a typed name exactly equal to `Save_Default` (case-sensitive) is
replaced by the default base name before numbering (quirk §11).

### 2.5 Map seed

A random string of **8** characters, each drawn uniformly and independently from the
62-character alphabet `A`–`Z`, `a`–`z`, `0`–`9`, using the game's unsynchronised
random generator (not reproducible; Abyssal may use any RNG). The seed box accepts any
text (no filter, no length limit); the string is passed unchanged to the new game,
which derives the map from it (map generation spec, out of scope). An empty seed is not
rejected here (what the map generator does with it: UNVERIFIED, check in the map spec).

## 3. Page container and paging

### 3.1 Structure

- A **horizontal list box** filling the `InnerFrame`, with no style (no padding, no
  background), scroll bar disabled and invisible, arrow-key scrolling off, hover cursor
  `Default`. Its two items are style-less frames, each the full size of the list's
  content area, placed side by side (page 0 left, page 1 right).
- In each page frame: a vertical layout group 0.95 × 0.95 of the frame, centred; the
  page content is built inside it (§4, §6.2).
- After building, every component existing at that moment inside the container (pages,
  their layouts and controls; not the items created later, such as sub entries and crew
  columns) gets "mouse rectangle clamped to parent", so the part of a page scrolled out
  of view cannot be hovered or clicked; drop-down lists are exempt (their list and its
  content are not clamped).

### 3.2 Switching pages

Setting the current page (0 or 1):

1. stores it;
2. for each page: the page frame and **all** its descendants become focusable if it is
   the current page, unfocusable otherwise, and every drop-down inside either page is
   closed;
3. all descendants of the preview description list (§4.6) are made unfocusable.

Note that step 2 overrides components that were deliberately created unfocusable
(price/class labels of sub entries, struck-out unaffordable entries, the appearance
list, labels) — see quirk §11.

The visible scroll position moves toward the page in the update loop (§8.1). Buttons:
**Next** (page 0) → page 1; **Back** (page 1) → page 0. Opening the panel → page 0.

### 3.3 Derived geometry at 1920×1080 (HUD scale 1)

New Game frame 1152×807 (`main-menu.md` §5.3); inner layout 0.9 × 0.9 → 1036×726; the
`InnerFrame` is stretched to fill it (1036×726); each page frame 1036×726; page layout
984×689, centred. Page 0: columns row 984×620 at the top, button row 984×55 starting
at y = 634 (620 + round(0.02 × 689)); left column ≈ 390 px and right column ≈ 586 px
wide with ≈ 8 px between them (the relative spacing is scaled by the stretch factor,
`gui-layout.md` §3). Derived; confirm with the layout unit tests and a screenshot.

## 4. Page 0: save, seed, submarine

### 4.1 Layout

Page layout (vertical, relative spacing 0.02, not stretching):

1. **Columns row**: horizontal layout group 1.0 × 0.9, stretch, relative spacing 0.02:
   - **left column**: vertical layout group, relative size (1.0, 1.0), stretch,
     relative spacing 0.015 (§4.2);
   - **right column**: vertical layout group, relative size (1.5, 1.0), stretch,
     relative spacing 0.015, holding the preview container (§4.6). With stretching the
     columns split the width 1 : 1.5 (40 % / 60 % of the space left by the spacing).
2. **Button row**: horizontal layout group 1.0 × 0.08, child anchor `BottomLeft`,
   relative spacing 0.025 (§4.7).

### 4.2 Left column (top to bottom)

| # | Component | Relative size (of the column) | Min height | Details |
|---|---|---|---|---|
| 1 | Label | 1.0 × 0.02 | 20 px | Text `SaveName`, `SubHeadingFont`, default text-block style |
| 2 | Save name text box | 1.0 × 0.05 | 20 px | Default `GUITextBox` style (with pen icon), overflow clip. Character filter: removes `"` `<` `>` `\|` NUL, the control characters U+0001–U+001F, `:` `*` `?` `\` `/` and `;` from any text put into it (typed, pasted or set) |
| 3 | Label | 1.0 × 0.02 | 20 px | Text `MapSeed`, `SubHeadingFont` |
| 4 | Seed text box | 1.0 × 0.05 | 20 px | Default style, overflow clip, no filter |
| 5 | Label | 1.0 × 0.02 | 20 px | Text `SelectedSub`, `SubHeadingFont` |
| 6 | Category drop-down | 1.0 × 0.02 | (style) | Empty initial label, list of 3 elements: `clientpermission.all` (All), `servertag.modded.false` (Vanilla), `customrank` (Custom); "All" selected at creation (no callback) |
| 7 | Filter row | 1.0 × 0.05 | the search box's min height | Horizontal layout group, stretch (below) |
| 8 | Sub list | 1.0 × 0.65 | — | Default list-box style, plays the select sound on selection; scroll bar auto-hides as usual (§4.4) |

Filter row content:

- a label 0.001 × 1.0 (stretched to almost nothing), text `serverlog.filter`, `Font`,
  alignment `CenterLeft`, no overflow clip, so the text spills to the right over the
  search box; hidden while the search box has keyboard focus, shown again when it loses
  focus (a placeholder). It is drawn **before** the search box (earlier sibling), so it
  is only visible where the text box sprite is transparent (UNVERIFIED: screenshot the
  empty filter box in the original);
- a search text box 1.0 × 1.0, anchored `CenterRight`, `Font`, overflow clip, with a
  clear button (style `GUICancelButton`, 0.6 × 0.6 of the box height (height-based),
  anchored `CenterRight`, 5 px from the edge; clicking empties the text and flashes the
  box frame white). Every text change filters the list (§4.5).

Changing the category drop-down: empty the search box (which re-filters the old list),
store the category, rebuild the sub list (§4.4, so a new random affordable sub is
selected).

### 4.3 Category filter

| Category | Submarines taken from the saved list |
|---|---|
| All (default) | campaign-listable, and not located directly in the downloaded-submarines folder `Submarines/Downloaded` (relative to the working directory; compared as full paths) |
| Vanilla | campaign-listable and vanilla |
| Custom | campaign-listable and not vanilla (downloaded subs included) |

### 4.4 Building the sub list

1. Take the subs of the current category (§4.3).
2. Sort by key = price, plus 100000 if the sub is not campaign-compatible (class
   `Undefined`); ties by **internal name** (not the display name), using the current
   culture's string comparison — which is **ordinal** in every shipped build, because
   all client and server projects enable .NET invariant globalization (see §10). The original sorts with
   an unstable sort; equal price and equal name → unspecified order.
3. Clear the list (and its selection).
4. For each sub in order, **skip** subs that are not campaign-compatible unless the
   debug-draw flag is on (console `debugdraw`; Abyssal: its own debug-draw toggle).
   Otherwise add an entry (below).
5. If the saved list is not empty: among the subs taken in step 1 that are
   campaign-compatible and whose price ≤ the initial money, select one at random
   (uniform, unsynchronised RNG). If there is none, nothing is selected — and the
   preview of the previously selected sub stays on screen (quirk §11).

**Entry** (a text block, size 1.0 × 0.15 of the list content, min height 30 px, style
`ListBoxElement`):

- Text: the display name, truncated with `...` (`ui-style.md` §4.4) to the entry width
  − 65 px − left and right padding (vanilla padding 10 + 10), measured once at build
  time in the entry's font. Text colour = the owning package's accent colour: vanilla
  core package `gui.TextColorNormal` (228,217,167); a DLC its `accentcolor` (Home &
  Harbor `#7EF2FF`); local packages `gui.TextColorBright` (white); Workshop packages
  `MediumPurple`; no owning package → `gui.TextColorBright`.
- Tool tip (rich text): the description and, on a new line, the package tool tip:
  nothing for the vanilla core package, the package name coloured in its accent colour
  for others, `UnknownPackage` in `gui.Red` when there is no owning package. Empty parts
  are skipped.
- Unaffordable (price > initial money, debug draw off): a strikethrough in the text
  colour, thickness 2, extended **5 px** beyond both ends of the text; the entry is not
  focusable (cannot be hovered or clicked, skipped by arrow keys).
- Required packages missing: the tool tip gets a blank line and `ContentPackageMismatch`
  in `gui.Red`; the text colour is multiplied by 0.8 (all channels including alpha).
- Info column: a vertical layout group 0.5 × 1.0 of the entry, anchored `CenterRight`,
  holding two text blocks of 1.0 × 0.5, `SmallFont`, not focusable:
  - top: the price, text `currencyformat` with `[credits]` = the price with thousands
    separators in invariant culture (`8,500`), alignment `BottomRight`, colour
    `gui.Red` if unaffordable else `gui.TextColorNormal`, × 0.8;
  - bottom: the class, text `submarineclass.<Class>`, alignment `TopRight`, colour
    `gui.TextColorNormal` if campaign-compatible else `gui.Red`, × 0.8.
  (So price and class hug the entry's middle line.)

**Expected vanilla list** (no mods, H&H off, default settings: Medium funds = 8500 mk):
Barsuk 3,999 · Dugong 5,000 · Mule 6,000 · Orca 9,000 · Camel 9,900 · Azimuth 12,000 ·
Wallaby 12,000 · Humpback 13,000 · Orca2 13,000 · Typhon 15,000 · Herja 16,500 · R-29
16,500 · Berilia 24,000 · Remora 25,000 · Typhon2 30,000 · Kastrull 31,000 ·
Winterhalter 32,000 (17 entries; the shuttles and drones are not listed). Affordable:
Barsuk, Dugong, Mule; everything from Orca on is struck out. With H&H enabled,
DTVLogisticalSupremacy (16,000) sorts before Herja, DAVKnuckleduster (17,000) after
R-29, and DAVDisproportionateEscalation, DSVMoralCompass (25,000) before Remora — all in
the DLC accent colour. Low funds (6000): the same three affordable; High (10000): also
Orca and Camel.

### 4.5 Search filter

On every text change of the search box, each entry is visible iff the filter text is
empty or the entry's **display name** contains the filter text, compared
case-insensitively (ordinal case folding; the filter is not trimmed). Hidden entries do
not take space (`gui-layout.md` §10.7). The filter is not re-applied when the list is
rebuilt (quirk §11).

### 4.6 Selection and the preview

Selecting an entry (click, arrow keys, or from code):

1. The preview container is cleared (its parent layout is recalculated first).
2. If the entry carries no submarine, the selection is accepted and nothing is shown.
3. If the sub's price > the initial money and debug draw is off: go to page 0, disable
   **Next**, and **refuse** the selection (the previously selected entry stays
   selected, but its preview is gone). Reachable only when the struck-out entry is
   focusable again (quirk §11).
4. Otherwise enable **Next** and build the preview window into the container.

**Preview container**: a vertical layout group filling the right column (stretch).

**Preview window** (a style-less frame filling the container):

- **Image button** 1.0 × 0.5 (top half), no style, tool tip `previewsubmarine`,
  focusable only when the sub's XML is available; clicking opens the full-screen
  submarine preview (`C/Screens/SubmarinePreview.cs`; Abyssal: `view/sub_preview.rs`, test
  `the_picture_opens_the_preview`).
  - Image source: the sub's preview image, else the preview image of the first saved
    sub whose internal name equals this one's (case-insensitive).
  - No image: a text block filling the button with `SubPreviewImageNotFound` if the sub
    is in the saved list, else `SubNotDownloaded`.
  - Image: a black frame filling the button (black in every state, not focusable); in it
    the image, 0.98 × 0.98, centred, scaled to fit its smaller extent
    (`gui-layout.md` §10.2), not focusable; over it an `InnerGlow` frame tinted black
    filling the black frame, not focusable.
  - When the XML is available: an `ExpandButton` icon, 0.12 × 0.12 of the button height
    (square), anchored and pivoted bottom-right, offset trunc(0.03 × button height) px
    from the corner on both axes, white in every state.
- **Specs list** 1.0 × 0.5, anchored `BottomCenter`: default list-box style, scroll bar
  visible (auto-hide), item spacing 5 px, selection mode none. Contents (font F =
  `SmallFont` if the preview container is narrower than 350 px, else `Font`):
  1. **Name**: the display name, `LargeFont`, `CenterLeft`, width = list content width
     in pixels, height = the measured (wrapped) name height + trunc(11 × GUI scale) / 2;
     min height = the text height; not focusable; horizontal auto-scale on.
  2. **Class line**: text `submarine.classandtier` with `[class]` =
     `submarineclass.<Class>` and `[tier]` = `submarinetier.<Tier>`; or `shuttle` if
     the sub has the `Shuttle` tag. `SubHeadingFont`, `CenterLeft`, width = 0.6 × list
     width (pixels), height = measured; tool tip = `submarinetierandclass.description`,
     blank line, `submarineclass.<Class>.description`; hover colour transparent.
  3. **Rows**: each row is a label text block, 0.6 of the content width, height from
     its text, `TopLeft`, font F, wrapping, not focusable, with the value as a child
     text block 0.4/0.6 of the label's width (= 0.4 of the content), anchored at the
     label's top-right with its top-left pivot (so it sits right of the label), same
     font, wrapping, not focusable. Except where noted, the row's min height is set to
     the value's height. Rows, in order, each only when its condition holds:

     | Condition | Label key | Value |
     |---|---|---|
     | price > 0 | `subeditor.price` | `currencyformat` with the price (invariant thousands separators); row min height **not** set from the value |
     | dimensions ≠ 0 | `Dimensions` | `DimensionsFormat` with `[width]`, `[height]` = trunc(dimension / 100) |
     | always | `cargocapacity` | `cargocapacityformat` with `[cratecount]`, or `unknown` if negative |
     | crew size max > 0 | `RecommendedCrewSize` | `<min> - <max>` (literal, not localised) |
     | experience known | `RecommendedCrewExperience` | text key = the level name (`CrewExperienceLow`/`Mid`/`High`) |
     | required packages | `RequiredContentPackages` (label does **not** wrap) | names joined by `, ` |
     | not vanilla | `serverlistversion` | the `gameversion` as `a.b.c.d` |

  4. A spacer frame 1.0 × 0.05 (style-less).
  5. If the description is not empty: a header (`SaveSubDialogDescription`, falling
     back to `WorkshopItemDescription`), `Font`, wrapping, upper case; then the
     description, font F, wrapping; both not focusable.
  6. All text blocks of the list except the name and the description text are scaled
     to one common auto-fit text scale (the smallest scale any of them needs); then the
     list re-lays out.

Example (Azimuth, English, `Font`): "Azimuth" / "Scout (Tier II)" / Price 12,000 mk /
Dimensions 40x10 m / Cargo capacity 8 crates / Recommended crew size 3 - 5 /
Recommended crew experience Intermediate / Required content packages Vanilla /
(no game version: vanilla) / DESCRIPTION / the description text.

### 4.7 Page 0 button row

Horizontal, child anchor `BottomLeft`, relative spacing 0.025:

| Component | Relative size | Details |
|---|---|---|
| Starting balance text | 0.3 × 1.0 | `Font`, colour `gui.Green`, `CenterLeft`. Live text (re-evaluated every frame): `campaignstartingmoney` with `[money]` = max(initial money − selected sub's price, 0), invariant thousands separators. English: "Starting balance: 4,501 mk" for Barsuk at 8,500 |
| Settings button | 0.25 × 1.0, anchor `CenterLeft` | Default `GUIButton` style, text `SettingsButton`; opens the campaign settings window (§5) |
| Next button | 0.4 × 1.0, anchor `BottomRight` | Default style, text `Next`; go to page 1. Enabled by default; disabled only by a refused selection (§4.6 step 3) until a valid sub is selected |

Next does **not** require a selected sub: with nothing selected the user can reach page
1, and Start then does nothing (§7.1).

## 5. Campaign settings window

### 5.1 Window

Opened by the Settings button. A message box (`gui-layout.md` §10.10) of type
`Default` with an empty header, no body text and one button `OK`; size = (0.25 × screen
width, 0.5 × screen height), at least 450 × 350 px (1920×1080: 480 × 540). Inside the
box content (its vertical layout group): a vertical layout group 0.95 × 0.8 of the
content, anchored `TopCenter`, holding:

1. **Preset row**: horizontal layout group 1.0 × 0.14, child anchor `CenterLeft`, min
   height = the drop-down's height:
   - label 0.5 × 1.0, text `campaignsettingpreset`;
   - drop-down 0.5 × 1.0, list size = number of presets + 1 elements: first `Custom`
     (text `karmapreset.custom`, no data), then each preset in file order, labelled
     `preset.<name>` falling back to the raw name. Initially selected: the preset whose
     name equals the current settings' preset name case-insensitively, else `Custom`.
2. **Settings list**: a list box 1.0 × 0.86 (default style), item spacing
   trunc(5 × GUI scale), holding in order:

| # | Kind | Field / content |
|---|---|---|
| 1 | Sub-header | `campaignsettingcategories.general` |
| 2 | Tick box | Tutorial (single-player only) |
| 3 | Tick box | Jovian radiation (see below) |
| 4 | Sub-header | `campaignsettingcategories.resources` |
| 5 | Carousel | Start item set: the start item sets ordered by their `order` (stable), labels `startitemset.<identifier>` falling back to the raw key text; initial = the set equal to the current value, else the **second** option |
| 6 | Carousel | Starting balance: Low, Medium, High; initial = current, else the second |
| 7 | Int input | Max missions per round, 1…10, step 1 |
| 8 | Float input | Mission reward multiplier |
| 9 | Float input | Experience reward multiplier |
| 10 | Float input | Shop price multiplier |
| 11 | Float input | Shipyard price multiplier |
| 12 | Sub-header | `campaignsettingcategories.hazards` |
| 13 | Carousel | World hostility: Low, Medium, High, Hellish (hidden); initial = current, else the second |
| 14 | Float input | Crew vitality multiplier |
| 15 | Float input | Non-crew vitality multiplier |
| 16 | Float input | Oxygen tank capacity multiplier |
| 17 | Float input | Reactor fuel multiplier |
| 18 | Float input | Repair fail damage multiplier |
| 19 | Carousel | Security inspection probability: Off, Low, Medium, High; initial = current, else the second |
| 20 | Tick box | Show husk infection warning |

Labels, tool tips, ranges and steps: §2.2. Fewer than two start item sets → the
original fails building the window (index out of range; derived). Abyssal: fall back to
the first set, or an empty carousel when there are none, and report it.

**Radiation**: plugins may register a "disable Jovian radiation" hook that returns a
flag and a rich tool tip; all hooks are called and the **last** one's answer counts.
When disabled: the tick box is unticked and disabled, and the description's and the
tick box's tool tip is the hook's text instead of the normal one. Whether the Home &
Harbor plugin registers this hook: UNVERIFIED (would need reading the DLC plugin
assembly — allowed for interoperability, `AGENTS.md` §2.1 — or observing the box with
the DLC enabled). Abyssal without plugin support: never disabled.

### 5.2 Row building blocks

Sub-header: text block 1.0 × 0.055 of the list content, min height trunc(28 × GUI
scale), `SubHeadingFont`, alignment `BottomLeft`, colour `gui.TextColorBright`, not
focusable.

Every setting row ("setting base"): a horizontal layout group 1.0 × 0.14 of the list
content, child anchor `CenterLeft`, min height = the description's text height; in it:

- the description text block, width h × 1.0 height (h = 0.55 for inputs and
  carousels, 0.625 for tick boxes), `SmallFont` if the list content is narrower than
  320 px else `Font`, wrapping, tool tip = the setting's tool tip;
- an input container (1 − h) × 0.8, horizontal layout group, child anchor
  `CenterLeft`, relative spacing 0.05, stretch, **fixed size** (`gui-layout.md` §2.2).

Then, per kind:

- **Tick box**: in the input container a layout group 0.375 × 1.0 (child anchor
  `Center`) holding a tick box filling it with an empty label; the box itself is
  excluded from layout and placed `CenterLeft`. The row's min height becomes the tick
  box's min height. Tool tip as the description.
- **Int / float input**: minus button (1 × 1 of the container height, height-based
  square, style `GUIMinusButton`), a number input (§5.4) filling the rest (anchor
  `Center`, own style `GUITextBox`, inner text box style `GUITextBoxNoIcon`, text
  centred, tool tip), plus button (square, `GUIPlusButton`). Int: the **row's** min
  height becomes the number input's min height. Float: the **input container's** min
  height is set instead (the row keeps the text-height min; quirk §11).
- **Carousel**: left button (square, `GUIButtonToggleLeft`), a style-less frame filling
  the rest that holds a hidden int number input (the option index) and, over it, a
  non-focusable text box (default style, no pen icon, centred) showing the option
  label; right button (square, `GUIButtonToggleRight`). The row's min height becomes the
  number input's min height.

### 5.3 Control behaviour

- **Carousel buttons**: hidden options are those at the **end** of the option list that
  are marked hidden (only `Hellish`). Limit L = option count − trailing hidden count,
  or the full count while Shift is held. New index = (clamp(index ± 1, −1, L)) mod L,
  taken positive. So the arrows wrap around within the visible options; Shift-click
  reaches `Hellish`; from `Hellish` without Shift, right → `Low`, left → `High`.
- **Number input buttons**: click → ±step, then clamp to the range; holding a button
  repeats the step every update after an initial **0.5 s** delay; click sounds
  `Increase`/`Decrease` (`gui-layout.md` §12). A button is disabled while the value is
  at its end of the range. Float values are shown with **one decimal** in invariant
  culture (`F1`), but the stored value keeps full float precision (repeated 0.1 steps
  accumulate float error; the value returned to the settings is the unrounded one).
- **Typing** in a number input: int boxes accept only digits and `-`, float boxes digits,
  `.` and `-`; every edit parses the text (empty or `-` → 0; unparsable → previous
  value kept) and reports a change **without clamping**; clamping happens when the box
  loses focus or Enter is pressed. (UNVERIFIED whether pressing OK while a float box
  still has focus clamps first: type `9` in a 0.5…2.0 box, click OK directly, read the
  config.)
- **Presets**: choosing a preset in the drop-down copies all of its values into the
  controls (the tutorial box only in single-player; float values rounded to one
  decimal) without switching back to Custom. Choosing `Custom` changes nothing. Any
  user change of any control switches the drop-down to `Custom` (the selected preset's
  values stay in the controls).
- **OK**: build a new settings value from the controls: preset name = the selected
  preset's name, or empty for Custom; tutorial (single-player: the tick box); all other
  fields from their controls. Then: make it the current settings; if its initial money
  differs from the previous settings' initial money, rebuild the sub list (§4.4) and,
  if the previously selected sub is still affordable, select it again (replacing the
  random choice); write the player config (`settings.md` §8); close the window.
- There is no Cancel button, and Escape does not close the window (§8.2). Enter does
  nothing in this box.

### 5.4 Number input (component, not yet in `gui-layout.md`)

A composite: a horizontal stretching layout group filling it, a text box (style
`GUITextBoxNoIcon`, overflow clip, no clamping of typed text, caret in the text colour),
and either built-in plus/minus buttons (style children `PlusButton`/`MinusButton`,
stacked in a button area) or, as here, two external buttons given by the caller and
forced visible. Modes int/float; optional min/max; step (0 → 1 for ints; for floats
with both bounds: clamp(round(min + (max − min) × 0.01, d), 0.1, 1000) with
d = trunc(lerp(3, 0, clamp((max − min − 10) ÷ 990, 0, 1))) decimals, rounding ties to
even — note it is `min` plus 1 % of the range, not 1 % of the range; a float input
without **both** bounds has step 0, its minus button does nothing and its plus button
adds 0); in automatic button visibility the plus/minus buttons are shown for ints and
for floats with both bounds, hidden otherwise; optional wrap-around (unused here);
min size = the text box's min size. Setting the value from code updates the text, which
reports a change. Behaviour as in §5.3. (Step and visibility rules:
`character-editor/04-params-panel.md` §3.4; live unclamped value reporting:
`sub-editor/05-sub-info-and-load.md` §1.)

## 6. Page 1: crew

### 6.1 Randomising the crew

1. For every job prefab in prefab-collection order (`content-packages.md` §5.2), create
   `InitialCount` crew members (job attribute `initialcount`, default 0). Each gets a
   variant chosen uniformly from 0 … variants − 1 (variants = the number of `ItemSet`
   children of the job; 0 variants → variant 0) and a new human character info
   (species `human`) with that job and variant (§6.4).
2. If that produced nobody: log the error "no starting crew" (the original's message
   tells mod authors to set `InitialCount`) and a warning, then take the **first three
   job prefabs in collection order — hidden jobs included** — one member each.
3. Sort by the job's `CampaignSetupUIOrder` (attribute `campaignsetupuiorder`, default
   10), ascending; equal orders in unspecified order (unstable sort).
4. Clear the crew columns list, dispose the old appearance menus (§6.6: their head
   lists are removed), and build one column per member (§6.3).

Vanilla (`Content/Jobs.xml`): captain (initial 1, order 0, 3 variants), engineer (1,
order 1, 2 variants), mechanic (1, order 2, 2 variants); security officer, medical
doctor, assistant and all hidden jobs have initial count 0. So the vanilla crew is
Captain, Engineer, Mechanic, left to right.

### 6.2 Page layout

Page layout (vertical, relative spacing 0.01):

1. Header: text `Crew`, `SubHeadingFont`, alignment `TopLeft`, 1.0 × 0.04.
2. Crew columns: a **horizontal** list box 1.0 × 0.86, default list-box style.
3. Button row: horizontal layout group 1.0 × 0.08, child anchor `BottomLeft`, relative
   spacing 0.2: **Back** (0.4 × 1.0, anchor `BottomRight`, text `Back`; go to page 0)
   and **Start** (0.4 × 1.0, anchor `BottomRight`, text `StartCampaignButton`; §7).

### 6.3 Crew column

A vertical layout group, width max(1 / member count, 0.33) of the list content, full
height (vanilla, 3 members: one third each; more than 3 members scroll horizontally).
Top to bottom:

| Component | Relative size | Details |
|---|---|---|
| Portrait | 1.0 × 0.275 | A custom component that draws the character's portrait (head with attachments and colours, §6.3.1) |
| Job row | 1.0 × 0.05 | Style-less frame holding the job name text block (fills it; text = the job's name `JobName.<identifier>`, colour = the job's `uicolor`, default white; default text-block style and alignment) and the randomise button (§6.5) |
| Name box | 1.0 × 0.1 | Text box, default style, overflow clip, max length **32** characters; text = the member's name; state "random" initially |
| Appearance frame | 1.0 × 0.6 | Style-less frame holding the appearance menu (§6.6) without its own portrait |

Name box behaviour:

- Enter → release focus.
- Losing focus: if the text is empty or white space → a new random name (§6.4) and
  state "random"; otherwise rename the member (sanitised: trimmed, CR/LF and LF and CR
  → space, cut to 32 characters, characters below U+0020 → `?`) and state "user". The
  box then shows the member's resulting name. Renaming does not change the member's
  "original name" (it stays the generated one).
- Whenever the appearance menu reports a head switch (§6.6), a member in state "random"
  gets a new random name (also when the user only picked another head).

#### 6.3.1 Portrait

Drawn every frame from the member's current head — including a head or colour that is
only being previewed (§6.6). Source: `C/Characters/CharacterInfo.cs` (the character
icon drawn by the custom component the setup creates).

- **Head sprite**: the species ragdoll's `Head` limb `<sprite>`: its texture with the
  `[VAR]` replacement for the head preset (`character-rendering.md` §13.1), its source
  rectangle size (w, h) (zero = the whole texture) moved to the preset's sheet cell
  (`(w·c, h·r)`, `character-rendering.md` §13.2), pixel origin = relative origin × (w, h).
- **Scale** s = min(rect width / w, rect height / h). The head's pixel origin is placed
  at the rectangle's centre (so a head whose origin is not (0.5, 0.5) is off-centre).
  No flip (the HUD portrait flips; this one does not).
- **Head colour**: drawn through the threshold tint effect (`character-rendering.md`
  §5.4: highlight threshold 0.6, multiplier 0.8, no cutoff) with the head limb's
  `<tintmask>` texture at the same cell (no mask element → a white mask) and the skin
  colour as the vertex colour: only masked texels take the skin colour.
- **Attachments**, after the head, in the order face attachment, beard, moustache, hair
  (each chosen wearable element's `<sprite>` children in document order); later ones are
  in front. Each goes through the same threshold tint effect with a **white** mask, so
  every texel becomes saturate(texel × colour + highlight), alpha = texel alpha × colour
  alpha. Colour: hair colour for hair, facial hair colour for beards and moustaches,
  white for face attachments. Source rectangle (`inheritsourcerect`, default true): the
  wearable's own `sheetindex` × (w, h) when written, else the head preset's cell; size
  (w, h). Origin (`inheritorigin`, default true): the head's pixel origin; otherwise the
  wearable's own origin. Same position and scale as the head; the wearable's own
  `scale` and `rotation` are not used here.
- No "hair with hat", husk or herpes sprites, no worn items, no damage overlays.
- Head sprite tags (`character-rendering.md` §13.1, tagged texture files) apply to the
  head texture as in the world; vanilla has none.

Abyssal: the portrait is composed on the CPU into one image (premultiplied texels,
the formula above, "over" blending) whenever the shown head changes, and drawn as one
textured quad; compositions are cached by (preset, attachments, colours).

### 6.4 Character info creation (pointer)

What the setup needs from character info creation (full spec belongs to a future
character-info spec; sources `S/Characters/CharacterInfo.cs`,
`S/Characters/Jobs/Job.cs`):

- the species' character config (`Content/Characters/Human/Human.xml`): when it uses
  specifier tags, hair, facial hair and skin colour lists (weighted, attributes
  `haircolors`, `facialhaircolors`, `skincolors`), the head presets (`Heads/Head` with
  `tags` and `sheetindex`), variable tags (`Vars/Var`, vanilla `GENDER` = female,
  male), the menu category variable (`MenuCategory var`, default `GENDER`), head
  attachments;
- a random head preset (uniform), then random hair, beard, moustache and face
  attachment indices (weighted among those valid for the head), then random colours
  (weighted);
- a job (skills randomised from the job prefab; out of scope);
- a random name from the names file (`names path`, vanilla
  `Content/Characters/Human/names.xml`): the file's `format` (vanilla
  `[firstname] [lastname]`), each `[element]` placeholder replaced by a random value of
  that element name among entries whose `tags` are all in the head preset's tags;
- a personality trait and a salary (not shown here).

All random choices use the unsynchronised RNG.

The head is kept as the preset plus four **list indices** (hair, beard, moustache, face
attachment; index 0 = none, `character-rendering.md` §13.3) and three colours. A list
index out of range of the current head's list draws nothing (the original logs a
warning) but is kept: switching from a male head with beard 5 to a female head (no
beards) and back shows beard 5 again.

The game session receives these character infos as they are (§7.2 step 4): the head,
attachments, colours, name, job and variant chosen here are those of the crew in the
first round.

### 6.5 Randomise button

The appearance menu creates a randomise button (style `RandomizeButton`, 0.12 × 0.12 of
its frame, smallest-side basis, anchored bottom-right, relative offset (0.01, 0.005)).
The setup moves it into the job row: the job row's previous button (if any) is removed,
the new one is re-parented there and resized to relative 1.3 × 1.3 — with the
smallest-side basis that is a square of 1.3 × the job row's height, anchored bottom-
right of the job row with relative offset (0.01, 0.005) of the row, so it sticks out
above the row and overlaps the name's right end. This is repeated every time the menu
rebuilds itself (head switch, randomise).

Clicking it: a new random head preset (uniform), random attachments and colours (as at
creation), rebuild the appearance menu, refresh the portrait, report a head switch
(→ new random name if the name is in state "random", and the new randomise button moves
into the job row).

### 6.6 Appearance menu (pointer with the visible structure)

Built inside the appearance frame (full width, since the setup asks for no portrait in
the menu). Requires character prefabs and head sprites (§9); visible structure:

- A list box (default style) filling the frame, not focusable, never takes keyboard
  focus. Items, each 1.0 × 0.166 of the list content: a vertical layout group with a
  label (1.0 × 0.5, `SubHeadingFont`) and a style-less frame (1.0 × 0.5) holding the
  control, 0.6 of the width (centred) unless noted:
  1. **Menu category** (label = text of the category variable name, vanilla `gender`
     "Gender"; control full width): a horizontal stretching layout group, relative
     spacing 0.05, one button per tag of that variable, style `ListBoxElement`, label =
     text of the tag (`male`, `female`), ordered by the **tag identifier** (not its
     translated text) descending, ordinal (vanilla: male, female → Male, Female in
     every language); the button whose tag is in the current head's tags is selected.
     Clicking opens the head selection list (below) for that category.
  2. **Attachment sliders**, each only when the head has at least one valid attachment
     of the kind: `FaceAttachment.Hair`, `FaceAttachment.Beard`,
     `FaceAttachment.Moustache`, `FaceAttachment.Accessories` (face attachments). Style
     `GUISlider`, range 0…count, step 1, bar size 1 / (count + 1), initial = current
     index; moving it sets the index (the rounded slider value) and refreshes the
     portrait. count = matching attachments of the kind, without the empty entry.
  3. **Colour selectors** (control 0.4 wide): `Customization.HairColor` (when hair
     attachments exist), `Customization.FacialHairColor` (when beard or moustache
     attachments exist), `Customization.SkinColor` (always). A drop-down whose list is
     1.75 × as wide, in grid layout: one `ListBoxElement` cell (0.25 × 1/3 of the list)
     per colour of the species' list, each with a colour swatch (0.75 of the cell,
     smallest-side basis, centred, outline = half-way between black and the colour). The
     drop-down button shows a swatch of the current colour (0.7 × 0.7, `CenterLeft`,
     relative offset 0.05). Hovering a cell previews that colour on the character;
     leaving restores it; selecting sets it.
     Details: the drop-down has the default 4 elements, so its list is 1.75 × the
     drop-down's width and 4 × its height, below it (anchor `BottomCenter`, pivot
     `TopCenter`, `gui-layout.md` §10.8); the button has no text. The cell of the current
     colour (the first cell with that colour; vanilla skin colours contain a duplicate)
     is selected. The drop-down button's swatch shows the colour on the character,
     preview included. Grid layout = cells left to right, 4 per row, rows of 1/3 of the
     list content height (vanilla 16 colours: 4 rows, 3 visible, the list scrolls).
- **Head selection list** (opened by a category button): a list box on the canvas
  (outside the panel), width = the appearance frame's width, height = width × (head
  sprite height / width) × 0.6, placed at the frame's left edge and the clicked button's
  bottom; follows the frame on resize. Behind its content an `OuterGlow` frame tinted
  black, 1.25 × 1.25 of the list background, centred. Rows of up to 4 head buttons
  (rows 1.0 × 0.333, buttons 0.25 × 1.0, style `ListBoxElementSquare`, outline and
  pressed colour white × 0.5), one per head preset of the chosen category whose sprite
  file exists, each showing the head sprite cut from the head sheet, scaled to fit; the
  current head is selected. Hovering a head other than the current one previews it on
  the character (keeping the list indices and colours); moving off restores the current
  head. Clicking switches to it keeping the list indices and colours (§6.4), rebuilds
  the menu (which drops the list) and reports a head switch. The black glow's centre is
  opaque, so the list shows as a black box with a soft edge. The list closes when the
  primary mouse button is held anywhere outside it
  (checked in the update, §8.1). It is added to the GUI update list after the screen's
  own UI (on top) while the New Game panel is selected.
- In debug builds of the original a magenta "copy XML" button also appears; not
  reproduced.
- Sounds (`audio.md`, `gui-layout.md` §12): only the generic component sounds — `Select`
  on clicking the randomise, category and head buttons and the drop-down button, on
  choosing a colour, and on starting a slider drag. Previews make no sound.
- Abyssal (text rule, `AGENTS.md` §5): the original draws these labels unscaled and
  lets a too-long one stick out; Abyssal shrinks the job name, the item labels and the
  category button labels horizontally (auto-scale) only when they would not fit.

## 7. Start

### 7.1 Validation in the setup (Start button)

In order; the first failing step stops:

1. Save name empty or white space → flash the save name box in `gui.Red`
   (`gui-layout.md` §4.5 flash, default duration); nothing else.
2. No submarine selected → **nothing happens** (no message).
3. Selected sub has class `Undefined` (only possible with debug draw) → message box
   (simple form, `gui-layout.md` §10.10) header `error`, text
   `undefinedsubmarineselected`.
4. The sub's MD5 hash (the whitespace-stripping text hash of the sub's XML document,
   `content-hash.md` §2.3; computing it may block until a background hash task ends)
   has an empty string form → the selected entry's text turns dark red (`DarkRed` × 0.8),
   the entry becomes unfocusable and the list selection is cleared (the preview stays).
   In the original this cannot normally happen (an unreadable file fails earlier);
   Abyssal: apply this when the sub file cannot be read or hashed.
5. Save path = the save folder + the typed name, numbered like §2.4 if a file with that
   name already exists (so an existing name is silently changed to `<name> 0`, …).
6. Settings = the current campaign settings.
7. Confirmation prompts, then the hand-off (§7.2) with (sub, save path, seed box text,
   settings):
   - required packages missing → message box header `ContentPackageMismatch`, text
     `ContentPackageMismatchWarning` with `[requiredcontentpackages]` = the required
     names joined by `, `, buttons `Yes`, `No`. Yes: close it, then hand off only if no
     other message box is open. No: close.
   - the sub has the `Shuttle` tag → message box `ShuttleSelected` / `ShuttleWarning`,
     `Yes` / `No`. Yes: hand off, then close. No: close. (Shuttles are never listed, so
     this is dead in practice; if both prompts apply, the package prompt's Yes does not
     start because the shuttle prompt is still open.)
   - otherwise hand off immediately.

### 7.2 Hand-off (main menu start handler)

1. Empty save path → stop.
2. If the list of existing saves (§2.3) contains a file whose path equals the save path
   exactly → message box `SaveNameInUseHeader` / `SaveNameInUseText` (simple form);
   stop. Because step 5 of §7.1 already numbered the name, this is effectively
   unreachable (derived; reachable only if a file appears in between).
3. No submarine → message box `SubNotSelected` / `SelectSubRequest`; stop. Unreachable
   from the single-player setup (§7.1 step 2 returns first).
4. **Out of scope from here** (campaign specs): create the temporary save folder
   (`<save folder>/temp`), copy the sub file there as `<internal name>.sub` (an I/O
   error logs an error and stops), load that copy as the campaign sub, create the game
   session in single-player campaign mode with the save path, the settings and the
   seed, replace the session's crew with the setup's character infos (column order),
   and call the single-player campaign's "load new level". These are
   `MainMenuScreen.StartGame` → `new GameSession(…, GameModePreset.SinglePlayerCampaign,
   settings, mapSeed)` → `SinglePlayerCampaign.LoadNewLevel()` in the reference.

## 8. Update, input, rebuilds

### 8.1 Update

Run by the main menu's update only while the New Game panel is selected
(`main-menu.md` §1.4), once per fixed update step (60 Hz):

1. Target scroll = current page / (page count − 1) (0 or 1). The page container's
   scroll moves 20 % of the way toward it (linear interpolation with factor 0.2 per
   step) and snaps to the target when within 0.001. (About 31 steps ≈ 0.5 s for a full
   switch; Abyssal must run it per 60 Hz step, not per rendered frame.)
2. Each appearance menu updates: close its head selection list on a primary-button
   press outside it; update the head hover preview.
3. The hover cursor of the page container and its content is forced to `Default`.

Every frame the starting balance text re-evaluates (§4.7). The appearance menus' head
selection lists are added to the GUI update list after the screen's UI while the panel
is selected.

### 8.2 Input

- Mouse: as described per component. Keyboard: arrow keys move the selection in the
  sub list while it has keyboard focus (skipping hidden and unfocusable entries,
  `gui-layout.md` §10.7); the page container ignores arrow keys.
- Escape (global handler, `main-menu.md` §9): if a text box has keyboard focus it loses
  it (a crew name box then commits its rename, §6.3); otherwise nothing in this panel
  reacts — Escape closes neither the settings window, nor a head selection list, nor
  the simple message boxes.
- Enter: in a crew name box releases focus; in the simple message boxes presses OK.

### 8.3 Resolution, language and content changes

- **Resolution change**: nothing here is rebuilt (`main-menu.md` §7); everything
  re-lays out from relative sizes. Values computed once in pixels stay as they were
  until the next rebuild: sub entry truncation (rebuilt on next open, category change
  or funds change), the specs list's name and class widths and common text scale
  (rebuilt on next selection), the settings window's font choice and fixed-size input
  containers (rebuilt on next opening), the message-box size. The head selection list
  follows its frame.
- **Language change**: texts from text keys are re-looked-up lazily (`main-menu.md`
  §8) — labels, buttons, job names, specs labels. Not updated until rebuilt: sub entry
  names (stored as plain truncated text), the default save name already in the box,
  crew names. Abyssal rule as in `main-menu.md` §8.
- **Content change** (packages enabled/disabled): the saved submarine list changes, but
  the visible sub list only changes on its next rebuild; job and character prefabs used
  by the crew are re-read on the next opening.

## 9. Dependencies on systems Abyssal does not have yet

| Needed | Used for | Stub until available |
|---|---|---|
| Saved submarine list (sub files of enabled packages, header parse of §2.1) | Sub list, preview | Implementable now (gzip + XML header) |
| PNG decode of `previewimage` + texture upload | Preview image | Show `SubPreviewImageNotFound` |
| Submarine MD5 (whitespace-stripped text hash of the whole document) | Start validation §7.1 step 4 | Implementable now (`content-hash.md` §2.3) |
| `Data/campaignsettings.xml`, campaign settings value, config read/write | Settings, initial money | Implementable now |
| `StartItems` prefabs (identifier, order) | Start item set carousel | Minimal prefab loader |
| `Jobs` prefabs (identifier, `initialcount`, `campaignsetupuiorder`, `uicolor`, number of `ItemSet` children, `hiddenjob`) | Crew composition and job row | Minimal prefab loader |
| Character prefabs and character info (species config, heads, vars, colours, names file, head attachments, job skills) | Crew members, names, appearance menu | Available (2026-12-21) |
| Character portrait and head sprite rendering | Portrait, head selection list | Available (2026-12-21; portrait composed on the CPU, §6.3.1) |
| Plugin hooks | Radiation tick box | None registered |
| Full-screen submarine preview | Image button click | Opens it (2026-12-22) |
| Game session / campaign start | Hand-off §7.2 step 4 | Log and stay on the menu |
| GUI: number input (§5.4), horizontal list box used as a pager, strikethrough extension, live text getter, common text-scale normalisation, grid drop-down with non-text items, mouse-rectangle clamping flag | Throughout | Implement in the GUI crate |

## 10. Abyssal decisions to make / proposals

1. **RNG**: all random choices here (seed, default sub, crew, appearance, names) use the
   original's unseeded generator; nothing is compatibility-critical. Abyssal may use
   any RNG.
2. **Sorting ties**: the original compares internal names with the current culture's
   comparison, but every shipped build (`WindowsClient.csproj`, `LinuxClient.csproj`,
   `MacClient.csproj` and the servers) sets `InvariantGlobalization`, under which
   culture-aware comparisons are **ordinal** (UTF-16 code unit order, so uppercase before
   lowercase). No ICU/NLS collation is involved. Revised proposal (2026-12-21, from the
   sub editor findings): compare ordinally, exactly like the original. The earlier
   case-insensitive-first proposal is withdrawn; re-check the vanilla and H&H ties
   (Azimuth/Wallaby, Humpback/Orca2, Herja/R-29, [implemented 2026-12-21: `compare_names` is UTF-16 ordinal]
   DAVDisproportionateEscalation/DSVMoralCompass/Remora) against ordinal order.
   **Code to change**: `crates/abyssal-ui/src/screens/new_game.rs` still sorts ties with
   the withdrawn rule (lowercase comparison first).
3. **Debug draw**: reproduce the debug-draw exceptions (§4.4 step 4, §4.6 step 3) behind
   Abyssal's debug-draw toggle.
4. **Quirks** (§11): reproduce visible ones by default; the ones marked "fix?" need a
   decision with the user (they only matter in rare paths).

### 10.1 Implementation status (Abyssal, 2026-12-20)

Code: `crates/abyssal-ui/src/screens/new_game.rs`, `campaign_settings.rs`,
`crates/abyssal-formats/src/sub_info.rs`, `crates/abyssal-config/src/campaign.rs`,
`crates/abyssal-content/src/crew.rs`. Done: both pages, paging animation (60 Hz
steps), sub list (categories, sort, entries, strikethrough, search, random
affordable choice), preview window and specs list, settings window (presets,
tick boxes, carousels incl. Shift for `Hellish`, number inputs with hold repeat),
crew composition, random names, name commit rules, start checks. Not yet:

- crew page done 2026-12-21 (`new_game/crew.rs`, `new_game/portrait.rs`): portraits
  (§6.3.1), randomise button in the job row (§6.5), the whole appearance menu (§6.6:
  category buttons, head selection list with hover preview, attachment sliders,
  colour selectors with hover preview), head switch → new generated name; the
  chosen head, name and job variant reach the first round's crew (§6.4,
  `round-flow.md` §2 step 3). Not yet: head sprite tags (§13.1 tagged files; none in
  vanilla) for the portrait and the head list; the head list's glow is drawn under
  the list background instead of over it (§6.6);
- the page-switch focus flags (quirk §11.3 is not reproduced: the inactive page
  is clipped away instead), debug draw;
- the common text scale of the specs list (§4.6 step 6) and the `Expand` icon;
- sub previews are written once as PNG files to Abyssal's cache folder
  (`~/.cache/abyssal/sub-previews`) because textures load from files;
- the campaign start (§7.2 step 4) is implemented by the round flow (2026-12-21,
  ADR 0021, `round-flow.md` §28): Start sends `NewCampaign` with each member's job,
  name, variant and head; the infos are created from them when the first round
  starts (skills and personality are rolled then, on the session's unsynced stream,
  instead of in the panel; nothing compatibility-critical depends on it).

## 11. Quirks (observed in the reference; keep unless decided otherwise)

1. Reopening the panel keeps the search text but shows the full list (filter not
   re-applied); the same after the funds change in the settings window. (fix?)
2. If no sub is affordable after a rebuild, the old preview stays visible and **Next**
   stays as it was, although nothing is selected. (fix?)
3. Page switching (§3.2) makes every descendant of the current page focusable,
   including components created unfocusable: after **Back**, struck-out (unaffordable)
   entries become clickable; clicking one clears the preview, disables **Next** and
   keeps the old selection; the price/class labels become mouse targets themselves.
   (fix?)
4. Picking a head in the head selection list re-rolls a crew member's name unless the
   user typed one.
5. A typed save name `Save_Default` becomes the localised default name; a typed name
   that exists gets a number appended silently instead of the "name in use" message.
6. Float settings rows keep a text-height minimum while int/carousel/tick-box rows use
   the control's minimum height.
7. The price row of the specs list does not grow with a wrapped value. (Abyssal lets it
   grow: in the lobby's narrow panel the value would run into the next row.)
8. Fewer than two start item sets break the settings window in the original (Abyssal:
   §5.1 fallback).
9. The "Filter" placeholder label lies under the search box (§4.2).
10. The fallback crew (no initial counts) may contain hidden jobs.
11. The crew column's parts add up to 1.025 of its height (0.275 + 0.05 + 0.1 + 0.6),
    so the appearance menu's bottom 2.5 % lies outside the crew list and is clipped.

## 12. Data references

Style names: `InnerFrame` (host, from `main-menu.md`), `GUITextBox` (+ pen icon child
`TextBoxIcon`), `GUITextBoxNoIcon`, `GUICancelButton`, `GUIDropDown`, `GUIListBox`
(default list style), `ListBoxElement`, `ListBoxElementSquare`, `GUIButton`,
`GUITickBox`, `GUIMinusButton`, `GUIPlusButton`, `GUIButtonToggleLeft`,
`GUIButtonToggleRight`, `GUISlider`, `RandomizeButton`, `ExpandButton`, `InnerGlow`,
`OuterGlow`, `GUIMessageBox` (+ `GUIFrame` child), `GUITextBlock` (default text-block
style). Fonts: `Font`, `SmallFont`, `SubHeadingFont`, `LargeFont`. Named colours:
`Green`, `Red`, `TextColorNormal`, `TextColorBright`; XNA colours `MediumPurple`,
`DarkRed`, `Black`, `White`.

Text keys — page 0: `SaveName`, `MapSeed`, `SelectedSub`, `clientpermission.all`,
`servertag.modded.false`, `customrank`, `serverlog.filter`, `campaignstartingmoney`,
`SettingsButton`, `Next`, `currencyformat`, `submarineclass.<Class>`,
`ContentPackageMismatch`, `UnknownPackage`, `SaveFile.DefaultName`,
`Submarine.Name.<name>`, `Submarine.Description.<name>`; preview: `previewsubmarine`,
`SubPreviewImageNotFound`, `SubNotDownloaded`, `submarine.classandtier`,
`submarinetier.<n>`, `shuttle`, `submarinetierandclass.description`,
`submarineclass.<Class>.description`, `subeditor.price`, `Dimensions`,
`DimensionsFormat`, `cargocapacity`, `cargocapacityformat`, `unknown`,
`RecommendedCrewSize`, `RecommendedCrewExperience`, `CrewExperienceLow`,
`CrewExperienceMid`, `CrewExperienceHigh`, `RequiredContentPackages`,
`serverlistversion`, `SaveSubDialogDescription`, `WorkshopItemDescription`; settings
window: `OK`, `campaignsettingpreset`, `karmapreset.custom`, `preset.<name>`,
`campaignsettingcategories.general`, `campaignsettingcategories.resources`,
`campaignsettingcategories.hazards`, and the setting keys of §2.2; page 1: `Crew`,
`Back`, `StartCampaignButton`, `JobName.<identifier>`, `gender` (menu category
variable), `male`, `female`, `FaceAttachment.Hair`, `FaceAttachment.Beard`,
`FaceAttachment.Moustache`, `FaceAttachment.Accessories`, `Customization.HairColor`,
`Customization.FacialHairColor`, `Customization.SkinColor`; start: `error`,
`undefinedsubmarineselected`, `ContentPackageMismatchWarning`, `ShuttleSelected`,
`ShuttleWarning`, `Yes`, `No`, `SaveNameInUseHeader`, `SaveNameInUseText`,
`SubNotSelected`, `SelectSubRequest`. All present in the English texts
(checked); `Submarine.Description.<name>` keys exist for some subs only.

Config: `campaignsettings` element (§2.2.1), `savepath` (`settings.md` §5). Data file:
`Data/campaignsettings.xml`. Content types: submarine-file types, `Jobs`,
`StartItems`, `Character` (human).

## 13. Test plan

Fixtures are hand-written (tiny gzip'd XML subs with only a root element; a hand-written
presets file; minimal job and start-item files). Tests needing the install are
`#[ignore]` and read `ABYSSAL_GAME_DIR`.

1. **Sub header parsing**: every attribute of §2.1 with defaults, legacy `DeepDiver`,
   `EnemySubmarine`, tag lists (`0`, `Shuttle`, `Shuttle, HideInMenus`, garbage),
   numeric class, missing `tier` from price, full-width comma in required packages,
   `.xml` and extension-less paths, corrupt gzip (not listed). Ignored test: parse all
   install subs and compare with the §2.1 table.
2. **List building**: category filter, compatibility, sort keys including the +100000
   penalty (with debug draw on), affordable random selection (inject the RNG), entry
   texts/colours/tool tips/strikethrough flags. Ignored test: the expected vanilla list
   of §4.4 at Low/Medium/High funds, with and without H&H.
3. **Search filter**: case-insensitive substring on display names, hidden entries.
4. **Default save name**: empty folder → `Save`; `Save.save` present → `Save 0`;
   `Save.save`, `Save 0.save` → `Save 1`; empty localised text → `Save`; typed name
   numbering; `Save_Default` special case; invalid character filter.
5. **Seed**: length 8, alphabet only.
6. **Campaign settings**: parsing (defaults, case-insensitive names and enum values,
   bool rule, `MaxMissionCount` clamp), writing (attribute order and value forms of
   §2.2.1, byte-compare with a hand-written expected element), presets file (vanilla
   values in an ignored test), initial money from definitions and the 8000 fallback.
7. **Settings window logic**: preset selection fills controls without switching to
   Custom; a user change switches to Custom; carousel wrap and Shift for `Hellish`;
   number input clamping, step, hold-repeat timing, F1 display; OK → funds change
   rebuilds the list and keeps an affordable selection; config written.
8. **Crew**: composition from job prefabs (vanilla captain/engineer/mechanic order),
   fallback to first three jobs, column width rule, name commit rules and sanitising,
   name re-roll on head switch only in "random" state; portrait composition (threshold
   tint per texel, attachment order, origin placement); randomise button geometry;
   category order and selection; sliders per attachment kind; head list contents,
   hover preview and restore, switch keeping list indices; colour hover preview,
   restore and selection; the start request carrying the heads; a round build whose
   spawned crew has the chosen heads; texts fit at both resolutions in English,
   Russian and German (install test).
9. **Start validation**: each step of §7.1/§7.2 with the expected message box keys and
   the hand-off arguments (sub, numbered path, seed text, settings).
10. **Paging and update**: focus flags after page switches (including quirk §11.3),
    scroll interpolation per 60 Hz step and snap.
11. **Layout unit tests** at 1920×1080 and 1280×720 (fixture styles): rectangles of
    §3.3, both pages' rows, settings window size (480 × 540 at 1080p; 450 × 360 at
    1280×720 → width clamped to 450, height 360).
12. **Screenshot parity** (ignored, references captured by hand from the original, HUD
    and text scale 1, English and Russian, 1920×1080 and 1280×720): page 0 with Barsuk
    selected (random choice forced by re-clicking Barsuk), page 0 with Azimuth hovered
    (struck-out entry), page 1 with the crew (portraits masked until character rendering
    exists; names masked), the settings window with `Normal` and with `Custom`. Resolve
    the UNVERIFIED items: filter placeholder visibility (§4.2), float noise in the
    config (§2.2.1), OK while a number box has focus (§5.3), H&H radiation hook (§5.1),
    empty seed handling (§2.5).

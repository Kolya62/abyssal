# Sub editor, part 5: submarine info / save dialog and load dialog (behaviour spec)

Part 5 of the sub editor spec; index: `docs/specs/sub-editor/README.md`. Covers the save
dialog (the submarine info panel: name, description, type, layers visible by default, the
type-dependent settings for player subs, outposts, outpost modules, wrecks, beacon stations
and AI-controlled subs, preview image, remote-storage backup, target package, required content
packages, Save/Cancel and the checks made before the save procedure), the quick-save entry,
the name/description/mission-tag text-box rules, which header field each control edits and
which `.sub` root attribute it becomes, the load dialog (list, filter, delete, autosave list),
the procedure that loads a submarine into the editor, loading an autosave, and files dropped
onto the window.

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Not here** (owned elsewhere, linked): the top bar buttons that open the dialogs, the master
key table, the autosave timer and its "auto saved" label, leaving/entering the editor
(`01-screen.md`); layers as groups and the layer panel (`02-entity-editing.md`); item
assemblies and their `.xml` drop (`03-properties.md`); the save procedure itself (target
path, `filelist.xml`, light-count checks, illegal file name characters, preview image
capture, gzip, the root header and entity writing, autosave files and rotation)
(`06-saving.md`); reading `.sub` files and entity ids (`submarine-format.md`); the root
header as read (`campaign-setup.md` §2.1); outpost module data rules
(`outpost-generation.md` §2.2); wreck/beacon use of their data (`level-ruins-wrecks.md` §4,
§7); generic components (`gui-layout.md` §10); truncation with `...` (`ui-style.md` §4.4);
text lookup and missing keys (`texts.md` §3).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been traced in the running game yet (§UNVERIFIED says how).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `C/Screens/SubEditorScreen.cs` (save dialog, type-dependent settings, quick save entry,
  save pre-checks, load dialog, list filter, autosave loading, the load procedure, package
  ownership helpers, deleting, text-box helpers, file drop, Ctrl+S handling, right-click
  closing, the editor's enter/leave steps that touch the dialogs)
- `S/Map/SubmarineInfo.cs`, `C/Map/SubmarineInfo.cs` (header fields, defaults, tags, class,
  tier from price, crew experience, required packages, preview image as data, saved
  submarine list refresh)
- `S/Map/Outposts/ExtraSubmarineInfo.cs` (wreck, beacon and AI sub data),
  `S/Map/Outposts/OutpostModuleInfo.cs` (module data, gap side detection)
- `S/Map/Submarine.cs` (base price, load/unload, which header fields are written —
  cross-checked only, the writing is part 6)
- `S/Items/ItemPrefab.cs`, `S/Map/PriceInfo.cs` (item minimum price used by the base price)
- `C/GUI/GUINumberInput.cs`, `C/GUI/GUIDropDown.cs`, `C/GUI/GUITickBox.cs`,
  `C/GUI/GUITextBox.cs`, `C/GUI/GUIComponent.cs` (flash), `C/GUI/GUI.cs` (confirmation box,
  HUD messages)
- `C/GameMain.cs` (file drop dispatch, Escape handling)
- `S/Steam/RemoteStorageHelper.cs`, `C/Steam/RemoteStorageHelper.cs`,
  `S/Settings/GameSettings.cs` (remote-storage path list in the player config)
- `S/ContentManagement/ContentPackage/ContentPackage.cs` (accent colours),
  `S/ContentManagement/ContentPackageManager.cs` (package lists and their order)
- `S/Utils/SaveUtil.cs` (user data folder, downloaded-sub folder)
- `L/Utils/Identifier.cs` (splitting identifier lists),
  `S/Text/TextManager.cs` and `S/Text/LocalizedString/CapitalizeLString.cs` (capitalising)
- `C/DebugConsole.cs` (other callers of the load procedure, only to list them)
- `Barotrauma/BarotraumaClient/LinuxClient.csproj` (invariant globalization)
- Install data: `Content/Texts/English/EnglishVanilla.xml`,
  `EnglishVanillaEditorTexts.xml`, `EnglishVanillaNew.xml`, `EnglishDLCCompanionUpdateFinal.xml`
  (all text keys below were looked up there), `Content/UI/style.xml` (styles
  `GUIBackgroundBlocker`, `InnerFrame`, `GUITextBoxNoBorder`, `GUIButtonSmall`,
  `GUIButtonSmallFreeScale`, `GUIButtonToggleLeft`, `GUIButtonToggleRight`, `GUITabButton`,
  `ListBoxElement`, `WorkshopMenu.EditButton`, `NewContentPackageIcon`),
  `Content/ContentPackages/Vanilla.xml` (`accentcolor`).

---

## 1. Terms and conventions

- **Edited sub**: the editor's main submarine. **Header**: its in-memory submarine info (the
  data that becomes the `.sub` root attributes). Every control in the save dialog edits the
  header **immediately**; there is no apply step and **Cancel reverts nothing**.
- **Type data**: the extra data attached to the header for one type: *module data*
  (outpost modules), *beacon data*, *wreck data*, *AI sub data*. Beacon, wreck and AI sub data
  share a common part, the **extra data** (min/max level difficulty, mission tags).
- **Saved submarine list**: the process-wide list of submarine files of enabled packages
  (`campaign-setup.md` §2.1).
- **Owning package** of a sub: a package whose file list contains the sub's path
  (path equality: `content-packages.md` §4.3). Ownership checks for delete/load use the
  package's full file list including files excluded by conditionals
  (`content-packages.md` §1.5); the list colouring (§11.3) uses only the active file list.
- **Capitalised**: first character upper-cased, rest unchanged (used for raw identifiers
  shown as labels; not localised).
- **Truncated to W**: single-line truncation with `...` (`ui-style.md` §4.4).
- **Number input**: as in `campaign-setup.md` §5.4, plus these rules used here:
  - every text change parses the text and reports the new value at once, **unclamped**
    (empty text or `-` → 0; unparsable text keeps the previous value); only digits and `-`
    can be typed (floats also `.`);
  - Enter or losing focus clamps to [min, max] and rewrites the text, which reports the
    clamped value;
  - setting the value from code clamps, rewrites the text and reports a change only when the
    value differs from the current one;
  - ints step by 1; floats here have range 0–100 → step 1; floats are shown with 1 decimal
    (invariant culture, e.g. `10.0`);
  - "no buttons" = the plus/minus area is hidden and the text box fills the input;
    otherwise the default button area is clamp(height/width, 0.1, 0.25) of the width,
    or the given fraction.
- **Multi-select dropdown**: a dropdown whose items are tick boxes (`gui-layout.md` §10.8).
  Its label is the ticked items' texts joined with `, ` (empty when nothing is ticked). Ticking
  or unticking an item, and ticking one from code, runs the dropdown's after-change handler.
  Handlers below are attached **after** the initial ticks, so building the dialog does not run
  them unless stated.
- **Flash**: the component's flash effect for 1.5 s, red unless another colour is named.
- Text comparisons: all shipped builds run with invariant globalization
  (`xml-reading.md` §3), so "culture" string comparisons and sorting are **ordinal** (UTF-16
  code units; `B` sorts before `a`), and lower-casing is invariant.

---

## 2. Save dialog: lifecycle

### 2.1 Opening

Entry points (buttons and keys are in `01-screen.md`):

- Top bar Save button, or Ctrl+S → open normally.
- Ctrl+Shift+S → **quick save** if the top bar name label does not show the text of
  `unspecifiedsubfilename` ("Unnamed"); otherwise open normally.

Rules:

1. If a save dialog already exists, nothing happens (also for quick save).
2. Normal open only: close any item opened in the editor (`03-properties.md`) and switch to
   the default mode (leaving wiring mode). Quick save does neither.
3. Build the dialog (§3–§6). Building has side effects on the header (all derived):
   - price raised to at least the base price (§5.2);
   - tier clamped to 1…3;
   - recommended crew experience `Unknown` → `CrewExperienceLow`;
   - recommended crew sizes below 1 become 1 (a stored 0/0 becomes 1/1: setting the min
     input from code clamps and reports, which writes both fields);
   - description replaced by the localised text `submarine.description.<name>` when that key
     exists (§4.2);
   - required package names that match a package's alt name are renamed to the package's
     current name (§6.4);
   - module data with no gap sides gets them detected (§5.3);
   - the type change handler (§5.1) runs once for the current type, creating that type's data
     if missing.
4. Quick save: after building, run the Save button action (§7) with the preselected target
   package (§6.3). When the save goes through, the dialog is closed in the same frame and is
   never seen. When a check stops it (§7 steps 1–2) or the undefined-class prompt appears, the
   dialog stays open.

### 2.2 Closing

- Cancel button; the Save action (§7); opening the load dialog from the top bar; a secondary
  (right) mouse click **anywhere** while the dialog is open and no load dialog is open; a
  resolution change (all editor UI is rebuilt, `01-screen.md`); leaving the editor.
- Nothing is reverted on close. The name typed in the name box is **not** kept unless it was
  committed (§8.1) or saved; reopening shows the header name.
- Escape is not handled by the dialog: the global rule first takes focus away from a focused
  text box, otherwise opens the pause menu over the dialog (`key-bindings.md`, `01-screen.md`).

### 2.3 While open

- Only one of the two dialogs is in the GUI update list: the load dialog if it exists,
  otherwise the save dialog. (Ctrl+S while the load dialog is open builds a save dialog that
  stays invisible until the load dialog closes; a quick save in that state saves invisibly.
  Derived edge case.)
- The full-canvas blocker frame takes the mouse, so the editor does not react to clicks.
  Editor keyboard shortcuts keep working when no text box has focus (`01-screen.md`).
- Dropped `.png`/`.jpg`/`.jpeg` files become the preview image (§16).

---

## 3. Save dialog: frame and columns

| Id | Element | Parent | Size / placement | Style, notes |
|---|---|---|---|---|
| S0 | Blocker frame | GUI canvas | relative (1, 1), anchor Center | `GUIBackgroundBlocker` (black, alpha 204). Clicking it does nothing. |
| S1 | Inner frame | S0 | relative (0.6, 0.7), anchor Center, min 750 × 500 px | default frame style |
| S2 | Padded column | S1 | relative (0.95, 0.9), anchor Center | vertical layout group, stretch, relative spacing 0.02 |
| S3 | Column area | S2 (first) | relative (1, 0.9) | horizontal layout group, stretch, relative spacing 0.02 |
| L | Left column | S3 | relative (0.55, 1) | vertical layout group, stretch, relative spacing 0.01 (§4, §5) |
| R | Right column | S3 | relative (0.42, 1) | vertical layout group, stretch, relative spacing 0.02 (§6) |
| B | Button area | S2 (second) | relative (1, 0.05), anchor BottomCenter, min height 30 px | unstyled frame (§7) |

After building: S2 and L are recalculated; then the player settings, module settings and
beacon containers (§5.1) get min height = max(player settings height, module settings
height) and are recalculated (the AI container is recalculated too).

Fixed pixel sizes in this dialog are not multiplied by the GUI scale except where stated.

---

## 4. Left column: name, description, type, layers

Rows in order (L1–L7):

| Id | Element | Size (of L) | Content |
|---|---|---|---|
| L1 | Name header | (0.975, 0.03), horizontal layout group | label (0.5, 1) `SaveSubDialogName` ("Name"), `SubHeadingFont`; counter (0.5, 1), alignment TopRight, text `<len> / 30` |
| L2 | Name box | (1, 0.05) | text box, default style; initial text = header name |
| L3 | Description header | (0.975, 0.03), horizontal | label (0.5, 1) `SaveSubDialogDescription`, `SubHeadingFont`; counter (0.5, 1) TopRight, `<len> / 500` |
| L4 | Description area | (1, 0.25) | list box (default style); its content holds the description box: text box (1, 1) of the content, anchor Center, `SmallFont`, style `GUITextBoxNoBorder`, wrapped, alignment TopLeft, padding 10 × GUI scale on all sides |
| L5 | Type row | (1, 0.01), horizontal, child anchor CenterLeft, stretch; min height = largest child min height | label (0.4, 1) `submarinetype` ("Submarine type"); single-select dropdown (0.6, 1) |
| L6 | Layers row (only when the edited sub has at least one layer) | (1, 0.01), horizontal, child anchor CenterLeft | label (0.5, 1) `editor.layer.visiblebydefault`, CenterLeft; multi-select dropdown (0.5, 1); the row's and the dropdown's min height = largest min height among the dropdown's children |
| L7 | Type settings frame | (1, 0.6) | style `InnerFrame` (§5) |

### 4.1 Name

- Max length 30 characters. A change that makes the text longer cuts it to the first 30
  characters and flashes the box red (typing or pasting). Otherwise the counter shows
  `<length> / 30`.
- Enter commits the name (§8.1). The Save action uses the box text, committed or not (§7).
- Empty or illegal names are checked on Save (§7 step 1, and the save procedure for
  illegal file name characters, `06-saving.md`).

### 4.2 Description

- Initial text: the localised text `submarine.description.<header name>` if that key exists
  (texts are looked up case-insensitively), else the header description; at the end of
  building, the text is set again from the header description (which by then holds the same
  value). Each set runs the change rule below, so a localised vanilla description is written
  into the header (and into the file on save; consistent with `save-format.md` §6.3).
- Max length 500 characters: a longer text is cut to 500 and the box flashes red.
- Otherwise each change: the box height becomes max(content area height, measured height of
  the wrapped text + 10 px); the list's scroll bar is updated and scrolled to the bottom; the
  text is stored as the header description (§8.2) and the counter shows `<length> / 500`.

### 4.3 Submarine type

- Items, in this order, text key `SubmarineType.<Type>`: `Player` ("Submarine"), `Outpost`,
  `OutpostModule` ("Outpost module"), `Wreck`, `BeaconStation` ("Beacon Station"),
  `AIControlled` ("AI controlled"). `Ruin` is never offered.
- Selection runs the type change handler (§5.1). At the end of building, the header type is
  selected from code (runs the handler). A header of type `Ruin` (only possible from a hand-made
  file; vanilla ruin modules are `OutpostModule`) matches no item: the handler does not run,
  the dropdown label stays empty and the player settings are shown (derived).

### 4.4 Layers visible by default

- One item per editor layer (`02-entity-editing.md`), in the editor's layer order, text =
  capitalised layer name, data = the layer name. Items whose layer is **not** in the header's
  hidden-by-default set are ticked initially.
- Initial label: the ticked items joined with `, ` (empty when all are hidden).
- On change: the hidden-by-default set is rebuilt as every layer whose item is not ticked;
  the layer panel is refreshed; the label is truncated to the dropdown width.
- The set is not applied to the editor view (the editor never hides layers by default; the
  game hides them when the sub is loaded outside an editor, `submarine-format.md` §6.5).

---

## 5. Type-dependent settings (L7)

### 5.1 Containers, visibility and the type change handler

L7 holds four containers, all at its top-left and overlapping; at most one group is visible:

| Container | Size (of L7) | Layout | Shown for type |
|---|---|---|---|
| P: player settings (§5.2) | (1, 1) | vertical, stretch | `Player` (initially visible) |
| M: module settings (§5.3) | (1, 1) | vertical, stretch, focusable, initially hidden | `OutpostModule` |
| X: extra settings (§5.4) | (1, 0.75) | vertical, stretch, focusable, initially hidden | when the type has extra data: `Wreck`, `BeaconStation`, `AIControlled` |
| X.A: AI sub settings (§5.5), child of X | (1, 1) of X | vertical, stretch, hidden; ignored by X's layout while hidden | `AIControlled` |
| X.B: beacon settings (§5.6), child of X | (1, 1) of X | vertical, stretch, hidden; ignored by X's layout while hidden | `BeaconStation` |
| O: outpost settings (§5.7) | (1, 1) | vertical, stretch, focusable, hidden | `Outpost` |

Row min heights in P: P's min height = sum over its rows of each row's largest child min
height; then every row of P gets min height = the largest child min height of P's first row
(price). This value ("row height") is reused by the remote-storage row (§6.2).

**Type change handler** (selecting a type, and once at the end of building):

1. Set the header type.
2. Create that type's data with defaults if the header has none: module data
   (`OutpostModule`), beacon data (`BeaconStation`), wreck data (`Wreck`; wreck data also
   detects "contains Thalamus" from the stored document, which the save procedure recomputes
   anyway, `06-saving.md`), AI sub data (`AIControlled`). Data of other types already on the
   header is **kept** (never removed by a type change).
3. If the new type has extra data: the mission tags box (§5.4) shows its tags joined with
   `,`; its min and max level difficulty are set to the **current values of the two difficulty
   inputs** (so the values on screen carry over to the new type, overwriting stored ones).
4. Preview image buttons enabled iff the type is `Player` (§6.1).
5. Set container visibility per the table; X.A and X.B are ignored by X's layout when hidden;
   recalculate X.

Controls of M and X.A are built once, with the type data that existed **when the dialog was
built**. Switching an open dialog to `OutpostModule` therefore shows: an empty gap positions
and "can attach to previous" list, no module types ticked, `Any` ticked for attach and
location types, max count 1000 (the new data holds 100). Switching to `AIControlled` shows the
inputs' fallback values (reward 4000, difficulty 50, commonness 100), which equal the new
data's defaults. Reopening the dialog shows the real values (derived).

### 5.2 Player settings (P)

Rows in order. Unless noted, a row is a horizontal layout group (1, 0.05) with stretch, a
label (0.6, 1, wrapped, alignment CenterLeft) and a control (0.4, 1).

| Row | Label (tooltip) | Control | Header field |
|---|---|---|---|
| Price | `subeditor.price` | int input, no buttons; value = max(header price, base price); min = base price; max 999999 | price |
| Sold by faction | `subeditor.soldbyfaction` (row (1, 0.01), child anchor CenterLeft; label (0.6, 1) not wrapped) | multi-select dropdown (0.4, 1), min height = largest child min height of the row | sold-by-faction set |
| Min reputation | `subeditor.minreputation` | int input, no buttons, 0–100, value = header value | minimum reputation to buy |
| Class | `submarineclass` (`submarineclass.description`); row child anchor CenterLeft | single dropdown (0.4, 1), min height = largest child min height of the type row (L5) | class / `Shuttle` tag |
| Tier | `subeditor.tier` (`submarinetier.description`) | int input with buttons, 1–3, value = header tier | tier |
| Crew size | `RecommendedCrewSize` (row absolute spacing 5) | min input (0.17, 1, int 1–128, button area 0.25); text `-` (0.06, 1, centred); max input (0.17, 1, same) | recommended crew size min/max |
| Crew experience | `RecommendedCrewExperience` (row absolute spacing 5) | left button (0.05, 1) style `GUIButtonToggleLeft`; text (0.3, 1, centred); right button (0.05, 1) style `GUIButtonToggleRight` | recommended crew experience |
| Hide in menus | `HideInMenus` (row child anchor CenterLeft, absolute spacing 5) | tick box (0.4, 1), empty label | `HideInMenus` tag |
| Manually outfitted | `ManuallyOutfitted` (`manuallyoutfittedtooltip`) (row as above) | tick box (0.4, 1), empty label, same tooltip | manually-outfitted flag |

Behaviour:

- **Base price** = 0 while the debug-draw toggle is on (`01-screen.md`), otherwise
  max(1000, trunc(V / 500 + I / 100)) where V = sum of the volumes (width × height, px²,
  `hull-water.md`) of the edited sub's hulls and I = sum over every item belonging to the
  edited sub (including contained items) of its prefab's **minimum price** (none → 0).
  Matches original behaviour. Minimum price of an item prefab:
  - `<Price>` with `baseprice`: per-store prices = trunc(`multiplier` (default 1) ×
    `baseprice`) for each child `<Price>` whose store identifier is not empty (default
    `unknown`), whether sold or not. Minimum = min(lowest per-store price, `baseprice`); with no
    per-store prices, `baseprice`.
  - Legacy `<Price>` without `baseprice` but with `buyprice` and `locationtype`: each such
    element is a per-store price (`buyprice`, default 0); minimum = the lowest of them.
  - No usable `<Price>`: no minimum price.
  The base price is computed once when the dialog is built; on building, the header price is
  raised to it.
- **Price** typing writes the header price on every change (unclamped until Enter/focus loss,
  §1).
- **Sold by faction** items: every faction prefab in prefab order (text = faction display
  name, data = its identifier), ticked if in the header set; then every identifier in the
  header set that is not a known faction (text = the raw identifier, ticked; keeps factions of
  disabled mods). On change: the header set = the ticked identifiers.
- **Class** items: `SubmarineClass.Undefined`, `.Scout`, `.Attack`, `.Transport` (tooltips
  `submarineclass.<class>.description`; the `undefined` key does not exist → empty tooltip),
  then `Shuttle` (text key `Shuttle`). Selecting a class removes the `Shuttle` tag and sets the
  class; selecting `Shuttle` adds the tag and sets the class to `Undefined`. Initial selection
  (made after the handler is attached, so it runs): `Shuttle` if the header has the tag, else
  the header class.
- **Crew size**: changing the min input raises the max input to at least the min; changing
  the max lowers the min to at most the max; either change writes both header fields. Initial
  values are set from code after the handlers are attached (see §2.1 step 3).
- **Crew experience**: the text shows the text key named like the level
  (`CrewExperienceLow` "Beginner", `CrewExperienceMid` "Intermediate", `CrewExperienceHigh`
  "Experienced"). Left steps down, right steps up, wrapping Low ↔ High. The initial text before
  the header value is applied is `CrewExperienceLow`.
- **Hide in menus** adds/removes the `HideInMenus` tag; **Manually outfitted** sets the flag.

### 5.3 Outpost module settings (M)

Rows in order (data-format names in `outpost-generation.md` §2.2):

| Row | Size (of M) | Label (tooltip) | Control |
|---|---|---|---|
| Module type | (0.975, 0.1), horizontal, child anchor CenterLeft | (0.5, 1) `outpostmoduletype` ("Module type"), CenterLeft | multi-select dropdown (0.5, 1) |
| Add type | (0.975, 0.1), as above | (0.5, 1) `leveleditor.addmoduletype` | text box (0.4, 1); button (0.1, 0.9) text `+`, style `GUIButtonSmallFreeScale` |
| Allow attach | (0.975, 0.1) | `outpostmoduleallowattachto` ("Allow attaching to") | multi-select dropdown (0.5, 1) |
| Location types | (0.975, 0.1) | `outpostmoduleallowedlocationtypes` | multi-select dropdown (0.5, 1) |
| Gap positions | (0.975, 0.1) | `outpostmodulegappositions` | multi-select dropdown (0.5, 1) |
| Can attach to previous | (0.975, 0.1) | `canattachtoprevious` (`canattachtoprevious.tooltip`) | multi-select dropdown (0.5, 1) |
| Max count | (1, 0.05), horizontal, stretch | (0.6, 1) `OutPostModuleMaxCount` wrapped (`OutPostModuleMaxCountToolTip`) | int input (0.4, 1) with buttons, 0–1000, same tooltip, value = module max count, or 1000 when there is no module data |
| Commonness | (1, 0.05), horizontal, stretch | (0.6, 1) `subeditor.outpostcommonness` wrapped | float input (0.4, 1) with buttons, 0–100, value = module commonness, or 10 |

Each of the first six rows has min height = its largest child min height. M's min height =
sum of the rows' largest child min heights (then equalised with P, §3).

**Available module flags** (used by "Module type" and "Allow attach"): the union of the
`ModuleCount` flags of every outpost generation parameter set and every ruin generation
parameter set (`outpost-generation.md` §2.1), the flags of every module in the saved
submarine list except `none`, and every current flag of the edited module (`none` included
when the module is unflagged). Sorted ordinal ignoring case.

- **Module type**: items = available flags (text capitalised); ticked if the module has the
  flag. Label at construction: the module's flags capitalised and joined, or `None` without
  module data (then overwritten by the ticks). On change (only with module data): set the
  module flags from the ticked items with the flag normalisation of `outpost-generation.md`
  §2.2; the label stays the joined ticks if any flag other than `none` remains, else becomes
  the literal `None`; truncated to the dropdown width.
- **Add type**: `+` with an empty text box flashes the box and does nothing. Otherwise (with
  module data) the module's flags become its current flags plus the typed text (as an
  identifier, normalised as above), and the whole dialog is **rebuilt** from scratch: the
  uncommitted name text, the selected target package, the active tab and filter texts are
  lost (derived).
- **Allow attach**: first item `Any` (data `any`), ticked when there is no module data, or
  its list is empty, or all entries are `any`; then every available flag except `any` and
  `none`, ticked if in the module's list. On change (with module data): set the list from the
  ticked items with the allow-attach normalisation (`outpost-generation.md` §2.2: empty →
  `any`; `any` dropped when more than one entry). Label: joined ticks, truncated; **quirk**:
  the label becomes the literal `None` when the module has no flag other than `none` (it
  checks the module flags, not the attach list).
- **Location types**: first item `Any` (data `any`), then every location type prefab
  identifier (sorted ordinal ignoring case, text = capitalised identifier, not the localised
  location name), ticked if in the module's list; `Any` is ticked when the list is empty or
  there is no module data. Label at construction: the list capitalised and joined, or `any`.
  On change: the module's list = the ticked identifiers without `any` (so only `Any` ticked =
  empty list = allowed everywhere); label truncated.
- **Gap positions** (only with module data at build time): if the module's gap sides are
  None, detect them first (below). Items `Right`, `Left`, `Top`, `Bottom` (the side names,
  capitalised, not localised), ticked per the module's sides. On change: the sides = union of
  the ticked items; label = their names joined (`, `), or the literal `None`; truncated.
- **Can attach to previous** (items only with module data at build time): same four items
  ticked per the module's "can attach to previous" sides; on change exactly as gap positions,
  writing that field. Its row min height uses the gap row's child heights (derived, same
  values).
- **Max count** and **Commonness** write the module fields on every change.

**Gap side detection** (when the dialog is built for a module whose gap sides are None):
the sides start empty; for every gap of the edited sub that links exactly one hull, skip it if
it belongs to a door whose `UseBetweenOutpostModules` is false (`doors.md`), or if its world
rectangle contains the world position of any docking port item (any sub); otherwise add a
side: for a horizontal gap (one that joins hulls left/right), `Right` when the hull's world X
is less than the gap's, else `Left`; for a vertical gap, `Top` when the hull's world Y is less
than the gap's, else `Bottom`. The result is stored in the module data (part of what Save
writes; Cancel does not undo it).

### 5.4 Extra settings (X): wrecks, beacon stations, AI subs

The extra data shown is the one of the current type (beacon / wreck / AI sub); none for
other types. Rows in order:

| Row | Size (of X) | Label | Control |
|---|---|---|---|
| Min level difficulty | (1, 0.25), horizontal, stretch; max size = the input's text box max size | (0.6, 1) `minleveldifficulty`, wrapped | int input (0.4, 1) with buttons, 0–100, value = trunc(extra min difficulty), or 0 |
| Max level difficulty | same | `maxleveldifficulty` | int input, 0–100, value = trunc(extra max difficulty), or 100 |
| Mission tags | (1, 0.25), horizontal, stretch; max size = the box's max size | (0.6, 1) `subeditor.missiontags`, wrapped, CenterLeft | text box (0.4, 1), tooltip `subeditor.missiontags.tooltip`, overflow clip; text = extra tags joined with `,` (empty without extra data) |
| X.A (AI sub settings) | (1, 1) | §5.5 | |
| X.B (beacon settings) | (1, 1) | §5.6 | |

- The difficulty inputs write the **current** type's extra data on every change (looked up at
  change time; ignored when the type has none).
- The mission tags box commits on Enter **and** on losing focus (§8.3).
- Wrecks have no further controls; "contains Thalamus" is not editable (computed by the save
  procedure, `06-saving.md`).

### 5.5 AI-controlled sub settings (X.A)

Rows (1, 0.25), horizontal, stretch, max size = the input's text box max size; label (0.6,
1) wrapped CenterLeft; input (0.4, 1):

| Label | Input | Field |
|---|---|---|
| `enemysub.reward` ("Reward") | int, **no buttons**, 0–999999, value = trunc(reward) or 4000 | reward |
| `preferreddifficulty` | int with buttons, 0–100, value = trunc(preferred difficulty) or 50 | preferred difficulty |
| `subeditor.outpostcommonness` ("Commonness") | float with buttons, 0–100, value = commonness or 100 | commonness |

Each writes the AI sub data on every change.

### 5.6 Beacon station settings (X.B)

Four tick boxes, each (1, 0.25) of X.B, label as text:

| Label | Initial | On change |
|---|---|---|
| `allowdamagedwalls` | beacon value, or true | sets "allow damaged walls" |
| `allowdamageddevices` | beacon value, or true | sets "allow damaged devices" |
| `allowdisconnectedwires` | beacon value, or true | sets "allow disconnected wires" |
| `beaconstationplacement` ("Place on ceiling") | placement is `Top` | placement = `Top` when ticked, else `Bottom` |

Their use: `level-ruins-wrecks.md` §7.

### 5.7 Outpost settings (O)

Two rows (1, 0.25), horizontal, stretch, max size = the box's max size; label (0.6, 1)
wrapped CenterLeft; text box (0.4, 1), overflow clip:

| Label | Box | Field |
|---|---|---|
| `sp.item.tags.name` ("Tags") | text = header outpost tags joined with `,` (empty when none) | outpost tags |
| `outpost.triggeroutpostmissionevents` ("Trigger events") | tooltip `outpost.triggeroutpostmissionevents.tooltip`; text = header trigger-event tags joined with `,` | trigger outpost mission events |

Enter and losing focus both store the box text as the field: split at `,`, entries trimmed,
empty entries kept as empty identifiers, whitespace-only text → empty set. (The boxes are
created with the text `default`, which is always replaced before display.)

---

## 6. Right column

Rows in order (R1–R6):

| Id | Element | Size (of R) | Content |
|---|---|---|---|
| R1 | Title | (1, 0) (height from text) | `SubPreviewImage` ("Preview image"), `SubHeadingFont` |
| R2 | Preview holder | (1, 0.4) | unstyled frame, colour black, not focusable; image (1, 1), scaled to fit, sprite = header preview image (none → black area) |
| R3 | Preview buttons | (1, 0.05), horizontal, stretch, relative spacing 0.05; min height = largest button min height | `SubPreviewImageCreate` ("Create") (0.5, 1) and `SubPreviewImageBrowse` ("Browse...") (0.5, 1), style `GUIButtonSmall` |
| R4 | Remote storage (only when Steam is initialised) | (1, 0.05), min height = P row height (§5.1); horizontal, child anchor CenterLeft, stretch, absolute spacing 5 | label (1, 1) `RemoteStorageToggle.Title` ("Backup to Steam Cloud"), wrapped, CenterLeft; tick box (1, 1), empty label |
| R5 | Tab row | (1, 0.075), horizontal | two tab buttons (0.5, 1), anchor and pivot BottomCenter, style `GUITabButton`, `SmallFont`, wrapped label, no max size: `SaveToLocalPackage` ("Add to local package", selected) and `RequiredContentPackages` |
| R6 | Tab area | (1, 0.45) | unstyled frame holding the two tabs (§6.3, §6.4), each a vertical layout group (1, 1) anchored BottomRight, stretch; only the selected one is visible |

### 6.1 Preview image

- Buttons enabled iff the header type is `Player` (set at build and on every type change).
  The current preview stays displayed for other types.
- **Create**: renders the edited sub to a 640 × 368 image (the capture is `06-saving.md`),
  shows it and makes it the header preview.
- **Browse...**: opens the generic file browser (`file-browser.md`; filters `PNG`
  `*.png` (preselected), `JPEG` `*.jpg, *.jpeg`, `All files` `*.*`). On a chosen file: if its
  size is **greater than 4 194 304 bytes** (2048 × 2048) a message box `Error` /
  `WorkshopItemPreviewImageTooLarge` appears (its English text says "less than 1 MB"; the limit
  really is 4 MiB) and nothing changes; otherwise the file is loaded as the shown image and the
  header preview.
- A dropped image file does the same without a size check (§16).
- Which image is written, and that only `Player` subs store one, is `06-saving.md`.

### 6.2 Remote storage backup (Steam Cloud)

- Shown only when the Steam API is initialised. Every time the tick box is added to the GUI
  update list (each frame) it is refreshed: enabled iff cloud storage is enabled for the
  Steam account; tooltip `RemoteStorageToggle.Disabled` when not, else empty; ticked iff cloud
  is enabled and the header's path is in the remote-storage path set (no callback).
- Ticking while cloud storage is not enabled for the app: a message box
  `RemoteStorageEnablePopup.Header` / `RemoteStorageEnablePopup.Text` with `Yes`/`No`
  (auto-closes when the account has cloud disabled or the app gets it enabled); `Yes` enables
  app cloud storage and adds the header path to the set. The tick itself reverts on the next
  refresh.
- Otherwise ticking adds, unticking removes the header path (cleaned up to forward slashes,
  case kept) to/from the path set. The set is saved in the player config
  (`submarinesettings` / `SubmarineWithRemoteStorage path=…`, `settings.md`). A sub that was
  never saved has no path: ticking does nothing (derived).
- What the save does with it (upload to the cloud): `06-saving.md`.

### 6.3 Target package tab ("Add to local package")

Layout: list box (1, 1), then a filter text box (1, 0.15) with a clear button, overflow clip.

Rows, each a frame (1, 0.15) of the list content, style `ListBoxElement`, data = the package
(none for "new"), tooltip = the package folder (not for "new"); inside, a horizontal layout
group (1, 1), stretch: an icon frame (1, 1) with height-based scale (square), unstyled, not
focusable; a label (1, 1), not focusable.

1. `CreateNewLocalPackage` ("Create new local package"), icon style `NewContentPackageIcon`.
2. Every local package (core packages first, then regular; order inside each undefined, `content-packages.md` §3.2), label =
   package name. The **owner** (the first local package that owns the edited sub's file path)
   gets icon style `WorkshopMenu.EditButton` and label `UpdateExistingLocalPackage` with
   `[mod]` = the package name.
3. The owner row, if any, is moved to the top. Row 0 is selected.

So the default target is the owning local package, else "Create new local package". Vanilla,
DLC and workshop packages are never offered (the original's debug builds add "modify
Vanilla/DLC" rows; release builds do not).

Filter: on every text change, a row is visible iff its label contains the filter text
(ordinal ignoring case); the same test is re-applied every frame.

### 6.4 Required content packages tab

Layout: list box (1, 1), then a filter row (1, 0.15), horizontal, child anchor CenterLeft:
filter text box (0.6, 1) with clear button, overflow clip; button (0.4, 1)
`AutoDetectRequiredPackages` ("Auto-detect"), style `GUIButtonSmall`.

**Names listed** (computed when the dialog is built):

1. Start with the header's required package names (stored order).
2. For each package in all known packages (enabled or not; order Vanilla, local, workshop,
   DLC, `content-packages.md` §3.2), skipping packages whose files are **all** player
   submarine files (`Submarine` content type) or item assemblies: if its name is not in the
   list, but one of its alt names is, that alt name is removed from the list and, if it was a
   required name, replaced in the header by the package name; then the package name is
   appended (also when no alt name matched).

Each name becomes a tick box (1, 0.2) of the list content, `SmallFont`, label = name,
ticked iff the header requires it. Ticking adds the name to the header's required set,
unticking removes it.

- Filter: a tick box is visible iff its label contains the filter text (ordinal ignoring
  case).
- **Auto-detect**: the set of names of the content packages of the prefabs of **every map
  entity in the editor** (entities without a prefab or package ignored); every tick box
  (visible or not) is ticked iff its name is in the set, which updates the header. Vanilla
  content gives `Vanilla`, so vanilla-only subs end up requiring `Vanilla`.
- Tab buttons: clicking one hides both tabs, deselects both buttons, then selects it and
  shows its tab.

---

## 7. Save and Cancel (button area B)

- **Cancel**: button (0.3, 1) anchored BottomLeft, default style, `Cancel`: closes the dialog.
- **Save**: button (0.3, 1) anchored BottomRight, default style, `SaveSubButton` (fallback
  `save`): runs the steps below with the selected target package (none = create a new local
  package).

Steps (checks done by the dialog; everything after step 4 is `06-saving.md`):

1. Name box text empty or whitespace → HUD message `SubNameMissingWarning` (red, plays
   `UIMessage` unless the same message is already shown), the name box flashes red; the
   dialog stays open.
2. Target "create new package": if any enabled package has a player submarine file whose
   file name without extension equals the name box text (case-insensitive), a message box
   `error` / `subeditor.duplicatefilenameerror` (`[packagename]` = that package's name)
   appears; the dialog stays open.
3. Type not `Player`: for `OutpostModule` (with module data) the header preview image is
   cleared. Continue at step 5.
4. Type `Player`, class `Undefined`, no `Shuttle` tag: message box `warning` /
   `undefinedsubmarineclasswarning` with `yes`/`no`. `yes`: run the save procedure, close the
   dialog, close the box. `no`: close the box only (the dialog stays). Stop here.
5. Run the save procedure with the name box text and the target. An exception becomes a
   console error "An error occurred while trying to save <name>" with an error message box.
   The dialog is **closed whatever the result**, including when the procedure refuses (light
   limits, illegal characters, existing package folder; `06-saving.md`).

---

## 8. Text-box helpers

### 8.1 Committing the name (Enter in the name box)

- Text empty or whitespace: flash red, keep focus, nothing stored.
- Otherwise: store as the header name, take focus away, set the box text again (updates the
  counter), flash green. The top bar label is not updated here (only by a successful save,
  `06-saving.md`, or a load, §14).

### 8.2 Description

Stores the text as the header description on every change (§4.2) and updates the counter.

### 8.3 Mission tags (Enter, or losing focus, in the mission tags box)

- If the current type has extra data: its tag set is cleared, the text is split at `,`
  **without trimming**, and every piece (including empty ones; `""` gives one empty tag) is
  added as an identifier.
- In all cases: the box text is set again and the box flashes green.

Mission tags row builder: horizontal layout group (1, 0.25) of the given parent, stretch;
label (0.6, 1) `subeditor.missiontags`, wrapped, CenterLeft; text box (0.4, 1) with tooltip
`subeditor.missiontags.tooltip`, overflow clip, text = the given tags joined with `,`; Enter
and focus loss both call the commit; the row's max size = the box's max size.

---

## 9. Where each field goes

The writing order and value formatting are `06-saving.md`; reading is `campaign-setup.md`
§2.1 and the specs named. "Prop" = written by the serialisable-property rule (attribute name
as shown; `06-saving.md` §5.3). Editable header properties are **always written**, also at
their default; only `GapPositions`, `CanAttachToPrevious` and `WreckContainsThalamus` are
omitted at their default (`06-saving.md` §5.3; corrected by the coordinator after part 06).

| Control | Header field | `.sub` root attribute |
|---|---|---|
| Name box (via save) | name | `name` (the file name is the name, `06-saving.md`) |
| Description | description | `description` |
| Type | type | `type` (`Player`, `Outpost`, `OutpostModule`, `Wreck`, `BeaconStation`, `AIControlled`) |
| Layers visible by default | hidden-by-default set | `layerhiddenbydefault` (comma + space list; only when not empty) |
| Price | price | `price` |
| Sold by faction | sold-by-faction set | `SoldByFaction` |
| Min reputation | minimum reputation | `MinReputationToBuy` |
| Class | class | `class` (only `Player` without `Shuttle`) |
| Class = Shuttle, Hide in menus | tags | `tags` (`Shuttle`, `HideInMenus`, both as `Shuttle, HideInMenus`; no tag is written as `0`) |
| Tier | tier | `tier` |
| Crew size | crew size min/max | `recommendedcrewsizemin`, `recommendedcrewsizemax` |
| Crew experience | crew experience | `recommendedcrewexperience` |
| Manually outfitted | manually outfitted | `ismanuallyoutfitted` |
| Module type | module flags | `flags` |
| Allow attach | attach list | `allowattachto` |
| Location types | location type list | `allowedlocationtypes` |
| Gap positions | gap sides | `GapPositions` (prop, omitted when `None`) |
| Can attach to previous | sides | `CanAttachToPrevious` (prop, omitted when all four sides) |
| Max count (module) | max count | `MaxCount` (prop, always written; default 100) |
| Commonness (module) | commonness | `Commonness` (prop, always written; default 10) |
| Min/max level difficulty | extra data | `MinLevelDifficulty`, `MaxLevelDifficulty` (prop, always written; defaults 0, 100) |
| Mission tags | extra data tags | `MissionTags` (always written, `,`-joined) |
| Reward, Preferred difficulty, Commonness (AI) | AI sub data | `Reward`, `PreferredDifficulty`, `Commonness` (prop, always written; defaults 4000, 50, 100) |
| Beacon tick boxes | beacon data | `AllowDamagedWalls`, `AllowDamagedDevices`, `AllowDisconnectedWires` (prop, always written; default true), `Placement` (prop, always written; default `Bottom`) |
| Outpost tags | outpost tags | `outposttags` |
| Trigger events | trigger events | `triggeroutpostmissionevents` |
| Preview image | preview | `previewimage` (base64 PNG; `Player` only) |
| Required packages | required set | `requiredcontentpackages` (comma + space list) |
| Remote storage backup | — | not in the file; player config (§6.2) |
| Target package | — | not in the file; `filelist.xml` (`06-saving.md`) |

---

## 10. Load dialog: lifecycle and layout

### 10.1 Opening and closing

Opened by the top bar Open button (`01-screen.md`), which first closes the save dialog, and
rebuilt after a delete (§12). Building:

1. Close any item opened in the editor; refresh the saved submarine list (drop entries whose
   file is gone, changed on disk, or no longer in an enabled package — except files in the
   downloaded-subs folder `Submarines/Downloaded`; add files of enabled packages not yet
   listed; unreadable files are skipped); switch to the default mode.
2. Build the UI below.

Closed by: Cancel; a click on the background outside the inner frame; a secondary (right)
mouse click anywhere; a successful load (§14, §15); a resolution change; leaving the editor.
Escape: as in §2.2.

### 10.2 Layout

| Id | Element | Parent | Size / placement | Notes |
|---|---|---|---|---|
| D0 | Blocker | GUI canvas | canvas size, anchor Center | style `GUIBackgroundBlocker` |
| D0b | Close button | D0 | (1, 1), anchor Center, unstyled | click closes the dialog |
| D1 | Inner frame | D0 | relative (0.53, 0.75) with scale basis "smallest" (both relative values times the smaller canvas side), anchor Center, min 350 × 500 px | default frame style; drawn above D0b |
| D2 | Padded column | D1 | (0.9, 0.9), anchor Center | vertical layout group, stretch, relative spacing 0.01 |
| D3 | Top area | D2 (1st) | (1, 0.2) | vertical layout group, stretch, relative spacing 0.1: Delete button (1, 1), anchor TopCenter, `Delete`, disabled initially; tip text (1, 0.1) `DragAndDropSubmarineTip` (fallback empty), centred, wrapped, default `Font`; autosave dropdown (1, 1), anchor BottomCenter (§15; only when the autosave index is loaded) |
| D4 | Search box | D2 (2nd) | (1, 0.1) | text box, `Font`, clear button, overflow clip; placeholder text block (1, 1) inside: `serverlog.filter` ("Filter"), CenterLeft, `Font`, not focusable, ignored by layouts, colour × 0.5 (all channels); hidden while the box has focus, shown again on focus loss when the text is empty |
| D5 | Sub list | D2 (3rd) | (1, 0.7) | list box, plays the select sound on selection, scroll bar always visible (§11) |
| D6 | Buttons | D2 (4th) | (1, 0.1), horizontal, stretch, relative spacing 0.2; max height = Cancel's height after creation | Cancel (0.5, 1), anchor BottomLeft, `Cancel`; Load (0.5, 1), anchor BottomRight, `Load` (§13) |

---

## 11. The submarine list

### 11.1 Sources

1. Every entry of the saved submarine list (all types; includes files in the downloaded-subs
   folder if they were added to it).
2. When Steam remote storage is available: every cloud file whose name ends with `.sub`
   (case-sensitive): read it (failures are logged and skipped), gunzip, parse as XML. Parse
   failure → console error "[Remote Storage] Failed to load submarine "<file>" from remote
   storage: file is not a valid XML document." and skip. Otherwise a header is made from the
   root element with path = the cloud file name, marked **remote**. Remote entries are not added
   to the saved submarine list. A sub that is both local and backed up appears twice.

### 11.2 Order and group headers

Sorted (stable) by type in the order `Player`, `Outpost`, `OutpostModule`, `Wreck`,
`BeaconStation`, `AIControlled`, `Ruin`; then by internal name, **ordinal** (§1); then local
before remote.

Before the first sub of each type: a header text block (1, 0) with min height 35 px, text
`SubmarineType.<Type>` (for `AIControlled` the fallback `MissionType.Pirate` would be used if
that key were missing; it exists), `LargeFont`, centred, style `ListBoxElement`, not
focusable. `SubmarineType.Ruin` does not exist → empty header text.

### 11.3 Rows

Text block (1, 0) with min height 30 px, data = the header, text = internal name truncated to
(list width − 80 px) in `Font`.

- **Tooltip**: the file path; remote: path + space + `RemoteStorage` ("Steam Cloud"); a path
  under the user data folder (`~/.local/share/Daedalic Entertainment GmbH/Barotrauma` on
  Linux) is shown as `...` + the remainder.
- **Colour**: start with the accent colour of the first package (all packages, §1) whose
  active file list has the path (Vanilla: `GUI.TextColorNormal` from its `accentcolor`; a DLC:
  its `accentcolor`, default MediumPurple; local: `TextColorBright`; workshop: MediumPurple;
  none: `TextColorBright`). Then override: remote → DodgerBlue; else, if Vanilla's active files
  do not have the path: not owned by a local package but owned by some package (workshop or
  DLC) → MediumPurple; otherwise → `TextColorBright`.
- **Right-hand tag**: a text block (0.2, 1) inside the row, anchor CenterRight, alignment
  CenterRight, `SmallFont`, colour = row colour × 0.8, not focusable: `Shuttle` (fallback
  `RespawnShuttle`) for subs with the `Shuttle` tag, else for `Player` subs
  `submarineclass.<class>`.

### 11.4 Selection and the Delete button

Selecting a row (header rows cannot be selected): Delete's tooltip is cleared; then

- owned by a local package (core or regular) or remote → Delete enabled;
- otherwise Delete disabled, tooltip `cantdeletevanillasub` for vanilla subs, else
  `cantdeletemodsub` (`[modname]` = the first owning package among all packages, e.g. a DLC
  or workshop mod) when any package owns it, else no tooltip.

### 11.5 Filter

On every search text change: each sub row is visible iff the filter is empty or the
lower-cased internal name contains the lower-cased filter (invariant lower-casing; not
trimmed). Then, walking the rows from the end, each header is visible iff at least one sub row
of its group is visible.

---

## 12. Deleting a submarine

Delete button: if a row is selected, try to delete it; then Delete is disabled.

1. The **deletable package** = the first local package owning the sub, only if it is a
   regular (not core) package. Not remote and no deletable package → nothing happens (a
   sub of a local core package has Delete enabled but clicking does nothing; derived).
2. Message box `DeleteDialogLabel` ("Delete file?") / `DeleteDialogQuestion` (`[file]` =
   internal name), buttons `Yes`, `Cancel` (closes).
3. `Yes`:
   - remote: delete the cloud file of that name (the local copy is untouched);
   - else: delete the file; remove its entry from the package's `filelist.xml` and save it;
     reload the package's submarine and item assembly lists; **if the package has no files
     left, delete the package folder recursively**, refresh the local package list and disable
     removed packages; if the edited sub's path is the deleted path, the edited sub loses its
     path (a later save treats it as new). Any failure → console error `DeleteFileError`
     (`[file]` = path).
   - In both cases remove the header from the saved submarine list, rebuild the load dialog
     (search text lost), close the box.

---

## 13. Load button and package ownership

Load: no selected sub → nothing. Otherwise:

| Sub | Action |
|---|---|
| remote, or owned by a local package | load (§14) |
| owned by Vanilla | prompt `LoadingVanillaSubmarineHeader` / `LoadingVanillaSubmarineDesc` |
| owned by a DLC | prompt `LoadingDLCSubmarineHeader` / `LoadingDLCSubmarineDesc` |
| owned by a workshop package whose Steam item id is among the user's own published items | prompt `LoadingPublishedSubmarineHeader` / `LoadingPublishedSubmarineDesc` (`[modname]`) |
| owned by another workshop package | prompt `LoadingSubscribedSubmarineHeader` / `LoadingSubscribedSubmarineDesc` |
| none of these (e.g. a downloaded sub) | console error "Could not determine what kind of a content package the submarine <name> is from: not a local, vanilla, DLC or Workshop package."; nothing loads |

Prompts are message boxes with `LoadAnyway` (load, then close) and `Cancel` (close). The
published item ids are fetched asynchronously from the Steam workshop each time the editor is
entered; without Steam the set is empty, so every workshop sub counts as subscribed. The texts
explain that saving creates a copy in a local package (§6.3: such subs default to "Create new
local package"). The original's debug builds skip the vanilla/DLC prompts.

Ownership summary (what each category blocks):

| Category | Load | Delete | Default save target |
|---|---|---|---|
| Local regular package | direct | allowed | that package ("Update …") |
| Local core package | direct | button enabled, does nothing | that package |
| Vanilla | prompt | blocked, tooltip | new local package |
| DLC | prompt | blocked, tooltip with DLC name | new local package |
| Workshop (published by the user / subscribed) | prompt (two texts) | blocked, tooltip | new local package |
| Remote (cloud) | direct | allowed (cloud copy) | new local package unless a local package owns the path |
| None | refused (console error) | blocked | new local package |

---

## 14. Loading a submarine into the editor

Inputs: a header; "check id conflicts" (on, except in the retry below).

1. Unload every submarine and all entities (the world is empty from here on; the dummy
   character goes too).
2. **Id conflict check** (when on): walk the direct child elements of the header's root
   element in order; skip elements without an `ID` attribute; remember id → `identifier`
   attribute. At the **first** repeated id, show a message box `error` /
   `subeditor.duplicateiderror` with `[entity1]` = "`<first identifier> (<id>)`",
   `[entity2]` = "`<second identifier> (<id>)`", buttons `Yes`, `No`, and stop (the world
   stays empty, the load dialog stays open):
   - `Yes`: remove the second element from the header's document **in memory** (the cached
     document of the saved submarine list, so later loads in the same session no longer see
     it; the file is unchanged until saved), load again without the check, close the box;
   - `No`: load again without the check (the remapping of `submarine-format.md` §4 handles
     the duplicate as it does in game), close the box.
   Later duplicates are not reported.
3. Build the submarine from the header (`submarine-format.md` §5–§7; the editor gets its own
   copy of the header, sharing the cached document). Make it the edited sub and update its
   transform without interpolation. On any failure: console error "Failed to load the
   submarine. The submarine file might be corrupted." and stop (the world stays empty and the
   load dialog open).
4. Clear the undo history (`02-entity-editing.md`).
5. Create the dummy character (`01-screen.md`).
6. Top bar name label = the header name truncated to the label width.
7. Camera position = sub position + the sub's hidden-sub offset (`world-rendering.md` §2.3).
8. Close the load dialog.
9. If the header's `gameversion` is below 0.8.9.0 (absent → 0.0.0.0): message box `Warning` /
   `AdjustLightsPrompt` with `Yes`/`No`. `Yes`: for every item that is not inside an inventory
   and has no physics body, every light component's colour alpha is halved (RGB kept), then a
   message box with empty header and `AdjustedLightsNotification`; not recorded in the undo
   history. `No`: close.
10. Rebuild the layer list from the entities (`02-entity-editing.md`); hidden-by-default
    layers are **not** applied in the editor (§4.4).

Other callers of this procedure: the confirmed file drop (§16) and the `converttowreck`
console command (`debug-console.md`). The `editsubs <path>` command loads a file with the
plain submarine loader before entering the editor (`debug-console.md`, `01-screen.md`).

---

## 15. Autosave list and loading an autosave

Autosave files and the index `Submarines/.AutoSaves/autosaves.xml` are written by
`06-saving.md`; the index is read when the editor is entered (`01-screen.md`). Index format:
root `AutoSaves`, children `AutoSave` with `file` (path), `name` (sub name), `time` (whole
seconds since 0001-01-01 UTC), appended in creation order.

**Dropdown** (D3, only when the index document has a root, even with no entries): label
`LoadAutoSave` ("Load autosave"), tooltip `LoadAutoSaveTooltip`, list length min(6, entry
count) (clamped to at least 2 rows by the dropdown, `gui-layout.md` §10.8). Items, **newest
first** (reverse document order):

- age = now (UTC) − `time`;
- age text: under 1 minute → `subeditor.savedjustnow`; over 60 minutes →
  `subeditor.savedmorethanhour`; else `subeditor.saveageminutes` with `[minutes]` = the
  minutes component of the age;
- item text `subeditor.autosaveentry` with `[submarine]` = `name` (fallback text of
  `UnspecifiedSubFileName`) and `[saveage]` = the age text;
- item tooltip `subeditor.autosaveage` with `[hours]` = floor(total hours), `[minutes]`,
  `[seconds]` = the minute and second components.

Selecting an item loads it at once:

1. `file` empty or whitespace → nothing.
2. Unload everything and load the file as a new header (plain loader; **no** id conflict
   check, **no** undo history clearing, **no** old-lights prompt).
3. Header name = the root `name` attribute (kept from the file name when absent; on error a
   console error "Failed to find a name for the submarine." and `UnspecifiedSubFileName`).
4. Make it the edited sub; set its previous transform to its position and update the
   transform; top bar label = the name truncated; rebuild the layer list; create the dummy
   character; camera as in §14 step 7; close the load dialog.

The loaded sub's path is the autosave file, which no package owns, so the save dialog
defaults to "Create new local package". A missing or unreadable autosave file is not caught
in the original (derived; see Abyssal notes).

---

## 16. Files dropped onto the window

Dispatch: the window's file-drop event goes to the current screen with the path and the
lower-cased extension; nothing happens if the path is empty or the file does not exist. In the
editor (any time, dialogs open or not):

| Extension | Effect |
|---|---|
| `.sub` | Read the file as a header. Corrupted (unreadable or no root) → console error "Could not drag and drop the file. File "<path>" is corrupted!" Otherwise a confirmation box `Load` / `SubEditor.LoadConfirmBody` (`[submarine]` = name; "All unsaved changes will be lost.") with `Ok`/`Cancel`, min size 300 × 175 px: `Ok` → load with the id check (§14); `Cancel` → discard. The file is not copied; its path stays outside any package, so saving defaults to a new local package. |
| `.xml` | Item assembly paste at the mouse position (`03-properties.md`). |
| `.png`, `.jpg`, `.jpeg` | Only while the save dialog exists: load the image (no size limit) as the shown preview and the header preview. Otherwise ignored. |
| anything else | Console error "Could not drag and drop the file. "<ext>" is not a valid file extension! (expected .xml, .sub, .png or .jpg)" |

---

## 17. New submarine

The original has **no** "new submarine" action. An empty submarine (name
`unspecifiedsubfilename`) is created only when the editor is entered without one
(`01-screen.md`); clearing the editor otherwise means deleting entities (`02-entity-editing.md`)
or leaving and re-entering.

---

## Keyboard and mouse

| Input | Condition | Effect |
|---|---|---|
| Ctrl+S | no text box focused, default mode, not moving entities (`01-screen.md`) | open the save dialog (§2.1) |
| Ctrl+Shift+S | same | quick save if the sub is named, else open the dialog (§2.1) |
| Secondary click anywhere | load dialog open | close the load dialog |
| Secondary click anywhere | save dialog open, no load dialog | close the save dialog |
| Primary click on the load dialog background | load dialog open | close it |
| Enter in the name box | | commit the name (§8.1) |
| Enter / focus loss in mission tags, outpost tags, trigger events boxes | | commit (§5.7, §8.3) |
| Typing in a number input | | value stored at once, unclamped; Enter / focus loss clamps (§1) |
| Escape | dialog open | global rule: unfocus the text box, else pause menu (§2.2) |
| Up/Down in a focused dropdown, list keys | | `gui-layout.md` §10.7–10.8 |
| File drop | editor screen | §16 |

## Sounds

All UI (`guisound`, `audio.md` §4.3); none are world sounds:

- `Select`: every button click (Cancel, Save, Load, Delete, Create, Browse..., tab buttons,
  `+`, crew experience arrows, message box buttons), selecting a load list row (the list plays
  on selection), dropdown item selection, text box focus.
- `TickBox`: tick boxes (beacon settings, hide in menus, manually outfitted, remote storage,
  required packages, multi-select dropdown items).
- `Increase` / `Decrease`: number-input plus/minus buttons.
- `UIMessage`: the HUD message of §7 step 1 (not when the same message is already shown).
- Opening the dialogs and message boxes plays nothing.

## Abyssal notes

1. **Writes and deletes in local packages.** Deleting (§12) removes files, edits
   `filelist.xml` and may delete a whole package folder. The original's local packages live
   in `LocalMods/` inside the install, which AGENTS.md §5 forbids writing to. The location is
   a decision shared with `06-saving.md` (Decision 1). All paths go through the
   case-insensitive resolver; deletions only ever inside the chosen local-packages folder,
   never in the install, vanilla, DLC or workshop folders (validate before deleting
   recursively).
2. **Threading** (`docs/ARCHITECTURE.md` §3): the dialogs live on the client thread. The
   header is editor document data owned by the simulation thread with the world; every control
   change is sent as an editor command (not recorded in the undo history: the original records
   none of these edits). Values that need the world — base price (§5.2), gap side detection
   (§5.3), auto-detected packages (§6.4), layer list — are computed on the simulation thread
   and delivered with the request to open the dialog or as the command's reply.
3. **Live editing, no revert** (§1): reproduce; Cancel must not restore anything.
4. **Failure handling**: where the original crashes or leaves a broken state, Abyssal reports
   an error instead: a missing/corrupt autosave (§15 step 2) and a failed load (§14 step 3;
   the original leaves an already-removed sub as the edited sub) → console error and an empty
   new submarine, load dialog left open.
5. **Ordering**: list sorting is ordinal (§1); package rows in the target tab follow the
   source order, which is undefined inside a source in the original — Abyssal sorts each
   source by package name (UI-only, not compatibility-relevant).
6. **Steam features** (remote storage §6.2, §11.1, published-item check §13) exist only with
   the Steam API of ADR 0019; with an emulator or without Steam they are hidden/empty, exactly
   like the original without Steam.
7. **Text quirks** to keep: the preview size limit is 4 MiB although the text says 1 MB; the
   attach-to label checks the module flags (§5.3); stale controls after a type switch (§5.1).
8. **Debug-only original features** (modify Vanilla/DLC targets, the "mods enabled" save
   warning) are not implemented: they write into the install.

## Test plan

Unit tests (hand-written fixtures; no install data):

1. Base price: hulls 100×100 and 200×50 px plus items whose prefabs have (a) `baseprice=100`
   with store children multipliers 0.5 and 2 → min 50, (b) legacy `buyprice` 30/70 → 30,
   (c) no price → 0; expect max(1000, trunc(V/500 + I/100)); and 0 with debug draw on.
2. Header normalisation on open: tier 0 → 1, 5 → 3; price below base raised; experience
   `Unknown` → `CrewExperienceLow`; crew 0/0 → 1/1; crew 3/2 stays as loaded until an input
   changes.
3. Crew size coupling: set min 5 with max 2 → max 5; set max 1 with min 5 → min 1.
4. Class dropdown: selecting `Shuttle` sets tag + `Undefined`; selecting `Attack` removes the
   tag.
5. Module flags/attach/location normalisation through the dropdown handlers (including
   `none` + other, `any` + other, only `Any` → empty location list) and the `+` path.
6. Gap side detection: fixture with four single-hull gaps (left, right, top, bottom), one at a
   docking port, one with a door with `UseBetweenOutpostModules=false` → exactly the four
   sides minus the skipped ones; no detection when sides are already set.
7. Type switch: wreck → beacon keeps wreck data, copies the on-screen difficulty values and
   shows the beacon's mission tags.
8. Mission tags commit: `a, b` → `a`, ` b` (untrimmed); `` → one empty tag; outpost tags
   `a, ,b` → `a`, ``, `b` (trimmed); whitespace → empty set.
9. Required packages list: header requires an alt name of a known package → renamed; packages
   with only sub/assembly files skipped; auto-detect from entity prefab packages.
10. Load list: sort by type, ordinal name (`B` before `a`), local before remote; filter hides
    empty group headers; colours per category; Delete enabling/tooltips per §11.4.
11. Id conflict scan: fixture with ids 1, 2, 1 → reports the first pair only; elements
    without `ID` ignored; `Yes` removes the second element in memory.
12. Autosave list: index fixture with three entries → newest first, age texts at 30 s,
    10 min, 2 h; count min(6, n).
13. Delete: temp local package with one sub → file deleted, `filelist.xml` updated, empty
    package folder removed; a core local package → no-op; paths outside the local folder
    refused.
14. File drop dispatch by lower-cased extension; image drop ignored without the save dialog.

`#[ignore]` install tests (`ABYSSAL_GAME_DIR`):

15. Every text key named in this spec exists in English (except `SubmarineType.Ruin` and
    `submarineclass.undefined.description`, expected missing).
16. Every style named exists in `style.xml`.
17. Base price of each vanilla player sub computed from the install: compare with the editor's
    value (UNVERIFIED 3).
18. Load-list build over the install: categories and colours for Vanilla and H&H subs.

Screenshot parity (`crates/abyssal-parity`): save dialog for a player sub, an outpost
module, a beacon and an AI sub at 1920×1080 and 1280×720; load dialog with and without the
autosave dropdown; both target/required tabs.

Round trip: open a vanilla sub, open and cancel the save dialog, save to a temp package →
the changed header fields are exactly the ones §2.1 step 3 predicts.

## UNVERIFIED

1. **Save dialog geometry**: open the save dialog for a `Player` sub at 1920×1080, GUI scale
   1, and screenshot; compare row heights of the left column and the player settings (stretch
   and min-height interplay of §3–§5.2).
2. **Load dialog top area**: screenshot the load dialog with an autosave index present and
   absent; measure the Delete button, tip and dropdown heights (stretch of relative heights 1,
   0.1, 1 in 20 % of the column).
3. **Base price**: in the editor, open Humpback's save dialog with debug draw off and type a
   price of 0, press Enter: the input clamps to the base price; compare with §5.2's formula.
4. **Save click while a number input is focused**: type a price below the base, click Save
   without pressing Enter, then read the saved `price`: expected the clamped value if focus
   loss is processed before the click handler, else the typed one.
5. **Ordinal sorting**: create local subs named `a` and `B`; the load list should show `B`
   first.
6. **Type switch quirk**: open the save dialog for a `Player` sub, switch to Outpost module:
   the gap position and "can attach to previous" lists should be empty and max count show
   1000.
7. **Autosave dropdown with zero entries**: delete all entries from `autosaves.xml` (keep the
   root) and open the load dialog: the dropdown should still be shown, with an empty 2-row
   list.

## Decisions for the user

1. **Where Abyssal keeps local packages it writes and deletes** (shared with `06-saving.md`;
   decide once). The original uses `LocalMods/` inside the install; AGENTS.md §5 forbids writing
   into the install.
   - (a) Abyssal's own folder (e.g. `~/.local/share/abyssal/LocalMods`), discovered as an
     extra local source; the original does not see these subs unless the user copies them.
   - (b) An explicit exception to AGENTS.md §5 for `LocalMods/` only (ADR), so subs made in
     Abyssal appear in the original and delete works on the same folder.
   - (c) (a) plus an explicit "Export to the game's LocalMods" action per package (needs the
     same exception, but only on user action).
   Recommended: (c) — default writes stay outside the install; interop is one deliberate click.
2. **Undo history after loading an autosave**: the original keeps the old undo history
   (commands referring to removed entities). (a) reproduce; (b) clear it as the normal load
   does. Recommended: (b), purely local UI state with no compatibility effect.

## Findings for other specs

Items for specs outside `sub-editor/` applied 2026-12-21 (status per item: `README.md` §8).
Items addressed to other parts of this spec were not part of that pass.

1. `submarine-format.md` §1.2 table (type-specific row): `SoldByFaction` and
   `MinReputationToBuy` are general header attributes (player subs), not AI-sub data;
   `MinLevelDifficulty`, `MaxLevelDifficulty` and `MissionTags` belong to wrecks, beacon
   stations **and** AI subs; the AI sub `Commonness` attribute is missing.
2. `campaign-setup.md` Abyssal notes item 2 says name sorting uses the current culture's
   collation (ICU/NLS). All shipped builds set invariant globalization
   (`LinuxClient.csproj` etc.), under which culture comparisons are ordinal; the tie-breaking
   proposal there should be revisited.
3. No spec covers the generic file browser (`C/GUI/FileSelection.cs`), used by Browse...
   (§6.1) and possibly other editors. **Resolved 2026-12-21**: `file-browser.md` (all five
   callers).
4. The number input component is only partly in `campaign-setup.md` §5.4; the live,
   unclamped value reporting (§1) should move into `gui-layout.md` §10.
5. For `06-saving.md`: type data of earlier types survives a type change (§5.1), so a sub
   switched from `Wreck` to another type still carries wreck data when saved; the save dialog
   closes even when the procedure refuses (§7 step 5); an outpost module's header preview is
   cleared before saving (§7 step 3); the remote-storage flag is read before saving.
6. For `01-screen.md`: the quick-save condition compares the top bar label text with
   `unspecifiedsubfilename`; Ctrl+S is handled only in the default mode with no focused text
   box and no entity move in progress; the published-workshop-id fetch happens on entering the
   editor.

## Ledger notes (applied 2026-12-21)

| Ledger file | Entry (`original`) | Status | Note |
|---|---|---|---|
| `ledger/screens.toml` | `…/BarotraumaClient/ClientSource/Screens/SubEditorScreen.cs` | studying | Sub editor: save dialog (sub info, type settings, target/required packages), save pre-checks, quick save entry, load dialog, delete, load procedure, autosave loading, file drop, text-box helpers. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §2–§16) |
| `ledger/map.toml` | `…/BarotraumaShared/SharedSource/Map/SubmarineInfo.cs` | studying | Sub editor: header fields edited by the save dialog, defaults, tag/class/tier handling, saved list refresh. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §1, §5, §9, §10) |
| `ledger/map.toml` | `…/BarotraumaClient/ClientSource/Map/SubmarineInfo.cs` | studying | Sub editor: preview image as header data. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §6.1) |
| `ledger/map.toml` | `…/BarotraumaShared/SharedSource/Map/Outposts/ExtraSubmarineInfo.cs` | studying | Sub editor: wreck/beacon/AI sub settings and their defaults. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §5.4–§5.6, §9) |
| `ledger/map.toml` | `…/BarotraumaShared/SharedSource/Map/Outposts/OutpostModuleInfo.cs` | studying | Sub editor: module settings, normalisation on edit, gap side detection. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §5.3) |
| `ledger/map.toml` | `…/BarotraumaShared/SharedSource/Map/Submarine.cs` | studying | Sub editor: base price formula, unload/load used by the editor. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §5.2, §14, §15) |
| `ledger/map.toml` | `…/BarotraumaShared/SharedSource/Map/PriceInfo.cs` | studying | Sub editor: item minimum price for the base price. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §5.2) |
| `ledger/items.toml` | `…/BarotraumaShared/SharedSource/Items/ItemPrefab.cs` | studying | Sub editor: minimum price of an item prefab. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §5.2) |
| `ledger/gui.toml` | `…/BarotraumaClient/ClientSource/GUI/GUINumberInput.cs` | studying | Sub editor: live unclamped value reporting, clamp on Enter/focus loss, steps. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §1) |
| `ledger/gui.toml` | `…/BarotraumaClient/ClientSource/GUI/GUIDropDown.cs` | studying | Sub editor: multi-select labels and handlers. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §1) |
| `ledger/gui.toml` | `…/BarotraumaClient/ClientSource/GUI/GUITickBox.cs` | studying | Sub editor: tick box callbacks (return value ignored). (spec: docs/specs/sub-editor/05-sub-info-and-load.md §6.2) |
| `ledger/gui.toml` | `…/BarotraumaClient/ClientSource/GUI/GUITextBox.cs` | studying | Sub editor: text set always reports a change. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §1, §4) |
| `ledger/gui.toml` | `…/BarotraumaClient/ClientSource/GUI/GUIComponent.cs` | studying | Sub editor: flash default colour and duration. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §1) |
| `ledger/gui.toml` | `…/BarotraumaClient/ClientSource/GUI/GUI.cs` | studying | Sub editor: confirmation box (file drop), HUD message sound. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §7, §16) |
| `ledger/gui.toml` | `…/BarotraumaClient/ClientSource/GUI/FileSelection.cs` | studying | Sub editor: used by preview Browse; filters only. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §6.1) |
| `ledger/root.toml` | `…/BarotraumaClient/ClientSource/GameMain.cs` | studying | Sub editor: file drop dispatch, Escape order. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §2.2, §16) |
| `ledger/root.toml` | `…/BarotraumaClient/ClientSource/DebugConsole.cs` | studying | Sub editor: `editsubs` and `converttowreck` load paths. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §14) |
| `ledger/steam.toml` | `…/BarotraumaShared/SharedSource/Steam/RemoteStorageHelper.cs` | studying | Sub editor: cloud sub listing and deletion. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §6.2, §11.1, §12) |
| `ledger/steam.toml` | `…/BarotraumaClient/ClientSource/Steam/RemoteStorageHelper.cs` | studying | Sub editor: enable-cloud prompt. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §6.2) |
| `ledger/settings.toml` | `…/BarotraumaShared/SharedSource/Settings/GameSettings.cs` | studying | Sub editor: `submarinesettings` remote-storage paths. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §6.2) |
| `ledger/contentmanagement.toml` | `…/BarotraumaShared/SharedSource/ContentManagement/ContentPackage/ContentPackage.cs` | studying | Sub editor: accent colours in the load list. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §11.3) |
| `ledger/contentmanagement.toml` | `…/BarotraumaShared/SharedSource/ContentManagement/ContentPackageManager.cs` | studying | Sub editor: package list order for required packages and ownership. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §6.3, §6.4, §13) |
| `ledger/utils.toml` | `…/BarotraumaShared/SharedSource/Utils/SaveUtil.cs` | studying | Sub editor: user data folder (tooltips), downloaded-subs folder. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §10.1, §11.3) |
| `ledger/text.toml` | `…/BarotraumaShared/SharedSource/Text/TextManager.cs` | studying | Sub editor: capitalising raw identifiers for labels. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §1) |
| `ledger/text.toml` | `…/BarotraumaShared/SharedSource/Text/LocalizedString/CapitalizeLString.cs` | studying | Sub editor: capitalising = first character upper-cased. (spec: docs/specs/sub-editor/05-sub-info-and-load.md §1) |
| (no entry found) | `Libraries/BarotraumaLibs/BarotraumaCore/Utils/Identifier.cs` | — | add an entry: identifier list splitting (trimmed, empty entries kept). (spec: docs/specs/sub-editor/05-sub-info-and-load.md §5.7) |

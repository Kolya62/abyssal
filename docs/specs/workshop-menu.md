# Mods tab ("workshop menu") of the settings menu (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the content of the
settings menu's **Mods** tab in full: the read-only variant shown outside the main menu,
the editable variant shown in the main menu (installed-mods lists, core package
selector, search and filters, drag and drop, context menu, presets, local-mod file
operations), how pending mod-list changes are applied and saved, the prompts that can
appear on apply, and exactly what the original shows when Steam is not available.
Steam-only parts (popular mods, publishing, subscriptions, update checks, item detail
pages) are summarised only. Written in our own words; no code copied.

"Derived" = follows from reading the code and the data, not yet seen on screen. Pixel
numbers are derived for 1920×1080, GUI scale 1, and may be off by ±2 px because of
integer truncation and rounding inside stretched layout groups.

This spec replaces the short summary in `settings-menu.md` §8. Menu-level rules (frame,
tab bar, Apply/Close buttons, pending settings copy) stay in `settings-menu.md`. Package
discovery, the enabled set, `config_player.xml` `<contentpackages>`, dependencies and
automatic ordering are in `content-packages.md` (§1.4, §1.4.1, §3, §6). Generic
component behaviour (rect transforms, layout groups and stretching, list boxes,
dropdowns, text boxes, tick boxes, message boxes, tooltips, sounds) is in
`gui-layout.md`; styles, fonts, GUI scale and named colours in `ui-style.md`; text lookup
and fallback in `texts.md`.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`, `W/` = `C/Steam/WorkshopMenu/`.

## Sources

- `W/WorkshopMenu.cs` (base: name matching used by search)
- `W/UiUtil.cs` (row helpers, search box, error/dependency/order markers on entries)
- `W/Immutable/ImmutableWorkshopMenu.cs` (read-only variant)
- `W/Mutable/MutableWorkshopMenu.cs` (editable variant frame, sub-tabs, apply,
  plugin-unload prompt, code-mod warning prompt, unsaved-change check, enable/disable
  from other tabs)
- `W/Mutable/InstalledTab.cs` (installed-mods tab: layout, lists, drag and drop,
  filters, populate, context menu, dependency info box)
- `W/Mutable/ModListPreset.cs` (preset file format, save/load/delete dialogs)
- `W/Mutable/ItemList.cs` (horizontal detail container, Steam item lists, item detail
  page; summary only)
- `W/Mutable/PublishTab.cs`, `W/BBCode.cs` (publish tab, description formatting;
  summary only)
- `C/Settings/SettingsMenu.cs` (Mods tab creation, variant choice, Apply/Close,
  unsaved-change check, auto-order refresh, DLC tab interplay)
- `C/ContentManagement/ModMerger.cs` (merge local mods)
- `C/Screens/ModDownloadScreen.cs` (other callers of the code-mod warning prompt)
- `C/Steam/BulkDownloader.cs` (bulk Workshop updates; summary only)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (Mods entry, mod-update button reset,
  background refresh on package-list change)
- `C/GUI/GUIListBox.cs` (selection modes, item dragging, dragged-item drawing),
  `C/GUI/GUIContextMenu.cs` (context menu), `C/GUI/GUIDropDown.cs` (non-text items,
  list size), `C/GUI/GUITextBox.cs` (clear button, pen icon), `C/GUI/GUIButton.cs`
  (toggle on click without handler), `C/GUI/GUIScissorComponent.cs` (name clipping),
  `C/PlayerInput.cs` (double click)
- `S/ContentManagement/ContentPackageManager.cs` (package sources and their order,
  rescan, enabled set changes, refusal of broken packages, assembly approval list)
- `S/ContentManagement/ContentPackage/ContentPackage.cs` (accent colour, error state,
  dependency state, enabled index, local rename/delete/copy, Workshop description
  fetch, update check)
- `S/ContentManagement/ContentFile/PluginInfoFile.cs` (when a package needs the
  code-mod warning)
- `S/Settings/GameSettings.cs` (`SaveCurrentConfig`: what is written for the enabled
  list)
- `S/Steam/Workshop.cs`, `S/Steam/SteamManager.cs` (what Steam queries return when
  Steam is not initialised)
- `S/Utils/SafeIO.cs`, `S/Utils/ToolBox.cs` (file-name character removal, safe XML
  save), `S/Serialization/XMLExtensions.cs` (`TryLoadXml`, `GetAttributeUInt64`)
- `L/Utils/MathUtils.cs` (`Alignment` flag values)
- Install: `Content/UI/style.xml` (styles in §14.1), `Content/Texts/English/*.xml`,
  `Content/Texts/Russian/*.xml` (keys in §14.2), `Content/ContentPackages/Vanilla.xml`
  and `DLC/Home & Harbor/filelist.xml` (accent colours), `config_player.xml`.

## 1. Variants and Steam availability

### 1.1 Which variant

The Mods tab page (a settings-menu tab page that fills the whole content frame,
`settings-menu.md` §2.1) holds one of two variants, chosen when the settings menu is
built:

- **Editable** ("mutable"): the current screen is the main menu (the settings menu
  opened from the main menu's Settings, Mods or Extra Content entries).
- **Read-only** ("immutable"): any other screen (single-player or multiplayer round,
  lobby, editors; the menu is opened from the pause menu).

Building the Mods tab (either variant) also hides the main menu's mod-update button and
restarts its update-check timer (`main-menu.md`).

### 1.2 Steam availability

"Steam available" below means the Steamworks client was initialised successfully at
startup. It is evaluated when the menu is built (and, for some per-frame checks, every
frame). Abyssal has no Steam integration for now and must always behave as **Steam not
available** (§10).

## 2. Read-only variant (outside the main menu)

### 2.1 Layout

All rows are children of one **vertical layout group**: relative size (0.5, 1.0) of the
page, anchored `Center`, no stretch, no spacing, child anchor `TopLeft`. A "row" below is
relative size (1.0, 0.06) of that group unless stated (at the in-game overlay size the
page is ≈ 943×705 px, so the column is ≈ 471 px wide and a row is 42 px high; derived).

1. **Label**: text key `enabledcore`, `SubHeadingFont`, default text-block style and
   default alignment (`Left` only, so vertically centred, `gui-layout.md` §10.3).
2. **Core box**: a button with style `GUITextBoxNoIcon` (height fixed by the style:
   30 px at 1080p), text = name of the enabled core package, alignment `CenterLeft`,
   label padding 10 px left and right, 0 top and bottom. Not focusable and not
   selectable (no hover state, no click).
3. **Label**: text key `enabledregular`, `SubHeadingFont`.
4. **Enabled list**: list box with default style, relative height 0.66 (11 rows;
   465 px). Selection is refused (clicking does nothing); hover cursor is the default
   arrow. One entry per enabled regular package, in enabled order (top = highest
   priority): a text block (1.0, 0.07) of the list content, text = package name,
   default text colour (no accent colours), not focusable. Exception: a package with
   at least one fatal load error gets the error markers of §5.2 (red name and the
   tooltip) and becomes focusable so the tooltip can be shown (its text-block style
   then shows the `GUITextBlock` hover sprite while hovered; UNVERIFIED). Note that
   packages with fatal load errors are refused when the list is enabled
   (`content-packages.md` §6.2), so in practice this marker is almost never visible.
5. **Search box**: row (1.0, 0.06) holding the search box of §4.7.1 (text box 30 px
   high at the top of the 42 px row).
6. **Label**: text key `CannotChangeMods`, default `Font`.

### 2.2 Behaviour

- Typing in the search box hides the enabled-list entries whose package name does not
  contain the text (§5.6 matching; no tick-box filters here). Nothing else is
  interactive.
- The settings menu's Apply button is disabled while the Mods tab is the selected tab
  in this variant, even if other tabs have pending changes (`settings-menu.md` §2.4 rule:
  valid only for the editable variant). Selecting another tab enables it again.
- The read-only variant never changes the enabled set and never writes anything.

## 3. Editable variant: frame

### 3.1 Hierarchy

The page holds a **main layout**: vertical layout group filling the page, stretch on,
absolute spacing trunc(4 × GUI scale) px. Children in order:

1. **Sub-tab bar**: horizontal layout group, stretch on. Relative size (1.0, 0.05) when
   Steam is available; **(0, 0) and invisible** when it is not.
2. *(Steam only)* **Find mods button**: relative (1.0, 0.05), style `GUIButtonSmall`
   (height fixed by the style, 20 px at 1080p), text key `FindModsButton`. Click opens
   the Steam overlay on the game's Workshop page.
3. **Sub-tab content frame**: relative (1.0, 0.95), no style. Each sub-tab's page is a
   frame without style, relative (0.98, 0.98) of it, centred; only the selected page is
   visible.
4. A zero-size invisible updater (each frame: Steam subscription sync, §10).

Sub-tabs, in order: **Installed mods** (always), **Popular mods** and **Publish** (only
created when Steam is available). Each sub-tab button: relative (1.0, 1.0) of the bar,
anchored and pivoted `BottomCenter`, style `GUITabButton`, text key
`workshopmenutab.InstalledMods` / `workshopmenutab.PopularMods` /
`workshopmenutab.Publish`; its own and its children's max sizes are removed so the bar's
stretch gives the buttons equal widths. Clicking the button of another sub-tab selects
it (clicking the current one does nothing). Selecting a sub-tab: shows its page, marks
its button selected, cancels pending Steam thumbnail downloads and frees thumbnails,
then (re)builds the page: Installed → populate (§5.1); Popular → popular item list;
Publish → own items list. The menu opens on **Installed mods**.

The space taken by the invisible zero-size sub-tab bar still counts for the main
layout's spacing (layout groups skip only components that ignore layout groups), so
without Steam the content frame starts 4 px below the page top.

### 3.2 Derived geometry at 1920×1080 (main-menu placement)

Page = settings content frame, 1006×705 px (`settings-menu.md` §2.2). Coordinates are
relative to the page's top-left corner.

| Element | Without Steam | With Steam |
|---|---|---|
| Sub-tab bar | 0×0 at y 0 (invisible) | 1006×34 at y 0 |
| Find mods button | — | 1006×20 at y 37 |
| Sub-tab content frame | 1006×697 at y 4 | 1006×641 at y 61 |
| Installed page (0.98×0.98, centred) | 985×683 at (10, 11) | 985×628 at (10, 67) |

All further geometry in §4.8 is for the no-Steam case.

## 4. Installed mods tab: layout

### 4.1 Detail container

The Installed page holds a **horizontal list box** without style that fills it, with
its scroll bar disabled and invisible and the default arrow cursor. Its content has two
items side by side, each the full size of the list:

1. the **main column** (§4.2), first;
2. the **detail page**: a vertical layout group with a header row (1.0, 0.05: a back
   button, relative (0.04, 1.0), style `GUIButtonToggleLeft`), a padding (1.0, 0.005)
   and a detail frame (1.0, 0.945).

Every frame the list's scroll moves towards 1 (detail page shown) while an item is
selected for details, else towards 0 (main column shown): new scroll = scroll + (target
− scroll) × 0.3, snapped to the target once nearly equal. The detail page is only ever
filled for **Workshop items fetched from Steam** (§10); without Steam it is never
shown. The back button deselects the item, which rebuilds the lists (§5.1).

### 4.2 Main column

Vertical layout group filling its item, child anchor `TopCenter`, stretch on, absolute
spacing trunc(5 × GUI scale). Children:

1. **Top row**: horizontal layout group (1.0, 0.13), no stretch, no spacing, holding
   three columns: left (0.475, 1.0), centre gap (0.05, 1.0, empty frame), right
   (0.475, 1.0). The left and right columns are vertical layout groups.
2. **Lists row**: the same three-column structure with height 0.8.
3. **Filter row**: horizontal layout group (1.0, 0.06), stretch on, relative spacing 0.01.

### 4.3 Top row

**Left column** (vertical, stretch on):

1. Label, text key `enabledcore`, `SubHeadingFont`, relative (1.0, 0.06).
2. **Core package dropdown**: a dropdown with default style `GUIDropDown` (height
   fixed by the style: 30 px at 1080p), relative width 1.0, default element count 4 (so
   its opened list is 4 × the dropdown height = 120 px, below it). It accepts non-text
   items (items are the frames of §4.6, not text blocks). The closed button shows the
   selected core package's name; the button text colour is `Red` when that package has
   any error (fatal load errors, an enable error or missing dependencies) and
   `TextColorNormal` otherwise.
3. An empty label (1.0, 0.06), `SubHeadingFont` (spacer).

Stretching gives the two labels about 30 px each and leaves the dropdown at 30 px, so the
dropdown sits roughly in the vertical middle of the top row (derived).

**Right column** (vertical, no stretch, child anchor `CenterLeft`): one horizontal
layout group (1.0, 0.5), vertically centred in the column, child anchor `CenterLeft`,
stretch on, relative spacing 0.05. Children left to right:

1. padding frame, relative width 1.0;
2. padding frame, relative width 3.0;
3. **Refresh button**: square (relative (1, 1), scale basis "both height"), style
   `GUIReloadButton`, tooltip text key `RefreshModLists`. Click: populate the lists
   (§5.1, keeping the pending enabled list).
4. *(Steam only)* **Update all button**: square, style `GUIUpdateButton`, initially
   disabled with no tooltip; enabled with tooltip `ModUpdatesAvailable` once an
   installed Workshop mod is found to be out of date (§10). Click starts the bulk update
   (§10).
5. padding frame, relative width 0.1.

The paddings shrink under the stretch; the square buttons keep their size, so the
button(s) end up near the right edge of the right column (the refresh button's right
edge ≈ 14 px from the column's right edge without Steam; derived).

### 4.4 Lists row

**Left column** (vertical, no stretch, child anchor `TopLeft`):

1. Header label (1.0, 0.06), text key `enabledregular`, `SubHeadingFont`. Inside it, at
   its right end (anchor `CenterRight`): an **info icon**, a square image whose side is
   the label's height at creation, style `GUIButtonInfo`, tooltip text key
   `ModLoadOrderExplanation`.
2. **Enabled list**: list box with default style, relative (1.0, 0.93).

**Right column** (vertical, child anchor `TopRight`):

1. Header label (1.0, 0.06), text key `disabledregular`, `SubHeadingFont` (full width,
   so the text is still left-aligned).
2. **Disabled list**: list box with default style, relative (1.0, 0.93).

Both lists: drag mode "drag outside the box" with the dragged entry hidden from its slot
(§5.5), selection mode "shift/ctrl for multiple" (§5.3), select sound on, drag-start
sound `Select`; drag-stop sound `Increase` for the enabled list and `Decrease` for the
disabled list (§5.8).

**Centre gap**: one **swap button**, relative (0.95, 0.95) with scale basis "both width"
(a square of 0.95 × the gap width), anchored `Center` in the gap, i.e. vertically centred
on the whole lists row (slightly above the lists' own centre, because the headers take
the top). Hidden until an entry is selected. Style `GUIButtonToggleRight` (arrow towards
the disabled list) while the selection is in the enabled list, `GUIButtonToggleLeft`
while it is in the disabled list. Its own click sound is off (§5.8). Action §5.4.

### 4.5 Mod entry (both lists)

One entry per regular package:

- **Entry frame**: style `ListBoxElement`, relative (1.0, 0.08) of the list content.
  It carries the package; its tooltip is the marker text of §5.2 (empty if none; then,
  when the tooltip is first about to be drawn, the Workshop description is fetched from
  Steam and, if non-empty, becomes the tooltip with `...` appended; without Steam
  nothing is fetched and there is no tooltip).
- Inside: a **horizontal layout group** (0.95, 0.9), centred, child anchor
  `CenterLeft`, stretch on, relative spacing 0.02. Children left to right:
  1. **Drag handle**: a button, relative (0.5, 0.5) with scale basis "both height" (a
     square of half the row height), style `GUIDragIndicator`, not focusable.
  2. **Name**: a clipping container (relative (0.8, 1.0), not focusable; content outside
     its rectangle is cut, no ellipsis) holding a text block that fills it: text =
     package name, default `Font`, default alignment (left, vertically centred), not
     focusable, text colour = the package's **accent colour**:
     - local mod (in `LocalMods`): `TextColorBright` (white);
     - Workshop mod: MediumPurple (147,112,219);
     - others (DLC; Vanilla in the core list): the package's `accentcolor` attribute
       (default MediumPurple; Vanilla declares `GUI.TextColorNormal`, the Home & Harbor
       DLC `#7EF2FF`).
     Markers (§5.2) may override this colour with `Yellow` or `Red`.
  3. **Action button** (square, relative (1, 1) with scale basis "smallest", i.e. the
     row height), depending on the source:
     - local mod: style `WorkshopMenu.EditButton`, tooltip `OpenLocalModInExplorer`;
       click opens the mod's folder in the system file manager.
     - Workshop mod: an **info button**, initially without style (invisible) and not
       selectable (no hover state); disabled when Steam is not available. Once the
       background "published items" query finishes, it gets style
       `WorkshopMenu.PublishedIcon` with tooltip `PublishedWorkshopMod` if the item is
       one of the user's own published items, otherwise `WorkshopMenu.DownloadedIcon`
       with tooltip `DownloadedWorkshopMod`, and the default arrow cursor. Without
       Steam the query returns an empty set immediately, so every Workshop mod shows the
       **downloaded** icon (still disabled). If an update is available (Steam only,
       §10) the button instead gets style `WorkshopMenu.InfoButtonUpdate`, tooltip
       `ViewModDetailsUpdateAvailable`, and becomes selectable; the update style wins
       over the published/downloaded style. Click (Steam): open the item detail page.
     - DLC package: no action button (the name then takes the remaining width).

Derived sizes at 1920×1080: list 467×507 px; list content 457 px wide (432 when the
scroll bar shows), 497 high; entry 457×39; inner row 434×35; drag handle 17×17 at x 0;
name 364 px wide from x 26; action button 35×35 from x 399.

Clicking the action button also selects the entry (it is inside the entry, but a press
on it does not start a drag; §5.3, §5.5).

### 4.6 Core dropdown entries

The core dropdown's opened list shows one entry per core package (order §5.1): the same
entry as §4.5 **without** the drag handle and without a context menu: `ListBoxElement`
frame, relative height 0.24 of the dropdown list content (≈ 26 px; about 4 entries are
visible, more scroll), name in accent colour with markers (§5.2), action button for
local and Workshop core packages (none for Vanilla). Selecting an entry closes the list,
sets the button text to the package name and its text colour as in §4.3. Nothing is
applied until Apply.

### 4.7 Filter row

Children left to right (stretch on, relative spacing 0.01 of the row width):

1. **Auto-order tick box**: relative (0.2, 1.0), style `GUITickBox` (height fixed by
   the style, 30 px, top-aligned in the 41 px row), label text key
   `workshop.autoorder`, tooltip `workshop.autoorder.tip`, ticked = current
   `autoordermodlist` setting. Behaviour §5.9.
2. **Load preset button**: square (scale basis "both height"), style `OpenButton`,
   tooltip `LoadModListPresetHeader`. Opens §8.3.
3. **Save preset button**: square, style `SaveButton`, tooltip
   `SaveModListPresetHeader`. Opens §8.2.
4. Padding frame, relative width 0.05.
5. **Search box** holder: relative width 0.5 (§4.7.1).
6. **Filter button**: square, style `SetupVisibilityButton`, no click handler (so a
   click toggles its selected state), no tooltip. Opens the filter popup (§4.7.2).
7. Padding frame, relative width 0.25.

#### 4.7.1 Search box (shared by both variants)

- A holder frame (no style) of the given size containing a text box that fills it
  (default style `GUITextBox`, height fixed by the style: 30 px at 1080p, at the top of
  the holder), created **with a clear button**: a button with style `GUICancelButton`,
  60 % of the text box height, square, anchored `CenterRight`, 5 px from the right
  edge; clicking it empties the text and flashes the text-box frame white. The text box
  style also has a pen icon (style child `TextBoxIcon`, 60 % height, square, anchored
  `CenterRight` at 5 px + 1.2 × clear-button width from the right). The text area's
  maximum width excludes both icons.
- A **placeholder**: a text block over the holder, anchored `TopLeft`, sized every frame
  to the text box frame's size, text = text key `Search` followed by text key
  `ellipsis` (no space), colour DarkGray (169,169,169) × 0.6 (alpha included), alignment
  `CenterLeft`, not focusable. Hidden when the text box gains focus; shown again when it
  loses focus with empty or whitespace-only text. (Setting the text from code, e.g. the
  clear button, does not change the placeholder by itself; derived.)
- Every text change re-applies the visibility rules (§5.6).

#### 4.7.2 Filter popup

- A frame with style `InnerFrame`, child of the Installed page, visible exactly while
  the filter button is in the selected state. Every frame it is re-sized and
  re-positioned:
  - width = widest filter label text (measured in the tick boxes' font) + 4 × tick-box
    height; height = sum of the tick-box heights + half a tick-box height;
  - placed so that its horizontal centre is the filter button's centre and its bottom
    edge is the button's top edge (it opens upwards, above the filter row).
- A primary click that lands neither on the filter button nor on the popup deselects
  the button (closes the popup).
- Inside: a vertical layout group (0.95, 0.95), centred. One tick box per filter, each
  with style `GUITickBox` (30 px high), an empty own label; a separate text block of the
  tick box's size anchored `CenterRight` of the tick box and shifted right by two box
  widths, text key `ModFilter.<name>`, not focusable; and an icon (square on the text
  block's height, anchored to the text block's left edge and extending to its left, i.e.
  between the box and the text), not focusable, with the given style or none.
- Filters, in order (Steam only rows marked):

| Filter | Icon style | Initially | Steam only |
|---|---|---|---|
| `ShowLocal` | `WorkshopMenu.EditButton` | ticked | yes |
| `ShowWorkshop` | `WorkshopMenu.DownloadedIcon` | ticked | yes |
| `ShowPublished` | `WorkshopMenu.PublishedIcon` | ticked | yes |
| `ShowOnlySubs` | none | unticked | no |
| `ShowOnlyItemAssemblies` | none | unticked | no |

  Without Steam the popup therefore has two rows (75 px high). Ticking or unticking
  any box re-applies the visibility rules (§5.6). Filter states are not saved.

### 4.8 Derived geometry at 1920×1080 (no Steam)

Coordinates relative to the Installed page (985×683 px, §3.2).

| Element | Position / size (px) | Notes |
|---|---|---|
| Top row | y 0, 985×89 | |
| Left / gap / right columns | x 0 / 467 / 516, widths 467 / 49 / 467 | 2 px unused at the right |
| `enabledcore` label | y 0, ≈ 467×32 | |
| Core dropdown | y ≈ 30, 467×30 | list 467×120 below it |
| Right-column button row | y ≈ 22, 467×44 | |
| Refresh button | x ≈ 409…453 of the right column, 44×44 | |
| Lists row | y 93, 985×546 | |
| List headers | y 93, 467×32 | info icon 32×32 at the right end of the enabled header |
| Enabled / disabled list | y 125, 467×507 each | at x 0 and x 516 |
| Swap button | 46×46, x 468…514, y 343…389 | centred in the gap |
| Filter row | y 643, 985×41 | last pixel row overflows by 1 |
| Auto-order tick box | x 0, 163×30 | top-aligned |
| Load / save buttons | x 171 and 220, 41×41 | |
| Search box | x 318, 407 wide (text box 30 high) | |
| Filter button | x 733, 41×41 | |
| Trailing padding | x 782…985 | |

UNVERIFIED until the screenshot test of §15 runs.

## 5. Installed mods tab: behaviour

### 5.1 Populating the lists

The lists are (re)built ("populate") when: the Installed sub-tab is selected (including
when the menu is built), the refresh button is clicked, the detail page is left, after
Apply (§7.2), after a local-mod file operation (§9), after a Workshop unsubscribe or a
subscription sync that removed packages (Steam), and when the Extra Content tab rebuilds
itself (Steam only). Each populate does, in order:

1. Clears the "viewing item details" flag; disables the update-all button and clears
   its tooltip (Steam).
2. **Rescans the package folders** (`content-packages.md` §3.1): packages whose
   `filelist.xml` no longer exists are dropped, new subfolders are loaded; already known
   packages are **not** reloaded even if their files changed. Then any enabled package
   that disappeared is removed from the **applied** enabled set right away (a vanished
   core is replaced by the first core package, i.e. Vanilla). This change is not saved
   to `config_player.xml` by itself. The main menu background is re-picked.
3. Rebuilds the **core dropdown**: one entry per core package in the order Vanilla,
   local core packages, Workshop core packages (order inside a source is unspecified:
   hash-set iteration). The selected entry is the **applied** core package, so a pending
   core choice is lost on every populate (quirk).
4. Determines the **enabled entries**: if populating after Apply, or if both lists are
   empty (first build), the applied enabled regular list in its order; otherwise the
   packages currently in the enabled list, in their current UI order, minus those that
   are no longer installed (pending enabled changes survive a refresh).
5. Determines the **disabled entries**: every installed regular package not among the
   enabled entries, in the order local, Workshop, DLC (order inside each source
   unspecified, hash-set iteration; Abyssal: §12.5).
6. Clears both lists (selection and drag state are lost) and adds the entries
   (§4.5), computing each entry's markers (§5.2) now.
7. Starts the background "published items" query that styles the Workshop info buttons
   (§4.5), and the per-package update checks (Steam, §10).
8. Re-applies the visibility rules (§5.6).

### 5.2 Markers: colours and tooltips

Computed once per entry when it is built (both lists and the core dropdown), from the
package's state as of the **last enabling attempt** and from the **applied** enabled list
(not the pending UI arrangement; moving entries does not update markers until the next
populate). The tooltip starts empty; parts are added in this order:

1. **Order warnings** (yellow): for every dependency of the package that was found
   present when the package was last enabled, resolve it against the applied enabled
   regular list (first match, `content-packages.md` §1.4). If it has `order="Above"` and
   the resolved package's enabled position is above this package's, or `order="Below"`
   and it is below, the name turns `Yellow` and a line is added: text key
   `workshop.orderabove.tip` resp. `workshop.orderbelow.tip` with `[PackageName]` = the
   other package's name. (Positions are positions in the applied list; a package that
   is not enabled has position 0, i.e. "above" everything.)
2. **Fatal load errors** (red): the tooltip is **replaced** (earlier order lines are
   dropped) by `ContentPackageHasFatalErrors` with `[packagename]`, then one line per
   error message for the first 5 errors, then, if there are more,
   `workshopitemdownloadprompttruncated` with `[number]` = the remaining count. Name
   `Red`.
3. **Enable error** (red): the package failed while loading content at some earlier
   enabling (`content-packages.md` §6.3): a line `ContentPackageEnableError` with
   `[packagename]`. Name `Red`.
4. **Missing dependencies** (red): the package was last checked against a list that
   lacked some non-optional dependency (it was refused, `content-packages.md` §6.2): a
   line `workshop.dependencynotfound` with `[name]` = package name and `[required]` =
   the missing dependencies' display names joined with `, `, then a line
   `workshop.dependencyinfo.moreinfo`. Name `Red`.

Lines are separated by a newline. The last applicable colour wins (red over yellow).
Dependency display name: the DLC's catalogue name (or app id) for `steamappids`, else the
first of `names`, else the Workshop URL of the first `ids` entry (or the raw id).

Consequences: a package never enabled shows no dependency marker even if its
dependencies are missing; a package refused for missing dependencies keeps its red
marker (in the disabled list) until it is enabled successfully.

### 5.3 Selection

Applies to each regular list separately (selection mode "shift/ctrl for multiple",
`gui-layout.md` §10.7):

- **Plain press** on an entry (not on its action button) starts a drag (§5.5); if the
  entry is not already selected, the selection becomes exactly that entry. On release
  without moving, nothing else happens, so a plain click on an entry that is part of a
  multi-selection keeps the whole selection.
- **Ctrl + click** (on release; no drag starts): toggles the entry in the selection.
- **Shift + click**: selects the range from the first selected entry (or the clicked
  one) to the clicked entry, skipping invisible (filtered-out) entries; the range order
  follows the click direction.
- Clicking the action button selects only that entry (release, no drag).
- Whenever a selection is made in one list, the other list is deselected, the swap
  button becomes visible with the arrow towards the other list (§4.4), and the swap
  action is set to "move the selected entries of this list to the other list".
- A primary click anywhere that is neither on one of the two lists (including their
  scroll bars and entries) nor while a context menu is open deselects both lists. The
  swap button stays visible with its last arrow (it then moves nothing).
- Entries hidden by search or filters stay selected if they were selected before being
  hidden, and are moved with the selection.

### 5.4 Moving entries between lists (enable / disable)

All of these only change the pending UI lists; nothing is applied until Apply.

- **Swap button** click: plays `Increase` when moving into the enabled list or
  `Decrease` when moving into the disabled list, then moves the selected entries to the
  **end** of the other list, in **selection order** (the order they were added to the
  selection; for a shift range, the range direction), and selects them there (the arrow
  flips). In the same frame the "click outside the lists" rule of §5.3 then deselects
  both lists, so the moved entries end up unselected (derived from the update order;
  UNVERIFIED on screen).
- **Double click** (primary, released within 0.4 s and close to the first click, with
  neither Ctrl nor Shift held) anywhere over one of the lists: moves the current
  selection exactly like the swap button, without a sound. This includes a double click
  on empty list space or on the scroll bar. A double click outside the lists only
  deselects (§5.3).
- **Dragging** an entry over the other list (§5.5).
- **Context menu** "Enable"/"Disable" entry (§6).
- Other tabs: the Extra Content tab's DLC enable/disable buttons and the dependency info
  box's enable button (§9.5) move one package: enabling appends it to the end of the
  enabled list, disabling to the end of the disabled list.

### 5.5 Dragging and reordering

- A drag starts on the primary **press** over an entry (the press must be on the entry
  frame itself, not on its action button) unless Ctrl or Shift is held. The drag-start
  sound `Select` plays (at most once per 0.2 s).
- While dragging, the entry follows the mouse, keeping the offset between the mouse and
  the entry's top-left corner at the press. It is drawn on top of the whole page (after
  the lists), not at its slot; the slot where it would land is outlined instead with a
  2 px rectangle in white × 0.5.
- **Within a list**: the landing index changes as the mouse crosses neighbouring slots
  (each step is one entry height up or down; clamped to the list). With a
  multi-selection, all selected entries move together as one contiguous block around
  the dragged entry, keeping their relative order, and the block is kept inside the
  list. Releasing places the entry/block there. No drop sound.
- **Into the other list**: as soon as the mouse is inside the other list's rectangle,
  all selected entries (sorted by their position in the source list) are appended to
  the end of the other list, the source list is deselected, the moved entries are
  selected in the target (arrow flips), the target's scroll is scaled by
  old count / new count to keep the view steady, and the drag continues in the target
  list (so the entry can still be positioned there before release). Moving back over
  the source list during the same drag moves them back the same way. On release in a
  list other than the one the drag started in, that list's drop sound plays
  (`Increase` for the enabled list, `Decrease` for the disabled list).
- Releasing outside both lists drops the entry at the slot shown in the list that
  currently owns it.
- Reordering with search/filters active: index steps count hidden entries too
  (UNVERIFIED how the outline and landing index behave when hidden entries lie between
  visible ones; test with a filter active).
- The disabled list's order has no meaning (it is rebuilt on every populate).

### 5.6 Search and filters

An entry in either list is **visible** when its package name matches the search text
**and** it passes the filters; non-package children (none in practice) are always
visible.

- **Name match**: the package's primary name (not alt names) contains the search text,
  compared ordinal case-insensitively (no culture rules, no trimming; empty text matches
  everything).
- **Filters** (editable variant only):
  - Without Steam: every package passes the source part.
  - With Steam: a package passes if (`ShowLocal` ticked and it is a local mod) or
    (`ShowPublished` ticked, it is a Workshop mod and its icon is the published icon) or
    (`ShowWorkshop` ticked, it is a Workshop mod and its icon is not the published icon;
    the update icon counts as Workshop). DLC packages never pass, so with Steam they are
    hidden from both lists (they are managed in the Extra Content tab; the code lets
    DLC packages through only when Steam is off). Derived; UNVERIFIED on screen.
  - Then, independent of Steam, with "submarine files" = files of the types
    `Submarine`, `Outpost`, `OutpostModule`, `Wreck`, `BeaconStation`,
    `NonPlayerSubmarine`/`EnemySubmarine` (`content-packages.md` §2.1), and counting all
    files including those in file groups:
    - both `ShowOnlySubs` and `ShowOnlyItemAssemblies` ticked: hidden unless every file
      is a submarine file or an `ItemAssembly`;
    - only `ShowOnlySubs`: hidden if any file is not a submarine file;
    - only `ShowOnlyItemAssemblies`: hidden if any file is not an `ItemAssembly`.
    (A package with no files passes all of these.)
- The core dropdown entries are never filtered.
- Visibility is re-applied on search text change, filter change and populate; moving
  entries keeps their visibility.

### 5.7 Core package selection

Choosing a core package in the dropdown only changes the pending state (§7.1). The
dropdown is rebuilt and reset to the applied core on every populate (§5.1 step 3).

### 5.8 Sounds

| Event | Sound |
|---|---|
| Drag starts (plain press on an entry) | `Select` (≤ once per 0.2 s) |
| Ctrl/Shift click selection | `Select` (list select sound) |
| Drop into the other list | `Increase` (enabled list) / `Decrease` (disabled list) |
| Drop within the same list | none |
| Swap button | `Increase` / `Decrease` by target list; the button's own click sound is off |
| Double-click move | none |
| Other buttons, tick boxes, dropdown | their standard sounds (`gui-layout.md` §12) |
| Context menu option chosen | `Select` |

### 5.9 Auto-order tick box

Toggling it immediately stores the new `autoordermodlist` value in the **current**
settings and saves `config_player.xml` (with the applied enabled list, not the pending
one), then replaces the settings menu's pending copy with the current settings
(`settings-menu.md` §11.1: pending edits on other tabs are silently dropped while their
controls keep showing them). It does not reorder anything; sorting happens on Apply
(§7.2) and at startup (`content-packages.md` §1.4.1).

## 6. Context menu on a mod entry

Opened by a **secondary-button click** (release) while the mouse is on the entry frame
itself (not on its action button) and no drag is in progress, in either regular list
(not in the core dropdown). If the entry is not selected, it is selected first (with
the usual Ctrl/Shift rules of §5.3). "The mod" = the right-clicked package;
"selection" = all selected packages of that list.

Options, in this order (labels are text keys):

| # | Label | Shown when | Action | Steam |
|---|---|---|---|---|
| 1 | `DisableWorkshopMod` / `DisableSelectedWorkshopMods` (enabled list), `EnableWorkshopMod` / `EnableSelectedWorkshopMods` (disabled list); the "Selected" form when more than one is selected | always | the swap action of §5.4, without sound | no |
| 2 | `ViewWorkshopModDetails` | the mod is a Workshop mod and exactly one is selected | open the item detail page (fetches the item from Steam; without Steam nothing happens) | yes (shown anyway) |
| 3 | `CopyWorkshopToLocal` | the mod is a Workshop mod and exactly one is selected | §9.4 | no |
| 4 | `WorkshopItemUnsubscribe` (one) / `UnsubscribeFromAllSelected` (several) | the mod is a Workshop mod, every selected package is a Workshop mod whose icon is the downloaded or the update icon (not the published icon), and Steam is available | after the "files in use" check (§10), unsubscribe each item, uninstall it and populate | yes |
| 5 | `RenamePackage` | the mod is a local mod and exactly one is selected | §9.1 | no |
| 6 | `MergeSelectedMods` | the mod is local, every selected package is local, and more than one is selected | §9.3 | no |
| 7 | `Delete` | the mod is local and every selected package is local | §9.2 | no |
| 8 | `workshop.viewdependencyinfo` | the mod declares at least one `Dependency` | §9.5 | no |

Rows 2–4 are only considered for Workshop mods, rows 5–7 only for local mods; a DLC
package gets rows 1 and 8 only. All options are enabled.

Appearance (`gui-layout.md` has no context-menu section yet; this is the generic
component): a frame with style `GUIToolTip` at the mouse position; a header = the mod's
name in `SubHeadingFont`, shortened with `...` to at most trunc(300 × GUI scale) px,
padding 8 px; options in `SmallFont`, each row as wide as the widest option or header
and max(text height × 1.2, 18 × GUI scale) high, list padding 4 px (top 0 under a
header). If the menu would leave the screen at the bottom it is moved up by its height;
at the right, left by its width. It closes when an option is chosen, or as soon as the
mouse is more than 20 px outside its rectangle. While it is open, clicks outside the
lists do not deselect them (§5.3).

## 7. Pending changes, Apply, Close

### 7.1 Unsaved mod-list changes

The editable variant has **unsaved mod-list changes** when the core dropdown's selected
package differs from the applied core, or the sequence of packages in the enabled list
(UI order, including entries hidden by search/filters) differs from the applied enabled
regular list. The disabled list's order and the filters do not count. Moving an entry
away and back to the same position clears the change.

This feeds the settings menu's "has pending changes" (`settings-menu.md` §11.1): the
Close button reads `Cancel` and Apply is enabled (Apply additionally requires, while the
Mods tab is selected, that the Installed sub-tab is shown and no item detail page is
open; the detail flag is only cleared by the next populate).

### 7.2 Apply

The settings menu's Apply (`settings-menu.md` §11.2) applies the mod list only if the
mod menu's current sub-tab is **Installed** (with Steam, pending enabled-list changes
are therefore ignored while another sub-tab is shown and the Apply button was pressed
from another settings tab). Sequence:

1. (Settings menu) Mod settings and the pending settings copy are applied; if the mod
   list has unsaved changes the Mod Settings tab is cleared first.
2. **Collect**: the packages to enable = enabled-list packages in UI order plus the
   selected core. **New packages** = those not in the applied set (the selected core
   counts if it differs from the applied core). **Warning packages** = new packages
   that need the code-mod warning (§7.3.2).
3. **Plugin-unload check**: if any new package has a code-mod plugin that is still being
   unloaded from an earlier disable, show the plugin-unload box (§7.3.1) and continue
   only via its Continue button; otherwise continue immediately.
4. **Warnings**: if there are warning packages, show the code-mod warning (§7.3.2).
   Accept → mark their assemblies approved, run step 5, then save `config_player.xml`.
   Cancel → only save `config_player.xml`; nothing is applied and the UI keeps the
   pending lists. Without warning packages, run step 5 directly.
5. **Apply the list** (the "real" apply):
   1. remember whether there were unsaved mod-list changes;
   2. switch the core (`content-packages.md`: unload the old core, load the new; a
      custom core with fatal errors, or one whose loading fails, is replaced by Vanilla
      and the config is saved at that moment);
   3. if `autoordermodlist` is on, sort the regular list (`content-packages.md`
      §1.4.1);
   4. set the enabled regular list: nothing happens if it equals the applied list;
      packages with fatal load errors or missing non-optional dependencies are refused
      (dependency state is recomputed against this list); removed packages and packages
      whose dependency state changed are unloaded; new ones are loaded bottom to top; a
      package whose loading fails is dropped (`content-packages.md` §6);
   5. populate from the applied state (§5.1 with "after Apply"), so refused packages
      appear in the disabled list with red markers and the sorted order is visible;
   6. log console warnings for every refused package (and run mission-prefab checks);
   7. set the core dropdown text colour (`Red` if the core has any error);
   8. refresh the main menu's DLC notification;
   9. if there were unsaved mod-list changes, rebuild the Mod Settings tab and show its
      "new settings" badge if enabled packages register mod settings
      (`settings-menu.md` §2.3, §9).
6. (Settings menu) `config_player.xml` is saved — right after step 2–5 when no box was
   shown; when a box was shown, this save happens **before** the user answers, so the
   file holds the old list until the box's own save (step 4). If only the plugin-unload
   box was shown and there are no warning packages, step 5 runs on Continue **without
   any save afterwards** (the new list reaches the file only at the next config save;
   quirk).
7. (Settings menu) The menu frame flashes green immediately when Apply is clicked,
   regardless of the boxes.

Abyssal: content (un)loading itself is the content-loading pipeline's job; this menu
only produces the new core + ordered regular list and triggers it.

### 7.3 Prompts

Both prompts are message boxes with no default buttons (`gui-layout.md` §10.10) built
from code. Their exact pixel layout is lower priority for Abyssal (§12.4); the content
is:

#### 7.3.1 Plugin-unload box

Header `warning`; relative size (0.3, 0.55) of the screen, min 400×500 px. Inside, a
vertical group (1.0, 0.75), centred top, relative spacing 0.01, stretch: a centred,
wrapped `SubHeadingFont` text `PluginUnload.Header`; a non-selectable list (1.0, 0.4)
with one `ListBoxElement` row (1.0, 0.15) per affected package showing its name; a
wrapped text `PluginUnload.Body`. Below, a button column (1.0, 0.25) anchored
`BottomCenter`: `PluginUnload.Restart` (0.8 wide, label auto-scaled; restarts the game)
and `PluginUnload.Continue` (continues the apply). No cancel.

#### 7.3.2 Code-mod warning box

A package **needs the warning** when it contains a `PluginInfo` file whose assemblies
are not signature-verified and at least one of its platform-matching assemblies is not
in the approval list (`Data/approvedassemblies.xml` in the game folder: root
`ApprovedAssemblies`, children `ApprovedAssembly` with `filePath` = full path and
`hash` = MD5 string). Assembly status: `Approved` (path listed with the same hash),
`Modified` (path listed, other hash), `Moved` (hash listed under another path), `New`.

Box: header `warning`, relative (0.33, 0.55), min 500×500 px. Vertical group (1.0,
0.75), centred top, relative spacing 0.01, stretch:

1. `codemodwarning.header`, `SubHeadingFont`, wrapped, centred, colour `Red`.
2. Package list (1.0, 0.4); per package a `ListBoxElement` row (1.0, 0.25) with a
   horizontal group (0.95 wide, centred, spacing 0.01, stretch): a disabled square
   button with style `CodeModModifiedWarningIcon` and a red tooltip
   `codemodwarning.codechanges` (only if some assembly is `New` or `Modified`); the
   package name (0.5); a subscriber-count text (0.25, colour `Blue`, filled from Steam
   with a `GUIStarIconBright` icon and tooltip `WorkshopSubscriberCount.ToolTip`); a
   small button `steamworkshopbutton` (style `GUIButtonSmall`, disabled until the Steam
   item is fetched, then opens its page; with Steam the warning icon's tooltip adds
   `codemodwarning.workshopchangelog` and clicking it opens the changelog); a square
   `SlideDownArrow` image. Clicking a row (not on a button) toggles an expanded list
   right under it with one row per platform-matching assembly: animated diagonal
   stripes with the status word repeated (literal English `New` red, `Modified`
   MediumSlateBlue, `Moved` orange; none for approved), a target label
   (`codemodwarning.assemblyshared` yellow / `…client` orange / `…server` blue, style
   `GUIButtonSmallFreeScale`, tooltip key + `tooltip`), the file name (tooltip: full
   path and `assemblynotification.<status>`), a button `codemodwarning.openfolder`
   (tooltip `codemodwarning.openfoldertooltip`, opens the folder) and a button
   `codemodwarning.decompile` (tooltip `codemodwarning.decompiletooltip`, opens a box
   with `codemodwarning.decompile.body` and buttons
   `codemodwarning.decompile.ingametool`, `codemodwarning.decompile.owntool`,
   `cancel`). The row arrow flips while expanded.
3. `codemodwarning.body`, wrapped.
4. Four lines `codemodwarning.risks.0` … `codemodwarning.risks.3`
   (`codemodwarning.risks.0` is missing from the English and Russian texts, so the first
   line is empty, `texts.md` §3.1).
5. `codemodwarning.footer`, wrapped.

Button column (1.0, 0.25), anchored `BottomCenter`: `codemodwarning.accept` (0.8 wide,
label auto-scaled) and `cancel`. A red icon with style `CommandShortcutNode`, 0.15 of the
inner frame's height, square, centred on the inner frame's top-right corner, blinks
(visible for 0.75 s of every 1 s).

The same box is used at startup for enabled packages that need it (cancel → they stay
disabled for the session) and when joining a server (cancel → disconnect); those paths
belong to `content-packages.md` and the multiplayer specs.

### 7.4 Close, Cancel and revert

There is no revert button. Closing the settings menu (any way, `settings-menu.md`
§11.3) discards the pending mod list silently; the next opening rebuilds the lists from
the applied state. The refresh button keeps the pending enabled list (§5.1) but resets
the core choice.

## 8. Mod list presets

### 8.1 Location and format

- Folder: `ModLists` relative to the working directory (= the game folder). Created on
  first save. One file per preset.
- File name: preset name + `.xml`, after removing every character of the set
  `" < > | : * ? \ /`, `;`, NUL and the control characters 1–31 (from the whole string,
  extension included). No other change (no trimming, no case change).
- Content (written with the generic XML save: XML declaration, UTF-8; indentation and
  BOM UNVERIFIED, check a saved file):
  - root element `mods` with attribute `name` = preset name (as typed);
  - then one child for the core package followed by one child per enabled regular
    package in enabled-list order:
    - the Vanilla core: element `Vanilla`, no attributes;
    - a Workshop package (core or regular): element `Workshop` with `name` = package
      name and `id` = its Steam Workshop id as a plain decimal number;
    - anything else (local packages, a local core, DLC packages): element `Local` with
      `name` = package name.
- Reading: a file that is not well-formed XML or has no root is skipped (with a console
  error). `name` on the root (default empty) is the displayed name. Each child element
  is classified by its name, case-insensitively, as `Vanilla`, `Local` or `Workshop`;
  **any other name counts as `Local`**.
  - `Vanilla`: the core is Vanilla (also the default when no core element matches).
  - `Workshop`: attribute `id` parsed as an unsigned 64-bit number (missing, 0 or
    unparsable → entry skipped; unparsable also logs a console error); matched against
    installed Workshop packages by Workshop id. `name` is ignored.
  - `Local`: attribute `name` (empty → skipped); matched against local packages, then
    DLC packages, by name or alt name, case-insensitively; first match.
  - A match that is a core package becomes the core (the last one wins); a regular
    package is appended to the preset's regular list. Packages that are not installed
    are silently ignored. Duplicates are kept (harmless on load).

### 8.2 Save dialog

Message box, header `SaveModListPresetHeader`, no body text, relative size (0.4, 0.2)
of the screen, buttons `Save` and `Cancel`. Content: a text box (1.0, 0.3) of the box
content, empty, default style (30 px high).

- `Save`: if the text is empty → the text box flashes red, the box stays. Otherwise a
  preset is built from the current **pending** state (the core dropdown's selected
  package and the enabled list's packages in UI order, hidden entries included) and
  written (§8.1), silently **overwriting** a file with the same name; the box closes.
  Whitespace-only names are accepted.
- `Cancel`: closes.

### 8.3 Load dialog

Message box, header `LoadModListPresetHeader`, no body text, relative size (0.4, 0.6),
buttons `Load` and `Cancel`. Content: a list box (1.0, 0.7), single selection. One
entry per readable preset file found directly in `ModLists` (any extension; order as
returned by the file system, not sorted):

- entry frame (1.0, 0.09) of the list content, style `ListBoxElement`, tooltip:
  the preset name in `Orange`, then lines "  " + `CorePackage` with a colon added by the
  language's punctuation rules, "   - " + core name, and, if any, "  " + `RegularPackages`
  with a colon and one "   - " + name line per regular package (rich text);
- a text block filling the frame with the preset name (not focusable);
- a **Delete** button: relative (0.2, 1.0), anchored `CenterRight`, style
  `GUIButtonSmall` (20 px high), text key `Delete`. Click deletes the file immediately
  (no confirmation) and removes the entry.

`Load`: if an entry is selected, all entries of both lists are redistributed: those whose
package is in the preset's regular list go to the enabled list in the preset's order,
all others to the disabled list in their previous order (enabled entries first, then
disabled); the core dropdown selects the preset's core; the Extra Content tab is
rebuilt (Steam). Nothing is applied (pending change). Markers and visibility are not
recomputed. The box closes (also when nothing is selected). `Cancel` closes.

## 9. Local-mod file operations and dependency info

All of these act immediately (not pending) and write into `LocalMods` inside the game
folder. Abyssal: §12.3.

### 9.1 Rename

Message box: header `RenamePackage`, body = the current name, buttons `Confirm` and
`Cancel`, min height trunc(195 × GUI scale); a text box filling the content, prefilled
with the name; Enter trims surrounding whitespace in place.

`Confirm`: unchanged text → close. Otherwise rename fails (console error, text box
flashes, box stays) if the new name is blank, if a local package already has that name
(or alt name, case-insensitive), or if `LocalMods/<name with invalid file-name
characters removed>` already exists. On success the package's `filelist.xml` root
`name` attribute is rewritten (the file is re-serialised with indentation, so its
formatting may change), the folder is moved to the new folder name, the lists are
populated (the old package disappears; if it was enabled it is removed from the
applied set, §5.1 step 2) and the box closes.

### 9.2 Delete

Message box: header `DeleteMods`, text `DeleteModsConfirm` with `[amount]` = number of
selected packages, text alignment `TopCenter`, buttons `Confirm` and `Cancel`.
`Confirm`: deletes each selected local package's folder recursively (failures are
silent), populating after each; closes.

### 9.3 Merge

Message box: header `MergeModsHeader`, relative (0.5, 0.8), buttons `ConfirmModMerge`
and `Cancel`. Content top to bottom: `MergeModsDesc` text (1.0, 0.1); a non-selectable
list (1.0, 0.5) with the selected names (rows (1.0, 0.11)); `MergeModsFooter` text
(1.0, 0.1); a text box (1.0, 0.1) prefilled with the name of the only selected package
that has more than one content file (empty if none or several).

`ConfirmModMerge`: empty name → focus + red flash, stays. Target folder =
`LocalMods/<name>` (name used as typed, not sanitised). If a local package outside the
selection already lives in that folder (case-insensitive path compare) → red flash,
stays. Otherwise: create the folder; for each selected package in selection order copy
all its files (recursively, except `filelist.xml`) to the same relative paths
(overwriting earlier copies); build a new package file whose name is the typed name with
invalid file-name characters removed and which lists every copied file that was a
content file of its source package, with the same content type (a later file at the
same path replaces the earlier entry); save it as the target's `filelist.xml`; delete
every source package's folder; populate with "after Apply" semantics (the pending
enabled list is reset to the applied one). If the target is the folder of one of the
merged packages, that folder is deleted at the end too (data loss; derived, UNVERIFIED).

### 9.4 Copy Workshop mod to local

Copies the Workshop package's folder to `LocalMods/<package name with invalid
file-name characters removed>`, unless a local package with that name (or alt name)
or that folder already exists (console error, nothing else). Then populates; the copy
appears as a new local package in the disabled list. Needs no Steam.

### 9.5 Dependency info box

Message box: header `workshop.dependencyinfo.header`, text
`workshop.dependencyinfo.text` with `[name]`, relative width 0.35, min
trunc(650 × GUI scale) × trunc(650 × GUI scale), default single button closes it. A
non-selectable list (1.0, 0.75) with one `ListBoxElement` row (1.0, 0.1) per declared
dependency, required ones first (then optional, otherwise declaration order). Each row
is a horizontal group, child anchor `CenterLeft`:

- name (0.5 wide, overflow-clipped): the package the dependency resolves to among all
  installed packages and the enabled ones, else the dependency's display name (§5.2);
- `workshop.required` (colour `Orange`) or `workshop.optional` (colour `Blue`), 0.15;
- order, 0.15: `workshop.orderabove` / `workshop.orderbelow` with tooltip
  `workshop.orderabove.tip` / `workshop.orderbelow.tip` (`[PackageName]` = the name
  shown), empty for no order;
- button (0.2 × 0.9), text `workshopitemenabled`, enabled only if the resolved package
  is currently in the disabled list; click: disables the button, flashes the row green,
  moves the package to the end of the enabled list (pending) and flashes its entry
  green. Unresolved dependency: text `unknown`, disabled; with Steam and a Workshop id
  the title is fetched and, if not subscribed, the button becomes `downloadbutton`
  (subscribes).

## 10. Steam-dependent parts

### 10.1 Summary (with Steam)

- **Sub-tabs** Popular mods (trending Workshop items of the last 7 days, one page, with
  thumbnails, subscribe/unsubscribe buttons with download progress rings, item detail
  pages) and Publish (the user's published items and unpublished local mods sorted by
  last edit time; a form with preview image, title, BBCode description, version, change
  note, tags, visibility, publish/update/delete; refuses during free weekends
  `FreeWeekendCantPublish` and for family-shared copies `FamilySharedCantPublish`).
- **Find mods** button (§3.1).
- **Subscription sync**: every frame the number of subscribed items is compared with the
  last value; on change, subscribed but not installed items are downloaded and
  installed, unsubscribed installed ones deleted, and the lists populated.
- **Update checks**: per installed Workshop mod, the item's latest update time is
  compared with the install time stored in its `filelist.xml`; out of date → update icon
  on the entry and the update-all button enabled (§4.5, §4.3). The update-all button
  (and the main menu's mod-update button) runs the bulk updater: message boxes
  `DeterminingRequiredModUpdates`, then `WorkshopItemDownloading` with a per-item
  progress list and `Cancel`.
- **Files-in-use check** before unsubscribing/updating: packages whose code-mod plugin
  is enabled or still unloading cannot be changed; a box (header `error`, relative
  (0.25, 0.45), min 400×500) lists them with `PackageActivePopup.Header` /
  `PackageActivePopup.Body`, and the action stops.
- **Item detail page** for a Workshop mod (info button, context menu
  `ViewWorkshopModDetails`): title, author, update/reinstall/subscribe buttons,
  preview image, score and stats, tags, description, `WorkshopShowItemInSteam`.
- **Workshop descriptions as tooltips** for entries without markers (§4.5).
- **Unsubscribe** context menu option (§6).

### 10.2 What the original shows and does without Steam

This is the exact behaviour Abyssal must reproduce.

| Part | Without Steam |
|---|---|
| Sub-tab bar | Not visible; zero size (keeps 4 px of layout spacing). Only the Installed page exists. |
| Find mods button | Not created. |
| Popular / Publish sub-tabs | Not created. |
| Update-all button | Not created (the top-right row has only the refresh button). |
| Filter popup | Only `ShowOnlySubs` and `ShowOnlyItemAssemblies` rows; all packages (local, Workshop, DLC) pass the source part. |
| Workshop mods (installed in the user data folder) | Listed normally (name in MediumPurple). Info button disabled, shows the downloaded icon with tooltip `DownloadedWorkshopMod`; never the published or update icon. |
| Entry tooltips | Only marker text (§5.2); no Workshop descriptions. |
| Detail page | Never opens. |
| Context menu | `ViewWorkshopModDetails` still offered for a single Workshop mod but does nothing; `CopyWorkshopToLocal` works; unsubscribe options not offered. Local and DLC options unchanged. |
| Subscription sync, update checks | Do nothing. |
| Dependency info box | Unresolved Workshop dependencies stay `unknown` (no title fetch, no download button). |
| Code-mod warning box | Subscriber count stays empty; `steamworkshopbutton` stays disabled. |
| DLC packages | Listed and can be enabled/disabled like other regular packages (the Extra Content tab instead shows `dlcnodlcs` / `dlcnodlcsdescription`). Abyssal never lists them here; its Extra Content tab works without Steam too (`settings-menu.md` §10). Ownership rules: `content-packages.md`, never bypassed. |
| Everything else | Unchanged: lists, core dropdown, drag and drop, search, auto order, presets, local-mod operations, Apply. |

## 11. Persistence (what the original writes)

| What | Where | When |
|---|---|---|
| Applied core + enabled regular list | `config_player.xml` in the game folder, `<contentpackages>` (`content-packages.md` §3.3; `settings.md` §8): a comment with the core name, `corepackage path=…`, `regularpackages` with a name comment + `package path=…` per enabled package, top to bottom | Every config save writes the **applied** list: after Apply (§7.2 step 4/6, including after a cancelled warning), on toggling auto order (§5.9), when a broken custom core falls back to Vanilla, and on any other settings save. The pending UI list is never written. Rescans that drop vanished packages change the applied list without saving. |
| `autoordermodlist` | `config_player.xml` root attribute | On toggling, and on every config save. |
| Presets | `ModLists/<name>.xml` in the game folder | Save / Delete in the preset dialogs. |
| Approved assemblies | `Data/approvedassemblies.xml` in the game folder | Accept in the code-mod warning box. |
| Local mod files | `LocalMods/…` in the game folder | Rename, delete, merge, copy to local. |
| Workshop installs | `<user data>/WorkshopMods/Installed/<id>` | Steam only (subscribe, unsubscribe, update). |

The disabled list, filter states, search text and selected sub-tab are not saved.

## 12. Notes for Abyssal

Items marked **proposal** needed the user's decision. **Decided with the user
2026-12-20:**

- Enabled list: a `[content_packages]` section in `config.toml` (`core`, ordered
  `regular`, `auto_order`; each entry keeps the original's `path` string and the
  package `name`). While the section is absent, Abyssal follows the original's
  `<install>/config_player.xml` (read-only, as before); the first Apply or auto-order
  toggle in Abyssal stores its own list, and from then on only that is used.
- Presets: Abyssal's own `<data folder>/ModLists/` (`~/.local/share/abyssal/ModLists`
  on Linux) in the original's format (§8.1); the load dialog also lists the original's
  `<install>/ModLists/` presets, read-only (no Delete button). Saving always writes to
  Abyssal's folder.
- Local-mod file operations (rename, delete, merge, copy to local): shown **disabled**,
  with an Abyssal tooltip saying Abyssal does not modify the game folder. The edit
  (open folder) button works.
- Packages with code (a `PluginInfo` file entry, or a `Lua` or `CSharp` subfolder in
  the package folder, compared ignoring case: the LuaCs mod convention, UNVERIFIED
  until checked against LuaCs mods): can be
  enabled; only their XML content is loaded, the code is not run, and their entry
  tooltip gets an Abyssal line saying code mods are not supported yet (yellow, unless
  a red marker applies). The plugin-unload and code-mod warning prompts (§7.3) are
  not shown until code mods are supported.
- Order inside each source: §12.5 proposal adopted.


### 12.1 Steam

Without a Steam library Abyssal shows the no-Steam variant (§10.2); with one it has the bar and the
popular mods of §16.

### 12.2 Where the enabled list and presets live (proposal)

Abyssal never writes into the game install, so it cannot use `config_player.xml`,
`ModLists/` or `Data/approvedassemblies.xml` there. Proposal:

1. **Enabled list**: stored in Abyssal's own settings (`docs/adr/0004-settings.md`),
   e.g. a `[content_packages]` section in `config.toml` (platform config folder) with
   `core` and an ordered `regular` array. Each entry stores the same `path` string the
   original writes (relative for Vanilla/local/DLC, absolute for Workshop) **and** the
   package name, so the original's lookup rules (path first, then name,
   `content-packages.md` §3.3) apply unchanged and entries survive a moved install.
   Alternative: a separate `content_packages.xml` in Abyssal's data folder using the
   original's `<contentpackages>` element verbatim (easy to diff with and copy into the
   original by hand).
2. **One-time import**: when Abyssal has no stored list yet, read
   `<install>/config_player.xml` `<contentpackages>` (read-only) and store the result.
   Open question: import only once, or offer a "re-import from the original" action in
   the launcher?
3. **Presets**: `<Abyssal data folder>/ModLists/*.xml` in exactly the original's
   preset format (§8.1), so files can be copied between the two games. Open question:
   should the load dialog also list the original's `<install>/ModLists/` presets
   read-only (no Delete button), or import them once?
4. **Approved assemblies** (only relevant once C# plugins are supported,
   `AGENTS.md` §5.4): `<Abyssal data folder>/approvedassemblies.xml` in the original's
   format, optionally seeded once from `<install>/Data/approvedassemblies.xml`.
5. When to save: same moments as the original (§11), but always save the applied list
   after a successful apply (do not reproduce the missing save of §7.2 step 6).

### 12.3 Local-mod file operations (proposal)

`LocalMods` is inside the install, so rename, delete, merge and copy-to-local would
write into it. Proposal: show these context-menu options **disabled** with an Abyssal
tooltip (new i18n key in every language, `AGENTS.md` §6) explaining that Abyssal does
not modify the game folder; keep "open folder" (edit button), which only opens a file
manager. Open question for the user: allow these operations as an explicit, opt-in
exception?

### 12.4 Code-mod prompts

The plugin-unload and code-mod warning boxes depend on loading .NET plugins, which
Abyssal does not do yet. Until the compat layer exists, packages with `PluginInfo`
files: open question (refuse with a message, or enable only their XML content). The
prompts are specified here (§7.3) so they can be built when plugin support arrives;
"Decompile → built-in decompiler" has no Abyssal equivalent (proposal: offer only "I
have my own decompiler").

### 12.5 Determinism

The original lists packages inside each source in hash-set order (varies between runs
and machines). Abyssal needs a stable order. Proposal: inside each source, sort by
package name (case-insensitive, then ordinal), then by path. Screenshot parity tests
must use at most one package per source, or accept order differences.

### 12.6 Other

- Reproduce the quirks of §13 only where they are visible and harmless; fix data-loss
  and persistence bugs (merge into own folder, missing save) instead, and note the
  deviation in the ledger.
- The read-only variant's error marker is effectively dead code in the original
  (§2.1); Abyssal may reproduce it literally.
- `gui-layout.md` §10.3 says the text-block default alignment "from code" is
  `TopLeft`; the constructor default is actually `Left` only (vertically centred by the
  §10.3 positioning rule). All labels in this spec rely on the vertically centred
  behaviour; `gui-layout.md` should be corrected (UNVERIFIED whether any other caller
  depended on `TopLeft`).

### 12.7 Ambiguities resolved in the implementation

- §5.2 positions: an enabled package's position is 1 + its index in the applied list;
  a package that is not enabled has position 0 (so "above everything" holds).
- §5.2 "dependencies found present at the last enabling" come from the enabling
  record; without a record there are no order lines.
- Dependency display name for Workshop ids:
  `https://steamcommunity.com/sharedfiles/filedetails/?id=<id>` (UNVERIFIED format);
  for app ids the first id as text; empty when the dependency lists nothing.
- Apply's dependency check (§7.2 step 5.4) runs against the whole new regular list,
  the package itself included, the core not (UNVERIFIED either way).
- A package with fatal errors also gets its dependency state, so its markers show
  both kinds of lines.
- Search and stable sorting fold case per character to the simple upper case when
  that is one character (approximates .NET ordinal-ignore-case; `ß` ≠ `SS`).
- Preset files are written with a BOM, an XML declaration, 2-space indentation,
  ` />` and `\n` line endings (like game-written `filelist.xml`); the load dialog
  lists files sorted by file name; a Workshop-folder package without a Workshop id is
  written as `Local name=`.

### 12.8 Implementation status (2026-12-20)

Implemented (`crates/abyssal-ui/src/screens/mods_menu.rs`, data in
`crates/abyssal-content/src/{apply,markers,mod_list,presets}.rs`, client glue in
`crates/abyssal/src/play/mods.rs`): the editable no-Steam variant (§3, §4, §5),
markers, context menu with the §12 decisions, Apply (stored in `config.toml`, content
reloaded, screens rebuilt on the Mods tab), auto-order toggle (stored at once; the
settings menu's pending copy is **not** reset: the mod list lives outside the copy),
presets (save, load, delete; the original's presets read-only), dependency info box.

Deviations and gaps:

- Core dropdown entries are text items in the accent/marker colour with the marker
  tooltip; no action buttons inside the dropdown (§4.6). The closed button's text is
  not turned red (§4.3).
- The filter popup uses each tick box's own label instead of a separate text block
  and icon column (§4.7.2).
- The refresh button is placed directly (anchored right, 14 px × scale inset) instead
  of through the padding frames (§4.3, same derived position).
- The dragged entry is drawn on top of everything (Abyssal's overlay pass), not by a
  late component of the page (§5.5); same visible result.
- The swap button plays no click sound of its own only because UI sounds are not
  played yet.
- Not yet: the read-only in-game variant (§2, comes with the pause menu), the
  plugin-unload and code-mod warning prompts (§7.3, come with code mods), Workshop
  description tooltips and all Steam parts (§10), drag cursor sprites.

## 13. Quirks of the original

1. Any populate (refresh button, file operations, back from details) resets the core
   dropdown to the applied core while keeping the pending enabled list.
2. The swap button deselects both lists right after moving (§5.4; UNVERIFIED).
3. Swap and double click append in selection order (an upward shift range ends up
   reversed); dragging keeps list order.
4. Markers reflect the applied list and the last enabling attempt, not the pending
   arrangement; a fatal-error tooltip drops the order-warning lines.
5. A plain click inside a multi-selection keeps the multi-selection.
6. A double click on empty list space or the scroll bar moves the selection.
7. Search matches only the primary name.
8. Auto-order toggle saves the config and resets the settings menu's pending copy.
9. The enabled list is not saved after the plugin-unload → Continue path without
   warning packages; a cancelled code-mod warning still saves the config.
10. Rename/delete/merge of an enabled local mod silently removes it from the applied
    set without saving the config.
11. Merge into one of the merged mods' own folder deletes the result; the merge folder
    name is not sanitised while the package name is.
12. Presets: no overwrite confirmation, delete without confirmation, unsorted list,
    unknown element names read as `Local`, missing mods dropped silently, file names
    can collide after character removal (a name made only of removed characters gives
    `.xml`).
13. `ViewWorkshopModDetails` is offered without Steam and does nothing.
14. In game, Apply is disabled on the Mods tab even with pending changes on other tabs.
15. The read-only variant uses the default text colour and only marks packages with
    fatal errors, which are never enabled.
16. `codemodwarning.risks.0` is missing from the texts (empty first risk line); the
    assembly status words in the warning stripes are hard-coded English.
17. Package order inside a source is nondeterministic.

## 14. Data used

### 14.1 Style names (`Content/UI/style.xml`; all checked present)

Frame and lists: `GUITabButton`, `GUIButtonSmall`, `GUIListBox`, `ListBoxElement`,
`GUIDropDown` (children `GUITextBlock`, `GUIListBox`), `GUITextBox` (child
`TextBoxIcon`), `GUICancelButton`, `GUITextBoxNoIcon`, `GUITickBox`, `InnerFrame`,
`GUITextBlock`, `GUIToolTip`, `GUIScrollBar` (list scroll bars).
Installed tab: `GUIReloadButton`, `GUIUpdateButton` (Steam), `GUIButtonInfo`,
`GUIButtonToggleLeft`, `GUIButtonToggleRight`, `GUIDragIndicator`,
`WorkshopMenu.EditButton`, `WorkshopMenu.DownloadedIcon`, `WorkshopMenu.PublishedIcon`,
`WorkshopMenu.InfoButtonUpdate`, `OpenButton`, `SaveButton`, `SetupVisibilityButton`.
Prompts: `CodeModModifiedWarningIcon`, `GUIStarIconBright`, `SlideDownArrow`,
`GUIButtonSmallFreeScale`, `CommandShortcutNode`; message boxes use their own styles
(`gui-layout.md` §10.10). Steam pages additionally use `GUIPlusButton`,
`GUIMinusButton`, `GUIFrameListBox`, `GUIButtonRound`, `GUIStarIconDark`,
`GUITextBoxNoBorder`.
Fonts: `SubHeadingFont`, `Font`, `SmallFont`, `LargeFont` (Steam detail page).
Colours: `TextColorNormal`, `TextColorBright`, `TextColorDim`, `Yellow`, `Red`,
`Orange`, `Blue`, `Green`; XNA MediumPurple, MediumSlateBlue, DarkGray, White
(`ui-style.md` §5).

### 14.2 Text keys (checked present in English and Russian unless noted)

- Read-only variant: `enabledcore`, `enabledregular`, `CannotChangeMods`, `Search`,
  `ellipsis`.
- Editable frame and Installed tab: `workshopmenutab.InstalledMods`,
  `workshopmenutab.PopularMods`, `workshopmenutab.Publish`, `FindModsButton`,
  `enabledcore`, `enabledregular`, `disabledregular`, `ModLoadOrderExplanation`,
  `RefreshModLists`, `ModUpdatesAvailable`, `workshop.autoorder`,
  `workshop.autoorder.tip`, `LoadModListPresetHeader`, `SaveModListPresetHeader`,
  `Search`, `ellipsis`, `ModFilter.ShowLocal`, `ModFilter.ShowWorkshop`,
  `ModFilter.ShowPublished`, `ModFilter.ShowOnlySubs`, `ModFilter.ShowOnlyItemAssemblies`,
  `OpenLocalModInExplorer`, `PublishedWorkshopMod`, `DownloadedWorkshopMod`,
  `ViewModDetailsUpdateAvailable`.
- Markers: `workshop.orderabove.tip`, `workshop.orderbelow.tip`,
  `ContentPackageHasFatalErrors`, `workshopitemdownloadprompttruncated`,
  `ContentPackageEnableError`, `workshop.dependencynotfound`,
  `workshop.dependencyinfo.moreinfo`.
- Context menu: `EnableWorkshopMod`, `EnableSelectedWorkshopMods`,
  `DisableWorkshopMod`, `DisableSelectedWorkshopMods`, `ViewWorkshopModDetails`,
  `CopyWorkshopToLocal`, `WorkshopItemUnsubscribe`, `UnsubscribeFromAllSelected`,
  `RenamePackage`, `MergeSelectedMods`, `Delete`, `workshop.viewdependencyinfo`.
- File operations: `Confirm`, `Cancel`, `DeleteMods`, `DeleteModsConfirm`,
  `MergeModsHeader`, `ConfirmModMerge`, `MergeModsDesc`, `MergeModsFooter`.
- Dependency box: `workshop.dependencyinfo.header`, `workshop.dependencyinfo.text`,
  `workshop.required`, `workshop.optional`, `workshop.orderabove`,
  `workshop.orderbelow`, `workshopitemenabled`, `unknown`, `downloadbutton`.
- Presets: `Save`, `Load`, `Cancel`, `Delete`, `CorePackage`, `RegularPackages`.
- Prompts: `warning`, `error`, `cancel`, `PluginUnload.Header`, `PluginUnload.Body`,
  `PluginUnload.Restart`, `PluginUnload.Continue`, `codemodwarning.header`,
  `codemodwarning.codechanges`, `codemodwarning.workshopchangelog`,
  `steamworkshopbutton`, `WorkshopSubscriberCount.ToolTip`, `codemodwarning.body`,
  `codemodwarning.risks.0` (**missing**), `codemodwarning.risks.1`,
  `codemodwarning.risks.2`, `codemodwarning.risks.3`, `codemodwarning.footer`,
  `codemodwarning.accept`, `codemodwarning.assemblyshared`,
  `codemodwarning.assemblyclient`, `codemodwarning.assemblyserver` (each also with
  `tooltip` appended), `assemblynotification.new`, `assemblynotification.modified`,
  `assemblynotification.moved`, `assemblynotification.approved`,
  `codemodwarning.openfolder`, `codemodwarning.openfoldertooltip`,
  `codemodwarning.decompile`, `codemodwarning.decompiletooltip`,
  `codemodwarning.decompile.body`, `codemodwarning.decompile.ingametool`,
  `codemodwarning.decompile.owntool`, `PackageActivePopup.Header`,
  `PackageActivePopup.Body`.
- Steam only (not needed for the no-Steam variant): `DeterminingRequiredModUpdates`,
  `PreparingWorkshopDownloads`, `WorkshopItemDownloading`, `FreeWeekendCantPublish`,
  `FamilySharedCantPublish`, `UnpublishedModsHeader`, `PublishedModsHeader`,
  `LastLocalEditTime`, `LatestPublishTime`, `WorkshopShowItemInSteam`, `WorkshopItem*`
  keys of the detail and publish pages, `workshop.contenttag.<tag>`, `PublishPopup*`.

Text keys are looked up case-insensitively (`texts.md` §3); casing follows usage. Only
the keys in the first eight groups were checked one by one; the Steam-only group was
not.

## 15. Test plan

Fixtures (hand-written, no original files): a minimal `style.xml` with the §14.1 styles
(simple coloured sprites, the same `Size` heights); English and Russian text fixtures
with only the §14.2 keys (own placeholder strings, `codemodwarning.risks.0` absent); a
fake install with `Content/ContentPackages/Vanilla.xml` (tiny core), `LocalMods/` with
four regular packages (one with a fatal load error such as a missing `file`, one with a
non-optional dependency on a missing package, two with `order="Above"`/`"Below"`
dependencies on each other), one local core package, one `DLC/` package with
`accentcolor`, and a fake user data folder with one `WorkshopMods/Installed/<id>`
package (with an install time); preset files: one valid, one with an unknown element
name, one with a `Workshop` entry without `id`, one non-XML file.

Unit / logic tests (no install, no Steam):

1. Variant choice: main menu → editable, other screens → read-only; Apply disabled on
   the read-only Mods tab.
2. No-Steam frame: no sub-tab bar, no find-mods/update buttons, two filter rows; layout
   geometry at 1920×1080 matches §3.2 and §4.8 (±2 px).
3. Populate: core order (Vanilla, local, Workshop), disabled order (local, Workshop, DLC;
   Abyssal's stable sort within sources), pending enabled list kept by refresh, core
   choice reset by refresh, vanished package removed from the applied set.
4. Entry content per source: accent colours, edit button for local, disabled downloaded
   icon for Workshop, no button for DLC; markers and tooltip text/order for each
   fixture package, including the "fatal errors replace order lines" rule and the
   5-error truncation.
5. Selection state machine: plain press, ctrl, shift (both directions), click on the
   action button, click outside, context menu open.
6. Moves: swap (selection order, sounds, deselect afterwards), double click (lists vs
   outside, modifiers), drag within a list (single and block), drag across lists and
   back, drop sounds.
7. Search (substring, case-insensitive, primary name only) and the two file-type
   filters, including a package with no files.
8. Unsaved-change detection: move away and back, hidden entries, core change.
9. Apply: auto order on/off, refused packages land in the disabled list, the produced
   core + regular list handed to the loader, saves to Abyssal's store (§12.2), and no
   write anywhere inside the fake install (assert the install tree is unchanged).
10. Presets: save (name sanitising, overwrite, whitespace name), load (order, unknown
    element as `Local`, missing packages ignored, core selection), delete; round trip
    of a file written by the original's format rules.
11. Context menu: option sets for local, Workshop (no Steam) and DLC packages, single and
    multiple selection; local file operations disabled per §12.3 (if adopted).

Screenshot parity (manual capture from the original without Steam running,
`ABYSSAL_GAME_DIR`, `#[ignore]`; 1920×1080, Borderless, HUD/text scale 100 %, English
and Russian):

- Main menu → Mods: fresh install (only Vanilla); with the fixture mods (one per source
  to avoid order differences); an entry hovered; a selection in each list (swap button
  arrow); a drag in progress (outline + floating entry); the core dropdown opened; the
  filter popup opened; a context menu on a local mod; a marker tooltip.
- Preset save and load dialogs; delete-mods and rename boxes; dependency info box.
- Pause menu → Settings → Mods in a single-player round (read-only variant), with and
  without search text.
- Compare per pixel with a small tolerance for font anti-aliasing; record differences in
  the ledger.

Parity checks still to do (UNVERIFIED items): swap-button deselect (§5.4), drag with
filters active (§5.5), DLC filtering with Steam (§5.6), preset file formatting (§8.1),
merge into own folder (§9.3), read-only hover sprite (§2.1).

## 16. The Workshop in Abyssal (2026-12-26)

Abyssal's own design; what the original does is in §10.1.

- **When it is there**: the install has a Steam library for this system (`net-steam.md` §11) and "use Steam" is on. Otherwise the tab
  is that of §10.2. Steam starts when the tab "Popular mods" is opened, not before, because friends see from then on that the player
  plays.
- **Bar** (§3.1): "Installed mods", "Popular mods", and under it "Find more mods...", which opens the Workshop in the browser: Abyssal
  has no Steam overlay.
- **Popular mods**: a search field, a list of 50 items a page with picture, subscribers and state, two buttons to turn the page. Without
  words the items are those that have been popular in the last seven days; with words those that suit them best.
- **An item**: title, picture, subscribers, size, tags, state, the words of its maker without Steam's marks, and the buttons Subscribe or
  Unsubscribe, Update (when there is a newer version) and Show in Steam (the browser).
- **Subscribing** is the player's own click and nothing else. Steam downloads into its own folder, where Abyssal reads the mods anyhow
  (`content-packages.md` §1.4). Twice a second Steam is asked how the items of the page are; when one is complete or gone the list of
  installed mods is read again. Nothing is enabled by itself.
- **Pictures** are fetched over HTTPS from the address Steam gives, one at a time, 12 MB at most, made as small as 320 px and kept in
  `<cache>/abyssal/workshop/<item>-<time of its last change>.png`.
- **Texts** are the game's; two are Abyssal's: `workshop-needs-steam`, `workshop-nothing-found`.
- **Library**: `ISteamUGC` version 020, `flat/workshop.rs`. The struct of an item is read byte by byte in both packings.

Not there: the Publish tab (publishing is left to the original), update-all and the update button of the main menu, tooltips with
descriptions in the installed list, dependencies that Steam knows, scores.

Seen with the real Steam on 2026-12-26 (`xtask steam-check <folder> --start --workshop`): the popular items and a search, with titles,
texts, tags, sizes, subscribers and addresses of pictures. **UNVERIFIED**: subscribing, the progress of a download and an update; they have
only been tried with the stand-in, for a subscription changes the player's account.

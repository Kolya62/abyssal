# Single-player save list (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes where the original
client looks for single-player saves, the `.save` container format as far as needed to
list and identify saves, the metadata the list derives from a save, backup files, and
the main menu's **Load Game** panel contents (list, filter, sorting, save-info frame,
load/delete/backup actions and their prompts). Loading the campaign itself is out of
scope (§3.12 ends at the call that starts it). Written in our own words; no code
copied. "Derived" = follows from reading the code and the data, not yet seen in the
running game. "Observed" = checked against a real save on this machine (§2.11).

The panel frame (size, position, padding frame) is already specified in
**`main-menu.md` §5.3 and §5.9** and is not repeated here. Related: `gui-layout.md`
(rect transforms §2, layout groups §3, tooltips §7, text block §10.3, button §10.4,
list box §10.7, dropdown §10.8, text box §10.9, message box §10.10), `ui-style.md`
(`Size` children §1.4, UI scale §3, truncation §4.4, named colours §5.1),
`texts.md` §3 (lookup and fallback), `xml-reading.md` §2 and §4 (attribute names and
values), `content-packages.md` §1.1 and §3 (package names, `altnames`,
`requiresfreshsave`, `accentcolor`, synced content, the save folder), `settings.md` §5
(`savepath`).

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

## Sources

- `S/Utils/SaveUtil.cs` (save folders, file enumeration, archive format, root
  extraction, save-info derivation, compatibility test, deletion, backups)
- `S/GameSession/GameModes/CampaignMode.cs` (the save-info record)
- `S/GameSession/GameSession.cs` (root attributes written on save; content-package
  compatibility check and its messages)
- `S/GameSession/GameModes/MultiPlayerCampaign.cs` (character-data file name, only for
  deletion)
- `S/Utils/SerializableDateTime.cs` (save-time parsing, comparison, display string)
- `S/Serialization/XMLExtensions.cs` (attribute getters used on the root)
- `S/Utils/SafeIO.cs` (enumeration options: hidden/system files skipped)
- `S/ContentManagement/ContentPackage/ContentPackage.cs` (name matching, accent colour
  for the enabled set, `requiresfreshsave`)
- `S/Map/Map/Location.cs`, `S/Map/Map/LocationType.cs` (location display name)
- `S/Map/Levels/LevelData.cs` (level type enum)
- `S/Text/TextManager.cs` (`GetAll` used for name formats), `S/Text/RichString.cs`
  (colourised warnings)
- `C/Screens/CampaignSetupUI/SinglePlayerCampaignSetupUI.cs` (`CreateLoadMenu`,
  selection, save-info frame, backup menu entry)
- `C/Screens/CampaignSetupUI/CampaignSetupUI.cs` (list rows, sorting, filter header,
  delete prompt, backup popup, missing fresh-save package prompt)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (panel container, rebuild on opening,
  the load handler)
- `C/Screens/EventEditor/EventEditorScreen.cs` (confirmation box used by delete)
- `C/GUI/GUI.cs` (filter box), `C/GUI/GUIListBox.cs`, `C/GUI/GUIDropDown.cs`,
  `C/GUI/GUITextBox.cs`, `C/GUI/GUIMessageBox.cs`, `C/GUI/RectTransform.cs` (sorting
  children), `C/Utils/ToolBox.cs` (string truncation, opening a folder)
- `C/GameMain.cs` (temp folder cleanup on exit)
- Install: `Content/Texts/<Language>/*.xml`, `Content/UI/style.xml`,
  `Content/ContentPackages/Vanilla.xml`, `DLC/Home & Harbor/filelist.xml`
- Real data: one single-player save and its backup in the Linux save folder (§2.11)

## 1. Where saves live

### 1.1 Folders

The single-player list merges `.save` files from these folders, scanned in this order:

1. **Default folder** = the platform "local application data" folder +
   `Daedalic Entertainment GmbH/Barotrauma` (`content-packages.md` §3.1):
   - Windows: `%LOCALAPPDATA%\Daedalic Entertainment GmbH\Barotrauma`
   - Linux: `$XDG_DATA_HOME/Daedalic Entertainment GmbH/Barotrauma`, normally
     `~/.local/share/Daedalic Entertainment GmbH/Barotrauma` (observed)
   - macOS: `~/Library/Application Support/Daedalic Entertainment GmbH/Barotrauma`
     (UNVERIFIED on a real Mac)
   If the folder does not exist it is created (failure: console error, scan goes on).
2. **Configured folder**: the `savepath` config attribute (`settings.md` §5) when not
   empty; otherwise the default folder again. If the configured folder does not exist
   a warning is logged and it is created; if creation fails, a console error is logged
   and the default folder is used instead. Note: merely opening the panel can create
   the configured folder.
3. **Legacy folder** `Data/Saves`, relative to the working directory (the game
   folder). Read only if it exists.
4. macOS only: the old Mac location
   `~/Library/Application Support/Daedalic Entertainment GmbH/Barotrauma`, which under
   the current runtime is the same as the default folder.

The combined path list is de-duplicated by **exact string equality** of the paths as
returned by the enumeration (so the default folder listed twice yields each save once,
but the same folder spelled differently, e.g. with a trailing separator, yields
duplicates; derived).

Multiplayer saves use the `Multiplayer` sub-folder of each of these folders
(`<default>/Multiplayer`, `<savepath>/Multiplayer`, `Data/Saves/Multiplayer`) and are
not part of this panel.

The folder the "Show in folder" button opens, and the folder new saves and the temp
folder go to, is the configured folder (point 2), not the merged set.

### 1.2 Which files count as saves

- Only files directly inside each folder (no recursion) whose name matches `*.save`.
  So the `Multiplayer`, `temp` and `WorkshopMods` sub-folders are never scanned.
- Matching follows the platform: case-insensitive on Windows and macOS,
  **case-sensitive on Linux** (`a.SAVE` is not listed on Linux; derived from the
  runtime's default matching).
- Files with the hidden or system attribute are skipped; on Linux and macOS every name
  starting with `.` counts as hidden, so dot-files are skipped. Unreadable directory
  entries are skipped silently.
- Order of the merged list: folder order above, and within one folder the order the
  operating system returns (not sorted). The list is sorted later (§3.4), so this
  only matters for ties.
- A file is a single-player save for the panel only if its session root does **not**
  have `ismultiplayer` true (§3.1 step 5). A multiplayer save copied into the
  single-player folder is silently left out; a single-player save in the
  `Multiplayer` folder is never seen here.

### 1.3 Other files in the save folder (not saves)

- Backups: `.<save name>.save.bk<N>` next to the save (§2.10). Hidden on Windows (the
  attribute is set when created); hidden by their leading dot elsewhere.
- `temp/`: the extraction and staging folder used when loading and saving. Cleared when
  the game exits normally; it can survive a crash (observed: it held a session file and
  a submarine file).
- `Multiplayer/` (multiplayer saves and their `<name>_CharacterData.xml` files),
  `WorkshopMods/` (installed Workshop items).

## 2. The `.save` file

### 2.1 Compression

- The whole file is one **gzip** stream (RFC 1952, deflate). Observed header: magic
  `1F 8B`, method 8, no flags, modification time 0, extra flags 0, OS byte 3. (The OS
  byte written on Windows is UNVERIFIED; readers must ignore it.)
- The reader inflates the complete stream into memory before parsing. A decompressed
  size above **512 MiB** (536 870 912 bytes) is refused as "corrupted or malicious"
  (an invalid-data error).

### 2.2 Archive layout (after decompression)

A plain sequence of entries, no header, no count, no directory, no padding:

| Field | Size | Meaning |
|---|---|---|
| name length | 4 bytes, signed 32-bit little-endian | number of UTF-16 code units in the name; must be 0…255 |
| name | 2 × name length bytes | UTF-16 little-endian, no terminator, no BOM |
| content length | 4 bytes, signed 32-bit little-endian | must be ≥ 0 and ≤ the bytes remaining after this field |
| content | content length bytes | the file's bytes, unchanged |

- Parsing stops when no byte is left before the next entry.
- Names are paths relative to the save's staging folder, with `/` as separator; when
  reading, every `\` is turned into `/`. Vanilla saves contain flat names only.
- The writer stores the name length in the first byte and three zero bytes (it refuses
  names longer than 255 code units), which is the same as a 32-bit little-endian int.
- Errors (all "the file may be corrupted"): a name length outside 0…255; a content
  length negative or larger than what remains; the stream ending inside a length field
  (an end-of-stream I/O error). When extracting to disk (loading, §3.12) two more
  checks apply: a name containing `:` is refused, and a name that would land outside
  the target folder (`..` tricks, absolute paths) is refused.
- Duplicate names are not rejected. Full extraction writes them in order, so the last
  one wins; the fast root extraction (§2.5) uses the first `gamesession.xml` that
  yields a root (derived).

### 2.3 Entries of a single-player save

- `gamesession.xml`: the session document (§2.4). Name compared **exactly**
  (case-sensitive) by the fast path.
- `<submarine name>.sub` for the current submarine and every owned submarine. Each is
  itself a gzip-compressed submarine file (observed), stored as opaque bytes.
- Entry order is whatever the staging folder enumeration returned when saving;
  observed: the submarine first, then `gamesession.xml`. Readers must not rely on the
  order.

### 2.4 `gamesession.xml` root

UTF-8 with a BOM and an XML declaration (observed), root element `Gamesession`. The
list reads only root attributes. Attribute names are matched ignoring case
(`xml-reading.md` §2) except `version` in the compatibility test (§2.9). Written by the
original in this order (observed):

| Attribute | Value written | Used by |
|---|---|---|
| `savetime` | Unix time in seconds (UTC) at save | row time, info frame, sort, backup age (§2.8) |
| `currentlocation` | text key of the current location's name (e.g. a `LocationName.…` key); empty if none | info frame, backup row |
| `currentlocationnameformatindex` | int, −1 if none | same |
| `locationtype` | location type identifier; empty if none | same |
| `nextleveltype` | `LocationConnection` or `Outpost` | info frame, backup row (`savestate.<type>`) |
| `accentcolor` | colour as `{R:r G:g B:b A:a}`; written only when the enabled set has a DLC, Workshop or local package (§2.7) | row name colour |
| `ismultiplayer` | `true`/`false` | row filter (§1.2) |
| `version` | game version that wrote the save | compatibility (§2.9) |
| `submarine` | current submarine name | row and info frame |
| `mapseed` | campaign map seed | info frame |
| `selectedcontentpackagenames` | names of the enabled packages that have multiplayer-synced content, in load order, joined with `\|`; a `\|` inside a name is written as `\` + `\|` | package check (§2.9) |
| `respawnmode` | `None` in single player | stored in the record, not shown |

Legacy attribute also read: `selectedcontentpackages` (old saves): package file paths
joined with `|`.

The root's children (`ownedsubmarines`, `permadeaths`, `SinglePlayerCampaign`, …) are
not read by the list.

### 2.5 Fast root extraction

Used for every listing, every row, every selection and every backup: the archive is
inflated and walked entry by entry until an entry named exactly `gamesession.xml`;
the bytes of that entry are then scanned for the root start tag without a full XML
parse:

1. Walk the bytes, remembering the position of a pending `<`.
2. A `<` while another `<` is pending → give up (no root).
3. A `?` directly after a `<` cancels the pending `<` (skips the XML declaration).
4. A `>` with a pending `<`: take the bytes from that `<` up to (not including) the
   `>`, decode them as UTF-8, append `/>` and parse that string as a single element.
   Success → that element (attributes only, no children) is the root. Parse failure →
   a red console message ("failed to parse gamesession root") and no root.
5. A `>` without a pending `<` is ignored. If the entry ends without a result, the walk
   continues with the next entry; with no further `gamesession.xml`, no root.

Consequences (derived):

- The root element's name is not checked.
- A comment or a `<!DOCTYPE …>` before the root makes the save unreadable (the
  synthesised element does not parse); so does a self-closing root (`…//>`), and a
  literal `>` inside a root attribute value (allowed by XML, never written by the
  original's writer, which escapes it).
- Leading bytes that are not `<` (the BOM, whitespace) are harmless.
- The whole file is still inflated (up to the 512 MiB cap); only the parsing is short.

Error handling of the extraction:

- An I/O error while reading is retried: up to 5 attempts in total with 250 ms pauses
  and a red console message each time; after the last attempt, or at once if the file
  no longer exists, the error is passed on to the caller.
- An invalid-data error (not gzip, bad deflate data, size cap) → no root; a console
  error is logged only when the caller asked for logging.
- Any other failure (a bad length in §2.2) is **not** caught here and goes to the
  caller. Note: an end-of-stream error counts as an I/O error, so a truncated archive
  is retried for about a second and then passed on. In the original none of the
  callers in this panel catch it, so a save truncated before its `gamesession.xml`
  entry, or with a bad length field before it, aborts the panel build with an
  unhandled error (derived, UNVERIFIED: truncate a copy of a save inside the archive
  and open Load Game in the original). Abyssal deviation: see §5.

### 2.6 When saves are read

Each listed save is inflated **twice** when the panel is built (once while collecting
the save records with logging off, once per row with logging on), again on every
selection, and every backup file of a save once when the backup popup opens.

### 2.7 The save record

Built for every enumerated file (§1.2) from its root:

- **No root**: path only; no save time, empty submarine name, respawn mode `None`, no
  package names, accent colour white. Such a record never becomes a row (§3.1 step 5).
- **Path**: the full path; the displayed save name is always the file name without its
  last extension (not any attribute).
- **Save time**: `savetime` parsed as in §2.8; absent or unparsable → no time.
- **Submarine name**: `submarine` as written; absent or empty → empty.
- **Respawn mode**: `respawnmode` (enum `None`, `MidRound`, `BetweenRounds`,
  `Permadeath`; default `None`).
- **Package names**, in this order:
  1. from `selectedcontentpackages` split on `|`, empty items skipped: each item's
     file name without extension, except that an item whose file name is `filelist`
     contributes the name of the folder that contains it. Path parsing follows the
     running platform: on Linux `\` is not a separator, so a Windows-style legacy path
     yields the whole string minus its extension (derived);
  2. from `selectedcontentpackagenames` split on every `|` that is **not** directly
     preceded by `\`; empty items skipped; in each item every `\|` becomes `|`. (A name
     ending in `\` therefore merges with the next name; derived.)
- **Accent colour**: `accentcolor` parsed as a colour (`xml-reading.md` §4.5); absent
  → none. What the original writes: walking the enabled packages in load order, the
  first DLC package's own `accentcolor` wins at once; otherwise `MediumPurple`
  (147,112,219) if any Workshop package is enabled; otherwise `TextColorBright` (white)
  if any local mod is enabled; otherwise nothing is written. Vanilla is none of these.
  (The Home & Harbor DLC's `accentcolor` is `#7EF2FF`.)

### 2.8 Save time: parsing, comparison, display

Parsing a `savetime` value:

1. A whole number that is > 0 and below the largest representable date → that many
   seconds after 1970-01-01 00:00:00 **UTC** (time zone UTC). This is what the
   original writes.
2. Otherwise a tagged form: space-separated parts, each an integer followed by a
   suffix `Y`, `M`, `D`, `HR`, `MIN` or `SEC` (suffix = the part's letters, compared
   ignoring case), plus an optional zone part `UTC`, `UTC+h`, `UTC-h`, `UTC+h:mm`
   (the zone is kept as hours and minutes). Unknown parts are ignored. Year, month and
   day must all be > 0, else no time. Out-of-range values (month 13, day 32) make the
   original throw instead of returning no time; nothing in the panel catches it
   (derived; Abyssal treats it as no time, §5). The original's writer does not use this
   form yet (it is the planned future format), but the reader accepts it.
3. Anything else (including `0`, negative numbers, empty) → no time.

- Comparison (sorting, backup order, age) uses the instant in UTC.
- **Display string** (rows and info frame): the instant converted to local time using
  the **current** UTC offset of the machine (not the offset that was in effect at the
  saved date, so across a daylight-saving change the shown hour is off by one;
  derived), formatted with the invariant culture's general pattern
  `MM/dd/yyyy HH:mm:ss` (zero-padded month and day, four-digit year, 24-hour clock).
  It is **never localised**, whatever the UI language.

### 2.9 Compatibility tests

- **Version** ("compatible save"): the root has an attribute named exactly `version`
  (case-sensitive here), with any value. The value is not compared with the running
  version: saves from older and newer versions alike count as compatible. Only saves
  without the attribute (very old saves) are incompatible.
- **Content packages** (row warning only), with the record's package names list *P*
  and the currently enabled packages *E* (all of them, core first, in load order):
  - *P* empty → compatible (treated as an old save).
  - missing = names in *P* that match no package in *E*. Matching: the package's
    `name` or any of its `altnames` equals the name ignoring case
    (`content-packages.md` §1.1).
  - excess = packages in *E* that have multiplayer-synced content and match no name in
    *P* (their `name` is reported).
  - order mismatch, checked only when nothing is missing or excess: for each index *i*
    below the shorter of *P* and the synced packages of *E*, the *i*-th synced enabled
    package must match the *i*-th name of *P*.
  - Message (lines joined with a newline, in this order): one missing → key
    `campaignmode.missingcontentpackage` with `[missingcontentpackage]`; several →
    `campaignmode.missingcontentpackages` with `[missingcontentpackages]` = names joined
    by `, `; one excess → `campaignmode.incompatiblecontentpackage`
    (`[incompatiblecontentpackage]`); several → `campaignmode.incompatiblecontentpackages`
    (`[incompatiblecontentpackages]`); order mismatch →
    `campaignmode.contentpackageordermismatch` with `[loadorder]` = all of *P* joined by
    `, `.
- **Missing fresh-save packages** (prompt before loading, §3.11): the enabled packages
  with `requiresfreshsave="true"` that match no name in *P*, in load order. A save with
  an empty *P* therefore lists every such package. Evaluated at click time against the
  package set at that moment, but always with the **main** save's *P*, also when a
  backup is loaded.

### 2.10 Backups

- Name: `.<save name>.save.bk<N>` in the save's folder, where `<save name>` is the save's
  file name without `.save`, and *N* a non-negative integer. The original's writer
  keeps up to 3 (indices 0–2; choosing the index belongs to the save-writer spec).
  Backup files have exactly the `.save` format.
- **Finding** (for a save path): list the save's folder for names matching
  `.<save name>.save.bk*` (platform case rules as in §1.2; hidden files included,
  system files skipped, unreadable entries skipped). For each match:
  1. Index = the text after `.bk` in the file's last extension, parsed as an unsigned
     32-bit integer (leading/trailing spaces and a leading `+` accepted). Failure → a
     console error and the file is skipped (so a stray `.x.save.bkold` produces a
     console error every time the popup opens).
  2. Root via §2.5 without logging. No root → a warning and the file is skipped.
  3. Record: index; save time (§2.8, no time → 1970-01-01 UTC); `currentlocation`
     (identifier, default empty); `currentlocationnameformatindex` (int, default −1);
     `locationtype` (identifier, default empty); `nextleveltype` (enum
     `LocationConnection` = 1 / `Outpost` = 2, default `LocationConnection`).
- The number of backups listed is not capped.
- Deleting a save deletes its backups (§3.9).

### 2.11 Observed real save (this machine)

Checked by inflating, in the scratchpad, the single-player save in
`~/.local/share/Daedalic Entertainment GmbH/Barotrauma/` and its backup `.…save.bk0`
(nothing copied into the repository):

- Both files: one gzip member, header as in §2.1; inflated about 3.3× (81 KB → 267 KB,
  71 KB → 214 KB).
- Two entries each: name length bytes `08 00 00 00` + UTF-16LE submarine file name,
  then `0F 00 00 00` + `gamesession.xml`; the submarine content starts with the gzip
  magic; the session content starts with a UTF-8 BOM, `<?xml version="1.0"
  encoding="utf-8"?>`, a newline (LF), then the root.
- Root attributes exactly as in the §2.4 table and in that order, without
  `accentcolor` (vanilla-only package list `Vanilla`). `savetime` is a Unix time equal
  to the file's modification time to the second. `version` was `1.13.4.0` (the save was
  written by an older build than the target), which the list treats as compatible.
  `ismultiplayer="false"`, `respawnmode="None"`.
- The backup's `savetime` is earlier and its `nextleveltype` differs, as expected.
- The save's file name is the Russian default save name (key `SaveFile.DefaultName`),
  i.e. Cyrillic file names occur in practice.

## 3. The Load Game panel

### 3.1 Building the panel

The panel content is rebuilt from scratch **every time the Load Game panel is
selected** (`main-menu.md` §5.2) and after a deletion (§3.9). It is not rebuilt on a
resolution change (it only relayouts) or on a language change (texts update lazily,
`main-menu.md` §7–8). Steps:

1. Forget the previous row records; remove every child of the padding frame
   (`main-menu.md` §5.9), including any open save-info frame.
2. Collect save records (§1, §2.7) unless the caller supplied them (deletion does).
3. Create the left column, the filter header, the list and the Show-in-folder button
   (§3.2).
4. For each record in the collected order: extract the root again (§2.5, with
   logging).
5. No root → console error "error reading save file … may be corrupted", no row. Root
   with `ismultiplayer` true → no row, no message. Otherwise create a row (§3.5); the
   record is remembered for a later rebuild.
6. Sort the rows with the default order (§3.4).
7. Create the Load button, disabled (§3.7).

Nothing is selected afterwards; there is no info frame; the filter is empty and the
sort dropdown shows the default.

### 3.2 Element tree

All children of the padding frame (call it *P*; at 1920×1080 it is 1036×631 at
(730, 235), derived from `main-menu.md` §5.3/§5.9). Sizes are relative to the parent
unless stated; styles named by their `style.xml` element; "default" = the component's
default style.

| Element | Parent | Size | Anchor / offsets | Style, font, text |
|---|---|---|---|---|
| left column: vertical layout group | *P* | 0.5 × 1.0 | `TopLeft` | child anchor `TopCenter`, stretch, relative spacing 0.03 |
| filter header: horizontal layout group | left column | 1.0 × 0 | (layout) | stretch; min height = tallest child (§3.3) |
| filter box (text box) | header | 0.6 × 1.0 | (layout) | §3.3 |
| sort dropdown | header | 0.4 × 1.0 | (layout) | §3.3 |
| save list (list box) | left column | 1.0 × 1.0 | (layout) | default (`GUIListBox`); plays the select sound on selection; selection callback §3.6 |
| Show-in-folder button | left column | 0.6 × 0.08 | (layout; centred by the child anchor) | default (`GUIButton`); `showinfolder` |
| Load button | *P* | 0.45 × 0.12 | `BottomRight` | default (`GUIButton`); `LoadButton`; starts disabled |
| save-info frame (on selection) | *P* | 0.45 × 0.6 | `TopRight`, relative offset (0, 0.1) | `InnerFrame`; §3.6 |

- Button heights come from the style `Size` children (`ui-style.md` §1.4), which fix
  the height and override the relative height: `GUIButton` 37 px, `GUIButtonSmall`
  20 px, `GUITextBox` and `GUIDropDown` 30 px at 1920×1080 (other breakpoints in
  `style.xml`).
- Derived at 1920×1080 (recompute with the layout engine; listed to sanity-check):
  left column 518×631 at (730, 235); header 30 px high; list about 532 px high starting
  46 px below the column top; Show-in-folder button 310×37 at the bottom of the column;
  Load button 466×37 at (1300, 829); info frame 466×378 at (1300, 298).
- Child order of *P* (draw order): left column, Load button, then the info frame when
  present.

### 3.3 Filter header

- **Filter box**: a text box (`GUITextBox` style, overflow clip) with a clear button
  (style `GUICancelButton`, 0.6 × 0.6 of the box frame with a height-based square
  basis, anchored `CenterRight`, 5 px from the edge; clicking clears the text and
  flashes the frame white). Enter releases focus. A placeholder text block filling the
  box's text area shows key `serverlog.filter` in `TextColorNormal` × 0.75 (all four
  channels scaled: 171,162,125,191), left aligned; it hides while the box has focus
  and shows again when focus leaves with an empty text, and after any text change it is
  visible only if the box is unfocused and empty.
- **Filtering**: on every text change the text is trimmed; each row is shown when the
  trimmed text is empty or the row's save name (file name without extension) contains
  it, compared ordinal ignoring case (no culture rules; non-ASCII letters use simple
  case mapping). Hidden rows keep their place; the selection and the info frame are
  kept even if the selected row is hidden; keyboard up/down skips hidden rows.
- **Sort dropdown**: a dropdown (`GUIDropDown`) whose list is sized for 4 items, with
  items in this order, each labelled by key `SaveSortingType.<name>`:
  `LastPlayedDescending`, `LastPlayedAscending`, `NameDescending`, `NameAscending`.
  The default `LastPlayedDescending` is selected at creation. Choosing an item
  re-sorts the rows (§3.4); selection, filter and scroll position are kept. (At
  creation the dropdown's own callback runs before the list exists, so in the original
  it re-sorts the previous, already discarded list or nothing; no visible effect.)
- Header height: its min height is set to the tallest of its two children once at
  creation (30 px at 1080p).

### 3.4 Sorting

Sorts the list's rows in place. Two rows compare as follows:

- If either row has no save time, they compare **equal** — for every order, including
  the name orders.
- `LastPlayedDescending`: newer first. `LastPlayedAscending`: older first.
- `NameDescending`: save names ascending, i.e. A before Z (the enum name is misleading;
  the English label says A–Z, so label and behaviour agree). `NameAscending`: Z before
  A.
- Names compare ordinal ignoring case (UTF-16 code units after simple upper-casing):
  digits before letters, Latin before Cyrillic, no natural number ordering (`Save 10`
  before `Save 2`), no culture rules.

The original uses the runtime's unstable sort (insertion sort up to 16 rows, introsort
above). Its result is fully determined only when all compared keys differ and every
row has a time. Abyssal: stable sort over the build order (§5), which gives the same
result in that case.

### 3.5 List rows

One row per remembered record, in build order before sorting:

- **Row**: a frame with style `ListBoxElement`, 1.0 × 0.1 of the list's content area
  with a min height of 45 px (unscaled), user data = the record. About 52 px at
  1920×1080 (derived). Tooltip = the warning lines below joined with newlines, as rich
  text; no warnings → no tooltip.
- **Warnings**, in this order:
  1. the save is incompatible (§2.9, root present) → key
     `campaignmode.incompatiblesave` coloured `Red` (245,105,105);
  2. the package check fails (§2.9) → the package message coloured `Yellow`
     (255,255,0), then key `campaignmode.contentpackagemismatchwarning` uncoloured.
- **Name line**: a horizontal layout group 1.0 × 0.5 of the row, top-left, no stretch,
  containing:
  - only if there is at least one warning: an unstyled spacer `trunc(8 × GUI scale)` px
    wide and as high as the group, then an image with style `CommandShortcutNode`
    tinted `Red`, as high as the group and `trunc(default font line height ×
    textscale)` px wide (both not focusable);
  - a text block 0.66 × 1.0 of the group: the save name; default font; text colour =
    the record's accent colour if any, else `TextColorNormal`; overflow clipped; left
    aligned, vertically centred.
- **Submarine line**: a text block 1.0 × 0.5 anchored `BottomLeft`, `SmallFont`, left
  aligned: the text of key `submarine.name.<submarine name>`, falling back to the raw
  name (empty name → empty line).
- **Time**: a text block filling the whole row, `SmallFont`, aligned `Right`
  (vertically centred in the row, so it sits between the two lines): the display
  string (§2.8), empty if there is no time.
- All text blocks in the row are not focusable. Whether the row's hover/selected state
  changes the text colours of these nested blocks follows `gui-layout.md` §4.3
  (UNVERIFIED for this nesting: compare a hovered row in a screenshot).
- A record with an empty path gets no row (a warning is logged).

### 3.6 Selection and the save-info frame

Rows are selected by click (or keyboard arrows once the list has focus,
`gui-layout.md` §10.7); single selection. Selecting a row, including the already
selected one:

1. Extract the root again (§2.5, with logging). No root → console error "error loading
   save file … may be corrupted", and the selection is **refused**: the previous
   selection, info frame and Load button state stay as they were.
2. Load button enabled ⇔ the save is compatible (§2.9).
3. Remove the existing info frame (the child of *P* tagged as the info frame).
4. Gather values:
   - submarine: as in the row (§3.5);
   - save time: display string, or key `Unknown` if there is no time;
   - map seed: `mapseed`; absent or empty → the literal `unknown` (not localised);
   - location: empty when `locationtype` or `currentlocation` is empty; otherwise the
     location name (below);
   - level type: `nextleveltype` as an enum (`LocationConnection` default; an
     unparsable name is a console error and gives the default; a bare number is
     accepted as-is, giving a key no text exists for).
5. Build the info frame (child of *P*, last):

| Element | Parent | Size | Anchor / offsets | Font, text |
|---|---|---|---|---|
| frame | *P* | 0.45 × 0.6 | `TopRight`, relative offset (0, 0.1) | style `InnerFrame` |
| title | frame | 0.9 × 0.2 | `TopCenter`, relative offset (0, 0.05) | `LargeFont`, centred: the save name, truncated to the block width |
| info group: vertical layout group | frame | 0.8 × 0.5 | `Center`, relative offset (0, 0.1) (moves it down) | no stretch, no spacing |
| location line (only with a location) | info group | 1.0 × text height | (layout) | `SmallFont`: location name, not truncated |
| state line (only with a location) | info group | 1.0 × text height | (layout) | `SmallFont`: key `savestate.<level type>` |
| spacer (only with a location) | info group | 0 × 0.05 | (layout) | unstyled |
| submarine line | info group | 1.0 × text height | (layout) | `SmallFont`: `<Submarine> : <submarine>`, truncated |
| last-saved line | info group | 1.0 × text height | (layout) | `SmallFont`: `<LastSaved> : <time>`, truncated |
| map-seed line | info group | 1.0 × text height | (layout) | `SmallFont`: `<MapSeed> : <seed>`, truncated |
| button row: horizontal layout group | frame | 0.85 × 0.15 | `BottomCenter`, relative offset (0, 0.1) (moves it up) | stretch, relative spacing 0.05 |
| Delete button | button row | 0.5 × 1.0 | (layout) | style `GUIButtonSmall`, key `Delete`; §3.9 |
| Backups button | button row | 0.5 × 1.0 | (layout) | style `GUIButtonSmall`, key `rollbackbutton`, tooltip key `backuptooltip`; §3.10 |

- The three label lines are built as text of the label key, a space, a colon, a space,
  then the value (note the space before the colon), e.g. key `Submarine` + ` : ` +
  value.
- "Truncated" = single-line truncation with `...` to the block's width at creation
  (`ui-style.md` §4.4; returns an empty string for blank text). Text blocks created
  with height 0 take their measured text height.
- Text colours: the default text-block style (`TextColorNormal`); none set explicitly.
- **Location name**: look up the location type by identifier in the loaded location
  types. Unknown type → console error and the raw `currentlocation` identifier is
  shown. Known type: its name formats are all texts with key
  `LocationNameFormat.<type identifier>` in the **current language only** (no English
  fallback; refreshed when the language changes). If there are none or the format
  index is negative → the text of key `currentlocation` (English fallback), else the
  raw identifier. Otherwise the format at index (format index mod number of formats)
  with `[name]` replaced by the text of key `currentlocation` (English fallback; empty
  if missing everywhere). Because several texts share one format key, the formats'
  order is the text registry order (`texts.md` §2), which the index depends on.

### 3.7 Load button

- Enabled only after selecting a compatible save; selecting an incompatible one
  disables it. It is never disabled again by filtering, sorting or a refused selection.
- Click: if no record is selected or its path is blank → nothing (click refused).
  Otherwise run the fresh-save check (§3.11) for the selected record, then load the
  save with no backup index (§3.12).

### 3.8 Show-in-folder button

Opens the configured single-player save folder (§1.1 point 2) with the operating
system's default handler for folders. On failure: a simple message box (header key
`error`, text key `showinfoldererror` with `[folder]` = the folder path and
`[errormessage]` = the system error text; one button with the literal text `OK`,
`gui-layout.md` §10.10).

### 3.9 Delete

- Delete button (info frame) → confirmation box: header key `deletedialoglabel`, body
  key `deletedialogquestion` with `[file]` = save name; buttons key `Ok` then key
  `Cancel`; default message-box size. Cancel closes the box.
- Ok:
  1. delete the save file, then every backup found as in §2.10 (same pattern, without
     parsing). A failure → console error "deleting save file … failed"; if the main
     file could not be deleted its backups are left alone. (For saves in a
     `Multiplayer` folder the character-data file is deleted as well; never the case
     here.)
  2. drop every remembered record with the same path;
  3. rebuild the panel (§3.1) from the remaining remembered records **without
     re-scanning the folders** (their metadata is the old one; each row still
     re-extracts its root);
  4. close the box.
- So a save whose deletion failed still disappears from the list until the panel is
  opened again. Filter text, sort choice, selection and scroll position are reset by
  the rebuild.

### 3.10 Backups popup

Backups button → find the backups (§2.10) and open a message box:

- Empty header and text; buttons key `Load` then key `Cancel`; relative size 0.3 × 0.5
  of the screen with a minimum of 500×500 px (576×540 at 1920×1080, derived).
- Content: a vertical layout group 1.0 × 0.8 of the box content, anchored `TopCenter`,
  holding a list box (default style) filling it.
- No backups → in the same group a text block filling it, ignored by the layout,
  `SubHeadingFont`, centred, colour `Red`, key `nobackups`; it switches on wrapping if
  the text is wider than the group. (In multiplayer with ironman mode the key is
  `ironmanmodebackupdisclaimer` and no rows are made; never the case in single player.)
- One row per backup, **newest first** by save time (§2.8):
  - frame, style `ListBoxElement`, 1.0 × 1/3 of the list content, user data = the
    backup record;
  - in it a horizontal layout group 1.0 × 1.0, child anchor `CenterLeft`, relative
    spacing 0.05, stretch, with two vertical layout groups 0.5 × 0.8 (child anchor
    `TopCenter`, relative spacing 0.05, stretch):
    - left: location text block 1.0 × 0.5, aligned `CenterLeft`, text colour white:
      key `unknown` when the backup's location type or location name is empty, else the
      location name (§3.6); truncated to its width after the row is built; then a
      state text block 1.0 × 0.5, `CenterLeft`: key `savestate.<level type>`;
    - right: age text block 1.0 × 1.0, aligned `CenterRight`.
  - Age = now (UTC) − backup save time, in minutes *m*: *m* < 1 (including negative,
    i.e. times in the future) → key `subeditor.savedjustnow`; *m* > 60 → key
    `saveagehours` with `[hours]` = whole hours, rounded down; otherwise key
    `subeditor.saveageminutes` with `[minutes]` = the minutes component of the
    difference (0–59; so exactly 60 minutes shows 0). No day unit: two days show as
    48 hours. Computed once when the popup opens.
- Load starts disabled; selecting a row enables it (nothing can deselect). Load with a
  selected row: close the popup, run the fresh-save check (§3.11) with the **main**
  save's record, then load the save with that backup's index (§3.12). Cancel closes the
  popup.
- The backup's own compatibility is not checked before loading (an incompatible backup
  fails in §3.12).

### 3.11 Missing fresh-save package prompt

Before any load (Load button or backup popup): compute the missing fresh-save packages
(§2.9). None → load at once. Otherwise a message box:

- header key `warning`, no body text; buttons key `loadbutton` then key `cancel`;
  relative size 0.25 × 0.4 of the screen, minimum 480×430 px;
- content, top to bottom: a wrapped text block (full width, height from text) with key
  `promptincompatiblesavefilewarning`, `[savefile]` = save name; a list box 1.0 × 0.3
  with one row per missing package (frame `ListBoxElement` 1.0 × 0.33 with a
  transparent selected colour, holding a text block filling it, aligned `CenterLeft`,
  with the package's `name`); a wrapped text block with key
  `promptincompatiblesavefilewarning.footer`;
- load button: load, then close the box; cancel: close.

Example: a save made without the Home & Harbor DLC, opened with the DLC enabled (it has
`requiresfreshsave="true"`), shows this prompt; the same save's row also shows the
excess-package warning (§3.5).

### 3.12 Loading (up to the campaign start)

Load handler, given the save path and an optional backup index:

1. Blank path → nothing.
2. Paths: without a backup, read from and later save to the save path. With backup
   index *N*, read from `.<save name>.save.bk<N>` in the save's folder, but later save
   to the main save path (so the backup itself is never overwritten and the main save
   is replaced only when the game next saves; the next save first backs up the current
   main file).
3. Unload any loaded submarine and drop any current game session.
4. Extract the whole archive into the configured folder's `temp` sub-folder (§2.2
   checks; I/O errors retried as in §2.5). The temp folder is **not emptied first**,
   so files left from an earlier session stay next to the extracted ones (derived;
   UNVERIFIED whether this ever changes the outcome, since owned submarines are looked
   up by file name in that folder).
5. Read `temp/gamesession.xml` as a full XML document. Unreadable → stop silently (no
   session, no message beyond the XML loader's own error).
6. Incompatible (§2.9) → error "the save file … is not compatible with this version".
7. Submarines: the current one from `temp/<submarine>.sub`; owned ones from each child
   of `ownedsubmarines` (attribute `name` → `temp/<name>.sub`); an owned submarine
   whose file is missing → console error, left out.
8. Construct the game session from the document, the submarines and the paths.
   **Loading the campaign is out of scope**: it continues in the game session's
   load constructor (`S/GameSession/GameSession.cs`, the constructor taking the session
   document), which loads the `SinglePlayerCampaign` element and starts the next level.

Any error in steps 2–8 → console error "loading save … failed", no game session; the
menu stays as it is (the panel is not rebuilt).

## 4. Edge cases (summary)

| Case | Behaviour |
|---|---|
| No saves at all | Empty list, no placeholder text; Load disabled; Show-in-folder works. |
| Save folder missing | Created when the panel opens (default folder; also the configured one). |
| Not gzip / bad deflate / over 512 MiB | No root: console error(s) (§2.5, §3.1 step 5), no row. |
| No `gamesession.xml` entry, comment before the root, self-closing root | No root: no row, console error. |
| Truncated archive or bad length field before the session entry | Original: unhandled error while building the panel (§2.5; UNVERIFIED). Abyssal: §5. |
| Save becomes unreadable after listing | Selecting it is refused with a console error; loading it fails with a console error. |
| Root without `version` | Row with red warning and icon; selectable; Load disabled; backups still loadable from the popup but fail in §3.12. |
| Save from a newer or older version | Listed and loadable like any other; no warning (only presence of `version` counts). Upgrades on load are out of scope. |
| `ismultiplayer="true"` in the single-player folder | Not listed, no message. |
| Package mismatch | Yellow message + generic mismatch warning in the row tooltip, warning icon; load allowed. |
| Fresh-save package enabled but not in the save | Prompt before loading (§3.11). |
| Missing or unparsable `savetime` | Row time empty; info frame shows key `Unknown`; the row compares equal to every row when sorting (§3.4); in backups counts as 1970. |
| Out-of-range tagged date | Original: unhandled error (§2.8). Abyssal: no time. |
| Missing `submarine` | Empty submarine line; info frame shows the label with an empty value. |
| Missing `mapseed` | Literal `unknown`. |
| Unknown location type | Console error on every selection; raw location identifier shown. |
| Very long names | Row name clipped at 0.66 of the name line; info title and lines truncated with `...`; location and state lines are not truncated and can overflow. |
| Same save name in two folders | Two rows with the same name; only the full path distinguishes them; deleting one leaves the other. |
| Upper-case `.SAVE` on Linux | Not listed (case-sensitive match). |
| Stray `.x.save.bkfoo` | Console error each time the backup popup opens; skipped. |
| Date display | Local time at the current UTC offset, invariant `MM/dd/yyyy HH:mm:ss`, independent of the UI language. |
| Name sort | Ordinal ignoring case; not natural, not culture-aware. |

## 5. Abyssal notes

- Reading: all save access goes through the platform layer and the case-insensitive
  resolver for the install-relative legacy folder `Data/Saves`; the save folder is user
  data. Never write into the install; the list itself writes nothing except creating a
  missing save folder (as the original does).
- **Robustness (deviation, `AGENTS.md` §3)**: every failure while reading a save
  (bad lengths, truncation, out-of-range dates, I/O errors after the retries) is
  reported and treated as "no root" for that file; it never aborts the panel. This only
  differs from the original where the original would crash.
- Determinism: enumerate each folder sorted by file name (ordinal) before merging, and
  sort rows with a stable sort; ties and rows without a time then keep that order. The
  original's order differs only in those cases (§3.4).
- The fast root extraction (§2.5) must be reproduced exactly, including its failure
  cases, because it decides which saves are listed. Inflating can stop as soon as the
  first `gamesession.xml` root is found (the result is the same; the size cap must still
  apply to the bytes inflated so far).
- Reading saves happens off the main thread (`AGENTS.md` §4); the panel can show the
  rows once the scan completes. Re-reading a file on selection (§3.6 step 1) must be
  kept, since a refused selection is visible behaviour.
- Open questions for the user (proposed deviations, not decided):
  1. De-duplicate save paths by canonical path instead of exact string (§1.1), to avoid
     double rows when `savepath` points at the default folder with another spelling.
  2. Treat both `/` and `\` as separators in the legacy `selectedcontentpackages`
     attribute on every platform (§2.7), so old Windows saves give the same package
     names on Linux.
- Writing saves (the archive writer, `savetime` format, backup rotation) belongs to the
  save-writer spec; it must reproduce §2.1–§2.4 byte-compatibly (`AGENTS.md` §5.1).

Implementation status (Abyssal, 2026-12-20; reader `crates/abyssal-formats/src/save.rs`,
panel `crates/abyssal-ui/src/screens/load_game.rs`): everything in §2–§3 except the
following, which are still todo or approximated:

- `savepath` is not imported, so only the default folder and the legacy `Data/Saves`
  are scanned; missing save folders are not created;
- saves are read once per listing (not twice) and synchronously on the client thread
  when the panel opens; no I/O retries;
- location names: without location type prefabs a type counts as known when it has
  `LocationNameFormat.<type>` texts in the current language;
- the filter box hides its pen icon in favour of the clear button (UNVERIFIED);
- keyboard up/down in the list, tooltips as rich text and the header min-height rule
  are approximated (the header is a fixed 30 px row);
- loading (§3.12) sends `LoadSave` to the round flow (2026-12-21, ADR 0021,
  `round-flow.md` §28); a backup is read from `.<name>.save.bk<N>` and saved to the
  main path.

## 6. Data references

Text keys: `showinfolder`, `error`, `showinfoldererror`, `LoadButton` (= `loadbutton`),
`Load`, `Unknown` (= `unknown`), `Submarine`, `LastSaved`, `MapSeed`, `Delete`,
`rollbackbutton`, `backuptooltip`, `serverlog.filter`,
`SaveSortingType.LastPlayedDescending`, `SaveSortingType.LastPlayedAscending`,
`SaveSortingType.NameDescending`, `SaveSortingType.NameAscending`,
`campaignmode.incompatiblesave`, `campaignmode.contentpackagemismatchwarning`,
`campaignmode.missingcontentpackage`, `campaignmode.missingcontentpackages`,
`campaignmode.incompatiblecontentpackage`, `campaignmode.incompatiblecontentpackages`,
`campaignmode.contentpackageordermismatch`, `deletedialoglabel`, `deletedialogquestion`,
`Ok`, `Cancel` (= `cancel`), `warning`, `promptincompatiblesavefilewarning`,
`promptincompatiblesavefilewarning.footer`, `nobackups`, `ironmanmodebackupdisclaimer`
(multiplayer only), `savestate.LocationConnection`, `savestate.Outpost`,
`subeditor.savedjustnow`, `saveagehours`, `subeditor.saveageminutes`; built keys
`submarine.name.<name>`, `LocationNameFormat.<location type>`, the location name keys
stored in `currentlocation`. Not used by the list but related: `SaveFile.DefaultName`
(default save file name). Placeholders: `[folder]`, `[errormessage]`, `[file]`,
`[savefile]`, `[missingcontentpackage]`, `[missingcontentpackages]`,
`[incompatiblecontentpackage]`, `[incompatiblecontentpackages]`, `[loadorder]`,
`[hours]`, `[minutes]`, `[name]` (inside name formats).

Styles: `GUIListBox` (default list), `ListBoxElement` (rows, backup rows, prompt rows),
`GUITextBox` (filter box), `GUICancelButton` (filter clear button), `GUIDropDown`
(sort), `GUIButton` (Show in folder, Load), `GUIButtonSmall` (Delete, Backups),
`InnerFrame` (info frame), `CommandShortcutNode` (warning icon), `GUITextBlock`
(default text), `GUIMessageBox` (confirmation, backups popup, package prompt),
`GUIToolTip` (row and Backups tooltips). Fonts: `Font` (default), `SmallFont`,
`LargeFont`, `SubHeadingFont`. Named colours: `Red`, `Yellow`, `TextColorNormal`,
`TextColorBright` (accent for local mods); XNA `MediumPurple` (Workshop accent),
`White`.

Config: `savepath` (`settings.md` §5), `textscale` (warning icon width).

Save format names: entry `gamesession.xml`; root `Gamesession`; attributes in §2.4;
child `ownedsubmarines` / `sub name`; backup suffix `.save.bk<N>`; temp folder `temp`;
multiplayer folder `Multiplayer`; legacy folder `Data/Saves`.

## 7. Test plan

Fixtures are hand-written (archives built by the test from small XML strings and tiny
fake submarine bytes; no real saves in the repository). Tests needing the install or a
real save folder are `#[ignore]` and read `ABYSSAL_GAME_DIR` (and a save-folder
override).

1. **Archive reader**: entries with ASCII and Cyrillic names, empty content, a name
   with `\` (becomes `/`), name length 255 accepted / 256 and −1 refused, content length
   larger than the rest refused, truncation inside a length field, trailing garbage
   shorter than a length field, duplicate `gamesession.xml`, more than 512 MiB declared
   output (use a highly compressible stream).
2. **Root extraction**: BOM + declaration + root (ok); root with `>` written as `&gt;`
   (ok); comment before root, DOCTYPE, self-closing root, literal `>` in an attribute,
   two `<` before any `>`, no `gamesession.xml`, `GameSession.xml` spelled differently
   → each gives no root; any root element name accepted.
3. **Record derivation**: `savetime` as Unix seconds, `0`, `-5`, empty, tagged form with
   and without a zone, tagged form missing the day, month 13 (no time in Abyssal);
   package names with `\|` escapes, a trailing `\`, empty items, legacy paths including
   `…/filelist.xml`; `accentcolor` in `{R: G: B: A:}`, `#RRGGBB` and absent; attribute
   names in other case.
4. **Compatibility**: `version` present/absent/`Version`; package check cases: empty
   list, missing one/several, excess one/several (non-synced enabled packages ignored),
   order mismatch, alt-name match, case-insensitive match; message composition order.
   Fresh-save check with a fixture package marked `requiresfreshsave`.
5. **Enumeration**: fixture folders with `a.save`, `b.SAVE`, `.hidden.save`,
   `c.save.bk0`, `sub/d.save`, `Multiplayer/e.save`; configured folder equal to the
   default and different; legacy folder; expected sets per platform rules (Linux case
   rule as a platform-specific test).
6. **Panel model** (no rendering): rows for readable single-player saves only;
   `ismultiplayer` filtered; warning lines and icon presence; filter (trim, case,
   Cyrillic); the four sort orders including rows without time and ties (stable);
   selection refusal keeps the old state; Load enabled per compatibility; delete
   rebuild without re-scan; backup list order, index parsing failures, age strings at
   59 s, 30 min, 60 min, 61 min, 49 h, future time.
7. **Date display**: Unix time → `MM/dd/yyyy HH:mm:ss` in a fixed test time zone
   (inject the current offset); independence from the UI language.
8. **Layout**: rects of §3.2 and the info frame at 1920×1080 and 1280×720 against the
   derived values (fixture styles with the vanilla `Size` heights).
9. **Real save (ignored)**: read the save and its backup in the user's save folder;
   expect two entries, the §2.4 attributes, compatible, one backup with index 0, and a
   location name resolved from the install's texts.
10. **Screenshot parity (ignored, manual reference captures)**: Load Game panel with a
    hand-made set of saves (one incompatible, one with a package mismatch, one with a
    DLC accent colour), nothing selected and one selected, in English and Russian at
    1920×1080; the backups popup with two backups; the fresh-save prompt. Resolve the
    UNVERIFIED items in §2.5, §3.5 and §3.12 with the original at the same time.

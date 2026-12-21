# In-game file browser (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the original's own
"open file" dialog that the editors and the Workshop publish tab use to pick an image or a
project file from anywhere on the player's disks: its layout, the drive list, the current
folder, the filter and file-type lists, sorting, live updates, mouse and keyboard
behaviour, how a choice is returned, platform differences and sounds. Written in our own
words; no code copied.

Path abbreviations: `C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

## Sources

- `C/GUI/FileSelection.cs` (the dialog: state, layout, listing, watcher, buttons)
- `S/Utils/SafeIO.cs` (the game's folder enumeration wrappers: match type, skipped
  attributes, inaccessible entries)
- `C/Program.cs` (working folder set to the executable's folder at start-up)
- `C/GameMain.cs` (position of the dialog in the per-frame GUI update list; Escape handling)
- `C/GUI/GUIListBox.cs`, `C/GUI/GUIDropDown.cs`, `C/GUI/GUITextBox.cs`, `C/PlayerInput.cs`
  (selection callbacks, refusal, sounds, double click, keyboard focus)
- Callers: `C/Screens/SubEditorScreen.cs` (save dialog preview Browse),
  `C/Screens/EditorImage.cs` (sub editor background images), `C/Screens/CharacterEditor/Wizard.cs`
  (Select Texture), `C/Steam/WorkshopMenu/Mutable/PublishTab.cs` (thumbnail Browse),
  `C/Screens/EventEditor/EventEditorScreen.cs` (load project), `C/Steam/Workshop.cs`
  (thumbnail size limit)
- Install: `Content/UI/style.xml` (`OpenButton`, `GUITextBlock` styles),
  `Content/Texts/English/EnglishVanilla.xml` (`opensubbutton` "Open...", `cancel`)
- Runtime behaviour the dialog relies on (.NET 8 `System.IO`: drive list, wildcard
  matching, file system watcher). The runtime's source is not in the reference repo;
  these points are marked **derived** or **UNVERIFIED** below.

Related specs: `gui-layout.md` (rect transforms §2, layout groups §3, update and draw order
§5, mouse-on rule and double click §6, list box §10.7, dropdown §10.8, text box §10.9, UI
sounds §12), `ui-style.md` (styles §1, fonts §2, scale §3), `audio.md` §4 (UI sound
playback), `sub-editor/05-sub-info-and-load.md` §6.1 and `sub-editor/01-screen.md` §14.2
(callers), `character-editor/06-wizard.md` §5.1 (caller), `workshop-menu.md` (publish tab).

---

## 1. Scope and callers

The dialog only **opens** files. It never writes, creates or overwrites anything, so there
is no save mode, no overwrite prompt and no "new folder" action. A caller configures it,
opens it and receives one absolute-or-relative path text (§9) when the player picks an
existing file.

| Caller | Folder set before opening | File types (first = shown first; **bold** = selected) | What the caller does with the path |
|---|---|---|---|
| Sub editor save dialog, preview image **Browse...** (`sub-editor/05-sub-info-and-load.md` §6.1) | not set (last folder kept) | **`PNG` `*.png`**, `JPEG` `*.jpg, *.jpeg`, `All files` `*.*` | size > 4 194 304 bytes → error box, else loads it as the preview |
| Sub editor, Shift context menu **Add image** (`sub-editor/01-screen.md` §14.2) | the user's home folder; if it does not exist the dialog is not opened at all | same three, PNG selected | adds a world background image at the cursor, saves settings |
| Character editor wizard, **Select Texture** (`character-editor/06-wizard.md` §5.1) | not set | same three, PNG selected | relativises/copies the texture path |
| Workshop publish tab, thumbnail **Browse** (`workshopitembrowse`) | the full path of the local package's folder | same three, PNG selected | size > 1 048 576 bytes → error box `Error` / `WorkshopItemPreviewImageTooLarge`, else uses it as the thumbnail |
| Event editor, **Load project** (developer tool, `editevents`) | `EventProjects` under the working folder, created if missing | **`Scripted Event` `*.sevproj`** only | loads it as XML; unreadable → nothing |

The type names (`PNG`, `JPEG`, `All files`, `Scripted Event`) are literals in the callers,
not text keys. "Not set" means the dialog opens in whatever folder it showed last (§2).

## 2. State

- There is **one** dialog per process. It is built on first use (the first configuration
  call or the first opening, whichever comes first) and then kept; later uses reconfigure
  it. Everything not reset by a caller survives between uses: the **current folder**, the
  **filter text**, the scroll position until the next listing, and the last result
  callback.
- At build time the current folder is set to the process working folder, which the
  original sets to the install folder at start-up. So the very first use without a folder
  set shows the install folder.
- A caller's configuration, in the order all callers use: clear the file types, add the
  types, select one (by its pattern text; selecting lists the folder, §6), optionally set
  the folder (lists again), set the result callback (any time before the pick), open.
- **Open / closed** is a flag. Opening builds the dialog if needed. Closing stops the live
  folder watch (§7). Nothing else happens on close: the listing, the text boxes and the
  selection stay as they were and are visible again at the next opening (until the
  caller's configuration lists the folder again).

## 3. Placement in the frame and modality

- While open, the dialog's root is added to the GUI update list every frame **after** the
  selected screen's own UI, the network client's UI and the submarine preview window, and
  **before** the debug console (`gui-layout.md` §5 step 3). Message boxes and other
  persistent elements are merged in later (§5 step 4), so they appear on top of the dialog;
  a message box that is also added by the screen itself keeps its earlier position
  (duplicates keep their first position), so editor wizards built as message boxes stay
  **below** the dialog. Consequence: the size error box raised by a caller's callback
  appears on top of the closing dialog; the character editor wizard stays underneath while
  the dialog is open.
- The root is a full-canvas frame, so it is the mouse-on component wherever the window is
  not (`gui-layout.md` §6, §10.1): the screen below receives no mouse input. The screen's
  own update keeps running (keyboard shortcuts of the screen are not blocked by the dialog;
  each screen's own focus checks apply). The debug console stays usable on top.
- There is no Escape handling of its own; Escape follows the global rule (`GameMain`): a
  focused text box is unfocused first; with nothing focused the pause menu toggles while
  the dialog stays open (**UNVERIFIED**, §15 item 1).

## 4. Layout

All sizes relative to the parent unless stated; styles are the defaults of
`gui-layout.md` §10 unless named.

1. **Background**: a style-less frame filling the canvas, colour black × 0.5 (alpha 127,
   `gui-layout.md` §1 colour rule) in every state (normal, hover, selected, pressed).
2. **Window**: a frame 0.8 × 0.8 of the canvas, centred, default frame style.
3. Inside the window, a **horizontal layout group** 0.9 × 0.9, centred, no stretch, no
   spacing (`gui-layout.md` §3), with:
   1. **Drive list**: list box 0.29 × 1.0 (§5).
   2. Spacer: style-less frame 0.01 × 1.0.
   3. **File column**: vertical layout group 0.7 × 1.0 with, top to bottom:
      1. **Top row**: horizontal group 1.0 × 0.04, children anchored centre-left:
         - **Up** button 0.05 × 1.0, label `^` (literal), default button style (§6.2);
         - **Folder box**: text box 0.7 × 1.0, overflow-clipped (§6.3);
         - **Filter box**: text box 0.25 × 1.0, overflow-clipped (§6.4).
         The row's minimum height is the largest minimum height of its children (the text
         boxes' style height, `gui-layout.md` §10.9), so at small resolutions the row grows
         beyond 4 %.
      2. Spacer 1.0 × 0.01.
      3. **File list**: list box 1.0 × 0.85 (§6–§8).
      4. Spacer 1.0 × 0.01.
      5. **Name row**: horizontal group 1.0 × 0.04:
         - **File name box**: text box 0.7 × 1.0, overflow-clipped (§9);
         - **File type dropdown** 0.3 × 1.0, list opening **upwards** (§6.5).
      6. Spacer 1.0 × 0.01.
      7. **Button row**: horizontal group 1.0 × 0.04: style-less spacer frame 0.7, button
         `opensubbutton` ("Open...") 0.15, button `cancel` ("Cancel") 0.15 (§9, §10).
4. **Entries** (both lists): text blocks of 1.0 × 0.05 of the list's content area (so
   20 entries fill the visible height), default `GUITextBlock` style (hover and selected
   backgrounds, text colour, left/right padding 10 from `style.xml`), text aligned left.
   Folder entries in the file list additionally carry a **folder icon**: an image of
   square size trunc(0.8 × entry height), anchored centre-left with x offset
   trunc(0.25 × entry height), style `OpenButton` scaled to fit (its state colours apply,
   `gui-layout.md` §10.2); the entry's left padding becomes 1.5 × the icon width. Entry
   heights and the icon size are taken from the rectangles at the moment the entry is
   created.

The dialog is built once at the resolution of its first use; resolution changes go through
the general relative-size recalculation (`gui-layout.md` §2.6).

## 5. Drive list (sidebar)

- Filled **once**, when the dialog is built, from the operating system's list of drives /
  mount points, in the order the system reports them. Drives that appear later (a USB
  stick plugged in) are not shown until the game restarts.
- Skipped: drives whose type is **RAM** (§13.2), and drives whose name starts with `/sys/`
  or `/snap/` (prefix test on the name as reported, so `/sys` itself would not be skipped;
  vanilla Linux systems do not report `/sys` with a trailing separator).
- Entry text: the drive name with every `\` replaced by `/` (Windows `C:\` → `C:/`; Linux
  `/home` stays `/home`).
- Clicking an entry makes its text the current folder (§6.1) and **refuses** the
  selection: the entry is not highlighted afterwards, keyboard focus is not taken, and no
  select sound plays (`gui-layout.md` §10.7.1: a refusal stops everything). The list's
  "play sound on select" flag is set but never has an effect.
- A drive that is not ready (empty card reader, disconnected network share) is listed
  anyway; clicking it gives the listing error entry (§6.6).

## 6. Current folder and listing

### 6.1 Setting the current folder

Every assignment (drive click, Up, folder box, double click, Open on a folder, a caller):

1. Replace `\` with `/`, split at `/`.
2. Walk the parts: a part that is `..` (after trimming spaces) removes the last kept part,
   but **never the first one** (so `/..` stays `/`, `C:/..` stays `C:/`); a part that is
   `.` (after trimming) is dropped; any other part is kept **untrimmed** (including empty
   parts, so doubled separators survive).
3. Join with `/`; append `/` if the result does not end with one.
4. Restart the folder watch on the new folder (§7). If that fails, a console error is
   thrown (`debug-console.md`; opens the console) with one of three literal messages: the
   folder was not found ("…possibly due to insufficient access permissions."), the name is
   invalid or the folder no longer exists ("…possibly because it was deleted."), or any
   other reason ("…for an unknown reason."), each prefixed "Failed to set the current
   directory". The new folder is kept anyway.
5. List the folder (§6.6).

The folder text is **not** made absolute: a relative folder typed into the folder box
(§6.3) stays relative and every later operation resolves it against the working folder
(the install folder).

### 6.2 Up button

Strip one trailing `/`; find the last `/` in what remains; none → nothing happens (a drive
root such as `/` or `C:/`, or a relative single-part folder); otherwise the current folder
becomes everything up to and including that `/` (§6.1). The button plays the button click
sound (§14) even when nothing happens.

### 6.3 Folder box

Shows the current folder after every listing. Typing does nothing until **Enter**:
- the typed text names an existing folder (resolved against the working folder when
  relative) that is **neither hidden nor a system folder** (only the last path part's own
  attributes are checked; on Linux and macOS "hidden" means the name starts with `.`) →
  it becomes the current folder (§6.1);
- otherwise (missing, a file, hidden, system) → the box shows the current folder again.
So hidden folders cannot be entered by typing their own path, but a visible folder inside
a hidden one can (e.g. `~/.local/share/…` typed in full). Whether a trailing `/` after a
hidden folder's name defeats the check is **UNVERIFIED** (§15 item 2).

### 6.4 Filter box

Every text change lists the folder again immediately (each keystroke). The filter text is
kept between uses of the dialog (§2). It is applied as part of the wildcard pattern
(§6.6), so `*` and `?` keep their wildcard meaning, and it is matched case-sensitively or
not as the platform's file names are (§13.3). A filter containing characters that are
invalid in a pattern (e.g. `/`, or a NUL) makes the listing fail with the error entry.

### 6.5 File type dropdown

- Entries: one per type added by the caller, text `<name> (<patterns>)` (e.g.
  `JPEG (*.jpg, *.jpeg)`), user data = the pattern text. Clearing removes all entries but
  does not reset the current pattern or the dropdown's label; every vanilla caller selects
  a type right after adding them.
- Selecting an entry (by the player or by a caller's "select by pattern") makes its
  pattern text the current pattern and lists the folder (§6.6). A select by pattern that
  matches no entry changes nothing.
- When the dialog is first built the dropdown is told to select its fifth entry while it is
  still empty: nothing happens, the current pattern starts empty (= list all files) until a
  caller selects a type.

### 6.6 Listing

Each listing, in this order:

1. Remove all entries of the file list; scroll to the top.
2. **Folders**: enumerate the sub-folders of the current folder whose names match the
   pattern `*<filter>*` (§13.3), skipping hidden and system entries and entries the system
   refuses to enumerate. For each, in enumeration order, try to list its own sub-folders
   once; if that is refused for lack of permission the folder is **skipped** (other errors
   abort the listing, step 5). Entry text = the folder's name (the enumerated path with the
   current folder prefix removed) followed by `/`; folder icon (§4 item 4).
3. **Files**: if the current pattern is empty, all files of the folder (hidden and system
   skipped) without applying the filter text. Otherwise split the pattern text at `,`,
   trim each part, and for each part, in order, enumerate the files matching
   `*<filter>*<part>`; the results of all parts are concatenated in part order (a file
   matching two parts is listed **twice**; no vanilla type has overlapping parts). Entry
   text = the file name.
4. Sort the entries: folders before files; within each group by entry text, ordinal,
   ignoring case (each character upper-cased by simple invariant case mapping, then
   compared by code unit). The trailing `/` of folder names takes part (`a-b/` sorts before
   `a/` because `-` < `/`). Entries that compare equal (names differing only in case on a
   case-sensitive file system) have no defined order in the original; Abyssal keeps
   enumeration order (stable sort).
5. **Errors**: any failure during steps 2–3 (folder missing, invalid pattern, I/O error)
   stops the enumeration and adds one entry
   with the literal text `Could not list items in directory: ` followed by the system's
   error message, not focusable (cannot be selected or hovered). Entries added before the
   failure stay (e.g. the folders, when the file enumeration failed). The error entry is
   sorted with the files. A current folder that exists but cannot be read (permission
   denied on the folder itself, reachable only by typing it or through the drive list,
   since step 2 hides such folders) lists as **empty**, without the error entry, because
   the enumeration skips inaccessible entries including its own start folder (derived from
   the runtime; the watch then fails with the console error of §6.1 step 4).
6. Afterwards: the folder box shows the current folder, the **file name box is cleared**,
   and nothing in the file list is selected.

Enumeration is lazy in the original, so entries appear only after the whole listing
finished (one frame). There is no size, date or type column, no thumbnails, no icons for
files, no "show hidden files" option and no sorting choice.

## 7. Live folder watch

- Setting the current folder starts a watch on it (names of files and folders, last-write
  times; only `Created`, `Deleted` and `Renamed` notifications are handled; not
  recursive). Closing the dialog stops the watch. **Opening does not start it again**:
  after the first close, a dialog reopened without a folder assignment (sub editor preview
  Browse, character editor Select Texture) shows a static listing until the folder
  changes. Callers that set the folder (Add image, Workshop Browse, event editor) get a
  live listing.
- **Created**: an entry with the new name is appended (with `/` if it is a folder, but
  **without** a folder icon and without the icon padding), regardless of the filter text,
  the file type and the hidden attribute; then all entries are sorted (§6.6 step 4).
- **Deleted**: the entry whose text equals the name, or the name followed by `/`, is
  removed (and dropped from the selection); none → nothing.
- **Renamed**: the entry with the old name (with or without `/`) gets the new name (with
  `/` if the new path is a folder) and is sorted again. If **no entry has the old name**
  (a hidden file, a file filtered out by type or filter text), the original raises an
  unhandled error on the watcher's thread, which is expected to terminate the game
  (**UNVERIFIED**, §15 item 3). Abyssal does not reproduce the crash (§16).
- The original applies these notifications on the watcher's own thread while the main
  thread may be drawing the list (a race). Abyssal queues them and applies them on the UI
  thread at the start of the next dialog update, in arrival order (§16).

## 8. Selection, mouse and keyboard

- **Hover**: entries under the mouse show the text block's hover background
  (`gui-layout.md` §10.7 item state); the folder icon follows its own state colours.
- **Click** (release over an entry, single-select list, `gui-layout.md` §10.7.1): the file
  list asks its selection callback, which for a normal entry: puts the entry's text into
  the file name box (folders with their trailing `/`), and, if this release completed a
  **double click** (`gui-layout.md` §6: second click within 0.4 s and within the distance
  limit, a global flag), then
  - for a folder: appends the entry text to the current folder (§6.1; lists it);
  - for a file: returns the current folder text + the entry text (§9) and closes the
    dialog;
  and accepts the selection. The list then selects the entry, takes keyboard focus and
  plays the select sound. After entering a folder by double click the listing has been
  replaced inside the callback, so nothing appears selected.
  The error entry is not focusable and cannot be clicked.
- **Keyboard** (after a click gave the list focus): Up/Down move the selection to the
  previous/next visible entry, run the same callback (file name box updated; a double
  click flag is never set by keys, so keys never open anything), scroll it into view and
  play the select sound. Any other key releases the list's focus. **Enter in the list does
  nothing.** There is no type-to-find, no Home/End/Page keys, no Backspace-for-parent, no
  Delete.
- **Mouse wheel** scrolls either list (`gui-layout.md` §10.7); no zoom; right click does
  nothing; there is no drag and drop out of or into the dialog (files dropped onto the
  game window go to the screen's own drop handler, e.g. the sub editor's, not to the
  dialog).
- Text boxes take focus by click (select sound), standard editing keys
  (`gui-layout.md` §10.9). Tab does not move between fields.

## 9. Open button, Enter in the name box, the returned path

Enter in the file name box does exactly what the **Open** button does:

1. If current folder + file name box text (joined as a path) is an existing **folder**:
   the box text is appended to the current folder (§6.1). This lists it and clears the box.
   (An empty box names the current folder itself, so Open with nothing typed simply lists
   the folder again.)
2. Then, if the plain concatenation current folder + box text is an existing **file**: the
   callback receives that concatenation and the dialog closes.
3. Otherwise nothing happens: **no message, no sound beyond the click, the dialog stays
   open** (missing-file case).

The returned path is the **plain concatenation** of the current folder text (always ending
with `/`) and the entry or typed text: not normalised, not made absolute, `/` separators
from the folder part, whatever the player typed in the name part. Typed relative parts work
(`sub/a.png`, `../a.png`); an absolute path typed into the name box is appended to the
folder and therefore fails (missing file) — except on step 1, where an absolute folder
path typed there is joined as a path (the absolute part wins), passes the folder test, and
is then **appended textually** to the current folder, producing a nonexistent folder and the
listing error entry (reproduce, §15 item 4). A folder chosen by double click or Open is
never returned; only files are.

A double-clicked file is returned **without** an existence check (it may have been deleted
since the listing); the callers then fail in their own way (image load error). The callback
runs before the dialog closes, inside the click handling of the same frame.

## 10. Cancel

The **Cancel** button closes the dialog. The callback is not called; the caller is not
told. There is no close button in the window frame and clicking the dark background does
nothing.

## 11. Overwrite and save cases

None: the dialog has no save mode (§1). Callers that write (the character wizard's texture
copy) apply their own rules (`character-editor/06-wizard.md` §5.1: an existing target is
not overwritten).

## 12. Text

| Element | Text |
|---|---|
| Open button | `opensubbutton` ("Open...") |
| Cancel button | `cancel` ("Cancel") |
| Up button | `^` (literal) |
| Listing error entry | literal `Could not list items in directory: ` + system message (English, platform wording) |
| Type entries | caller literals `PNG`, `JPEG`, `All files`, `Scripted Event` + ` (` + patterns + `)` |
| Console errors | literal English (§6.1 step 4) |

Abyssal: the literal user-visible strings (listing error prefix, `All files`, `Scripted
Event`; `PNG`/`JPEG` are names and stay literal) go through `i18n/<lang>/*.ftl` with the
English text identical to the original (AGENTS.md §6); the system message part is the
platform's own error text.

## 13. Platform differences

### 13.1 Paths

- Windows: drive roots `C:/`, `D:/`; folders from the working folder start as `C:/…`;
  the up button stops at `C:/`. Network paths typed into the folder box (`//server/share`)
  keep their empty leading parts (§6.1) and work as far as the system accepts them
  (**UNVERIFIED**, low priority).
- Linux, macOS: a single root `/` plus every reported mount point; the up button stops at
  `/`.

### 13.2 Drive list

Built from the .NET runtime's drive enumeration (derived; the runtime source is not in the
reference repo):
- **Windows**: every logical drive (fixed, removable, CD, network, not-ready ones too);
  RAM disks skipped.
- **Linux**: every mount point of the process's mount table in table order, each typed by
  its file system name; types the runtime classes as **RAM** — among them `proc`, `sysfs`,
  `tmpfs`, `devtmpfs`, `devpts`, `cgroup`, `debugfs`, `securityfs`, `mqueue`,
  `hugetlbfs`, `configfs`, `fusectl`, `binfmt_misc`, `ramfs`, `rootfs` — are skipped. File
  systems the runtime does not know (e.g. `overlay`, `squashfs`, `fuse.*`, `efivarfs`,
  `tracefs`, `bpf`) are kept, which is why the `/sys/` and `/snap/` prefixes are filtered
  by name. A typical desktop shows `/`, `/boot` or `/boot/efi`, `/home`, removable media
  under `/run/media/…`, portal and gvfs FUSE mounts under `/run/user/…`. The exact type
  table is **UNVERIFIED** (§15 item 5).
- **macOS**: mount points (`/`, `/System/Volumes/Data`, `/Volumes/…`, …), `devfs`
  skipped as RAM (derived).

### 13.3 Name matching

- Patterns use the classic DOS-style wildcard rules of the platform layer: `*` any run of
  characters, `?` one character, and a `.` followed by `*` or `?` also matches the end of a
  name without a dot. Consequently `*<filter>**.*` ("All files" with a filter) matches
  every name containing the filter, with or without an extension; `*.png` needs a literal
  `.png` ending.
- **Case**: Windows and macOS match case-insensitively; Linux matches case-sensitively
  (derived from the runtime's platform default). On Linux the `PNG` type does **not** list
  `PHOTO.PNG`, and the filter `abc` does not match `ABC.png`; "All files" lists them.
- Hidden: Windows by attribute; Linux and macOS by a leading `.` in the name. System
  (Windows only) entries are skipped too.

### 13.4 Watching

The watch uses the platform notification facility (Windows change notifications, Linux
inotify, macOS FSEvents). If it cannot be set up (e.g. the Linux inotify watch limit is
reached) the console error of §6.1 step 4 ("unknown reason") appears and the listing is
static; the dialog otherwise works.

## 14. Sounds

No sounds of its own; all are the standard UI sounds of its components
(`gui-layout.md` §12, played as `audio.md` §4):

| Action | Sound |
|---|---|
| Up, Open, Cancel button clicks (also when they then do nothing) | `Select` |
| Clicking a file list entry (each click of a double click), Up/Down in the list | `Select` |
| Clicking a drive entry | none (selection refused, §5) |
| Clicking into a text box that was not focused | `Select` |
| Opening the type dropdown (its button), choosing a type | `Select` (button), `Select` (list) |
| A type selected by a caller, any listing, watcher updates | none |
| Opening or closing the dialog | none (the caller's own button already played its click) |

Caller follow-ups (error message boxes) play their own message box sounds.

## 15. UNVERIFIED

1. **Escape with the dialog open** (§3): with no text box focused, does the pause menu
   open over or under the dialog, and does the dialog stay open? Check: open the sub
   editor save dialog, Browse..., click on the dark background, press Escape.
2. **Hidden folder with a trailing `/`** (§6.3): on Linux type `<home>/.config/` (with the
   slash) into the folder box and press Enter; does it enter the folder?
3. **Rename crash** (§7): open the Workshop publish tab's thumbnail Browse (it sets the
   folder, so the watch runs) on a folder that contains a `.txt` file; rename that file in
   a file manager while the dialog shows the PNG type. Does the game terminate?
4. **Absolute folder typed into the name box** (§9): type an absolute folder path (e.g.
   `/tmp`) into the file name box and press Open; expect the listing error entry for
   `<current>//tmp/`.
5. **Linux drive list** (§13.2): open the dialog in the original on Linux and compare the
   drive list with `findmnt -l -o TARGET,FSTYPE`; record which file system types are
   absent.
6. **Case-sensitive matching on Linux** (§13.3): put `A.PNG` into a folder and check that
   the PNG type does not list it.

## 16. Abyssal notes

- **Where**: the dialog is a UI component in `abyssal-ui` built from the layout of §4;
  folder enumeration, drive enumeration and watching are a small service in
  `abyssal-platform` (the dialog browses arbitrary user folders, not game content, so it
  does not use the case-insensitive content resolver; it uses the platform's real file
  names). It runs no file I/O on the main thread: listings are produced by a worker and
  applied on the UI thread; watcher notifications go through a channel (§7). Results are
  applied in request order, so a slow listing of an old folder never overwrites a newer
  one (latest request wins).
- **Reproduced quirks**: drive list built once; refused drive selection (no highlight, no
  sound); filter kept between uses; no watch after reopening without a folder change;
  Created entries ignore filter and type and have no icon; duplicated files for
  overlapping patterns; plain-concatenation result paths; Open on an empty name relists;
  missing file → silent; double-click returns without existence check; matching rules and
  case per platform (§13.3).
- **Not reproduced**: the cross-thread mutation (§7) and the crash on renaming an unlisted
  entry (§7; Abyssal ignores the notification) — both are crashes or races, never
  behaviour a player relies on (decision for the user below).
- The dialog never writes; callers' writes go through their own writers (AGENTS.md §5).
- The dialog is client-only; it has no network side.

## 17. Test plan

Unit tests (temporary folders, hand-made files; no install files):
- Folder normalisation (§6.1): `C:\a\.\b\..\c` → `C:/a/c/`; `/..` → `/`; `a//b` keeps the
  empty part (`a//b/`); ` .. ` with spaces is treated as `..`.
- Up button (§6.2): `/home/u/` → `/home/`; `/` unchanged; `C:/` unchanged; relative `x/`
  unchanged.
- Listing (§6.6): folders first with `/`, files after; sort `a-b/` before `a/`, `B.png`
  after `a.png` (case-insensitive); hidden (`.x`) skipped; unreadable sub-folder skipped;
  pattern list `*.jpg, *.jpeg` concatenation order; overlapping patterns list a file
  twice; empty pattern lists all files and ignores the filter; filter `?` wildcard; filter
  with `/` → single error entry; error after folders keeps the folders.
- DOS wildcard table (§13.3): `*x**.*` matches `x`, `x.png`, `ax`; `*.png` does not match
  `a.pngx`; Linux case sensitivity.
- Open (§9): empty name relists; folder name enters; existing file returns
  `<folder><name>` verbatim (`sub/../a.png` stays unnormalised); missing file keeps the
  dialog open with no callback.
- Watch (§7): created file appended ignoring the filter, sorted; deleted entry removed;
  rename of a listed entry; rename of an unlisted entry ignored (no panic); no watch after
  close and reopen.
- Selection: drive click refused (no selection, no sound event); file click sets the name
  box; keys never open.

Screenshot parity (needs the install, 1920×1080, English): the sub editor save dialog's
Browse... opened on a prepared folder (three sub-folders, five files incl. one JPEG),
filter empty, PNG type; and the same with the type dropdown open (list above the box).

## 18. Decisions for the user

1. **Rename of an unlisted entry** (§7): the original appears to crash (UNVERIFIED §15
   item 3). Recommended: Abyssal ignores the notification instead of reproducing a crash.
2. **Native file dialog**: already decided for the character editor (README D8: reproduce
   this dialog); the same applies to all callers here. No new decision.


**Decided 2026-12-21 (coordinator; design decisions delegated by the user):** recommendation
taken — Abyssal ignores a rename notification for an entry that is not listed (the original
appears to crash there; a crash is not behaviour to reproduce).
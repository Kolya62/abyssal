# Character editor, part 5: files panel, saving, loading, reset

Part 5 of the character editor spec (index: `docs/specs/character-editor/README.md`).
Target: game version 1.15.40.0, reference commit 0ff1b79. The Files panel: Save All,
saving a ragdoll or animation under another name, loading and deleting alternative
ragdoll and animation files, Reset, Recreate and Reload Textures; which files are
written, protection of vanilla files, variants and overrides, write guards, validation
and messages. How a document is written is `fields.md` §B; Create New Character and Copy
Character are `06-wizard.md`.

## Sources

- `C/Screens/CharacterEditor/CharacterEditorScreen.cs` (files panel, recreate, reset,
  reload textures)
- `S/Characters/Params/EditableParams.cs`, `CharacterParams.cs`,
  `Ragdoll/RagdollParams.cs`, `Animation/AnimationParams.cs` (save, save-as, reset, load
  by file name, folder lookup, file filtering)
- `S/Characters/Animation/Ragdoll.cs`, `S/Characters/Animation/AnimController.cs` (rebuild,
  joint/limb reset, loading an animation by file name)
- `S/Utils/SafeIO.cs` (write guard)
- `C/GUI/GUI.cs` (messages), `C/GUI/GUIMessageBox.cs` (dialogs)

---

## 1. Files panel layout

Bottom panel of the right area (`01-screen.md` §6.1), panel template of
`01-screen.md` §6.2 with absolute spacing 1. Children (relative sizes in the inner layout
group; B = (1.0, 0.04)):

| # | Element | Text key | Notes |
|---|---|---|---|
| 1 | title | `charactereditor.fileeditpanel` | `LargeFont`, (0.03, 0) |
| 2 | spacer | — | style-less, not focusable, B / 2 |
| 3 | button Save All | `editor.saveall` | colour `gui.Green`; §3 |
| 4 | spacer | — | B / 2 |
| 5 | button | `charactereditor.saveragdoll` | §4.1 |
| 6 | button | `charactereditor.loadragdoll` | §4.2 |
| 7 | button | `charactereditor.saveanimation` | §5.1 |
| 8 | button | `charactereditor.loadanimation` | §5.2 |
| 9 | spacer | — | B / 2 |
| 10 | button Reset | `charactereditor.resetbutton` | colour `gui.Red`; §6.1 |
| 11 | spacer | — | B / 2 |
| 12 | button | `charactereditor.createnewcharacter` | `06-wizard.md` §1 |
| 13 | button | `charactereditor.copycharacter` | tooltip `charactereditor.copycharactertooltip`; `06-wizard.md` §1 |

All button labels share the smallest auto-fit scale. Panel minimum height = (Σ children
minimum heights + spacing) × 1.2; toggle button on its left edge.

## 2. The documents in use

- **Character document**: the test species' character file (the prefab's file). When its
  root is `override`, the edited element is the override's first child and the wrapper is
  kept.
- **Ragdoll document**: the ragdoll the test character was built from (default lookup,
  `character-params.md` §4.1, or a file chosen with Load Ragdoll); its path is the file it
  was read from.
- **Animation documents**: the controller's current parameter set per type: Walk, Run,
  SwimSlow, SwimFast (+ Crouch for humanoids) when the ragdoll can walk, else SwimSlow and
  SwimFast (`character-params.md` §4.2; lazily loaded ones are loaded for saving).

Paths are the actual files read (resolved case-insensitively, `ARCHITECTURE.md` §6.3);
writes go to those exact paths.

## 3. Save All

1. **Vanilla protection** (README D2): if the test species' character file belongs to the
   vanilla package: top-centre message `charactereditor.cannoteditvanillacharacters` in
   `gui.Red`, `LargeFont`; nothing is written.
2. **Texture check**: unless the species is human, the ragdoll's `Texture` field,
   resolved against the character's package (`%ModDir%`), must be non-blank and an
   existing file; otherwise the console error `Invalid texture path: <texture>` (literal)
   and nothing is written.
3. **Character document** written (`fields.md` §B, mode P for the root and every
   sub-element), except for variants (§7.2). Message `charactereditor.charactersavedto`
   (`[path]` = the character file path), `gui.Green`, `Font`, lifetime 5 s.
4. **Ragdoll document** written; before writing, every part's "original state" (used by
   Reset without reload) becomes the current state. Message `charactereditor.ragdollsavedto`
   (`[path]`), `gui.Green`, `Font`, 5 s.
5. **Every animation document** written (no message).

Messages are queued and shown one at a time (`character-hud.md` §10.5); a message equal
to one already queued is dropped. A write refused by the guard (§7.1) prints its console
error; the original still shows the success message — Abyssal shows the success message
only for files actually written and a `gui.Red` message (Abyssal Fluent key, README D6 vi)
for each refused or skipped one.

## 4. Ragdoll files

### 4.1 Save Ragdoll (save as)

A message box (header `charactereditor.saveragdoll`, text `charactereditor.providefilename`
+ `: `, buttons `Cancel`, `Save`, relative size (0.5, 0.7)) with a text box (content
width × trunc(30 × ys), centred in the content) prefilled with the ragdoll's file name.
- Cancel: close.
- Save: vanilla protection as §3 step 1 (message, box closed, stop). Otherwise the ragdoll
  document is written to `<folder of the current ragdoll file>/<text>.xml` and from now on
  refers to that file (later Save All writes there); message
  `charactereditor.ragdollsavedto` in Green (the XNA colour, not `gui.Green`), `Font`;
  the ragdoll cache is cleared (`character-params.md` §4.3); params panel rebuilt; box
  closed. Abyssal refuses an empty name or one with characters invalid in file names (the
  text box flashes red; the original would write `.xml` or fail).
- The character file is not changed: unless the new name is the default one, the species
  keeps loading its default ragdoll next time; a non-default file is used only through Load
  Ragdoll.

### 4.2 Load Ragdoll

A message box (header `charactereditor.loadragdoll`, no text, buttons `Cancel`, `Load`,
`Delete`, relative size (0.5, 0.7)) with a list box (0.9, 0.6) anchored `TopCenter` that
plays the select sound. Entries: every file in the current ragdoll file's folder
(non-recursive, any extension); each a text block (1.0, 0.1), minimum height 30, text =
file name without extension shortened to the list width − 80 (ellipsis), tooltip = full
path. Order: Abyssal sorts by file name, ordinal, ignoring case (the original lists in the
file system's order, **UNVERIFIED** 1). An unreadable folder: localized console error
`charactereditor.couldntopendirectory` (`[folder]`).

- Delete starts disabled; selecting an entry enables it unless its name equals the current
  ragdoll's file name or the species' default ragdoll name (`<Species>DefaultRagdoll`,
  first letter upper-case). Delete with no selection closes the box. Otherwise a
  confirmation box (header `DeleteDialogLabel`, text `DeleteDialogQuestion` with `[file]`
  = path, buttons `Yes`, `Cancel`): Yes → the file is deleted, message
  `charactereditor.ragdolldeletedfrom` (`[file]`) in `gui.Red`, `Font` (failure: the
  localized console error `DeleteFileError` with `[file]`); the confirmation closes, the
  list is refilled, the selection cleared. Cancel closes the confirmation.
- Load (an entry must be selected; Abyssal ignores the click otherwise): the ragdoll is
  looked up for (species, base species, file name) with the normal lookup and cache
  (`character-params.md` §4.1), reloaded from disk; message
  `charactereditor.ragdollloadedfrom` (`[file]`) WhiteSmoke, `Font`; the test character is
  rebuilt with it (§6.2); centre-area controls rebuilt; box closed. It stays in use until
  the species is spawned again.

## 5. Animation files

### 5.1 Save Animation (save as)

A message box (header `charactereditor.saveanimation`, no text, buttons `Cancel`, `Save`,
(0.5, 0.7)) containing:
- a row (1.0, 0.1), minimum (350, 30): label (0.3, `CenterLeft`, minimum (250, 30))
  `charactereditor.providefilename` + `: ` and a text box (0.45, `CenterRight`, minimum
  (100, 30));
- a row (1.0, 0.1), minimum height 30: label (0.45, `CenterLeft`)
  `charactereditor.selectanimationtype` + `: ` and a drop-down (0.45, `CenterRight`, 4
  visible entries) listing `Walk`, `Run`, `SwimSlow`, `SwimFast`, `Crouch` (every type,
  whatever the species), initially the current type. Choosing a type puts that type's
  current file name (whitespace removed) into the text box (also done for the initial
  type).

Save: vanilla protection (message, close, stop); the species' parameter set for the
chosen type — none (e.g. Crouch for a fish) → nothing happens and the box stays open;
otherwise it is written to `<its folder>/<text>.xml` and refers to that file from now on;
message `charactereditor.animationoftypesavedto` (`[type]`, `[path]`) in Green, `Font`;
animation cache cleared; params panel rebuilt; box closed. Name validation as §4.1.

### 5.2 Load Animation

A message box (header `charactereditor.loadanimation`, buttons `Cancel`, `Load`,
`Delete`, (0.5, 0.7)) with a list box (0.9, 0.6) and a type row (0.9, 0.1), minimum
height 30, like §5.1 (label `charactereditor.selectanimationtype` + `: `, drop-down of the
five types, initially the current type). The list shows the files of the **current
animation's** folder that parse as XML and whose root (after an `override` wrapper) has
`animationtype` equal to the chosen type, sorted by full path ignoring case; entries as
§4.2. Changing the type refills the list. Folder errors as §4.2.
- Delete: enabled unless the selected file name equals the current animation's file name
  or the default name `<Species><CurrentType>` (the current type, not the chosen one —
  matches original). Flow as §4.2 with the message
  `charactereditor.animationoftypedeleted` (`[type]`, `[file]`), `gui.Red`.
- Load: the chosen type's parameter set is loaded for this character by file name
  (`character-params.md` §4.2; errors reported; types the controller lacks: console error
  for unimplemented types); on success it is reloaded from disk and the message
  `charactereditor.animationoftypeloaded` (`[type]`, `[file]` = file name) WhiteSmoke,
  `Font`; params panel rebuilt; box closed.

## 6. Reset, Recreate, Reload Textures

### 6.1 Reset

The character document, every animation document and the ragdoll document are reloaded
from disk (discarding unsaved edits, including added/removed sub-elements); live joints
and limbs re-read their parameters; then Recreate (§6.2); joint creation and limb drawing
end; GUI rebuilt. Histories are kept.

### 6.2 Recreate (button, F5, and internal uses)

1. The ragdoll's current values are written into its document (no file write).
2. The ragdoll is rebuilt from the document (or from another ragdoll document when
   loading, §4.2) (`ragdoll.md` §2.1).
3. Teleport to the spawn position (`01-screen.md` §3.2).
4. Sheet textures rebuilt; handles cleared; the selection is restored by identity (the
   same limb and joint parameter parts are selected again); params panel rebuilt.

The Recreate button additionally re-reads every limb's parameters afterwards (F5 does
not). Recreate is not stored in the history.

### 6.3 Reload Textures

Every limb's active sprite texture, the textures of its worn items and of its other
wearables are reloaded from disk; the sheet textures are rebuilt. (For editing the PNG in
another program.)

## 7. Where files go

### 7.1 Write guard

The original refuses to write a file inside the install's `Content/` folder, and files
with executable or library extensions (`.exe`, `.dll`, `.json`, `.pdb`, `.com`, `.scr`,
`.dylib`, `.so`, `.a`, `.app`, `.bat`, `.sh`) or existing executable files outside the
mod folders; a refusal prints the console error `Cannot write XML document to "<path>":
modifying the files in this folder/with this extension is not allowed.` and writes
nothing. Abyssal applies the same guard plus README D1 (by default only the local mods
folder and the Workshop mods folder are writable).

### 7.2 Variants

A character whose merged root carries `variantof` or `inherit` is a variant
(`character-params.md` §3): its **character file is never written** by Save All (the
original skips it silently and still reports success; README D6 vi). Its ragdoll and
animations come from the parent's folders unless the variant names its own folders
(`character-params.md` §3.2, §3.4), so Save All writes the **parent's** files — for a
vanilla parent those writes are refused by the guard. Abyssal reports each skipped or
refused file.

### 7.3 Missing elements

A character file without `health` shows default health fields in the panel (`04` §2);
the original fails when writing it. Abyssal writes no `health` element in that case
unless one of its fields was changed, then it appends one at the end of the root.

### 7.4 Backups (Abyssal)

Before overwriting or deleting any file, Abyssal copies it to
`~/.cache/abyssal/editor-backups/<date-time>/<path relative to the package folder>`
(Windows: the cache folder of `ARCHITECTURE.md` §6.2). Not shown in the UI. Part of
README D1.

## 8. Messages and errors (summary)

| Situation | Feedback |
|---|---|
| saving a vanilla character | message `charactereditor.cannoteditvanillacharacters`, red, `LargeFont` |
| non-human with a missing/blank texture | console `Invalid texture path: …` |
| file written | messages `charactersavedto`, `ragdollsavedto`, `animationoftypesavedto` |
| write refused | console guard error (+ Abyssal red message) |
| folder unreadable | console `charactereditor.couldntopendirectory` |
| delete failed | console `DeleteFileError` |
| file deleted | messages `ragdolldeletedfrom`, `animationoftypedeleted` (red) |
| file loaded | messages `ragdollloadedfrom`, `animationoftypeloaded` |
| loading a ragdoll/animation fails | the lookup's own errors (`character-params.md` §9) |

## Keyboard and mouse

F5 recreates (`01-screen.md` §10). Dialogs: Enter/Escape as `gui-layout.md` §10.10.

## Sounds

UI sounds: buttons and list selections `Select`, every top-centre message `UIMessage`
(`01-screen.md` §11).

## Abyssal notes

- Writing goes through one "character files writer" in `abyssal-content` that applies
  `fields.md` §B to the lossless documents, enforces §7.1 and README D1, and makes the
  backups (§7.4). Deleting goes through the same guard.
- After any write or delete the content registry's ragdoll and animation caches are
  invalidated for the species (`character-params.md` §4.3); the prefab registry itself is
  only reloaded by the wizard (`06-wizard.md` §6).

## Test plan

Unit: Save All on fixtures (vanilla refusal; blank texture error; variant skip with
report; override wrapper kept; missing `health`); save-as path change and cache
invalidation; Load Ragdoll list (sorting, delete enable rule, default-name protection);
Load Animation filter by `animationtype` and override roots; Reset restores disk state;
Recreate keeps the selection; write guard refusals (`Content/…`, `.dll`); backups made
before overwrite and delete.
Install (`#[ignore]`): Save All for a copied vanilla creature in a temp package (writer
on temp paths) and reload: parameters identical.

## UNVERIFIED

1. File order in the Load Ragdoll list (§4.2): open it in the original on Linux for a
   folder with `B.xml`, `a.xml`, `C.xml`.
2. Line breaks the original's editor writes on Linux (`fields.md` §B.4 assumes the
   platform line break as `save-format.md` §4.1): save a mod character in the original on
   Linux and inspect the bytes.

## Decisions for the user

README D1 (write locations, backups), D2 (vanilla protection), D6 vi (honest save
messages).

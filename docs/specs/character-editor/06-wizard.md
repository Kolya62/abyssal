# Character editor, part 6: Create New Character, Copy Character, file picker

Part 6 of the character editor spec (index: `docs/specs/character-editor/README.md`).
Target: game version 1.15.40.0, reference commit 0ff1b79. The two-page wizard that
creates a new species from a texture, the copy path that turns the current character into
a new species in a chosen package (the only way to "edit" a vanilla creature, README
D2), the in-game file picker used to choose the texture, creating a new local content
package, and the creation procedure with every file it writes. Scope decision: README
D3. Write locations: README D1.

## Sources

- `C/Screens/CharacterEditor/Wizard.cs` (pages, parsing, validation, colliders)
- `C/Screens/CharacterEditor/CharacterEditorScreen.cs` (entry buttons, copy preparation,
  creation procedure)
- `C/GUI/FileSelection.cs` (file picker; full spec `file-browser.md`), `C/GUI/GUI.cs` (enum/rectangle/vector rows)
- `C/ContentManagement/ContentPackage/ModProject.cs`,
  `C/ContentManagement/ContentPackageManager.cs` (writing `filelist.xml`, new local
  package)
- `S/Characters/Params/Ragdoll/RagdollParams.cs`, `Animation/AnimationParams.cs`
  (creating default files), `S/Prefabs/IImplementsVariants.cs` (merged variant element)
- `S/ContentManagement/ContentPath.cs` (`%ModDir%`, `%ModDir:<name>%`)

---

## 1. Entry

Both Files-panel buttons (`05-files.md` §1) first clear the view: the Character,
Ragdoll, Limbs, Joints, Animations, Spritesheet, Parameters, Skeleton and Damage
Modifiers ticks are turned off (no flash). Then:
- **Create New Character**: the wizard opens page 1 (§2) with its current state (fresh
  after a reset: no name, not humanoid, can enter submarines, cannot walk, no package).
- **Copy Character**: the current character, ragdoll and animation documents have their
  values written into the documents (no files written); the wizard enters **copy mode**
  with these as sources and takes: name = the species, humanoid = the character's
  `Humanoid`, can enter submarines and can walk = the ragdoll's values, texture path =
  the ragdoll's `Texture`, or, when that is empty and the species is not human, the first
  limb's sprite `texture`. Then page 1.

While a wizard page is open the editor does not update (`01-screen.md` §1). The wizard
state is discarded by Cancel, after a creation, and by the editor state reset.

## 2. Page 1: character

A message box: header `charactereditor.createnewcharacter` in `LargeFont`; buttons
`Cancel` and `Next` (copy mode: `Create`), the button row placed below the content;
relative size (0.65, 0.9). Content: child anchor `TopCenter`, spacing 20, holding one
frame of (content width − trunc(40 × xs)) × (content height − trunc(50 × ys)), centred,
colour (20, 20, 20), not focusable, with a vertical layout group (0.99, 1.0), centred,
spacing 2, of seven rows. Each row is a frame (group width × 30 px, not scaled; row 7: 60
px), colour grey × 0.25, grown to its tallest child's minimum height; label = text block
(0.3, 1) `CenterLeft`; control = (0.7, 1) `CenterRight`.

| Row | Label key | Control |
|---|---|---|
| 1 | `Name` | text box prefilled with the name or `charactereditor.defaultname`; white caret. Name := the text with all whitespace removed and the first letter upper-cased; every change updates the paths (§2.1) |
| 2 | `charactereditor.ishumanoid` | tick box (no text); disabled in copy mode (label colour × 0.6) |
| 3 | `charactereditor.canentersubmarines` | tick box: on = `True`, off = `False` (`Partial` is not offered); disabled in copy mode |
| 4 | `charactereditor.canwalk` | tick box; disabled in copy mode |
| 5 | `charactereditor.configfileoutput` | text box with the config path; typing sets it |
| 6 | `charactereditor.texturepath` | a container (0.7, 1): text box (0.7 of it) with the texture path — typing sets it and stops automatic texture updates — and right of it a button `charactereditor.selecttexture` (style `GUIButtonSmall`, the remaining 0.3) opening the file picker (§5) |
| 7 | `ContentPackage` | a container (0.7, 1): a drop-down (1.0, 0.5) `TopRight` of every enabled package except vanilla (text = name, tooltip = its `filelist.xml` path), first entry selected initially; choosing one sets the target package, re-enables automatic texture updates unless a texture was picked or in copy mode, and updates the paths. Below it a text box (0.7, 0.5) `BottomLeft` prefilled with `charactereditor.newcontentpackage` in the text colour × 0.6 (focusing clears it; typing restores the colour and enables the button) and right of it the button `CreateNew` (style `GUIButtonSmall`, initially disabled): §7.2 |

### 2.1 Paths

Base = `%ModDir%/Characters/<Name>/<Name>`. Config path := base + `.xml` (shown in row
5). With automatic texture updates on (not copy mode, no texture typed or picked):
texture path := base + `.png` (row 6).

### 2.2 Buttons

- **Cancel**: the wizard is discarded.
- **Next / Create**, checks in order (each failure stops):
  1. No package selected → the package drop-down flashes.
  2. Blank name → the name box flashes.
  3. The texture path is resolved against the selected package (`%ModDir%`). Unless the
     copy source is the human species, the file must exist, else the top-centre message
     `charactereditor.texturedoesnotexist` in `gui.Red` and the texture box flashes.
  4. The resolved file name must end with `.png` (any case), else message `WrongFileType`
     in `gui.Red` and the texture box flashes (JPEG picks fail here).
  5. Name = the human species and not copy mode → a copy is forced: if the test
     character is not human, the human species is spawned; then Copy Character's
     preparation (§1) runs and the wizard continues in copy mode.
  6. Copy mode: the source ragdoll's `Texture` := the **resolved** texture path, its
     `CanEnterSubmarine` and `CanWalk` := the wizard's values, written into the ragdoll
     document; then the creation (§6) with the source ragdoll element, the source
     character element and the source animations. (The resolved path loses `%ModDir%`;
     README D6 v: Abyssal keeps the `%ModDir%` form when the file lies in the target
     package.)
  7. Otherwise page 2 (§3).

## 3. Page 2: ragdoll (new characters only)

A message box: header `charactereditor.defineragdoll` in `LargeFont`; buttons `Previous`
and `Create`; relative size (0.65, 1.0). Content: child anchor `TopCenter`, spacing
trunc(20 × g). e = trunc(40 × g). One frame of (content width − trunc(80 × xs)) ×
(content height − trunc(200 × ys)), centred, colour (20, 20, 20), with a vertical layout
group (1.0, 0.9) `TopCenter`, child anchor `TopCenter`, stretch, relative spacing 0.02:

1. **Limbs header** (1.0, 0.05), style-less, a horizontal group (stretch, relative
   spacing 0.02, children `CenterLeft`): text `charactereditor.limbs` (`SubHeadingFont`,
   0.2); a `GUIMinusButton` (0.8, height-based square) removing the last limb entry; a
   `GUIPlusButton` adding one entry (§3.1) with id = entry count, type Torso for the first
   entry, Head for the second, else None, rectangle (0, 100 × count, 100, 100); an input
   group (0.5, horizontal, stretch, relative spacing 0.01) of four cells (0.22, minimum
   (50, 0), maximum (150, 50)) — left to right X, Y, W, H — each a `SmallFont` letter (0.3)
   and an integer input (0.7): X and Y = columns and rows (1–100, initially 1), W and H =
   cell size (0–999, initially 100); a button `charactereditor.addmultiplelimbsbutton`
   (0.15) adding X × Y entries (§3.2). Row minimum height = tallest child.
2. **Limb list**: list box (1.0, 0.45), select sound.
3. Spacer (1.0, 0.05).
4. **Joints header** (1.0, 0.05): text `charactereditor.joints` (`SubHeadingFont`, 0.2);
   a style-less frame (0.5, 1) at relative x 0.15 with a `GUIMinusButton` (square of the
   frame height) removing the last joint entry and a `GUIPlusButton` (same size, x offset
   = minus width + 10) adding a joint entry (limb 1 = 0, limb 2 = 1, anchors (0, 0), no
   name).
5. **Joint list**: list box (1.0, 0.45), select sound.

Initial entries (when the limb list is empty on opening): humanoid → a 2 × 6 grid (§3.2)
then a 13th entry of type Waist with rectangle (X input value (1), 100 × 12 / 2 = 600,
W, H); non-humanoid → a 1 × 2 grid.

### 3.1 Limb entry

A frame (list width × (5 e + 40)), grey × 0.25, not focusable, with a vertical group
(spacing 16) of rows e high:
- title (`SubHeadingFont`): the name, or the id when the name is blank (kept in sync);
- `charactereditor.id` (0.5) + integer input (0.5, `TopRight`) 0–255, value = id;
- `Name` (0.5) + text box (0.5);
- limb type: label `charactereditor.limbtype` (0.6) + drop-down (0.4) of all limb types
  (`fields.md` §C), `Font`;
- source rectangle: label `charactereditor.sourcerectangle` (0.2) + a group (0.8,
  `TopRight`, children `CenterRight`, stretch, relative spacing 0.01) of four cells X, Y,
  W, H (0.22, minimum (50, 0), maximum (150, 50)): letter (0.3) + integer input (0.7)
  0–9999.

### 3.2 Grid of limbs

For column i = 0…X−1 and, inside, row j = 0…Y−1: an entry with id = entry count,
rectangle (i × W, j × H, W, H) and a type by entry count: 0 Torso, 1 Head; for humanoids
2 LeftArm, 3 LeftHand, 4 RightArm, 5 RightHand, 6 LeftThigh, 7 LeftLeg, 8 LeftFoot,
9 RightThigh, 10 RightLeg, 11 RightFoot, 12 Waist; otherwise None.

### 3.3 Joint entry

A frame (list width × (6 e + 40)), grey × 0.25, vertical group spacing 2: title
(`SubHeadingFont`) = the name, or `charactereditor.joint` + ` <limb 1> - <limb 2>` when
blank (kept in sync); `Name` + text box; `charactereditor.limbwithindex` (`[index]` = 1)
+ integer input 0–255; the same for 2; `charactereditor.limbwithindexanchor`
(`[index]` = 1) + a vector row (label 0.4, inputs 0.6, X and Y, two decimals); the same
for anchor 2.

### 3.4 Buttons

- **Previous**: back to page 1 (all state kept).
- **Create**:
  1. Limb elements from the entries in list order (§3.5). Duplicate ids crash the
     original; Abyssal shows a `gui.Red` message (Abyssal Fluent key) and stops (README
     D6 ii).
  2. Main limb = the first entry typed Torso, else the first Head; none → message
     `charactereditor.missingtorsoorhead`, `gui.Red`.
  3. Humanoid: exactly one entry each of LeftArm, LeftHand, RightArm, RightHand, Waist,
     LeftThigh, LeftLeg, LeftFoot, RightThigh, RightLeg, RightFoot (checked in this
     order); the first failing type T → message `charactereditor.missinglimbtype` with
     `[limbtype]` = T with spaces before capitals ("Left Arm"), `gui.Red`.
  4. Colliders (§3.6), ragdoll element (§3.7), then the creation (§6) with no character
     element and no animations.

### 3.5 Elements built from the entries

- Limb: `limb` with attributes in this order `id`, `name` (may be empty), `type` (member
  name), `height` = trunc(H × 0.85), `width` = trunc(W × 0.85), `notes` = empty, and a
  child `sprite` with `texture` = empty and `sourcerect` = `x, y, w, h`.
- Joint: `joint` with `name`, `limb1`, `limb2`, `limb1anchor`, `limb2anchor` (`x, y`, two
  decimals each, invariant).

### 3.6 Colliders from the main limb

Read from the main limb element: r = `radius`, h = `height`, w = `width` as integers (−1
when missing; wizard limbs never have a radius). Collider height c = −1 initially.
- r = −1: if w = h: r = w / 2, c = w − 2r; else if h > w: r = w / 2, c = h − 2r; else
  r = h / 2, c = w − 2r (integer division); then r = max(r, 1).
- else if h > −1 or w > −1: c = max(w, h).

First collider: `radius` = r, plus, when c > −1, max(c, 1) as `height` when h > w, else
as `width`. Humanoids get a second collider (for crouching): `radius` = r, plus 0.75 ×
max(c, 1) (float text, `save-format.md` §4.3 path X) as `height`/`width` by the same rule.

### 3.7 The ragdoll element

Root `Ragdoll` with `type` = name, `texture` = the texture path as entered (e.g.
`%ModDir%/Characters/<Name>/<Name>.png`), `canentersubmarine` = `True`/`False`,
`canwalk` = `true`/`false`; children: the colliders, the limb elements (entry order), the
joint elements.

## 4. After creation

On success: message `charactereditor.charactercreated` (`[name]`) in `gui.Green`, `Font`;
the wizard is discarded. On failure the wizard is discarded as well (the original
continues to the editor without the new species).

## 5. File picker

The original's in-game file browser, shared with the sub editor and the Workshop publish
tab (README D8: reproduced). Layout, drive list, folder rules, listing, filter and file
types, live updates, mouse and keyboard, the returned path, platform differences and
sounds: `file-browser.md`. The wizard does not set the folder before opening, so the
dialog opens in the folder it showed last (the install folder on first use,
`file-browser.md` §2). The dialog is drawn **above** the wizard's message box
(`file-browser.md` §3).

### 5.1 Picking a texture (wizard)

Filters: `PNG` (`*.png`, selected), `JPEG` (`*.jpg, *.jpeg`), `All files` (`*.*`)
(names are literals). For a picked file:
- its path relative to the game folder; if it lies in `LocalMods/<folder>/`: when
  `<folder>` is the folder of the package chosen in row 7 → `%ModDir%/<rest>`, otherwise
  `%ModDir:<folder>%/<rest>` (`content-packages.md` `%ModDir:`; the original puts the
  folder name where a package name is expected — matches only when they are equal);
- if it lies outside the game folder (the relative path starts with `..` or is on another
  drive): it is copied (an existing file is not overwritten) into the config path's folder
  and that path is used. The original uses the config folder text literally, creating a
  folder named `%ModDir%` in the game folder (README D6 iii); Abyssal resolves `%ModDir%`
  to the chosen package's folder for the copy and writes `%ModDir%/…`;
- the texture box shows the path (with `/`) and automatic texture updates stop.

## 6. The creation procedure

Inputs: name N, main folder M = the folder part of the config path (the config file name
is always `<N>.xml`, whatever was typed), humanoid flag, package P, a ragdoll element,
optionally a character element and animation documents (copy mode).

1. P missing → the last enabled non-vanilla package; none → the localized console error
   `charactereditor.nocontentpackageselected`, stop. P is the vanilla package → message
   `charactereditor.cannoteditvanillacharacters` (`gui.Red`, `LargeFont`), stop.
2. P not enabled → enable it and save the settings (Abyssal: its own `config.toml`
   package list, never `config_player.xml`).
3. Config path C = M + `/<N>.xml` (with `/`).
4. If a loaded character element has `speciesname` = N (any package): the species list is
   recomputed; if C does not exist yet, the new document will be wrapped in `override`
   (overriding the other definition); if C exists it is overwritten.
5. Character element:
   - **new**: `Character` with `speciesname` = N, `humanoid` = `true`/`false`, children
     `ragdolls` (`folder` = M + `/Ragdolls/`), `animations` (`folder` = M +
     `/Animations/`), an empty `health` and an empty `ai`;
   - **copy**: the source element (the merged element for a variant source,
     `content-packages.md` §5.3 — it keeps the variant link, so the copy is still a
     variant of the same parent; **UNVERIFIED** 1), with `speciesname` and `humanoid`
     replaced only if present; a `ragdolls` child is added with the new folder when
     missing, replaced when it names a folder other than empty/`default`, otherwise kept;
     the same for `animations`.
6. The document (with the `override` wrapper when step 4 says so) is written to C
   resolved against P, folders created, **with** the XML declaration.
7. P's `filelist.xml` is rewritten (§7.1) with a `Character file="<C>"` entry added (not
   twice); then P is reloaded. A reload failure crashes the original; Abyssal reports it
   and stops. Console message `charactereditor.contentpackagesaved` (`[path]` = P's
   `filelist.xml`).
8. Ragdoll caches cleared. The ragdoll document = the given element, its root
   normalised (`fields.md` §B.1 mode P on the root only: e.g. `canwalk="true"` is removed
   as a default, `texture` is rewritten as `Texture` at the end) and written to
   `<ragdoll folder of N>/<N>DefaultRagdoll.xml` (`character-params.md` §4.1, the folder
   from the reloaded prefab), then read back as N's default ragdoll.
9. Animation caches cleared; folder = N's animation folder (`character-params.md` §4.2),
   created if missing:
   - **copy**: each source animation document: its root gets `type` = N and is renamed
     `<N><Type>`; written as `<folder>/<N><Type>.xml` with the XML declaration, otherwise
     unchanged;
   - **new**: for each type N needs — Walk and Run when the ragdoll can walk, Crouch when
     it can walk and is humanoid, SwimSlow and SwimFast always — a document with root
     `<N><Type>` and only `animationtype` = the type, normalised (mode P; Run also gets
     its three climb attributes, `fields.md` §B.1), written without declaration, read
     back.
10. N is added to the visible species list.
11. N is spawned with the new ragdoll (`01-screen.md` §5.2); Limb Pair Editing off;
    Limbs mode on (no flash); Adjust Collider on; Lock Sprite Origin off; the first limb
    selected.

### 6.1 Existing species prompt

Before §6, when a species N already exists: a message box without header, type
`Warning`, text `charactereditor.existingcharacterfoundreplaceverification` when P
already has a character file named `<N>` (file name without extension, compared ignoring
case) else `charactereditor.existingcharacterfoundoverrideverification`, buttons `Yes`,
`No`; it is a verification prompt (Escape closes it). Yes → §6, then §4. No → the prompt
closes and the wizard page stays.

## 7. Packages

### 7.1 Rewriting `filelist.xml`

The package's file list is rebuilt from the loaded package and written (shared rules
with `sub-editor/06-saving.md`; `content-packages.md` §1): root `contentpackage` with,
in order, `name`; `modversion` = the old one incremented (§7.3), omitted when empty;
`corepackage` = `False`; `steamworkshopid` when the package has a Workshop id;
`gameversion` = the running game version (Abyssal: the target version, 1.15.40.0);
`altnames` (joined by `,`) when any; `AccentColor` = the package's accent colour in the
original's colour text form (**UNVERIFIED** 2); `steamappid` when set. Adding a file
**drops** `expectedhash` and `installtime`. Children: dependencies, file groups with their
conditionals, then files, each `<Type file="<path as written>"/>` (type = content type
name, e.g. `Character`). Written with the XML declaration.

### 7.2 New local package (`CreateNew`)

- Blank name → the text box flashes. A package with the same name (ignoring case) among
  all installed packages → a `Warning` message box with the text
  `charactereditor.contentpackagenameinuse` (fallback key `leveleditorlevelobjnametaken`).
- Otherwise: a package named by the text (characters invalid in file names removed) is
  written as `LocalMods/<name, invalid characters removed, trailing dots and spaces
  trimmed>/filelist.xml` with only the root attributes of §7.1 (modversion `1.0.0`, no
  files); the package list is refreshed, the package enabled and selected in the
  drop-down; the text box is cleared. README D1 applies (`LocalMods` is inside the
  install).

### 7.3 Mod version increment

The run of digits at the end of the version text — never including its first character —
is parsed as an integer and replaced by that value + 1; when there is no such run (the
last character is not a digit, or the text has one character) the text stays unchanged;
a blank text stays blank. Examples: `1.0.0` → `1.0.1`, `1.0.9` → `1.0.10`, `v12` →
`v13`, `19` → `110` (only the `9` is counted; matches original), `5` → `5`, `1.0a` →
`1.0a`.

---

## Keyboard and mouse

Message box conventions (`gui-layout.md` §10.10); text boxes take focus. While a page is
open no editor keys work (the editor does not update). Escape closes verification prompts
(`01-screen.md` §2.3).

## Sounds

UI sounds of the components; messages `UIMessage` (`01-screen.md` §11).

## Abyssal notes

- All writes go through the character files writer (`05-files.md` Abyssal notes) and the
  write locations of README D1; the new package's folder name and every path pass through
  the case-insensitive resolver when they already exist.
- Package reload after step 7 uses the content system's package reload (registry rebuilt
  from reports, `content-packages.md`); the species must be spawnable right after.

## Test plan

Unit (fixtures, temp folders): page-1 checks in order (package, name, texture existence
except human copies, `.png` suffix); name processing; path updates and the automatic
texture flag; grid types for humanoid (2 × 6 + Waist at y 600) and fish (1 × 2); limb and
joint element texts (§3.5); collider rules for (w, h) = (100, 100), (60, 140), (140, 60),
(1, 1), humanoid second collider 0.75 ×; ragdoll root text and its normalisation (§6
step 8); new animation documents (Run with climb attributes); copy: speciesname/humanoid
replacement only when present, `ragdolls`/`animations` folder rules, animation renaming
and `type`; override wrapping when the species exists elsewhere; `filelist.xml` rewrite
(entry added once, hash and install time dropped, mod version incremented per §7.3);
new package folder naming; picker path relativisation (`%ModDir%`, `%ModDir:<folder>%`,
outside-copy into the resolved folder); the picker itself: `file-browser.md` test plan.
Golden files: README test 3.

## UNVERIFIED

1. A copy of a variant keeps the variant link (§6 step 5): copy Mudraptor_veteran in the
   original and open the written character file.
2. `AccentColor` text written into `filelist.xml` (§7.1) and whether the game warns when
   reading it back: create a package with `CreateNew` in the original and inspect it.
3. Duplicate limb ids crash the original (§3.4): create two limb entries with id 0.
4. The external-texture copy into a literal `%ModDir%` folder (§5.1): pick a PNG from
   the desktop in the original and look for `<install>/%ModDir%/`.

## Decisions for the user

README D1 (writes into `LocalMods`), D3 (scope), D6 ii, iii, v (wizard bugs), D8 (file
picker).

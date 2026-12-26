# Character editor (behaviour spec, index)

Target: game version 1.15.40.0, reference commit 0ff1b79. The character editor is the
original's built-in tool for viewing and changing a species' **character file**, its
**ragdoll file** and its **animation files** on a live test character: it spawns the
character in a small test room, lets the user switch animations, freeze the simulation,
drag limbs, joints, sprite rectangles and animation targets with on-screen handles, edit
every parameter in a side panel, save the files back into a content package, load and
delete alternative ragdoll/animation files, and create new characters (from scratch with
a wizard, or as a copy of the current one). This index lists the parts, the terms they
share, the implementation order, the cross-part test plan, the decisions for the user and
the ledger notes. Roadmap phase 8 ("Editors and extras"), pulled forward by the user.

**Not repeated here** (owned elsewhere, linked from the parts):

- What every field means and how it is read, file lookup, variants, caches:
  `character-params.md`. Bodies, joints, colliders, rebuilding: `ragdoll.md`. How the
  controller uses animation fields, the test pose: `animation.md` (§3.3 forced type,
  §12.4 test pose). Limb health and damage modifiers: `character-health.md` §5.5.1.
  Attacks: `attacks-and-explosions.md` §2. Character drawing, sprites, deformations:
  `character-rendering.md`. Character sounds and footsteps: `world-audio.md` §8.
- GUI components (rect transforms, layout groups, buttons, tick boxes, sliders, list
  boxes, drop-downs, text boxes, message boxes, tooltips, UI sounds): `gui-layout.md`;
  number input: `campaign-setup.md` §5.4; GUI scale: `ui-style.md` §3; top-centre
  messages: `character-hud.md` §10.5; world indicator primitive: `character-hud.md` §11.1.
- Entry from the main menu: `main-menu.md` §5.2. Pause menu, Escape handling and pausing:
  `game-loop.md` §1.3–§1.4, `round-flow.md` §14.3. Camera zoom: `camera.md` §3.1.
  Content packages, `filelist.xml`, `%ModDir%`, overrides: `content-packages.md`.
  Lossless XML and value text: `save-format.md` §4.1, §4.3, §12.3–§12.4.
  Console commands `editcharacters`, `showmonsters`, `hidemonsters`: `debug-console.md`.
- The sub editor (written in parallel, `docs/specs/sub-editor/`) shares the generic
  property-panel component (`sub-editor/03-properties.md`), the in-game file picker and
  the package/`filelist.xml` writing (`sub-editor/06-saving.md`). Where both describe
  the same component they must agree; implement each once.

Path abbreviations used in all parts: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `L/` =
`Libraries/BarotraumaLibs/BarotraumaCore/`.

## Status (Abyssal, 2026-12-26; decisions in ADR 0039)

Built: the test room with an endless floor, every species with its animations, the five modes with their parameters (all fields of
`fields.md`), adding and removing parts, the sheet with the handles of a limb, selecting limbs on the sheet and on the body,
nudging, joints with their ends and limits, colliders, skeleton, armour, pull points, pairs of limbs, undo and redo, deleting and duplicating
limbs, Save All, Reset, Recreate, Reload Textures, Copy Character.

Different on purpose:

- The body has a changed value 0.35 s after the last change, or when a handle is let go, not only after F5 (`04` §6).
- Undo goes over every change of every file in one list, structure edits too (`01` §9 has two lists that leave those out).
- The sheet begins beside the panels at the left and is never larger than the room between them and the parameters (`02` §2.3).
- A limit's handle points to where the second limb would lie at that limit (`02` §6.4 draws an angle from the top).
- Swimmers are high above the floor (`01` §3.3 lets them fall through it).
- The zoom at the beginning shows the whole body; every species is listed (D5 b).
- D1 (b): only Abyssal's own folder is written. D4 (c): titles are the names of the elements, there are no descriptions.

Not built: the wizard for a character from nothing (`06` §3), drawing limbs and creating joints with the mouse (`02` §10, §11), sprite
orientation handle (`02` §5), scale sliders (`02` §7.2; the values are in the panel), handles for animations (`03` §2 to §4), the test
pose, loading and saving ragdolls and animations under other names (`05` §4, §5), jobs and worn items of people, the background
colour, sounds of steps. The original has never opened a file written here (README test 5).

## Parts

| File | Content |
|---|---|
| `01-screen.md` | Entering and leaving, the test environment (test room, endless floor, water by animation, physics loop, freeze, camera), screen layout (left, right and centre areas, sliding panels), character and job selection, edit modes and view toggles, options, overlays and draw order, snapshot history (undo/redo), master keyboard table, sounds and music |
| `02-ragdoll-editing.md` | Handles (widget primitives), the sprite-sheet view, limb selection and editing (source rectangle, origin, size, sprite orientation, collider adjustment, nudging), joints (selection, anchors, limits), IK targets, ragdoll scale sliders, limb pair editing, creating, duplicating and deleting limbs and joints |
| `03-animation-editing.md` | Animation selection, the animation handles (speeds, head/torso position and angle, step size, foot/tail angles, hand movement, swim waves), test pose, auto move, follow cursor |
| `04-params-panel.md` | The parameter panel: what it lists per mode, the generic field controls, labels and tooltips, add/remove buttons for sub-elements, how panel and handle edits reach the files and the test character |
| `05-files.md` | Files panel: Save All, save/load/delete ragdoll and animation files, reset, reload textures, recreate; where files go, vanilla protection, variants and overrides, validation and errors |
| `06-wizard.md` | Create New Character and Copy Character: the two wizard pages, the in-game file picker, creating a new content package, the character creation procedure and the files it writes |
| `fields.md` | Appendix: every editable field per XML element (default, editor range, decimals, write mode), the write rules (modes P/E/F, attribute names and order, value text, document format), enum lists, animation panel order |

## Terms (used in all parts)

- **Test character**: the one character the editor spawns and controls. **Species**: its
  character prefab identifier (`character-params.md` §1.1).
- **Character document / ragdoll document / animation documents**: the in-memory,
  editable XML documents the test character's parameters come from (one ragdoll document,
  one per animation type the species uses). Edits change both the field value and, on
  write, the document (`fields.md` §B).
- **Params panel**: the right-hand scrolling panel of `04-params-panel.md`.
- **Handle**: an on-screen draggable control drawn over the world or the sprite sheet
  (`02-ragdoll-editing.md` §1).
- **Snapshot history**: undo/redo stacks of document copies (`01-screen.md` §9).
- **Sheet**: the sprite-sheet view (`02-ragdoll-editing.md` §2).
- **g, xs, ys**: GUI scale, x scale, y scale (`ui-style.md` §3). "×g" after a pixel size
  means multiplied and truncated per axis (`gui-layout.md` §1).
- **`01`–`06`** in the parts abbreviate the part files (`02` §4 = `02-ragdoll-editing.md` §4).
- **Colour × f** multiplies only alpha (`gui-layout.md` §1). Named colours: XNA names;
  `gui.Red`/`gui.Green` = the style colours `Red`/`Green`.

## Implementation order (phases)

Each phase ends with its tests and builds on the previous one. Abyssal-internal design
(threads, crates, data flow) needs an **ADR before code**: proposed ADR "Editor sessions"
— the client thread owns the editor GUI and the editable documents; the simulation
thread owns a separate editor test world (`abyssal-sim`) and receives commands (spawn
species/job, forced animation, apply changed parameter sets, rebuild ragdoll, teleport,
freeze, set joint anchor/limit, set pull target); the renderer receives snapshots as
usual (`ARCHITECTURE.md` §3–§4). Documents and the writer live in `abyssal-content`
(using `abyssal-xml` lossless documents); screens in `abyssal-ui`; no new crate needed.

1. **Viewer** (`01-screen.md` all but §9; `03-animation-editing.md` §1, §5): enter/leave,
   test room with endless floor, character/job selection, animation selection, freeze,
   options, camera, overlays (skeleton, colliders, damage modifiers, mouth), sheet view
   read-only, total mass, sliding panels, keyboard toggles, music and UI sounds.
2. **Documents and writer** (`fields.md` §B; `05-files.md` §1–§3, §6–§8): editable
   documents for the three file kinds with write modes P/E/F, Save All, vanilla
   protection, variant rule, Reset, Recreate, Reload Textures. Round-trip tests.
3. **Params panel** (`04-params-panel.md`): field controls, per-mode contents, add/remove
   sub-elements, live vs rebuild application.
4. **Ragdoll handles** (`02-ragdoll-editing.md` §1–§8): selection, sheet handles, origin,
   nudging, collider adjustment, joints (anchors, limits, copy settings), IK, scale
   sliders, sprite orientation, limb pair editing; snapshot history (`01-screen.md` §9).
5. **Animation handles** (`03-animation-editing.md` §2–§4).
6. **Structure edits** (`02-ragdoll-editing.md` §9–§11): create/duplicate/delete limbs,
   create joints. File panel extras (`05-files.md` §4–§5): save/load/delete ragdoll and
   animation files.
7. **Wizard and copy** (`06-wizard.md`) with the in-game file picker and package
   creation — needs decision D1 (and D3 for scope).

## Test plan (cross-part)

Hand-written fixtures only (no install files in the repo): a minimal species package
(`filelist.xml`, character file with `ragdolls`/`animations` folders, a 3-limb fish
ragdoll with two joints and an `attack`/`damagemodifier`/`sound`/`lightsource`, Walk,
Run (without climb attributes), SwimSlow, SwimFast files with a comment and an unknown
attribute), a humanoid fixture with the 13 humanoid limb types, a variant fixture, an
`override`-rooted file.

Unit tests (per part, listed there) plus these cross-part checks:

1. **Round trip without edits**: load every fixture document, write it, read it back with
   `abyssal-content`'s character loader → identical parameters; comments, unknown
   attributes and child elements preserved; written attribute casing and order follow
   `fields.md` §B.2.
2. **Golden writes**: for each write mode one fixture edit with a hand-written expected
   file (byte-exact except the platform line break).
3. **Wizard golden files**: new fish, new humanoid, copy of the fixture → expected
   character, ragdoll, animation and `filelist.xml` texts (`06-wizard.md` §9).
4. **Install round trip** (`#[ignore]`, `ABYSSAL_GAME_DIR`): for every vanilla and DLC
   species, load the three document kinds, write them to a temp folder unchanged, reload
   with Abyssal's loader → identical parameters; also compare against the original's
   values for limb masses of `character-params.md` §7.
5. **Original loads Abyssal's files** (parity, manual until the parity probe exists):
   copy a vanilla creature and a human with Abyssal's wizard into a local mod, edit a
   limb rect, a joint limit, an animation speed and an attack, Save All; enable the mod
   in the original, open its character editor, spawn the copies: no console errors,
   edits visible. Reverse: a mod made with the original's editor loads in Abyssal with
   no errors and identical parameters.
6. **Screenshot parity**: editor layout at 1920×1080 (HUD scale 1) with Human selected in
   each of the five modes, sheet shown, params panel shown, against screenshots of the
   original (to be captured; `01-screen.md` UNVERIFIED 4).

## UNVERIFIED (collected; details and exact checks in the parts)

`01-screen.md` §UNVERIFIED 1–5 (Escape behaviour, species order, light toggle look,
layout pixels, clicks on the hidden sheet area), `02-ragdoll-editing.md` 1–2 (drag speeds,
inactive worn item quirk), `03-animation-editing.md` 1–2 (swim forward vector, fish wave
geometry), `04-params-panel.md` 1–2 (empty title rows, live vs rebuild per field),
`05-files.md` 1–2 (load-list order, line breaks written on Linux), `06-wizard.md` 1–4
(copy of a variant, `AccentColor` text, duplicate ids crash, external texture copy),
`fields.md` §D (panel field order).

## Decisions for the user

D1. **Where the editor may write.** The original saves characters into the content
package's own folder: local mods live in `<install>/LocalMods/`, Workshop mods in the
user data folder, and the wizard creates new packages in `LocalMods/`. AGENTS.md §5 says
Abyssal never writes into the game install. Options: (a) allow writes **only** under
`<install>/LocalMods/` (the player's own mods, never game files) and under the Workshop
mods folder, with an ADR and an AGENTS.md amendment; (b) Abyssal keeps its own local-mods
folder (`~/.local/share/abyssal/LocalMods`) that only Abyssal loads, plus an "export to
the game's LocalMods" action; (c) read-only editor (no saving). **Recommended (a)**: it
is the only way files made in Abyssal load in the original without manual copying; the
same question arises for the sub editor (`sub-editor/06-saving.md`) — decide once for
both. Under (a) Abyssal also keeps a backup of every file it overwrites in its cache
folder (`05-files.md` §7.4).

D2. **Vanilla protection.** The original's release build refuses to save characters
whose file belongs to the vanilla package (debug builds allow it). Recommended: same as
release (refuse; no bypass). Under any D1 option Abyssal can never write into `Content/`.

D3. **Scope of the creation tools.** Options: (a) implement Create New Character and
Copy Character (phase 7); (b) only Copy Character (editing vanilla creatures is only
possible through a copy, D2), defer the from-scratch wizard; (c) neither. Recommended (a)
— both are one dialog family and share the procedure of `06-wizard.md` §6.

D4. **Texts that exist only as English literals in the original's code**: field
descriptions (tooltips, ~350), panel block titles (`Health`, `AI`, `Target`, `Sound`,
`Inventory`, `Item`, `Attack`, `Damage Modifier`, `Light Source`, `Light Texture`,
`Sprite`, `Decorative Sprite`, `Deformation (<type>)`, `Character Config File`, section
headers `Legs`, `Arms`, …), and a few literals (`None` in the job list, console error
texts). Field labels are derived from attribute names (data) and need nothing. Options:
(a) Abyssal Fluent keys in our own words for titles and headers, and descriptions read at
runtime from the player's installed assembly by stored hashes (ADR 0018 mechanism,
English only, harmless fallback: no tooltip); (b) Fluent for everything (titles +
~350 descriptions in our own words, 13 languages with `# review` drafts); (c) Fluent
titles, no descriptions. Recommended (a).

D5. **Creature unlock list.** The original hides vanilla monsters the player has not
met yet (from `creature_metrics.xml` in the game's working folder, i.e. the install).
Abyssal has no encounter tracking yet. Options: (a) Abyssal keeps its own
`creature_metrics.xml`-format file in `~/.local/share/abyssal/`, imported once from the
install's file (read-only), updated by encounters when gameplay exists and by
`showmonsters`/`hidemonsters`; (b) always show every species. Recommended (a) — same
behaviour, no install writes.

D6. **Original bugs found** (`01`–`06` mark each "D6"): (i) undo of an animation that
never got a snapshot crashes the original; (ii) duplicate limb ids in the wizard crash
it; (iii) a texture picked from outside the game folder is copied into a folder literally
named `%ModDir%` and the path then does not resolve; (iv) the position handle tooltip
shows the raw `[coordinates]` placeholder; (v) a copied character's texture path is
written resolved (`LocalMods/<mod>/…`) instead of `%ModDir%/…`, which breaks when the mod
is moved or published; (vi) saving a variant character silently skips the character file
but still reports "saved"; (vii) a failing human spawn throws (crash). Options: (a) fix
all seven (no crash, correct paths, honest messages) since none changes file formats
read by the original; (b) reproduce all. Recommended (a), consistent with the standing
"no cosmetic original bugs" rule of the debug console decisions.

D7. **Gravity and water toggles.** The original has no separate gravity or water
switches: water is implied by the selected animation (swim types put the character in
water, grounded types stand it on the floor, `01-screen.md` §3.3). Options: (a)
reproduce only that; (b) add Abyssal-only toggles. Recommended (a) (UI like the
original).

D8. **File picker.** The wizard's "Select Texture" opens the original's own in-game file
browser. Options: (a) reproduce it (`06-wizard.md` §5; shared with the sub editor);
(b) use the system's native file dialog. Recommended (a).


**Decided 2026-12-21.** D1 as for the sub editor (user): Abyssal's own folder by default,
explicit export to the game's LocalMods/Workshop folders on request only, backups kept.
D2–D8 by the coordinator: the recommendations (D7: no gravity/water toggles, as the original).

## Findings for other specs (applied 2026-12-21)

Applied 2026-12-21 after checking the reference: 1 → `character-params.md` §1.2 rule 2; 2 →
`campaign-setup.md` §5.4 (and `gui-layout.md` §10.8.1 pointer); 3 → `world-audio.md` §14.1
(both editors clear the override when leaving); 4 → already resolved: `pause-menu.md` now exists
and lists the editor entries; a pointer to `01-screen.md` §2.2–§2.3 was added there.


1. `character-params.md` §1.2 rule 2 and its implementation status say Abyssal keeps no
   copy of unknown attributes "because these files are never written". The editor writes
   them: the loader must keep (or be able to re-open) a lossless document per file.
2. `campaign-setup.md` §5.4: the default float step is not "1 % of the range": it is
   clamp(round(min + (max − min) × 0.01, d), 0.1, 1000) with d = trunc(lerp(3, 0,
   clamp((max − min − 10) / 990, 0, 1))) (`04-params-panel.md` §3.4); plus/minus buttons
   are hidden for float inputs without both bounds, and the float minus button does
   nothing without both bounds.
3. `world-audio.md` §14.1 says the music override is cleared when **entering** the
   character editor; the character editor clears it when **leaving** (`01-screen.md`
   §2.2). Check the sub editor separately.
4. `round-flow.md` §14 refers to a `pause-menu.md` that does not exist yet; the editor's
   pause menu entries are in `01-screen.md` §2.3.

## Ledger notes (applied 2026-12-21)

All entries: status `studying`, source `reference`.

- `ledger/screens.toml` — `C/Screens/CharacterEditor/CharacterEditorScreen.cs`:
  "Character editor screen: entry/exit, test room, layout, modes, handles, files panel,
  undo. (spec: docs/specs/character-editor/01-screen.md, 02-ragdoll-editing.md,
  03-animation-editing.md, 05-files.md)"
- `ledger/screens.toml` — `C/Screens/CharacterEditor/Wizard.cs`: "Character editor:
  new/copy character wizard and creation procedure. (spec:
  docs/specs/character-editor/06-wizard.md)"
- `ledger/screens.toml` — `C/Screens/EditorScreen.cs`: "Editor screen base: cheats
  reset on leaving (lights, LOS, water/fire editing, crew AI). (spec:
  docs/specs/character-editor/01-screen.md §2.2)"
- `ledger/gui.toml` — `C/GUI/Widget.cs`: "Character editor handles: selection, hover,
  drag margins, drawing. (spec: docs/specs/character-editor/02-ragdoll-editing.md §1)"
- `ledger/gui.toml` — `C/GUI/ParamsEditor.cs`: "Params panel frame and list. (spec:
  docs/specs/character-editor/04-params-panel.md §1)"
- `ledger/gui.toml` — `C/GUI/FileSelection.cs`: "In-game file picker. (spec:
  docs/specs/file-browser.md; caller: docs/specs/character-editor/06-wizard.md §5.1)"
- `ledger/gui.toml` — `C/GUI/GUI.cs`: add to notes "editor field helpers (enum,
  rectangle, vector rows), pause-menu quit for editors (spec:
  docs/specs/character-editor/06-wizard.md §3, 01-screen.md §2.3)"
- `ledger/gui.toml` — `C/GUI/GUINumberInput.cs`: add to notes "default float step,
  ± visibility, clamping on set (spec: docs/specs/character-editor/04-params-panel.md
  §3.4)"
- `ledger/serialization.toml` — `C/Serialization/SerializableEntityEditor.cs`: "Generic
  property panel: field controls, labels, tooltips, default dimming, sections. (spec:
  docs/specs/character-editor/04-params-panel.md §3)"
- `ledger/serialization.toml` — `S/Serialization/SerializableProperty/SerializableProperty.cs`:
  add to notes "write modes P/E/F, attribute replacement order (spec:
  docs/specs/character-editor/fields.md §B)"
- `ledger/serialization.toml` — `S/Serialization/Editable/Editable.cs`: "Editor
  annotations: ranges, decimals, step, read-only. (spec:
  docs/specs/character-editor/fields.md §A, 04-params-panel.md §3.4)"
- `ledger/characters.toml` — `S/Characters/Params/EditableParams.cs`,
  `S/Characters/Params/CharacterParams.cs`, `S/Characters/Params/Ragdoll/RagdollParams.cs`,
  `S/Characters/Params/Animation/AnimationParams.cs`, `HumanoidAnimations.cs`,
  `FishAnimations.cs`: add to notes "editing: save/reset/snapshots/sub-element add and
  remove, editor annotations (spec: docs/specs/character-editor/fields.md,
  05-files.md, 04-params-panel.md §4)"
- `ledger/characters.toml` — `S/Characters/Animation/Ragdoll.cs`,
  `S/Characters/Animation/AnimController.cs`, `C/Characters/Limb.cs`,
  `C/Characters/Character.cs`, `S/Characters/Character.cs`: add to notes "character
  editor hooks: water forces by animation, rebuild/reset, damage-modifier overlay,
  disabled controls while Ctrl, follow cursor, auto move (spec:
  docs/specs/character-editor/01-screen.md §3, 02-ragdoll-editing.md §3.5)"
- `ledger/root.toml` — `S/Memento.cs`: "Snapshot history for the character editor.
  (spec: docs/specs/character-editor/01-screen.md §9)"
- `ledger/root.toml` — `C/GameMain.cs`, `C/DebugConsole.cs`: add to notes "editor quit
  verification text; `editcharacters`, `showmonsters`/`hidemonsters` reopen the editor
  (spec: docs/specs/character-editor/01-screen.md §2)"
- `ledger/contentmanagement.toml` — `C/ContentManagement/ContentPackage/ModProject.cs`,
  `C/ContentManagement/ContentPackageManager.cs`: add to notes "writing `filelist.xml`
  from the character editor, new local package (spec:
  docs/specs/character-editor/06-wizard.md §6–§7)"
- `ledger/utils.toml` — `S/Utils/SafeIO.cs`: add to notes "write guard (no writes into
  `Content/`, executables) (spec: docs/specs/character-editor/05-files.md §7.1)"
- `ledger/settings.toml` — `S/Settings/CreatureMetrics.cs`: "Creature unlock list for
  the character editor. (spec: docs/specs/character-editor/01-screen.md §5.1, README D5)"
- `ledger/sounds.toml` — `C/Sounds/SoundPlayer.cs`: add to notes "editor music type
  (spec: docs/specs/character-editor/01-screen.md §11)"
- `ledger/prefabs.toml` — `S/Prefabs/IImplementsVariants.cs`: add to notes "copied
  variant characters keep the merged element (spec:
  docs/specs/character-editor/06-wizard.md §6.2)"
- `ledger/characters.toml` — `S/Characters/Limb.cs`,
  `S/Characters/Animation/HumanoidAnimController.cs`, `FishAnimController.cs`: add to notes
  "character editor: joint reset from params, editor crouch/forced type, test pose (spec:
  docs/specs/character-editor/02-ragdoll-editing.md §6, 03-animation-editing.md §1)"
- `ledger/physics.toml` — `S/Physics/PhysicsBody.cs`: add to notes "body size get/set by
  shape for the editor's collider adjustment (spec:
  docs/specs/character-editor/02-ragdoll-editing.md §4.6)"
- `ledger/contentmanagement.toml` — `S/ContentManagement/ContentPath.cs`; `ledger/gui.toml`
  — `C/GUI/GUIMessageBox.cs`; `ledger/utils.toml` — `L/Extensions/VectorExtensions.cs`,
  `L/Utils/MathUtils.cs`: add to notes "used by the character editor (spec:
  docs/specs/character-editor/)"
- Data (no ledger file): `Content/AnimEditor.sub` (test room), English editor texts
  `Content/Texts/English/EnglishVanillaEditorTexts.xml` (`charactereditor.*`).

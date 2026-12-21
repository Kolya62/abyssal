# Character editor, part 1: screen, test environment, layout, history, input

Part 1 of the character editor spec (index: `docs/specs/character-editor/README.md`).
Target: game version 1.15.40.0, reference commit 0ff1b79. Entering and leaving the
editor, the test room and how the test character is simulated, the camera, the screen
layout with its sliding panels, character and job selection, the edit modes and view
toggles, the options, the overlays and their draw order, the snapshot history
(undo/redo), the master keyboard table, sounds and music. Handles and the sheet are in
`02-ragdoll-editing.md`, animation handles in `03-animation-editing.md`, the params
panel in `04-params-panel.md`, the Files panel in `05-files.md`.

## Sources

- `C/Screens/CharacterEditor/CharacterEditorScreen.cs` (all of it)
- `C/Screens/EditorScreen.cs` (editor base: cheat reset on leaving)
- `C/Screens/MainMenuScreen/MainMenuScreen.cs` (entry button), `C/DebugConsole.cs`
  (`editcharacters`, `showmonsters`, `hidemonsters`), `C/GameMain.cs` (Escape handling,
  quit verification text), `C/GUI/GUI.cs` (pause menu, cursor choice for the editor)
- `S/Characters/Animation/Ragdoll.cs` (editor water-force rule, forced standing, rebuild),
  `S/Characters/Animation/AnimController.cs` (forced type, test pose),
  `S/Characters/Animation/HumanoidAnimController.cs`, `FishAnimController.cs`
- `S/Characters/Character.cs` (follow cursor, override movement, forced run, editor
  crouch rule), `C/Characters/Character.cs` (disabled controls)
- `S/Settings/CreatureMetrics.cs` (unlock list), `S/Memento.cs` (history stacks),
  `S/Characters/Params/Ragdoll/RagdollParams.cs`, `S/Characters/Params/Animation/AnimationParams.cs`
  (snapshot store and revert)
- `C/Sounds/SoundPlayer.cs` (editor music type)
- Install: `Content/AnimEditor.sub` (test room), `Content/Texts/English/EnglishVanillaEditorTexts.xml`
  (`charactereditor.*` texts)

Text keys are given as in the data (lower case; lookups are case-insensitive).

---

## 1. Lifecycle overview

| Event | Effect |
|---|---|
| Enter (§2.1) | load the test room if no submarine is loaded, spawn or adopt the test character, build the GUI |
| Each update, not paused (§3.4) | lights; simulation (unless frozen); camera; handles; limb selection; panel slides; total mass |
| Each draw (§8) | world, character, overlays, GUI |
| A wizard page is open (`06-wizard.md`) | the whole editor update is skipped (no simulation, camera, handles, keys); drawing continues |
| Leave (§2.2) | discard unsaved edits, remove the test room and character, restore lighting |
| Window resolution changes | GUI rebuilt (§6) |

---

## 2. Entering and leaving

### 2.1 Entering

Routes:
- Main menu, Customize group, `CharacterEditorButton` (`main-menu.md` §5.2: the main
  submarine is cleared first, then the waiting cursor for 0.02 s, then this screen).
- Console `editcharacters` / `charactereditor` (`debug-console.md`). On the game screen
  it first prints the orange console warning that switching between the editor and the
  game may cause odd behaviour. The current round's submarine stays loaded.
- Console `showmonsters` / `hidemonsters`: change the unlock flag (§5.1), save it, and if
  the editor is the current screen, leave and re-enter it (§2.2 then §2.1).

Steps:
1. Water-ambience category gain → 0 immediately (`audio.md` §3); the forced mouse-on
   component is cleared (`gui-layout.md` §6).
2. If **no submarine is loaded** (the normal case from the main menu): reset the editor
   state (§2.4), load the test room (§3.1) and mark the session as a **test-room
   session**; lighting is switched off. Otherwise, only the first time the screen is ever
   entered, reset the editor state.
3. The main submarine is made invulnerable (god mode).
4. If a character is controlled (entered from a game): adopt it as the test character
   (pre-spawn §5.2 steps 1–2, then post-spawn step 7). Otherwise spawn the human species
   if it exists, else the first visible species (§5.1).
5. Every door item in the world is set open.

### 2.2 Leaving

Runs whenever another screen is selected (pause-menu Quit, console commands):
1. The test room's floor groups are forgotten; the music override type is cleared
   (`world-audio.md` §14.1); water-ambience gain restored to the sound volume setting;
   forced mouse-on cleared.
2. Test-room session: remove the test room submarine; **reset** every species spawned
   during the session (§2.5); reset the editor state (§2.4); remove the test character.
   Otherwise (entered from a game): reset only characters whose species file belongs to
   the vanilla package (release builds); other species keep their in-memory edits.
3. Lighting on again (unless dev mode); handles and selection cleared.
4. Editor-screen base (release builds): lighting and line of sight on, water and fire
   editing off, crew AI enabled again.

### 2.3 Pause menu

Escape is handled by the main loop before the screen (`game-loop.md` §1.3): with no text
field focused and no other overlay open it opens the pause menu, which pauses the editor
(no update; drawing continues). Entries: Resume (`PauseMenuResume`), Settings
(`PauseMenuSettings`), Quit (`PauseMenuQuit`) with the verification prompt
`PauseMenuQuitVerificationEditor` (buttons `Yes`, `Cancel`; Escape closes the prompt).
Yes → quit to the main menu: creature metrics saved (§5.1), §2.2 runs. The debug console
being open also pauses the editor.

**UNVERIFIED** 1 (derived): because the main loop consumes Escape first, the editor's own
"Escape clears the selection" (§10) never runs in practice; check: select a limb in the
original, press Escape — expected: the pause menu opens and the limb stays selected.

### 2.4 Editor state reset (defaults)

All edit modes off; view toggles off (Parameters, Spritesheet, Colliders, IK Targets,
Skeleton, Damage Modifiers); Freeze, Auto Freeze, Limb Pair Editing off; Uniform Scale
**on**; Lock Sprite Origin **on**; Lock Sprite Position, Lock Sprite Size, Adjust
Collider, Copy Joint Settings, Show Only Selected Limbs, Unrestrict off; Show Wearables
**on**; background colour panel hidden; joint creation and limb drawing off; camera
offset zero; selections, handles and the "spawned this session" set cleared; the visible
species list recomputed on next use; any open wizard discarded; the previous test
character's main collider physics enabled. The Hide Body Sprites flag, sheet zoom and
background colour are **not** reset (they persist for the program run).

### 2.5 Resetting a species (discarding edits)

For a character: its character document, every animation document of its controller and
its ragdoll document are **reloaded from disk**; both histories (§9) cleared; forced run
off; forced animation type cleared (`animation.md` §3.3).

---

## 3. Test environment

### 3.1 The test room

`Content/AnimEditor.sub` (install data; vanilla 1.15.40.0: one floor structure
`ff_x_wall` at rect (−496, −176, 999, 48), a `TopWallHeavy` strip above it, decorative
labels and letters, an `op_lighttower` item, one waypoint (−32, −64) with spawn type
`Human`; **no hulls**). Loaded as the main submarine without error messages, with its
submarine body disabled (it never moves).

**Endless floor**: all entities of the loaded room form group 0; groups 1 and 2 are
clones of group 0 moved right by 1 × and 2 × the **floor width** (the width of the first
structure in the room, 999 px). Movement limits = left edge of the leftmost and right
edge of the rightmost entity of group 1 (the middle group). Each simulated update, if the
test character's x < left limit, every entity of all three groups moves left by the
floor width; if x > right limit, right by the floor width; the limits are recomputed and
the physics world updated. (On the first update the character, spawned over group 0,
triggers one left shift.) An off-screen indicator (`character-hud.md` §11.1, hide
distance 700, sprite style `SubmarineLocationIcon`, white) points at the first entity of
the middle group.

Outside a test-room session (entered from a game) there are no floor groups, no
indicator, no wall collision switching, and the spawn position is a random waypoint of
spawn type Human in the main submarine (any waypoint if none).

### 3.2 Spawn position and teleporting

Spawn position = a random waypoint of the main submarine (test room: its only waypoint).
"Teleport to the spawn position": in a test-room session the ragdoll is placed at the
position without a hull search (`ragdoll.md` §12.4); otherwise a normal character
teleport (`ragdoll.md` §12.5). The camera is snapped onto the character afterwards.

### 3.3 Water and gravity (no separate switches; README D7)

The test room has no hulls, so the test character is always outside any hull. The
editor forces the animation type (`animation.md` §3.3 rule 1) and sets:

| Selected type | Forced standing | Forced run | Floor walls collide (test room) | Result |
|---|---|---|---|---|
| Walk | on | off | yes | out of water (character and limbs), floor found by the floor ray (`ragdoll.md` §6), gravity |
| Run | on | on | yes | as Walk |
| Crouch (humanoids) | on | off | yes | as Walk |
| SwimSlow | off | off | no | outside hulls = in water (`ragdoll.md` §7.1); the character falls through the floor area freely |
| SwimFast | off | on | no | as SwimSlow |

In the editor, water forces on the main collider apply **only while the current
animation is a swim type** (instead of the normal "in water" test). Switching from a swim
type to a grounded type teleports the character to the spawn position (§3.2). Floor
collisions are switched by giving every structure of the three groups the normal
structure collision category (on) or none (off). Species that cannot walk only have the
swim types. Gravity is the normal world gravity throughout.

### 3.4 Simulation per update

When the editor updates (not paused, no wizard page open):
1. Light manager update (also while frozen).
2. Unless **frozen** (§3.5):
   1. Every active body stores its previous transform and updates its draw state.
   2. Map entities update (test room items, doors).
   3. Ragdolled := the Ragdoll binding is held, unless character input is disabled this
      frame (Left Ctrl held, §10); while ragdolled the pull joints are reset.
   4. Local player control (input, cursor; the camera is not moved by it), character
      control (`animation.md` §4.1), animation update, ragdoll update (`ragdoll.md` §5),
      the character's hull := the ragdoll's hull.
   5. Endless floor check (§3.1).
   6. One physics step of the fixed tick (`game-loop.md`); a step error is reported on
      the console and the update continues.
   7. Post-physics animation pass (`animation.md` §13).
   The full character update is **not** run: no health, afflictions, oxygen, AI, status
   effects, inventory or idle sounds.
3. Camera (§4).
4. Handles update (`02` §1), limb selection by click (`02` §3.1), panel slide states
   (§6.2), total mass text (§6.6).

Pressing any movement binding (Left, Right, Up, Down) re-enables the main collider's
physics (handles may have switched it off, `02` §1.2).

### 3.5 Freeze

Frozen = the Freeze option, or temporarily while a handle with auto-freeze is dragged
(`02` §1.2). While frozen: no simulation (§3.4 step 2), drawing uses interpolation
α = 0 (bodies at their previous transform), the text `charactereditor.frozen` is drawn
(§8), and W/A/S/D pan the camera (§4).

---

## 4. Camera

The editor has its own camera: zoom limits 0.1–5. Each update:
1. Wheel zoom as `camera.md` §3.1 step 3 (allowed when the cursor is over no GUI
   component); movement input is not used.
2. Middle mouse held: offset += mouse delta (px this update) × dt × 100 / zoom, with the
   x component negated.
3. While frozen: fixed keys W (+y), S (−y), A (−x), D (+x) add 300 × dt / zoom per held
   key (× 4 with Left Shift). No text field may be focused (§10).
4. Offset clamped per axis to ±(0.3 × screen width, 0.38 × screen height) / zoom.
5. Camera position := test character world position + offset (so the cursor-anchored
   part of the wheel zoom has no lasting effect: zoom is about the character).

The offset is reset to zero on every spawn. Debug draw extends the zoom range as in
`camera.md` §3.1.

---

## 5. Character and job selection

### 5.1 Visible species

A species is **visible** when it is the human species, or its character file does not
belong to the vanilla package (mods and DLC are always visible), or the unlock list says
"unlock all", or the species is in the unlocked set. The unlock list is the original's
`creature_metrics.xml` (root `CreatureMetrics` with attributes `UnlockAll`, `Unlocked`,
`Encountered`, `Killed`; comma lists, lower case); on load every killed species counts as
encountered and every encountered one as unlocked. Encounters are recorded by gameplay
(attacks between the player's characters and monsters, kills, turret targets; humans
never). README D5 decides where Abyssal keeps it.

Visible species list = visible prefabs ordered by identifier (identifier comparison,
case-insensitive; **UNVERIFIED** 2: check the drop-down order of the original with
mixed-case mod species). Computed once per session (reset by §2.4) and extended when the
wizard creates a species.

### 5.2 Spawning a species

1. Console message `charactereditor.tryingtospawncharacter` (`[config]` = species),
   colour HotPink.
2. Pre-spawn: camera offset 0; spawn position chosen (§3.2).
3. If a test character exists: remember its Follow Cursor flag; clear its ragdoll
   history and its current animation's history (§9); remove it.
4. Human species with a job selected: create a human with a character info for that job
   (random appearance seed of 8 characters), no AI; give it the job's items (non-PvP);
   unequip everything; if Show Wearables is on, equip again every item whose allowed
   slots include neither Head nor Headset. Otherwise create the species without AI and
   clear the job.
5. Restore the Follow Cursor flag.
6. If creation failed: if the failed species is the current one, stop; else spawn the
   current species again.
7. Post-spawn: current species := the new one; the character's submarine := the main
   submarine; forced standing := "can walk"; forced type := Walk if it can walk, else
   SwimSlow; the controlled character := the test character; floor collisions :=
   forced standing (§3.3); sheet textures rebuilt (`02` §2.1); GUI rebuilt (§6);
   handles and selection cleared; params panel rebuilt; snapshot of the current
   animation and of the ragdoll stored (§9); camera snapped onto the character; species
   added to the "spawned this session" set.

### 5.3 Spawn errors

A failure while spawning a chosen species (drop-down, Previous, Next): for any species
but human, console error `Failed to spawn the character "<species>".` (literal) and the
human species is spawned instead. For the human species the original crashes; Abyssal
reports the error in a message box and returns to the main menu (README D6 vii).

---

## 6. Screen layout

### 6.1 Areas

The screen frame fills the canvas (no style). Built on every spawn and on resolution
change (old areas detached first).

| Area | Kind | Size (relative to the screen frame) | Anchor | Children anchor / spacing |
|---|---|---|---|---|
| Left | vertical layout group | (0.15, 0.95) | `CenterLeft` | `BottomLeft`, relative spacing 0.02 |
| Right | vertical layout group | (0.15, 1.0) | `CenterRight` | `BottomRight`, relative spacing 0.02 |
| Centre | frame, no style, not focusable | (0.5, 0.95) | `TopRight` | absolute offset x = right area width + trunc(20 × xs), y = trunc(20 × ys) |

Children stack upward from the bottom (`gui-layout.md` §3). Left area, bottom to top:
Tools panel (1.0, 0.1), Edit panel (1.0, 0.2), Show panel (1.0, 0.25). Right area,
bottom to top: Files panel (1.0, 0.4, `05-files.md` §1), Options panel (1.0, 0.3),
Character panel (1.0, 0.2), total mass text (1.0, 0.01).

If the summed heights of the right area's children exceed the screen height, the Files
panel's buttons (and their frames) get 0.75 × their minimum height and the panel's
minimum height becomes the summed child heights of its inner group / 0.95; the Options
panel's tick boxes likewise 0.75 × minimum height and its minimum height recomputed the
same way; then the right area is laid out again.

### 6.2 Panel template and sliding

Each panel (Show, Edit, Tools, Options, Character, Files) is a frame with the default
`GUIFrame` style holding a vertical layout group of relative size (0.95, 0.95), centred,
stretching, absolute spacing 2 (Files: 1; Character: 0). Except Tools, its first child is
a title text block in `LargeFont` (relative size (0.03, 0), Character panel (1.0, 0); its
minimum height is the text height; the text overflows the narrow box to the right,
unclipped). Tick boxes have
relative size (1.0, 0.03). Panel minimum height = (Σ children minimum heights + spacing
per child) × 1.2 (Tools: Σ button minimum heights × 1.5; Character: Σ children minimum
heights × 1.2).

Every panel has a **toggle button** (style `UIToggleButton`, relative size (0.08, 1.0)
of the panel). Left-area panels: anchor `CenterRight`, pivot `CenterLeft` (it sticks out
to the right). Right-area panels: anchor `CenterLeft`, pivot `CenterRight` (sticks out to
the left). Clicking it flips the panel's hidden flag. The button's children are mirrored
horizontally: left-area panels when hidden, right-area panels when shown.

Each update, per panel: x offset := smoothstep(h, 0, s) with h = −(panel width + the
area's absolute x offset) and s the open state, then s moves toward 1 (shown) or 0
(hidden) by 5 × dt, clamped. Offsets mirror away from the anchor, so a hidden panel slides
out past its screen edge and only its toggle button stays visible. s starts at 1 on every
GUI rebuild (panels shown).

### 6.3 Panels and their contents

Order top to bottom inside each panel. "Tick" = tick box; its initial state comes from
the editor state. "Set with flash" = when code changes a tick box's state, the box
flashes `gui.Green` (turned on) or `gui.Red` (turned off) with the rectangle flash; used by
the number keys, F1 and the mode logic.

**Show** (title `charactereditor.minormodestitle`):

| Tick | Text key | Effect |
|---|---|---|
| Parameters | `charactereditor.showparameters` | params panel visible (`04`) |
| Spritesheet | `charactereditor.showspritesheet` | sheet visible (`02` §2) |
| Colliders | `charactereditor.showcolliders` | collider outlines (§8 step 7) |
| IK Targets | `charactereditor.editiktargets` | IK handles (`02` §7) |
| Skeleton | `charactereditor.drawskeleton` | skeleton lines (`02` §3.4) |
| Lights | `charactereditor.enablelights` | global lighting on/off (initial: current lighting flag) |
| Damage Modifiers | `charactereditor.drawdamagemodifiers` | armour sectors (`02` §3.5) |

**Edit** (title `charactereditor.modespanel`): ticks `charactereditor.editcharacter`,
`.editragdoll`, `.editlimbs`, `.editjoints`, `.editanimations` (§7).

**Tools** (no title): a style-less container (0.85, 0.70) centred with two buttons of
relative size (1.0, 0.45): `charactereditor.reloadtextures` (anchor `TopCenter`) and
`charactereditor.recreateragdoll` (anchor `BottomCenter`, tooltip
`charactereditor.recreateragdolltooltip`); both labels share the smallest auto-fit scale.
Actions: `05-files.md` §6.

**Options** (title `charactereditor.optionspanel`):

| Tick | Text key | Effect |
|---|---|---|
| Freeze | `charactereditor.freeze` | §3.5 |
| Auto Freeze | `charactereditor.autofreeze` | handles freeze while dragged (`02` §1.2) |
| Limb Pair Editing | `charactereditor.limbpairediting` | `02` §8; **enabled only for humanoid species** |
| Test Pose | `charactereditor.animationtestpose` | the controller's test pose (`animation.md` §12.4); enabled only while the current animation is grounded, otherwise forced off |
| Auto Move | `charactereditor.automove` | movement input replaced by (1, 0) (walk right) while on |
| Follow Cursor | `charactereditor.followcursor` | when off the character keeps facing right (`03` §1.3); initial = the character's flag (default on) |
| Edit Background Color | `charactereditor.editbackgroundcolor` | shows the background colour panel (§6.4) |

**Character** (title `charactereditor.characterpanel`):
1. Species drop-down: relative size (1.0, 0.2), no style, 8 visible entries, its list
   box colour made fully opaque. Entries: the visible species (§5.1) in ascending
   identifier order, label = identifier with its first letter upper-cased; then, for each
   non-visible vanilla species **not encountered**, a disabled entry with the text
   `hiddensubmarines` ("Hidden") in grey × 0.75 and no species. Selected entry = current
   species. Selecting a species entry spawns it (§5.2–§5.3).
2. Job drop-down (only when the current species is human): relative size (1.0, 0.15),
   no style, 8 entries, opaque list; first entry the literal `None` (README D4), then
   every non-hidden job by display name in job registry order; selected = current job
   or None. Choosing a different entry spawns the human again with that job.
3. A style-less row (1.0, 0.25) anchored `BottomLeft`, minimum height = the Previous
   button's minimum height, with Previous (`charactereditor.previouscharacter`, (0.5,
   1.0), `TopLeft`) and Next (`charactereditor.nextcharacter`, (0.5, 1.0), `TopRight`);
   the Previous label scales down horizontally to fit. They cycle through the visible
   list with wrap-around (a species not in the list counts as index −1: Next gives the
   first, Previous the last) and spawn the result.

**Files**: `05-files.md` §1.

### 6.4 Centre-area controls (shown by mode)

All are style-less, non-focusable frames in the centre area; the controls inside are
described in `02`/`03` where they act. Sizes: `E` = (120, 20) × g (truncated), `T` = 20
px (not scaled).

| Group | Shown when | Placement and contents |
|---|---|---|
| Background colour | Edit Background Color on | (0.5, 0.1), `TopRight`, offset (10, 0) × g. Inside: a frame (500, 80) × g anchored `TopRight`, colour black × 0.4; label `charactereditor.backgroundcolor` + `:` (relative (0.2, 1), minimum (80, 26), WhiteSmoke); a horizontal layout group (0.7, 1) `TopRight` offset (20, 0) × g, children `CenterRight`, stretch, relative spacing 0.01, holding three cells left to right R, G, B: each (0.3, 1), minimum (40, 0), maximum (100, 50), colour black × 0.6, with a `SmallFont` letter (0.3, 1) `CenterLeft` coloured `gui.Red` / `gui.Green` / DeepSkyBlue and an integer number input (0.7, 1) `CenterRight`, 0–255, ± area 0.25, `SmallFont`. Editing sets that channel of the background colour live (§8 step 4). Not saved. |
| Sheet controls | Spritesheet on | `02` §2.2 |
| Sprite-orientation reset | Spritesheet on and a limb is "current" (`02` §5) | `02` §5 |
| Limb controls | Limbs mode and Unrestrict off | `02` §4.1 |
| Joint controls | Joints mode | `02` §6.1 |
| Ragdoll controls | Ragdoll mode | `02` §7.2 |
| Structure buttons | Limbs or Joints mode | `02` §9.1 |
| Animation controls | Animations mode | `03` §1 |

Update/draw order of the GUI groups: right area, left area, wizard page, background
colour, animation controls, sheet controls, sprite-orientation reset, ragdoll controls,
joint controls, limb controls, structure buttons, params panel (on top).

### 6.5 Cursor

Over no GUI component the cursor is the hand when it is over a limb's body rectangle
(Limbs mode, not inside the sheet rectangle) or over a limb's sheet rectangle (sheet
shown), skipping limbs attached to a selected joint; else the default cursor
(`gui-layout.md` §6).

### 6.6 Total mass

Text block (1.0, 0.01) at the top of the right area: `charactereditor.totalmass` with
`[mass]` = the ragdoll's total mass (`ragdoll.md` §2.8) with zero decimals; refreshed
every update.

---

## 7. Edit modes

Five mutually exclusive modes (tick boxes in the Edit panel, keys 1–5). Turning one on
turns the others off (set with flash) and:

| Mode | Also | Params panel lists (`04` §2) |
|---|---|---|
| Character | Parameters on (no flash) | character document |
| Ragdoll | Parameters on | ragdoll root + colliders |
| Limbs | Spritesheet on (no flash) | selected limbs (or all limbs) |
| Joints | IK Targets off, Spritesheet on | selected joints (or all joints) |
| Animations | Spritesheet off | current animation |

Any change of a mode tick (on or off): the selection is cleared and the params panel is
rebuilt; when no mode is on, the Parameters tick is turned off (no flash). Selecting a
limb anywhere turns Limbs mode on (`02` §3.1). Drawing a new limb turns Limbs mode on
(`02` §10).

---

## 8. Drawing (per frame)

1. Frozen → interpolation α = 0. Mouse speed for handles := mouse speed per second × frame
   time (frame-rate independent drag, `02` §1).
2. Camera transform; entity culling; submarine transforms.
3. Lighting on and a controlled character: render the light map (lights only; this
   screen draws no line-of-sight overlay).
4. Clear to the background colour (initial 51, 51, 51).
5. World: the main submarine back and front parts (in a test-room session with the
   editor look, `world-rendering.md`).
6. Every character (normally only the test character).
7. Console debug draw on → the test ragdoll's debug draw; else Colliders on → the main
   collider outline in white and every non-hidden limb body outline in `gui.Green`.
8. Lighting on → the light map multiplied over the screen.
9. Screen-space pass, in order: damage-modifier sectors (`02` §3.5); animation handles
   (Animations mode, `03`); limb overlay (Limbs mode, `02` §3.3); ragdoll overlay when
   Skeleton, Ragdoll, Joints, Limbs mode or IK Targets is on (`02` §3.4, §6, §7); the
   mouth point (the head limb is selected and the species can eat: a `gui.Red` point of
   size 8 at the mouth position, `character-params.md` limb `MouthPos`); the sheet
   (`02` §2); the new-limb rectangle (yellow, `02` §10); joint-creation texts and lines
   (`02` §11); the "draw the limb" text; the test-room indicator (§3.1); all GUI
   components, messages and tooltips; then the texts below; then the sprite-orientation
   label and handle (`02` §5); then debug texts (debug draw only: cursor positions and
   collider rotation in `SmallFont`, limb crosses, collider axes).

Overlay texts:

| Text | When | Position | Look |
|---|---|---|---|
| `charactereditor.frozen` | frozen | (W/2 − 40, 200) | blue on white × 0.5 background, padding 10, `LargeFont` |
| `charactereditor.animationtestposeenabled` | Test Pose on | (W/2 − 100, 300) | white on black × 0.5, padding 10, `LargeFont` |
| `charactereditor.selected` + `: ` + name | exactly one joint selected; likewise exactly one limb selected (both may draw on top of each other) | (W/2, 20) | white, `LargeFont` |

---

## 9. Snapshot history (undo and redo)

Two kinds of history, each a pair of unbounded stacks plus a "current" snapshot:
- **ragdoll history**, one per ragdoll document;
- **animation history**, one per animation document.

**Store**: the document's current values are first written into the document
(`fields.md` §B), then a copy is taken; the previous current snapshot (if any) is pushed
on the undo stack, the redo stack is cleared, and the copy becomes current.

**Undo**: if the undo stack is not empty, current goes to the redo stack and the top of
the undo stack becomes current; then current is applied. **Redo** symmetric. With an empty
undo (redo) stack the current snapshot is applied again, which reverts changes made since
the last store. Applying a ragdoll snapshot: root values first, then — only if the
document has the same number of sub-elements (limbs, joints, colliders, sprites,
attacks, …) in the same structure — each sub-element's values in order; otherwise a console
error saying the snapshot cannot be applied because the number of sub-elements differs
and that the ragdoll should be reset instead (Abyssal's own English console text), and no sub-element
changes (creating or deleting
limbs and joints cannot be undone). Applying an animation snapshot sets every field from
it.

With no snapshot at all the original crashes on Undo/Redo of an animation (possible after
choosing an animation from the drop-down instead of the Run key, §10); Abyssal does
nothing (README D6 i).

When snapshots are stored:

| History | Stored on |
|---|---|
| ragdoll | spawn (§5.2); release of a joint selection handle (not during joint creation) or a limb edit handle; click release on a simple handle while Limbs, Joints or IK mode is on (`02` §1.2); each nudge step (`02` §4.5); release of a scale slider's thumb (`02` §7.2) |
| animation | spawn (current type only); release of an animation handle; click release on a simple handle while Animations mode is on; Run-key type switch (the old type's history is cleared, the new type's current state stored) |

Params-panel edits store nothing (they land in the next snapshot, and Undo reverts them
together with the handle edit before).

After an Undo/Redo of the ragdoll history (Limbs, Joints or IK mode): joints and limbs
re-read their values from the document (`ragdoll.md` §2.1 runtime reset), handles
cleared, GUI rebuilt, params panel rebuilt. After an animation Undo/Redo (Animations
mode): handles cleared, params panel rebuilt. Both run when both conditions hold.
Histories are cleared for the old character on spawn and for every species on leaving.

---

## 10. Keyboard and mouse (master table)

"No text focus" = no text box has keyboard focus. Ctrl/Shift/Alt = the **left** keys.

| Input | Condition | Effect |
|---|---|---|
| F1 | always (even with text focus) | toggle Parameters (set with flash) |
| F5 | always | recreate the ragdoll (`05-files.md` §6.2, without the limb reset) |
| 1 / 2 / 3 / 4 / 5 | no text focus | toggle Character / Ragdoll / Limbs / Joints / Animations mode (set with flash); only one key per update, in this priority |
| Ctrl held | no text focus | character input disabled for the frame; multi-select allowed for handles, limbs and joints except in Animations mode |
| Ctrl + Z / Ctrl + R | no text focus | undo / redo (§9) |
| C, L, M, N, T, I | no text focus, Ctrl not held | toggle Colliders, Lights, Damage Modifiers, Skeleton, Spritesheet, IK Targets (set with flash) |
| X | no text focus, current animation grounded | toggle Test Pose |
| Run binding (`key-bindings.md`) | no text focus | switch the speed variant of the current medium (`03` §1.2) |
| E | no text focus, Ctrl not held | toggle the medium: from a swim type select list entry 0, else entry 2 (`03` §1.2) |
| Ctrl + E | no text focus, Limbs or Joints mode | toggle joint creation (`02` §11) |
| Secondary click or Escape | no text focus | clear selected limbs and joints (params panel rebuilt if anything was selected), cancel joint creation and limb drawing (Escape: see §2.3) |
| Delete | no text focus | delete the selection (`02` §9.4) |
| Arrow keys | no text focus | nudge the selected limbs' source rectangles; with Ctrl resize (`02` §4.5) |
| Movement bindings | not frozen, not disabled | move the character; also re-enable collider physics |
| Ragdoll binding (held) | not disabled | ragdoll the character |
| W/A/S/D (+ Shift) | frozen, no text focus | pan the camera (§4) |
| Middle mouse drag | — | pan the camera (§4) |
| Wheel | cursor not over GUI | zoom (§4) |
| Primary press | not over GUI, no handle selected | select a limb (`02` §3.1) |
| Left Alt | various | joint's other end (`02` §6), cycle speed handle (`03` §2), axis lock (`03` §3), orientation of the joint's second limb (`02` §5) |

---

## 11. Sounds and music

- **UI sounds** through the components (`gui-layout.md` §12, `audio.md` §4.3): tick boxes
  `TickBox`; buttons and drop-down/list selections `Select`; number-input ± `Increase` /
  `Decrease`; every top-centre message (save, load, delete, errors shown as messages)
  `UIMessage` (`character-hud.md` §10.5). Message boxes of the Files panel and wizard as
  `gui-layout.md` §10.10.
- **World sounds** of the test character as in a round, from the parts the editor runs:
  footsteps and limb hit sounds from the animation and ragdoll updates, impact damage
  sounds, splashes (`world-audio.md` §8.4–§8.5, §13). Not played: character state sounds
  (idle, attack, damage from health; the character update does not run). The test room's
  items have no sounds. Nothing plays from the character while frozen.
- **Water ambience** muted while in the editor (category gain 0, §2.1).
- **Music** type `editor` (`audio.md` §5.2 step 3); the override type is cleared on leaving.

---

## Abyssal notes

- Threading per README "Implementation order": the editor GUI and documents on the client
  thread; the test world in the simulation thread, driven by commands; the editor's
  update rate is the client's, the test world ticks at 60 Hz like the game.
- The test room `.sub` is read from the install like any submarine
  (`submarine-format.md`); entity cloning for the floor groups uses the submarine
  loader's id remapping (`submarine-format.md` §4) so clones get fresh ids.
- Abyssal's `play --sub` session can enter the editor through the console command; the
  adopted character and current sub are used as in §2.1 (no test room).

## Test plan

Unit (no install): endless-floor shift arithmetic (limits, shift direction, first-update
shift) with a fixture room of one 999-px structure; visible-species filter and list order
(fixtures with vanilla/mod/DLC flags, unlock-all, unlocked, encountered/killed sync);
mode exclusivity and side effects (§7); panel slide offset over time (smoothstep, 5/s);
history semantics (§9: store/undo/redo, empty-stack re-apply, count mismatch keeps
sub-elements, no snapshot → no-op); keyboard table gating (text focus, Ctrl).
Install (`#[ignore]`): load `Content/AnimEditor.sub`, build the three groups, spawn
Human and Crawler, run 300 updates walking right: the character stays on a floor
(groups shift), switching to SwimSlow disables floor collisions.
Screenshot parity: README test 6.

## UNVERIFIED

1. Escape behaviour (§2.3): select a limb, press Escape in the original — expected the
   pause menu, limb still selected.
2. Species drop-down order with mixed-case identifiers (§5.1): install a mod with species
   `aaa` and `Bbb`, open the drop-down.
3. Lights toggle look (§8 step 3): enable Lights in the test room — expected: darkness
   except the light tower and character lights, no line-of-sight shadow.
4. Layout pixels of §6 at 1920×1080: screenshot the original with each mode and the
   sheet; compare panel rectangles (the title text-block width quirk in §6.2 included).
5. Primary clicks inside the would-be sheet rectangle select limbs even while the sheet
   is hidden (`02` §3.1, derived): hide the sheet, click near the screen's top-left where
   the sheet would be — expected: a limb is selected and Limbs mode turns on.

## Decisions for the user

README D5 (unlock list), D6 i and vii (crashes), D7 (no gravity/water switches).

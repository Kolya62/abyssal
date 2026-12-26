# Submarine editor (master spec, index)

Target: game version 1.15.40.0, reference commit 0ff1b79. This is the master spec of the
submarine editor (roadmap phase 8, pulled forward by the user). It is split into six parts
that can be implemented in the order of §4. Every part follows `AGENTS.md` §8.1: behaviour
in our own words, sources listed, UNVERIFIED items with the exact check, decisions that
belong to the user listed separately, a test plan, and ledger notes to apply.

Status (2026-12-26): **built**, except for what is listed here; decisions in ADR 0038. No part has been checked against
the running original yet: all behaviour is derived from the reference source and the install's data, and the original has
never opened a file written here.

- **Different on purpose**: wires are laid by clicking an item and choosing one of its pins in a menu (the original
  gives a character the panels of `wiring.md`); autosaves are made every 300 s and 8 are kept, as constants; saving goes
  into Abyssal's own folder of packages only (D1 b); a `.sub` that is dropped on the window is opened after a question,
  wherever the mouse is.
- **Not built**: opening containers, circuit boxes and other interfaces of items in the editor, the list of things that
  lie on each other, ruler, background pictures, colour and text pickers, `autohull`, reloading sprites, a forced
  outpost module in a test round, Steam Cloud.

Path abbreviations in all parts: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`, `L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## 1. Parts

| Part | File | Covers |
|---|---|---|
| 01 | [`01-screen.md`](01-screen.md) | Entering from the main menu and leaving; the screen layout (top bar with all 24 elements, entity count panel, hull volume / save-assembly / snap-to-grid frames, autosave prompt); entity menu (categories, search filter, subcategory groups, prefab tiles, previously used); visibility panel (entity types, lighting); layers (table, panel, create/rename/delete, visibility, grouping flag); undo history panel; modes (default / wiring); context menu; camera deltas and focus glide; grid; ruler; background reference images; editor lighting; the editor dummy; autosave timer; **Test** (checks, start, return); per-frame update order; frame draw order with every overlay; Escape and the pause menu; **master keyboard table**; music. |
| 02 | [`02-entity-editing.md`](02-entity-editing.md) | Grid helpers and rounding; map entity list order; ids of created entities; placing prefabs (structures, items, into containers, bulk buffer); selection (hit tests, hover priority, rectangle, Ctrl toggle, grouped layers, door/gap and wire companions, overlap list, select all); moving, duplicating while moving, nudging; transform widget (rotate 5° / scale 0.1 snapping); flips (per entity and about the selection centre); resize handles; snap to grid; copy/cut/paste/delete; **undo/redo** (buffer, all command types, merging, what is not undoable); entity-level overlays. |
| 03 | [`03-properties.md`](03-properties.md) | The property panel built from editable serializable properties (data model, label/tooltip text keys, field per value type, colour picker, multi-edit, undo); item and structure panels; turret limit handles; **linking** (Space + click, `allowedlinks`); opening items in the editor (containers, interfaces, planters); wire picker (delta on `wiring.md` §9); **item assemblies** (format, save dialog, placement, delete, paste); circuit box deltas; Appendix A: catalogue of every editable property. |
| 04 | [`04-hulls-gaps-waypoints.md`](04-hulls-gaps-waypoints.md) | Core prefabs (`hull`, `gap`, `waypoint`, `spawnpoint`); the rectangle drawing tool; hulls (creation, editing, linking, volume panel, drawing); gaps (orientation, door gaps, drawing); automatic hull generation (`autohull`, console only); waypoints and spawn points (tools, links, HUDs, drawing); **automatic waypoint generation** (every pass and constant); linked submarines (adding, placing, HUD, docking links). |
| 05 | [`05-sub-info-and-load.md`](05-sub-info-and-load.md) | The save dialog with the **submarine info panel** (name, description, type, layers hidden by default, price, class, tier, crew, outpost module / wreck / beacon / AI sub settings, outpost tags, preview image create/browse, target package, required content packages); where each field goes in the `.sub` header; the **load dialog** (sources, sort, filter, delete rules, package ownership); loading a sub into the editor; autosave list; file drops. |
| 06 | [`06-saving.md`](06-saving.md) | The **save procedure** (blocking checks, target package and paths, content file type per sub type, `filelist.xml` rewrite and `modversion` increment, reload); **validation report** (21 checks, thresholds, text keys); **preview image** capture (640 × 368 PNG, base64 in `previewimage`); the **`.sub` document as written** (gzip, text layout, value formatting, header order per type, entity order, property rule, every entity element); round trip and unknown data; **autosave** (timer, files, `autosaves.xml`, rotation); Appendix A: observed attribute orders (test oracle). |

### 1.1 Where each requested topic lives

| Topic | Part and section |
|---|---|
| Entering/leaving from the main menu | 01 §2–§3 (entry button: `main-menu.md` §5.2) |
| Top bar, entity list with categories and search | 01 §4.1, §5 |
| Layers | 01 §7 (data, panel); 02 §3 (grouped layers on selection) |
| Right-hand panels (property panel, history, visibility) | 03 §3–§4; 01 §6, §8 |
| Hull / gap / waypoint tools | 04 §2–§8 |
| Status texts (entity counts, light counts, hull volume, "Autosaved") | 01 §4.2–§4.4; 04 §4 (volume); 06 §7 |
| Camera, grid, snapping | 01 §11–§12; 02 §1.1, §4, §9 |
| Place / select / move / rotate / flip / scale / duplicate / delete | 02 §2–§10 |
| Multi-select and groups | 02 §3 (rectangle, Ctrl, grouped layers, overlap list) |
| Undo/redo | 02 §11; panel 01 §8 |
| Properties editing | 03 §1–§5, Appendix A |
| Wiring mode | `wiring.md` §9; 01 §9 (mode switch); 03 §8 (wire picker) |
| Hulls and gaps (auto-generation) | 04 §4–§6 |
| Waypoints and spawn points (auto-generation) | 04 §7–§8 |
| Item assemblies | 03 §9 |
| Linking | 03 §6; 04 §4.5, §7.2, §9.6 |
| Submarine info panel | 05 §2–§9 |
| Saving and loading, validation, compression, preview | 05 §10–§16; 06 §2–§7 |
| Testing the sub | 01 §18; `round-flow.md`, ADR 0021 §8, `character-info.md` §10 |
| Drawing order and editor-only overlays | 01 §20; 02 §12; 04 (hull/gap/waypoint drawing); `world-rendering.md` §3.6, `map-entity-prefabs.md` §5.4 |
| Keyboard shortcuts | 01 "Keyboard and mouse" (master table); each part's own table |
| Sounds | "Sounds" section of each part |

### 1.2 Related specs (not repeated in the parts)

`submarine-format.md` (reading `.sub`, ids, remap, flips), `save-format.md` §6 (header
regenerated by the game, embedded subs), `map-entity-prefabs.md` (prefabs, editor-only
attributes, editor draw batches §5.4), `world-rendering.md` §2.3, §3.6 (editor camera and
draw path), `camera.md`, `wiring.md` §9, `circuit-box.md` §8, `main-menu.md` §5.2,
`settings.md` §5 (`subeditorundobuffer`, `maxautosaves`, `autosaveintervalseconds`,
`subeditorbackground`, `enablesubmarineautosave`, `editorimages`), `key-bindings.md`,
`round-flow.md` and ADR 0021, `character-info.md` §10, `ai-pathfinding.md` §2.4,
`content-packages.md`, `workshop-menu.md`, `audio.md`, `gui-layout.md`, `ui-style.md`,
`doors.md`, `hull-water.md`, `outpost-generation.md` §3.5 (outpost module test).

## 2. Cross-part rules (summary; the parts are normative)

- **Authority**: where two parts touch the same thing, the owner named in §1 wins; the
  master keyboard table in 01 is authoritative for key conditions (05 and 06 repeat
  Ctrl+S / Ctrl+Shift+S only for reference). The writer in 06 is authoritative for what is
  written (05 §9 maps controls to attributes; corrected after 06: editable header
  properties are always written).
- **Coordinates and grid** (02 §1.1): the editor sub sits at (0, 0); grid 16 × 16; three
  rounding helpers (floor, round ties-to-even, truncate) used in specific places.
- **Entity list order** (02 §1.2) decides hit-test ties and draw batching; **ids** of
  created entities are first-free from the sub's offset (02 §1.3). Undo restores with new
  ids (02 Decision 1).
- **Undo buffer** depth = `subeditorundobuffer` clamped 1…10240; a new command cuts the
  redo tail; property edits merge within 1 s; flips, snap to grid, layer moves and linking
  are not undoable in the original (02 §11).
- **Property panel** lists only editable serializable properties, in the catalogue order of
  03 Appendix A; default values are greyed; labels/tooltips from the `sp.` text-key rule
  (03 §2).
- **Writing** (06 §5): gzip, UTF-8 without BOM or declaration, 2-space indent; header order
  per sub type; entities in ascending id order; property rule "editable always, saveable
  only when different from the default"; `previewimage` = base64 PNG 640 × 368, player subs
  only. The original's output is not deterministic (random `checkval`, hash-ordered sets), so
  the target is **loader equivalence**, not byte parity (06 §5.12).
- **Validation** (06 §3): 21 checks after saving, original thresholds and text keys;
  blocking checks before saving: > 600 lights or > 100 shadow-casting lights (unless
  `debugdraw`), empty name, illegal file name characters (06 §2.2), an existing target in a
  new package (06 §2.3).
- **Test** (01 §18): requires hulls and a human spawn point; serialises the sub in memory,
  starts the test round without a level, returns to the editor rebuilt from that snapshot
  with an empty undo history.

## 3. Abyssal architecture

Decided in **ADR 0038**: the edited submarine is a document (the header and one lossless element for each entity) in the crate `abyssal-editor`, not a part of a running
simulation. Where the parts speak of "the World", of commands to the simulation thread or of replacement chains, the ADR takes their place: commands are functions on the document, and
an entity has a handle that stays the same.

## 4. Implementation order (phases)

Each phase builds, passes `AGENTS.md` §3 checks, and ends with its tests from the parts.

| Phase | Content | Parts | Done when |
|---|---|---|---|
| E0 | ADR 0038 (§3); user decisions D1–D3 settled | — | done 2026-12-26 |
| E1 (done 2026-12-26, see below) | **`.sub` writer** (no UI): value text, property registry shared by reader, writer and panel (03 Appendix A, 06 §5.5), header per type, every entity element, gzip; semantic round trip of all vanilla subs | 06 §5–§6 | install round-trip test passes (06 tests 1–5, 11–12) |
| E2 | Editor screen shell: enter/leave from the main menu, top bar (buttons inert where later phases fill them), camera, grid, editor draw path, visibility panel, lighting toggle, music, Escape/pause menu; load an existing sub read-only (load dialog without delete) | 01 §2–§6, §11–§12, §15, §19–§21; 05 §10–§14 | screenshot parity of the empty editor and of Humpback loaded |
| E3 | Entity menu and placement, selection, move/nudge, delete, copy/paste/duplicate, snap to grid, undo/redo with the history panel, context menu | 01 §5, §8, §10; 02 §1–§4, §9–§12 | 02 test plan |
| E4 | Transform widget, flips, resize handles, layers (panel, grouping, visibility) | 02 §5–§8; 01 §7 | 02/01 test plans |
| E5 | Property panel and entity panels, colour picker, linking, turret handles | 03 §1–§6 | 03 test plan |
| E6 | Hulls, gaps, door gaps, waypoints and spawn points (tools, HUDs, drawing), waypoint generation, `autohull` console command, linked submarines | 04 | 04 tests incl. generation fixtures checked against vanilla subs |
| E7 | **Save**: save dialog with the info panel, save procedure, validation report, preview capture, quick save, delete in the load dialog; autosave | 05 §2–§9, §12, §15; 06 §2–§4, §7 | round trip both ways (§5) |
| E8 | Test button and return | 01 §18 | test round starts and returns; state per 01 §18.3 |
| E9 | Wiring mode in the editor (wire picker, dummy), opening items (containers, interfaces, planters), circuit box deltas | 03 §7–§8, §10; `wiring.md` §9; 01 §9, §16 | 03 tests; wiring screenshot parity |
| E10 | Item assemblies (list, place, paste, save, delete), background reference images, ruler, file drops | 03 §9; 01 §13–§14; 05 §16 | 03/01 tests |

**E1 as built** (`abyssal-editor`): `catalogue` (the table of properties), `document` (opening, old versions, the middle, ids), `header`, `history` (commands, undo), `parts` (components and
values), `grid`, `selection`. All 301 submarines of the game go through it and load into the same entities; the headers of the 179 files of 1.15 keep their attributes,
order and values; the table's order and texts agree with every element of those files (`tests/round_trip_install.rs`). Not there yet: the order of the entity list
(02 §1.2), new entities beyond the short form (name, identifier, id, rectangle: what is not said loads from the prefab), files and packages (06 §2), the
report (06 §3), the picture (06 §4), autosaves (06 §7). The original has never opened a file written here.

E1 comes first because it is the compatibility-critical core and needs no UI; E2–E7 give a
usable editor that can open, change and save subs; E8–E10 complete parity. Sounds are part of
each phase (`AGENTS.md` §8 "Sound comes with the feature"): each part's Sounds section lists
them; nearly all are UI `guisound` types through `audio.md`.

## 5. Test plan (overall)

The detailed lists are in each part. Cross-part requirements:

1. **Unit tests** with hand-written fixtures only (`AGENTS.md` §7): grid helpers, entity list
   insertion, selection order, every undo command (do/undo/redo leave the same document),
   property text keys, value text, header orders, entity elements, validation checks,
   waypoint generation and `autohull` on small hand-made hull layouts.
2. **Install round trip, Abyssal → Abyssal** (`#[ignore]`, `ABYSSAL_GAME_DIR`): every 1.15.x
   vanilla `.sub` loads, is written by the editor writer without edits, and loads again into
   an identical entity list (ids, prefabs, rects, every known property, links, wires,
   containers); attribute sets/orders match Appendix A of 06.
3. **Original → Abyssal**: subs saved by the original's editor (vanilla files, the user's own
   subs, Workshop subs in `~/src/abyssal-test-mods`) load in Abyssal's editor with no reported
   errors and show the same entity count, wiring and header values in the info panel.
4. **Abyssal → original** (manual parity, under Wine/Proton; record in the ledger): a sub made
   and saved in Abyssal's editor for each type (player, outpost module, wreck, beacon, AI sub)
   opens in the original's editor and in its test mode with no console errors, identical
   entity count, wiring and header values; a sub saved by Abyssal after editing an original
   sub with every header option set is loaded identically by the original (06 tests 15–16).
5. **Editing parity** (manual, original running): scripted sequences (place, move, flip,
   resize, undo/redo, generate waypoints) in both editors, then save; both files must load to
   the same state (ids per 02 Decision 1).
6. **Screenshot parity** at 1920 × 1080 and 1280 × 720 (`play --screenshot` steps): editor
   with Humpback loaded, entity menu open on each category, property panel of a junction box,
   save dialog for each sub type, load dialog, warnings box, wiring mode.

## 6. UNVERIFIED (summary)

50 items, each with its exact check in the part: 01 (12: layer header click, group frame
lines, previously used cap, test round with dead crew, context menu over UI, edit-mode tick
box, grid line look, top bar height, waypoint visibility after generation, ruler zeros,
sub edge indicator, pause menu entries), 02 (10: click-reduce of a selection, ids after
undoing a delete, arrow-key undo entries, hidden handles with several selected, Ctrl+N/M
while typing, Ctrl+Z within 1 s of a property edit, wires after undoing a delete, overlap
list scaling, component overlays, duplicates' layer), 03 (11: property order, "set_color"
label, row height, close-on-click, tag strip scroll, assembly icon centre, layer shift on
assembly save, clipboard after assembly save, `FriendlyTag` multi-edit, string-list undo,
wire moved twice on assembly placement), 04 (3: crosshair at zoom > 2, hull volume number
format, waypoint click order), 05 (7: dialog geometry ×2, base price formula, Save with a
focused number box, ordinal sort, outpost module switch, empty autosave dropdown), 06 (7:
`DescriptionTag` on items, stale `dimensions`, Linux line breaks/gzip OS byte, hash-set
orders, preview after Test, Windows autosave path separators, rare property placement).

All need the running original (Windows build under Wine/Proton, `LOCAL.md`); batch them into
one parity session with the editor.

## 7. Decisions for the user (consolidated)

The parts list their decisions with options; related ones are merged here. Recommended
options in **bold**.

- **D1. Where the editor writes files** (05 D1, 06 D1 and D6, 03 D1; same question as
  `workshop-menu.md` §12.3). The original writes packages to `LocalMods/` in the game folder,
  autosaves to `Submarines/.AutoSaves` there, and assembly saves also touch
  `config_player.xml`; `AGENTS.md` §5 forbids writing into the install. Options: (a) Abyssal's
  own data folder only (subs not visible to the original until copied); (b) write into the
  install like the original (needs an `AGENTS.md` exception via ADR); **(c) Abyssal's own
  folder by default plus an explicit "Export to the game's LocalMods" action / opt-in
  setting**. Autosaves: **Abyssal's data folder** in every option.
- **D2. Unknown XML in edited subs** (06 D2): the original drops unknown attributes and
  elements; **preserve them with the lossless model** (AGENTS.md §5.1) or drop like the
  original.
- **D3. `filelist.xml` rewrite** (06 D5): the original rewrites the whole package file and
  drops comments, `modicon`, `requiresfreshsave`, entries that failed to load; **edit in place,
  changing only what the original changes**, or reproduce.
- **D4. Harmful quirks: reproduce or fix** (02 D3, 03 D2, 04 D3, 05 D2, 06 D3–D4). Recommended:
  fix those that lose data or are dangerous (overwrite before the duplicate prompt answer,
  overwriting another package's `filelist.xml`, circuit box state lost on bulk redo, layer
  shift and clipboard overwrite on assembly save, string lists not undoable, `autohull`
  ignoring its first answer, stale undo history after an autosave load); **reproduce visible
  UI behaviour** (Ctrl+N/M while typing, hidden handles, close-on-click, "set_color" label,
  wires not restored by undo).
- **D5. Undo coverage beyond the original** (02 D2, 04 D1): **keep flips, snap, layer moves,
  linking non-undoable for parity, but record each waypoint generation / `autohull` run as one
  command** (generators leave dangling entries in the original); or reproduce exactly.
- **D6. Ids after undo/redo** (02 D1): **new first-free ids like the original**, or keep old
  ids.
- **D7. Deterministic orders where the original is random** (01 D1–D2): subcategory order
  **by content load order**; category header **always the group's own category name**.
- **D8. Ladder start-node hull lookup in waypoint generation** (04 D2): **full hull list**
  (equals the original after a reload), or reproduce the stale per-sub grid.
- **D9. Debug-only original features** (03 D3: assembly "hide in menus" tick box,
  `SpecialTag`, holdable pose fields): **hidden as in the release build**.
- **D10. Scope of the first editor release** (new, coordinator): Steam Cloud backup (05 §6.2,
  06 §2.7) and the published-Workshop-id lookup need the Steam layer (ADR 0019); the planter
  editor (03 §7.6) needs a growables spec (written 2026-12-21: `growables.md`); the Workshop publishing flow is
  a separate phase 8 item. Options: **(a) phases E0–E10 without these three, which stay
  hidden/no-op until their layers exist**; (b) wait for them.

**Changed 2026-12-26 (ADR 0038)**: D6: entities that come back keep their ids.

**Decided 2026-12-21.** D1 by the user: the editor saves into Abyssal's own data folder by
default; an explicit "export to the game's LocalMods" action writes into the install only on
the user's request; autosaves always go to Abyssal's folder. D2–D10 by the coordinator
(design questions delegated by the user): the recommendations as written above.

## 8. Findings for other specs (applied 2026-12-21)

Collected from the parts' "Findings" sections. **Applied 2026-12-21**, each checked against the
reference, except as noted inline below: `submarine-format.md` §1.2, §2.3, §5 step 5, §6.6
(the vertical band stays **UNVERIFIED** with an in-game check); `map-entity-prefabs.md` §5.4;
`world-rendering.md` §3.6; `camera.md` §3; `ai-pathfinding.md` §2.4; `hull-water.md` §4.4;
`signals.md` §12.2 (**corrected**: `Width` is always written, but `DropOnConnect` is not saveable
and not editable in 1.15.40.0, so the current writer never emits it; the vanilla files that carry
it were saved by earlier builds — 06 Appendix A row annotated); `content-packages.md` §1.1;
`campaign-setup.md` §4.4, §5.4, §10.2 (ordinal comparison; `new_game.rs` still uses the withdrawn
rule — code change needed); `circuit-box.md` §8.7; `gui-layout.md` §10.8 multi-select, §10.8.1
number input, §10.8.2 colour picker (pointer); `ui-style.md` §3 aspect-ratio adjustment;
`debug-console.md` command table (**corrected**: `editsubs <path>` uses the plain submarine loader
before entering the editor, only `converttowreck` uses the editor's load procedure, as 05 §14
already says); `machine-interfaces.md` §17 (pointer to 03 §4.8, from 03's findings). Not applied:
the two missing specs (file browser, growables) — written 2026-12-21: `file-browser.md`,
`growables.md`.

- `submarine-format.md`: §1.2 type-specific attributes misattributed (`SoldByFaction`,
  `MinReputationToBuy` are general; difficulty range and `MissionTags` apply to wrecks,
  beacons and AI subs; AI `Commonness` missing) (05); §2.3 rotation wrap ranges differ for
  items, vertical flip wrap (02); entity list insertion order unspecified, now in 02 §1.2
  (02); §6.6 room-name fallback and its vertical test (04).
- `map-entity-prefabs.md` §5.4: the grid is drawn at depth 0, not 0.6 (01).
- `world-rendering.md` §3.6: lighting is a visibility-panel tick box; background images are
  drawn after batch D in image editing mode (01).
- `camera.md` §3 caller table, editor row: movement is off with a focused text input or with
  Ctrl held outside an entity drag; the mode is irrelevant (01).
- `ai-pathfinding.md` §2.4: summary incomplete (floor ray hit, narrow hulls, stairs, ladder
  start, gap windows, no outside ring for ruins/outpost modules, `Shuttle` wall pull) (04).
- `hull-water.md` §4.4: a gap resize's orientation change does not re-link (04).
- `signals.md` §12.2: wire `Width` is always written, `DropOnConnect` when not default (06).
- `content-packages.md` §1.1: the editor writes `AccentColor` in the `{R:… G:… B:… A:…}` form
  and drops several attributes (06).
- `campaign-setup.md` Abyssal note 2: shipped builds use invariant globalisation, so string
  sorting is ordinal (05).
- `circuit-box.md` §8.7: component panel property set, greying, read-only when locked,
  holdables skipped (03).
- `gui-layout.md`: no colour picker, number input (live unclamped value) or multi-select
  dropdown yet (03, 05); `ui-style.md`: no aspect-ratio adjustment (03).
- `debug-console.md`: `autohull` prompts, `converttowreck` and `editsubs` use the editor's
  load procedure (04, 05).
- Missing specs: the generic file browser (`C/GUI/FileSelection.cs`), growables (planter
  "Apply"). **Written 2026-12-21**: `file-browser.md`, `growables.md`.

## 9. Ledger notes (applied 2026-12-21)

Each part's "Ledger notes (to apply)" section lists its files. For the shared screen file,
merge the parts' notes into one entry:

- `ledger/screens.toml`, `Barotrauma/BarotraumaClient/ClientSource/Screens/SubEditorScreen.cs`
  → keep `studying`; append "Sub editor master spec: screen, layout, entity menu, layers,
  history, modes, context menu, camera, grid, ruler, images, dummy, autosave timer, Test,
  update/draw order (spec: docs/specs/sub-editor/01-screen.md); selection helpers, snap to
  grid, paste assembly, prefab choice, undo storage (02-entity-editing.md); colour picker,
  wiring panel, opened items, assembly save (03-properties.md); waypoint generation entry,
  autohull (04-hulls-gaps-waypoints.md); save dialog, load dialog, delete, file drop
  (05-sub-info-and-load.md); save procedure, validation, autosave, image capture
  (06-saving.md)."
- New ledger entries suggested by the parts: `RectangleExtensions.cs` (`ledger/extensions.toml`,
  04), `L/Extensions/StringFormatter.cs` (03), and the source 05's ledger table marks as having
  no entry.

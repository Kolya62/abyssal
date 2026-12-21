# Objective list in the top-right corner (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the list of objectives
("tasks") that the original shows in the top-right corner during a round: the component that
builds it, what can put entries into it, how entries appear, complete, fail and disappear,
the code-built layout at 1920×1080, styles, animations, sounds and texts, and what it shows
in Abyssal's `play --sub`.

Part of the crew/orders feature set (`crew-and-orders.md`, `chat.md`); kept in its own file.

Not covered: the scripted event system that drives it (event prefabs, actions, labels,
targets — a future `events.md`; only the two actions that touch the list are described, and
only their list-related attributes), the message boxes those actions open (`gui-layout.md`
§10.10 message box; tutorial-style boxes later), the tutorial video player, mission
information (tab menu, mission HUD icons `character-hud.md` §11.3, mission progress bars
`character-hud.md` §15), the PvP score display that reuses the same screen area, and the
multiplayer transport of objectives (server → client with target tags).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet (§9).

Related: `character-hud.md` (CHUD: §2 HUD areas, §4 order), `gui-layout.md` (GL), `ui-style.md`
(US), `texts.md`, `audio.md` (AU), `game-loop.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources

- `C/GameSession/ObjectiveManager.cs` (the list, segments, info boxes, video hook)
- `C/GUI/HUDLayoutSettings.cs` (the list area; via CHUD §2)
- `S/Events/EventActions/EventObjectiveAction.cs`, `C/Events/EventActions/EventObjectiveAction.cs`
- `S/Events/EventActions/MessageBoxAction.cs`, `C/Events/EventActions/MessageBoxAction.cs`
- `S/GameSession/GameSession.cs` (reset at round start, UI reset at round end),
  `C/GameSession/GameSession.cs` (update-list insertion)
- `C/GameSession/GameModes/Tutorials/Tutorial.cs` (reset and clear calls only),
  `C/GameSession/GameModes/TestGameMode.cs` (no objectives; optional test event)
- Install: `Content/UI/style.xml` (`ObjectiveIndicatorIncomplete`, `ObjectiveIndicatorCompleted`,
  `MissionFailedIcon`, `GUIBackgroundBlocker`), `Content/Tutorials/TutorialEvents.xml`,
  `Content/Tutorials/CampaignTutorialEvents.xml`, `Content/Events/TraitorEvents.xml` (the only
  vanilla users), `Content/Texts/*`.

---

## 0. Short answers

- **Component**: the client's global **objective manager** (one static list, not per
  character), shown in the HUD's "tutorial objective list area".
- **Entries come only from scripted events**: the event action `EventObjectiveAction` (add,
  complete, fail, remove) and the `objectivetag` of `MessageBoxAction`. Missions do **not**
  put anything into it. In vanilla only the tutorials, the campaign tutorial events and the
  multiplayer traitor events use it, so in a normal campaign round, a mission round or the
  editor test mode the corner is **empty and nothing is drawn**.
- `play --sub` therefore shows nothing there, exactly like the original's test mode
  (Decision 1 only concerns an optional way to run an event).

---

## 1. Data

**Segment** (one entry): identifier; objective text (the text for its objective tag,
falling back to the tag itself, with `[InputName]` placeholders replaced by key names,
`texts.md`); kind — *objective* (plain), *message box* (clicking reopens a message box) or
*info box* (legacy: a text/video box); "can be completed" (default true for both actions);
"completed" flag; parent identifier (sub-objective); UI references (row frame, text, state
icon, invisible button). For info boxes also a text tag, width, height (default 450 × 80),
video file and auto-play flag.

**Manager state**: ordered list of active segments; the list frame and its layout group;
the info box and the "content running" flag (info box or video open); the screen settings
the frame was built for (resolution, g, display mode).

## 2. Sources of entries

### 2.1 `EventObjectiveAction` (event action; runs once when the event reaches it)

Attributes (case-insensitive, `xml-reading.md`): `type` (`Add` default, `AddIfNotFound`,
`Complete`, `CompleteAndRemove`, `Remove`, `Fail`, `FailAndRemove`, legacy `Trigger`),
`identifier` (fallback attribute `id`), `objectivetag` (legacy; for add the text tag defaults
to the identifier), `parentobjectiveid`, `canbecompleted` (default true), legacy
`autoplayvideo`, `texttag`, `videofile`, `width`, `height`, and `targettag` (multiplayer only:
which characters' clients see it; ignored in single player). A `texttag` on a non-`Trigger`
action and a `<Replace>` child are content errors (reported, the action still works).

Effects:
- `Add`: a new plain segment (text tag = `objectivetag` if set, else the identifier),
  appended (§3.1). `AddIfNotFound`: the same unless a segment with that identifier is active.
- `Trigger` (legacy): an info box segment: the info box opens at once (§6); when it closes
  (or its video ends) the segment joins the list if its text is not empty.
- `Complete` (§4.1), `Fail` (§4.2), `Remove` (§4.3), and the two combinations (complete or
  fail, then remove).

### 2.2 `MessageBoxAction` with `objectivetag`

When the action creates a message box (`type` `Create`) or connects one (`ConnectObjective`)
and has an `objectivetag`: the message box opens (boundary) and a message-box segment is made
with identifier = `identifier` (else the box's text tag), `objectivecanbecompleted`
(default true), `parentobjectiveid`; clicking its row reopens the same message box.
`Create` appends it (§3.1). `ConnectObjective` does not add a row: it turns an **existing**
segment with that identifier into a message-box segment (clickable, reopening this box); no
existing one → nothing.

### 2.3 Round lifecycle

- **Round start** (after missions start, before the event manager starts): the list is
  cleared and the frame rebuilt.
- **Round end**: only the info box and video are closed; the list itself stays (it is
  invisible outside the game screen) until the next round start.
- Tutorials also reset the list when they start and clear the running content. The
  tutorial death flow and quitting a tutorial do **not** clear the list; only the next
  start does (`tutorial-runtime.md`; applied 2026-12-21).

## 3. Layout and appearance

### 3.1 Frame and rows

- **List frame**: built from the tutorial objective list area (CHUD §2.2; 1920×1080 at
  hudscale 1: **(1451, 72, 458, 776)**, i.e. from the right of the screen centre to the right
  edge minus p, from below the top buttons down to the affliction row), no style, not
  focusable. Inside: a vertical layout group 1 × 1, child anchor `TopLeft`, absolute spacing
  **s** = trunc(Font line height) (US §2.5: 1.8 × the hinted height of `T`; ≈ 18 px with the
  vanilla 14-px font at 1080p, UNVERIFIED O1).
- **Shown** (added to the GUI update list, with order −1, i.e. under every normal HUD
  component) only while there is at least one active segment and the campaign UI is not
  open. Rebuilt when the resolution, g or the display mode changed (§3.4).
- **Row** (per segment): a frame, relative size (1, 0.1) of the group, minimum height s,
  no style, focusable; placed in list order (top to bottom, spacing s). A sub-objective is
  inserted right after its parent and the parent's existing sub-objectives (the active list
  is reordered the same way); an unknown parent → treated as a top-level row at the end.
  - **Text**: wrapped text block, Font, default text-block style (colour and padding from
    the style), transparent background, width = row width − s (top level) or − 2 s
    (sub-objective), anchor `TopRight`; its measured height becomes its fixed size, and the
    row's height := that height (≥ s); the row becomes fixed-size.
  - **State icon**: an s × s image at the row's top-left (sub-objective: x + s), style
    `ObjectiveIndicatorIncomplete` (`UIAtlasGeneral.png` 1, 107, 46, 46, nine-slice, colour
    (200, 100, 150)).
  - **Button**: an invisible, style-less button covering the text, tooltip `Tutorial.Objective`;
    focusable (and clickable) only for message-box and info-box segments: click reopens the
    message box, or the info box text (§6), or replays the auto-play video.
  - 1080p, s = 18 (UNVERIFIED): top-level text (1469, y, 440, h), icon (1451, y, 18, 18);
    sub-objective text (1487, y, 422, h), icon (1469, y, 18, 18); first row y = 72, next row
    y = previous y + previous h + 18.
- In a campaign whose saved metadata has a true flag named after the segment identifier, the
  row is shown completed at once (no flash).

### 3.2 Appearing

The row starts with its x offset = screen width − list x (1080p: 469, fully off-screen to the
right) and slides to x 0 over **1.5 s** (SmoothStep, GL §2.7); the group re-lays out when it
arrives. Other rows do not move during the slide (new rows are added at the bottom, child
rows push the rows below them down at once).

### 3.3 Disappearing

Remove (§4.3): the icon and the text fade out over 1.5 s, the row fades out over 1.5 s and is
then removed, while it slides back to the off-screen x over 1.5 s; its button stops working at
once. When it is removed the segment leaves the active list and the group re-lays out (the
rows below jump up; no animation). During the 1.5 s the segment still counts as active.

### 3.4 Rebuild

On a resolution, g or display-mode change, a new list frame is built and every active segment
gets a new row in list order (new rows: slide-in again, incomplete icon — completion and
failure shown before are **lost** unless restored from campaign metadata; derived quirk,
UNVERIFIED O2).

## 4. State changes

### 4.1 Complete

Only for an active segment that can be completed and is not completed yet. The completed
flag is set; if the icon already has the target style nothing else happens; else the icon
takes style `ObjectiveIndicatorCompleted` (`UIAtlasGeneral.png` 871, 212, 123, 167, keeps
its aspect, colour (154, 213, 163) — a check mark), the row flashes `gui.Green` for 0.35 s as a
rectangle flash (GL §4.5), and the button stops working. (Tutorial analytics hook.)

### 4.2 Fail

For any active segment (no "can be completed" check): as §4.1 with style `MissionFailedIcon`
(`UIAtlasGeneral.png` 862, 34, 140, 163, colour (245, 105, 105)) and a `gui.Red` flash.

### 4.3 Remove

§3.3. Unknown identifier → nothing.

### 4.4 Queries used by events and tutorials

Is a segment active; get a segment; all active segments completed (none, or each either
cannot be completed or is completed); any segments.

## 5. Sounds

Adding, completing, failing and removing rows make **no sound**. Clicking a clickable row
(message-box or info-box segment) plays `Select`: its invisible button has no style but keeps
the default button click sound (AU); plain objective rows are not clickable and silent. The
legacy info box plays `UIMessage` when it opens (§6). Message boxes: boundary.

## 6. Legacy info box (brief; only reachable through `type="Trigger"` and tutorials)

A full-screen blocker (style `GUIBackgroundBlocker`, black × 0.8 nine-slice) with a centred
frame: width = int(width × g); height = int((height + 60) × g) + wrapped text height + (title
height + int(150 g) when there is a title); title (the text for the segment identifier,
LargeFont, centred, colour (253, 174, 0)); text (rich, wrapped); a row with a `Video` button
(when a video can be started) and an `OK` button (style `GUIButtonLarge`). It flashes green
and plays `UIMessage`. OK closes it and continues (adds the segment to the list, or starts
the auto-play video). Escape closes it (or stops the video) first, before any other Escape
action. Video playback: boundary.

## 7. Texts

| Key | Use |
|---|---|
| the objective tag / identifier of each segment (event content, e.g. `tutorial.campaign.objective_missions`) | row text |
| `Tutorial.Objective` | row tooltip |
| segment identifier, its text tag, `Video`, `OK` | legacy info box |

No Abyssal-own strings.

## 8. Abyssal `play --sub`

The original's editor test mode starts the round through the normal path (the list is reset
and empty) and runs no events unless the editor's "test event" option was used; that option
creates the chosen event, pins it, and adds a "Create" button (`create` text, 128 × 64,
top-centre, 32 px down) to spawn more instances. With no event, the top-right corner shows
nothing. Abyssal has no event system yet, so `play --sub` shows nothing there either — this is
the original's behaviour, not an Abyssal choice. The list can still be implemented now (it is
pure UI with five operations) and tested with a debug command until events exist.

## 9. UNVERIFIED (running game)

- O1 Row spacing and icon size s at 1920×1080 (expected 18 px): start the tutorial, measure
  the icon and the gap between two objectives.
- O2 Change the resolution while a completed objective is listed in a tutorial: does its check
  mark turn back into the incomplete icon?
- O3 Slide-in from the right edge over 1.5 s and fade/slide-out on removal (record the
  tutorial's first objectives).

## 10. Test plan

Unit tests with hand-written fixtures (a minimal event with `EventObjectiveAction`s and a
`MessageBoxAction` with `objectivetag`, a minimal style with the three icon styles):
- add / add-if-not-found / duplicate identifiers; sub-objective insertion order with several
  children and an unknown parent;
- complete refused when "can be completed" is false or already completed; fail always;
  completing twice does nothing; complete-and-remove; fail-and-remove;
- remove keeps the segment active until the 1.5-s fade ends, then re-layout;
- row geometry at 1080p for one-line and wrapped texts, indentation of children;
- visibility: hidden with no segments, hidden with the campaign UI open; update order −1;
- round start clears; round end keeps the list;
- `ConnectObjective` converts an existing row into a clickable one and does nothing otherwise;
- campaign metadata flag marks a new row completed without a flash.

Parity: screenshot of the vanilla tutorial's first objective list against the original (O1, O3).

## Decisions for the user

**Decided by the user (2026-12-20): (a)**: the corner stays empty in `play --sub`; the list is implemented now and tested with a debug console command `objective add|complete|fail|remove <id>`.

1. **Showing objectives in `play --sub`** (the original shows none there): (a) leave the
   corner empty until the event system exists, and implement the list now with a debug
   console command (e.g. `objective add|complete|fail|remove <id>`) for testing (recommended);
   (b) also add a `play --event <id>` option like the editor's "test event" once events
   exist.

## Cross-spec fixes made with this spec

- `character-hud.md` §2.5 and §17: the objective list uses the tutorial objective list area
  (this spec); the "objective anchor" area is used only to compute the crew area height.

## Ledger notes (to apply)

`ledger/gamesession.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/ObjectiveManager.cs`: `todo` →
  `studying`, source `reference`, notes "Top-right objective list, segments, legacy info box.
  (spec: docs/specs/objectives-hud.md)".

`ledger/events.toml`:
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventActions/EventObjectiveAction.cs` and
  the client part: notes "List effects only (spec: docs/specs/objectives-hud.md §2.1)".
- `Barotrauma/BarotraumaShared/SharedSource/Events/EventActions/MessageBoxAction.cs` and the
  client part: notes "Objective tag only (spec: docs/specs/objectives-hud.md §2.2)".

## 11. Implementation status (Abyssal)

Code: `crates/abyssal-ui/src/hud/crew/objectives.rs` (list, operations, animations, draw),
tests in `abyssal-ui` `hud/crew/tests.rs` (`objective_states`). The corner stays empty in
`play --sub` (Decision 1). Until the debug console exists, the environment variable
`ABYSSAL_OBJECTIVES` runs operations at start, e.g.
`ABYSSAL_OBJECTIVES="add:a,add:b/a,complete:b,fail:a,remove:a"` (`CrewView::debug_objectives`).

2026-12-21: the list follows the events engine (`ObjectiveList::sync` from the engine's
`EventUi::Objectives`, `crates/abyssal/src/view/events.rs`); message-box segments (§2.2) reopen
their box when clicked (`connect_message_box`, `clickable_at`, `Select`).

Done: §1 segments, §2.1 add / add-if-not-found / complete / fail / remove, sub-objective
order, §3.1 rows (spacing from the `Font` height of `T`), §3.2 slide-in, §3.3 fade-out
removal, §4 state changes with flashes, §4.4 queries. Not done: message-box and info-box
segments (§2.2, §6), campaign metadata, rebuild on resolution change (rows simply re-lay
out), event actions (no event system).

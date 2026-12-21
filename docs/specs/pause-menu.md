# Pause menu (behaviour spec)

The small framed menu that Escape opens over a running game (and over editors and lobby
screens): a column of buttons — Resume, Settings, the exits of the current game mode and
the quit-to-main-menu entry — on a darkened screen. This spec covers when Escape opens and
closes it (the whole global Escape chain, since the menu is its last step), the layout with
rectangles at 1920×1080, the entries and their order per game mode, what each entry does,
the verification prompts, pausing, input blocking, drawing order, sounds and texts. The
exits themselves are specified elsewhere: single-player campaign exits in `round-flow.md`
§14 (retry, save and quit, quit), the settings overlay in `settings-menu.md` §1.2.

Abbreviations: GL = `gui-layout.md`, US = `ui-style.md`, GLP = `game-loop.md`,
RF = `round-flow.md`, SM = `settings-menu.md`, CHUD = `character-hud.md`,
IH = `inventory-hud.md`, INT = `interaction.md`, CO = `crew-and-orders.md`,
TM = `tab-menu.md`, DC = `debug-console.md`, CAM = `camera.md`, MM = `main-menu.md`.
"Derived" = computed from the rules of those specs, not observed on screen. g = GUI scale
(US §3). Rectangles are at 1920×1080, HUD scale 1, text scale 1, English, unless stated.

## Short answers

- **Escape in a round** (nothing else open): opens the pause menu; Escape again closes it.
  It does **not** leave the game. Escape first closes, one per press and in this order:
  a focused text box (chat, console input), a verification prompt, the round summary, the
  tutorial content, the tab menu, the bug-report box, the pause menu itself, the campaign
  interface. An open health window, an open item interface (container, machine) or the
  command interface keep Escape for themselves (they close; the pause menu does not open).
- **Entries** (top to bottom): Resume, Settings, then by mode —
  single-player campaign: Retry, [Save and Quit], Main Menu;
  editor test mode: Return to editor, Main Menu;
  multiplayer: [Server lobby], [Save and Quit], [End round], Main Menu;
  tutorial and other screens: Main Menu.
  The last entry (`PauseMenuQuit`) returns to the **main menu**; there is no "exit the
  game" entry. Quitting the application is done from the main menu.
- **Pausing**: in single player (and in multiplayer before a round starts) the open pause
  menu or settings overlay stops the world (no simulation, no screen update). In a running
  multiplayer round nothing pauses.
- **Sounds**: none for opening or closing; the buttons play the default click `Select`.

---

## Sources

Reference source (paths relative to the reference repo root; `C/` =
`Barotrauma/BarotraumaClient/ClientSource/`, `S/` = `Barotrauma/BarotraumaShared/SharedSource/`):

- `C/GUI/GUI.cs` — the pause menu (toggle, build, entries per mode, button handler,
  verification prompt, colours), the settings overlay container and its open/close
  property, the input-blocking menu rule, the toggle-prevention flag, the order of the
  persisting elements in the GUI update list.
- `C/GameMain.cs` — the global Escape chain, the pause decision, the focus-loss pause,
  quitting to the main menu (with and without save), the bug reporter box.
- `C/GUI/GUITextBlock.cs` — auto-scale-and-normalize of the button labels.
- `C/GUI/GUIMessageBox.cs` — the verification prompt box (via GL §10.10).
- `S/GameSession/GameModes/TestGameMode.cs`, `C/GameSession/GameModes/TestGameMode.cs` —
  the round-end callback of the test mode.
- `C/Screens/SubEditorScreen.cs`, `C/Screens/LevelEditorScreen.cs`,
  `C/Screens/EventEditor/EventEditorScreen.cs` — what "end round" of a test mode does
  (back to the editor); the editors reset the toggle-prevention flag on selection.
- `C/GameSession/GameModes/SinglePlayerCampaign.cs`, `C/GameSession/GameModes/MultiPlayerCampaign.cs`,
  `C/GameSession/GameModes/Tutorials/Tutorial.cs` — when the toggle is prevented.
- `C/Characters/Character.cs` — camera offset while the menu is open; item interface closed
  by Escape (focus-on-selected items).
- `C/Items/Inventory.cs` — the inventory update stops while the menu or the overlay is open.
- `C/GameSession/GameSession.cs` — the tab menu's own Escape handling (TM §2.3).
- `C/DebugConsole.cs` — the console's own Escape handling (DC §3.3).
- Install data: `Content/UI/style.xml` (styles `GUIFrame`, `GUIButton`,
  `GUIBackgroundBlocker`, `GUIBugButton`, `GUIMessageBox.Default`), the text files
  (keys in §11).

## 1. Terms

- **Pause menu open** (flag *P*): the menu is shown and updated.
- **Settings overlay open** (flag *S*): the in-game settings menu (SM §1.2) is shown.
  *P* and *S* are never both true after a toggle: toggling the pause menu always clears *S*
  first, and the Settings entry clears *P* before setting *S*.
- **Toggle prevented** (flag *X*): set by game modes while a scripted sequence must not be
  interrupted (§3.3).
- **Item interface active**: the controlled character has a selected item and that item
  has an active interface with a frame, or the view target is an item whose prefab focuses
  the camera on selection (INT §14, periscope-like items).
- **Gameplay screen**: the game screen (rounds and test modes); the editors and lobby
  screens are not.

## 2. The global Escape chain

Runs once per client tick in the global key stage (GLP §1.3 step 5.1), before the pause
decision and before the screen update, and only when Escape was hit this tick **and the
game window is active** (has focus). The first matching case consumes the press; the later
cases are not checked:

1. A text box has keyboard focus → it loses focus (deselect). Nothing else.
2. The platform social overlay is open → close it (Steam overlay; out of scope).
3. The visible message box is a **verification prompt** (§7) → close it (same as "No").
4. The visible message box is a round summary whose continue button is visible → remove it.
5. Tutorial/objective content (video or popup) is running → close it.
6. The tab menu is open → close it (TM §2.3).
7. The visible message box is the bug-report box (§9) → close it.
8. A code-mod hook consumes the key (plugin interface; none in vanilla).
9. The pause menu is open → **toggle** (close it, §3.1).
10. A campaign interface (store, map, crew …) is shown and not forced → hide it.
11. Otherwise, if **all** of these hold, **toggle** the pause menu (open it, §3.1):
    - there is no controlled character, or no item interface is active (§1);
    - no health window is open (CHUD §7.1);
    - the command interface is closed (CO §7.11);
    - not (sub editor screen, not in wiring mode, and the controlled character has a
      selected item).

If case 11's conditions fail, the chain does nothing; the open window closes in its own
update later in the same tick: the health window (CHUD §7.1 "Escape always closes"), the
item interface (INT §14.3), the command interface (CO §7.12). Those updates are part of the
screen update, which does not run while the game is paused (§4) — see §13 quirk 2.

Other Escape users in the same tick, after this chain:

- The **debug console** checks Escape in its own update (DC §3.3). Its input box normally
  has the focus while it is open, so case 1 takes the press and the console then closes in
  its own update: one press closes the console and does not open the pause menu.
- The **tab menu**'s own update (TM §2.2) also reacts to Escape; because case 6 has already
  closed it, it finds no menu (TM §2.3, including the chat-focus quirk).
- An interrupting **camera transition** (CAM §10) may be skipped by Escape independently.
- The settings menu's key-rebinding wait (SM §6.3) is cancelled by Escape in its own
  coroutine; the chain has already acted (case 11: closes the overlay and opens the pause
  menu, §3.1), so the overlay is gone (derived; UNVERIFIED U3).

Not in the chain: the settings overlay. With *S* set and *P* clear, Escape falls through to
case 11 and toggles the pause menu, which first clears *S*: one press closes the overlay
**and** opens the pause menu (SM §1.2).

## 3. Opening and closing

### 3.1 Toggle

Toggling does, in order:

1. If the selected screen is the **main menu** → nothing (refused; MM §9).
2. If toggling is prevented (*X*, §3.3) → nothing.
3. *S* := false (closes the settings overlay with the close rules of SM §11.3).
4. *P* := not *P*. When this closes the menu, its frame is discarded.
5. When this opened the menu:
   a. the inventory drag is cancelled (dragged items dropped back, no dragged inventory;
      IH);
   b. the menu is **built anew** (§5, §6) for the current screen, session and game mode.
      Nothing of a previous opening is kept.

The menu is not rebuilt while it stays open: entries reflect the state at opening (e.g.
whether Save and Quit is offered, §6.2).

### 3.2 Other ways to open or close

- **Window focus lost** (release builds only): each client tick, in single player (no
  network session), if the window is not active, the game is not paused yet, the setting
  `pauseonfocuslost` is on (`settings.md`, default on) and the selected screen is not the
  main menu, the server list, the server lobby, the sub editor or the level editor → toggle
  (open) and treat this tick as paused. Regaining focus does not close the menu.
- An entry without verification closes the menu (*P* := false) **before** running its
  action (§7.1).
- Confirming a verification prompt closes the menu (*P* := false) before the action (§7.2).
- The Settings entry closes the menu and opens the overlay; leaving the overlay with its
  Close/Cancel button returns straight to the game (the pause menu does not come back;
  SM §1.2).
- Quitting to the main menu (RF §14.3) clears the session; the main menu refuses the menu
  from then on (§3.1 step 1).

### 3.3 Toggle prevention

*X* is a plain flag set and cleared by game code:

- single-player and multiplayer campaign: true while the round-start slideshow has not
  shown its last text (RF §6.2), false afterwards;
- tutorials: true from the moment the tutorial character dies (death sequence) and from
  the moment a completed tutorial starts its ending (it first waits until the pause menu
  is closed); reset to false when the controlled character is gone and no completion
  sequence runs (rules: `tutorial-runtime.md` §3.1, §5.1, §6);
- the sub editor, level editor, event editor and server lobby reset it to false when they
  are selected.

While *X* is true neither Escape nor focus loss opens or closes the menu.

## 4. Pausing and input blocking

- **Paused** (GLP §1.4): debug console open, or debug pause, or *P*, or *S*, or tutorial
  content running in a tutorial mode — **and** not in a running multiplayer round. While
  paused: no screen update (no simulation, no HUD/character updates, no camera movement
  except the console's free camera), coroutines still step, unpaused time stops, the
  interpolation factor is frozen (GLP §1.4).
- **Input-blocking menu** (true while any of: *P*, *S*, the social overlay, the debug
  console, the tab menu, a mode-requested pause, the campaign interface, an unfinished
  visible slideshow): the controlled character gets no gameplay input (keys, mouse
  actions). In a running multiplayer round this is what keeps the character still while
  the menu is open, since the world is not paused there.
- The inventory update returns early while *P* or *S* (IH): no slot hover, no dragging.
- The camera's mouse offset is forced to 0 while *P* (CAM §4 step 1).
- The GUI still runs: the menu's own update list (§10) gets mouse and keyboard input; the
  HUD components underneath are covered by the full-screen root frame and the blocker, so
  they get no hover or clicks.

## 5. Layout

All sizes relative to the parent unless stated; layout rules per GL §2–§3.

### 5.1 Hierarchy

1. **Root**: a frame without style, relative size (1, 1) of the canvas, anchor `Center`.
   It is the component added to the GUI update list (§10).
2. **Blocker**: child of the root; relative size = the canvas' relative size (covers the
   whole screen also on ultrawide screens, GL §2.1), anchor `Center`, style
   `GUIBackgroundBlocker`.
3. **Inner frame**: child of the root (after the blocker); relative size (0.13, 0.3),
   anchor `Center`, min size **250 × 300** px (absolute, not scaled), default `GUIFrame`
   style.
4. **Bug-report button** (§9): child of the inner frame; relative size (0.1, 0.07), anchor
   `TopRight`, relative offset (0.06, 0.06) (mirrored inwards, GL §2.3), style
   `GUIBugButton`, no text, ignored by layout groups.
5. **Button column**: child of the inner frame; vertical layout group, relative size
   (0.7, 0.8), anchor `BottomCenter`, relative offset (0, 0.06) (upwards from the bottom),
   child anchor `TopLeft`, absolute spacing trunc(15 × g), no relative spacing, no
   stretch.
6. **Entry buttons**: children of the column in entry order (§6); relative size (1.0, 0.1),
   default `GUIButton` style (its `Size` table fixes the height: 37 px at 1920×1080,
   US §1.4), label centred, default button label font (the style's `subheading` font).

### 5.2 After the buttons are created

1. **Normalize labels**: every entry button's label is laid out with horizontal
   auto-scaling, then all labels get the smallest resulting text scale (starting from
   max(first label's scale, 1)) and auto-scaling is switched off (GUITextBlock
   auto-scale-and-normalize; the same procedure as `machine-interfaces.md` §2.8). The
   bug-report button has no label and is not included.
2. **Grow the inner frame**: its min size becomes (250, max(trunc(Σ over the column's
   children of (child height + column spacing) / 0.8), **250**)). The second operand is
   the previous min **width** (250), not the previous min height (300) — so the min height
   can drop from 300 to 250 (quirk, reproduce; derived). The children counted include
   every child of the column, i.e. the entry buttons only. The frame resizes and its
   children follow (GL §2.4).

### 5.3 Derived geometry

1920×1080, g = 1, spacing 15, button height 37. Inner frame width trunc(0.13 × 1920) =
249 → raised to the 250 minimum; height trunc(0.3 × 1080) = 324 unless the min height is
larger.

| Entries *n* | Σ(37+15)·n / 0.8 | Inner frame (x, y, w, h) | Column (x, y, w, h) | Buttons |
|---|---|---|---|---|
| 3 | 195 → min h 250 | 835, 378, 250, 324 | 873, 424, 175, 259 | y 424, 476, 528 |
| 4 | 260 → min h 260 | 835, 378, 250, 324 | 873, 424, 175, 259 | y 424, 476, 528, 580 |
| 5 | 325 → min h 325 | 835, 378, 250, 325 | 873, 424, 175, 260 | y 424, 476, 528, 580, 632 |

(Column: width trunc(250 × 0.7) = 175, height trunc(h × 0.8), bottom edge trunc(h × 0.06)
above the frame's bottom; x = 835 + 125 − 87. Buttons: 175 × 37, stacked from the column
top with 52 px steps. Frame y = 540 − h/2 (integer division).) The bug-report button at
n = 4: trunc(250 × 0.1) = 25 × trunc(324 × 0.07) = 22 px, its top-right corner
(trunc(250 × 0.06), trunc(324 × 0.06)) = (15, 19) px inside the frame's top-right corner:
x 1045…1070, y 397…419.

1280×720 (g = 0.667, spacing 10, button height 35 by the style's `1280,800` entry):
initial frame trunc(166.4) → 250 × max(216, 300) = 300; with 4 entries Σ(35+10)·4 / 0.8 =
225 → min height max(225, 250) = **250**, so the frame becomes 250 × 250 (the quirk of
§5.2 step 2 makes it smaller than the first min size).

## 6. Entries per mode

### 6.1 Order

Always first: **Resume** (`PauseMenuResume`, no verification, no action besides closing),
**Settings** (`PauseMenuSettings`, no verification, opens the overlay, §8).

Then, only when the selected screen is the **game screen** and a game session exists, by
game mode (exactly one row applies):

| Mode | Entries (in order) |
|---|---|
| single-player campaign | **Retry** (`PauseMenuRetry`, verification `PauseMenuRetryVerification`); **Save and Quit** (`PauseMenuSaveQuit`, verification `PauseMenuSaveAndReturnToMainMenuVerification`) only if the loaded level is a friendly outpost level, the crew-dead flag is false and the session does not forbid saving (RF §14) |
| test mode (sub editor, level editor or event editor "Test") | **Return to editor** (`PauseMenuReturnToEditor`, no verification) |
| multiplayer (mode not single-player and a network client exists — also on the host's own client) | **Server lobby** (`ReturnToServerlobby`, verification `PauseMenuReturnToServerLobbyVerificationSelf`) unless this client is the server owner; then, only with the `ManageRound` permission: **Save and Quit** (`PauseMenuSaveQuit`, verification `PauseMenuSaveAndReturnToServerLobbyVerification`, red, §6.3) if the mode is a campaign, the loaded level is a friendly outpost level and saving is not forbidden; **End round** (`EndRound`, red) with verification `PauseMenuReturnToServerLobbyVerification` in a campaign, else `EndRoundSubNotAtLevelEnd` |
| any other session mode (tutorials, single-player missions) | none |

Always last: **Main Menu** (`PauseMenuQuit`):

- with a game session, or on the character editor or sub editor screen: verification
  `PauseMenuQuitVerificationEditor` when there is **no** session (editors), else
  `PauseMenuQuitVerification` (what the editors do on quit: `character-editor/01-screen.md`
  §2.2–§2.3, `sub-editor/01-screen.md` §21);
- otherwise (no session, other screens such as the server lobby or the server list):
  no verification.

Resulting lists:

| Situation | Buttons |
|---|---|
| single-player campaign, outpost, saving allowed | Resume, Settings, Retry, Save and Quit, Main Menu |
| single-player campaign, elsewhere | Resume, Settings, Retry, Main Menu |
| editor test mode | Resume, Settings, Return to editor, Main Menu |
| tutorial | Resume, Settings, Main Menu |
| sub editor (no session) | Resume, Settings, Main Menu (editor verification) |
| multiplayer, plain client | Resume, Settings, Server lobby, Main Menu |
| multiplayer host with campaign save allowed | Resume, Settings, Save and Quit, End round, Main Menu |
| multiplayer client with `ManageRound`, not owner, non-campaign | Resume, Settings, Server lobby, End round, Main Menu |
| server lobby / server list (no session) | Resume, Settings, Main Menu (no verification) |

### 6.2 Snapshot rule

The conditions above are evaluated when the menu is built (§3.1 step 5b). The Save and
Quit action of single player checks the friendly-outpost condition again when confirmed
and does nothing if it no longer holds (RF §14.1).

### 6.3 Red buttons

The two multiplayer round-control entries get the GUI colour `Red` (the `style.xml`
colour of that name, built-in fallback 245,105,105,255) as their normal colour, hover = lerp(red, white, 0.5), pressed = lerp(red,
black, 0.5); selected and disabled colours stay the style's.

## 7. Button behaviour

### 7.1 Without verification

On click: *P* := false, then the action (none for Resume). The button's default click
sound plays (§11).

### 7.2 With verification

On click a **verification prompt** opens: a `Default` message box (GL §10.10) with an empty
header, the verification text as body, and two buttons `Yes` and `No`; it is a "draw on
top" box (§10) and marked as a verification prompt (Escape chain case 3). The pause menu
stays open underneath (blocked by the box's dimming frame).

- **Yes**: *P* := false, the action runs, the box closes.
- **No**: the box closes; the pause menu is still open.
- **Escape**: closes the box (= No).

### 7.3 Actions

| Entry | Action |
|---|---|
| Resume | — |
| Settings | *S* := true: build the in-game settings overlay (SM §1.2), opened on the Graphics tab, without the Extra Content tab |
| Retry (SP campaign) | RF §14.2 (round summary and conversation boxes removed, reload the previous save) |
| Save and Quit (SP campaign) | RF §14.1, only if still in a friendly outpost level |
| Return to editor (test mode) | end the round with no transition; the test mode's round-end callback unloads the submarines, selects the editor that started the test and drops the session (the sub editor: back to editing the same sub; the level and event editors likewise) |
| Server lobby (MP) | the client ends the round for itself and returns to the lobby (multiplayer spec, later) |
| Save and Quit (MP) | the client asks the server to end the round with a save (multiplayer spec) |
| End round (MP) | the client asks the server to end the round without saving (multiplayer spec) |
| Main Menu | quit to the main menu without saving: RF §14.3 (creature metrics hook, clean up session references, multiplayer client quit, end cinematic stopped, interrupted-round hooks, all message boxes closed, main menu selected, session dropped) |

## 8. Settings overlay

Fully specified in SM §1.2 (container, blocker, parent size, pausing, leaving) and SM §11
(apply, close). Points that concern the pause menu:

- Opened only by the Settings entry; the pause menu is closed at that moment (§3.1 is not
  involved: the entry sets *P* := false, then *S* := true).
- In the GUI update list the overlay takes the pause menu's place: when *S* is set the
  overlay container is added and the pause menu is not (even if *P* were set).
- Escape: §2 last paragraph.

## 9. Bug-report button

A red bug icon in the inner frame's top-right corner (§5.1 item 4). Tool tip: the text
`bugreportbutton` followed by " (v" + the game version + ")". Click: if the pause menu is
open it is toggled closed (§3.1), then the **bug reporter** box opens (unless it is already
the visible box): a `Default` message box with header `bugreportbutton`, no body, marked
"bug reporter" (Escape chain case 7) and drawn on top, containing link buttons (style
`MainMenuGUIButton`, left-aligned text) that point to the original developer's feedback
forum (`bugreportfeedbackform`, not in unstable builds) and issue tracker
(`bugreportgithubform`); each opens its link through the open-link prompt (MM) and closes
the box. In Abyssal the destination is a decision for the user (D1).

## 10. Drawing order and cursor

- The root (§5.1) is a **persisting element**: each frame, after the selected screen has
  added its components (HUD, crew list, chat, tab menu …) and after the ordinary message
  boxes, the GUI adds the settings overlay container if *S*, else the pause menu root if
  *P*; then open accordion pop-ups, the social overlay, context menus and finally a visible
  "draw on top" message box (verification prompt, bug reporter). Drawing follows the
  update list, so the pause menu covers the HUD and ordinary message boxes, and
  verification prompts cover the pause menu.
- The HUD (character HUD, inventory, crew list) is still drawn underneath, darkened by the
  blocker; it is not updated while paused (§4), so it shows its last state.
- `togglehud` (DC) hides the HUD but not the pause menu.
- The cursor is drawn last by the GUI, over everything; over an entry button it is the
  hand cursor (GL §6).

## 11. Sounds and texts

- Opening and closing the menu (Escape, focus loss, toggling from a button): **no sound**.
- Entry buttons, the bug-report button and the prompt's Yes/No buttons: the default button
  click sound `Select` (GL §12) when clicked.
- Escape closing a verification prompt: no sound.

Text keys (game texts from the install, `texts.md`; looked up when the menu is built):
`PauseMenuResume`, `PauseMenuSettings`, `PauseMenuRetry`, `PauseMenuSaveQuit`,
`PauseMenuReturnToEditor`, `ReturnToServerlobby`, `EndRound`, `PauseMenuQuit`,
`PauseMenuRetryVerification`, `PauseMenuSaveAndReturnToMainMenuVerification`,
`PauseMenuSaveAndReturnToServerLobbyVerification`,
`PauseMenuReturnToServerLobbyVerificationSelf`, `PauseMenuReturnToServerLobbyVerification`,
`EndRoundSubNotAtLevelEnd`, `PauseMenuQuitVerification`,
`PauseMenuQuitVerificationEditor`, `Yes`, `No`, `bugreportbutton`,
`bugreportfeedbackform`, `bugreportgithubform`. In the English install `PauseMenuQuit`
reads as a return to the main menu, not as quitting the application.

Styles: `GUIBackgroundBlocker`, `GUIFrame`, `GUIButton`, `GUIBugButton`,
`GUIMessageBox.Default`, `MainMenuGUIButton`; colour `Red`.

## 12. Notes for Abyssal

- **Where this runs**: the round flow (ADR 0021) is not implemented yet; the only round
  Abyssal runs is `abyssal play --sub`, Abyssal's development entry to the original's
  **editor test mode** (the debug console already treats it so, DC §13). Its pause menu is
  therefore the test-mode row of §6.1.
- **Return to editor**: Abyssal has no sub editor, so `play --sub` has nothing to return to.
  Until the sub editor exists the entry is **omitted**: the menu reads Resume, Settings,
  Main Menu (3 entries, geometry row 3 of §5.3). Decision D2.
- **Main Menu** from `play --sub`: RF §14.3 without a session object — the view's world,
  sounds and HUDs are dropped and the client continues on the main menu screen (the menu
  client of `crates/abyssal/src/play/client.rs`), as the original's test mode does. When the
  round flow exists this becomes its `Quit` command (ADR 0021 §2).
- **Bug-report button**: not drawn until D1 is decided (the original's links point to the
  original developer, not to Abyssal).
- **Settings overlay**: Abyssal's view applies settings that do not need the HUD to be
  rebuilt (volumes, audio device, window mode and size, frame pacing, saving the file)
  immediately; language, HUD/inventory/text scale and key bindings are saved and take effect
  the next time the view starts, until the view can rebuild its HUDs (gap, tracked in
  `HANDOFF.md`). The Mods tab page is empty in the overlay (gap; SM §8).
- Multiplayer entries (§6.1 rows 3) and the single-player campaign entries are built by the
  same model code but are not reachable until the round flow and networking exist.

## 13. Edge cases and quirks (reproduce)

1. The inner frame's min height after the buttons uses the min **width** (§5.2 step 2):
   250 instead of 300 at small resolutions.
2. Health window opened, then the pause menu opened by focus loss, then Settings: Escape in
   the overlay does nothing (case 11 is blocked by the health window, and the health
   window's own Escape is not processed while paused); the overlay's Close button still
   works (derived).
3. Escape with a focused text box only releases the focus; a second press opens the menu.
4. The pause menu does not update its entries while open (§6.2).
5. Escape in the settings overlay opens the pause menu (§2 last paragraph); the overlay's
   Close button does not.

## 14. Test plan

Fixtures: hand-written `style.xml` with `GUIFrame`, `GUIButton` (with a `Size` table),
`GUIBackgroundBlocker`, `GUIMessageBox.Default`; a text map with the keys of §11.

1. **Entries per mode** (pure model): the lists of §6.1 for single-player campaign with and
   without save conditions, test mode with and without an editor to return to, tutorial,
   editor without session, multiplayer plain client, host with campaign save, client with
   `ManageRound` (campaign and non-campaign verification keys), no-session screens; red
   flags; verification keys.
2. **Escape chain** (pure function over the state of §2): every case in order, including
   "health window open → nothing, the window closes itself", "settings overlay open →
   toggle (overlay closed, menu opened)", "pause menu open → close", "prompt open → close
   prompt", main menu refusal, toggle prevention.
3. **Layout** at 1920×1080 and 1280×720: rectangles of §5.3 for 3, 4 and 5 entries; label
   normalization gives one scale for all labels; the min-height quirk.
4. **Buttons**: Resume closes; Settings closes and opens the overlay; Main Menu opens a
   prompt, No keeps the menu, Yes closes the menu and reports the quit; Escape closes the
   prompt first, then the menu.
5. **Pausing**: with the menu or the overlay open the view runs no ticks; closing resumes.
6. **Scripted viewer test** (`play --sub … --step key:escape --screenshot`): the menu is
   drawn over the HUD; a second Escape closes it; the window does not close.
7. **Parity screenshot** (later, with the original): pause menu of the editor test mode at
   1920×1080 compared with the original's (U1).

## UNVERIFIED (needs the running game)

- **U1**: geometry of §5.3 and the 1280×720 shrink of the quirk (§5.2 step 2). Check:
  screenshot the original's pause menu in a sub-editor test at 1920×1080 and 1280×720 and
  measure the frame and buttons.
- **U2**: looping world sounds (pumps, engines, fire) while paused: the original stops
  updating items, but whether their looping channels keep playing is not settled. Check:
  stand next to a running pump, press Escape, listen.
- **U3**: Escape while a key-rebinding button waits in the settings overlay (§2). Check:
  open Settings from the pause menu, click a binding, press Escape, see whether the overlay
  closes and the pause menu opens.
- **U4**: whether the layout is recomputed on a resolution change while the menu is open
  (styles are not re-applied to existing components, GL §2.2, so the button height would
  stay). Check: open the menu, change the resolution from the overlay, reopen. Abyssal
  rebuilds the open menu on a resize.

## Decisions for the user

- **D1 — bug-report button**: the original's button opens links to the original developer's
  forum and issue tracker. Options: (a) leave it out (current); (b) show it with a link to
  Abyssal's issue tracker; (c) show it with both. Abyssal's own text for (b)/(c) would go to
  `i18n/`.
- **D2 — Return to editor in `play --sub`**: there is no editor to return to. Options: (a)
  omit it until the sub editor exists (current); (b) show it disabled; (c) make it quit to
  the main menu.

## Ledger notes (applied 2026-12-21)

- `C/GUI/GUI.cs`: pause menu (toggle, layout, entries per mode, verification prompt,
  colours), settings overlay container, input-blocking rule, toggle prevention,
  persisting-element order (spec: `docs/specs/pause-menu.md`).
- `C/GameMain.cs`: global Escape chain, focus-loss pause, quit to main menu
  (spec: `docs/specs/pause-menu.md` §2, §3.2; RF §14.3).
- `C/GUI/GUITextBlock.cs`: auto-scale-and-normalize used by the pause menu.
- `C/GameSession/GameModes/TestGameMode.cs`: round-end callback back to the editor
  (`pause-menu.md` §7.3).

## Implementation status (Abyssal)

Implemented (2026-12-21) for the editor test mode of `play --sub`:

- `crates/abyssal-ui/src/screens/pause_menu.rs`: the entries per screen and mode (§6, all
  rows incl. multiplayer and campaign, red colours), the Escape chain decision (§2,
  `escape_step`), the menu with its own GUI tree (§5 layout and normalization, the
  min-height quirk), verification prompts (§7.2), the settings overlay (§8, SM §1.2),
  toggle refusal on the main menu and toggle prevention (§3.1, §3.3), rebuild on resize
  (U4 reading). Tests: `pause_menu/tests.rs` (entries per mode, chain order, layout at
  1920×1080 and 1280×720, prompt Yes/No/Escape, overlay Escape, resize).
- `crates/abyssal/src/view/pause.rs` and `viewer.rs`: Escape after the view's own chain
  (text focus, crew command interface and chat, tab menu, health window, item interface)
  opens the menu instead of quitting; while shown the menu takes presses and the mouse,
  the world pauses, the inventory drag is cancelled on opening, the HUD draws no cursor or
  tooltips under it; focus loss opens it in release builds (not in scripted runs);
  Settings opens the overlay and applies volumes, device, window mode, frame pacing and
  saves (other changes apply at the next start, §12); "Main Menu" (with its prompt) hands
  the content to the menu client (`play/mod.rs`).
- Not yet: the bug-report button (D1), Return to editor (D2, no editor), the campaign and
  multiplayer actions (round flow, networking), the Mods tab page in the overlay, the
  overlay's voice level meter.
- Known issue (not specific to the pause menu): listing the audio devices for the overlay
  creates a PulseAudio client through `cpal`; when it is dropped the `pulseaudio` crate
  logs `Reactor error: Client disconnected` at ERROR level, which opens the debug console
  (ADR 0020) over the overlay. The main menu's settings menu does the same.
- Checked on screen (scripted `play --sub Humpback` runs at 1920×1080, Russian): Escape
  opens the menu at the §5.3 rectangles (3 entries), a second Escape closes it and the
  view keeps running, Settings opens the overlay, Main Menu asks and Yes shows the main
  menu.


## Abyssal deviation: Quit Game (user decision 2026-12-21)

After the last original entry (`PauseMenuQuit`, which returns to the main menu) Abyssal adds
**Quit Game** (own strings `pause-menu-quit-game`, verification
`pause-menu-quit-game-verification`): after Yes the application exits at once (unsaved
progress is lost, as with closing the window). The original's pause menu has no such entry
(checked in the reference: its last button is `PauseMenuQuit`, whose texts read "Main Menu").
The frame grows by one button; layout tests record both the original's and Abyssal's sizes.

## Implementation status: campaign entries (Abyssal, 2026-12-21)

The game screen sets the menu's session mode from the round (`SinglePlayerCampaign` with
the round's friendly-outpost flag, or the test mode). Retry, Save and Quit and Main Menu
return the round to the round flow (`round-flow.md` §14, §28): Retry reloads the load
path, Save and Quit writes the save (see the capture gap in round-flow §28) and returns to
the main menu, Main Menu drops the session. The crew-dead flag and mission save
restrictions are always false until §7.8 and missions exist.

# Crew list, character switching and orders (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the single-player crew
UI of the original: where the crew comes from at round start, the top-left HUD buttons, the
crew list in the top-left corner (rows, icons, sorting, saved index, hiding, scrolling,
code-built layout), switching the controlled character, the command interface (order wheel,
categories, contextual orders, options, target minimap, manual assignment, priorities,
dismissal), the report buttons beside the chat box and report drag and drop, what issuing an
order does up to the moment it reaches the character, the crew-wide active order list, and
the sounds and texts of all of it.

The chat box, speech, radio/distance garbling and speech bubbles are in `chat.md` (CB); the
top-right objective ("task") list is in `objectives-hud.md`. The specs are one feature;
implement them together.

Not covered (boundaries, §15): AI execution of orders (`ai-human.md` §11.9, §12.4,
`ai-objectives.md`), the order data model and the per-character order list rules
(`ai-human.md` §12, referenced, not repeated), multiplayer (order chat messages, voice chat,
traitor vote buttons, moderation menus, spectating; team headers in PvP: `net-pvp.md` §6), campaign UI (HR
manager, reserve bench, hiring, renaming), the tab menu (`tab-menu.md`), the death prompt, tutorials and
hints, NPC conversations (only their hook), the status monitor's own map (`status-monitor.md`).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet
(§16 lists the checks).

Related: `chat.md` (CB), `ai-human.md` (AH: §12 orders as data and per-character rules,
§11.9 set order, §5.4 reports, §20.1 objective icons), `character-info.md` (CI: §7.1 spawn
points, §10 test-mode crew, §12 saved `crewlistindex`/`lastcontrolled`), `initial-supplies.md`
(round start placement), `character-hud.md` (CHUD: §2 HUD areas, §4 update/draw order, §5
portrait, §11.3 order indicators in the world), `camera.md` (CAM §9.1), `inventory-hud.md`
(IH: §5.6 order side icons, §8 command key on slots), `gui-layout.md` (GL), `ui-style.md`
(US), `audio.md` (AU: UI sounds), `key-bindings.md` (KB), `texts.md`, `settings.md`,
`status-monitor.md` (SM: §9.7 report buttons, §6 map geometry), `signals.md` (SG §11 radio),
`game-loop.md` (GLP §2).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/BarotraumaLibs/BarotraumaCore/`.

## Sources

- `C/GameSession/CrewManager.cs` (crew area, crew list rows, order icons, voice icon,
  objective icons, character switching, command interface, minimap targets, manual
  assignment, report buttons, order drag and drop, chat box creation and its toggle button,
  round init)
- `S/GameSession/CrewManager.cs` (crew lists, `AddOrder` active orders, `AddCharacter`,
  `RemoveCharacter`, `InitRound`, `InitializeCharacter`, `Update`, conversation timer,
  quick assignment sort)
- `C/GameSession/GameSession.cs` (top-left buttons, toggle button size, update list)
- `S/GameSession/GameSession.cs` (`KillCharacter`, `ReviveCharacter` forwarding)
- `C/GameSession/GameModes/TestGameMode.cs`, `S/GameSession/GameModes/TestGameMode.cs`,
  `S/GameSession/GameModes/GameMode.cs` (crew manager update and GUI list in test mode)
- `C/Characters/Character.cs` (`Controlled` setter, `SetOrderProjSpecific`),
  `S/Characters/Character.cs` (`SetOrder`, `CanHearCharacter`, `Speak`, selected item →
  crew list auto-hide, `IsPlayer`, `IsBot`, `TextChatVolume`, death/revive hooks)
- `S/Characters/AI/Order.cs` (`OrderPrefab`, `OrderCategoryIcon`, `Order`, chat text,
  colours, report-button rule, target matching), `S/Characters/CharacterInfo.cs`
  (`MaxCurrentOrders`, `HighestManualOrderPriority`, `GetManualOrderPriority`,
  `CrewListIndex`, `LastControlled`)
- `C/Characters/AI/Objectives/AIObjective.cs` (objective icon colour and sprite)
- `C/Items/Components/Machines/Controller.cs`, `S/Characters/Character.cs`
  (`SelectedItem` setter: crew list auto-hide / reset)
- `C/Items/Inventory.cs` (command key on inventory slots, side-icon orders)
- `C/Map/Submarine.cs` (`CreateMiniMap`, `ConstructLinkedHulls`) for the target minimap
- `C/Networking/Voip/VoipClient.cs` (`UpdateVoiceIndicator`)
- `C/GUI/GUI.cs` (dragged report symbol at the cursor), `C/Camera.cs` (command interface
  centring, via `camera.md`), `C/GameMain.cs` (Escape with the command interface open)
- `C/GUI/GUIListBox.cs`, `C/GUI/GUIButton.cs` (only: scroll-bar side, unfocusable lists,
  click sound)
- `S/DebugConsole.cs` (`spawn`: humans join the crew by default)
- `L/Utils/MathUtils.cs` (points on a circle, `Alignment`), `L/Extensions/PointExtensions.cs`
- Install: `Content/Orders.xml`, `Content/UI/style.xml`, `Content/Jobs.xml`,
  `Content/Texts/*` (keys in §12), `Content/Sounds/sounds.xml` (UI sounds, via AU),
  `Content/Items/Electricity/signalitems.xml` (circuit box `disablecommandmenuwhenselected`).

---

## 0. Short answers

- **Crew for `play --sub`**: the editor test mode's crew (CI §10): one human per
  `initialcount` of each job, jobs sorted by identifier → captain, engineer, mechanic;
  spawned at the main sub's crew spawn points (CI §7.1); the captain is controlled. Already
  decided by the user (CI "Decisions"). §2.
- **Crew list rows** show: job icon on a disc, name in the job colour, a vertical line,
  up to three order icons (current orders by priority, then "previous order" icons), an
  objective/speaking icon slot, and a small command button. There is **no health bar** on
  a row; the only state shown is the death animation (row turns dark red, folds away, §4.8).
- **Switching**: click a row (dead or unconscious refused) or `SelectNextCharacter` (Z) /
  `SelectPreviousCharacter` (X) (only the team and "not removed" are checked, §5.2). The
  old character's AI controller is reset (waits 5–10 s, AH §11.8) and AI takes over; the
  camera glides to the new character (CAM §9.1). No sound.
- **Orders**: the command key (middle mouse) opens a radial menu; a node per order
  category, then orders, then options or targets; left click = quick assignment to the best
  crew member, right click = pick the crew member. The order goes to that character's order
  list (max 3, priorities 3/2/1, AH §12.6) and the giver says the order line in chat. That
  is where the UI ends; the bot's objective, its spoken reply and everything it does is AI
  (§9.5).
- **Reports**: five buttons right of the chat box; they glow when the controlled
  character's room has a fire, a breach or intruders; clicking creates a crew-wide active
  order on the current room (fades after 20 s) and the giver says the report in chat
  (orange "order" colour).

---

## 1. Terms and state

- **C**: the controlled character (`Controlled`). **g**: GUI scale (US §3). **p**: HUD
  padding int(11 g) (CHUD §2.2).
- **Crew manager** (one per game session; single-player flag set in test mode, single-player
  campaign, tutorials): 
  - *crew infos*: the character infos of the crew, in order (save/load order);
  - *crew characters*: the live crew characters (dead ones are removed, §4.8);
  - *active orders*: crew-wide orders with optional fade-out time (§10);
  - *allow character switch* (default true; tutorials may turn it off);
  - *crew menu open* (the crew list's shown state) and the remembered preference
    *prefer crew menu open* (settings key `crewmenuopen`, default true, `settings.md`);
  - *crew list open state* s ∈ [0, 1] (slide animation, §4.5);
  - *dragged report*: (order prefab, drag flag, drop pending, frames to skip, drag point,
    drag threshold) (§8.3);
  - command interface state (§7): frame, centre/return/expand nodes, option nodes with
    hotkeys, shortcut nodes, extra nodes, history stack, contexts, selection timer;
  - *was command interface disabled this update* flag.
- **Character info fields used**: `CrewListIndex` (int, default −1; saved as
  `crewlistindex`, CI §12), `LastControlled` (saved `lastcontrolled`), job prefab (icon,
  small icon, UI colour, appropriate orders), display name.
- **Order instance and prefab**: AH §12.1–§12.2. Constants: max current orders 3, highest
  manual priority 3.
- **Can issue orders**: C exists, has character info and speech impediment < 100.
- **Is bot**: not controlled by a player and has an enabled human AI controller.
  **Is player** in single player = is C.

---

## 2. The crew at round start

### 2.1 Original

Every single-player mode builds the crew infos before the round and then runs **crew init**
(CI §10.3) when the round starts: crew list cleared; for each info in crew order a character
is created at its spawn point (CI §7.1), initialised (CI §10.4) and **added to the crew**
(§4.1); the first one (or the info marked last-controlled) becomes C; then the crew list is
sorted by the saved index (§4.7). In the editor test mode the infos are the test-mode crew
(CI §10.1): captain, engineer, mechanic. Test mode skips NPC conversations entirely (the
crew manager's conversation update returns at once in test mode).

### 2.2 Abyssal `play --sub`

Decided by the user (CI "Decisions", HANDOFF): `play --sub` builds the test-mode crew and
runs crew init exactly as above, so the crew list shows three rows and the captain is
controlled. The debug key H (console `spawn human` at the cursor) also creates a crew
member: the original's `spawn` command adds spawned **humans to the crew by default**
(team = C's team, else team 1; an optional argument can turn it off), so the new human gets
a row at the bottom (index unset, §4.7). Whether H keeps switching control to the new
human is a decision for the user (Decision 1).

### 2.3 Adding a character to the crew (`AddCharacter`)

Refused with an error (nothing happens) for a removed or dead character. A character
without info is added with an error message (vanilla humans always have info). Then: added
to crew characters and its info to crew infos (each once); a crew-list row is created
(§4.3; nothing if a row for it exists); one order icon per existing current order (§6.1);
plugin hook; for a human AI, its idle objective gets the job's idle behaviour (AH §13.1).

---

## 3. Top-left buttons

A horizontal layout group in the top button area (CHUD §2.2: (p, p, W − 2p, int(50 g))),
child anchor `CenterLeft`, absolute spacing p, not focusable. Toggle button size: height
int(40 g); width = trunc(height ÷ sprite height × sprite width) of the
`CrewListToggleButton` style's default sprite (vanilla 111 × 66 → 67 × 40 at g = 1). Buttons
in order:

| Button | Style | Tooltip | Click |
|---|---|---|---|
| crew list | `CrewListToggleButton` | `hudbutton.crewlist`, `[key]` = `CrewOrders` binding | toggle *crew menu open* (also sets the preference) |
| command | `CommandButton` | `hudbutton.commandinterface`, `[key]` = `Command` binding | toggle the command interface (§7.1) |
| tab menu | `TabMenuButton` | `hudbutton.tabmenu`, `[key]` = `InfoTab` binding | toggle the tab menu (`tab-menu.md` §2.1) |

Each frame, when the buttons are shown: crew button *selected* = crew menu open; command
button selected = command interface open (or closed this update), **enabled** = can issue
orders; tab button selected = tab menu open. The group (plus the respawn/death-choice frame,
boundary, and the tab button's notification dots, `tab-menu.md` §2.4) is rebuilt on resolution change and HUD-scale change.
Shown unless the HUD is disabled, the campaign map/UI is open, or a level/sub transition is
running.

1920×1080, g = 1: crew (11, 16, 67, 40), command (89, 16, 67, 40), tab (167, 16, 67, 40)
(derived).

---

## 4. Crew area and crew list

### 4.1 Construction (at crew manager creation and on rebuild, §4.9)

1. **Root frame**: full canvas, transparent, not focusable. Parent of the crew area, the
   chat box (CB §5), the chat toggle button and the report frame (§8), in that order.
2. **Crew area**: a vertical layout group built from the crew area (CHUD §2.2), child
   anchor `TopCenter`, stretch; its non-scaled size is then set to the area size (so it
   does not shrink on ultrawide screens, CHUD §2.4). Two hidden team header texts (PvP
   only, ignored by the layout) come first.
3. **Crew list**: a list box filling the crew area, **no style** (no background, padding
   0), scroll bar on the **left** side, scroll-bar auto-hide **off** (the bar stays
   visible, §4.6), list itself not focusable but its items can be interacted with (mouse
   on its content counts for the wheel), drag mode "within box", single selection, the
   selection callback always refuses (so rows are never selected by clicks), spacing
   int(10 g), rearrange callback §4.7.
4. Three sprites from `Content/UI/CommandUIAtlas.png`: job-indicator disc (0, 512, 128,
   128), previous-order arrow (128, 512, 128, 128), cancel icon (512, 384, 128, 128).
5. **Row size** (§4.2), computed once here.
6. Single player: the chat box (CB §5); its toggle button and the report buttons (§8).
7. *Crew menu open* := *prefer crew menu open* := settings `crewmenuopen`.

### 4.2 Row size

With cw = the crew list's content width (crew area width − scroll-bar thickness, GL §10.7)
and ch = its content height (= crew area height), spacing sp = int(10 g):

- row width rw = cw − p;
- h0 = max(32, int(rw ÷ 8));
- n = ch ÷ (h0 + sp) (real); rh = ceil(ch ÷ round(n)) − sp; if rh < 32: rh = ceil(ch ÷
  floor(n)) − sp. (Rows are sized so a whole number of rows plus spacing fills the
  height.) `round` is round-half-to-even.

| Screen | crew area | scroll bar | cw | row (rw × rh) | rows fully visible |
|---|---|---|---|---|---|
| 1920×1080, g 1 | 11, 72, 400, 566 | 25 | 375 | 364 × 47 | 9 (10 need scrolling: 10 × 57 = 570 > 566) |
| 1280×720, g 0.667 | 7, 47, 266, 379 | 20 | 246 | 239 × 32 | 9 |
| 2560×1440, g 1.333 | 14, 94, 533, 758 | 29 | 504 | 490 × 63 | 9 |

(Derived; scroll-bar thickness per GL §10.7 (trunc(min((25 + 25 g) ÷ 2, h ÷ 3))). The
"total" of a list counts the spacing after the last row too, GL §10.7, which is why the
10th row needs scrolling.)

### 4.3 Row contents

Each row is a frame of size rw × rh, anchor `TopRight` inside the list content (so rows are
right-aligned in the content), style `CrewListBackground` (state sprites: None, Selected,
Hover, HoverSelected, Pressed; `CommandUIAtlas.png` 320 × 40 strips), user data = the
character, tooltip §4.10. Let r = rh ÷ rw (the "icon relative width").

Children of the row, in order:

1. **Layout group** filling the row, horizontal, child anchor `CenterLeft`, not focusable,
   relative spacing 0.1 r. Its children in order:
   1. *padding* (empty frame): relative width 0.35 × b ÷ rw, full height, where b =
      min(40, 0.67 × rh) (the command button size, real);
   2. *job icon* — only if rw ≥ 220: an image of the job-indicator disc, relative size
      (0.8 r, 0.8), scaled to fit, user data "job"; inside it (1 × 1) the job prefab's
      icon, scaled to fit, colour = the job's UI colour in every state;
   3. *name*: text block, relative width max(1 − 0.35 b ÷ rw − k × 0.8 r − 0.1 r − 7 ×
      0.1 r, 0.25) with k = 6 if the job icon is shown else 5, full height, max size (150,
      rh); font = SmallFont if the layout group is narrower than 150 px, else Font; text
      colour = job UI colour; text = the character's name shortened to fit the block width
      (US §4.4); alignment `Left` (vertically centred, GL §10.3); user data "name";
   4. *vertical line*: image, style `VerticalLine` (its `Size` fixes the width to 2 px),
      relative size (0.1 r, 0.5);
   5. *order group*: horizontal layout group, relative size (3 × 0.8 r, 0.8), child anchor
      `CenterLeft`, stretch, not focusable, with
      - the **current-order list**: a horizontal list box, no style, relative size (0, 1),
        fixed size (its width is set by §6.1), no wheel scrolling, scroll bar hidden and
        no space kept for it, spacing 2, drag mode "within box", user data = the character;
        each time it is added to the update list: focusable = can issue orders; drag mode =
        "within box" if orders can be issued and it holds more than one icon, else none;
      - the **previous-order group**: horizontal layout group 1 × 1, child anchor
        `CenterLeft`, no stretch, not focusable;
   6. *extra icons* frame: relative size (2 × 0.8 r, 0.8), no style, user data
      "extraicons"; inside:
      - *sound icons* frame: relative 0.8 with scale basis `Smallest`, anchor `CenterLeft`,
        visible initially only if the character is a player (C); it holds the speaking
        icon (image of the `GUISoundIcon` style's default sprite, scaled to fit, user data
        ("soundicon", 0)) and a hidden muted icon (style `GUISoundIconDisabled`);
      - for a bot: the *objective icon* frame (1 × 1, scale basis `Smallest`, hidden) (§4.4).
2. **Command button**: square of side int(b), style `CrewListCommandButton`, at the row's
   top-left, tooltip `inputtype.command`; click: if orders can be issued, open the command
   interface with this character as context (§7.2, no pop-up sound of its own; the button
   plays its click sound, §11).

Layout at 1920×1080 (derived from GL §2–§3; rh 47, rw 364, r = 0.12912, b = 31.49), relative
to the row's top-left (row 0 at screen (47, 72), row i at y 72 + 57 i):

| Element | x | y | w | h |
|---|---|---|---|---|
| command button | 0 | 0 | 31 | 31 |
| padding | 0 | 0 | 11 | 47 |
| job disc / job icon | 16 | 5 | 37 | 37 |
| name | 58 | 0 | 91 | 47 |
| vertical line | 154 | 12 | 2 | 23 |
| order group | 161 | 5 | 112 | 37 |
| extra icons | 278 | 5 | 75 | 37 |
| speaking icon | 278 | 9 | 29 | 29 |
| objective icon (bots) | 278 | 5 | 37 | 37 |

(Relative spacing snaps the running position to whole pixels: offsets 5, 10, 15, 20, 25;
UNVERIFIED U1.) The command button is drawn over the left part of the padding and the job
disc (it overlaps the disc by 15 px).

### 4.4 Per-update state of the rows (crew manager update, single player)

Runs unless the upper HUD is disabled (debug/cinematic flag). First: the crew area is
visible iff there is at least one crew character and no health window is open (CHUD §7);
additionally hidden while the campaign map/UI is open (set when the crew manager adds
itself to the update list). Then for every row:

- a row whose character was removed → hidden; otherwise visible iff the character's team =
  my team (C's team, else team 1). A friendly-NPC row (escort missions; boundary) is also
  shown when it is in C's hull or within 500 units of C;
- for visible rows:
  1. the row of C is selected in the list from code if it is not already (forced: the
     selection callback is skipped; selecting from code scrolls the list so the row is
     visible, GL §10.7), so C's row uses the `Selected` sprite;
  2. order icon colours: an icon whose order is "coloured when controlling giver" (vanilla:
     `follow`) and whose giver is not C → light grey (`LightGray`, the objective-icon
     colour); every other icon → its order colour;
  3. bots (single player only): if the bot's current objective is an order objective →
     **order highlight** on the icon of that order (identifier and option match): its
     glow (§6.1) becomes visible in the icon's colour, the glows of the other icons are
     hidden, the objective icon is removed; otherwise → the **objective icon**: all
     glows hidden; if the sprite or tooltip changed, the objective frame is refilled with
     an icon (1 × 1, the objective's sprite (AH §20.1), colour × 0.75, hover colour =
     light grey, tooltip `crewlistobjectivetooltip` with `[objective]` = for an order
     identifier the order tooltip (§6.3), else `objective.<identifier>`) plus a glow
     (`OuterGlowCircular`, 1.5 × the icon, light grey); the frame is visible iff there is
     a sprite. **AI-dependent**: until the AI exists there is no objective and nothing is
     shown;
  4. players (C): order highlight disabled and objective icon removed;
  5. speaking icon: for C the sound-icon frame is visible and the icon is animated (§4.11);
     for other characters, if the speaking icon is visible, its level is reset and the
     frame and icon are hidden.

### 4.5 Showing and hiding the list

- Each update the crew area's absolute offset is SmoothStep((−(crew area width + p), 0),
  (0, 0), s) — computed with the value of s from the previous update — then s moves toward
  1 (open) or 0 (closed) by 2 × dt (0.5 s for a full slide). Closed at 1080p: offset −411,
  the whole area is off-screen to the left.
- **Toggle**: the `CrewOrders` key (C), when no text box has keyboard focus, plays the
  `PopupMenu` UI sound and toggles *crew menu open*; the top-left crew button toggles it
  too (click sound only). Both set the preference.
- **Auto-hide without changing the preference**: when C selects an item, or when switching
  to a character that operates a controller or has a selected character (§5.3), the menu
  closes; when C deselects its item, when the game screen is entered, and when switching
  to a character without them, it returns to the preference. A controller that hides HUDs
  does the same (machine interfaces). Tutorials hide it at start.
- The preference is written to the settings when the game screen is left.

### 4.6 Scrolling

The crew list scrolls with the mouse wheel when the mouse is over its content area or its
scroll bar (the list itself is unfocusable but interactable, so the wheel works over rows
and gaps alike) and only when the rows do not fit (GL §10.7). Because auto-hide is off, the
scroll bar (style `GUIScrollBar`, vertical, on the left edge of the crew area, full height)
**is always drawn**, also when nothing needs scrolling; it is only enabled when needed
(U2 verified 2026-12-20 on the user's screenshot of the original: with nothing to scroll the disabled thumb fills the whole track and shows as a light strip). The content area is the crew area minus the bar's width at all times.
Selecting C's row from code scrolls it into view (§4.4).

### 4.7 Row order, saved index, rearranging

- New rows are appended at the end (list order = order of adding).
- **Sort** (single player, after crew init): rows are ordered by their character's
  `CrewListIndex` ascending; rows without a character info go last; then the indices are
  renumbered 0, 1, 2 … in list order. With all indices equal (new crews: −1) the order of
  adding is kept. Ties among distinct saved values do not occur in practice.
- **Rearranging**: rows can be dragged within the list (GL §10.7.2: any press on a row is a
  zero-length drag). On release the list calls the rearrange callback with the dragged row's
  character: if the index changed → single player renumbers every row's `CrewListIndex` to
  its list position (saved with the info, CI §12); if it did not change → it was a click →
  **character clicked** (§5.1).
- **Reset**: when a character leaves the crew (dies or is removed) its `CrewListIndex`
  becomes the maximum int ("bottom of the list"), except when the death skips the reset
  (a character killed while already marked for removal).
- Pressing a focusable child (the command button, an order icon) does not drag the row.

### 4.8 Death, revival and removal

- **Death** (single player): the session records the casualty; the crew manager starts the
  row's death animation and removes the character from the crew characters (index reset,
  §4.7). The info stays (round summary, saves).
- **Death animation**: every element of the row (all descendants and the row itself)
  except the speaking/muted icons gets colour `DarkRed` (139, 0, 0); after 1 s, for 1 s:
  colour = lerp(dark red, transparent, t) and the vertical local scale = 1 − t (the row
  folds to its centre line, GL §2.2 scale); then the row is removed and the scroll extent
  recomputed. During these 2 s the row still exists (it can be clicked, but click refuses
  dead characters; keys can select it, §5.2).
- **Revival**: the row is removed at once and, if the info is still in the crew infos, the
  character is added again (§2.3) — a new row at the bottom.
- **Removal from the crew** (`RemoveCharacter`): removed from crew characters; with "remove
  info" its row and info are removed too; index reset unless told not to; optional item
  team change (boundary).

### 4.9 Rebuild on resolution or scale change

When the crew manager adds itself to the GUI update list and the back-buffer size or g
differs from the stored one: the whole UI of §4.1 is rebuilt (new crew area, list, chat box,
report frame; the old ones are dropped), then every living, non-removed character of the
old list is added again (§2.3, which recreates its current-order icons) and its previous-
order icons are copied (oldest kept in the same order). Rows are therefore re-appended in
old list order.

### 4.10 Row tooltip

When the character has a job: `crewlistelementtooltip` with `[name]` = name, `[job]` = job
name, the whole text coloured with the job's UI colour (rich text). Set at row creation and
on rename. Right-clicking a row does nothing in single player (multiplayer: moderation
menu, `net-voice.md` §7.4; Abyssal has only its `Mute` / `Unmute` entry there).

### 4.11 Speaking icon (single player; on a server see `net-voice.md` §7.3)

When a chat message from a non-bot character (i.e. C) is added to the single-player chat
(CB §4), that character's speaking icon gets colour white and level 1. Each update, for C:
level := max(0, level − dt) (the voice amplitude is 0 in single player); level ≤ 0 → icon
hidden; else visible with source rectangle frame index floor(level × 4) clamped to 0…3 of
the `GUISoundIcon` sheet: the style's sprite rectangle (vanilla 25, 497, 35, 38) shifted by
(column × 35, row × 38) for the style's `sheetindices` ((0,1), (1,1), (0,2), (1,2)), state
forced to None, hover colour white. So the icon shows for 1 s after C sends a message,
stepping through the four frames from the last to the first. Bots never show it.

---

## 5. Character switching (single player)

### 5.1 Clicking a row ("character clicked")

Refused (nothing happens) when switching is not allowed, the row's user data is not a
character, or the character is not on the player team; in single player also when the
character is **dead or unconscious**. Otherwise: select the character (§5.3); if the crew
list holds the keyboard focus, it is released.

### 5.2 Keys

In the crew manager update (GLP §2.1 step 3), in single player, when no text box has the
keyboard focus: `SelectNextCharacter` hit (Z, KB) → next; then `SelectPreviousCharacter`
hit (X) → previous. Both do nothing if switching is not allowed or there are no crew
characters. The target row index:

- no C, or C has no row → index 0;
- else start at C's row index ± 1 and walk in that direction, wrapping around, at most
  (row count) steps; the first row whose character is on the player team and **not
  removed** wins; none → index 0.

The row at that index is selected (§5.3) if it holds a character. Derived consequences
(reproduce): the keys do **not** skip unconscious characters, and they can select a dead
character whose row is still in its 2-s death animation (§4.8); after C died and its row is
gone, the keys select the first row (UNVERIFIED U3).

### 5.3 Selecting a character

Nothing happens while a conversation dialog is open, when switching is not allowed, or for a
missing or removed character. Otherwise:

1. the AI controller of the **old** C is reset (single player: "controller reset" in AH
   §11.8: sort and wait 5 s, 10 s if idle — so the old character holds its position for a
   moment instead of wandering off);
2. the command interface is closed (§7.12);
3. C := the character (§5.4);
4. hint hook; the tab menu's talents tab is refreshed if open (boundary);
5. if the new C has no selected item with a `Controller` and no selected character → the
   crew list and the chat box return to their preferences; else both auto-hide (§4.5,
   CB §7).

### 5.4 Changing C

When C changes: the open health window is closed (CHUD §7). When it becomes none: the
camera target is reset and the light view target cleared (CAM §9). The new C is enabled
and its animation unfrozen. From then on the old character is updated as a non-controlled
character: its AI (if any) runs (AI spec), its inputs are no longer read. The camera glides
to the new C (CAM §9.1: 1/8 of the distance per tick). There is **no sound** and no fade.

**Abyssal now**: there is no human AI yet; a character the player switches away from
simply stops (no input). That is the expected interim state (orders and switching work,
bots stand still).

### 5.5 Death of C

C stays controlled (CAM §9.1); its row plays the death animation and disappears. The
player switches with a click on another row or with the keys (§5.2).

---

## 6. Order icons in the crew list

### 6.1 Current orders (called whenever a character's order list changes, AH §12.6 step 7)

For the character's row (nothing if none):

1. For each existing current-order icon: if the character no longer has a matching order
   (same identifier and option) → the icon is removed and its order is remembered as a
   *new previous order*; if it matches the incoming order → the icon takes a copy of the
   new order (sprite and tooltip refreshed) and "updated existing" is noted.
2. A previous-order icon matching the incoming order is removed (first match only).
3. If an icon was updated → rearrange (step 7).
4. The remembered previous orders are added (§6.2) from the last to the first.
5. Stop (after rearranging) when the incoming order is none, a dismissal, or updated an
   existing icon.
6. If current icons + previous icons ≥ 3 → remove one icon: the **last previous-order
   icon** if any, else the last current-order icon. Then a new icon: size (w, list
   height) with w = int(group width ÷ 3 − 2 × 2) (1080p: int(112 ÷ 3 − 4) = 33; height
   37), fixed size; sprite = the order's icon (§6.3), colour × 0.75 with hover/pressed/
   selected = the order colour (§7.3 node icon), tooltip §6.3; user data = a copy of the
   order. **Right click** (if orders can be issued): issue the order's dismissal (AH
   §12.2) to this character with the order's current manual priority and C as giver
   (§9.1). A hidden glow child: `OuterGlowCircular`, square int(1.5 w), centred, order
   colour, user data "glow". The icon is placed at child index clamp(3 − its manual
   priority, 0, count − 1).
7. **Rearrange**: refresh each icon's stored manual priority from the character's current
   orders; sort icons by manual priority descending; set the list's width to trunc(count ÷
   3 × group width + count × 2) (1 icon at 1080p: 39 px; 2: 78; 3: 118) and re-lay out the
   order group (the previous-order group takes the remaining width) and the previous group.

**Dragging** current-order icons within the row (allowed when orders can be issued and
there are ≥ 2): on release, the new priority = max(3 − the icon's index, 1); if it differs
from the stored one the order is re-issued to the character with that priority and
"not a new order" (§9.1: chat line `rearrangedorders`; no line when the character is C).

### 6.2 Previous orders

Not for dismissals. Allowed count = 3 − current icons; < 1 → nothing. If the group is full,
its last icon is removed. A button (no style) of size (w as above, group height), fixed
size, user data = the order as "previous" type, inserted **first** in the group:
- child frame 0.8 × 0.8 anchored bottom-left holding the order icon (§7.3; colours do not
  change on hover);
- the previous-order arrow sprite 0.8 × 0.8 anchored top-right, scaled to fit;
- **click**: if orders can be issued, re-issue the order to the character with the manual
  priority of §9.2 and C as giver (it then becomes a current order again, step 2 of §6.1
  removes this icon);
- **right click**: remove this icon (no order).

### 6.3 Icon sprite and tooltip

- Sprite: the option's sprite if the order has an option and the prefab has option
  sprites; else the target item's minimap icon (item prefab `MinimapIcon`) if the target
  is an item with one; else the order's symbol sprite.
- Tooltip: if the prefab "displays giver in tooltip" (vanilla: `follow`) and there is a
  giver → `crewlistordericontooltip` with `[ordername]` = order name, `[orderoption]` =
  giver's display name; else with an option → same key with the option name; else with an
  item target that has a minimap icon → same key with the item name; else the order name.

---

## 7. Command interface

### 7.1 Opening

**By key** — checked each crew manager update (single player and client), after the
dragged-report update:
- conditions: the command interface was not closed this update; the `Command` key is held
  (default middle mouse); no text box has keyboard focus, or the focus is the crew list or
  inside it; the interface is not open; clickless selection is not active (§7.11); orders
  can be issued; the campaign UI is not open; C's selected item's prefab does not have
  `disablecommandmenuwhenselected` (vanilla: the circuit box); the mouse is not over an
  inventory (IH "mouse on inventory"; slots handle the contextual key themselves, IH §8);
- with `ContextualCommand` (left Shift) also held → open **contextual** with the entity
  under the cursor (§7.6); else open with a **character context** = C if the mouse is on
  C's portrait (CHUD §5), else the character whose crew row (or other component with a
  character as user data) is under the mouse, else no context;
- plays the `PopupMenu` UI sound; clickless selection active and "opening click" := true.

**Other ways**:
- top-left command button → toggle: open without context if orders can be issued, or
  close (no pop-up sound; the button's click sound);
- crew row command button → open with that character as context (no pop-up sound);
- inventory slot with `Command` + `ContextualCommand` held (IH) → open contextual for the
  slot's first item (pop-up sound, clickless active);
- inventory side icons offer `unignorethis`/`dontdeconstructthis` directly (IH §5.6; §9.1).

Opening first closes an open interface (§7.12).

### 7.2 Contexts, frame and node sizes

- **Context** from the entity: a character with info → character context (orders will go
  to that character; not contextual); an item → item context, contextual; a hull → hull
  context, contextual (the hovered wall section, if any, is kept as wall context). The
  "force contextual" flag applies otherwise.
- **Sizes** (recomputed at each opening): node int(100 g) square; centre node = node;
  return node int(48 g); assignment node int(64 g); shortcut centre = return size;
  shortcut node = assignment size; node distance D = int(150 g); shortcut centre offset
  (0, int(1.35 D)). Margins for connectors: centre 0.5 × centre size, option 0.5 × node,
  shortcut centre 0.45 × its size, shortcut 0.5, return 0.5.
- **Frame**: full canvas, `Center`, transparent, not focusable; added to the GUI update
  list with order 1 (above everything of order 0, CHUD §4.2). Children (first = bottom):
  background image (style `CommandBackground`, `CommandUIBackground.png` 766 × 664,
  stretched over the whole canvas, colour = style colour × 0.8), the connector layer
  (custom draw, §7.3), then nodes.
- **Start node** (centre, `Center` anchored, no style): without character context an icon
  of style `CommandStartNode`; with one: an image `CommandNodeContainer` (colour = job
  colour × 0.75, hover = job colour, user data "colorsource") plus a custom drawing: the
  character's job icon in (x + 0.5 w, y + 0.1 h, 0.6 w, 0.8 h) and its head icon centred at
  (x + 0.35 w, centre y) fitted into 0.7 × the node (CHUD §5 steps 2–3 drawing rules);
  tooltip: display name, plus " (job name)" when there is a job.
- The start node then becomes the centre node (§7.10 "set centre").
- Root content: contextual → §7.6; else shortcut nodes (§7.4.2) and category nodes
  (§7.4.1). Then the connectors; C stops following the cursor (it no longer turns toward
  the mouse) until the interface closes; hint hook.

### 7.3 Node primitives

- **Node icon**: image filling its parent (or a fixed absolute size), scaled to fit;
  colour = c × 0.75, hover/pressed/selected = c; user data "colorsource" (connectors and
  selection highlight read it). Style variant: colour = given c × 0.75 and hover c; or,
  without c, colour = style hover colour × 0.75.
- **Hotkey badge**: image style `CommandHotkeyContainer`, relative size 0.25 (0.4 for the
  return/expand node: "enlarged"), anchor `BottomCenter`, pivot `Center` (centred on the
  node's bottom edge), not focusable, user data "hotkey"; inside a text block with the
  digit, black, centred (Font).
- **Block icon** (node cannot be used): the cancel sprite, relative 0.9, `Center`, colour
  `gui.Red` × 0.75, hover `gui.Red`; with a tooltip it becomes focusable and shows the
  tooltip in red. The node and its icon become unfocusable.
- **Connectors** (drawn by the connector layer, behind the nodes): from the centre node to
  each option node (skipped when the option nodes are assignment nodes), to the return
  node, to the shortcut centre (if visible) and from it to each shortcut node. A line starts
  at the start node's centre moved toward the end by the start margin and ends at the end
  node's centre moved back by the end margin; skipped for a missing or hidden end node.
  Colour and width: when nothing is selected and the mouse is on the end node (not the
  shortcut centre), or when the selection is highlighted and the end node is the selected
  one (or it is the shortcut centre and the mouse is on a shortcut node) → the end node's
  colour-source **hover** colour (white without one), width 4; otherwise its current colour
  (white × 0.75 without one), width 2. Minimap mode (§7.8): instead of centre → option
  lines, each item icon gets a line from the item's map position (margin 0) to the icon
  (margin = 0.25 node), width 1, skipped when the icon is within that radius of the item,
  plus a 3 × 3 square in the icon's colour at the item position (−1, −1).

Positions on a circle: point k of n with first angle a = (cos(a + k × 2π ÷ n), sin(a + k ×
2π ÷ n)) × radius, angles in screen space (y down, so 90° is straight down), converted to
integer pixels by truncation toward zero. Nodes are moved to their offsets from the frame
centre over 0.2 s (SmoothStep, GL §2.7); the "target position" of a moving node is its final
offset.

### 7.4 Root level

#### 7.4.1 Category nodes

Available categories = every category (`Emergency`, `Movement`, `Power`, `Maintenance`,
`Operate`, in that order) that has at least one order prefab that is not a report (computed
once per crew manager). Vanilla: Emergency, Movement, Maintenance, Operate (no vanilla order
has `Power`; `chargebatteries`, `pumpwater` and `refuelitems` have no category). Positions:
circle of radius D, n = category count, first angle 225°; node k gets hotkey (k + 1) mod 10.
Each node: size node, `Center`, user data = the category, click = navigate forward (§7.10);
icon = the category icon (`OrderCategory` element: sprite, colour), tooltip
`ordercategorytitle.<category>` plus a new line and `ordercategorydescription.<category>`
when that is not blank; hotkey badge.

1080p (D 150, node 100; frame centre (960, 540)): Emergency (804, 384), Movement (1016,
384), Maintenance (1016, 596), Operate (804, 596), each 100 × 100, hotkeys 1–4.

#### 7.4.2 Shortcut nodes (at most 4)

Built only when there is a target submarine (§7.13). "Delegable" order = C has no job whose
appropriate orders contain it (AH §12.5). "Not duplicate" = there is no character context,
or the context character has no current order with that identifier (and that option, when
the shortcut has one). Candidates in order, each only while fewer than 4 exist:

1. **Power up the reactor**: the sub has an item tagged `reactor`, interactable for the
   player team, with a `Reactor`; `operatereactor` delegable; the reactor's output ≤ 0
   (not producing); nobody in the crew has it selected; not duplicate → `operatereactor`
   with option `powerup` targeting the reactor (option node).
2. **Steer**: `steer` delegable and not duplicate; the sub's player-interactable nav
   terminal (tag `navterminal`) is not selected by any crew member and its `Steering` has
   power → `steer` targeting it.
3. **Fight intruders**: delegable, an active `reportintruders` order exists, not duplicate.
4. **Fix leaks**: delegable, not duplicate, an active `reportbreach` exists.
5. **Repairs**, when an active `reportbrokendevices` exists: `repairelectrical` (delegable,
   some active broken-device report targets a repairable requiring `electrical`; added if
   not duplicate), `repairmechanical` (same with `mechanical`); if neither applied,
   `repairsystems` (delegable, not duplicate). (Player reports have no item target, so
   player-made broken-device reports only ever yield `repairsystems`.)
6. **Extinguish fires**: not duplicate, an active `reportfire` exists (not checked for
   delegation).
7. With a character context: that character's job's appropriate orders, in job order,
   each if not duplicate, not already a shortcut, not a report, has a category, and (if it
   must set a target) has at least one matching item on the target sub for the context
   character.
8. With a character context that has orders (not "dismissed"): the dismissal order
   (without option = dismiss all).

Then shortcuts whose order is not available (§7.5) are dropped. If any remain: the
**shortcut centre** (frame of shortcut-centre size, icon style `CommandShortcutNode`,
colours fixed) moves to (0, int(1.35 D)) (1080p: (0, 202) → (936, 718, 48, 48)); the k-th
shortcut node (size shortcut node, no hotkey) moves to that offset + point (n − k) of 2n + 2
on a circle of radius 0.75 D, first angle 0 — i.e. they fan out **below** the shortcut
centre (n = 1: straight down; n = 2: at 120° and 60°; n = 4: 144°, 108°, 72°, 36°). A
shortcut without option is an order node (§7.5 rules), with an option an option node (§7.7).

### 7.5 Order nodes of a category

Orders = prefabs of that category that are not reports and **available**, sorted by
identifier. Available: `assaultenemy` only when the context character (else C) is in a sub
docked/connected to a sub of another team; every other order: not hidden. Vanilla lists:
Emergency: `extinguishfires`, `fightintruders`, `findweapon`, `rescue` (+`assaultenemy`
first when available); Movement: `follow`, `prepareforexpedition`, `return`, `wait`;
Maintenance: `cleanupitems`, `deconstructitems`, `fixleaks`, `gardening`, `loaditems`,
`repairelectrical`, `repairmechanical`, `repairsystems`; Operate: `operatereactor`,
`operateweapons`, `steer`.

Placement for m nodes: circle radius D with m points if m is odd, m + 1 if even; first angle
= b + 360° ÷ m ÷ 2 (odd) or b + 360° ÷ (m + 1) (even), where b = the bearing (degrees, screen
space, 0…360) from the centre node's target position to the return node's target position
(90° when there is none; toward the shortcut centre if that exists instead). So the nodes
spread evenly around the centre and leave the slot of the return node free. Node k gets
hotkey (k + 1) mod 10 unless disabled.

Each node (an **order node**, also used for contextual orders and shortcuts):
- **missing targets** (category nodes only): the order must set a target, has a target type
  or target items or required items, and has no matching item interactable for the context
  character (else C) on the player sub (AH §12.2 target matching) → disabled with block
  tooltip `commandui.novalidtargets`;
- **cannot be heard** → disabled with block tooltip `nocharactercanhear` (no context) or
  `thischaractercanthear`. "Can be heard": with a character context, that character can hear
  C (CB §3); without, some crew character other than C (or an orderable friendly NPC in the
  list) can hear C;
- "must set option or target" = the prefab has options (more than one visible option); or,
  without item context, it must set a target and more than one matching item exists on the
  target sub; with exactly one matching item that item becomes the target directly;
- **click** (refused when disabled or orders cannot be issued): must set option or target →
  navigate forward (§7.10: options §7.7 or minimap §7.8); else if the order must be
  manually assigned and there is no character context → assignment nodes (§7.9); else
  issue: recipient = the context character, or quick assignment (AH §12.6) unless the
  order is crew-wide (then no recipient); priority §9.2; giver C (§9.1); close the
  interface;
- **right click** → assignment nodes, only when allowed: no character context, the order
  is not crew-wide, has no options or has its option set, and (does not need a target, or
  has an item context, or fewer than 2 matching items);
- icon: the order's symbol sprite in the order colour; tooltip = the order name (the
  contextual name, `OrderNameContextual.<id>` falling back to the name, in a contextual
  menu); when quick assignment applies (no option/target to set, no context, not manually
  assigned, not crew-wide) the tooltip adds two lines: primary mouse label + ": " +
  `commandui.quickassigntooltip`, secondary mouse label + ": " +
  `commandui.manualassigntooltip`;
- hotkey badge unless disabled or no hotkey.

Example, 1080p, Movement opened from the root: the old centre becomes the return node at
(−68, 68) (bearing 135°); m = 4 → 5 slots of 72°, first at 207°: `follow` (−133, −68),
`prepareforexpedition` (23, −148), `return` (148, −23), `wait` (68, 133) (offsets from the
frame centre).

### 7.6 Contextual orders (item or hull context, built once per opening)

**Item context** (the item must be interactable for the player team), for every order
prefab in prefab order:
- skipped if it operates through a controller and the item has no `Controller`;
- prefab with option-specific target items: one order per option whose targets match the
  item (tags or identifier), with that option and the item as target;
- else if its target items match the item, or the item has a matching component (AH
  §12.2): with options → an untargeted instance (options come next, §7.7), else an order
  targeting the item and component.
Then:
- an item with a `Controller` and no `operateweapons` yet: the first turret connected to
  it (directly, else recursively) that matches `operateweapons`' targets → `operateweapons`
  on that turret;
- no `repairsystems` yet and some repairable of the item is below its repair threshold
  (`repair.md`): `repairelectrical` if a repairable requires `electrical`, else
  `repairmechanical` if one requires `mechanical`, else `repairsystems`, targeting the item;
- `pumpwater` is removed again when the item's `Pump` is auto-controlled;
- no `gardening` yet and the item is a valid gardening target with a `Planter` →
  `gardening` on it;
- no `cleanupitems` yet and the item is a valid clean-up target or container (AI rules,
  `ai-objectives.md`) → `cleanupitems` on it;
- the **ignore** order: `ignorethis` if the item is not marked ignored, else `unignorethis`
  (with C as giver).

**Hull context**: `fixleaks` targeting the hull; with a wall context, the ignore/unignore
order for that wall section.

**For both** (and for an empty context): `wait` at the cursor's world position (with the hull
there, guessing C's hull) unless the item is inside an inventory; if every order so far is a
movement order and the crew has someone besides C → `follow`; if some crew character is not
dismissed → the dismissal (all).

Then unavailable orders are removed. Placement: circle radius D, n = count, first angle 90°
+ 180° ÷ n. Node k: hotkey (k + 1) mod 10; disabled (block icon) when nobody can hear C and
the order is not crew-wide; order node (§7.5) without option, option node (§7.7) with one.

Contextual entity under the cursor (`ContextualCommand` held): a focused character that is
alive, friendly and on C's team → that character, unless C also focuses an item that is
closer to the cursor (then the item); else a breached hull at the hovered wall: the first
open gap (opening > 0) of a player-team player submarine that has a wall, no door and links
to a hull, whose wall rectangle contains the cursor → the hull the water flows into, and
the wall section under the cursor; else C's focused item.

Focus texts: an item or slot tooltip shows `itemmsgcontextualorders` while
`ContextualCommand` is held, otherwise `itemmsg.morreoptionsavailable` (CHUD §10.1, IH).

### 7.7 Option nodes

For an order with options and a target item (the item context; for controller orders the
first turret connected to it; or the order's own target, or the single matching item):
the order gets that item and component. One node per option that is valid (AH §12.2), in
option order, placed like §7.5 for m = option count (slots counted over all options,
invalid ones leave a gap at the end), hotkey (option index + 1) mod 10. Each node:
- size node, user data = the order with that option;
- click (orders can be issued): manually-assigned order without character context →
  assignment nodes; else issue to the context character or by quick assignment, priority
  §9.2, giver C, close;
- right click → assignment nodes when allowed (§7.5 rule);
- icon: the option sprite (if the prefab has one for it) in the order colour; tooltip =
  the option name (`OrderOptions.<id>` split at commas), plus the two assignment lines
  when there is no character context and the order is neither manual nor crew-wide;
- when nobody/that character cannot hear C: unfocusable with block icon and tooltip;
  otherwise the hotkey badge.

### 7.8 Target minimap

Used when an order node needs a target and the target submarine has more than one
matching item (and there is no item context):
- frame size: sub wider than tall → width = min(W ÷ 2, W − 50) ÷ 2, height = trunc(width ×
  sub height ÷ sub width); else height = min(int(0.6 H), H − 50) ÷ 2 and width from the
  ratio. Borders = the sub's docked borders (outposts included only in a team-1 outpost
  level). Anchor `Center`, pivot `BottomCenter`, offset (0, −150), style `InnerFrame`.
  1080p Humpback (4662 × 1236, SM §6.2): (720, 263, 480, 127) (UNVERIFIED U4);
- inside: a **map of the sub** (below), a custom layer drawing the sub's hull outline
  vertices (scaled by min(frame w ÷ borders w, frame h ÷ borders h) × 0.9, centred) as
  10-px lines in dark cyan × U(0.3, 0.35) (a new unsynced random alpha per segment per
  frame, i.e. a flicker);
- per matching item with a map point: a button of int(50 g) square, SmallFont, placed at
  the item's point with an anchor pointing away from the map centre (left half and upper
  half → bottom-right corner; left/lower → top-right; right/upper → bottom-left; right/
  lower → top-left), user data = the order targeting that item and component; icon = the
  item's minimap icon (else the order symbol), colour = order colour (yellow `gui.Yellow`
  for items in an outpost) × 0.5 if some crew member already has this order on this item,
  tooltip = item name; no hotkey. Click: with options → navigate forward to option nodes;
  manually assigned without character context → assignment nodes; else issue (quick
  assignment or context), close. Right click → assignment nodes when no character context,
  not crew-wide, and options set or none;
- the buttons are pushed apart with the overlap prevention of IH §4.3 (clamp area = the
  screen inset by 10 px, disallowed area = the map's hull container shrunk to 90 %
  around its centre);
- the connector layer moves into the frame (first child) and draws item lines (§7.3);
- a shadow: `OuterGlow` frame of frame size + int(200 g) each way, centred, black × 0.9,
  behind the frame;
- the return node goes to the bottom: offset (0, int(0.65 D)).

**Map of the sub** (`CreateMiniMap`): a hull container fitted into the frame with the sub's
aspect (as SM §6.2), relative size × 0.9, `Center`. Standalone hulls (hull list order): a
frame with style `MiniMapRoom` (sliced, `UIAtlasDevices.png` 1, 641, 32, 32) and a child
`ScanLines` frame, both coloured dark cyan × 0.8 (yellow × 0.8 for outpost hulls), user data
= the hull, relative rectangle as SM §6.1. Linked hull groups: per member a `ScanLinesSeamless`
frame with the snapped rectangle (snapping and outline polygon as SM §6.4, but **without**
the gap-closing step and **without** reversing the hull list, so a frame's hull user data
may not match its rectangle — harmless here; UNVERIFIED U5), plus an outline component
drawing the polygon with 2-px lines in the group colour. Points of interest: a 1 × 1 px
unfocusable frame at each matching item's relative position, user data = the item (the
option buttons above are children of these).

### 7.9 Assignment nodes (manual assignment)

Opened from a node (order, option or minimap button). Nothing happens without a centre
node (the interface closes) or when the candidate list is empty. Candidates: for the
dismissal: crew characters plus orderable friendly NPCs that are not dismissed, by display
name; otherwise the quick-assignment sort of AH §12.6 over the crew plus orderable friendly
NPCs, **including C** except for `follow`.

1. The clicked node leaves the option nodes; all option nodes are removed; the current
   return node (if any) is hidden and pushed to history; the centre node becomes the return
   node at (0, int(0.65 D)) (below).
2. Without minimap: the clicked node becomes the centre. With minimap: an option-less
   order's button becomes the centre (re-anchored to the centre); with an option, a new
   button of centre size with the option sprite (tooltip = option name) becomes the centre;
   the minimap is hidden. The shortcut centre is removed.
3. Rings (radius R = 1.8 D): q characters on a ring use a circle of 2s + 2 points (s = 7 if
   q is odd, else 6) with first angle 180° + 360° ÷ (2s + 2); the first ring's circle is
   centred at (0, 0.5 R) below the centre, the second at the centre; of the s positions,
   (s − q) ÷ 2 are skipped at each end so the q nodes are centred. Counts: ≤ 5 characters →
   one ring; 6–10 → first ring ⌊q ÷ 2⌋, second ring the rest; > 10 → 5 and 4, the rest go
   to the **expand** node.
4. Hotkeys 1, 2, … in creation order (mod 10). Without expansion: the return node gets the
   next hotkey (enlarged badge). With expansion: the remaining characters sorted by job name
   then display name; an expand node (assignment size, at the last position of the second
   ring, icon style `CommandExpandNode` in the order colour, tooltip `commandui.expand`)
   with the next hotkey; the return node the one after.
5. **Expand click**: the remaining characters are placed on a circle of 20 points, radius
   2.7 D, first angle −90° − (count − 1) × 9° (centred at the top), no hotkeys, name labels
   1.15 × wide; clicking expand again removes them.
6. **Assignment node** (assignment size, user data = character): icon (relative 1.2,
   centred, scaled to fit) = the character's top-priority current order's symbol (tooltip:
   name and " (option name)") or style `CommandIdleNode`; colour job colour × 0.75, hover
   and pressed job colour; name label above (width = node size × label scale, SmallFont,
   upper case, centred, pivot `BottomCenter`, relative offset (0, −0.25), name shortened to
   fit, job colour × 0.75, hover job colour); job small icon (relative 0.4, top centre,
   pivot centre, offset so it sits at the top of the enlarged icon, job colour). When the
   character cannot hear C: unfocusable, block icon `thischaractercanthear`, no hotkey key.
   Click (orders can be issued): if the order must set a target and has none, the first
   matching item on the target sub; issue to this character with priority §9.2 and giver
   C; close.
7. Assignment nodes have no connectors (§7.3).

### 7.10 Navigation

- **Navigate forward** (from a category, order or minimap node): the node leaves the option
  /shortcut lists; all option nodes are removed; the minimap is hidden; the current return
  node (if any) loses its hotkey badge, is hidden with its children and pushed onto the
  history stack; the old centre becomes the return node: offset = (0, int(0.65 D)) if the
  minimap was visible or the node's order has more than one matching item on C's sub,
  else the clicked node's offset × −0.65 (truncated); the clicked node becomes the centre;
  the shortcut centre is removed; the next level is built (categories → order nodes §7.5;
  an order → minimap §7.8 or option nodes §7.7; a minimap button with options → option
  nodes); the return hotkey is set.
- **Set centre**: the node moves to (0, 0) and scales to the centre size over 0.2 s; its
  hotkey badge is removed; each child's colour := its hover colour × 0.75 and all its state
  colours := that; tooltip := the character context's name (if any); the node loses its
  click handlers and becomes unfocusable.
- **Set return node**: moves to the offset and scales to the return size over 0.2 s; each
  child's hover/pressed/selected colour := colour ÷ 0.75 and tooltip := `commandui.return`;
  click = navigate backward; focusable.
- **Navigate backward** (click on the return node): option nodes removed, minimap hidden,
  the current centre node removed; the return node becomes the centre; the history top (if
  any) becomes the return node again at its own offset, shown, badge removed; else no
  return node. Then the level for the new centre's user data is rebuilt (none → root).
- **Return hotkey**: when a return node is visible: 1 in minimap mode, else option count +
  1 (+1 more when the expand node is visible), mod 10; enlarged badge.

### 7.11 Input while open (each crew manager update)

Let "mouse on option" = on any option node, "mouse on shortcut" = on a shortcut node.

1. **Close** (§7.12) when any holds: `Deselect` hit (default right mouse) unless it was a
   secondary click on an option or shortcut node (those open assignment); Escape hit; orders
   can no longer be issued; or the `Command` key was hit while nothing is selected and
   clickless selection is off, provided the interface "can toggle" (always, unless
   `Command` is bound to the primary mouse button — then only when the mouse is on no
   option, shortcut, extra or return node).
2. Else if the `Command` key is **up**: if it can toggle, this is not the opening press,
   clickless selection is active and the time on the selected node is < 0.15 s → close.
   Otherwise clickless selection and "opening click" := false and the selection is reset.
3. Else if `Command` is **held** and the minimap is not shown (**clickless selection**):
   if the mouse is not on the centre node: clickless := true; mouse bearing = bearing from
   the centre node's centre to the mouse, y flipped (counter-clockwise from the right);
   among the option nodes and the return node, the closest is the one whose bearing from the
   centre (computed from the nodes' offsets, y flipped) differs least from the mouse
   bearing (plain absolute difference, no wrap-around at 0°/360° — reproduce); if it is
   focusable and already selected: time += dt; at ≥ 0.75 s it is activated (Shift held →
   its secondary action, else its click) and the selection reset; at ≥ 0.15 s (once) its
   children take their hover colours (highlight). Otherwise the selection becomes that node
   (time 0, previous selection's children back to hover × 0.75). Mouse on the centre node →
   selection reset.
4. **Digit hotkeys** (always, also in steps 1–3's frames unless closed): the first option
   node whose key (`D1`…`D9`, `D0`) was hit is activated (Shift → secondary action), the
   selection reset. Otherwise the return-node key → navigate backward; else the expand key →
   expand.
5. When the interface is closed and `Command` is not held, clickless := false (so holding
   the key after closing does not reopen it).

Digit keys are the keyboard's number row (not the numpad). While open the inventory number
hotkeys and inventory hover are disabled (IH), Escape does not open the pause menu, and the
camera's cursor offset is suppressed (CAM §3.2 step 4).

### 7.12 Closing

Remove the frame and every node; clear history, contexts, contextual orders, extra
characters, selection and hotkeys; C follows the cursor again; set "closed this update"
(the interface still counts as open for the rest of this update, so number-key hotkeys do
not fire on the closing frame; the flag clears after the next open check). Closing makes no
sound.

### 7.13 Target submarine

The main sub; for a team-2 C with two main subs the second one; when C is in a sub of its
team that is not the main sub and not connected to it (an undocked shuttle) → that sub.

---

## 8. Report buttons (single player, beside the chat box)

### 8.1 Construction (with the crew manager, after the chat box)

- **Chat toggle button** (CB §7): int(182 × g × 0.4) × int(99 × g × 0.4) (72 × 39 at g = 1),
  style `ChatToggleButton`, tooltip `hudbutton.chatbox` (`[key]` = `ChatBox` binding),
  mouse rect not clamped; click toggles the chat box. Positioned by the chat box (CB §5).
- **Reports** = order prefabs visible as report buttons (crew-wide, no required target, not
  hidden, has a symbol, not traitor-only unless traitors are on; SM §9.7), sorted by
  identifier: `reportbreach`, `reportbrokendevices`, `reportfire`, `reportintruders`,
  `requestfirstaid`. None → error, no buttons.
- **Report frame**: vertical layout group, width = (chat area height − toggle height −
  int((n − 1) × 5 g)) ÷ n (integer division; 1080p: (270 − 39 − 20) ÷ 5 = 42), height = chat
  area height − toggle height (231), absolute spacing int(5 g), not focusable, initially
  hidden.
- **Button** per report (as SM §9.7: no style, 1 × 1 with scale basis `BothWidth` → square
  42 × 42, mouse rect not clamped; image of the symbol flipped horizontally, order colour,
  hover lerp(colour, white, 0.5); tooltip = order name in its colour + new line +
  `draganddropreports`), with one difference: its `OuterGlowCircular` child (1.5 × the
  button, `Center`, colour `gui.Red` × 0.8, hover red, pressed red × 0.6, user data
  "highlighted", not focusable) **is used** here (§8.2).

### 8.2 Per update (`UpdateReports`, end of the crew manager update)

"Can report" = C is in a hull of a submarine, C's speech impediment < 100, C can use a radio
(CB §3: an equipped chat-linked radio that can transmit), that sub is of C's team and not a
wreck. If not → frame hidden. If yes:
- frame visible unless C's HUD is locked (CHUD §1); when hidden, stop;
- frame offset := (chat frame right + int(10 g), chat frame top) — the buttons slide with
  the chat box (1080p open: x 466, y 799; buttons at y 799, 846, 893, 940, 987);
- highlight glows: `reportfire` when C's hull has a fire source; `reportbreach` when one of
  the hull's gaps is not room-to-room and open > 0; `reportintruders` when some character in
  C's hull is a valid intruder target for C (AI rule, `ai-objectives.md` fight intruders,
  not counting other subs);
- each visible glow pulses: local scale 1.25 + 0.25 × sin(5 × total time).

### 8.3 Click and drag

- **Press** on a button: dragged report := that prefab, threshold := half the larger
  button side, drop pending false, skip frames 2, drag point := button centre.
- **Dragged-report update** (each crew manager update, before the command interface):
  while not dropping: drag flag := drag flag or mouse farther than the threshold from the
  drag point; when the primary button is released: if dragging → drop pending; else the
  dragged report is cleared; drag point and drag flag reset. While drop pending: wait 2
  updates, then: target hull = user data of the frame under the mouse (or its parent's)
  if it is a hull (status monitor hull frames, command minimap hull frames); clear the drag
  state; if there is no hull and the mouse is on a visible focusable component → nothing;
  else the hull at the mouse's world position (may be none) → **create report** (§9.4).
- **Click** (release without drag): the button's click runs after the crew manager update
  has cleared the dragged report, so it issues the report (§9.4) unless orders cannot be
  issued or a report is still being dragged.
- While dragging, the order symbol is drawn at the cursor before the cursor: scale 32 ÷
  max(sprite w, h) × g, centred, order colour (SM §9.7); status-monitor hull frames under
  the mouse highlight (SM §9.1).

---

## 9. Issuing an order

### 9.1 Set character order (single player)

Input: recipient (may be none), the order (with giver = C, priority and target), "is new
order" (default true).

**Crew-wide orders** (`targetallcharacters`: reports, ignore/deconstruct marks):
- report: hull = the order's target hull, else the giver's hull; neither → nothing. The
  report becomes an **active order** on that hull with the prefab's fade-out (§10);
- deconstruct marks: `deconstructthis` adds the target item and every item stacked with it
  to the deconstruct set (hint hook), `dontdeconstructthis` removes them;
- ignore marks: an item target → each stacked item gets "ordered to be ignored" = (order is
  `ignorethis`) and an active order (no fade) for it; another ignorable entity → the same
  for it; a wall section (index from the order, else the context wall) → the section's flag
  and an active order for it; anything else → nothing; hull for the message = the wall
  section's hull, the item's hull, or the hull at the entity's position;
- the giver **speaks** the line (CB §4.2) with type **Order**: text = the order's chat text
  (AH §12.2) with no name, `[roomname]` = that hull's display name, "to self" false, new-order
  flag passed through.

**Targeted orders**: no recipient → nothing. Otherwise:
- the recipient's **set order** (AH §12.6: hearing check against the giver, option
  validity, auto-dismiss, list update, talents, AI hook) with "speak" = recipient ≠ giver;
- the chat text: the order's chat text with `[name]` = recipient's name, `[roomname]` = the
  **giver's** hull display name, `[target]` = the target's name, "to self" = recipient is
  the giver, the order's option, new-order flag; dismissal/rearrange variants per AH §12.2;
- the giver **speaks** it (no explicit type: radio if the giver can use a radio, else
  default; CB §4.2). An empty text (e.g. rearranging one's own orders) is not spoken.

Note: the text is spoken even when the recipient could not hear the giver (the order is then
ignored by the recipient, AH §12.6 step 1). The UI disables nodes for characters that cannot
hear (§7.5), so this happens only for quick assignment fallbacks (quick assignment returns
the giver when nobody can hear).

### 9.2 Manual priority of a new order

From the UI: the recipient's info rule (AH §12.6 "Manual priority of a newly given order");
no recipient (crew-wide) → 3. Re-ordering by drag: §6.1.

### 9.3 Quick assignment

AH §12.6 "Quick assignment", with the crew characters as candidates (plus nothing else),
the giver = C, giver excluded. Its "lower current objective priority" key uses the bot's AI
objective priority (0 without AI).

### 9.4 Create report (button or drop)

C's sub must exist, be of C's team and not a wreck (else nothing). A new instance of the
report targeting the hull (may be none; then the giver's hull is used, §9.1) with giver C
and manual priority 3 → set character order without recipient (§9.1). Then (single
player) the report is passed to the AI's problem-reporting hook (AH §5.4), which makes bots
react; **AI side**.

### 9.5 Where the UI ends and the AI begins

UI side (this spec, implement now):
- everything up to and including the recipient's **order list** (AH §12.6 steps 1–6, the
  per-character current orders with priorities 3/2/1, which drive the crew list icons §6),
  the crew-wide active orders (§10), the deconstruct/ignore flags on items and walls, the
  giver's chat line and speech bubble (CB), and the world order indicators (CHUD §11.3);
- the bot-independent parts of quick assignment (AI priority key = 0).

AI side (later, `ai-human.md`): step 7 of AH §12.6 (the objective manager's set order, §11.9:
objective creation, affirmative/negative reply line after 1 s, self-dismissal when the
objective completes or is abandoned — which then updates the icons through §6.1), the
problem-reporting hook of reports, the objective icon and order highlight of §4.4, the
"controller reset" wait of §5.3. Until it exists orders are recorded and displayed but no
bot acts or replies.

---

## 10. Active orders (crew-wide list)

Entries: (order, optional fade-out time). **Add**:
- an order without target entity → warning, not added;
- `unignorethis` is matched against `ignorethis` entries: an existing entry with the same
  prefab (ignore for unignore), the same target (hulls also match a hull linked to the
  entry's hull) and, for wall-section targets, the same section index:
  - found, not unignore → its fade-out time is replaced by the new one (a repeated report
    restarts the 20 s), not added again;
  - found, unignore → the entry is removed (for an item: also every ignore entry of its
    stacked items, whose flags are cleared);
- not found, not unignore → deconstruct marks update the deconstruct set (as §9.1); an
  ignore order on an item adds one entry per stacked item (flag set); otherwise the order
  is added; hint hook.
**Update** (crew manager update, first): every fade-out time decreases by dt; entries whose
fade-out reached ≤ 0 or whose target entity was removed are dropped.
**Restore after loading a save**: one ignore entry per item/wall section flagged as ignored
(saves keep the flags on the entities, AH §20.2). Nothing else of this list is saved: reports are
gone after loading. (Saves of older versions have a crew-wide `activeorders` element, which the
original still reads and Abyssal keeps out of the simulation.)
Users: world indicators (CHUD §11.3), shortcut nodes (§7.4.2), status monitor cards (SM
§9.5.2), AI (reports, AH §5.4).

---

## 11. Sounds

All are UI sounds (AU: `GUISoundType` → `Content/Sounds/sounds.xml`); none of this has world
sounds. Chat sounds: CB §12.

| Event | Sound |
|---|---|
| `CrewOrders` key toggles the crew list | `PopupMenu` |
| top-left crew / command / tab buttons, crew row command button, command nodes clicked with the mouse (category, order, option, assignment, expand, return, minimap buttons), report buttons clicked | `Select` (default button click sound, plays on every left-button click of an enabled button, also when its action refuses; AU) |
| command interface opened by the `Command` key or the contextual inventory path | `PopupMenu` |
| command node activated by hotkey or clickless selection; right-click actions; closing | none |
| crew row clicked (switch), Z/X switching, death animation, order icon changes, report drag/drop | none |
| order icon right click (dismiss), previous-order icon click/right click | the order icon is an image (no sound); the previous-order icon is a button → `Select` on left click only |
| order given | the giver's chat line plays the chat message sound (CB §12); the bot's reply (AI) likewise |

---

## 12. Texts (`abyssal-l10n` keys, all from the install's text packs)

| Key (placeholders) | Use |
|---|---|
| `hudbutton.crewlist`, `hudbutton.commandinterface`, `hudbutton.tabmenu`, `hudbutton.chatbox` (`[key]`) | top-left / chat toggle tooltips |
| `crewlistelementtooltip` (`[name]`, `[job]`) | row tooltip |
| `inputtype.command` | row command button tooltip |
| `crewlistordericontooltip` (`[ordername]`, `[orderoption]`) | order icon tooltip |
| `crewlistobjectivetooltip` (`[objective]`), `objective.<identifier>` | objective icon tooltip |
| `OrderName.<id>`, `OrderNameContextual.<id>`, `OrderOptions.<id>` | order and option names (AH §12.1) |
| `OrderDialog.<id>[.<option>]`, `OrderDialogSelf.<id>[.<option>]`, `OrderDialog.dismissed.<id>`, `rearrangedorders` (`[name]`, `[target]`, `[roomname]`) | chat lines (AH §12.2) |
| `ordercategorytitle.<category>`, `ordercategorydescription.<category>` | category tooltips |
| `commandui.return`, `commandui.expand`, `commandui.quickassigntooltip`, `commandui.manualassigntooltip`, `commandui.novalidtargets` | command interface |
| `nocharactercanhear`, `thischaractercanthear` | block icon tooltips |
| `draganddropreports` | report tooltip |
| `itemmsgcontextualorders`, `itemmsg.morreoptionsavailable` | focus/slot texts (CHUD, IH) |
| `MutedLocally`, `MutedGlobally` | muted icon (multiplayer only) |

Mouse button labels in tooltips come from the input display names (KB §6). Category names
in keys use the enum name (`Emergency`, …; lookup is case-insensitive, `texts.md`). No
Abyssal-own strings are introduced.

---

## 13. Install data

### 13.1 `Orders.xml` (1.15.40.0; colours RGBA)

Categories: emergency (235, 115, 68, 250) `CommandUIAtlas.png` (0, 0); movement (156, 125,
236, 250) (128, 0); power (246, 151, 74, 250) (256, 0); maintenance (125, 164, 236, 250)
(768, 512); operate (125, 236, 167, 250) (512, 0); all 128 × 128.

Order colour = its own `color`, else its category's, else white. Symbol sprites (128 × 128;
`A` = `CommandUIAtlas.png`, `B` = `CommandUIBackground.png`, `M` = `MainIconsAtlas.png`):

| Order | Colour | Symbol | Option sprites |
|---|---|---|---|
| dismissed | white | A 640,512 | — |
| ignorethis / unignorethis | white | A 768,640 / A 896,640 | — |
| follow, wait, return | movement | A 128,256 / A 128,128 / B 0,896 | — |
| prepareforexpedition (prepareforboarding hidden) | movement | B 384,896 | — |
| findweapon | emergency | B 256,896 | — |
| operatereactor | operate | A 256,128 | powerup A 768,384; shutdown A 896,384 |
| operateweapons | operate | A 512,256 | — |
| steer | operate | A 512,128 | maintainposition A 768,128; navigateback A 640,768; navigatetodestination A 640,128 |
| fixleaks | maintenance | A 384,256 | — |
| extinguishfires | emergency | A 0,384 | — |
| fightintruders | emergency | `TalentsIcons3.png` 128,128 | — |
| assaultenemy | emergency | A 0,256 | — |
| chargebatteries | white (no category) | A 256,256 | charge A 896,128; stopcharging A 896,256 |
| pumpwater | white (no category) | A 128,384 | pumpout/pumpin/stoppumping B sheet (0,6)/(1,6)/(2,6) |
| rescue | emergency | A 0,128 | — |
| repairsystems / repairmechanical / repairelectrical | maintenance | A 384,0 / A 384,128 / A 512,512 | — |
| gardening | maintenance | `CampaignUIAtlas2.png` 1024,640 | — |
| loaditems | maintenance | B sheet (4,7) | batterycells (6,7), oxygentanks (7,7), turretammo (5,7) |
| refuelitems | 255,120,0,200 | B sheet (7,7) | — |
| cleanupitems | maintenance | A 896,512 | — |
| deconstructitems, deconstructthis, dontdeconstructthis | maintenance / white / white | A 640,258 | — |
| reportfire | 255,120,0,200 | M 256,512 | — |
| reportbreach | 136,169,195,200 | M 384,512 | — |
| reportintruders | 151,169,130,200 | M 640,512 | — |
| reportbrokendevices | 245,211,7,200 | M 512,512 | — |
| requestfirstaid | 252,110,110,200 | M 128,512 | — |

Sheet sprites use 128 × 128 elements. Consequences: `chargebatteries` cannot be given from
the vanilla UI at all (no category, no target type or items, so no contextual match);
`pumpwater` only contextually on a pump (and not when the pump is auto-controlled);
`refuelitems` only contextually on items tagged `refuelableitem`.

### 13.2 Styles (`style.xml`)

`CrewListToggleButton`, `CommandButton`, `TabMenuButton` (`InventoryUIAtlas.png` 111 × 66
state sprites), `CrewListBackground` (§4.3), `CrewListCommandButton` (`CommandUIAtlas.png`
40 × 40: None 384,640; Hover 427,640; Pressed 470,640), `VerticalLine` (`UIAtlasGeneral.png`
9,488,3,327, `Size` width 2), `GUISoundIcon` (25,497,35,38 with `sheetindices`),
`GUISoundIconDisabled`, `OuterGlowCircular` (`UIAtlasGeneral.png` 177,637,170,170, colour
white × 0.8), `OuterGlow`, `InnerFrame`, `CommandBackground`, `CommandStartNode` (colour
180,196,137,250; A 896,0), `CommandNodeContainer` (A 384,384), `CommandShortcutNode` (colour
230,114,114; A 640,384), `CommandExpandNode` (A 256,384), `CommandIdleNode` (A 384,512),
`CommandHotkeyContainer` (colour 180,196,137,250; A 257,513,28,28), `MiniMapRoom`,
`ScanLines`, `ScanLinesSeamless`, `GUIScrollBar`, `ChatToggleButton`. All read from the
style file (US §1), never hard-coded.

---

## 14. Constants

| Constant | Value | Use |
|---|---|---|
| max crew size | 16 | crew manager (campaign hiring) |
| max current orders | 3 | §6 |
| highest manual priority | 3 | §6, §9.2 |
| row min height | 32 px | §4.2 |
| job icon minimum row width | 220 px | §4.3 |
| list slide speed | 2 /s | §4.5 |
| node colour multiplier | 0.75 | §7.3 |
| node animation | 0.2 s | §7.3 |
| node distance D | int(150 g) | §7.2 |
| return node distance factor | 0.65 | §7.10 |
| clickless select / highlight / quick-release | 0.75 s / 0.15 s / 0.15 s | §7.11 |
| max shortcut nodes | 4 | §7.4.2 |
| assignment ring radius | 1.8 D; expansion 2.7 D, 20 slots | §7.9 |
| minimap offset | (0, −150), pivot bottom-centre | §7.8 |
| report highlight pulse | 1.25 ± 0.25, 5 rad/s | §8.2 |
| report drop delay | 2 updates | §8.3 |
| friendly NPC row distance | 500 units | §4.4 |
| death animation | 1 s dark red + 1 s fold/fade | §4.8 |
| speaking icon | 1 s, 4 frames | §4.11 |

---

## 15. Implementation notes for Abyssal

- **Threads**: the crew manager UI state lives with the UI (client side); character
  switching changes "controlled character", which the simulation thread owns. The UI sends
  a command ("control character X", "set order …") to the sim; the crew list reads crew
  membership, order lists, alive/dead/unconscious and job data from the snapshot. Order
  issuing (§9.1) and active orders (§10) are simulation state (they are saved and
  networked in the original).
- **Order data** exists only as AH §12 describes; implement the per-character current-order
  list (AH §12.6 steps 1–6) and the active-order list as sim components/resources; leave the
  step-7 AI hook empty.
- **Hearing** (`CanHearCharacter`) needs CB §3 (radio + distance); it gates nodes and the
  order delivery. Without wifi headsets in the crew's inventory (CI §8 gives headsets) only
  distance applies.
- **Tick placement**: key switching, command interface input, chat box update, crew list
  update and report update all run inside the crew manager update at GLP §2.1 step 3, in
  that order (switch keys; HUD-disabled check; dragged report; command interface; chat box;
  crew list; reports). The crew-list rebuild and update-list insertion happen when the GUI
  update list is built (CHUD §4.2).
- **Rendering**: everything is ordinary GUI (GL); the command background is a full-screen
  image; connectors are 2/4-px lines; the dragged report icon is drawn with the cursor.
- **Saves**: `crewlistindex` and `lastcontrolled` round-trip through the character info
  (CI §12); orders through AH §20.2.

---

## 16. UNVERIFIED (checks in the running game, 1920×1080, HUD scale 1)

- U1 Row layout of §4.3: screenshot the crew list with three crew members; compare the job
  disc (16, 5), name start (58), line (154), order icons (161…), command button overlap.
- U2 The crew list's scroll bar is visible on the left even with three rows; check whether
  it is drawn (empty track) and its x (11…36).
- U3 Z/X behaviour: knock a crew member unconscious (e.g. `setclientcharacter`-free
  approach: console `damage`/afflictions on a bot) and press Z: does control switch to the
  unconscious character? Kill the controlled character and press Z within 2 s and after 2 s.
- U4 Command minimap size and position for Humpback (`steer` with two nav terminals is not
  vanilla; use `operateweapons` on a sub with several turrets): frame (720, 263, 480, 127)?
- U5 In the command minimap, hover a linked hull group's frame: its hull user data (only
  visible by dropping a dragged report on it: which hull gets the report?).
- U6 Clickless selection: hold middle mouse, move toward a node, hold 0.75 s → activates;
  release a quick second press → closes.
- U7 Category node positions (804/1016, 384/596) and Movement order positions (§7.5 example).

## 17. Test plan

Unit tests (hand-written fixtures: a minimal `Orders.xml` with 2 categories and 5 orders
incl. options, a minimal style, a 3-job `Jobs.xml`):
- row size formula (§4.2) for the three resolutions; row element rectangles (§4.3) from the
  layout rules;
- crew list sort by index with −1 ties, renumbering, reset to max on death, rearrange →
  indices (§4.7);
- Z/X target index walk incl. wrap, removed rows, no C, C without row (§5.2);
- click refusal for dead/unconscious; switching side effects order (§5.3);
- order icon list: add/update/remove → previous icons, cap 3 (removes previous first),
  index placement by priority, width formula (§6.1–§6.2);
- available categories, order node lists per category (sorted), `assaultenemy`
  availability, missing-targets and cannot-hear disabling (§7.4–§7.5);
- circle placement: category offsets, first-angle rule with return bearing for odd/even m,
  shortcut fan, assignment rings for 1…12 characters (§7.3–§7.9);
- contextual order list for: an item with a `Reactor`, a pump (auto-controlled and not), a
  periscope linked to a turret, a broken electrical device, a breached hull with a wall
  section (§7.6);
- clickless selection timing and bearing choice incl. the 0°/360° quirk (§7.11);
- report frame geometry and visibility rules; highlight conditions (§8);
- set character order: crew-wide report → active order on hull + Order-type line; targeted
  → per-character list via AH §12.6 + spoken line type by radio availability; empty text
  not spoken (§9);
- active order add/refresh/unignore/fade/removal (§10).

Parity (`crates/abyssal-parity`, `#[ignore]`, needs the install): load vanilla `Orders.xml`
and check §13.1 colours/sprites/categories and the vanilla node lists of §7.5; screenshot
parity of the crew list, the root command wheel and the Movement level against captures of
the original (U1, U7).

---

## Decisions for the user

**Decided by the user (2026-12-20): (a)**: H spawns a human at the cursor and adds it to the crew without switching; switching is done with the crew list / Z / X.

1. **Debug key H** (Abyssal's own; the original's console `spawn human` adds the human to
   the crew but does not take control): (a) keep H as "spawn human at the cursor, add to the
   crew, **do not** switch" — switching is now done with the crew list / Z / X like in the
   original (recommended); (b) keep switching control to the new human as now.

---

## Cross-spec fixes made with this spec

- `camera.md` §9.1: keys do not skip unconscious characters (only clicks refuse dead or
  unconscious ones); pointed here.
- `character-hud.md` §17 and §12.3: the crew list, command interface, report buttons and
  top-left buttons now point to this spec; chat box and speech bubbles to `chat.md`.
- `character-info.md` §10.5: console `spawn` of a human adds it to the crew by default.
- `ai-human.md` §12.3: note that `chargebatteries` is unreachable from the vanilla UI;
  §12.6 step 1 hearing hook → `chat.md` §3.
- `audio.md` UI sound table: users of `PopupMenu` and the chat sounds filled in.
- `gui-layout.md` §10.3: the code default text alignment is `Left` (vertically centred),
  not `TopLeft`.
- `world-rendering.md` step 18: speech bubbles point to `chat.md` §10.3.

## Ledger notes (to apply)

`ledger/gamesession.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/CrewManager.cs`: `todo` →
  `studying`, source `reference`, notes "Crew list, switching, command interface, reports,
  order drag and drop, chat box creation. (spec: docs/specs/crew-and-orders.md; chat:
  docs/specs/chat.md)".
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/CrewManager.cs`: `todo` →
  `studying`, "Crew lists, AddCharacter, InitRound, active orders, quick assignment sort,
  conversation timer hook. (spec: docs/specs/crew-and-orders.md §2, §10; CI §10.3)".
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameSession.cs`: add to notes
  "Top-left buttons (spec: docs/specs/crew-and-orders.md §3)".

`ledger/characters.toml`:
- `Barotrauma/BarotraumaShared/SharedSource/Characters/AI/Order.cs`: add to notes "UI parts:
  colours, report button rule, chat text, option sprites (spec: docs/specs/crew-and-orders.md
  §6.3, §13.1)".

`ledger/map.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/Map/Submarine.cs`: add to notes "CreateMiniMap /
  ConstructLinkedHulls for the command minimap (spec: docs/specs/crew-and-orders.md §7.8)".

`ledger/other.toml` (or wherever `DebugConsole.cs` is): add "spawn adds humans to the crew
(spec: docs/specs/crew-and-orders.md §2.2)".

## 18. Implementation status (Abyssal)

Code: `crates/abyssal-content/src/orders.rs` (`Orders` content), `crates/abyssal-sim/src/sim/crew/`
(crew manager, orders, active orders, speech; tests in `crew/tests.rs` and
`crates/abyssal-sim/tests/crew.rs`), `crates/abyssal-ui/src/hud/crew/` (layout, crew list,
command interface, reports; tests in `hud/crew/tests.rs`), client glue
`crates/abyssal/src/view/crew.rs`.

Parity audit P1 (2026-12-22): every order of the wheel has its objective (`ai-objectives.md` §17), the auto-dismissal
(§9) covers every bot of the recipient's team and reaches its AI, the lines bots speak may offer a
choice of items and a second text key; small talk (`ai-human.md` §17.2).

Done:
- §2: `play --sub` runs crew init (`Simulation::init_test_crew`); the captain is controlled.
  Debug key H (free camera only) spawns a human of C's team that joins the crew without a
  switch (`Simulation::spawn_crew_human`).
- §2.3, §4.7, §4.8: crew membership, `CrewListIndex` (a sim component, not yet on the saved
  info), sort after init, renumbering after a drag, reset to the bottom on death, revival.
- §3: the three top-left buttons (crew list toggle, command toggle, tab menu without action),
  tooltips, selected states, the command button's disabled colour.
- §4: crew area, row size and row elements (layout tests at 1080p/720p/1440p), slide,
  wheel scrolling, C's row selected and scrolled into view, rows of other teams hidden,
  death animation, speaking icon (sheet frames hard-coded to the vanilla `sheetindices`),
  row tooltip, scroll bar track and thumb (U2).
- §5: row clicks (dead/unconscious refused), Z/X with the wrap walk, switching (input moved,
  health window closed; the camera follows the new C).
- §6: current and previous order icons with the §6.1 rules, right click dismisses, previous
  icon click re-issues, right click removes it. Icon dragging (priority change) is not done.
- §7: opening by key (`Command`), top-left button and row command button; categories,
  order nodes per category (sorted), option nodes, return node and history, assignment
  rings (≤ 10 characters), block icons (no targets, cannot hear), hotkey badges, digit
  hotkeys, clickless selection by bearing, connectors, node animation, closing rules.
  Shortcut nodes: all of §7.4.2 (reactor and steering from the reactor output, the
  powered nav terminal and the crew's selections; reports; job orders; dismissal). The
  start node with a character context shows its head (as the portrait, flipped) with the
  job icon over it.
- §8: report buttons (sorted, flipped symbols, tooltips, slide with the chat box, glows for
  fire, breach and intruders, pulse), click → report on C's hull. Drag and drop of reports
  is not done.
- §9: issuing: quick assignment, manual priority, hearing check, auto-dismiss, crew-wide
  reports and ignore/deconstruct marks, chat lines from `OrderDialog*` texts (composed by the
  client; the giver speaks them through the speech queue).
- §10: active orders (add, refresh, unignore, fade, removed targets); marks and orders out of a
  save (`sim/crew/saved.rs`), given when the order prefabs are known.
- §11: `PopupMenu` on `CrewOrders` and key opening, `Select` on button clicks.

Not done / deviations:
- AI side (§9.5): no bot acts on orders, replies, shows objective icons or is reset on
  switching; the hooks are marked `AI hook` in `sim/crew/mod.rs`.
- §7.6 contextual orders, §7.8 target minimap (an order with several matching items
  targets the first one), §7.9 step 5 expand node, §6.1 icon dragging, §8.3 report drag and
  drop, §4.9 rebuild details (the layout is recomputed on resize; rows keep their state).
- Target matching (§7.5 missing targets) checks tags/identifier and the component type on
  C's submarine only (no require-items, interactability or connected subs).
- `crewmenuopen` and `chatopen` live in `config.toml` `[gameplay]` (`crew_menu_open`,
  `chat_open`, default true, imported from `config_player.xml`) and are written when the
  view closes, only when changed.
- §8.2 "can report" checks the sub's team (SubAccess) and hides the buttons while the HUD
  is locked (`turret-hud.md` §2); wrecks are not flagged yet.
- Auto-hide follows `turret-hud.md` §2.2 (`abyssal-ui` `hud/crew/hiding.rs`): the crew
  list hides on any primary selection; the chat only at the first focus target of a
  controller use; both return as described there.
- Abyssal debug keys C, B, R and X now work only with the free camera (they are crew and
  chat bindings while a character is controlled).

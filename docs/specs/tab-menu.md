# In-game info tab menu (behaviour spec)

The full-screen info panel that opens over the game with the `InfoTab` key (Tab) or the
top-left `TabMenuButton` (`crew-and-orders.md` §3): a column of tab buttons and one content
area per tab — **Crew** (crew list and the selected character's info panel), **Mission**
(location, missions and the event log), **Reputation** (factions), **Submarine** (preview and
specs, or upgrades in a campaign) and **Character** (the controlled character's skills,
talent tree, experience). This spec covers opening and closing, the tab set per game mode,
every code-built layout with rectangles at 1920×1080, styles, colours, sounds, texts and the
data each tab reads. The talent tree and everything campaign-specific are described as far as
needed to build the layout later; their rules belong to later specs (§12).

Abbreviations: GL = `gui-layout.md`, US = `ui-style.md`, CI = `character-info.md`,
CO = `crew-and-orders.md`, CHUD = `character-hud.md`, CS = `campaign-setup.md`,
GLP = `game-loop.md`, KB = `key-bindings.md`, CR = `character-rendering.md`,
MI = `machine-interfaces.md`, UPG = `upgrades.md`, INT = `interaction.md`,
CAM = `camera.md`, IH = `inventory-hud.md`. "Derived" = computed from the rules of
those specs, not observed. g = GUI scale (US §3); all rectangles are at 1920×1080, HUD
scale 1, text scale 1, English, unless stated.

## Short answers

- **What `play --sub` shows** (the editor test mode): three tab buttons — **Crew**,
  **Submarine**, **Character**. The menu always opens on Crew. Crew: a list of the three
  crew members (job icon, name in job colour; the controlled one on a gold row). A click on
  a row opens the character panel to the right of the frame: head portrait, name (upper
  case, job colour), job name, personality trait, a "Manage talents" button (enabled),
  then "Skills:" with every skill and its level, highest first. Submarine: the sub's
  preview image (click: full-screen preview, boundary), name, class and tier, and a specs
  list (dimensions, cargo, crew size, experience, description). Character: the controlled
  character's portrait, name, job, trait and skill list, its job's talent tree (all locked,
  0 talent points), and the footer "0 / 450" experience bar with disabled Reset/Apply.
  No Mission tab, no Reputation tab, no bank balance (§2.3).
- **Health** is not shown anywhere in the tab menu of the original (no health bar on rows
  or in the panel). See "Decisions for the user" D1.
- **Faction relations** exist only in a campaign: the Reputation tab lists each faction
  with icon, background portrait, a 5-colour bar with an arrow, the value with its name
  (Hostile < 0.2 ≤ Unfriendly < 0.4 ≤ Neutral < 0.6 ≤ Friendly < 0.8 ≤ Revered of the
  normalised value) and the change this round (§7). There is no separate "location
  reputation" in this version: a location's reputation is its faction's (§7.6); the
  Mission tab shows the current location's faction (§6.2). D2.
- **Traitor / event log**: there is no separate traitor or event-log tab. Events are
  listed at the end of the Mission tab (§6.4); the style `InfoFrameTabButton.Traitor`
  exists in the install but no code uses it.
- **Keys**: Tab toggles; Escape closes; both are ignored while a text box has focus. While
  the menu is open the controlled character gets no gameplay input (it is an
  input-blocking menu), but the crew-switch keys (Z/X) still work (§2.2, §2.6).
- **Sounds**: only UI clicks: `Select` for the top-left button, the tab buttons, a crew row,
  and buttons inside the tabs. Opening or closing by key is silent (§10).

---

## Sources

Reference source (paths relative to the reference repo root; `C/` =
`Barotrauma/BarotraumaClient/ClientSource/`, `S/` = `Barotrauma/BarotraumaShared/SharedSource/`):

- `C/GUI/TabMenu.cs` — the whole menu, crew lists, wallet frames, mission tab, submarine
  tab, skill list, multiplayer log.
- `C/GUI/TalentMenu.cs` — the Character tab (stat panel, talent tree, footer, reset popup).
- `C/GameSession/GameSession.cs` — open/close toggle, key handling, top-left buttons,
  notification icons, refresh on player change.
- `S/GameSession/GameSession.cs` — round start (event-log icon off), round end (closes the
  menu, clears stored log lines).
- `C/GameMain.cs` — global Escape chain.
- `C/GUI/GUI.cs` — input-blocking menus.
- `C/Characters/CharacterInfo.cs` — character info panel, job icon, head icon.
- `S/Characters/CharacterInfo.cs` — talent points, experience levels, personality trait.
- `C/GameSession/CrewManager.cs` — crew list source, refresh after a character switch.
- `C/GameSession/RoundSummary.cs` — reputation panel, reputation element and bar, mission
  entry, separators, mission state icon.
- `S/GameSession/Data/Reputation.cs`, `S/GameSession/Data/Factions.cs` — reputation values,
  names, colours, faction prefab attributes.
- `C/Events/Missions/Mission.cs`, `S/Events/Missions/Mission.cs`,
  `S/Events/Missions/MissionPrefab.cs` — reward, reputation and difficulty texts,
  visibility, difficulty range.
- `C/Events/EventLog.cs` — event-log entries in the Mission tab.
- `S/GameSession/GameModes/CampaignMode.cs` — world-step length and counter.
- `C/Map/SubmarineInfo.cs` — specs window.
- `C/GameSession/HintManager.cs` — tab-menu hint hooks.
- `S/Text/LocalizedString/AddedPunctuationLString.cs` — "label: value" joining.
- `S/Characters/Talents/TalentPrefab.cs`, `S/Characters/Talents/TalentTree.cs`,
  `S/ContentManagement/ContentFile/TalentsFile.cs`, `.../TalentTreesFile.cs` — talent
  and talent-tree data format, stage states (§8.3, §8.3.1).
- `S/Text/TextManager.cs` — talent description construction (§8.3.1).
- `S/Utils/ToolBox.cs` — the "%" colour extension of talent tool tips (§8.3).
- `S/Text/RichString.cs` — plain vs rich tool tips (§8.3).
- `S/Characters/NPCPersonalityTrait.cs` — trait display name (§8.3.1).
- `Libraries/BarotraumaLibs/BarotraumaCore/Utils/Identifier.cs` — identifier sort order
  (talent slot order).

Install data (read only, at runtime): `Content/UI/style.xml` (styles listed in §11),
`Content/Map/factions.xml` (`Factions` content), `Content/Texts/<Language>/*.xml`
(keys in §11.3), `Content/Talents/**` (talent trees, boundary), the sub file's preview image.

---

## 1. Terms

- **Session**: the running game session (CO §1). **C**: the controlled character.
- **Game mode kinds** used here: *test* (sub editor test mode — Abyssal's `play --sub`),
  *mission* (single-player or multiplayer mission round), *campaign* (single-player or
  multiplayer), *PvP* (multiplayer combat), *tutorial*.
- **Level loaded**: a level exists for the round. The test mode has none.
- **Main sub**: the player submarine of the round.
- **Selected tab**: one process-wide value (Crew, Mission, Reputation, Submarine, Talents),
  initially Crew, kept across openings, rounds and sessions. The Talents value is labelled
  "Character" in the UI (§8).
- **Info frame**: the whole menu (one root component). **Holder**: the content area of the
  current tab (§3.4).

---

## 2. Opening, closing, input

### 2.1 Toggle

The session owns at most one tab menu. **Toggle**:

1. (Multiplayer only) the lobby's appearance-customisation menu is disposed and the lobby's
   job-selection frame hidden.
2. If no menu exists, the mode is not tutorial and no NPC conversation dialog is open →
   create the menu (§3) and tell the hint system that the tab menu was shown (the
   `tabmenu` reminder hint is marked as ignored; hints are boundary). Otherwise (menu open,
   or refused) → close: deregister the menu's money listeners (campaign) and drop the menu;
   the lobby's job info frame is cleared (multiplayer).

Refused opening is silent. Closing keeps the selected tab (§1).

### 2.2 Keys (session update, client)

Runs in the session's client update (GLP §2.1 step 5), so **not while the game is paused**
(pause menu, settings, console in single player; GLP §1.4). Skipped entirely when the HUD
is disabled (`GUI.DisableHUD`).

- Menu closed: `InfoTab` hit (KB row 11, default Tab) and no text box has keyboard focus →
  toggle (open).
- Menu open: first the menu's own update (§2.5); then `InfoTab` **or** Escape hit and no
  text box has keyboard focus → toggle (close).

### 2.3 Escape in the global chain

Escape is also handled earlier in the same tick by the global key handling (GLP §1.3 step
5.1, a chain where the first matching case consumes the key): focused text box (unfocus
it) → social overlay open → confirmation prompt open → round summary with a continue
button → tutorial/objective content running → **tab menu open: toggle (close)** → bug
reporter → plugin hooks → … → pause menu. So with the menu open Escape closes it and does
not open the pause menu. Because the global chain runs first, the session's own Escape
check (§2.2) then finds no menu and does nothing.

Quirk (reproduce): when a text box (e.g. the chat input) has focus, the global chain
unfocuses it; the session update in the same tick then sees no focused text box and closes
the tab menu too — one Escape both leaves the chat and closes the menu.

### 2.4 Top-left button and notification dots

The `TabMenuButton` (CO §3; (167, 16, 67, 40) at 1920×1080) toggles the menu on click
(`Select` sound, GL §12). Tool tip: `hudbutton.tabmenu` with `[key]` = the `InfoTab`
binding's text (KB). It is drawn *selected* while the menu is open.

Two **notification dots** are children of that button (created with the button group):

- a dot is a style-less image of style `TalentPointNotification` (vanilla colour
  (216, 151, 25)), relative size 0.45 with scale basis `BothWidth` (a square
  trunc(0.45 × button width)), anchored `TopRight`, absolute offset −(size/2) on both axes
  (integer division), so its centre sits on the button's top-right corner; not focusable,
  hidden by default. On the 67 × 40 button: 30 × 30 at (219, 1) (derived).
- **Talent dot**: each session update visible iff C has info, C's available talent points
  > 0 (CI §14) and C has not unlocked all talents (boundary, phase 5). With 0 experience it
  stays hidden.
- **Event-log dot**: shown (with a pulse, §3.6) when the event log gets an unread entry
  (boundary); hidden at round start and when the Mission tab is built (§6.4).

### 2.5 While open

- **Update** (each session update, before the key check of §2.2): wallet transfer
  animation (multiplayer campaign, §9.2); the Character tab button's talent dot (§3.5);
  the talent menu's update (§8.5); then, only on the Crew tab, the crew-list refresh
  (§4.6).
- **Input blocking**: the open menu counts as an input-blocking menu (like the pause menu
  and the console): C's local control samples no gameplay input (INT §2.2), camera inputs
  stop (CAM §4), conversations do not start. The inventory hover and dragging are disabled
  (IH §8.2) and a steering console ignores mouse steering (MI). The crew manager still
  handles `SelectNextCharacter` / `SelectPreviousCharacter` (CO §5.2), so C can change
  while the menu is open (§4.6, §8.6).
- **GUI order** (CHUD §4.2): the menu is added after the game mode's UI (crew area, chat,
  command frame) and before the objective list, the top-left buttons and C's HUD frames.
  Its full-screen blocker (§3.1) therefore covers and blocks the crew list and chat, while
  the top-left buttons (so the tab button can close it), the objective list and the parts
  of C's HUD added later stay above it and keep the mouse (derived; UNVERIFIED U1).
- Clicking the blocker does nothing (it does not close the menu).
- The menu is not drawn and not updated while the HUD is disabled.

### 2.6 Automatic closing and rebuilds

- **Round end** (client): if the menu is open it is closed before the round summary; stored
  multiplayer log lines are cleared.
- **Character switch** (CO §5.3): if the menu is open on the Talents tab, that tab is
  rebuilt (now showing the new C). Other tabs are not touched (quirk §4.7).
- **Experience change** of C: the Character tab's talent info is refreshed (§8.4).
- **Player-character refresh** (multiplayer permadeath takeover): as for a switch.

---

## 3. Frame and tab buttons

The menu is built at creation; **selecting a tab rebuilds the whole info frame** (§3.3), so
nothing of a tab survives a tab change.

### 3.1 Construction (all modes)

| # | Component | Parent | Size / placement | Style | Rect at 1920×1080 (derived) |
|---|---|---|---|---|---|
| 1 | Info frame | canvas | 1 × 1, `Center` | none | (0, 0, 1920, 1080) |
| 2 | Blocker | 1 | the canvas' relative size, `Center` | `GUIBackgroundBlocker` | (0, 0, 1920, 1080) |
| 3 | Content frame | 1 | 0.45 × 0.667, anchor and pivot `TopCenter`, relative offset (0, 0.12) | default frame (`GUIFrame`) | (528, 129, 864, 720) |
| 4 | Main row | 3 | 0.958 × 0.943, `TopCenter`, absolute offset (0, trunc(25 g)); horizontal layout group, relative spacing 0.01 | — | (547, 154, 827, 678) |
| 5 | Button column | 4 | 0.07 × 1; vertical layout group, absolute spacing trunc(5 g) | — | (547, 154, 57, 678) |
| 6 | Inner column | 4 | 0.92 × 1; vertical layout group, relative spacing 0.01, stretch | — | (612, 154, 760, 678) |
| 7 | Holder | 6 | absolute size (inner width, H_h), see below | none | see §3.4 |
| 8 | Balance frame | 6 | campaign only (§3.7) | `InnerFrame` | see §3.4 |

H_h = min(trunc(0.97 × inner height), trunc(inner height − m × (trunc(15 g) + 0.01 ×
inner height))) with m = 2 in a campaign, else 1 (the inner height is the column's height
at creation, 678). Non-campaign: min(657, 656) = 656; campaign: min(657, 634) = 634.

The blocker is full-screen black at alpha 204 with the inner-shadow nine-slice of its style
(GL §9.4). The content frame's default frame style is the standard window frame.

### 3.2 Tab buttons

Created in this order, each only when its condition holds (evaluated at each rebuild):

| Tab | Condition | Style | Tool tip |
|---|---|---|---|
| Crew | always | `InfoFrameTabButton.Crew` | `crew` |
| Mission | mode is **not** test | `InfoFrameTabButton.Mission` | `mission` |
| Reputation | mode is a campaign | `InfoFrameTabButton.Reputation` | `reputation` |
| Submarine | a main sub exists | `InfoFrameTabButton.Submarine` | `submarine` |
| Talents ("Character") | always | `InfoFrameTabButton.Talents` | `tabmenu.character` |

Each button: relative size 1 × 1 with scale basis `BothWidth` (a square of the column
width), in the button column, so the buttons stack from the top with 5 px gaps. Click →
select that tab (§3.3); `Select` sound. Selected state = it is the selected tab. Styles
(vanilla): sprite 65 × 65 from `InventoryUIAtlas.png`, keeping its aspect ratio; colours
none (169, 212, 187), hover (220, 220, 220), selected white, pressed (100, 100, 100),
disabled (125, 125, 125, 125) (read from the style at runtime). The Talents button uses
the same sprite as the unused `InfoFrameTabButton.MyCharacter`.

Rectangles (derived): first button (547, 154, 57, 57), then y = 216, 278, 340, 402.
Test mode: Crew (547, 154), Submarine (547, 216), Character (547, 278).

Talents button enabled state: each time it is added to the GUI update list, enabled iff C
has info (multiplayer: or the client has character info). If it turns disabled while the
Talents tab is selected, the Crew tab is selected (rebuild).

Mission button (when present) gets an event-log dot (§2.4 shape, on a 57 px button: 25 × 25,
offset −12): visible iff the event log has unread entries at build time, then pulsing.
Talents button gets a talent dot, updated every menu update (§2.4 rule).

### 3.3 Selecting a tab

1. Store the selected tab.
2. Rebuild the info frame (§3.1–§3.2, a new root; the old one is dropped).
3. Mark the selected tab's button selected.
4. Build the tab's content into the holder: Crew §4, Mission §6, Reputation §7 (only if a
   round summary exists and the mode is a campaign; otherwise the holder stays empty),
   Submarine §5 (empty if there is no main sub), Talents §8 (for C's info; multiplayer:
   the client's info).

**At creation** (§2.1): if no level is loaded the selected tab is reset to Crew first
(this is what makes the test mode always open on Crew); then the frame is built and the
selected tab selected (the frame is built twice; harmless).

Quirk (reproduce): a remembered tab whose button is absent in the new mode (Reputation in
a non-campaign mode with a level, or Submarine without a main sub) is still "selected":
no button is highlighted and the holder stays empty until the player picks a tab.

### 3.4 Holder after layout

The inner column stretches (GL §3), so the holder's final height differs from H_h:

- **Non-campaign**: the holder is the only child; stretch factor 678/656 → the holder
  becomes **(612, 154, 760, 678)** before it is first drawn.
- **Campaign**: holder 634 and balance frame 44 (= 678 − 634) plus a 0.01 × 678 gap; total
  684.78 > 678 → factor 0.990 → holder **(612, 154, 760, 628)**, balance frame
  **(612, 789, 760, 44)** (derived; the last pixel row may overhang by 1).

**Which holder size tab content sees.** Selecting a tab (§3.3) always rebuilds the info
frame and builds the tab content in the same step, before any update, so every tab built
by a tab selection (and at creation) reads the **pre-layout** holder: 656 × 760, or 634 ×
760 in a campaign. A size the code computes from it in pixels (for example "holder − 15")
becomes a relative size of the holder at creation (GL §2.2: an absolute size is not
fixed), and the first update stretches the holder and every descendant with it. So
pixel sizes are derived from the pre-layout height and then scaled by final / pre-layout
(678/656, or 628/634), with truncation at each step. Relative sizes simply use the final
holder. Both the Crew header (§4.2) and the Character tab frame (§8.1) follow this rule.

The one exception is **Manage talents** (§4.4 step 5): it builds the talent menu into the
holder of an existing frame, which was laid out already, so the talent menu then sees
the final holder (678, or 628). The two paths give rectangles that differ by one pixel
(§8.1). The rectangles in this spec are the ones on screen after the first layout.

### 3.5 Talent dot on the Talents button

As §2.4 (talent dot) on the 57 px Talents button, updated every menu update.

### 3.6 Pulse

"Pulse" (GL §2.7) scales the dot from 1 to 2 and back over 1 s, once.

### 3.7 Balance frame (campaign)

Style `InnerFrame`, the holder width × the remaining height (§3.4).

- Left: a horizontal layout group 0.66 × 1, child anchor `CenterLeft` (the salary row).
  Single-player campaign: empty. Multiplayer campaign: "default salary" text
  (`defaultsalary`, 0.25), slider (0.4, style `GUISlider`, range 0–1, step 0.01), percentage
  (`percentageformat`, 0.15) and "Reset salaries" button (0.2, `GUIButtonSmall`, confirmation
  `ResetSalaries.Warning`); boundary (§9.2).
- Right: text 0.33 × 1 anchored `TopRight`, right-aligned, `bankbalanceformat` with
  `[money]` = the bank balance with invariant thousands separators ("Bank: 12,345 mk");
  tool tip `bankdescription` in multiplayer only. Updated when the bank balance changes.
- Below the content frame (multiplayer campaign): a style-less frame 0.45 × 0.1 of the
  screen at (content x, content bottom + trunc(8 g)) holding the lobby's "changes pending"
  notice (boundary).

---

## 4. Crew tab

### 4.1 Data

- **Characters**: the crew manager's crew characters in their **list order** (the order in
  which they were added, CO §2.3) — not the crew list's saved index order (CO §4.7). Dead
  characters are not in the list (CO §4.8); a revived one comes back at the end. With no
  crew manager (only the debug test screen), a dummy character.
- **Teams**: one team (Team 1) except PvP, where each distinct team of the crew gets its
  own list (own team first, multiplayer). With teams the lists get a coloured team name
  header (`CoalitionIcon` / `SeparatistIcon`, PvP only: `net-pvp.md` §6).
- Per character: info name, job (CI §3), job UI colour, job icon (CI §3.2), head (CR),
  personality trait (CI §5.5), skills (CI §4), effective skill level (CI §4.5), dead flag.

### 4.2 Layout (single player, one team)

Inside the holder (H = holder, final (612, 154, 760, 678) outside a campaign):

| Component | Size / placement | Rect (derived, non-campaign) |
|---|---|---|
| List group | vertical layout group filling H | (612, 154, 760, 678) |
| Header row | horizontal layout group, stretch, absolute spacing 2, x offset 2; relative width 1 − (bar thickness / list width), relative height (HotkeyFont size / H height at build) × 1.5 | (614, 154, 735, 18) |
| Crew list | list box, relative height 1 − header relative height; padding (2, 5, 0, 0); scroll bar always visible (auto-hide off); plays `Select` on selection | (612, 172, 760, 659) |

The header and list are placed by the group (the header's own top-left anchor, bottom-left
pivot and −1 offset, and the holder offset the code sets afterwards, are overwritten by the
layout groups; derived, U2). Bar thickness = 25 at g = 1 (GL §10.7). The list's content
area: (614, 177, 733, 654); its scroll bar (1347, 177, 25, 654).

**Header row** (single player): two buttons of style `GUIButtonSmallFreeScale`, not
focusable (no hover, no click, no sound), text `HotkeyFont`, upper case:

- "JOB" (`tabmenu.job`): relative width 0.138 × s;
- "NAME" (`name`): relative width (1 − 0.138 × s) × s;

with s = (header width − 2) / header width. At 1920×1080: job (614, 154, 101, 18), name
(717, 154, 632, 18). The two pixel widths (101, 632) are stored as the **job column** and
**name column** widths for the rows. The button style's text colour (171, 192, 161) and
padding (10, 0, 10, 0) come from the style.

### 4.3 Rows (single player)

One row per character of the team, in list order:

- Row frame: absolute size (list content width, trunc(33 g)), style `ListBoxElement`;
  colour = `gold × 0.7` (all four channels × 0.7 of (255, 215, 0, 255) → (178, 150, 0,
  178)) when the character is C, else transparent. Hover/selected sprites and colours from
  the style (the selected and hover colours are opaque white, so the gold disappears while
  hovered or selected; derived, U3). User data = the character.
- Inside, a horizontal layout group 1 × 0.9 centred, absolute spacing 2, stretch:
  1. **Job icon**: absolute size (job column, group height); not focusable; draws the job
     icon centred in its rectangle, scaled by min(w / sprite w, h / sprite h), tinted with
     the job's UI colour (no disguise evaluation).
  2. **Name**: absolute size (name column, group height), centred text, `Font`, colour =
     job UI colour; the name is shortened to the name column width with the ellipsis rule
     (MI `LimitString`).

Rows at 1920×1080 (derived): (614, 177 + 33 i, 733, 33); inner group (614, 179 + 33 i,
733, 29); icon (614, …, 101, 29), name (717, …, 630, 29) after the stretch (factor
733/735).

### 4.4 Selecting a row → character panel

Click a row (GL §10.7: `Select` sound) → the list's selection handler:

1. Remove an existing panel (user data "SelectedCharacter") from the holder.
2. (Multiplayer: a reserve-bench info selects nothing.)
3. Create the **panel**: a frame of the default `GUIFrame` style in the holder, relative
   size 0.543 × 0.69, anchor `TopRight`, pivot `TopLeft`, relative offset (−0.061, 0) —
   i.e. its left edge is 0.061 × holder width **right of** the holder's right edge. It
   sits outside the content frame, to its right. Non-campaign: **(1418, 154, 412, 467)**;
   campaign: (1418, 154, 412, 433) (derived).
4. Fill it with the **character info panel** (§4.5) for the row's character (multiplayer:
   with the permission icon; client: also notifies the server of the selection; campaign:
   the wallet frame §9.2).
5. If the panel's "Manage talents" button is enabled: its click replaces the holder's
   content with the talent menu (§8) **for that character** (the crew list disappears; the
   Crew tab button stays selected). The holder was laid out already, so the talent menu
   is built from the final holder size (§3.4; §8.1 gives the rectangles of this path).

Selecting a row does **not** switch control (unlike the HUD crew list, CO §5.1). Whether
clicking the already selected row runs the handler again (rebuilding the panel) follows GL
§10.7.1. Keyboard arrows move the list selection (GL §10.7) and rebuild the panel.

### 4.5 Character info panel (shared with the lobby)

Built inside a parent frame P (the panel of §4.4). Layout (P = (1418, 154, 412, 467)):

| Component | Size / placement | Rect (derived) |
|---|---|---|
| Padded group | vertical layout group 0.874 × 0.58 of P, `TopCenter`, relative offset (0, 0.05), relative spacing 0.05 | (1444, 177, 360, 270) |
| Header area | 1 × 0.4, horizontal layout group | (1444, 177, 360, 108) |
| Portrait | 0.425 × 1 of the header | (1444, 177, 153, 108) |
| Header texts | 0.575 × 1; vertical layout group, relative spacing 0.02, stretch | (1597, 177, 207, 108) |
| Skills area | 1 × 0.63 of the padded group; vertical layout group, stretch (placed by the padded group after the header: its bottom anchor is overwritten) | (1444, 299, 360, 170) |

Font F = `SmallFont` if the padded group is narrower than 280 px, else `Font` (Font at
1920×1080).

**Portrait**: draws the character's head (head sprite of its sheet index, skin colour,
hair/beard/attachments with their colours, the head tint-mask effect; CR head icon) at
scale k = min(area w / head w, area h / head h), with the head's **origin** placed at
area top-left + (head size / 2) × k. Not flipped. The head is thus top-left aligned for a
centred origin (derived). Nothing is drawn without a head sprite.

**Header texts** (each relative height 0.25, no padding, in this order):

1. Name: the info name shortened to the column width (`LimitString` with `Font`), `Font`,
   **upper case**, colour = job UI colour (default text colour without a job).
   Multiplayer: a permission icon left of it (boundary).
2. Job name (if a job): font F, job UI colour.
3. Personality trait (if any): `PersonalityTrait` and the trait's display name joined
   with the colon rule (MI "label: value" joining; French uses a non-breaking space
   before the colon) → "Trait: Calm"; font F, default colour.
4. **Manage talents** button (`ClientPermission.ManageBotTalents`), style `GUIButtonSmall`,
   text auto-scaled horizontally; disabled unless talents may be managed: **always in
   single player**; in multiplayer for the own character, or for a bot of the own team with
   the `ManageBotTalents` permission, never while spectating. User data marks it for §4.4
   step 5.

With all four present, the stretch (factor 108 / 114.48) gives rows of 25 px at y offsets
0, 27, 54, 81 (derived). With fewer rows they grow to fill 108 px.

**Skills area** (if the character has a job and is not dead):

- First line: `skills` joined with an empty value by the colon rule ("Skills: "), font F,
  no padding.
- One text block per skill of the job **except outpost skills** (CI §4.3), sorted by
  level, **highest first**, with the .NET list sort (CI §4.1 rules; stable for vanilla's 5
  skills). Each: the skill name (`SkillName.<id>`), font F, no padding, tool tip = the
  skill description (`SkillDescription.<id>`, empty if missing); colour = white × (0.5 +
  level / 200) on all four channels (truncated per channel; level 50 → (191, 191, 191,
  191)). Inside it, a right-aligned child text block (same size, same colour and font, not
  focusable) with the value:
  - "L" = trunc(level) when round(effective level) = round(level);
  - else "L (+d)" / "L (−d)" with d = round(effective − level) (sign shown only for
    positive values; negative numbers carry their minus).
  The effective level is the character's skill level including modifiers (CI §4.5).
- All blocks start with their text height; the stretch then spreads them over the 170 px
  area (derived: about 24 px per line for 6 lines). The area overhangs the padded group's
  bottom (270) by 22 px; it is not clipped.

**Dead character** (only reachable in multiplayer; single-player dead characters leave the
list first): instead of skills, one red (`gui.Red`) text block: `deceased`, a line break,
then the cause of death: the killing affliction's cause-of-death description, else
`CauseOfDeath.<type>`.

### 4.6 Refresh while open (Crew tab only)

Each menu update in single player: if any listed character's alive state differs from when
its row was built (died or revived), all rows are removed and rebuilt from the current crew
list (§4.3, refresh = re-read the crew). The header and the
character panel are not rebuilt (the panel stays, possibly for a character no longer
listed; the list selection is lost). Multiplayer: also refresh on a client's character
change; plus ping and permission icons (§9.1).

### 4.7 Quirks (reproduce)

- The gold row is decided at build time; after a character switch with Z/X while the menu
  is open the old C keeps the gold row until a refresh or a reopen.
- The panel for a selected character is not refreshed live (skill changes appear after
  re-selecting the row).
- The death refresh compares with the alive state at build time, so a character that died
  and was revived between two updates causes no refresh.

---

## 5. Submarine tab

Shown when a main sub exists (also in test mode). Content for the main sub's info.

### 5.1 Common part

| Component | Size / placement | Rect (derived, non-campaign holder) |
|---|---|---|
| Background | 1 × 1 of the holder, `TopCenter`, style `GUIFrameListBox` | (612, 154, 760, 678) |
| Padded frame | 0.97 × 0.97, centred, no style | (624, 165, 737, 657) |
| Preview button | 1 × 0.43 of the padded frame (top-left), no style; tool tip `previewsubmarine`; click → open the full-screen submarine preview for the sub (boundary, CS §4.6) | (624, 165, 737, 282) |
| Text group | vertical layout group filling the padded frame (overlaps the preview's top) | (624, 165, 737, 657) |

**Preview image** (as CS §4.6 "Image button", differences: always focusable; the fallback
text when no image is found is always `SubPreviewImageNotFound`): image source = the sub
info's preview image, else the preview image of the first saved sub with the same name
(case-insensitive); a black frame (black in every state, not focusable), the image 0.98 ×
0.98 centred and fitted, an `InnerGlow` frame tinted black over it; plus an `ExpandButton`
icon 0.12 × 0.12 of the button height (square, basis `BothHeight`), bottom-right, offset
trunc(0.03 × button height) on both axes, white in every state. Expand icon: (1320, 406,
33, 33) (derived). The click returns "not handled".

**Text group** (top of the padded frame, over the image):

1. Name: the sub's display name, `LargeFont`, `CenterLeft`, absolute size (group width,
   measured name height + trunc(11 g) / 2), min height = its text height, not focusable.
2. Class line: `submarine.classandtier` with `[class]` = `submarineclass.<Class>` and
   `[tier]` = `submarinetier.<Tier>`, or `shuttle` for a sub tagged `Shuttle`;
   `SubHeadingFont`, `CenterLeft`, absolute size (group width, measured height), min
   height = text height, not focusable. (No tool tip here, unlike CS.)

### 5.1a Full-screen submarine preview

Opened by the preview button here (and by the one of the campaign setup, CS §4.6). Source:
`C/Map/SubmarinePreview.cs`, `C/Camera.cs`. One at a time; it belongs to the canvas, above
everything that opened it.

**Layout** (G = GUI scale; the picture lies behind the bar and the specs):

| Element | Layout |
|---|---|
| Blocker | whole screen, style `GUIBackgroundBlocker`; under it an unstyled button over the whole screen: a click outside the frame closes |
| Frame | 0.9 × 0.9, centred, default frame style |
| Picture area P | frame size − 100 G in both directions, centred, black outline 2 px; the picture is 1 px smaller on every side |
| Top bar | P's top: 1 × 0.07, black × 0.65; in it, centred, a row 0.97 × 5/7: title (0.95, `LargeFont`, the sub's display name) and a button "Close" (`Close`, 0.05) |
| Specs | list 0.4 wide at offset (0.015, 0.07) of P, black × 0.65, no scroll bar, spacing 5 G, the specs of §5.2 with the description, as high as its content; visible **only while the mouse is on the title** |

Escape, Close and the click outside close it.

**Picture**: filled with (0.051, 0.149, 0.271). While the sub is being read: the text
`generatingsubmarinepreview` (else `loading`), white, `Font`, in the middle. Then every structure
and item of the file by depth, back to front, with its own scale, flips, rotation, colour and
texture offsets, full bright, without lights and water. Left out: what is hidden in game, items
inside containers; wires show their sections. Turrets show rail and barrel, doors their closed
leaf, ladders their background. Decorations with conditions show only when all of them are about
the item's saved condition and hold.

Over it, in the picture's space: every hull **with a room name** as an outline, blue, 2 px; hulls
that are linked (directly or through others) belong together: with the mouse in one of them all
have a red outline of 4 px and the room's name (white, `Font`, on black, 30 px larger than the
text) stands 10 px right of the mouse. Every door is covered with `Green` × 0.5.

**Camera**: at the start centred on the bounds of all sprites (wires not counted) with zoom
0.7 ÷ m, m = the larger of bounds ÷ screen size; least zoom min(0.1, 0.4 ÷ m), greatest 2. The
wheel changes the wanted zoom by wheel ÷ 1000 (120 per notch) × zoom while the mouse is on the
picture and nothing is over it; the zoom follows by dt × 10 and keeps the point under the mouse.
Holding the left or middle button there drags the picture; the movement keys move it by
20 ÷ zoom × 60 px/s (Shift × 2, Ctrl × 0.5), approached by dt × 10.

Abyssal: the picture comes from the round's own scene builder, so what the round draws and what
the preview draws agree.

### 5.2 Non-campaign (test mode, mission mode)

A specs list: list box 1 × 0.57 of the padded frame, anchor and pivot `BottomLeft`, default
list style, selection mode none → **(624, 448, 737, 374)** (derived). Filled with the specs
window of CS §4.6 with these options: font = `Font`; **no name line, no class line**;
description included; no crush depth; item spacing 0 (CS's caller sets 5, this one does
not). So the rows are: price (if > 0), dimensions, cargo capacity, recommended crew size,
recommended crew experience, required content packages, game version (non-vanilla), a
spacer, the description header and text; then the common text-scale normalisation (CS
§4.6 step 6).

### 5.3 Campaign

Instead of the specs list:

- A header row 1 × 0.09 at relative offset (0, 0.43) of the padded frame, horizontal,
  stretch: a `SubmarineIcon` image (square by height) and `uicategory.upgrades` in
  `LargeFont`.
- An upgrades row 1 × 0.48, anchored and pivoted `BottomLeft`, horizontal: the upgrade
  store's category list (0.4 × 1; only the categories applicable to this sub and enabled;
  hides children outside its frame) and an upgrade list box (0.6 × 1). Selecting a
  category fills the right list with one upgrade frame per upgrade prefab of the category
  (1 × 0.3 each, **without** buy buttons), showing the current levels. Built by the upgrade
  store UI (boundary, UPG).

---

## 6. Mission tab (not in test mode)

Built only when a level is loaded; without one the original reports an error and builds
nothing (unreachable through the buttons, since the Mission button is absent only in test
mode; a mission or campaign round always has a level).

### 6.1 Frame

- Background: 1 × 1 of the holder, `TopCenter`, style `GUIFrameListBox`.
- Padding p = trunc(0.0245 × background height). Content: vertical layout group, absolute
  size (background w − 2p, background h − 2p), **child of the holder**, centred, absolute
  spacing trunc(10 g). Campaign holder (612, 154, 760, 628) → p = 15, content (627, 169,
  730, 598) (derived).
- Location L = the session's start location; for a level of type location connection,
  the end location if there is no start location.

### 6.2 Location block

A vertical layout group 1 × 0.3 of the content (absolute spacing trunc(10 g)):

- **Portrait** (if the location type has a portrait for L's portrait id with a non-empty
  source rectangle): an image 0.45 × 1, anchor `CenterRight`, ignored by the layout,
  "scale to fit largest extent". After layout its width becomes min(trunc(height × a),
  current width) with a = source width **integer-divided** by source height (quirk: the
  aspect ratio is truncated to a whole number, e.g. 1.9 → 1).
- Texts (each relative height 0 = from text, measured in the text's own font: the name is higher than the lines below it):
  1. L's display name, `LargeFont`;
  2. L's displayed location type name, `SubHeadingFont`;
  3. if L has a faction: label `Faction` (`SubHeadingFont`, `CenterLeft`, width 0.5) with a
     right-aligned child text (filling the label) = the faction's name;
  4. label `Biome` (fallback text key `location`) with the level's biome display name;
  5. label `LevelDifficulty` with `percentageformat` of trunc(level difficulty).

Then a `HorizontalLine` (1 × 0.01; style height 2), the **world-step counter** (§6.3), and
another `HorizontalLine`.

### 6.3 World-step counter

A horizontal layout group (full width, height from its children's min heights), stretch:

- label `timeonmission.label` (0.3, `SubHeadingFont`, `CenterLeft`, tool tip
  `timeonmission.tooltip`, min size = its text size);
- elapsed (0.3, centred, live text): n = floor(round duration / 600 s), capped at 5
  world steps per round; `timeonmission.valuesingular` if n = 1 else
  `timeonmission.valueplural`, `[worldsteps]` = n;
- remaining (0.4, right-aligned, live): with s = round duration / 600 (capped at 5),
  remaining minutes m = 10 − (s − floor(s)) × 10; `timeonmission.remainingvalue` with
  `[remaining]` = "trunc(m):SS" where SS = trunc(m × 60) mod 60, two digits.

The three texts are scaled to one common fitting text scale.

### 6.4 Mission and event list

A list box below (its offset is overwritten by the layout group: it follows the second
line), absolute size (content width, content height − (location block height + counter
height + 3p)), transparent content background, item spacing trunc(15 g):

1. For each of the session's missions that is **shown in menus** (a mission prefab may
   set a state from which it is shown; otherwise its "show in menus" flag): a mission
   entry (§6.5) with header = the mission name (plus, for non-vanilla packages, a second
   line "[package name]" in the package's accent colour), texts = the reward text, the
   reputation reward text, the description, then every message shown so far during the
   round; difficulty icons = the mission difficulty (1–4, 0 if none); icon and icon colour
   from the mission prefab; difficulty tool tip `missiondifficultyxpbonustooltip`. If the
   prefab shows completion state, the entry's icon gets the completed/failed overlay
   (§6.6) as soon as the mission displays as completed or failed (also later, while the
   tab is open).
   - Reward text: `missionreward` with `[reward]` = (orange) `currencyformat` of the base
     reward, plus " + extra" when the final reward is higher (invariant thousands
     separators). Mission types may override (boundary).
   - Reputation reward text (only if the mission has reputation rewards):
     `reputation` + colon rule + the list joined by ", ", each `reputationformat` with
     `[reputationname]` = the faction name in its icon colour and `[reputationvalue]` =
     the signed rounded change ("+5", "-3", "0") coloured by the reputation colour of
     (change + 100) / 200 (§7.3); `location` rewards use the origin location's faction;
     an opposing-faction amount adds the opposing faction's entry.
   - If the session's mission list is null (not empty): one `NoMission` text in
     `LargeFont` instead. Quirk: an empty list shows nothing.
2. Then the **event log** (if the session has an event manager): one mission entry per
   logged event, in log order: header = the event prefab's name, texts = its entries,
   difficulty icons = the prefab's count (traitor events: their danger level), icon =
   prefab icon (else `TraitorMissionIcon` style), colour = prefab icon colour (default
   `gui.Red`), no difficulty tool tip; completed/failed overlay when the event is no
   longer incomplete. Building it marks the log read; the session's event-log dot is
   hidden.
3. Separators: a `HorizontalLine` 0.5 × 0.1 after every entry except the last.

### 6.5 Mission entry (shared with the round summary)

In parent P (a list content):

- Icon size S = height of 'T' in `SubHeadingFont` + 6 × height of 'T' in `Font`.
- Row: horizontal layout group, absolute size (P width, S), stretch, absolute spacing
  trunc(5 g), focusable.
- Icon (if any): S × S, fixed size, scaled to fit, colour = icon colour in every state,
  not focusable.
- Text column: vertical layout group 0.744 × 0 (itself anchored `CenterLeft`, its children
  stacked from the top left), absolute spacing trunc(5 g):
  - header (if not empty): `SubHeadingFont`, wrapping, min height = text height;
  - difficulty row (if count > 0): horizontal, height = one `Font` line, spacing 1; count
    images of style `DifficultyIndicator` (square by the smallest side, fitted), colour =
    lerp across green → orange → red for (count − 1) / 3 (`gui.Green`, `gui.Orange`,
    `gui.Red`), tool tip = the difficulty tool tip; shifted right by the first text's left
    padding;
  - each text: `Font`, wrapping, rich text, min height = its text height.
  - The column's min height = the sum of its children's heights and gaps; the row's min
    height = max(column, S).

### 6.6 Completed / failed overlay

On the entry's icon: a child image filling it, style `MissionCompletedIcon` (vanilla green)
or `MissionFailedIcon` (red), fitted; when it first appears it fades in after 0.5 s over
0.15 s and pulses (1 → 1.5) over 1.5 s.

---

## 7. Reputation tab (campaign only)

### 7.1 Data needed from the campaign

- The campaign's factions (one per `Faction` prefab of the `Factions` content, in prefab
  order), each with its reputation (§7.2).
- The reputation of every faction **at the start of the round**, captured when the round
  summary is created at round start (a faction missing from it: a warning, its current
  value is used, so no change is shown).
- The campaign map (for path-unlock info, §7.5).

### 7.2 Faction prefab and reputation values

`Factions` content: root `<Factions>`, one `<Faction>` per faction. Attributes (code
default): `identifier`; `menuorder` (0); `startoutpost` (false); `minreputation` (−100);
`maxreputation` (100); `initialreputation` (0); `reputationrecoverythreshold` (0);
`reputationrecoveryperworldstep` (0); `controlledoutpostpercentage`,
`secondarycontrolledoutpostpercentage` (0); `opposingfaction` (empty); `name`,
`description`, `shortdescription` (else texts `faction.<id>`, `faction.<id>.description`,
`faction.<id>.shortdescription`; fallbacks "Unnamed", "", ""). Children: `<icon>` (sprite;
its `color` = the icon colour, default white), `<iconsmall>`, `<portrait>` (background
portrait sprite), `<hireable>`, `<mission>`/`<automaticmission>` (campaign, boundary).
Vanilla: coalition (initial 5, menu order 0), separatists (0, 1), huskcult (−5, 2), clowns
(−5, 3), all −100…100, recovery towards −50 by 1 per world step.

Reputation: value = the campaign metadata value `reputation.faction.<id>` (initial value
when absent), never above the maximum; **normalised** = (value − min) / (max − min).

### 7.3 Names and colours

| Normalised n | Name key (English) | Colour style (vanilla) |
|---|---|---|
| n < 0.2 | `reputationverylow` (Hostile) | `ColorReputationVeryLow` (192, 60, 60) |
| 0.2 ≤ n < 0.4 | `reputationlow` (Unfriendly) | `ColorReputationLow` (203, 145, 23) |
| 0.4 ≤ n < 0.6 | `reputationneutral` (Neutral) | `ColorReputationNeutral` (228, 217, 167) |
| 0.6 ≤ n < 0.8 | `reputationhigh` (Friendly) | `ColorReputationHigh` (51, 152, 64) |
| n ≥ 0.8 | `reputationveryhigh` (Revered) | `ColorReputationVeryHigh` (71, 160, 164) |

A faction is *hostile* when n < 0.2. Formatted reputation = `reputationformat` with
`[reputationname]` = the name and `[reputationvalue]` = trunc(value) (no rounding, on
purpose), optionally wrapped in the colour of n. Example: coalition at 5 → n = 0.525 →
"Neutral (5)" in (228, 217, 167).

### 7.4 Layout

- Background: 1 × 1 of the holder, `TopCenter`, style `GUIFrameListBox`.
- List box filling it (default list style), transparent content background.
- Factions sorted by `menuorder`, then by name (culture-aware string order of the
  localised name; UNVERIFIED U5 for ties).

**Faction element** (in the list content):

| Component | Size / placement |
|---|---|
| Element | 1 × 0.1 of the list content, no style |
| Background portrait (if any) | custom draw filling the element, ignored by layout, clipped to the element: the portrait drawn centred at the element centre with its origin at its centre, uniformly scaled to the element **width**, colour = icon colour × 0.2 (all channels) |
| Row | horizontal layout group 0.95 × 0.9, centred, child anchor `CenterRight`, absolute spacing trunc(5 g), stretch |
| Icon | 0.7 × 0.7 square by the smallest side, scaled to fit, colour = icon colour |
| Text column | vertical layout group 1 × 1, absolute spacing trunc(10 g), stretch |
| Header | absolute (column width, trunc(40 g)), fixed size, faction name, `SubHeadingFont`, no padding |
| Bar row | absolute (trunc(0.8 × column width), trunc(20 g)), fixed size, horizontal, relative spacing 0.05, stretch, child anchor `CenterLeft` |
| Bar | 0.8 × 1 of the bar row, custom draw (§7.5) |
| Value text | 0.5 × 1 of the bar row, `CenterLeft`, `SubHeadingFont`, shadow (§7.5) |
| Spacer | min height trunc(5 g) |
| Description | 0.8 × 0.6, short description, `SmallFont`, wrapping, no padding; tool tip = the full description when it differs and is not empty |
| Spacer | min height trunc(5 g) |

Because the row's child anchor is `CenterRight`, the stack runs from the right: the icon
is at the right edge and the text column to its left (derived; U4).

**Height equalisation** after all elements exist: D = max over elements of (description
text height × 1.1 + 1.25 × unlock-info height if present); every description gets height D
(fixed); every element's height = header height + Σ over the text column's children of
(child height + column spacing). Quirk (reproduce): the header is counted twice (it is
also one of the column's children), so each element is one header height (40 px) taller
than its content.

### 7.5 Bar and value

**Bar** in rectangle R (draw):

1. Segment width w5 = trunc(R.w / 5); R.w := 5 × w5.
2. For i = 0…4: a filled rectangle (R.x + w5 × i, R.y, w5, R.h) in the reputation colour of
   i / 5 (§7.3: very low, low, neutral, high, very high), then its outline in
   `ColorInventoryBackground` (56, 56, 56).
3. An outline around R in the same colour.
4. A marker: the UI `Arrow` sprite flipped vertically, centred (its origin) at (R.x + R.w
   × n, R.y), first in `ColorInventoryBackground` at scale g, then in `TextColorNormal` at
   scale 0.8 g.
5. Min and max values (trunc, `SmallFont`, `TextColorNormal`) below R: the minimum at
   (R.x, R.bottom), the maximum right-aligned to R.right.

**Value text**: the formatted reputation with colour (§7.3); if trunc(value) −
trunc(round-start value) = c ≠ 0, followed by " (+c)" in `gui.Green` or " (−c)" in
`gui.Red`. Re-set whenever the faction's reputation changes while the tab is open.

**Recovery tool tip** (bar and value text): when the faction recovers reputation
(recovery per world step > 0) and value < the recovery threshold:
`reputationrecovery.tooltip` with `[threshold]` = trunc(threshold); else none.

### 7.6 Location reputation

In this game version a location's reputation **is** its faction's reputation (a location
without a faction has none). The Reputation tab lists factions only; the current
location's faction is named on the Mission tab (§6.2). Older saves' per-location values are
the save loader's business (boundary).

### 7.7 Path-unlock notice (campaign map, boundary)

For each locked map connection between two different biomes, at least one end discovered,
unless another unlocked connection joins the same two biomes: find the gate location
(the end marked as gate between biomes) and its biome's path-unlock event for the gate's
faction; if that event names a faction, add the notice to that faction's element:
`lockedpathreputationrequirement` with `[reputation]` = the formatted required reputation
(coloured) and `[biomename]` = the biome name in orange; a text block 0.8 × 0 (min height
trunc(30 g)), anchored `BottomCenter`, offset trunc(3 g), style `GUIButtonRound` darkened
(colour lerp to black by 0.8), centred, `TextColorNormal`, `SmallFont` if the text is wider
than 0.7 × its width. Data: map connections, biomes, unlock-path event prefabs (needs the
campaign map spec).

---

## 8. Character tab ("Talents")

For C's info (or, from §4.4 step 5, any crew member's info). This section is the layout;
what the talent tree does is in `talents/06-ui.md`.

### 8.1 Frame

| Component | Size / placement | Rect (derived, non-campaign) |
|---|---|---|
| Background | 1 × 1 of the holder, `TopCenter`, style `GUIFrameListBox` | (612, 154, 760, 678) |
| Frame | absolute size = the background's size **at build** − trunc(15 g) on both axes, centred, child of the holder, no style; scales with the holder afterwards (§3.4) | (620, 162, 745, 662) |
| Content | 0.98 × 0.98, centred, no style | (627, 169, 730, 648) |
| Column | vertical layout group filling the content, child anchor `TopCenter`, absolute spacing trunc(10 g), stretch | (627, 169, 730, 648) |

No info → nothing more. Otherwise the column holds, in order: the stat panel (1 × 0.3), a
`HorizontalLine` (1 × 1, fixed to 2 px by the style), the talent area (1 × 0.9, only if
the job has a talent tree — all vanilla jobs do), the footer (1 × 0.07).

Rectangles per build path (derived in single precision; F = the column's stretch factor):

| Path | Frame built as | Frame (final) | Content / column | Stat panel | Line y | Talent area | Footer |
|---|---|---|---|---|---|---|---|
| Tab button, non-campaign (holder 656 → 678) | 745 × 641 | (620, 162, 745, 662) | (627, 169, 730, 648) | (627, 169, 730, 147) | 324 | (627, 334, 730, 442) | (627, 784, 730, 34) |
| Manage talents, non-campaign (holder 678) | 745 × 663 | (620, 162, 745, 663) | (627, 169, 730, 649) | (627, 169, 730, 148) | 324 | (627, 334, 730, 443) | (627, 785, 730, 34) |
| Either path, campaign (holder 634 → 628, or 628) | 745 × 619 / 745 × 613 | (620, 162, 745, 613) | (627, 168, 730, 600) | (627, 168, 730, 136) | 311 | (627, 321, 730, 408) | (627, 736, 730, 32) |

Frame height on the tab-button path = trunc(678 × (641 / 656)) = 662 (the relative size is
stored as a single-precision quotient). F ≈ 0.758 (non-campaign).

Multiplayer, own character: a hidden character-settings page and a "Create new" /
"Settings" / "Rename" button (boundary).

### 8.2 Stat panel

A horizontal layout group (stat panel row):

1. **Portrait** 0.25 × 1: C's head (as §4.5 portrait) but centred: origin at the area
   centre, scaled to fit the area. (627, 169, 182, 147).
2. **Name column** 0.3 × 1: vertical, absolute spacing trunc(5 g), focusable. (809, 169,
   219, 147).
   - Name: `SubHeadingFont`, height from text; colour = job UI colour unless the info
     omits the job in menus (then default colour).
   - Job name (unless omitted): `SmallFont`, job UI colour.
   - Trait (if any): `PersonalityTrait` + colon rule + trait name, `SmallFont`, sized to
     its text (plus padding).
   - Extra talents (only with unlocked, non-hidden talents outside the job's tree; phase
     5): a spacer (0.01), then a group 1 × 0.55: `talentmenu.extratalents`
     (`SubHeadingFont`, vertical auto-scale) and a horizontal list 0.9 × 0.7 of talent
     icons (square, green, tool tip §8.3), scroll bar below.
3. **Skill column** 0.45 × 1: vertical, child anchor `TopRight`, absolute spacing
   trunc(5 g), stretch. (1028, 169, 328, 147) (derived; the three widths sum to 1).
   - `skills` ("Skills", **without** colon), `SubHeadingFont`.
   - A style-less list box filling the rest, built by the **skill list** rule:

**Skill list** (rebuilt whenever talent info updates): one row per job skill except outpost
skills, ordered by level **descending, stable** (insertion order for ties):

- Row: horizontal layout group (height from the name), focusable.
- Name 0.7: `SkillName.<id>` (fallback: the identifier), tool tip = description, default
  text colour (not dimmed, unlike §4.5).
- Level 0.15: floor(level), top-right aligned.
- Change 0.15 (only when floor(effective) ≠ floor(level)): "(+d)" or "(−d)" with d =
  floor(effective − floor(level)), coloured green (> 0) / red (< 0), no padding.
- The names are scaled to one common fitting scale.

Note the rounding differences against §4.5 (trunc/round there, floor here): reproduce both.

### 8.3 Talent tree (boundary — structure only)

Data (talent spec, phase 5): the job's talent tree (`Talents` content): sub-trees of type
*primary* or *specialization* with display names; each sub-tree has ordered option stages;
each option has talent identifiers, a maximum number of chosen talents and optional
"showcase" groups; talent prefabs have an icon, a display name, a description, an optional
colour override and an optional tracked stat (identifier, maximum). Character state:
unlocked talents, available points, refund points, reset count.

Layout (each rectangle below is for the tab-button path, non-campaign: talent area
(627, 334, 730, 442); "at build" = before the first layout, §3.4):

- **Talent area**: a style-less frame; inside, the **main list** (a list box filling it,
  default `GUIListBox` style, padding 5) and a hidden full-size custom component for the
  popup fly-to animation. Main list content at build: 720 × 555; after layout 720 × 432,
  at (632, 339).
- If the info has refund points and its "show reset popup" flag: the reset popup (below).
- Sub-trees are built in file order. A **primary** sub-tree goes into the main list's
  content; every **specialisation** goes into one shared horizontal list box (no style,
  so no padding), created on first need as the main list's **last** item, relative
  size 1 × 0.5 of the main list content, anchor `TopCenter`. Several primary sub-trees
  each get their own group; a primary sub-tree after a specialisation is placed after
  the specialisation list, and a later specialisation then creates a second list (the
  "last item" check fails); vanilla has one primary first.
- **Sub-tree group**: a vertical layout group, child anchor `TopCenter`, stretch,
  absolute spacing 0. Created at relative size 1 × 0.5 (primary, of the main list
  content) or max(0.333, 1 / specialisation count) × 1 (specialisation, of the
  specialisation list content). After its rows are added it is **resized to the sum of
  its children's heights** (header + rows, spacing 0), and that size becomes its minimum
  size. So it is not "at least half": captain primary = 2 × 65 = **130**; specialisation
  = 30 + 4 × 65 = **290**. The minimum keeps that height when the area shrinks in the
  first layout.
- **Specialisation list height**: after each specialisation group, the list is resized
  to max(group height, current list height), and that becomes its minimum height. Its
  starting height is 0.5 × the main list content **at build** (trunc(0.5 × 555) = 277;
  Manage-talents path 287; campaign 267 / 265). Vanilla: max(290, 277) = **290**
  (campaign rows of 60: 30 + 240 = 270 vs 267/265 → 270). Then the list's content is
  resized to (Σ group widths, list height); with fewer than 3 specialisations the groups
  are scaled up with it to fill the width. With more than 3, the list's minimum height
  becomes content height + trunc(0.9 × its scroll bar height), which leaves room for the
  horizontal scroll bar.
- Vanilla result (non-campaign, tab-button path): primary group (632, 339, 720, 130),
  rows at y 339 and 404; specialisation list (632, 469, 720, 290); groups 239 wide
  (trunc(0.333 × 720)) at x 632, 871, 1110; headers y 469–499; rows at y 499, 564, 629,
  694. Total 420 ≤ 432, so the main list does not scroll and shows no scroll bar.
- **Specialisation header** (not for primary): a frame of relative size 1 × 0.05, min
  height trunc(30 g), anchor `TopCenter`, **fixed size** (30 × group width). Inside, a
  `SubtreeHeader` frame of (header width − trunc(8 g)) × header height, centred, holding
  the sub-tree name (1 × 1, `SubHeadingFont`, centred). All the names are scaled to one
  common fitting scale (auto-scale and normalise).
- **Option row** (one per stage, in file order):
  - Row frame: relative size 1 × 0.01 of the group, anchor `TopCenter`, min height h =
    trunc(65 g) outside a campaign, trunc(60 g) in one; with more than 3 specialisations,
    h = trunc(65 × 0.97 × g) (or 60 × 0.97). No style. Its width is the group's width
    (primary 720; specialisation 239).
  - `TalentBackground` frame: absolute size (row − trunc(8 g)) on both axes, centred, so
    inset 4 px on each side. Initial colour: the locked colour (48, 48, 48).
  - `TalentBackgroundGlow` frame: 1 × 1 of the background, centred, hidden.
  - **Corner icon**: an image with **no style and no sprite at creation**, not focusable,
    initial colour (48, 48, 48). Relative size 0.2 × 0.2 with scale basis `BothHeight`
    (so a square of 0.2 × row height: trunc(13.0) = 13 px for h = 65, 12 for 60), max size
    16 × 16, anchor and pivot `BottomRight`, absolute offset (size / 2, size / 2) =
    (6, 6). The offset is mirrored for a bottom-right anchor (GL §2.3), so it moves the
    icon **inward**, up and to the left: its bottom-right corner is 6 px left of and
    above the row's bottom-right corner, inside the background (which is inset 4 px).
    Primary row at y 339: icon (1333, 385, 13, 13).
  - **Centre group**: a vertical layout group of relative size 0.6 × 0.9 of the row,
    anchor `Center`, child anchor `CenterLeft`. Its **only child** is a horizontal
    layout group of relative size 1 × 1, child anchor `CenterLeft`, **stretch**, spacing
    0. The talent slots go into that horizontal group, not into the centre group. So the
    centre group (horizontal 432 × 58 for a primary row; 143 × 58 for a specialisation
    row, centred in the row) is filled by the inner group, and the inner group's stretch
    splits its width equally between the n slots: every slot has relative size 1 × 1, so
    F = 1/n and each slot is round(width / n) wide, placed left to right from the
    group's left edge with no gaps. Because the slots fill the whole width, the row of
    icons is centred in the row frame.
  - **Slot**: a frame filling its slot (not focusable, no style); inside, a square frame
    of relative size 1 × 1 with scale basis `BothHeight` (side = slot height, 58),
    centred in the slot; inside that, the talent button (1 × 1, all its colours
    transparent, pressed colour (60, 60, 60, 225), enabled only when the info has a
    character; tool tip below); inside the button, the icon (1 × 1, centred): the
    talent's icon sprite scaled to fit, colour = the override colour or white; pressed
    colour (100, 100, 100, 225), disabled colour (100, 100, 100, 225) × 0.5 (all four
    channels). A talent without an icon gets the text "???" instead (`LargeFont`, centred,
    red text and outline). The icon's enabled state is the button's. Captain primary
    stage (6 talents): slots 72 wide, icons 58 × 58 at x offset 7 in each slot.
  - **Slot order**: the stage's talent identifiers (distinct) **sorted** by identifier
    (culture-invariant, case-insensitive comparison, as in CI §5.5; not ordinal: `_`
    sorts before digits and letters), then the stage's showcase identifiers in file
    order. An identifier with no loaded talent prefab gets **no slot** (it is skipped,
    and n counts only the slots that exist). A talent listed inside a showcase gets no
    slot in the row: its button goes into that showcase's popup (a hidden `GUITooltip`
    frame with no parent, (background width / 3 × (k − 1)) × background height for k
    talents, holding a centred 0.9 × 0.7 group with a horizontal stretching group;
    phase 5). The showcase identifier's own slot shows the showcase talent's icon.
- **Tool tip** of a talent button: rich text (`texts.md` §4): the talent name in a
  white colour range (`‖color:#FFFFFFFF‖name‖color:end‖`), a blank line, the
  description with the "%" colour extension, and for a tracked stat a blank line and
  "Progress: a/max" (`talentprogress`) or "Completed" (`talentprogresscompleted`).
  Descriptions carry colour tags from `<Replace color>` (§8.3.1) and from the texts
  themselves, so the tool tip must be drawn as rich text, never with the raw tags
  (user report 2026-12-21: `color:gui.orange…color:end` was shown).
  - **"%" colour extension** (the description only, before parsing): the characters
    `%`, `+` and `％` (full-width percent) are pulled into an adjacent colour range so
    "+25%" is coloured as one piece. Scanning the text left to right, for each such
    character: (1) if the text right before it is exactly `‖color:end‖`, the character
    moves in front of that end tag (`25‖color:end‖%` → `25%‖color:end‖`); (2) otherwise,
    if the text right after it starts with `‖color:`, the character moves behind that
    start tag's closing `‖` (`+‖color:gui.green‖25` → `‖color:gui.green‖+25`), and the
    scan continues after the moved character. Only exact, case-sensitive tags count
    (`‖color:End‖` or `‖end‖` do not). A start tag without its closing `‖` sends the
    character to the end of the text (quirk). Other characters, the name and the
    progress line are unchanged. French-style non-breaking spaces before "%" defeat the
    rule (as in the original).
- **Stage state, applied in every talent-info update** (at the end of building, and
  after each change; it does nothing while the info has no character). For every row,
  the stage state is computed (talent spec): with no applicable character, job or tree,
  *invalid*; else *unlocked* if the stage's unlocked talents reach its requirement; else
  *locked* if the sub-tree's required or blocking trees forbid it; else *highlighted* if
  one of its talents is selected; else *locked* if the previous stage is not complete
  in the selection; else, with points left, *highlighted* (previous stage applied) or
  *available*; else *locked*. Then:
  - corner icon ← the stage style (its sprite and colour), background colour ← the stage
    colour, glow visible only for *highlighted*:

    | State | Corner style | Style colour | Background |
    |---|---|---|---|
    | invalid, locked | `TalentTreeLocked` | (81, 81, 81) | (48, 48, 48) |
    | unlocked | `TalentTreePurchased` | (140, 225, 140) | (24, 37, 31) |
    | available | `TalentTreeUnlocked` | (81, 81, 81) | (50, 47, 33) |
    | highlighted | `TalentTreeAvailable` | (174, 164, 124) | (50, 47, 33) |

    (vanilla style values; the sprites are 16 × 16 cells of `UIAtlasGeneral.png`, read
    from the style). **Every row gets a corner icon, primary rows included.** A fresh
    character (0 points) has every row *locked*, so every row, primary and
    specialisation, shows the `TalentTreeLocked` padlock in (81, 81, 81). Primary rows
    are *locked* by the "no points" step and later stages by the "previous stage" step;
    specialisations are *locked* because they require the primary tree.
  - each talent icon ← colour by talent state: locked (100, 100, 100, 225), unlocked
    `gui.Green`, selected but not applied `gui.Orange`, available (240, 255, 255, 225).
    The override colour replaces the last three. Hover = lerp(colour, white, 0.7).
- Click rules (select/deselect, one-per-stage options, showcase popups closed by any click
  outside, wheel, Escape or `InfoTab`) and the stage rules are the talent spec's.
- **Reset popup**: a full-area `GUIBackgroundBlocker`, a 0.6 × 0.8 frame: header
  `talentresetheader`, prompt `talentresetprompt`, red warning `talentresetpromptwarning`
  (`[count]` = min(reset count, level)) when reset before, "Hold to confirm"
  (`holdtoconfirm`, hold 1.5 s) and `decidelater` (the popup flies to the Reset button
  over 0.25 s, which flashes green).

### 8.3.1 Talent data format (confirmed from the reference)

Sources: `S/Characters/Talents/TalentPrefab.cs`, `S/Characters/Talents/TalentTree.cs`,
`S/ContentManagement/ContentFile/TalentsFile.cs`, `.../TalentTreesFile.cs`,
`S/Text/TextManager.cs` (description construction). This replaces the earlier
data-only reading. The talent spec (phase 5) adds the ability elements and the rules.

Both content types are generic prefab files (`content-packages.md` §5.2): plural root
`Talents` / `TalentTrees` or a single `Talent` / `TalentTree` root, with `Override` and
`Clear`; element and attribute names are case-insensitive. "Content error" below means a
console error during loading, which refuses the whole package (`content-packages.md`
§6.3).

**`<Talent>`** (prefab identifier = `identifier`):

| Attribute / child | Default | Meaning |
|---|---|---|
| `identifier` | empty | prefab identifier |
| `nameidentifier` | none | if given: display name = text `<nameidentifier>`, falling back to the **identifier** (not to `talentname.<id>`); vanilla uses it for the apprenticeship talents (`jobname.<job>`) and for a few talents sharing another talent's name (`talentname.<other>`) |
| — | — | without `nameidentifier`: display name = text `talentname.<id>`, falling back to the identifier |
| `trackedstat`, `trackedmax` | none, 100 | tracked permanent stat; `trackedmax` is used only when `trackedstat` is not empty |
| `coloroverride` | transparent black | icon colour override; a value equal to (0, 0, 0, 0) means "none" |
| `ishiddenextratalent` | false | hide from the stat panel's extra talents (§8.2) |
| `abilityeffectsstackwithsametalent` | true | phase 5 |
| `<Icon>` | none | a sprite element (sprite rules); if there are several, the last one wins; none → "???" (§8.3) |
| `<Description tag>` | — | one description line per element, in order (below) |
| `<Migrations>` | — | save migrations (phase 5) |
| `description` attribute | — | dead in practice (see the quirk below) |

**Description.** It starts as an empty raw text. For each `<Description>` child, in
order:

1. line = text `<tag>`, falling back to the literal tag;
2. for each `<Replace>` child (other child names are ignored): the value is `value` split
   on commas; each part becomes text `<part>`, falling back to the literal part (so
   numbers stay numbers); the parts are joined with ", ". If the element has a `color`
   attribute, the value is wrapped as `‖color:<color as written>‖…‖color:end‖` (rich
   text). Then every occurrence of the `tag` attribute's text in the line is replaced
   (ordinal, case-sensitive);
3. a line break is appended to the description **unless it is still the initial empty
   text**, then the line. So lines are joined with a line feed ("\n"), with none
   before the first.

Quirk (reproduce): the fallbacks to the `description` attribute and then to text
`talentdescription.<id>` are applied only when the built description "did not load".
The initial empty raw text counts as loaded, so a talent **without `<Description>`
children has an empty description**, even with a `description` attribute or a
`talentdescription.<id>` text.

**`<TalentTree jobidentifier>`** (prefab identifier = `jobidentifier`, i.e. the job):
an empty value is a content error and the tree has no sub-trees. Children named
`SubTree` (others are ignored):

| `SubTree` attribute | Default | Meaning |
|---|---|---|
| `identifier` | empty | sub-tree identifier |
| `nameidentifier` | empty | text key of the display name; if empty or whitespace, `talenttree.<identifier>` is used. The display name falls back to the identifier. Vanilla primaries use `talenttree.primary`; specialisations have none, so `talenttree.gunslinger` etc. |
| `type` | `specialization` | `primary` or `specialization`, case-insensitive (a number is also accepted: 0 = specialization, 1 = primary); anything else is a content error and gives the default |
| `requires`, `blocks` | empty | comma lists of sub-tree identifiers |

**Stages.** The `TalentOptions` children of a sub-tree, in file order, are its stages
(index 0, 1, …); other children are ignored.

| `TalentOptions` attribute | Default |
|---|---|
| `maxchosentalents` | **1** |
| `requiredtalents` | **= `maxchosentalents`** (after its own default, so 1 when neither is given) |

Children of `TalentOptions`:
- `<TalentOption identifier>`: one talent of the stage;
- `<ShowCaseTalent identifier>`: a showcase. Its children, **of any element name**, each
  give one talent through their `identifier` attribute. These talents belong to the
  stage, and the showcase maps its identifier to them. The showcase identifier itself
  is not one of the stage's talents.
- any other child is ignored.

The stage's talents are a set: duplicates count once. Content errors (the package is
refused; the stage is still built): requiredtalents > maxchosentalents; requiredtalents
> number of talents; maxchosentalents > number of talents. A stage is *complete* when the
number of its talents that are selected or unlocked ≥ requiredtalents, and *full* when it
is ≥ maxchosentalents. Vanilla: the primary stages give 2 / 6 (2 / 5 for the second
security stage); specialisation stages give no attributes, so 1 / 1.

**Personality trait name** (CI §5.5): text `personalitytrait.<identifier>`, falling back
to the identifier. Legacy: a trait with a `name` attribute uses that value **literally**
as its display name (no lookup), and also as its identifier when `identifier` is
missing. Vanilla traits have `identifier` only.

### 8.4 Footer

Horizontal layout group, relative spacing 0.01, stretch:

- Experience column 0.59: top half = an experience bar (`GUIProgressBar` horizontal,
  `gui.Green`, filled to the progress towards the next level) with a centred-right text
  (`Font`, shadow, tool tip `experiencetooltip`) = "e − e_L / e_next − e_L" with e the
  experience, e_L the requirement of the current level, e_next that of the next level
  (CI §14) — e.g. "0 / 450" at 0 experience; bottom half = talent-point text
  (`SubHeadingFont`, right-aligned, vertical auto-scale): `talentmenu.points`
  (`[amount]` = available points), or `talentmenu.points.spending` with `[used]` = the
  red "−k" while k talents are selected but not applied, or grey
  `talentmenu.alltalentsunlocked` (bar full, no experience text) when all are unlocked.
- Reset button 0.19 (`GUIButtonFreeScale`, `reset`; shows `refund` and flashes orange when
  nothing is selected and refund points exist).
- Apply button 0.19 (`GUIButtonFreeScale`, `applysettingsbutton`; flashes orange whenever
  enabled).
- The two button texts are scaled to a common scale.

Enabled (each update): Apply iff the info has a character and k > 0; Reset iff it has a
character and (k > 0 or refund points > 0).

### 8.5 Talent menu update (every menu update, any tab)

Button enable/flash rules above; closing of queued showcase popups; NPC job-variant
selection refresh (multiplayer lobby, boundary). Without a built talent menu it does
nothing.

### 8.6 Test mode result (vanilla, `play --sub`)

C = the captain: portrait; name in the captain colour; "Captain"; "Trait: …"; Skills list
(helm first); the captain's talent tree, every talent locked (0 points, grey icons; the
`TalentTreeLocked` padlock in the bottom-right corner of **every** row, the 2 primary rows
and the 3 × 4 specialisation rows alike; all backgrounds (48, 48, 48)); footer "0 / 450", empty bar, "Talent Points: 0", Reset and Apply disabled.
Since 2026-12-22 the area works as `talents/06-ui.md` says (D3 is settled).

---

## 9. Multiplayer differences (boundary)

### 9.1 Crew tab

- Header columns (relative widths, not normalised): job 0.138, name 0.45, PvP kills 0.1
  and deaths 0.1, ping 0.15 (`serverlistping`), campaign wallet 0.206
  (`crewwallet.wallet`); all `GUIButtonSmallFreeScale`, `HotkeyFont`, upper case, not
  focusable.
- Rows for characters (bots: "BOT" `tabmenu.bot` in the ping column; reserve-bench infos
  dimmed with a 70 % black bar and the reserve icon), for connected clients without a
  living character (spectator icon `SpectateIcon`, job icon, or "• • •" in the lobby), name
  with owner/moderator icon and a red strike-through when dead, ping coloured green < 100 ≤
  yellow < 200 ≤ red ("-" and red when disconnected, tool tip
  `causeofdeathdescription.disconnected`), wallet column; right click → moderation menu.
- A connection log panel left of the frame (0.543 × 0.717 of the holder, offset −0.145):
  stored join/leave/kick/ban lines in green/yellow/orange/red, `SmallFont`, clickable
  names.
- Client info panel for a client without a character: job icon area, upper-case name,
  `playingasspectator` or `tabmenu.inlobby`.

### 9.2 Wallets

Wallet frame under the character panel (1 × 0.35 at relative offset (0, 1.02)): header
with `CrewWalletIconLarge`, `crewwallet.wallet`, balance; salary slider; a transfer menu
that slides out below (animation in §2.5: open state eases 1 → 0.15 → 0.25 at 10 / s);
transfer and salary network messages. The rules: `net-campaign.md` §6.6. Abyssal has the wallet column and
the frame with its drawer, which opens at once; the other columns of §9.1 are later.

---

## 10. Sounds

| When | Sound |
|---|---|
| Top-left `TabMenuButton` clicked | `Select` (GL §12) |
| Tab button clicked | `Select` |
| Crew row clicked or chosen by arrow keys | `Select` (list plays sound on select) |
| Manage talents, Reset, Apply, talent icons, preview button, hold-to-confirm, decide later | `Select` (default button sound) |
| Opening or closing by key, closing by Escape | none |
| Rebuilds, tab content, notification dots | none |

The reputation-change chat message (with its sound) belongs to the reputation rules, not
to this menu.

---

## 11. Styles, colours and texts

### 11.1 Styles (read from the install's `UIStyle` at runtime)

`GUIBackgroundBlocker`, `GUIFrame` (default frame), `InnerFrame`, `GUIFrameListBox`,
`GUIListBox` (default list), `ListBoxElement`, `GUIButtonSmallFreeScale`,
`GUIButtonSmall`, `GUIButtonFreeScale`, `GUIButtonRound`, `GUISlider`, `GUIProgressBar`,
`HorizontalLine`, `VerticalLine`, `InfoFrameTabButton.{Crew, Mission, Reputation,
Submarine, Talents}`, `TabMenuButton`, `TalentPointNotification`, `DifficultyIndicator`,
`MissionCompletedIcon`, `MissionFailedIcon`, `TraitorMissionIcon`, `ExpandButton`,
`InnerGlow`, `SubmarineIcon`, `TalentBackground`, `TalentBackgroundGlow`,
`SubtreeHeader`, `TalentTreeLocked`, `TalentTreeUnlocked`, `TalentTreeAvailable`,
`TalentTreePurchased`, `GUITooltip` (showcase frames), `CrewWalletIconLarge`,
`CrewWalletIconSmall`, `SpectateIcon`, `DisconnectedIcon`, `OwnerIcon`, `ModeratorIcon`,
`CrewManagementReserveBenchIconReserve`, `CoalitionIcon`, `SeparatistIcon`,
`GUIButtonTransferArrow`, `UIToggleButtonVertical`; UI sprite `Arrow`.

### 11.2 Colours

Named UI colours (US §5.1): `gui.Green`, `gui.Orange`, `gui.Red`, `gui.Yellow`,
`gui.Blue`, `TextColorNormal`, `ColorInventoryBackground`, `ColorReputation*` (§7.3).
Fixed: own-row gold × 0.7 (§4.3); skill dimming white × (0.5 + level/200) (§4.5);
portrait background tint icon colour × 0.2 (§7.4); talent colours (§8.3); black ×
0.7 reserve-bench bar (§9.1).

### 11.3 Text keys (all from the install's text packs)

Menu and crew: `hudbutton.tabmenu`, `crew`, `mission`, `reputation`, `submarine`,
`tabmenu.character`, `tabmenu.job`, `name`, `skills`, `PersonalityTrait`,
`ClientPermission.ManageBotTalents`, `deceased`, `CauseOfDeath.<type>`, `SkillName.<id>`,
`SkillDescription.<id>`, `JobName.<id>` (CI §3.2), the trait's display name (CI §5.5).

Submarine: `previewsubmarine`, `SubPreviewImageNotFound`, `submarine.classandtier`,
`submarineclass.<Class>`, `submarinetier.<Tier>`, `shuttle`, `uicategory.upgrades`, and
the specs-window keys of CS §4.6 (`subeditor.price`, `currencyformat`, `Dimensions`,
`DimensionsFormat`, `cargocapacity`, `cargocapacityformat`, `unknown`,
`RecommendedCrewSize`, `RecommendedCrewExperience`, `CrewExperience*`,
`RequiredContentPackages`, `serverlistversion`, `SaveSubDialogDescription` /
`WorkshopItemDescription`).

Mission: `Faction`, `Biome` (fallback `location`), `LevelDifficulty`, `percentageformat`,
`timeonmission.label`, `timeonmission.tooltip`, `timeonmission.valuesingular`,
`timeonmission.valueplural`, `timeonmission.remainingvalue`, `missionreward`,
`currencyformat`, `missiondifficultyxpbonustooltip`, `reputationformat`, `NoMission`,
mission and event prefab texts.

Reputation: `faction.<id>`, `faction.<id>.description`, `faction.<id>.shortdescription`,
`reputationverylow`, `reputationlow`, `reputationneutral`, `reputationhigh`,
`reputationveryhigh`, `reputationformat`, `reputationrecovery.tooltip`,
`lockedpathreputationrequirement`.

Character tab: `talentmenu.extratalents`, `talentmenu.points`,
`talentmenu.points.spending`, `talentmenu.alltalentsunlocked`, `experiencetooltip`,
`reset`, `refund`, `applysettingsbutton`, `talentprogress`, `talentprogresscompleted`,
`talentresetheader`, `talentresetprompt`, `talentresetpromptwarning`, `holdtoconfirm`,
`decidelater`; talent names `talentname.<id>` or the talent's `nameidentifier`, sub-tree
names `talenttree.<id>` or the sub-tree's `nameidentifier`, description lines from
`<Description tag>` (§8.3.1); trait names `personalitytrait.<id>` (§8.3.1).

Campaign and multiplayer: `bankbalanceformat`, `bankdescription`, `defaultsalary`,
`ResetSalaries`, `resetsalaries.tooltip`, `ResetSalaries.Warning`, `walletdescription`,
`crewwallet.*`, `serverlistping`, `killcount`, `deathcount`, `tabmenu.bot`,
`tabmenu.inlobby`, `playingasspectator`, `causeofdeathdescription.disconnected`,
`ReserveBenchStatus.Reserve`, `settings`, `createnew`, `button.RenameCharacter`,
`permadeath.rename.description`, `ApplySettingsButton`, `confirm`, `reset`,
`crewwallet.requestmoney`, `wallettransferrequestdisabled`.

All keys above exist in the 1.15.40.0 English pack (several only in the update packs
`EnglishDLCCompanionUpdateFinal.xml` and `EnglishVanillaFactions.xml`, which the content
package lists). The "label: value" joining is MI's colon rule. Abyssal adds no own
strings for this menu.

---

## 12. What the menu needs from systems that do not exist yet

| Need | Used by | Without it (Abyssal now) |
|---|---|---|
| Game mode kind, level loaded, main sub | §3.2 tab set | test mode: Crew, Submarine, Character |
| Crew characters, infos, jobs, skills, effective skill levels, traits, heads | §4, §8.2 | exists (CI, CO, CR) |
| Talent trees, talent state, experience | §8.3, §8.4 | footer from experience 0 (CI §14); tree: D3 |
| Sub info: preview image, class, tier, price, dimensions, cargo, crew size/experience, required packages, game version, description | §5 | from the `.sub` header (CS §2.1) |
| Submarine preview window | §5.1 click | D4 |
| Campaign: factions with reputation values (campaign metadata), round-start values, bank balance, map connections and unlock events | §3.7, §7 | tab absent |
| Level data (type, biome, difficulty), start/end locations (name, type, portrait, faction), round duration | §6 | tab absent |
| Missions (prefab: icon, colour, show-in-menus rules, completion display; instance: name, description, rewards, reputation rewards, difficulty, shown messages, state) and the event log | §6.4 | tab absent |
| Upgrade store UI | §5.3 | campaign only |
| Multiplayer: clients, permissions, wallets, log | §9 | absent |

The campaign data contract the Reputation tab needs, so a future campaign spec can provide
it: an ordered list of factions (prefab reference, current value read through the
metadata key `reputation.faction.<id>`, min/max/initial from the prefab), a snapshot of
values at round start, change notifications per faction, and the map query of §7.7.

---

## 13. Edge cases and quirks (reproduce)

1. Opening is refused silently in tutorials and during NPC conversations (§2.1).
2. The test mode (no level) always opens on Crew; other modes reopen the last tab, which
   may have no button there (§3.3).
3. Escape with a focused text box both unfocuses it and closes the menu (§2.3).
4. Tab menu keys do nothing while the game is paused (§2.2).
5. The crew tab lists crew in add order, not the HUD list's saved order (§4.1).
6. The gold "own" row is not updated on a character switch (§4.7).
7. Skill values: trunc + round in the crew panel, floor in the Character tab (§4.5, §8.2).
8. The crew panel's skills area overhangs its group by 22 px (§4.5).
9. Integer aspect ratio for the location portrait (§6.2).
10. An empty mission list shows nothing; only a null list shows `NoMission` (§6.4).
11. Reputation elements are one header height too tall (§7.4).
12. Selecting any tab rebuilds the whole menu; a selected crew panel is lost.
13. The Manage talents button in the crew panel opens the talent menu inside the Crew tab
    for a non-controlled character (§4.4).

---

## 14. Test plan

Unit tests (hand-written fixtures: a style file with the styles of §11.1 using made-up
sprites, a text pack with the keys of §11.3, two hand-written jobs, a factions file with
two factions):

1. Tab set per mode: test → Crew, Submarine, Talents; mission → + Mission; campaign → +
   Mission, Reputation; no main sub → no Submarine.
2. Opening in test mode with a remembered Submarine tab selects Crew; in a campaign the
   remembered tab stays; a remembered Reputation tab in a mission mode leaves the holder
   empty and no button selected.
3. Toggle refused in tutorial mode and with a conversation open; `InfoTab` ignored with a
   focused text box; Escape closes; Escape with a focused chat closes the menu too.
4. Frame rectangles at 1920×1080 (§3.1, §3.4) for non-campaign and campaign; tab buttons
   (§3.2); notification dot on 67 × 40 and 57 × 57 buttons.
5. Crew tab: header columns 101 / 632; rows at y = 177 + 33 i; C's row gold × 0.7; names
   shortened with the ellipsis; dead character removed → refresh rebuilds without it.
6. Crew panel: rectangles of §4.4–§4.5; name upper case in job colour; trait text with the
   colon rule (and the French non-breaking space); skills sorted descending; colour factor
   (level 0 → alpha 127, level 100 → 255); value "40" vs "40 (+10)"; outpost skills
   hidden; 2- and 3-skill mod jobs follow CI §4.1 sort rules.
7. Character tab: stat panel and footer rectangles (§8.1); skill list floors and colours
   the change; footer "0 / 450" and "Talent Points: 0"; buttons disabled.
8. Submarine tab: specs rows for a fixture sub header (no name/class lines in the list;
   name and class lines over the preview), fallback text without an image.
9. Reputation (with a fixture campaign state): sort by menu order then name; names and
   colours at n = 0.19, 0.2, 0.4, 0.6, 0.8; value text "Neutral (5)", change "(+3)" /
   "(−2)"; bar segment width trunc(w/5); arrow x; recovery tool tip below the threshold;
   element heights include the doubled header.
10. Mission entry: icon size from font metrics; difficulty colours for 1…4; separators
    between entries only.
11. World-step counter: 0 s → "0 work shifts", "10:00 of current shift remaining"; 630 s
    → "1 work shift", "9:30 …"; cap at 5.
12. Sounds: `Select` on tab-button, top-left button and row clicks; none on key toggles.
13. Character tab per build path (§8.1 table): tab button → frame 662, talent area 442 at
    y 334; Manage talents → 663, 443.
14. Talent rows (§8.3), hand-written tree with one primary of 2 stages and 3
    specialisations of 4 stages: primary group 130, specialisation list 290, groups 239
    wide; with 1 or 2 specialisations they fill the width; with 4 the list gets room for
    the scroll bar. Slot widths round(432 / n); icons square, centred; slot order sorted
    with `_` before digits; a missing prefab gives no slot. Corner icon (1333, 385, 13,
    13) on the first primary row; padlock style on every row with 0 points.
15. Talent data (§8.3.1), fixtures: stage defaults (none → 1/1; only max = 3 → 3/3);
    errors for required > max, required > count, max > count; `ShowCaseTalent` with a
    child named `Foo`; `nameidentifier` missing from the texts → the identifier; a
    description with two lines, a comma list `value="skillname.helm,skillname.weapons"`
    and a `color`; a talent with only a `description` attribute → empty description;
    sub-tree `type="Primary"` and `type="1"`; trait with a legacy `name`.

Parity (`crates/abyssal-parity`, with the install):

- Screenshot parity of the Crew tab with the Humpback test crew (row and panel), the
  Submarine tab (Humpback), the Character tab (captain) at 1920×1080 and 1280×720.
- Data parity: faction prefab values from `factions.xml`; text keys resolve in every
  vanilla language.

---

## UNVERIFIED (needs the running game)

- **U1** Which HUD parts stay above the blocker and clickable (top-left buttons, objective
  list, C's health bar/portrait, inventory): open the menu in the editor test mode and
  screenshot; try clicking the health bar.
- **U2** The header row sits at the top of the holder and the list starts 18 px lower
  (layout groups overwrite the code's offsets): screenshot the Crew tab and measure the
  "JOB / NAME" row against the frame's inner top.
- **U3** The gold own row turns white when hovered or selected: hover C's row.
- **U4** Reputation element order inside the row (icon at the right edge, text to its
  left): screenshot the Reputation tab in a single-player campaign.
- **U5** Faction order for equal `menuorder` (vanilla has none equal; mods only).
- **U6** Character tab stretch result at 1920×1080 (tab-button path: frame 662, stat
  panel 147, talent area 442 at y 334, footer 34 at y 784; Manage-talents path: 663 /
  148 / 443 / 785) and the talent rows (primary rows at y 339 and 404, specialisation
  headers at y 469, corner padlocks 13 × 13 inside the bottom-right of every row):
  screenshot both paths and measure.

## Decisions for the user

**Decided (coordinator on the user's standing instruction to choose, 2026-12-21): the recommended option (a) for D1–D4**: no health line (as the original); no Reputation tab in `play --sub` (fixture tests only); the talents area is built from the game data with every talent locked; a click on the submarine preview does nothing (**changed 2026-12-22**: §5.1a).

- **D1 Health in the crew tab.** The original shows no health in the tab menu; the user
  asked for it. Options: (a) reproduce the original exactly (health stays in the health
  window and the HUD); (b) add an Abyssal-only health line to the crew panel (deviates from
  "the UI must look like the original"). Recommendation: (a).
- **D2 Faction relations in `play --sub`.** The original has no Reputation tab outside a
  campaign. Options: (a) reproduce (no tab until the campaign exists); (b) an
  Abyssal-only debug view of the factions at their initial reputation. Recommendation:
  (a), with the tab implemented against a campaign-state interface (§12) and tested with
  fixtures.
- **D3 Talent area before talents exist** (settled: talents exist since 2026-12-22). Options were: (a) build the tree layout
  from the install's talent trees with every talent locked (what the original shows for a
  fresh character); (b) leave the talent area empty and show only the stat panel and
  footer. Recommendation: (a) if the talent-tree content loader is cheap, else (b) as a
  temporary step listed in HANDOFF.
- **D4 Submarine preview click.** The full-screen submarine preview is unspecified. Same
  choice as CS: do nothing, or show a "not implemented" message.

## Findings for other specs (applied in this change)

- `crew-and-orders.md` §3: the tab button's tool tip has `[key]` = the `InfoTab` binding;
  its click toggles the tab menu (this spec §2.1); the notification dots are this spec
  §2.4.
- `character-hud.md` §17: the tab menu's tabs are crew, mission (with the event log),
  reputation, submarine and character/talents; the notification dots are specified here.
- `character-info.md`: the info panel UI (job icon, head, skills list) is this spec §4.5,
  §8.2. §5.5 now names the trait's display-name key (`personalitytrait.<id>`) and the
  legacy `name` attribute.

## Ledger notes (to apply)

`ledger/gui.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GUI/TabMenu.cs`: `todo` → `studying`, source
  `reference`, notes "Info tab menu: tabs, crew list, character panel, mission tab,
  submarine tab, skill list; multiplayer parts boundary. (spec: docs/specs/tab-menu.md)".
- `Barotrauma/BarotraumaClient/ClientSource/GUI/TalentMenu.cs`: `todo` → `studying`, notes
  "Character tab: stat panel, footer; talent tree layout only (rules phase 5). (spec:
  docs/specs/tab-menu.md §8)".

`ledger/gamesession.toml`:
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/RoundSummary.cs`: `todo` →
  `studying`, notes "Reputation panel, mission entry, separators, state icon used by the
  tab menu (spec: docs/specs/tab-menu.md §6.5, §7); the summary itself: later".
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/Data/Reputation.cs` and
  `.../Data/Factions.cs`: `todo` → `studying`, notes "Faction prefab attributes,
  normalised value, names and colours (spec: docs/specs/tab-menu.md §7.2–§7.3); gain and
  loss rules: campaign spec".
- `Barotrauma/BarotraumaClient/ClientSource/GameSession/GameSession.cs`: add to notes
  "Tab menu toggle, keys and notification dots (spec: docs/specs/tab-menu.md §2)".

`ledger/characters.toml` (wherever `C/Characters/CharacterInfo.cs` is): add to notes
"CreateInfoFrame / DrawJobIcon / DrawIcon (spec: docs/specs/tab-menu.md §4.5)".
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Talents/TalentPrefab.cs`,
  `.../Talents/TalentTree.cs`, `.../ContentFile/TalentsFile.cs`,
  `.../ContentFile/TalentTreesFile.cs`: `todo` → `studying`, notes "Talent and tree data
  format, stage defaults, stage states for the tree UI (spec: docs/specs/tab-menu.md
  §8.3, §8.3.1); abilities and selection rules: talent spec (phase 5)".
- `Barotrauma/BarotraumaShared/SharedSource/Characters/NPCPersonalityTrait.cs`: add
  "display name key (spec: docs/specs/character-info.md §5.5)".

`ledger/map.toml`: `Barotrauma/BarotraumaClient/ClientSource/Map/SubmarineInfo.cs`: add
"tab-menu specs window options (spec: docs/specs/tab-menu.md §5.2)".

`ledger/events.toml`: `Barotrauma/BarotraumaClient/ClientSource/Events/EventLog.cs` and
`C/Events/Missions/Mission.cs`: add "tab-menu mission/event entries (spec:
docs/specs/tab-menu.md §6.4)".

## Implementation status (Abyssal)

Implemented 2026-12-21 from this spec only (D1–D4 = (a)).

Code:
- `crates/abyssal-ui/src/hud/tab_menu/`: `TabMenu` owns its GUI tree (styles, layout
  groups, list boxes, buttons, tool tips) and rebuilds the whole info frame on every tab
  selection (§3.3). `mod.rs`: toggle and refusal (§2.1), keys with text focus and pause
  (§2.2, §2.3 incl. the Escape-with-chat quirk through the client's order), the menu
  update (Talents rebuild after a switch, crew refresh on deaths, §2.5–§2.6, §4.6), tab
  clicks, row selection, arrow keys, Manage talents, custom draws (head portraits,
  icons, faction portrait, reputation bar, experience bar), the talent dot, and drawing
  the top-left buttons above the blocker. `build.rs`: frame and tab buttons (§3.1–§3.2,
  disabled Talents → Crew), the Crew tab (§4.2–§4.5: header columns, rows with the gold
  own row, the panel with portrait, upper-case name, job, trait with the colon rule,
  Manage talents, skills sorted with the .NET rule and dimmed, deceased text) and the
  Submarine tab (§5.1–§5.2: preview with the expand icon, name and class lines, specs list
  through the campaign-setup specs code, now shared: `screens/new_game.rs`
  `preview_image`, `class_text`, `fill_specs`). `character.rs`: the Character tab (§8.1,
  §8.2 stat panel with floored skills and coloured changes, §8.3 tree layout with every
  talent locked: locked backgrounds, corner styles, grey icons, tool tips, specialisation
  headers; §8.4 footer "0 / 450", talent points, disabled Reset/Apply) and Manage talents
  inside the Crew tab (§4.4 step 5). `campaign.rs`: balance frame (§3.7, single player),
  Reputation tab (§7.4–§7.5: sort, elements with portrait, icon, name, bar, value with
  change, recovery tool tip, short description, height equalisation with the doubled
  header), Mission tab (§6.1–§6.6: location block, world-step counter, mission and event
  entries, separators, state overlay). `rules.rs`: the pure rules. `model.rs`: the data
  the client fills, incl. `FactionView::from_reputation`.
- Campaign data contract (§12): `abyssal_content::factions` (`FactionPrefabs`, defaults of
  §7.2, metadata key, value cap, normalised value; `CampaignReputation` with the metadata
  read and the round-start snapshot). `abyssal_content::talents` (§8.3.1). Both use the
  generic prefab-file helper `abyssal_content::prefab_files`. The client loads them at
  start (factions are only validated and logged until a campaign exists).
- Client `crates/abyssal/src/view/tab_menu.rs` (model from the simulation: crew in list
  order, job names/colours/icons, heads, traits, skills with effective levels, outpost
  skills; the main sub's header and preview; talent trees with names, descriptions and
  icons; the `InfoTab` binding, Escape, arrows) and `viewer.rs` (update after the crew HUD;
  while open: no gameplay keys, no world mouse, inventory/machines/health HUD get no mouse,
  the crew HUD only clicks on the top-left buttons; Escape never quits the view while
  open; drawn after the crew HUD, the top-left buttons redrawn above it). The crew HUD's
  `TabMenuButton` returns `CrewAction::ToggleTabMenu` and is drawn selected while open.
- GUI: list boxes can keep their scroll bar visible (`set_list_scroll_always`) and take a
  code padding (`set_list_padding`).

Tests: `crates/abyssal-ui/src/hud/tab_menu/tests.rs` (§14 items 1–12 without fonts: tab
sets, opening tab and the remembered-tab quirk, toggle rules, frame and holder rectangles
non-campaign/campaign, tab buttons, dots on 67 × 40 and 57 × 57, header columns 101/632,
list and content rectangles, rows at 177 + 33 i, refresh on death, panel and info panel
rectangles, Select sounds, arrows, panel skill rules, Character tab rectangles and footer,
Manage talents, Submarine preview rectangle, reputation tiers/format/change/bar/marker/
sort/recovery/element height, value texts, world-step counter, icon size, difficulty
colours, 1280×720 frame); `abyssal-content` unit tests for factions, talents and the
prefab-file helper; ignored install tests `crates/abyssal-ui/tests/tab_menu_install.rs`
(vanilla factions of §7.2, six talent trees, every tree talent has an icon; tab buttons
with the install styles).

Deviations and gaps:
- Layout-group rounding: the stat panel is 148 px (spec 147) and the info panel's skills
  area starts at y 298 (spec 299); the tests allow 2 px (U6). The GUI's relative-spacing
  rounding differs from the derivation by one pixel.
- Not yet: the event-log dot and pulse (no event log), notification dot pulses, rich
  colours in talent tool tips, the §5.2 common text-scale normalisation of the specs list
  (as in campaign setup), the multiplayer parts (§9). Since 2026-12-22 the submarine preview opens (§5.1a:
  `abyssal-ui/src/screens/sub_preview.rs`, `view/sub_preview.rs`). The head
  portrait draws the head sprite only (no hair/beard, like the HUD portrait). Ultrawide:
  the blocker covers the whole screen, the frame the 16:9 part.
- Screenshots: see the report; parity screenshots against the original are open.

Spec corrections after implementation (2026-12-21, from the reference; **code must
change**):
- §3.4 / §8.1: the Character tab built by a tab selection reads the **pre-layout** holder
  (656): frame 745 × 641, scaled to 662 by the holder stretch; content 648, talent area
  442 at y 334, footer at y 784. Only Manage talents (§4.4 step 5) builds from the final
  holder (663 / 649 / 443 / 785). The code uses the final height for both; the Crew
  header (656) was already right.
- §8.3 sub-tree heights: a sub-tree group is resized to the sum of its rows (primary 130,
  specialisation 30 + 4 × 65 = 290), not "at least half"; the specialisation list is
  max(tallest group, half of the main list content at build) = 290. Vanilla trees then
  fit (420 ≤ 432) and the list does not scroll; the "grow and scroll" deviation goes away.
- §8.3 centre group: the slots go into a horizontal **stretching** group (1 × 1, child
  anchor `CenterLeft`) that is the only child of the 0.6 × 0.9 centre group; the slots
  share the width equally (round(width / n) each), with each icon a height-sized square
  centred in its slot. Slot order: talent identifiers sorted culture-invariant and
  case-insensitive, then the showcase identifiers; talents without a prefab get no slot.
- §8.3 corner icon: the offset (size / 2) moves it **inward** (mirrored for a
  bottom-right anchor): 13 × 13 at 6 px inside the row's bottom-right corner. Every row,
  primary rows included, gets the stage style; with 0 points all rows are *locked* and
  show the `TalentTreeLocked` padlock (81, 81, 81). The old spec text said "outward",
  which can push the primary rows' icons out of the list's clip area.
- §8.3.1 is now confirmed: `maxchosentalents` defaults to 1, `requiredtalents` to
  `maxchosentalents`; `nameidentifier` falls back to the identifier, not to
  `talentname.<id>`; description lines are joined with "\n", and replacement values are
  comma lists of text keys, joined with ", ", with `color` as rich text; a talent with
  no `<Description>` has an empty description (quirk). `ShowCaseTalent` children of any
  element name count. `abyssal_content::talents` needs to be checked against this.

Applied in code (2026-12-21, follow-up session): the Character tab frame is relative to
the holder as built (tab button 662, Manage talents 663); sub-tree groups are the sum of
their rows and the specialisation list max(tallest group, half the content at build)
(groups 239 wide via the integer quotient, filling the width with fewer than 3, rows of
63 and scroll-bar room with more than 3); the centre group holds one stretching
horizontal group of equal slots with height-sized squares; slot order sorted (`_` first)
then showcases, no slot without a prefab; corner icon 13 × 13 at 6 px inside on every row,
`TalentTreeLocked` colour (81, 81, 81); the `HorizontalLine` is a 1 × 1 child limited to
2 px (not fixed size), so the spacing after it is stretched; `abyssal_content::talents`
follows §8.3.1 (names with the identifier fallback, stage defaults 1 / = max, the three
stage errors, showcase children of any name, showcase identifiers not stage talents,
comma-list replacements with rich colour, empty description without `<Description>`,
numeric and case-insensitive `type`, `trackedmax` 100, `coloroverride` (0,0,0,0) = none,
last `<Icon>`); trait names follow CI §5.5 (`PersonalityTrait::display_name`, legacy
`name`). Tests: §14 items 13–15 (`tab_menu/tests.rs`
`character_tab_rectangles_per_build_path`, `talent_rows_slots_and_corner_icons`,
`specialisation_widths_by_count`; `talents.rs` tests; `traits.rs`
`display_names_with_legacy_name_and_fallback`). Remaining difference: inside the column
the GUI's stretch rounding gives stat 148 / talent area y 333 h 443 / footer 783 on the
tab-button path (spec 147 / 334 / 442 / 784, the original's two-pass layout); tests allow
1 px.

Campaign rounds (2026-12-22): the client fills the campaign part of the model
(`crates/abyssal/src/view/tab_campaign.rs`): Mission tab (location without its portrait, the
round's missions with reward, reputation and description texts), Reputation tab, bank balance.
The event log stays empty (only traitor events write entries). Not looked at in the game
window yet.

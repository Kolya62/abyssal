# Campaign interface, part 5: the round summary (behaviour spec)

Part 5 of the campaign interface spec; index: `docs/specs/campaign-ui/README.md`. Describes
the **layout** of the round summary frame shown when a single-player campaign round ends: the
crew panel with casualties, the reputation panel with the round's changes, the mission panel
with results and rewards, the header, and the buttons. Written in our own words; no code
copied.

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Owned elsewhere (linked, not repeated):** when the summary is built and shown, closed, and
what happens behind it (the summary screen while the next round loads, the game-over state,
the reload and quit buttons' actions): `round-flow.md` §8, §9 step 3e, §11, §13; the
**content** rules — header text choice, crew status texts and colours, which missions are
listed, per-mission texts: `round-flow.md` §12 and `missions.md` §9.4; the mission entry and
its completed/failed overlay: `tab-menu.md` §6.5–§6.6; the faction reputation element, bar,
value with change and path-unlock notice: `tab-menu.md` §7.3–§7.7; event log entries:
`events.md`; money-change messages (the summary shows no balance): `round-flow.md` §18.1;
world steps of the round: `campaign-map.md` §10.4.

## Sources

- `C/GameSession/RoundSummary.cs` (frame, panels, crew list and rows, header placement,
  mission panel, button area, separators, layout pass, reputation panel)
- `C/GameSession/GameModes/SinglePlayerCampaign.cs` (game-over buttons)
- `S/GameSession/GameSession.cs` (summary creation and display as a message box)
- `C/GUI/TabMenu.cs` (own-character row colour)
- Install (read only): `Content/UI/style.xml`, English texts

## 1. Frame

- **Background**: a frame of the canvas size, centred, style `GUIBackgroundBlocker`, user data
  = the summary. It is put into the message-box list (drawn and updated above everything
  else, `gui-layout.md` §10.10), replacing any earlier summary. Escape or the secondary mouse
  button removes it while its Close button is visible (`round-flow.md` §7.3).
- Constants: min panel size 400 × 350; padding pd = trunc(25 g); panel spacing ps =
  trunc(20 g).
- Panels (all anchored `TopCenter` of the background; positions set in §5):
  - **crew** frame 0.35 × 0.4 of the background, min 400 × 350 (default frame style);
  - **reputation** frame (campaign only) of the same relative and min size;
  - **mission** frame 0.5 × 0.4, min 400 × 87 (350 / 4, integer).

## 2. Crew panel

- Inner frame of (crew frame size − 2 pd) px, centred, style `InnerFrame`; content: vertical
  layout group 0.95 × 0.95, centred, stretch.
- Header text `crew`, 1 × 0 (height from text), `TopLeft`, `SubHeadingFont`; min height =
  trunc(2 × its height × GUI scale).
- **Column header**: horizontal layout group 1 × 0, `TopCenter`, min height trunc(30 × GUI
  scale), absolute spacing 2, stretch: three buttons, style `GUIButtonSmallFreeScale`, font
  `HotkeyFont`, forced upper case, not focusable: `tabmenu.job` (relative width 0.05), `name`
  (0.35), `label.statuslabel` (0.25) (the stretch rule of `gui-layout.md` §3 distributes the
  width). The header's relative width is then reduced by the crew list's scroll bar relative
  width. The column widths used by the rows are the three buttons' resulting pixel widths.
- **Crew list**: list box 1 × 1, padding (4, 10, 0, 0) × GUI scale, scroll bar always shown
  (not auto-hidden), transparent content background. Rows: the crew infos of every team
  except `Team2`, ordered by crew list index (`crew-and-orders.md`); kill-count ordering
  applies only in multiplayer PvP (all zero here, stable; two crews: `net-pvp.md` §6).
- **Row** (one per info): frame of (list content width, trunc(45 g)), style `ListBoxElement`,
  not focusable, user data = the info; colour = the tab menu's own-character background colour
  (`tab-menu.md` §4.3) when the info is the controlled character's, else transparent. In it a
  horizontal layout group 1 × 0.9, centred, absolute spacing 2, stretch:
  - job icon: custom component (job column width × group height), centred, drawing the job
    icon in its rectangle (`crew-and-orders.md`), tooltip = the job name, hover/selected colour
    white;
  - name: text block (name column width × group height), the name cut to the column width in
    `Font` (limit string), centred, colour = the job's UI colour;
  - status: text block (status column width × group height), `SmallFont`, the status text
    (`round-flow.md` §12) cut to the column width, centred, its colour, tooltip = the full
    status text. An affliction cause of death without an affliction is a console error and
    shows `CauseOfDeathDescription.Unknown` in `gui.Red` (not dark red).
  - **Fade-in**: the row and every descendant fade in after a delay, over 0.15 s; the first
    row's delay is 0.25 s, each next row +0.25 s.
- The **mission icon delay** starts at the delay after the last row (0.25 × (rows + 1)).

## 3. Header

Text (`round-flow.md` §12 "Header") placed as a text block 1 × 0.5 of the **crew frame**,
anchored `TopLeft` with pivot `BottomLeft` (it sits above the crew frame, its bottom on the
frame's top), alignment `BottomLeft`, `LargeFont`, wrapping. With a reputation panel its min
width = 2 × crew frame width + ps (it spans both panels). No header block when the text is
empty.

## 4. Reputation and mission panels

### 4.1 Reputation panel (campaign)

- Inner frame (size − 2 pd), `InnerFrame`; content vertical 0.98 × 0.95, centred, stretch;
  header `reputation` (`SubHeadingFont`, min height trunc(2 × its height × GUI scale)).
- A list box 1 × 1 with transparent content background; one faction element per faction
  ordered by menu order then name, each with the round-start value for the change display and
  the path-unlock notice; then the height equalisation — all as `tab-menu.md` §7.4–§7.7. The
  value text updates live if reputation changes while the summary is open.

### 4.2 Mission panel

- Content: vertical layout group of (size − 2 pd) px, centred, stretch, relative spacing 0.03:
  - inner frame 1 × 0.9, `InnerFrame`; in it a vertical group 0.98 × 0.93, centred, stretch:
    - **world-step counter** (whole world steps of the round > 0): text `timeonmission.label`
      (`SubHeadingFont`, `CenterLeft`, tooltip `timeonmission.tooltip`), min height =
      trunc(2 × its text height); child text 1 × 1, right-aligned, not focusable =
      `timeonmission.valuesingular` (1) or `timeonmission.valueplural`, `[worldsteps]`;
      then a `HorizontalLine` frame 1 × 0.01, not focusable;
    - **mission list**: list box 1 × 1, centred, item spacing trunc(15 g), transparent
      content background.
  - **button area**: horizontal layout group 1 × 0.1, `BottomCenter`, child anchor
    `BottomRight` (children stack from the right), relative spacing 0.025; its height is
    fixed to the Close button's height.
- List content, in order: the end message (empty in single player); one mission entry
  (`tab-menu.md` §6.5) per listed mission with its texts (`missions.md` §9.4), header = the
  name with package line, difficulty icons, the prefab's icon and icon colour, the difficulty
  tooltip; for round missions whose prefab shows its completion state, the completed/failed
  overlay (`tab-menu.md` §6.6) with this delay (starting at the mission icon delay, +0.25 s per
  overlay) and a pulse over 1 + delay seconds; with no mission listed: a horizontal layout
  group 1 × 0.4, `TopLeft`, relative spacing 0.025, stretch, focusable: an image square of its
  height, style `NoMissionIcon`, fitted, and `nomission` in `LargeFont`; then the round's event
  log entries without the persistent ones (`events.md`).
- **Separators**: if the list has at least two children, a `HorizontalLine` frame 0.5 × 0.1 is
  inserted after every child except the last.
- **Close** button 0.25 × 1 of the button area, text `Close` (default click sound); removes the
  summary (`round-flow.md` §9 step 3e).
- **Game over** (`round-flow.md` §13.1): Close is hidden and ignored by the layout; two
  buttons 0.25 × 1 are added: `QuitButton`, then `LoadGameButton` (so Load sits left of Quit —
  derived from the right-to-left stacking).

## 5. Placement

After building: total height = crew frame height + ps + mission frame height. Crew frame
absolute offset y = (screen height − total height) / 2 (integer division); mission frame
offset y = the crew frame's bottom (screen y) + ps. With a reputation panel: crew frame offset
x = −(crew width + ps) / 2 (integer), reputation frame offset ((its width + ps) / 2, the crew
frame's offset y). Without (non-campaign) the crew frame stays centred.

Worked example (1920 × 1080, GUI scale 1): crew and reputation frames 672 × 432, mission frame
960 × 432; total height 432 + 20 + 432 = 884; crew top y = (1080 − 884) / 2 = 98, mission top
y = 98 + 432 + 20 = 550; crew x offset −346 → crew spans x 278…950, reputation 970…1642,
mission 480…1440; the header (min width 1364) ends at y = 98 and starts at x 278; row height
45; inner frames 622 × 382.

## 6. Money, reputation and casualties (what the player sees)

- **Money**: only the mission entries' reward texts (amounts, `missions.md` §9.1 reward rule;
  failed missions show none). The balance itself is not on the summary; the reward credits
  produce money-change messages above the controlled character at mission end
  (`round-flow.md` §18.1), before the fade.
- **Reputation**: per faction the value with its change since the round start in green/red
  (`tab-menu.md` §7.5); mission reputation rewards also appear in the mission entries.
- **Casualties**: crew rows with a cause-of-death status (dark red); new hires (blue) and
  injured/unconscious (dark orange) are marked too. Dead crew leave the crew after the summary
  is built (`round-flow.md` §9.1), so they appear exactly once.

## 7. Sounds

None of its own: the summary appears silently (`round-flow.md` §19.2); the Close/Quit/Load
buttons use the default `Select` click; music is the transition override (`round-flow.md` §8
step 2).

## 8. Edge cases

- Very small windows: the min sizes (400 × 350) apply; panels may overlap the header or leave
  the screen (no further clamping).
- More crew rows than fit: the crew list scrolls (scroll bar always visible).
- A faction missing from the round-start snapshot: warning, no change shown.
- No missions and no events: only the "no mission" row (no separators).

## 9. Test plan

- Layout: rectangles of §5 at 1920 × 1080 and 1280 × 720 (min sizes kick in at 1280 × 720:
  crew 0.35 × 1280 = 448 ≥ 400, height 0.4 × 720 = 288 → 350).
- Rows: status matrix (alive OK/injured/unconscious, new hire, unknown death, affliction cause
  with and without affliction, other cause), fade delays, own-character colour.
- Mission panel: counter shown only for ≥ 1 whole world step; separators count; overlay delays
  continue after the crew rows; game-over button order.
- Screenshot parity: summary after a completed salvage mission with one dead bot.

## 10. UNVERIFIED

- **U12** Button order in the game-over state (§4.2). Check: let the crew die; note whether
  "Load game" is left of "Quit".

## Ledger notes (applied 2026-12-21)

- `ledger/gamesession.toml`: `…/ClientSource/GameSession/RoundSummary.cs`: notes += "Summary
  frame layout, crew rows, placement, game-over buttons. (spec:
  docs/specs/campaign-ui/05-round-summary.md)"

## Implementation status (Abyssal, 2026-12-22)

`crates/abyssal-ui/src/screens/round_summary.rs`, content from
`crates/abyssal-world/src/campaign/summary.rs` and `missions/result.rs`, shown by
`crates/abyssal/src/play/summary.rs` while the next round is built and by `view/viewer.rs` over the
running round afterwards; Close, Escape or the right mouse button ends it once the round runs.
Rows and mission entries fade in and the marks of finished missions appear one after the other.

Abyssal's own choice (`AGENTS.md` §5; §8 of this spec says the original lets it happen): a header
that would leave the screen gets a smaller font until all its lines fit.

Since 2026-12-22: column heads, job icons and colours, causes of death, the faction list of the tab
menu with bars and path notices, the "no mission" icon, and the summary over the running world when
the crew died. Abyssal's own rules for narrow panels (`AGENTS.md` §5): a long job head widens its
column, a long faction name or reputation value is drawn smaller, and the bar gives room to the
value. Not done: a value that changes while the summary is open.

# Single-player campaign interface (behaviour spec, index)

Target: game version 1.15.40.0, reference commit 0ff1b79. The **campaign interface** is the
full-screen overlay of a single-player campaign that hosts the campaign map and the outpost
services: crew hiring, the store, submarine upgrades and repairs, the shipyard, and the medical
clinic. This folder describes the overlay frame and every screen in it, plus the round summary
and the campaign settings, as far as the existing specs do not already. This index lists the
parts, the terms and components they share, the implementation order, the cross-part test
plan, the open checks, the decisions for the user and the ledger notes.

"Derived" = follows from reading the reference source, not yet seen in the running game.
**UNVERIFIED** = needs the running game; every such item names its check.

**Not repeated here** (owned elsewhere, linked from the parts):

- Data and rules that the screens only display or call: map generation, locations,
  connections, discovery, the level data, radiation data (`campaign-map.md`); missions, their
  rewards, reward and reputation texts, map icon data, the mission limit
  (`missions.md` §5.1, §9); round start/end, transitions, the end-round button, the map Start
  button flow and its prompts, hiring/firing/renaming data rules, game over
  (`round-flow.md` §7.6, §8–§13, §16); saves (`save-format.md`); upgrade modules, levels,
  prices hook, item swaps at load (`upgrades.md`); salary (`character-info.md` §5.6); renaming
  (`character-info.md` §12); the tab menu's mission entry, reputation element and reputation
  bar (`tab-menu.md` §6.5–§6.6, §7.3–§7.7); campaign settings and the New Game panel
  (`campaign-setup.md`); the Load Game panel (`save-list.md`).
- Written in parallel by other sessions: **`store.md`** (the store tab: buying, selling, the
  crates, item prices, the "items on player and allowed subs" search) and
  **`npc-interactions.md`** (outpost NPC markers, the interaction prompt and dialogue, which
  NPC opens which tab, the low-reputation refusal lines). This folder starts where a tab is
  already selected.
- Generic GUI: `gui-layout.md` (rect transforms §2, layout groups §3, frames, images, text
  blocks, buttons, tick boxes, list boxes §10.7, drop-downs §10.8, text boxes §10.9, message
  boxes §10.10, custom components and progress bars §10.11, tooltips §7, UI sounds §12);
  number input (`campaign-setup.md` §5.4); styles, fonts, GUI scale, x/y scale, named colours
  (`ui-style.md`); text lookup and rich text (`texts.md`); key bindings (`key-bindings.md`);
  pause and Escape chain (`game-loop.md` §1.3–§1.4, `pause-menu.md`); the sub preview window
  and specs list (`campaign-setup.md` §4.6); the submarine mini-map builder
  (`crew-and-orders.md`, "Map of the sub"); afflictions, icons, colours and strength texts
  (`afflictions.md`, `character-hud.md` §7); character portraits and job icons
  (`crew-and-orders.md`, `tab-menu.md` §4); .NET list sort order (`character-info.md`, the
  sort rules referenced there).

Path abbreviations used in all parts: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`.

## Sources (index and shared parts)

- `C/Screens/CampaignUI.cs` (overlay tabs, tab containers, tab selection, balance element,
  money texts)
- `C/GameSession/GameModes/CampaignMode.cs` (show/hide of the overlay, chat box handling,
  update list, tab opening from NPCs)
- `C/GameSession/GameModes/SinglePlayerCampaign.cs` (overlay creation, pause rule, Escape and
  right click, controls disabled)
- `S/GameSession/GameModes/CampaignMode.cs` (interaction kinds, purchase and affordability
  helpers, permission helper)
- `C/GUI/GUIStyle.cs` (item frame margin), `C/GUI/GUI.cs` (aspect ratio adjustment, prompt
  helpers), `C/GUI/HUDLayoutSettings.cs` (layout padding), `C/GUI/GUIListBox.cs` (carousel
  list options), `C/Screens/EventEditor/EventEditorScreen.cs` (the confirmation helper used by
  the upgrade store)
- `S/Text/TextManager.cs` (currency formatting)
- `C/GameSession/HintManager.cs` (only the hook names)
- Install (read only): `Content/UI/style.xml` (every style named in the parts exists there),
  `Content/Texts/English/*.xml` (every text key named in the parts exists, except where a
  part says it falls back)

## Parts

| File | Content |
|---|---|
| `01-campaign-map.md` | The map tab: map view, tiles and fog of war, zoom and pan, location icons, connections and their icons, current/selected indicators, mission icons, notification bubbles, the hover overlay, the news ticker, radiation, the location info panel with the mission list and the Start button, map animations |
| `02-crew-hiring.md` | The crew tab: hireable list, sorting, pending hires, crew list, prices, crew limit, hire validation, firing, renaming, the hover preview |
| `03-upgrades-shipyard.md` | The upgrade tab (Upgrades, Customize = item swaps, Maintenance = repairs), its sub preview and tooltip, prices; the shipyard tab and the outpost switch terminal (buying and switching submarines) |
| `04-medical-clinic.md` | The clinic tab: crew list, affliction pop-up, pending heals, prices, healing |
| `05-round-summary.md` | The round summary frame: layout, crew, reputation and mission panels, header, buttons, money and casualties |
| `06-disembark-perks.md` | Disembark perks: why they do not exist in a single-player campaign (boundary) |
| `07-campaign-settings.md` | Campaign settings at new game: pointer to `campaign-setup.md`, plus where each setting takes effect |

## Shared terms and components

### S1. Campaign interface (overlay)

- Created once per campaign session when the campaign mode is constructed (new or loaded),
  together with the end-round button (`round-flow.md` §2 step 2d6). Root: a frame of the
  canvas size, centred, style `InnerGlow`, colour black. It holds one **tab frame** per
  interaction kind that has a screen: map, crew, store, upgrade, shipyard ("purchase sub"),
  medical clinic. Only the selected tab's frame is visible.
- **Tab frames**:
  - map: a frame (default style) 0.9 × 0.9 of the root, centred; inside it a style-less frame
    of (tab frame size − item frame margin, S3), centred, the map tab's **container**;
  - crew, store, upgrade, shipyard, clinic: a frame (default frame style) filling the root,
    colour black × 0.9; the screens build their own content (the crew tab adds a child
    tagged as container, `02` §2).
  The **container of a tab** is the child tagged as container if there is one, else the tab
  frame itself.
- **Shown** flag. While shown (or while the forced map of `round-flow.md` §7.6 is up): the
  overlay is in the GUI update list (drawn above the HUD; the crew manager's HUD elements and
  the end-round button are added after it in the same pass); every update the selected tab's
  update runs (shipyard, crew, store, clinic have one; the map tab's update only keeps the
  Start button enabled = the controlled character exists and is not incapacitated); character
  controls are disabled for that frame (the global "controls disabled" flag of the character
  input: the controlled character receives no input; `interaction.md`).
- **Showing** the overlay remembers whether the chat box was open and closes it; **hiding**
  restores it. Hiding also runs the selected tab's deselect action: shipyard → close the full
  sub preview window; clinic → close its pop-up (`04` §6); store → `store.md`.
- **Closing**: Escape or the secondary mouse button (click) while the mode update runs
  (`round-flow.md` §7.3 step 3) hides the overlay; the same input also closes the round
  summary when its continue button is visible. While the game is paused the same rule runs in
  the paused update, except during a level or submarine transition or after game over.
  There is no close button except the shipyard's (`03` §8.1), and there are **no tab buttons**
  (checked 2026-12-22): NPCs, the end-round button and the navigation terminal select the tab.
- **Pause** (single player): the game is paused while the forced map is up, a level
  transition runs, the overlay is shown **on the map tab** and no event conversation is open,
  or a slideshow has not shown its last text. Other tabs do not pause the game (derived;
  UNVERIFIED U1).
- **Selecting a tab** (map, crew, store, upgrade, shipyard, clinic; optionally with the NPC
  that opened it):
  1. hint hook "campaign interface shown" with the tab (hint spec) when the overlay is shown,
     or when the map is forced and the tab is the map;
  2. selected tab := it; only its frame is visible; the map's location info panel is visible
     only on the map tab with a selected location;
  3. per tab: store → `store.md`; crew → rebuild the crew list and the hireables (`02` §3);
     shipyard → create the shipyard screen on first use, then refresh it with "update subs"
     and "transfer items := true" (`03` §8); map → forget the cached pending-sub crush depth
     (`01` §6.4) and refresh every mission reward text in the open mission list (a pending
     sub switch can change rewards);
  4. plugin hooks (none in vanilla).
- **Opening from an NPC** (`npc-interactions.md` owns the trigger): talk/examine/none open
  nothing; upgrade while a different submarine is pending (S6) → the upgrade NPC says
  `Dialog.CantUpgrade` (at most every 10 s) and the UI sound `PickItemFail` plays, nothing
  opens; otherwise the overlay is shown, the tab selected with that NPC, and the upgrade store
  asked to refresh. An NPC of a hostile faction additionally says
  `dialoglowrepcampaigninteraction` (at most once per 60 s).
- **Resolution change**: the map tab rebuilds the whole overlay when it draws at a different
  resolution; the crew, clinic and shipyard screens rebuild themselves in their update
  (each part says what survives).

### S2. Balance element

A horizontal layout group of the given relative size in its parent, child anchor
`TopRight`. Single player: one column, relative width 1, max width
trunc(120 × `textscale` × GUI scale) (`textscale` = the text scale setting,
`settings.md`), a vertical layout group (child anchor `TopRight`, relative spacing
0.005) with:

1. label `campaignstore.balance`, 1 × 0.5, `Font`, alignment `BottomRight`, vertical
   auto-scale, forced upper case;
2. value, 1 × 0.5, white, `SubHeadingFont`, alignment `TopRight`, auto-scale vertical and
   horizontal, text scale 1.1, text = the campaign balance formatted as currency (S4),
   re-read every frame.

(The three-column bank/wallet form is multiplayer only.)

### S3. Sizes and helpers

- **x scale / y scale / GUI scale**: `ui-style.md` §3. "trunc(n g)" = n × GUI scale
  truncated.
- **Item frame margin**: (50, 56) × the sliced-sprite scale (`ui-style.md` §3), then
  x := min(x, left + right slice widths of the `ItemUI` style's default sprite), y := min(y,
  top + bottom slice heights). Vanilla `ItemUI` slices: 26 + 27 = 53 wide, 31 + 28 = 59
  high, so the margin is (50, 56) at GUI scale ≈ 1 and (53, 59) at larger scales.
- **Layout padding**: trunc(11 × GUI scale).
- **Aspect ratio adjustment**: 1 − (1.4 − w/h) when the window aspect w/h < 1.4, else 1.
- **Panel max width** (crew and clinic tabs): trunc(x scale × 650) when w/h < 1.4, else
  trunc(x scale × 560).
- **Ellipsis fit** ("fit with dots", clinic): while the text's right edge (block x + text
  width + left padding + **bottom** padding — the original adds the wrong padding component,
  keep it) exceeds the bounds' right edge and the text is not blank: drop the last character
  of the source text and show it with "..." appended; tool tip = the full text; layouts
  re-laid out after each step.
- **Limit string** (crew, shipyard, round summary): the text cut to fit a pixel width with
  "..." (`gui-layout.md` §10.3 text truncation).

### S4. Money texts

- **Currency**: text `currencyformat` with `[credits]` = the integer with invariant thousands
  separators (`1,234,567`; negative numbers keep their minus sign).
- Prices are integers; every price rule in the parts ends in an explicit truncation,
  rounding or ceiling.
- **Affordable** (single player) = balance ≥ amount. **Purchase** = if affordable, balance −=
  amount (the money-change message of `round-flow.md` §18.1 appears with its sound), else
  refused. A zero amount is always affordable and changes nothing.

### S5. Prompts

- **Confirmation box** (upgrade store): a message box (`gui-layout.md` §10.10) with header,
  body and buttons `Ok`, `Cancel`. `Cancel` closes. `Ok` runs the action and closes; its
  click sound may be overridden (`ConfirmTransaction` where the part says so). While the
  upgrade tab's sub preview updates, **Enter** clicks the first button of this box if it is
  still open.
- **Notify box** (clinic): a message box 0.2 × 0.175 of the screen (min 300 × 175) with
  header, body and `Ok` (closes).
- **Plain box**: a message box with header (possibly empty), text and the default `OK`
  button.

### S6. Pending submarine switch

The campaign may hold a **pending switch** (a submarine record) and a **transfer items**
flag, set by the shipyard or the switch terminal (`03` §8.6) and carried out when the
campaign is saved (`save-format.md` §8.2 step 4). **Current or pending sub** = the pending
switch if any, else the main sub's record. Submarines are compared by their **name** (the
internal file name, case-sensitive, `save-format.md` §5.1). **Can upgrade** = no pending
switch, or the pending switch has the main sub's name.

### S7. Carousel list

A list-box mode used by the upgrade and customize category lists (not yet in
`gui-layout.md`; findings below):

- no list style, scroll bar hidden and never auto-hidden, children not clipped to the list,
  item spacing 8 px, select sound on. Children are drawn beyond the list, but the mouse
  finds them only inside of it (list children always clamp their mouse area to it), so entries that fade
  out over the tabs do not take their clicks;
- **smooth scroll to element**: a target element is approached each update by
  speed = clamp(|d| × 0.1, 5, 100) px (d = target top − content top), snapping when |d| <
  speed or a scroll bar is being dragged; with "pad bottom" the total scroll size gains
  (list height − last child height) so the last element can reach the top;
- **wheel**: one notch up selects the previous focusable visible element, down the next
  (with select sound), and scrolls to it;
- **select top**: unless a scroll target is pending, the first child whose
  (top − content top) / its height > −0.1 is selected (keyboard focus taken, no sound)
  if not already selected; selected children are made unfocusable (state none) and the
  rest focusable; a click on a child first scrolls to it, then selects it (with sound);
- **fade**: each visible child gets a fade amount f: if its top is above the content top,
  f = (content top − top) / its height; if its top is below the content's vertical centre
  C (a screen coordinate), f = (top − C) / (C − its height) (quirk: divides by a screen
  coordinate minus a height; reproduce); the child's colour, hover colour and every
  descendant's colour (text colour for text blocks) := lerp(default colour → transparent,
  clamp(f, 0, 1)); disabled colour likewise from its style's disabled colour.

## Implementation order

1. S1–S6 (overlay, balance, prompts) and `05-round-summary.md` (needed by every round end;
   much of it is already implemented for the tab menu).
2. `01-campaign-map.md` (needed to leave the first outpost).
3. `02-crew-hiring.md`, `04-medical-clinic.md`.
4. `03-upgrades-shipyard.md` (needs the upgrade data of `upgrades.md` §13 and the item swap
   load rules).
5. `07` (settings effects are implemented by the systems that read them).

## Cross-part test plan

- Unit tests (hand-written fixtures): every price formula with the worked examples of the
  parts (hire price, upgrade price, swap price, repair prices, sub price, heal price with
  duplicates and reputation discounts); the mission-limit counting; the crew limit; hire
  validation order and duplicate skip; the map clamp quirk and zoom maths; the news ticker
  offsets; the carousel fade formula.
- Layout tests: at 1920 × 1080 and 1280 × 720 (HUD scale 1), build each tab with fixture
  data and compare rectangles with the sizes stated in the parts (`gui-layout.md` test
  harness).
- Screenshot parity (needs the install and the running original): one screenshot per tab at
  1920 × 1080 in English with a fixed save (map at the first outpost, crew tab with hireables,
  upgrade tab of the Humpback, shipyard at a city in the Europan Ridge, clinic with one
  injured bot, round summary after one completed mission); compare with Abyssal's
  `play --screenshot` output.
- Save round trip: buy an upgrade, a swap, a hull repair, a sub and a hire; save in Abyssal;
  load in the original (manual) and check the state; and the reverse.

## UNVERIFIED (index level)

- **U1** Other tabs do not pause the game. Check: open the crew tab next to a leaking hull
  and watch the water level; then the same on the map tab.
- **U2** Escape with a message box of the overlay open (e.g. a confirmation box): whether
  the box or the overlay closes first. Check: open the upgrade purchase confirmation and
  press Escape once.

## Decisions for the user

1. **Untranslated decorative map texts** (`01` §5.9): the original draws three short
   hard-coded English labels on the map ("JOVIAN FLUX", "LAT", "LON") that are not in the
  text files. Options: (a) reproduce them as fixed Abyssal strings that are the same in every
  language (recommended: matches the original in every language; needs three `i18n` keys
  marked as intentionally untranslated); (b) leave them out.


**Decided 2026-12-21 (coordinator, design question delegated by the user):** reproduce the three
decorative map labels as fixed, intentionally untranslated strings in `i18n` (the same text in every
language), so the map screen matches the original.
## Findings for other specs (applied 2026-12-21)

Applied 2026-12-21 after checking the reference: `gui-layout.md` §10.7.4 (carousel options; "glow on
select" is a general component flag, added there too; the list-box "play sound on select" flag was
already in §10.7); `upgrades.md` §13.1, §13.2; `round-flow.md` §16.1; `campaign-map.md` §14.


- `gui-layout.md` §10.7 lacks the carousel options of S7 (smooth scroll, clamp to elements,
  fade, pad bottom, select top, glow on select) and the list-box "play sound on select"
  flag.
- `upgrades.md` §13.1: the store passes the **current** (displayed) level, not the level
  being bought: price of the next level uses lerp = current / max level (`03` §3.4).
- `upgrades.md` §13.2: resource costs apply when the **level being bought** (current + 1)
  lies in `levels` (both the check and the removal pass the new level).
- `round-flow.md` §16.1: the crew tab's hire button does not check affordability (only the
  validate button and the purchase do); hire-button text dims when unaffordable only after a
  reputation change (`02` §5.3).
- `campaign-map.md` §14 can now point to `campaign-ui/01-campaign-map.md`.

## Ledger notes (applied 2026-12-21)

- `ledger/screens.toml`: `…/ClientSource/Screens/CampaignUI.cs`: `todo` → `studying`,
  source `reference`, notes "Overlay tabs, map tab location panel and mission list, balance
  element. (spec: docs/specs/campaign-ui/README.md S1–S2, 01-campaign-map.md §7)"
- `ledger/gamesession.toml`: `…/ClientSource/GameSession/GameModes/CampaignMode.cs`: notes +=
  "Overlay show/hide, NPC tab opening. (spec: docs/specs/campaign-ui/README.md S1)";
  `…/ClientSource/GameSession/GameModes/SinglePlayerCampaign.cs`: notes += "Overlay pause
  and close input. (spec: docs/specs/campaign-ui/README.md S1)"
- `ledger/gui.toml`: `…/GUI/GUIListBox.cs`: notes += "Carousel options. (spec:
  docs/specs/campaign-ui/README.md S7)"; `…/GUI/GUIStyle.cs`: notes += "Item frame margin.
  (spec: docs/specs/campaign-ui/README.md S3)"
- Each part lists its own ledger notes.

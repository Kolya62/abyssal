# Campaign interface, part 2: crew hiring (behaviour spec)

Part 2 of the campaign interface spec; index: `docs/specs/campaign-ui/README.md` (shared
terms S1–S7). Describes the crew tab (opened from an outpost's crew NPC,
`npc-interactions.md`): the list of characters for hire, its sorting, the pending hires,
the crew list, prices, the crew limit, validating hires, firing, renaming and the hover
preview. Written in our own words; no code copied.

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Owned elsewhere (linked, not repeated):** the data rules of hiring, firing and renaming
(price, crew limit 16, minimum reputation, validation order, new-hire flag and spawning at the
next round, removing a pending hire, fire confirmation effect, rename validation):
`round-flow.md` §16.1–§16.3; hireable generation (6 job hires + faction hires, unsynced, not
saved): `campaign-map.md` §9.3; salary: `character-info.md` §5.6; rename effects:
`character-info.md` §12; character portraits and job icons: `crew-and-orders.md`;
reputation values: `tab-menu.md` §7.2.

## Sources

- `C/GUI/HRManagerUI.cs` (layout, rows, sorting, pending hires, total, validation, rename
  dialog, firing, hover preview, refresh rules)
- `S/GameSession/HireManager.cs` (hire price, generation, rename of hireables)
- `S/GameSession/GameModes/CampaignMode.cs` (hiring a character, affordability,
  new-character cost)
- `S/GameSession/CrewManager.cs` (crew size limit, fire, rename),
  `S/Map/Map/Location.cs` (hireables on demand), `S/Map/Map/LocationType.cs` (hireable jobs)
- `S/Characters/Character.cs` (player/bot test used by the crew list)
- `S/Networking/Client.cs` (name length limit 32)
- Install (read only): `Content/Map/locationTypes.xml` (`<Hireable>`), `Content/Map/factions.xml`
  (`<Hireable … minreputation>`), `Content/Jobs.xml` (skills and price multipliers),
  `Content/UI/style.xml`, English texts

## 1. Terms

- **Hireables**: the current location's characters for hire (`campaign-map.md` §9.3); empty
  when the location has no hireable jobs and its factions offer none.
- **Pending hires**: a list kept per location (not saved; cleared when the location changes,
  §6.1). A pending hire is either "to active service" (single player: always) or "to reserve
  bench" (multiplayer only).
- **Crew infos**: the crew manager's infos in active service (`round-flow.md` §16.1).
- **Hire price** of an info (shown everywhere in this tab): `round-flow.md` §16.1 — trunc(salary
  × (1 + max(Σ talent hire-cost stat for the info's job, −1))).
- **Can hire** (info) = the player may manage hires (always in single player) and **enough
  reputation**: for a faction hireable, round(the faction's reputation) ≥ its minimum
  reputation (others always).
- **Active service full** = (pending hires to active service + crew infos) ≥ 16.

## 2. Layout

The crew tab frame (index S1) gets, at creation:

1. **Glow**: a frame 1.25 × 1.25 of the tab frame, centred, style `OuterGlow`, colour black ×
   0.7.
2. **Container**: a style-less frame 0.95 × 0.95, centred, not focusable (the tab's container).
   1920 × 1080: 1824 × 1026 at (48, 27).

In the container (panel max width W = index S3, 560 px at 1920 × 1080):

### 2.1 Left column (hireables)

Vertical layout group 0.4 × 1 of the container, `TopLeft`, max size (W, container height),
stretch, relative spacing 0.02:

1. **Header**: horizontal layout group 1 × (0.75 / 14), relative spacing 0.005: an image of
   relative width = header height / header width (square), style `CrewManagementHeaderIcon`;
   a text block (1 − that width) × 1, `campaigncrew.header`, `LargeFont`, forced upper case,
   not focusable.
2. **Panel**: frame 1 × (13.25 / 14) (default frame style); in it a vertical layout group
   0.9 × 0.95, centred, relative spacing 0.015, stretch:
   1. **Sort row**: horizontal layout group 1 × 0.04, relative spacing 0.015, stretch: label
      0.5 × 1 `campaignstore.sortby`; drop-down 0.5 × 1 (list of 5 rows) with, in order,
      `sortingmethod.JobAsc`, `sortingmethod.SkillAsc`, `sortingmethod.SkillDesc`,
      `sortingmethod.PriceAsc`, `sortingmethod.PriceDesc`. Choosing one sorts the hireable
      list (§4).
   2. **Hireable list**: list box 1 × 0.96, centred, item spacing 1.

### 2.2 Right column (pending and crew)

Vertical layout group 0.4 × 1 of the container, anchored `TopRight`, same max size, stretch,
relative spacing 0.02:

1. **Balance** element (index S2), 1 × (0.75 / 14).
2. **Panel**: frame 1 × (13.25 / 14), same max size; in it a vertical layout group 0.9 ×
   0.95, centred (not stretching, no spacing):
   1. `campaigncrew.pending`, 1 × 0.05, `SubHeadingFont`;
   2. **pending list**: list box 1 × 0.4, item spacing 1;
   3. crew header 1 × 0.05, `campaignmenucrew`, `SubHeadingFont`; child text block 0.5 × 1,
      `CenterRight`, right-aligned, re-read every frame: `crewsize` with `[current]` = number
      of crew infos and `[max]` = 16;
   4. **crew list**: list box 1 × 0.4, item spacing 1;
   5. total row: horizontal layout group 1 × 0.05: label 0.5 × 1 `campaignstore.total`; value
      0.5 × 1, `SubHeadingFont`, right-aligned, text scale 1.1 (§5.4);
   6. button row: horizontal layout group 1 × 0.05, child anchor `TopRight`, relative
      spacing 0.01 (children stack from the right, so the first is rightmost — derived):
      **Validate** 0.4 × 1, `campaigncrew.validate`, forced upper case, click sound
      `ConfirmTransaction`; **Clear all** 0.4 × 1, `campaignstore.clearall`, forced upper
      case, click sound `Cart`, enabled = may manage hires. Both labels share one auto-fit
      text scale.

### 2.3 Character row (all three lists)

For info I in list X:

- Displayed name: the **original** name in the hireable list, else the current name.
- Shown skill: the job's primary skill, else the skill with the highest level (first in a
  stable descending order); none without a job.
- **Row**: frame of absolute size (list content width, trunc(y scale × 55)), style
  `ListBoxElement`; user data = (I, the shown skill's level or 0).
- Main group: horizontal layout group 0.95 × 0.95, centred, child anchor `CenterLeft`,
  absolute spacing 1, stretch. Let pw = 0.8 × group height / group width.
  1. **Portrait**: custom component pw × 0.8 drawing I's portrait icon centred, fitted to the
     component (`crew-and-orders.md`); not focusable.
  2. **Name/job**: vertical layout group (0.4 − pw) × 0.8, not focusable:
     - name group: horizontal layout group 1 × 0.5, child anchor `CenterLeft`; name text
       1 × 1, colour = the job's UI colour, alignment `BottomLeft`;
     - job text 1 × 0.5: I's title if set, else the job name; white, `SmallFont`, `TopLeft`.
     - Faction hireable (has a minimum-reputation faction): job text colour = the faction's
       icon colour (if the faction exists); without enough reputation both name and job
       colours × 0.7.
  3. **Skill** (job and skill present): horizontal layout group 0.14 × 0.6 (0.2 × 0.7 of
     0.6/3 per column): level text trunc(level), right-aligned, no padding, width (1 − r)
     with r = group height / group width; skill icon 1 × 1 square by the smallest side,
     fitted; colour = the skill's own icon colour if it has one, else the job's UI colour.
  4. **Price** column 0.2 × 1: hireable and pending lists → the hire price as currency
     (index S4), centred; crew list → an empty style-less frame of that size.
  5. **Buttons**, each 0.12 × 0.9:
     - hireable list: **Hire** (style `CrewManagementAddButton`, tooltip `hirebutton`,
       click sound `Cart`, enabled = can hire I); per frame while drawn: if active service
       is full → disabled with tooltip `canthiremorecharacters` (only when it was enabled);
       else if disabled → tooltip cleared and enabled := can hire I. Click: mark as pending
       to active service, add pending (§5.1).
     - pending list: **Remove** (`CrewManagementRemoveButton`, `Cart`, enabled = can hire I);
       click → remove pending (§5.2).
     - crew list: **Fire** (`CrewManagementFireButton`, default click sound), enabled = may
       manage hires and I is among the crew infos and there are more than one; click → §5.6.
- **Rename affordance** (pending list when can hire I; crew list when may manage hires):
  the name text is shrunk by its own height, cut to fit (limit string), then resized to its
  text width + paddings; an `EditIcon` image of trunc(0.7 × name height) square is added in
  the name group after it (not focusable); an invisible, style-less button covering the
  portrait, the name/job group and 1.5 icon widths: size (3 × spacing + portrait width +
  name/job width + trunc(1.5 × icon size), main group height), relative offset (0.025,
  0.025) in the row, mouse rectangle not clamped to the row, tooltip
  `campaigncrew.givenicknametooltip` with `[mouseprimary]` = the primary mouse button's label
  (`key-bindings.md`); click → rename dialog (§5.7).
- Finally the group is laid out and the name and job texts are cut to their widths; if the
  job text was cut it gets the full text as tooltip and becomes focusable.

### 2.4 Hover preview

Every update (§6.3): when the mouse is over a row (any descendant of a row inside one of the
lists) whose info differs from the open preview, a new preview replaces it; when over no row,
the preview is removed.

- Pivot `TopLeft` at (left column's panel right + 5, row top) for hireable rows; pivot
  `TopRight` at (right column's panel left − 5, row top) for the other lists. Size
  (trunc(300 g), trunc(350 g)). If the bottom would leave the screen: pivot `BottomLeft` /
  `BottomRight` at the row's bottom. Parent: the crew tab frame (so it is drawn above both
  columns); style `InnerFrame`; user data = the info.
- Content: vertical layout group 0.95 × 0.95, centred, relative spacing 0.01, stretch:
  1. info grid: horizontal 1 × 0.475: label column 0.4 (stretch) and value column 0.6
     (stretch), each row 1 × 0.25; labels in `TextColorBright`:
     - `name` / the displayed name (original name for hireables), cut to fit;
     - for characters with specifier tags (NPC-set hireables): the label = the text of the
       prefab's menu category variable, the value = the text of that variable filled from
       the info's tags (character-info spec);
     - `tabmenu.job` / the job name (if a job);
     - `PersonalityTrait` / the trait's display name (if any).
  2. `HorizontalLine` image 1 × 0.05.
  3. skill grid: horizontal 1 × 0.475: names 0.8, levels 0.2; one row (height 1 / skill
     count) per skill in descending level order: `SkillName.<id>` (`SmallFont`, tooltip =
     the skill description) and trunc(level) right-aligned.
  4. faction hireable only: `campaignstore.reputationrequired` with `[amount]` = trunc(min
     reputation) and `[faction]` = text `faction.<id>`; `gui.Orange` when not enough
     reputation else `gui.Green`; `SmallFont`, wrapping, centred.
  - The frame's min height = Σ (child height + 0.01 × group height) / 0.95.

## 3. Filling the lists

### 3.1 Hireables

Clear the list. If the current location has no hireables: one text block 1 × 0.2,
`HireUnavailable`, centred, not focusable. Else one row per hireable that is not pending (in
the location's list order). Then the drop-down selects `JobAsc` (which sorts, §4) and the
scroll bar is resized.

### 3.2 Crew

Clear; one row per crew info (single player has no reserve bench) **except** infos whose
character exists and is not a bot (bot = not the controlled character and driven by an
enabled human AI): so the player's controlled character is never listed (derived). Sort
`JobAsc`.

### 3.3 Pending

Rows are added by §5.1; after a rebuild that keeps pending hires (§6.1), one row per pending
hire is recreated in list order without checking the limit.

## 4. Sorting

Applies to a list's rows (the `HireUnavailable` text never coexists with rows). Steps use
.NET's list sort on the row list (stable for ≤ 16 rows, introsort otherwise;
`character-info.md` sort rules):

- **Alphabetical**: by the info's current name with the culture-aware string comparison,
  which in the install's globalization-invariant mode (`campaign-map.md` header) is an
  ordinal comparison.
- **JobAsc**: alphabetical, then by the job's display name, ordinal comparison.
- **PriceAsc/Desc**: alphabetical, then by the info's **salary** (not the hire price), then
  reversed for Desc.
- **SkillAsc/Desc**: alphabetical, then by the shown skill level, reversed for Desc.
- Always last: a sort by (reserve-bench status — single player: no effect) then
  **reputation requirement**: rows whose info lacks enough reputation go after those that
  have it (rows with enough reputation or no requirement count as "no requirement"); ties
  keep the order as the sort leaves it.

Since the hireable list in vanilla has up to 6 + 8 (+ 8 with a secondary faction) rows, the
introsort case can occur (> 16 rows): reproduce the .NET order exactly.

## 5. Actions

### 5.1 Add a pending hire

Refused if the info goes to active service and active service is full. Otherwise: remove the
info's row from the hireable list; add the info to the pending hires (if absent); create its
row in the pending list; sort the pending list `JobAsc`; update the total (§5.4).

### 5.2 Remove a pending hire

Remove it from the pending hires and its row; reset its name to its original name (single
player); if the location's hireables contain an info with the same original-name identity
(`character-info.md` §5.9) and the hireable list has no row with that identity, create a
row for it in the hireable list and sort by the drop-down's current method; update the total.

### 5.3 Hire-button affordability (quirk)

A reputation change anywhere marks the hireables for refresh; the next update recomputes every
hireable row's button as enabled = may manage hires and enough reputation and **affordable**
(balance ≥ hire price), sets every text block in the row to alpha 0.6 when disabled (1
otherwise), and re-sorts by the drop-down method. The per-frame rule of §2.3 then re-enables a
button disabled only for money on the next frame (it sets enabled := can hire, which ignores
money), so unaffordable hires stay clickable but keep the dimmed text. Reproduce.

### 5.4 Total

Total = Σ hire prices of the pending rows. Text = currency; colour white if affordable else
red. Validate enabled = affordable and may manage hires and at least one pending row.

### 5.5 Validate (button)

`round-flow.md` §16.1 "Validate hires" (duplicate skip, total check, hire in order with the
reputation check and purchase, stop at the first failure). If at least one was hired: the
location view is refreshed **with pending hires cleared** (also the ones not reached after a
failure), the preview closed, and a message box `newcrewmembers` with `crewhiredmessage`
(`[location]` = the current location's name) and `Ok`. If none was hired nothing changes.
The click sound `ConfirmTransaction` plays on every click, successful or not.

### 5.6 Fire

Message box `FireWarningHeader` / `FireWarningText` (`[charactername]` = the info's name),
`Yes` / `No`. `Yes` → fire (`round-flow.md` §16.2), close the preview, rebuild the crew
list; then the box closes. `No` closes.

### 5.7 Rename dialog

Created over the crew tab (not a message box): a frame 1.25 × 1.25 of the crew tab frame,
centred, style `OuterGlow`, black × 0.7 (blocks the tab); in it a frame 0.33 × 0.4, centred,
max size (trunc(400 g), trunc(300 g)) (default frame style); in that a vertical layout group of
((frame size − item frame margin) × (0.75, 1)) px, centred, child anchor `TopCenter`,
relative spacing 0.02, stretch:

1. `campaigncrew.givenickname`, `SubHeadingFont`, centred, wrapping;
2. text box 1 × 0.25, max length 32 (the player name limit); typing CR LF, LF or CR is
   replaced by a space as typed; initially empty;
3. `confirm` button 1 × 0.25: rename with the trimmed text (§5.8); success → remove the
   dialog; failure → the text box flashes red (`gui-layout.md` §4.5) and stays;
4. `cancel` button 1 × 0.25: remove the dialog.

Opening requires permission (always in single player). Escape hides the whole overlay; the
dialog stays attached to the crew tab and is still open when the tab is shown again
(derived, UNVERIFIED U6).

### 5.8 Rename

Refused (returns failure) when the new name is empty or equals the current name. Crew info
with a row in the crew list: remove the row, rename (`character-info.md` §12), recreate the
row, sort `JobAsc`. Else a pending info with a row: remove the row, rename the hireable
(both its location entry and the pending entry), recreate the row, sort `JobAsc`, update the
total. Neither → failure.

## 6. Refresh rules

### 6.1 Location view

Built at creation for the current location. Rebuilt (preview removed; hireables rebuilt;
pending: cleared, or kept and their rows recreated; total updated; crew rebuilt):

- on a location change: pending cleared;
- after a successful validation: pending cleared;
- after a resolution change (§6.3): pending kept.

Selecting the crew tab (index S1) rebuilds the crew and hireable lists only (pending rows
stay).

### 6.2 Reputation

Any reputation change sets the hireable refresh flag (§5.3).

### 6.3 Update (while the crew tab is selected)

1. Window size differs from creation → rebuild the tab (layout of §2 anew) and the location
   view keeping pending hires. Otherwise refresh the balance element.
2. Permission changes (multiplayer) → refresh rows. Hireable refresh flag → §5.3.
3. Hover preview (§2.4).

## 7. Saving

Nothing of the tab is saved. Hired infos are crew infos (saved by `save-format.md` §5.9 with
their new-hire flag); hireables and pending hires are lost on save and load, so a reloaded
outpost offers newly generated candidates (`campaign-map.md` §9.3).

## 8. Sounds

`Cart`: hire, remove, clear all. `ConfirmTransaction`: validate. Fire button, rename
buttons, drop-down and message-box buttons: their default `Select` click. The new-hire
message box is silent; the money change message (`round-flow.md` §18.1) plays `UIMessage`
for each successful purchase.

## 9. Edge cases

- Hire validation with a duplicate (a pending hire whose original-name identity equals that
  of a crew info still flagged as a new hire — in single player only by an identity-hash
  collision with a newly generated candidate): skipped silently.
- A faction hireable whose faction no longer exists: job colour unchanged; the reputation of
  a missing faction reads as 0, so a positive minimum blocks hiring.
- Crew list empty (only the controlled character in the crew): no rows; firing yourself is
  impossible.
- Pending hires are not checked against money until validation; the total turns red.
- Firing the last bot when the controlled character also counts: allowed when crew infos > 1.
- Active service full: hire buttons disabled with the tooltip; validation is still allowed
  (the limit was checked when adding).

## 10. Worked example (vanilla data)

An engineer candidate created with skill levels electrical 45, mechanical 30, weapons 20,
medical 20, helm 7.5 (`Content/Jobs.xml`: electrical price multiplier 20, helm 10, others
the default 15, job price multiplier 1): salary = 45 × 20 + 30 × 15 + 20 × 15 + 20 × 15 +
7.5 × 10 = 900 + 450 + 300 + 300 + 75 = 2025 (`character-info.md` §5.6). No talents → hire
price 2025, shown "2,025 mk". With one crew member whose hire-cost stat for engineers is
−0.1: trunc(2025 × 0.9) = trunc(1822.5) = 1822. Two pending engineers of 2025 each with a
balance of 4000: total 4050 shown red, Validate disabled.

Crew limit: 14 crew infos and 2 pending hires → active service full (16): hire buttons
disabled with `canthiremorecharacters`; `crewsize` shows "14 / 16" (the pending hires are
not counted in `[current]`).

## 11. Test plan

- Unit: hire price with talent sums (−1.5 clamps to −1 → price 0); can-hire with reputation
  rounding (19.5 rounds to 20 → a minimum of 20 passes; 19.4 fails); sorting (JobAsc ties
  alphabetical; PriceAsc by salary; reputation-requirement grouping; a 20-row list against a
  reference .NET introsort); add/remove pending (row moves, name reset, re-adding to
  hireables only when still offered); total colour and validate enable; validate order,
  stop at first failure, pending cleared afterwards; rename refusals; crew list excludes the
  controlled character; quirk §5.3.
- Layout at 1920 × 1080 and 1280 × 720 (row height 55 / 36.67 → trunc 36).
- Screenshot parity: crew tab at a city with a faction, one pending hire, hover preview open.

## 12. UNVERIFIED

- **U6** Rename dialog after Escape (§5.7). Check: open the dialog, press Escape, reopen the
  crew NPC; is the dialog still there?
- **U7** Controlled character missing from the crew list (§3.2). Check: open the crew tab
  while controlling a crew member; count the rows against the crew size text.

## Implementation status (Abyssal, 2026-12-22)

Implemented: the tab, candidates, pending hires, validation, firing, nicknames, preview, sounds.

- Rules: `crates/abyssal-world/src/services/hiring.rs`; faction hires come from
  the `<Hireable>` elements of factions (`abyssal-content/src/factions.rs`); a hired NPC gets its items and
  experience when the next round spawns it (`abyssal-sim/src/sim/info/hired.rs`).
- Screen: `crates/abyssal-ui/src/screens/crew_hiring/`; client: `crates/abyssal/src/view/services/hiring.rs`.
- Abyssal's own choice (`AGENTS.md` §5): a list that will scroll gives its scroll bar room before its
  rows are built, so the bar does not cut the buttons.

Not done: the hire price stats of talents (read as 0), the reserve bench (multiplayer).

## Ledger notes (applied 2026-12-21)

- `ledger/gui.toml`: `…/GUI/HRManagerUI.cs`: notes += "Crew tab layout, rows, sorting,
  pending, validate, fire, rename dialog, preview. (spec:
  docs/specs/campaign-ui/02-crew-hiring.md)"
- `ledger/gamesession.toml`: `…/SharedSource/GameSession/HireManager.cs`: notes += "(spec:
  campaign-ui/02-crew-hiring.md §1, §10)"

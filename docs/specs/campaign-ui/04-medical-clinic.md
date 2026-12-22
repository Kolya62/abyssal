# Campaign interface, part 4: the medical clinic (behaviour spec)

Part 4 of the campaign interface spec; index: `docs/specs/campaign-ui/README.md` (shared
terms S1–S7). Describes the clinic tab of an outpost's medical NPC: the list of the living
crew with their afflictions, the per-character affliction pop-up, the pending heals list,
prices, healing for money, and refusals. Written in our own words; no code copied.
Constants and formulas are reproduced because prices depend on them.

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Owned elsewhere (linked, not repeated):** afflictions, their thresholds, icons, icon
colours by strength, strength names and descriptions by strength (`afflictions.md`,
`character-hud.md` §7); vitality and the vitality decrease of an affliction, health
percentage, reducing an affliction on all limbs (`character-health.md`); AI combat objectives
(`ai-objectives.md`); which NPC opens the tab (`npc-interactions.md`); the location's price
multiplier and reputation (`campaign-map.md` §13.2, `tab-menu.md` §7.2).

## Sources

- `C/GUI/MedicalClinicUI.cs` (layout, crew entries, affliction icons, pop-up, pending list,
  buttons, refresh timers)
- `S/GameSession/MedicalClinic.cs` (healable test, affliction aggregation and prices, pending
  heals, heal-all, outpost combat refusal, crew selection)
- `C/GameSession/MedicalClinic.cs` (single-player request paths, update timer, heal-all
  double call)
- `S/Map/Map/Location.cs` (heal cost adjustment, constant 10 %)
- `S/Characters/Health/Afflictions/AfflictionPrefab.cs` (`healableinmedicalclinic`,
  `HealCostMultiplier`, `BaseHealCost` and defaults)
- `C/GUI/GUI.cs` (notify box)
- Install (read only): `Content/Afflictions.xml` (`healcostmultiplier`, `basehealcost`,
  `healableinmedicalclinic`), `Content/UI/style.xml`, English texts

## 1. Terms

- **Clinic crew**: every character in the world that has an info, is not dead and is in team
  `Team1` (so new hires not yet spawned, dead and absent crew are not listed; the controlled
  character is).
- **Healable** affliction: its prefab is healable in the clinic (`healableinmedicalclinic`,
  default true unless the prefab is a buff or its type is `geneticmaterialbuff` /
  `geneticmaterialdebuff`) and its strength > max(0, min(the prefab's "show icon to others"
  threshold, its "show in health scanner" threshold)).
- **Heal cost adjustment** at the current location l of an amount a: if l's type has an
  outpost: ceil((1 − d) × a × l's price multiplier), d = l's reputation value / its maximum ×
  0.10 (0 without a faction; negative reputation → surcharge up to +10 %); otherwise the
  largest 32-bit integer (see §3 for what that becomes).
- **Clinic affliction** (per character and affliction prefab): identifier, strength S
  (16-bit unsigned), price (16-bit unsigned), vitality decrease (integer).
- **Pending heals**: a list of (character info, list of clinic afflictions), kept by the
  campaign for the whole session, never saved; entries whose info is no longer in the clinic
  crew are dropped before healing and every second (§6).

## 2. Layout

The clinic tab frame (index S1) is its own container. Built at creation and on a resolution
change (the pending heals data survive):

- padded frame 0.95 × 0.95, centred, no style;
- **left column**: vertical layout group 0.45 × 1, max size (panel max width, container
  height) (index S3), stretch, relative spacing 0.01:
  1. label row: horizontal 1 × 0.1, child anchor `CenterLeft`: image square by height, style
     `CrewManagementHeaderIcon`, fitted; text `medicalclinic.medicalclinic`, `LargeFont`;
  2. **crew panel** frame 1 × 1 (default style); in it a vertical layout group 0.9 × 0.95,
     centred, relative spacing 0.015, stretch: **crew list** (list box 1 × 1) and the
     **treat everyone** button 1 × 0.05, `medicalclinic.treateveryone` (default click sound).
- **right column**: vertical layout group 0.45 × 1, `TopRight`, same max size, stretch,
  relative spacing 0.01:
  1. balance element (index S2) 1 × 0.1;
  2. frame 1 × 1 (default style); in it a vertical layout group 0.9 × 0.95, centred, relative
     spacing 0.015, stretch:
     - `medicalclinic.pendingheals`, 1 × 0.05, `SubHeadingFont`;
     - holder 1 × 0.9, no style, with the **pending list** (list box 1 × 1, item spacing
       trunc(8 g)) (multiplayer adds a waiting text here);
     - footer: vertical 1 × 0.1: total row (horizontal 1 × 0.5): `campaignstore.total` 0.5 ×
       1 and the total value 0.5 × 1 (`SubHeadingFont`, right-aligned); button row
       (horizontal 1 × 0.5, child anchor `CenterRight`, children stack from the right —
       derived): **Heal** 0.33 × 1 `medicalclinic.heal`, click sound `ConfirmTransaction`,
       enabled = pending heals exist and are affordable; **Clear all** 0.33 × 1
       `campaignstore.clearall`, click sound `Cart`.
  - Existing pending heals get their elements at creation (§5).

### 2.1 Character block (shared)

In a horizontal layout group: a custom component square by the group height drawing the
info's portrait icon fitted (`crew-and-orders.md`); a vertical group 1 × 0.8: name (1 × 0.5;
colour = the job's UI colour when the info has a job) and job name (1 × 0.5, if a job). Both
texts are ellipsis-fitted (index S3) to the block's bounds.

### 2.2 Crew entry

A button 1 × 0.1 of the crew list content, style `ListBoxElement` (default click sound); a
horizontal layout group 0.95 × 0.95, centred, child anchor `CenterLeft`:

- character block group 0.45 × 0.9 (horizontal, `CenterLeft`);
- **affliction strip**: a horizontal list box 0.45 × 1, no style; its first child is the
  overflow mark: text "+" 0.25 × 1 square by height, `LargeFont`, `gui.Red`, centred, hidden,
  not focusable;
- health cell: horizontal 0.1 × 1, centred: text `percentageformat` with `[value]` =
  round(the character's health percentage) (100 without a character), `SubHeadingFont`,
  `gui.Green`, centred, re-read every frame.

Click → open the pop-up (§4) for that character at (the crew panel's right edge, the entry's
top).

### 2.3 Affliction strip content

Each crew panel update (§6): sum the strengths of the character's healable afflictions per
prefab (prefab order of first appearance); for existing icons of a summed prefab update the
colour (icon colour for the summed strength); add an icon for each new prefab: a style-less
frame 0.25 × 1, hidden, not focusable, with the prefab's icon (1 × 1, fitted, that colour) if
it has one; remove icons of prefabs no longer present. Then all icons hidden, the first 3
(creation order) shown, the "+" mark shown when there are more than 3 and moved to the end.

## 3. Prices

For a character's health, the **clinic affliction list** = its healable afflictions (every
limb's and the non-limb ones, in the health's enumeration order) aggregated per prefab:

- first occurrence of a prefab: S = ceil(strength) as a 16-bit value; raw price =
  trunc16(base heal cost + S × heal cost multiplier) (float arithmetic, then the 16-bit cast);
  vitality decrease = trunc(the affliction's vitality decrease on this health); **price** =
  trunc16(heal cost adjustment of the raw price);
- each further occurrence (another limb): S += trunc16(strength); price +=
  trunc16(heal cost adjustment of trunc(base heal cost + heal cost multiplier × strength))
  (note: here the float strength is used, not its ceiling). The entry then moves to the
  **end** of the list, so the list is in the order of last occurrence (corrected 2026-12-22).

Prefab data: `basehealcost` (default 0), `healcostmultiplier` (default 1).
16-bit casts are unchecked: at a location without an outpost every adjustment yields the
largest 32-bit integer, whose 16-bit value is 65 535, so each affliction costs 65 535 (and
sums wrap modulo 65 536) — quirk, reproduce (the clinic NPC exists only in outposts, so it is
practically unreachable).

**Total** = Σ prices of all pending clinic afflictions (32-bit).

The prices are fixed when an affliction is added to the pending heals; later changes of
strength do not change them.

## 4. Affliction pop-up

Opening (crew entry click) for character c, at position q:

1. Ignored if c is no longer in the clinic crew or a request is in progress. The open pop-up
   is closed.
2. Frame 0.28 × 0.5 of the clinic container, screen offset q (default frame style); if its
   bottom is below the screen bottom, its y := screen height − its height. Content: vertical
   layout group 0.95 × 0.9, centred, relative spacing 0.01, stretch.
3. Feedback text (1 × 1 of the frame, `pleasewaitupnp`, centred, `LargeFont`, wrapping,
   visible); **treat all** button 1 × 0.2, `medicalclinic.treatall`, `SubHeadingFont`, click
   sound `Cart`, hidden; affliction list 1 × 0.8, hidden.
4. Single player answers at once: c's health missing → console error, feedback text `error`
   in `gui.Red`. Otherwise one element per clinic affliction (§3, in list order); treat all
   → add every listed affliction not yet pending (§4.2); list and treat-all visible, feedback
   hidden; states updated (§4.3).

### 4.1 Pop-up affliction element

- background: frame 1 × 0.33 of the list content, style `ListBoxElement`; a `HorizontalLine`
  frame 1 × 0.01, `BottomCenter`.
- layout: vertical 0.95 × 0.9, centred, relative spacing 0.05:
  - top row: horizontal 1 × 0.33, stretch: icon (square by height, fitted, colour = icon
    colour for S, disabled colour × 0.5); a horizontal group: name 0.5 × 1
    (`SubHeadingFont`, ellipsis-fitted); vitality 0.25 × 1 = `medicalclinic.vitalitydifference`
    with `[amount]` = −(vitality decrease) (empty when 0), centred, no padding, horizontal
    auto-scale; severity 0.25 × 1 = the strength name for S of the prefab's max strength
    (`afflictions.md`), `SubHeadingFont`, centred, no padding, auto-scale. Both coloured
    lerp(`gui.Orange`, `gui.Red`, S / max strength), disabled × 0.5.
  - bottom row: horizontal 1 × 0.66, `CenterLeft`: a text column 0.8 × 1 (relative spacing
    0.05): description for strength S as seen on another character (`afflictions.md`), 1 ×
    0.6, `SmallFont`, wrapping, tooltip = the full description; while its text is taller than
    its box and has more than one line, the last line is dropped; if anything was dropped the
    text `ellipsis` is appended; price 1 × 0.25 = currency of the price, `SubHeadingFont`;
    **add** button 0.2 × 0.75, style `CrewManagementAddButton`, click sound `Cart`.
- "Elements to disable" = name, background, icon, vitality, severity, add button,
  description, price. Add (when enabled) → §4.2 with this affliction.

### 4.2 Adding to the pending heals

Take c's pending entry (or a new empty one); if any affliction to add is already in it,
nothing happens. Otherwise the afflictions are appended, the elements disabled, and the entry
**replaces** c's previous entry (moved to the end of the pending heals). Then the clinic
update action runs (§6).

### 4.3 Pop-up states

Every element enabled, then disabled if its affliction is pending for c; treat-all enabled
unless every listed affliction is pending.

### 4.4 Live updates

Every second (§6) characters whose afflictions changed are re-aggregated; if the pop-up shows
one of them: elements of prefabs no longer present are removed; new prefabs get elements
(existing ones keep their old strength, price and texts); treat-all now adds the updated
list's not-yet-pending afflictions; states updated.

## 5. Pending list

Per pending entry (UI order = order of first appearance; later replacements keep the
element):

- element: frame 1 × 0.25 of the list content, style `ListBoxElement`, not focusable;
  vertical 0.95 × 0.95, centred: header row 1 × 0.3 (horizontal, `CenterLeft`, stretch) with
  the character block (§2.1); bottom 1 × 0.7 (child anchor centre) with a list 1 × 1, scroll
  bar always visible.
- **row** per pending affliction: frame 1 × 0.33 of that list's content, `ListBoxElement`,
  not focusable; horizontal, stretch: icon (square by height, colour for its stored strength);
  a horizontal group: name holder 0.6 × 1 (name `SubHeadingFont`, ellipsis-fitted); cost 0.2
  × 1 = currency of the stored price, centred, `SubHeadingFont`, no padding; **remove**
  button 0.2 × 1, style `CrewManagementRemoveButton`, click sound `Cart`: disabled while the
  removal runs; removes that affliction from c's entry (entries left empty are dropped, order
  otherwise kept); then the clinic update action.
- Entries whose info is no longer in the clinic crew get no element.

**Pending update** (part of the clinic update action): create elements for new entries
(appended), remove elements of entries no longer pending; for existing entries: add rows for
new afflictions, remove rows of removed ones, and set each existing row's cost text to the
currency of the affliction's **strength** (quirk: not its price; reproduce). Total text =
currency of the total; colour `gui.Red` and Heal disabled; if balance ≥ total: colour
`TextColorNormal`, Heal enabled when any entry exists.

## 6. Updates and actions

- **Clinic update action** (after every add/remove/clear/heal, on money changes, and when
  dead crew are pruned): crew panel update, pending update, pop-up states.
- **Crew panel update**: close the pop-up if its character left the clinic crew; add entries
  for new clinic crew (appended); remove entries of those gone; update each strip (§2.3);
  order the entries by health percentage ascending (100 without a character; stable) by
  moving each to the end in that order; treat everyone enabled iff some entry shows at least
  one affliction icon.
- **Every second** (the campaign's clinic timer, runs whether or not the tab is shown): for
  characters whose affliction count changed since the last tick, re-aggregate and update the
  pop-up (§4.4); prune pending entries of characters no longer in the clinic crew — if any were
  pruned run the clinic update action, else only the crew panel update.
- **Every 3 s** while the tab is selected: crew panel update. Also each tab update refreshes
  the balance element, and a resolution change rebuilds the tab (§2).
- **Treat everyone**: the button is disabled until the request completes (immediately in
  single player): for each clinic crew member with a health, its clinic affliction list (§3);
  non-empty → it replaces the member's pending entry (moved to the end). Clinic update action.
- **Clear all** (disabled until done): pending heals emptied; clinic update action.
- **Heal**: the button is disabled; then:
  1. prune entries of characters no longer in the clinic crew; total;
  2. **refused** if the loaded level is an outpost level and some character of team
     `FriendlyNPC` that is not marked as the instigator is currently pursuing a combat objective
     whose enemy is a clinic crew character;
  3. purchase the total (index S4); refused → **insufficient funds**;
  4. for each entry whose character exists with a health: for each of its afflictions, reduce
     that affliction on all limbs by the prefab's max strength (removes it,
     `character-health.md`); afflictions of other prefabs and newly appeared ones are
     untouched;
  5. pending heals emptied; success → clinic update action.
  Single player runs this procedure **twice** in a row and reports the second result (the
  second run sees an empty list: cost 0, so it succeeds unless refused) — reproduce the
  observable result: success once paid; refusal and insufficient funds as below. Result
  handling: insufficient funds → notify box (index S5) `medicalclinic.unabletoheal` /
  `medicalclinic.insufficientfunds`; refused → `medicalclinic.unabletoheal` /
  `medicalclinic.healrefused`; the button is re-enabled (its normal rule applies on the next
  pending update) and the pop-up closed.
- **Leaving the tab** (overlay hidden while the clinic is selected): the pop-up closes.

## 7. Saving

Nothing of the clinic is saved: pending heals live for the session (they survive closing the
tab and rounds, but are pruned of characters that died). Healed health is saved with the
characters (`save-format.md` §5.9.5).

## 8. Sounds

`ConfirmTransaction` on Heal (every click); `Cart` on Clear all, add, treat all (pop-up) and
remove; the default `Select` on crew entries and Treat everyone; the money-change message
(`round-flow.md` §18.1) on a paid heal; notify boxes are silent. Healing itself plays no
sound.

## 9. Edge cases

- An affliction whose strength falls below the healable threshold after being added stays
  pending and is charged; healing it removes the rest.
- An affliction cured otherwise before healing: still charged (prices fixed).
- A character who dies with pending heals: pruned within a second; not charged.
- Non-crew characters (escort VIPs, pets) are not listed.
- Characters with no healable affliction still appear in the crew list (health shown), with
  an empty strip; the pop-up then has an empty list and a disabled treat-all.
- Price display after a refresh shows the strength (quirk §5).

## 10. Worked examples (vanilla data)

### 10.1 Bleeding on two limbs

`bleeding`: `healcostmultiplier` 2.5, base 0. Strengths 37.4 (left arm) and 12.6 (right leg);
location reputation 50 / 100, price multiplier 1 → d = 0.05.
First: S = 38; raw = trunc(38 × 2.5) = 95; price = ceil(0.95 × 95) = ceil(90.25) = 91.
Second: raw = trunc(2.5 × 12.6) = trunc(31.5) = 31; adjusted ceil(0.95 × 31) = ceil(29.45) =
30. Totals: S = 38 + 12 = 50, price 121 → "121 mk". At reputation −100: d = −0.1 → first
ceil(1.1 × 95) = ceil(104.5) = 105, second ceil(1.1 × 31) = ceil(34.1) = 35 → 140.

### 10.2 Husk infection

`basehealcost` 200, `healcostmultiplier` 2.5, strength 40 (one entry), reputation 0: raw =
trunc(200 + 40 × 2.5) = 300 → 300 mk.

## 11. Test plan

- Unit: healable test (buff, genetic types, thresholds); aggregation and price (§10), 16-bit
  wrap and the no-outpost value; total; add (duplicate refusal, replacement moves to the end);
  remove (empty entry dropped); treat everyone; heal (prune, refusal by combat, insufficient
  funds, removal of exactly the pending prefabs, list cleared); double-call result; ordering of
  crew entries by health; strip with more than 3 prefabs; the strength-as-price quirk.
- Layout at 1920 × 1080: columns 0.45 wide capped at 560 px; pop-up position clamp.
- Screenshot parity: clinic with two injured bots, pop-up open, one pending entry.

## 12. UNVERIFIED

- **U10** Cost text after a refresh shows the strength (§5). Check: add an affliction, then
  add another affliction of the same character (refreshes the existing row) and read the
  first row's number.
- **U11** The clinic timer runs while the tab is closed (§6). Check: open the clinic with a
  pending heal for a bot, close it, let the bot die, reopen: the entry must be gone.

## Implementation status (Abyssal, 2026-12-22)

Implemented: the tab, crew list, treatment list, pending heals, treat all and everyone, healing,
its refusal while a crew member fights, prices with the location's multiplier, sounds.

- Rules: `crates/abyssal-world/src/services/clinic.rs`; screen:
  `crates/abyssal-ui/src/screens/medical_clinic/`; client: `crates/abyssal/src/view/services/clinic.rs`.

Whoever started the fight does not count (2026-12-22, `Simulation::is_instigator`; install test
`a_fight_closes_the_clinic_but_not_for_the_attacked`).

Not done: the heal price stats of talents (read as 0).

## Ledger notes (applied 2026-12-21)

- `ledger/gui.toml`: `…/GUI/MedicalClinicUI.cs`: `todo` → `studying`, source `reference`,
  notes "Clinic tab layout, crew entries, pop-up, pending list. (spec:
  docs/specs/campaign-ui/04-medical-clinic.md)"
- `ledger/gamesession.toml`: `…/SharedSource/GameSession/MedicalClinic.cs` and
  `…/ClientSource/GameSession/MedicalClinic.cs`: `todo` → `studying`, notes "Healable test,
  prices with 16-bit casts, pending heals, heal-all and refusal; single-player double call.
  (spec: campaign-ui/04-medical-clinic.md §3, §6)"

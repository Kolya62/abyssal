# Campaign interface, part 3: upgrades, maintenance, item swaps and the shipyard (behaviour spec)

Part 3 of the campaign interface spec; index: `docs/specs/campaign-ui/README.md` (shared
terms S1–S7). Describes the **upgrade tab** of an outpost's upgrade NPC with its three
sub-tabs — Upgrades (submarine upgrade modules), Customize (item swaps) and Maintenance
(hull repair, item repair, lost shuttle replacement) — its submarine preview and item
tooltip, and the **shipyard**: the purchase screen of the shipyard NPC and the switch screen
of the outpost's switch terminal. Written in our own words; no code copied. Constants and
formulas are reproduced because prices depend on them.

Target: game version 1.15.40.0, reference commit 0ff1b79.

**Owned elsewhere (linked, not repeated):** upgrade modules, categories, max levels per tier
and class, the price element, resource costs, how pending upgrades are applied at round start,
the metadata keys, applying swaps when the sub loads (`upgrades.md` §2–§7, §13); the
`pendingswap`/`availableswaps`/`purchasednewswap` item attributes (`submarine-format.md` §3.3);
the effects of bought hull/item repairs and lost shuttles at the next round start
(`round-flow.md` §5.4, §16.4; `wall-damage.md` §4.5); the save elements (`save-format.md`
§5.1–§5.2, §5.10, §5.13, §6, §8.2); the sub specs list and preview window
(`campaign-setup.md` §4.6); the mini-map builder ("Map of the sub", `crew-and-orders.md`);
searching items "on the player and allowed subs" (`store.md`); which NPC opens which tab
(`npc-interactions.md`); the outpost terminal item's selection and closing
(`machine-interfaces.md` item GUI rules).

## Sources

- `C/GUI/UpgradeStore.cs` (layout, three sub-tabs, category list, module entries, swap
  entries, repair entries, material costs, sub preview, hull outline, item tooltip, refresh)
- `S/GameSession/UpgradeManager.cs` (displayed level, purchase, item swap purchase and
  cancel, linked items, can-upgrade rule, NPC lines), `C/GameSession/UpgradeManager.cs` (NPC
  speech)
- `S/Upgrades/UpgradePrefab.cs` (buy price, applicability, resources)
- `S/Items/ItemPrefab.cs` (swappable item data, swap price, availability)
- `S/Items/Item.cs` (swappable test, swap restrictions by sub type, can-be-swapped-to)
- `S/GameSession/GameModes/CampaignMode.cs` (repair cost formulas and constants, pending
  switch), `C/GameSession/GameModes/SinglePlayerCampaign.cs` (purchased service flags)
- `S/Map/Map/Location.cs` (mechanical cost adjustment, sub availability, highest tier for
  sale), `S/Map/Map/LocationType.cs` (`ShipyardPriceMultiplier`,
  `SellSubmarinesSoldByAnyFaction`, `SubmarineTierLocationType`), `S/Map/Levels/Biome.cs`
  (sub tier availability)
- `C/GUI/SubmarineSelection.cs` (shipyard and switch screens), `S/GameSession/GameSession.cs`
  (buy, switch, owned test), `S/Map/SubmarineInfo.cs` (sub price, reputation requirement,
  campaign compatibility), `C/Map/SubmarineInfo.cs` (specs list with crush depth)
- `C/Items/Components/Machines/OutpostTerminal.cs` (switch terminal)
- Install (read only): `Content/Upgrades/UpgradeModules.xml`, swappable items in
  `Content/Items/**` (`<SwappableItem>`), `Content/Map/Biomes/Biomes.xml`
  (`<Submarines>`), `Content/Map/locationTypes.xml`, `Content/Map/Outposts/OutpostItems.xml`
  (`outpostterminal`), `Content/Submarines/*.sub` headers, `Content/UI/style.xml`, English
  texts

## 1. Terms

- **Main sub**: the loaded main submarine (the upgrade tab works on it, never on a pending
  sub). **Can upgrade**: index S6.
- **Max level** of a module = its max level for the main sub's record (`upgrades.md` §4.3).
- **Stored level** = the campaign metadata value `upgrade.<category>.<module>` (0 when
  absent). **Pending level** = the level of the pending upgrade entry for (module, category),
  0 if none. **Displayed level** L: if the metadata key exists, min(stored + pending, max
  level); else the pending level (uncapped).
- **Mechanical cost** at location l of an amount a = ceil((1 − d) × a × l's mechanical price
  multiplier), d = l's reputation value / its maximum × 0.5 (0 without a reputation, i.e.
  without a faction). Negative reputation gives d < 0, i.e. a surcharge (up to +50 % at −100).
  The multiplier is the location's `MechanicalPriceMultiplier` (saved, `campaign-map.md`
  §13.2; clamped to 0.1…10).
- **Crew characters**: the session's crew characters (players and bots).
- **Affiliated**: the location's faction has a positive player affiliation (faction spec,
  `tab-menu.md` §7).
- **Allows swapping** (item property, saved): when the file does not say, true, except in a
  player submarine, where only items tagged `turret` allow it (added 2026-12-22).
- **Has swappable items** (category c): some item of the main sub (including connected subs)
  is swappable (not hidden, allows swapping, has swappable data), carries one of c's item
  tags, and either its own prefab is available for swapping at the current location (§4.3
  rule, without a swap identifier filter) or some item prefab names it as its uninstall
  replacement (i.e. it is a hardpoint).
- **Linked swap group** of item X: X plus, when X's swappable data lists connected items to
  swap, every item linked to a linked item of X that carries one of those tags, if that item
  can be swapped to X's prefab (or to X's uninstall replacement). (E.g. turrets sharing a
  loader.) The **group leader** is the member with the smallest entity id.

## 2. Upgrade tab layout

The upgrade tab frame (index S1) is its own container. At creation:

- **Tooltip frame**: on the canvas, 0.13 × 0.13 of the screen, min 250 × 150, style
  `GUIToolTip`, not focusable; content vertical layout group 0.95 × 0.95, centred, stretch:
  item name (`SubHeadingFont`), `UpgradeUITooltip.UpgradeListHeader`, a list 1 × 0.5 (no
  style, scroll bar hidden, smooth scroll), "more" text; nothing in it is focusable. Shown
  (update order 1, above the overlay) while an entity is hovered on the upgrade tab (§6.3).
- **Glow**: frame 1 × 1 of the tab, centred, style `OuterGlow`, black × 0.7, not focusable;
  everything below is built inside it:
  - padded frame 0.95 × 0.95, centred, no style;
  - **header row**: horizontal layout group 1 × 0.1, `TopLeft`:
    - left: vertical layout group 0.4 × 1, relative spacing 0.05:
      - title row: horizontal 1 × 0.5: square image (row height) style `SubmarineIcon`,
        fitted; `UpgradeUI.Title`, `LargeFont`, max width = its text width + paddings;
        `UpgradeUI.AllSubmarinesInfo`, `SmallFont`, wrapping, in the rest;
      - sub-tab buttons: horizontal 0.75 × 0.3, stretch: three buttons 0.33 × 1, style
        `GUITabButton`: `UICategory.Upgrades`, `UICategory.Customize`,
        `UICategory.Maintenance` (only the first and third share one auto-fit text scale —
        quirk); the selected one is shown selected.
    - right: vertical layout group 0.5 × 1, child anchor `TopRight`: balance element (index
      S2) 1 × 0.8; a `HorizontalLine` frame 0.5 × 0.1, `BottomRight`, ignoring layout.
  - **main row**: horizontal layout group 1 × 0.9, `BottomLeft`, relative spacing 0.01:
    - **store column**: horizontal layout group 0.2 × 0.4, relative spacing 0.02, holding the
      current sub-tab's list (§3.1, §4.1, §5.1; the list is 1.5 times the column's height and
      overflows below it);
    - **detail column**: frame (0.3 × aspect ratio adjustment) × 1, no style, not focusable
      (created by the Upgrades and Customize sub-tabs, removed when switching);
    - **sub preview**: custom component 0.75 × 0.75, `BottomRight`, ignoring layout (§6);
    - **swap schematic**: custom component 0.25 × 0.4, `TopLeft`, relative offset (0.52 ×
      aspect ratio adjustment, 0), ignoring layout, focusable (§4.5).
- The Upgrades sub-tab is selected.

**Sub-tab buttons**: a click selects that sub-tab if it differs from the current one or the
current list is not attached; then the buttons' selected states follow.

**Selecting a sub-tab**: remove the current list from the store column and the detail column
from the main row; build the new one (§3, §4, §5).

## 3. Upgrades sub-tab

### 3.1 Category list

A carousel list (index S7) of 1 × 1.5 of the store column. Categories in name order (display
name, string order as `02` §4 "alphabetical"); for each, its modules in name order (modules
whose categories contain it). A category gets an entry if it has modules, or if it has none
and is not shown on the Customize tab (vanilla: `swappablemechanicaldevices` has no modules and
is a Customize category, so it gets no entry; `loaders` has no modules and is not a Customize
category, so it gets an entry with no indicators; every other category has modules).

Entry: frame 1 × 0.15 of the list content, style `UpgradeUIFrame`, selected colour (101, 135,
121, 150), glow when selected; its default colour = the style colour and the starting colour
transparent (the carousel fades it in); user data = (category, modules). In it:

- a hidden, non-selectable button 0.65 square (by the smallest side), `TopRight`, relative
  offset (0.04, 0), style `WeaponSwitchTab`, with a `WeaponSwitchIcon` image 0.7, centred,
  fitted (used only on the Customize list);
- content: vertical layout group 0.9 × 0.85, centred: the category name 1 × 1,
  `SubHeadingFont`, not focusable (default text colour remembered, starts transparent);
  **indicators**: horizontal layout group 0.5 × 0.25, `BottomRight`, ignoring layout, child
  anchor `TopRight`, relative spacing 0.01, one image 0.1 × 1, style `UpgradeIndicator`,
  fitted, not focusable, per module (default colour remembered, starts transparent).

### 3.2 Category list refresh

On every refresh (§7):

- **Applicable categories** (computed when the preview is rebuilt, §6.1): a category is
  applicable if it has modules or swappable items on the main sub, and it has swappable items
  or some item on the drawn sub (including connected subs) that it accepts
  (`upgrades.md` §3.2, with no module).
- Per entry: for a non-wall category with a drawn sub: if none of its modules has a max level
  > 0 for the drawn sub and it has no swappable items → tooltip
  `upgradecategorynotapplicable`, disabled, selected colour `gui.Red` × 0.5; else if
  applicable → enabled, selected colour from its style; else disabled, red selected colour.
- Indicators: per module image: max level 0 → hidden; L ≥ max → child style
  `upgradeindicatoron`; L > 0 → `upgradeindicatordim`; else `upgradeindicatoroff` (the
  `UpgradeIndicator` style's child styles; if any of the three is missing nothing changes).
- Order: entries are reset to category name order, then every disabled entry is moved to the
  end (keeping their relative order).

### 3.3 Selecting a category

Clicking (or carousel auto-selection, S7) an **enabled** entry with a main sub:

1. Item previews (§6.1) of items the category accepts → colour and outline `gui.Orange`; the
   others → white × 0.5; each preview's children take its colour. Walls are highlighted if
   the category is the wall category.
2. The detail column is cleared and gets: a frame 1 × 0.4 (default style); a style-less frame
   0.93 × 0.9 centred in it; a list 1 × 1, `BottomLeft`, scroll bar always visible.
3. One module entry (§3.5) per module whose max level > 0, in the category's module order.

A **disabled** entry when selected only clears the detail column and resets all previews to
white × 0.5.

### 3.4 Module price

Price of buying the next level of module m at location l with displayed level L
(`upgrades.md` §13.1 with this rule for the level): base b = the `<Price>` base price;
t = L / m's base `maxlevel` (or L itself when that is 0); p = b + b × lerp(low, high, t) /
100 (floats); p := mechanical cost at l of trunc(p) (§1; without a location p stays as is);
p := p × campaign `ShipyardPriceMultiplier`; with crew characters: if affiliated, p := p ×
(1 − max over the crew of the stat `ShipyardBuyMultiplierAffiliated`); p := p × (1 − max over
the crew of `ShipyardBuyMultiplier`); price = trunc(p).

### 3.5 Module entry (generic entry layout)

The same entry builder is used for modules (§3.5), swap entries (§4.3) and the installed-item
entry; arguments: sprite, content package, title, body, price, user data, with buy button?,
with progress bar?, button style (default `UpgradeBuyButton`), module and level (modules only).

- Frame of the given size in the list content (modules: 1 × 0.4; swaps: 1 × 0.35), style
  `ListBoxElement`, selected colour transparent, user data.
- Vertical layout group 0.98 × 0.95, centred:
  - top row 1 × (0.65 with a buy button, else 1), centred, horizontal, stretch:
    - image cell: square of the row height, child anchor centre; icon 0.9 × 0.9 (by height),
      fitted, not focusable;
    - text column (1 − image cell width) × 1: title 1 × 0.35, rich text, `SubHeadingFont`,
      auto-scale both ways, no padding, colour `TextColorNormal` for vanilla or no package,
      else the package accent colour; description group 1 × (0.75 − b) with b = 0.25 when a
      progress bar is wanted else 0, holding the body (`SmallFont`, wrapping, `TopLeft`, no
      padding); progress row (if wanted) 1 × 0.25, horizontal, `CenterLeft`: progress text
      0.15 × 1 (`SmallFont`, centred, no padding) and a progress bar 0.85 × 0.75, empty,
      colour `gui.Orange`.
  - buy row (if wanted) 1 × 0.35, horizontal:
    - module entries: increase text (width = the image cell's relative width, centred,
      `SubHeadingFont`, §3.6), then the material list (0.65 − that width) × 1; other
      entries: material list 0.65 × 1. The material list is horizontal, style-less and
      hidden until filled.
    - price text 0.2 × 1, `CenterRight`: currency of |price|, "+" prefixed when the price is
      negative (refund; colour `gui.Green`); empty when the price is 0; visible only for item
      prefab entries (swaps) at first — module entries show it on their first update.
    - buy button 0.15 × 1, the button style, disabled.
- **Description overflow**: up to 100 times while the body is taller than its group: remove
  the last wrapped line; if the remaining text has 4 characters or fewer, stop; else the text
  := the remaining text minus its last 4 characters, plus "..."; the tooltip is the full body.

Module entries additionally:

- **Not applicable**: if the module's max level for the main sub's record is 0, or (non-wall
  category) no item of the main sub (including connected subs) is accepted by the category
  for this module: frame, title and body disabled, icon gray, buy disabled for good.
- Buy click → confirmation box (index S5) `Upgrades.PurchasePromptTitle` /
  `Upgrades.PurchasePromptBody` with `[upgradename]` = module name and `[amount]` = the price
  (§3.4, plain integer), `Ok` sound `ConfirmTransaction`; `Ok` → purchase (§3.8).
- Then the entry is updated (§3.7).

### 3.6 Increase text

n = `increaseontooltip` × min(L + 1, max level); if n ≠ 0: the text = n rounded to one
decimal, shortest form, followed by " %" (e.g. "40 %", "-20 %"); gray when L = max level.
(Vanilla: wall health 20 per level, fuel consumption −20, reactor output 3.)

### 3.7 Module entry update

- progress text `upgrades.progressformat` with `[level]` = L and `[maxlevel]`; bar size L /
  max; colour `gui.Green` when L ≥ max else `gui.Orange`.
- price text visible; text = currency of the price (§3.4), or `Upgrade.MaxedUpgrade` when L ≥
  max; increase text updated.
- buy enabled = may manage the campaign (always), L < max, balance ≥ price, and the
  resources for level L + 1 are present (`upgrades.md` §13.2: costs whose `levels` range
  contains **L + 1**, searched on the controlled character and allowed subs, `store.md`).
- material list: L ≥ max → hidden; else rebuilt for level L + 1 (§3.9).

### 3.8 Purchase

1. Refused (console error) when the campaign cannot upgrade (pending switch, index S6), or
   L + 1 > max level.
2. Price as §3.4 with the current L.
3. Resources: with a controlled character, take the resources for level L + 1 (removes the
   items; failure → console error, refused). No controlled character → console error,
   refused.
4. Price < 0 → error logged (analytics), continues.
5. Purchase (index S4); refused → console error (the taken resources are **not** returned —
   quirk; the UI prevents it by the balance check).
6. The upgrade NPC of the start outpost (the first outpost NPC with the upgrade interaction)
   says `Dialog.UpgradePurchased` in the default chat style, at most once per 5 minutes of
   real time (the same timer as swaps).
7. The pending entry for (module, category): level + 1, or a new entry with level 1 (at the
   end of the pending list).
8. "Upgrades changed" → the store refreshes (§7).

The level appears applied (indicators, progress, price of the next level) immediately; the
real change to the submarine happens at the next round start outside outposts
(`upgrades.md` §13.3).

### 3.9 Material costs element

For each applicable resource cost of level L + 1, with at least one matching item prefab
(identifier or tag, `upgrades.md` §13.2; matching prefabs in collection order — the original's
order is per-process random, Abyssal uses content order):

- the list becomes visible; wrapper: vertical layout group 0.25 × 1 of the list content;
  frame 1 × 1, no style, tooltip = the first matching prefab's name;
- enough = the cost's amount ≤ the number of matching items on the controlled character and
  allowed subs;
- icon: the prefab's inventory icon (else its sprite), square by the smallest side, centred,
  fitted, colour = inventory icon colour (else sprite colour), × 0.9 when not enough; not
  focusable;
- count text: the required amount, 0.5 × 0.5 of the icon, `BottomRight`, `Font`, right/bottom
  aligned, shadow, no padding, `TextColorBright` when enough else `gui.Red`;
- several matching prefabs: a slideshow: an index advancing by Δt / 3 per update (wrapping to 0
  past the count) shows prefab floor(index)'s icon, colour and name tooltip.

Vanilla: wall health levels 1–2 need 5 steel, 3–4 five titanium-aluminium alloy, 5–6 five
physicorium.

## 4. Customize sub-tab (item swaps)

### 4.1 Slot list

A carousel list (S7) of 1 × 1.5 of the store column. Categories in name order that have
swappable items on the main sub and are shown on the Customize tab (`ShowInCustomizeTab`); if
none: console error "no categories to show in the Customize tab" and an empty list. For each
category, the **slot items**: items found on the main sub (including connected subs), not
hidden, allowing swaps, with swappable data, carrying one of the category's item tags; one
entry per slot item (list order of the sub's items):

- frame 1 × 0.15, style `UpgradeUIFrame`, selected colour (101, 135, 121, 150), glow on
  select, starts transparent; user data = the item;
- a visible, non-selectable `WeaponSwitchTab` button 0.65 square, `TopRight`, offset (0.04,
  0), with `WeaponSwitchIcon` 0.7, fitted;
- a content frame 0.9 × 0.85 (default frame style) with a vertical layout group (child anchor
  `TopCenter`): slot label 1 × 0.5, `SubHeadingFont` = `weaponslotformat.<swap identifier>`
  (vanilla: `weaponslotformat.largeturret` exists) falling back to `weaponslotformat`, with
  `[number]` = the item's 1-based index among the category's slot items and `[category]` =
  the category name; cut to the space left of the tab button (tooltip = the full text when
  the cut text differs case-insensitively); item name 1 × 0.5 (§4.2).

### 4.2 Slot item name

- Pending swap to a hardpoint (prefab tagged `hardpoint`): `weaponslotempty`, `gui.Orange`.
- Pending swap otherwise: the pending prefab's name, `gui.Orange`.
- No pending swap: the item is a hardpoint → `weaponslotempty`, `TextColorDim`; else the
  item's name, `gui.Green`.

### 4.3 Selecting a slot

Selecting an enabled entry: previews: that item's orange, others white × 0.5. The detail
column gets a frame 1 × 0.4 (default style, user data = the item's prefab), a padded frame
0.93 × 0.9 and a list 1 × 1 (`BottomLeft`, scroll bar always visible); the item becomes the
**open slot**; then the slide-down content:

1. Only the group leader of the item's linked swap group (§1) gets content (other members
   produce nothing).
2. C = the item's pending swap prefab if any, else its prefab. Name with quantity: for a group
   of more than one, the distinct prefabs of the group joined by ", ", each followed by " " +
   `campaignstore.quantity` (`[amount]`) when it occurs more than once; else C's name.
3. **Can uninstall** = may manage the campaign and (a pending swap exists, or C has an
   uninstall replacement); false if the pending swap **is** the item's own uninstall
   replacement (uninstall pending).
4. **Installed entry** (§3.5 builder, 1 × 0.35): C's upgrade preview sprite and package;
   title = `upgrades.pendingitem` (`[itemname]` = C's name) when a swap is pending, else
   `upgrades.installeditem` (`[itemname]` = the name with quantity); body = C's description;
   price 0; user data = the item's (current) prefab; buy button only if it can uninstall, style
   `WeaponUninstallButton`, enabled; no progress bar. Click → confirmation box
   `upgrades.refundprompttitle` with body `upgrades.cancelitemswappromptbody` (pending swap)
   or `upgrades.itemuninstallpromptbody`, `[itemtouninstall]` = C's name; `Ok` → cancel or
   uninstall (§4.4).
5. Divider: style-less frame 1 × 0.1 with a `HorizontalLine` frame 0.8 × 0.5, centred.
6. **Replacement entries**: every item prefab the item can be swapped to (below), except C,
   in prefab collection order (per-process random in the original; Abyssal: content order):
   - purchased = the item's available swaps contain it;
   - price = 0 if purchased or it is the item's own (installed) prefab, else the swap price at
     the current location (§4.6) × the group size;
   - entry: its preview sprite and package, its name and description, the price, user data =
     the prefab, buy button style `WeaponInstallButton` (purchased) or `StoreAddToCrateButton`,
     no progress bar;
   - enabled when may manage the campaign and balance ≥ price; click → confirmation box with
     header `Upgrades.PurchasePromptTitle` when the price > 0, else `confirm`; body
     `upgrades.itemswappromptbody` (purchased) or `upgrades.purchaseitemswappromptbody`, with
     `[itemtoinstall]` = its name and `[amount]` = swap price × group size (the full price
     even when purchased); default `Ok` sound; `Ok` → swap (§4.4).

**Can be swapped to** (replacement r, item X): X is swappable (not hidden, allows swapping,
has swappable data); r is X's own prefab → yes; r's swap data blocks X's submarine type → no;
X's available swaps contain r → yes; plugin hooks may refuse; both have swappable data and r
is **available for swapping** for X's swap identifier: r can be bought (`canbebought`,
default true when its price ≠ 0), its swap identifier equals X's, and if r lists required
factions, the current location's faction, secondary faction or original faction is among
them (or the location has no faction and `None` is listed).

### 4.4 Swap and cancel

**Swap** (X, r): refused (console error) when the campaign cannot upgrade, X is hidden in game,
does not allow swapping, r shares no upgrade category with X (a category whose item tags match
both), or X has no swappable data. r = X's own prefab (or none) → cancel. r blocked by the
sub type → error. Group G = X's linked swap group. Price = 0 if X's available swaps contain r,
else r's swap price × |G|. Purchase (S4); refused → console error, nothing changes.
On success: purchased swap records of G's members are removed; NPC line (§3.8 step 6); for
each member: its own prefab is added to its available swaps; r is added (and the member marked
"purchased new swap") if missing; if the member's prefab ≠ r: pending swap := r and a purchased
swap record is added. Then "upgrades changed".

**Cancel / uninstall** (X): refused (console error) when the campaign cannot upgrade, or X has
no pending swap and its prefab has no uninstall replacement. NPC line. For each member of G:
no pending swap → **uninstall**: the replacement = the item prefab named by X's prefab's
uninstall replacement (missing → console error, stop); pending swap := it, own prefab added
to available swaps, record replaced; pending swap → **cancel**: pending swap cleared, record
removed. **No money is returned** in either case; a purchased replacement stays in the
available swaps (selecting it again later costs 0).

### 4.5 Swap schematic (custom draw)

Item S = (Customize sub-tab: the open slot item, else the hovered entity) or (other sub-tabs:
the hovered entity), if it is an item with swappable data and a schematic sprite:

- S's schematic at (left of the component, vertical centre), origin (0, h/2), scale min(width
  / 2 / sprite w, height / sprite h), colour `gui.Green`;
- target T = the prefab of the detail list entry under the mouse (or the element under the
  mouse if its user data is a prefab), else S's pending swap; if T has a schematic: drawn at
  (right of the component, vertical centre), origin (w, h/2), its own scale by the same rule,
  `gui.Orange`;
- the default sprite of the `GUIButtonToggleRight` style at the centre, scale GUI scale.

### 4.6 Swap price

price(r, l) = trunc(mechanical cost at l of r's swap `price` (negative read as 0) ×
campaign `ShipyardPriceMultiplier`); without a location: the base price × the multiplier.
No crew talent discounts apply (unlike modules and subs).

## 5. Maintenance sub-tab (repairs)

### 5.1 List and costs

A list (not a carousel) 1.2 × 1.5 of the store column, min width 256, no style, scroll bar
hidden, item spacing 8. Built anew whenever this sub-tab is (re)selected or refreshed. Costs
(before adjustment) over **player-type** subs that are the main sub or docked directly to it:

- hull: Σ over their walls and every section of the damage of the section; cost =
  trunc(min(Σ × 0.1, 600));
- items: Σ over their items with a repairable component of (that component's fix duration
  at high skill × (1 − condition / max condition)); cost = trunc(min(Σ × 1.0, 2000));
- lost shuttles: 1000.

Each is then the mechanical cost at the current location (§1).

### 5.2 Repair entry

Frame of absolute size (list width, trunc(96 × GUI scale)), style `UpgradeUIFrame`, selected
colour = its colour; an invisible custom component (update only) reports hover each update
(hovered = the mouse is on some element and on the frame). Content: horizontal layout group
0.9 × 0.85, centred: icon frame square (row height) with the entry's style; text column (0.8 −
icon width) × 1, stretch: title (`SubHeadingFont`, horizontal auto-scale, not focusable) and
the price as currency; button cell 0.2 × 1, child anchor centre: button 0.7 × 0.5, style
`RepairBuyButton`, enabled = balance ≥ price and not disabled. With "disable element" the
frame's enabled state equals the button's rule. Without permission the frame is disabled.

### 5.3 The three entries

| Entry | Title / icon style | Disabled when | Click (enabled) | Confirm body | On `Ok` |
|---|---|---|---|---|---|
| hull | `repairallwalls` / `RepairHullButton` | already bought, no permission, cost ≤ 0 | bought or cost ≤ 0 → disable, stop; affordable → confirm; else disable | `WallRepairs.PurchasePromptBody` (`[amount]`) | if still affordable: purchase, hull repair bought := true, disable, rebuild the sub-tab; else disable |
| items | `repairallitems` / `RepairItemsButton` | bought, no permission, cost ≤ 0 | affordable, not bought, cost > 0 → confirm; else disable | `ItemRepairs.PurchasePromptBody` | if still affordable and not bought: purchase, item repair bought := true, disable, rebuild; else disable |
| shuttles | `replacelostshuttles` / `ReplaceShuttlesButton` | bought, no permission, no sub record, or no subs left behind; disable element | the left-behind sub's docking port is occupied → plain box (empty header) `ReplaceShuttleDockingPortOccupied`, stop; affordable and not bought → confirm; else disable | `ReplaceLostShuttles.PurchasePromptBody` | if still affordable and not bought: purchase, lost shuttles bought := true, disable, rebuild |

All confirmations: header `Upgrades.PurchasePromptTitle`, `Ok` sound `ConfirmTransaction`.
The flags are the campaign's purchased-service flags (`save-format.md` §5.2), consumed at the
next round start (`round-flow.md` §16.4).

**Hover highlights** (each update while hovered/not): hull → walls highlighted (§6.2) while
hovered; items → every item preview except docking ports orange while hovered, else white ×
0.5; shuttles → while hovered, the previews of the left-behind docking ports green (red if
that port is blocked), the others white × 0.5 (nothing changes when not hovered or without a
sub record).

Opening this sub-tab turns off the wall highlight and resets every preview outline to white ×
0.5.

## 6. Submarine preview and item tooltip

### 6.1 Building (preview update)

When the preview has no children, the main sub differs from the drawn sub, or the window size
changed: the session's sub record re-checks its subs left behind (`submarine-format.md`
§3.7); drawn sub := main sub; if any:

1. **Info box**: vertical layout group 0.25 × 0.2 of the main row, `TopRight`, ignoring
   layout, screen offset (0, trunc(16 g)) (the previous one is removed): sub display name
   (`LargeFont`, right-aligned); class `submarineclass.classsuffixformat` with `[type]` =
   `submarineclass.<class>` (1 × 0.15, `Font`, right, tooltip `submarineclass.description`
   + blank line + `submarineclass.<class>.description`); tier `submarinetier.<tier>` (1 ×
   0.15, right, tooltip `submarinetier.description`); description (right-aligned, wrapping,
   top padding 24 × GUI scale).
2. **Points of interest**: the sub's items (including connected subs) that some category
   accepts (no module) or that are swappable in some category, and that the player team may
   interact with; distinct; plus items whose id is among the sub record's left-behind docking
   port ids.
3. The mini-map of the sub with those points (`crew-and-orders.md`, outposts ignored) fills
   the preview; its hull container is the preview's first frame child.
4. **Item previews** (map from item to its marker), for each point with a mini-map element:
   - prefab with an upgrade preview sprite: an image of side trunc(128 × `UpgradePreviewScale`
     × item scale / docked-borders width × hull container width), centred in the element,
     the sprite fitted, selected colour orange, colour white × 0.5, hand cursor, flipped
     vertically when the item's rotation is in (90°, 270°); swappable items add a
     `WeaponSwitchIcon.DropShadow` image 0.8, `TopLeft`, relative offset (−0.2, −0.2), same
     colours, not focusable;
   - otherwise a frame of (item width × scale / docked width × container width, item height
     × scale / docked height × container height), style `ScanLines`, selected orange,
     outline white × 0.5 (thickness 2), colour white × 0.5, hand cursor.
5. **Hull outline**: walls := the sub's walls (with connected subs). For each hull outline
   edge (`submarine-format.md` hull vertices, display units): scale = min(preview w / docked
   w, preview h / docked h) × 0.9; positions (vertex × scale + offset, y mirrored, + preview
   centre) with offset = (sub world position − (docked centre x, docked top − docked height /
   2)) × scale; a quad of half-width 10 px around each edge (for hit tests).
6. Applicable categories (§3.2) and a full refresh (§7).

### 6.2 Drawing

Each hull edge: a 10 px line between the quad's end midpoints, colour `gui.Orange` × 0.6 when
walls are highlighted, else dark cyan × 0.3.

### 6.3 Hover and clicks (preview update)

1. Refresh if flagged (§7).
2. **Enter** with the open confirmation box (S5) still among the message boxes → click its
   first button.
3. Mouse on an item preview: if the hovered entity changes, rebuild the tooltip (§6.4); on a
   primary click while the Upgrades or Customize sub-tab has a list: Customize → smooth-scroll
   the slot list to that item's entry; Upgrades → scroll the category list to the category
   that accepts the item with the **fewest item tags** (first on ties).
4. Else, mouse on the preview (or its first frame) and inside any edge quad: hovered := the
   first wall (tooltip rebuilt on change), hand cursor; a primary click on the Upgrades
   sub-tab scrolls to the wall category with the select sound. Otherwise hovered := none.
5. Tooltip position: screen offset = mouse + (20, 20); if its right edge leaves the screen:
   mouse − (20 + width, −20).

### 6.4 Tooltip content

- Slot number (swappable items): 1-based index among the main sub's items with swappable data
  and the same swap identifier.
- Name: items → the prefab name (wrapped in its package accent colour when not vanilla);
  walls → `upgradecategory.walls`; with a slot number → `weaponslotwithname` (`[number]`,
  `[weaponname]`); with a pending swap → plus a new line `upgrades.pendingitem` with the
  pending prefab's (coloured) name. Name colour `TextColorNormal` for items and vanilla
  structures, else the package accent colour.
- Frame min size (max(name width + trunc(30 g), 250), 150).
- List (max 4 rows of 1 × 0.25, horizontal auto-scale): the entity's stored upgrades in order
  as `upgradeuitooltip.upgradelistelement` (`[upgradename]`, `[level]`); then each pending
  upgrade that applies (an item the category accepts for that module, or a wall with the wall
  category): if a row exists for that module its level becomes stored + pending; else the
  count grows and a row is added while fewer than 4 rows exist. No rows →
  `UpgradeUITooltip.NoUpgradesElement`. "More" = `upgradeuitooltip.moreindicator`
  (`[amount]` = count − 4) when count > 4, else empty.

## 7. Refresh

The store refreshes (flag, processed in the preview update) on: upgrades changed, purchased or
sold cargo changed, money changed, and when opened by an NPC (S1, with a rebuild of the
current sub-tab). Refresh: crew characters re-read; Maintenance → rebuild the sub-tab;
Upgrades → update every module entry in the open detail list (§3.7) and the category list
(§3.2); Customize → rebuild the open slot's slide-down and every slot item name (§4.2); then
(Upgrades, Customize) every image preview shows the pending swap's upgrade preview sprite when
one is pending (and has one), else its prefab's.

## 8. Shipyard and switch terminal

### 8.1 Two screens, one layout

- **Shipyard** (purchase service): created the first time the shipyard tab is selected, in the
  shipyard tab frame; with a **Close** button that hides the overlay. Refreshed on every
  selection with "update subs" and transfer := true.
- **Switch terminal** (switch service): the `outpostterminal` item's GUI (vanilla
  `Content/Map/Outposts/OutpostItems.xml`); selecting the item works only in a campaign
  while the loaded level is a friendly outpost; the screen is created on first selection on
  the canvas, refreshed on every selection the same way, updated while the controlled
  character has the item selected, and removed with the item. No Close button (deselecting
  the item closes it).

Layout (parent P):

- frame 0.75 × 0.7 of P, `TopCenter`, pivot `TopCenter`, relative offset (0, 0.02) (default
  frame style); background: a frame of (frame size − item frame margin), centred, black × 0.9,
  not focusable; content: vertical layout group of (background − 4p) px each way (p = layout
  padding), centred, absolute spacing trunc(1.5 p):
  1. header: text block 1 × 0 (height from text, `LargeFont`): switch → `switchsubmarineheader`;
     shipyard → `outpostshipyard` with `[location]` = the current location's name; a balance
     element (index S2) of 1 × 1.5 of the header, inside the header;
  2. `HorizontalLine` frame 1 × 0.01;
  3. sub area: vertical layout group 1 × 0.4, absolute spacing p, stretch:
     - displays: horizontal layout group 1 × 0.9, absolute spacing p, stretch, 4 displays
       (§8.4) and the selection outline (custom draw, ignoring layout: rectangle outline in
       (112, 149, 129), thickness trunc(p / 2), at the selected display's size and x
       offset);
     - controls: horizontal layout group 1 × 0.1, child anchor `TopCenter`, with the page
       holder (style-less frame 1 × 1.5) (§8.5);
     - no-subs text (shipyard only, when no sub is offered): `shipyardnosubsavailable`,
       `SubHeadingFont`, centred, wrapping, ignoring layout, filling the displays row; the
       displays are hidden then.
  4. info area: horizontal layout group 1 × 0.4, stretch, absolute spacing p: background frame
     1 × 1 colour (8, 13, 19) ignoring layout; preview backdrop image 0.59 × 1, `CenterRight`,
     ignoring layout (the selected sub's preview image, cropped to fill); a default list box 1
     × 1 ignoring layout, not focusable (frame look only); **specs** list 0.39 × 1 (no style,
     no selection, item spacing trunc(5 g), padding (p/2, p, 0, 0)); `VerticalLine` frame 0.02
     × 0.8 at relative offset (0, 0.1); **description** list 0.59 × 1 (no style, padding (p/2,
     1.5p, 1.5p, p/2)) holding one wrapping `Font` text block.
  5. bottom row: horizontal layout group 1 × 0.075, `CenterRight`, child anchor `CenterRight`,
     absolute spacing p (children stack from the right, derived): **Close** (shipyard only)
     0.2 × 1, `Close`, style `GUIButtonFreeScale`; **Purchase** (shipyard only) 0.2 × 1,
     `purchase`; **Confirm** 0.2 × 1: shipyard `purchaseandswitch`, switch
     `switchtosubmarinebutton`; both confirm buttons disabled at first; a transfer frame of the
     remaining relative width (1 − 0.2 per button) holding the **transfer tick box**
     (`transferitems`, `SubHeadingFont`, 0.2 × 1 `CenterRight`, resized to min(content width,
     frame width), hidden) and the **transfer info** text (1 × 1, `CenterRight`, wrapping,
     right-aligned, hidden).

### 8.2 Which subs are offered

- **Switch**: the owned subs, sorted (below); the page is set to the one holding the current
  or pending sub; confirm enabled = a sub is selected and its name differs from the current or
  pending sub's.
- **Shipyard**: the saved submarine list (installed and enabled mods, `campaign-setup.md`
  §2.1) filtered: campaign-compatible (player type, not `Shuttle`, not `HideInMenus`, class
  not undefined), not owned (by name), and **available at the current location**:
  - sold-by-faction set (sub header) not empty → the location must have a faction among it;
    empty → the location type must sell subs sold by any faction
    (`SellSubmarinesSoldByAnyFaction`, default true);
  - with a biome: the sub's tier ≤ the highest tier for (its class, the location type's
    `SubmarineTierLocationType` or else its identifier): plugin hooks first; no
    `<Submarines>` in the biome → 3; else the biome's `maxtier`, overridden by the first
    `<Override>` matching (type and class), else (type, any class), else (no type, class).
- Sort: by price (header `price`), then by name (string comparison), ascending.
- Pages of 4; page count = max(1, ceil(n / 4)); the current page is clamped to it.

**Highest tier for sale** at a location (also shown in the map hover overlay, `01` §6.2) = 0
unless the location has an outpost and one of its suitable outpost generation parameter sets
has an NPC with the shipyard interaction (`outpost-generation.md`); then the biome rule above
(no biome → 3).

### 8.3 Sub price

price(sub, l) = trunc(header price × campaign `ShipyardPriceMultiplier` × l's type
`ShipyardPriceMultiplier` (from `<Store>`, default 1) × (affiliated: 1 − max crew
`ShipyardBuyMultiplierAffiliated`) × (1 − max crew `ShipyardBuyMultiplier`)), floats; the crew
factors only with crew characters; without a location: the header price. **No** reputation
discount. Reputation requirement: header `minreputationtobuy` m ≤ 0 → none; else the location
faction's reputation (0 without a faction) must be ≥ m.

### 8.4 Display (slot)

Each of 4 displays: background frame 0.25 × 1 of the displays row, colour (8, 13, 19), no
style; in it:

- image 0.8 × 1, centred, fitted;
- reputation warning text 0.8 × 0.8, centred, wrapping, `gui.Orange`, hidden;
- middle text 0.8 × 1, centred (missing preview message);
- name 0.95 × 0.1, `TopCenter`, offset (0, p), `SubHeadingFont`, centred;
- fee 1 × 0.1, `BottomCenter`, offset (0, p), `SubHeadingFont`, centred;
- select button 1 × 1, no style;
- preview button 0.12 square by height, `BottomRight`, offset trunc(0.03 × background height)
  both ways, style `ExpandButton`, tooltip `previewsubmarine`, white in all states;
- class text 1 × 0.1, `TopCenter`, offset (p, p + measured height of the name text at
  creation), left-aligned; tier text 0.5 × 0.1, `TopRight`, same offset, right-aligned.

**Refresh** (page, optionally re-reading the list; "transfer := true" when asked): rebuild the
screen if the window size changed (else refresh the balance); re-read the list when asked;
page indicator colours; for slot i the sub at index (page − 1) × 4 + i:

- none: clear image and texts, select button disabled, preview button hidden, warning hidden;
- else: image = its preview image (or the saved sub with the same equality value, else the same
  name, `campaign-setup.md` §4.6); none → middle text `SubPreviewImageNotFound`; select
  button → select it (§8.6); name (limit string to the width minus paddings); class
  `submarineclass.classsuffixformat`/`submarineclass.<class>` with the class tooltip of §6.1;
  tier `submarinetier.<tier>` with its tooltip;
  - not owned: fee = `price` with `[amount]` = currency of the sub price (§8.3); without
    enough reputation: every text block in the display `TextColorDim` (else
    `TextColorNormal`), image gray (else white), warning visible =
    `reputationrequirementforsubpurchase` (`[value]` = m, `[faction]` = the location
    faction's name or the literal `null`);
  - owned: fee = `selectedsub` when it is the current or pending sub, else empty; warning
    hidden;
  - auto-select: switch screen, this is the current or pending sub, and the list was re-read →
    select it (if nothing is selected yet, after 0.05 s so the layout settles); shipyard: if
    nothing is selected, or the selected sub is owned, or this is the selected sub → select it
    (so the first slot of a page is selected);
  - preview button visible → opens the full-screen sub preview (`campaign-setup.md` §4.6,
    out of scope there too).
- Then the no-subs text; no subs → select none; else update the transfer area.

**Keys**: the raw Left/Right arrow keys select the previous/next sub (changing the page if
needed).

### 8.5 Paging

Only with 2 or more pages: a left button (1.15 × 1.15 of the holder, `CenterLeft`, pivot
`CenterRight`, offset (−3p, 0), style `GUIButtonToggleLeft`), page indicators (the
`GUIPageIndicator` style's sprite, size trunc(1.5 × source size × GUI scale), spaced p; the
holder's width = pages × indicator width + p × (pages − 1)); white for the current page, gray
otherwise; a right button (`CenterRight`, pivot `CenterLeft`, offset (−3p, 0),
`GUIButtonToggleRight`). Enabled when a previous/next page exists. Changing page selects none
first, then refreshes without re-reading the list.

### 8.6 Selecting a sub

(In release builds nothing happens when it is already selected.) Specs list cleared; selected
:= it. Owned → confirm = `switchtosubmarinebutton`, click → switch prompt (§8.7). Not owned →
confirm = `purchaseandswitch` → buy prompt (purchase and switch); Purchase = `purchase` → buy
prompt (purchase only). Both enabled = its name ≠ the current or pending sub's. Outline moved
to its display. Backdrop = its preview image (cropped). Specs list = `campaign-setup.md` §4.6
with `Font`, plus a **crush depth** row after cargo capacity: label `CrushDepth`, value
`meterformat` with `[meters]` = the sub's crush depth (`01` §6.4, without caching) with
invariant thousands separators, no decimals. Description text = its description. Selecting
none clears backdrop, description and outline and disables the confirm buttons.

**Transfer area** (after every selection): selected sub = the main sub (by name) → transfer :=
false, tick box hidden, info `switchingbacktocurrentsub` visible only while confirm is
enabled; selected sub = the pending switch → tick box hidden, info
`itemtransferenabledreminder` or `itemtransferdisabledreminder` (by the campaign's flag); else
tick box visible and ticked = transfer, info hidden. None selected → both hidden. The tick box
sets the screen's transfer flag.

### 8.7 Prompts

Transfer text T = blank line + (selected sub is the main sub → `switchingbacktocurrentsub`;
else `itemswillbetransferred` or `itemswontbetransferred` by the flag, a space,
`toggleitemtransferprompt`).

- **Switch**: message box `switchsubmarineheader`, text `switchsubmarinetext`
  (`[submarinename1]` = current or pending sub's display name, `[submarinename2]` = selected)
  + T; buttons `Yes`, `Cancel`. `Yes`: if not transferring and the selected sub is not the main
  sub: the selected sub has no items → extra box `noitemsheader`/`noitemswarning`; else not
  owned and not manually outfitted → `itemtransferheader`/`itemtransferwarning` (falling back
  to `lowfuelheader`/`lowfuelwarning` when missing in the language); else low fuel →
  `lowfuelheader`/`lowfuelwarning`. Extra box buttons `ok`/`cancel` (Escape closes it): `ok`
  → confirm; `cancel` → selected := current or pending, full refresh. No extra box → confirm.
  **Confirm**: switch (§8.8) with the transfer flag; full refresh.
- **Buy** (price = §8.3 at the current location): not affordable → plain box
  `purchasesubmarineheader` / `notenoughmoneyforpurchasetext` (`[currencyname]` = text `credit`
  lower-cased invariantly, `[submarinename]`); not enough reputation → plain box
  `purchasesubmarineheader` / `notenoughreputationforsubpurchase` + new line +
  `reputationrequirementforsubpurchase`. Otherwise:
  - purchase and switch: box `purchaseandswitchsubmarineheader`, text
    `purchaseandswitchsubmarinetext` (`[submarinename1]` = selected, `[amount]` = price as a
    plain integer, `[currencyname]`, `[submarinename2]` = current or pending) + T; `Yes` → the
    same three extra checks (extra box `ok` → confirm; `cancel` closes only); confirm =
    purchase (§8.8) and, if it succeeded, switch; full refresh;
  - purchase only: box `purchasesubmarineheader`, text `purchasesubmarinetext`
    (`[submarinename]`, `[amount]`, `[currencyname]`) + new line + `submarineswitchinstruction`;
    `Yes` → purchase; full refresh.
  - `Yes` click sound `ConfirmTransaction`; `Cancel` closes.

### 8.8 Purchase and switch rules

- **Purchase**: price at the current location; purchase money (S4) — refused → nothing; **then**
  the reputation check (refused → false, the money is already gone; quirk, unreachable through
  the UI which checks first); add to the owned list (by name) if missing.
- **Switch**: add to the owned list if missing, else use the owned record of that name; pending
  switch := it; transfer flag := the given flag. Carried out when saving (index S6).
- While a different sub is pending, upgrades and swaps are refused (S6) and the upgrade NPC
  refuses to open its tab (index S1).

### 8.9 Moving to the new submarine (added 2026-12-22)

Carried out by the save (S6) when another submarine is pending. Without item transfer only the
current submarine and the owned list change. With it:

1. **What moves**: every item of the main sub and of the player subs docked to it that is
   interactable for the player, not hidden, has a pickable component, is not attached to a
   wall, is no wire with a connection, is no door, is not marked `donttransferbetweensubs`,
   is not (at any depth) inside a circuit box or a planter, and is not carried by a character
   or held by a non-interactable or hidden container. An item inside another moving item stays
   inside it; one inside a container that stays leaves it.
2. The old submarine is written without them and marked `noitems`.
3. The new submarine is loaded. Receiving hull: that of its first cargo waypoint, else its
   first dry hull; none → a warning, and the items are lost from both files (Abyssal: the new
   submarine is left as it was and an error is logged).
4. Crates (tag `crate`) are placed at cargo positions of that hull (`initial-supplies.md`
   §5.3) first; they can take the items that follow.
5. Every other item goes into the first container (item list order) of the new submarine that
   is interactable, unbroken, not inside anything, has room, and that the item's **primary**
   preferred containers name, with the condition range of that entry met, `allowtransfershere`
   not false, and, with `transferonlyonepercontainer`, none of its kind inside. None → a crate
   as for store deliveries (`store.md` §5.6), reused or new; no crate → loose at the cargo
   position.
6. The new submarine is written with them, `noitems` false.

## 9. Saving

- Pending upgrades: `upgrademanager` (`save-format.md` §5.13); purchased levels: metadata
  `upgrade.<category>.<module>` (written when applied at round start, `upgrades.md` §13.3).
- Item swaps: on the items of the sub document (`pendingswap`, `availableswaps`,
  purchased-new-swap flag; `submarine-format.md` §3.3), regenerated with the sub document at
  save (`save-format.md` §6.3).
- Repairs: the three purchased flags (`save-format.md` §5.2).
- Owned subs: `ownedsubmarines` and the embedded `.sub` entries (`save-format.md` §5.1, §6);
  the pending switch is carried out at save (S6); quitting without saving loses it.

## 10. Sounds

- `ConfirmTransaction`: `Ok` of module purchase and repair confirmations; `Yes` of sub buy
  prompts. Swap and uninstall confirmations use the default `Select`.
- Carousel lists: `Select` when an element is selected by click or wheel (S7); scrolling to
  the wall category from the preview plays `Select`.
- NPC lines (`Dialog.UpgradePurchased`, `Dialog.CantUpgrade`) are character speech
  (`chat.md`); `PickItemFail` UI sound with the refusal (index S1).
- Money changes: `round-flow.md` §18.1.

## 11. Edge cases

- Module with base `maxlevel` 0: t = L (so the second level costs b × (1 + high/100) from
  L = 1 onwards).
- Displayed level without a metadata key is not capped: buying is still refused above the max
  (§3.8 step 1).
- Switching to a lower-tier sub: stored levels above its max are kept in the metadata but
  shown capped; the price uses the capped level.
- A swap group whose leader is not the selected slot item shows an empty detail list.
- Cancelling a paid swap loses the money (no refund); the replacement stays free later.
- Hull repair with no damage: cost 0 → disabled.
- Negative reputation raises mechanical prices (d < 0) up to × 1.5.
- No subs for sale: no-subs text; the confirm buttons stay disabled.
- `canbebought="false"` replacements (legacy railgun) are offered only if already in the
  item's available swaps or as an uninstall replacement match.

## 12. Worked examples (vanilla data)

### 12.1 Wall health upgrade

`increasewallhealth`: base price 2000, low +0 %, high +400 %, `maxlevel` 6; a tier-2 sub
(max level 4), L = 2, location reputation 50 / 100, mechanical multiplier 1, campaign
multiplier 1, no talents: t = 2/6 = 0.3333; multiplier = lerp(0, 400, 0.3333) = 133.33;
p = 2000 + 2000 × 1.3333 = 4666.67 → trunc 4666; d = 0.5 × 0.5 = 0.25; ceil(0.75 × 4666) =
ceil(3499.5) = 3500; × 1 → **3500 mk**, prompt `[amount]` = 3500. Resources for level 3: five
titanium-aluminium alloy. With reputation −100: d = −0.5, ceil(1.5 × 4666) = 6999. On the
Abyssal preset (shipyard 1.2) at reputation 50: trunc(3500 × 1.2) = 4200.

### 12.2 Fabricator swap

A fabricator swap entry (`<SwappableItem price="3000">`, swap identifier `swapdevice`) at
reputation 20 / 100: d = 0.2 × 0.5 = 0.1; ceil(0.9 × 3000 × 1) = 2700; × 1.0 → 2700 mk;
group of one. Uninstalling it afterwards (replacement `devicehardpoint`) is free and refunds
nothing.

### 12.3 Repairs

Walls with 2500 total section damage: trunc(min(250, 600)) = 250; at reputation 0 → 250 mk.
Items: three pumps at 50 % condition with fix duration 10 s at high skill: 3 × 10 × 0.5 = 15 →
15 mk. Lost shuttles: 1000 → at reputation 60: ceil(0.7 × 1000) = 700.

### 12.4 Submarines

Shipyard at a `city` in the Europan Ridge (base max tier 1, `city` override 2): Typhon (tier
2, price 15000) is offered; at a `mine` there only transport subs up to tier 2 and others up to
tier 1. Typhon on the Normal preset: 15000 mk; on Abyssal (shipyard 1.2): 18000; with a crew
talent `ShipyardBuyMultiplier` 0.1: trunc(18000 × 0.9) = 16200.

## 13. Test plan

- Unit: displayed level with/without metadata and caps; module price (§12.1 and t with
  `maxlevel` 0); increase text formatting; resource level selection (L + 1); purchase order
  (resources before money); swap price and group size; can-be-swapped-to matrix (own prefab,
  purchased, blocked type, faction requirement incl. `None`, `canbebought`); swap/cancel/
  uninstall state changes incl. no refund; repair costs (§12.3) and caps 600/2000; disable
  rules; category enable rules and order; sub availability (biome overrides precedence, sold by
  faction, `SellSubmarinesSoldByAnyFaction` false); sub price (§12.4); buy/switch flows incl.
  extra checks; transfer area states; paging and keyboard selection.
- Layout at 1920 × 1080: upgrade tab columns, carousel entries, module entry; shipyard frame
  and displays.
- Screenshot parity: upgrade tab of the Humpback with the walls category selected; customize
  tab with a turret slot open; maintenance tab; shipyard at a city with two pages.
- Save round trip (index cross-part plan).

## 14. UNVERIFIED

- **U8** On opening the Upgrades sub-tab the carousel's select-top rule selects the first
  enabled category and fills the detail column without a click (derived from S7). Check: open
  the upgrade NPC and look whether a module list is shown at once.
- **U9** Category and module name order uses the display-name comparison of the language;
  check in Russian that the order follows the Russian names (expected: yes).

## Implementation status (Abyssal, 2026-12-22)

Implemented: §1–§8 with the exceptions below, §8.9, §9, §10.

- Rules: `crates/abyssal-world/src/services/refit/` (`mod.rs` levels, prices, materials, repairs, what
  happens at a round start; `swaps.rs` exchanges; `document.rs` their marks and the exchange in the
  submarine's document), `services/shipyard.rs` (offer, price, purchase, switch, crush depth, moving
  the items), `abyssal-sim/src/sim/supplies/transfer.rs` (stowing them),
  `sim/repair/service.rs` (paid repairs).
- Screens: `crates/abyssal-ui/src/screens/upgrade_store/`, `shipyard/`; client:
  `crates/abyssal/src/view/services/upgrades.rs`, `shipyard.rs`.

- Tests: `cargo test -p abyssal-world --lib services`, `cargo test -p abyssal-ui --lib screens::`;
  install (`cargo test -p abyssal --bin abyssal services::tests -- --ignored --nocapture`): what was
  ordered is there after departure and after loading, the crew moves to a new submarine, texts fit in
  three languages at two sizes, and the mineral scanner (`enablemineralscanner`) is sold for scouts
  and transports and refused for attack submarines and those without a class.

Abyssal's own choices: names and prices shrink or are cut with "…" instead of overflowing; the
schematic stands beside the detail list; the submarine's walls and rooms are drawn from its records.

Not done: replacing lost shuttles is always disabled, because Abyssal never leaves a shuttle behind
(`submarine-format.md` §3.7 `location` is not evaluated); the price stats of talents (read as 0);
the full-screen submarine preview (§8.4); the accent colours of content packages; plugin hooks.

## Ledger notes (applied 2026-12-21)

- `ledger/gui.toml`: `…/GUI/UpgradeStore.cs`: `todo` → `studying`, source `reference`, notes
  "Upgrade tab: upgrades, customize (item swaps), maintenance, sub preview, tooltip. (spec:
  docs/specs/campaign-ui/03-upgrades-shipyard.md §2–§7)"; `…/GUI/SubmarineSelection.cs`:
  `todo` → `studying`, notes "Shipyard and switch terminal screens. (spec:
  campaign-ui/03-upgrades-shipyard.md §8)"
- `ledger/gamesession.toml`: `…/SharedSource/GameSession/UpgradeManager.cs`: notes +=
  "Displayed level, purchase order, swap/cancel/uninstall, linked groups. (spec:
  campaign-ui/03-upgrades-shipyard.md §1, §3.8, §4.4)"; `…/ClientSource/GameSession/UpgradeManager.cs`:
  notes += "NPC speech. (spec: campaign-ui/03-upgrades-shipyard.md §3.8)"
- `ledger/items.toml`: `…/SharedSource/Items/ItemPrefab.cs`: notes += "Swappable item data,
  swap price, availability. (spec: campaign-ui/03-upgrades-shipyard.md §4.3, §4.6)";
  `…/ClientSource/Items/Components/Machines/OutpostTerminal.cs`: `todo` → `studying`, notes
  "Switch terminal. (spec: campaign-ui/03-upgrades-shipyard.md §8.1)"
- `ledger/map.toml`: `…/SharedSource/Map/SubmarineInfo.cs`: notes += "Sub price, reputation
  requirement, campaign compatibility. (spec: campaign-ui/03-upgrades-shipyard.md §8.2–§8.3)";
  `…/SharedSource/Map/Levels/Biome.cs`: notes += "Sub tier availability. (spec:
  campaign-ui/03-upgrades-shipyard.md §8.2)"; `…/SharedSource/Map/Map/Location.cs`: notes +=
  "Mechanical and heal cost adjustments, sub availability. (spec: campaign-ui/03 §1, §8.2;
  04 §3)"
- `ledger/upgrades.toml` (where `UpgradePrefab.cs` lives): notes += "Buy price gets the
  displayed level; resources for level + 1. (spec: campaign-ui/03-upgrades-shipyard.md §3.4,
  §3.7)"

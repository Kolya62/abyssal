# Inventory HUD (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the in-game inventory
interface of the controlled character: where the character's slots are on screen and how
they scale, how a slot is drawn (background, icon, indicators, stack count, hotkey
number, highlights), the windows of selected containers and the pop-up sub-inventories of
held or worn containers, drag and drop, double-click quick actions, the equip buttons,
the number-key hotkeys, the tooltips, and which simulation operation of `inventory.md`
each UI action calls.

Not covered: the simulation itself (`inventory.md`, `item-containers.md`), the health
window and its prosthesis slots (only the boundary, §12), the interfaces of other item
components (`interaction.md` §14, future `machine-interfaces.md`; the window frame
placement shared with them is summarised in §4.3), the sub editor and character editor
(editor-only branches are mentioned only where they change shared code paths), the
planter UI (`growables.md` §15), crew command UI (hook).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source and the install's data; nothing here has been compared with the running game yet
(§16 lists the checks).

Related: `inventory.md` (INV), `item-containers.md` (IC), `interaction.md` (INT),
`gui-layout.md` (GL: rect transforms, mouse-on rule, double click, tooltips, nine-slice),
`ui-style.md` (US: style files, fonts, UI scale, named colours), `key-bindings.md` (KB),
`settings.md` (`hudscale`, `inventoryscale`), `character-health.md` (health window hooks),
`game-loop.md` (GLP: tick order), `audio.md`/GL §12 (UI sounds).

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`L/` = `Libraries/` (third-party, reference only).

## Sources

- `C/Items/Inventory.cs` (visual slots, slot drawing, sub-inventories, drag and drop,
  tooltips, mouse-on-inventory, cursor), `C/Items/CharacterInventory.cs` (layouts, slot
  visibility, limb icons, equip buttons, quick actions, hotkeys),
  `C/Items/ItemInventory.cs` (container background), `S/Items/Inventory.cs` (client
  sprite constants, `ItemSlot.ShowEquipButton`, `slotsperrow` hand-over),
  `S/Items/CharacterInventory.cs` (hand slots hidden when empty)
- `C/Items/Components/ItemContainer.cs` (window contents, label, container type, sort and
  merge, slot icons, keep-open rule, contained-state indicator value),
  `C/Items/Components/ItemComponent.cs` (`<GuiFrame>` loading, drag handle,
  `<AlternativeLayout>`), `C/Items/Item.cs` (active HUD layout, overlap prevention call,
  inventory icon colour)
- `C/Characters/CharacterHUD.cs` (when the inventory is updated and drawn, layout
  choice, lock), `C/GUI/HUDLayoutSettings.cs` (HUD areas), `C/GUI/GUI.cs` (scales,
  overlap prevention, draw order, mouse-on with inventory), `C/GUI/GUIStyle.cs` (named
  styles, item frame margins), `C/GUI/GUIComponent.cs` (tooltip at a rectangle),
  `C/GUI/RectTransform.cs` (anchor moves), `C/PlayerInput.cs` (button semantics)
- `C/Characters/Health/CharacterHealth.cs` (health-interface slot positions, item drop
  on the health window), `C/Characters/Health/HealingCooldownClient.cs`
- `C/Items/Components/Quality.cs`, `C/Items/Components/Wearable.cs`,
  `C/Items/Components/GeneticMaterial.cs` (tooltip additions),
  `C/Items/Components/Holdable/Sprayer.cs`, `C/Items/Components/SwappableProsthetic.cs`
  (inventory hotkey tooltip lines), `C/Items/ItemPrefab.cs` (skill requirement hints,
  inventory icon, prefab tooltip with wearable lists), `S/Items/ItemPrefab.cs` (tooltip
  and condition bar attributes)
- Equipment lines (§9.4): `S/Items/Components/Wearable.cs` (damage, skill and stat
  children, pressure protection), `S/Characters/Health/DamageModifier.cs`,
  `S/Characters/Health/Afflictions/AfflictionPrefab.cs` (name), `S/Items/Item.cs`
  (first component of a type), `S/Map/MapEntityPrefab.cs` (description key),
  `L/BarotraumaLibs/BarotraumaCore/Utils/Identifier.cs` (comma lists, hashing),
  `L/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (nearly-equal test); install:
  `Content/Afflictions.xml` (identifiers and types), the `AfflictionName.*`,
  `afflictiontype.*`, `SkillName.*`, `EntityName.*`, `EntityDescription.*` texts,
  `Content/Items/Diving/divinggear.xml`, `Content/Items/Jobgear/**` (worked examples
  §9.4.8)
- `S/Plugins/Services/HookDelegates.cs` (DLC plugin hooks into slot drawing and tooltips)
- `S/Items/ContainerTagPrefab.cs` (container type text, tooltip, tag edit permission),
  `S/Items/Components/ItemContainer.cs` (`showcontainertype` default),
  `S/Map/Hull.cs` (room name, only to confirm it is not used by item windows)
- `L/XNATypes/Rectangle.cs`, `L/XNATypes/Vector2.cs` (integer rectangle semantics:
  inflate, centre, contains, truncating point conversion; MIT, reference only here)
- Install data: `Content/UI/style.xml` (styles and fonts listed in §13.2),
  `Content/UI/InventoryUIAtlas.png`, `MainIconsAtlas.png`, `CommandUIAtlas.png`,
  `ContainerIndicators.png`, `InnerGlow.png`, `OuterGlow.png`, `UIAtlasGeneral.png`
  (sprites), `Content/Characters/Human/Human.xml` (`<inventory>`), item XML under
  `Content/Items/**` (`<ItemContainer>` UI attributes, `<GuiFrame>`, `<SlotIcon>`),
  `Content/ContainerTags.xml` and the `tagname.*`, `tagdescription.*`,
  `containertype.two`, `containertype.multiple` texts, `Content/Submarines/*.sub`
  (instance tags of cabinets), `Content/Fonts/Exo2-Bold.ttf`, `Exo2-SemiBold.otf`
  (metrics); shipped `Barotrauma.dll` and the Home & Harbor client plugin (string
  literals only, to confirm there is no room label).

## 1. Terms, state and scales

### 1.1 Visual slot

Every inventory that is shown owns one **visual slot** per slot index:

| field | meaning |
|---|---|
| rect | the drawn square (integer rectangle, x, y, width, height) |
| interact rect | the hit area for the mouse (larger than rect, §2.9, §3.1) |
| draw offset | 2-D offset added to rect and interact rect when drawing and hit-testing; only sub-inventory slots animate it (§3.3) |
| state | none / hover (set every frame by the slot update, §8.3) |
| highlight | a fading colour flash: colour, fade-in time, fade-out time, scale-up amount (default 0.5), and a timer 1 → 0 over the flash (§5.8) |
| key index | quick-use number key index, −1 = none (§8.8) |
| sub-inventory direction | +1 (pop-ups open downwards) or −1 (upwards); −1 by default |
| equip button state | none / hover / pressed (§6.4) |
| equip button tooltip | text for the equip button (§6.4) |
| moving | when set, the equip button rect is off-screen at (−1000, 0, 0, 0) (vanilla never sets it in game; editor hook) |

A visual slot also has a "colour" field filled with white × 0.2 (`Any`) or × 0.4
(others) that no drawing code reads (derived; Abyssal may omit it).

### 1.2 Global UI state (one per client)

- **Selected slot**: the slot under the mouse, as a reference: parent inventory, slot
  index, visual slot, the item it showed when selected, "is a sub-inventory slot", and
  the sub-inventory it opens (if any). It also caches the tooltip (§9). It reads as
  "none" when the parent inventory's owner is gone or removed.
- **Dragged items**: an ordered list of items; **dragging slot**: the visual slot they
  were taken from; **dragged inventory**: a movable sub-inventory window being moved
  (§3.5).
- **Double-clicked items**: an ordered list, filled by a slot update and consumed by the
  next character inventory update (§8.6).
- **Open sub-inventories**: a set of slot references whose sub-inventory is shown
  (§3.2, §8.9).
- **Slot icon tooltip**: a text set while the mouse is on a side icon (§5.6), cleared
  after the tooltips are drawn (§7).
- **Available contextual order**: (item, order identifier), set while the mouse is on a
  side icon that offers an order (§5.6).
- Per item inventory: **open state** (0…1, the pop-up animation), **hide timer**,
  **background frame** (rectangle), **movable frame rect**, saved and original positions
  (§3.5). Per character inventory: current **layout** (§2.3).

### 1.3 Scales and conventions

All from US §3 (W×H = back-buffer size):

- **inventory scale** `u` = (W/1920 + H/1080)/2.5 × `inventoryscale` (0.8 at 1920×1080
  with the default setting);
- **GUI scale** `g` (HUD scale) = (UI width/1920 + H/1080)/2 × `hudscale`;
- **sliced-sprite scale** (US §3);
- **aspect adjustment** `a` = 1 when W/H ≥ 1.4, else 1 − (1.4 − W/H) (e.g. 0.85 at
  1280×1024);
- **ultrawide** = W/H > 2.3; **HUD scaled** = `hudscale` > 1 or `inventoryscale` > 1;
- `int(x)` = truncation toward zero (all float → integer conversions below truncate
  unless stated otherwise); integer division truncates toward zero;
- rectangles are integer (x, y, w, h); "inflate (dx, dy)" moves x, y by −dx, −dy and
  grows w, h by 2dx, 2dy (float amounts are truncated first); "contains" is half-open
  (x ≤ px < x + w); centre = (x + w div 2, y + h div 2); a union is the bounding box;
  a 2-D float point converts to integers per component by truncation.
- All screen coordinates have the origin at the top-left, y down.

## 2. Character inventory layout

### 2.1 Slot size and spacing

- Slot background sprite **S**: `Content/UI/InventoryUIAtlas.png`, source rectangle
  (10, 6, 119, 120); its logical size is the source size × 0.575 = (68.425, 69.0).
- Character slot rect size = (int(68.425 × u × a), int(69.0 × u × a)) (computed as
  sprite size × (u × a)); the layout uses **slot size** = the same product evaluated as
  (sprite size × u) × a, truncated per component (identical in practice; Abyssal must use
  one evaluation per call site as written to stay bit-exact).
- A slot holding an item with an `ItemContainer` that has a top or bottom sprite
  (`<topsprite>`, `<bottomsprite>`; no vanilla item has them) is widened to at least
  int(sprite width × u).
- **spacing** = int(5 × g).
- **indicator height** `ih` = int(15 × u).
- **equip indicator height** `eh` = 16 × u (float; sprite height 16, §6.4).
- **bottom offset** = slot height + 2 × spacing + ih.
- **upper row y** (non-default layouts) = H − 2 × (bottom offset + spacing) − int(eh).

### 2.2 Slot groups

- **Personal slots**: types `Card`, `Bag`, `Headset`, `InnerClothes`, `OuterClothes`,
  `Head`.
- **Hand slots**: `RightHand`, `LeftHand`. They are hidden while empty (INV §6.1).
- **Health-interface slots**: `HealthInterface` and the four prosthetic types (INV
  §6.1). They are never drawn by the character inventory itself (§12).
- **Normal slots**: everything else that is not personal and not health-interface
  (hand slots and `Any`).

### 2.3 Which layout is used

| layout | used for |
|---|---|
| **Default** | the controlled character's own inventory when no health window is open and no character is selected (grabbed) |
| **Right** | the controlled character's own inventory while a health window is open or a character is selected |
| **Left** | the selected (grabbed) character's inventory, when it is accessible to the controlled character (INV §6.13) |
| **Center** | defined but never selected in 1.15.40.0 (dead; §2.7) |

The layout is assigned while drawing the HUD, **after** the inventory was drawn for that
frame (CharacterHUD draw, §7): the first frame after a change still shows the old
positions. Assigning a different layout recomputes the slot positions at once (§2.4–§2.8);
assigning the same layout does nothing.

Positions are otherwise recomputed only when the resolution, `u` or `g` changes (checked
when the inventory is drawn; the slots are rebuilt and the current layout re-applied), or
when the health window's slot container changes size (§12). In particular the Right and
Left layouts, which depend on which slots are hidden (§2.10), are **not** recomputed when
a slot becomes hidden or visible later (derived quirk; reproduce).

Every position computation ends by rebuilding the visual slots (§2.9) and, for Default,
storing the **inventory top** y = (first slot's equip button rect y) − int(15 × g) in the
HUD areas (§2.11); for other layouts all draw offsets are reset to zero.

### 2.4 Default layout

Let P = number of personal slots, N = number of normal slots (both counted over slot
types, hidden or not), pitch = slot width + spacing, y = H − bottom offset.

1. x₀ = W div 2 − (N × pitch) div 2.
2. personal x = (bottom-right info area x, §2.11) − slot width − spacing.
3. If x₀ + N × pitch > personal x − P × pitch, x₀ moves left by the difference (the
   normal row never runs into the personal row).
4. Walk the slots by index. A personal slot is placed at (personal x, y) and personal x
   decreases by pitch (so personal slots are laid out right to left in index order). Any
   other slot — normal **and health-interface** — is placed at (x, y) and x increases by
   pitch (health-interface positions are then overwritten by §2.8).
5. The personal area = union of the personal slot rectangles (position, slot size).

Vanilla human (INV §6.1 order) therefore shows, left to right: left hand, right hand,
the ten `Any` slots, gap, then `Bag`, `OuterClothes`, `InnerClothes`, `Head`, `Headset`,
`Card` (the ID card next to the portrait). Hand slots keep their place while hidden, so
the general slots never shift.

### 2.5 Right layout

1. x = right edge of the lower inventory area (§2.11). For every slot that is visible,
   not health-interface, not a hand and not personal: x −= pitch (pitch uses the visual
   slot's current rect width).
2. Remember this x as *lower x*; hand x = lower x; personal x = lower-area right edge −
   slot width − spacing.
3. Walk the slots by index: a hand slot goes to (hand x, upper row y) and hand x
   advances by pitch (hidden or not). Otherwise skip hidden and health-interface slots; a
   personal slot goes to (personal x, upper row y) and personal x decreases by pitch; any
   other to (x, y) with x advancing by pitch.
4. Hidden non-hand, non-health slots are stacked leftwards from *lower x* on the bottom
   row (x −= pitch, then place).

### 2.6 Left layout

1. x = left edge of the lower inventory area; if not ultrawide and HUD scaled, x −=
   (chat box width − 100). Personal x = x.
2. Walk by index, skipping hidden, health-interface and hand slots: personal → (personal
   x, upper row y), personal x += pitch; others → (x, y), x += pitch.
3. hand x = x − (slot 0's rect width) − spacing. Walk again: `RightHand` → (hand x, upper
   row y), `LeftHand` → (hand x − slot 0 width − spacing, upper row y); hidden non-hand,
   non-health slots → (x, y), x += pitch.

### 2.7 Center layout (unused)

Five columns centred on the screen, starting half way up minus two slot heights; card,
headset and inner clothes in the first row, the rest in rows of five; row step = slot
height + spacing + ih + equip button height. When drawn it adds a black × 0.8 background
(union of visible slots inflated (10, 30), moved up 25) with the character's name. Never
selected in 1.15.40.0; Abyssal need not implement it (not reachable).

### 2.8 Health-interface slots (boundary)

If the character uses a health window (`usehealthwindow`, `character-health.md` §2.1):
for each health-interface slot, the health window supplies a position for prosthetic
slots (centred under the limb's highlight area: x = limb area centre x − slot width div 2,
y = limb area bottom − 1.5 × slot height); a slot with no position (the
`HealthInterface` slot itself, or a missing limb) is stacked downwards from the top-left
of the health window's slot container, one slot height + spacing apart. Drawing and input
of these slots belong to the health window (§12).

### 2.9 Derived rectangles

For each character slot after positioning:

- **rect** = (position, slot rect size of §2.1);
- **interact rect** = rect inflated by (5, 5) pixels (not scaled);
- **sub-inventory direction** = sign(H div 2 − rect centre y) (−1 for the bottom rows);
- **equip button rect** (computed on demand): left = rect x; y = int(rect centre y +
  dir × (rect height div 2 + 15 × u) − eh/2); width = rect width; height = int(eh); plus
  the draw offset (truncated). For dir = −1 the button sits above the slot.
- **quick-use key index** (§8.8) is assigned when the slots are rebuilt.

### 2.10 Slot visibility

A character slot is hidden when any of these holds (first match):

1. the slot is disabled (editor hook), or it is a hand slot and empty;
2. health-interface slot: the character is dead and the slot is empty; or no health
   window is open, or the open one belongs to another character; or there is no
   controlled character; or the prosthesis overlay of that health window is off; or the
   controlled character may not use the prosthesis interface of this character
   (`character-health.md` hook);
3. Default layout: a personal slot whose rect centre (plus draw offset) lies outside the
   personal area (never true in game: personal slots never move; vestigial);
4. a `RightHand` slot whose item is also in a `LeftHand` slot (two-handed item: only the
   left hand slot is shown);
5. a non-`Any`, non-health-interface slot whose item is also in an `Any` slot (a tool
   held from a general slot shows only in its general slot, INV §6.4 "consequences");
6. sub editor in wiring mode: every slot except `Any` and hands (editor only).

### 2.11 HUD areas used by the inventory

From the HUD layout (rebuilt on resolution change and whenever the inventory top changes):

- padding `p` = int(11 × g);
- bottom-right info area = (W − 2p − int(142 g), H − 2p − int(98 g), int(142 g),
  int(98 g)) (the portrait box; clicking it opens the own health window, §12);
- chat box = (p, H − p − ch, int(475 × g × a), ch) with ch = int(max(0.25 H, 150));
- inventory top = (Default layout, §2.3) — initially H − 30 until the first Default
  layout is computed;
- lower inventory area = (chat right + 7p, inventory top, W − 9p − chat width, H −
  inventory top);
- item HUD area = (0, top button area bottom, W, H − top button area bottom − lower
  inventory area height), top button area = (p, p, W − 2p, int(50 g)): container windows
  are clamped into it (§4.3).

### 2.12 When the character inventory is shown and used

- **Drawn** (own inventory): during the HUD draw if the character's stun ≤ 0.1, it is not
  dead, and the inventory "should be drawn": it exists and the character is not removed;
  the campaign interface (map/store/etc.) is not open, the screen is not faded to black
  (conversation/scripted fade), and the character is not knocked down, and it does not
  use a controller whose `hidehud` is set (unless in an editor). The selected character's
  inventory is drawn (after the own one) when the controlled character is not
  incapacitated, has stun ≤ 0, can interact (`caninteract` param), and that inventory is
  accessible to it (INV §6.13), with its lock cleared.
- **Lock flag written by the HUD**: every draw, the own character inventory's *locked*
  flag (INV §11) is set to "locked" below, and the selected character's to false. This is
  client-only state, but client-side quick actions and drop checks read it (INV §12.3
  "parent locked").
- **Updated** (input) during the character's HUD update when the character is not
  incapacitated, its stun ≤ 0 and the campaign interface is closed, and the inventory is
  not **locked**. Locked = the character does not allow input, both hands are disabled
  (handcuffed or lost), the campaign interface is open, or the HUD is locked by the
  character (`interaction.md` controller `HideHUD` hook). A locked inventory clears the
  selected slot and closes all sub-inventories; it is still drawn, greyed (§6.5). With the
  HUD disabled entirely (debug), only the number keys work (§8.8).
- An inventory that is accessible neither when alive nor by its owner, of a living
  character, is neither drawn nor updated (monsters).
- **No show/hide toggle exists** for the character inventory in 1.15.40.0: the
  `ToggleInventory` binding (KB §2, default `Q`) is read only by the sub editor (entity
  menu), and the "hide HUD" flag consulted by the inventory code (a 0.1 s self-expiring
  flag) is never set by any vanilla code. The inventory is always visible under the rules
  above. Abyssal must not add a toggle to the vanilla look (an optional extra would be an
  Abyssal setting, outside this spec).

### 2.13 Resolution and scale changes

On resolution, `u` or `g` change: character slots are rebuilt and re-laid out (checked
at each draw); item inventories rebuild when their rect transform's rect changes (§3.1)
or on their next update with a different sub-inventory flag; container windows with a
`<GuiFrame>` are rebuilt (§4.2); movable sub-inventory windows reset their saved position
(§3.5).

## 3. Item inventory layout

### 3.1 Grid (container windows and the first build of every item inventory)

Built when first needed and when the target rect changes. `rows` = ⌈capacity /
slots-per-row⌉, `columns` = min(slots-per-row, capacity); slots-per-row comes from the
container's `slotsperrow` (IC §2.1, default 5; values < 1 become 1).

- spacing = (5u, 5u + ih) (float); slot size = (60u, 60u); padding = (left 5u, top
  5u + ih, right 5u, bottom 5u).
- area = (columns × 60u + (columns − 1) × 5u + 10u, rows × 60u + (rows − 1) ×
  (5u + ih) + 5u + ih + 5u).
- Without a target rect (no `<GuiFrame>`): the area is centred on the screen; centre =
  screen centre; top-left = centre − area/2.
- With a target rect (the window's inventory area, §4.2): scale = (target width / area
  width, target height / area height) (**non-uniform**); spacing, slot size and padding
  are multiplied per axis; centre = target centre; top-left = target top-left + (left
  padding, top padding).
- Slot i: row = i div slots-per-row; slots in this row n = min(slots-per-row, capacity −
  row × slots-per-row); column = i − row × slots-per-row; row width = int(slot width × n +
  spacing x × (n − 1)); x = int(centre x) − row width div 2 + int((slot width + spacing x)
  × column); y = int(top-left y + (slot height + spacing y) × row). Rect = (x, y,
  int(slot width), int(slot height)) — the size is truncated once from the scaled float
  size. Each row (including a short last row) is centred.
- Interact rect = (int(x − spacing x/2 − 1), int(y − spacing y/2 − 1), int(w + spacing x
  + 2), int(h + spacing y + 2)) (from the pre-squaring rect).
- The rect is then made square by shrinking the longer side: if w > h, inflate by ((h −
  w) div 2, 0), else by (0, (w − h) div 2) (negative halves truncate toward zero).
- Item inventory slots keep sub-inventory direction −1 (indicators below, equip button
  rect above).
- Background frame = union of all slot rects (with draw offsets) grown by the padding
  (left/top/right/bottom, each truncated).

### 3.2 Sub-inventories opening in place

A sub-inventory is the item inventory of a container that sits in a slot of another
inventory (character or item). It is laid out relative to that slot every frame while
open:

- skipped if the slot is empty, the item has no `ItemContainer`, the container does not
  draw its inventory (`drawinventory="false"`) or the inventory is drawn as part of
  another component's UI (*draw when equipped* hook, e.g. equippable fabricators);
- the sub-inventory's visual slots are created by §3.1 the first time;
- spacing = (10u, (10 + 16) × u × a);
- columns = clamp(⌊√capacity⌋, 1, `slotsperrow`); while (capacity div columns) ×
  (parent slot height + spacing y) > H/2: columns += 1;
- width = int(parent slot width × columns + spacing x × (columns − 1));
- start x = parent rect centre x − int(width/2);
- start y = dir < 0: parent equip button rect y − parent slot height − int(35u);
  dir > 0: parent equip button rect bottom + int(10u);
- movable windows offset start x/y by (saved position − original position) (§3.5);
- total height T = (capacity div columns) × (parent slot height + spacing y) (float;
  note the integer division: a partial last row does not count);
- edge padding e = int(20u): start x = max(start x, e); start x −= max(start x + width −
  W + e, 0); start y = max(start y, int(T) − e div 2); start y −= max(start y − H + 2e +
  (movable ? int(40u) : 0), 0);
- slots are placed in rows from (start x, start y): each slot rect has the **parent's**
  slot size; the stored rect y is shifted by int(T) × (−dir) and the **draw offset**
  animates from (0, −50 × dir) to (0, T × dir) (smooth-step of the open state), so that
  fully open the slot is drawn at its row position; after every `columns` slots x returns
  to start x and y moves by (slot height + int(spacing y)) × dir (rows grow away from the
  parent: upwards for bottom-row slots); within a row x = previous rect right +
  int(spacing x);
- each sub slot's interact rect = (int(x − spacing x/2 − 1), int(y − spacing y/2 − 1),
  int(w + spacing x + 2), int(h + spacing y + 2)) of its stored rect; hit tests add the
  draw offset;
- movable windows: the movable frame rect's x/y are set to (last computed x − int(spacing
  x), last computed y + int(spacing y)) (its size comes from §3.5);
- the parent slot's state is forced to hover while its sub-inventory is open;
- the sub-inventory then runs its own slot update as a sub-inventory (§8.3). Slot input
  inside a sub-inventory is processed only when the open state is ≥ 0.99 or < 0.01
  (not while animating).

### 3.3 Open, close and hover area

- **Open state** per sub-inventory: rises by 8/s while its hide timer ≥ 0.5, falls by
  5/s otherwise; clamped to 0…1. Kept-open equipped containers are set to 1 when opened
  (no animation).
- **Hover area** of an open sub-inventory: if (the sub-inventory has a movable handle
  (§3.5), its container is kept open while equipped by the controlled character (hover
  not available), it is not the case that the parent is the controlled character's
  inventory and the item is not equipped, and the parent is not a character inventory in
  a non-Default layout) or the sub editor hides the character inventory: the background frame (plus the slot's
  draw offset) united with the movable frame rect; otherwise the parent slot rect (plus
  offset) united with its equip button rect. Then united with every sub slot's interact
  rect (plus offset). For dir > 0 the top is cut down to the parent slot's top. Finally
  inflated by int(10u) on all sides.
- The open/close bookkeeping is in §8.9.

### 3.4 Clipping while animating

When the sub-inventory is not a moved window, it is drawn with a scissor that keeps it on
the far side of its parent slot: dir > 0 → only y ≥ parent rect bottom; dir < 0 → only
y < parent rect top (full screen width). So the pop-up slides out from behind the slot.
(The scissor decision reads a "can move" flag that belongs to the parent inventory and was
set by the last sub-inventory it laid out; with two open sub-inventories of the same
parent the flag of the later one applies to both — derived quirk, only visible with two
movable windows.)

### 3.5 Movable sub-inventory windows

Containers with `movableframe="true"` and `keepopenwhenequipped="true"` (vanilla: toolbox,
metal/secure/explosive/chemical/medic/clown crates, magnetic suspension crate, seed bag,
PvP weapon drop; the duffel bag has `movableframe` but not keep-open, so it never moves):
while kept open (§8.9) — and, when the parent is a character inventory, in its Default
layout — after the first frame the window is drawn with a **handle bar** above it and can
be dragged:

- the first draw queues a placement; on the next draw the **parent** inventory rebuilds
  its visual slots (side effect, positions unchanged) and the handle bar = (background
  frame x, background frame y − int(40u), background frame width, int(40u)); original
  and saved positions = its centre; from then on the layout (§3.2) moves the bar's x/y
  with the window;
- a handle press (primary down) with no inventory being dragged starts dragging this
  inventory (any item drag is cancelled); while dragging, saved position = mouse; release
  ends it; a secondary click on the bar resets saved = original;
- resolution / scale change (or an empty bar) → saved = original and the placement is
  queued again;
- drawn: bar filled with (60, 60, 60) (× 0.7 while another window is being dragged;
  lerped 25 % towards black while the primary button is held over it, towards white when
  hovered), the `GUIDragIndicator` sprite at the bar's left, scale 1.25u, vertically
  centred;
- while moved, the open state and hide timer stay at 1 (always open).

## 4. Container windows (selected items)

### 4.1 Which containers show a window

The selected item's active interface components are chosen by INT §14.2. For an
`ItemContainer` the window is visible when the container draws its inventory and the
item is not in the selecting character's own inventory (unless *draw when equipped*). If
the selected item is in the character's own inventory, the selection is dropped (a
container in the own inventory is never "selected"; it opens as a sub-inventory). Nothing
is updated if the item is not interactable by the character.

### 4.2 Window contents

**Without `<GuiFrame>`**: a full-screen, non-focusable frame; the inventory lays itself
out centred on the screen (§3.1 without target) and draws a black × 0.8 background frame.

**With `<GuiFrame>`** (vanilla cabinets, racks, lockers…): the frame comes from the rect
transform attributes and `style` (vanilla `ItemUI`; INT §14.1, GL §11.4). Inside:

1. **content** = frame size − item frame margin, centred, offset (0, int(3 × sliced
   scale)). Item frame margin = (int(50 s), int(56 s)) with s = sliced-sprite scale,
   capped by the `ItemUI` style sprite's border sizes (left + right slice widths, top +
   bottom slice heights). Vanilla `ItemUI`: borders 26 + 27 and 31 + 28 → margin (50, 56)
   at s = 1.
2. **label**: text block, full content width, height from text, top-left, font
   `SubHeadingFont`, wrapping. Text: `uilabel` empty → no text; `uilabel` set → text
   `UILabel.<value>`, falling back to the text with that tag; absent → the item's name.
3. **container type** line under the label (font `SmallFont`, colour `TextColorDim`,
   wrapping) when `showcontainertype` (IC §2.1: default capacity ≥ 8) and the label is not
   empty; text and tooltip from the container tag prefabs (container-tag hook: one tag →
   its description; several → each tag name dimmed followed by its description). Exact
   rules, vanilla texts and geometry: §4.5. (This line is what players read as "the room
   the cabinet is in"; no window shows a hull name, §4.5.)
4. If the longest word of the label or the type line is wider than the available text
   width, the frame is widened (raising max size if needed) so it fits on one line.
5. **buttons** (only when the inventory has more than one slot), right-aligned in a row
   at the top: sort (style `SortItemsButton`, tooltip `SortItemsAlphabetically`) if
   `showsortbutton`; merge (`MergeStacksButton`, `MergeItemStacks`) if `showmergebutton`;
   edit container tags (`EditContainerTagsButton`, `containertags.edit`) if
   `showcontainertype` and the local player may change the tags. Button size = item frame
   top-bar height = min(`ItemUI` top slice height, int(28 s)); row height = size − 2 ×
   (size div 6), offset down by size div 6, spacing (size div 4) div 2. If the label fits
   on one line beside the buttons (and the type line's longest word too), the label is
   limited to the width left of the buttons; otherwise it is moved below the buttons.
6. **inventory area**: bottom-centred, full width, height fraction = max(1 − label area,
   0.5) where label area = label height fraction + label offset fraction + type line
   height fraction. If the label area exceeds half the content, the frame grows taller so
   that the inventory keeps half of it. The inventory grid (§3.1) is laid out in this
   area; no black background is drawn (the frame style provides it).
7. When the item's tags or the tag-edit permission change, the window is rebuilt and the
   active HUD layout reapplied (§4.3).

### 4.3 Placement

The window does not follow the item or the character on screen: its position comes from
the `<GuiFrame>` rect transform (anchor/pivot/offsets relative to the screen; vanilla
containers use `anchor="Center"`), the saved `guiframeoffset` (INT §14.3), and the active
HUD layout of the selected item, run whenever the set of active interface components
changes (or on resolution change, ignoring locks):

1. frames of components with `allowuioverlap`, locked frames (`lockguiframeposition`) and
   frames covering ≥ 90 % of the screen in both directions are only clamped into the
   screen; the others get their saved offset and are moved;
2. *disallowed areas* in the game screen: the crew list area and the chat box extended
   50 × g to the left;
3. overlap prevention, clamp area = item HUD area (§2.11): sort the frames by width +
   height descending; first push each inside the clamp area; then up to 100 rounds: for
   every overlapping pair, move both 10 px apart along the normalised centre difference
   (an exact tie uses (1, 0) plus a small random vector from the unsynced RNG); a
   direction whose x is more than 8 × its y moves horizontally only (and vice versa);
   moves are clamped so that frames stay in the clamp area; a frame overlapping a
   disallowed area moves away from it the same way (random unit vector on a tie);
4. frames linked to another component's frame (`linkuitocomponent`) copy its offset;
5. with several active frames, components with an `<AlternativeLayout>` use it.

Frames with `draggable` (default true) get a drag handle covering the frame, limited to
the item HUD area, with a `GUIDragIndicatorHorizontal` icon at the top (height = margin y
div 4); a drop that would put the icon over another active frame is refused (the frame
flashes). The new offset is sent to the server when the button is released (property
`GuiFrameOffset`). These rules are shared with all machine interfaces; the full
specification belongs to `machine-interfaces.md`.

### 4.4 Sort and merge (client actions, then one inventory network event)

- **Sort**: take every non-empty slot's stack out (silently: no network event, no
  transform change), order the stacks by the first item's name, then larger stacks first,
  then more contained items first; put each stack into the first empty slot that can take
  its first item (INV §4.4, no swap, no combine, no user, no event), falling back to the
  automatic put, falling back to dropping the item. If no empty slot is found the whole
  stack is dropped. Then one inventory state event (INV §13).
- **Merge**: from the last slot down, move the stack into the first earlier non-empty slot
  that can take its first item (put at slot, no swap, no combine, no user, no event); then
  one inventory state event.

### 4.5 Container type line (and why there is no room name)

**No window shows the hull (room) name.** In 1.15.40.0 neither container windows,
sub-inventories nor machine frames show the name of the hull the item is in. Checked: the
reference client (no inventory, item component or GUI code reads the item's hull name for a
window), the string literals of the shipped `Barotrauma.dll` (the only room-name keys are
the hull naming ones, `[roomname]` message variables and `MiniMapRoom`), and the Home &
Harbor client plugin (no room or hull name texts). Hull display names appear only in the
status monitor's hover header, chat order/report messages, bot dialogue and the cargo
delivery notification; those belong to their own specs. Do not add a room label to the
vanilla view.

What players read as a room name is the **container type line**: vanilla submarines tag
each cabinet with the kind of storage it is for, by the room it serves (`engcab`,
`reactorcab`, `crewcab`, …), and the English tag names read like room names ("Engineering
cabinet", "Reactor cabinet", "Crew quarters cabinet"). The line depends only on the item's
tags, never on its position: moving a cabinet to another room changes nothing.

**Which windows.** Only `ItemContainer` windows built from a `<GuiFrame>` (§4.2) with
`showcontainertype` true (IC §2.1: absent → capacity ≥ 8) and a non-empty label. Never in
sub-inventories (§3: no label), containers without `<GuiFrame>`, or machine frames: the
fabricator, medical fabricator and deconstructor containers have no `<GuiFrame>` and
capacity < 8 and are drawn inside the machine's own frame, whose title is the item's
prefab name (`fabricators.md` §8–§9); other machine frames have no container label at all
(`machine-interfaces.md` §2). Vanilla cabinets with the line: `steelcabinet` (35 slots),
`medcabinet` (35), `mediumsteelcabinet`, `mediumwindowedsteelcabinet`,
`securesteelcabinet`, `toxcabinet` (20 each). Without it: `suppliescabinet` (6),
`divingsuitlocker` (1).

**Text.**

1. Candidate tags: the item instance's tags (the saved `Tags` attribute in the submarine or
   save) together with the prefab's `tags`.
2. A tag counts if a container tag prefab with that identifier exists
   (`Content/ContainerTags.xml`, content type `ContainerTags`), its `showincontainerui` is
   not false (default true), and its name text tag exists in the **default language**
   (English) texts. Other tags (`container`, `locker`, `medcontainer`, …) are ignored.
3. Name text tag: `tagname.<nameidentifier>` when the prefab sets `nameidentifier`, else
   `tagname.<identifier>`. The shown **base name** is that text in the current language
   (missing translation → English, as for all texts). The editor-only suffix
   (`<category>.tagnamesuffix`, e.g. "(outpost)") is never shown here.
4. Sort the counted tags by base name (ordinal order of the base-name texts: the game
   runs with invariant globalization, so culture comparisons are ordinal, US §4.2), then keep only the first tag of each distinct base name
   (`wreckengcab` and `engcab` are both "Engineering cabinet" and count once).
5. 0 names → no line. 1 → that name. 2 → text `containertype.two` with `[tag1]`, `[tag2]` =
   the two names in sorted order (English "[tag1], [tag2]"). 3 or more → text
   `containertype.multiple` (English "Mixed storage").

**Tooltip.** The line takes focus (and shows a tooltip, GL tooltip rules) only if there is
a description: one distinct tag → its description text (`tagdescription.<identifier>`, or
`tagdescription.<nameidentifier>` when set; empty → no tooltip); several → for each tag in
sorted order its name in colour `gui.textcolordim`, then a newline and its description if
not empty; entries joined with newlines.

**Vanilla examples** (English, from the install's submarines; each window's label is the
item name above the line):

| Submarine | Cabinet (`identifier`, instance tags) | Line |
|---|---|---|
| Humpback | `mediumsteelcabinet` (`engcab`) | Engineering cabinet |
| Humpback | `mediumsteelcabinet` (`reactorcab`) | Reactor cabinet |
| Humpback | `steelcabinet` (`armcab`, `secarmcab`) | Arms cabinet, Secured arms cabinet |
| Humpback | `steelcabinet` (`storagecab`, `mineralcab`) | Mineral cabinet, Storage cabinet |
| Humpback | `medcabinet` (`medcab`, `medfabcab`) | Medical cabinet, Medical fabrication cabinet |
| Humpback | `toxcabinet` (`toxcab`) | Toxins cabinet |
| Humpback | `mediumwindowedsteelcabinet` (`divingcab`) | Diving gear cabinet |
| Azimuth | `mediumwindowedsteelcabinet` (`storagecab`, `crewcab`) | Crew quarters cabinet, Storage cabinet |
| any | `suppliescabinet` (`supplycab`) | none (6 slots) |

**When it updates.** The text is fixed when the window is built (item created or loaded).
Every frame while the window is open and the item is interactable (§4.1), if the item's
tag set changed since the build and the new text or the tag-edit permission (§4.2 step 5)
differs from the built one, the window is rebuilt (§4.2 step 7). Items loaded from a
submarine get their tags and submarine after the first build, so the first open rebuilds.
Tag changes come from the tag edit dialog (applied locally, synced by the server), status
effects and console commands.

**Geometry at 1920 × 1080** (Scenario D of §15.2, Humpback engineering cabinet,
singleplayer on the player's own submarine, so the tag edit button is shown):

- buttons: size b = min(31, int(28 × 1)) = 28; sort, merge and edit → width left of the
  buttons = 430 − 3 × 28 = 346. The label fits beside them, so it stays at the top.
- label "MEDIUM STEEL CABINET" (`SubHeadingFont` forces upper case; Exo2-Bold 16 px, base
  height 11, line height 19.8): rect **(745, 328, 346, 19)**; text origin x 755 (padding
  10, 0, 10, 0), baseline y 328 + floor(1.4 × 11) = 343.
- type line "Engineering cabinet" (`SmallFont`, Exo2-SemiBold 12 px, base height 9, line
  height 16.2; colour 153, 153, 153, 153): rect **(745, 347, 346, 16)**, directly under the
  label; text origin x 755, baseline y 347 + floor(1.4 × 9) = 359.
- without the edit button (no permission, or not a player submarine): both rects are 374
  wide; everything else is unchanged.

Base heights are the hinted height of `T` (US §2.5) as FreeType renders these files; the
font module's own base height must give 11 and 9 (unit test, §15.1).

## 5. Slot drawing

### 5.1 Order inside one slot

For a slot (visual slot V, inventory I, first item X, index k, "draw item" flag D):

1. **Rect** r = V.rect + draw offset (truncated). While a highlight is visible (alpha >
   0): r is inflated by (r.w × f, r.h × f) with f = (alpha/255) × scale-up × 0.5
   (truncated).
2. Slot colour = white; grey (128, 128, 128) if I belongs to an item that is not
   interactable for the player team (`noninteractable` or player-team flag).
3. If X has an `ItemContainer` with a top or bottom sprite: draw those (bottom, then top)
   centred horizontally at r's top, scale u, unless this slot's sub-inventory is open; D
   becomes false; skip to step 9. (No vanilla use.)
4. Otherwise: slot colour = grey × 0.5 if I is locked. Draw sprite **S** (§2.1)
   stretched to r with the slot colour.
5. **Drop target glow**: if items are being dragged and I can take the first dragged
   item in slot k (INV §3.4 slot level + the inventory's own rules), or X has an own
   inventory that can take it and allows drag and drop and draws its inventory: when the
   mouse is on V and V is the selected slot, draw the `UIGlow` sprite (nine-slice,
   §13.2) over r in `gui.Green`.
6. If X exists and D:
   a. **condition bar** (§5.3) if X is not at full condition, its prefab does not
      `hideconditionbar`, and X is not a container that shows its own condition in the
      contained-state indicator;
   b. **contained-state indicator** (§5.3) if X's container shows one and has capacity > 0;
   c. **quality glow**: if X's quality ≠ 0, the `InnerGlowSmall` style sprite
      (nine-slice) over r in the quality colour (US §5.1) × 0.5 (without the style: a
      rectangle outline × 0.7);
   d. DLC plugin hook "slot background" (§13.3).
   Else (empty or not drawn): if I is an item inventory with a slot icon for k (IC §2.2
   `sloticon`), draw it centred on r in `EquipmentSlotIconColor`, scale = min(r.w/w,
   r.h/h) × 0.8.
7. (Debug draw: outlines of r and the equip button rect.)
8. **Highlight flash**: if the highlight colour is not transparent, `UIGlow` over r in
   that colour.
9. If X exists and D: **item icon** (§5.2), **side icons** (§5.6), plugin hook "slot
   foreground", **stack count** (§5.4), **healing cooldown** (§5.7).
10. **Hotkey**: if I is the controlled character's inventory, not locked, and V has a key
    index below the number of inventory bindings (10): draw the hotkey sprite (§5.7)
    and the key's display name.

### 5.2 Item icon

- Sprite: the item's override inventory sprite (set by linked-controller items), else the
  prefab's `<InventoryIcon>`, else the item's world sprite.
- Scale = min((r.w − 10)/sprite w, (r.h − 10)/sprite h, 2.0). Position = r's centre; the
  sprite's own origin applies (default centre). If the centre lies below the screen, it
  is moved up by min(how far the scaled sprite's bottom is below the screen, how far its
  top is below r's top).
- Rotation: while a highlight is visible, sin(timer × 2π) × timer × 0.3 radians (a
  wobble that dies out).
- Colour: the item's sprite colour when the world sprite is used, else the item's
  inventory icon colour (`inventoryiconcolor`, per instance; if the prefab has
  `usecontainedinventoryiconcolor` and the item has contained items, the first contained
  item's `containercolor`). Halved (× 0.5, alpha too) when I is locked, every item of the
  slot is non-interactable, or every item is stuck in a hand slot.
- Health window open: items that are not usable in the health interface (prosthesis
  overlay on: items that cannot go into a health-interface slot nor into a container
  installed in one) are drawn with the colour lerped 50 % to transparent black and
  **without** shadow. Otherwise a shadow first: the same sprite at +2, +2 in black × 0.6.

### 5.3 Condition bar and contained-state indicator

Areas (r = slot rect from §5.1, dir = V's sub-inventory direction, `p` = HUD padding):

- **outside strip** = (r.x, dir < 0 ? r.bottom + p div 2 : r.y − p div 2 − ih, r.w, ih)
  inflated by (−4, 0): below the slot for bottom rows and item inventories, above it for
  top rows;
- **inside strip** = (r.x, r.bottom − int(10 g), r.w, int(10 g)): used for the condition
  bar of a container that also shows a contained-state indicator (the indicator takes the
  outside strip).

Condition bar: style `ContainedStateIndicator.Default`, value = condition / max
condition. Contained-state indicator: sprite = the container's
`<containedstateindicator>` (none in vanilla) else the style
`ContainedStateIndicator.<containedstateindicatorstyle>` (default style when the
attribute is absent and no custom sprite); empty sprite = `<containedstateindicatorempty>`
else the style's hover sprite. Pulsates when the style is not the default one, the value
is in [0, 0.25), the slot is in the controlled character's inventory and the item is
equipped.

**Indicator value** (also the INV §12.3 "put to equipped item" priority):

1. `showconditionincontainedstateindicator` → the container item's condition fraction.
2. Target slot t = max(`containedstateindicatorslot`, 0); t ≥ capacity → 0.
3. `showtotalstackcapacityincontainedstateindicator`: reference item r = first item in
   t, else the first contained item that may go into slot t; none → 0. c = min(r's prefab
   `maxstacksize` attribute (the raw value, not the per-inventory one), slot t's limit).
   Default: capacity = c × main slot count; *ignored* = number of (contained item,
   sub-container containable) pairs that match (an item matching two containables counts
   twice; 0 without sub-containers). If some sub-container containable matches r instead:
   capacity = c × (total slots − main slots); *ignored* = number of contained items for
   which at least one sub-container containable does **not** match. Value = min((number
   of contained items − ignored) / max(capacity, 1), 1). (Vanilla uses it on 3 items;
   reproduce the counting literally.)
4. Capacity 1 or an explicit indicator slot: no item in t → 0; the item in t has a
   container showing an indicator → that container's value (recursive); max stack (min of
   the prefab's stack size in this inventory and the slot limit) = 1 → that item's
   condition fraction; else items in t / max stack.
5. Otherwise: **empty** slots / capacity (a multi-slot container's bar shows free space:
   full bar = empty toolbelt).

**Drawing a bar** in area A with value v (0…1), inventory locked = L:

- Without a sprite: A inflated (0, −2); fill with `ColorInventoryBackground`; fill the
  left int(A.w × v) with the gradient colour × 0.8; a black × 0.8 line at that x.
- With a sprite (all vanilla cases, 120 × 29 px sprites in `ContainerIndicators.png`):
  scale = min(A.w / sprite w, A.h / sprite h) (+ (sin(5 t) + 1) × 0.2 when pulsating, t =
  total time in seconds); draw the sprite centred on A in `ColorInventoryBackground` (× 0.5
  if L); if v > 0: draw the left v of the sprite's source width in the gradient colour (×
  0.5 if L) with the same centre and scale, then a black sliver max(⌈1/scale⌉, 2) source
  pixels wide at the fill edge; else if there is an empty sprite: draw it centred in
  `ColorInventoryEmptyOverlay` (× 0.5 if L).
- Gradient colour (also used by the tooltip): v from 0 to 0.5 lerps
  `ColorInventoryEmpty` → `ColorInventoryHalf`, from 0.5 to 1 `ColorInventoryHalf` →
  `ColorInventoryFull` (three-stop gradient, US §5.1 values).

### 5.4 Stack count

Max stack = the prefab's max stack size in I (INV §3.2); for an item inventory also
limited by slot k's limit. Shown when max stack > 1 and (X is at full condition, or its
condition is nearly 0, or the count > 1). Count = all items in the slot while the mouse is
on V, else the items not being dragged. Text `x<count>` in `SmallFont`, its top-left at
(r.right, r.bottom) − text size − (4, 2); black at +1, +1, then white.

### 5.5 Quality colours

`ItemQualityColor*` (US §5.1): quality −1 poor, 1 good, 2 excellent, 3 masterwork,
others normal. Quality 0 draws nothing.

### 5.6 Side icons (order state, deconstruction, stolen)

One icon at most, first match:

1. item is ordered to be ignored → the `ignorethis` order's symbol, right side, its
   colour, tooltip `tooltip.ignored`; hovering offers the order `unignorethis`;
2. item is marked for deconstruction → the `deconstructthis` order's symbol, right side,
   `gui.Red`, tooltip `tooltip.markedfordeconstruction`; hovering offers
   `dontdeconstructthis`;
3. the item or any item of the slot is illegitimate (stolen) → the left-hand limb icon
   (§6.2), left side, `gui.Red`, tooltip `tooltip.stolenitem`.

Icon size = 25g; centre = (left: r.x + 0.2 × size, right: r.right − 0.2 × size, r.bottom −
1.2 × size); hovered when the mouse is within size/2 of the centre: the colour is lerped
50 % to white and the slot icon tooltip is set. A primary click while an order is offered
(and nothing is dragged) issues that order to nobody in particular (crew command hook).

### 5.7 Hotkey sprite and healing cooldown

- Hotkey sprite: `InventoryUIAtlas.png` source (258, 7, 120, 120), drawn stretched to
  (r.x, r.y, int(r.w × 1.15), int(r.h × 1.15)) in the slot colour (it overlaps the
  bottom/right neighbours' gap). Text = the inventory binding's display name (KB §6:
  `1`…`9`, `0` by default) in `HotkeyFont`, black, at r.top-left + (int(4.25u),
  int(⌈0.5u⌉)), scale a.
- Healing cooldown: while the client's healing cooldown runs (0.5 s after applying a
  treatment) and X has tag `medical`: a white × 0.5 rectangle covering the bottom
  fraction (remaining / 0.5 s) of r, growing up from r's bottom edge.

### 5.8 Highlight flashes

A flash (colour, fade-in, fade-out, scale-up) runs as a coroutine: the highlight colour
goes from transparent to the colour over the fade-in, back to transparent over the
fade-out; the timer goes 1 → 0 over the whole flash. A new flash restarts it. When slots
are rebuilt a running flash moves to the new visual slot. Uses (colour, in, out):

| event | colour | in | out | scale-up |
|---|---|---|---|---|
| successful drop onto a slot | white | 0.1 | 0.4 | 0.5 |
| failed drop onto a slot | `gui.Red` | 0.1 | 0.9 | 0.5 |
| drop onto a wrong own slot moved elsewhere (§8.5) | `gui.Red` | 0.1 | 0.9 | 0.5 |
| quick action success (every slot now holding the item; for "put to equipped item" the container's slot) | `gui.Green` | 0.1 | 0.4 | 0.5 |
| treatment applied by drag (source slots) | `gui.Green` | 0.1 | 0.4 | 0.5 |
| others (fabricator, deconstructor, events, health window, prostheses) | per caller | | | |

## 6. Character inventory extras

### 6.1 Order (one character inventory)

1. (Center layout only: background and name.)
2. Every slot that is visible and not health-interface: §5.1, with D = true unless items
   are dragged and every item of the slot is being dragged and the mouse is not on V.
3. Second pass over visible slots (health-interface included, but those are hidden in
   practice): limb icon or hand icons and the equip button (§6.2–§6.4); the inventory
   area = union of visible interact rects.
4. Locked overlay (§6.5), else the equip button tooltip of the hovered equip button.

### 6.2 Limb icons on empty slots

Drawn when the slot is empty, or its items are being dragged and the mouse is not in its
interact rect, or its first item can only go to `Any`: for non-prosthetic slot types that
have an icon, centred on the rect, colour `EquipmentSlotIconColor`, scale = rect width /
icon width. Icons: style `InventorySlot.<type>` default sprite; fallbacks if a style is
missing: `MainIconsAtlas.png` 128-px cells at (384,128) headset, (512,128) inner clothes,
(640,128) card, (896,128) head, (256,128) outer clothes, each shrunk by 2 px on every
side; `InventoryUIAtlas.png` (634,0,128,128) left hand, (762,0,128,128) right hand;
`CommandUIAtlas.png` (639,926,128,80) bag. Vanilla `style.xml` defines all eight; there
are none for `Any`, `HealthInterface` or prostheses.

### 6.3 Hand icons on held items

For a non-empty slot (not being dragged away) whose first item is in a `LeftHand` slot:
the left-hand icon at (rect.x, rect.bottom), origin (0.35, 0.75) of the icon, scale =
rect width / icon width × 0.7, white × 0.6. Same for `RightHand` at (rect.right,
rect.bottom), origin (0.65, 0.75). (A tool held in the right hand shows a small hand at
the bottom-right corner of its general slot; a two-handed item shows both.) Slots whose
items are being dragged and that are not hovered get nothing more.

### 6.4 Equip buttons

Shown for a visible, non-empty slot when its first item can go to some non-`Any` slot
and has more than one allowed combination (INV §6.2), except when the item is in a hand
and cannot be unheld. Drawn at the equip button rect's centre, scaled to its size
(sprites 87 × 16, origin centre), white (× 0.5 if the inventory is locked). Sprite by
(equipped?, state): none → equipped/unequipped; hover → equipped/unequipped hover;
pressed → equipped/unequipped clicked. "Equipped" = the character has the item equipped
(INV §6.9). Sprites, `InventoryUIAtlas.png`, x 550, w 87, h 16: equipped y 137, equipped
hover 157, equipped clicked 177, unequipped 197, unequipped hover 217, unequipped
clicked 237.

State (updated every frame for visible slots that show a button): hover when no GUI
component is mouse-on and the mouse is in the button rect; none while both mouse buttons
are held. Not hovered → the (unused) quick-use timer decays. Hovered → action =
quick-use choice with equip allowed, inventory swap and treatment not allowed (§8.6). If
the action is not *drop*: tooltip = `QuickUseAction.<action>` with `[equippeditem]` = the
first held item's name, else the item's name (empty for *none*); primary down → pressed;
primary click → run the quick action (§8.6). For *drop* nothing happens and the tooltip
keeps its previous value (stale text from an earlier hover of this visual slot, possibly
for another item; empty if never set) — §14 quirk 2.

The tooltip of a hovered button (if not empty) is drawn after the slots (GL §7 rectangle
form, default anchor: below the button's centre).

### 6.5 Locked overlay

When the inventory is locked: the inventory area is filled with (30, 30, 30, 100); the
`LockIcon` sprite is drawn at its centre with scale min(area height / 43 × 0.7, 1). If the
mouse is in the area: tooltip `handcuffed` when the character's hands are locked, else
`inventorylocked.handslost` when both hands are disabled, placed at a square of side =
area height centred on the area.

## 7. Frame draw order

In the game screen (per frame):

1. World, then the controlled character's HUD: item interface overlays, equipped items'
   HUDs, the portrait box (when no health window is open, no character selected, not in
   wiring mode), the **own character inventory** (§6), the **selected character's
   inventory** (Left layout), then the health HUD (§12).
2. GUI components in update-list order — this includes the **container windows** (their
   frame, label, buttons, then the inventory grid drawn by a custom component).
3. **Front layer** (only if the controlled character has an inventory, stun < 0.1 and is
   alive; skipped while the pause or settings menu or the campaign interface is open):
   a. every open sub-inventory whose container has its required items for the controlled
      character: its slots (§5.1, D as in §6.1 step 2, under the scissor of §3.4), its
      background frame first (black × 0.8; or `<backsprite>` stretched; none in vanilla),
      the container's bottom/top sprites (none in vanilla), the movable handle (§3.5);
   b. the **dragged item** (§8.4);
   c. the **slot tooltip** (§9) — the slot icon tooltip if set, else the selected slot's
      tooltip;
4. GUI messages; the mouse-on component's tooltip (GL §7).

## 8. Input

### 8.1 Order within a tick (client, GLP §2)

1. Step 8 (item HUDs): the selected item's interface update (container windows: their
   inventory's slot update, §8.3) and equipped items' interfaces.
2. Step 9 (characters → the controlled character's HUD update): the own inventory update
   (slot updates, sub-inventories, double-click processing, equip buttons, drag
   cancelling, §8.3–§8.11), the selected character's inventory update, then the **drag
   release** (§8.5).
3. Afterwards, in the GUI update: the "mouse on inventory" flags are refreshed (§8.2) and
   the mouse-on component is chosen. Inventory code in the next tick reads these flags
   (one frame old).

### 8.2 Mouse on inventory

Refreshed once per frame (game or editor screens only; false elsewhere). False when the
campaign interface is open, the tab menu or the crew command interface is open, there is
no controlled character, or the mouse is over a focusable message box. Otherwise true
when (first match):

1. the mouse is in the hover area (§3.3) of an open sub-inventory (also sets "mouse on
   sub-inventory hover area");
2. items or an inventory window are being dragged;
3. the own inventory should be drawn (§2.12) and the mouse is in the interact rect of a
   visible slot, or in the equip button rect of a non-empty slot;
4. the same for the selected character's inventory;
5. the mouse is in the interact rect or equip button rect of any slot of a container
   window of the selected item.

Effects: the GUI mouse-on scan stops at the inventory (over a sub-inventory hover area no
GUI component can be mouse-on; over the rest of the inventory only components above the
character HUD frame in the update list can be); INT §2.2 step 4 and §4.1 (inputs reset, no world
focus); the close-by-clicking-outside test of item interfaces is suppressed (INT §14.3);
slot hover requires it (§8.3).

### 8.3 Slot update (hover and selection)

For each visible slot of an updated inventory (sub-inventories as described in §3.2),
every frame:

1. mouse-on = the mouse is in interact rect + draw offset, the inventory is not locked,
   the slot is not disabled, and the mouse is on the inventory (§8.2). Both mouse buttons
   held → false.
2. If another slot is selected: when that one is a sub-inventory slot and this is not,
   mouse-on = false; when this is a sub-inventory slot, that one is not, and mouse-on,
   the selection is cleared (sub-inventory slots win over the slots they cover).
3. State = none. Stop unless mouse-on, and (items are being dragged or no other slot is
   selected), and no inventory window is being dragged. State = hover.
4. If nothing is selected, or the selection is a main slot and this is a sub slot, or
   this slot is selected but now shows a different item: select this slot (with its
   item's sub-inventory, if any) if the selection test passes: the mouse is on the
   inventory and on this slot; the slot's inventory owner is the controlled character,
   its selected character, its selected item or an item linked to the selected item — or
   the root owner of an item-owned inventory is one of those; and not a container that is
   installed in the controlled character's own `HealthInterface` slot while that
   character's health window is closed (that also closes its sub-inventory).
5. Interactable items of the slot: all its items; in the game screen only those
   interactable by the controlled character and not stuck in a hand slot. None → stop.
6. Nothing being dragged:
   - an order offered by a side icon (§5.6) and a primary click → issue it; the offer is
     cleared;
   - else `Command` and `ContextualCommand` held → open the contextual crew command menu
     for the first item (crew command hook);
   - else primary **down** → dragging slot = this; dragged items = the take rule (§8.4).
7. Items being dragged, the primary button is up and a double click was registered this
   frame (GL §6) → double-clicked items = the take rule applied to this slot.

Overlapping interact rects (neighbouring slots overlap by 5 px in the character rows):
the selected slot keeps the selection while the mouse stays in its rect (step 3), so the
first slot entered wins.

The selection is cleared during the drag release step when the selection test (step 4)
fails for it.

### 8.4 Taking items (press) and the drag visual

Take rule (INV §12.1): with `TakeHalfFromInventorySlot` held (default left Shift) the
items after the first ⌊n/2⌋ of the interactable list; else with
`TakeOneFromInventorySlot` held (default left Ctrl) only the first; else all. The press
does nothing else: there is no drag threshold, the items stay in their slot.

While dragging, the dragged items are removed from the list each frame if the controlled
character can no longer interact with them (game screen). The drag is cancelled (list
cleared, checked in every character inventory update) when the *root inventory* of the
first dragged item belongs to someone other than the controlled character, its selected
item or its selected character, unless the item's outermost container is displayed side
by side when linked and linked to the selected item. Root inventory = the inventory that
holds the item's outermost container (if that container is loose in the world: the
container's own inventory); with no container, the item's parent inventory.

**Drawing the drag** (front layer, §7) while the dragging slot is not hovered:

- icon sprite as §5.2; icon size i = int(64 g); scale = min(i / w, i / h, 1.5); drawn at
  the mouse position (sprite origin) with a black shadow at +2, +2 then in the item's
  colour (sprite or icon colour);
- if the prefab's max stack size (with no inventory) > 1: `x<n>` with n = number dragged,
  limited (when a slot is selected) by how many fit there (the selected slot's item's own
  inventory: the best slot of it; else the selected slot, ignoring items already in it);
  `SmallFont`, at mouse + 0.25 i on both axes, black shadow at +1, then `TextColorBright`;
- **label** when no GUI component is mouse-on (or the mouse is over the health window /
  portrait and a dragged item is usable in the health interface) and no slot is selected:
  name (`Font`, rich text, white) above the action text (`SmallFont`) to the right of the
  icon, offset i/2 + int(15 g); flipped to the left side when mouse x + 1.5 × text width
  > W. Background: the `OuterGlow` nine-slice sprite, black × 0.8, padding (int(40 g),
  int(20 g)), size (i + text width + spacing, i) + 2 × padding. Action text and colour
  (light green unless stated):

| situation | text tag |
|---|---|
| over the health window or portrait with a treatment item | `QuickUseAction.UseTreatment` |
| a seed over a focused planter | `PlantItemIn` (`[seedname]`, `[plantername]`); red `DropItem` if it cannot be planted now |
| a seed over the seed slot of a selected planter panel that can take it | `PlantItemIn` |
| a focused item (INT §4.3 picks only valid containers while dragging) | `PutItemIn` (`[itemname]`) |
| a focused character that accepts a drag-and-drop give (§8.5) | `GiveItemTo` (`[character]`: the info display name, else the display name — respects disguises) |
| otherwise | red `DropItem` (editor: `Delete` over the entity menu) |

### 8.5 Release (drop)

Runs in the controlled character's HUD update when items are dragged and the primary
button is up (GL §6 "held" is false). First the character's inputs are cleared (the
release must not also act in the world). Then, first match:

1. Not on any inventory element (ignoring the drag itself) and (a health window is open,
   or the mouse is on the portrait box): offer each dragged item in turn to the open
   health window, else to the own health (portrait: ignoring the mouse position) — the
   health window decides (treatment, `character-health.md` hook; a dead target claims
   the drop without effect); the first success flashes its source slots green and ends
   the drop. If none succeeds, continue with step 2.
2. A selected planter's seed slot is under the mouse: try to plant the first dragged item
   (pick sound on success); the drop ends either way (an unsuitable item returns to its
   slot).
3. No slot selected → **outside drop**:
   - *valid container* = the focused item has an own inventory, its container's required
     items are met, it allows drag and drop, and it can take the first dragged item
     (INV automatic put probe);
   - *valid give target* = the focused character is not the controlled one, may be given
     items (INV §6.13 access level: friendly when the server allows drag-and-drop give —
     always in single player — else bots and pets only; always bots-and-pets for items
     tagged `handlocker`), and can take the first dragged item into an `Any` slot;
   - dragging to the world (§8.11) and one of them: a planter target plants the
     first item; else each dragged item: the container's automatic put (INV §5.2), else
     the character's §6.4 with `[Any]`; stop at the first failure; pick sound if any
     succeeded;
   - else: **drop to the floor**: every dragged item is dropped (INV §8.1, dropper =
     controlled character), then a dropped stack is requested (client side only the
     server forms it, INV §8.4/§13.4); drop sound.
4. The selected slot already contains one of the dragged items → nothing (a click without
   moving, or a drop back onto the source).
5. **Slot drop** (INV §12.2): target inventory T, slot k.
   - If slot k is empty, T is the controlled character's inventory, the first item's
     allowed combinations do not include k's type, and some dragged item can be put with
     T's automatic put (INV §6.4 with its allowed slots; tried in order until one
     succeeds — only that one item moves, the rest of a dragged stack stays): success;
     flash slot k white for every slot that now holds a dragged item
     (the flash is applied to slot k each time) and then red (0.1/0.9 — the last one
     wins: the slot dropped on shows red), pick sound.
   - Else: *allow combine* = not (more than one dragged item, or more than one item
     already in k, is partially used: 0 < condition < max). For each dragged item in
     order: if the item in k has an own inventory that could take it but disallows drag
     and drop or is not accessible → allow combine = false; if T is a character
     inventory and k holds an item stuck in a hand, ask the inventory to free hands for
     this item (INV §6.11); put at slot k (INV §4.4 / §6.6) with swapping only while no
     item has succeeded yet, the combine flag, user = controlled character; count
     successes; stop at the first failure or when the count reaches the item's max stack
     size in T.
   - Any success: close the sub-inventories of both the source and target inventories;
     flash slot k white; pick sound. None: flash slot k red; fail sound.
   - T's hide timer = 2 s (keeps a sub-inventory open); if T belongs to an item that sits
     in a visible slot of another inventory, that slot's sub-inventory is (re)opened.
6. The drag ends (dragged items and dragging slot cleared).

After the release step, a selected slot that fails the selection test (§8.3 step 4) is
cleared.

### 8.6 Double click and quick actions

Double-clicked items (§8.3 step 7) are consumed at the end of the next character
inventory update after the slot update that registered them: the own inventory's update
for clicks in container windows (they update earlier in the tick, §8.1), in own slots and
in own sub-inventories; the selected character's inventory update for its slots and its
sub-inventories. "The character" of INV §12.3 is the owner of the inventory whose update
consumes the list (so for the grabbed character's slots it is the grabbed character, and
*take from character* moves the item to the controlled character). The action is chosen
once from the first item with equip, swap and treatment all allowed; each item in turn runs it (sound only for the first); stopping rules and the
action choice and execution are INV §12.3. Every action ends by clearing the drag and
playing the pick (success) or pick-fail sound, except: *use treatment* (handed to the
health window, no sound here) and *drop* (§14 quirk 1: returns immediately, nothing
happens).

Additional UI effects not in INV §12.3:

- success flashes every slot of this inventory now holding the item green (§5.8);
  *put to equipped item* also flashes the receiving container's slot green;
- *equip* with `equipconfirmationtext` (controlled character only): a message box (text =
  that text tag, buttons `yes` / `no`); while one is open, further equip attempts are
  ignored; *yes* equips;
- *open prosthetic interface*: opens the health window of the selected character (else
  the own) with the prosthesis overlay on and its tick box flashing.

The equip button (§6.4) runs the quick action of its item with swap and treatment not
allowed (so it equips, unequips or puts into an equipped container); the number keys
(§8.8) with swap not allowed.

### 8.7 Sounds

UI sounds (GL §12): `PickItem` for a successful drop, give, put, quick action or planting;
`PickItemFail` for a failed slot drop or quick action; `DropItem` for a drop to the floor.
A successful drop or quick action whose item was just installed into a prosthetic slot
with an own `OnEquippedAsProsthetic` sound plays nothing here (the item's sound plays).

### 8.8 Hotkeys

- Key indices are assigned when the character slots are rebuilt: visible `Any` slots in
  index order get 0, 1, 2, … (vanilla human: slots 8–17 → keys 1…9, 0). Indices beyond
  the 10 bindings are never hit.
- Each frame (own inventory only; also when the HUD is disabled), for every slot with an
  item that is not being dragged, while no text box has keyboard focus and the crew
  command interface is closed: if its inventory binding is hit (KB §2.1; on Linux not
  while a Windows/Super key is held): action = quick-use choice from the first item with
  equip and treatment allowed, swap not allowed (so a number key equips/unequips a tool,
  or puts it into the held container, or applies it to the open health window); run it on
  each item of the slot (sound for the first), stopping after one for *equip* and *use
  treatment*.
- `ToggleInventory` does nothing in game (§2.12). `DropItem` (INT §10.1) and
  `TakeOne`/`TakeHalf` (§8.4) are described elsewhere.

### 8.9 Sub-inventory show and hide

Per own inventory update (after the slot updates):

1. Clean the open set: drop entries of this inventory whose slot index is invalid or whose
   inventory the controlled character cannot access; whose remembered item left this
   inventory; whose item is being dragged.
2. For each open entry of this inventory: lay it out (§3.2). If its hover is available
   (not a kept-open equipped container) and the mouse is outside its hover area (§3.3),
   mark it for hiding; else set its hide timer to 1.
3. If the selected slot belongs to this inventory and its item has a container whose
   hover is available: remember the sub-inventory in the selection and, if not open yet,
   **show** it (not as equipped).
4. Every entry marked for hiding: hide timer −= dt; below 0.25 → removed from the open set
   (no longer drawn or updated).
5. If this is the controlled character's inventory and no character is selected: remove
   open entries that belong to other characters' inventories; then for every visible slot
   with an item the character has equipped, whose container is kept open while equipped
   by it (`keepopenwhenequipped`, equipped, accessible; not when two different keep-open
   containers are held in both hands), not dragged, accessible, and not already open at
   that slot: **show** it as equipped.

**Show** (slot reference, equipped?): if equipped and the container is not (movable and
keep-open), and its hover area intersects another open entry's hover area → do not open.
Equipped → open state = 1. Add to the open set, hide timer = 1, lay out. Every other open
entry whose hover area intersects the new one is hidden immediately (timer 0, removed in
step 4). Tutorial hint hook.

Hover availability: a sub-inventory can be opened by hovering unless its owner is a
character with no selected character who has the container's item equipped and keeps it
open (then it is kept open instead, §3.5).

Timing (derived): after the mouse leaves, the pop-up stays fully open for 0.5 s, then
closes at 5/s and is removed after 0.75 s.

### 8.10 Camera and cursor

- While a slot is selected and items are not being dragged to the world, the camera is
  frozen (the follow offset is kept; `camera.md` §3.5) unless the last unfrozen camera
  offset was longer than 250 px (its zoom-out amount `min(|offset| / 1000, 1)` > 0.25);
  also while the mouse is in an open sub-inventory's background frame. A
  container window's inventory sets the camera offset amount to 0 (INT §14.3).
- Cursor (when the mouse is on the inventory): *dragging* while items or a window are
  dragged; *hand* over a hovered sub-inventory slot of any own item's container, over the
  selected character's slots or equip buttons (of items allowed in `Any`), over a
  container window slot or equip button of an interactable selected item, over an own
  equip button that is shown for an item allowed in `Any`, or over a hovered own slot;
  *move* over a movable handle; else default.

### 8.11 Dragging to the world (shared condition)

"Dragging an item to the world" = there is a controlled character, it has no selected
item (or only a planter panel is open: no secondary item and the selected item's active
interfaces include a planter), no health window is open, and items are being dragged.
Used by INT §4.2 (only valid containers can be focused) and §8.5 step 3.

## 9. Tooltips

### 9.1 When and where

Drawn in the front layer (§7) for the selected slot, at its rect (+ draw offset), using
GL §7's rectangle form with **anchor = bottom-right, pivot = top-left**: the box's top-left
at the slot's bottom-right corner. If the box's right edge passes W − 10, the anchor moves
to bottom-left and the pivot to top-right; then if its bottom passes H − 10, the anchor
moves to the top edge and the pivot to the bottom edge. For the bottom inventory rows the
tooltip therefore sits above the slot, to its right (to its left near the right screen
edge). Not drawn when empty or whitespace, or while tutorial video content runs.

The cached text is rebuilt when forced, when the item's integer condition percentage
changed, or when `ContextualCommand` (default left Shift) was pressed or released since.

### 9.2 Empty character slot

`slottype.<SlotType>` in `TextColorBright`; for prosthetic slots a second line
`slottype.prosthetic.limbintact` if the character still has the natural limb, else
`slottype.prosthetic.tooltip`. Empty item-inventory slots have no tooltip.

### 9.3 Item

Lines in this order (rich text, GL/US colour tags):

1. **Name** — the item's name after every component's tooltip hook (below) — in white,
   or `gui.Red` if the item is illegitimate (stolen).
2. If the item has a `Quality` component: a new line with the text
   `itemname.quality<Q>` (`[itemname]` empty, leading spaces trimmed), falling back to
   `itemname.quality3`.
3. If no item of the slot is interactable: a space and `connectionlocked`.
4. If not at full condition and the prefab does not hide it (`hideconditionintooltip`,
   default = `hideconditionbar`): ` (<int(condition %)> %)` in the gradient colour of
   §5.3.
5. If the prefab comes from a package other than vanilla: a new line with the package
   name in the package's accent colour.
6. **Description** on a new line, if not empty, built as:
   - the item's description; for items tagged `identitycard` or `despawncontainer` whose
     tags contain `name:<n>` (and optionally `job:` / `jobid:` `<j>`): `IDCardName`
     (`[name]`) or `IDCardNameJob` (`[name]`, `[job]` = `jobname.<j>` falling back to j,
     capitalised), followed by a space and the original description if any;
   - one pass over the components in component order; for each, first its tooltip hook
     (may also rename), then its inventory hotkey line (` \n` + text; sprayers and
     swappable prostheses). Tooltip hooks: `Quality` adds
     one line per quality stat: `\n` + `  +N% <qualitystattypenames.<stat>>` (the
     signed number and `%` in `gui.Green`, the rest in the default text colour) with
     N = round half to even(stat × quality × 100), `+N` / `-N` — the list **stops** at the
     first stat that rounds to 0 (quirk); unlike the `Wearable` lines it always starts with
     a line break, even when the description is still empty (§9.4.5);
     `Wearable` adds the **equipment lines** of §9.4 (damage protection per affliction,
     then skill bonuses); `GeneticMaterial`
     appends the names of contained genetic materials to its own name (comma-separated),
     wraps the name in `entityname.taintedgeneticmaterial` if it or a contained one is
     tainted, replaces the description with `entitydescription.<identifier>` (`[value]`
     = int(lerp(`tooltipvaluemin`, `tooltipvaluemax`, condition %/100))) when that text
     exists, and appends each contained material's description (processed the same
     way);
   - `showcontentsintooltip`: one line per distinct contained item name, 4 spaces
     indented, with ` x<count>` when more than one.
7. `unlockedrecipeintooltip` set and in a session: `unlockedrecipe.true` in `gui.Green`
   if every listed recipe is unlocked for the controlled character, else
   `unlockedrecipe.false` in `gui.Yellow`.
8. More than one item in the slot: `[<key>] <inputtype.takeonefrominventoryslot>` and
   `[<key>] <inputtype.takehalffrominventoryslot>` (key = binding display text) in
   `gui.Blue`.
9. Skill requirement hints of the prefab (`<SkillRequirementHint>`), with a controlled
   character: a blank line, `requiredrepairskills` in `gui.Orange`, then one formatted line
   per hint, the level coloured green if the character's skill ≥ the level, red if below
   half of it, else yellow.
10. `ContextualCommand` held: `itemmsgcontextualorders` (input type names substituted) in
    `gui.Blue`; else `itemmsg.morreoptionsavailable` (sic, the vanilla tag) in light grey
    (211, 211, 211) × 0.7.
11. DLC plugin tooltip hooks may rewrite the whole text (§13.3).

There is **no price** in the inventory tooltip in vanilla (prices appear only in store and
trade UIs); any price line would come from a plugin hook. Debug draw mode replaces the
whole tooltip with the item's debug string (debug only).

### 9.4 Equipment lines (`Wearable` tooltip hook)

Sources for this subsection: `C/Items/Components/Wearable.cs` (the hook and the line
builder), `S/Items/Components/Wearable.cs` (the data it reads),
`S/Characters/Health/DamageModifier.cs`, `S/Characters/Health/Afflictions/AfflictionPrefab.cs`
(affliction names), `L/BarotraumaLibs/BarotraumaCore/Utils/Identifier.cs` (comma lists),
`L/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (nearly-equal test),
`C/Items/Inventory.cs` (where the hook runs), `C/Items/ItemPrefab.cs` (prefab tooltip, §9.4.7).

Every item component gets a tooltip hook call in §9.3 step 6; for a `Wearable` component
the hook appends two groups of lines to the description being built: **damage protection
lines** (§9.4.2), then **skill bonus lines** (§9.4.3). Nothing else of the wearable is
shown (§9.4.6). The hook never changes the name.

#### 9.4.1 Data read

From the component's own `<Wearable>` element (child element names case-insensitive; a
`variantof` item uses its merged element, `content-packages.md`):

- **Damage modifiers**: every `<damagemodifier>` child, in document order, with the
  attributes and defaults of `character-health.md` §5.5.1. The tooltip uses only
  `damagemultiplier` (default 1), `probabilitymultiplier` (default 1),
  `afflictionidentifiers` and `afflictiontypes`. Both lists are comma-separated: split on
  `,`, each entry trimmed of surrounding whitespace, empty entries dropped, written order
  and duplicates kept, original casing kept (comparison is case-insensitive).
- **Skill modifiers**: every `<skillmodifier>` child: `skillidentifier` (default empty
  identifier), `skillvalue` (f32, default 0). Values of the same identifier
  (case-insensitive) inside one `<Wearable>` are **summed**; the resulting list keeps the
  order of each identifier's first appearance (the original keeps them in an
  insertion-ordered map that is never removed from) and the casing of that first
  appearance. Same data as `character-info.md` §4.5 (the skill check).

These are the component's load-time values: nothing at run time (quality, upgrades,
talents, condition, contained items, being worn or not) changes the lines.

#### 9.4.2 Damage protection lines

Which `Wearable` components list damage lines: the item's **first** `Wearable` component
(component order = document order of the item's component elements) always does, if it
has modifiers. Any other `Wearable` component lists its own damage lines only when that
first `Wearable` has **no** damage modifiers at all. Effect: an item that defines the same
protection in two `Wearable`s shows it once; if only a later `Wearable` has modifiers, they
are shown; if the first and a later one both have different modifiers, the later ones are
never shown. In vanilla no item has more than one `Wearable` with damage modifiers
(prostheses have two `Wearable`s without modifiers).

For a component that lists them, for each damage modifier in order:

1. Let d = `damagemultiplier`, p = `probabilitymultiplier` (f32). If d × p (f32) is
   nearly equal to 1 (the relative test of `conditionals.md` §5.1, ε = 1e-4), the modifier
   gives **no lines** at all. Note the skip test uses the **product**, but the shown value
   uses the **minimum** (step 3): d = 0.5 with p = 2, or d = 2 with p = 0.5, is skipped;
   d = 1 with p = 0.5 is shown as −50 %.
2. Otherwise one candidate line per entry of `afflictionidentifiers` (in order), then one
   per entry of `afflictiontypes` (in order). A modifier with both lists empty (which in
   the simulation matches **every** affliction) produces no lines.
3. Value: v = (1 − min(d, p)) × 100 computed in f32, then rounded to the nearest integer
   with ties to even (the original rounds the f32 widened to f64; e.g. 87.5 → 88,
   12.5 → 12). If v = 0 the candidate is dropped (e.g. d = 0.996).
4. Text of the number: v > 0 (protection, multiplier below 1) → `-` followed by v;
   v < 0 (extra damage, multiplier above 1) → `+` followed by |v|. Plain digits, no
   group separators, no decimals; then `%` with **no space**. Examples: d = 0.9 → `-10%`;
   d = 0 → `-100%`; d = p = 1.5 → `+50%` (with the default p = 1, d = 1.5 gives min 1 →
   v = 0, no line); d = −10 → `-1100%`.
5. Label: the **name of the affliction prefab whose identifier equals the entry**
   (case-insensitive; this is tried for entries from the *types* list too, so a type entry
   `burn`, `bleeding` or `stun` shows the name of the affliction `burn`, `bleeding`,
   `stun`), name rules of `afflictions.md` §2.1 (`AfflictionName.<translationoverride or
   identifier>`, the `name` attribute, `nameidentifier`); if no prefab has that
   identifier: the text `afflictiontype.<entry>` (`texts.md` §3.1, English fallback
   included); if that does not exist either: the entry as written. Vanilla 1.15.40.0
   defines only `afflictiontype.damage`.
6. Append the line (§9.4.5): two spaces, then the number text and `%` in the named UI
   colour `Green` (`ui-style.md` §5.1; vanilla 154,213,163), then one space and the label
   in the tooltip's default text colour (`GUIToolTip`, `gui-layout.md` §7).

No merging: the lines are not combined per affliction. If two modifiers (or an identifier
entry and a type entry) of the same item name the same affliction, there are two lines
with the same label (none in vanilla). Coverage of a type (e.g. the type `damage` covers
blunt trauma, lacerations, …) is not expanded: the line names only the entry. The
tooltip shows one item; nothing sums the protection of all worn items.

#### 9.4.3 Skill bonus lines

Every `Wearable` component lists its own skill lines (no first-component rule here, so an
item with two `Wearable`s that both have skill modifiers would list them twice; none in
vanilla). For each (identifier, summed value) in the order of §9.4.1:

1. v = the value rounded to the nearest integer, ties to even (f32 widened to f64);
   v = 0 → no line (e.g. a sum of 0.4).
2. Number text: v > 0 → `+` followed by v; v < 0 → `-` followed by |v|. **No** `%`.
   (The sign convention is the natural one here; the damage lines invert it.)
3. Label: text `SkillName.<identifier>` (English fallback), else the identifier as written
   (an empty identifier gives an empty label).
4. Append the line (§9.4.5): two spaces, the number text in `Green`, one space, the label
   in the default text colour.

#### 9.4.4 Order inside the tooltip

Within one `Wearable`: all its damage lines, then all its skill lines, whatever the order
of the child elements. Between components: component order (§9.3 step 6), together with
the other hooks (`Quality`, `GeneticMaterial`) and the inventory hotkey lines. All of it
sits after the description (or the ID-card text) and before the
`showcontentsintooltip` contents, i.e. inside block 6 of §9.3, followed by blocks 7–11.

#### 9.4.5 Line joining

The hook appends a line break before a damage or skill line **only if the description built
so far is not empty or whitespace-only**; §9.3 then joins name block and description with
one line break when the description is not empty. Consequences:
- No blank line ever appears between the description and the first equipment line.
- An item without a description shows its first equipment line directly under the name
  line (vanilla: `researcherclothes`, whose description key does not exist, §9.4.8).
- The `Quality` hook always starts with a line break, so an item without a description
  whose `Quality` component comes first would get one blank line under the name. Not
  reachable in vanilla: the six wearables with a `Quality` component (`hmg`,
  `grenadelauncher`, `assaultrifle`, `autoshotgun`, `scrapcannon`, `nucleargun`, worn on
  the back) all have descriptions, list `Quality` after `Wearable`, and their `Wearable`s
  have no damage or skill modifiers.

#### 9.4.6 What the item tooltip does not show

The original's inventory tooltip has **no** lines for, and no header or section title
for, any of the following (only the two groups above, introduced by nothing but their
indentation):

- `<StatValue stattype value>` children of `<Wearable>` (movement, swimming and propulsion
  speed of diving suits and the backpack, flow resistance of exosuits and the safety
  harness, attack speed of the bandolier, aim wobble of the hook prosthesis): they act on
  the character (`character-info.md` §4.7) but are never listed. The install's
  `stattypenames.*` texts are not used by any item tooltip.
- Pressure protection (`PressureProtection` of the wearable's character status effects),
  oxygen supply, any other status effect of the wearable.
- `armorsector`, `deflectprojectiles`, `damagesound`, `damageparticle` of the modifiers;
  the legacy `armorvalue` attribute; the `Upgrade` element.
- Modifiers that are skipped by §9.4.2 step 1 (e.g. the clown costume's two `damage`
  modifiers of 1.0).

Any such information that a player sees in the tooltip can only come from the item's
**description text** in the install, shown as is (whatever the content authors wrote
there).
A scan of the shipped 1.15.40.0 assembly's string literals (literals only) is consistent
with this: it has the key prefixes `afflictiontype.`, `SkillName.`/`skillname.` and
`qualitystattypenames.`, and the only pressure-related literals are the property name and
the `DialogInsufficientPressureProtection` dialog key. The running-game check is §16
item 9.

#### 9.4.7 The prefab tooltip (store; boundary)

`ItemPrefab`'s own tooltip (used by the campaign store's item rows; the store itself is a
later spec) builds: the name in `TextColorBright`, the package line for non-vanilla
prefabs, `\n` + the description if not empty, then the **same line builder** over
prefab-level lists, then the skill requirement hints. Differences from §9.4.2–§9.4.3:
- the lists are collected from **every** `<Wearable>` element of the prefab: all damage
  modifiers in document order (no first-component rule), skill values summed across all
  `<Wearable>` elements;
- the skill list is stored in an immutable hash map, so with several skills the line order
  follows the runtime's string hashes, which .NET randomises per process: effectively a
  random order per game launch. Abyssal uses document order there (one of the orders the
  original can show);
- the name line is never empty, so the first equipment line always follows a line break.

#### 9.4.8 Worked examples (vanilla 1.15.40.0, computed from the install's XML)

Notation: `{G:…}` = in `Green`, `⟨key⟩` = the text of that key, `·` = one space; each
line after the first follows one line break. Only the name line, the description and block 6
are shown; the tooltip continues with blocks 7–11 of §9.3 (for these items: the
`itemmsg.morreoptionsavailable` line, or the contextual-orders line while the key is held).
All values are exact under §9.4.2 step 3 (e.g. 1 − 0.9 in f32 × 100 = 10.000002 → 10).

1. **Diving suit** (`divingsuit`, `Content/Items/Diving/divinggear.xml`; one `Wearable`,
   then `Holdable`, `ItemContainer`; pressure protection 4000 and no stat values):
   ```
   ⟨EntityName.divingsuit⟩            (white; ` (N %)` in the gradient colour when damaged)
   ⟨EntityDescription.divingsuit⟩
   ··{G:-10%}·⟨AfflictionName.blunttrauma⟩
   ··{G:-10%}·⟨AfflictionName.gunshotwound⟩
   ··{G:-10%}·⟨AfflictionName.bitewounds⟩
   ··{G:-10%}·⟨AfflictionName.lacerations⟩
   ··{G:-10%}·⟨AfflictionName.bleeding⟩
   ··{G:-10%}·⟨AfflictionName.explosiondamage⟩
   ··{G:-25%}·⟨AfflictionName.burn⟩            (type entry `burn`)
   ··{G:-25%}·⟨AfflictionName.radiationsickness⟩
   ··{G:-50%}·⟨AfflictionName.huskinfection⟩   (d 1, p 0.5)
   ```
   Nothing about depth or the oxygen tank (the contained tank appears only as the slot's
   contained-state indicator, `showcontentsintooltip` is off).
2. **Body armour** (`bodyarmor`, `Content/Items/Jobgear/Security/securityofficer_gear.xml`):
   `-10%` Burn (type), `-70%` Blunt trauma, `-70%` Lacerations, `-70%` Gunshot wound
   (`AfflictionName.blunttrauma`, `.lacerations`, `.gunshotwound`), `-50%` Bite wounds,
   `-50%` Explosion damage, `-80%` Bleeding (type) — seven lines in that order, after
   `⟨EntityDescription.bodyarmor⟩`.
3. **Ballistic helmet** (`ballistichelmet1`, same file): `-80%` lacerations, `-80%`
   gunshot wound, `-70%` bite wounds, `-70%` blunt trauma (written `bitewounds, blunttrauma`:
   the space is trimmed), `-90%` bleeding (type), `-100%` concussion (d = 0.0). The second
   variant `ballistichelmet2`: `-60%` blunt trauma, lacerations, gunshot wound; `-50%` bite
   wounds; `-70%` bleeding; `-100%` concussion; then the skill line
   `··{G:+10}·⟨SkillName.weapons⟩`.
4. **Exosuit** (`exosuit`, `Content/Items/Jobgear/Mechanic/mechanic_talent_items.xml`;
   probability multipliers): `-80%` blunt trauma, gunshot wound, lacerations, explosion
   damage (d 0.2); `-75%` bite wounds and bleeding (d 0.25, p 0.5: min 0.25); `-75%` stun
   (type, d 0.5, p 0.25: min 0.25); `-50%` burn (type); `-25%` radiation sickness; `-90%`
   husk infection (d 1, p 0.1). Its flow resistance 0.9, propulsion speed −0.75 and pressure
   protection 7000 are **not** shown.
5. **Assistant clothes** (`assistantclothes`,
   `Content/Items/Jobgear/Assistant/assistant_gear.xml`; the skill elements come
   **before** the damage modifier in the XML): `-5%` lacerations, `-5%` bite wounds, then
   `+5` for `SkillName.electrical`, `.helm`, `.mechanical`, `.medical`, `.weapons` in that
   (document) order — damage lines first regardless of element order.
6. **Captain's cap** (`captainscap1`, `Content/Items/Jobgear/Captain/captain_gear.xml`):
   `-10%` blunt trauma, lacerations, bite wounds; `+10` helm.
7. **Researcher outfit** (`researcherclothes`,
   `Content/Items/Jobgear/Commoner/commoner_gear.xml`; `nameidentifier="researcheroutfit"`,
   no `EntityDescription.researcheroutfit` text and no `description` attribute, so the
   description is empty): the name line is followed directly by `-5%` lacerations, `-5%`
   bite wounds, `+5` electrical, `+5` mechanical, `+5` medical (§9.4.5).
8. **Clown costume** (`clowncostume`, `Content/Items/Jobgear/Clown/clown.xml`): two
   modifiers on the type `damage` with d = p = 1 are skipped (step 1); only `-10%`
   explosion damage is shown.
9. **Backpack** (`backpack`, `Content/Items/Tools/tools.xml`), **hook** and **wooden
   leg** (`Content/Items/Jobgear/prosthetics.xml`, two `Wearable`s each): their wearables
   carry only stat values, so no equipment lines at all (the backpack lists its contents
   instead, `showcontentsintooltip`).
10. **Slip suit** (`slipsuit`, `variantof="combatdivingsuit"`,
    `Content/Items/Jobgear/Security/securityofficer_talent_items.xml`): its own
    `<Wearable>` has only sprites and three `<StatValue>`s (merged by position into the
    parent's), no `<clear/>`, so the merged element keeps the combat diving suit's four
    damage modifiers and the slip suit shows the same lines as the combat diving suit:
    `-25%` blunt trauma, gunshot wound, bite wounds, lacerations, bleeding, explosion
    damage; `-30%` burn (type); `-25%` radiation sickness; `-50%` husk infection. Its speed
    bonuses are not shown.

## 10. UI actions → simulation calls

| UI action | simulation call (all client-side, then the inventory state goes to the server, INV §13.4) |
|---|---|
| press on a slot | none (selection of items, §8.4) |
| release on an empty own slot of a type the item cannot use | INV §6.4 with the item's allowed slots, per dragged item until one succeeds |
| release on a slot | INV §4.4 (item inventory) / §6.6 (character slot) per dragged item: swap only for the first, combine flag, user = controlled; free hands first if the slot holds a stuck item (§6.11) |
| release over a focused container (world) | IC automatic put (INV §5, IC §5.2) per item; planters: plant one |
| release over a focused character | that character's INV §6.4 with `[Any]` per item |
| release elsewhere in the world | INV §8.1 drop per item (dropper = controlled), then dropped-stack request (INV §8.4) |
| release on health window / portrait | health window item drop (treatment / installation, `character-health.md`) |
| double click, number key, equip button | INV §12.3 quick action (choice and execution), with the allow flags of §8.6/§8.8 |
| sort / merge buttons | §4.4 (local moves, one inventory event) |
| drag a movable window or a container frame | none (UI only; frame offset property event for container frames, §4.3) |
| contextual order side icon click | crew order (hook) |

## 11. Interaction with other UI

- Other GUI components above the inventory in the update list win the mouse only where
  the inventory is not hit (§8.2).
- Message boxes that can be focused block the inventory under them.
- The crew command interface and the tab menu disable the inventory hover (§8.2) and the
  number keys (§8.8).
- The planter panel and the health window take drops (§8.5 steps 1–2).

## 12. Health interface boundary

Owned by `character-hud.md` §5–§7 (`character-health.md` covers simulation only):

- the portrait box (bottom-right info area, §2.11): click opens the own health window
  (only when nothing is dragged and the window is closed); a drop on it applies a
  treatment to oneself (§8.5 step 1); a green glow (`UIGlow`, `gui.Green` × 0.5) when
  hovered, tooltip = name (job);
- the health window is not the centred "health window area": it is 0.35 × 0.6 of
  min(UI width, H), bottom-right (own) or bottom-left at the lower inventory x (other
  character), its bottom p above the chat box (`character-hud.md` §7.2); while open the own inventory uses the Right layout (§2.5) and the drag label offers
  `UseTreatment`;
- items are dimmed while the window is open unless usable there (§5.2); double click and
  number keys turn into *use treatment* (INV §12.3);
- health-interface and prosthetic slots are drawn by the window's "augments and
  prostheses" panel (visible when its tick box is on) using §5.1, at positions from §2.8;
  their hover, drag and drop use the normal inventory input (they are part of the
  character inventory and visible only then, §2.10);
- the health bar, affliction icons and treatment list are out of scope.

## 13. Constants and data

### 13.1 Numbers

| name | value |
|---|---|
| reference resolution | 1920 × 1080; inventory scale divisor 2.5, GUI scale divisor 2 |
| slot sprite scale | 0.575 (source 119 × 120 → 68.425 × 69) |
| character slot spacing | int(5 g) |
| character interact inflate | 5 px |
| indicator height | int(15 u) |
| equip indicator sprite | 87 × 16; offset from slot edge 15 u |
| inventory top margin | int(15 g) above the first equip button |
| item grid slot / spacing | 60 u / 5 u (+ indicator height vertically) |
| sub-inventory spacing | (10 u, 26 u a); start offsets 35 u above / 10 u below; edge padding 20 u; hover inflate 10 u |
| sub-inventory open/close rate | +8/s, −5/s; hide at timer < 0.5, remove at < 0.25 |
| movable handle height | 40 u; indicator scale 1.25 u; colour (60, 60, 60) |
| icon inset | 10 px; max scale 2.0 |
| icon shadow | +2, +2, black × 0.6 |
| stack text inset | 4, 2 px |
| side icon | 25 g, margin 0.2, 1.2 sizes above the bottom |
| hotkey sprite | ×1.15 of the slot, text at (4.25 u, ⌈0.5 u⌉) |
| dragged icon | 64 g, max scale 1.5; label padding (40 g, 20 g), spacing 15 g |
| drop target glow | `UIGlow` in `gui.Green` |
| locked fill | (30, 30, 30, 100); lock icon scale ≤ 1, 0.7 of area height |
| tooltip margin | 10 px from the right/bottom screen edges |
| drop-sub-inventory keep-open | hide timer 2 s after a drop into it |
| double click | 0.4 s, distance max(15 × H/1080, 10) (GL §6) |
| healing cooldown overlay | 0.5 s (client) |

### 13.2 Install data used

`Content/UI/style.xml` (override order per US §1): `UIGlow` (InnerGlow.png 512 × 384,
slice 128,128,384,256), `InnerGlowSmall`, `OuterGlow`, `LockIcon`, `GUIDragIndicator`,
`GUIDragIndicatorHorizontal`, `ItemUI`, `GUIToolTip`, `SortItemsButton`,
`MergeStacksButton`, `EditContainerTagsButton`, `ContainedStateIndicator.Default`,
`.Spear`, `.Syringe`, `.Battery`, `.Bullet`, `.Tank`, `.Explosive` (each a None sprite
and a Hover sprite of 120 × 29 px), `InventorySlot.Headset`, `.InnerClothes`, `.Card`,
`.Head`, `.OuterClothes`, `.Bag`, `.LeftHand`, `.RightHand` (the prosthetic ones are
commented out in vanilla), fonts `Font`, `SmallFont`, `SubHeadingFont`, `HotkeyFont`
(size 12 at 1920 × 1080 via its `<Size>` table, US §2.3), colours of US §5.1. Fixed
sprites (not in XML): slot background, hotkey sprite and equip indicators in
`InventoryUIAtlas.png` (§2.1, §5.7, §6.4). Vanilla item data: `slotsperrow` (1–7),
`uilabel` (mostly empty), `containedstateindicatorstyle` (`bullet`, `tank`, `battery`,
`explosive`, `spear`, `syringe`, `default`), `containedstateindicatorslot`,
`showconditionincontainedstateindicator` (23 items),
`showtotalstackcapacityincontainedstateindicator` (3), `keepopenwhenequipped` (10 true),
`movableframe` (11), `<SlotIcon>` (20 files); no vanilla `<topsprite>`, `<backsprite>`,
`<bottomsprite>`, `<containedstateindicator>`, `<containedstateindicatorempty>`.

### 13.3 DLC plugin hooks

Three hook points exist for plugin assemblies (Home & Harbor, ARCHITECTURE §8.4): slot
background (after the indicators and quality glow), slot foreground (after the side
icons, before the stack count), and tooltip text (after the vanilla text is complete;
receives the item, the slot's items and the controlled character, may replace the text).
Abyssal provides the same three points in the same places.

## 14. Edge cases and quirks (reproduce)

1. **Quick action *drop* does nothing**: an equipped item with a single `Pickable`-derived
   component that cannot go to `Any` and is not handled by an earlier rule resolves to
   *drop* (vanilla: a toolbox held in a hand; a metal crate or duffel bag held in both
   hands); double click and the equip button then do nothing (no sound, no state change).
   A countdown field meant for a delayed drop only ever decreases. (INV §12.3 says
   "dropped after a delay by the UI"; that is not what 1.15.40.0 does — correction
   listed in §18.) Items with two `Pickable`-derived components (toolbelt: `Wearable`
   `Bag` + `Holdable` both hands; diving suit) resolve to *equip* even while equipped, so
   double-clicking a worn toolbelt takes it into both hands.
2. The equip button of a *drop* item still shows when it has more than one allowed
   combination (toolbox: right or left hand) but ignores clicks and keeps a stale
   tooltip (§6.4).
3. Layouts lag one frame behind a change of health window or selected character (§2.3);
   Right/Left positions are not refreshed when slots become hidden later.
4. Health-interface slots get Default-layout positions in the normal row (after the
   `Any` slots) before the health window override (§2.4 step 4); invisible unless the
   window is open.
5. The personal-area visibility test (§2.10 rule 3) never hides anything in game.
6. The third "can be put" case of the drop glow (an empty own slot of a wrong type with
   auto-move possible) never triggers: it tests a slot object for being absent, which
   never happens.
7. Sub-inventory total height uses integer division (capacity div columns), so a partial
   last row is outside the computed height: e.g. capacity 5 in 2 columns lays out 3 rows
   but clamps with 2 rows' height.
8. The contained-state indicator of a multi-slot container shows the fraction of
   **empty** slots.
9. Tooltip quality-stat list stops at the first zero stat.
10. Dropping on a wrong own slot that succeeds flashes the target slot red (and white
    first), even though the move succeeded.
11. The healing cooldown overlay grows upward from the slot's bottom edge (a negative
    height rectangle).
12. Drag-and-drop give of handcuffs (`handlocker`) to players is never allowed (bots and
    pets only).
13. Overlapping interact rects: first-entered slot keeps the selection (§8.3).
14. The hotkey sprite is drawn at 115 % size from the slot's top-left corner (not
    centred).
15. Character slot "colour" fields are never used (§1.1).
16. Equipment damage lines (§9.4.2): the skip test uses damage × probability multiplier
    but the shown value uses their minimum, so a modifier whose two multipliers cancel
    (0.5 and 2) shows nothing while it still changes damage in the simulation.
17. Only the first `Wearable` lists damage lines when it has any; every `Wearable` lists
    its skill lines (duplicates possible with two skill-bearing wearables).
18. A type entry is labelled with the affliction whose **identifier** equals the type
    (`burn`, `bleeding`, `stun`), not with a type name; `afflictiontype.<id>` is used only
    when no such affliction exists.
19. Damage lines show protection as a negative number (`-25%`), skill lines show bonuses
    as positive (`+10`); quality lines are positive with `%`.
20. Wearable lines are joined with a line break only after a non-blank description;
    quality lines always start with one (§9.4.5).

## 15. Test plan

### 15.1 Unit tests (hand-written fixtures)

- Layout: Default/Right/Left positions for the human slot list at 1920×1080, 1280×720,
  2560×1440, 3840×2160, 1366×768, 1280×1024 (aspect adjustment 0.85), with `hudscale` /
  `inventoryscale` 0.75 and 1.25, compared with §15.2 tables (computed independently by a
  float32 script); left shift rule of §2.4 step 3 (a fixture with many `Any` slots).
- Slot visibility rules of §2.10 (hands empty, two-handed, held-from-`Any`, health slots).
- Hotkey index assignment: `Any` slots in index order get 0…9; a custom slot list with
  more than ten `Any` slots leaves the extra ones without a working key; disabled slots
  get none.
- Item grid (§3.1) with and without a target rect, short last row, squaring.
- Sub-inventory placement (§3.2) incl. clamping at the left/right/top edges, the column
  growth loop, integer-division height, and the open-state animation endpoints.
- Indicator value formula (§5.3) for every branch, with fixtures for capacity 1,
  explicit slot, nested container, total stack capacity with/without sub-containers,
  empty-slot fraction.
- Tooltip text assembly (§9.3) against a fixture text table (our own strings), incl. ID
  card tags, quality, condition colour, modded package line, stack hints, contextual line.
- Equipment lines (§9.4) with hand-written item, affliction and text fixtures (our own
  identifiers and strings): identifier entries before type entries, document order,
  trimmed comma entries and kept duplicates; skip by product (d 0.5 / p 2 and d 2 / p 0.5
  skipped; d 1 / p 0.5 shown as `-50%`); value from the minimum; rounding ties to even
  (d 0.125 → `-88%`, d 0.875 → `-12%`), v = 0 dropped (d 0.996), increase shown as `+N%`
  (d = p = 1.5 → `+50%`; d 1.5 with p 1 → no line), d 0 → `-100%`; label from an affliction prefab for a type entry, from
  `afflictiontype.<id>`, and the raw entry; a modifier with empty lists gives no line;
  skill sums per identifier (case-insensitive, first casing kept), `+N` / `-N`, 0 dropped,
  `SkillName.` fallback to the identifier; damage lines before skill lines whatever the
  element order; first-`Wearable` rule for damage lines (first has modifiers → second's
  hidden; first has none → second's shown) and skill lines of both; joining with an empty
  description (no leading break) and with a `Quality` component first (blank line); colour
  ranges cover exactly the number and `%`.
- Install test (`#[ignore]`, `ABYSSAL_GAME_DIR`): the block-6 lines of `divingsuit`,
  `bodyarmor`, `ballistichelmet1`, `ballistichelmet2`, `exosuit`, `assistantclothes`,
  `researcherclothes`, `clowncostume`, `slipsuit`, `backpack` compared, as (number text,
  label key) pairs, with the lists of §9.4.8.
- Drop dispatch (§8.5): each branch calls the right simulation operation with the right
  flags (mock inventory recording calls); allow-combine rule; stop at max stack.
- Quick action dispatch from double click, equip button and number keys (§8.6, §8.8),
  incl. *drop* doing nothing.
- Sub-inventory open/hide bookkeeping timings (§8.9).
- Container type text (§4.5) from hand-written container tag prefabs and texts: no tag,
  one, two (sorted, joined by `containertype.two`), three (`containertype.multiple`);
  instance tags joined with prefab tags; `showincontainerui="false"` and tags without an
  English `tagname.` text ignored; `nameidentifier` sharing a base name counted once;
  tooltip text for one and for several tags; no line when `showcontainertype` is false,
  the label is empty or there is no `<GuiFrame>`; rebuild only when the text or the edit
  permission changes. Font module base heights 11 (Exo2-Bold 16 px) and 9 (Exo2-SemiBold
  12 px), install test.

### 15.2 Screenshot parity test at 1920 × 1080 (`hudscale` = `inventoryscale` = 1)

Scenario A: single player, vanilla human (`Human.xml` 23 slots), no health window, no
selection, inventory empty except an ID card in `Card`, a headset in `Headset`, a
jumpsuit worn in `InnerClothes`, a toolbelt in `Bag`, a wrench in `Any` slot 8 (not
held), a full stack of 12 rounds in `Any` slot 9; mouse parked over the world.

Derived values: u = 0.8, g = 1, slot 54 × 55, spacing 5, pitch 59, indicator height 12,
row y = 1003, equip button y = 984 (height 12), bottom-right info area x = 1756.

| index | type | rect (x, y, w, h) | interact rect | equip button rect | key |
|---|---|---|---|---|---|
| 0 | Card | 1697, 1003, 54, 55 | 1692, 998, 64, 65 | 1697, 984, 54, 12 | – |
| 1 | Headset | 1638, 1003, 54, 55 | 1633, 998, 64, 65 | 1638, 984, 54, 12 | – |
| 2 | Head | 1579, 1003, 54, 55 | 1574, 998, 64, 65 | 1579, 984, 54, 12 | – |
| 3 | InnerClothes | 1520, 1003, 54, 55 | 1515, 998, 64, 65 | 1520, 984, 54, 12 | – |
| 4 | OuterClothes | 1461, 1003, 54, 55 | 1456, 998, 64, 65 | 1461, 984, 54, 12 | – |
| 5 | LeftHand (hidden when empty) | 606, 1003, 54, 55 | 601, 998, 64, 65 | 606, 984, 54, 12 | – |
| 6 | RightHand (hidden when empty) | 665, 1003, 54, 55 | 660, 998, 64, 65 | 665, 984, 54, 12 | – |
| 7 | Bag | 1402, 1003, 54, 55 | 1397, 998, 64, 65 | 1402, 984, 54, 12 | – |
| 8 | Any | 724, 1003, 54, 55 | 719, 998, 64, 65 | 724, 984, 54, 12 | `1` |
| 9 | Any | 783, 1003, 54, 55 | 778, 998, 64, 65 | 783, 984, 54, 12 | `2` |
| 10 | Any | 842, … | 837, … | 842, … | `3` |
| 11 | Any | 901, … | 896, … | 901, … | `4` |
| 12 | Any | 960, … | 955, … | 960, … | `5` |
| 13 | Any | 1019, … | 1014, … | 1019, … | `6` |
| 14 | Any | 1078, … | 1073, … | 1078, … | `7` |
| 15 | Any | 1137, … | 1132, … | 1137, … | `8` |
| 16 | Any | 1196, … | 1191, … | 1196, … | `9` |
| 17 | Any | 1255, 1003, 54, 55 | 1250, 998, 64, 65 | 1255, 984, 54, 12 | `0` |
| 18–22 | health interface | hidden | | | |

(“…” = same y/size as the rows above.) Further derived checks for scenario A:

- outside indicator strip of slot x: (x + 4, 1063, 46, 12); the toolbelt's contained-state
  bar at (1406, 1063, 46, 12) is full (empty toolbelt = 6/6 empty);
- hotkey sprite of `Any` slot x: (x, 1003, 62, 63); key text origin (x + 3, 1004);
- inventory top = 969; lower inventory area = (563, 969, 1346, 111); item HUD area =
  (0, 61, 1920, 908);
- equip buttons drawn ("equipped" sprite): card, headset, jumpsuit, toolbelt (`Bag` +
  both hands = 2 combinations); "unequipped" sprite: wrench; none for the rounds (`Any`
  only); limb icons on Head and OuterClothes (empty);
- stack text `x12` right-bottom aligned in slot 9 (no text for the single wrench: max
  stack 1).

Scenario B: same, mouse moved onto the toolbelt slot until the pop-up is fully open
(≥ 0.25 s). Toolbelt capacity 6, `slotsperrow` 5 → 2 columns, 3 rows, upwards:

| sub slot | drawn rect | hit rect (with offset) |
|---|---|---|
| 0 | 1371, 901, 54, 55 | 1366, 889, 64, 77 |
| 1 | 1433, 901, 54, 55 | 1428, 889, 64, 77 |
| 2 | 1371, 826, 54, 55 | 1366, 814, 64, 77 |
| 3 | 1433, 826, 54, 55 | 1428, 814, 64, 77 |
| 4 | 1371, 751, 54, 55 | 1366, 739, 64, 77 |
| 5 | 1433, 751, 54, 55 | 1428, 739, 64, 77 |

Background frame (black × 0.8) = (1367, 735, 124, 225); hover area = (1358, 731, 142,
335); the Bag slot is drawn in hover state; the tooltip for the toolbelt is drawn above
the slot to its right (§9.1).

Scenario C (Right/Left layouts): grab a second human (both inventories fully visible
types, hands empty). Own inventory (Right): `Any` slots at x = 1319 + 59k, y 1003;
personal row y = 904 (equip button y 885): Card 1850, Headset 1791, Head 1732,
InnerClothes 1673, OuterClothes 1614, Bag 1555; hands (hidden) at 1319 and 1378, y 904.
Grabbed character (Left): personal y 904: Card 563, Headset 622, Head 681, InnerClothes
740, OuterClothes 799, Bag 858; `Any` x = 563 + 59k, y 1003; hands (hidden) RightHand
1094, LeftHand 1035, y 904.

Scenario D: a medium steel cabinet window (`relativesize` 0.25, 0.45, `ItemUI`): frame
(720, 297, 480, 486) before overlap prevention; content (745, 328, 430, 430); the grid
fills the inventory area of §4.2 step 6 — compare by screenshot (the label height depends
on font rasterisation). With the Humpback engineering cabinet in singleplayer: label
(745, 328, 346, 19) "MEDIUM STEEL CABINET", type line (745, 347, 346, 16) "Engineering
cabinet" in `TextColorDim`; no other text in the window (§4.5).

Other resolutions (derived, Default layout): 

| resolution | u | g | slot | spacing | row y | equip y | LeftHand x | first `Any` x | Card x |
|---|---|---|---|---|---|---|---|---|---|
| 1280×720 | 0.533 | 0.667 | 36×36 | 3 | 670 | 657 | 406 | 484 | 1133 |
| 1366×768 | 0.569 | 0.711 | 38×39 | 3 | 715 | 701 | 437 | 519 | 1210 |
| 2560×1440 | 1.067 | 1.333 | 72×73 | 6 | 1339 | 1314 | 812 | 968 | 2265 |
| 3840×2160 | 1.6 | 2.0 | 109×110 | 10 | 2006 | 1969 | 1206 | 1444 | 3393 |
| 1280×1024 | 0.646 | 0.807 | 37×37 | 4 | 970 | 955 | 371 | 453 | 1109 |

Screenshot comparison: crop the bottom 200 px, compare per slot with a tolerance of 1 px
on edges and a perceptual colour threshold (sprites are scaled with the same sampler,
`gui-layout.md` test plan); text glyphs compared by bounding box only.

### 15.3 Interaction parity (manual or scripted against the original)

- Each row of §10 performed in the original and in Abyssal from the same save; compare
  the resulting inventory states (INV §14 save) and the network inventory events (byte
  parity per INV §13 when recording is available).

## 16. UNVERIFIED (running game only)

1. Scenario A–C rectangles of §15.2: take a 1920×1080 screenshot of the original in the
   described state and measure slot backgrounds (pixel edges of sprite S).
2. Sub-inventory pop-up animation and its scissor (record 10 frames while hovering the
   toolbelt; the slots must slide up from behind the Bag slot and stop at y 751–901).
3. Healing cooldown overlay direction (apply bandages twice quickly; the overlay must
   shrink towards the bottom of each medical slot).
4. Double-clicking a toolbox held in one hand (or a metal crate held in both) does
   nothing and plays no sound; hovering the toolbox's equip button shows no new tooltip
   (§14 quirks 1–2). Double-clicking a worn toolbelt moves it into both hands.
5. Hotkey number glyph position and size in `HotkeyFont` 12 (zoom on slot 8 at
   1920×1080; text top-left at (727, 1004) ± font bearing).
6. Tooltip box position above bottom-row slots (hover slot 8: box bottom-left at
   (778, 1003)).
7. Drag label box geometry (OuterGlow padding) — drag a wrench over open floor and
   measure.
8. Container window text (§4.5): in the Humpback, open the engineering cabinet at
   1920 × 1080 (window not moved, no other frame open) and confirm that the window shows
   only "MEDIUM STEEL CABINET" and "Engineering cabinet" (no hull name), with text rects as
   in Scenario D; hover the type line to see the tag description tooltip. Repeat after
   carrying a portable container into another room: nothing changes.
9. Equipment lines (§9.4): in the original, English, 1920 × 1080, put a diving suit, body
   armour, ballistic helmet (both variants), exosuit, assistant clothes, researcher
   outfit, clown costume, slip suit and backpack into the inventory and hover each.
   The block-6 lines must match §9.4.8 in content and order; there must be no line for
   speed, flow resistance or depth and no header; the researcher outfit's first
   protection line must sit directly under its name (no blank line); zooming in, only
   the number with its `%` (or the `+N` of a skill) is green (154,213,163) and the label
   is in the tooltip text colour (228,217,167). Also confirms that the shipped build
   matches the public source here.
10. Prefab tooltip skill order (§9.4.7, store boundary): hover the assistant clothes in an
    outpost store in two separate game launches; the five skill lines may come in a
    different order between launches (randomised string hashing).

## 17. Decisions for the user

None. Everything above is either settled from the reference/install or a running-game
check (§16). (No in-game inventory toggle exists to decide on, §2.12; dead code paths —
Center layout, top/bottom/back container sprites — are listed so that mods using them
still work, at the implementer's discretion only for the Center layout, which is
unreachable.)

## 18. Ledger notes (to apply)

- `Barotrauma/BarotraumaClient/ClientSource/Items/Inventory.cs`: "Visual slots, slot
  drawing order (background, drop glow, condition/contained indicators, quality glow,
  highlight, icon, side icons, stack count, cooldown, hotkey), item grid layout,
  sub-inventory placement/animation/scissor/hover area, movable windows, mouse-on
  inventory, cursor, slot input (hover, selection, press, double click), drag visual and
  label, drop dispatch, slot tooltips. (spec: docs/specs/inventory-hud.md §1, §3, §5,
  §7–§9)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/CharacterInventory.cs`: "Layouts
  (Default/Right/Left, Center unused), slot visibility, limb and hand icons, equip
  buttons, locked overlay, hotkey assignment and keys, sub-inventory show/hide and
  keep-open, quick action UI effects; Drop action is a no-op. (spec:
  docs/specs/inventory-hud.md §2, §6, §8.6–§8.9, §14)" (keeps the INV §12.3 note)
- `Barotrauma/BarotraumaClient/ClientSource/Items/ItemInventory.cs`: "Background frame
  and black background / back, top, bottom sprites. (spec: docs/specs/inventory-hud.md
  §3.1, §7)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Inventory.cs`: add "Client sprite
  constants (slot, hotkey, equip indicators), ItemSlot.ShowEquipButton. (spec:
  docs/specs/inventory-hud.md §2.1, §5.7, §6.4)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/ItemContainer.cs`: "Window
  contents (label, container type, sort/merge/tag buttons, inventory area), sort and merge,
  slot icons, keep-open rule, contained-state indicator value and sprites. (spec:
  docs/specs/inventory-hud.md §4, §5.3, §8.9)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/ItemComponent.cs`: add
  "GuiFrame loading, drag handle, alternative layout (summary). (spec:
  docs/specs/inventory-hud.md §4.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Item.cs`: add "Active HUD layout and
  overlap prevention call, inventory icon colour. (spec: docs/specs/inventory-hud.md
  §4.3, §5.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Characters/CharacterHUD.cs`: add "Inventory
  draw/update conditions, layout choice, lock, portrait click (hook). (spec:
  docs/specs/inventory-hud.md §2.3, §2.12, §7, §12)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/HUDLayoutSettings.cs`: add "Areas used by
  the inventory (info area, chat box, lower inventory area, item HUD area, inventory top).
  (spec: docs/specs/inventory-hud.md §2.11)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUI.cs`: add "PreventElementOverlap,
  mouse-on cut by inventory, front layer draw position. (spec:
  docs/specs/inventory-hud.md §4.3, §7, §8.2)"
- `Barotrauma/BarotraumaClient/ClientSource/GUI/GUIStyle.cs`: add "Item frame margin,
  top bar height, frame offset. (spec: docs/specs/inventory-hud.md §4.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Quality.cs`,
  `.../Components/GeneticMaterial.cs`: add "Tooltip additions. (spec:
  docs/specs/inventory-hud.md §9.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/Wearable.cs`: add "Tooltip
  equipment lines: damage protection per affliction entry (skip by product, value from
  the minimum, sign, label lookup), skill bonus lines, first-Wearable rule, line joining.
  (spec: docs/specs/inventory-hud.md §9.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Wearable.cs`: add "Damage,
  skill and stat children and pressure protection: which of them the item tooltip shows
  (only damage and skill). (spec: docs/specs/inventory-hud.md §9.4.1, §9.4.6)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Health/DamageModifier.cs`: add
  "Attributes used by the item tooltip; comma-list parsing. (spec:
  docs/specs/inventory-hud.md §9.4.1–§9.4.2)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/ItemPrefab.cs`: add "Prefab tooltip
  (store boundary): wearable lists from every Wearable element, hash-ordered skills.
  (spec: docs/specs/inventory-hud.md §9.4.7)"
- `Barotrauma/BarotraumaShared/SharedSource/Plugins/Services/HookDelegates.cs`: add
  "Inventory slot draw and tooltip hooks. (spec: docs/specs/inventory-hud.md §13.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/ContainerTagPrefab.cs`: add "Container
  type text and tooltip shown in container windows; no hull name in item windows. (spec:
  docs/specs/inventory-hud.md §4.5)"

Corrections for other specs (apply with this change):

- `inventory.md` §12.3: "else *drop* (dropped after a delay by the UI)" → "else *drop*,
  which does nothing in 1.15.40.0 (inventory-hud.md §14 quirk 1)".
- `item-containers.md` §2.2: "the UI spec owns the formula" → "formula:
  inventory-hud.md §5.3".

## Implementation status (Abyssal)

Code:
- Content: `crates/abyssal-content/src/prefabs/inventory.rs` (`ContainerUiAttrs` in
  `ItemContainerDef::ui`: `slotsperrow`, sort/merge/type switches, `uilabel`, indicator
  attributes, `keepopenwhenequipped`, `movableframe`, the `<GuiFrame>` element),
  `crates/abyssal-content/src/prefabs/inventory_ui.rs` (`ItemPrefab::inventory_ui`:
  `<InventoryIcon>`, `inventoryiconcolor`, `containercolor`,
  `usecontainedinventoryiconcolor`, condition bar/tooltip switches,
  `showcontentsintooltip`, name/description identifiers, `Wrecked` category, `<SlotIcon>`
  per container incl. sub-containers).
- Simulation (`crates/abyssal-sim/src/sim/inventory/player.rs`): the indicator value of
  §5.3 (every branch, quirk 8), the quick action of INV §12.3 (choice with the allow
  flags of §8.6/§8.8, execution, stopping rules, *drop* doing nothing), the slot drop of
  §8.5 step 5 (wrong-own-slot redirect, allow-combine rule, swap only for the first item,
  stop at the max stack), the world drop/put/give of §8.5 step 3, sort and merge (§4.4).
  `Simulation` API: `quick_context`, `quick_action_choice`, `quick_action`,
  `indicator_value`, `drop_on_slot`, `put_into_target`, `drop_items`, `can_put_in_slot`,
  `container_can_take`, `character_can_take_any`, `stack_limit`, `stuck_in_hand`,
  `sort_container`, `merge_container`.
- Interface (`crates/abyssal-ui/src/hud/inventory/`): `layout.rs` (§1.3 scales, §2.1–§2.11
  Default/Right/Left layouts, HUD areas, §3.1 grid, §3.2 sub-inventory placement and
  animation offset), `mod.rs` (state of §1.2, §2.3 layout lag, §2.10 visibility, §3.3
  hover areas, §3.5 movable windows (placement, handle; dragging the handle is not wired),
  §4.2 window frame/content/label/sort and merge buttons, frame dragging, §8.2–§8.6,
  §8.8, §8.9, §5.8 flashes, close by clicking outside), `draw.rs` (§5.1–§5.4, §5.7 hotkey,
  §6.1–§6.5, §7 order, §3.4 scissor, §8.4 drag visual and label), `tooltip.rs` (§9.2,
  §9.3), `model.rs` (the frame model and the `InventoryBackend` the client implements).
  `Ui::draw_tooltip_at` draws rich-text `GUIToolTip` boxes (§9.1 bottom-right placement).
- Client (`crates/abyssal/src/view/inventory.rs`, `viewer.rs`): the model from the
  simulation and prefabs (names `EntityName.*` with fallbacks and the wrecked format,
  descriptions, icons, indicator values, slot icons), the backend over `Simulation`, UI
  sounds (`PickItem`, `PickItemFail`, `DropItem`, `Select` for sort/merge), mouse
  consumption (mouse buttons removed from the world's hits and `cursor_over_ui` set over
  the inventory or a window, unless an item is dragged to the world, §4.1 of
  `interaction.md`), Escape closes a container window before quitting. Debug key K gives
  the controlled human the §15.2 scenario A equipment; spawned humans get their ID card
  equipped in the Card slot (INV §6.10).

Tests: `layout.rs` (scenario A rects, equip buttons, strips, inventory top and areas at
1920×1080; scenario C Right/Left; the "other resolutions" table; HUD/inventory scale
settings; the left shift of §2.4 step 3; grid with/without target and squaring; scenario B
pop-up rects, hit rects, background frame, closed offset, quirk 7 height; column growth
and edge clamping), `tests.rs` (mock backend: mouse-on-inventory, drag and drop to a slot,
take half/one, drop back on the source, outside drops (floor, container, give, blocked
with a selected item), double click and its timing, the silent *drop*, number keys, equip
button, toolbelt pop-up open/hide timing and sub-slot selection, visibility and hotkey
indices, tooltip lines), `sim/inventory/tests.rs` (indicator branches, quick action
equip/unequip/drop quirk/toolbelt, moves between inventories, put to a held toolbox, slot
drops, restricted sub-slot refusal, sort/merge), ignored install test
`view::inventory::install_tests::every_inventory_sprite_and_style_loads` (every style,
font, atlas sprite, item icon, slot icon, indicator style and frame style of §13.2).
Screenshots (`play --sub Humpback --step move:960,540 --step key:h --step wait:60 --step
key:k --step wait:30 --screenshot …`): scenario A row, the toolbelt pop-up with its
tooltip, a medical cabinet window with sub-container slot icons, drag and drop into it,
the toolbelt double-click quirk — checked by eye; no pixel comparison with the original
yet (§16).

Assumptions and deviations:
1. "Mouse on inventory" is computed from the current frame's geometry, not the previous
   frame's flag (§8.1 step 3); invisible in practice.
2. The selection test runs at the start of the release step: a drop only goes to a slot
   the mouse is on (a selection left over from a fast move is ignored).
3. The icon wobble of a highlight (§5.2 rotation) is not drawn: the UI draw list has no
   rotated quads.
4. The window label height is measured while drawing; the inventory area is re-laid out
   the next frame. Label widening (§4.2 step 4), the label-below-buttons case and frame
   growth are not done; overlap prevention handles the single window only (clamped into
   the item HUD area).
5. Item names in the tooltip, drag label and sorting use the active language; interacting
   access rules (INV §6.13), healing cooldown, mod package lines and the DLC plugin hooks (§13.3) are hooks (no data yet).
6. Drag-and-drop give: allowed to any other character with an inventory (single player),
   never for `handlocker` items (no bots or pets exist).
   Done 2026-12-22: stolen items, quality, recipe lines, skill hints (§9.3 step 9, also in the
   store's tooltips) and the icons of items to be ignored or deconstructed with their undo click
   (§5.6 steps 1–2, `HudOutput::order`).
7. The cursor kinds of §8.10 and the camera freeze are not done (the view keeps the system
   cursor and its own camera).

Container type line (§4.5, added after the machine-interface work):
`crates/abyssal-content/src/container_tags.rs` (`ContainerTag` files, `nameidentifier`,
`showincontainerui`, the line of 0/1/2/3+ names with `containertype.two`/`.multiple`, the
tooltip from `tagdescription.*`), loaded by the client (`play::Content::container_tags`),
built from the item's instance and prefab tags for framed windows with `showcontainertype`
and a label, drawn under the label in `SmallFont` / `TextColorDim` (the inventory area
shrinks by its height) with its tooltip on hover. Not yet: "exists in English" is checked
with the current language's texts (English fallback), the rebuild on a tag change, the tag
edit button.

Equipment lines (§9.4, added after the user reported that armour tooltips show no
protection): `crates/abyssal-ui/src/hud/inventory/equipment.rs` (`wearable_lines`: skip by
product, value from the minimum, f32 → f64 round half to even, sign texts, labels from the
affliction prefab / `afflictiontype.<entry>` / the entry as written, skill lines with
`SkillName.<id>` falling back to the identifier, damage before skills per component,
first-`Wearable` rule for damage lines, skill lines of every `Wearable`), `tooltip.rs`
(block 6: description, then the equipment lines with the §9.4.5 joining rule, number and
`%` in `gui.Green`, label in the tooltip colour, then the contents list). Data:
`WearableDef::skill_modifiers` (summed per identifier ignoring case, first order and
casing) and `DamageModifier::written_identifiers` / `written_types` (entries as written)
in `abyssal-content`; the client (`view/inventory.rs`) fills `HudItem::equipment` with the
pinned texts and the affliction prefabs, and `HudItem::contents` (the contents list moved
out of the description so the equipment lines go before it). Tests: `equipment.rs` (skip,
minimum, rounding, signs, entry order and labels, sums, first-`Wearable` rule), `tests.rs`
`tooltip_equipment_lines` (joining, blank description, order before the contents, colour
range), install test `abyssal-ui/tests/equipment_lines_install.rs` (the §9.4.8 examples
as (number, text key) pairs; passes on 1.15.40.0). Not yet: the `Quality` stat lines (no
quality data, so the hook adds nothing), the hotkey lines, the prefab tooltip of §9.4.7 (no store yet).
`GeneticMaterial` (2026-12-22): names and descriptions of genes, of the gene inside and of tainted
ones (`view/inventory.rs` `gene_texts`, `genetics.md` §6).
Settled 2026-12-21: the examples of §9.4.2 step 4 and §15.1 now follow step 3 (value from
min(d, p)): d = 1.5 alone gives no line, d = p = 1.5 gives `+50%`; code and tests agree.
The health-interface slots (2026-12-22): shown in the health window's panel under their limbs, dimmed
over an intact limb, with hover, dragging and tooltips (`prosthetics.md`, status).
Not yet: column widths for very large slot scales,
the equip confirmation dialog, the container tag edit button,
the `<AlternativeLayout>`/linked frames, saving frame offsets, the Center layout (dead).

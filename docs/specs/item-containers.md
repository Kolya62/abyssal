# Item containers (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes the `ItemContainer`
item component: its attributes and defaults, the containable rules, sub-containers and
per-slot limits, how items are inserted and removed and what that triggers, its per-tick
behaviour (contained-item status effects, auto-injection, signals), the physical
positions of contained items, access and auto-interaction, spawning contents, the
`.sub`/save state and the vanilla containers.

Generic inventory rules (slots, stacks, stack sizes, put/swap/combine/drop, character
inventories, the inventory network body) are in `inventory.md` ("INV §n"). Drawing of
contained items is in `map-entity-prefabs.md` §4.8 (attributes shared with this spec are
defined here, drawing math there). The container's inventory window (grid, icons,
indicators, sort/merge buttons) belongs to a later UI spec; it appears only as hooks.

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (open points: §16).

Related: `inventory.md`, `map-entity-prefabs.md` (§4.8 container drawing, §4.5 contained
sprites), `submarine-format.md` (§6.3 container contents at load, §4.2 id remap),
`status-effects.md` (in progress; effect types `OnInserted`, `OnRemoved`, `OnActive`,
`OnContaining`, `OnWearing`, `OnContained`, `OnNotContained`, `OnUse`, `OnSuccess`;
target types `This`, `Contained`, `Hull`, `Character`, `NearbyItems`, `NearbyCharacters`,
`Parent`), `signals.md` / `signal-components.md` (outputs and inputs), `game-loop.md`
(item update, component update, broken update, coroutine stage), `physics.md` (bodies,
`SetTransformIgnoreContacts`), `handheld-weapons.md` (magazines, flashlight attachments),
`random.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`.

## Sources

- `S/Items/Components/ItemContainer.cs`, `C/Items/Components/ItemContainer.cs`
- `S/Items/ItemInventory.cs`, `V/Items/ItemInventory.cs`, `C/Items/ItemInventory.cs`
- `S/Items/RelatedItem.cs` (the `<Containable>` element)
- `S/Items/Item.cs` (own inventories, contained-item queries, `OnContained` effects,
  removal), `S/Items/ItemPrefab.cs` (`PreferredContainer`, stack sizes)
- `S/Items/Components/ItemComponent.cs` (select/pick/combine defaults, required items)
- `S/GameSession/AutoItemPlacer.cs` (hook only)
- `S/Networking/EntitySpawner.cs`, `V/Items/Item.cs`, `C/Items/Item.cs` (spawn data,
  inventory events)
- Install data: `Content/Items/Containers/containers.xml`, `Content/Items/Tools/tools.xml`,
  `Content/Items/Weapons/weapons.xml`, `Content/Items/Diving/divinggear.xml`,
  `Content/Items/Jobgear/**`, survey of all 272 `<ItemContainer>` elements in vanilla
  item XML (§14).

## 1. Model

An `ItemContainer` component owns one inventory (INV §2.1) whose owner is the item. An
item may have several `ItemContainer` components (each with its own inventory; the
first is the item's "own inventory", INV §1). The component keeps, besides the
inventory:

- per-slot **restrictions**: max stack size, containable list, auto-inject flag (§3);
- the list of **active contained effects**: (contained item, status effect, exclude
  broken, exclude full condition, blame equipper for death) (§6);
- the list of **contained entries** used for positions and drawing: (item, hide, optional
  item position, rotation) in draw order (§6.1);
- spawn state: `AlwaysContainedItemsSpawned` (§9);
- cached: has signal connections (§7.3), the set of all containable identifiers, the
  last refresh position/rotation (§8.3), the auto-inject cooldown (§7.2).

## 2. Attributes

All are read case-insensitively from the `<ItemContainer>` element (`xml-reading.md`).
"Saved" = written to `.sub`/saves and read back from them (instance value), otherwise the
prefab value always applies.

### 2.1 Simulation attributes

| attribute | type | default | saved | meaning |
|---|---|---|---|---|
| `capacity` | int | 5 | no | main slots; negative → 0 (§3.1) |
| `maxstacksize` | int | 64 | no | container limit per main slot; < 1 → 1 |
| `hideitems` | bool | true | no | contained items invisible; the component is drawable iff false |
| `itempos` | vec2 | 0,0 | no | position of the first contained item, pixels (§8) |
| `iteminterval` | vec2 | 0,0 | no | spacing between contained items (§8) |
| `itemsperrow` | int | 100 | no | grid row length when both interval axes are set |
| `itemsuseinventoryplacement` | bool | false | no | drawing hook (`map-entity-prefabs.md` §4.8) |
| `itemrotation` | float, degrees | 0 | no | rotation of contained bodies (§8) |
| `drawinventory` | bool | true | no | the window is shown when selected (UI); quick actions skip containers that don't draw (INV §12.3) |
| `allowdraganddrop` | bool | true | no | combining by a user is refused when false (§5.3) |
| `allowswappingcontaineditems` | bool | true | no | copied into the inventory at load (INV §4.7) |
| `quickusemovesitemsinside` | bool | true | yes | INV §12.3 |
| `autointeractwithcontained` | bool | false | no | §11.2 |
| `autointeractwithcontainedtags` | identifier list | empty | yes | §11.2 |
| `allowaccess` | bool | true | no | §11.1 |
| `accessonlywhenbroken` | bool | false | no | §11.1 |
| `allowaccesswhendropped` | bool | true | no | §4 |
| `containablerestrictions` | identifier list | empty | yes (editable) | bots only (§12) |
| `autofill` | bool | true | yes (editable) | automatic item placement (§12) |
| `spawnwithid` | string | empty | no | §9 |
| `spawnwithidwhenbroken` | bool | false | no | §9 |
| `spawnwithidonce` | bool | false | no | §9, §10 |
| `autoinject` | bool | false | no | §7.2 |
| `autoinjectthreshold` | float | 0.5 | no | §7.2 (fraction of health) |
| `removecontaineditemsondeconstruct` | bool | false | no | deconstruction hook |
| `extrastacksize` | int | 0 | yes (attribute `ExtraStackSize`) | inventory extra stack size (INV §3.2), ≥ 0 |
| `slotsperrow` | int | 5 | no | UI layout |
| `showsortbutton`, `showmergebutton` | bool | true | no | UI |
| `showcontainertype` | bool | capacity ≥ 8 when absent | no | UI |

Plus the generic item component attributes (`canbeselected`, `canbepicked`,
`pickingtime`, `msg`, required items, `lockguiframeposition`, …) from the component spec.

`Capacity` read back after construction is the **total** slot count (main +
sub-containers); a separate *main container capacity* keeps the raw attribute value
(not clamped). `Locked`, `ContainedItemCount`, `ContainedNonBrokenItemCount`
(condition > 0) and `IsFull` (every slot non-empty) are exposed to status effects and
conditionals.

### 2.2 Client-side attributes (hooks)

`containedspritedepth` (−1), `containedspritedepths` (list) — drawing,
`map-entity-prefabs.md` §4.8. `uilabel`, `containedstateindicatorstyle`,
`containedstateindicatorslot` (−1), `showcontainedstateindicator` (true),
`showconditionincontainedstateindicator` (false),
`showtotalstackcapacityincontainedstateindicator` (false), `keepopenwhenequipped`
(false), `movableframe` (false) — UI. Child elements `topsprite`, `backsprite`,
`bottomsprite`, `containedstateindicator`, `containedstateindicatorempty`, `sloticon`
(`slotindex`, −1 = every slot), `<SubContainer><SlotIcon>` (icon for that sub-container's
slots) — UI. The contained-state indicator value (also used by INV §12.3 "put to equipped
item" priority) is: the container's own condition fraction if
`showconditionincontainedstateindicator`; otherwise based on the target slot
(`containedstateindicatorslot`, at least 0) — formula: `inventory-hud.md` §5.3 (a
multi-slot container shows the share of **empty** slots).

## 3. Child elements and slots

### 3.1 Slot layout

Slots are numbered: first the `capacity` main slots, then for each `<SubContainer>` in
document order its `capacity` (default 1) slots. Every slot has a restriction record:

| slots | max stack size | containables | auto inject |
|---|---|---|---|
| main | the container's `maxstacksize` | the container's `<Containable>` list | false |
| sub-container | its `maxstacksize` (default: the container's) | its own `<Containable>` children | its `autoinject` (default false) |

All main slots share **one** containable list (a reload of containable restrictions by
an upgrade replaces entries in place for all main slots; hook for the upgrade spec; the
client may also reset sub-container slot limits when an upgrade has
`<clearsubcontainerrestrictions>`). The container "has sub-containers" if any
`<SubContainer>` exists; it "can auto-inject from sub-containers" if any has
`autoinject`.

### 3.2 `<Containable>`

Each child `<Containable>` (case-insensitive) is a related-item definition with type
"contained":

| attribute | default | meaning here |
|---|---|---|
| identifiers: first present of `items`, `item`, `identifiers`, `tags`, `identifier`, `tag` | empty | identifiers **or** tags that match (comma list) |
| excluded: first present of `excludeditems`, `excludeditem`, `excludedidentifiers`, `excludedtags`, `excludedidentifier`, `excludedtag` | empty | identifiers or tags that never match |
| `allowvariants` | true | an item whose prefab is a variant of a listed identifier matches |
| `characterinventoryslottype` | `None` | only meaningful for items in character inventories (never here) |
| `excludebroken` | **true** | effects of this entry skip contained items with condition ≤ 0 |
| `excludefullcondition` | false | effects skip full-condition contained items |
| `hide` | false (only if present) | the matched item is not drawn |
| `itempos` | none (only if present) | per-item position (§8.2) |
| `rotation` | 0 | per-item rotation, degrees (§8.2) |
| `setactive` | false | §5.5 |
| `blameequipperfordeath` | false | kill credit hook (health spec) |
| `allowbotrefills` | true | AI hook |
| `<StatusEffect>` children | — | §6 |

The legacy attribute `name` (item names) is converted to identifiers with an error
message (an unknown name is kept as a tag). An element with neither identifiers nor
excluded identifiers is a content error and is skipped. An element with **only**
excluded identifiers is kept and matches nothing (derived).

### 3.3 Matching

An item matches a containable entry iff: its identifier is not excluded and none of its
tags is excluded; (character-inventory slot type check, not applicable here); and its
identifier is listed, or one of its tags is listed, or (`allowvariants`) its prefab is a
variant of a listed identifier. Prefab matching is the same using the prefab's tags.
Matching by a single identifier-or-tag (used by "find a suitable sub-container",
§12): the slot has no list, or some entry lists that exact name and does not exclude it.

A slot accepts an item (restrictions only) iff its containable list is empty or any entry
matches. A container with no `<Containable>` at all accepts everything in its main slots.

## 4. Can be contained

- **In a given slot**: index in range; if `allowaccesswhendropped` is false and the
  container item's physics body exists and is enabled (lying loose in the world) → no;
  the slot's restriction matches.
- **Anywhere**: the same drop rule; any slot's restriction matches.
- Prefab versions skip the dropped rule.

## 5. Inventory operations specific to containers

### 5.1 Slot choice and slot check

*Can be put in slot* (item, i, ignore condition): not self-containing (INV §4.1); index in
range; §4 for slot i; the slot-level check INV §3.4 (which uses the item's max stack size
for this inventory, INV §3.2); **and** the slot holds fewer items than its restriction's
max stack size. So the effective stack limit is min(INV §3.2, slot max stack size).

*Find an allowed slot*: refused if self-containing, already in this inventory, or not
containable anywhere (§4). Then **stack first**: the first non-empty slot that passes
the check; else the first slot that passes.

Prefab probes: §4 (prefab, slot) and the prefab slot probe (INV §3.5) and fewer than the
slot limit; "how many" uses max = min(INV §3.2, slot limit). *Is full* with stacks uses
the same minimum.

### 5.2 Put wrappers

Both automatic put (INV §4.3, the slot-combination list is ignored) and put-at-slot
(INV §4.4) run the generic operation **without** on-inserted effects, then, if the item
was put (for put-at-slot: and the item's parent inventory is now this one; a combine
that consumed the item does not count):

1. if some character (searched in the global character list order) still holds the item
   in a hand, it is unequipped from that character (INV §6.9) — normally already done by
   the drop in INV §4.5;
2. the component becomes active;
3. the insertion handler runs (§6.1) with the caller's on-inserted flag;
4. server: karma hook "item contained" (item, container item, user).

### 5.3 Combining an item into the container

When an item is combined with the container item (INV §9.1; e.g. dropping ammunition on a
gun slot, job child items):

1. a user is given and `allowdraganddrop` is false → refused;
2. no slot restriction matches the item → refused;
3. a user is given and cannot access this inventory (INV §6.13) → refused;
4. the **container's own item** has a genetic material component, or is a planter that
   has not been placed → refused (their own specs; planters: `growables.md` §4);
5. automatic put (§5.2); success → the component is active, and if `hideitems` and the
   item has a body, the body is disabled. Accepted.

### 5.4 Removal handler

Called whenever an item leaves this inventory (INV §4.6):

1. for each active contained effect of that item that passes the effect check (§6.2):
   apply it with type `OnRemoved`, dt 1.0;
2. the item's *on-inserted effects applied* flag is cleared;
3. its active effects and contained entry are removed;
4. contained positions refreshed (§8) for the container item;
5. the item's status-effect overrides are reset (status-effects hook);
6. active = has signal connections, or any active contained effect remains, or any
   contained item has a physics body;
7. HUD refresh hook; "contained items changed" event (hook for other components).

### 5.5 Contained items kept active (`setactive`)

*Set contained active* (on/off) does something only if any containable entry (main or
sub-container) has `setactive`. For each contained item whose **first** matching entry of
its slot has `setactive`: every component of that item gets that active state; its body
(if any) is enabled or disabled accordingly, and when enabled its physics (collisions) is
disabled. When switching on, the container's flip handler runs (§8.4).

- On **equip** of the container item: the component becomes active; contained items are
  set active iff the character has the container equipped in a hand slot, else inactive.
- On **drop**: the component becomes active; contained items set inactive.
- After an **insertion** (§6.1) while the component is active and the root inventory owner
  is a character holding the container in a hand: set active.

Vanilla: flashlights attached to the SMG, harpoon gun and assault rifle light up while
the gun is held.

## 6. Insertion handler and contained-item effects

### 6.1 Insertion

Input: the inserted item, *trigger on-inserted effects* (default true). In order:

1. Slot index = first slot containing the item. If valid and the slot has a containable
   list: remove the item's previous active effects; for **each** matching entry in list
   order — the **first** matching entry also decides hide / item position / rotation —
   for each of its status effects: add an active effect (item, effect, entry's exclude
   broken, exclude full condition, blame equipper); if triggering: unless the container's
   submarine is loading, or the container is restoring saved contents (§10.2), or the
   item's *on-inserted effects applied* flag is already set: if the effect check passes
   (§6.2), apply it with type `OnInserted`, dt 1.0. After each matching entry, if
   triggering, set the item's flag (saved with the item; it prevents repeating the effects
   when an existing character with its items spawns again mid-round).
2. Contained entry: (item, hide = first match's `hide` or false, item position = first
   match's `itempos` or none, rotation = first match's `rotation` or 0); any previous entry
   of the item is removed. If `hideitems`: appended (order irrelevant). Otherwise inserted
   before the first entry whose item's slot index is ≥ this item's slot index (draw order
   by slot; ties keep the new item first).
3. Planter (the container's item has one): analytics hook only (`growables.md`).
4. Active = has signal connections or any active effect or any contained item has a body.
5. §5.5 third rule.
6. If the item's horizontal flip differs from the container item's, the item is flipped
   horizontally (not relative to the sub); same vertically.
7. Contained positions of the container item refreshed (§8).
8. HUD hook; "contained items changed" event.

### 6.2 Effect check and targets

An active contained effect applies only if: not (exclude broken and the contained item's
condition ≤ 0); not (exclude full condition and the contained item is at full
condition). Targets are collected fresh each time:

- `This` → the container item and all its components (its property objects);
- `Contained` → the contained item and its components;
- `Hull` → the container item's current hull (if any);
- `Character` → the character whose inventory directly holds the container item (if
  any);
- `NearbyItems` / `NearbyCharacters` → found around the container item's world position
  (status-effects spec).

The effect is applied with the container item as the entity, so its own conditions,
intervals and type filter (an effect only runs for the action type it declares) are the
status-effect spec's concern.

### 6.3 Contained items' own `OnContained` effects

Independently of the container, every item runs its own `OnContained` effects in each of
its updates while it has a parent inventory (any inventory, including a character's),
and `OnNotContained` while it has none (`game-loop.md` item update, right after `Always`).
The character passed is the owner of a character parent inventory, else none; for
`Character` targets of `OnContained`, the target is the owner of the character parent
inventory. An item with such effects never goes inactive (§7.4 does not apply to the
contained item's own update). Owned by `status-effects.md`.

## 7. Per-tick behaviour

### 7.1 Update order (component update, when active)

1. Retry spawning contents (§9) if pending.
2. Signals (§7.3) if the item has the signal connections.
3. Location branch:
   - the container item is **directly** in a character inventory: refresh positions if
     needed (§8.3); auto-injection (§7.2);
   - else the container item has an enabled body: refresh positions if needed, only while
     the body is awake;
   - else, with no signal connections and no active contained effects: the component
     becomes **inactive** and the update ends.
4. For each active contained effect passing §6.2: apply type `OnActive` (dt), then type
   `OnContaining` (dt); and if the container item has a `Wearable` that is active (worn),
   type `OnWearing` (dt).

When the container item is broken (condition ≤ 0) and the component does not update when
broken, the broken update runs the same update **if the component is active** (so
`OnContaining` effects and positions keep working on broken containers).

### 7.2 Auto-injection

Only while the container item is directly in a character inventory and (`autoinject` or
any sub-container has `autoinject`):

1. cooldown −= dt (starts at 1.0 s; keeps decreasing while conditions fail);
2. when cooldown ≤ 0 and the inventory owner is a character that is not dead, whose
   health percentage / 100 ≤ `autoinjectthreshold`, and who has the container item
   equipped (non-`Any` slot): inject — with `autoinject`, every contained item; otherwise
   every item in the auto-inject sub-container slots (slot order). Injecting an item: its
   `OnSuccess` effects then its `OnUse` effects (dt 1.0, character = the owner, use target
   = the owner), then its genetic material (if any) is equipped to the owner. Cooldown =
   1.0 s.

Vanilla: `autoinjectorheadset` (1 slot, `chem,syringe`), `pucs`, `genesplicer`.

### 7.3 Signals (`signals.md` hook)

The item "has signal connections" if its connection panel has a connection named
`contained_conditions`, `contained_conditions_percentage` or `contained_items` (decided
when the item finishes loading). Every update, over all contained items whose condition is
not nearly 0 (INV §3.3): sum of conditions, sum of condition percentages, count. Each
text is refreshed only when its value changed (floats compared with nearly-equal, against
the previous value which starts at 0): the integer part (truncation) of the sums and the
count, invariant culture. Then three signals are sent every update:
`contained_conditions`, `contained_conditions_percentage`, `contained_items`. Derived
quirk: the texts start empty and stay empty while the totals stay 0 from the start, so an
empty container sends empty strings (not "0") until something has been inside once. The
item's signal sender does not filter empty values: receivers get an empty-string signal
(what each receiver does with it: `signal-components.md`).

Inputs `activate`, `use`, `trigger_in`: a signal whose value is not `"0"` uses the
container item (dt 1.0, user = the signal's sender) (item use spec).

### 7.4 Activity

The component's activity decides whether it is updated (`game-loop.md`). It becomes
active on insertion/removal (recomputed), combine, pick, drop, equip, a pending spawn, and
when its root container changes; it goes inactive by itself in §7.1 step 3.

## 8. Positions of contained items (simulation)

Contained items keep a position, rect, submarine and hull that follow the container; items
with bodies get their (disabled) body moved. Drawing uses the same attributes with draw
positions (`map-entity-prefabs.md` §4.8).

### 8.1 Base position and intervals

Let `scale` = container item scale. `p` = `itempos` × scale, `v` = `iteminterval` × scale,
`h` = (v.x, 0), `w` = (0, v.y). Flip flags: of the root container if the item is inside
another container, else its own; a flag counts only if the item's prefab allows flipping
its sprite on that axis. *Body flipped* = the root container's body (else the own body)
faces left.

- If `itempos` and `iteminterval` are both exactly (0, 0): `p` = the container item's
  position (its centre); `h`, `w` as computed (zero).
- Else, **without a body**: horizontal flip → p.x = rect width − p.x and h, v.x negated;
  vertical flip → p.y = −rect height − p.y and w, v.y negated; p += rect top-left; if
  |rotation| > 0.01 rad: p is rotated about the item position by −rotation, and h and w
  are rotated by −rotation.
- Else, **with a body**: if the item has an attachable `Holdable`, first
  p −= (rect width / 2, −rect height / 2) (the attribute is authored from the top-left
  corner); if the body is flipped: p.x, v.x, h.x negated; then p, h, w are rotated by the
  body rotation and p += body position.

### 8.2 Placing each contained entry

Walk the contained entries (§6.1 order) with a running position `c` starting at `p` and a
counter `i` starting at 0:

1. Position = `c`, unless the entry has its own `itempos` q (**not** scaled): with a body:
   (q.x × body direction of the root body, q.y) rotated by the body rotation, plus the body
   position; without a body: mirrored like §8.1 (x → rect width − x, y → −rect height − y
   on flipped axes), plus the rect top-left, then if |rotation| > 0.01 rotated about the
   item position by **+rotation** — the opposite sign of §8.1 and of the drawing code,
   which rotates per-item positions by −rotation (`map-entity-prefabs.md` §4.8). So for a
   rotated body-less container with per-item positions, the simulated position (rect,
   body, hull, light) and the drawn position of that contained item differ; Abyssal keeps
   both as they are. In vanilla only `farmerworkstation` is body-less with a per-item
   `itempos` (all others are guns with bodies); the difference appears only for an
   instance placed with a non-zero rotation.
2. If the contained item has a body: rotation = `itemrotation` (radians), replaced by the
   entry's rotation (degrees → radians) when that is non-zero. With a container body:
   rotation × root body direction + body rotation. Without: negated if exactly one axis is
   flipped, then minus the item rotation. The body is moved to the position (sim units =
   pixels / 100) and rotation ignoring contacts; its draw position is refreshed without
   interpolation; failures are logged, not fatal. Its submarine = the container's.
3. The item's rect becomes (truncate(x − width/2), truncate(y + height/2), width, height)
   (Y up; truncation toward zero).
4. Submarine and current hull = the container item's; the item's own contained positions
   are refreshed recursively; its light components update their transforms.
5. i += 1; advance `c`: if |v.x| > 0.001 and |v.y| > 0.001 (grid): c += h, and when
   i mod `itemsperrow` = 0, c = p + w × (i div `itemsperrow`); otherwise c += h + w.
   Every entry advances, including hidden ones and ones with their own position. (The
   drawing code counts differently: it skips hidden and sprite-less entries without
   advancing, or uses the inventory slot index with `itemsuseinventoryplacement`; see
   `map-entity-prefabs.md` §4.8. Simulated and drawn positions of entries after a hidden
   one can therefore differ; both are reproduced as they are.)

### 8.3 When positions are refreshed

- After every insertion and removal (§6.1, §5.4), after a drop of the container item, on
  move of the container item, after flips, at map load (§10.2).
- In updates, "if needed" (§7.1): when the squared distance between the container's
  position and the position at the last refresh exceeds 10 px², or the rotation term
  exceeds 0.01 rad. The rotation term is |last rotation − body rotation| for containers
  with a body; for containers **without** a body it is |item rotation| (the subtraction
  binds tighter than the null-fallback operator, so with no body the whole difference is
  replaced by the item rotation): a rotated body-less container refreshes on every update
  while that branch runs. Only cost differs; the refreshed positions are the same. The refresh position and
  rotation (body rotation, else item rotation) are then stored.

### 8.4 Flip handler

When the container item flips horizontally, after the generic flip: if it has a body, each
contained item with an enabled body facing the other way is flipped too.

## 9. Spawning contents (`spawnwithid`)

### 9.1 When

- When the item finishes loading, unless spawning is deferred (§10.3) or
  the item's submarine is loading.
- At map load (§10.2), except for outpost and ruin submarines: there, if `spawnwithid` is
  non-empty, the component is made active and the spawn happens in its first update
  (outposts load module by module; spawning earlier would collide with ids of later
  modules).
- In every update while the component is active (§7.1 step 1).
- After a character inventory finished restoring (deferred spawns, §10.3).

### 9.2 How

1. Nothing if `spawnwithid` is empty or *always contained items spawned* is set. Nothing in
   the client's sub editor (the flag stays clear so that `spawnwithidonce` is not used up
   in the editor).
2. Only if the container's condition > 0 or `spawnwithidwhenbroken`; otherwise nothing
   (and the flag stays clear, so it is retried while the component is active).
3. *Direct* spawning = no live entity spawner and not multiplayer. In multiplayer without
   a live spawner (subs are loaded before the round's spawner exists): the component is
   made active and nothing else happens (retried later; the flag stays clear).
4. For each entry of `spawnwithid` split by `,` (entries are **not** trimmed; identifier
   comparison is case-insensitive): unknown prefab → content error, next. If the inventory
   can probably take the prefab (INV §3.5, no condition): direct → create the item (at the
   origin, no submarine) and put it automatically (§5.2, no network event); otherwise the
   component is made active and a spawn request is queued (spawn-if-full **false**,
   INV §10.2).
5. Set *always contained items spawned* (also when some entries failed).

Each listed entry spawns **one** item; repeat an identifier to spawn several (vanilla
`railguncanistershell` lists its pellet 11 times).

Without `spawnwithidonce`, the flag is not saved, so the contents are spawned again at
every load (map load, §10.2) for each entry whose prefab the inventory can still probably
take (INV §3.5) — a container whose spawned contents were taken out or used up is refilled
on the next load. With `spawnwithidonce`, the flag is saved (§10.1).

Vanilla users: fuel rods (`nucleargunbolt`), magazines (`smground`, `hmground`,
`assaultrifleround`), `alienpowercell`, `clownexosuit`, `railguncanistershell`,
workstations `fisherworkstation` / `divergathererworkstation` (with `spawnwithidonce`),
`prostheticbikehornarm` (`spawnwithidonce`, `locked`).

### 9.3 Other ways contents are created

- Automatic item placement at round start and loot regeneration (`AutoItemPlacer`): only
  containers with `autofill` true; item prefabs' `<PreferredContainer>` elements;
  container and prefab shuffles on the synced stream, which is reseeded (from the start
  location's localized name) only for the start outpost. Cargo spawning into suitable
  containers or crates also lives there. Rules: `initial-supplies.md` (§6 data, §7 pass,
  §8 random numbers, §9 other entry points).
- Job items combined into their parent container (INV §10.1).
- Status effects that spawn items into containers (status-effects spec).
- Spawn requests targeting the inventory (INV §10.2).

## 10. Saved state

### 10.1 Writing (`.sub`, saves, item assemblies)

Besides the generic component attributes marked saved (§2.1), the component element
gets:

- `contained`: for each slot (total capacity, including sub-container slots), the ids of
  its items in stack order joined by `;`; slots joined by `,`. Empty slots are empty
  strings (`"12;13,,40"` = slot 0 holds 12 and 13, slot 1 empty, slot 2 holds 40).
- `ExtraStackSize`: the inventory's extra stack size (always written).
- `AlwaysContainedItemsSpawned="true"`: only with `spawnwithidonce` and the flag set.

Contained items themselves are separate top-level `<Item>` elements of the sub
(`submarine-format.md`); their own rects are overwritten by §8 after loading. Items also
save their *on-inserted effects applied* flag (§6.1).

### 10.2 Reading and map load

Load: generic component attributes; `contained` split by `,` into slot lists, each split by
`;`; entries that are not integers (including empty ones) are skipped; each id is mapped
through the load's id remap (`submarine-format.md` §4.2). `ExtraStackSize` (default 0).
With `spawnwithidonce`: `AlwaysContainedItemsSpawned` (default false; forced false in the
client's sub editor).

At map load (after all entities exist, `submarine-format.md` §6.3), with the *restoring*
state on (it suppresses `OnInserted`, §6.1):

- for each saved slot index i: if i ≥ the inventory capacity (legacy saves from before
  stacking, one slot per bullet): the original attempts to put **the container item
  itself** into its own inventory (the loop's name for the contained item is declared
  only in the sibling block, so in this block the same name resolves to the component's
  container item — legal C# since the "invariant meaning" rule was dropped), which the
  self-containment rule (INV §4.1) refuses — so these items are **not** inserted and stay
  loose at the positions stored in the file. Every peer loads the sub file itself, so
  Abyssal must do the same to agree with original clients. `submarine-format.md` §6.3
  currently says they are put "anywhere they fit"; that is what the code's comment
  intends, not what it does (owner of that spec to correct).
- otherwise each id that resolves to an item is put at slot i (§5.2 put-at-slot: no
  swapping, no combining, no user, no network event, **ignore condition**). Failures
  (changed rules) leave the item loose.

Then the restoring state is cleared, contents are spawned (§9.1), and positions refreshed
(§8).

### 10.3 Deferred spawning for character inventories

When items are restored into a character inventory (INV §14.2), each item is loaded with
spawning deferred; after its saved contents are restored, each of its containers clears
the deferral and spawns (§9.2) unless its submarine is loading — so `spawnwithid` only
fills what the saved contents left free.

### 10.4 Network spawn data (hook)

When the server tells clients about a new item that is inside an inventory, the spawn data
carries the inventory owner's entity id (u16; 0 = not in an inventory, followed by
position and submarine instead), the container's component index (u8) and the slot index
(u8, 255 = none); plus the item's *on-inserted effects applied on the previous round*
flag. The client puts the item at that slot (no swap/combine, no user, ignore condition);
if that fails and the slot is empty it is forced there (and equipped with effects disabled
for a non-`Any` character slot); otherwise the automatic put with the item's allowed slots
runs (normally a no-op when the slot put succeeded). Then the item is moved to the owner's
position (forced into the owner's submarine), and its body disabled if the owner character
is disabled. Exact message layout: networking / entity spawner spec.

## 11. Access and interaction

### 11.1 Accessibility

*Accessible*: `allowaccess` false → no; `accessonlywhenbroken` → in editors yes, else
iff condition ≤ 0; otherwise yes. The component's *has required items* check (used by
interaction and by inventory access, INV §6.13) = accessible and the generic required-items
check (e.g. ID cards for secure cabinets).

### 11.2 Selecting and picking the container

**Select** (interacting with the select input): refused if the container item is itself
inside another container, or not accessible. With `autointeractwithcontained`, a
character that has no item selected, outside editors: for each contained item in order,
if it is eligible (no tag list, or it has one of `autointeractwithcontainedtags`) and the
character's interaction with it succeeds (INV §7.1, same input), the character's focused
item becomes that item and the select is **refused** (the character ends up holding the
extinguisher instead of opening the bracket). Then the talent hook "open item container".
A container in the character's own inventory is never selected (its window opens by
hovering, UI). Otherwise the generic select (`canbeselected`).

**Pick** (only reachable with `canbepicked`): not accessible → refused; auto-interaction
as above (without the selected-item condition), success → the focused item is set and the
pick **succeeds**; otherwise the component becomes active and the pick succeeds iff there
is a picker.

Vanilla auto-interacting containers: `extinguisherbracket`, `weaponholder`,
`artifactholder`, `aliengenerator`, `depthchargeloader` (tag
`autointeractabledepthchargeammo`).

## 12. AI and generation hooks

- *Should be contained* (by identifiers or tags, or by item): false if no slot restriction
  matches; true if `containablerestrictions` is empty; else true iff a listed restriction
  equals one of the given identifiers/tags (for an item: its identifier or one of its
  tags). Used by bots deciding where to put items.
- *Find a suitable sub-container index* for an identifier or tag: the first slot whose
  restriction matches that exact name (§3.3).
- *Contains an item with the same identifier*: any contained item with that prefab.
- *Blame equipper for death*: any active contained effect has it (health spec).
- Containable `allowbotrefills`, container `autofill`, item `<PreferredContainer>`: AI and
  `AutoItemPlacer` (§9.3).

## 13. Removal of the container

When the container item is removed (INV §10.4), each `ItemContainer`'s removal hook: client
sprites released; **in the sub editor** all contents are deleted recursively (INV §4.10);
otherwise, unless the whole submarine is being unloaded, every contained item is dropped
(INV §8.1, no dropper) — they fall out at the container's position.

## 14. Vanilla containers (install survey)

272 `<ItemContainer>` elements; most used attributes: `capacity` 203, `hideitems` 181,
`canbeselected` 133, `maxstacksize` 121, `itempos` 58, `iteminterval` 41, `itemrotation`
29; 226 `<Containable>`, 144 status effects inside containables, 34 `<SubContainer>`.

| item | capacity | slot limit | containable | notes |
|---|---|---|---|---|
| `metalcrate` (also `securemetalcrate`) | 20 | 32 | `smallitem,mediumitem` except `toolbelt,toolbox,bandolier,cargoscooter,largemobilecontainer` | `Holdable slots="RightHand+LeftHand"` (carried: INV §3.2 uses character limits); not selectable, opened from hands |
| `explosivecrate`, `chemicalcrate`, `mediccrate` | 12 | 32 | `smallitem` | as above |
| `magneticsuspensioncrate` | 0 + 1 + 11 | 1 / 64 | sub 1: `mobilebattery`; sub 2: `smallitem` | tag `donttakeitems` |
| `suppliescabinet` | 6 | 64 | `smallitem,mediumitem` except `mobilecontainer` | wall item, selectable |
| `steelcabinet`, `medcabinet` | 35 + 5 | 64 / 1 | main: `smallitem,mediumitem` except `mobilecontainer`; sub: `mobilecontainer` | toolboxes and bags only in the 5 sub slots |
| `mediumsteelcabinet`, `securesteelcabinet`, `toxcabinet` | 20 + 3 | 64 / 1 | as steel cabinet | secure: required ID card (component spec) |
| `divingsuitlocker` | 1 | 64 | `deepdiving` except `deepdivinglarge` | `hideitems=false` |
| `oxygentankshelf` | 10 | 1 | `oxygensource,weldingfuel` | grid layout (`itemsperrow` 2) |
| `extinguisherbracket` | 1 | 1 | `extinguisher` | auto-interact |
| `weaponholder` | 1 | 1 | `mountableweapon` | auto-interact, `itemrotation` 90 |
| `crateshelf` | 4 | 1 | `crate,deepdiving` except `deepdivinglarge` | |
| `unitloaddevice` | 12 | 1 | `crate` | `containedspritedepths` per slot |
| `toolbox` | 12 | 32 | `smallitem` | `MeleeWeapon slots="RightHand,LeftHand"` (carried), `quickusemovesitemsinside=false` |
| `toolbelt` | 6 | 32 | `smallitem` except `toolbelt,toolbox,bandolier` | `Wearable slots="Bag"` + `Holdable` |
| `duffelbag` | 20 | 64 | `smallitem,toolbelt,toolbox,bandolier` except `largemobilecontainer` | two-handed; INV §14.2 overflow bag |
| `bandolier` | 8 | 32 | `handheldammo,grenade,handgrenade` | worn in `Bag` |
| `revolver` | 1 | 6 | `revolverammo` | ammo 12 per character stack → 6 here |
| `smg` | 1 + 1 | 1 / 1 | `smgammo` (drawn, `rotation` −30); sub: `flashlight` (`setactive`) | |
| `divingmask`, `divingsuit` | 1 | 1 | `oxygensource,weldingtoolfuel` except `oxygenitetank`, plus entries with effects for `oxygensource`, `oxygenitetank`, `weldingfueltank`, `incendiumfueltank` (`blameequipperfordeath`) | §15.4 |
| `flashlight`, `handheldsonar` | 1 | 1 | `mobilebattery` (with effects) | |
| `autoinjectorheadset` | 1 | 1 | `chem,syringe` | `autoinject` |

## 15. Worked examples

### 15.1 Metal crate

`metalcrate`: 20 slots, limit 32, carried (`Holdable` not attachable). A full-condition
`revolverround` (32 / 12 / unset): INV §3.2 → carried container → 12 (+ extras); slot
limit 32 → effective 12 per slot. An `oxygentank` (8 / 1 / 1) → 1 per slot. A `toolbox`
is excluded; a `wrench` (tag `smallitem`) fits. Picking the crate up (`RightHand+LeftHand`)
puts it in both hands; its window is the held item's inventory (UI). The crate is not
`canbeselected`, so interacting with it on the floor picks it up.

Automatic put of 30 rounds one by one: slot 0 takes 12 (stack first), slot 1 next 12,
slot 2 the remaining 6.

### 15.2 Steel cabinet with a toolbox

`steelcabinet`: main slots 0–34 (limit 64, `smallitem,mediumitem` except
`mobilecontainer`), sub-container slots 35–39 (limit 1, `mobilecontainer`). A toolbox
(tags `mediumitem,mobilecontainer,tool`) is excluded from the main slots by
`mobilecontainer` and matches the sub slots → automatic put places it in slot 35. An
oxygen tank in a main slot stacks to 8 (cabinet is not carried). Saved:
`contained=",,,…,,77,,,,"` style with 40 entries.

### 15.3 Toolbox in hand, quick action

`toolbox` has `quickusemovesitemsinside="false"`: double-clicking a wrench in the general
slots while holding the toolbox equips the wrench if a hand is free (INV §12.3), instead of
moving it into the toolbox. Dragging the wrench onto the toolbox slot combines it into the
toolbox (§5.3).

### 15.4 Diving mask with a tank

`divingmask`: one slot, limit 1. Its containables are: `oxygensource,weldingtoolfuel`
except `oxygenitetank` (no effects), then `oxygensource` (effects), `oxygenitetank`
(effects), `weldingfueltank` (effects, blame equipper), `incendiumfueltank` (effects,
blame). Inserting an `oxygentank` (tag `oxygensource`): matching entries are the first and
second, so the active effects are those of the second entry; hide/position come from the
first. Each update while worn: `OnActive`, `OnContaining`, and `OnWearing` (the mask's
`Wearable` is active) of those effects with the container as entity; `excludebroken`
defaults to true, so an empty (condition 0) tank does nothing. Removing the tank runs the
entries' `OnRemoved` effects.

### 15.5 SMG with a flashlight

`smg`: slot 0 `smgammo` (limit 1), slot 1 sub-container `flashlight` (`setactive`,
`itempos` 22,−1). Holding the SMG (equip in a hand) → the flashlight's components and
body are activated (body without collisions) → the light shines; dropping the SMG
deactivates them. Positions: the SMG has a body, so each contained item is placed at
(q.x × direction, q.y) rotated by the gun body and offset by its position (§8.2, per-item
positions unscaled).

## 16. Open points

Everything the reference source, the install data and the .NET runtime source can answer
is settled above (legacy slots §10.2, rotation signs and draw/simulation differences §8.2,
refresh term §8.3, empty-string signals §7.3, re-spawning §9.2, effect order §6.1).

### 16.1 Decisions for the user

None.

### 16.2 UNVERIFIED (needs the running game)

None. Parity tests (§17) still compare Abyssal with the original after load, but they
test the implementation; they do not answer an open question.

## 17. Test plan

Unit tests (hand-written prefab XML, no game files):

- §3 slot layout: main + two sub-containers, defaults (`capacity` 1, `maxstacksize`
  inherited), negative capacity, restrictions per slot.
- §3.2/§3.3 containable parsing: attribute precedence (`items` over `tags`…), excluded
  only, tag vs identifier vs variant matching, `name` legacy conversion error.
- §4 dropped rule with `allowaccesswhendropped=false`.
- §5.1 effective stack limits: carried vs fixed container (INV §3.2) × slot limit; stack
  first ordering (15.1 example).
- §5.3 combine refusals (drag-and-drop off, no access, no match).
- §6.1 insertion: active effects from all matching entries, first entry decides
  hide/position, `OnInserted` suppressed when loading/restoring/flag set, flag saved;
  draw order by slot index with ties.
- §5.4 removal: `OnRemoved`, flag cleared, activity recomputed.
- §5.5 set-active on equip/drop/insert (SMG example).
- §7.1/§7.2 update order and auto-inject cooldown (threshold, dead owner, equipped check,
  cooldown accumulation).
- §7.3 signal texts including the empty-string quirk.
- §8 positions: zero `itempos` → centre; body-less with flips and rotation; body with
  attachable offset and flip; grid advance with `itemsperrow`; per-item unscaled position;
  rect truncation.
- §9 spawning: direct vs queued, multiplayer without spawner (retry), broken container,
  unknown id, `once` flag save/load, outpost deferral.
- §10 `contained` round trip (empty slots, stacks, remap), legacy slot quirk, restoring
  suppresses `OnInserted`.

Parity (ignored tests with the install, `crates/abyssal-parity`): parse all 272 vanilla
containers (no errors; table §14 reproduced from data); load vanilla subs and compare
contained item slots and positions with a dump from the original (debug console /
modded dump of `contained` and rects after load).

## 18. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/ItemContainer.cs`:
  "Attributes and defaults, slot restrictions (main + sub-containers), can-be-contained
  (dropped rule), insertion/removal handlers (active contained effects from all matching
  containables, OnInserted guards, draw order), set-active containables, update
  (OnActive/OnContaining/OnWearing, auto-inject 1 s cooldown, contained_* signals with
  empty-string quirk), contained positions (base/per-item, grid, refresh thresholds),
  select/pick auto-interaction, combine, SpawnWithId rules, contained/ExtraStackSize/
  AlwaysContainedItemsSpawned save/load, legacy slot quirk, removal drops contents. (spec:
  docs/specs/item-containers.md §2–§13)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Components/ItemContainer.cs`:
  "Client-only attributes and child sprites (UI hooks), contained-state indicator value
  (hook). (spec: docs/specs/item-containers.md §2.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/ItemInventory.cs`: "Container slot
  choice (stack first), slot check with container limits, put wrappers (unequip holder,
  insertion handler), removal handler, inventory event creation checks. (spec:
  docs/specs/item-containers.md §5, docs/specs/inventory.md §13.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/RelatedItem.cs`: "Containable element:
  attribute precedence, matching (excluded, tags, variants), excludebroken default true,
  hide/itempos/rotation/setactive/blameequipperfordeath. (spec:
  docs/specs/item-containers.md §3.2–§3.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs`: "Own inventories, OnContained/
  OnNotContained per update, spawn data inventory fields (hook). (spec:
  docs/specs/item-containers.md §6.3, §10.4)"
- `Barotrauma/BarotraumaShared/SharedSource/GameSession/AutoItemPlacer.cs`: "Hook only:
  autofill containers, PreferredContainer attributes, synced seed. (spec:
  docs/specs/item-containers.md §9.3)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/ItemPrefab.cs`: "PreferredContainer
  attribute defaults (hook). (spec: docs/specs/item-containers.md §9.3)"

## 19. Implementation status (Abyssal)

Code: prefab data `crates/abyssal-content/src/prefabs/inventory.rs` (`ItemContainerDef`,
`ContainableDef`, `SubContainerDef`, legacy `ContainerUpgrade`s); rules and state
`crates/abyssal-sim/src/sim/inventory/` (`container.rs` slot rules, put wrappers,
insertion/removal handlers; `load.rs` map load; `ecs.rs` positions, update, signals,
snapshot). Tests: `sim/inventory/tests.rs` (§15.1, §15.2, §15.4, effects, self
containment), `crates/abyssal-sim/tests/inventory.rs` (load rules, legacy slots,
positions, signal quirk), ignored install test `real_subs.rs`
`every_install_sub_fills_containers` (301 subs: 5065 containers, 2846 contained items,
all inserted; no legacy slots and no refusals in vanilla subs).

Implemented:
- §2.1 attributes, §3 slot layout (main + sub-containers), containables with attribute
  precedence, excluded-only entries, `characterinventoryslottype`, effects (types only).
  Matching uses the item's **instance** tags (`Tags` in the `.sub`, else the prefab's):
  vanilla outposts rely on it (bottles and clothes tagged `mountableweapon` on weapon
  holders).
- §4, §5.1–§5.4; §5.5 as `SetContainedActive` hook events.
- §6.1 insertion handler (active effects of all matching entries, first entry decides
  hide/position/rotation, `OnInserted` guards incl. the per-entry flag, draw order);
  §6.2 check; effects are reported as `InventoryEvent::ContainedEffect` hooks for the
  status-effect system. §6.3 own `OnContained`/`OnNotContained` hooks each tick for
  prefabs that declare them.
- §7.1 update (spawn retry, signals, location branch, inactivity, `OnActive`,
  `OnContaining`, `OnWearing` hooks); §7.2 cooldown and conditions (`AutoInject` hook);
  §7.3 outputs with the empty-string quirk; inputs are a no-op (item use is not modelled).
- §8.1–§8.3 positions: contained items' rects and submarine follow their container;
  simulated poses are in `SimSnapshot::inventories.positions`; the renderer's own
  drawing (§4.8 of `map-entity-prefabs.md`) is unchanged.
- §9 `spawnwithid` as `SpawnRequest` hook events (outposts deferred to the first update,
  broken rule, `spawnwithidonce` flag read from the `.sub`); §10.2 map load incl. the
  legacy-slot quirk and legacy `<Upgrade>` container changes (§3.1 hook: main
  containables replaced by index, extra entries appended; `maxstacksize`).
- §13 removal of a container drops its contents (`Inventories::remove_from_world`).

- Items created at runtime (spawned into inventories or the world) get everything a loaded
  item gets through one path, `items::register_runtime` (2026-12-21): power net entry,
  machine states, item-loop parts in component order (containers included), repair state,
  trigger bodies; before, a spawned
  diving suit or mask never updated its container, so its tank's OnWearing effects
  (oxygen for the wearer, the tank's drain) never ran. Tests: `tests/worn_containers.rs`,
  install `tests/worn_containers_install.rs` (Humpback, no hull oxygen, 60 s: suit and mask
  wearers keep breathing, tanks drain 18 condition; an empty tank suffocates).

Assumptions: `allowvariants` matches the **direct** variant parent; a container "with a
body" uses its free physics body, else the stored pose of a contained item whose prefab
has a body; the body direction comes from the flip flags; quality is 0 everywhere.

Not yet: creating spawned items (no runtime item spawner), status effects themselves,
moving disabled bodies of contained items (contained items have no body in the physics
scene; dropping such an item leaves it without a body), hulls and light transforms of
contained items, §5.3 access checks (genes and unplaced planters refuse items since
2026-12-22; `autoinject` equips genes, `genetics.md` §4), §10.1 writing, §10.3–§10.4,
§11 access and auto-interaction, §12 AI hooks, parity dump. Client attributes §2.2 are
read (`ContainerUiAttrs`, `ItemInventoryUi`) and used by the inventory interface
(`inventory-hud.md`).

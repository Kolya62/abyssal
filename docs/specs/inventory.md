# Inventories (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes inventories as data
structures and the operations on them: slots and stacks, the stacking rules, putting,
taking, swapping, combining, dropping, equipping and unequipping, character slot types,
picking items up, the player's quick actions, access rules, the network state of an
inventory and the saved form of character inventories.

The `ItemContainer` component (the inventory **of an item**: attributes, containable
rules, sub-containers, contained positions, contained-item status effects, spawning
contents, `.sub` state) is in `item-containers.md`. This spec refers to it as "IC §n".
Drawing of the inventory grid, drag and drop visuals, tooltips and indicators belong to a
later UI spec; they appear here only as hooks (§12).

Written in our own words; no code copied. "Derived" = follows from reading the reference
source; nothing here has been compared with the running game yet (§19 says how).

Related: `item-containers.md` (IC), `status-effects.md` (in progress: effect types
`OnPicked`, `OnContained`, `OnNotContained`, `OnInserted`, `OnRemoved`, `OnWearing`,
`OnEquippedAsProsthetic`), `character-health.md` (§2.1 inventory element choice by
commonness; health interface), `afflictions.md`, `ragdoll.md` (limbs, severing,
prostheses), `character-rendering.md` (wearable sprites), `handheld-weapons.md`
(holding, aiming), `physics.md` (item bodies), `submarine-format.md` (§6.3 container
contents at load), `game-loop.md` (tick order, coroutine stage, §9 network),
`random.md` (synced draws), `signals.md`.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`,
`C/` = `Barotrauma/BarotraumaClient/ClientSource/`,
`V/` = `Barotrauma/BarotraumaServer/ServerSource/`,
`L/` = `Libraries/` (third-party, reference only).

## Sources

- `S/Items/Inventory.cs`, `C/Items/Inventory.cs`, `V/Items/Inventory.cs`
- `S/Items/ItemInventory.cs`, `C/Items/ItemInventory.cs`, `V/Items/ItemInventory.cs`
- `S/Items/CharacterInventory.cs`, `C/Items/CharacterInventory.cs`,
  `V/Items/CharacterInventory.cs`
- `S/Items/Item.cs` (parent inventory, container links, allowed slots, drop, dropped
  stacks, equip, combine, remove, interact), `S/Items/ItemEventData.cs`,
  `V/Items/Item.cs`, `C/Items/Item.cs` (inventory event envelope)
- `S/Items/ItemPrefab.cs` (stack size attributes, `allowdroppingonswapwith`)
- `S/Items/Components/ItemComponent.cs` (pick/select/combine/drop/equip defaults,
  `PickingTime`, `CanBePicked`, `CanBeCombined`, `RemoveOnCombined`)
- `S/Items/Components/Holdable/Pickable.cs`, `S/Items/Components/Holdable/Holdable.cs`
  (pick, drop, equip, unequip, detaching), `S/Items/Components/Wearable.cs`
  (equip, unequip, `autoequipwhenfull`, prostheses)
- `S/Characters/Character.cs` (held items, equipped checks, unequip, access rules,
  inventory save and load), `S/Characters/CharacterEventData.cs`,
  `V/Characters/CharacterNetworking.cs`, `C/Characters/CharacterNetworking.cs`
- `S/Characters/Jobs/Job.cs` (job items, `equip`), `S/Networking/EntitySpawner.cs`
  (spawning into inventories)
- `L/BarotraumaLibs/BarotraumaCore/Utils/MathUtils.cs` (`NearlyEqual`),
  `L/Lidgren.Network/NetUtility.cs` (bits for a ranged integer)
- Install data: `Content/Characters/Human/Human.xml` (`<inventory>`), item XML under
  `Content/Items/**` (slots, stack sizes).

## 1. Terms

- **Inventory**: an ordered array of **slots** (its capacity), owned by one entity: a
  character (*character inventory*, §6) or an item (*item inventory*, created by an
  `ItemContainer` component, IC §2).
- **Slot**: an ordered list of items (a **stack**). Empty, one item, or several items of
  the same prefab.
- **Parent inventory** of an item: the inventory it is in, or none. An item is in at most
  one inventory, but may occupy **several slots** of that inventory (a two-handed tool in
  both hand slots; a held tool also stays in its general slot, §6.5).
- **Container** of an item: the item that owns its parent inventory (none for a character
  inventory). **Root container**: the outermost item reached by following containers.
- **Own inventories** of an item: one per `ItemContainer` component, in component order;
  the first is "the" own inventory.
- **Equipped**: in a character slot whose type is not `Any`. **Held**: in the `RightHand`
  or `LeftHand` slot.
- **Authority**: the single-player game or the server. Clients predict locally and send
  their resulting inventory state (§13).

## 2. Data model

### 2.1 Inventory

Per inventory: owner, capacity (fixed at creation), the slots, `locked` (bool, default
false; status effects can set it on containers), `extra stack size` (int, setter clamps
to ≥ 0), `allow swapping contained items` (bool, default true; copied from the container
attribute when the item finishes loading, IC §2), and a client-side **sync delay**
(seconds, §13.6).

Constants (derived):

| name | value | use |
|---|---|---|
| max possible stack size | 63 (largest 6-bit value) | upper clamp of every stack size; network count field |
| max items per network event | 128 | chunking of inventory events (§13.2) |

### 2.2 Order inside a stack

Inserting an item into a slot keeps the slot sorted by **ascending condition**: the item
goes before the first item whose condition is strictly greater (so after all items with
equal or lower condition). The "first" item of a slot is therefore the lowest-condition
one. Taking one item from a slot takes the first. Inserting an item that is already in
the slot does nothing.

Inserting a different prefab into a non-empty slot, or more items than the item's max
stack size for this inventory (§3.2), is a programming error in the original (an
exception); the checks in §3.4 normally prevent it. Abyssal must report such a state as
an internal error and refuse the insertion (never panic), except for the forced inserts
of §4.8, which also go through this check.

### 2.3 Item links

- `parent inventory`: setting it to an inventory also sets the item's **container** to
  that inventory's owner if it is an item (none for characters), removes the item from a
  dropped stack (§8.4) and records the inventory as the **previous parent inventory**.
  Setting it to none changes nothing else: the container link and the previous parent
  inventory stay (the container link is cleared by dropping, §8.1, or by the container
  removing the item, IC §7).
- When the container link changes: the item re-evaluates its root container and whether
  any container on the chain is waterproof (container prefab `waterproof`); if the root
  changed, the item becomes active (`game-loop.md` item update) and all items inside it
  re-evaluate theirs recursively. A chain that leads back to the item itself is an error;
  the root becomes none.
- `allowed slots` of an item: the union of the slot combinations (§6.2) of all its
  `Pickable`-derived components (`Pickable`, `Holdable`, `Wearable`, weapons, tools,
  `IdCard`, …), each combination once, **in first-seen order** (component order, then
  attribute order). The order matters (§6.4 step 6). (The original keeps them in a .NET
hash set; that type enumerates in insertion order as long as nothing is removed, and this
cache is only ever cleared and refilled — dotnet/runtime `HashSet<T>`: new entries are
appended after the last used entry when the free list is empty, and clearing resets it.) It is rebuilt only when a component
  changes its slots at runtime (swappable prostheses).
- `stuck in hand`: the item is held by the character owning its parent inventory and one
  of its `Holdable` components has `canbeunheld="false"`. Most operations refuse to move
  stuck items unless told to ignore it.

### 2.4 Queries

- *All items*: every item of every slot in slot order, stack order. For **character
  inventories only**, an item already returned for an earlier slot is skipped (so an item
  in two slots appears once). Item inventories do not de-duplicate.
- *Find item (recursive)*: first match among all items; if none and recursive, then for
  each item in order, the first match found recursively in that item's own inventory
  (only the first own inventory). *Find all (recursive)*: each item, then (if recursive)
  its own inventory's items depth-first.
- *Find index*: first slot containing the item; *find indices*: all slots.
- *Is full*: every slot non-empty. With "take stacks into account": every slot non-empty
  and holding its first item's max stack size (item inventories use the smaller of that
  and the container slot limit, IC §4).
- *Empty slot count* (a property of the original): counts the **non-empty** slots despite
  its name. Used only by UI/AI; Abyssal names it for what it does.

## 3. Stack sizes

### 3.1 Prefab attributes

| attribute | default | rule |
|---|---|---|
| `maxstacksize` | 1 | clamped to 1..63 |
| `maxstacksizecharacterinventory` | -1 (unset) | min(value, 63) |
| `maxstacksizeholdableorwearableinventory` | -1 (unset) | min(value, 63) |

### 3.2 Max stack size of a prefab in a given inventory

1. **Extra** (talent and inventory bonuses):
   - item inventory: the owner item's stat `ExtraStackSize` adjusted additively from the
     inventory's own extra stack size (talents can add; hook to a future talents spec);
   - character inventory of a character with character info: the inventory's extra
     stack size + for each individual category flag of the prefab, the character's
     saved stat `InventoryExtraStackSize` for that category (talents hook);
   - any other inventory: its extra stack size; no inventory: 0.
2. **Base**:
   - character inventory and `maxstacksizecharacterinventory` > 0: that value;
   - else if the owner is an item with a non-attachable `Holdable` or with a `Wearable`
     (a carried container: crate, toolbox, bag, gun, tank holder…):
     `maxstacksizeholdableorwearableinventory` if > 0, else
     `maxstacksizecharacterinventory` if > 0, else fall through;
   - else `maxstacksize`.
3. **Result**: if the base is 1 → 1 (extras never make an unstackable item stackable).
   Otherwise min(base + max(extra, 0), 63).

The container's own per-slot limit (IC §4) is applied **in addition** in item inventories:
the effective limit there is min(§3.2, container slot limit).

Vanilla examples (install): ammunition `revolverround` 32 / 12 / unset → 12 in a
character inventory, 12 in a metal crate or a revolver (carried containers), 32 in a
steel cabinet (no `Holdable`), further limited by the container (revolver slot 6, crate
32). `oxygentank` 8 / 1 / 1 → 1 in characters and carried containers, 8 in cabinets and
shelves (shelf slot limit 1 → 1). 157 prefabs use 32 / 8 (raw materials).

### 3.3 Condition classes

`IsFullCondition` = condition nearly equal to max condition. "Nearly equal" is the
original's float comparison: exact equality → true; else if either is 0 → |a−b| < 1e-4;
else if |a|+|b| < 1e-4 → true; else relative difference |a−b| / (|a|+|b|) < 1e-4.
Abyssal reproduces it bit for bit (f32).

### 3.4 Can an item go into a slot (slot level)

An empty slot accepts any item. A non-empty slot accepts the item only if all hold:

1. Condition rule (skipped when the caller passes *ignore condition*):
   - the item is at full condition → every item in the slot is at full condition;
   - else the item's condition is nearly 0 → every item in the slot is nearly 0;
   - else (partly damaged) → refused.
2. Same quality as the slot's first item (`Quality` component level).
3. Same prefab identifier as the first item, and slot count + 1 ≤ §3.2 for this
   inventory.

So only full-condition or fully-broken items stack; partially used items never stack
with anything (but see §5.3: combining).

### 3.5 Prefab probes (used before an item exists)

- *Can probably be put* (prefab, optional condition, optional quality), per slot: empty →
  yes. Non-empty: with a condition given: nearly 0 → every item in the slot has
  condition ≤ 0 (strictly, not "nearly"); nearly equal to the prefab's `health` → all
  full; anything else → no. Without a condition: all items full. Quality compared only
  when given. Then same identifier and count + 1 ≤ §3.2.
- *How many can be put* (prefab, slot, optional condition, optional max, ignore items in
  slot): max defaults to §3.2; empty slot (or ignoring its items) → max; otherwise the
  same condition test (failing → 0), different identifier → 0, else max − count. Item
  inventories pass max = min(§3.2, container slot limit) and return 0 for slots the
  container rejects. Character inventories use the base rule (no slot-type filter).
- The inventory-wide versions are "any slot passes" and "sum over slots".

## 4. Generic operations (all inventories)

### 4.1 Self-containment guard

An item can never be put into an inventory owned by itself or by any item that is
(transitively) inside it: walk from the inventory's owner item up through parent
inventories; if the item is met, refuse. Character-owned inventories end the walk.

### 4.2 Find an allowed slot (generic)

Refused (−1) when the item owns the inventory (§4.1) or is already in any slot. Otherwise
the first slot (by index) whose slot-level check (§3.4) passes. Item inventories replace
this with IC §5.1 (stack first). Character inventories do not use it (§6.4).

### 4.3 Put automatically (generic)

Refused if the item is stuck in hand (unless ignored); find a slot (§4.2); none →
refused; else **place** it there (§4.5, removing it from where it was). Item inventories
wrap this (IC §5.2), character inventories replace it (§6.4).

### 4.4 Put into a given slot (generic)

Inputs: item, slot index, *allow swapping*, *allow combining*, user, *create network
event* (default yes), *ignore condition*, *trigger on-inserted effects*, *ignore stuck in
hand*, *allow replacing intact limb*. Steps in order:

1. Index outside the inventory → refused (an error is reported once; no panic).
2. No owner → refused. Stuck in hand (not ignored) → refused.
3. The slot has items and combining is allowed: call **combine** of the slot's first item
   with the moved item (§9: every component of the target item is asked; true if any
   accepted). If accepted: if the slot became empty as a result (the target was consumed),
   retry this whole operation with the same inputs; otherwise **success**.
4. The slot accepts the item (the inventory's *can be put in slot*, which character and
   item inventories extend, §6.3, IC §5.1) → place (§4.5) → success.
5. Else, if the slot has items, the moved item is currently in some inventory, and
   swapping is allowed:
   a. *Swap into the occupant*: if the slot's first item has an own inventory that does
      not already contain the moved item and whose slot 0 container limit is 1, try
      §4.7 on **that** inventory at slot 0 with a single item (not the whole stack). On
      success → success. (Dropping a magazine onto a gun replaces the gun's magazine.)
   b. Else try §4.7 here with the whole stack; if that fails, with one item.
6. Otherwise refused (client: red slot flash hook).

### 4.5 Place (the core move)

Inputs: item, slot, user, *remove from previous place* (default yes), *create network
event*, *trigger on-inserted effects* (passed on but used only by item inventories).
In order:

1. Invalid index → error, nothing. No owner → nothing.
2. Remember the previous parent inventory and the nearest character inventory among the
   item's ancestors (before the move).
3. If creating a network event: queue an inventory event for this inventory (§13.2);
   if the item came from another inventory, that inventory's sync delay becomes 1 s.
4. If removing from the previous place: **drop** the item (§8.1) with the user as
   dropper, without moving its body, and creating a network event only on a server;
   then, if it is still in an inventory, remove it from that inventory (§4.6).
5. Append to the slot (§2.2); set the parent inventory to this one (§2.3).
6. HUD text refresh hook for the user.
7. If the item has a physics body: disable it, make it dynamic, set its transform to its
   current position with rotation 0 without searching for a new hull, and refresh the
   interpolated draw transform (disabled bodies are not stepped).
8. Server only: if the previous owning character inventory is not this one and the
   inventory's owner is the user, the karma hook "item taken from player" runs.
9. AI hook "item taken" (item, user; human AI theft tracking): when this is a
   character inventory and neither the previous parent inventory nor the previous owning
   character inventory is this one; or, for an item inventory, when the item now has an
   owning character inventory that differs from the previous parent inventory.
10. **Inventory changed** notification: if the owner is an item, every component of it gets
    its "inventory changed" hook (circuit boxes use it), then the same for the owner's
    parent inventory, recursively up. (Client: circuit box view refresh for the
    controlled character's selected item.)

Character inventories add after this: client slot rebuild and hint hooks; if the item's
campaign interaction type is "cargo" it becomes "none"; the item's **equipper** becomes the
user.

### 4.6 Remove

Removing an item from an inventory removes it from **every** slot containing it, sets its
parent inventory to none (container link unchanged, §2.3), refreshes HUD hooks, then sends
the inventory-changed notification (§4.5 step 10). Item inventories also call the
container's removal handler (IC §7.2). Character inventories have the variant of §6.8.

### 4.7 Swap

Inputs: target slot index (in *this* inventory), the moved item, user, create network
event, *whole stack*, trigger on-inserted effects. The "other" inventory is the moved
item's parent inventory (it may be this one).

Preconditions (else refused): the moved item has a parent inventory; the target slot is
non-empty; every item in the target slot is interactable by the user (§6.13) and not
stuck in hand; this inventory allows swapping contained items.

1. **Source slot.** If the other inventory is a character inventory: refused if the moved
   item is in one of its health-interface slots (§6.11). Scan its slots in index order
   for slots containing the moved item: the first `Any` slot found becomes the source
   index (stop); every non-`Any` slot met before it marks the source as **equipped**. If
   no `Any` slot was found, the source index is the first slot containing the item
   (none → error, refused).
2. **Displaced items**: the whole target stack, or only its first item.
3. If the other inventory is a character inventory and any displaced item is in one of
   **its** health-interface slots → refused (only matters when both are the same
   inventory).
4. Take the displaced items out of this inventory at slot level (no handlers run): with
   whole stack, every slot containing any displaced item is cleared; otherwise the first
   displaced item is removed from each slot containing a displaced item.
5. Take the moved items out of the other inventory at slot level: with whole stack, the
   first slot (by index) containing the moved item is cleared and its items become the
   moved items (later slots that also contain the moved item are left alone); otherwise
   just the moved item, removed from the source slot only.
6. **Attempt** (all puts use §4.4 with no swapping and no combining, the given user and
   network flag):
   - source equipped: put every distinct moved item into the target slot (all must
     succeed), **then** put every displaced item into the other inventory at the source
     index (all must succeed) or, if there is exactly one displaced item, put it into the
     other inventory automatically with slot list `[Any]` (§6.4; for item inventories the
     list is ignored, IC §5.2);
   - otherwise the same two steps in the opposite order (displaced first, then moved).
   - Not equipped, attempt failed, exactly one displaced item, and that item **allows
     dropping on swap with** the moved item (§4.9): if the item owning this inventory is
     inside a character inventory, try to put the displaced item there into an `Any` slot;
     if that is impossible (or this inventory is not inside a character inventory) drop the
     displaced item (§8.1) with the user as dropper. Then the swap succeeds if **any**
     distinct moved item can be put into the target slot (the first success ends the
     attempt; with a whole stack, the remaining moved items were already taken out of
     their slots at slot level in step 5, are neither placed nor restored, and keep a
     parent-inventory link to an inventory that no longer lists them: they are lost from
     every inventory and from the world. Whether Abyssal reproduces this item loss is
     decision D1 (§19.1)).
7. **Success**: client green highlight hooks; return success.
8. **Failure → restore**: with whole stack, remove every moved item from every slot of
   this inventory and every displaced item from every slot of the other inventory; with
   one item, in this inventory remove displaced and moved items from each slot containing
   the moved item, and in the other inventory remove them from each slot containing the
   first displaced item. Then put things back — source equipped: displaced into this
   inventory at the target index first, then moved into the other at the source index;
   otherwise moved first, then displaced. Each put-back uses §4.4 with no swap/combine,
   *ignore condition*, **no** on-inserted effects; if it fails and the item is not in that
   slot, it is **forced** there (§4.8). If creating network events, both inventories queue
   an event. Return failure.

### 4.8 Forced placement and removal

- *Force to slot*: append to the slot (stack checks of §2.2 still apply) and set the
  parent inventory; no removal from elsewhere, no handlers, no events. If the item has a
  body and is not equipped by the owning character, its body is disabled and made
  dynamic.
- *Force remove from slot*: remove from that slot only, nothing else.

Used by failed-swap restoration, client state application (§13.5), save loading (§14.2)
and spawning with `forcetoslot` (§10.2).

### 4.9 Dropping on swap

Prefab attribute `allowdroppingonswapwith` (identifiers or tags, comma list). The item
"allows dropping on swap" iff the list is **non-empty**; it then allows it with another
item iff that item's identifier or one of its tags is in the list. The separate boolean
attribute `allowdroppingonswap` is read but immediately overwritten by "the list is
non-empty", so on its own it has no effect (derived). Vanilla: `divingsuit` and the other
suits list `diving`.

### 4.10 Delete all

Removes every item (recursively deleting the contents of each item's containers first),
clears the slots. Used by the editor and when an item is removed in the editor (IC §11).

## 5. Item inventories

The rules specific to inventories of items are in IC §5 (slot choice, container checks,
put wrappers, the removal handler). Summary for readers of this spec:

- slot choice tries existing stacks first, then empty slots; the container's containable
  rules and per-slot limit apply;
- every successful put runs the container's insertion handler (contained-item effects,
  draw order, positions), and unequips the item from any character still holding it;
- dropping an item onto a container item (combine, §9.2) puts it inside.

## 6. Character inventories

### 6.1 Slot types

Flags (bit values; the network never carries them, but saves and XML use the names):

| name | value | | name | value |
|---|---|---|---|---|
| `None` | 0 | | `Card` | 128 |
| `Any` | 1 | | `Bag` | 256 |
| `RightHand` | 2 | | `HealthInterface` | 512 |
| `LeftHand` | 4 | | `RightHandProsthetic` | 1024 |
| `Head` | 8 | | `LeftHandProsthetic` | 2048 |
| `InnerClothes` | 16 | | `RightLegProsthetic` | 4096 |
| `OuterClothes` | 32 | | `LeftLegProsthetic` | 8192 |
| `Headset` | 64 | | | |

Groups: *hand slots* = `RightHand | LeftHand`; *prosthetic slots* = the four prosthetic
flags; *health-interface slots* = `HealthInterface` | prosthetic slots.

Each character slot has exactly one type in vanilla. The `<inventory>` element of a
character (chosen as in `character-health.md` §2.1) gives `slots` as a comma list; each
entry is trimmed and parsed **case-sensitively** as a type name by the .NET enum parser,
which also accepts a decimal number (taken as the raw flag value, e.g. `3` =
`Any|RightHand`). A name that does not parse is reported as a content error and the slot
gets type `None` (the failed parse overwrites the default). Hand slots
are "hidden if empty" (UI hook; also used in §6.4 step 7).

Other `<inventory>` attributes: `accessiblewhenalive` (default: the character has
character info, i.e. humans), `accessiblebyowner` (default: `accessiblewhenalive`).
`arrowslot` and others are UI hooks.

Vanilla human layout (`Human.xml`, 23 slots):

| index | type | index | type |
|---|---|---|---|
| 0 | `Card` | 7 | `Bag` |
| 1 | `Headset` | 8–17 | `Any` ×10 |
| 2 | `Head` | 18 | `HealthInterface` |
| 3 | `InnerClothes` | 19 | `RightHandProsthetic` |
| 4 | `OuterClothes` | 20 | `LeftHandProsthetic` |
| 5 | `LeftHand` | 21 | `RightLegProsthetic` |
| 6 | `RightHand` | 22 | `LeftLegProsthetic` |

Monsters use `Any` slots (loot), some with `RightHand`/`LeftHand`/`Head`, mostly with
`accessiblewhenalive="false"`.

### 6.2 Allowed slot combinations of an item

Each `Pickable`-derived component has `slots`: a comma list of **alternatives**; each
alternative is a `+`-joined list of slot names that must **all** be used at once. The
name `bothhands` (case-insensitive, only when written without surrounding spaces) means
`RightHand+LeftHand` and **replaces** whatever was accumulated before it in that
alternative. Other names are trimmed and parsed case-sensitively (decimal numbers accepted
as raw flag values). An unknown name makes the component's construction fail **each time
an item of the prefab is created**: the loader catches it, reports "error while loading
component" and creates the item **without that component** (so the item may have no
`Pickable` at all and cannot be picked up). Abyssal does the same per item; it may in
addition warn once at prefab load. Default when `slots` is absent: `Any` (`Planter`:
`None`).

Vanilla forms (install survey): `Any,RightHand,LeftHand` (either hand), `RightHand+LeftHand`
(two-handed, cannot go into `Any`: crates), `Any,RightHand+LeftHand`, `Any,InnerClothes`,
`Any,Head`, `Any,Headset`, `Bag`, `OuterClothes`, `Card,Any`, `OuterClothes+RightHand`,
prosthetic forms `Any,RightHandProsthetic`. 353 `Holdable` components rely on the default
`Any` (mostly wall-attached items).

### 6.3 Can an item go into a character slot

All of:

1. the generic check (§4.1 self-containment, index in range, §3.4 slot level);
2. some combination in the item's allowed slots contains the slot's type flag;
3. a non-`Any` slot never holds more than one item;
4. unless *allow replacing intact limb*: for a prosthetic slot, no `Wearable` of the item
   whose combinations contain that slot's flag lists a limb type
   (`prostheticslimbtypes`) that the character still has intact (`ragdoll.md`).

For a prefab probe: the generic prefab probe and (`Any` slot or the slot is empty).

Note: a slot type `None` (bad XML) is "contained" in every combination (a flag test with
zero always passes); Abyssal reproduces this.

### 6.4 Put automatically with a list of slot combinations

Inputs: item, user, list of combinations to try (the caller's order), create network
event, ignore condition, ignore stuck in hand, allow replacing intact limb. This is how
picking up, quick actions, spawning and AI place items. Steps:

1. Empty or missing list → refused. Removed item → error, refused. The item has no
   `Pickable`-derived component or no allowed slots → refused.
2. **Current placement**: for each slot (by index) containing the item: remember it as the
   current slot; take the first combination in the list that contains this slot's type.
   None → the item is in a **wrong slot**; stop scanning. Otherwise the item is
   **suitably placed** if it occupies a slot of every individual type of that combination
   (re-evaluated for every slot scanned; the last scanned slot decides).
3. Suitably placed and not in a wrong slot → **success** (nothing changes).
4. Stuck in hand (not ignored) → refused.
5. If the list contains exactly `Any` and the item's allowed slots contain `Any`: find a
   free general slot (§6.5); if found, place (§4.5, removing from the previous place),
   then **unequip** the item from this character (§6.9) → success.
6. Order the combinations: those for which "a slot of that type is empty" first, keeping
   the original order otherwise (stable). "Empty" uses an exact-type lookup: true if any
   slot of exactly that type is empty; a multi-flag combination (`RightHand+LeftHand`)
   never matches a single type and so counts as occupied.
7. For each combination in that order:
   a. If it contains `RightHand` and the character has no right hand limb (severed or
      missing) and it does not contain `RightHandProsthetic` → skip. Same for the left.
   b. **Free the slots**: for every slot whose type is in the combination and in some of
      the item's allowed combinations and which holds another item: the occupant must be
      moved to a general slot — refused if the occupant is in a health-interface slot,
      cannot go to `Any`, or putting it with §6.4 and list `[Any]` (user = this character,
      network event yes) fails. Any refusal marks the combination as not free, but the loop
      still tries the remaining occupants.
   c. Not free → next combination.
   d. For every slot (by index) whose type is in the combination, matched by some
      combination of **some single component** of the item, that is empty and passes
      §6.3: decide *remove from previous place* = "the item is not in this inventory";
      but for the first placement of an item that is in a wrong slot, force it to yes
      unless the target slot is a hand slot and the current slot is `Any`. Place it
      (§4.5). Then **equip** the item (§6.9), with equip effects disabled when there is no
      user (loading, syncing). Remember the slot.
   e. If anything was placed → stop.
8. Success iff something was placed.

Consequences (derived, matching the game's look): equipping a tool from a general slot
into a hand keeps it in that general slot too (it shows as "equipped" there); wearing
clothes or a suit takes it out of the general slot; a two-handed item is placed in both
hands, equip running once per hand.

### 6.5 Free general slot

Among `Any` slots, in four passes, first hit wins:

1. a non-empty slot that passes §6.3 (stack onto an existing stack);
2. a slot already containing the item;
3. any slot that passes §6.3;
4. with the item in a wrong slot: any slot holding nothing but (possibly) this item;
   otherwise any slot passing §6.3.

"Is any general slot available" = this search with *wrong slot* false.

### 6.6 Put into a given character slot

Used by drag and drop, quick equip and state application.

1. Index out of range → error, refused. Stuck in hand (not ignored) → refused.
2. The slot has items: if it already contains the item → refused; else the generic
   §4.4 (combine, then the character slot check of §6.3, then swapping).
3. `Any` slot: refused unless some component's own list contains exactly `Any`; place
   (§4.5) → success. (No §6.3 check here beyond the component test: the slot is empty.)
4. Limb slot: go through every component and every combination of it that contains the
   slot's type; for each such combination, scan all slots in index order: a slot whose
   type is in the combination and holds an item other than this one makes the request
   **blocked** (ends that scan); otherwise the combination is recorded as the target.
   Blocked → refused. Otherwise run §6.4 with the single recorded combination (the last
   one recorded), keeping ignore-condition and replacing-intact-limb.

### 6.7 Put with the auto-equip check (picking up)

Inputs: item, user, combinations (the picking component's own list), create network
event.

1. Remove every combination that lies entirely inside the health-interface flags
   (prostheses and health-interface items are never auto-installed).
2. If the item's allowed slots contain `Any`, it has a `Wearable` whose
   `autoequipwhenfull` is false (default true), and no general slot is available (§6.5) →
   refused (handcuffs are not put on when the inventory is full).
3. If the list is non-empty and does not contain `Any` (the item must be equipped):
   - check every combination: exactly `RightHand+LeftHand` → free if both hand slots exist
     and the slot-level check (§3.4) passes for both; otherwise the slot of **exactly**
     that type (first one) must exist and pass §3.4. Any free combination → continue.
   - If none is free: take the slot of exactly the first combination's type; if it exists,
     holds an item other than this one, and its first item allows dropping on swap with
     this item (§4.9): drop (§8.1, dropper = user) and remove every item of that slot that
     is interactable by **this** character.
4. Run §6.4 with the (filtered) list.

### 6.8 Removing from a character inventory

Plain removal (§4.6) plus client slot rebuild and HUD hooks. Variant *re-equip from the
same stack* (used when an item is removed from the world, §10.4): if the item was
equipped, after removing it, take its first non-`Any` slot as the limb slot; for the first
of its former slots that still has an item, put that item into the limb slot (§6.6, no
swap, no combine, user = this character). A consumed held flare is replaced in the hand
by the next flare of its stack.

### 6.9 Equip and unequip

**Equip** (item, character, *disable equip effects*): every component is told in
component order (`Wearable`s receive the flag). Per component:

- `Holdable` (and weapons/tools derived from it): only if the item is in a non-`Any`
  character slot whose type is in one of **this component's** combinations. Then: the
  character becomes its picker; equip animation timer reset; if the item also has a
  `Wearable` none of whose combinations equals one of this component's combinations, the
  wearable is unequipped (cannot hold and wear at once, unless the slots coincide); the
  item moves to the character's submarine; a detached wall item gets its original body
  back (no body → stop); if the body is disabled, the hold pose is applied immediately
  (`animation.md` hook); if the character now has the item equipped: body enabled with
  physics (collisions) disabled, component active, server log "equipped" once per new
  equipper.
- `Wearable`: only if, for **every** non-`Any` combination of this component, the item is
  in a slot of each type in that combination. Then: picker set; prosthesis handling if the
  item is in a prosthetic slot (`prosthetics.md` §5.3; may fail and drop the item); wearable sprites attached to limbs (`character-rendering.md`; severed
  limbs are queued); character "wearables changed" (stats, `character-health.md`). Equip
  effects `OnEquippedAsProsthetic` run unless disabled.
- `ItemContainer`: IC §8.4.
- other components: their own equip hooks (later specs).

**Unequip** (item, character): every component's unequip hook. `Holdable`: server log;
if it has a picker: body physics enabled, body disabled, inactive. `Wearable`: if a
picker exists and the character is not removed (dead characters included): undo prostheses
(`prosthetics.md` §5.5), detach sprites, inactive.

**Held items** of a character: the item in the first `RightHand` slot, then the item in
the first `LeftHand` slot if different. **Has equipped** (item, optional type, optional
predicate): the item is the **first** item of some slot that passes the predicate and,
with a type given, whose type is in that type's flags, otherwise whose type is not `Any`.

**Character unequip action** (AI, orders, quick actions): refused if not equipped, not
interactable or stuck. Otherwise try §6.4 with `[Any]` (only if allowed in `Any`), then
with `[Bag]` (only if allowed in `Bag`), else drop (§8.1). Returns true.

### 6.10 Slots used to spawn an item equipped

For items spawned with `equip="true"` (job gear, NPC sets, status-effect spawns):
if the item has `Wearable`s, the distinct combinations of all its wearables; else its
allowed slots, distinct. Remove the exact `Any` combination. Put with §6.4 (no user,
allow replacing intact limbs). Job items also clear the item's *unequip automatically*
flag (AI hook).

Consequence (derived; install survey): an item that is held through a `Holdable` but also
has a `Wearable` is put only into the wearable's slots. The vanilla two-handed guns with
`<Holdable slots="RightHand+LeftHand">` and `<Wearable slots="Bag">` (`grenadelauncher`,
`hmg`, `scrapcannon`, `autoshotgun`, `assaultrifle`, `nucleargun`, `arcemitter`) spawn
equipped **on the back** (bag slot), not in the hands, like a diving suit spawns worn. The
player takes them into both hands by picking them up (§7.1: the `Holdable` comes first in
component order) or with the quick action *equip* (§12.3).

### 6.11 Health interface and prosthetic slots (hooks)

Items in health-interface slots are never swapped (§4.7), never moved out to make room
(§6.4 b) and never auto-installed (§6.7); the player installs them through the health
interface (later UI/health spec). Quick actions on such items open that interface
(§12.3). A prosthetic is refused for a limb the character still has (§6.3). While a
prosthetic is fitted, a hand slot whose hand limb is severed can still be used if the
combination contains the matching prosthetic flag (§6.4 a).

"Attempt to free hands" (before equipping into hands): every item in the inventory is
asked, by slot index, to give up a hand slot it keeps forcibly (a swappable prosthetic's
tool; it only yields to specific items such as handcuffs, or to any item when *forced*).
Rules: `prosthetics.md` §5.7; items without that behaviour do nothing.

### 6.12 Inventory contents from the character file

`<item>` children of `<inventory>` (case-insensitive name): `identifier`, `slot` (slot
type name, case-insensitive; default `None`), `forcetoslot` (false), `amount` (1). More
items than slots is a content error (reported; spawning still happens). Not spawned when
the caller says so, and never by multiplayer clients (the server creates them). In the
editor: created immediately; `slot=None` → the automatic put is called without a
combination list, which §6.4 step 1 refuses (derived: the item stays loose; editor only);
otherwise §6.6 at the first slot of exactly that type with swapping and combining, then
forced there (§4.8) if `forcetoslot`. In game: one spawn request per item through the entity spawner (§10.2),
with the slot as the only combination (or the allowed slots when `None`) and *ignore
limb slots* = `forcetoslot`. After spawning: not in this inventory → content error; if the
character is disabled, the item's body is disabled (once per held item, derived quirk with
no visible effect).

### 6.13 Access rules

- **Interactable by a character**: in editors always; hidden items never (unless asked);
  a held item of the character may bypass non-interactability (component hook); on the
  player team: the item is not flagged non-interactable for anyone or for the player team;
  otherwise not flagged non-interactable.
- **Inventory accessible to a character** (`AccessLevel`: `OnlyIfIncapacitated`,
  `AllowBotsAndPets` (default), `AllowFriendly`): not if the owner is removed or has no
  inventory; while alive and `accessiblewhenalive` is false: only the owner, and only if
  `accessiblebyowner`; the owner always; anyone if the owner is knocked down, ragdolled or
  has both hands disabled; otherwise by level: incapacitated-only → no; bots-and-pets → a
  bot of the same team, a friendly pet, or a character that opted in to friendly access;
  friendly → same team, friendly pet, or opted in.
- **Can access an inventory** (character → inventory): the character can interact at all
  and the inventory is not locked; a character-owned inventory: accessible (above) and
  (it is its own or it can interact with that character, distance rules in the
  interaction spec); an item-owned inventory: it can interact with the item (or with a
  linked item marked "display side by side when linked"), and the container's required
  items and accessibility pass (IC §9).

## 7. Picking up

### 7.1 Interaction entry

When a character interacts with an item (key presses decide which components are hit;
input mapping is a UI/controls hook), for each component in order whose pick or select key
was hit and whose required items are present: if it can be picked and its pick succeeds,
or can be selected and its select succeeds, the component's `OnPicked` effects are applied
(dt 1.0, the character) — **in addition** to any `OnPicked` the component applied itself.
For an instantly picked `Pickable` this means its `OnPicked` effects run **twice** (the
component's effect application has no once-guard; an effect with an interval may skip the
second one). A timed pick returns "not picked" from the pick call, so the effects run once
(from §7.3 when the timer completes). No vanilla `Pickable`-derived component has
`OnPicked` effects (install survey), so this only affects mods. An item that is a container in the character's own
inventory is never "selected" by this. Interaction is refused for non-interactable items,
and campaign interaction types may block it (campaign hook).

### 7.2 `Pickable` pick

1. Refused if any `Pickable` of the item has a timed pick running, if `pickingtime` is
   ≥ the largest float, if there is no picker or it has no inventory, or if the picker's
   inventory is accessible neither when alive nor by its owner.
2. `pickingtime` > 0 (seconds; default 0): the time is modified by talents (hook) and
   divided by (1 + `addedpickingspeedmultiplier` of the held item's prefab) for each held
   item matching each `Equipped` required item of the component. If the picker is picking
   nothing else (or this item), a **timed pick** starts (server: the active picker is set
   and a component event is sent, §13.7). Returns false (not yet picked).
3. Otherwise **on picked** (§7.3) immediately.

**Timed pick** (runs in the coroutine stage, `game-loop.md`; not while paused; not in the
sub editor): every frame, cancel if (the component cancels on selection and the picker has
the item selected) or the picker holds the aim input or can no longer interact with the
item — except that on multiplayer clients, components whose end is decided by the server
ignore these three conditions — or if the item is removed or is now in an inventory.
The timer advances by the coroutine delta. When it reaches the required time: the pick
stops as completed and, if the item still exists and the picker is not a remote player
on this client, **on picked** runs. Progress bar texts are UI hooks. Stopping a pick
clears the picker's "picking component" (and stops its item-use animation) only if it is
this component.

### 7.3 On picked

1. If the item is already in a non-`Any` slot of the picker whose type is in **no**
   combination of this component → refused (it is worn/held through another component).
2. Remember the item's dropped stack (if any).
3. §6.7 with this component's combinations. On success:
   - if the picker does not hold the item and it has a body, the body is disabled;
   - the component's picker is set;
   - all links to and from the item are removed (both directions);
   - **wires are dropped**: for each connection panel of the item, its list of
     disconnected wires is cleared and every wire connected to it is dropped (§8.1, dropper =
     picker) and moved to the picker's position (or the item's, without a picker);
   - `OnPicked` effects (dt 1.0, the picker);
   - client sounds (hook);
   - every other item of the remembered dropped stack is picked the same way (without its
     own dropped stack and without sound);
   - success.
4. Failure: client "fail" sound hook; refused.

### 7.4 `Holdable` pick (detaching)

A removed item → error, refused. A non-attachable holdable picks like §7.2. An attachable
one: refused while detaching is temporarily disabled or when it **cannot be detached**:
attached, outside the sub editor, not a level resource, and (a planter with seeds; or a
connection panel that does not always allow rewiring and is locked, temporarily locked,
or the server forbids rewiring; or outside any hull with no wall to attach to). Attached →
timed pick as §7.2; not attached → on picked immediately, ignoring the picking time.

`Holdable` on picked: on multiplayer clients nothing happens locally (the client only
flashes the slots it would need, or plays the pick sound if they are free, and waits for
the server's inventory state); otherwise §7.3 and, on success, detach from the wall; the
server sends the holdable's state and logs a detach.

## 8. Dropping

### 8.1 Drop an item (generic)

Inputs: dropper, create network event (yes), set transform (yes), ignore stuck in hand.

1. Stuck in hand and not ignored → nothing.
2. If creating an event, the item is in an inventory whose owner is not removed, the item
   is not removed, and this is a multiplayer server (or the dropper is this client's
   character): the parent inventory queues an event, and the item's position updates are
   sent immediately (interval 0).
3. If it has a body: the item becomes active; body enabled with physics; velocities reset;
   with a dropper and set-transform: body moved to the dropper's position, rotation 0.
4. Every component's drop hook (component order): `Pickable` §8.2, `Holdable` §8.3,
   `Wearable` (unequip, then the `Pickable` drop, then "wearables changed" for the previous
   picker, inactive), `ItemContainer` IC §8.4.
5. If it has a container: with set-transform, moved to the container's position (rotation
   0); the container removes it from its **first** own inventory (IC §7.2; derived quirk:
   for an item in a second container of the same item this removal misses and the next
   step removes it properly); container link cleared.
6. If it still has a parent inventory: removed from it (§4.6), parent cleared.
7. Its transform is marked dirty (hull and submarine are re-found on the next update);
   contained item positions of its own containers are refreshed. Client: visibility
   re-check hook.

### 8.2 `Pickable` drop

The picker defaults to the dropper. Without a usable picker: if the item is in an
inventory with a living owner, it will be placed at the owner's position (velocities
reset). Otherwise (picker not removed): wires dropped; item submarine = picker's; place
= picker's position; the item is removed from the picker's inventory (no-op if not there);
picker cleared. Then, if the body exists, is **disabled** and set-transform is on: reset,
moved to the place (rotation 0), enabled.

### 8.3 `Holdable` drop

A rope attached to it snaps; wires dropped; an attachable item gets its original body back
and is detached from the wall; its pusher body is disabled; body enabled; inactive; attach
target cleared. Picker resolution as §8.2 (no picker and no dropper → stop); no inventory →
stop. Item submarine = picker's. With a body and set-transform: velocities reset and it is
placed at the hand that held it (left hand if it is in the left hand slot, else right):
hand position + ((hand − arm).x / 2, (hand − arm).y / 2.5) in sim units, forced into the
picker's submarine; without hand and arm, at the picker's position. Removed from the
picker's inventory; picker cleared.

### 8.4 Dropped stacks

A group of dropped items of the same prefab that behaves as one physical object.

- **Create** (a set of items; clients only when explicitly allowed): one item → nothing.
  Different prefabs, an item without body, or an empty set → error, nothing. With more
  items than the prefab's base `maxstacksize` (§3.1, no extras): split into chunks of that
  size, but the number of chunks is the **integer** quotient count / max (the division
  happens before rounding up), so the remainder items stay ungrouped (derived quirk; e.g.
  10 items with max 4 → two stacks of 4, 2 loose items). Otherwise the items are appended
  (no duplicates) to the stack list of the item on which creation was called, and states
  are applied: the first list member is the **owner**; only the owner's body is enabled
  (with physics); the owner becomes active and its velocities are reset. Server: a
  dropped-stack event (§13.7).
- **Each update of the owner** (`game-loop.md` item update, first step after impacts):
  every other member's body is disabled and moved to the owner's position and rotation.
- **Leave** (when the item gets a parent inventory, or is removed; clients only when
  allowed): its body is enabled iff it has no parent inventory; it stops being owner; it
  leaves the list; states are re-applied (a new owner); its list is cleared; server event
  (empty list).
- Picking up a dropped stack member picks all members (§7.3).
- *Stacked items of an item*: itself, the other dropped-stack members, then the other items
  in its inventory slot.

When does a dropped stack form: when a player drags a stack out of an inventory into the
world (client, §12.2) and on the server after applying a client inventory state (§13.4).

## 9. Combining

### 9.1 Item combine

Combining item A (target) with item B: refused if A is B. Every component of A is asked
(all are asked even after one accepts); combined iff any accepted. A client that combined
locally sends a combine event (§13.7).

### 9.2 Component rules

- **Generic** (any component with `canbecombined="true"`, default false): A and B have the
  same prefab, both have condition > 0 and neither is at full condition. Transfer =
  min(B's condition, A's max − A's condition); nearly 0 → refused. With
  `removeoncombined="true"` (default false): if B's condition − transfer ≤ 0, B is
  unequipped from a character holding it, removed from its inventory and queued for
  removal (removed at once in editors); otherwise B loses the transfer. A gains the
  transfer (the symmetric "A drops to 0" branch cannot happen with a non-negative
  transfer). Without it: A gains, B loses. Accepted.
- **`ItemContainer`**: IC §8.3 (put B inside A).
- Other components (e.g. genetic material) have their own rules (later specs).

## 10. Creation, spawning and removal

### 10.1 Items created inside inventories

Items created directly (single player, editor, direct spawns) are created at a position and
then put with the relevant operation. Job items: each root job item is created at the
character's position, (server: a spawn event first), then equipped (§6.10) or put with
§6.4 using the item's allowed slots; wearable variants are synced (`random.md`: a wearable
draws its variant from the synced stream when created); ID cards initialised; Wi-Fi teams
set; a job item with a parent job item is combined into the parent (§9: the parent
container's rules, user none); children recursively.

### 10.2 Spawning through the entity spawner

A spawn request with a target inventory (optional condition, quality, *spawn if inventory
full* (default yes), *ignore limb slots*, slot type): when spawned, if the request does
not spawn when full and (no slot can probably take the prefab (§3.5) or the owner is
removed) → nothing is created. Otherwise the item is created at the owner's position (and
submarine), condition and quality are applied **before** placing (they decide stacking),
then, unless the owner is removed, put with the automatic put (character: §6.4 with the
slot type as the only combination, or the item's allowed slots; item inventory: IC §5.2;
allow replacing intact limbs). If that fails and limb slots are ignored, it is forced
(§4.8) into the first slot whose first item is empty. If the owner character is disabled
by an event, the item is made inactive. A failed put leaves the item loose at the owner's
position. Callback afterwards.

### 10.3 Character inventory from saves

§14.2.

### 10.4 Removing an item from the world

In order: selections of characters that had it selected are cleared; door/ladder waypoint
links cleared (other specs); connections cleared; if it is in a character inventory it is
removed with *re-equip from the same stack* (§6.8), otherwise removed from its inventory;
parent cleared; every component's removal hook (an `ItemContainer` drops its contents
unless the whole submarine is unloading; in the editor it deletes them, IC §11); lists;
body removed. Removal of the contents is therefore **not** recursive in game: contained
items fall out where the container was.

## 11. Locking

`locked` on an inventory makes it inaccessible to characters (§6.13), and quick actions
ignore items in locked inventories. Status effects set it through the container
(`Locked` property, IC §2). Vanilla: `prostheticbikehornarm` container `locked="true"`.

## 12. Player actions (client; hooks for the UI spec)

These decide which operation the client runs locally; the server only sees the resulting
inventory states (§13.4). Abyssal's UI spec owns layout, highlighting and sounds.

### 12.1 What a drag takes

Pressing on a slot starts dragging its interactable, non-stuck items: the whole stack; with
the *take half* input, the stack minus its first ⌊n/2⌋ items (the higher-condition end,
⌈n/2⌉ items); with the *take one* input, only the first item.

### 12.2 Dropping a drag

- Onto a slot: if the slot is empty, belongs to the controlled
  character's own inventory and its type is in none of the item's combinations, the
  client instead tries §6.4 with the item's allowed slots for each dragged item until one
  succeeds. Otherwise: *allow combine* = false if more than one dragged item, or more than
  one item already in the slot, is partially used (0 < condition < max); also false when
  the slot's item is a container that could take the item but disallows drag and drop or is
  not accessible. Each dragged item in turn (a stuck occupant of a character slot is
  first asked to free the hand, §6.11): §4.4 / §6.6 at the slot with *allow swapping* only
  for the first item, the computed combine flag, user = controlled character; stop at the
  first failure or when the count reaches the item's max stack size in that inventory.
- Into the world over a focused container that can take the first item, or over a
  character (drag-and-drop give, server setting `AllowDragAndDropGive`; always allowed in
  single player): planters plant one seed (`growables.md` §4.3); otherwise each item in turn:
  the container's automatic put, else the character's §6.4 with `[Any]`; stop at the first
  failure.
- Into the world otherwise: every dragged item is dropped (§8.1, dropper = controlled
  character) and a dropped stack is created from them (client side, not allowed → only
  the server forms stacks, §13.4). Editor: delete or drop (editor hook).

### 12.3 Quick action (double click, equip button)

The action is chosen from the **first** double-clicked item, then applied to each item:
stop after one item for *equip* and *use treatment*, after one item placed into a limb
slot, after one item put into a selected container whose `maxstacksize` ≤ 1, and for
*take from container* / *put to equipped item* when the count reaches the item's max stack
size in its parent inventory.

Choice, first match:

1. Not interactable → none.
2. Health window open and the item's allowed slots do not contain exactly
   `HealthInterface` → *use treatment* (health spec).
3. Stuck in hand → none.
4. The item is in another inventory than the character's:
   - in the game screen and not interactable → none; no parent or parent locked → none;
   - swaps allowed: if the item is not inside a container that is in the character's
     inventory: *put to equipped item* if a held item has an own inventory that can take it
     and the character can access it; else *take from character* (other character's
     inventory) or *take from container*. If it is inside such a sub-inventory: *put to
     container* when the character has a selected, unlocked container; else *take from
     container* if the character's inventory is usable by itself.
5. The item is in the character's inventory:
   - a selected item's container that is unlocked and draws its inventory → *put to
     container*;
   - a selected character with an unlocked inventory → *put to character*;
   - being selected by the controlled character whose inventory is unlocked and usable →
     *take from character* (the other one takes it);
   - a held item with an own inventory that draws, is accessible, and can take the item (or
     has 1 slot or sub-containers, allows swapping and the container rules accept it): if
     equipping is allowed: when the item is not equipped and that container has
     `quickusemovesitemsinside="false"` (toolbox) and the item fits a free hand → *equip*;
     when it is equipped and can go to `Any` → *unequip*; otherwise *put to equipped item*;
   - equipping allowed and some combination other than exactly `Any` lies outside the
     health-interface flags: not equipped (or the item has several `Pickable` components)
     → *equip*; equipped and allowed in `Any` → *unequip*; else *drop*, which does
     nothing in 1.15.40.0 (`inventory-hud.md` §14 quirk 1);
   - some combination touches the health-interface flags → open the prosthesis interface.
6. Otherwise none.

Execution:

- *Equip*: (a confirmation dialog first if the prefab has `equipconfirmationtext`). Try,
  from the **last** slot down to the first, every empty non-`Any` slot whose type the item
  allows: §6.6 with swapping, no combine. If none worked: ask items to free hands
  (§6.11), then again from the last slot down, every non-`Any` allowed slot: if it is a
  hand slot holding an item that may go to `Any` and is not in a health-interface slot,
  move that item to `Any` first (§6.4); then §6.6 with swapping.
- *Unequip*: §6.4 with `[Any]` if allowed.
- *Put to character*: the selected character's §6.4 with the item's allowed slots.
- *Put to container*: the selected container's automatic put.
- *Take from character*: the selecting character's §6.7 with the item's allowed slots.
- *Take from container*: into the first open equipped sub-inventory found by slot index
  (UI state), else §6.7 with the item's allowed slots.
- *Put to equipped item*: held items ordered by a priority (10 if one of its slots has a
  stack that can take the item, else minus its contained-state indicator value, IC §12),
  highest first; skip held items without a drawn own inventory; try the automatic put, or
  for 1-slot / sub-container items, §4.4 at slot 0 without combine and with swapping unless
  slot 0 already holds a stack (> 1) of the same prefab. First success wins.

## 13. Network

Byte-exact format matters (AGENTS.md §5.2); the outer entity-event framing (entity id,
event id, ordering, reliability) belongs to the networking spec (`ARCHITECTURE.md` §12).
Messages are bit-packed without byte alignment (bytes and u16 are written at the current bit
position, in the Lidgren bit order the networking spec defines); a *ranged integer* over
[min, max] uses b bits where b = number of bits of (max − min), at least 1 (0 → 1, 15 → 4,
18 → 5, 63 → 6), value stored as v − min.

### 13.1 Inventory state body

| field | type |
|---|---|
| first slot `s` | u8 |
| end slot `e` (exclusive) | u8 |
| for each slot s..e−1: item count `n` | ranged 0..63 (6 bits) |
| then `min(n, 63)` item ids | u16 each, stack order (0 for a missing item) |

### 13.2 Events and chunking

*Create network event* on an inventory (no-op outside multiplayer; on a client it also sets
the sync delay to 1 s): split the slots into ranges: walk slots in order with a running
item count starting at 0; at slot i, if (running + count(i)) > 128 **or** i is the last
slot, close a range [start, i + 1), set start = i + 1 and the running count to 0; then add
count(i) to the running count. Each range becomes one event. Derived quirks: the slot
that overflows is included in the range it overflows (so a range can hold up to
128 + 63 items) and its count is then carried into the next range's tally; a capacity-0
inventory creates no event.

Event envelopes:

- **Item inventory** (event of the owner item, type `InventoryState` = 1 of the item event
  types 0..15, 4 bits): component index of the container among **all** components of the
  item (ranged 0..components−1); server → client only: u16 id of the newest event in the
  server's event list (0 if none); then §13.1. Before creating it the original checks that
  the item is registered in the item list (error otherwise, no event), that the container
  still belongs to the item, and that the range is within capacity.
- **Character inventory** (event of the character, type `InventoryState` = 0 of 0..18,
  5 bits): server → client: u16 newest event id, then §13.1; client → server: §13.1.

### 13.3 Reading (both sides)

Reading a range: if it starts at slot 0, the receiver's partial buffer (per sender on the
server) is cleared for all slots. The slots of the range are filled. The state is
complete when every slot has a list.

### 13.4 Server applies a client state

When complete, for the sending client (ignored without a client character):

1. If the client's character cannot access this inventory (§6.13 with level
   `AllowFriendly` when the server allows drag-and-drop give, else `AllowBotsAndPets`):
   **corrective** events — this inventory queues an event, and every received item that
   exists has its position updates forced (interval 0) and, if it is in another inventory,
   that inventory queues an event. Stop (the buffer stays until the next range 0).
2. Remember the distinct current items and start a list of affected inventories (this one).
3. Accessibility of each received item and each previous item: the client's character can
   interact with it.
4. **Removed items**, slot by slot, each item now in the slot but not in the received list
   for that slot:
   - stuck in hand in a character inventory: for each received item of that slot that is
     interactable and not handcuff-denied (below), ask the inventory to free hands for it
     (§6.11); if the stuck item left the slot, go on with the next item;
   - removable iff interactable by the client's character and not stuck. Denied if it was
     in the inventory, is not accessible, and (it has no previous parent inventory or the
     character cannot access that inventory) — derived: the previous parent inventory of an
     item still in this inventory is this inventory. Denied → kept.
   - otherwise: drop it (§8.1, dropper = client character), restore its previous parent
     inventory to this one, karma hook (item taken from another player), and move its body
     to the inventory owner's position (rotation 0).
   - after the slot's items: add the current parent inventory of every received item of
     the slot to the affected list.
5. **Added items**, slot by slot, each received id that exists and is not in the slot:
   - refused with a warning if the item has no `Pickable`, is attached and its pick is not
     done, has no allowed slots, or is not interactable;
   - server: refused if it is a holdable that cannot be detached (§7.4); denied (position
     update queued for the client if it has a body; position updates forced) if it was not
     in the inventory, is not accessible, and (no previous parent inventory or it is not
     accessible), or if it is a **hand-locking item** (tag `handlocker`, e.g. handcuffs)
     and the character could not access this inventory at level `AllowBotsAndPets`;
   - otherwise §4.4 / §6.6 at that slot: no swapping, no combining, user = client
     character, no network event; then the item is removed (slot level) from every slot
     that does not list it.
6. Character inventories: **both hands**: if both hand slots exist, every item in the
   right hand that allows a combination containing both hands and is not in the left hand
   is put into the left hand slot (§6.6 with swap and combine, user = client character, no
   event); then the same from left to right.
7. The client's buffer is removed. This inventory queues an event; every other affected
   inventory too.
8. Server log lines (picked up / placed / dropped / removed, with counts) and the AI
   "item taken" hook for items the client's own character picked up. For each prefab of
   items that left the inventory: those now lying loose with a body, if more than one,
   form a dropped stack (§8.4, allowed on the server).

### 13.5 Client applies a server state

On a complete state: if the client sent its own state less than its sync delay ago (sync
delay > 0), or a mid-round sync is in progress, or the state's newest-event id is newer
than the last event the client has received, application is postponed (a waiting task
replaces any earlier one); it decreases the sync delay by one fixed step per frame and
applies when all conditions are clear (it gives up when the round ends). Otherwise it
applies immediately.

Applying (skipped if the owner is removed):

1. Each item in a slot whose received list lacks it is dropped (§8.1 without dropper,
   ignoring stuck in hand). (An item in two slots that now lists only one is dropped and
   re-added in step 2.) Still in the inventory → error message.
2. Slots from the **last** to the first, each received id that exists and is not in the
   slot: if this inventory's owner item is itself inside that item, the owner item is
   dropped first (both cannot contain each other); §4.4 / §6.6 at that slot: no swap, no
   combine, **no user** (so equip effects are disabled, §6.4 d), no event, allow replacing
   intact limbs; failure → forced (§4.8; a stacking error is caught and reported); then
   removed from slots that do not list it.

### 13.6 Sync delay

Client inventories set their sync delay to 1 s whenever they create an event (§13.2) or
write their state; placing an item taken from another inventory sets that inventory's
delay to 1 s (§4.5 step 3). The delay only gates §13.5.

### 13.7 Related events (hooks)

Item event types used around inventories: `Combine` (4: the client tells the server it
combined, §9.1), `DroppedStack` (10: the server tells members of a dropped stack, §8.4),
`ComponentState` of `Pickable` (active picker id u16, 0 = stop picking; clients start or
stop the timed pick from it, §7.2). Their bodies belong to the item networking spec.
Items spawned inside an inventory carry the inventory owner id, container component index
and slot index in their spawn data; the client's placement rule is in IC §10.4.

## 14. Saved state

### 14.1 Containers in `.sub` and saves

The `contained` attribute of `ItemContainer` (IC §10). Inventory flags themselves (locked,
extra stack size) — see IC §10.

### 14.2 Character inventories (campaign character data)

Written under an inventory element (the character info's inventory data): for each
distinct item of *all items* (§2.4, so each item once), in order: the item's submarine is
set to the owner's submarine; the item is saved as a full `<Item>` element (item save
spec) with an extra attribute `i` = comma list of all slot indices it occupies (e.g.
`"6,8"` for a tool held in the right hand and kept in a general slot); for each
`ItemContainer` of the item, in component order, a child `<inventory>` element with the
container's contents saved the same way (recursive). A *drop items stolen from the
outpost* argument is accepted but has no effect in this version (derived).

Loading into an inventory:

1. Load every child `<Item>` (any element name is attempted) with discarded ids, deferred
   property events and **deferred contained-item spawning** (IC §10.3). Items whose
   allowed slots touch a prosthetic flag are moved to the front (fit prostheses first).
2. For each loaded item in that order:
   - if creating network events: its parent inventory is preset to the target (for the
     spawn event), the server sends a spawn event and, if it is not at max condition, a
     status event; components get their "loaded into a character inventory" hook; the
     server syncs in-game editable properties. Then the deferred property events are
     flushed.
   - `i` (default `0`); no indices → error, skip.
   - If the first index is ≥ capacity (legacy saves with one slot per bullet): the first
     slot that can take the item (generic §3.4 or the inventory's own check) replaces it; none
     → cannot be placed. Otherwise placeable iff the inventory's slot check with *ignore
     condition* passes at the first index.
   - Placeable: §4.4 / §6.6 at the first index, no swap, no combine, no user; parent set to
     the inventory; then for each slot: listed in `i` and not containing it → forced in;
     not listed but containing it → forced out. (Restores hands + general slot exactly.)
   - Not placeable (the inventory shrank): use **extra duffel bags**: if no bag created so
     far can take it and the prefab `duffelbag` exists, create one — in the character's
     hull, or (if that hull is not in the team's main submarine) in the hull of a random
     waypoint of the main submarine: uniformly among its non-disabled waypoints of spawn type
     exactly `Cargo` (waypoint list order), falling back to those of spawn type `Human`,
     both drawn from the **unsynced** stream (`random.md`); the bag goes to a cargo position
     in that hull (cargo spec), or to the character's position without a hull; server spawn event. Then put the item into the first bag slot
     that accepts it (§4.4, no swap/combine).
   - Server: circuit boxes are marked for initialisation (hook).
   - Child `<inventory>` elements are matched to the item's `ItemContainer`s in order and
     loaded recursively; extra elements are ignored.
   - Each container of the item then spawns its deferred `SpawnWithId` contents, filling
     only what the restored contents left free (IC §10.3).

## 15. Hooks summary

| hook | where | owner spec |
|---|---|---|
| HUD texts, slot highlights, sounds, hints | §4.5, §6.8, §7.3, §12 | UI spec |
| inventory changed → component hook | §4.5 | circuit box spec |
| AI item taken, karma | §4.5, §13.4 | AI / karma specs |
| campaign interaction type cargo → none | §4.5 | campaign spec |
| talent extra stack sizes, picking time | §3.2, §7.2 | talents spec |
| prostheses, health interface, free hands | §6.3, §6.9, §6.11 | health / prosthetics |
| wearable sprites, stats | §6.9 | `character-rendering.md`, health |
| hold pose | §6.9 | `animation.md`, `handheld-weapons.md` |
| `OnPicked`, `OnEquippedAsProsthetic` effects | §7, §6.9 | `status-effects.md` |
| wires dropped on pick | §7.3 | wiring spec |
| dropped-stack update | §8.4 | `game-loop.md` item update |

## 16. Worked examples

### 16.1 Picking up a revolver (human, empty inventory)

`revolver` has `Holdable slots="Any,RightHand,LeftHand"`, no picking time. Interaction →
§7.2 → §7.3 → §6.7 with `[Any, RightHand, LeftHand]`: the list contains `Any`, so no
equip check. §6.4: not in the inventory; list contains `Any` and allowed slots too → free
general slot: passes 1–2 find nothing, pass 3 → slot 8. Placed in slot 8, unequipped (no
effect). `OnPicked` runs (and again from the interaction, §7.1). Network (server): one
event, range [0, 23).

Equip by quick action: choice *equip* (§12.3 5); empty allowed non-`Any` slots tried from
the last: 6 (`RightHand`) → §6.6 → limb branch, combination `RightHand` not blocked → §6.4
with `[RightHand]`: item in slot 8 (`Any` not in `RightHand`) → wrong slot; combination
free; slot 6 empty and allowed → *remove from previous place* = false (already in this
inventory) and (first placement, wrong slot, hand target, current `Any`) stays false →
placed in 6 while staying in 8; `Holdable` equip: in slot 6 which its combinations
contain → body enabled without collisions, active. Saved as `i="6,8"`.

### 16.2 Swapping suits

`divingsuit`: `Wearable slots="OuterClothes"`, `Holdable slots="RightHand+LeftHand"`, an
`ItemContainer` (1 slot, limit 1, oxygen sources), `allowdroppingonswapwith="diving"`,
tags include `diving`, `deepdiving`.

(a) The character wears one (slot 4) and drags another from a `divingsuitlocker` onto
slot 4: §6.6 → slot occupied → §4.4: combine fails (no combining component; the worn
suit's container rejects a suit); §6.3 fails (limb slot occupied); swap step 5a: the
occupant's own inventory has slot limit 1 → §4.7 there at slot 0 is refused (empty slot,
or the new suit is not an oxygen source) → 5b, whole stack: source = locker slot 0 (not a
character inventory, so not "equipped"); displaced = worn suit → put into the locker at
slot 0 (the locker takes `deepdiving`) → succeeds (it is dropped from the character first,
§4.5 step 4, which unequips it) → then the new suit into slot 4 (§6.6 limb branch →
§6.4 `[OuterClothes]`) → success: the suits trade places.

(b) The character wears one and picks another up from the floor: the `Wearable` component
is interacted with first → §7.3 → §6.7 with `[OuterClothes]`: the list has no `Any`; the
`OuterClothes` slot fails §3.4 (stack limit 1) → all taken → slot 4's suit allows dropping
on swap with the new one (tag `diving`, §4.9) → the worn suit is dropped → §6.4 wears the
new suit.

(c) Carrying a suit (derived from §6.4–§6.9, §7.3, §12.3 and `inventory-hud.md` §8.5):
picked from the floor with the `Holdable`'s key (`pickkey="Use"`) → §6.7 with
`[RightHand+LeftHand]` → held in both hands (slots 5 and 6); its `Wearable` is not equipped
(not in slot 4), so its `OnWearing` effects and those of its container do not run. Picked
with the `Wearable`'s key (`Select`) → worn. A double click or the equip button on a worn
or held suit always resolves to *equip* (two `Pickable`-derived components) and moves it to
the other place (from the last slot down: slot 6 when worn, slot 4 when held). Dropped onto
a hand slot → §6.6 limb branch → both hands; onto slot 4 → worn. Dropped onto an empty
general (hotbar) slot: the suit has no `Any` combination, so the drop is redirected to the
automatic put with its allowed slots `[OuterClothes, RightHand+LeftHand]`: worn while slot 4
is empty (§6.4 step 6 puts it first); with a suit already worn (which cannot move to a
general slot) → held in both hands. Empty hand slots are hidden in the HUD
(`inventory-hud.md` §2.10), so a drop onto empty hands is not possible there.

(d) Body armour (`Wearable slots="Any,OuterClothes"`, no `Holdable`) dropped onto a hotbar
slot stays there unworn (§6.6 step 3); its number key or a double click resolves to *equip*
(worn, removed from the general slot); a double click on the worn armour resolves to
*unequip* (back to the first free general slot).

### 16.3 Stacking order

A slot holds flares with conditions [0, 0] (broken, stackable among broken); a full flare
(100) is refused (condition class). In a cabinet slot with [100, 100], a third 100 goes to
the end; the first item (index 0) is taken first. A 50-condition flare never stacks.

### 16.4 Network chunking

An inventory with 40 slots, each holding 32 items: running counts after slots 0–3 are
32, 64, 96, 128; at slot 4, 128 + 32 > 128 → range [0, 5) closes (160 items), the running
count resets to 0 and then takes slot 4's 32. Slots 5–7 bring it to 128, slot 8 overflows
→ [5, 9); and so on: [9, 13), …, [33, 37); slot 39 is the last slot → [37, 40). Ten events.

## 17. Edge cases and quirks to reproduce

1. Character *all items* de-duplicates, item inventories do not (§2.4).
2. Slot type `None` from bad XML matches every combination (§6.3).
3. `bothhands` replaces earlier names in its alternative; slot names are case-sensitive
   (§6.2).
4. Combination lookups by exact type in §6.4 step 6 and §6.7 (multi-flag ≠ any type).
5. §4.7 step 6: "any" success when dropping on swap (leftovers: decision D1).
6. §8.4 integer chunk count.
7. `allowdroppingonswap` alone has no effect (§4.9).
8. `OnPicked` twice for instant picks (§7.1).
9. §13.2 chunk boundary carries the overflowing slot.
10. Removed contents of a removed container fall out (§10.4).
11. A failed spawn leaves the item loose (§10.2).
12. The container link survives removal from an inventory without dropping (§2.3).

## 18. Test plan

Unit tests with hand-written prefabs (minimal XML written by us):

- §3.2 table: every branch (character, carried container, plain container, base 1 with
  extras, clamp 63) and the container minimum.
- §3.4 / §3.5 condition classes, quality, identifiers; `NearlyEqual` vectors.
- §2.2 insertion order, take-first.
- §4.7 swap matrix: equipped vs general source, whole stack vs single, failure restoration
  (state identical to before, including multi-slot items), drop-on-swap with and without a
  character-held container.
- §6.4 / §6.6 / §6.7 scenarios: revolver (16.1), two-handed crate (both hands, no `Any`),
  diving suit replacement, full inventory with handcuffs (`autoequipwhenfull=false`),
  severed hand with and without prosthetic flag.
- §6.8 re-equip from stack after removal.
- §8.4 dropped stack creation sizes (10 / 4 → 4, 4, 2 loose) and owner hand-over.
- §9 generic combine arithmetic (with and without `removeoncombined`).
- §13.1/§13.2 serializer byte-parity fixtures (recorded from the original, §19 item 1) for an
  item inventory and a character inventory, server→client and client→server; chunking at
  128.
- §13.4 / §13.5 application: removed/added/denied items, handcuff rule, both-hands fix-up.
- §14.2 round trip: save `i` lists and nested inventories, reload into the same layout;
  legacy index ≥ capacity; shrunken inventory → duffel bag.

Parity (`crates/abyssal-parity`, ignored tests with the install): load every vanilla item
and character prefab; compare allowed-slot lists and §3.2 limits per vanilla container;
replay recorded client/server inventory messages.

## 19. Open points

Everything the reference source, the install data and the .NET runtime source can answer
is settled above. What remains:

### 19.1 Decisions for the user

- **D1 — item loss in drop-on-swap with a whole stack (§4.7 step 6).** The original loses
  the moved items after the first one (they leave their slots but are neither placed nor
  restored). Options: (a) reproduce exactly (items vanish; the authority's next inventory
  event tells clients the slots are empty, so the wire stays compatible either way);
  (b) put the leftovers back into their source slot (forced, §4.8). Wire compatibility
  does not force (a): only the authority runs this, and clients receive the resulting
  slot contents. **Decided by the user (2026-12-20): (b)** — leftovers go back into their
  source slot, with a log line.

### 19.2 UNVERIFIED (needs the running game)

1. Byte-level parity of §13 (the layout is settled from the source; the parity *test*
   needs recordings): run a dedicated server and a client of 1.15.40.0, record the
   inventory events for pick up, move between slots, equip, drop, swap and a 40-slot
   container with > 128 items, and compare with Abyssal's serializer byte for byte.

## 20. Ledger notes (to apply)

- `Barotrauma/BarotraumaShared/SharedSource/Items/Inventory.cs`: "Slots as ordered stacks
  (ascending condition), stacking rules (full/broken classes, quality, identifier, max
  stack), put/put-at-slot/place/remove/swap (equipped source, whole stack, drop on swap,
  restoration), forced slot ops, queries, network chunking (128 items, overflow quirk),
  state body (u8 range, 6-bit counts, u16 ids). (spec: docs/specs/inventory.md §2–§4,
  §13.1–§13.3)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/Inventory.cs`: "Client state application
  (delay rules, drop then fill from the last slot, forced fallback), drag take
  all/half/one, drop on slot / world / container / character (hooks). (spec:
  docs/specs/inventory.md §12.1–§12.2, §13.5)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/Inventory.cs`: "Server application of
  client states: access check and corrective events, removed/added item rules, handcuff
  rule, both-hands fix-up, logs, dropped stacks. (spec: docs/specs/inventory.md §13.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/CharacterInventory.cs`: "Slot types and
  parsing, character slot check (one item per limb slot, intact-limb rule), automatic put
  with combinations (placement check, free general slot passes, freeing occupied slots,
  hand+general double occupancy), put at slot, auto-equip check, re-equip from stack,
  equip slot list for spawns, initial items. (spec: docs/specs/inventory.md §6)"
- `Barotrauma/BarotraumaClient/ClientSource/Items/CharacterInventory.cs`: "Quick action
  choice and execution (equip from last slot, put to equipped item priority). (spec:
  docs/specs/inventory.md §12.3)"
- `Barotrauma/BarotraumaServer/ServerSource/Items/CharacterInventory.cs` and
  `.../Items/ItemInventory.cs` (server, client): "State write wrappers. (spec:
  docs/specs/inventory.md §13.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/ItemPrefab.cs`: "Stack size attributes
  and per-inventory max stack size; allowdroppingonswapwith (allowdroppingonswap
  overwritten). (spec: docs/specs/inventory.md §3.1–§3.2, §4.9)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Item.cs`: "Parent inventory/container/
  root container links, allowed slots cache, stuck in hand, drop, dropped stacks (integer
  chunk quirk), combine, equip/unequip dispatch, removal from inventories, interact
  (OnPicked twice). (spec: docs/specs/inventory.md §2.3, §7.1, §8, §9.1, §10.4)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/Pickable.cs`: "Slot
  combination parsing, pick (timed pick, picking speed), on picked (wires, links, dropped
  stack), drop. (spec: docs/specs/inventory.md §6.2, §7.2–§7.3, §8.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Holdable/Holdable.cs`:
  "Detach rules for picking, drop position at the hand, equip/unequip body states. (spec:
  docs/specs/inventory.md §7.4, §8.3, §6.9)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/Wearable.cs`: "Equip
  condition (all non-Any combinations), autoequipwhenfull, drop/unequip order. (spec:
  docs/specs/inventory.md §6.7, §6.9, §8.1)"
- `Barotrauma/BarotraumaShared/SharedSource/Items/Components/ItemComponent.cs`: "Generic
  condition combining (canbecombined, removeoncombined), pickingtime. (spec:
  docs/specs/inventory.md §9.2, §7.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Character.cs`: "Held items, has
  equipped, unequip action (Any → Bag → drop), inventory access levels, inventory save
  (`i` indices, nested inventories) and load (prosthetics first, legacy indices, duffel
  bags). (spec: docs/specs/inventory.md §6.9, §6.13, §14.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Networking/EntitySpawner.cs`: "Spawning into
  inventories (condition/quality before placing, spawn-if-full, forced slot). (spec:
  docs/specs/inventory.md §10.2)"
- `Barotrauma/BarotraumaShared/SharedSource/Characters/Jobs/Job.cs`: "Job items: equip
  slots, combine children into parents. (spec: docs/specs/inventory.md §10.1, §6.10)"

## 21. Implementation status (Abyssal)

Code: `crates/abyssal-content/src/prefabs/inventory.rs` (slot flags, combination parsing,
stack size attributes, pickable components), `crates/abyssal-content/src/characters/inventory.rs`
(`<Inventory>` layout and its weighted choice), `crates/abyssal-sim/src/sim/inventory/`
(`mod.rs` store, stacking rules, place/remove/force, put at slot, swap, drop, combine;
`character.rs` §6–§7.3; `ecs.rs` facts, events, `Simulation` API). Tests: unit tests in
`sim/inventory/tests.rs` (§16.1 revolver, two-handed crate and missing hand, §16.2 (a)
suit swap, §16.2 (c) suit worn or held, (d) armour in the hotbar, §16.3 stacking, §3.2
table, swap restore, D1, combine, handcuffs when full, self containment),
`crates/abyssal-sim/tests/inventory.rs` (pick, equip, put into a container, drop through
the API), `crates/abyssal-sim/tests/worn_containers.rs` (a held suit's tank does nothing),
`crates/abyssal-sim/tests/wear_or_hold_install.rs` (§16.2 (c), (d) with the vanilla
`divingsuit` and `bodyarmor`, ignored), `crates/abyssal-sim/tests/weapons.rs` and
`weapons_install.rs` (§6.10 consequence: two-handed guns with a bag wearable are worn when
spawned equipped and held in both hands by §12.3 *equip* / §7.1 pick, and fire). "Worn" (wearable active: `OnWearing`, worn
containers, sprites) is `Inventories::is_worn` / `worn_items` (§6.9 `Wearable` rule), not
"equipped".

Implemented: §2.1–§2.4 (the waterproof chain is not), §3.1–§3.4, §3.5 for spawn checks,
§4.1–§4.9 with decision D1 (b): leftovers go back into their source slot with a log
line; §5; §6.1–§6.10 (equip/unequip are `Equipped`/`Unequipped` events plus the picker;
component equip effects are hooks); §6.11 health-interface rules in swap and freeing;
§6.12 layout (items are not spawned); §7.3 on picked; §8.1 drop (a dropped body is moved
to the dropper's collider); §9.1–§9.2; §10.4 removal with re-equip; §12.1 take amounts.
API on `Simulation`: `create_character_inventory`, `pick_item`, `put_in_character`,
`put_in_container`, `put_item_at`, `combine_items`, `drop_item`, `unequip_item`,
`equip_item` (§6.10: spawn equipped; may wear rather than hold), `hold_item` (into the
hands as a player does: an item not in the inventory is put there with §6.4 first, then
§12.3 *equip*; true when then held), `take_from_slot`, `inventory_hooks`, `inventory_snapshot`; the snapshot
lists occupied slots of non-empty containers and every character inventory. §12.2–§12.3
(slot drops, world drops, quick actions) are in `sim/inventory/player.rs`, called by the
inventory interface (`inventory-hud.md`, Implementation status).

Reading of §6.4 step 5: "the list contains exactly `Any`" is taken as "the list
contains the plain `Any` combination" — §16.1 (revolver into slot 8) needs it; reading
it as "the list is exactly `[Any]`" would put the revolver into every free general slot
via step 7.

Not yet: §6.11 freeing hands, §6.13 access rules (everything is accessible and
interactable), §7.1–§7.2 interaction and timed picks, §7.4 detaching, §8.2–§8.3 hand
drop positions, §8.4 dropped stacks, §10.1–§10.3 item creation, §11 locking checks, §13 network, §14 saves, talent stack bonuses, quality.

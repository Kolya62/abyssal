# Home & Harbor 5: building the player's outpost

Short notes to the code. Behaviour: `abyssal-sim/src/outpost/extend.rs`, `abyssal-world/src/home_harbor/orders.rs`, `plan.rs`,
`moving.rs`, `shop.rs`.

## Sources

Below `DLC/Home & Harbor/`: `SharedSource/Outposts/OutpostBuilder.cs`, `PersistentOutpostData.cs`,
`PurchasableOutpostModulePrefab.cs`, `OutpostSwappableInfoPrefab.cs`, `SharedSource/Campaign/ItemSwapStorage.cs`,
`ClientSource/ClientSource/Outposts/OutpostBuilderUI.cs`, `OutpostItemSwapUI.cs`; vanilla `Map/Outposts/OutpostGenerator.cs`,
`Upgrades/UpgradePrefab.cs`, `Items/Item.cs` (replacing an item).

## 1. Orders

- A bought module is a `PendingOutpostModule` in the location's data: gap it joins (id in the saved outpost), module, index of its own
  opening, hallway length (−2500 to 2500, below 0 to the left or down), world steps left, what it was made of. Every world step takes one off.
- Modules to go: `pendingModuleRemovals`, their indices.
- Both happen when the outpost is loaded: first finished modules in the order of purchase, then removals. Orders that wait get the new
  ids of their gaps.

## 2. Joining

- The gap has to belong to a module that stands; the module's opening faces it. The module file may have changed: then any gap on that side.
- Distance: the least hallway when the parameters ask for one and there is a door, plus the ordered length.
- Stands it in another (hulls and walls, 16 px allowed per side), it goes on outwards by 50 at a time, at most 2000. When that brings
  it across a hallway, below the first module, or above one that needs a free sky (`disallowmodulesabove`), it stays where it was, with a warning.
- Then a hallway as in generated outposts, unused doors closed, ladders fitted, wires between the junction boxes at both ends. These wires
  belong to the hallway even when there is no other part of one.

## 3. Removing

Its entities, hallway, the wires of its devices; the door of the module before is closed again. Not the first module, not one without a
door to the module before (stairs), not while others hang on it or are ordered for it.

## 4. Moving

- Only along the hallway, which gets no shorter than none and no longer than 2500. Everything that hangs on the module goes along, orders too.
- Carried out when the outpost is saved, kept nowhere else. Hallways with a moved end are left out of the document and made anew
  when it is loaded. Loose things in them stay at the same part of their length; so do the nodes of wires. Other nodes go with the module
  they are in, outside with the one before them.
- An order is moved by changing its hallway length.

## 5. Room

In the plan (hull bounds): no overlap with other modules (16 px allowed per side between neighbours), no hallway through modules or
other hallways, not below the first module, nothing above modules that need a free sky. Of what is moved only the module that is
dragged is compared with everything; the rest only with what stays. The original compares pixels of its window; ours allows 8 px of the
outpost instead.

Offered: gaps at the edge of a module whose door is closed (switched off) and where nothing is ordered.

## 6. Buying modules

For sale (`sold`); fewer than 30 modules, fewer of its category than `maxcountpercategory` (standing and ordered); technology; price
(that of the file when 0); materials as for upgrades, from the player and the submarines. Giving an order up returns the price and
the things (into the inventory, else to the floor). A standing module has the category it was bought as, others that of the
definition with the same file.

**Second faction**: the last finished order with `outpostsecondaryfaction` sets it; without one, when such a module is to go, that of
another that stays, else none. Looked at in every world step and when a round at the outpost ends. The shops then
sell what the factions allow; there are new people to hire.

## 7. Other devices

- Choices: the empty mount, then everything for sale with the same `swapidentifier` the factions allow. Price: a tenth of a submarine's,
  nothing for one that waits in the store; there everything goes that was taken out and has a price. `OutpostSwappableInfo` names the
  technology (not needed for stored ones).
- What goes with it (loaders) is exchanged too, as in submarines.
- **Different**: the original exchanges the device at once, ours when the outpost is saved; it is there after loading. The button that
  saves and reloads is therefore also offered for exchanges.

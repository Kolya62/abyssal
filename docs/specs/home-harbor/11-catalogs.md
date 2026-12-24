<!-- Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md) -->
<!-- SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception -->

# Home & Harbor: catalogs and blueprints

Short notes; the rest is as in the public source, read directly (user decision 2026-12-22).

**Sources**: `DLC/Home & Harbor/` → `SharedSource/Items/Components/{ItemCatalog,ItemCatalogBlueprint}.cs`,
`SharedSource/Outposts/{OutpostCatalogPrefab,OutpostBuilder}.cs`, `ClientSource/ClientSource/Items/Components/ItemCatalog.cs`,
`ClientSource/ClientSource/Outposts/OutpostBuilderUI.cs`; base game: `Holdable.cs` (shared and client part); data
`Content/Items/Tools/catalogs.xml`.

## 1. A catalog (`ItemCatalog`)

- Categories with offers (`CatalogItem`): item, `cost`, `ResourceCost`, `RequiredResearch`, how it may be placed. Items can bring their
  own entry (`CatalogItem` with `catalog` and `category`); it replaces the catalog's entry for them, a new category goes to the end.
- Bought (researched, money, materials from the player and what lies in the player's submarines): a blueprint of that item comes into
  the inventory (`overrideblueprintitem`, else `blueprintitem`).
- In a campaign it vanishes when no character carries it or the level is no outpost (`RemoveIfNotInPlayerInventoryOrOutpostLevel`), and
  in another level than the one it appeared in (`RemoveIfLevelChanged`).
- Used on something it offers that has the tag `detachable`: after 5 s (bar "progressbar.deattaching"; ends early when the player aims,
  opens the thing or leaves its reach) its contents are dropped, it is gone, and a blueprint that was placed before is in the
  inventory. A thing that can be taken off normally is taken off normally; else the message `catalog.detachfailure`.
- What can be taken back is highlighted while the catalog is in hand.

## 2. A blueprint (`ItemCatalogBlueprint`)

- Is called `blueprint` with the item's name, has the item's description and size. Its rules come from the offer it was bought as, or
  from the catalog named in `InheritCatalogPropertiesFrom`. All of it is saved.
- Placed like something attachable (§3) it becomes the item itself: at that place, at the chosen depth and mirrored as chosen, with the
  tag `detachable`; without its usual contents when it was placed before. An attachable item is attached. The devices of the outpost
  are counted again.

## 3. Placing

- Not over things with the forbidden tags or identifiers, by the size of the item to be placed (4 px may overlap).
- Not in submarines of other teams, unless allowed (`itemmsgcannotattachotherteam`).
- At most so many per submarine or outpost, module and room, counted by the item that is placed; attachable ones count when they are
  attached. Hallways count as a module of their own. Messages: `itemmsgtotalnumberlimited`, `…outpost`, `toomanyattachedinmodule`,
  `toomanyattachedinhull` with (now/most), red.
- While aiming: the picture of the item at its place, half transparent (0.8 when its depth can be changed), red where it cannot go, what
  is in the way in red; a grid of 14 cells around the player; a red mark in the middle; beside it the keys for depth, mirroring and
  free placing. The key for interaction labels switches the grid off.
- Depth: 0.01 per press of the scroll keys, held for longer it runs, within the range of the offer. Mirroring: the use key.

## 4. Getting a catalog

The buttons in the builder tab: one per `OutpostCatalog`. Locked without its technology, without a management terminal in the outpost, or
with full hands. The catalog comes into the hands; one that is already carried is taken into the hands.

A management terminal counts wherever it stands in the outpost or in a submarine docked to it. The buttons stand at the bottom on the
right of the tab, their names below them; a click closes the window, the hands are needed.

## 5. The window of a catalog

- Open while the catalog is in the hands (`GuiFrame` of the component, on the right): name, filter by name, a button for everything and
  one per category (`ItemCatalogCategory.<id>`, else `CategoryButton.Misc`), tick boxes "researched only" (on at first) and "materials
  available", the list.
- Each category has a heading that folds it; folded at first when nothing in it is known. What is known comes first. The filter looks
  through folded categories too.
- An offer: picture (inventory icon, never enlarged), name, description, price (green or red, none for 0), each material with has/needs
  (its picture changes every 3 s when several items will do), how many there are and may be: in the outpost or submarine, in the module
  (only when stricter than in the outpost), in the room; the button "purchase", which asks first. What needs an unknown technology lies
  under a dark cover that names it.
- What the crew has is looked at once a second. It counts what the player carries and what lies in the player's submarines and outpost,
  but not what is in containers whose goods are not sold.
- After a purchase a box tells how to use the blueprint (`catalog.purchasemessage`).

**Tests**: `abyssal-ui/src/hud/machines/tests/catalog.rs`, `abyssal-sim/tests/furnishing.rs`; on the install:
`furniture_is_bought_and_put_up` (`abyssal-world`, also saved and loaded), `furniture_is_bought…` and `a_blueprint_is_aimed_and_put_up`
(client, with pictures).

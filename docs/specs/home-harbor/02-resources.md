# Home & Harbor 2: resources, the world step, the log

Short notes to the code (user, 2026-12-23: for the DLC the code is written from the public source directly). Definitions:
`abyssal-content/src/home_harbor/economy.rs`; behaviour: `abyssal-world/src/home_harbor/`.

## Sources

Below `DLC/Home & Harbor/SharedSource/`: `Economy/Resource.cs`, `ResourceManager.cs`, `ResourceStatusIndicator.cs`,
`EconomyHooks.cs`, `ModifyResourceAction.cs`, `CheckResourceAction.cs`, `Economy/Resources/*.cs`, `Outposts/EconomyLog/*.cs`.

## 1. Amounts

- A fixed amount (`staticamount` ≥ 0) wins over everything. Below 0 means unknown; then `simulatedvalue`, if ≥ 0, counts for all
  rules, while windows show "unknown". Setting a resource whose true amount is unknown does nothing.
- Limits hold only in the direction of a change: an amount already beyond one stays, but does not go further.
- `Override`s (location type, faction, excluded location type) replace limits, in order, after the save was read.
- Kinds: *simple* keeps a number; *variable* runs its setters from 0 every time it is asked, then its temporary effects, then its
  limits; *linked* is a population of the outpost (whole numbers, .5 to
  even; the current one is the base without those killed recently, in the player's outpost its inhabitants); *facility* counts devices by tag, unknown until
  somebody looked; *mission* counts missions on offer by tag; *people*, *lighting*, *furnished rooms* are measured when the player
  enters or leaves; *research points* are always 0 and go to the active technology; *items*: part 3.
- A *combined* one is the sum of its parts. A change is spread by `ratio` over the parts that can take it (growing: those with
  `allowincrement`; shrinking: those with something left), what does not fit goes round again, at most 100 times.
  `decreasesequentially` empties them in order first.

## 2. New and loaded outposts

New: in the order of identifiers (compared in capital letters, so `_` after `Z`: the game runs with invariant
globalization) each resource with a `defaultamount` gets a whole number from the first to below the second,
from a Mersenne twister seeded with the hash of name identifier + `x,y` of the location. Loaded: the saved ones in their order,
then those that are missing and belong to this location type and faction.

## 3. Conditions and changes

A condition compares a resource with a number or another resource, or asks for a status indicator. A missing resource fails.
A change (`Generation`): every `interval` steps, not at some location types, by chance, if the conditions hold (all, or one with
`conditionalcomparison="or"`); its operators run in order on the amount, never below 0. The change that really happened goes
times a ratio to and from other resources.

## 4. Status indicators

On or off since the last look: for the resource itself when it is set and in every step, for all when the player enters. Some
depend on others, so entering looks twice. While on they change prices by item tag and can fill the stores.

## 5. The world step

For every location with an outpost: (player's) generators, skill gain, work bans (part 3); then each resource in order: missions
by chance, its indicators, its changes with a log line each, its temporary effects one step older. Then the tax of a player's
outpost: ⌊min(wealth, 200) × inhabitants ÷ 10⌋ marks to its wallet. After all locations the active technology is checked.
Money spent at a location: wealth + price ÷ 100, logged as one line when leaving.

## 6. Log

A hidden resource is told as `logasresource`, else as the sum it is part of; if that is hidden too, not at all. Lines that differ
only in numbers are joined; below 0.05 nothing is written. The last 3 world steps are kept.

## 7. Save

`ResourceManager`: one element per resource, named by its kind, with `identifier`. Amounts: simple `Amount` (not when 0),
lighting `CalculatedAmount` (not when −1), furnished rooms `CalculatedAmount` (not when 0); variable: `TemporaryEffect` children.
Abyssal writes unknown resources and attributes back.

## 8. Item resources

Source: `Economy/Resources/ItemResource.cs`. The amount is the sum of its items; one item is worth 1 ÷ `itemratio`. Item
amounts are kept in units of the resource, and an item counts in every resource that takes it: changing one changes all.

- `GeneratedItem`: appears when the resource grows, if the faction (`None`: no faction) and biome fit and the new amount reaches
  `threshold`. `Allow`: only counts. Both name an identifier or tag, without `excludeditem`.
- A change is made item by item. Which one is drawn by weight: `ratio` × (0.1 to 1 by how far its last item is begun) × (growing:
  1 to 0.01, shrinking: 0.01 to 1, by how much of its share there is; its share is limited by `maxcount` outside the player's
  outposts). Gradually used ones finish the begun item first. What is still too much then goes in proportion from everything.
- A tag that stands for several items: begun items are filled up (or used up) first, then one item after the other, growing by
  chance, shrinking the one with the least left. A growing name that is itself an item means only that item.
- Quirk: an item that `excludeditem` keeps out appears all the same when `Allow` names it.
- Saved as `AccumulatedItem` children (`identifier`, `amount`); one that no longer belongs is dropped.
- Not yet: placing the items in an outpost and counting them there (`spawnpriority`, `spawnifnospaceincontainer`,
  `conditionmin/max`, `avoidemptyingcontainer`, depleted items).

## 9. Generators

Sources: `Economy/ResourceGenerator.cs`, `Economy/EconomyHooks.cs`. In a world step, in the order of the outpost's list, each
that is active: products with a schedule take their next amount; if its `Requirement`s hold, its recipes, then its products.

- Recipe (`ConvertItem`): on by default or as the player switched it; needs its item counts and all ingredients, set aside one
  after the other. Saves know a recipe by a hash of its text, so that text must be built exactly like the original's.
- Product: at its biomes, below `maxitemcount` of its items; amount by skill (0 to 100) or flat, × resource × factor, at most
  `amountcap`, × (1 − what earlier ones of its `diminishingreturnid` group took). With items: one at a time by weight. Research
  points count only from the player's outposts. `maximumrecipespertick` limits recipes and products together.
- The definition is taken from the item prefab (component by name and index), only plants and creatures keep their amounts.
- A generator with `disablegenerationwhileinoutpost` rests in the step after a visit; the skill is the mean of who works there.

## 10. Item extensions

Source: `Barotrauma/BarotraumaShared/SharedSource/Items/ItemExtensionPrefab.cs`. `ItemExtensions` files add components to items by
`items` (else by the extension's own identifier) and then by `tags`, tags sorted, no extension twice. They follow the item's own
components. Kept in `ItemPrefab::added`; the simulation does not make them yet.

Quirk: the event triggers of the DLC's data name `locationtypes`, but the original reads `allowedlocationtypes`; so they start at
every location type.

## 11. Event actions

Sources: `Economy/ModifyResourceAction.cs`, `CheckResourceAction.cs`, `Events/CheckTechnologyAction.cs`, `UnlockTechnologyAction.cs`.

- **Which location**: current; start = a mission's origin, else its first location, else the level's start, else the current one;
  end = the mission's destination, else the level's end, else the current one. The check takes the mission's first and second
  location as they stand, without origin and destination.
- **Change**: `operation` (set by default) with `value`; the old amount is that of the resource the log tells (a hidden part: its
  sum), also when a part is set (quirk). `duration` above 0: an effect for so many world steps, calculated resources only.
  Read-only resources cannot be changed. Log: `logtexttag`, else by `source`; without both nothing is told. The other location of the
  line: the end when the outpost is the mission's origin or people came back, else the start.
- **Check**: `condition` (else `value`) like the conditions of §3, or a status indicator. `probabilitybased`: true with the chance
  amount / asked, turned round for "less than". A resource nobody has here: false.
- **Technologies**: finished or not; finish at once.
- `recountoutpostitems`: the goods of the outpost the player is at are counted first (§15), without a line in the log.

The simulation does not know outposts: a question goes to the campaign and the event waits; the answer comes before the next tick.
The actions of a mission's result run at once: they stop at a question, get the answer and go on. The actions of an event at a round's
end cannot ask yet (none of the DLC's does).

## 12. Prices

A status indicator that is on multiplies buying and selling prices of items with one of its tags; with "plenty" a store that is
restocked holds the most it can, also beyond its lifetime supply. The stores get this whenever the outpost's indicators are looked at.
Money spent at the current location (stores, clinic, hiring, upgrades, submarines): 1 wealth per 100 marks where the outpost has
wealth, one line in the log when the player leaves.

## 13. Missions outposts send

Sources: `Economy/Resource.cs` (mission triggers), `Events/TryTriggerResourceMissionAction.cs`.

- When: every world step each resource tries its triggers, each with its probability, before it changes itself. Player outposts too.
- Who: `allowedfactions`, `allowedpreviousfactions` of the sender; conditions without a destination hold at the sender.
- To whom: any location within `maxdistancefromdestinationoutpost` connections, in random order; the first with resources that suits:
  the faction rules (same, before the same, other, none, hostile: the opposing faction's, or a player's outpost when the sender is
  hostile to the player), `requiredestinationplayeroutpost`, `requirenonhostiletoplayer`, `requireenteringlocation` (the current
  location), gates between biomes, no mission of the types `disallowifmissionsoftypeinpath` on the first connection of the way, and
  the conditions about the destination. Distance 0: the outpost itself, by the same rules.
- The mission is unlocked at the sender (identifier, else tag; `[faction]` = its faction) in the first connection of the way and gets
  the whole way as its path. Difficulty for the choice by tag: the sender's level, or the highest of the visited levels with
  `difficultybasedonfurthestexploredlevel`.
- Then its `Generation`s change the sender and, with `target="destination"`, the destination; logged as `CargoPaid` or by their text.
- By an event: the nearest first (random among equals); a neighbour to the current location, or the current one to a neighbour. The goods are
  counted before, and match the stock again after.

## 14. Counting the live outpost

Sources: `Economy/EconomyHooks.cs` (entering, leaving), `Economy/Resources/NPCResource.cs`, `LightingResource.cs`,
`FurnishedHullResource.cs`, `FacilityResource.cs`, `Outposts/OutpostFacilityManager.cs`.

- When: a round starts at an outpost, and it is left. Until then unvisited outposts use their simulated values. What was counted last
  holds while nobody is there. Counted when the outpost's people change: not yet.
- **Rooms**: hulls of the outpost itself, without wet rooms, airlocks and passages.
- **Light**: percent of rooms where the first light of each item that is in no inventory, range × opacity summed, is more than 0.1 ×
  (width + height). The definition's own threshold is never read (quirk; the install's is 0.1 too).
- **Furniture**: rooms with all needed items (one named twice: two of them), none of the excluded and, of the counted group, a number
  within the range. Items in containers count.
- **People**: all of the round's outpost inhabitants, also dead ones: `amountaddedbyjob` for an accepted job; from `minskillamount` on a
  share between `amountaddedbyskillmin` and `-max`, linear up to level 100.
- **Devices**: items by prefab in the outpost and the outposts docked to it, not the submarine: visible, interactable, not carried by a
  character; plants only alive in a planter; devices for walls only on one. What the making of the outpost switched off (doors to nowhere, their
  ladders and wires) counts too (quirk).
- Then each `EventTrigger` of a resource starts its event with its probability, for its factions and location types, when its conditions
  hold.
- Not yet: generators from its devices.

## 15. The goods as items

Source: `Economy/Resources/ItemResource.cs`.

- **Goods**: items of the outpost and the outposts docked to it; not hidden, not interactable, attached, wired, planted or carried.
- **Arriving**, resource by resource in the order of `spawnorder`: for each of its items the wanted number is its amount × `itemratio`,
  rounded down; below the rule's threshold 0, at most its `maxcount` (neither when taking things away from a player's outpost). Another
  resource that wants more of the same item decides. Items of the resource it has none of: 0.
- **Too many**: taken away, first those lying loose, then in a container not meant for them, in one of second choice, of first
  choice, last from containers nobody should take from (`donttakeitems`, `donttakeitemsunlessemergency`, `avoidemptyingcontainer`). What was
  in them stays where they were or goes where it belongs. `depleteitemsinsteadofremoving`: condition 0 instead, and such items count no
  more; `depleteitemsgradually`: the condition counts as a part of an item, the emptiest are used up first, below 1 % nothing is left.
- **Too few**: made, by `spawnpriority`, in the containers meant for them, else in lockers, else in crates in the cargo room. Lying
  loose with `spawnifnospaceincontainer="false"`: not made after all, but it counts as there. Condition between `conditionmin` and
  `-max`. Then what came goes into what came with it (tanks into suits).
- Empty containers with the tag `avoidemptyingcontainer` get one of the resource's items (reactors a fuel rod).
- **Leaving** (and saving there): the amounts become those of the items, only where the whole number has changed (used up bit by bit:
  always); logged as `PlayerResourceTransfer` with the outpost itself as the other location.
- Compared with a save of the original (a city, 967 things): all fixed devices equal, 963 things, the rest are clothes and loose bits.

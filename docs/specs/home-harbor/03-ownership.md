# Home & Harbor 3: outposts of the player, shortcuts

Short notes to the code. Behaviour: `abyssal-world/src/home_harbor/ownership.rs`, `shortcuts.rs`, `events.rs`.

## Sources

Below `DLC/Home & Harbor/SharedSource/`: `Outposts/PersistentOutpostData.cs` (ownership), `LocationShortcutManager.cs`,
`Campaign/CampaignEndHooks.cs`, `Events/SetOutpostOwnershipAction.cs`, `SetOutpostConqueredAction.cs`, `CheckOutpostConqueredAction.cs`,
`CreateShortcutAction.cs`, `DiscoverLocationAction.cs`, `Outposts/WaitForPlayerOwnedOutpostAction.cs`.

## 1. Changing hands

- Refused without `force`: gates between biomes, locations whose type may not change (their own rule, their type's, a mission's).
  The original also refuses pre-built fallback outposts (**not done**: ours has none).
- **Becomes the player's**: the type it had is kept (`OriginalLocationType`), its faction becomes the previous one and it has none; type
  `PlayerOutpost`; the people stay as many as they were. "Conquered" is forgotten. Resources start anew, as with every change of
  type; when the crew is there, goods and devices are counted at once. The round's outpost belongs to team 1 from then on. Running
  events with `unlockpathevent` end and the way to the next biome opens.
- **Stops being it**: the type it had before. Popups `outpostclaimedpopup`, `outpostlostpopup` (`.title`, `.text`).
- `PlayerHasOwnedOutpost`: whether the player has one now.
- **The campaign starts over**: each is given back to its original faction (else the previous, else the one with the largest share of
  outposts), all data new; only the shortcut stays. Then the ordinary reset.
- Not yet: dwellers.

## 2. Conquered

Set by an event with the faction the outpost has then ("None" without one). Counts while the outpost has that faction or none.

## 3. Shortcuts

- Given out when the map is made, after the start outpost has its type, from the synced stream: every location in turn that is no gate,
  may change its type, is not the start or beside it, no end location and not in the last biome. Nearer than 200 to one of the same
  biome: none; else with a chance of 0.66. Again from the start, up to 100 times, until every biome has two.
- Empty places have them too; seen and used only at outposts, once the story has unlocked them.
- On the map (`LocationShortcutManager.cs`, client): a mark at the lower right of the location, when it is discovered or at most two
  connections away. A click opens the list of the places the crew has visited, with the clicked one chosen; only where the current location
  has a shortcut. The player's own places first, then the nearest; distance in km. The way there: the same question as for leaving with a
  flooded or infested submarine, then the round ends and the crew is there. Alone: a text that it leads nowhere yet.
- While the list is open the map shows the names of all marked places; the one looked at is highlighted, off the screen by an arrow.
- `MissionActionExtended`: `requireplayerowned`, `requireshortcut` limit the place, `createshortcut` gives the found one a shortcut.
- Compared with a new campaign of the original: all 54 equal.

## 4. Event actions

Ownership: the current location, or the mission's first or second location. Discover: the mission's origin or first location, or its
destination (default), else the ends of the level; `markasvisited` does not count as a visit. Waiting for an outpost of the player: asked
every tick (the original: every `recheckperiod` seconds).

## 5. The outpost as it was built

Sources: `PersistentOutpostData.SaveLocation`, `OutpostBuilder.LoadOutpost`, `RefreshEntitiesInModules`; vanilla
`Map/Outposts/OutpostGenerator.cs` (`PlacedModule`). Behaviour: `abyssal-world/src/home_harbor/building.rs`,
`abyssal-sim/src/outpost/saved.rs`.

- Written when a round at the player's outpost is saved or left: element `Outpost` in the location's data, a submarine document
  (`submarine-format.md`) with one `PlacedModule` per module first: file name (`SubmarineInfo`), index, previous index, sides, offset,
  bounds, the ids of its entities and of its hallway, its gaps with their file rects, the category it was bought as.
- Things that can be carried belong to the module in whose room (or the hallway to it) they lie; contents go with their container, wires
  with the first item they are connected to, things outside with the wall behind them. Everything else stays where it was.
- `IsDisabled` is written for every entity: closed doors and the like stay closed.
- The first time there is no document: it is put together from the elements of the module files. Later it is changed like the
  submarine's (`submarine-format.md` §4.9).
- **Loaded** where an outpost would be generated from modules, after the parameters are chosen (nothing is drawn from the stream). In a
  level between locations only the first module, unused doors closed. Oxygen generators find their vents anew, faction layers are off,
  no supplies are put in, nothing is taken away as "taken before".
- The location and its connections become as dangerous as the hardest level visited in person. `WorldStepOnLastVisit` is noted for every
  outpost made from modules, whoever owns it.
- Kept packed in memory; it is read only on arrival and when a save is written.
- Not yet: dirt and infested vents after some time away (with the workstations), changes of modules.

## 6. What the crew may do there

Wires, taking devices off, using everything; any ID card opens what asked for a card of the outpost's people. Things are the crew's: no
theft, they can be sold. Reactors use fuel and melt down as their prefab says, whatever the module file set. Given back, it is locked again.

## 7. Deaths and claims

- When somebody who lives there dies: resources with `DecreaseOnNPCDeath` lose that much (calculated ones for
  `DecreaseDurationOnNPCDeath` world steps), told in the log as `economylog.resourcelostduetodeath`.
- An outpost of others, built from modules, whose type allows it (`AllowClaimingWhenPopulationLow`) and may change: when fewer than
  `InsufficientPopulationThreshold` of the initial people are left after a death, it counts as conquered and an event with the tag
  `outpostconquered` starts; found like that on arrival (or once a mission to clear it is done), one with `outpostclaimable`. Once a round each.

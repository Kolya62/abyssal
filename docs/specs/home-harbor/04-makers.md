# Home & Harbor 4: devices that make resources, dwellers, workstations

Short notes to the code. Behaviour: `abyssal-content/src/home_harbor/makers.rs`, `abyssal-sim/src/sim/makers/`,
`abyssal-world/src/home_harbor/generators.rs` (what is made: `02-resources.md` §9).

## Sources

Below `DLC/Home & Harbor/SharedSource/`: `Items/ResourceGeneratorBaseComponent.cs`, `ConditionalResourceGeneratorComponent.cs`,
`GrowableResourceGeneratorComponent.cs`, `CreatureResourceGeneratorComponent.cs`, `WorkstationComponent.cs`, `WorkstationStoreInfo.cs`,
`Economy/EconomyHooks.cs`, `Economy/ResourceGenerator.cs`, `Outposts/OutpostDwellerInfo.cs`, `Outposts/OutpostDwellerManager.cs`.

## 1. Parts

- `ItemExtensions` add components to items of other packages; they are parsed with the item, after its own. (Their texture paths are taken
  from the item's package; the DLC uses none of its own there.)
- Four components make resources; each has at most one `ResourceGenerator`: a machine whose conditions decide (looked at every
  `CheckInterval` seconds), a plant, a trough for farm animals, a workstation.

## 2. Ids

- Every such part in a campaign gets the next number when it is made or loaded without one (`LastAssignedUniqueId` in the campaign,
  `GeneratorId` in the item's element), in the order items come into being, also in outposts of others and in the submarine. Numbers of
  things that are gone are not given again.
- The outpost's list (`ResourceGenerator` elements) is made anew when the crew arrives, when an event changes people or goods, and when it
  leaves: every part in the outpost and what is docked to it as an outpost, after a look at whether it works, stations first.
- Compared with a save of the original made in a city: all 24 equal but for the numbers (that outpost is generated again each time).

## 3. Plants

- Work while planted, alive and (if `RequiredWorkstation` says so) a workstation of that name or tag in the outpost is at work.
- Bear the amounts of the definition times the plant's own product multiplier, and in the coming world steps what they will have grown to:
  600 s ÷ growth interval × `AwayGrowthRateMultiplier` vines a step. What is borne has the weights of an attribute plants no longer
  have: all 0, so the first is taken.
- Back after some steps (the save tells the step while the plant worked) in the player's outpost they grow at once what they missed.

## 4. Machines

Conditions of the item, all of them. A generator with `DisableGenerationWhileInOutpost` does nothing in the steps of the round that has just
ended at its outpost: the round has done it (fuel burnt, fruit borne).

## 5. Dwellers

- The people of the player's outpost are kept as persons (like crew records) in `OutpostDwellerManager` / `OutpostDwellerInfo`: workstation
  id, world steps off work (below 0: until told otherwise) and why, the skill their work teaches. `NPCSpawnStatus` tells whether they
  are known; if not, the next visit makes them as in any outpost and they become dwellers.
- Becoming one: team `FriendlyNPC`, no faction, no grudge, no service, no title; a hidden job becomes `outpostdweller` with the same
  skills. Only those the outpost itself brought, not people of missions.
- On arrival each stands at their workstation, the others at a spawn point. The population is their number; the initial one is unknown.
- When the number changes while nobody is there, those without work go first, newcomers come from the NPC set `playeroutpostnpcs`; a
  workstation nobody works at any more stops. While the player is there changes wait until they leave.
- World step: production with the mean skill of who is assigned; then everybody assigned learns (`character-info.md` §4.6, at most 2),
  then time off work runs out.

## 6. Workstations

- Holds `MaxAssignedNPCs`; when full, the first goes. Meanwhile they have the workstation's job (with their own skills), its window for who
  talks to them, and the hidden order `operateworkstation` with the fixed priority `ObjectivePriority`.
- Works (for production) while somebody is assigned and every item of `ItemsRequiredForResourceGeneration` is in the outpost or on them.
- Leaving: orders cleared, own job back, what the work made them carry is put away, they look for clothes.
- Abyssal: who gave up (no way there) tries again after 30 s; in the original they stay idle until assigned anew.

## 7. The work

At the station, every 10 s: put away what is unwanted, look for what to carry (with condition) and to wear, needed things first; with those
they get the orders of the station (every `OrderReassignmentInterval` seconds instead, if set; `OrdersRequireIdle`: only when they have
nothing else to do), bring what belongs into the station, operate other devices named. Desk jobs keep within `DeskJobWanderDistance`
(at least 50), others idle in the station's room. `findweapon` looks only for a better weapon than they have.

## 8. Neglect

For the world steps since the last visit: each mechanically repaired powered machine leaves an oil decal with a chance of steps ÷ 20 ×
`OilDecalChanceMultiplier`, except as many (at random) as staffed stations maintain (`MachinesMaintained`). Rooms get dirt, more towards the
floor: 3 % per pet and 15 % × water level, at most 10 %, per step × `HullDirtinessMultiplier`.

## Titles and talks

- While somebody works at a station with a `JobTitle` they are called that; the people of the player's outpost have no other title.
- `ConversationEventIdentifier`: that event runs while anybody works there (one for each station), its speakers are those who work there,
  under `ConversationSpeakerTag`. Without anybody it ends. `outpostmanager` is also put on the person, so that events of the base game
  find the manager.

Farm animals: `09-animals.md`; nests: `08-devices.md`; the player's own store: `08-devices.md` §8.

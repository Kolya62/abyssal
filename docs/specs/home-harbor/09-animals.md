<!-- Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md) -->
<!-- SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception -->

# Home & Harbor: animals

Short notes. **Sources**: `DLC/Home & Harbor/SharedSource/Items/CreatureResourceGeneratorComponent.cs`,
`SharedSource/Outposts/{OutpostCreatureManager,OutpostCreatureInfo}.cs`; base game `SelectiveColliderComponent.cs`
(`misc-item-components.md` §16).

## 1. What a pen makes

The trough (`foodtrough`) names kinds of beasts (`CreatureGenerator`, by species or group, the first that fits). For all living beasts in
its room: products of the same resource are one, amounts and weights of items added up; for each resource they eat the sum is taken away
and the pen makes nothing unless there is more of it than that. A room without beasts makes nothing.

## 2. In the round

- The pen works in an outpost, fixed in its place, in a room. Idle bots keep out of the room (5 s after the last tick).
- Every 2 s it looks who is in the room and which fences (`ranchingfence`) are there or behind the room's open gaps.
- Every `FeedDelay` s, if there are beasts and either a hungry pet or a beast that is no pet: food that lies there already, else the first
  thing from the trough, falls to the floor (tag `ignorebyai`: bots leave it) and a random hungry pet, else any beast, goes to eat it.

## 3. Quiet and angry

Pets are left alone. The others are quiet (look for no targets) until they get angry; a stun longer than 1 s calms them.
- Angry: the trough is under water and they do not live in water, or the other way round; no fence stands; somebody outside the room hurt
  them within the last 5 s.
- Quiet ones attack whoever hurt them if that one is in the room, a fence with `ChanceToRandomlyAttackFencePerSecond`, and beasts of
  other kinds in the room that are no friends; else they idle.
- Bots and defence bots take a quiet beast for a friend unless it attacks them.

## 4. Creatures of an outpost

Every outpost with resources keeps its living creatures that are not human (not those that are never saved) when the player leaves:
the record of a creature, its module and where in it, world steps since it came, the steps it had at its last young. They are put there
again at the next visit; outside any room: at an entry point. Saved in `OutpostCreatureManager`.
Ours: `lastWorldStepCount` is the step they were counted in. The original writes the step of the save, so its animals do not grow in the
steps between a visit and the save once the game is loaded.

## 5. After world steps

For each pen, in the visit after n > 0 steps since it was last looked after:
1. What has been there for `GrowsAfterWorldSteps` becomes `GrowsIntoSpeciesName`.
2. For each kind, groups of `MinCreaturesToReproduce`: if the one that waited least has waited `MinWorldStepsToReproduce` or more, a young
   one comes with 1 − (1 − `ReproductionChance`)^(steps beyond that); the group starts waiting anew.
3. Starving: those whose food is less than what all eat in a step. Of them n steps' share of `KillPercentage…` ± 1 dies, then a share of
   `AngerPercentage…` ± 1 gets angry. The others are calmed; pets that do not starve are full and happy.

Ours: the beasts are quiet at the start of every round. In the original they pick a target in the first tick when no world step has
passed since the last visit.

## 6. Ranchers

Sources: `SharedSource/AIObjectives/AIObjectiveRanchingSpecificPen.cs`, `CreatureResourceGeneratorComponent.RequiresRanching`,
`DoesRanchingFoodConsumptionExceedProduction`.

- The order `ranching` (their workstation gives it): one of the nearest pens that need somebody, where "as near" means at most 10000 px²
  more. A pen needs somebody when there are animals and the trough is empty or a pet is unhappy. No such pen: no work.
- They walk. Every 5 s they look: an unhappy pet (a random one) is visited (100 px, as for anybody without a distance of its own) and
  played with; else something with the tag `ranchingfood` is brought into an empty trough, or they give up; else they are done.
- Said at most once a minute: `dialogranching.unhappy`, `.food`, `.failfindfood`, `.overcapacity`.
- Too many animals: the working pens take more of a resource than the workstations `ranchersworkstation` make of it (with the skill of
  who works there). Then the last line is said, and the overview has the alert `ranchingfoodconsumptionexceedsproduction`.

**Tests**: `ranchers_feed_the_beasts` (`abyssal-world`, install).

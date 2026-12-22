# Pets (behaviour spec)

Creatures that belong to somebody: hunger and happiness, feeding, playing, what they produce,
eggs that hatch, following and defending their owner, and how they are saved. A pet is a
species whose `<ai>` element has a `<petbehavior>` child; everything else about it is an
ordinary creature of the enemy AI (`ai-enemy.md`).

Vanilla 1.15.40.0: Peanut, Psilotoad, Orangeboy, Balloon, Mudraptor_pet, Huskcontainer,
Defensebot; the Home & Harbor DLC adds Mudraptor_cyborg_pet.

## Sources

- `S/Characters/AI/PetBehavior.cs`
- `S/Characters/AI/EnemyAIController.cs` (creation, targeting tags, provocation, defending the
  owner, eating items, being attacked)
- `S/Characters/AICharacter.cs` (order of the update)
- `S/Characters/Character.cs` (dragging, inventory access, playing, display name, saving and
  loading, teams, friendliness), `C/Characters/Character.cs` (sounds, icon)
- `C/Characters/CharacterHUD.cs` (hint), `C/Items/Components/StatusHUD.cs` (hint)
- `S/Characters/Animation/FishAnimController.cs` (eating characters)
- `S/Characters/AI/HumanAIController.cs` (friendliness, pets of an attacked owner)
- `S/GameSession/GameModes/CampaignMode.cs` (`creatures`)
- `S/StatusEffects/StatusEffect.cs` (owner of a hatched pet)
- Install data (read, not copied): `Content/Characters/{Peanut,Psilotoad,Orangeboy,Balloon,
  Huskcontainer,Defensebot}`, `Content/Characters/Variants/Mudraptor_pet`,
  `Content/Items/Pets`, `Content/UI/style.xml` (`PetIcon.*`)

## 1. Data

`<petbehavior>` attributes:

| Attribute | Default | Meaning |
|---|---|---|
| `maxhappiness`, `maxhunger` | 100 | upper bounds; the lower bound is 0 |
| `unhappythreshold` | 25 % of max | below it: sad |
| `happythreshold` | 80 % of max | above it: happy |
| `hungrythreshold` | 50 % of max | above it: hungry |
| `hidestatusindicators` | false | no icon |
| `happinessdecreaserate` | 0.1 /s | |
| `hungerincreaserate` | 0.25 /s | hunger 0 = full |
| `playforce` | 15 m/s | hop when played with |
| `playcooldown` | 5 s | |
| `toggleowner` | false | the owner playing again gives the pet up |

A new pet starts with half of each maximum.

Children `eat`: `tag`, `hunger` (−1, added when eaten), `happiness` (1), `priority` (100),
`ignorecontained` (true), `requiredhunger` (`0-100`). Children `itemproduction`:
`requiredhappiness`, `requiredhunger` (`0-100`), `rate` (0.016), `hungerrate`,
`invhungerrate`, `happinessrate`, `invhappinessrate` (0), and `item` children (`identifier`,
`commonness` 0). Ranges are `min-max`; a part that is no number keeps 0 or 100, and a text
without `-` is ignored. An item without a known identifier stands for "nothing".

The pet block of the AI element that was chosen for the character counts (`ai-enemy.md`
§1.2).

## 2. Team and friends

- A pet, and any creature of the group `human`, gets the team **FriendlyNPC** when its AI is
  created. A team that comes with it (`inheritteam` of the effect that spawned it, `team` of a
  save) replaces it.
- A human judges a pet by its team only (`ai-human.md` §6.1 step 6): a friend when both are on
  the same team, or the teams are friendly and the human's team is not None. Bandits (None) are
  hostile to pets of other teams.
- The pet judges others by team **and** species or group; vanilla pets are in the group
  `human`, so the crew are their friends.
- Bots do not rescue pets (`ai-objectives.md`), and pets do not count as crew or as monsters
  on board.

## 3. The owner

No owner at first. The owner is set by playing (§5), by hatching from an item somebody has
carried last (`status-effects.md` §10.2: the last inventory the item was in is that
character's), or by loading. A dead or removed owner is forgotten.

What the pet makes of others (`ai-enemy.md` §6.1 rules 2–4): the owner has the tag `owner`;
somebody who has provoked it, is on an unfriendly team, or fights with the owner is
`hostile`. What it does about it is data: only Defensebot has entries for `hostile`;
Huskcontainer protects its owner; the small pets have no entry for `owner` and mostly sit
still near people (`human` → Freeze) or follow somebody.

- **Provoked by X** (only with `attackwhenprovoked`): X has harmed the pet (attackers list,
  which fades). An unfriendly team always provokes. Of friends, a bot provokes while its AI is
  attacking the pet, a player from 10 points of damage on.
- **Fights with the owner**: X is conscious and not handcuffed, and X's AI attacks the owner or
  the owner's AI attacks X. An enemy AI attacks its selected target in Attack, Aggressive and
  PassiveAggressive; a human AI attacks the enemy of its current combat objective. A player has
  no AI, so what a player attacks does not count.
- When a pet with a bot owner is hit, the owner reacts as if it had been hit itself.
- When a bot begins to see a team as hostile, its pets with `attackwhenprovoked` count 100
  damage from everybody of that team (`ai-human.md`; crew behaviour).

## 4. The update

Every tick after the character's own update and **before** the AI decides, for a pet that is
enabled, also while it is stunned or unconscious:

1. Dead or removed → nothing.
2. In an aggressive state (Attack, Aggressive, PassiveAggressive) and able to act, it breaks
   free of whoever drags it, except its owner.
3. The hop (§5): while it lasts the pet stays ragdolled, until its main limb falls and is less
   than 3 × that limb's extent above the height it started from, or a second has passed.
4. The play timer runs down (also below 0).
5. A dead or removed owner is forgotten.
6. Hunger += rate × dt, happiness −= rate × dt, each kept within 0 and its maximum.
7. Foods: with the hunger inside the range of a food (both ends included) the pet has a target
   entry for that food's tag: the **last** existing entry with the tag, else a new one; its
   state becomes Eat, and it takes the food's priority and `ignorecontained`. Outside the range
   that entry is removed, also one that came from the species' file.
8. Hunger ≥ 99 % of its maximum: internal damage of 8 × dt on the main limb: it starves.
9. While somebody drags it, it is ragdolled and the hop starts anew from where it is, so it
   lands softly when let go.
10. Production (§6).

The balance of the vanilla pets: hunger 0.03/s goes from half to hungry at once and to
starving after 1650 s; happiness 0.035/s.

## 5. Playing

Focused, able to act, and Use pressed: Play (the hint `playhint` with the Use key stands first
under the name; only for a pet on a friendly team that can act). Rule 3 of the interaction
chain (`interaction.md` §5 step 5.3): after grabbing, before treating. When the cursor is
closer to a highlighted item than to the pet, the pet loses the focus to it.

Playing does nothing while the play timer is above 0 or the player is not on a friendly team.
Otherwise: with `toggleowner` the owner gives the pet up; anybody else becomes the owner if it
has none. Play timer = cooldown; ragdolled; happiness +10; the main limb gets `playforce` of
upward speed; the starting height is remembered. **[client]** The `Happy` sound, `Unhappy` when
it has no owner afterwards.

Quirk (derived from the order of the updates): when the pet stands or walks, its collider still
steers it. The ragdoll takes over in the same tick and the main limb then gets the collider's
velocity (`ragdoll.md` §9.2), so the upward speed is lost and the pet only slumps for a moment.
The hop is seen only when it was limp already, for example just let go.

A friendly pet can be dragged by anybody on a friendly team, unless it is in an aggressive
state, and its inventory is open to them (vanilla pets carry a name tag or, Defensebot, its
ammunition). It can be put into a machine that takes characters (stun 4 s instead of 1 s).

Name: the written name of the first name tag in its inventory that has one, else its species'
name.

## 6. Production

Each producer has a timer that starts at 1. While happiness and hunger are inside its ranges
(both ends included) it falls by

`rate + happinessrate × h + invhappinessrate × (1 − h) + hungerrate × g + invhungerrate × (1 − g)`

per second, with h and g the places inside the two ranges, 0 to 1. At 0 or below it is set
back to 1 (what was below 0 is lost) and one item is drawn: r = U(0, Σ commonness) on the unsynced stream; the items are walked with a
running sum, and the first one **with a prefab** whose sum reaches r appears at the pet's
position. An entry that stands for nothing is therefore only "nothing" when no real item
follows it: vanilla writes the egg first (30) and nothing second (70).

An empty range (min = max) divides by 0 in the original; Abyssal takes 0 for h or g there
(no content does this).

Example (Peanut, hunger 0–30): poop at 0.002 × (1 − hunger/30) per second, 500 s at best;
mucus every 667 s while happiness is at least 50; an egg in 30 % of the draws every 667 s
while it is at least 80.

## 7. Eating

- **Items** (`ai-enemy.md` §14): the pet goes to the food and gnaws at it. When its condition
  reaches 0 (and it was above it) and it has no repairable component, the pet is fed and the item is removed.
- **Corpses** (`animation.md` §16.8): when only one limb is left, the corpse goes and the pet
  is fed with the tag `dead`.
- **Being fed**: the first food of the list whose tag is one of the item's tags adds its hunger
  and happiness (clamped). **[client]** `Happy` sound, allowed as soon as half of the sound
  interval has passed (`world-audio.md` §8.3).

A pet that is not hungry has no entry for food, so it leaves it alone.

## 8. Eggs

A pet egg holds one item; a drug the data names (`antibloodloss1`, blood packs) empties and the
egg is replaced by the pet, all in the data's status effects. The carrier of the egg is the
owner (§3). Eggs of monsters (`creatureloot.xml`) grow by `Scale` instead and hatch at a given
size. The pet of an egg is new: half hungry, half happy. Defensebot, Huskcontainer and the
mudraptor pet come from items that remove themselves and inherit the team of whoever held
them; `totalmaxcount` 2 limits Defensebots and mudraptor pets.

## 9. Looks and sounds **[client]**

- Icon next to the head, as long as the name would be drawn: `PetIcon.Hungry` above the hungry
  threshold, else `PetIcon.Happy` above the happy threshold, else `PetIcon.Sad` below the
  unhappy threshold, else none; none with `hidestatusindicators`, dead or unconscious. 30 px
  wide on the screen whatever the zoom, its centre 35 to the left and 25 above the head (world units), with the
  name's fading by cursor distance.
- Sounds (`world-audio.md` §8): the ordinary interval sound is `Unhappy` instead of `Idle`
  while the pet is unhappy (happiness below its threshold) or hungry.

## 10. Saving

In the campaign's `creatures` (`save-format.md` §5.8) at the end of a round, pets like every
other living non-human in a player submarine, unless its species, its event or its mission
says it is not saved. A pet whose owner is a living friendly NPC stays with the outpost and is
not written. A pet adds `ownerhash` (the identifier of its owner's info, 0 for none) and
`<petbehavior hunger happiness>`.

At the start of the next round, after the crew exists: the creature is made from its species
and seed **without** the items of its species, gets its team (unless None), owner (the
character whose info has that identifier), hunger and happiness (50 when missing), then its
health, then its items. Its place: the saved position relative to the submarine when the
submarine has the same name; else at its owner, if the owner is in a player submarine; else a
random human spawn point of the main submarine, else of any player submarine, else the
submarine's centre. The `controllerid` puts it back into the machine it was in.

## 11. Random draws

Unsynced only: production (one draw per item made), and what the enemy AI draws.

## 12. Test plan

Unit: ranges with broken parts; production rate and the walk past an entry without a prefab;
status icon order; feeding by tag. World (fixtures): hunger and happiness per second, clamps;
the food entry comes and goes and keeps the last one of the file; starving; playing (owner,
toggle, cooldown, unfriendly team, hop); dragging rules; targeting tags (owner, hostile,
provoked). Install: a peanut eats its food, produces, survives saving and loading; every pet
egg hatches in a hand and belongs to that hand; a Defensebot shoots at a crawler near its
owner; tags and thresholds of all pet species.

**UNVERIFIED** (needs the running game): the look of the hop, and whether the icon sits as
described when the head is upside down.

## Implementation status

Done: §3–§10 (`abyssal-sim`: `sim/pets.rs`, `sim/ai/enemy/{eating,perception,reactions}.rs`;
`abyssal-content`: `characters/pet.rs`; `abyssal-world`: `campaign/creatures.rs`; the icon,
hint, name and sounds in `abyssal`: `view/hud.rs`, `view/audio/mod.rs`).

A pet that attacks when provoked defends its owner: when the owner turns on a team, everybody of that team
counts as an attacker of the pet with damage 100 (`owner_turns_hostile`, 2026-12-22).

Not yet: network messages.

Tests: `characters::pet` (parsing), `sim::pets::tests`, and with the install
`abyssal-sim/tests/creatures_install.rs` (eggs, food, playing, products) and
`abyssal-world/tests/creatures_install.rs` (saving and loading).

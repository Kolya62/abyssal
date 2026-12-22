# Campaign reputation: values, changes and their sources (behaviour spec)

Target: game version 1.15.40.0, reference commit 0ff1b79. Describes where a faction's
reputation is stored, how it changes (the change rule with its multipliers and per-round
limits), every source of change in a single-player campaign (missions, damaging outpost
NPCs, damaging outpost walls, stealing, uprooting plants, events, talents, recovery per world
step, campaign end), the round-start snapshot and the client notification. Written in our own
words; no code copied. Constants are reproduced because behaviour depends on them.

"Derived" = follows from reading the reference source, not yet seen in the running game.

**Owned elsewhere (linked, not repeated):** the change rule's wording for missions and the
reward amounts: `missions.md` Appendix B and §6.6; faction prefabs (min, max, initial,
recovery fields): `campaign-map.md` §2.4, §9.1; the reputation tab and summary panel:
`tab-menu.md` §7, `campaign-ui/05-round-summary.md` §4.1; prices from reputation:
`store.md`; NPC hostility from reputation: `npc-interactions.md`, `ai-human.md` §6.8; the AI
side of thefts, wall damage and attacks (who notices, security reactions): `ai-human.md` §6.4–
§6.7; where reputation is saved: `save-format.md` §5.10; floating character messages:
`character-hud.md` §10.7.

Path abbreviations: `S/` = `Barotrauma/BarotraumaShared/SharedSource/`.

## Sources

- `S/GameSession/Data/Reputation.cs` (constants, value, change rule, notification)
- `S/GameSession/Data/Factions.cs` (faction record, hostility, recovery per world step)
- `S/GameSession/GameModes/CampaignMode.cs` (`OutpostNPCAttacked`, round-start snapshot,
  round end taken items)
- `S/Characters/AI/HumanAIController.cs` (attack reaction call site, structure damage,
  `ItemTaken`, stealing loss, uprooted plants)
- `S/Map/Map/Location.cs` (`Reputation` of a location, `RegisterTakenItems`)
- `S/Items/Item.cs` (`Illegitimate`, `AllowStealing`, `StolenDuringRound`)
- `S/Map/Submarine.cs`, `S/Map/Outposts/OutpostGenerator.cs` (origin flags of outpost items)
- `S/Items/Inventory.cs` (where `ItemTaken` is called)
- `S/Map/Map/Map.cs` (faction world step inside the world step)

## 1. Records

- Every faction of the campaign has one **reputation**: identifier `faction.<faction id>`,
  min, max and initial value from the faction prefab (integers in the record), and a
  **round-start value** (initially the initial value).
- A **location's reputation** is its faction's reputation (none without a faction). There is
  no separate per-location value in this version.
- **Value** = min(max, stored metadata value `reputation.faction.<id>` as a float, default
  the initial value). Not clamped below on read (the store clamps it on write, §2).
- **Normalised value** = inverse lerp of the value between min and max.
- **Hostile**: a faction is hostile when its normalised value < **0.2**. Name bands for the
  UI: < 0.2 very low, < 0.4 low, < 0.6 neutral, < 0.8 high, else very high (`tab-menu.md`).

## 2. Setting a value

Setting v (from any path): if v is nearly equal to the current value (below), nothing
happens. Otherwise the metadata stores clamp(v, min, max), the
change listeners run, and the client notification (§5) is raised. "Nearly equal" is the
engine's float test with ε = 0.0001: equal, or |a − b| < ε when either is 0, or both
|a| + |b| < ε, or |a − b| ÷ (|a| + |b|) < ε (relative). "Set directly" (used by
recovery, campaign end, console and events that set values) goes through this step without
multipliers or limits.

## 3. The change rule (adding c with a per-round limit L)

As `missions.md` Appendix B, restated with the limit (L = unlimited when the caller passes
none):

1. Let p = current value, s = round-start value. If |p − s| > L and sign(p − s) = sign(c):
   nothing.
2. n = p + c × M(c), where M(c) is the multiplier of Appendix B: for c > 0 the product of
   (1 + max over the session crew of the `ReputationGainMultiplier` stat) and (1 + max over
   the crew of their saved stat `ReputationGainMultiplier` for this reputation's identifier);
   for c < 0 the same with `ReputationLossMultiplier`; M = 1 for c = 0 or without crew.
3. If |n − s| > L and sign(n − s) = sign(n − p): n = s + L × sign(c).
4. Set n (§2).

Consequence (derived): the limit is measured from the round-start value, so losses earlier
in the round use up the budget for the whole round; once over the limit in one direction,
further changes in that direction are ignored, changes in the other direction still apply.

## 4. Sources of change (single player)

| Source | Reputation | c | Limit L | Spec of the trigger |
|---|---|---|---|---|
| mission completed or failed | mission reward targets | reward amounts | none | `missions.md` §6.6 |
| a player damages an outpost NPC | §4.1 | −damage × **0.025** | **20** | §4.1 |
| a player damages outpost walls or items | §4.2 | −damage × **0.025** | **10** | §4.2 |
| a theft is noticed | current location's | −§4.3 loss | none | §4.3 |
| stolen items carried away at round end | current location's | −§4.3 loss per item | none | §4.4 |
| a player uproots another team's plant | §4.5 | −**2** | none | §4.5 |
| event action `ReputationAction`, talent ability `GiveReputation`, disembark perks | as the action says | amount | none | `event-actions.md`, `talents/` |
| recovery per world step | every faction | set directly | — | §4.6 |
| campaign end | every faction | set to its initial value | — | `campaign-map.md` §10.6 |

Other constants of the original that single player never reaches through these paths:
reputation gain per damage to a monster attacking another sub 0.025, at most 2 per round
(submarine encounter missions, `missions.md` §7.9).

### 4.1 Damaging outpost NPCs

Called from the attack reaction of a human bot (`ai-human.md` §6.5) in the branch where the
attacker is friendly to the victim and the hit is not accidental (the attacker is not a bot,
or is mentally unstable, or has a combat action), only when the victim is a bot, after the
combat response is chosen. The damage used is the **latest** attack result's damage (not the
accumulated amount the reaction uses). The change is applied only if:

- the victim exists, is not dead and is not an instigator;
- the victim's team is `FriendlyNPC`;
- the attacker is the controlled character (single player) or a remote player.

Reputation: the faction whose identifier equals the victim's faction, if any; else the
current location's reputation (none → nothing). c = −damage × 0.025, L = 20.

Killing an NPC has no separate reputation change: it is the damage of the killing blows
(capped by the same round limit). The killed NPC is registered at the location at round end
(`campaign-map.md` §9.3), which lowers the location's population.

### 4.2 Damaging outpost walls and items

`ai-human.md` §6.7 "structure damage" evaluates each reacting character; on the **first**
reacting character only, when the game is a campaign and the attacker is a player: the
reputation is the faction of the damaged submarine (if its faction is set), else — only in an
outpost level and when the damaged submarine is an outpost — the current location's. c =
−damage × 0.025, L = 10. No reacting character → no change (derived: the loss needs a
witness or the "damage from outside" reaction set).

### 4.3 Thefts

**Item flags** (per item instance; a save keeps *allow stealing* and the seed of the level whose
outpost the item came from, and an item that is not to be taken is illegitimate again when that
level is loaded, `submarine-format.md` §4.9 step 3e; the rest is runtime only):

- *spawned in a non-player outpost or submarine*: set for every item of a submarine that has
  outpost generation parameters (and of subs docked to it) when it is loaded, for items given
  to outpost NPCs by the outpost generator, and for items spawned by some missions and event
  actions;
- *allow stealing*: for outpost items: true if a round mission forces it, or the outpost
  parameter set allows stealing (`AllowStealing`), or the item's root container prefab has
  `AllowStealingContainedItems`; for NPC items: the outpost parameter set's flag; true for
  ordinary items; always true when the item prefab has `AllowStealingAlways`;
- **illegitimate** = not allow stealing, spawned in a non-player outpost or submarine, and the
  loaded level is not an outpost level whose outpost belongs to team 1;
- *stolen during round*: set by "item taken" below, and copied to fabricator and
  deconstructor outputs.

**Item taken** (thief = the character that **put** the item there, the user of the move; a
move without a user is never a theft): called whenever an item is put into a character
inventory that is neither its previous direct inventory nor the character inventory it was
already inside (from another inventory or from the floor), and when an item put into a
container ends up inside a character inventory that differs from the item's previous
**direct** parent inventory (quirk: compared with the direct parent, so moving an item from one bag to another inside
the same character's inventory counts again). Level resources are ignored; a bot taking
an item with the tags allowed for emergencies (oxygen sources, extinguishers, diving gear) is
not a thief. If the item is illegitimate, the witnesses of `ai-human.md` §6.7 may notice it
(*noticed*). If the item itself is legitimate but contains an illegitimate item, the rule
runs for that contained item instead. Then, if the item is not yet stolen during this round:
it and all its contents become *stolen during round*; if noticed, the **stealing loss** is
applied once.

**Stealing loss** of an item: only in an outpost level with a current location: loss =
clamp(minimum store price of the item prefab (0 when it has none) × **0.0025**, **0.025**,
**1.0**); the current location's reputation gets c = −loss (no limit). Returns the loss.

### 4.4 Round end: items carried away

At round end the campaign registers the taken items at the current location
(`round-flow.md` §9.1 steps 1–2, `campaign-map.md` §9.3). For each such item (once per
original id; salvage mission items skipped): in an outpost level, if the item is stolen during
the round and illegitimate, the stealing loss (§4.3) is applied again and the item's "allow
stealing" becomes true (the theft is paid for). So a noticed theft costs twice, an unnoticed
one once.

### 4.5 Uprooted plants

A player taking a plant from a planter of another team's submarine: the reputation of the
planter submarine's faction if set, else the current location's; c = −2, no limit. The AI
reaction is `ai-human.md` §6.7.

### 4.6 Recovery per world step

In each world step (`campaign-map.md` §10.4 step 4), for every faction in campaign order: if
its prefab's `ReputationRecoveryPerWorldStep` ≤ 0 or its value ≥
`ReputationRecoveryThreshold`, nothing; else set directly (§2) min(value + recovery,
threshold). Defaults of both attributes are 0 (no recovery). Vanilla 1.15.40.0
(`Content/Map/factions.xml`): every faction (coalition, separatists, huskcult, clowns, the
Home & Harbor ones likewise) has threshold −50 and recovery 1 per step, so a faction at −80
climbs back to −50 over 30 world steps and never higher by this rule.

## 5. Notification (client)

After a value is set (§2): increase = trunc(new) − trunc(old) (integer parts, truncation
toward zero); if ≠ 0 and a character is controlled, that character gets a floating message
`reputationgainnotification` with `[reputationname]` = the faction's name (location
reputations would use the location's name; none exist in this version), green for an
increase, red for a decrease, merge identifier = the reputation's identifier, value = the
increase, which replaces `[value]` in the text without a plus sign (merged messages add up), lifetime 5 s, with the message sound (`UIMessage`).

## 6. Round-start snapshot

When the campaign game mode starts a round (`round-flow.md` §5.4, before missions start), the
round-start value of every faction := its current value. The round summary keeps its own copy
for the change display.

## 7. Saving

Only the metadata value is saved (`save-format.md` §5.10); the round-start value, the item
flags and the notification state are runtime only. A save made mid-campaign therefore
restarts the per-round limits from the loaded values.

## 8. Edge cases

- A change that would cross min or max is clamped by the store; the round limit compares the
  unclamped new value (step 3) with the round start.
- c × M with M = 0 (a −100 % stat) gives no change (nearly equal).
- A faction missing from the content but present in the metadata: the value stays in the
  metadata untouched (no record to change it).
- Multiplayer clients never apply changes themselves (server authority); single player is the
  only mode here.

## 9. Test plan

- Change rule: gain/loss with M = 1; per-round limit from the round start (20 for NPC damage:
  start 50, hits of −8, −8, −8 → 42, 34, 30 (capped at 50 − 20), then ignored); a later gain
  still applies; clamping to min/max; nearly-equal no-op.
- Stealing loss: price 0 → 0.025; price 100 → 0.25; price 1000 → 1.0 (cap).
- Recovery: value 10, threshold 30, step 5 → 15; value 28 → 30; value 40 → unchanged.
- Notification sign and integer-part rule: 50.9 → 49.95 notifies −1; 50.2 → 50.9 none.
- Round end: an illegitimate stolen item in the crew's sub costs once more; legitimate items
  cost nothing.

## 10. UNVERIFIED (needs the running game)

- **R1** Damage passed to §4.1 for a burst of hits within one reaction second: only the
  latest hit's damage counts. Check: hit an outpost NPC three times quickly with a wrench and
  compare the reputation drop with one hit × 0.025.
- **R2** Noticed thefts cost twice (§4.4). Check: take a priced item from an outpost shelf in
  view of an NPC, note the loss, then end the round and compare.

## 11. Implementation status (Abyssal, 2026-12-21)

`crates/abyssal-world/src/campaign/reputation.rs` (records, set, change rule with multipliers
from the crew records' saved stats, round-start snapshot, recovery, stealing loss, campaign
reset) and `campaign/round_state.rs` (per-round state: NPC damage from the simulation's
`CampaignEvent`s, item origin flags, the "item taken" scan, the round-end stolen-items loss;
2026-12-22: the illegitimate items and the player-outpost flag are handed to the simulation at
round start, the simulation's `ItemStolen` events mark items stolen and apply the loss of a
noticed theft once — witnesses and cameras in `abyssal-sim` `sim/ai/theft.rs`).
§4.5 (2026-12-22): `PlantUprooted` from the simulation; always the location's faction, not one
of the submarine's own.
Both parts of the multiplier are read from the live crew (`CrewStats`). Gaps: §4.2 wall damage (needs the
structure-damage reactions of `ai-human.md` §6.7), event actions and talents (later steps of the campaign chain), mid-round
changes reaching the NPC hostility rules (the simulation gets the values at round start). The
§5 notification is shown as a top-centre HUD message with the message sound
(`crates/abyssal/src/view/campaign.rs`), not as a merged floating message on the character.

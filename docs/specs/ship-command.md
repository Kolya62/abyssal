# The commander of an AI crew (behaviour spec)

Target game version: 1.15.40.0 (reference commit 0ff1b79).

Scope: how one character of an AI-controlled submarine's crew gives the others work and
steers the submarine: patrols, firing positions, ramming, boarding. Who gets a commander
and what its patrol is: `missions.md` §7.9. What the crew does with an order:
`ai-human.md` §12, `ai-objectives.md`. The helm itself: `engine-steering.md` §8, §9.

**Sources** (relative to the reference repo root; `A` =
`Barotrauma/BarotraumaShared/SharedSource/Characters/AI/ShipCommand`):
`A/ShipCommandManager.cs`, `A/ShipIssueWorker.cs`, `A/ShipIssueWorker{FixLeaks, Global,
Item, OperateWeapons, PowerUpReactor, RepairSystems, Steer}.cs`; `S/GameSession/
CrewManager.cs` (`GetCharactersSortedForOrder`); `S/Items/Components/Turret.cs`
(`IsWithinAimingRadius`); `S/Items/Components/Machines/Steering.cs` (`CanSeePosition`,
tactical destination). `S` = `Barotrauma/BarotraumaShared/SharedSource`.

All random draws are on the unsynced stream. The authority (single player or server) runs
it; clients do not.

## 1. State

A commander, its submarine, the crew it commands (fixed at the start), the hostile
submarines it may attack, patrol positions in order, "close enough" to a patrol position
(7000 px by default), may patrol (true), may ram (true), enabled, stop work while hostiles
are aboard (true), only appropriate jobs (false).

Start: ram countdown = 17.5 s × U(0.9, 1.1); the duties are created in this order:

| Duty | Order (option) | Target |
|---|---|---|
| power up the reactor | `operatereactor` (`powerup`) | the first interactable item tagged `reactor` |
| steer | `steer` (`navigatetactical`) | the first interactable item tagged `navterminal` with a helm |
| one per turret | `operateweapons` (none) | every interactable item tagged `turret`, not tagged `hardpoint`, of the submarine and what is connected to it |
| max(crew ÷ 2, 2) × fix leaks | `fixleaks` (none) | none |
| max(crew ÷ 3, 2) × repair | `repairsystems` (none) | none |

Launchers for boarding pods = items tagged `boardinglauncher`, same conditions.

## 2. Tick

1. Disabled → nothing. If the commander is incapacitated or removed: the first able crew
   member that is a captain, else the able one with the highest `helm` skill, takes over;
   nobody → nothing happens this tick.
2. Decision timer (starts at 6 s) −= dt; at ≤ 0: the first time also §6; then §3; timer :=
   6 × U(0.8, 1.2).
3. Ram and boarding cooldowns −= dt. Navigation timer (starts at 0) −= dt; at ≤ 0: §4 with
   the length of the interval before (0 the first time); timer := 4 × U(0.8, 1.2).

## 3. Work

1. Shared importance of leaks: over every valid leak (`ai-objectives.md` §2) the severity;
   the mean of the three worst; at least 50 if any is above 50. None → 0.
2. Shared importance of repairs: over the items of the submarine (connected ones too) that
   the commander could repair and that are below their repair threshold, sorted by
   condition: Σ over the first 10 of lerp(p, 0, condition share), p = 50 for junction boxes
   (power transfer) and reactors, 30 for items tagged `turretammosource`, 25 for batteries,
   2 for doors between two rooms, else 10. **Quirk**: every item is put into the list
   twice (at its end and at its place), so the ten entries are about five items, each
   counted twice.
3. Active characters = enabled and not incapacitated. Allies = the crew's active ones that are friendly to the
   commander, free (hands not locked) and in the submarine. Enemies = active characters
   of any species that are not friendly to the commander; hostiles are aboard when one of
   them is in the submarine or in one docked to it.
4. For each duty in order: importance (below, 0…100, × redundancy); then "attended": it
   has a character that is active, has the duty's order as its **first** order, is not
   incapacitated or handcuffed, and is outside or in the submarine or a connected one. A
   duty that is not attended gives up its character (the order's objective is abandoned).
   Both kinds are kept in lists sorted by importance, highest first, stable.
   - Hostiles aboard (and the setting) → 0, except for fixing leaks.
   - Reactor: broken → 0; giving no power → 40.
   - Steer: 0 while stationary (§4), without power or broken; else 70.
   - Turret: per enemy: farther than 10 000 px, or in a submarine connected to the
     turret's → 0; else clamp(100 − distance ÷ 100, 10, 50), × 0.1 outside of the turret's arc. Any
     above 0 → max(sum of the three largest, 10). A turret without power for a shot: at
     least 12.5.
   - Redundancy: product over the **other** attended duties of the same kind of 0.5 (0.8
     for turrets).
5. While there are duties without a character, take the most important one:
   - importance < 10 → nobody.
   - Else rate the allies that have not been given anything in this pass and are not
     waiting to board, sorted as in quick assignment (`ai-human.md` §12.6, the commander included; "same submarine" compares with
     the player's character and is true for all without one). Skipped: jobs without the
     order among their appropriate ones, if that is required; characters with an order that
     must not be replaced. Value = importance, × 0.75 if the job is not appropriate for the
     order. If the character already has a duty: the same shared kind → skipped; both
     turrets and at most one rated character is idle → ÷ redundancy; + 7.5 if its job does
     not suit the present duty; − 5; below the present duty's importance → skipped. The
     highest value wins, the earlier one on ties (0 never wins).
   - Somebody won: the order is given (§3.1); it takes nobody else in this pass; the duty
     joins the attended list; the open duties of the same kind lose importance and
     redundancy by the kind's factor and are sorted in again.
   - Nobody won: the first duty (creation order) whose importance is 0 and that is attended
     is dismissed (forced) and given up. One per open duty.

### 3.1 Giving an order

If the character's first order is the same (prefab, option, target) it is only taken note
of. Otherwise the commander says the order's line (the same line to the same character at
most every 60 s) unless it orders itself; the order has the commander as its giver and
manual priority 3 and is **forced** (no hearing check); the character answers
`DialogAffirmative` after 1 s (at most every 5 s per order).

## 4. Navigation

Nothing without a helm or without hostile submarines in the list. First §4.1, then by state:

- **Stationary**: ramming stops; may patrol → Patrol.
- **Patrol**: not allowed or no positions → Stationary. More than one position and the
  first within "close enough" → it goes to the end of the list. Tactical destination := the
  first.
- **Ram**: target = the closest hostile submarine; none or not allowed → stop, Stationary.
  Tactical destination := its position. Between 1500 and 8500 px away: while the helm's ram
  timer runs → nothing; cooldown above 0 → stop, Stationary; else countdown −= dt; at ≤ 0:
  ram timer := 50 s, countdown := 17.5 × U(0.9, 1.1), cooldown := 120 s. Other distances →
  stop, Stationary.
- **To a firing position**: §5.
- **To a boarding position**, **ready to board**: §7.

### 4.1 How to attack

Nothing while ramming, or without a hostile submarine. Hostile = its team is marked as
hostile by the commander, or is not friendly to the commander's team; the closest counts.
1. Launchers exist: start boarding (§7) unless it is under way or boarders are waiting.
   **Quirk**: the boarding cooldown is set to 0 just before it is asked, so it never
   delays anything, and a submarine with a launcher never gets to 2 or 3.
2. Else any turret has power for a shot → to a firing position.
3. Else, if the target is not fixed in place, ramming is allowed and its cooldown is over: within 7000 px → Ram; within 40 000 px →
   Patrol (Stationary if not allowed).

## 5. Firing positions

1. Every 60 × U(1, 1.2) s (damage d to the submarine's walls takes d × 0.05 s off): find
   the positions. For each hostile submarine, 20 points i: angle 2π i ÷ 20; distance = the
   submarine's half size in that direction (x and y apart) + the mean of 0.8 × `AIRange`
   of the turrets (1000 without any). Skipped: outside of the level, inside of a wall,
   inside of another submarine.
   - Own cover: over own turrets and the target's rooms: the room as seen from the point
     (the target moved by the difference between the point and the submarine) lies in the turret's arc (below) and no level
     wall or other submarine stands between the turret at the point and the room → += w ×
     room volume ÷ 100 000 (× 10 of the sum so far when boarding and the target's weight is
     above 0.1). The sum is × the target's weight.
   - Danger: over the hostile turrets whose arc has the point: += w × (1 − clamp(distance ÷
     range, 0, 0.9)).
   - w = 10, × 0.5 each without power, ammunition or operator.
   - Target weight = lerp(0.1, 1, able enemies inside ÷ all enemies); 0.1 without enemies. **Quirk**: whole-number division,
     so it is 0.1 unless every enemy is in there.
   - After each submarine: if any position found so far has cover, those without are dropped.
   - Priority = cover ÷ danger (no danger: infinite; neither: not a number, which loses every comparison).
2. No position → nothing.
3. Force timer (60 s at first) −= dt. Below 0: the present position counts as tried, timer
   := 60 × U(1, 1.2). Else within 500 px of it: it counts as tried.
4. No position yet, or more tried than half of the positions, or every untried one is
   below the mean priority, or none is untried → the best of all, and nothing is tried.
   Else the best untried one. A position is the same if it has the same submarine and i.
5. Tactical destination := the position. If it is inside of the submarine's own bounds, or
   within 500 px, or all four corners of the submarine (its size × 1.1) see free water
   along the way → hold that position instead of following a path.

**Arc of a turret for an area**: a turret with equal limits or a fixed firing position: a
10 000 px line from the barrel in its firing direction crosses the area (**quirk**: the
area is taken as reaching from centre − size to centre). Else the angles to the four
corners span a range that meets the limits.

## 6. First ammunition

Once, at the first decision: for each turret and each linked container that holds
something: the first item of the submarine with a higher `botpriority` than the first item
in it, and that fits, replaces it (the old one drops; an item is used once).

## 7. Boarding

1. Start: tried positions and boarders are cleared. Boarders are able, not the commander
   and in the submarine; pods are interactable items tagged `boardingammo`. No boarders,
   no pods or fewer than two boarders → the attempt ends. Else the best min(boarders ÷ 3,
   pods, 3) by `weapons` get `prepareforboarding` (priority 3); state: to a boarding
   position.
2. Within 500 px of the firing position (§5 with the launchers' turrets, own cover
   preferred) → ready. The first launcher that has a hostile room in its arc is used; the first
   boarder loads a pod into its loader or goes there, gets in, and is launched after 1 s.
   It then drops its order and gets `operatereactor` (`blowup`) for the reactor of an
   outpost connected to the target if nobody has that yet, else `assaultenemy`. The next
   boarder follows.
   **Quirk**: once within 500 px the place is not looked for again, even when the next attempt starts. If the
   target has moved out of the launchers' arcs meanwhile, every attempt ends at once until it is more
   than 500 px from the place.
3. Ready for 60 s without a launch, nothing in the arc, or the preparation given up → the
   attempt ends: the remaining boarders are released, cooldown 120 s.

## 8. Stop fighting

Patrol positions and hostile submarines are cleared; Stationary; ramming stops; the helm
holds the present position.

## 9. Test plan

- Fixture: duties are created in order; the captain takes the helm, the engineer the
  reactor; a second decision changes nothing; a dead steersman is replaced; a dead commander
  is replaced; patrol positions rotate; a hostile submarine within reach is rammed when no
  turret has power; stop fighting.
- Install (`missions_pirates_install.rs`): a pirate submarine is chosen, crewed and leaves
  its place; killing the crew wins the mission; within reach of its enemy it mans the
  turrets and fires.

## 10. Implementation status

`crates/abyssal-sim/src/sim/ship_command/` implements §1–§5, §7 and §8.

- An order whose objective the crew's AI does not know is taken back at once, reported once per
  kind (`CommandView::missing`), and its duty stays without a character. All orders of §1 are
  known since 2026-12-22 (turrets: `ai-objectives.md` §5.5).
- Boarding (§7): `boarding.rs`; the passenger of a pod is `interaction.md` §9.4 step 6. A boarder
  walks to the closest pod it can take. An attempt that ends drops the boarder's way into the pod (the
  original lets it finish and would still launch it). Test `an_enemy_boards_in_a_pod`
  (`abyssal-sim/tests/bots.rs`).
- As in the original, a submarine with a launcher never leaves for a gun position and never rams (§4.1); its
  turrets are manned and fire where it is. Without boarders or pods it patrols.
- A pod can miss: the area of a room counts as reaching half its size too far to the left (§5, quirk), so a launcher
  just beside the left end of the target fires past it (seen in the install test: line of fire 100 px beside the
  leftmost room of a Humpback).
- As in the original, a boarder that is under way in open water for more than a few seconds may leave the pod by
  itself (its "find safety" starts to walk). **UNVERIFIED** how often that happens in the game: watch a pirate
  submarine board from its full range (1600 px).
- §6: `duties.rs` `choose_ammunition`; test `a_commander_loads_the_best_ammunition` (`abyssal-sim/tests/bots.rs`).
- The commander's spoken order lines (§3.1) are not said; the answers come from the crew's
  AI.

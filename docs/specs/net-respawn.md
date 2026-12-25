# Networking — coming back during a round

Phase 6 (ADR 0032, ADR 0033). When dead players and late ones get a character in a running round,
and the shuttle that brings them.

## Sources

- `BarotraumaShared/SharedSource/Networking/RespawnManager.cs`
- `BarotraumaServer/ServerSource/Networking/RespawnManager.cs`
- `BarotraumaClient/ClientSource/Networking/RespawnManager.cs`
- `BarotraumaServer/ServerSource/Networking/GameServer.cs` — the end of a round (`Update`)
- `BarotraumaClient/ClientSource/Networking/GameClient.cs` — `Draw` (the texts)
- `BarotraumaClient/ClientSource/GameSession/GameSession.cs` — `SetRespawnInfo` (their place)

## 1. Settings

| Setting | Meaning |
|---|---|
| `RespawnMode` | only `MidRound` brings anybody back during a round; in a campaign see §2.1 |
| `UseRespawnShuttle`, `SelectedShuttle` | with a shuttle, or aboard the main submarine |
| `RespawnInterval` | seconds from the moment enough wait until they come |
| `MinRespawnRatio` | the share of the players in the round that has to wait |
| `MaxTransportTime` | seconds the shuttle stays; 0 or less: for good |

The number needed is `max(1, floor(players × ratio))`.

## 2. Who waits

A client in the round that does not only watch, without a living character; it must have caught up
with the round. A late joiner is one of them: it has no character yet. Dead bots of the crew wait
too (they count as waiting, not as needed). In a campaign bots do not come back.

### 2.1 In a campaign

Who of the players waits, what it costs and where they appear: `net-campaign.md` §14.3. In short: somebody who has not played in this round yet comes
without a penalty and aboard the main submarine; whoever has died only if they have said so; whoever is dead for good only as a bot
from the bench. The respawns run with permanent death too (everything but *between rounds*), but only the two others come of it then. In an outpost there is no
shuttle, whatever the setting says.

## 3. The states of the server

**Waiting.** Nothing happens in the first 60 s of the round. After that:

- the numbers of waiting and needed players are told to everyone whenever one of them changes;
- the countdown starts when enough wait, and stops only when *nobody* waits any more;
- when it is over, everybody who waits then comes back (§4). With a shuttle the state becomes
  *transporting*, without one it stays *waiting*.

**Transporting.** Left at once when `MaxTransportTime` ≤ 0. Otherwise:

- a shuttle without anybody alive in it for more than 1 s leaves now;
- as long as fewer players wait than are needed the shuttle has time, no countdown runs;
- from the moment enough wait it stays `MaxTransportTime` longer, then the state is *returning*.

**Returning.** Looked at once a second: autopilot to the start of the level, doors shut, docking
ports undocked. The shuttle is taken away when it is above the level's upper edge, or 30 s after its
time was up (an empty one: at most 30 s from then).

**Taking away** puts it back to where it waits: x of the level's start, y = level height + height of
the shuttle. Its body is static there. Before that:

- what is left in it of the things brought for the trip, and everything in the cabinets tagged
  `respawncontainer`, is removed; what somebody carries stays theirs;
- everything else is made new: condition, wear timers, batteries full, doors not welded, walls whole,
  rooms dry and full of air, steering holding its position;
- characters who came with this trip and are still inside are gone with their belongings; anybody
  else stays at their place in the world.

## 4. Bringing them back

1. The old bodies are removed. What they carried stays there in a bag, as when a body has lain long enough (`events.md` §10.8);
   not in PvP, and not if the player had only left: then it goes too.
2. Jobs are given out as at the start of a round (`net-round-start.md` §8) among those who return.
3. The shuttle is taken away once more and then placed (§5), its body dynamic, ballast neutral,
   holding its position.
4. Everybody appears at a spawn point of the shuttle chosen by the rules for a crew. Their
   belongings and their card are those of the spawn point they would have had in the main submarine;
   the card gets the tags of the shuttle's spawn point as well.
5. For each of them the shuttle gets a diving suit with an oxygen tank and, outside a campaign, an
   underwater scooter with a battery cell. The suit is the first item tagged `respawnsuitdeep` if
   the shuttle or the main submarine is deeper than the usual crush depth, else the first one tagged
   `respawnsuit`, else `divingsuit`. They go into the first container of the shuttle that takes them.
6. The cabinets tagged `respawncontainer` are filled like the supplies of a new submarine.

Without a shuttle steps 3, 5 and 6 are left out and the main submarine takes its place.

In a campaign those who have not played in the round yet appear in the main submarine even if a shuttle comes for others (it does not come for
them alone), and if the crew begins in the outpost (`round-flow.md` §5.3), or a mission wants everybody to come back there
(`forcerespawninsideoutpost`), the others appear at its points.

## 5. Where the shuttle appears

Candidates are the interesting positions on the main path where a square of the shuttle's larger side
(at least 1000 px) overlaps no ruin and is not too close to a wall. Of these the ones count that are
at least 10 000 px away from every other submarine (and at least as far as both sizes together) and
5000 px from every living character; if there are none, 1000 px and 500 px. The one nearest to the
main submarine wins, a place to the right of it counting only a tenth. Without any candidate: the
start of the level.

## 6. The event

Entity 65534, server → client; the layout is in `net-entity-events.md` §10.4. It is sent when the
state, a countdown or one of the numbers changes, and to a client that has just caught up.

While the state is *waiting* it says two things to each client alone, both false outside a campaign:

- *a decision is pending*: they are in the round, do not only watch, had a character in it which is dead (not by disconnecting), and have not
  answered yet (`net-campaign.md` §7.5);
- *a bot was chosen* that comes with the next shuttle.

A client that is told *waiting* makes the shuttle new and puts it back to its waiting place; it is
static then. *Transporting* makes it dynamic. Where it flies comes with the positions.

## 7. What the player sees

One line beside the buttons at the top left, half of `min(1/2, 1/3)` of the button area wide, wrapped:

| State | Text (game's own) |
|---|---|
| waiting, countdown | `RespawningIn` with `[time]` |
| waiting, somebody waits | `RespawnWaitingForMoreDeadPlayers` with both numbers |
| transporting, countdown | `RespawnShuttleLeavingIn`; in the last 20 s it pulses red; nothing at 0 |
| otherwise, the round is about to end | `endinground` |

In the last 20 s a player aboard also gets the chat message `ServerMessage.ShuttleLeaving`, at most
every 30 s.

## 8. The shuttle in the round

Both sides load it after the level (`net-round-start.md` §7), so its entities have the same ids. When
it is loaded its radios get the team `FriendlyNPC` (they do not reach other submarines), its wires
are locked, and it is taken away (§3).

## 9. The end of a round

With the whole crew dead or unconscious the round ends after 120 s unless somebody comes back before
that. Matches original behaviour: only while a shuttle is there for good (`MaxTransportTime` ≤ 0) the
round goes on without an end.

## Sounds

None of its own; the shuttle sounds like any submarine.

## Left out

The shuttle's crush depth of 1.2 times the main
submarine's, passing the level's upper barrier on the way home, a suit for somebody who appears in water. Two teams, each
with its own shuttle: `net-pvp.md` §4.

## Test plan

- `abyssal-net/src/respawn.rs`: the schedule and the texts, without a simulation.
- `abyssal-net/tests/campaign_death_install.rs`: the same in a campaign (`net-campaign.md`, test plan).
- `abyssal-net/tests/session_round_install.rs`: a player dies, comes back by shuttle on every
  machine, goes over, and the empty shuttle is taken away with what is left in it.

# Networking — missions and scripted events of a lobby round

Phase 6 (ADR 0033). How a lobby round gets its mission, what the server tells of missions and events,
and how it ends. What the missions themselves do is in `missions.md`, what the events do in
`events.md` and `event-actions.md`; combat missions between two teams in `net-pvp.md`.

## 1. Sources

- `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameModes/{MissionMode,CoOpMode}.cs`,
  `Barotrauma/BarotraumaShared/SharedSource/GameSession/GameSession.cs` (dummy locations, round start).
- `Barotrauma/BarotraumaShared/SharedSource/Events/Missions/*.cs`,
  `Barotrauma/BarotraumaServer/ServerSource/Events/Missions/*.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Events/Missions/*.cs`.
- `Barotrauma/BarotraumaServer/ServerSource/Events/EventManager.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Events/EventManager.cs`,
  `Barotrauma/Barotrauma{Server,Client}/*/Events/EventActions/*.cs`.
- `Barotrauma/BarotraumaServer/ServerSource/Networking/{GameServer,ServerSettings}.cs`,
  `Barotrauma/BarotraumaClient/ClientSource/Networking/GameClient.cs`.

## 2. The draw

Mission mode plays one mission. The server draws it before it sends `Startgame`:

1. The allowed types are a setting (comma list; `All` = every type except `GoTo` and `End`). A type
   without a mission that is not campaign-only and has a cooperative class does not count.
2. Candidates: the missions of these types that are neither campaign-only nor single-player-only and
   allow the selected level difficulty, sorted by uint identifier.
3. One is drawn, weighted by commonness, with a generator seeded with the hash of the level seed.
4. No candidate: the same again without the difficulty. Still none: the original starts a round
   without a mission. Abyssal does not start and says so in the chat.

`Startgame` carries the uint identifiers. The finalize message carries the identifiers again, and its
order is the one that counts for everything below.

`respawnAllowed` of the round settings is false if a mission does not allow respawning (abandoned
outposts).

## 3. The round

### 3.1 Places

The mission is made before the level's seed is known to the session, so the two places it is between
(named in its texts, and the seed of salvage targets) are the dummy locations of the **empty** seed,
without factions (`random.md` §6.2). They are also the ends of the level, unless a mission takes place
at an outpost (it allows location types and no connection types). Then the round is an outpost level:

- the location type: one of those that are allowed in random levels and that the mission allows
  (`anyoutpost` = any with an outpost), sorted by uint identifier, drawn with the hash of the level
  seed;
- both ends: dummy locations of the level seed with this type and without drawn factions. Their
  faction is the one the mission requires, else the primary and secondary faction of the type;
- the submarine docks at the start outpost unless the type refuses docking.

What missions change of the level (beacon station, wrecks, ruins, caves, forced outpost parameters,
where the variant for mission mode goes before the general one) is as in `missions.md` §6.1.

Salvage targets are chosen with the hash of the first place's name (the name tag, not the
translated name): neither place has a level of its own whose seed could be appended.

### 3.2 Order and entity ids

After `net-round-start.md` §7 steps 1 and 2 (submarines of encounter missions are loaded between
the two):

1. the server starts the missions: their entities take ids now;
2. the server's event manager chooses the events of the round (§6);
3. both load the **respawn shuttle**; its ids start after the largest id in use;
4. only the server: outpost people (outpost levels), corpses, beacon station, item placer, crew.

What creatures carry by their species (`<Inventory>` items of the character file) is only queued when
they appear: it is made with the first update, after everything above, and the clients hear of it
through the spawner. The mission data do not contain it. (What mission data give a person is made at
once and is in the data.)

So the ids of the shuttle depend on what the missions brought, and a client can build it only when it
has the finalize message. The original client loads the shuttle after reading it. Abyssal's client
waits for the finalize message before it builds a round with missions, and leaves room for the
missions' ids. Abyssal's server builds a round again with this room if the first try shows that the
missions brought something: the private seed is the same, so they bring the same again.

Records that say "multiplayer only" (monsters, characters) count. The people of an outpost level
come only if every mission allows them; the mission can force their faction and the outpost's team.
If the outpost's parameters say that the crew begins there, it does, unless the mission forces it
into the submarine. ID cards of the crew get the mission's extra tags for mission mode.

## 4. Initial data

Per mission in the finalize message: `u16 state` (−1 is 0xFFFF), then by class. "Item" is the item
spawn record and "character" the character spawn record of `net-entity-events.md` §3; "carried" is
`u16 n`, n × item.

| Class | Data |
|---|---|
| Beacon, GoTo, custom | nothing |
| Cargo | `u16 n`, n × item (a container before its contents) |
| Abandoned outpost | `u16 n`, n × item; `u8 m`, m × (character, bool kill, bool rescue, carried) |
| Eliminate targets | `u16 n`, n × `u16` entity that was there (0 = gone); `u16 m`, m × character |
| End | character (boss); `u8 n`, n × character |
| Escort | `u8 n`, n × (character, bool terrorist, carried) |
| Mineral | `u8 n`, n × `u8` cave (255 = none); per wanted kind: `u8 amount`, `f32 rotation`, amount × item; per wanted kind: `string` identifier, `u8 k`, k × `u16` item |
| Monster | `u8 n`, n × character |
| Nest | `u8` cave (255 = none), `f32 x`, `f32 y`, `u16 n`, n × item |
| Salvage | `u8 n`, n × (character, carried); per target: bool found; if so bool existing, then `u16` id, or item and `u16` target it is in (0 = none); `u8 k`, k × (`u8` list, `u8` effect) |
| Scan | `u16 n`, n × item; scan status |
| Submarine encounter | `u8 n`, n × (character, carried) |

Scan status: `u8 n`, n × (`u16` waypoint, bool scanned).

The number of salvage targets and of wanted mineral kinds is not in the data: a client has to know
them from the content and the seeds.

A client creates the entities with the server's ids and does nothing else of the mission's start by
itself, except what everybody computes alike: the plan of the cargo reward, the walls of a nest, the
place of an encounter's submarine. It then applies the listed status effects of salvage targets, puts
rescuees and passengers into the crew list as in single player, and shows the start messages.
Nest eggs and salvage items outside of submarines hang still until somebody takes them.

If the round already runs, `Startgame` contains the finalize message. The original writes the present
state. Abyssal writes the data as they were at the start with the present state number and scan
status: whoever joins gets every event since then as well.

## 5. While the round runs

### 5.1 Mission message (server → client, reliable)

```text
u8     place in the list   (255 = none)
u16    state
Salvage: u8 n, n x u8 state of the target (0 none, 1 interact, 2 picked up, 3 in the submarine)
Scan:    scan status
```

Sent to every client whenever the state or what follows it changes.

### 5.2 On a client

The state decides which message boxes the mission shows (`missions.md` §6.4). Besides that:

- Salvage: items that count as retrieved now but did not before give the partial or the full
  retrieval message, a picked up one its own message; each message once.
- Abandoned outpost: state 5 gives the "hostages killed" message.
- Monster: the sonar markers drift on each machine by itself.

A client never changes a mission's state. The orders of the active crew at the end of the finalize
message are described in `net-ingame-framing.md`.

### 5.3 On the server

The missions are updated as in single player, except that "the player" is any player: a nest is
approached by the nearest one, an egg counts as taken in the hands of any of them. The crew of an
encounter's submarine is drawn for the difficulty plus `addedmissiondifficultyperplayer` for every client
that plays when the round begins.

## 6. Events of the round

Only the server has an event manager that does something. A lobby round has no campaign: no history of
events, no extra difficulty, no finished or exhausted sets, no way out of the location. The location is
the start of the level; its discovery and visit index are unknown.

Who counts as a player in the conditions of events: every character a client controls, instead of the
one the machine controls. Distances to "the submarine or the player" use the nearest one. Where single
player asks whether the player left the submarine, the server asks whether more than half of the able
players did.

## 7. Scripted events

### 7.1 Eventaction (server → client, reliable)

`u8` kind, then:

| Kind | Body |
|---|---|
| 0 Conversation | `u16` id, `string` sprite, `u8` dialog type, bool continue, `u16` speaker (0 = none), `string` text, bool fade to black, bool no close button, `u8 n`, n × `string` option, `u8 m`, m × `u8` ending option (255 = the close button) |
| 1 Option chosen | `u16` id, `u8` option + 1, bool closes |
| 2 Status effects | `string` event, `u16` number of the action in the event, `u16 n`, n × `u16` entity |
| 3 Mission unlocked | `string` mission, `i32` location, `i32` destination, `i32` place in the location's list, bool notify, `string` name, bool discovered |
| 4 Path unlocked | `u16` connection |
| 5 Log entry | struct: event, entry, text, bool as message, bool persistent |
| 6 Objective | struct: enum 0…7 what happens, identifier, objective tag, text tag, parent, bool can be completed |
| 7 Location changed | `u16` location, `string` type, `string` faction, `string` secondary faction |
| 8 Log state | struct: event, enum 0…2 |
| 9 Message box | struct: enum 0…3 what happens, identifier, tag, header, text, icon style, enum 0…1 style, bool no close button, target tag, close on input, … select tag, … pick up tag, … equip tag, … exit room, … in room, objective tag, bool objective can be completed, parent objective |
| 10 Metadata | struct: enum 0…2 set / multiply / add, value as text, identifier |
| 11 Log entry removed | struct: event |

"struct" is a [NetworkSerialize] struct (`net-serialize.md`). A conversation with an empty text and no
options closes the dialog with that id.

Who gets it: conversations go to the clients whose characters are concerned (`event-actions.md` §5.7),
objectives, boxes and log entries to those of the action's target tag, or to all without a tag;
status effects to all. Clients that are not in the round yet get nothing.

Kinds 3, 4, 7 and 10 need a campaign; a lobby round never sends them and Abyssal's client ignores
them there.

### 7.2 EventmanagerResponse (client → server, reliable)

`u16` id of the conversation, `u8` option; 255 = the player has a menu open and does not look at it.

### 7.3 Talking to somebody

A character or item that offers a conversation or can be examined is told as entity event 6 of the
character (`u8` 1 talk, 2 examine, 0 no more; bool only while it is conscious) or item event of the
same meaning. A player who presses *Use* with this character in focus starts it: the server checks
that they can reach it.

Difference: the original leaves the offer out for a client that was the last to refuse this
conversation. Abyssal tells everybody and lets the server decide when somebody presses *Use*.

### 7.4 Status effects

A client applies the effects of the named action to the named entities with a time step of one second.

## 8. The end

A lobby round also ends 5 s after the submarine has reached the end of the level: it is docked to the outpost
there, more of the crew are in that outpost than elsewhere, or, without one, it is within 8000 px of the
exit. **Not in an outpost level** (a mission that takes place at an outpost): there the only outpost is the
start's, and the end of the level can lie next to it.

Nobody has to get anywhere after a decided mission, so mission mode ends the round by itself:

- Abandoned outpost: 5 s after a hostage died (state 5); with the objectives done (state 1) as soon as
  the submarine is not at the start of the level, or has undocked from the outpost if it was docked.
- Monster: its failure condition (outpost lost) held for 5 s in all; in an outpost level also 5 s after
  the monsters are dead.
- Submarine encounter: 5 s after the result is known.

The other classes end with the usual conditions (`net-round-start.md` §5; the destination, the crew is
down, a vote, a command).

An outpost is lost when its reactor is destroyed (reason 1), too few of its people are left (2) or it is
flooded (3). The mission says how many people and how much water.

`Endgame` tells of every mission whether it is completed or failed and why its outpost was lost. A lobby
round pays nothing: no money, no experience, no reputation.

Difference: the delay before the first wave of monsters starts with the round, in the original with the
first player who is in it.

## Sounds

None of their own. The sounds of message boxes and conversations are those of single player.

## Decisions for the user

None.

## Test plan

- Round trip of the initial data of every class, the `Mission` message, every kind of `Eventaction` and
  the answer; cut messages are errors and never a panic.
- The draw: only allowed types, the difficulty, the same seed gives the same mission.
- Install: rounds of several mission types on an original server: the level's check values are equal, the
  finalize message is read to its end and gives the same bytes again, every entity event is read
  (an id shift would make them unreadable) — `cargo xtask net-round`, `cargo xtask net-play`.
- Install: server and client of Abyssal play a round with a mission; both have the same entities with
  the same ids, the state reaches the client, the result is in `Endgame`.

## UNVERIFIED

- Campaign kinds of `Eventaction` (3, 4, 7, 10): not in a capture. Check: record a campaign round.

# Networking — the lobby

Phase 6 (ADR 0032, ADR 0033 "The flow" step 2). What server and clients tell each other between the
rounds. Update envelope and segments: `net-ingame-framing.md`; the client list:
`net-session-segments.md`; primitives: `net-bitstream.md`; the screen: `net-lobby-screen.md`.

## Sources

- `BarotraumaServer/ServerSource/Networking/GameServer.cs` — `ClientWriteLobby`,
  `ClientWriteInitial`, `ClientReadLobby`, `ClientReadServerCommand`, `UpdatePing`, `SendChatMessage`
- `BarotraumaClient/ClientSource/Networking/GameClient.cs` — `ReadLobbyUpdate`, `ReadInitialUpdate`,
  `SendLobbyUpdate`, the request functions
- `BarotraumaShared/SharedSource/Networking/ServerSettings.cs` and its client and server parts
- `BarotraumaServer/ServerSource/Networking/Voting.cs`, `BarotraumaClient/…/Voting.cs`
- `BarotraumaServer/ServerSource/Networking/Client.cs` — `WritePermissions`
- `BarotraumaShared/SharedSource/Localization/ServerMsgLString.cs`
- `BarotraumaShared/SharedSource/Map/SubmarineInfo.cs` — the submarine hash

## 1. The state and its number

The server's lobby state has a 16-bit number that goes up with every change. Each client says in its
`SyncIds` which number, which client list and which chat message it has; the server sends the state,
the list and the messages until the client has them. The first state a client gets also holds the
initial block: its session number, all submarines, whether a round runs, the spectating, away,
permadeath and ironman flags, and its permissions.

Client → server, in every lobby update: numbers received, the away tick, the number and text of the
name, the preferred job, the preferred team, the campaign block.

Name, job and team are taken when the number of the name is newer than the last one; a client starts with 1 and raises
it whenever one of the three changes (`net-pvp.md` §1). A name has at most 32 characters, no control characters, and is
not somebody else's.

## 2. Submarines

A submarine is named by its name and hash (`content-hash.md` §7). The server lists every submarine it
offers with name, hash, class, whether it is a shuttle and whether the content it needs is installed.
A client finds its own file by hash, a server chooses by the hash a client sends (§5). Players'
submarines and shuttles are chosen separately; without a match for the name in the settings the first
one of the kind is taken.

## 3. Settings

The names, kinds and defaults are those of `serversettings.xml`. Abyssal reads the install's file as
defaults and writes its own under its data folder (ADR 0032); attributes it does not know are kept.
Each setting has a number, the usual identifier hash of its lower-case name. Not every setting is
sent; the karma rules have a file of their own.

## 4. The settings block

Part of the lobby state, with its length in front:

```text
u8 parts: properties 0x4, various 0x8, level seed 0x10, hidden submarines 0x20 (0x8 and 0x10 only
   say what has changed: nothing follows for them, and clients do not look at them)
u8 play style, u8 max players, bool password, bool public, bool file transfers, pad
ranged i32 tick rate (1–60)
[properties]        u32 n × (string item, u8 amount) extra cargo; twice: var n × u32 perk
[hidden submarines] var n × u16 index into the list of §2
bool full, pad
[full] settings: (u32 number, var size, bytes)* then u32 0
       var n × bool monster allowed (species sorted by the numbers of their identifiers), pad
       bool may see the bans; bool is the owner, pad;
       var n × (string name, u32 id, bool ends, pad, [f64 hours left], string reason,
                [owner: bool is an address, pad, string who])
```

A value is written by its kind: a bool as one byte, whole numbers as 4 bytes, floats as 4 bytes,
texts as the length-prefixed string, all inside the size.

## 5. Asking for changes

**Settings** (`ServerSettings` packet, needs *manage settings*): the parts byte, then per part (the
bits of §4), in this order: properties: all extra cargo (none means there is to be none), the changed settings as in §4 with their count
in front, the monsters if changed, the numbers of lifted bans; the hidden submarines; various: a
mission type to add, one to remove, and the step of the traitor danger plus 1; a new level seed. A change without the permission is ignored.

**Commands** (`ServerCommand` packet): the 16-bit permission bit it needs, then

| Bit | Command | Content |
|---|---|---|
| 0x1 | manage round | bool end; end: bool save, bool quit campaign; start: bool continue campaign |
| 0x2 | kick | name, reason |
| 0x4 | ban | name, reason, f64 seconds (0: for good) |
| 0x8, 0x400 | lift a ban, change rights | `net-admin.md` §2 |
| 0x10 | choose a submarine | u8 role (0 shuttle, 1 players', 2 enemy's), hash |
| 0x20 | choose a mode | u16 number |

The owner has all permissions and can be neither kicked nor banned.

**Votes** (`Vote` segment): for a submarine, a mode, the end of the round, a kick, and "ready to
start". The server answers with how they stand. Submarine and mode votes count when the selection
mode in the settings is `Vote`; the round starts when the share of ready players reaches
`StartWhenClientsReadyRatio`; it ends when `EndVoteRequiredRatio` is reached; a kick needs
`KickVoteRequiredRatio` of the others.

## 6. Messages of the server

Messages of the server's own kinds travel as text identifiers and are put into the reader's language
by the client:

- `Key` alone stands for the text of that key; unknown keys are shown as they are;
- `Key~[name]=value~[other]=§Key2` replaces `[name]` by the value and `[other]` by the text of `Key2`;
- parts are joined by `/`; a part that is no key is plain text.

A player's name in such a message is written `‖metadata:<session number>‖<name>‖end‖`.

## 7. Starting, restarting, pings

A round starts when somebody with the permission asks, when enough are ready, or, with `AutoRestart`,
when `AutoRestartInterval` seconds have passed with somebody there. Votes and the lobby's seed are
settled right before it (`net-round-start.md` §1). After a round the seed is drawn anew if
`RandomizeSeed` is on.

The server sends every client a ping once a second and tells everyone the round-trip times.

## 8. Bans

Whom a ban meets, the file and the ways to lift one: `net-admin.md` §3.

## 9. Plugin settings

As soon as a client is in the lobby it asks once for the settings of C# plugins (`PLUGIN_SETTINGS`,
`u8` 1 = request). The server answers per plugin that has settings to share (`u8` 0 = data, `u32` hash of
the plugin, one segment per setting) and says nothing if there are none. Neither the game nor Home &
Harbor registers a setting, so there is nothing to answer until the compat layer offers that service.
Source: `Barotrauma/BarotraumaShared/SharedSource/Plugins/Services/Implementation/SettingsService/SettingsServiceNetworking.cs`.

## Sounds

The lobby screen's own (`net-lobby-screen.md`).

## Left out

Traitor settings beyond the numbers above. Rights, the settings window and the server's log: `net-admin.md`; karma:
`net-karma.md`; teams, their submarines and perks: `net-pvp.md`.

## Test plan

- `abyssal-net`: round trips of every block; `xtask net-decode` reads the settings blocks of real
  recordings to the end and writes the same bytes.
- `abyssal-net/tests/session_round_install.rs`: permissions, chat, starting and ending.

## Verified with the original

2026-12-25, version 1.15.40.0: an original client joined an Abyssal server, showed the lobby (settings,
submarines, shuttle, chat, client list), got into the round that started by itself, walked about, wrote a
chat message that the server received, opened the crew list and stayed until the recording ended, without
an error in its console. Every packet of the recording was read by our parsers.

The same day it ended a round by its vote, saw the summary, came back to the lobby and got into the next
round that started by itself.

Mission mode, the same day: two rounds with cargo and two with monsters, one after the other. The client saw
the mission in the list (place, reward, description), the server's bots in the crew list and at work, and a
summary with the crew's state and the result of the mission.

The navigation terminal opens with its sonar (the mission's mark and both outposts on it), the status monitor,
the autopilot and the readouts of speed and depth; the periscope shows the turret and its ammunition.

With a second player beside it, ours, who walked about and spoke: it had them in the crew list with the sign
of somebody speaking (2,495 voice packets, no error; nobody has listened to the sound), it switched the active
sonar on and gave the autopilot a destination, and read in the chat that the other one had left.

Not tried yet with an original client: asking for changes of the settings, dying and coming back.

# Networking — Steam: relay connections, tickets, listing, lobbies, joining

Phase 6 note (ADR 0019, ADR 0032). What multiplayer needs of Steam: a second transport beside
Lidgren (`net-lidgren.md`), proof of who a player is, and the ways in which players find each other.
The handshake itself, the structs and the disconnect reasons are those of `net-connection.md`; what a
server does with a proven account is in `net-admin.md`, the list on the screen in
`net-lobby-screen.md` §12–§13.

Everything here goes through the Steam library of the player's install. Nothing in it can be checked
against real Steam on the development machine; §12 lists what is unverified and the exact check.

## Sources

Reference source, below `Barotrauma/`:

- `BarotraumaClient/ClientSource/Networking/Primitives/Peers/P2PClientPeer.cs`, `P2POwnerPeer.cs`,
  `BarotraumaClient/ClientSource/Utils/P2POwnerDoSProtection.cs`; `BarotraumaServer/ServerSource/Networking/Primitives/Peers/Server/`
  `P2PServerPeer.cs`, `ServerPeer.cs`, `LidgrenServerPeer.cs`
- `BarotraumaClient/ClientSource/Networking/Primitives/P2PSocket/` `P2PSocket.cs`,
  `SteamConnectSocket.cs`, `SteamListenSocket.cs`
- `BarotraumaShared/SharedSource/Networking/Primitives/` `NetworkPeerStructs.cs`,
  `MessageFragment.cs`, `MessageFragmenter.cs`, `MessageDefragmenter.cs`, `AccountInfo.cs`,
  `Auth/*.cs`, `Endpoint/SteamP2PEndpoint.cs`, `NetworkConnection/*.cs`, `Message/Message.cs`
- `BarotraumaShared/SharedSource/Networking/ServerSettings.cs`, `ServerListContentPackageInfo.cs`
- `BarotraumaClient/ClientSource/Steam/` `Lobby.cs`, `SteamManager.cs`, `AuthTicket.cs`;
  `BarotraumaServer/ServerSource/Steam/SteamManager.cs`
- `BarotraumaClient/ClientSource/Networking/ServerList/**`, `ConnectCommand.cs`,
  `ClientSource/Social/*.cs`, `ClientSource/Screens/ServerListScreen/ServerListScreen.cs`
- `Libraries/BarotraumaLibs/BarotraumaCore/Networking/Primitives/AccountId/SteamId.cs`,
  `Extensions/StringExtensions.cs`
- `Libraries/Facepunch.Steamworks/`: only for facts about Steam's interface (names of exported
  functions, their parameters, numbers and layouts of callbacks). See §11.

## 1. Constants

| What | Value |
|---|---|
| App id | 602960 |
| Virtual port of relay connections | 0 |
| Largest piece of a message (§3.3) | 1100 bytes |
| Largest unreliable message | shorter than 1170 − 4 bytes; anything longer is sent reliably |
| Heartbeat of a client | first after 1 s, then 5 s after the last message it sent |
| Time-out of a client waiting for the server | 60 s, during a round 10 s (`TimeoutThresholdNotInGame`, `TimeoutThresholdInGame`) |
| Time-out of the server waiting for a client | 60 s (`TimeoutThresholdNotInGame`), round or not |
| Time a client has to go after it was told to | 3 s, then the connection is closed |

Steam counts as running when the library has been initialized **and** the player is logged on;
the callbacks 101 and 103 (connected, disconnected) switch it on and off, and callbacks are read on
while it is off.

## 2. Who uses which transport

| Role | Original | Abyssal |
|---|---|---|
| Client, address typed or listed | Lidgren | the same |
| Client, server of a player | relay connection to that player's Steam id | the same |
| Player who hosts | relay connections only; the server is a child process, reached through pipes | relay connections **and** the UDP port at once; the server is a thread, reached through the loopback address with the owner key |
| Dedicated server | Lidgren only | the same |

The hosting player's program of the original passes messages between the clients and its child
process and changes their framing on the way. A client sees only the result; that is what §3
describes, and what Abyssal's server writes itself. The headers of the pipe never leave the machine
and are not reproduced.

## 3. Messages over a relay connection

A message is, as with Lidgren, `PeerPacketHeaders` followed by a body. What differs:

### 3.1 Flags and bodies

| Direction | Flags | Step | Body |
|---|---|---|---|
| client → | `IsConnectionInitializationStep` | `ConnectionStarted` | none; the first message |
| client → | `IsConnectionInitializationStep` | the step answered | as in `net-connection.md`, not wrapped |
| client → | none or `IsCompressed` | – | `PeerPacketMessage` |
| client → | `IsDataFragment` | – | a piece (§3.3), always reliable |
| client → | `IsHeartbeatMessage` | – | none, unreliable |
| client → | `IsDisconnectMessage` | – | `PeerDisconnectPacket`, reliable |
| server → | `IsServerMessage`, `IsConnectionInitializationStep` | the step asked for | **wrapped** (§3.2) |
| server → | `IsServerMessage`, maybe `IsCompressed` | – | `PeerPacketMessage` |
| server → | `IsServerMessage`, `IsDataFragment` | – | a piece (§3.3), always reliable |
| server → | `IsServerMessage`, `IsDisconnectMessage` | – | `PeerDisconnectPacket`, reliable |

- Every message of the server carries `IsServerMessage`; a client ignores one without it. A server
  ignores one with it.
- A client reads the flags in this order: step, piece, heartbeat or flood message (ignored),
  disconnect, else a message. The server: disconnect, heartbeat or flood message (ignored), step,
  piece, message.
- Unlike with Lidgren the client sends unreliably what is meant to be unreliable.

### 3.2 The wrapped steps

The server's body of a step, also an empty one, is `P2PInitializationRelayPacket`: a `u64` (the
lobby, always 0) and a `PeerPacketMessage` whose bytes are the body itself.

### 3.3 Pieces

A message that is longer than 1100 bytes **after** compression is cut up **before** compression: the
pieces hold the plain bytes, none is compressed, and neither is the joined message.

A piece is a struct of three `u16` (its number from 0, the count of pieces, the number of the message)
and up to 1100 bytes (their count is a ranged integer from 0 to 1100 in the bit field). Every sender
counts its messages in pieces from 0, per connection, and wraps around. The receiver:

- keeps the pieces of a message until all are there, in whatever order they come;
- drops a piece whose count differs from that of the first piece of the same message, and one whose
  number is not below the count;
- hands over the bytes when the last piece is there and forgets the message.

Abyssal also refuses a message of no pieces, keeps at most 64 unfinished messages per connection and
at most 10 MiB in one: the original reserves whatever the sender says.

## 4. The client

1. Opens a relay connection to the server's Steam id, asks for a ticket (§6.1) and sends
   `ConnectionStarted` at once; Steam keeps it until the connection stands.
2. From then on it is in the step `AuthInfoAndVersion` and follows `net-connection.md`. Its packet
   names its own Steam id as account id, has no owner key and carries the ticket if there is one.
3. The first message that is no step ends the handshake. If the list of packages has not come by
   then or is empty, the client gives up (`Disconnected`).
4. Every message of the server sets the time-out anew: 10 s while a round is on the screen, 60 s
   otherwise. While a round is being loaded the clock stands still. When it runs out: `SteamP2PTimeOut`.
5. To leave, it sends a disconnect message, gives it 100 ms and closes the connection. A disconnect
   message of the server is answered with the same.
6. When Steam closes the connection, the reason comes from Steam's number (§5).

## 5. Steam's reasons

| Steam's number | Reason |
|---|---|
| 1000 (application, ordinary) | `Disconnected` |
| 2000 (application, exception), 5001 (generic) | `Unknown` |
| 4001 (remote time-out), 5003 (time-out) | `SteamP2PTimeOut` |
| 3001–3006, 4002, 4003, 4006, 4007, 5002, 5005, 5006, 5008, 5009, 5010 | `SteamP2PError` |
| anything else | `Unknown` |

The original closes a connection with the number 0, which arrives as 1000 at the other end.

## 6. Tickets

### 6.1 Creating one

A ticket is what the library's `GetAuthSessionTicket` returns for the network identity of the server
it is meant for: its address and port over UDP, its Steam id over the relay. The ticket made before
is cancelled first. Without Steam there is none, and the client joins without.

On the wire it is an `AuthenticationTicket` of kind 0 whose bytes are the player's Steam id
(8 bytes, little-endian) followed by the ticket unchanged. It is cancelled when the player leaves
the server.

### 6.2 Checking one

1. Fewer than 8 bytes: not valid.
2. `BeginAuthSession` with the bytes after the Steam id, for that Steam id: through the player's
   interface when a player hosts, through the game server's on a dedicated server. Any answer but
   "OK" (also "already begun for this player"): not valid.
3. The callback 143 for that Steam id: "OK" is valid, anything else is not. It also names the owner
   of the copy the player uses (another account with family sharing).
4. Proven are then the Steam id and, if it is another one, the owner's.
5. DLC: for every enabled package with an app id that asks for ownership (`checksteamappownership`),
   `UserHasLicenseForApp`. "Has not": `DLCAuthenticationFailed`, and the session ends. "Has" and "not
   asked for this player" let them in.

The session with Steam (`EndAuthSession`) ends when the player is gone, for whatever reason.

### 6.3 When one is needed

| | no ticket, unknown kind, no Steam | not valid | valid |
|---|---|---|---|
| relay | `AuthenticationFailed` | `AuthenticationFailed` | proven; DLC checked |
| UDP, `RequireAuthentication` on | `AuthenticationFailed` | `AuthenticationFailed` | proven; DLC checked |
| UDP, `RequireAuthentication` off | the name, unproven | the name, unproven | proven; DLC not checked |

Over the relay the ticket is checked before anything else in the packet, over UDP after the name and
the version. While Steam thinks, the server goes on asking for the step and the client goes on
answering; the answers are ignored.

Abyssal adds two rules:

- over the relay the ticket has to be one for the account at the other end of the connection;
- an answer that has not come after 60 s counts as "not valid" (the original waits for ever).

**A server without Steam.** The original refuses everybody when `RequireAuthentication` is on and
Steam is not running, and says so in its console. Abyssal has let everybody in since ADR 0032, as
players without proof, and goes on doing so; it says so in its log. With Steam running the setting
counts, as in the original. See "Decisions for the user".

## 7. The server's side of the relay

- It listens on virtual port 0 and accepts every connection. A second connection of the same account
  replaces the first.
- `ConnectionStarted` makes somebody known. From somebody unknown everything else is ignored.
- An unreadable header or body, or a step without a step: `MalformedData`.
- Bans are looked up for the Steam id of the connection when somebody arrives, and for all proven
  accounts when Steam has answered. (The original looks with every message, so that whoever is banned
  meanwhile goes; Abyssal throws them out at the ban.)
- A disconnect message is confirmed with `Disconnected`.
- Somebody who is thrown out is told so, and nothing they send is read any more. They have 3 s to
  close the connection; then the server does.
- Closing the server tells everybody `ServerShutdown`, waits 100 ms and closes.
- Whoever has been silent for 60 s: `Timeout`.

**Floods.** With `EnableDoSProtection` on and `MaxPacketAmount` above 1200, the messages of every
player are counted. Every 10 s (with the first message after that) whoever has sent more than
`ceil(MaxPacketAmount × max(TickRate / 20, 1) × 0.2)` (in single precision, so 801 by default) is thrown out with the text
`DoSProtectionKicked`; the fourth time and later they are banned with `DoSProtectionBanned`.
`MaxPacketAmount` is a number per minute, 4000 by default.

## 8. The account

A Steam id is written `STEAM_<universe>:<lowest bit>:<the other 31 bits>` if type and instance are 1,
else `STEAM64_<number>` (`net-admin.md` §1.2). It is the endpoint of a player over the relay and the
name of a proven account.

- **Bans**: a ban of somebody present or gone covers every proven account; without one, the
  endpoint. Looked up: endpoint and all accounts.
- **Rights**: kept by the first proven account, else by the address. A kept entry with an account
  only fits that account, one with an address only that address.
- **Campaign characters**: `net-lobby.md`; the proven account decides if both sides have one.
- **Client list**: account and further accounts go to every client. Without proof Abyssal leaves the
  account out, as before.
- **Earlier players** (votes against them, karma, their former name): the same account; without one
  on both sides, the same address.

## 9. Being found

### 9.1 What a server tells

The same values for a dedicated server and a lobby; truth values are `True` and `False`, keys are
lower case.

| Key | Value |
|---|---|
| `servername`, `maxplayers`, `haspassword` | the settings (on a dedicated server Steam's own fields) |
| `message` | the welcome text (dedicated: `message0`, `message1`, …, see below) |
| `version` | the game version, four numbers |
| `playercount` | the clients |
| packages | see below; only packages that matter for multiplayer |
| `dlcpackages` | the names of those that are DLC, joined |
| `modeselectionmode`, `subselectionmode` | `Manual`, `Random`, `Vote` |
| `voicechatenabled`, `allowspectating`, `friendlyfireenabled`, `karmaenabled`, `gamestarted` | |
| `allowrespawn` | `True` with the respawn modes `MidRound` and `BetweenRounds` |
| `traitors` | the probability |
| `gamemode`, `playstyle`, `language` | identifier, name, language |
| `submarine` | the selected submarine's name, if one is selected |
| `steampinglocation` | the text of Steam's own ping location, if a player hosts and it is known |

Lists are joined with commas; a backslash or comma within an entry gets a backslash before it. A
text that could not have come about this way is no list.

**Dedicated server.** The library starts as a game server for the server's port, with the query port
of the settings and authentication if the server is public, else with query port 0 and without;
the product is the app id, folder and description are "Barotrauma"; it logs on anonymously. The map
name is the submarine's shown name (Abyssal: the name of its file, which is mostly the same) and the
server is marked as dedicated. The message has at most 2000 characters and is cut
into `message<i>` of at most 127 bytes, never within a character; the key after the last is emptied.
Packages are `contentpackage<i>`, each `name,hash,id` joined, at most ten, with the full number in
`packagecount`. Everything is told anew every 60 s and when something changes (Abyssal: once a second
whatever has changed).

**Lobby.** A hosting player makes a lobby for the greatest number of players + 10, public or only for
friends (`IsPublic`), joinable. Packages are three joined lists: `contentpackage`,
`contentpackagehash`, `contentpackageid`. `lobbyowner` is the player's Steam id as text. It is told
anew whenever the settings or the clients change, and left when the server closes.

### 9.2 Reading it

Servers with an address come from Steam's list of internet servers (30 s at most): name, password,
players, places, both ports; for each that answered, its keys are asked for. Without keys it is not
shown. Servers of players come from the list of lobbies: anywhere in the world, the fullest first
(near `playercount` 1000), `lobbyowner` not empty, 50 at a time and up to 25 times, each time without
the owners already seen, until nothing comes. An entry needs a name (`servername`, else `name`) and
a readable `lobbyowner`.

- `message`, or the `message<i>` joined up to the first empty one.
- `maxplayers`, else `maxplayernum`.
- `contentpackage<i>` up to the first empty one; one that is no list of three makes the whole list
  empty. Without those the three joined lists, whose counts must match; an empty list of ids counts
  as one empty id. Names are cut at 129 characters.
- `packagecount` says how many there are if the list was cut.
- What cannot be read keeps its default. A password is asked for if the key or Steam's field says so.

**Ping.** Of a lobby: estimated from `steampinglocation` (older: `pinglocation`) once Steam has
measured its own. Of an address: an ICMP echo.

**Not shown**: a blank name, one with line breaks, numbers of players that cannot be, newer versions
of the game (the revision does not count), and the eleventh and later of servers whose name, message
and places are at least 80 % alike.

### 9.3 Filters

Search text, same version, no password, not full, not empty, offensive names; karma, traitors, voice
chat, friendly fire, mods, DLC, each "any", "yes" or "no"; play styles and game modes; languages.

## 10. Joining through friends

- **Presence.** On a server that is not this machine's, a player's rich presence is cleared and then
  says `servername`, `status` (`FriendPlayingOnServer`) and `connect`. It is cleared on leaving.
- **The connect line**: `-connect "<name>" <address or Steam id>` (a quotation mark in the name gets a
  backslash; several Steam ids are a joined list) or `+connect_lobby <number>`.
- It arrives on the command line, with callback 337 (a friend's presence) or as a number with 333
  (a lobby). The player leaves the present server first.
- **A lobby** is joined, then the player at its head is connected to over the relay, under the
  lobby's `servername` or "Server".
- **Friends**: offline, not playing, playing something else, or playing Barotrauma, then with the
  server's name and the connect line from their presence.
- **Invitations** go out through `InviteUserToGame` with the connect line, and come in as a chat
  message of a friend of the kind "game invitation" (3); they are offered for 5 minutes.
- Joining a Steam id without Steam: `CannotJoinSteamServer.SteamNotInitialized`.

## 11. Abyssal's design

**When Steam starts.** With the game, as in the original, if the player wants achievements
(`achievements.md`; `online.achievements`, on). Otherwise when the player first goes online: with the
list of servers, joining, or hosting. From that moment Steam tells friends that the player plays
Barotrauma and counts the time, and it does so until the program ends, whatever is shut down before.
Without achievements somebody who plays alone, or only looks at the editor, is not surprised by that;
the price is that an invitation or "join game" of a friend only arrives once the player has been
online in this run. The launcher never starts Steam.

**The switches.** The setting "Use Steam" (`online.use_steam`, on; game settings, tab Gameplay) decides
whether the library is touched at all. While it is off the library is neither looked for nor loaded;
addresses work as ever, and the list of servers says why there are no public servers. Switched off in
a running game, Steam is told nothing any more and is shut down when the player next goes online; Steam
itself shows the player as playing until the program ends. "Steam achievements" below it decides
whether Steam hears of achievements, and with that when it starts.

**A dedicated server** (`abyssal server`) uses Steam only with `--steam`: a public entry in Steam's
list is something others see.

**The first line of `main`** names the game to the library through the environment (`SteamAppId`,
`SteamGameId`), as the original does, for the case that Steam has not started the program. It has to
happen before there is a second thread; by itself it starts nothing.

**Finding and starting.** `abyssal-steam` looks for the library by its names in the install:
`steam_api64.dll`, `libsteam_api.so`, `libsteam_api64.so`, `libsteam_api.dylib`,
`libsteam_api64.dylib` (ADR 0019). A Windows install on Linux has none that Linux can load; so the
folder `steam` in Abyssal's own data (`~/.local/share/abyssal/steam` on Linux) is looked into next, where
the player can put the library of their system. Without one there is one line in the log, a notice in
the list of servers, and everything else goes on over addresses.

**One thread.** Only the thread `steam` touches the library. It starts it, reads its callbacks (every
10 ms, relay messages every millisecond while there are connections), and shuts it down. Everybody
else holds a handle, `Steam`, that sends requests to the thread and gets answers through channels.

**The trait.** `Backend` is what the thread needs of a library: plain calls and a list of events.
`flat::Library` implements it with the flat C interface, `fake::FakeSteam` (feature `fake`, only for
tests) with a small network in memory. Everything above is the same code for both.

**Parts.** The flat interface is asked for by name and version, one part after the other: user,
friends, matchmaking, server list, sockets, network utilities, game server. A part with a missing
function or version is off, its calls answer "not supported", the others work.

| Part | Interface |
|---|---|
| user | `SteamAPI_SteamUser_v023` |
| friends | `SteamAPI_SteamFriends_v017` |
| matchmaking | `SteamAPI_SteamMatchmaking_v009` |
| server list | `SteamAPI_SteamMatchmakingServers_v002` |
| sockets | `SteamAPI_SteamNetworkingSockets_SteamAPI_v012` |
| network utilities | `SteamAPI_SteamNetworkingUtils_SteamAPI_v004` |
| game server | `SteamAPI_SteamGameServer_v015` |
| achievements and numbers | `SteamAPI_SteamUserStats_v013` |

These are the versions the game was built with; the library in its folder exports exactly them.

**Layouts.** Callbacks are copied as bytes and read by hand, with the packing of Steam's headers (at
most 8 on Windows, 4 elsewhere; an id is never aligned), so that no layout depends on the compiler
and both can be tested anywhere.

**Licence.** `Libraries/Facepunch.Steamworks` has no licence file, only the word MIT in a project
file. It was read for facts about the interface; nothing is ported from it.

**What is not done.** No ticket is ever made up or changed, no account claimed that the library does
not name, no check of a server or of ownership skipped. The fake's tickets mean nothing outside its
own memory, and the feature `fake` is not part of the game.

## 12. UNVERIFIED

**Seen with the genuine library** (Linux version 1.15.41.0, 2026-12-26, `steam-check --start`, nothing published): it loads and has
every function; starting takes 50 ms and says that an account is there; a ticket for an address has 234 bytes; the search finds about
460 lobbies of players in 4 s and answers from about 190 dedicated servers in 15 s, each with its values; the end takes 0.2 s.
What that taught:

- The list of lobbies comes twice, like the other results of calls: as the result and to everybody. Only the result counts; the second
  copy brings nothing new and would end the search.
- The program must not exit while the library runs: it falls over the library's own threads. So whoever ends Steam ends it for
  everybody who still holds a handle, a request or a ticket.

Not seen yet, point by point, with what to look at:

First the command that tries the layer alone, step by step. It prints no account, name or ticket,
only whether something works and how many of something there are:

```
cargo xtask steam-check <install>                  # only loads the library: Steam notices nothing
cargo xtask steam-check <install> --start          # friends see "playing"; account, ticket, list
cargo xtask steam-check <install> --start --friends
cargo xtask steam-check <install> --start --lobby         # ten seconds, seen by friends
cargo xtask steam-check <install> --start --public-lobby  # ten seconds, seen by everybody
cargo xtask steam-check <install> --server                # a minute in the public list
```

Every step that somebody else can see has its own switch, and none is on by itself. An invitation is
not among them.

| # | Point | Check |
|---|---|---|
| 1 | The list and the notice in the game's own window | open the list of servers: servers of others are there, no notice |
| 2 | Tickets over UDP | join an original dedicated server with `RequireAuthentication` on |
| 3 | Relay, our client | join the server of a friend who hosts with the original |
| 4 | Relay, our server | host; a friend joins with the original |
| 5 | Checking tickets as a player and as a dedicated server | the client list names the account, not only the name |
| 6 | Family sharing and DLC | a player with a borrowed copy; one without the DLC on a server that has it |
| 7 | Listing | our server and lobby in the original's list and the reverse, all values |
| 8 | Presence, invitations, `+connect_lobby` (§13: not built yet) | invite and be invited in both directions |
| 9 | Time-outs | pull the cable: 60 s in the lobby, 10 s in a round |
| 10 | A ticket at the UDP port of a **player's** server: it is made for the address, while Steam knows the host by their account, so Steam may refuse it (the original has no such port) | join a hosting player by address with `RequireAuthentication` on and off |

## 13. What is there and what is not (2026-12-25)

| Part | State |
|---|---|
| Library, thread, all parts of the interface | written, tested without a library (layouts, dispatch) |
| Relay for client and host, pieces, time-outs, floods | tested with the fake |
| Tickets for client, host, dedicated server; DLC; owner of a copy | tested with the fake |
| Bans, rights, campaign characters, client list by account | tested as far as the peers; sessions written |
| Lobby and entry in the list; reading both | tested with the fake |
| Finding servers, joining by address or account, the notice | written, tested without Steam |
| Entering a lobby by its number, friends, presence, invitations | only in the Steam layer, tested with the fake; the game does not use them yet |
| `+connect_lobby`, `-connect` on the command line, callbacks 333 and 337 | not used by the game yet |
| Filters of §9.3 that are not in `net-lobby-screen.md` §12; hiding servers that are alike; ICMP ping | not yet |

## 14. Test plan

- Bytes of every message of §3 against hand-made ones; pieces in any order, false ones.
- Layouts of the callbacks in both packings.
- With the fake: handshake over the relay with a password and mods in the list; messages both ways,
  short, compressed, in pieces; no ticket, a false one, another account's, a cancelled one; DLC;
  bans by account; loss of a client and of the server; time-outs; floods; both transports at once.
- Values of §9: written and read again, both forms.

## Decisions for the user

1. **A server that asks for authentication but has no Steam** lets everybody in without proof (since
   ADR 0032, with a line in the log). The original lets nobody in. Keep it, or follow the original
   and make the player switch the setting off?
2. **The UDP port of a hosting player** stays open beside the relay, so that friends without Steam can
   join by address; the original has only the relay then. With Steam running and
   `RequireAuthentication` on, players without a ticket are refused there.

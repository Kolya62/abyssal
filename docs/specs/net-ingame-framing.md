# Networking — in-game and lobby update framing

Phase 6 note (ADR 0032). Above the connection layer (`net-connection.md`) and the segment-table
primitive (`net-serialize.md` "Segment tables") sits the game's per-frame traffic: the **lobby
update** and **in-game update** messages. Each is a packet-header byte, a few leading fields, and a
segment table whose segments carry the actual payload (id sync, chat, votes, the client list, and
entity replication).

This note describes the **message envelope** (the header byte, the leading fields, and how the
segment table frames the segments) and the **chat-message segment**, which is self-contained. The
contents of the id-sync, vote, client-list and entity segments couple to lobby/campaign state and to
per-entity replication; they are **framed here but their bodies belong to the game session and the
replication specs** (not yet written). Where a body is deferred, the exact source location is given.

## Sources

- `.../Networking/GameClient.cs` — `SendLobbyUpdate`, `SendIngameUpdate`, `ReadLobbyUpdate`,
  `ReadIngameUpdate` (client side of both updates).
- `.../Networking/GameServer.cs` — the server side (`ClientReadLobby`, `ClientReadIngame`, and the
  update writers).
- `.../Networking/ChatMessage.cs` (shared: `ChatMessageType`, `PlayerConnectionChangeType`; client
  `ClientWrite` / `ClientRead`; server `ServerWrite` / `ServerRead`).
- `.../SharedSource/Enums.cs` — `ChatMode`.
- `.../Utils/SegmentTable.cs` (the table primitive; see `net-serialize.md`).

## The update message envelope

The first byte is a `ClientPacketHeader` / `ServerPacketHeader` (a plain byte; see
`net-serialize.md` "Header / segment enums"). For the four update messages the byte is followed by a
small fixed set of leading fields and then a segment table. All four are sent **unreliably**
(`DeliveryMethod.Unreliable`); the peer layer still forwards client messages to Lidgren reliably
(the `LidgrenClientPeer` quirk, `net-connection.md`).

| Message | Header byte | Leading fields (before the table) | Table identifier type |
|---|---|---|---|
| Client → server lobby | `ClientPacketHeader.UpdateLobby` (0) | — | `ClientNetSegment` |
| Client → server in-game | `ClientPacketHeader.UpdateIngame` (1) | `bool MidRoundSyncingDone`, then pad to the next byte | `ClientNetSegment` |
| Server → client lobby | `ServerPacketHeader.UpdateLobby` (2) | — | `ServerNetSegment` |
| Server → client in-game | `ServerPacketHeader.UpdateIngame` (3) | `f32 sendingTime`, `f32 endRoundTimeRemaining`, `f32 serverRoundDuration` | `ServerNetSegment` |

The leading fields are written straight to the message (not a `[NetworkSerialize]` struct). After
them the sender opens a `SegmentTableWriter<T>` (which reserves the table pointer at the current
position), writes each segment, and finishes the table. The reader consumes the header byte and the
leading fields, then reads the segment table and visits each segment's bit range.

Because the client in-game update pads after `MidRoundSyncingDone`, and the floats and header byte
are whole bytes, the table always begins byte-aligned; the table pointer is still a bit offset, so
non-byte-aligned segment contents inside it are fine.

### Segment sets and order

The segments and their order are the sender's choice per frame; the reader dispatches on the
identifier, so unknown or absent segments are simply skipped. The identifier enums
(`net-serialize.md`, `headers.rs`):

- `ClientNetSegment`: `SyncIds`, `ChatMessage`, `Vote`, `CharacterInput`, `EntityState`,
  `SpectatingPos`.
- `ServerNetSegment`: `SyncIds`, `ChatMessage`, `Vote`, `ClientList`, `EntityPosition`,
  `EntityEvent`, `EntityEventInitial`.

A typical client update opens with `SyncIds`, then (in-game) `CharacterInput` and the camera's
`SpectatingPos`, then the client's `EntityState` events, then up to
`ChatMessage.MaxMessagesPerPacket` (10) queued chat segments. A typical server update opens with
`SyncIds`, then `ClientList`, then `EntityPosition` and `EntityEvent(Initial)`, interleaved with
chat and votes.

### Packet-size budget

The original aborts a client update that would exceed `MsgConstants.MTU` (1170 bytes here, the
`consts::MTU` value) and stops adding chat segments once a segment would push the message past
`MTU − 5`. Abyssal applies the same budget when composing an update; a single over-budget message is
reported, not silently truncated.

## The chat-message segment (`ChatMessage`)

`ChatMessage` rides as one segment (`ClientNetSegment.ChatMessage` / `ServerNetSegment.ChatMessage`)
written to the main message after `StartNewSegment`. The client→server and server→client layouts
differ. Both enums below are written as **ranged integers over `0..=(count − 1)`** (see the widths),
to the main message, not to a bit field.

Enums:

- `ChatMessageType` (14 members, so ranged `0..=13`, 4 bits): `Default=0, Error, Dead, Server,
  Radio, Private, Console, MessageBox, Order, ServerLog, ServerMessageBox, ServerMessageBoxInGame,
  Team, BlockedBySpamFilter=13`.
- `ChatMode` (3 members, ranged `0..=2`, 2 bits): `None=0, Local, Radio`.
- `PlayerConnectionChangeType` (written as a plain **byte**, not ranged): `None=0, Joined, Kicked,
  Disconnected, Banned=4`.

Constant: `ChatMessage.MaxLength = 200` (the server truncates the text to 200 chars);
`MaxMessagesPerPacket = 10`.

### Client → server

After `StartNewSegment(ClientNetSegment.ChatMessage)`:

```text
u16     NetStateId          (the per-client message sequence id)
ranged  Type     0..=13
ranged  ChatMode 0..=2
string  Text
```

`Type == Order` uses a different subclass (`OrderChatMessage`) that serializes the order instead of
a `ChatMode`+text; it is **deferred** (see "Deferred bodies"). This spec and Abyssal's
`ClientChatMessage` cover the non-order path.

### Server → client

After `StartNewSegment(ServerNetSegment.ChatMessage)` (base, non-order message):

```text
u16     NetStateId
ranged  Type     0..=13
byte    ChangeType                       (PlayerConnectionChangeType; only present when Type != Order)
string  Text
string  SenderName
bool    hasSenderClient
  if set: string  SenderClientId          (the account id, else the session id, as a string)
bool    hasSenderEntity
  if set: u16     SenderEntityId
bool    hasCustomColor
  if set: colorR8G8B8A8  CustomColor
pad to the next byte
  if Type == ServerMessageBoxInGame: string IconStyle
```

The client reads the `ChangeType` byte only when `Type != Order`; it reads `IconStyle` only for
`ServerMessageBoxInGame`. `Order` messages again come from `OrderChatMessage` (deferred); this spec
covers the base message, which is every plain chat line (`Default`, `Server`, `Radio`, `Dead`,
`Private`, `Error`, the server message boxes, `Team`, …).

A `SenderClientId` that the client cannot match to a connected client, or a `SenderEntityId` that
resolves to no entity, is not an error — the client falls back to `SenderName`. Abyssal keeps all
three fields as read; resolving them is the game session's job.

### Spam filter

The server judges every message that is newer than the last (sources: `V/Networking/ChatMessage.cs`,
`V/Networking/GameServer.cs`, `V/Utils/RateLimiter.cs`, `S/Utils/ToolBox.cs`), after it has cut the text and before
it does anything else with it:

- It keeps a client's last 10 texts, this one included, *speed* and *silence* (both fall by 1 per second, to 0).
- *similarity* = Σ over them of max(0, (length − distance) ÷ length) ÷ (1 for the newest, 2 for the one
  before, …). The distance is Levenshtein's in UTF-16 units; 0 if the other text is empty. An empty message is
  like everything. So a message weighs at least 1. For orders and reports the sum counts a quarter.
- similarity + speed > 5: a flood. Karma falls (`net-karma.md` §3.5); the fourth flood of a client's stay is
  a kick with the text `SpamFilterKicked`; else silence := 10 s.
- Otherwise speed += similarity + 0.5. During silence the message is dropped and silence is 10 s again.
- Whoever is silenced gets the text `SpamFilterBlocked` as a message of type `BlockedBySpamFilter`, and the log a line.
- The owner and clients with the permission `SpamImmunity` are never stopped.

## Deferred bodies

These segments are framed by the table exactly as above; their **contents** are written where noted
and will be specified with the game session and the replication work. Listing them keeps the framing
honest and tells the next agent where to look.

- **`SyncIds`** — GameClient `SendLobbyUpdate`/`SendIngameUpdate` and the server readers. Carries the
  lobby/chat/client-list update ids, the AFK flag, the player name and id, the job preference and
  team preference, and the campaign `NetFlags` block (save id, campaign id, one update id per
  `MultiPlayerCampaign.NetFlags` value, the character-discarded flag). **Implemented and verified
  against the capture**: the in-game bodies (`ClientIngameSyncIds` / `ServerIngameSyncIds`,
  `net-replication.md`) and the lobby bodies (`ClientLobbySyncIds` / `ServerLobbySyncIds`, `lobby.rs`,
  with the server settings blob opaque). The server's initial lobby update (`ReadInitialUpdate`: the
  sub list, lobby flags and the client's permissions) is modelled too (`InitialLobbyUpdate`,
  unit-tested; no `isInitial` update appeared in the captures, so not byte-verified). The campaign
  state block is in `net-campaign.md` §3.
- **`Vote`** (client → server, `Voting.ClientWrite`) — a vote type byte, a per-type payload, then a
  trailing pad (`ClientVote` in `vote.rs`): `Sub` (an `Int32` `EqualityCheckVal`, plus the
  submarine's MD5 hash when the value is `<= 0`), `Mode` (a mode identifier string), `EndRound`
  (bool), `Kick` (a session-id byte), `StartRound` (bool), `Traitor` (`Int32` session id of the
  accused, 0 for nobody). Verified against the recordings: **64/64**, all of them lobby votes.
  The campaign votes are in `net-campaign.md` §12. (Settled there: the answer to a campaign vote is
  written as an `Int32` and read as a byte; the values are 0 to 2, and the segment table skips the
  rest.)
- **`Vote`** (server → client, `Voting.ServerWrite`; `VoteStatus`) — how the votes stand:

  ```text
  bool subs ;  if set: bool twoTeams, u8 n, n x (u8 votes, string name),
                       twoTeams: u8 n, n x (u8 votes, string name)
  bool modes ; if set: u8 n, n x (u8 votes, identifier mode)
  bool end ;   if set: u8 for it, u8 may vote
  bool kick
  running campaign vote   (net-campaign.md §12; u8 0 without one)
  u8 n, n x u8            session ids of the clients who are ready to start
  pad
  ```

  Verified against the recordings: **33/33** read to the last bit, none with a campaign vote.
- **`ClientList`** (server → client) — the connected clients and their descriptors
  (id, name, account id, permissions, character id, muted/AFK flags, …).
- **`CharacterInput` / `EntityState`** (client → server) and **`EntityPosition` / `EntityEvent` /
  `EntityEventInitial`** (server → client) — per-entity and per-component replication. Each entity
  segment is itself a sub-framed list (entity id, event id, a length so an unreadable event can be
  skipped). The envelope is bounded; the per-component bodies are the open-ended replication work
  (`ClientEntityEventManager.cs` / `ServerEntityEventManager.cs` and every `*.ClientWrite` /
  `ServerWrite`). A dedicated `net-replication.md` will cover them.

## Decisions

- Abyssal models the **base, non-order** chat message. Order chat (`OrderChatMessage`) is a separate
  message type deferred with the order system; reading a chat segment whose `Type == Order` as a base
  message is rejected (`Malformed`) rather than mis-parsed.
- The update envelope (header byte + leading fields + segment table) lives in `abyssal-net`; the
  segment *contents* that couple to lobby/campaign/entity state are filled by the game session, which
  drives `abyssal-net`. This keeps `abyssal-net` free of `abyssal-world` dependencies
  (`ARCHITECTURE.md` §4).
- All four update messages are unreliable at the application level; delivery is the peer layer's
  concern (`net-connection.md`).

## Sounds

None. Chat and update framing make no sound of their own. The chat **UI** already plays its receive
sound in `abyssal-ui` (`chat.md`); when the game session delivers an incoming chat line it routes it
to that existing path.

## Test plan

Own tests, no install needed:

- The four update envelopes round-trip: header byte and leading fields written then read back; the
  segment table in between frames a set of segments whose bit ranges come back intact (including a
  deliberately non-byte-aligned segment body).
- `ClientChatMessage` and `ServerChatMessage` round-trip for each relevant `ChatMessageType`,
  including an empty text, a multi-byte-UTF-8 text, a 200-char text, a message with and without a
  sender client / sender entity / custom colour, and a `ServerMessageBoxInGame` with an icon style.
- The ranged widths are asserted (`Type` 4 bits, `ChatMode` 2 bits) so a width regression is caught.
- A chat segment with `Type == Order` is rejected as `Malformed` (the order path is deferred).

**Byte parity** against recorded original traffic (an original client/server pair over Heroic with a
recording relay, ADR 0032) is deferred with the rest of phase-6 parity; until then the status is
`implemented`, not `parity`.

## Implementation status (Abyssal)

Implemented 2026-12-24: `crates/abyssal-net/src/update.rs` (the four update envelopes, built on the
`segment_table` writer/reader) and `crates/abyssal-net/src/chat.rs` (`ChatMessageType`, `ChatMode`,
`PlayerConnectionChangeType`, `ClientChatMessage`, `ServerChatMessage`). Tests in those modules and a
round-trip of a full update with chat segments. The deferred bodies (ClientList,
entity replication) and byte parity against recorded traffic remain, with the game session and
`net-replication.md`.

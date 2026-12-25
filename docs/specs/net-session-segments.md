# Networking — session segments (client list, session enums)

Phase 6 note (ADR 0032). Of the update segments framed by `net-ingame-framing.md`, the **client
list** (`ServerNetSegment.ClientList`) is self-contained: it is a list of connected-client
descriptors with no dependency on the running world, so it is specified and implemented here. The
session enums it shares with other segments (`CharacterTeamType`, `VoteType`) live here too. The
`Vote` segment's **payloads** are per-vote-type and couple to submarines, clients and the campaign;
they are deferred (only `VoteType` is defined here).

## Sources

- `.../Networking/GameServer.cs` — `WriteClientList`.
- `.../Networking/GameClient.cs` — `ReadClientList`, `Vote`.
- `.../SharedSource/Networking/Client.cs` — the `TempClient` `[NetworkSerialize]` struct.
- `.../SharedSource/Networking/Primitives/AccountInfo.cs` — `AccountInfo`.
- `.../BarotraumaCore/Networking/Primitives/AccountId/AccountId.cs` — `AccountId` (serialized as its
  string representation).
- `.../SharedSource/Characters/Character.cs` — `CharacterTeamType`; `.../NetworkEnums.cs`,
  `GameClient.cs` — `VoteType`.

## Session enums

- `CharacterTeamType` (ranged `0..=3`, 2 bits — written as an enum in a struct's bit field):
  `None=0, Team1=1, Team2=2, FriendlyNPC=3`.
- `VoteType` (11 members, ranged `0..=10`): `Unknown=0, Sub, Mode, EndRound, Kick, StartRound,
  PurchaseAndSwitchSub, PurchaseSub, SwitchSub, TransferMoney, Traitor=10`. Only the enum is defined
  now; the vote payloads per type are deferred with the lobby/campaign work.

## The client-list segment (`ServerNetSegment.ClientList`)

Written by the server when its `LastClientListUpdateID` is newer than what the client last received
(the segment is simply omitted otherwise). After `StartNewSegment(ServerNetSegment.ClientList)`:

```text
u16     update_id            (LastClientListUpdateID)
byte    team1_count
byte    team2_count
byte    client_count
repeat client_count times:
    TempClient               (a [NetworkSerialize] struct, written inline)
    pad to the next byte
```

Each `TempClient` is a normal `[NetworkSerialize]` struct (`net-serialize.md`): a bit field followed
by its main message, written inline at the (byte-aligned) current position, then padded to the next
byte. Its fields, in declaration order (which is the wire order — the struct carries the attribute,
so fields are **not** reordered by an `OrderKey`):

| # | Field | Stream | Encoding |
|---|---|---|---|
| 1 | `Name` | main | string |
| 2 | `PreferredJob` | main | `Identifier` → string |
| 3 | `TeamID` | bit field | `CharacterTeamType` enum (2 bits) |
| 4 | `PreferredTeam` | bit field | `CharacterTeamType` enum (2 bits) |
| 5 | `NameId` | main | u16 |
| 6 | `AccountInfo` | nested | shares the bit field and main message (below) |
| 7 | `SessionId` | main | byte |
| 8 | `CharacterId` | main | u16 |
| 9 | `Karma` | main | f32 |
| 10–14 | `Muted`, `InGame`, `HasPermissions`, `IsOwner`, `IsDownloading` | bit field | bool each |

`AccountInfo` is itself `[NetworkSerialize]` and, being nested, writes into the **same** bit field
and main message at field 6's position. Its fields, in order:

- `AccountId: Option<AccountId>` — bit field: a presence bool; main: the account-id string if present.
- `OtherMatchingIds: ImmutableArray<AccountId>` — bit field: the length (ranged `0..=65535`, the
  default `ArrayMaxSize`, 16 bits); main: each id as a string.

So the shared bit field, in order, is: `TeamID` (2), `PreferredTeam` (2), `AccountId`-present (1),
`OtherMatchingIds` length (16), `Muted`, `InGame`, `HasPermissions`, `IsOwner`, `IsDownloading` (1
each) = 26 bits. The main message, in order: `Name`, `PreferredJob`, `NameId`, the account-id string
(if present), the other-id strings, `SessionId`, `CharacterId`, `Karma`.

`AccountId` and `Identifier` serialize as plain strings (their string representation); Abyssal keeps
them as `String`s and leaves parsing/resolution to the game session. `Karma` is a full `f32` (not
ranged). An unresolved account id or an empty id string is not an error.

## Decisions

- `AccountInfo` is kept as `Option<String>` account id plus a `Vec<String>` of other ids — the wire
  form — not resolved to accounts; resolving them is the game session's job
  (`ARCHITECTURE.md` §4 keeps `abyssal-net` free of world/account types).
- The "omit the segment when the update id has not advanced" rule is the sender's (the game
  session's) choice; the serializer here always writes a well-formed segment.
- Only `VoteType` is defined; the vote payloads are deferred because they pull in submarines,
  clients and campaign state.

## Sounds

None. The client list and session enums make no sound.

## Test plan

Own tests, no install needed: a `ClientListSegment` with several entries round-trips, covering an
entry with and without an account id, with a non-empty `OtherMatchingIds`, every `CharacterTeamType`,
a non-zero karma, and all five boolean flags both ways; the `TempClient` struct round-trips on its
own; the two session enums round-trip across their whole range and reject out-of-range values. Byte
parity against recorded original traffic is deferred with the rest of phase-6 parity (ADR 0032), so
the status is `implemented`, not `parity`.

## Implementation status (Abyssal)

Implemented 2026-12-24: `crates/abyssal-net/src/client_list.rs` (`CharacterTeamType`, `VoteType`,
`ClientListEntry` = `TempClient`, `ClientListSegment`). The vote payloads and the other session
segments (`SyncIds` bodies) remain with the game session.

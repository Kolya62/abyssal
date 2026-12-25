# Networking — the connection handshake (client/server peer)

Phase 6 note (ADR 0032). On top of the Lidgren transport (`net-lidgren.md`) sits Barotrauma's own
connection layer: the initialization handshake, message compression, and the Steam-auth hook. This
note describes the client and server peers and the structs they exchange. The ADR 0032 first
milestone — a client joining a server with **authentication off**, over direct IP — is fully
covered here. Steam (tickets, relay connections, listing) is in `net-steam.md`.

## Sources

- `.../Networking/Primitives/Peers/ClientPeer.cs`, `.../Peers/LidgrenClientPeer.cs`.
- `.../Networking/Primitives/Peers/Server/ServerPeer.cs`, `.../Peers/Server/LidgrenServerPeer.cs`.
- `.../Networking/Primitives/NetworkPeerStructs.cs` (the handshake structs).
- `.../Networking/Primitives/Auth/AuthenticationTicket.cs`, `.../AccountId/AccountId.cs`.
- `.../Networking/NetworkMember.cs` (`IsCompatible`, `DisconnectReason`), `ServerSettings.cs`
  (`SaltPassword`, `IsPasswordCorrect`), `NetworkEnums.cs`
  (`LidgrenDisconnectSeparator = "}Separator["`).

## Message shape

Every peer message is a `PeerPacketHeaders` struct (bit field only: delivery method, packet flags,
optional initialization step) immediately followed by an optional body struct. The two are
independent `[NetworkSerialize]` blobs laid end to end (each byte-aligned), so a message is
`to_bytes(headers) ++ to_bytes(body)`.

- Handshake messages carry `IsConnectionInitializationStep` and an `Initialization` step; the
  server also sets `IsServerMessage`.
- Game messages carry no step; `IsCompressed` is set when the body was DEFLATE-compressed
  (`net-serialize.md` "Compression"). The body is a `PeerPacketMessage` (a length-prefixed byte
  buffer).
- The **client always forwards to Lidgren reliably** (`LidgrenClientPeer.SendMsgInternal` hardcodes
  this); the requested delivery method is written into the header only. The **server** forwards
  with the header's delivery method.

## Handshake steps (`ConnectionInitialization`)

The server drives the handshake, sending the current step on a timer; the client answers. Steps:
`AuthInfoAndVersion → (Password) → ContentPackageOrder → Success`.

1. **AuthInfoAndVersion.** Server sends the step with no body. Client replies with
   `ClientAuthTicketAndVersion` {name, `Option<owner key>`, `Option<account id>`,
   `Option<auth ticket>`, game version, language}. Server checks the name is non-empty and the
   version is compatible (major.minor.build must match; revision ignored), then runs auth:
   - authentication off and no ticket → accept as unauthenticated (the no-Steam path);
   - authentication on and no ticket → reject `AuthenticationFailed`;
   - a ticket present and Steam running → `net-steam.md` §6.
   On accept, the next step is `Password` if the server has a password, else `ContentPackageOrder`.
2. **Password** (only if the server has one). Server sends `ServerPeerPassword` {salt, retries};
   client replies `ClientPeerPassword` {`SHA-256(interleave(password, salt))`}. Correct → advance;
   wrong → increment the retry count.
3. **ContentPackageOrder.** Server sends `ServerPeerContentPackageOrder` {server name,
   `[ServerContentPackage]`, allow-mod-downloads}; the client stores it and replies with the step
   and no body. Server advances to `Success`. What the list says and what a client does with it:
   `net-mods.md`.
4. **Success.** The server moves the client to "connected", tells the application, and sends one
   trailing init(`Success`) message. The **client** reports initialization complete when it
   receives the first *non-init* (game) message — so the session sends a lobby update to finish the
   client's join.

A rejection at any step is a Lidgren disconnect whose string is
`<DisconnectReason name>}Separator[<base64(extra info)>]`; Lidgren's own failure strings
("Connection timed out", "Reconnecting", the no-response message) decode to `Timeout`.

## Steam layer (`abyssal-steam`)

See `net-steam.md`: relay connections as the second transport (its framing differs from the one here
in a few points), making and checking tickets, and what a server does with a proven account.

## Decisions

- Authentication off plus direct IP is the supported no-Steam path; Abyssal never forges a ticket
  and never turns a server's authentication off to get around it (ADR 0032).
- `AccountId` and `Identifier` serialize as their string representation, so they are plain strings
  on the wire.
- Server settings are the runtime subset the handshake needs (name, max players, password,
  require-authentication, allow-mod-downloads, content packages, version). Reading the install's
  `serversettings.xml` read-only and writing Abyssal's own copy under the data folder (ADR 0032) is
  a higher layer's job.

## Test plan

Own tests, over the in-memory loopback: a client and server complete the full handshake with
authentication off and exchange a game message both ways; an incompatible version is rejected with
`InvalidVersion`; a large (>1000 byte) message is compressed and round-trips intact. Struct
byte-layouts and the disconnect-string / password-salt helpers have unit round-trips. Byte parity
against recorded original traffic, and a mixed-session test (an Abyssal client on an original
server, and the reverse), come with the recording relay (ADR 0032).

## Implementation status (Abyssal)

Implemented 2026-12-24: `crates/abyssal-net/src/structs.rs` (handshake structs, disconnect string,
`salt_password`), `src/client_peer.rs` (`ClientPeer`), `src/server_peer.rs` (`ServerPeer`,
`ServerConfig`, `version_compatible`).
Tests: `crates/abyssal-net/tests/handshake.rs`. The in-game message framing (segment tables for
lobby/ingame updates) and per-entity/-component replication are the remaining phase-6 work.

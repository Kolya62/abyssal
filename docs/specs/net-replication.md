# Networking — entity replication framing

Phase 6 note (ADR 0032). In-game, the server streams entity state to clients and clients stream
their input/events back, inside the in-game update message (`net-ingame-framing.md`). This note
specifies the **framing** of the three replication segments — `EntityPosition`, `EntityEvent`,
`EntityEventInitial` — i.e. how entity updates are delimited so a reader can skip an entity or an
event whose body it does not understand. The **per-entity position bodies** and **per-component
event bodies** are the open-ended part and are implemented incrementally (each a ledger entry with a
parity test); the framing here hands each a byte range, keeping the body opaque.

This is the bounded foundation of replication. It is grounded in the reference's own managers,
tested by round-trip, and **validated against a real in-game capture** (2026-12-24): an abyssal-net
client joined a real original dedicated server, a sandbox round was started, and `cargo xtask
net-decode` decoded **2342/2342 real `EntityPosition` updates and 702/702 real `EntityEvent`
batches** with no error (Lidgren byte-parity 5479/5479 over the whole session). The framing is
confirmed; the per-entity/-component **bodies** remain opaque and are the incremental work.

## Sources

- `.../Networking/GameServer.cs` (`ClientWriteIngame`: the `EntityPosition` segment), `GameClient.cs`
  (`ReadIngameUpdate`: the `EntityPosition` / `EntityEvent` cases).
- `.../Networking/NetEntityEvent/NetEntityEventManager.cs` (shared per-event `Write`),
  `ServerEntityEventManager.cs` (server segment `Write`), `ClientEntityEventManager.cs` (client
  `Read`).
- `.../Networking/NetworkMember.cs` (`EntityPositionHeader`), `NetEntityEvent.cs`.

## Event ids and acks

Entity events form a per-round reliable stream keyed by a 16-bit id. The sender assigns consecutive
ids; a batch on the wire carries only the **first** id, and the reader derives the rest by position
(`id = firstEventID + index`). Each side tells the other the highest id it has received, in its
`SyncIds` segment (`net-ingame-framing.md`): the client the last one it has received, the server the
last one of the client it has taken. The sender resends from the last acknowledged id, so events are
delivered in order exactly once. Ids wrap around; one is newer than another when it is ahead by less
than half of the number range.

## The event queues

Packets with events go out unreliably; each side repeats what the other has not acknowledged.

**Server.** One queue for everybody. An event says *what* changed; how, is written when it is sent, so
a repeated one carries the newest state. A change that is still waiting to be sent for the first time
is not queued again. Per client:

- the next packet starts at the first unacknowledged event that was not sent within the last
  `min(max(2 / tick rate, 0.01), 0.5)` s, and holds at most 1024 bytes of events, 4 packets an update;
- an event about something that no longer exists is sent empty: it only takes up its number;
- what has appeared is told before anything else of the same update: characters, then containers, then
  what is in them. A client looks for the owner when it makes an item; an original one that does not find
  it reports an error and leaves the item outside for good (seen with an original client, 2026-12-25);
- an acknowledgement counts when it is newer than the last one and not newer than the newest event.

An event is dropped when every client has it, or when it is older than `EventRemovalTime`; not in the
first `RoundStartSyncDuration` seconds. A client that waits for an event older than `OldEventKickTime`,
or `OldReceivedEventKickTime` older than what the others have, is disconnected.

**Joining later.** The server also remembers every *different* thing that has happened in the round. A
client that missed something gets that list first (`EntityEventInitial`, with its own numbers from 1),
then the normal events from the number named in that segment. It has `MinimumMidRoundSyncTimeout`
seconds for it, longer for long lists, and a little more with every acknowledgement. It gets no
positions and no character before it is done.

**Client.** Its events (requests) have their own numbers and are repeated every 0.2 s until the
server's `SyncIds` names them. Each says which character input it belongs to. The server keeps
those that arrive too early until their character has come to that input, 512 at most.

**When a client gives up.** A client that misses an event, or gets one about an entity it does not
have, says so (`Error`: u8 0, u16 due, u16 received; or u8 1, u16 event, u16 entity, u8 number of
submarines, the first five names) and is thrown out. The server writes the report to its log: it is
the first thing to look at when an original client cannot stay on an Abyssal server.

## The `EntityPosition` segment

Position updates are unreliable (the newest wins). Per entity, after
`StartNewSegment(EntityPosition)`:

```text
pad to the next byte
varint  length                 (bytes of header+body that follow)
EntityPositionHeader            (a [NetworkSerialize] struct)
<position body>                 (length − sizeof(header) bytes; per-entity, opaque here)
pad to the next byte
```

`EntityPositionHeader` fields (declaration order): `bool IsItem` (bit field), `u32
PrefabUintIdentifier` (main), `u16 EntityId` (main). The reader seeks to `start + length` after the
body regardless of how much it read, so an unreadable or unknown-entity update is skipped cleanly.
The `length` prefix makes the whole update self-delimiting.

The position **body** (`IServerPositionSync.ServerWritePosition` / `ClientReadPosition`) is
per-entity (submarine, character, item-with-physics) and is **deferred** — framed here as the opaque
bytes inside `length`.

## The `EntityEvent` / `EntityEventInitial` segments

`EntityEvent` carries a batch of entity events; `EntityEventInitial` is the same batch preceded by two
mid-round-sync counters. After `StartNewSegment(...)`:

`EntityEventInitial` only, first:

```text
u16  UnreceivedEntityEventCount
u16  FirstNewEventID
```

Then, for both, the **event batch**:

```text
pad to the next byte
u16  firstEventID              (id of the batch's first event)
u8   eventCount
repeat eventCount times:
    u16    EntityId            (target entity; NullEntityID marks a skipped/broken event)
    u32    typeHash            (the event's content-package hash; the vanilla hash for vanilla events)
    varint bodyLength          (bytes)
    <event body>               (bodyLength bytes; per-component, opaque here)
```

The i-th event's id is `firstEventID + i`. `EntityId`, `typeHash` and `bodyLength` are byte-granular,
so each body starts byte-aligned and is exactly `bodyLength` bytes; a reader that does not know an
event skips `bodyLength` bytes and stays in sync. A batch is capped by `MaxEventBufferLength` (1024)
on the sender; the reader trusts the count and the lengths.

The event **body** is the per-component `ServerWrite` / `ClientRead` (hundreds of them) and is the
open-ended replication work, **deferred** — framed here as the opaque `bodyLength` bytes. `typeHash`
selects the vanilla vs a plugin event writer; Abyssal keeps it as a `u32` and does not interpret it
yet.

## Client → server

The client's in-game update carries `CharacterInput` (its controlled character's input) and
`EntityState` (the client's own entity events, framed by the same event-batch layout above, client
ids). `CharacterInput` is **implemented** (`CharacterInputSegment`): the last input id, a frame
count (≤60), and per frame an `InputNetFlags` set (16-bit ranged), the aim angle, and an optional
interacted-entity id (present when a select/use/health/grab/deselect flag is set) — verified
1165/1165 against the real capture. `SpectatingPos` (a spectator's camera position, two `f32`) is
implemented (`SpectatingPos`). `EntityState` reuses the event-batch framing; its event bodies are
deferred with the components.

## The `SyncIds` bodies (in-game)

Every in-game update opens with a `SyncIds` segment of acknowledgement ids. **Implemented for the
in-game, non-campaign path** (the lobby `SyncIds` body — name, job, team, chat queue — is a separate
layout, deferred):
- Client → server (`ClientIngameSyncIds`): `chat_last_id`, `entity_event_last_received_id`,
  `last_client_list_update_id` (u16 each), then a campaign block — a `u16` save id that is `0` when
  not in a campaign, else `campaign_id` (byte), one update id per `NetFlags` value (10 × u16) and a
  character-discarded bool. Fully bounded. Verified 1169/1169 in-game against the capture.
- Server → client (`ServerIngameSyncIds`): `last_sent_chat_msg_id`, `last_sent_entity_event_id`
  (u16), a `campaign_updated` bool, byte-padded; when set, a `MultiPlayerCampaign` state block
  follows that is **deferred** (the campaign). Verified 1192/1192 in-game (no-campaign) against the
  capture.

## Decisions

- Abyssal models the replication **framing** (position-update envelope, event-batch envelope) in
  `abyssal-net`, body-opaque. The per-entity/-component bodies are added one at a time, each with a
  byte-parity test, and can be parallelized across agents once a real in-game capture exists.
- `typeHash` (the event's content-package hash) is carried as an opaque `u32`. The vanilla hash is a
  runtime value (the vanilla package's hash), not a fixed constant, so it is never hardcoded.
- A position update and an event whose body the reader cannot handle are **skipped by their length**,
  never guessed — matching the original, so one bad entity does not desync the rest.

## Sounds

None. Replication framing makes no sound; the events it carries may (an item firing, a door) — those
sounds belong to the components that produce the events, through world audio, when those component
bodies are implemented.

## Test plan

Own round-trip tests (no install): an `EntityPositionUpdate` (header + opaque body) round-trips,
including a non-byte-aligned message context and the trailing seek/pad; an `EntityEventBatch` of
several events with varied body lengths (including an empty/NullEntity event) round-trips and the
derived ids are `firstEventID + i`; an `EntityEventInitialSegment` round-trips with its two leading
counters; a batch rides inside a server in-game update (header + segment table). **Validated against a real
in-game capture** 2026-12-24 (`cargo xtask net-decode`): 2342 `EntityPosition` and 702 `EntityEvent`
real segments decoded with no error. Full byte-parity (re-encode == real) of a *body* awaits that
body's implementation; the framing is confirmed.

## Implementation status (Abyssal)

Implemented 2026-12-24: `crates/abyssal-net/src/replication.rs` — `EntityPositionHeader`,
`EntityPositionUpdate`, `EntityEvent`, `EntityEventBatch`, `EntityEventInitialSegment`, with
`write`/`read` matching the framing above, round-trip tested **and validated against a real in-game
capture** (2342 `EntityPosition` + 702 `EntityEvent` real segments decoded, 2026-12-24).

**Position bodies implemented — every `EntityPosition` body in the real round is explained
(2342/2342):**
- `PhysicsBodyState` (`PhysicsBody.ServerWrite`/`ClientRead`, spec `physics-body-net.md`) — submarine
  and physics entities (items use the same body): `SimPosition` (f32 ×2), `Awake`/`FixedRotation`
  bits, ranged rotation (8 bits), linear velocity (12 bits ×2, ±64), angular velocity (8 bits, ±16),
  byte-padded. **1177/1177 submarine/item bodies** verified. The net↔physics seam is wired
  (`body_sync.rs`, ADR 0033): `body_position_state`/`write_body_position` read a live
  `abyssal_physics::Body`; `apply_body_position` applies a received state to a body through the
  `World` by `BodyHandle` (rotation kept when fixed-rotation, velocities applied only when awake),
  with a body→wire→body round-trip test against the real physics engine. The per-entity dispatch sits
  on top (`PhysicsBodyStore` trait + `apply_entity_physics_position`): it decodes an
  `EntityPositionUpdate` body as a `PhysicsBodyState` and applies it to the entity's body, returning
  "not found" for a non-physics entity (a character, handled on its own path). The server-write
  direction is `entity_physics_position_update(header, &Body)`. The sim's `PhysicsScene` matches the
  trait (`body(id)` + `solver_mut()`). A full server-compose→client-apply test runs across two real
  physics worlds, so the physics `EntityPosition` path is covered both ways.
- `CharacterPositionBody` (`Character.ServerWritePosition`) — own-character (ack id) vs remote
  (input flags, cursor angle, facing) input, selection block, collider `SimPosition` (f32 ×2),
  linear velocity (f32 ×2), target movement (12 bits ×2, ±20), rotation/angular velocity, ignore
  platforms, and a `has_status` flag. **1126/1126 no-status bodies** verified; the 39 with a status
  block are parsed up to it (the `WriteStatus` health block is a separate body, deferred). Apply seam:
  `CharacterColliderStore` + `apply_entity_character_position` apply the collider through the same
  `apply_body_position` and return the decoded body so the session routes the input/selection/target
  movement into the character (not owned by `abyssal-net`).

**Verification method.** `net-decode` checks that our codec **reads a body and fully consumes it**
(only the frame's zero byte-padding left), not that a re-encode is byte-identical: ranged floats
(`WriteRangedSingle`) are not a re-encoding fixed point — `write(read(i))` drifts ±1 LSB for about a
third of values, a float artifact the protocol never performs (the server encodes a real value once;
the client reads then `NetConfig.Quantize`s for use, and never re-encodes). Our `write_ranged_f32` /
`read_ranged_f32` match the original's `MsgWriter`/`MsgReader` formulas exactly, so values we encode
match what the original would send. The remaining per-component event bodies, the character health
`WriteStatus` tail, and the `SyncIds` ack ids (with the game session) remain.

# 0033 — The multiplayer game session (net ↔ world)

## Status

Accepted (2026-12-24). Design for phase 6's remaining work, written before the implementation per
AGENTS §8.5 (threading/ownership and the runtime flow are Abyssal's own, so an ADR, not a spec).
Revised the same day: the Placement section originally had the §4 dependency direction backwards
(session in `abyssal-world`, serializers in `abyssal-sim` calling `abyssal-net`); corrected to put the
session and serializers in `abyssal-net`, which §4 places above the simulation. The
networking layer it builds on (transport, handshake, update framing, segments, and the position /
input / sync-id codecs) is done and verified against a real captured round (see HANDOFF "Phase 6"
and `docs/specs/net-*.md`).

## Context

`abyssal-net` speaks the original protocol: it decodes/encodes Lidgren packets, the connection
handshake, the lobby/in-game **update** messages (header + segment table), and the self-contained
segment bodies (`ClientList`, `ChatMessage`, `SyncIds` ids, `EntityPosition` for physics bodies and
characters, `CharacterInput`, `SpectatingPos`). What it does **not** have is the runtime that turns
those messages into (and from) a running game: accepting players into a lobby, starting a round,
spawning the submarine and characters, writing every entity's state each tick, reading client input,
and applying received state to a live `World`. That is the **game session**, and it is where the
network meets the simulation.

Two facts shape the design:

1. **The entity id space is shared.** The server and every client build the same entities in the
   same order from the same content and round seed, so an entity's 16-bit id means the same entity on
   both ends (phase-3 `IdRemap` / the id registry, `abyssal-sim/src/ids.rs`). This is what lets an
   `EntityPosition`/`EntityEvent` for id *X* be dispatched to the right entity and component without
   any extra table on the wire.
2. **Only one thread owns the live `World`** (ARCHITECTURE §4, ADR 0021). Networking must not touch
   the `World` from another thread.

## Decision

### Placement (crate layout, ARCHITECTURE §4)

The §4 dependency direction is `abyssal-net → abyssal-world → abyssal-ai → abyssal-sim`: **`abyssal-net`
sits above the simulation** (§4 lists `abyssal-net → abyssal-world` explicitly, and `abyssal-net` =
"protocol, replication, server/client sessions"). So the integration that needs both the wire
primitives and the live components can only live in `abyssal-net` (or the binary) — `abyssal-world`
and `abyssal-sim` must not depend on `abyssal-net` (that is the cycle to avoid). This corrects an
earlier draft of this ADR that placed the session in `abyssal-world` and the serializers in
`abyssal-sim` calling `abyssal-net` primitives — impossible without a cycle.

- `abyssal-net` keeps the **wire codecs** (the message/segment/body encoders and decoders, e.g.
  `PhysicsBodyState`, `CharacterPositionBody`, `CharacterInputSegment`, the update framing) and the
  **net peer sessions** (`ClientPeer`/`ServerPeer`: handshake + reliable/unreliable delivery), and
  **gains the game session** too. Today `abyssal-net` has no simulation deps; implementing the
  session adds `abyssal-world` + `abyssal-sim` (+ `abyssal-ai`, `abyssal-content`) to its
  `Cargo.toml`, all permitted by §4.
- The **game session** (in `abyssal-net`, e.g. a `session::game` module) owns the lobby → round flow
  and the per-tick read/apply/write against the `World`. The `World`, round state and level/sub
  building stay in `abyssal-world`/`abyssal-sim`; the session drives them and moves parsed messages
  in and out.
- **Per-component serializers** (each item component, character, hull, gap, structure, submarine)
  live in `abyssal-net`, grouped by component, as implementations of a small trait (below) defined in
  `abyssal-net` and implemented **on the `abyssal-sim`/`abyssal-world` component types** (the orphan
  rule allows this because the trait is local to `abyssal-net`). Their bodies read the component's
  fields and call `abyssal-net` primitives (bit reader/writer, ranged floats, `PhysicsBodyState`, …).
  They cannot live in `abyssal-sim`, which must not see `abyssal-net`.

### The server/client session traits (first plan, see "As built")

Two traits in `abyssal-net` (implemented on the simulation's component/entity types), called by the
game session:

- `ServerSerialize`: `server_write_position(&self, w: &mut BitWriter, ctx)` and
  `server_event_write(&self, w: &mut BitWriter, event, ctx)` for an entity/component.
- `ClientDeserialize`: `client_read_position(&mut self, r, sending_time, ctx)` and
  `client_read_event(&mut self, r, ctx)`.

The game session dispatches by entity id → entity → its serializer. `EntityPosition` uses
`server_write_position`/`client_read_position`; `EntityEvent` uses the event pair, keyed by the
entity's kind and the event's content-package hash (vanilla vs plugin). Position bodies already in
`abyssal-net` (`PhysicsBodyState` for submarines/items, `CharacterPositionBody`) are the first
implementations these traits delegate to.

### Threading and ownership (ADR 0021, §4)

- **Server**: the simulation thread owns the live `World`. Each server tick: (1) drain received
  client packets (parsed by `abyssal-net`) and apply client input/events to the `World`; (2) step
  the simulation; (3) for each connected client, compose an `UpdateIngame` — `SyncIds`, then
  `EntityPosition` for the `IServerPositionSync` entities due an update, then `EntityEvent` for the
  pending events the client has not acked — and hand the bytes to `abyssal-net` to send unreliably.
  Event ids are the reliable per-round stream (ack via `SyncIds`); resends come from the net layer's
  reliable channel plus the event manager's resend-from-last-acked.
- **Client**: the simulation thread owns the client's `World`. Each received `UpdateIngame`:
  apply `EntityPosition` (set the entity's networked target position for interpolation) and
  `EntityEvent` (per-component `client_read_event`) in id order; the client sends its
  `CharacterInput` for the controlled character. Client-side prediction/reconciliation follow the
  original so an original server accepts our inputs (ARCHITECTURE §12.2).
- A round is built on a **staging `World`** off the live thread and handed over by move (ADR 0021);
  mid-round join uses `EntityEventInitial` to catch a late client up.
- The networking I/O (socket `recv`/`send`, `NetPeer::update`) runs on the thread that owns the
  simulation, between its ticks; sockets do not block. Nothing but the round build is handed between
  threads.

### The flow (grounded in `GameClient`/`GameServer`)

1. **Handshake** → connected (done: `ClientPeer`/`ServerPeer`).
2. **Lobby.** Server sends `UpdateLobby` (client list, server settings, selected sub/mode, the lobby
   `SyncIds` state); clients send their lobby `SyncIds` (name, job, team, ready) and chat. The lobby
   `SyncIds` **state block** and the server-settings message are the first session work (they do not
   need a running round, only lobby state).
3. **Start round.** Server picks the sub + mode + seed, builds the round (staging `World`), sends
   `QueryStartgame` → `Startgame` (seed, sub, campaign info) → `Startgamefinalize`; clients load the
   same level/sub (same seed+content → same entity ids) and report `ResponseStartgame` /
   `RequestStartgamefinalize`, then spawn.
4. **In-game** loop as above until **end round** (`Endgame`), then back to the lobby.

### Server settings file (ADR 0032 item 5)

The session loads its `ServerConfig` (the runtime subset `abyssal-net` already defines) from a
`serversettings.xml`: read the install's copy **read-only** as defaults, and read/write Abyssal's own
copy under `<abyssal-data>/server/serversettings.xml`. The launcher's Host Server panel already reads
the install's file (phase 2); this is the runtime server's own read/write layer, in `abyssal-world`
(or the `abyssal` binary), never writing into the install.

### As built (2026-12-25)

- **Codecs, not traits.** The bodies are plain types with one description for both directions
  (`codec.rs`: `Wire`), grouped by what they belong to (`item_events.rs`, `character_events.rs`,
  `map_events.rs`, `entity_spawner.rs`). `event_dispatch.rs` knows from the round's content which
  type an entity id means. The bridge (`bridge/`) reads and applies the simulation's state; the
  simulation offers plain accessors (`abyssal-sim/src/sim/net/`) and knows nothing of messages.
- **The server compares.** Instead of a call at every place where something changes, `server_watch.rs`
  compares the simulation with what the clients were last told and queues the differences. What
  leaves no state behind (a shot, a pressed button) is noted by the simulation (`NetAction`).
- **A client's simulation knows its role** (`NetRole`): it predicts movement, water and machines and
  leaves decisions to the server (`must_wait`), until it is told (`as_told`).
- **Two sessions** without threads or clocks of their own: `ServerSession` and `ClientSession` take
  the time and, while there is one, the simulation; what their owner has to do (build a round, show
  a message) comes out as events. The round parts are `ServerRound` and `ClientRound`.
- **The host** (`host.rs`): a server is a thread of its own with its own simulation; rounds are built
  on another thread and handed over by move (ADR 0021). The Host Server panel starts one inside the
  game and joins it over UDP like any other player, with a secret that makes them the owner; the
  content is shared, not loaded twice. `abyssal server` runs the same loop without a window. So the
  original's child process is not needed (ARCHITECTURE §12.2 says "the same way": the protocol is).
- **The game** (`crates/abyssal/src/play/online/`): `Link` is the player's place on the server; the
  lobby screens and the game screen take turns with it.

How well it matches is measured, not assumed: `xtask net-decode` reads recordings byte by byte,
`net-round` builds a recorded round and applies its events, `net-play` plays on a live server.

## Consequences

- `abyssal-net` owns the integration (session + serializers), depending on `abyssal-world` +
  `abyssal-sim` per §4; `abyssal-world`/`abyssal-sim` stay free of `abyssal-net`. No dependency cycle
  (the net→world→sim direction is respected; the serializers are net's trait impl'd on sim/world
  types, not sim depending on net).
- Determinism and the single-owner `World` rule (§4, ADR 0021) are preserved: networking never
  touches the `World` off-thread.

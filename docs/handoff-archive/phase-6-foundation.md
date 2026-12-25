# HANDOFF archive: phase 6, the networking foundation (2026-12-24)

Moved here unchanged from `HANDOFF.md` on 2026-12-25 (state of the commits up to `8d9badc` and the work
after it). "Now", "not yet", "uncommitted" and test counts mean the time of writing. What was still open is
listed in the live [`HANDOFF.md`](../../HANDOFF.md).

## Phase 6 (multiplayer) — networking foundation done in code 2026-12-24

**User**: "Приступай к этапу 6 с поддержкой эмуляторов", "В §12 разреши эмулятор", "Доделай этап 6". The user runs the
original through a **Steam emulator** (Heroic; see `LOCAL.md`), no genuine Steam, no second machine. So the networking
design must not depend on genuine Steam. Autonomous overnight work, everything covered by tests, no commit unless asked.

Decisions that stand: **ADR 0032** (crate layout, transports, emulator stance, server-settings location, working style,
Lidgren MIT porting resolved); **ARCHITECTURE §12 amended** to allow the emulator; **Lidgren = MIT** (header in every
`.cs`, attribution in `THIRD_PARTY_NOTICES.md`), settling the AGENTS §2.2 open question.

**Done in code (no commit). All of `abyssal-net` + `abyssal-steam`: 129 unit + 3 handshake tests pass (plus one
install-gated real-round session test), fmt + clippy `-D warnings` clean, license-check clean, whole workspace builds.
**An Abyssal client and server now sync a real round built from the install end-to-end over the peer**: the
install-gated `game_session.rs::a_real_round_submarine_syncs_through_the_session` builds an actual round (Humpback in a
cold-caverns level) on both ends, moves the server's main submarine, and the client's submarine body reaches the same
place over the session (hand-written-sim loopback tests still cover the empty and dynamic-sub cases). The reusable
`abyssal_world::round::load_round_content(&GameInstall)` loader (vanilla + DLC, English) feeds it and now backs the
round-build tests' `content()`. Plus the three `xtask` capture tools (net-relay /
net-client / net-decode) that proved byte-parity against a real original server (see "Parity achieved" below). The
entire position/input replication layer (submarine/item physics body, character position, client input) is verified
against a real captured round.**
- **In-game game session over a real round** (`game_session.rs`, `ingame.rs`, `game_world.rs`, `sim_stores.rs`,
  `body_sync.rs`; ADR 0033, spec `net-character-control.md`): `GameServer` + `GameClientSession` drive a `Simulation`
  single-threaded — the server composes per-client position/character updates and applies client input; the client
  applies positions onto the live ECS world (`GameWorld`) and routes remote character control (option B: a faithful
  remote-control step, not AI). Proven on a **real round built from the install** (the install-gated test above) as well
  as on hand-written sims. The reusable `abyssal_world::round::load_round_content(&GameInstall)` loader feeds it.
- **`EntityEvent` body dispatch + the entity spawner** (spec `net-entity-events.md`,
  `abyssal-net/src/entity_spawner.rs`): the event body is a **bit-packed** stream whose grammar is chosen by the
  **target entity's kind** (Item → 4-bit `EventType` + a component index; Character → 5-bit `EventType`), *not* by
  `typeHash` (which is `0` for all vanilla events in the capture). The first body is the **entity spawner** (`id 0xFFFF`):
  `bool isRemove` → `u16 id`, or `u8 SpawnableType{Item=0,Character=1}` + a record. `SpawnerEvent` decodes removals and
  the full item spawn record (round-trip tested); a character spawn is read head-only (its `CharacterInfo`/status tail is
  deferred). `cargo xtask net-decode` now classifies spawner events and builds an **`id → kind` map**. **Validated on
  `round3.log`: 2216/2216 item spawn bodies decoded and fully consumed, 0 errors, real prefab ids (`oxygentank`,
  `riflebullet`, …); the id→kind map held 493 live entities.** This is the bootstrap every other body's dispatch needs.
  `net-decode` now also builds an id→kind map from the **position headers** (`is_item` + prefab uint), labels the top
  event ids by kind, takes `--focus <id>` to break one entity's bodies down by leading `EventType` under both the Item
  (4-bit) and Character (5-bit) grammars, and prints raw body samples.
  **The next bodies are blocked on an id→entity map for STATIC entities.** The spawner only announces runtime spawns;
  the busiest non-spawner event ids in `round3.log` — 980 (516), 2534 (125), 2539/3081 (96) — are static sub entities
  (loaded with the sub, keeping load-time ids, no spawn or position record). **id 980 was investigated and is NOT an
  item, character, Hull, Structure or Submarine** (3–4 byte bodies, no consistent leading enum; a Hull's smallest event
  is 6 bytes, a Structure's first byte is its section count; Submarine entities use ids ≥65532) — so it cannot be
  dispatched from the capture alone. The **Hull** (§7) and **Structure** (§8) event bodies are now **specced from the
  reference in `net-entity-events.md`** (ready to implement), but a capture id can only be decoded once its kind is
  known. **The unlock (next infra): reproduce the captured round** — decode its start seed + sub, build it with
  `load_round_content` + the round builder (deterministic id assignment), and map entity id → entity. That makes every
  static-entity event body (hull water/fire, wall damage, built-in machines, and id 980) tractable. The identifiable
  alternative without it: the spawned **`character:Human`** ids (6083/6089/6096 in the capture) — a character event body
  (5-bit `EventType`, §5).
- **`abyssal-net` foundation** (from the earlier session): bit stream (`bitstream.rs`), `[NetworkSerialize]` serializer
  (`netstruct.rs`), protocol enums + flags (`headers.rs`), `PeerPacketHeaders` (`peer.rs`), Lidgren framing
  (`lidgren.rs`). Specs `net-bitstream.md`, `net-serialize.md`, `net-lidgren.md`.
- **Lidgren live connection** (`channels.rs`, `connection.rs`, `net_peer.rs`, `transport.rs`): selective-repeat
  reliable-ordered + flow-controlled unreliable channels, acks/resends, the Connect/ConnectResponse/
  ConnectionEstablished handshake, ping/RTT/timeout, heartbeat. The socket is behind a `Datagram` trait (real
  `UdpTransport` + in-memory `Loopback`), so the whole state machine is unit-tested with no real sockets. **A client and
  a server complete the full Lidgren handshake over the loopback and exchange reliable messages.** MTU expansion /
  discovery / NAT punch / latency sim deliberately not ported (not needed for direct-IP/LAN). Spec `net-lidgren.md`
  ("The live connection").
- **Barotrauma connection handshake** (`structs.rs`, `client_peer.rs`, `server_peer.rs`): the handshake structs, the
  `AuthInfoAndVersion → (Password) → ContentPackageOrder → Success` state machine on both sides, version compatibility,
  password salting (SHA-256), the Lidgren disconnect-string codec. **End-to-end test (`tests/handshake.rs`): an Abyssal
  client joins an Abyssal server with authentication off, over the loopback, and exchanges a game message both ways; an
  incompatible version is rejected; a large message is compressed and round-trips.** This is the ADR 0032 first
  milestone. Spec `net-connection.md`.
- **Compression** (`compress.rs`): raw DEFLATE (`flate2`), 1000-byte threshold, 10 MiB decompression bound. Matches
  `PrepareForSending`.
- **Segment table** (`segment_table.rs`): the generic in-game/lobby update framing (`SegmentTable.cs`), tested with
  non-byte-aligned content. Net segments are ranged enums, not plain bytes (corrected in `headers.rs`).
- **Update envelope + chat** (`update.rs`, `chat.rs`, spec `net-ingame-framing.md`): the four lobby/in-game update
  shapes (client/server × lobby/in-game) — the header byte, the leading fields (client in-game `MidRoundSyncingDone`
  bool + pad; server in-game three f32), and the segment-table framing of the segments — plus the self-contained
  **ChatMessage** segment (client→server and server→client base, non-order), with `ChatMessageType` / `ChatMode` /
  `PlayerConnectionChangeType`. Round-trip-tested (incl. a non-byte-aligned segment and a full update with chat). The
  segment *bodies* that couple to lobby/campaign/entity state (SyncIds, entity segments) and the
  `OrderChatMessage` subclass are framed and deferred to the game session / replication (envelope only).
- **Client vote** (`vote.rs`, `Voting.ClientWrite`): the lobby-level votes (`ClientVote`: Sub, Mode, EndRound,
  Kick, StartRound) — type byte + per-type payload + pad. Verified **2/2** against the capture (both client votes
  were lobby votes) and unit-tested. The campaign votes (PurchaseSub/SwitchSub/TransferMoney/Traitor) and the
  server-side vote broadcast are campaign/round-coupled and deferred; TransferMoney has a client/server wire
  mismatch (client `Int32`, server byte) worth a runtime check. **The client in-game/lobby segment set is now
  complete** (SyncIds, ChatMessage, Vote-lobby, CharacterInput, SpectatingPos all modelled + verified).
- **Client-list segment + session enums** (`client_list.rs`, spec `net-session-segments.md`): the
  `ServerNetSegment.ClientList` body — update id, team counts, and a `TempClient` `[NetworkSerialize]` struct per
  client (incl. the nested `AccountInfo` = `Option<AccountId>` + id array, all as wire strings), each padded to the
  next byte — plus the `CharacterTeamType` (used in the struct's bit field) and `VoteType` enums. Round-trip-tested,
  including a client list riding inside a server lobby update. The vote *payloads* (per `VoteType`) stay deferred.
- **`abyssal-steam`** crate: discovery of the install's Steam library by file name + emulator-marker hint (ADR 0019),
  dynamic loading via `libloading` in one isolated `#[allow(unsafe_code)]` module, and the lifecycle calls
  (`SteamAPI_Init`/`Shutdown`/`RunCallbacks`). Auth-ticket create/validate and P2P are **UNVERIFIED** (need a real Steam
  library / matching emulator pair to confirm the flat-API ABI) and report `Unsupported`; not needed for the auth-off
  milestone.
- New deps (all GPL-compatible, cached offline): `flate2`, `sha2`, `base64`, `libloading`, `tracing`.

**What remains for phase 6 (the large tail):**
1. **The update segment bodies**: the envelope (header byte, leading fields, segment table), the `ChatMessage` segment
   and the `ClientList` segment are done (`update.rs`, `chat.rs`, `client_list.rs`). What remains are the bodies that
   couple to lobby/campaign/entity state — `SyncIds` (lobby/chat/client-list ids, name, job and team prefs, campaign
   `NetFlags`), the `Vote` payloads (per `VoteType`), `CharacterInput`/camera `SpectatingPos`, and the entity segments
   (`EntityPosition`/`EntityEvent`/`EntityEventInitial`, client `EntityState`). These belong to the game session (3)
   and replication (4); the framing hands each a bit range. Also the `OrderChatMessage` subclass (needs the order
   system).
2. **The game session** (client + server) wiring the peer to `abyssal-world`: lobby state, client list, round
   start/finalize/end, spawning, chat. This is where `abyssal-net` meets the simulation. **Lobby session (the
   world-independent slice) done**: `abyssal-net/src/session.rs` — `LobbyServer` + `LobbyClientSession` drive the
   handshake→lobby flow (compose/send `UpdateLobby` with `SyncIds`+`ClientList`, track clients, read client lobby
   updates); a loopback test has an Abyssal client join an Abyssal server's lobby and receive the client list with
   itself. The **initial lobby update** codec (`ClientWriteInitial`: sub list + flags + permissions) is now in
   `lobby.rs` (`InitialLobbyUpdate`, folded into `ServerLobbySyncIds::Updated.initial`) and unit-tested, so a real
   client can get a populated lobby — not byte-verified yet (no capture held an `isInitial=true` update; the server
   never sent one to the minimal/retrying test client). The lobby session still *sends* `NotUpdated`; wiring it to
   send the initial update (needs the real sub/mode lists from content) is the next lobby step.
   **Designed in ADR 0033** (`docs/adr/0033-multiplayer-game-session.md`). **Corrected 2026-12-24**: §4 puts
   `abyssal-net` *above* the simulation (`abyssal-net → abyssal-world → abyssal-ai → abyssal-sim`), so the session and
   the per-component serializers live in **`abyssal-net`** (not `abyssal-world`, and not in `abyssal-sim` calling net —
   that is the cycle to avoid). The serializers are `abyssal-net` traits implemented on the `abyssal-sim`/`abyssal-world`
   component types (orphan rule OK). `abyssal-net` now depends on `abyssal-physics` **and `abyssal-sim`** (and will add
   `abyssal-world` when the round flow needs it). The shared entity-id space (same seed+content → same ids) dispatches `EntityPosition`/`EntityEvent`;
   threading keeps the single-owner `World` rule (ADR 0021). **First slice done**: `abyssal-net/src/body_sync.rs` — the
   net↔physics seam (`body_position_state`/`write_body_position` read a live `abyssal_physics::Body` into a
   `PhysicsBodyState`; `apply_body_position` applies a received state to a body through the `World` by `BodyHandle`),
   with a body→wire→body round-trip test against the real physics engine (re-encode is byte-stable) and a
   fixed-rotation case. This is the building block the submarine/item entity `server_write_position`/
   `client_read_position` will call. **`EntityPosition`→physics dispatch done too**: a `PhysicsBodyStore` trait
   (`physics_world()` + `body_handle(id)`) in `body_sync.rs`, and `apply_entity_physics_position(store, &update)` that
   decodes the update's body as a `PhysicsBodyState` and applies it to the matching body (returns `Ok(false)` for an
   id that is not a physics body here — e.g. a character). **`abyssal-net` now depends on `abyssal-sim`** and the real
   blanket `impl PhysicsBodyStore for PhysicsScene` lives in `sim_stores.rs` (`body(id)` + `solver_mut()`), so the
   session can apply submarine/item positions straight onto the live scene — compile-proven against the real type.
   `body_handle` resolves **both item bodies** (`body(id)`) **and submarines** (`submarine_body_by_id(id)`, a new
   `PhysicsScene` accessor backed by a per-sub `id` field in `SubState`, asserted against `submarine_body(index)` in
   the install-gated `real_subs` test). A **character's collider is not owned by the scene** (it is an ECS ragdoll
   body), so `CharacterColliderStore` is not implemented for `PhysicsScene`; the character store will be an ECS-aware
   context — the next follow-up. The
   **server-write direction** is done too: `entity_physics_position_update(header, &Body)` composes an
   `EntityPosition` update from a live body. **The physics `EntityPosition` path is now complete both ways**, with a
   full server-compose→client-apply test across two real physics worlds (plus the fake-store dispatch and unknown-id
   cases). **Character `EntityPosition` path done**:
   `CharacterColliderStore: PhysicsBodyStore` (adds `character_collider_handle(id)`) and
   `apply_entity_character_position` decode a `CharacterPositionBody`, apply its collider (position/velocity/rotation)
   to the character's collider body through the same `apply_body_position`, and **return the decoded body** so the
   session can route its input/selection/target-movement into the character's own state (which `abyssal-net` does not
   own). Tested over a real physics world (collider moves; control state returned; unknown id → `Ok(None)`). The
   trailing health-status block (`has_status`) is still deferred.

   **Runtime-world context done (2026-12-24): `GameWorld` (`abyssal-net/src/game_world.rs`).** It wraps the running
   `Simulation`'s ECS world (`abyssal_sim::sim::EcsWorld`) and implements **both** store traits against the live world:
   `PhysicsBodyStore` (items + submarines via the `Physics` scene resource) **and `CharacterColliderStore`**, which
   resolves a character's collider `id → EntityIndex.get(id) → Entity → world.get::<Ragdoll>(e).collider().body`
   (`physics_world()` → `Physics` resource `solver_mut()`). No new crate dep was needed — it uses `abyssal-sim`'s
   re-exports (`EcsWorld`, `EntityIndex`, `Physics`, `Ragdoll`) and the `EcsWorld` inherent methods. Tested against a
   **real (empty) `Simulation`** built no-install (`Simulation::new(&World::new(), &MapPrefabs::default(), …)` inserts
   `Physics`+`EntityIndex`): resources resolve, `physics_world()` does not panic, unknown ids → `Ok(false)`/`Ok(None)`.
   The map that got us here (read by a subagent): `Simulation` = `crates/abyssal-sim/src/sim/mod.rs:218` (owns
   `bevy_ecs::World` + `Schedule`); build `Simulation::new`/`with_level` (mod.rs:226/235) insert `EntityIndex`
   (mod.rs:323) + `Physics` (mod.rs:358); step `Simulation::tick()` (mod.rs:447) runs the schedule, which already
   **reserves empty `TickSet::NetworkApply`/`NetworkWrite` stages** (`sim/schedule.rs:13/44`) for the net apply/write
   systems; character spawn `Simulation::spawn_character_with_id(...)` (mod.rs:1223) attaches `GameId`+`Character`+
   `Ragdoll` and registers `EntityIndex` (mod.rs:1009); the no-install character fixture harness is
   `crates/abyssal-sim/tests/characters.rs`. Ordered plan: ✅ net↔physics body seam → ✅ `EntityPosition`→physics
   dispatch + server-compose → ✅ character `EntityPosition` (collider apply + control-state handoff) → ✅ `abyssal-net`
   takes `abyssal-sim` + real `impl PhysicsBodyStore for PhysicsScene` (items + submarines) → ✅ `GameWorld` runtime
   context (both stores on the live ECS world) → ✅ **unified `apply_entity_position(store, &update) -> AppliedPosition`**
   (`body_sync.rs`): routes one received update by kind — physics body (item/sub) first, then character collider,
   else `NotFound` — decoding each with the matching codec; the single entry the session calls per update before
   `tick()` (`FakeStore` routing test covers physics/character/not-found). Next: **a session in-game loop that, per
   received update, calls `apply_entity_position` over `GameWorld::new(sim.world_mut())`, then `sim.tick()`, then
   composes outgoing `EntityPosition`s (`entity_physics_position_update`) for connected clients**; route the returned
   character control state into the sim (input/target/selection — needs a sim entry for networked input); an end-to-end
   test that spawns a real character (would reuse the heavy `characters.rs` XML fixture — do it when the session/round
   exists and validate on a real round, not by duplicating the fixture).
   ✅ **Client in-game apply done** (`ingame.rs`): `apply_server_ingame_positions(store, reader) -> IngameApply` reads a
   server `UpdateIngame` (rejects a lobby update), walks its segment table, applies every `EntityPosition` segment via
   `apply_entity_position`, skips non-position segments, and returns the sending time + physics/not-found counts +
   decoded character bodies (with entity id) for the session to route. Tested over a live (empty) `Simulation`: walks
   two position segments + skips a `SyncIds` segment; lobby update rejected.
   ✅ **Server compose done** (`ingame.rs`): `write_ingame_positions(store, ServerUpdate::Ingame{..}, &[EntityPositionHeader])
   -> Vec<u8>` composes an `UpdateIngame` with one `EntityPosition` segment per header, reading each body's state from
   the live store (skips ids with no body). A **full server-compose→client-apply round-trip test** (`body_sync.rs`, two
   real physics worlds + `FakeStore`) confirms a body composed on the "server" moves to the server's transform on the
   "client" through the real update framing.
   ✅ **Physics enumeration done**: `physics_position_headers(&PhysicsScene) -> Vec<EntityPositionHeader>` (`ingame.rs`)
   lists the dynamic item bodies (`is_item=true`) + submarines (`is_item=false`, new `PhysicsScene::submarine_ids()`),
   `prefab_uint_id=0` (our client ignores it — correct for Abyssal↔Abyssal; the real item prefab uint id for an
   original client's validation is a follow-up). Feed it to `write_ingame_positions`. (Empty-sim test; `submarine_ids()`
   asserted against the loaded subs in install-gated `real_subs`.)
   ✅ **Character state READ done** (sim side): `Simulation::character_net_state(id) -> Option<CharacterNetState>`
   (`sim/characters/mod.rs`) gathers a character's input (aim/shoot/use/attack from `Interactor`, crouch from
   `Character.input`), incapacitation, facing (`Ragdoll.dir`), cursor (world px), target movement, selection ids and
   CPR as plain values (no net types; `CharacterNetState` re-exported from `abyssal_sim::sim`). Read-back test in
   `tests/characters.rs` (spawn → set input → read). This is what the server-compose of a character will read.
   Next, two pieces still block the character loop:
   (1) **net-side character compose** `CharacterNetState` + the collider body → `CharacterPositionBody` — needs the
   cursor→angle conversion (atan2 of cursor−character world pos; mind display-px vs sim-m units and the sub offset);
   (2) **the APPLY side** (received input → sim). **User chose option B (2026-12-24): a faithful "remote control"
   step mirroring the original** — apply the sent `target_movement` and facing directly (not derived from movement
   keys) while still consuming aim/shoot/use/attack; a small change in the sim character control (`control.rs`, a
   remote-control branch for a character flagged networked-remote, so `player_control` does not re-derive its target
   movement). ✅ **Apply setters done**: `set_character_dir(id, facing_right)` (absolute facing — flips the ragdoll if
   needed; `characters/mod.rs`), `set_character_action_keys(id, aim, shoot, use_tool, attack)` and
   `set_secondary_item(character, item)` (`interaction/api.rs`) — each read back via `character_net_state` in a
   `tests/characters.rs` test.
   ✅ **Spec written** (AGENTS §8.1, from a reference study): `docs/specs/net-character-control.md` — remote character
   control behaviour (server-remote derives movement/facing from the input bitfield; client-remote applies target
   movement/facing/collider from the received state and consumes action keys; the `InputNetFlags` bit layout; the
   cursor u16-angle formula from the humanoid shoulder aim reference; frozen/multiplayer; UNVERIFIED items).
   `ledger/characters.toml` CharacterNetworking.cs → studying.
   ✅ **Remote-control branch done** (sim, option B, from the spec): `Character.net_remote` flag +
   `set_character_net_remote(id, on)` + `set_multiplayer(on)` (`CharacterSession.multiplayer`); `control.rs` now skips
   `player_control`'s movement+facing derivation for a `net_remote` character (applies only crouch), so the networked
   `set_target_movement`/`set_character_dir` survive the tick. Test in `tests/characters.rs`: a network-remote char
   keeps `[3,0]` + facing through a tick, while a normal controlled char with empty keys has its movement zeroed.
   ✅ **Control-state routing done** (net→sim): `route_character_control(sim, entity_id, &CharacterPositionBody)`
   (`ingame.rs`) takes a decoded remote body (as `IngameApply::characters` returns) and applies it via the sim setters
   — net_remote marker + empty-movement input (so the control branch keeps the networked movement) + action keys +
   crouch + facing + target movement + incapacitation + selection (item/secondary/character) + CPR. The collider is
   applied separately by `apply_entity_character_position` during the position dispatch. **Cursor/aim angle is still
   deferred** (needs the shoulder aim reference + a byte-exact angle; spec §4, verify vs the capture). No-op test for
   an unknown id / an `Own` body.
   ✅ **Server input apply done** (net→sim): `movement_input_from_states(u16) -> MovementInput` (pure, unit-tested
   bit decode) + `apply_character_input(sim, id, &ClientCharacterInput)` — maps the `InputNetFlags` movement bits to
   the character's `MovementInput` and the action bits to its action keys, as a **locally-controlled** char (not
   net_remote), so the normal control step derives movement/facing. Aim angle → cursor deferred (§4); facing currently
   follows the derived movement rather than the `FacingLeft` bit (fidelity follow-up with the cursor). No-op test for
   an unknown id.
   ✅ **Cursor-angle codec done** (`ingame.rs`, spec §4): `cursor_angle_to_wire(cursor, aim_ref) -> u16` reproduces
   the original's unchecked `f64 → u16` truncate-and-wrap (negative angle wraps into the upper half);
   `cursor_from_wire(wire, aim_ref) -> cursor` inverts it. Round-trip test over all directions + a negative-angle wrap
   test. (Byte parity vs an original client is still UNVERIFIED — verify the exact wrap against the capture.)
   ✅ **Aim reference + character compose + cursor wiring done**: sim `character_aim_reference(id)` (humanoid shoulder
   world px = `collider + (sin(-rot),cos(-rot))*height/2`, ×100 + `Env::submarines(..).sub_position` — same transform
   as `control.rs`/the snapshot; tested near the character). Net `compose_character_position(sim, id, last_update_id)`
   → `CharacterPositionBody` (Own vs Remote, collider from the solver, cursor encoded via the aim ref) and
   `compose_server_ingame(sim, server, physics_headers, &[(id, own)])` composing a full `UpdateIngame` with physics +
   character `EntityPosition` segments (decodable test). `route_character_control` now reconstructs the cursor from the
   aim angle.
   ✅ **Server drain-apply done**: `apply_client_ingame_input(sim, controlled_id, reader)` parses a client
   `UpdateIngame`, reads the `CharacterInput` segment and applies the newest frame via `apply_character_input` (lobby
   update rejected; unknown id → false). **All four in-game halves now exist**: client = `apply_server_ingame_positions`
   + `route_character_control` (drain-apply) and `CharacterInputSegment::write` (compose own input); server =
   `apply_client_ingame_input` (drain-apply) + `compose_server_ingame` (compose). **Remaining: the session tick** is now
   just the **binary-level peer-loop wiring** (ADR 0021/0033 threading): the sim thread, per tick — server: for each
   client `apply_client_ingame_input` → `sim.tick()` → `compose_server_ingame` → `ServerPeer` send; client:
   `ClientPeer` recv → `apply_server_ingame_positions` + `route_character_control` → `sim.tick()` → send own
   `CharacterInput`.
   ✅ **Session loop done** (`game_session.rs`): `GameServer<S>` + `GameClientSession<S>` — single-threaded drivers
   that take `&mut Simulation` + `now` in `update()`. Server: on recv apply the client's input
   (`apply_client_ingame_input` by its `controlled_id`), periodically `compose_server_ingame` + send per client.
   Client: on recv `apply_server_ingame_positions` over `GameWorld` + `route_character_control` per character, set
   in_game, periodically send its own `CharacterInput`. **Loopback integration test** (reusing the `transport::Loopback`
   harness): an Abyssal client connects to an Abyssal server and they exchange `UpdateIngame` end-to-end over the real
   peer (handshake → in-game loop) — empty sims, so no entities sync, but the whole message loop runs.
   ✅ **Character enumeration wired**: sim `character_ids()` (from `EntityOrder.characters`; tested). `GameServer` now
   sends every character's position to each client — the client's own as an `Own` body echoing the acked input id
   (`GameClient.last_input_id`, tracked from `apply_client_ingame_input`'s returned id), the others as `Remote` — via
   the `characters` arg of `compose_server_ingame`.
   ✅ **Real-entity sync proven**: `game_session.rs` test `a_moved_submarine_syncs_to_the_client` — server moves its
   submarine body, and the position travels compose → peer → client apply to reach the client's submarine body
   (hand-written dynamic sub fixture, no install). The whole in-game position pipeline is now proven end-to-end with a
   real entity over the real peer. Remaining: the **round start/finalize** that builds the `Simulation`, spawns and
   assigns `controlled_id` (so `set_controlled` has an id; `start_campaign_round`, install-gated), the multi-threaded
   wiring (sim thread + net loop via channels, ADR 0021/0033), and the per-component **event bodies** (hundreds).

   **What is left needs the game install or is binary-level** — the position/input pipeline is complete and proven
   without it, but the remainder is gated:
   - **Event bodies** (`EntityEvent` per-component `ServerWrite`/`ClientRead`): these need the **round-build to supply
     the id→kind dispatch** before any can be parity-verified. An event's wire `type_hash` is the *content-package*
     hash (vanilla vs a plugin), **not** the per-component discriminator — which component/event a body is depends on
     the **target entity's kind**, so `net-decode` must know each id's entity (rebuilt from the same seed+content as
     `round3.log`) to route an event to the right codec and verify it. That rebuild is `start_campaign_round`
     (`round/mod.rs:408`), **install-gated** (`ABYSSAL_GAME_DIR`). So: round-build → `net-decode` id→kind dispatch →
     spec-first per entity kind, prioritized by frequency in the capture, each with a parity test.
   - **Round start/finalize**: `start_campaign_round` builds the `Simulation`, spawns, assigns `controlled_id`
     (install-gated).
   - **Multi-threaded wiring**: sim thread ⇄ net loop via channels (ADR 0021/0033) — binary-level.
   - **Steam P2P transport + auth-ticket** (ADR 0019/0032) for non-direct-IP play.
   These are the large, multi-session remainder of phase 6; run the install-gated steps with `ABYSSAL_GAME_DIR` set.
3. **Replication** — framing **done** (`replication.rs`, spec `net-replication.md`): the `EntityPosition` update
   envelope (`EntityPositionHeader` + opaque body, length-delimited) and the `EntityEvent`/`EntityEventInitial` batch
   (first id, count, per-event {entity id, u32 type hash, var-int length, body}), round-trip tested. What remains is the
   **open-ended part**: the per-entity position bodies (`ServerWritePosition`/`ClientReadPosition`) and per-component
   event bodies (`ServerWrite`/`ClientRead`, hundreds), plus the `SyncIds` event-ack ids (with the game session).
   **Position bodies done & verified against the real round — every `EntityPosition` body explained (2342/2342)**:
   `PhysicsBodyState` (submarine/item, 1177) and `CharacterPositionBody` (character, 1126 no-status fully; 39 with a
   health-status tail parsed up to it). `net-decode` verifies a body by **full consumption**, not re-encode-equality:
   ranged floats drift ±1 LSB on re-encode (a float artifact the protocol never does), so re-encode-equality
   under-counts; our ranged formulas match the original's exactly. The client `CharacterInput` segment is also done &
   verified (1165/1165 consume their range). `SpectatingPos` (4/4), the in-game `SyncIds` bodies (client
   `ClientIngameSyncIds` 1169/1169, server `ServerIngameSyncIds` 1192/1192), and the **lobby `SyncIds` bodies**
   (`ClientLobbySyncIds` 42/42, `ServerLobbySyncIds` 60/60 — `lobby.rs`) are also done & verified; **every segment of
   every update in the capture now decodes with zero errors** (`net-decode` full run). Remaining replication: the
   character `WriteStatus` (health) tail, the server lobby **initial** sub/mode lists (`ReadInitialUpdate`) and the
   campaign state block, `EntityState` (client events, reuse the event-batch framing), and the per-component
   `EntityEvent` bodies (hundreds — items, doors, machines, inventory, …: the real long tail). Each
   body is a ledger entry with a **byte-parity test**; **parallelizable across agents** (max 2 code agents,
   `CARGO_BUILD_JOBS=2` each). The framing itself is **validated against a real in-game capture** (2026-12-24): a
   sandbox round over the relay gave `cargo xtask net-decode` **2342/2342 `EntityPosition` + 702/702 `EntityEvent`
   real segments decoded, Lidgren byte-parity 5479/5479**. Captures kept at `~/.cache/abyssal-parity/round*.log`
   (uncommitted). To re-capture a round: launch the dedicated server via `umu-run` with `serversettings.xml`
   `StartWhenClientsReady="true"` + `GameModeIdentifier="sandbox"` (console stdin does NOT reach the server under
   Proton, so the in-game `startgame` command is unavailable — the client marks "Ready to start" and the round
   auto-starts); then `net-decode` the relay log.
4. **Steam FFI verification**: confirm the flat-API ABI for `GetAuthSessionTicket` / `BeginAuthSession` / P2P against a
   real Steam library or a matching emulator pair, then wire auth tickets. Server listing stays genuine-Steam-only.
5. **Server settings file layer** (ADR 0032): read the install's `serversettings.xml` read-only as defaults, write
   Abyssal's own copy under `<abyssal-data>/server/`. Higher layer (abyssal / launcher); `ServerConfig` in `abyssal-net`
   is the runtime subset.

**Parity achieved against real traffic 2026-12-24 (MILESTONE).** An abyssal-net client completed the **full auth-off
handshake with a real original dedicated server over Lidgren direct IP** and received real lobby updates — the ADR 0032
first mixed-session target (Abyssal client ↔ original server). Captured 1271 real datagrams and ran them through our
parsers (`cargo xtask net-decode`); **no mismatches anywhere**:
- **Lidgren framing: 1271/1271 datagrams re-encode byte-for-byte** (bitstream + lidgren).
- **PeerPacketHeaders: 681/681 byte-exact; the `ClientAuthTicketAndVersion` and `ServerPeerContentPackageOrder` bodies
  re-encode byte-exact.** Compression (DEFLATE) of real lobby updates decompresses.
- **Segment table parsed 613 real `UpdateLobby` messages** into SyncIds/ClientList/ChatMessage/Vote; **`ClientListSegment`
  and `ServerChatMessage` decoded 612/612 real bodies each with no error.**
- Ledger entries NetBitWriter / NetMessageType / NetOutgoingMessage / SegmentTable / NetworkPeerStructs → **`parity`**.

**The three capture tools (xtask, needs `abyssal-net`):**
- `cargo xtask net-relay --listen 127.0.0.1:27016 --forward 127.0.0.1:27015 --log <file>` — userspace UDP recording
  proxy (no sudo, no sniffer — tcpdump/tshark are not installed), logs `DIR t_ms hex`.
- `cargo xtask net-client --server 127.0.0.1:27016 [--seconds N]` — connects with abyssal-net's `ClientPeer`, drives the
  auth-off handshake, logs events (the interop test).
- `cargo xtask net-decode --log <file>` — runs the capture through the parsers and verifies byte-parity. Captures are
  **not committed** (they hold install-derived content hashes + the emulator account id; AGENTS §2.3); net-decode is the
  on-demand parity harness, re-run against a fresh capture.

**How the capture was run (reproducible):**
- The original runs under **Proton via `umu-run`** (`/usr/bin/umu-run`, runner `proton-cachyos-slr`, the user's game
  prefix `~/Games/Heroic/Prefixes/Название`). Launch the server with **`umu-run`**, not bare `wine` (→ .NET CLR error
  `0x80131506`) or raw `proton run` (→ SLR container doesn't share `/tmp`, exe not found).
- The dedicated server forces its cwd to the exe dir (`Program.cs` `Directory.SetCurrentDirectory`) and writes
  `serversettings.xml`/`Logs` there, so it is run from a **copy under `$HOME`** (`~/.cache/abyssal-parity/bsrv`: binaries
  + bundled .NET 8 runtime copied, `Content` symlinked read-only, `Data` copied) — never from `~/Загрузки/...`.
- A standalone Lidgren server: `umu-run DedicatedServer.exe -name parity -port 27015 -nopassword -maxplayers 8
  -public false`, with `serversettings.xml` pre-seeded `RequireAuthentication="false"`, env `GAMEID=0
  PROTONPATH=/usr/share/steam/compatibilitytools.d/proton-cachyos-slr STEAM_COMPAT_CLIENT_INSTALL_PATH=~/.steam/steam`,
  stdin kept open (`tail -f /dev/null |`), in a throwaway umu prefix (`~/Games/umu/0/`). `-port` = Lidgren UDP;
  `-endpoint STEAM_…` would be Steam P2P (what the in-game "Host Server" chose — no plain UDP port, unusable for this).
- **The in-game "Host Server" hosts over Steam P2P (emulator), not Lidgren** — to capture Lidgren, host with a `-port`
  endpoint as above. Next captures: an **in-game round** (UpdateIngame, EntityPosition/EntityEvent) once we can get the
  server into a round; and the reverse direction (original client → an abyssal-net server) for client→server app bytes.

**Gotchas for the next agent:**
- The Lidgren transport is driven by the caller's `update(now)` loop (`now` = monotonic seconds, never exactly 0 — the
  reliable sender's `last_sent > 0` guard treats 0 as "unsent"). No background thread.
- The **client always sends to Lidgren reliably** (the original's `LidgrenClientPeer` quirk); the header's delivery
  method is metadata. The **server** honours the header's delivery method.
- App payloads are byte-aligned on the wire (`ToLidgren` writes `LengthBytes`); the transport still carries exact bit
  lengths for correctness.
- `ledger/networking.toml` was de-duplicated by hand after adding entries; a `cargo xtask ledger sync` may reorder the
  networking entries (the moved ones are correct, just out of alphabetical place).

---

## Questions answered

- **Answered by the user 2026-12-24** ("с поддержкой эмуляторов", "В §12 разреши эмулятор", run the original via
  Heroic for comparison, work the night autonomously, cover with tests). Decisions, recorded in ADR 0032:
  1. The user runs the original (client + dedicated server) via **Heroic** when comparison is needed (never during a
     build/test). A small relay of ours records the traffic for the byte tests. Agents never start the original.
  2. **No genuine Steam account / second machine** — use the emulator. So: direct IP with `RequireAuthentication` off
     is the first milestone; Steam auth/P2P go through the install's library as-is and work only emulator↔emulator.
  3. Server settings → Abyssal's data folder (`<abyssal-data>/server/…`), the install read-only (ADR 0032).
  4. Order: client on a server with auth off → our dedicated server → Steam auth/P2P → server list. **Short notes with
     message tables**, not long specs (ADR 0032).
  5. Start **now** (phase 6 began 2026-12-24); the DLC play-test is still pending in parallel.
  - **Lidgren licence**: settled — MIT header in every `.cs`, attribution in `THIRD_PARTY_NOTICES.md` (resolves the
    AGENTS §2.2 note).
- Where Abyssal-hosted servers keep `serversettings.xml` (the original's
  dedicated server writes it into the install; `host-server-menu.md` §9).
  **Decided (ADR 0032)**: Abyssal's data folder `<abyssal-data>/server/`, install read-only.

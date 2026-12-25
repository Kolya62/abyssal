// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client side of the in-game loop: applying a received server `UpdateIngame` to the live world
//! (ADR 0033).
//!
//! A server in-game update is a header + leading fields + a segment table; its `EntityPosition`
//! segments each carry one [`EntityPositionUpdate`]. [`apply_server_ingame_positions`] walks the
//! table and applies every `EntityPosition` to the live world through a store (a
//! [`GameWorld`](crate::GameWorld) in the running client), routing each by entity kind. Other
//! segments (`SyncIds`, `ChatMessage`, entity events) are handled elsewhere and skipped here.

use crate::bitstream::{BitReader, BitWriter};
use crate::body_sync::{
    AppliedPosition, CharacterColliderStore, PhysicsBodyStore, apply_entity_position,
    entity_physics_position_update,
};
use crate::error::{NetError, NetResult};
use crate::headers::{ClientNetSegment, ServerNetSegment};
use crate::replication::{
    CharacterInputSegment, CharacterInputState, CharacterPositionBody, CharacterSelection,
    ClientCharacterInput, EntityPositionHeader, EntityPositionUpdate, NULL_ENTITY_ID,
};
use crate::segment_table::read_segment_table;
use crate::update::{
    ClientUpdate, ServerUpdate, read_client_update, read_server_update, write_server_update,
};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::{EntityId, PhysicsScene, Simulation};

/// What applying a server in-game update's positions did.
#[derive(Debug, Default, PartialEq)]
pub struct IngameApply {
    /// The server's send time from the update header (for interpolation offset).
    pub sending_time: f32,
    /// Number of physics bodies (items / submarines) updated.
    pub physics: u32,
    /// Entity ids that were not a positioned body in the store (unknown / not yet spawned).
    pub not_found: u32,
    /// Decoded character position bodies with their entity id, for the session to route the
    /// input / selection / target-movement into each character's own state.
    pub characters: Vec<(u16, CharacterPositionBody)>,
}

/// Applies every `EntityPosition` segment of a received server `UpdateIngame` to the live world.
///
/// `reader` must be positioned at the update's header byte. The update must be an in-game update
/// (a lobby update is rejected as [`NetError::Malformed`]). Each `EntityPosition` segment is decoded
/// and dispatched by entity kind through [`apply_entity_position`]; non-position segments are left
/// for their own handlers. Returns a per-kind summary and the decoded character bodies to route.
pub fn apply_server_ingame_positions<S: CharacterColliderStore>(
    store: &mut S,
    reader: &mut BitReader,
) -> NetResult<IngameApply> {
    let ServerUpdate::Ingame { sending_time, .. } = read_server_update(reader)? else {
        return Err(NetError::Malformed(
            "expected an in-game update, got a lobby update".to_owned(),
        ));
    };
    let entries = read_segment_table::<ServerNetSegment>(reader)?;
    let mut applied = IngameApply {
        sending_time,
        ..IngameApply::default()
    };
    for entry in &entries {
        if entry.id != ServerNetSegment::EntityPosition {
            continue;
        }
        reader.set_bit_position(entry.start_bit);
        let update = EntityPositionUpdate::read(reader)?;
        match apply_entity_position(store, &update)? {
            AppliedPosition::PhysicsBody => applied.physics += 1,
            AppliedPosition::Character(body) => {
                applied.characters.push((update.header.entity_id, *body));
            }
            AppliedPosition::NotFound => applied.not_found += 1,
        }
    }
    Ok(applied)
}

/// Composes a server `UpdateIngame` carrying one `EntityPosition` segment for each entity whose
/// header is given, reading each body's current state from the live `store` (the server-write side,
/// counterpart to [`apply_server_ingame_positions`]). An id with no physics body in the store is
/// skipped. `server` must be a [`ServerUpdate::Ingame`]; the caller chooses which entities are due
/// an update and builds their headers (`is_item`, prefab id, entity id) — enumerating them from the
/// simulation is a separate concern. Returns the full message bytes (header + segment table).
pub fn write_ingame_positions<S: PhysicsBodyStore>(
    store: &mut S,
    server: ServerUpdate,
    headers: &[EntityPositionHeader],
) -> Vec<u8> {
    let mut w = BitWriter::new();
    let mut table = write_server_update(&mut w, server);
    for header in headers {
        let Some(handle) = store.body_handle(header.entity_id) else {
            continue;
        };
        let Some(update) = store
            .physics_world()
            .body(handle)
            .map(|body| entity_physics_position_update(*header, body))
        else {
            continue;
        };
        table.start_new_segment(&w, ServerNetSegment::EntityPosition);
        update.write(&mut w);
    }
    table.finish(&mut w);
    w.finish()
}

/// Routes a decoded remote character's control state (from [`IngameApply::characters`]) into the
/// live simulation: marks the character network-remote and applies its action keys, crouch, facing,
/// target movement, selection, CPR and incapacitation through the sim setters, so the control step
/// keeps the networked movement/facing (`net-character-control.md` §6). The collider was already
/// applied when the position was dispatched (`apply_entity_character_position`).
///
/// Only a `Remote` body carries another character's input; an `Own` body (the recipient's own
/// character) routes nothing here and returns `false`, as does an unknown character id.
///
/// The cursor / aim angle is **not applied yet**: it needs the character's aim reference (the
/// humanoid shoulder) and a byte-exact angle decode — `net-character-control.md` §4, to be done with
/// capture verification.
pub fn route_character_control(
    sim: &mut Simulation,
    entity_id: u16,
    body: &CharacterPositionBody,
) -> bool {
    let CharacterInputState::Remote {
        aiming,
        shoot,
        use_tool,
        crouch_or_reverse,
        attack,
        incapacitated,
        facing_right,
        cursor_angle,
    } = body.input
    else {
        return false;
    };
    let id = EntityId(entity_id);
    // Mark remote with an empty-movement input so the control step takes the remote branch (which
    // keeps the networked target movement / facing) and the interaction stage still runs; crouch
    // rides in the movement input.
    if !sim.set_character_input(
        id,
        Some(MovementInput {
            crouch: crouch_or_reverse,
            ..MovementInput::default()
        }),
    ) {
        return false;
    }
    sim.set_character_net_remote(id, true);
    sim.set_character_action_keys(id, aiming, shoot, use_tool, attack);
    sim.set_character_dir(id, facing_right);
    sim.set_character_incapacitated(id, incapacitated);
    sim.set_target_movement(id, body.target_movement);
    // Reconstruct the cursor from the sent aim angle, measured from the character's aim reference
    // (the collider is already applied, so the reference reflects the new pose; spec §4).
    if let Some(aim_ref) = sim.character_aim_reference(id) {
        sim.set_character_cursor(id, Some(cursor_from_wire(cursor_angle, aim_ref)));
    }
    if let Some(sel) = &body.selection {
        let id_opt = |raw: u16| (raw != NULL_ENTITY_ID).then_some(EntityId(raw));
        sim.select_item(id, id_opt(sel.item_id));
        sim.set_secondary_item(id, id_opt(sel.secondary_item_id));
        sim.set_selected_character(id, id_opt(sel.character_id));
        if let Some(cpr) = sel.cpr {
            sim.set_cpr(id, cpr);
        }
    }
    true
}

/// Encodes a cursor direction as the wire `u16` aim angle (`net-character-control.md` §4): the angle
/// from the aim reference to the cursor (both in the same world-pixel frame), as a fraction of a
/// full turn. Reproduces the original's unchecked `f64 → u16` conversion — truncate toward zero,
/// then take the low 16 bits — so a negative angle wraps into `0..=65535`.
#[must_use]
pub fn cursor_angle_to_wire(cursor: [f32; 2], aim_ref: [f32; 2]) -> u16 {
    let dx = f64::from(cursor[0] - aim_ref[0]);
    let dy = f64::from(cursor[1] - aim_ref[1]);
    let scaled = 65535.0 * dy.atan2(dx) / std::f64::consts::TAU;
    // `as i32` truncates toward zero; `as u16` keeps the low 16 bits (matches C#'s unchecked cast).
    (scaled as i32) as u16
}

/// Decodes a wire aim angle back to a cursor world position, 500 px from `aim_ref` along the angle
/// (the inverse of [`cursor_angle_to_wire`], up to the `u16` quantization).
#[must_use]
pub fn cursor_from_wire(wire: u16, aim_ref: [f32; 2]) -> [f32; 2] {
    let angle = f64::from(wire) / 65535.0 * std::f64::consts::TAU;
    [
        aim_ref[0] + (angle.cos() as f32) * 500.0,
        aim_ref[1] + (angle.sin() as f32) * 500.0,
    ]
}

/// `InputNetFlags` bits carried in a client's character input (data-format fact;
/// `net-character-control.md` §3).
pub(crate) mod input_flags {
    pub const LEFT: u16 = 0x1;
    pub const RIGHT: u16 = 0x2;
    pub const UP: u16 = 0x4;
    pub const DOWN: u16 = 0x8;
    pub const FACING_LEFT: u16 = 0x10;
    pub const RUN: u16 = 0x20;
    pub const CROUCH: u16 = 0x40;
    pub const SELECT: u16 = 0x80;
    pub const USE: u16 = 0x100;
    pub const AIM: u16 = 0x200;
    pub const ATTACK: u16 = 0x400;
    pub const RAGDOLL: u16 = 0x800;
    pub const HEALTH: u16 = 0x1000;
    pub const GRAB: u16 = 0x2000;
    pub const DESELECT: u16 = 0x4000;
    pub const SHOOT: u16 = 0x8000;
}

/// Decodes the movement half of an `InputNetFlags` bit set into a [`MovementInput`] (left/right/up/
/// down/run/crouch/ragdoll). The action keys (aim/shoot/use/attack) are applied separately.
#[must_use]
pub fn movement_input_from_states(states: u16) -> MovementInput {
    use input_flags::*;
    MovementInput {
        left: states & LEFT != 0,
        right: states & RIGHT != 0,
        up: states & UP != 0,
        down: states & DOWN != 0,
        run: states & RUN != 0,
        crouch: states & CROUCH != 0,
        ragdoll: states & RAGDOLL != 0,
    }
}

/// Applies a client's received `CharacterInput` to its character **on the server** (the authoritative
/// side): the movement bits become the character's [`MovementInput`] and the action bits its action
/// keys, so the normal control step **derives** the target movement and facing from them
/// (`net-character-control.md` §2) — this is a locally-controlled character, not `net_remote`.
/// Returns `false` for an unknown character id.
///
/// The aim angle is **not applied yet** (cursor reconstruction needs the aim reference; §4). Facing
/// currently follows the derived movement/cursor rather than the `FacingLeft` bit — a fidelity
/// follow-up once the cursor is wired.
pub fn apply_character_input(
    sim: &mut Simulation,
    entity_id: u16,
    input: &ClientCharacterInput,
) -> bool {
    use input_flags::*;
    let id = EntityId(entity_id);
    if !sim.set_character_input(id, Some(movement_input_from_states(input.states))) {
        return false;
    }
    sim.set_character_action_keys(
        id,
        input.states & AIM != 0,
        input.states & SHOOT != 0,
        input.states & USE != 0,
        input.states & ATTACK != 0,
    );
    true
}

/// Applies a received client `UpdateIngame` to the character the client controls, **on the server**:
/// reads the `CharacterInput` segment and applies the newest input frame via
/// [`apply_character_input`] (so the normal control step derives the character's movement). The
/// reader must be at the client update's header byte; a lobby update is rejected. Returns
/// `Some(last_network_update_id)` — the id the client stamped on its input stream, which the server
/// echoes back in the `Own` position body for reconciliation — or `None` when there is no
/// `CharacterInput` segment. The newest frame is applied to the character when its id is known.
///
/// Older queued frames (the original applies them for catch-up) are ignored for now — only the
/// newest is applied each tick.
pub fn apply_client_ingame_input(
    sim: &mut Simulation,
    controlled_id: u16,
    reader: &mut BitReader,
) -> NetResult<Option<u16>> {
    let ClientUpdate::Ingame { .. } = read_client_update(reader)? else {
        return Err(NetError::Malformed(
            "expected an in-game client update, got a lobby update".to_owned(),
        ));
    };
    let entries = read_segment_table::<ClientNetSegment>(reader)?;
    for entry in &entries {
        if entry.id != ClientNetSegment::CharacterInput {
            continue;
        }
        reader.set_bit_position(entry.start_bit);
        let segment = CharacterInputSegment::read(reader)?;
        // The frames are newest-first; apply the latest.
        if let Some(newest) = segment.inputs.first() {
            apply_character_input(sim, controlled_id, newest);
        }
        return Ok(Some(segment.last_network_update_id));
    }
    Ok(None)
}

/// Composes an outgoing `CharacterPositionBody` for a character from the live simulation (the
/// server-write side of the character position, `net-character-control.md`). Reads the control state
/// (`character_net_state`), the collider body (position/velocity/rotation) and the aim reference, and
/// builds an `Own` body (just the acknowledged input id) when `last_update_id` is given — i.e. the
/// recipient's own character — or a `Remote` body (the full input, with the cursor encoded as an
/// angle) otherwise. `None` for an unknown character or one without a collider body.
pub fn compose_character_position(
    sim: &Simulation,
    entity_id: u16,
    last_update_id: Option<u16>,
) -> Option<CharacterPositionBody> {
    let id = EntityId(entity_id);
    let state = sim.character_net_state(id)?;
    let aim_ref = sim.character_aim_reference(id);
    let (handle, ignore_platforms) = {
        let (_, rd) = sim.character(id)?;
        (rd.collider()?.body, rd.ignore_platforms)
    };
    let (sim_position, linear_velocity, rotation, angular_velocity) = {
        let body = sim.physics().solver().body(handle)?;
        (
            [body.position().x, body.position().y],
            [body.linear_velocity().x, body.linear_velocity().y],
            body.angle(),
            body.angular_velocity(),
        )
    };
    let input = match last_update_id {
        Some(last_update_id) => CharacterInputState::Own { last_update_id },
        None => CharacterInputState::Remote {
            aiming: state.aim,
            shoot: state.shoot,
            use_tool: state.use_tool,
            crouch_or_reverse: state.crouch,
            attack: state.attack,
            cursor_angle: match (state.cursor, aim_ref) {
                (Some(cursor), Some(aim_ref)) => cursor_angle_to_wire(cursor, aim_ref),
                _ => 0,
            },
            incapacitated: state.incapacitated,
            facing_right: state.facing_right,
        },
    };
    let selection = (state.selected_item.is_some()
        || state.selected_character.is_some()
        || state.secondary_item.is_some())
    .then(|| {
        let raw = |e: Option<EntityId>| e.map_or(NULL_ENTITY_ID, |e| e.0);
        CharacterSelection {
            character_id: raw(state.selected_character),
            item_id: raw(state.selected_item),
            secondary_item_id: raw(state.secondary_item),
            // CPR is meaningful only when a character is selected.
            cpr: state.selected_character.is_some().then_some(state.cpr),
        }
    });
    Some(CharacterPositionBody {
        input,
        selection,
        sim_position,
        linear_velocity,
        target_movement: state.target_movement,
        collider_rotation: Some((rotation, angular_velocity)),
        ignore_platforms,
        has_status: false,
    })
}

/// Composes a full server `UpdateIngame` carrying the physics bodies (`physics_headers`, read from
/// the live `PhysicsScene`) and the characters (`(entity_id, last_update_id)` pairs — `Some` id for
/// the client that owns the character, `None` for everyone else), each as an `EntityPosition`
/// segment. The counterpart the client decodes with [`apply_server_ingame_positions`].
pub fn compose_server_ingame(
    sim: &Simulation,
    server: ServerUpdate,
    physics_headers: &[EntityPositionHeader],
    characters: &[(u16, Option<u16>)],
) -> Vec<u8> {
    let mut w = BitWriter::new();
    let mut table = write_server_update(&mut w, server);
    let scene = sim.physics();
    for header in physics_headers {
        let id = EntityId(header.entity_id);
        let Some(handle) = scene.body(id).or_else(|| scene.submarine_body_by_id(id)) else {
            continue;
        };
        let Some(update) = scene
            .solver()
            .body(handle)
            .map(|body| entity_physics_position_update(*header, body))
        else {
            continue;
        };
        table.start_new_segment(&w, ServerNetSegment::EntityPosition);
        update.write(&mut w);
    }
    for &(entity_id, last_update_id) in characters {
        let Some(character) = compose_character_position(sim, entity_id, last_update_id) else {
            continue;
        };
        let mut body = BitWriter::new();
        character.write(&mut body);
        let update = EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: false,
                prefab_uint_id: 0,
                entity_id,
            },
            body: body.finish(),
        };
        table.start_new_segment(&w, ServerNetSegment::EntityPosition);
        update.write(&mut w);
    }
    table.finish(&mut w);
    w.finish()
}

/// Builds the `EntityPosition` headers for the physics bodies a server replicates: the dynamic item
/// bodies (`is_item = true`) and the submarines (`is_item = false`), in that order. Pass the result
/// to [`write_ingame_positions`].
///
/// `prefab_uint_id` is left `0`: our client dispatches by entity id and ignores it, so this is
/// correct for Abyssal↔Abyssal play. An original client validates the item's prefab uint id, so
/// filling it from the item's prefab is a follow-up. Characters are not included — they compose a
/// `CharacterPositionBody` on their own path.
#[must_use]
pub fn physics_position_headers(scene: &PhysicsScene) -> Vec<EntityPositionHeader> {
    let items = scene.dynamic_items().map(|id| EntityPositionHeader {
        is_item: true,
        prefab_uint_id: 0,
        entity_id: id.0,
    });
    let submarines = scene.submarine_ids().map(|id| EntityPositionHeader {
        is_item: false,
        prefab_uint_id: 0,
        entity_id: id.0,
    });
    items.chain(submarines).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GameWorld;
    use crate::bitstream::BitWriter;
    use crate::replication::{EntityPositionHeader, PhysicsBodyState};
    use crate::update::write_server_update;
    use abyssal_content::prefabs::MapPrefabs;
    use abyssal_sim::{SimOptions, Simulation, World as Records};

    fn sample_position(entity_id: u16) -> EntityPositionUpdate {
        EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: true,
                prefab_uint_id: 0,
                entity_id,
            },
            body: {
                let mut w = BitWriter::new();
                PhysicsBodyState {
                    sim_position: [1.0, 2.0],
                    awake: true,
                    fixed_rotation: false,
                    rotation: 0.0,
                    linear_velocity: [0.0, 0.0],
                    angular_velocity: 0.0,
                }
                .write(&mut w);
                w.finish()
            },
        }
    }

    /// Builds a server in-game update with a `SyncIds` segment (to be skipped) and two
    /// `EntityPosition` segments, then applies it over a live (empty) simulation: both position
    /// segments are walked and dispatched (no entity is present, so both are `not_found`), the
    /// `SyncIds` segment is skipped, and the header's sending time is carried through.
    #[test]
    fn walks_entity_position_segments_of_a_server_update() {
        let mut w = BitWriter::new();
        let mut table = write_server_update(
            &mut w,
            ServerUpdate::Ingame {
                sending_time: 12.5,
                end_round_time_remaining: 0.0,
                server_round_duration: 0.0,
            },
        );
        // A non-position segment is skipped.
        table.start_new_segment(&w, ServerNetSegment::SyncIds);
        w.write_u16(7);
        // Two entity-position segments.
        table.start_new_segment(&w, ServerNetSegment::EntityPosition);
        sample_position(42).write(&mut w);
        table.start_new_segment(&w, ServerNetSegment::EntityPosition);
        sample_position(99).write(&mut w);
        table.finish(&mut w);
        let bytes = w.finish();

        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let mut sim = Simulation::new(&records, &prefabs, SimOptions::default());
        let mut game = GameWorld::new(sim.world_mut());

        let mut reader = BitReader::new(&bytes);
        let applied = apply_server_ingame_positions(&mut game, &mut reader).unwrap();
        assert_eq!(applied.sending_time, 12.5);
        assert_eq!(applied.physics, 0);
        assert_eq!(applied.not_found, 2);
        assert!(applied.characters.is_empty());
    }

    /// A lobby update (not an in-game update) is rejected.
    #[test]
    fn a_lobby_update_is_rejected() {
        let mut w = BitWriter::new();
        let _ = write_server_update(&mut w, ServerUpdate::Lobby);
        let bytes = w.finish();

        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let mut sim = Simulation::new(&records, &prefabs, SimOptions::default());
        let mut game = GameWorld::new(sim.world_mut());

        let mut reader = BitReader::new(&bytes);
        assert!(matches!(
            apply_server_ingame_positions(&mut game, &mut reader),
            Err(NetError::Malformed(_))
        ));
    }

    fn remote_character_body() -> CharacterPositionBody {
        CharacterPositionBody {
            input: CharacterInputState::Remote {
                aiming: true,
                shoot: false,
                use_tool: false,
                crouch_or_reverse: true,
                attack: false,
                cursor_angle: 0,
                incapacitated: false,
                facing_right: false,
            },
            selection: None,
            sim_position: [0.0, 0.0],
            linear_velocity: [0.0, 0.0],
            target_movement: [1.0, 0.0],
            collider_rotation: Some((0.0, 0.0)),
            ignore_platforms: false,
            has_status: false,
        }
    }

    /// Routing control to an id that is not a character is a no-op; an `Own` body routes nothing.
    #[test]
    fn route_character_control_is_a_noop_without_a_character() {
        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let mut sim = Simulation::new(&records, &prefabs, SimOptions::default());

        // No character with this id.
        assert!(!route_character_control(
            &mut sim,
            123,
            &remote_character_body()
        ));

        // An `Own` body carries no remote input to route.
        let mut own = remote_character_body();
        own.input = CharacterInputState::Own { last_update_id: 7 };
        assert!(!route_character_control(&mut sim, 123, &own));
    }

    #[test]
    fn cursor_angle_round_trips_through_the_wire() {
        let aim_ref = [100.0, -50.0];
        // Each cardinal/diagonal direction: encode the cursor, decode it, and check the decoded
        // cursor points the same way (the magnitude is normalized to 500 px).
        for dir in [
            [1.0, 0.0],
            [0.0, 1.0],
            [-1.0, 0.0],
            [0.0, -1.0], // straight down → a negative angle → must wrap into the upper half
            [1.0, 1.0],
            [-1.0, -1.0],
        ] {
            let cursor = [aim_ref[0] + dir[0] * 300.0, aim_ref[1] + dir[1] * 300.0];
            let wire = cursor_angle_to_wire(cursor, aim_ref);
            let back = cursor_from_wire(wire, aim_ref);
            // Same direction from the aim reference (within the u16 quantization).
            let got = [back[0] - aim_ref[0], back[1] - aim_ref[1]];
            let got_len = (got[0] * got[0] + got[1] * got[1]).sqrt();
            let dir_len = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt();
            let dot = (got[0] * dir[0] + got[1] * dir[1]) / (got_len * dir_len);
            assert!(dot > 0.9999, "dir {dir:?}: decoded {got:?}, dot {dot}");
        }
    }

    #[test]
    fn cursor_angle_wraps_a_negative_angle_into_the_upper_half() {
        // Straight down is atan2(-1, 0) = -π/2 → ~3/4 turn after the unchecked wrap.
        let wire = cursor_angle_to_wire([0.0, -1.0], [0.0, 0.0]);
        assert!(
            wire > 32768,
            "down should wrap into the upper half, got {wire}"
        );
    }

    #[test]
    fn movement_input_decodes_the_direction_bits() {
        // Left (0x1) + Up (0x4) + Run (0x20).
        let m = movement_input_from_states(0x1 | 0x4 | 0x20);
        assert!(m.left && m.up && m.run);
        assert!(!m.right && !m.down && !m.crouch && !m.ragdoll);
        // Right (0x2) + Crouch (0x40); action bits (Aim 0x200) do not affect movement.
        let m = movement_input_from_states(0x2 | 0x40 | 0x200);
        assert!(m.right && m.crouch);
        assert!(!m.left && !m.up && !m.down && !m.run);
    }

    #[test]
    fn apply_client_ingame_input_parses_and_rejects_lobby() {
        use crate::update::write_client_update;

        // A client UpdateIngame with one CharacterInput frame (Right).
        let mut w = BitWriter::new();
        let mut table = write_client_update(
            &mut w,
            ClientUpdate::Ingame {
                mid_round_syncing_done: false,
            },
        );
        table.start_new_segment(&w, ClientNetSegment::CharacterInput);
        CharacterInputSegment {
            last_network_update_id: 5,
            inputs: vec![ClientCharacterInput {
                states: 0x2, // Right
                aim: 0,
                interact: None,
            }],
        }
        .write(&mut w);
        table.finish(&mut w);
        let bytes = w.finish();

        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let mut sim = Simulation::new(&records, &prefabs, SimOptions::default());

        // Parses the segment (echoes the input id back); applies to nothing because the id is unknown.
        assert_eq!(
            apply_client_ingame_input(&mut sim, 123, &mut BitReader::new(&bytes)).unwrap(),
            Some(5)
        );

        // A lobby client update is rejected.
        let mut lw = BitWriter::new();
        let _ = write_client_update(&mut lw, ClientUpdate::Lobby);
        let lobby = lw.finish();
        assert!(apply_client_ingame_input(&mut sim, 123, &mut BitReader::new(&lobby)).is_err());
    }

    #[test]
    fn compose_character_position_unknown_is_none() {
        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let sim = Simulation::new(&records, &prefabs, SimOptions::default());
        assert!(compose_character_position(&sim, 123, None).is_none());
    }

    #[test]
    fn compose_server_ingame_produces_a_decodable_update() {
        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let mut sim = Simulation::new(&records, &prefabs, SimOptions::default());

        // Headers/characters for ids that do not exist in the empty sim → no segments composed, but
        // the update (header + segment table) is well-formed and decodes cleanly.
        let headers = [EntityPositionHeader {
            is_item: true,
            prefab_uint_id: 0,
            entity_id: 1,
        }];
        let bytes = compose_server_ingame(
            &sim,
            ServerUpdate::Ingame {
                sending_time: 1.0,
                end_round_time_remaining: 0.0,
                server_round_duration: 0.0,
            },
            &headers,
            &[(9u16, None)],
        );

        let mut game = GameWorld::new(sim.world_mut());
        let applied =
            apply_server_ingame_positions(&mut game, &mut BitReader::new(&bytes)).unwrap();
        assert_eq!(applied.sending_time, 1.0);
        assert_eq!(applied.physics, 0);
        assert_eq!(applied.not_found, 0);
        assert!(applied.characters.is_empty());
    }

    #[test]
    fn apply_character_input_on_unknown_id_is_a_noop() {
        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let mut sim = Simulation::new(&records, &prefabs, SimOptions::default());
        let input = ClientCharacterInput {
            states: 0x2, // Right
            aim: 0,
            interact: None,
        };
        assert!(!apply_character_input(&mut sim, 123, &input));
    }

    /// An empty simulation has no networked physics bodies to replicate.
    #[test]
    fn physics_position_headers_of_an_empty_sim_are_empty() {
        let records = Records::new();
        let prefabs = MapPrefabs::default();
        let sim = Simulation::new(&records, &prefabs, SimOptions::default());
        assert!(physics_position_headers(sim.physics()).is_empty());
    }
}

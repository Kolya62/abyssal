// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The net ↔ physics seam for position bodies (ADR 0033).
//!
//! The wire body [`PhysicsBodyState`] (the `EntityPosition` payload of a submarine or item) is read
//! from, and applied to, a live [`abyssal_physics::Body`]. These are the concrete building blocks
//! the per-entity `ServerSerialize`/`ClientDeserialize` dispatch (ADR 0033) delegates to: a
//! submarine's or item's `server_write_position` reads its body with [`body_position_state`], and
//! its `client_read_position` applies the received state with [`apply_body_position`].
//!
//! A physics body is mutated through the [`World`] by [`BodyHandle`], not on the body itself
//! (bodies have no external setters), so applying a networked position takes the world and the
//! handle. Rules: docs/specs/net-replication.md (physics body), docs/adr/0033.

use abyssal_physics::{Body, BodyHandle, PhysicsResult, Vec2, World};

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};
use crate::replication::{
    CharacterPositionBody, EntityPositionHeader, EntityPositionUpdate, PhysicsBodyState,
    wrap_angle_two_pi,
};

/// Reads a body's current transform and velocity into a wire [`PhysicsBodyState`]
/// (`PhysicsBody.ServerWrite`). The rotation is wrapped into `[0, 2π)` to match the wire form.
#[must_use]
pub fn body_position_state(body: &Body) -> PhysicsBodyState {
    let position = body.position();
    let velocity = body.linear_velocity();
    PhysicsBodyState {
        sim_position: [position.x, position.y],
        awake: body.is_awake(),
        fixed_rotation: body.is_fixed_rotation(),
        rotation: wrap_angle_two_pi(body.angle()),
        linear_velocity: [velocity.x, velocity.y],
        angular_velocity: body.angular_velocity(),
    }
}

/// Writes a body's position body to the message (convenience over
/// [`body_position_state`] + [`PhysicsBodyState::write`]).
pub fn write_body_position(body: &Body, w: &mut BitWriter) {
    body_position_state(body).write(w);
}

/// Applies a received [`PhysicsBodyState`] to a live body through the world
/// (`PhysicsBody.ClientRead` → the body's target state).
///
/// Mirrors what the wire omits: the rotation is kept unchanged when the body has fixed rotation
/// (it is not sent), and the velocities are applied only when the body is reported awake (they are
/// not sent for a sleeping body). The awake flag is set last so it wins over the wake that setting a
/// non-zero velocity would otherwise cause.
pub fn apply_body_position(
    world: &mut World,
    handle: BodyHandle,
    state: &PhysicsBodyState,
) -> PhysicsResult<()> {
    // Resolve the angle before taking the mutable borrow below.
    let angle = if state.fixed_rotation {
        world.body(handle).map_or(0.0, Body::angle)
    } else {
        state.rotation
    };
    world.set_transform(
        handle,
        Vec2::new(state.sim_position[0], state.sim_position[1]),
        angle,
    )?;
    if state.awake {
        world.set_linear_velocity(
            handle,
            Vec2::new(state.linear_velocity[0], state.linear_velocity[1]),
        )?;
        if !state.fixed_rotation {
            world.set_angular_velocity(handle, state.angular_velocity)?;
        }
    }
    world.set_awake(handle, state.awake)?;
    Ok(())
}

/// The networked physics bodies a game session applies `EntityPosition` updates to.
///
/// The simulation's physics scene implements this (its `body(id)` and `solver_mut()` match the two
/// methods exactly), so the session can dispatch a decoded [`EntityPositionUpdate`] to the right
/// body without `abyssal-net` knowing the ECS. A character is **not** a physics body here; its id
/// returns `None` and is handled by the character position path instead.
pub trait PhysicsBodyStore {
    /// The physics world holding the bodies.
    fn physics_world(&mut self) -> &mut World;
    /// The body handle for a networked entity id, if that entity is a physics body in this store.
    fn body_handle(&self, entity_id: u16) -> Option<BodyHandle>;
}

/// Decodes an `EntityPosition` update's body as a [`PhysicsBodyState`] and applies it to the
/// matching physics body in `store`.
///
/// Returns `Ok(true)` when the entity was found and updated, `Ok(false)` when no physics body has
/// that id in the store (for example a character, applied through the character path), and an error
/// when the body cannot be decoded or applied.
pub fn apply_entity_physics_position(
    store: &mut impl PhysicsBodyStore,
    update: &EntityPositionUpdate,
) -> NetResult<bool> {
    let Some(handle) = store.body_handle(update.header.entity_id) else {
        return Ok(false);
    };
    let state = PhysicsBodyState::read(&mut BitReader::new(&update.body))?;
    apply_body_position(store.physics_world(), handle, &state)
        .map_err(|e| NetError::Malformed(format!("apply body position: {e}")))?;
    Ok(true)
}

/// Composes an `EntityPosition` update for a physics entity from its live body — the server-write
/// direction (`IServerPositionSync.ServerWritePosition`), counterpart to
/// [`apply_entity_physics_position`]. The caller supplies the header (whether the entity is an item,
/// its prefab id and entity id); the body is encoded from the live physics body.
#[must_use]
pub fn entity_physics_position_update(
    header: EntityPositionHeader,
    body: &Body,
) -> EntityPositionUpdate {
    let mut w = BitWriter::new();
    write_body_position(body, &mut w);
    EntityPositionUpdate {
        header,
        body: w.finish(),
    }
}

/// A store that also resolves character collider bodies, for applying a character's
/// `EntityPosition`. A character's collider is a physics body, so the collider transform/velocity is
/// applied through the same [`apply_body_position`]; the input, selection and target-movement fields
/// are returned to the caller to route into the character's own state (which `abyssal-net` does not
/// own). The simulation's physics scene resolves a character's collider by id.
pub trait CharacterColliderStore: PhysicsBodyStore {
    /// The collider body handle for a character entity id, if a character with that id is here.
    fn character_collider_handle(&self, entity_id: u16) -> Option<BodyHandle>;
}

/// Decodes an `EntityPosition` update's body as a [`CharacterPositionBody`], applies the collider
/// transform and velocity to the character's collider body, and returns the decoded body so the
/// caller can route its input/selection/target-movement into the character's state.
///
/// Returns `Ok(None)` when no character collider has that id in the store (for example a physics
/// entity, applied through [`apply_entity_physics_position`]). The collider's rotation and angular
/// velocity are applied only when the collider is not fixed-rotation (the `collider_rotation`
/// field); a character collider is always treated as awake. A trailing health-status block, when
/// present (`has_status`), is not consumed here (it is a separate body, still deferred).
pub fn apply_entity_character_position(
    store: &mut impl CharacterColliderStore,
    update: &EntityPositionUpdate,
) -> NetResult<Option<CharacterPositionBody>> {
    let Some(handle) = store.character_collider_handle(update.header.entity_id) else {
        return Ok(None);
    };
    let body = CharacterPositionBody::read(&mut BitReader::new(&update.body))?;
    let state = PhysicsBodyState {
        sim_position: body.sim_position,
        awake: true,
        fixed_rotation: body.collider_rotation.is_none(),
        rotation: body.collider_rotation.map_or(0.0, |(r, _)| r),
        linear_velocity: body.linear_velocity,
        angular_velocity: body.collider_rotation.map_or(0.0, |(_, a)| a),
    };
    apply_body_position(store.physics_world(), handle, &state)
        .map_err(|e| NetError::Malformed(format!("apply character collider: {e}")))?;
    Ok(Some(body))
}

/// What applying an `EntityPosition` to the live world did (the kind the id resolved to).
#[derive(Debug)]
pub enum AppliedPosition {
    /// A physics body (item or submarine) was updated.
    PhysicsBody,
    /// A character collider was updated; carries the decoded body so the session can route the
    /// input, selection and target-movement into the character's own state.
    Character(Box<CharacterPositionBody>),
    /// No positioned body with that id is in the store (unknown or not-yet-spawned entity).
    NotFound,
}

/// Applies one received `EntityPosition` update to the live world, routing by entity kind: a physics
/// body (item or submarine) first, then a character collider. This is the single entry the game
/// session calls for each received update before stepping the simulation (ADR 0033); the body is
/// decoded with the codec that matches the kind the id resolved to, so a physics body is never read
/// as a character and vice versa.
pub fn apply_entity_position<S: CharacterColliderStore>(
    store: &mut S,
    update: &EntityPositionUpdate,
) -> NetResult<AppliedPosition> {
    if apply_entity_physics_position(store, update)? {
        return Ok(AppliedPosition::PhysicsBody);
    }
    if let Some(body) = apply_entity_character_position(store, update)? {
        return Ok(AppliedPosition::Character(Box::new(body)));
    }
    Ok(AppliedPosition::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_physics::{BodyDef, BodyType, WorldDef};
    use std::collections::HashMap;

    fn dynamic_body(world: &mut World, def_fields: impl FnOnce(&mut BodyDef)) -> BodyHandle {
        let mut def = BodyDef {
            body_type: BodyType::Dynamic,
            ..BodyDef::default()
        };
        def_fields(&mut def);
        world.create_body(&def).unwrap()
    }

    /// A body → wire → body round-trip through the real physics world is stable: re-encoding the
    /// applied body reproduces the original bytes (the ranged floats land on their own quantization
    /// points, so quantize∘dequantize is the identity here).
    #[test]
    fn body_position_survives_a_wire_round_trip() {
        let mut world = World::new(WorldDef::default());
        let source = dynamic_body(&mut world, |d| {
            d.position = Vec2::new(12.5, -7.25);
            d.angle = 1.0;
            d.linear_velocity = Vec2::new(5.0, -3.0);
            d.angular_velocity = 2.0;
            d.awake = true;
        });

        let mut w = BitWriter::new();
        write_body_position(world.body(source).unwrap(), &mut w);
        let bytes = w.finish();

        // Decode the wire body and apply it to a second, initially-blank body.
        let state = PhysicsBodyState::read(&mut BitReader::new(&bytes)).unwrap();
        let target = dynamic_body(&mut world, |d| d.awake = true);
        apply_body_position(&mut world, target, &state).unwrap();

        // The position is sent at full precision, so it is exact.
        assert_eq!(
            world.body(target).unwrap().position(),
            Vec2::new(12.5, -7.25)
        );
        assert!(world.body(target).unwrap().is_awake());

        // Re-encoding the applied body reproduces the original bytes.
        let mut w2 = BitWriter::new();
        write_body_position(world.body(target).unwrap(), &mut w2);
        assert_eq!(w2.finish(), bytes);
    }

    /// A fixed-rotation body keeps its own angle (rotation and angular velocity are not on the wire).
    #[test]
    fn fixed_rotation_keeps_the_local_angle() {
        let mut world = World::new(WorldDef::default());
        let handle = dynamic_body(&mut world, |d| {
            d.angle = 0.5;
            d.fixed_rotation = true;
            d.awake = true;
        });
        let state = PhysicsBodyState {
            sim_position: [1.0, 2.0],
            awake: true,
            fixed_rotation: true,
            rotation: 3.0, // must be ignored
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
        };
        apply_body_position(&mut world, handle, &state).unwrap();
        assert_eq!(world.body(handle).unwrap().position(), Vec2::new(1.0, 2.0));
        // The angle is unchanged (the wire did not carry one).
        assert!((world.body(handle).unwrap().angle() - 0.5).abs() < 1.0e-6);
    }

    /// A minimal store over a real physics world, standing in for the simulation's physics scene
    /// (whose `body(id)` + `solver_mut()` match these traits).
    #[derive(Default)]
    struct FakeStore {
        bodies: HashMap<u16, BodyHandle>,
        character_colliders: HashMap<u16, BodyHandle>,
        world: Option<World>,
    }

    impl FakeStore {
        fn with_world(world: World) -> Self {
            Self {
                world: Some(world),
                ..Self::default()
            }
        }
        fn world(&self) -> &World {
            self.world.as_ref().unwrap()
        }
    }

    impl PhysicsBodyStore for FakeStore {
        fn physics_world(&mut self) -> &mut World {
            self.world.as_mut().unwrap()
        }
        fn body_handle(&self, entity_id: u16) -> Option<BodyHandle> {
            self.bodies.get(&entity_id).copied()
        }
    }

    impl CharacterColliderStore for FakeStore {
        fn character_collider_handle(&self, entity_id: u16) -> Option<BodyHandle> {
            self.character_colliders.get(&entity_id).copied()
        }
    }

    fn position_update(entity_id: u16, state: &PhysicsBodyState) -> EntityPositionUpdate {
        let mut w = BitWriter::new();
        state.write(&mut w);
        EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: true,
                prefab_uint_id: 0,
                entity_id,
            },
            body: w.finish(),
        }
    }

    #[test]
    fn an_entity_position_update_is_dispatched_to_its_body() {
        let mut world = World::new(WorldDef::default());
        let handle = dynamic_body(&mut world, |d| d.awake = true);
        let mut store = FakeStore {
            bodies: HashMap::from([(42u16, handle)]),
            ..FakeStore::with_world(world)
        };

        let state = PhysicsBodyState {
            sim_position: [8.0, -1.5],
            awake: true,
            fixed_rotation: false,
            rotation: 0.75,
            linear_velocity: [2.0, 1.0],
            angular_velocity: 0.5,
        };
        let update = position_update(42, &state);

        assert_eq!(apply_entity_physics_position(&mut store, &update), Ok(true));
        assert_eq!(
            store.world().body(handle).unwrap().position(),
            Vec2::new(8.0, -1.5)
        );
    }

    #[test]
    fn an_unknown_entity_id_is_not_an_error() {
        let mut world = World::new(WorldDef::default());
        let _ = dynamic_body(&mut world, |d| d.awake = true);
        let mut store = FakeStore::with_world(world);
        let state = PhysicsBodyState {
            sim_position: [0.0, 0.0],
            awake: false,
            fixed_rotation: false,
            rotation: 0.0,
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
        };
        // No body with this id here (e.g. a character): reported as not-found, not an error.
        assert_eq!(
            apply_entity_physics_position(&mut store, &position_update(7, &state)),
            Ok(false)
        );
    }

    /// The full physics-position path: a server composes an `EntityPosition` from a live body, and a
    /// client on a separate physics world decodes and applies it to the entity with that id.
    #[test]
    fn a_server_composed_update_applies_on_the_client() {
        // Server side.
        let mut server_world = World::new(WorldDef::default());
        let source = dynamic_body(&mut server_world, |d| {
            d.position = Vec2::new(4.5, 6.0);
            d.angle = 0.9;
            d.linear_velocity = Vec2::new(1.0, -2.0);
            d.angular_velocity = 0.3;
            d.awake = true;
        });
        let header = EntityPositionHeader {
            is_item: true,
            prefab_uint_id: 0,
            entity_id: 5,
        };
        let update = entity_physics_position_update(header, server_world.body(source).unwrap());

        // Client side: a separate world, a blank body registered under the same id.
        let mut client_world = World::new(WorldDef::default());
        let target = dynamic_body(&mut client_world, |d| d.awake = true);
        let mut store = FakeStore {
            bodies: HashMap::from([(5u16, target)]),
            ..FakeStore::with_world(client_world)
        };

        let sent = PhysicsBodyState::read(&mut BitReader::new(&update.body)).unwrap();
        assert_eq!(apply_entity_physics_position(&mut store, &update), Ok(true));

        // The client body now holds the state the server sent: position is exact (full precision),
        // the velocities are stored as decoded, and the rotation matches within the `Rot`
        // storage's re-derivation error (`angle()` comes back through atan2 of the stored sin/cos).
        let got = body_position_state(store.world().body(target).unwrap());
        assert_eq!(got.sim_position, [4.5, 6.0]);
        assert_eq!(got.linear_velocity, sent.linear_velocity);
        assert_eq!(got.angular_velocity, sent.angular_velocity);
        assert!((got.rotation - sent.rotation).abs() < 1.0e-4);
        assert_eq!(got.awake, sent.awake);
        assert_eq!(got.fixed_rotation, sent.fixed_rotation);
    }

    #[test]
    fn a_character_position_update_moves_the_collider_and_returns_its_control_state() {
        use crate::replication::{CharacterInputState, CharacterPositionBody};

        let mut world = World::new(WorldDef::default());
        let collider = dynamic_body(&mut world, |d| d.awake = true);
        let mut store = FakeStore {
            character_colliders: HashMap::from([(9u16, collider)]),
            ..FakeStore::with_world(world)
        };

        let body = CharacterPositionBody {
            input: CharacterInputState::Remote {
                aiming: true,
                shoot: false,
                use_tool: false,
                crouch_or_reverse: false,
                attack: false,
                cursor_angle: 1234,
                incapacitated: false,
                facing_right: true,
            },
            selection: None,
            sim_position: [3.0, -4.0],
            linear_velocity: [1.5, 0.5],
            target_movement: [1.0, 0.0],
            collider_rotation: Some((0.6, 0.2)),
            ignore_platforms: false,
            has_status: false,
        };
        let mut w = BitWriter::new();
        body.write(&mut w);
        let update = EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: false,
                prefab_uint_id: 0,
                entity_id: 9,
            },
            body: w.finish(),
        };

        let returned = apply_entity_character_position(&mut store, &update).unwrap();
        // The collider moved to the sent position (full precision).
        assert_eq!(
            store.world().body(collider).unwrap().position(),
            Vec2::new(3.0, -4.0)
        );
        // The decoded control state is handed back for the session to route into the character.
        // The target movement is ranged (12 bits over ±20), so it comes back quantized.
        let returned = returned.expect("character found");
        assert!((returned.target_movement[0] - 1.0).abs() < 0.02);
        assert!(returned.target_movement[1].abs() < 0.02);
        assert!(matches!(
            returned.input,
            CharacterInputState::Remote { aiming: true, .. }
        ));

        // An id with no character collider here is reported as not-a-character, not an error.
        let other = EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: false,
                prefab_uint_id: 0,
                entity_id: 999,
            },
            body: update.body.clone(),
        };
        assert_eq!(
            apply_entity_character_position(&mut store, &other),
            Ok(None)
        );
    }

    #[test]
    fn apply_entity_position_routes_by_entity_kind() {
        use crate::replication::{CharacterInputState, CharacterPositionBody};

        let mut world = World::new(WorldDef::default());
        let item = dynamic_body(&mut world, |d| d.awake = true);
        let collider = dynamic_body(&mut world, |d| d.awake = true);
        let mut store = FakeStore {
            bodies: HashMap::from([(42u16, item)]),
            character_colliders: HashMap::from([(9u16, collider)]),
            ..FakeStore::with_world(world)
        };

        // A physics id routes to the physics path.
        let phys = position_update(
            42,
            &PhysicsBodyState {
                sim_position: [1.0, 1.0],
                awake: true,
                fixed_rotation: false,
                rotation: 0.0,
                linear_velocity: [0.0, 0.0],
                angular_velocity: 0.0,
            },
        );
        assert!(matches!(
            apply_entity_position(&mut store, &phys).unwrap(),
            AppliedPosition::PhysicsBody
        ));

        // A character id routes to the character path and hands back the decoded body.
        let character = CharacterPositionBody {
            input: CharacterInputState::Own { last_update_id: 5 },
            selection: None,
            sim_position: [2.0, -2.0],
            linear_velocity: [0.0, 0.0],
            target_movement: [0.0, 0.0],
            collider_rotation: Some((0.2, 0.0)),
            ignore_platforms: false,
            has_status: false,
        };
        let mut w = BitWriter::new();
        character.write(&mut w);
        let char_update = EntityPositionUpdate {
            header: EntityPositionHeader {
                is_item: false,
                prefab_uint_id: 0,
                entity_id: 9,
            },
            body: w.finish(),
        };
        assert!(matches!(
            apply_entity_position(&mut store, &char_update).unwrap(),
            AppliedPosition::Character(_)
        ));

        // An id that is neither is reported, not an error.
        assert!(matches!(
            apply_entity_position(
                &mut store,
                &position_update(
                    99,
                    &PhysicsBodyState {
                        sim_position: [0.0, 0.0],
                        awake: false,
                        fixed_rotation: false,
                        rotation: 0.0,
                        linear_velocity: [0.0, 0.0],
                        angular_velocity: 0.0,
                    }
                )
            )
            .unwrap(),
            AppliedPosition::NotFound
        ));
    }

    /// Full in-game position round-trip: a server composes an `UpdateIngame` from its live bodies,
    /// and a client decodes the whole message (header + segment table) and applies each position to
    /// the body with the same id. Exercises `write_ingame_positions` + `apply_server_ingame_positions`
    /// over the real update framing and two real physics worlds.
    #[test]
    fn a_server_ingame_update_round_trips_to_the_client() {
        use crate::update::ServerUpdate;
        use crate::{apply_server_ingame_positions, write_ingame_positions};

        // Server: one dynamic body at a known transform, registered under id 42.
        let mut server_world = World::new(WorldDef::default());
        let server_body = dynamic_body(&mut server_world, |d| {
            d.position = Vec2::new(5.0, -5.0);
            d.angle = 0.3;
            d.linear_velocity = Vec2::new(1.0, 0.0);
            d.awake = true;
        });
        let mut server = FakeStore {
            bodies: HashMap::from([(42u16, server_body)]),
            ..FakeStore::with_world(server_world)
        };
        let header = EntityPositionHeader {
            is_item: true,
            prefab_uint_id: 0,
            entity_id: 42,
        };
        let bytes = write_ingame_positions(
            &mut server,
            ServerUpdate::Ingame {
                sending_time: 3.0,
                end_round_time_remaining: 0.0,
                server_round_duration: 0.0,
            },
            &[header],
        );

        // Client: a blank body under the same id; applying the update moves it to the server state.
        let mut client_world = World::new(WorldDef::default());
        let client_body = dynamic_body(&mut client_world, |d| d.awake = true);
        let mut client = FakeStore {
            bodies: HashMap::from([(42u16, client_body)]),
            ..FakeStore::with_world(client_world)
        };
        let applied =
            apply_server_ingame_positions(&mut client, &mut BitReader::new(&bytes)).unwrap();

        assert_eq!(applied.physics, 1);
        assert_eq!(applied.not_found, 0);
        assert_eq!(applied.sending_time, 3.0);
        assert_eq!(
            client.world().body(client_body).unwrap().position(),
            Vec2::new(5.0, -5.0)
        );
    }
}

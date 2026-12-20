// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rigid-body physics: a Rust port of Box2D 2.3.1 changed to behave like the
//! Farseer Physics fork the original game uses (ADR 0012).
//!
//! Rules: docs/specs/physics.md (§1 constants and stepping, §2 filtering, §4
//! differences D1–D35, §5 determinism).
//!
//! # Status
//!
//! Implemented:
//! - math, settings ([`settings`], D1 fat-AABB extension 0.2);
//! - shapes: circle, edge, polygon (D11 vertex order, no welding), chain;
//!   mass properties summed in fixture creation order (D12), static bodies
//!   keep their summed mass (D13);
//! - collision: AABBs, ray casts, GJK distance without a simplex cache (D16),
//!   manifolds for circle–circle, polygon–circle, polygon–polygon (D14 local
//!   reference-face search and 0.98/0.001 hysteresis), edge–circle,
//!   edge–polygon (EP collider) and chain children, world manifolds, D15
//!   unguarded normalisation;
//! - dynamic tree and broad phase: D3 discovery-order pairs, D4 16-bit
//!   packed duplicate key, D5 proxy sync in body creation order, D6 insertion
//!   stop rule, D7 owner tags (never cleared) with subtree skip, D8 body-level
//!   mask pre-filter, D9 creation-time proxy AABBs, D10 category-filtered
//!   ray casts;
//! - world: arenas and generational handles instead of pointers; bodies and
//!   joints in creation order (D34); deferred adds/removes applied at the
//!   next step start (D35); contact manager with begin handlers that can veto
//!   (D23), separation events on stop and destroy (D24), re-enable and
//!   pre-solve on every non-sensor update (D25), fixture order (D26);
//!   body API: ignore gravity, gravity scale, ignore-CCD flag (D27),
//!   set-transform with pair search (D28), force without a point at the body
//!   origin (D29);
//! - islands and solving: contact solver with warm starting and the
//!   two-point block solver (D18), clamped linear damping (D17), circle
//!   normal guard (D19), sleeping, configurable iterations (the game uses
//!   1/1), translation and rotation clamps;
//! - joints: revolute (limits, motor), weld (rigid, soft, D32 infinite-mass
//!   body B), prismatic, distance, rope, single-body mouse joint (D33);
//!   disabled joints still link islands and block collision (D30);
//!   breakable joints (D31).
//!
//! Not done:
//! - continuous collision (time of impact, sub-stepping, bullets in the
//!   solver): not ported while the game keeps it off (ADR 0012); the sweep
//!   bookkeeping used by the swept AABBs is kept;
//! - wheel, pulley, gear, friction, motor and angle joints (unused by the game);
//! - the per-fixture "before collision" filter hook (unused by the game);
//! - the original's particle fluid system (never holds particles);
//! - the game layer (categories by name, body factories from XML, buoyancy,
//!   impacts, hidden/world spaces): separate crates on top (physics.md §2–§3, §6);
//! - parity scenes against the original (physics.md §7): need the probe.
//!
//! # Threading and determinism
//!
//! The world is stepped on one thread. Every list keeps the original's order,
//! all arithmetic is single precision in Box2D's operation order, and no
//! fused multiply-add or fast-math is used, so the same calls give
//! bit-identical results. `sin`/`cos` come from the platform's `libm`
//! (physics.md §5).

// The port keeps Box2D's index loops over parallel arrays (vertices and
// normals, constraints and points) so the code can be compared with the
// original line by line.
#![allow(clippy::needless_range_loop)]

pub mod collision;
pub mod dynamics;
pub mod math;
pub mod settings;
pub mod shapes;

pub use collision::{Aabb, Manifold, ManifoldPoint, ManifoldType, WorldManifold};
pub use dynamics::arena::{BodyHandle, ContactHandle, FixtureHandle, JointHandle};
pub use dynamics::body::{Body, BodyDef, BodyType};
pub use dynamics::contact::Contact;
pub use dynamics::contact_solver::ContactImpulse;
pub use dynamics::fixture::{CATEGORY_ALL, Filter, Fixture, FixtureDef};
pub use dynamics::joints::{
    DistanceJointDef, Joint, JointDef, JointKind, JointKindDef, LimitState, MouseJointDef,
    PrismaticJointDef, RevoluteJointDef, RopeJointDef, WeldJointDef,
};
pub use dynamics::listener::{ContactListener, NoListener};
pub use dynamics::world::{ContactIter, PhysicsError, PhysicsResult, World, WorldDef};
pub use math::{Rot, Transform, Vec2};
pub use shapes::{
    ChainShape, CircleShape, EdgeShape, MassData, PolygonShape, Shape, ShapeError, ShapeType,
};

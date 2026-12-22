// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ragdoll parameter files: root, colliders, limbs and joints.
//!
//! Rules: `docs/specs/character-params.md` §6 (fields and defaults), §3.3
//! (variant scale), §4.1 (limb order) and §9 (validation). Building bodies
//! from these values is `ragdoll.md`.

use std::f32::consts::PI;

use abyssal_xml::{Element, color, values};

use super::params::VariantScale;
use super::read::{Reader, XmlEnum, clamp};

/// Lower bound of the `limbscale` / `jointscale` setters.
// Matches original behaviour: ragdoll scale setters clamp to [0.1, 2].
pub const MIN_SCALE: f32 = 0.1;
/// Upper bound of the `limbscale` / `jointscale` setters.
pub const MAX_SCALE: f32 = 2.0;
/// Radius given to a limb or collider without a valid size, px.
// Matches original behaviour: invalid shapes are repaired with radius 10.
pub const REPAIR_RADIUS: f32 = 10.0;
/// Smallest density a limb body gets.
pub const MIN_DENSITY: f32 = 0.01;

/// Role of a limb (`type`, `secondarytype`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // The names are the data format's.
pub enum LimbType {
    None,
    LeftHand,
    RightHand,
    LeftArm,
    RightArm,
    LeftForearm,
    RightForearm,
    LeftLeg,
    RightLeg,
    LeftFoot,
    RightFoot,
    Head,
    Torso,
    Tail,
    Legs,
    RightThigh,
    LeftThigh,
    Waist,
    Jaw,
}

impl XmlEnum for LimbType {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("None", Self::None),
        ("LeftHand", Self::LeftHand),
        ("RightHand", Self::RightHand),
        ("LeftArm", Self::LeftArm),
        ("RightArm", Self::RightArm),
        ("LeftForearm", Self::LeftForearm),
        ("RightForearm", Self::RightForearm),
        ("LeftLeg", Self::LeftLeg),
        ("RightLeg", Self::RightLeg),
        ("LeftFoot", Self::LeftFoot),
        ("RightFoot", Self::RightFoot),
        ("Head", Self::Head),
        ("Torso", Self::Torso),
        ("Tail", Self::Tail),
        ("Legs", Self::Legs),
        ("RightThigh", Self::RightThigh),
        ("LeftThigh", Self::LeftThigh),
        ("Waist", Self::Waist),
        ("Jaw", Self::Jaw),
    ];
    const KIND: &'static str = "limb type";
}

impl LimbType {
    /// Whether this is a leg part (feet, legs, thighs).
    pub fn is_leg_part(self) -> bool {
        matches!(
            self,
            Self::LeftFoot
                | Self::LeftLeg
                | Self::LeftThigh
                | Self::RightFoot
                | Self::RightLeg
                | Self::RightThigh
        )
    }
}

/// Ragdoll `canentersubmarine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanEnterSubmarine {
    /// Neither limbs nor collider may enter.
    False,
    /// Everything may enter.
    True,
    /// Limbs may enter (per limb `canentersubmarine`), the collider may not.
    Partial,
}

impl XmlEnum for CanEnterSubmarine {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("False", Self::False),
        ("True", Self::True),
        ("Partial", Self::Partial),
    ];
    const KIND: &'static str = "CanEnterSubmarine";
}

/// Physics body type of a collider (`bodytype`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // The names are the data format's.
pub enum BodyType {
    Static,
    Kinematic,
    Dynamic,
}

impl XmlEnum for BodyType {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("Static", Self::Static),
        ("Kinematic", Self::Kinematic),
        ("Dynamic", Self::Dynamic),
    ];
    const KIND: &'static str = "body type";
}

/// Shape chosen from radius, width and height (`physics.md` §3.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Radius only.
    Circle {
        /// Radius.
        radius: f32,
    },
    /// Radius with height ≥ width: rectangle 2r × h plus circles at ±h/2.
    Capsule {
        /// Radius.
        radius: f32,
        /// Height of the box part.
        height: f32,
    },
    /// Radius with width > height: rectangle w × 2r plus circles at ±w/2.
    HorizontalCapsule {
        /// Radius.
        radius: f32,
        /// Width of the box part.
        width: f32,
    },
    /// No radius, width and height both > 0.
    Rectangle {
        /// Width.
        width: f32,
        /// Height.
        height: f32,
    },
}

impl Shape {
    /// The shape for a size, or `None` if invalid (no radius and not both
    /// width and height > 0).
    pub fn from_size(radius: f32, width: f32, height: f32) -> Option<Self> {
        if radius > 0.0 {
            Some(if width <= 0.0 && height <= 0.0 {
                Self::Circle { radius }
            } else if width > height {
                Self::HorizontalCapsule { radius, width }
            } else {
                Self::Capsule { radius, height }
            })
        } else if width > 0.0 && height > 0.0 {
            Some(Self::Rectangle { width, height })
        } else {
            None
        }
    }

    /// Like [`Shape::from_size`], with invalid sizes repaired to a circle of
    /// [`REPAIR_RADIUS`] (`ragdoll.md` §2.1).
    pub fn repaired(radius: f32, width: f32, height: f32) -> Self {
        Self::from_size(radius, width, height).unwrap_or(Self::Circle {
            radius: REPAIR_RADIUS,
        })
    }

    /// The same shape with every length multiplied by `k`.
    pub fn scaled(self, k: f32) -> Self {
        match self {
            Self::Circle { radius } => Self::Circle { radius: radius * k },
            Self::Capsule { radius, height } => Self::Capsule {
                radius: radius * k,
                height: height * k,
            },
            Self::HorizontalCapsule { radius, width } => Self::HorizontalCapsule {
                radius: radius * k,
                width: width * k,
            },
            Self::Rectangle { width, height } => Self::Rectangle {
                width: width * k,
                height: height * k,
            },
        }
    }

    /// Area with the capsule's overlap counted twice (one box and two full
    /// circles, as the physics library sums its fixtures).
    pub fn mass_area(self) -> f32 {
        let circle = |r: f32| PI * r * r;
        match self {
            Self::Circle { radius } => circle(radius),
            Self::Capsule { radius, height } => 2.0 * radius * height + 2.0 * circle(radius),
            Self::HorizontalCapsule { radius, width } => {
                width * 2.0 * radius + 2.0 * circle(radius)
            }
            Self::Rectangle { width, height } => width * height,
        }
    }
}

/// One `collider` (§6.2).
#[derive(Debug, Clone, PartialEq)]
pub struct ColliderParams {
    /// `name`.
    pub name: String,
    /// `radius`, px.
    pub radius: f32,
    /// `height`, px.
    pub height: f32,
    /// `width`, px.
    pub width: f32,
    /// `bodytype`.
    pub body_type: BodyType,
}

impl ColliderParams {
    fn read(el: &Element, index: usize, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, format!("collider {index}"), errors);
        let default_name = if index == 0 {
            "Main Collider"
        } else {
            "Secondary Collider"
        };
        Self {
            name: r.string("name", default_name),
            radius: r.f32("radius", 0.0),
            height: r.f32("height", 0.0),
            width: r.f32("width", 0.0),
            body_type: r.enumeration("bodytype", BodyType::Dynamic),
        }
    }

    /// Shape in px, `None` if invalid.
    pub fn shape(&self) -> Option<Shape> {
        Shape::from_size(self.radius, self.width, self.height)
    }
}

/// One `limb` (§6.3). Child elements (sprites, attacks, damage modifiers,
/// …) belong to other specs and are read from [`LimbParams::element`].
#[derive(Debug, Clone, PartialEq)]
pub struct LimbParams {
    /// `id`: slot index.
    pub id: i32,
    /// `name`.
    pub name: String,
    /// `type`.
    pub limb_type: LimbType,
    /// `secondarytype` (ladders).
    pub secondary_type: LimbType,
    /// `scale`: multiplies the ragdoll `limbscale`.
    pub scale: f32,
    /// `radius`, px.
    pub radius: f32,
    /// `width`, px.
    pub width: f32,
    /// `height`, px.
    pub height: f32,
    /// `density` as written (see [`LimbParams::body_density`]).
    pub density: f32,
    /// `friction`.
    pub friction: f32,
    /// `restitution`.
    pub restitution: f32,
    /// `angulardamping`.
    pub angular_damping: f32,
    /// `ignorecollisions`.
    pub ignore_collisions: bool,
    /// `pullpos`, px.
    pub pull_pos: [f32; 2],
    /// `stepoffset`, px.
    pub step_offset: [f32; 2],
    /// `refjoint`: joint index for the fish foot base.
    pub ref_joint: i32,
    /// `mouthpos`, relative to half the size.
    pub mouth_pos: [f32; 2],
    /// `eattorque`.
    pub eat_torque: f32,
    /// `eatimpulse`.
    pub eat_impulse: f32,
    /// `steerforce`.
    pub steer_force: f32,
    /// `flip`.
    pub flip: bool,
    /// `hide`.
    pub hide: bool,
    /// `constanttorque`.
    pub constant_torque: f32,
    /// `constantangle`, degrees (converted on use).
    pub constant_angle: f32,
    /// `ignoreconstantangle`.
    pub ignore_constant_angle: bool,
    /// `onlyapplyconstanttorquewhenmoving`.
    pub only_apply_constant_torque_when_moving: bool,
    /// `applytailangle`.
    pub apply_tail_angle: bool,
    /// `applysinemovement`.
    pub apply_sine_movement: bool,
    /// `sinefrequencymultiplier`.
    pub sine_frequency_multiplier: f32,
    /// `sineamplitudemultiplier`.
    pub sine_amplitude_multiplier: f32,
    /// `canentersubmarine` (only with ragdoll `Partial`).
    pub can_enter_submarine: bool,
    /// `severedfadeouttime`, s.
    pub severed_fade_out_time: f32,
    /// `healthindex`.
    pub health_index: i32,
    /// `blinkfrequency`.
    pub blink_frequency: f32,
    /// The other `blink…` attributes.
    pub blink: BlinkParams,
    /// The limb element, for the attributes and children other specs own.
    pub element: Element,
}

/// How a limb blinks (`animation.md` §3.8.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlinkParams {
    /// `blinkdurationin`, s.
    pub duration_in: f32,
    /// `blinkdurationout`, s.
    pub duration_out: f32,
    /// `blinkholdtime`, s.
    pub hold_time: f32,
    /// `blinkrotationin`, degrees.
    pub rotation_in: f32,
    /// `blinkrotationout`, degrees.
    pub rotation_out: f32,
    /// `blinkforce`.
    pub force: f32,
    /// `onlyblinkinwater`.
    pub only_in_water: bool,
    /// `blinktextureoffsetin` and `blinktextureoffsetout`: the sprite's
    /// origin, with `usetextureoffsetforblinking`.
    pub texture_offsets: Option<[[f32; 2]; 2]>,
    /// `blinktransitionin`.
    pub transition_in: Easing,
    /// `blinktransitionout`.
    pub transition_out: Easing,
}

impl BlinkParams {
    fn read(r: &mut Reader<'_>) -> Self {
        let offsets = ["blinktextureoffsetin", "blinktextureoffsetout"];
        Self {
            duration_in: r.f32("blinkdurationin", 0.2),
            duration_out: r.f32("blinkdurationout", 0.5),
            hold_time: r.f32("blinkholdtime", 0.0),
            rotation_in: r.f32("blinkrotationin", 0.0),
            rotation_out: r.f32("blinkrotationout", 45.0),
            force: r.f32("blinkforce", 50.0),
            only_in_water: r.bool("onlyblinkinwater", false),
            texture_offsets: r
                .bool("usetextureoffsetforblinking", false)
                .then(|| offsets.map(|n| r.vec2(n, [0.5; 2]))),
            transition_in: r.enumeration("blinktransitionin", Easing::Linear),
            transition_out: r.enumeration("blinktransitionout", Easing::Linear),
        }
    }
}

/// A curve from 0 to 1 (`TransitionMode` of the original's data).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Easing {
    /// Even.
    #[default]
    Linear,
    /// Slow at both ends.
    Smooth,
    /// Slower still at both ends.
    Smoother,
    /// A quarter of a cosine: slow start.
    EaseIn,
    /// A quarter of a sine: slow end.
    EaseOut,
    /// The square.
    Exponential,
}

impl XmlEnum for Easing {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("Linear", Self::Linear),
        ("Smooth", Self::Smooth),
        ("Smoother", Self::Smoother),
        ("EaseIn", Self::EaseIn),
        ("EaseOut", Self::EaseOut),
        ("Exponential", Self::Exponential),
    ];
    const KIND: &'static str = "transition mode";
}

impl Easing {
    /// The curve at `t` (0…1).
    pub fn at(self, t: f32) -> f32 {
        use std::f32::consts::FRAC_PI_2;
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3.0 - 2.0 * t),
            Self::Smoother => t * t * t * (t * (6.0 * t - 15.0) + 10.0),
            Self::EaseIn => 1.0 - (t * FRAC_PI_2).cos(),
            Self::EaseOut => (t * FRAC_PI_2).sin(),
            Self::Exponential => t * t,
        }
    }
}

impl LimbParams {
    pub(super) fn read(el: &Element, index: usize, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, format!("limb #{index}"), errors);
        Self {
            id: r.i32("id", -1),
            name: r.string("name", ""),
            limb_type: r.enumeration("type", LimbType::None),
            secondary_type: r.enumeration("secondarytype", LimbType::None),
            scale: r.f32("scale", 1.0),
            radius: r.f32("radius", 0.0),
            width: r.f32("width", 0.0),
            height: r.f32("height", 0.0),
            density: r.f32("density", 10.0),
            friction: r.f32("friction", 0.3),
            restitution: r.f32("restitution", 0.05),
            angular_damping: r.f32("angulardamping", 7.0),
            ignore_collisions: r.bool("ignorecollisions", false),
            pull_pos: r.vec2("pullpos", [0.0; 2]),
            step_offset: r.vec2("stepoffset", [0.0; 2]),
            ref_joint: r.i32("refjoint", -1),
            mouth_pos: r.vec2("mouthpos", [0.0; 2]),
            eat_torque: r.f32("eattorque", 50.0),
            eat_impulse: r.f32("eatimpulse", 2.0),
            steer_force: r.f32("steerforce", 0.0),
            flip: r.bool("flip", true),
            hide: r.bool("hide", false),
            constant_torque: r.f32("constanttorque", 0.0),
            constant_angle: r.f32("constantangle", 0.0),
            ignore_constant_angle: r.bool("ignoreconstantangle", false),
            only_apply_constant_torque_when_moving: r
                .bool("onlyapplyconstanttorquewhenmoving", false),
            apply_tail_angle: r.bool("applytailangle", false),
            apply_sine_movement: r.bool("applysinemovement", false),
            sine_frequency_multiplier: r.f32("sinefrequencymultiplier", 1.0),
            sine_amplitude_multiplier: r.f32("sineamplitudemultiplier", 1.0),
            can_enter_submarine: r.bool("canentersubmarine", true),
            severed_fade_out_time: r.f32("severedfadeouttime", 10.0),
            health_index: r.i32("healthindex", 0),
            blink_frequency: r.f32("blinkfrequency", 0.0),
            blink: BlinkParams::read(&mut r),
            element: r.element().clone(),
        }
    }

    /// Shape in px before any scale, `None` if invalid.
    pub fn shape(&self) -> Option<Shape> {
        Shape::from_size(self.radius, self.width, self.height)
    }

    /// `constantangle` in radians.
    pub fn constant_angle_radians(&self) -> f32 {
        self.constant_angle.to_radians()
    }

    /// Density of the body: `density` floored at [`MIN_DENSITY`].
    pub fn body_density(&self) -> f32 {
        if self.density > MIN_DENSITY {
            self.density
        } else {
            MIN_DENSITY
        }
    }

    /// Mass in kg for a ragdoll `limbscale`: the (repaired) shape in sim
    /// units × `scale` × `limbscale`, times the body density. UNVERIFIED
    /// until the physics parity harness confirms it (§7).
    pub fn mass(&self, limb_scale: f32) -> f32 {
        let shape = Shape::repaired(self.radius, self.width, self.height)
            .scaled(0.01 * self.scale * limb_scale);
        shape.mass_area() * self.body_density()
    }
}

/// One `joint` (§6.4).
#[derive(Debug, Clone, PartialEq)]
pub struct JointParams {
    /// `name`.
    pub name: String,
    /// `limb1`: limb id of body A.
    pub limb1: i32,
    /// `limb2`: limb id of body B.
    pub limb2: i32,
    /// `limb1anchor`, px.
    pub limb1_anchor: [f32; 2],
    /// `limb2anchor`, px.
    pub limb2_anchor: [f32; 2],
    /// `limitenabled`.
    pub limit_enabled: bool,
    /// `lowerlimit`, degrees as written (see [`JointParams::limits_radians`]).
    pub lower_limit: f32,
    /// `upperlimit`, degrees as written.
    pub upper_limit: f32,
    /// `stiffness`: revolute motor max torque.
    pub stiffness: f32,
    /// `scale`: anchor scale.
    pub scale: f32,
    /// `weldjoint`.
    pub weld_joint: bool,
    /// `canbesevered`.
    pub can_be_severed: bool,
    /// `canbeseveredalive`.
    pub can_be_severed_alive: bool,
    /// `severanceprobabilitymodifier`.
    pub severance_probability_modifier: f32,
    /// `breaksound`.
    pub break_sound: String,
}

impl JointParams {
    pub(super) fn read(el: &Element, index: usize, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(el, format!("joint {index}"), errors);
        Self {
            name: r.string("name", ""),
            limb1: r.i32("limb1", -1),
            limb2: r.i32("limb2", -1),
            limb1_anchor: r.vec2("limb1anchor", [1.0, 1.0]),
            limb2_anchor: r.vec2("limb2anchor", [1.0, 1.0]),
            limit_enabled: r.bool("limitenabled", true),
            lower_limit: r.f32("lowerlimit", 0.0),
            upper_limit: r.f32("upperlimit", 0.0),
            stiffness: r.f32("stiffness", 0.25),
            scale: r.f32("scale", 1.0),
            weld_joint: r.bool("weldjoint", false),
            can_be_severed: r.bool("canbesevered", true),
            can_be_severed_alive: r.bool("canbeseveredalive", true),
            severance_probability_modifier: r.f32("severanceprobabilitymodifier", 0.0),
            break_sound: r.string("breaksound", "gore"),
        }
    }

    /// (lower, upper) limits in radians, NaN read as 0 (not flipped).
    pub fn limits_radians(&self) -> (f32, f32) {
        let rad = |d: f32| if d.is_nan() { 0.0 } else { d.to_radians() };
        (rad(self.lower_limit), rad(self.upper_limit))
    }
}

/// A ragdoll parameter file (§6).
#[derive(Debug, Clone, PartialEq)]
pub struct RagdollParams {
    /// `limbscale`, clamped to [0.1, 2].
    pub limb_scale: f32,
    /// `jointscale`, clamped to [0.1, 2].
    pub joint_scale: f32,
    /// `colliderheightfromfloor`, px.
    pub collider_height_from_floor: f32,
    /// `impacttolerance`, m/s.
    pub impact_tolerance: f32,
    /// `canentersubmarine`.
    pub can_enter_submarine: CanEnterSubmarine,
    /// `canwalk`: grounded animations allowed.
    pub can_walk: bool,
    /// `draggable`.
    pub draggable: bool,
    /// `mainlimb`.
    pub main_limb: LimbType,
    /// `movementlerp` (humanoids only).
    pub movement_lerp: f32,
    /// `spritesheetorientation`, degrees.
    pub spritesheet_orientation: f32,
    /// `texture`.
    pub texture: String,
    /// `color`.
    pub color: [u8; 4],
    /// `texturescale`.
    pub texture_scale: f32,
    /// `sourcerectscale`.
    pub source_rect_scale: f32,
    /// Colliders in document order.
    pub colliders: Vec<ColliderParams>,
    /// Limbs sorted by `id` (stable).
    pub limbs: Vec<LimbParams>,
    /// Joints in document order.
    pub joints: Vec<JointParams>,
}

impl RagdollParams {
    /// Reads a ragdoll file's root element (after `override`). Value errors
    /// (§1.2 rule 5) go to `errors`.
    pub fn read(root: &Element, errors: &mut Vec<String>) -> Self {
        let mut r = Reader::new(root, "ragdoll".to_owned(), errors);
        let limb_scale = r.clamped("limbscale", 1.0, MIN_SCALE, MAX_SCALE);
        let joint_scale = r.clamped("jointscale", 1.0, MIN_SCALE, MAX_SCALE);
        let collider_height_from_floor = r.f32("colliderheightfromfloor", 45.0);
        let impact_tolerance = r.f32("impacttolerance", 50.0);
        let can_enter_submarine = r.enumeration("canentersubmarine", CanEnterSubmarine::True);
        let can_walk = r.bool("canwalk", true);
        let draggable = r.bool("draggable", true);
        let main_limb = r.enumeration("mainlimb", LimbType::Torso);
        let spritesheet_orientation = r.f32("spritesheetorientation", 0.0);
        let texture = r.string("texture", "");
        let color = if r.has("color") {
            color::parse_color_or_white(&r.string("color", ""))
        } else {
            [255; 4]
        };
        let texture_scale = r.f32("texturescale", 1.0);
        let source_rect_scale = r.f32("sourcerectscale", 1.0);
        // Read straight from the element with the helper getter, not as a
        // serialisable field (§6.1).
        let movement_lerp = match root.attr("movementlerp") {
            None => 0.4,
            Some(v) => values::parse_f32(v).unwrap_or_else(|e| {
                errors.push(format!("ragdoll: attribute \"movementlerp\": {e}"));
                0.4
            }),
        };
        let colliders = root
            .children_named("collider")
            .enumerate()
            .map(|(i, el)| ColliderParams::read(el, i, errors))
            .collect();
        let mut limbs: Vec<LimbParams> = root
            .children_named("limb")
            .enumerate()
            .map(|(i, el)| LimbParams::read(el, i, errors))
            .collect();
        limbs.sort_by_key(|l| l.id);
        let joints = root
            .children_named("joint")
            .enumerate()
            .map(|(i, el)| JointParams::read(el, i, errors))
            .collect();
        Self {
            limb_scale,
            joint_scale,
            collider_height_from_floor,
            impact_tolerance,
            can_enter_submarine,
            can_walk,
            draggable,
            main_limb,
            movement_lerp,
            spritesheet_orientation,
            texture,
            color,
            texture_scale,
            source_rect_scale,
            colliders,
            limbs,
            joints,
        }
    }

    /// Applies a variant's scaling (§3.3): both scales multiplied through
    /// the clamping setters; texture and source rect scale replaced when the
    /// variant's value is > 0.
    pub fn apply_variant_scale(&mut self, scale: &VariantScale) {
        self.limb_scale = clamp(
            self.limb_scale * scale.scale_multiplier,
            MIN_SCALE,
            MAX_SCALE,
        );
        self.joint_scale = clamp(
            self.joint_scale * scale.scale_multiplier,
            MIN_SCALE,
            MAX_SCALE,
        );
        if scale.texture_scale > 0.0 {
            self.texture_scale = scale.texture_scale;
        }
        if scale.source_rect_scale > 0.0 {
            self.source_rect_scale = scale.source_rect_scale;
        }
    }

    /// Collider height above the floor in sim units (× 0.01 × `jointscale`).
    pub fn collider_height_from_floor_sim(&self) -> f32 {
        self.collider_height_from_floor * 0.01 * self.joint_scale
    }

    /// The first limb (lowest id) of a type.
    pub fn limb_of_type(&self, limb_type: LimbType) -> Option<&LimbParams> {
        self.limbs.iter().find(|l| l.limb_type == limb_type)
    }

    /// Sum of the limb masses (§7; UNVERIFIED).
    pub fn total_mass(&self) -> f32 {
        self.limbs.iter().map(|l| l.mass(self.limb_scale)).sum()
    }

    /// The problems `ragdoll.md` §2 reports when this ragdoll is built (§9):
    /// limb ids, shapes, joint limb indices, main limb.
    pub fn validate(&self) -> Vec<String> {
        let mut out = Vec::new();
        let count = self.limbs.len();
        for (i, l) in self.limbs.iter().enumerate() {
            if l.id < 0 || l.id > 255 || l.id as usize >= count {
                out.push(format!(
                    "limb id {} is out of range (0..{count}); the character cannot be created",
                    l.id
                ));
            } else if l.id as usize != i {
                out.push(format!(
                    "limb ids are not 0..{count} (duplicate or missing id near {})",
                    l.id
                ));
            }
            if l.shape().is_none() {
                out.push(format!(
                    "limb {} has no valid size; radius {REPAIR_RADIUS} px is used",
                    l.id
                ));
            }
        }
        for (i, c) in self.colliders.iter().enumerate() {
            if c.shape().is_none() {
                out.push(format!(
                    "collider {i} has no valid size; no further colliders are created"
                ));
                break;
            }
        }
        for (i, j) in self.joints.iter().enumerate() {
            let in_range = |id: i32| id >= 0 && (id as usize) < count;
            if !in_range(j.limb1) || !in_range(j.limb2) {
                out.push(format!(
                    "joint {i} connects limbs {} and {}, out of range; the joint is skipped",
                    j.limb1, j.limb2
                ));
            }
        }
        let valid = |l: &&LimbParams| !l.ignore_collisions && !l.hide;
        if !self.limbs.is_empty() && !self.limbs.iter().any(|l| valid(&l)) {
            out.push("no valid main limb; limb 0 is used".to_owned());
        }
        out
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Animation parameter files, one per animation type.
//!
//! Rules: `docs/specs/character-params.md` §5 (fields, defaults, units,
//! degree conversion) and §4.2 step 5 (unloaded params). Lengths are sim
//! metres unless noted; the controller that uses them is `animation.md`.

use abyssal_xml::Element;

use super::read::{Reader, XmlEnum, serialized_f32, serialized_i32};

/// `animationtype` of an animation file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)] // The names are the data format's.
pub enum AnimationType {
    NotDefined,
    Walk,
    Run,
    SwimSlow,
    SwimFast,
    Crouch,
}

impl XmlEnum for AnimationType {
    const NAMES: &'static [(&'static str, Self)] = &[
        ("NotDefined", Self::NotDefined),
        ("Walk", Self::Walk),
        ("Run", Self::Run),
        ("SwimSlow", Self::SwimSlow),
        ("SwimFast", Self::SwimFast),
        ("Crouch", Self::Crouch),
    ];
    const KIND: &'static str = "animation type";
}

impl AnimationType {
    /// The name used in default file names (`HumanWalk`).
    pub fn name(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(_, t)| *t == self)
            .map_or("NotDefined", |(n, _)| n)
    }

    /// A type by name (letter case ignored).
    pub fn parse_name(name: &str) -> Option<Self> {
        Self::NAMES
            .iter()
            .find(|(n, t)| *t != Self::NotDefined && n.eq_ignore_ascii_case(name.trim()))
            .map(|(_, t)| *t)
    }

    /// Walk, Run or Crouch.
    pub fn is_grounded(self) -> bool {
        matches!(self, Self::Walk | Self::Run | Self::Crouch)
    }

    /// SwimSlow or SwimFast.
    pub fn is_swimming(self) -> bool {
        matches!(self, Self::SwimSlow | Self::SwimFast)
    }

    /// Reads a root's `animationtype` the way the lookup filters files.
    pub(crate) fn of_root(root: &Element) -> Self {
        root.attributes
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case("animationtype"))
            .rev()
            .find_map(|(_, v)| Self::parse(v))
            .unwrap_or(Self::NotDefined)
    }

    /// The types a character uses (§4.2): humanoids all five, fish the two
    /// swim types plus Walk and Run when the ragdoll can walk.
    pub fn used_by(humanoid: bool, can_walk: bool) -> &'static [Self] {
        if humanoid {
            &[
                Self::Walk,
                Self::Run,
                Self::Crouch,
                Self::SwimSlow,
                Self::SwimFast,
            ]
        } else if can_walk {
            &[Self::Walk, Self::Run, Self::SwimSlow, Self::SwimFast]
        } else {
            &[Self::SwimSlow, Self::SwimFast]
        }
    }
}

/// Fields of every animation type (§5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct CommonAnimation {
    /// `animationtype`.
    pub animation_type: AnimationType,
    /// `movementspeed`, m/s.
    pub movement_speed: f32,
    /// `cyclespeed`.
    pub cycle_speed: f32,
    /// `headangle`, radians; NaN = not set.
    pub head_angle: f32,
    /// `torsoangle`, radians; NaN = not set.
    pub torso_angle: f32,
    /// `headtorque`.
    pub head_torque: f32,
    /// `torsotorque`.
    pub torso_torque: f32,
    /// `foottorque`.
    pub foot_torque: f32,
    /// `armikstrength`.
    pub arm_ik_strength: f32,
    /// `handikstrength`.
    pub hand_ik_strength: f32,
}

impl CommonAnimation {
    fn read(r: &mut Reader<'_>) -> Self {
        Self {
            animation_type: r.enumeration("animationtype", AnimationType::NotDefined),
            movement_speed: r.f32("movementspeed", 1.0),
            cycle_speed: r.f32("cyclespeed", 1.0),
            head_angle: r.degrees("headangle", f32::NAN),
            torso_angle: r.degrees("torsoangle", f32::NAN),
            head_torque: r.f32("headtorque", 50.0),
            torso_torque: r.f32("torsotorque", 50.0),
            foot_torque: r.f32("foottorque", 25.0),
            arm_ik_strength: r.f32("armikstrength", 1.0),
            hand_ik_strength: r.f32("handikstrength", 1.0),
        }
    }
}

/// Fields of Walk, Run and Crouch for humanoids and fish (§5.2).
#[derive(Debug, Clone, PartialEq)]
pub struct GroundedAnimation {
    /// `stepsize`, m (× jointscale on use).
    pub step_size: [f32; 2],
    /// `headposition`, m above the floor (× jointscale).
    pub head_position: f32,
    /// `torsoposition`, m above the floor (× jointscale).
    pub torso_position: f32,
    /// `stepliftheadmultiplier`.
    pub step_lift_head_multiplier: f32,
    /// `stepliftamount`, cm (÷ 100 on use).
    pub step_lift_amount: f32,
    /// `stepliftoffset` (× π on use).
    pub step_lift_offset: f32,
    /// `stepliftfrequency`.
    pub step_lift_frequency: f32,
    /// `backwardsmovementmultiplier`.
    pub backwards_movement_multiplier: f32,
    /// `climbspeed`, m/s.
    pub climb_speed: f32,
    /// `slidespeed`, m/s.
    pub slide_speed: f32,
    /// `climbbodymoveforce`.
    pub climb_body_move_force: f32,
    /// `climbbodymovedistance`.
    pub climb_body_move_distance: f32,
    /// `climbhandmoveforce`.
    pub climb_hand_move_force: f32,
    /// `climbfootmoveforce`.
    pub climb_foot_move_force: f32,
    /// `climbstepheight`, px (÷ 100 on use, not × jointscale).
    pub climb_step_height: f32,
}

impl GroundedAnimation {
    fn read(r: &mut Reader<'_>) -> Self {
        // Run files get other climbing defaults before their attributes are
        // read (§5.2).
        let run = AnimationType::of_root(r.element()) == AnimationType::Run;
        let (climb_speed, step_height, slide_speed) = if run {
            (2.0, 60.0, 4.0)
        } else {
            (1.0, 30.0, 2.0)
        };
        Self {
            step_size: r.vec2("stepsize", [1.0, 1.0]),
            head_position: r.f32("headposition", 0.0),
            torso_position: r.f32("torsoposition", 0.0),
            step_lift_head_multiplier: r.f32("stepliftheadmultiplier", 1.0),
            step_lift_amount: r.f32("stepliftamount", 0.0),
            step_lift_offset: r.f32("stepliftoffset", 0.5),
            step_lift_frequency: r.f32("stepliftfrequency", 2.0),
            backwards_movement_multiplier: r.f32("backwardsmovementmultiplier", 0.75),
            climb_speed: r.f32("climbspeed", climb_speed),
            slide_speed: r.f32("slidespeed", slide_speed),
            climb_body_move_force: r.f32("climbbodymoveforce", 10.5),
            climb_body_move_distance: r.f32("climbbodymovedistance", 1.0),
            climb_hand_move_force: r.f32("climbhandmoveforce", 5.2),
            climb_foot_move_force: r.f32("climbfootmoveforce", 10.0),
            climb_step_height: r.f32("climbstepheight", step_height),
        }
    }
}

/// Fields of SwimSlow and SwimFast for humanoids and fish (§5.4).
#[derive(Debug, Clone, PartialEq)]
pub struct SwimAnimation {
    /// `steertorque`.
    pub steer_torque: f32,
    /// `legtorque` (unused by the fish controller).
    pub leg_torque: f32,
}

impl SwimAnimation {
    fn read(r: &mut Reader<'_>) -> Self {
        Self {
            steer_torque: r.f32("steertorque", 25.0),
            leg_torque: r.f32("legtorque", 25.0),
        }
    }
}

/// Humanoid Walk, Run and Crouch fields (§5.3).
#[derive(Debug, Clone, PartialEq)]
pub struct HumanoidGrounded {
    /// `getupforce` (÷ jointscale on use).
    pub get_up_force: f32,
    /// `headleanamount`.
    pub head_lean_amount: f32,
    /// `torsoleanamount`.
    pub torso_lean_amount: f32,
    /// `footmovestrength`.
    pub foot_move_strength: f32,
    /// `footlifthorizontalfactor`.
    pub foot_lift_horizontal_factor: f32,
    /// `stepsizewhenstanding`, m; (0, 0) = 0.2 × step size.
    pub step_size_when_standing: [f32; 2],
    /// `footangle`, radians.
    pub foot_angle: f32,
    /// `footmoveoffset` (× jointscale).
    pub foot_move_offset: [f32; 2],
    /// `legbendtorque`.
    pub leg_bend_torque: f32,
    /// `handmoveamount` (not scaled).
    pub hand_move_amount: [f32; 2],
    /// `handmoveoffset` (× jointscale).
    pub hand_move_offset: [f32; 2],
    /// `handclampy`.
    pub hand_clamp_y: f32,
    /// `armmovestrength`.
    pub arm_move_strength: f32,
    /// `handmovestrength`.
    pub hand_move_strength: f32,
    /// `fixedheadangle`.
    pub fixed_head_angle: bool,
    /// Crouch-only fields; `None` for Walk and Run.
    pub crouch: Option<CrouchExtras>,
}

/// Fields only the Crouch type has (§5.3).
#[derive(Debug, Clone, PartialEq)]
pub struct CrouchExtras {
    /// `movedownamountwhenstationary`, m.
    pub move_down_amount_when_stationary: f32,
    /// `extraheadanglewhenstationary`, used as radians as written.
    pub extra_head_angle_when_stationary: f32,
    /// `extratorsoanglewhenstationary`, used as radians as written.
    pub extra_torso_angle_when_stationary: f32,
}

impl HumanoidGrounded {
    fn read(r: &mut Reader<'_>, crouch: bool) -> Self {
        Self {
            get_up_force: r.f32("getupforce", 0.3),
            head_lean_amount: r.f32("headleanamount", 0.25),
            torso_lean_amount: r.f32("torsoleanamount", 0.25),
            foot_move_strength: r.f32("footmovestrength", 15.0),
            foot_lift_horizontal_factor: r.f32("footlifthorizontalfactor", 0.0),
            step_size_when_standing: r.vec2("stepsizewhenstanding", [0.0; 2]),
            foot_angle: r.degrees("footangle", 0.0),
            foot_move_offset: r.vec2("footmoveoffset", [0.0; 2]),
            leg_bend_torque: r.f32("legbendtorque", 10.0),
            hand_move_amount: r.vec2("handmoveamount", [0.4, 0.15]),
            hand_move_offset: r.vec2("handmoveoffset", [-0.15, 0.0]),
            hand_clamp_y: r.f32("handclampy", -1.0),
            arm_move_strength: r.f32("armmovestrength", 1.0),
            hand_move_strength: r.f32("handmovestrength", 1.0),
            fixed_head_angle: r.bool("fixedheadangle", true),
            crouch: crouch.then(|| CrouchExtras {
                move_down_amount_when_stationary: r.f32("movedownamountwhenstationary", 0.0),
                // Not converted: the original uses these as radians (§1.3).
                extra_head_angle_when_stationary: r.f32("extraheadanglewhenstationary", 0.0),
                extra_torso_angle_when_stationary: r.f32("extratorsoanglewhenstationary", 0.0),
            }),
        }
    }
}

/// Humanoid SwimSlow and SwimFast fields (§5.5).
#[derive(Debug, Clone, PartialEq)]
pub struct HumanoidSwim {
    /// `legmoveamount`.
    pub leg_move_amount: f32,
    /// `legcyclelength`.
    pub leg_cycle_length: f32,
    /// `footangle`, radians.
    pub foot_angle: f32,
    /// `handmoveamount` (x/y swapped on use).
    pub hand_move_amount: [f32; 2],
    /// `handcyclespeed`, degrees per tick.
    pub hand_cycle_speed: f32,
    /// `handmoveoffset` (swapped on use).
    pub hand_move_offset: [f32; 2],
    /// `armmovestrength`.
    pub arm_move_strength: f32,
    /// `handmovestrength`.
    pub hand_move_strength: f32,
    /// `fixedheadangle`.
    pub fixed_head_angle: bool,
}

impl HumanoidSwim {
    fn read(r: &mut Reader<'_>) -> Self {
        Self {
            leg_move_amount: r.f32("legmoveamount", 0.5),
            leg_cycle_length: r.f32("legcyclelength", 5.0),
            foot_angle: r.degrees("footangle", 0.0),
            hand_move_amount: r.vec2("handmoveamount", [0.5, 0.1]),
            hand_cycle_speed: r.f32("handcyclespeed", 5.0),
            hand_move_offset: r.vec2("handmoveoffset", [0.0; 2]),
            arm_move_strength: r.f32("armmovestrength", 1.0),
            hand_move_strength: r.f32("handmovestrength", 1.0),
            fixed_head_angle: r.bool("fixedheadangle", true),
        }
    }
}

/// Fish Walk and Run fields (§5.6).
#[derive(Debug, Clone, PartialEq)]
pub struct FishGrounded {
    /// `flip`.
    pub flip: bool,
    /// `flipcooldown`, s.
    pub flip_cooldown: f32,
    /// `flipdelay`, s.
    pub flip_delay: f32,
    /// `headmoveforce`.
    pub head_move_force: f32,
    /// `torsomoveforce`.
    pub torso_move_force: f32,
    /// `footmoveforce`.
    pub foot_move_force: f32,
    /// `tailtorque`.
    pub tail_torque: f32,
    /// `legtorque`: constant leg torque.
    pub leg_torque: f32,
    /// `colliderstandangle`, radians.
    pub collider_stand_angle: f32,
    /// `footangles`: limb id → angle in radians, in written order.
    pub foot_angles: Vec<(i32, f32)>,
    /// `tailangle`, radians; NaN = not set.
    pub tail_angle: f32,
}

impl FishGrounded {
    fn read(r: &mut Reader<'_>) -> Self {
        Self {
            flip: r.bool("flip", true),
            flip_cooldown: r.f32("flipcooldown", 1.0),
            flip_delay: r.f32("flipdelay", 0.5),
            head_move_force: r.f32("headmoveforce", 10.0),
            torso_move_force: r.f32("torsomoveforce", 10.0),
            foot_move_force: r.f32("footmoveforce", 8.0),
            tail_torque: r.f32("tailtorque", 50.0),
            leg_torque: r.f32("legtorque", 0.0),
            collider_stand_angle: r.degrees("colliderstandangle", 0.0),
            foot_angles: read_foot_angles(r),
            tail_angle: r.degrees("tailangle", f32::NAN),
        }
    }
}

/// Fish SwimSlow and SwimFast fields (§5.7).
#[derive(Debug, Clone, PartialEq)]
pub struct FishSwim {
    /// `usesinemovement`.
    pub use_sine_movement: bool,
    /// `flip`.
    pub flip: bool,
    /// `flipcooldown`, s.
    pub flip_cooldown: f32,
    /// `flipdelay`, s.
    pub flip_delay: f32,
    /// `mirror`.
    pub mirror: bool,
    /// `mirrorlerp`.
    pub mirror_lerp: bool,
    /// `waveamplitude`.
    pub wave_amplitude: f32,
    /// `wavelength` (× jointscale on use).
    pub wave_length: f32,
    /// `rotatetowardsmovement`.
    pub rotate_towards_movement: bool,
    /// `tailtorque`.
    pub tail_torque: f32,
    /// `tailtorquemultiplier`.
    pub tail_torque_multiplier: f32,
    /// `footangles`: limb id → angle in radians.
    pub foot_angles: Vec<(i32, f32)>,
    /// `updateanimationwhennotmoving`.
    pub update_animation_when_not_moving: bool,
    /// `tailangle`, radians; NaN = not set.
    pub tail_angle: f32,
}

impl FishSwim {
    fn read(r: &mut Reader<'_>) -> Self {
        Self {
            use_sine_movement: r.bool("usesinemovement", false),
            flip: r.bool("flip", true),
            flip_cooldown: r.f32("flipcooldown", 1.0),
            flip_delay: r.f32("flipdelay", 0.5),
            mirror: r.bool("mirror", true),
            mirror_lerp: r.bool("mirrorlerp", true),
            wave_amplitude: r.f32("waveamplitude", 5.0),
            wave_length: r.f32("wavelength", 10.0),
            rotate_towards_movement: r.bool("rotatetowardsmovement", true),
            tail_torque: r.f32("tailtorque", 50.0),
            tail_torque_multiplier: r.f32("tailtorquemultiplier", 1.0),
            foot_angles: read_foot_angles(r),
            update_animation_when_not_moving: r.bool("updateanimationwhennotmoving", false),
            tail_angle: r.degrees("tailangle", f32::NAN),
        }
    }
}

/// Parses `footangles` (§5.6): `id: angle` pairs separated by `,`, angles
/// kept as radians. A bad pair is reported and skipped; a repeated id
/// replaces the earlier angle.
fn read_foot_angles(r: &mut Reader<'_>) -> Vec<(i32, f32)> {
    let text = r.string("footangles", "");
    let mut out: Vec<(i32, f32)> = Vec::new();
    if text.trim().is_empty() {
        return out;
    }
    for pair in text.split(',') {
        let parsed = pair
            .split_once(':')
            .and_then(|(id, angle)| Some((serialized_i32(id)?, serialized_f32(angle)?)));
        match parsed {
            Some((id, angle)) => match out.iter_mut().find(|(i, _)| *i == id) {
                Some(existing) => existing.1 = angle,
                None => out.push((id, angle)),
            },
            None => r.report(format!("invalid footangles pair {pair:?}")),
        }
    }
    out
}

/// Type-specific fields of an animation, chosen by the requested type and
/// whether the character is humanoid.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimationDetail {
    /// Humanoid Walk, Run or Crouch.
    HumanoidGrounded(GroundedAnimation, HumanoidGrounded),
    /// Humanoid SwimSlow or SwimFast.
    HumanoidSwim(SwimAnimation, HumanoidSwim),
    /// Fish Walk or Run.
    FishGrounded(GroundedAnimation, FishGrounded),
    /// Fish SwimSlow or SwimFast.
    FishSwim(SwimAnimation, FishSwim),
    /// A type the character cannot have (fish Crouch, `NotDefined`): only the
    /// common fields.
    None,
}

/// One animation parameter set.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationParams {
    /// The type this set was requested as.
    pub requested: AnimationType,
    /// False when the file failed to load: every field is zero except the
    /// NaN angles (§4.2 step 5).
    pub loaded: bool,
    /// Fields of every type.
    pub common: CommonAnimation,
    /// Type-specific fields.
    pub detail: AnimationDetail,
}

impl AnimationParams {
    /// Reads an animation file's root (after `override`) as type `requested`
    /// for a humanoid or fish character.
    pub fn read(
        root: &Element,
        requested: AnimationType,
        humanoid: bool,
        errors: &mut Vec<String>,
    ) -> Self {
        let mut r = Reader::new(root, format!("{} animation", requested.name()), errors);
        Self::read_with(&mut r, requested, humanoid, true)
    }

    /// The params object of a file that failed to load.
    pub fn unloaded(requested: AnimationType, humanoid: bool) -> Self {
        let empty = Element::default();
        let mut errors = Vec::new();
        let mut r = Reader::unloaded(&empty, &mut errors);
        Self::read_with(&mut r, requested, humanoid, false)
    }

    fn read_with(
        r: &mut Reader<'_>,
        requested: AnimationType,
        humanoid: bool,
        loaded: bool,
    ) -> Self {
        let common = CommonAnimation::read(r);
        let detail = match (humanoid, requested) {
            (true, t) if t.is_grounded() => AnimationDetail::HumanoidGrounded(
                GroundedAnimation::read(r),
                HumanoidGrounded::read(r, t == AnimationType::Crouch),
            ),
            (true, t) if t.is_swimming() => {
                AnimationDetail::HumanoidSwim(SwimAnimation::read(r), HumanoidSwim::read(r))
            }
            (false, AnimationType::Walk | AnimationType::Run) => {
                AnimationDetail::FishGrounded(GroundedAnimation::read(r), FishGrounded::read(r))
            }
            (false, t) if t.is_swimming() => {
                AnimationDetail::FishSwim(SwimAnimation::read(r), FishSwim::read(r))
            }
            _ => AnimationDetail::None,
        };
        Self {
            requested,
            loaded,
            common,
            detail,
        }
    }

    /// Grounded fields, for Walk, Run and Crouch.
    pub fn grounded(&self) -> Option<&GroundedAnimation> {
        match &self.detail {
            AnimationDetail::HumanoidGrounded(g, _) | AnimationDetail::FishGrounded(g, _) => {
                Some(g)
            }
            _ => None,
        }
    }

    /// Swim fields, for SwimSlow and SwimFast.
    pub fn swim(&self) -> Option<&SwimAnimation> {
        match &self.detail {
            AnimationDetail::HumanoidSwim(s, _) | AnimationDetail::FishSwim(s, _) => Some(s),
            _ => None,
        }
    }
}

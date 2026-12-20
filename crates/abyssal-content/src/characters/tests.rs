// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of `docs/specs/character-params.md` §10 with hand-written fixtures.

use std::f32::consts::{FRAC_PI_2, PI};
use std::path::{Path, PathBuf};

use abyssal_xml::Document;

use super::*;

/// In-memory files. Content paths are relative to `/`; `%ModDir%` maps to
/// `/mod<package>`. Lookups ignore case.
struct MemFs {
    files: Vec<(String, String)>,
}

impl MemFs {
    fn new(files: &[(&str, &str)]) -> Self {
        Self {
            files: files
                .iter()
                .map(|(p, c)| (format!("/{p}"), (*c).to_owned()))
                .collect(),
        }
    }

    fn normalize(package: usize, raw: &str) -> String {
        let raw = raw.replace('\\', "/");
        let lower = raw.to_ascii_lowercase();
        let path = match lower.strip_prefix("%moddir%") {
            Some(_) => format!("/mod{package}/{}", &raw[8..]),
            None => format!("/{raw}"),
        };
        let mut out = String::new();
        for c in path.chars() {
            if !(c == '/' && out.ends_with('/')) {
                out.push(c);
            }
        }
        out.trim_end_matches('/').to_owned()
    }
}

impl CharacterFs for MemFs {
    fn resolve(&self, package: usize, raw: &str) -> Option<PathBuf> {
        let wanted = Self::normalize(package, raw).to_lowercase();
        for (path, _) in &self.files {
            let lower = path.to_lowercase();
            if lower == wanted {
                return Some(PathBuf::from(path));
            }
            if lower.starts_with(&format!("{wanted}/")) {
                return Some(PathBuf::from(&path[..wanted.len()]));
            }
        }
        None
    }

    fn list_files(&self, dir: &Path) -> Vec<PathBuf> {
        self.files
            .iter()
            .map(|(p, _)| PathBuf::from(p))
            .filter(|p| p.parent() == Some(dir))
            .collect()
    }

    fn load(&self, path: &Path) -> Result<Document, String> {
        let text = self
            .files
            .iter()
            .find(|(p, _)| Path::new(p) == path)
            .map(|(_, c)| c)
            .ok_or_else(|| format!("{} not found", path.display()))?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const FISH: &str = r#"<Character SpeciesName="Fish" humanoid="false" Noise="80" unknownattr="x">
  <health vitality="100"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
  <ai combatstrength="100">
    <target tag="human" state="Attack" priority="10"/>
    <target tag="dead" state="Eat" priority="1"/>
    <target tag="human" state="Avoid" priority="2"/>
  </ai>
</Character>"#;

const FISH_RAGDOLL: &str = r#"<Ragdoll type="fish" limbscale="0.5" jointscale="0.5" canwalk="true" mainlimb="Head" canentersubmarine="partial" bogus="1" colliderheightfromfloor="40" spritesheetorientation="90">
  <collider radius="30" height="110"/>
  <collider radius="30" height="80" name="Crouch"/>
  <limb id="2" type="LeftArm" width="30" height="77" density="12" mass="3"/>
  <limb id="0" type="Torso" radius="30" height="70"/>
  <limb id="1" type="Head" radius="45" scale="0.5" constantangle="90"/>
  <joint limb1="0" limb2="1" lowerlimit="-30" upperlimit="60" limb1anchor="0,30"/>
  <joint limb1="0" limb2="2" weldjoint="true" upperlimit="NaN"/>
</Ragdoll>"#;

const SMALL: &str = r#"<Charactervariant inherit="Fish" speciesname="Fish_small" texture="small.png">
  <health vitality="40"/>
  <ragdoll scalemultiplier="0.5" texturescale="1.0" sourcerectscale="0.5" impacttolerance="60"/>
  <animations folder="Content/Characters/Variants/Fish_small/Animations/"/>
  <attack damagemultiplier="0.5"/>
  <ai>
    <target tag="human" state="Flee" priority="5"/>
    <target tag="human" state="Hide" priority="3"/>
    <target tag="human" state="New" priority="1"/>
    <target tag="item" state="Eat"/>
  </ai>
</Charactervariant>"#;

fn fish_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Content/Characters/Fish/Fish.xml", FISH),
        (
            "Content/Characters/Fish/Ragdolls/AAA_other.xml",
            r#"<Ragdoll limbscale="1"><limb id="0" radius="5"/></Ragdoll>"#,
        ),
        (
            "Content/Characters/Fish/Ragdolls/FishDefaultRagdoll.xml",
            FISH_RAGDOLL,
        ),
        (
            "Content/Characters/Fish/Animations/FishWalk.xml",
            r#"<FishWalk animationtype="Walk" movementspeed="1.5" headangle="90" footangles="10: 1.5707964, 3: 0" colliderstandangle="90" stepsize="1,2,3"/>"#,
        ),
        (
            "Content/Characters/Fish/Animations/FishRun.xml",
            r#"<FishRun AnimationType="run" movementspeed="5"/>"#,
        ),
        (
            "Content/Characters/Fish/Animations/FishSwimSlow.xml",
            r#"<FishSwimSlow animationtype="SwimSlow" movementspeed="4" tailangle="NaN" mirror="False"/>"#,
        ),
        // Sorted before FishSwimFast.xml, but the exact name wins.
        (
            "Content/Characters/Fish/Animations/AAA.xml",
            r#"<X animationtype="SwimFast" movementspeed="99"/>"#,
        ),
        // Root name differs from the type: irrelevant.
        (
            "Content/Characters/Fish/Animations/FishSwimFast.xml",
            r#"<FishSwimSlow animationtype="SwimFast" movementspeed="8"/>"#,
        ),
        (
            "Content/Characters/Variants/Fish_small/Fish_small.xml",
            SMALL,
        ),
        (
            "Content/Characters/Variants/Fish_small/Animations/b_swim.xml",
            r#"<A animationtype="SwimFast" movementspeed="3"/>"#,
        ),
        (
            "Content/Characters/Variants/Fish_small/Animations/a_swim.xml",
            r#"<A animationtype="SwimFast" movementspeed="2"/>"#,
        ),
        (
            "Content/Characters/Variants/Fish_plain/Fish_plain.xml",
            r#"<Charactervariant inherit="fish" speciesname="Fish_plain"><health/></Charactervariant>"#,
        ),
        (
            "Content/Characters/Variants/Fish_tiny/Fish_tiny.xml",
            r#"<Charactervariant inherit="fish_small" speciesname="Fish_tiny"><health/></Charactervariant>"#,
        ),
    ]
}

struct Loaded {
    docs: Vec<(String, Document)>,
}

impl Loaded {
    /// Parses the character files among `files` (roots `Character…` or
    /// `override`).
    fn new(files: &[(&str, &str)]) -> Self {
        let docs = files
            .iter()
            // Broken files are other content's concern (read by `MemFs`).
            .filter_map(|(p, c)| Document::parse(c).ok().map(|d| ((*p).to_owned(), d)))
            .filter(|(_, d)| {
                let name = d.root.name.to_ascii_lowercase();
                name.starts_with("character") || name == "override"
            })
            .collect();
        Self { docs }
    }

    fn files(&self, vanilla: bool) -> Vec<CharacterFile<'_>> {
        self.docs
            .iter()
            .map(|(p, d)| CharacterFile {
                root: &d.root,
                priority: 0,
                package: "Vanilla",
                file: p.clone(),
                path: PathBuf::from(format!("/{p}")),
                vanilla,
            })
            .collect()
    }
}

fn build(files: &[(&str, &str)], vanilla: bool) -> CharacterPrefabs {
    let fs = MemFs::new(files);
    let loaded = Loaded::new(files);
    CharacterPrefabs::build(&loaded.files(vanilla), &fs)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn defaults_unknown_attributes_and_case() {
    let p = build(&fish_files(), true);
    assert!(p.errors.is_empty(), "{:#?}", p.errors);
    let fish = p.get("FISH").unwrap();
    assert_eq!(fish.identifier, "Fish");
    assert!(!fish.params.humanoid);
    assert_eq!(fish.params.noise, 80.0);
    assert_eq!(fish.params.visibility, 100.0);
    assert!(fish.params.can_climb && fish.params.can_eat);
    assert_eq!(fish.params.eating_speed, 10.0);
    assert_eq!(fish.params.simple_physics_distance_outdoors, 10_000.0);
    assert_eq!(fish.params.simple_physics_distance_offscreen, -1.0);

    let r = p.ragdoll("fish").unwrap();
    // Substring match on the default name beats the first file.
    assert!(
        p.ragdolls[fish.ragdoll.unwrap()]
            .source
            .ends_with("FishDefaultRagdoll.xml")
    );
    assert_eq!(r.can_enter_submarine, CanEnterSubmarine::Partial);
    assert_eq!(r.main_limb, LimbType::Head);
    assert_eq!(r.impact_tolerance, 50.0);
    assert!(r.draggable);
    assert_eq!(r.movement_lerp, 0.4);
    assert_eq!(r.colliders[0].name, "Main Collider");
    assert_eq!(r.colliders[1].name, "Crouch");
    assert_eq!(r.colliders[0].body_type, BodyType::Dynamic);
    assert!(close(r.collider_height_from_floor_sim(), 0.2));
    // Limbs sorted by id; joints in document order.
    let ids: Vec<i32> = r.limbs.iter().map(|l| l.id).collect();
    assert_eq!(ids, [0, 1, 2]);
    assert_eq!(r.limbs[2].density, 12.0);
    assert_eq!(r.limbs[0].density, 10.0);
    assert_eq!(r.limbs[0].friction, 0.3);
    assert_eq!(r.limbs[0].angular_damping, 7.0);
    assert!(r.limbs[0].flip);
    assert_eq!(r.limbs[0].ref_joint, -1);
    assert_eq!(
        r.limbs[0].shape(),
        Some(Shape::Capsule {
            radius: 30.0,
            height: 70.0
        })
    );
    assert_eq!(r.limbs[1].shape(), Some(Shape::Circle { radius: 45.0 }));
    assert_eq!(
        r.limbs[2].shape(),
        Some(Shape::Rectangle {
            width: 30.0,
            height: 77.0
        })
    );
    assert_eq!(r.joints[0].limb1_anchor, [0.0, 30.0]);
    assert_eq!(r.joints[0].limb2_anchor, [1.0, 1.0]);
    assert_eq!(r.joints[0].stiffness, 0.25);
    assert_eq!(r.joints[0].break_sound, "gore");
    assert!(r.joints[1].weld_joint && r.joints[1].limit_enabled);
    assert!(r.validate().is_empty(), "{:?}", r.validate());
}

#[test]
fn masses_follow_the_shape_rules() {
    // Human torso of §7.1: r 30, h 70, ρ 10 at limbscale 0.5 → 2.464 kg.
    let p = build(&fish_files(), true);
    let r = p.ragdoll("fish").unwrap();
    assert!((r.limbs[0].mass(0.5) - 2.464).abs() < 0.001);
    assert!((r.limbs[2].mass(0.5) - 0.693).abs() < 0.001);
    // Head scale 0.5: r 45 → 0.1125 m.
    assert!((r.limbs[1].mass(0.5) - 0.398).abs() < 0.001);
    assert!(p.get("fish").unwrap().is_containable(r));
}

#[test]
fn clamps_and_variant_scale() {
    let doc = Document::parse(r#"<Ragdoll limbscale="0.05" jointscale="3"/>"#).unwrap();
    let mut errors = Vec::new();
    let mut r = RagdollParams::read(&doc.root, &mut errors);
    assert_eq!((r.limb_scale, r.joint_scale), (0.1, 2.0));
    r.apply_variant_scale(&VariantScale {
        scale_multiplier: 0.5,
        ..VariantScale::default()
    });
    assert_eq!((r.limb_scale, r.joint_scale), (0.1, 1.0));
    assert_eq!(r.texture_scale, 1.0);

    let p = build(&fish_files(), true);
    let small = p.scaled_ragdoll("fish_small").unwrap();
    assert_eq!((small.limb_scale, small.joint_scale), (0.25, 0.25));
    assert_eq!(small.texture_scale, 1.0);
    assert_eq!(small.source_rect_scale, 0.5);
    let prefab = p.get("fish_small").unwrap();
    assert_eq!(prefab.impact_tolerance(&small), 60.0);
    assert_eq!(p.get("fish").unwrap().impact_tolerance(&small), 50.0);
    let v = prefab.variant.as_ref().unwrap();
    assert_eq!(v.texture.as_deref(), Some("small.png"));
    assert_eq!(v.attack.damage, 0.5);
    assert_eq!(v.attack.range, 1.0);
}

#[test]
fn degrees_radians_and_nan() {
    let p = build(&fish_files(), true);
    let walk = p.animation("fish", AnimationType::Walk).unwrap();
    assert!(close(walk.common.head_angle, FRAC_PI_2));
    assert!(walk.common.torso_angle.is_nan());
    let AnimationDetail::FishGrounded(g, f) = &walk.detail else {
        panic!("fish walk expected");
    };
    assert!(close(f.collider_stand_angle, FRAC_PI_2));
    // Foot angles are radians as written.
    assert_eq!(f.foot_angles, [(10, 1.570_796_4), (3, 0.0)]);
    assert!(f.tail_angle.is_nan());
    // Invalid vector → (0, 0) and an error.
    assert_eq!(g.step_size, [0.0, 0.0]);
    assert!(
        p.deferred_errors
            .iter()
            .any(|(_, e)| e.contains("stepsize")),
        "{:#?}",
        p.deferred_errors
    );
    let swim = p.animation("fish", AnimationType::SwimSlow).unwrap();
    let AnimationDetail::FishSwim(s, fs) = &swim.detail else {
        panic!("fish swim expected");
    };
    assert!(fs.tail_angle.is_nan() && !fs.mirror && fs.mirror_lerp);
    assert_eq!((s.steer_torque, s.leg_torque), (25.0, 25.0));
    assert_eq!(fs.wave_amplitude, 5.0);
    // Joint limits convert when the joint is built; NaN reads as 0.
    let r = p.ragdoll("fish").unwrap();
    let (lo, hi) = r.joints[0].limits_radians();
    assert!(close(lo, -PI / 6.0) && close(hi, PI / 3.0));
    assert_eq!(r.joints[1].limits_radians(), (0.0, 0.0));
    assert_eq!(r.limbs[1].constant_angle, 90.0);
    assert!(close(r.limbs[1].constant_angle_radians(), FRAC_PI_2));
}

#[test]
fn run_gets_its_own_climb_defaults() {
    let p = build(&fish_files(), true);
    let run = p.animation("fish", AnimationType::Run).unwrap();
    let g = run.grounded().unwrap();
    assert_eq!(
        (g.climb_speed, g.climb_step_height, g.slide_speed),
        (2.0, 60.0, 4.0)
    );
    assert_eq!(run.common.animation_type, AnimationType::Run);
    let walk = p.animation("fish", AnimationType::Walk).unwrap();
    let g = walk.grounded().unwrap();
    assert_eq!(
        (g.climb_speed, g.climb_step_height, g.slide_speed),
        (1.0, 30.0, 2.0)
    );
}

#[test]
fn animation_lookup_rules() {
    let p = build(&fish_files(), true);
    // Exact name preferred over the first file of the type; root name ignored.
    let fast = p.animation("fish", AnimationType::SwimFast).unwrap();
    assert_eq!(fast.common.movement_speed, 8.0);
    // Fish have no crouch; canwalk true gives walk and run.
    let fish = p.get("fish").unwrap();
    let types: Vec<_> = fish.animations.iter().map(|(t, _)| *t).collect();
    assert_eq!(
        types,
        [
            AnimationType::Walk,
            AnimationType::Run,
            AnimationType::SwimSlow,
            AnimationType::SwimFast
        ]
    );
    // The variant's own folder: first SwimFast file there (no exact name).
    let small_fast = p.animation("fish_small", AnimationType::SwimFast).unwrap();
    assert_eq!(small_fast.common.movement_speed, 2.0);
    // No SwimSlow in the variant folder: error, then the root's default file.
    let small_slow = p.animation("fish_small", AnimationType::SwimSlow).unwrap();
    assert!(small_slow.loaded);
    assert_eq!(small_slow.common.movement_speed, 4.0);
    assert!(
        p.deferred_errors
            .iter()
            .any(|(_, e)| e.contains("Fish_small") && e.contains("no SwimSlow animation"))
    );
    // A variant with the default folder reads the root's files into its own
    // cache entries.
    let plain = p.get("fish_plain").unwrap();
    let fish_fast = fish.animations[3].1;
    let plain_fast = plain.animations[3].1;
    assert_ne!(fish_fast, plain_fast);
    assert_eq!(
        p.animations[fish_fast].source,
        p.animations[plain_fast].source
    );
}

#[test]
fn ragdoll_caches_share_or_separate() {
    let p = build(&fish_files(), true);
    let fish = p.get("fish").unwrap().ragdoll.unwrap();
    let small = p.get("fish_small").unwrap().ragdoll.unwrap();
    let plain = p.get("fish_plain").unwrap().ragdoll.unwrap();
    let tiny = p.get("fish_tiny").unwrap().ragdoll.unwrap();
    // A variant with its own `ragdoll` element: separate instance of the
    // root's file, cached under the variant.
    assert_ne!(fish, small);
    assert_eq!(p.ragdolls[fish].source, p.ragdolls[small].source);
    assert_eq!(p.ragdolls[small].species, "fish_small");
    assert_eq!(p.ragdolls[small].key, "fishdefaultragdoll");
    // Without one it shares the parent's instance.
    assert_eq!(fish, plain);
    assert_eq!(small, tiny);
    assert_eq!(
        p.chain_root(p.index("fish_tiny").unwrap()),
        p.index("fish").unwrap()
    );

    // Shared-instance edge case: whichever variant builds first scales it.
    let mut builds = RagdollBuilds::default();
    assert_eq!(builds.build(&p, "fish_tiny").unwrap().limb_scale, 0.5);
    assert_eq!(builds.build(&p, "fish_small").unwrap().limb_scale, 0.5);
    let mut builds = RagdollBuilds::default();
    assert_eq!(builds.build(&p, "fish_small").unwrap().limb_scale, 0.25);
    assert_eq!(builds.build(&p, "fish_tiny").unwrap().limb_scale, 0.25);
    // A non-variant never applies a scale.
    assert_eq!(builds.build(&p, "fish").unwrap().limb_scale, 0.5);
}

#[test]
fn variant_ai_merge_by_tag() {
    let p = build(&fish_files(), true);
    let small = p.get("fish_small").unwrap();
    let ai = small.element.child("ai").unwrap();
    let states: Vec<_> = ai
        .children
        .iter()
        .map(|c| c.attr("state").unwrap())
        .collect();
    assert_eq!(states, ["Flee", "Eat", "Hide", "New", "Eat"]);
    assert_eq!(ai.attr("combatstrength"), Some("100"));
    // The merged root keeps the parent's name; the own document is kept.
    assert_eq!(small.element.name, "Character");
    assert!(small.own.child("ai").unwrap().children.len() == 4);
    assert_eq!(small.params.noise, 80.0);
    assert_eq!(small.params.species_name, "Fish_small");
}

#[test]
fn explicit_path_and_override_root() {
    let files = [
        (
            "Content/Robot/Robot.xml",
            r#"<Override><Character speciesname="Robot" humanoid="true"><health/><ragdolls path="Content/Robot/body.xml"/></Character></Override>"#,
        ),
        (
            "Content/Robot/body.xml",
            r#"<Ragdoll canwalk="false"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
        ),
        (
            "Content/Robot/Animations/RobotCrouch.xml",
            r#"<RobotCrouch animationtype="Crouch" extraheadanglewhenstationary="0.2" footangle="180"/>"#,
        ),
    ];
    let p = build(&files, true);
    assert!(p.errors.is_empty(), "{:#?}", p.errors);
    let robot = p.get("robot").unwrap();
    let inst = &p.ragdolls[robot.ragdoll.unwrap()];
    assert_eq!(inst.key, "content/robot/body.xml");
    assert!(!inst.params.can_walk);
    // Humanoids use all five types; Walk and the rest are missing here.
    assert_eq!(robot.animations.len(), 5);
    let crouch = p.animation("robot", AnimationType::Crouch).unwrap();
    let AnimationDetail::HumanoidGrounded(_, h) = &crouch.detail else {
        panic!("humanoid crouch expected");
    };
    assert!(close(h.foot_angle, PI));
    let extras = h.crouch.as_ref().unwrap();
    // Used as radians as written.
    assert_eq!(extras.extra_head_angle_when_stationary, 0.2);
    assert_eq!(h.hand_move_offset, [-0.15, 0.0]);
    // A missing file gives an unloaded set: zero except the NaN angles.
    let walk = p.animation("robot", AnimationType::Walk).unwrap();
    assert!(!walk.loaded);
    assert_eq!(walk.common.movement_speed, 0.0);
    assert!(walk.common.head_angle.is_nan());
    assert_eq!(walk.grounded().unwrap().step_size, [0.0, 0.0]);
}

#[test]
fn missing_folder_vanilla_is_fatal_mod_falls_back() {
    let mut files = fish_files();
    files.push((
        "Content/Characters/Ghost/Ghost.xml",
        r#"<Character speciesname="Ghost"><health/></Character>"#,
    ));
    let p = build(&files, true);
    assert!(p.get("ghost").unwrap().ragdoll.is_none());
    // Spawn-time errors (§9): reported, never refusing the package.
    assert!(p.errors.is_empty(), "{:#?}", p.errors);
    assert!(
        p.deferred_errors
            .iter()
            .any(|(_, e)| e.contains("Ghost") && e.contains("ragdoll folder")),
        "{:#?}",
        p.deferred_errors
    );
    assert!(p.deferred_errors.iter().any(|(_, e)| e.contains("crashes")));

    // A mod species falls back to the crawler ragdoll (here: no crawler, so
    // nothing) or the human one for humanoids.
    files.push((
        "Content/Characters/Human/Human.xml",
        r#"<Character speciesname="Human" humanoid="true"><health/></Character>"#,
    ));
    files.push((
        "Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml",
        r#"<Ragdoll limbscale="0.5"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
    ));
    files.push((
        "Content/Characters/Ghost2/Ghost2.xml",
        r#"<Character speciesname="Ghost2" humanoid="True"><health/></Character>"#,
    ));
    let p = build(&files, false);
    let ghost2 = p.get("ghost2").unwrap();
    let inst = &p.ragdolls[ghost2.ragdoll.unwrap()];
    assert!(inst.fallback);
    assert_eq!(inst.params.limb_scale, 0.5);
    assert!(p.get("ghost").unwrap().ragdoll.is_none());
}

#[test]
fn ragdoll_request_by_name_and_folder_rules() {
    let files = fish_files();
    let fs = MemFs::new(&files);
    let mut p = build(&files, true);
    let other = p.request_ragdoll(&fs, "fish", "aaa_OTHER").unwrap();
    assert_eq!(other.limbs.len(), 1);
    let before = p.deferred_errors.len();
    // Unknown name: error and the default path.
    let fallback = p.request_ragdoll(&fs, "fish", "nope").unwrap();
    assert_eq!(fallback.limbs.len(), 3);
    assert_eq!(p.deferred_errors.len(), before + 1);
    // Requests by name reuse the cache.
    let count = p.ragdolls.len();
    p.request_ragdoll(&fs, "fish", "AAA_other").unwrap();
    assert_eq!(p.ragdolls.len(), count);
    // An animation by name, and a fish crouch request is an error.
    let run = p
        .request_animation(&fs, "fish", AnimationType::Run, Some("fishrun"))
        .unwrap();
    assert_eq!(run.common.movement_speed, 5.0);
    let crouch = p
        .request_animation(&fs, "fish", AnimationType::Crouch, None)
        .unwrap();
    assert!(!crouch.loaded);
}

#[test]
fn first_file_when_no_name_matches() {
    let files = [
        (
            "Content/Characters/Odd/Odd.xml",
            r#"<Character speciesname="odd"><health/></Character>"#,
        ),
        (
            "Content/Characters/Odd/Ragdolls/zeta.xml",
            r#"<Ragdoll jointscale="0.7"><limb id="0" radius="1"/></Ragdoll>"#,
        ),
        (
            "Content/Characters/Odd/Ragdolls/Beta.xml",
            r#"<Ragdoll jointscale="0.3"><limb id="0" radius="1"/></Ragdoll>"#,
        ),
    ];
    let p = build(&files, true);
    assert!(p.errors.is_empty(), "{:#?}", p.errors);
    assert_eq!(p.ragdoll("odd").unwrap().joint_scale, 0.3);
    // Capitalised default name for the cache key.
    assert_eq!(p.ragdolls[0].key, "odddefaultragdoll");
    assert_eq!(
        lookup::default_ragdoll_name("crawler_hatchling"),
        "Crawler_hatchlingDefaultRagdoll"
    );
}

#[test]
fn invalid_values_in_a_ragdoll() {
    let doc = Document::parse(
        r#"<Ragdoll mainlimb="Elbow" canentersubmarine="maybe">
            <limb id="0" type="Torso" pullpos="1,2,3" radius="0"/>
            <limb id="3" type="Head" radius="5"/>
            <joint limb1="0" limb2="7"/>
        </Ragdoll>"#,
    )
    .unwrap();
    let mut errors = Vec::new();
    let r = RagdollParams::read(&doc.root, &mut errors);
    assert_eq!(r.main_limb, LimbType::Torso);
    assert_eq!(r.can_enter_submarine, CanEnterSubmarine::True);
    assert_eq!(r.limbs[0].pull_pos, [0.0, 0.0]);
    assert_eq!(errors.len(), 3, "{errors:?}");
    let problems = r.validate();
    assert!(problems.iter().any(|p| p.contains("limb id 3")));
    assert!(problems.iter().any(|p| p.contains("radius 10")));
    assert!(problems.iter().any(|p| p.contains("joint 0")));
    assert!((r.limbs[0].mass(1.0) - PI * 0.01 * 10.0).abs() < 1e-5);
}

#[test]
fn overrides_duplicates_and_missing_names() {
    let base =
        Document::parse(r#"<Character speciesname="Eel" noise="1"><health/></Character>"#).unwrap();
    let dup =
        Document::parse(r#"<Character speciesname="EEL" noise="2"><health/></Character>"#).unwrap();
    let over = Document::parse(
        r#"<override><Character speciesname="eel" noise="3"><health/></Character></override>"#,
    )
    .unwrap();
    let nameless = Document::parse(r#"<Character><health/></Character>"#).unwrap();
    let legacy = Document::parse(r#"<Character name="Old"><health/></Character>"#).unwrap();
    let file = |root, priority, path: &str| CharacterFile {
        root,
        priority,
        package: if priority == 0 { "Vanilla" } else { "Mod" },
        file: path.to_owned(),
        path: PathBuf::from(path),
        vanilla: priority == 0,
    };
    let fs = MemFs::new(&[]);
    let p = CharacterPrefabs::build(
        &[
            file(&base.root, 0, "a.xml"),
            file(&dup.root, 1, "b.xml"),
            file(&over.root, 2, "c.xml"),
            file(&base.root, 0, "a.xml"),
            file(&nameless.root, 1, "d.xml"),
            file(&legacy.root, 1, "e.xml"),
        ],
        &fs,
    );
    let messages: Vec<&str> = p.errors.iter().map(|(_, e)| e.as_str()).collect();
    assert!(messages.iter().any(|e| e.contains("already exists")));
    assert!(messages.iter().any(|e| e.contains("duplicate path")));
    assert!(messages.iter().any(|e| e.contains("no species name")));
    assert_eq!(p.get("eel").unwrap().params.noise, 3.0);
    assert!(p.get("old").is_some());
    assert_eq!(p.warnings.len(), 1);
    // Missing parent and cycles hide the variant.
    let orphan =
        Document::parse(r#"<Character speciesname="o" inherit="nobody"><health/></Character>"#)
            .unwrap();
    let a =
        Document::parse(r#"<Character speciesname="a" inherit="b"><health/></Character>"#).unwrap();
    let b = Document::parse(r#"<Character speciesname="b" variantof="a"><health/></Character>"#)
        .unwrap();
    let p = CharacterPrefabs::build(
        &[
            file(&orphan.root, 1, "o.xml"),
            file(&a.root, 1, "a.xml"),
            file(&b.root, 1, "b.xml"),
        ],
        &fs,
    );
    assert!(p.species.is_empty());
    assert!(p.errors.iter().any(|(_, e)| e.contains("does not exist")));
    assert!(p.errors.iter().any(|(_, e)| e.contains("cycle")));
}

/// A husk affliction turning `base` (and `crawler`) into `<species>husk`.
fn base_infection() -> HuskAffliction {
    HuskAffliction {
        identifier: "baseinfection".to_owned(),
        husked_species_name: "husk".to_owned(),
        targets: vec!["base".to_owned(), "crawler".to_owned()],
    }
}

/// The deferred errors that are not about animations (the husk fixtures
/// have no animation files).
fn ragdoll_errors(p: &CharacterPrefabs) -> Vec<&str> {
    p.deferred_errors
        .iter()
        .map(|(_, e)| e.as_str())
        .filter(|e| !e.contains("animation"))
        .collect()
}

fn build_husks(files: &[(&str, &str)], husks: &[HuskAffliction]) -> CharacterPrefabs {
    let fs = MemFs::new(files);
    let loaded = Loaded::new(files);
    CharacterPrefabs::build_with_husks(&loaded.files(true), &fs, husks)
}

/// `Base` with its own ragdoll, a `Crawler` (the non-humanoid replacement)
/// and `Basehusk` written by the caller.
fn husk_files(basehusk: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "Content/Characters/Base/Base.xml",
            r#"<Character speciesname="Base"><health/></Character>"#,
        ),
        (
            "Content/Characters/Base/Ragdolls/BaseDefaultRagdoll.xml",
            r#"<Ragdoll limbscale="0.5"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
        ),
        (
            "Content/Characters/Crawler/Crawler.xml",
            r#"<Character speciesname="Crawler"><health/></Character>"#,
        ),
        (
            "Content/Characters/Crawler/Ragdolls/CrawlerDefaultRagdoll.xml",
            r#"<Ragdoll limbscale="0.65"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
        ),
        ("Content/Characters/Basehusk/Basehusk.xml", basehusk),
    ]
}

const BASEHUSK_APPENDAGE: &str = r#"<Character speciesname="Basehusk" husk="true" nonhuskedspecies="base" usehuskappendage="true"><health/></Character>"#;

#[test]
fn husk_step_shares_the_non_husked_instance() {
    // §10 item 10: no ragdoll folder of its own, the very same instance as
    // `Base`, cached under `base`.
    let p = build_husks(&husk_files(BASEHUSK_APPENDAGE), &[base_infection()]);
    assert!(p.errors.is_empty(), "{:#?}", p.errors);
    assert!(ragdoll_errors(&p).is_empty(), "{:#?}", ragdoll_errors(&p));
    let base = p.get("base").unwrap().ragdoll.unwrap();
    let husk = p.get("basehusk").unwrap();
    assert_eq!(husk.ragdoll, Some(base));
    assert_eq!(husk.non_husked.as_deref(), Some("base"));
    assert_eq!(p.ragdolls[base].species, "base");
    assert_eq!(p.ragdolls[base].key, "basedefaultragdoll");
    assert_eq!(p.ragdolls.len(), 2);

    // Without `nonhuskedspecies` the candidate is the husk's id minus the
    // affliction's husked-species name.
    let p = build_husks(
        &husk_files(
            r#"<Character speciesname="BaseHUSK" husk="true" usehuskappendage="true"><health/></Character>"#,
        ),
        &[base_infection()],
    );
    assert!(ragdoll_errors(&p).is_empty(), "{:#?}", ragdoll_errors(&p));
    let husk = p.get("basehusk").unwrap();
    assert_eq!(husk.non_husked.as_deref(), Some("Base"));
    assert_eq!(husk.ragdoll, p.get("base").unwrap().ragdoll);
}

#[test]
fn husk_step_without_appendage_uses_its_own_folder() {
    let mut files = husk_files(
        r#"<Character speciesname="Basehusk" husk="true" nonhuskedspecies="base" usehuskappendage="false"><health/></Character>"#,
    );
    files.push((
        "Content/Characters/Basehusk/Ragdolls/BasehuskDefaultRagdoll.xml",
        r#"<Ragdoll limbscale="0.7"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
    ));
    let p = build_husks(&files, &[base_infection()]);
    assert!(ragdoll_errors(&p).is_empty(), "{:#?}", ragdoll_errors(&p));
    let husk = p.get("basehusk").unwrap();
    // Steps 2–3 still run.
    assert_eq!(husk.non_husked.as_deref(), Some("base"));
    let inst = &p.ragdolls[husk.ragdoll.unwrap()];
    assert_eq!(
        (inst.species.as_str(), inst.key.as_str()),
        ("basehusk", "basehuskdefaultragdoll")
    );
    assert_eq!(inst.params.limb_scale, 0.7);
}

#[test]
fn husk_step_without_matching_affliction_uses_the_replacement() {
    // No affliction targets `base`: error, crawler for a non-humanoid; the
    // lookup name is replaced too, so the crawler's instance is shared.
    let unrelated = HuskAffliction {
        targets: vec!["human".to_owned()],
        ..base_infection()
    };
    for husks in [Vec::new(), vec![unrelated]] {
        let p = build_husks(&husk_files(BASEHUSK_APPENDAGE), &husks);
        assert!(p.errors.is_empty(), "{:#?}", p.errors);
        assert!(
            p.deferred_errors
                .iter()
                .any(|(_, e)| e.contains("Basehusk") && e.contains("no husk affliction")),
            "{:#?}",
            p.deferred_errors
        );
        let husk = p.get("basehusk").unwrap();
        assert_eq!(husk.non_husked.as_deref(), Some("crawler"));
        assert_eq!(husk.ragdoll, p.get("crawler").unwrap().ragdoll);
        assert!(husk.ragdoll.is_some());
    }
    // An affliction with an empty husked-species name is skipped.
    let nameless = HuskAffliction {
        husked_species_name: String::new(),
        ..base_infection()
    };
    let p = build_husks(&husk_files(BASEHUSK_APPENDAGE), &[nameless]);
    assert_eq!(
        p.get("basehusk").unwrap().non_husked.as_deref(),
        Some("crawler")
    );
}

#[test]
fn husk_step_explicit_path_and_variants() {
    // An explicit path in the husk's own element, cached under `base`.
    let mut files = husk_files(
        r#"<Character speciesname="Basehusk" husk="true" nonhuskedspecies="base" usehuskappendage="true"><health/><ragdolls path="Content/Characters/Basehusk/custom.xml"/></Character>"#,
    );
    files.push((
        "Content/Characters/Basehusk/custom.xml",
        r#"<Ragdoll limbscale="0.9"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
    ));
    let p = build_husks(&files, &[base_infection()]);
    assert!(ragdoll_errors(&p).is_empty(), "{:#?}", ragdoll_errors(&p));
    let inst = &p.ragdolls[p.get("basehusk").unwrap().ragdoll.unwrap()];
    assert_eq!(
        (inst.species.as_str(), inst.key.as_str()),
        ("base", "content/characters/basehusk/custom.xml")
    );
    assert_eq!(inst.params.limb_scale, 0.9);

    // A husk variant skips the ragdoll step: it shares its parent's default
    // (§3.2) instance, read from the parent's own folder.
    let mut files = husk_files(BASEHUSK_APPENDAGE);
    files.push((
        "Content/Characters/Basehusk/Ragdolls/BasehuskDefaultRagdoll.xml",
        r#"<Ragdoll limbscale="0.7"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
    ));
    files.push((
        "Content/Characters/Basehusk_big/Basehusk_big.xml",
        r#"<Charactervariant inherit="Basehusk" speciesname="Basehusk_big"/>"#,
    ));
    let p = build_husks(&files, &[base_infection()]);
    assert!(ragdoll_errors(&p).is_empty(), "{:#?}", ragdoll_errors(&p));
    let base = p.get("base").unwrap().ragdoll;
    assert_eq!(p.get("basehusk").unwrap().ragdoll, base);
    let big = p.get("basehusk_big").unwrap();
    assert_eq!(big.non_husked.as_deref(), Some("base"));
    let inst = &p.ragdolls[big.ragdoll.unwrap()];
    assert_eq!(
        (inst.species.as_str(), inst.key.as_str()),
        ("basehusk", "basehuskdefaultragdoll")
    );
    // Not a husk, or a husk without either attribute: no step.
    assert!(p.get("base").unwrap().non_husked.is_none());
}

#[test]
fn spawn_time_errors_do_not_refuse_the_package() {
    // §10 item 11: a mod with a missing `health` child, a human variant and
    // a broken ragdoll file is not refused; the errors are spawn-time ones.
    let files = [
        (
            "Content/Characters/Human/Human.xml",
            r#"<Character speciesname="Human" humanoid="true"><health/></Character>"#,
        ),
        (
            "Content/Characters/Human/Ragdolls/HumanDefaultRagdoll.xml",
            r#"<Ragdoll limbscale="0.5"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
        ),
        (
            "Content/Characters/Medic/Medic.xml",
            r#"<Charactervariant inherit="human" speciesname="Medic"><health/></Charactervariant>"#,
        ),
        (
            "Content/Characters/Gremlin/Gremlin.xml",
            r#"<Character speciesname="Gremlin" humanoid="true"/>"#,
        ),
        (
            "Content/Characters/Gremlin/Ragdolls/GremlinDefaultRagdoll.xml",
            r#"<Ragdoll limbscale="0.5"><limb id="0" type="Torso" radius="10"/></Ragdoll>"#,
        ),
        (
            "Content/Characters/Broken/Broken.xml",
            r#"<Character speciesname="Broken" humanoid="true"><health/></Character>"#,
        ),
        (
            "Content/Characters/Broken/Ragdolls/BrokenDefaultRagdoll.xml",
            r#"<Ragdoll limbscale="0.5"><limb id="0""#,
        ),
    ];
    let p = build(&files, false);
    assert!(p.errors.is_empty(), "{:#?}", p.errors);
    let has = |species: &str, text: &str| {
        p.deferred_errors
            .iter()
            .any(|(_, e)| e.contains(species) && e.contains(text))
    };
    assert!(has("Gremlin", "no <health>"), "{:#?}", p.deferred_errors);
    assert!(has("Medic", "variant of the human"));
    assert!(has("Broken", "cannot load ragdoll"));
    assert!(has("Broken", "using the human ragdoll"));
    let broken = &p.ragdolls[p.get("broken").unwrap().ragdoll.unwrap()];
    assert!(broken.fallback);
    // Everything still spawns.
    assert!(p.species.iter().all(|s| s.ragdoll.is_some()));
}

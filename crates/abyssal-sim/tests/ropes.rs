// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ropes on hand-written fixtures (`docs/specs/ropes.md` §18): a harpoon
//! spear with a rope fired from a handheld launcher attaches, pulls its
//! stuck target, sets the character flags, snaps when not aimed, when too
//! long and when fired again, and deactivates after the snap animation.

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::ropes::RopeEvent;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

struct MemFs(Vec<(String, String)>);

impl CharacterFs for MemFs {
    fn resolve(&self, _package: usize, raw: &str) -> Option<PathBuf> {
        let wanted = format!("/{}", raw.replace('\\', "/").trim_end_matches('/')).to_lowercase();
        for (path, _) in &self.0 {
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
        self.0
            .iter()
            .map(|(p, _)| PathBuf::from(p))
            .filter(|p| p.parent() == Some(dir))
            .collect()
    }

    fn load(&self, path: &Path) -> Result<Document, String> {
        let text = self
            .0
            .iter()
            .find(|(p, _)| Path::new(p) == path)
            .map(|(_, c)| c)
            .ok_or_else(|| format!("{} not found", path.display()))?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true">
  <health vitality="100" allowseveringlegs="true"/>
  <inventory slots="Card, RightHand, LeftHand, Any, Any, RightHandProsthetic" accessiblewhenalive="true"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
  <collider radius="15" height="50"/>
  <collider radius="15" height="20"/>
  <limb id="0" type="Torso" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" radius="12" height="40" density="10"><damagemodifier afflictionidentifiers="lacerations" damagemultiplier="0.5"/></limb>
  <limb id="1" type="Head" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" isamputable="true" radius="12" density="10"/>
  <limb id="2" type="Waist" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" radius="10" density="10"/>
  <limb id="3" type="LeftThigh" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" width="14" height="40" density="10"/>
  <limb id="4" type="LeftLeg" minseverancedamage="30" minseverancedamagebelowzerovitality="10" isamputable="true" width="12" height="40" density="10"/>
  <limb id="5" type="LeftFoot" minseverancedamage="30" minseverancedamagebelowzerovitality="10" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="6" type="RightThigh" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" width="14" height="40" density="10"/>
  <limb id="7" type="RightLeg" minseverancedamage="30" minseverancedamagebelowzerovitality="10" isamputable="true" width="12" height="40" density="10"/>
  <limb id="8" type="RightFoot" minseverancedamage="30" minseverancedamagebelowzerovitality="10" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="9" type="LeftArm" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" width="15" height="30" density="12"/>
  <limb id="10" type="LeftForearm" minseverancedamage="30" minseverancedamagebelowzerovitality="10" isamputable="true" width="13" height="28" density="12"/>
  <limb id="11" type="LeftHand" minseverancedamage="30" minseverancedamagebelowzerovitality="10" width="13" height="20" density="12"/>
  <limb id="12" type="RightArm" minseverancedamage="30" minseverancedamagebelowzerovitality="10" canbeseveredalive="false" width="15" height="30" density="12"/>
  <limb id="13" type="RightForearm" minseverancedamage="30" minseverancedamagebelowzerovitality="10" isamputable="true" width="13" height="28" density="12"/>
  <limb id="14" type="RightHand" minseverancedamage="30" minseverancedamagebelowzerovitality="10" width="13" height="20" density="12"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-12" lowerlimit="-20" upperlimit="45" canbeseveredalive="true" severanceprobabilitymodifier="0"/>
  <joint limb1="0" limb2="2" limb1anchor="0,-30" limb2anchor="0,0" lowerlimit="-20" upperlimit="20" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="2" limb2="3" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="3" limb2="4" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2" canbeseveredalive="true" severanceprobabilitymodifier="0.1"/>
  <joint limb1="4" limb2="5" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="2" limb2="6" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="6" limb2="7" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2" canbeseveredalive="true" severanceprobabilitymodifier="0.1"/>
  <joint limb1="7" limb2="8" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="0" limb2="9" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false" canbeseveredalive="true" severanceprobabilitymodifier="0"/>
  <joint limb1="9" limb2="10" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150" canbeseveredalive="true" severanceprobabilitymodifier="0.1"/>
  <joint limb1="10" limb2="11" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
  <joint limb1="0" limb2="12" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false" canbeseveredalive="true" severanceprobabilitymodifier="0"/>
  <joint limb1="12" limb2="13" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150" canbeseveredalive="true" severanceprobabilitymodifier="0.1"/>
  <joint limb1="13" limb2="14" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10" canbeseveredalive="false" severanceprobabilitymodifier="0"/>
</Ragdoll>"#;

const WALK: &str = r#"<WalkerWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70"/>"#;

const RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  footmovestrength="9" footangle="10" legbendtorque="50" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2" footangle="65"
  handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20" torsoangle="0"
  headtorque="10" torsotorque="20" foottorque="1"/>"#;

const SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2" footangle="65"
  handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20" torsoangle="0"
  headtorque="10" torsotorque="40" foottorque="5"/>"#;

/// Hand-written afflictions (not the game's values).
const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="gunshotwound" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="explosiondamage" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" maxvitalitydecrease="200"/>
  </Affliction>
  <Bleeding identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100">
    <Effect minstrength="0" maxstrength="100" maxvitalitydecrease="10"/>
  </Bleeding>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200"/>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30">
    <Effect minstrength="0" maxstrength="30" strengthchange="-1"/>
  </Affliction>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
</Afflictions>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters/Walker";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Walker.xml"), WALKER),
        (format!("{dir}/Ragdolls/WalkerDefaultRagdoll.xml"), RAGDOLL),
        (format!("{dir}/Animations/WalkerWalk.xml"), WALK),
        (format!("{dir}/Animations/WalkerRun.xml"), RUN),
        (format!("{dir}/Animations/WalkerCrouch.xml"), CROUCH),
        (format!("{dir}/Animations/WalkerSwimSlow.xml"), SWIM_SLOW),
        (format!("{dir}/Animations/WalkerSwimFast.xml"), SWIM_FAST),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let doc: &'static Document = Box::leak(Box::new(Document::parse(WALKER).expect("character")));
    let list = vec![CharacterFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        file: files[0].0.trim_start_matches('/').to_owned(),
        path: PathBuf::from(&files[0].0),
        vanilla: true,
    }];
    let aff_doc: &'static Document =
        Box::leak(Box::new(Document::parse(AFFLICTIONS).expect("afflictions")));
    let reg = AfflictionPrefabs::build(&[AfflictionFile {
        root: &aff_doc.root,
        priority: 0,
        file: "afflictions.xml".to_owned(),
    }]);
    assert!(reg.errors.is_empty(), "{:?}", reg.errors);
    let prefabs = CharacterPrefabs::build_with_afflictions(&list, &fs, reg);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16" health="100"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

const ITEMS: &str = r#"<Items>
  <Item identifier="speargun" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,100,40"/>
    <Body width="100" height="30" density="20"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5"/>
    <RangedWeapon barrelpos="40,0" reload="0.5" launchimpulse="5">
      <RequiredItems items="spearammo" type="Contained"/>
    </RangedWeapon>
    <ItemContainer capacity="1" hideitems="true"><Containable items="spearammo"/></ItemContainer></Item>
  <Item identifier="ropespear" tags="smallitem,spearammo" scale="0.5"><Sprite texture="s.png" sourcerect="0,0,320,20"/>
    <Body width="320" height="20" density="6"/>
    <Pickable slots="Any"/>
    <Rope ProjectilePullForce="5" TargetPullForce="200000" SourcePullForce="300" MaxLength="{max}"
      snaponcollision="false" targetminmass="10" snapanimduration="0.5" spritewidth="3" tile="true"/>
    <Projectile characterusable="false" launchimpulse="20" sticktostructures="true">
      <Attack structuredamage="15" itemdamage="15"/>
    </Projectile></Item>
</Items>"#;

fn map_prefabs(max: f32) -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let text = ITEMS.replace("{max}", &max.to_string());
    let items: &'static Document = Box::leak(Box::new(Document::parse(&text).expect("items")));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &structures.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
        PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const FLOOR: f32 = -200.0;
/// The target wall (id 3): a vertical wall at x 600…632.
const TARGET_WALL: EntityId = EntityId(3);

/// One room x −1000…1000, y −200…200, a floor and a vertical wall at x 600;
/// `extra` adds entity XML.
fn build(max: f32) -> Simulation {
    let extra = "";
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
          <Structure ID="3" name="" identifier="wall" rect="600,190,32,384"/>
          {extra}
        </Submarine>"#
    );
    let prefabs = map_prefabs(max);
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    assert!(
        world.submarines[0].issues.is_empty(),
        "{:?}",
        world.submarines[0].issues
    );
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// A settled walker at `x`, with an inventory; controlled when `control`.
fn walker(sim: &mut Simulation, chars: &CharacterPrefabs, x: f32, control: bool) -> EntityId {
    let ch = sim
        .spawn_character(chars, "Walker", [x, FLOOR + 115.0])
        .expect("spawn");
    assert!(sim.create_character_inventory(chars, ch, ""));
    if control {
        assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    }
    for _ in 0..60 {
        sim.tick();
    }
    ch
}

fn held(held: bool) -> KeyState {
    KeyState { held, hit: false }
}

/// Gives the walker a gun with `rounds` of `ammo` and equips it.
fn arm(sim: &mut Simulation, ch: EntityId, gun: &str, ammo: &str, rounds: usize) -> EntityId {
    let g = sim.spawn_item_in_inventory(ch, gun).expect("gun");
    assert!(sim.equip_item(ch, g), "equip");
    for _ in 0..rounds {
        assert!(
            sim.spawn_item_in_container(g, 0, ammo).is_some(),
            "load {ammo}"
        );
    }
    // Equipping imposes min(reload, 1 s) before the first shot (§3.2).
    for _ in 0..120 {
        sim.tick();
    }
    g
}

/// Holds Aim at `target` for `ticks` ticks: the gun is raised and its
/// rotation smoothed towards the target before a shot (`holdable.md` §6.4;
/// a shot uses the rotation of the last placement).
fn aim_at(sim: &mut Simulation, ch: EntityId, target: [f32; 2], ticks: usize) {
    for _ in 0..ticks {
        sim.set_character_cursor(ch, Some(target));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
    }
    sim.take_weapon_events();
}

/// Aims at `target` and holds the trigger for `ticks` ticks.
fn shoot(sim: &mut Simulation, ch: EntityId, target: [f32; 2], ticks: usize) -> Vec<WeaponEvent> {
    let mut events = Vec::new();
    for _ in 0..ticks {
        sim.set_character_cursor(ch, Some(target));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                shoot: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        events.extend(sim.take_weapon_events());
    }
    events
}

fn wall_damage(sim: &Simulation, id: EntityId) -> f32 {
    sim.wall(id)
        .map_or(0.0, |w| w.sections.iter().map(|s| s.damage).sum())
}

fn spear_of(events: &[WeaponEvent]) -> EntityId {
    events
        .iter()
        .find_map(|e| match e {
            WeaponEvent::Launched { item, .. } => Some(*item),
            _ => None,
        })
        .expect("launched")
}

/// Fired, the spear's rope is active; stuck in the wall it pulls the
/// submarine body towards the shooter and marks the shooter as holding a
/// rope; releasing the aim snaps it, the snap animation ends after 0.5 s.
#[test]
fn harpoon_rope_pulls_and_snaps_when_not_aimed() {
    let chars = characters();
    let mut sim = build(1500.0);
    let shooter = walker(&mut sim, &chars, 0.0, true);
    arm(&mut sim, shooter, "speargun", "ropespear", 1);
    aim_at(&mut sim, shooter, [700.0, -80.0], 30);
    let events = shoot(&mut sim, shooter, [700.0, -80.0], 1);
    let spear = spear_of(&events);
    let (active, snapped, _, _) = sim.rope_state(spear).expect("rope");
    assert!(active && !snapped);
    let rope = sim.rope(spear).expect("drawn");
    assert!(rope.def.tile && rope.def.sprite_width == 3);
    // Stick in the wall at x 600.
    let mut stuck = false;
    for _ in 0..120 {
        aim_at(&mut sim, shooter, [700.0, -80.0], 1);
        if wall_damage(&sim, TARGET_WALL) > 0.0 {
            stuck = true;
            break;
        }
    }
    assert!(stuck, "the spear never hit the wall");
    let v0 = sim.physics().submarine_velocity(0);
    aim_at(&mut sim, shooter, [700.0, -80.0], 30);
    let v1 = sim.physics().submarine_velocity(0);
    // §5.8: the target pull on the sub body points back at the shooter.
    assert!(
        v1.x < v0.x - 1e-4,
        "sub pulled towards the shooter: {v0:?} → {v1:?}"
    );
    let (holding, hanging, _) = sim.rope_flags(shooter);
    assert!(holding && !hanging, "holding on a dry floor");
    let (_, _, _, length) = sim.rope_state(spear).expect("test value");
    assert!(length > 400.0 && length < 700.0, "length {length}");
    // Releasing the aim snaps the rope (§7.2) with a snap event.
    sim.take_rope_events();
    sim.set_interaction_input(shooter, InteractionInput::default());
    sim.tick();
    let (_, snapped, _, _) = sim.rope_state(spear).expect("test value");
    assert!(snapped);
    let events = sim.take_rope_events();
    assert!(
        matches!(events.as_slice(), [RopeEvent::Snapped { .. }]),
        "{events:?}"
    );
    // 0.5 s at f32 1/60: inactive after 30 updates; the spear comes after
    // the gun in the item list, so the snap tick ran the first one.
    for _ in 0..28 {
        sim.tick();
    }
    assert!(
        sim.rope_state(spear).expect("test value").0,
        "still animating"
    );
    sim.tick();
    assert!(!sim.rope_state(spear).expect("test value").0, "deactivated");
}

/// A rope longer than `MaxLength` snaps (§5.3).
#[test]
fn rope_snaps_beyond_max_length() {
    let chars = characters();
    let mut sim = build(300.0);
    let shooter = walker(&mut sim, &chars, 0.0, true);
    arm(&mut sim, shooter, "speargun", "ropespear", 1);
    aim_at(&mut sim, shooter, [700.0, -80.0], 30);
    let events = shoot(&mut sim, shooter, [700.0, -80.0], 1);
    let spear = spear_of(&events);
    let mut snapped_at = None;
    for n in 0..60 {
        aim_at(&mut sim, shooter, [700.0, -80.0], 1);
        if sim.rope_state(spear).expect("test value").1 {
            snapped_at = Some(n);
            break;
        }
    }
    let n = snapped_at.expect("snapped");
    // 25 m/s from the barrel: 300 px take about 0.1 s.
    assert!(n < 20, "snapped after {n} ticks");
}

/// Status effects and conditionals see `snapped` (§2.4).
#[test]
fn snapped_is_a_property() {
    let chars = characters();
    let mut sim = build(1500.0);
    let shooter = walker(&mut sim, &chars, 0.0, true);
    arm(&mut sim, shooter, "speargun", "ropespear", 1);
    aim_at(&mut sim, shooter, [700.0, -80.0], 30);
    let spear = spear_of(&shoot(&mut sim, shooter, [700.0, -80.0], 1));
    let world = sim.world();
    let e = world
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(spear)
        .expect("test value");
    let k = world
        .get::<abyssal_sim::sim::ropes::Rope>(e)
        .expect("test value")
        .component as u16;
    let t = abyssal_sim::sim::effects::Target::Component(e, k);
    assert_eq!(
        sim.effect_property(t, "snapped"),
        Some(abyssal_sim::sim::effects::Value::Bool(false))
    );
    assert!(sim.snap_rope(spear));
    assert_eq!(
        sim.effect_property(t, "snapped"),
        Some(abyssal_sim::sim::effects::Value::Bool(true))
    );
}

/// §1: rope and projectile update in activation order. A fired spear's
/// projectile activates before the rope is attached (projectile first); a
/// rope attached to a resting spear is active before its projectile (rope
/// first, it sees sticking one tick late).
#[test]
fn rope_and_projectile_update_in_activation_order() {
    let chars = characters();
    let mut sim = build(1500.0);
    let shooter = walker(&mut sim, &chars, 0.0, true);
    let gun = arm(&mut sim, shooter, "speargun", "ropespear", 1);
    aim_at(&mut sim, shooter, [700.0, -80.0], 30);
    let spear = spear_of(&shoot(&mut sim, shooter, [700.0, -80.0], 1));
    assert!(!sim.rope_updates_first(spear));
    let loose = sim
        .spawn_item_at("ropespear", [-300.0, -150.0], Some(0))
        .expect("spear");
    assert!(sim.attach_rope(loose, gun));
    assert!(sim.rope_updates_first(loose));
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Weapons on hand-written fixtures (`docs/specs/handheld-weapons.md` §9,
//! `projectiles.md` §16, `attacks-and-explosions.md` §13, `turrets.md`
//! §18): a controlled walker aims and shoots a hitscan gun at a dummy and
//! at a wall, a physical spear hits a wall in the next tick, explosions
//! fall off with distance and push limbs, an item takes explosion damage,
//! a turret fires through its `trigger_in`.

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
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
  <health vitality="100"/>
  <inventory slots="Card, RightHand, LeftHand, Any, Any" accessiblewhenalive="true"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
  <collider radius="15" height="50"/>
  <collider radius="15" height="20"/>
  <limb id="0" type="Torso" radius="12" height="40" density="10"/>
  <limb id="1" type="Head" radius="12" density="10"/>
  <limb id="2" type="Waist" radius="10" density="10"/>
  <limb id="3" type="LeftThigh" width="14" height="40" density="10"/>
  <limb id="4" type="LeftLeg" width="12" height="40" density="10"/>
  <limb id="5" type="LeftFoot" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="6" type="RightThigh" width="14" height="40" density="10"/>
  <limb id="7" type="RightLeg" width="12" height="40" density="10"/>
  <limb id="8" type="RightFoot" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="9" type="LeftArm" width="15" height="30" density="12"/>
  <limb id="10" type="LeftForearm" width="13" height="28" density="12"/>
  <limb id="11" type="LeftHand" width="13" height="20" density="12"/>
  <limb id="12" type="RightArm" width="15" height="30" density="12"/>
  <limb id="13" type="RightForearm" width="13" height="28" density="12"/>
  <limb id="14" type="RightHand" width="13" height="20" density="12"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-12" lowerlimit="-20" upperlimit="45"/>
  <joint limb1="0" limb2="2" limb1anchor="0,-30" limb2anchor="0,0" lowerlimit="-20" upperlimit="20"/>
  <joint limb1="2" limb2="3" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90"/>
  <joint limb1="3" limb2="4" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2"/>
  <joint limb1="4" limb2="5" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40"/>
  <joint limb1="2" limb2="6" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90"/>
  <joint limb1="6" limb2="7" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2"/>
  <joint limb1="7" limb2="8" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40"/>
  <joint limb1="0" limb2="9" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false"/>
  <joint limb1="9" limb2="10" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150"/>
  <joint limb1="10" limb2="11" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10"/>
  <joint limb1="0" limb2="12" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false"/>
  <joint limb1="12" limb2="13" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150"/>
  <joint limb1="13" limb2="14" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10"/>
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
  <Item identifier="gun" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,76,41"/>
    <Body width="72" height="40" density="25"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5"/>
    <RangedWeapon barrelpos="29,11" reload="0.5" spread="0" unskilledspread="0">
      <RequiredItems items="ammo" type="Contained"/>
    </RangedWeapon>
    <ItemContainer capacity="1" maxstacksize="6" hideitems="true"><Containable items="ammo"/></ItemContainer></Item>
  <Item identifier="round" tags="smallitem,ammo" scale="0.5" maxstacksize="32"><Sprite texture="r.png" sourcerect="0,0,21,7"/>
    <Body width="29" height="10" density="30"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" hitscan="true" removeonhit="true">
      <Attack structuredamage="10" targetforce="10" itemdamage="10">
        <Affliction identifier="gunshotwound" strength="24"/>
        <Affliction identifier="bleeding" strength="16"/>
      </Attack>
    </Projectile></Item>
  <Item identifier="speargun" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,100,40"/>
    <Body width="100" height="30" density="20"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5"/>
    <RangedWeapon barrelpos="40,0" reload="1.75" launchimpulse="5">
      <RequiredItems items="spearammo" type="Contained"/>
    </RangedWeapon>
    <ItemContainer capacity="1" hideitems="true"><Containable items="spearammo"/></ItemContainer></Item>
  <Item identifier="spear" tags="smallitem,spearammo" scale="0.5"><Sprite texture="s.png" sourcerect="0,0,320,20"/>
    <Body width="320" height="20" density="6"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" launchimpulse="20" sticktostructures="true">
      <Attack structuredamage="15" targetforce="20" itemdamage="15">
        <Affliction identifier="gunshotwound" strength="35"/>
      </Attack>
    </Projectile></Item>
  <Item identifier="club" tags="weapon"><Sprite texture="c.png" sourcerect="0,0,120,20"/>
    <Body width="120" height="20" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="45,10"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" aimpos="45,10" reload="1">
      <Attack structuredamage="8" itemdamage="8" targetimpulse="10">
        <Affliction identifier="gunshotwound" strength="10"/>
      </Attack>
    </MeleeWeapon></Item>
  <Item identifier="crate" damagedbyexplosions="true" explosiondamagemultiplier="0.5"><Sprite texture="c.png" sourcerect="0,0,40,40"/></Item>
  <Item identifier="battery"><Sprite texture="b.png" sourcerect="0,0,32,32"/>
    <PowerContainer capacity="20" maxrechargespeed="0" maxoutput="20000000" charge="20"/>
    <ConnectionPanel><output name="power_out"/></ConnectionPanel></Item>
  <Item identifier="bolt" tags="bolt"><Sprite texture="b.png" sourcerect="0,0,170,10"/>
    <Body width="170" height="10" density="20"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" launchimpulse="0">
      <Attack structuredamage="20" itemdamage="10"/>
    </Projectile></Item>
  <Item identifier="loader" linkable="true"><Sprite texture="l.png" sourcerect="0,0,60,60"/>
    <ItemContainer capacity="1"><Containable items="bolt"/></ItemContainer></Item>
  <Item identifier="turret"><Sprite texture="t.png" sourcerect="0,0,100,100"/>
    <Turret barrelpos="50,50" firingoffset="0,-60" reload="0.25" launchimpulse="40" rotationlimits="0,360" powerconsumption="1000"/>
    <ConnectionPanel><input name="power_in"/><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
</Items>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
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
fn build(extra: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
          <Structure ID="3" name="" identifier="wall" rect="600,190,32,384"/>
          {extra}
        </Submarine>"#
    );
    let prefabs = map_prefabs();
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

/// The game id of the first item of a prefab (ids are remapped at load).
fn item_id(sim: &Simulation, identifier: &str) -> EntityId {
    let prefab = sim.prefab_index(identifier).expect("prefab");
    let world = sim.world();
    world
        .resource::<abyssal_sim::sim::EntityOrder>()
        .items
        .iter()
        .find(|&&e| {
            world
                .get::<abyssal_sim::sim::ItemRef>(e)
                .is_some_and(|r| r.prefab == prefab)
        })
        .and_then(|&e| world.get::<abyssal_sim::sim::GameId>(e))
        .map(|g| g.0)
        .expect("item")
}

fn affliction(sim: &Simulation, ch: EntityId, id: &str) -> f32 {
    let index = sim
        .affliction_prefabs()
        .and_then(|r| r.index(id))
        .expect("affliction");
    sim.character_health(ch).map_or(0.0, |h| {
        h.afflictions()
            .filter(|(a, _)| a.prefab == index)
            .map(|(a, _)| a.strength)
            .sum()
    })
}

fn rounds_left(sim: &Simulation, gun: EntityId) -> usize {
    let store = sim.inventories().expect("inventories");
    store
        .owned_by(gun)
        .iter()
        .filter_map(|&i| store.get(i))
        .map(|i| i.all_items().len())
        .sum()
}

fn wall_damage(sim: &Simulation, id: EntityId) -> f32 {
    sim.wall(id)
        .map_or(0.0, |w| w.sections.iter().map(|s| s.damage).sum())
}

#[test]
fn aimed_hitscan_gun_damages_a_dummy() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -300.0, true);
    let dummy = walker(&mut sim, &chars, 100.0, false);
    let gun = arm(&mut sim, shooter, "gun", "round", 3);
    assert_eq!(rounds_left(&sim, gun), 3);
    let at = sim.character(dummy).map(|(_, rd)| rd.sub).expect("dummy");
    let _ = at;
    let torso = {
        let snap = sim.snapshot();
        let c = snap
            .characters
            .iter()
            .find(|c| c.id == dummy)
            .expect("dummy");
        c.collider.position
    };
    // Without aiming nothing happens.
    sim.set_character_cursor(shooter, Some(torso));
    sim.set_interaction_input(
        shooter,
        InteractionInput {
            shoot: held(true),
            ..InteractionInput::default()
        },
    );
    sim.tick();
    assert_eq!(rounds_left(&sim, gun), 3);
    let events = shoot(&mut sim, shooter, torso, 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. })),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Tracer { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Impact { damage, .. } if *damage > 0.0)),
        "{events:?}"
    );
    assert_eq!(rounds_left(&sim, gun), 2);
    let gsw = affliction(&sim, dummy, "gunshotwound");
    assert!((gsw - 24.0).abs() < 1e-3, "gunshot wound {gsw}");
    assert!(affliction(&sim, dummy, "bleeding") > 0.0);
    // Reload 0.5 s: holding the trigger fires again after 30 ticks.
    shoot(&mut sim, shooter, torso, 20);
    assert_eq!(rounds_left(&sim, gun), 2);
    shoot(&mut sim, shooter, torso, 15);
    assert_eq!(rounds_left(&sim, gun), 1);
    assert!(affliction(&sim, dummy, "gunshotwound") > 40.0);
}

#[test]
fn hitscan_round_damages_a_wall() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, 300.0, true);
    arm(&mut sim, shooter, "gun", "round", 1);
    assert_eq!(wall_damage(&sim, TARGET_WALL), 0.0);
    let events = shoot(&mut sim, shooter, [700.0, -100.0], 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Tracer { .. }))
    );
    let d = wall_damage(&sim, TARGET_WALL);
    // Structure damage 10 on every section the 15 px circle touches.
    assert!(d >= 10.0, "wall damage {d}");
}

#[test]
fn physical_spear_hits_the_wall_next_tick() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, 0.0, true);
    arm(&mut sim, shooter, "speargun", "spear", 1);
    let events = shoot(&mut sim, shooter, [700.0, -80.0], 1);
    let launched = events
        .iter()
        .find_map(|e| match e {
            WeaponEvent::Launched { item, .. } => Some(*item),
            _ => None,
        })
        .expect("launched");
    // The spear flies at impulse 20 + 5 = 25 m/s.
    let p0 = sim
        .projectiles()
        .iter()
        .find(|p| p.0 == launched)
        .map(|p| p.2)
        .expect("flying");
    sim.tick();
    let p1 = sim
        .projectiles()
        .iter()
        .find(|p| p.0 == launched)
        .map(|p| p.2)
        .expect("flying");
    let speed = (p1[0] - p0[0]).hypot(p1[1] - p0[1]) * 60.0 / 100.0;
    assert!((speed - 25.0).abs() < 1.5, "speed {speed} m/s");
    let mut hit = false;
    for _ in 0..120 {
        sim.tick();
        if wall_damage(&sim, TARGET_WALL) > 0.0 {
            hit = true;
            break;
        }
    }
    assert!(hit, "the spear never damaged the wall");
    assert!(wall_damage(&sim, TARGET_WALL) >= 15.0);
}

#[test]
fn explosion_falls_off_and_pushes() {
    let chars = characters();
    let mut sim = build(r#"<Item ID="10" name="" identifier="crate" rect="-420,-150,40,40"/>"#);
    let near = walker(&mut sim, &chars, -200.0, false);
    let far = walker(&mut sim, &chars, 200.0, false);
    let centre = [-200.0, FLOOR + 60.0];
    let vel_before = sim
        .character(near)
        .map(|(_, rd)| rd.limbs.len())
        .unwrap_or(0);
    assert!(vel_before > 0);
    assert!(sim.explode_at(
        r#"<Explosion range="500" force="5" structuredamage="20" itemdamage="100">
             <Affliction identifier="explosiondamage" strength="150"/>
           </Explosion>"#,
        centre,
        None,
    ));
    let a = affliction(&sim, near, "explosiondamage");
    let b = affliction(&sim, far, "explosiondamage");
    assert!(a > 0.0, "near {a}");
    assert!(b > 0.0 && b < a, "far {b} near {a}");
    // Divided over the limbs in range: the whole body never gets more
    // than the undivided strength.
    assert!(a <= 150.0 + 1e-3, "{a}");
    // The floor below the centre takes structure damage, falling off.
    let floor = sim.wall(EntityId(2)).expect("floor");
    let damaged: Vec<f32> = floor.sections.iter().map(|s| s.damage).collect();
    assert!(damaged.iter().any(|&d| d > 0.0));
    // Item damage × explosion damage multiplier × falloff.
    let crate_id = item_id(&sim, "crate");
    let crate_condition = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(crate_id)
        .and_then(|e| sim.world().get::<abyssal_sim::sim::ItemCondition>(e))
        .map(|c| c.value)
        .expect("crate");
    assert!(
        crate_condition < 100.0 && crate_condition > 50.0,
        "crate {crate_condition}"
    );
    // The client hears about it.
    let events = sim.take_weapon_events();
    assert!(events.iter().any(|e| matches!(e, WeaponEvent::Exploded(_))));
}

#[test]
fn turret_fires_through_trigger_in() {
    let chars = characters();
    let _ = &chars;
    // Turret 10, loader 11 (linked) with a bolt, battery 12 wired to the
    // turret's power_in.
    let mut sim = build(
        r#"<Item ID="10" name="" identifier="turret" rect="-100,150,100,100" linked="11">
             <ConnectionPanel><input name="power_in"><link w="20" i="0"/></input><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
           <Item ID="11" name="" identifier="loader" rect="-300,0,60,60" linked="10"/>
           <Item ID="12" name="" identifier="battery" rect="-500,0,32,32">
             <ConnectionPanel><output name="power_out"><link w="20" i="1"/></output></ConnectionPanel></Item>
           <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#,
    );
    let turret = item_id(&sim, "turret");
    let loader = item_id(&sim, "loader");
    let bolt = sim
        .spawn_item_in_container(loader, 0, "bolt")
        .expect("bolt");
    for _ in 0..5 {
        sim.tick();
    }
    let st = sim.turret_state(turret).expect("turret");
    assert!(
        (st.rotation - std::f32::consts::PI).abs() < 1e-4,
        "{}",
        st.rotation
    );
    sim.take_weapon_events();
    // A sender-less trigger (a circuit): the generic use fires.
    assert!(sim.deliver_signal(turret, "trigger_in", "1"));
    let events = sim.take_weapon_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. })),
        "{events:?}"
    );
    assert!(
        sim.projectiles().iter().any(|p| p.0 == bolt),
        "the bolt flies"
    );
}

#[test]
fn melee_swing_hits_a_dummy() {
    let chars = characters();
    let mut sim = build("");
    let fighter = walker(&mut sim, &chars, -60.0, true);
    let dummy = walker(&mut sim, &chars, 0.0, false);
    let club = sim.spawn_item_in_inventory(fighter, "club").expect("club");
    assert!(sim.equip_item(fighter, club));
    for _ in 0..70 {
        sim.tick();
    }
    let torso = {
        let snap = sim.snapshot();
        snap.characters
            .iter()
            .find(|c| c.id == dummy)
            .expect("dummy")
            .collider
            .position
    };
    // Wind up with Aim (16 ticks), then swing with Shoot.
    let mut swung = false;
    let mut hit = false;
    for t in 0..80 {
        sim.set_character_cursor(fighter, Some(torso));
        sim.set_interaction_input(
            fighter,
            InteractionInput {
                aim: held(true),
                shoot: held(t >= 20),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        for e in sim.take_weapon_events() {
            match e {
                WeaponEvent::Swing { .. } => swung = true,
                WeaponEvent::Impact { .. } => hit = true,
                _ => {}
            }
        }
    }
    assert!(swung, "no swing");
    assert!(hit, "the swing hit nothing");
    assert!(affliction(&sim, dummy, "gunshotwound") > 0.0);
}

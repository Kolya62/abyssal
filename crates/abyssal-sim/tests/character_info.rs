// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character infos in the simulation (`docs/specs/character-info.md`
//! §18 tests 8, 9, 11, 12): job items, ID card tags and access, effective
//! skill levels with wearables, skill gain. Hand-written fixtures only.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::jobs::{CrewContent, JobsFile, Team};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::EntityIndex;
use abyssal_sim::sim::info::{IdCard, InfoEvent};
use abyssal_sim::sim::interaction::reach;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

/// In-memory character files; lookups ignore case.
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

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true" specifierTags="true">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, RightHand, LeftHand, Any, Any, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const WALKER_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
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

const WALKER_WALK: &str = r#"<WalkerWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70" climbspeed="1.5" climbstepheight="30"
  climbbodymovedistance="0.2" climbbodymoveforce="10" climbhandmoveforce="10" climbfootmoveforce="10"/>"#;

const WALKER_RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  headleanamount="0.1" torsoleanamount="0.07" footmovestrength="9" footangle="10"
  legbendtorque="50" handmoveamount="0.15,0" handclampy="-0.1" stepliftamount="5"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const WALKER_CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" handclampy="-0.2"
  movedownamountwhenstationary="0.2" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const WALKER_SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="20" foottorque="1"/>"#;

const WALKER_SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5"/>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters/Walker";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Walker.xml"), WALKER),
        (
            format!("{dir}/Ragdolls/WalkerDefaultRagdoll.xml"),
            WALKER_RAGDOLL,
        ),
        (format!("{dir}/Animations/WalkerWalk.xml"), WALKER_WALK),
        (format!("{dir}/Animations/WalkerRun.xml"), WALKER_RUN),
        (format!("{dir}/Animations/WalkerCrouch.xml"), WALKER_CROUCH),
        (
            format!("{dir}/Animations/WalkerSwimSlow.xml"),
            WALKER_SWIM_SLOW,
        ),
        (
            format!("{dir}/Animations/WalkerSwimFast.xml"),
            WALKER_SWIM_FAST,
        ),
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
    let prefabs = CharacterPrefabs::build(&list, &fs);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const ITEMS: &str = r#"<Items>
  <Item identifier="idcard" tags="smallitem,identitycard"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <IdCard slots="Card,Any"/></Item>
  <Item identifier="cap" tags="smallitem"><Sprite texture="h.png" sourcerect="0,0,8,8"/>
    <Wearable slots="Head,Any">
      <SkillModifier skillidentifier="mechanical" skillvalue="10"/>
      <StatValue stattype="MechanicalSkillBonus" value="2"/>
    </Wearable></Item>
  <Item identifier="suit"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <Wearable slots="InnerClothes,Any"/></Item>
  <Item identifier="badge" tags="smallitem"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <Wearable slots="Any"><SkillModifier skillidentifier="mechanical" skillvalue="50"/></Wearable></Item>
  <Item identifier="welder" tags="smallitem"><Sprite texture="w.png" sourcerect="0,0,16,8"/>
    <Holdable slots="RightHand,LeftHand,Any"/>
    <ItemContainer capacity="1"><Containable items="tank"/></ItemContainer></Item>
  <Item identifier="tank" tags="smallitem"><Sprite texture="t.png" sourcerect="0,0,8,8"/>
    <Pickable slots="Any"/></Item>
  <Item identifier="lock"><Sprite texture="l.png" sourcerect="0,0,40,40"/>
    <ItemComponent canbeselected="true"><RequiredItem items="id_mechanic" type="Picked"/></ItemComponent></Item>
  <Item identifier="anylock"><Sprite texture="l.png" sourcerect="0,0,40,40"/>
    <ItemComponent canbeselected="true"><RequiredItem items="idcard" type="Picked"/></ItemComponent></Item>
</Items>"#;

const JOBS: &str = r#"<Jobs>
  <Job identifier="mechanic" initialcount="1" vitalitymodifier="10">
    <Skills>
      <Skill identifier="mechanical" level="40,50" primary="true" pricemultiplier="20"/>
      <Skill identifier="electrical" level="25,35"/>
    </Skills>
    <ItemSet>
      <Item identifier="idcard" equip="true"/>
      <Item identifier="cap" equip="true"/>
      <Item identifier="suit" equip="true"/>
      <Item identifier="badge"/>
      <Item identifier="welder"><Item identifier="tank"/></Item>
      <Item identifier="badge" gamemode="PvP"/>
      <Item identifier="missing"/>
    </ItemSet>
  </Job>
</Jobs>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let walls: &'static Document = Box::leak(Box::new(
        Document::parse(
            r#"<prefabs><wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall></prefabs>"#,
        )
        .expect("walls"),
    ));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
        PrefabFile {
            root: &walls.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

fn room() -> Simulation {
    let xml = r#"<Submarine name="Room" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
      <Item ID="3" name="" identifier="lock" rect="100,-120,40,40"/>
      <Item ID="4" name="" identifier="anylock" rect="100,-120,40,40"/>
      <WayPoint ID="5" x="52" y="-77" spawn="Human" job="mechanic" idcardtags="ID_Mechanic, ,extra" idcarddesc="Desc"/>
      <WayPoint ID="6" x="0" y="-77" spawn="Path"/>
    </Submarine>"#;
    let prefabs = map_prefabs();
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    assert!(
        world.submarines[0].issues.is_empty(),
        "{:?}",
        world.submarines[0].issues
    );
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let jobs = Document::parse(JOBS).expect("jobs");
    let settings = Document::parse(
        r#"<SkillSettings SingleRoundSkillGainMultiplier="5" SkillIncreasePerRepair="40"/>"#,
    )
    .expect("settings");
    let content = CrewContent::build(
        &[JobsFile {
            root: &jobs.root,
            package: 0,
        }],
        &[(&settings.root, 0)],
        &[],
    );
    assert!(content.errors.is_empty(), "{:?}", content.errors);
    sim.set_crew_content(Arc::new(content), false, false);
    sim
}

fn entity(sim: &Simulation, id: EntityId) -> bevy_ecs::entity::Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(id)
        .expect("entity")
}

fn tags(sim: &Simulation, item: EntityId) -> Vec<String> {
    sim.world()
        .resource::<abyssal_sim::sim::inventory::Placements>()
        .0
        .get(&item)
        .map(|p| p.tags.clone())
        .unwrap_or_default()
}

fn items_named(sim: &Simulation, prefabs: &MapPrefabs, ch: EntityId, id: &str) -> Vec<EntityId> {
    let store = sim.inventories().expect("inventories");
    let inv = store.character_inventory(ch).expect("inventory");
    let mut all = store.get(inv).expect("inv").all_items();
    // Contained items too.
    let mut i = 0;
    while i < all.len() {
        for &k in store.owned_by(all[i]) {
            all.extend(store.get(k).map(|x| x.all_items()).unwrap_or_default());
        }
        i += 1;
    }
    all.into_iter()
        .filter(|&x| {
            let e = entity(sim, x);
            sim.world()
                .get::<abyssal_sim::sim::ItemRef>(e)
                .is_some_and(|r| prefabs.items[r.prefab].identifier == id)
        })
        .collect()
}

#[test]
fn test_crew_spawns_with_job_items_cards_and_skills() {
    let mut sim = room();
    let prefabs = map_prefabs();
    let chars = characters();
    sim.sub_access_mut().0[0].team = Team::Team1;
    let crew = sim.spawn_test_crew(&chars, 0);
    // The fixture species is "Walker"; the test crew is human: nobody.
    assert!(crew.is_empty());
    // The same steps for a Walker crew member.
    let job = sim
        .crew_content()
        .jobs
        .get("mechanic")
        .cloned()
        .expect("job");
    let mut info = sim.create_info(&chars, "Walker", Some((job, 0)), "Test Name");
    assert!(info.head.is_some(), "specifier tags and heads");
    info.team = Team::Team1;
    let point = sim.waypoints()[0].clone();
    assert!(point.human);
    assert_eq!(point.id_card_tags, ["id_mechanic", "extra"]);
    assert_eq!(point.local, [60.0, -85.0]);
    let at = sim.spawn_point_position(&point);
    let ch = sim.spawn_with_info(&chars, info, at).expect("spawn");
    sim.initialize_crew_member(ch, Some(&point));
    assert!(sim.character_info(ch).expect("info").start_items_given);

    // Items: equipped ones in their slots, the badge in Any, the tank in
    // the welder, PvP and unknown items skipped.
    let card = items_named(&sim, &prefabs, ch, "idcard");
    assert_eq!(card.len(), 1);
    assert_eq!(items_named(&sim, &prefabs, ch, "badge").len(), 1);
    let welder = items_named(&sim, &prefabs, ch, "welder");
    let tank = items_named(&sim, &prefabs, ch, "tank");
    assert_eq!((welder.len(), tank.len()), (1, 1));
    let store = sim.inventories().expect("inv");
    assert_eq!(store.container_of(tank[0]), Some(welder[0]));
    let slots = sim.character_slot_types(ch);
    let inv = store.character_inventory(ch).expect("inv");
    let slot_of = |item: EntityId| {
        let i = store.get(inv).expect("inv").find(item).expect("slot");
        slots[i]
    };
    use abyssal_content::prefabs::inventory::slot;
    assert_eq!(slot_of(card[0]), slot::CARD);
    assert_eq!(
        slot_of(items_named(&sim, &prefabs, ch, "cap")[0]),
        slot::HEAD
    );
    assert_eq!(
        slot_of(items_named(&sim, &prefabs, ch, "suit")[0]),
        slot::INNER_CLOTHES
    );

    // The ID card (§9.2).
    let t = tags(&sim, card[0]);
    for wanted in ["name:Test Name", "id_mechanic", "extra", "jobid:mechanic"] {
        assert!(t.iter().any(|x| x == wanted), "{wanted}: {t:?}");
    }
    assert_eq!(t.iter().filter(|x| *x == "id_mechanic").count(), 1);
    let c = sim
        .world()
        .get::<IdCard>(entity(&sim, card[0]))
        .expect("card");
    assert_eq!(c.owner_name, "Test Name");
    assert_eq!(c.owner_job_id, "mechanic");
    assert_eq!(c.owner_tags, ["head1", "male"]);
    assert_eq!(c.team, Team::Team1);
    assert_eq!(c.description, "Desc");
    assert_eq!(c.submarine_specific_id, 0);

    // Effective skill: job level + cap modifier 10 + bonus stat 2; the
    // badge in an Any slot does not count.
    let base = sim
        .character_info(ch)
        .and_then(|i| i.job.as_ref())
        .map(|j| j.level("mechanical"))
        .expect("level");
    assert!((40.0..=50.0).contains(&base));
    let eff = sim.skill_level(ch, "mechanical");
    assert!((eff - (base + 12.0)).abs() < 1e-4, "{eff} vs {base}");
    assert_eq!(sim.skill_level(ch, "helm"), 0.0);
    assert!(sim.character_info(ch).expect("info").salary > 0);

    // Access (§9.3): the card's `id_mechanic` tag opens the lock; another
    // team's card does not, but the generic `idcard` rule still passes.
    let c_e = entity(&sim, ch);
    let lock = entity(&sim, EntityId(3));
    let anylock = entity(&sim, EntityId(4));
    assert!(reach::has_required_items(sim.world(), c_e, lock, 0).0);
    let card_e = entity(&sim, card[0]);
    sim.world_mut()
        .get_mut::<IdCard>(card_e)
        .expect("card")
        .team = Team::Team2;
    assert!(!reach::has_required_items(sim.world(), c_e, lock, 0).0);
    assert!(reach::has_required_items(sim.world(), c_e, anylock, 0).0);

    // Skill gain (§4.6): a repair in test mode gains 200 ÷ level^1.5.
    sim.take_info_events();
    assert!(sim.set_character_skill(ch, "mechanical", 43.7));
    abyssal_sim::sim::info::skills::on_repaired(sim.world_mut(), c_e, &["mechanical".to_owned()]);
    let level = sim
        .character_info(ch)
        .and_then(|i| i.job.as_ref())
        .map(|j| j.level("mechanical"))
        .expect("level");
    assert!((level - 44.39).abs() < 0.01, "{level}");
    let events = sim.take_info_events();
    assert!(matches!(
        events.last(),
        Some(InfoEvent::SkillChanged { skill, .. }) if skill == "mechanical"
    ));
}

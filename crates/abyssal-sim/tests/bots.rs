// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What crew bots do by themselves and on orders, on hand-written fixtures:
//! `docs/specs/ai-objectives.md`, `docs/specs/ai-human.md`.

#[path = "bots/scene.rs"]
mod scene;

use abyssal_content::jobs::Team;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, Simulation};
use scene::*;

/// A turret on the roof with its periscope, loader and capacitor in the
/// room.
const GUN: &str = r#"
  <Item ID="10" name="" identifier="turret" rect="-50,380,100,100" linked="11">
    <ConnectionPanel><input name="power_in"><link w="20" i="0"/></input>
      <input name="position_in"><link w="21" i="0"/></input>
      <input name="trigger_in"><link w="22" i="0"/></input></ConnectionPanel></Item>
  <Item ID="11" name="" identifier="loader" rect="300,-100,60,60" linked="10"/>
  <Item ID="12" name="" identifier="capacitor" rect="-500,-100,32,32">
    <ConnectionPanel><input name="power_in"/><output name="power_out"><link w="20" i="1"/></output></ConnectionPanel></Item>
  <Item ID="13" name="" identifier="periscope" rect="0,-80,32,90">
    <ConnectionPanel><output name="position_out"><link w="21" i="1"/></output>
      <output name="trigger_out"><link w="22" i="1"/></output></ConnectionPanel></Item>
  <Item ID="14" name="" identifier="cabinet" rect="700,-100,40,40"/>
  <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
  <Item ID="21" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
  <Item ID="22" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#;

/// Shots of the turret in `n` ticks.
fn fired(sim: &mut Simulation, n: u32) -> usize {
    let turret = item(sim, "turret");
    let mut shots = 0;
    for _ in 0..n {
        sim.tick();
        shots += sim
            .take_weapon_events()
            .iter()
            .filter(|e| matches!(e, WeaponEvent::Fired { item, .. } if *item == turret))
            .count();
    }
    shots
}

/// `ai-objectives.md` §5.1, §5.5 (audit A3): the ordered gunner walks to the
/// periscope, sees that the turret is empty, fetches a shell from the
/// cabinet, brings it to the loader, goes back and shoots the monster above.
#[test]
fn a_gunner_loads_aims_and_hits() {
    let chars = characters();
    let mut sim = deck(GUN);
    let gunner = bot(&mut sim, &chars, "gunner", -300.0);
    let cabinet = item(&sim, "cabinet");
    for _ in 0..2 {
        assert!(sim.spawn_item_in_container(cabinet, 0, "shell").is_some());
    }
    let prey = sim
        .spawn_character(&chars, "Blob", [500.0, 1500.0])
        .expect("blob");
    ticks(&mut sim, 5);
    let turret = item(&sim, "turret");
    order(&mut sim, gunner, "operateweapons", "", Some(turret));
    // Its icon hangs over the periscope (`character-hud.md` §11.3).
    let given = &sim.character_orders(gunner)[0];
    let over = sim.order_icon_target(given);
    assert_eq!(over, Some(item(&sim, "periscope")));
    let mut said = Vec::new();
    let hit = until(&mut sim, 3600, |s| {
        said.extend(lines(s));
        s.character_health(prey)
            .is_some_and(|h| h.vitality_read() < 99.0)
    });
    assert!(hit, "{}\n{said:?}", sim.ai_debug(gunner));
    for line in [
        "DialogAffirmative",
        "DialogLoadTurret",
        "DialogUnidentifiedTargetSpotted",
        "DialogFireTurret",
    ] {
        assert!(said.iter().any(|l| l == line), "{line} in {said:?}");
    }
}

/// §5.5 steps 5 and 8: a friend outside is no target.
#[test]
fn a_gunner_leaves_friends_alone() {
    let chars = characters();
    let mut sim = deck(GUN);
    let gunner = bot(&mut sim, &chars, "gunner", 0.0);
    let loader = item(&sim, "loader");
    for _ in 0..2 {
        assert!(sim.spawn_item_in_container(loader, 0, "shell").is_some());
    }
    let friend = human(&mut sim, &chars, "mechanic", 200.0);
    sim.teleport_character(friend, [500.0, 1500.0]);
    ticks(&mut sim, 5);
    let turret = item(&sim, "turret");
    order(&mut sim, gunner, "operateweapons", "", Some(turret));
    assert_eq!(fired(&mut sim, 900), 0, "{}", sim.ai_debug(gunner));
    // The same swimmer of another team is a target.
    let e = entity(&sim, friend);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = Team::Team2;
    sim.teleport_character(friend, [500.0, 1500.0]);
    let shots = fired(&mut sim, 300);
    assert!(
        shots > 0,
        "{:?} {:?} {}",
        sim.npc_position(friend),
        sim.turret_state(turret),
        sim.ai_debug(gunner)
    );
}

/// How fast the capacitor recharges.
fn recharge(sim: &Simulation) -> f32 {
    let b = entity(sim, item(sim, "capacitor"));
    abyssal_sim::sim::ai::objectives::operate::recharge_ratio(sim.world(), b)
}

/// §7 (audit A4): ordered to charge batteries, a bot sets them to half
/// speed; ordered to stop, to none.
#[test]
fn batteries_are_charged_and_left_alone() {
    let chars = characters();
    let mut sim = deck(GUN);
    let who = bot(&mut sim, &chars, "mechanic", -300.0);
    ticks(&mut sim, 5);
    order(&mut sim, who, "chargebatteries", "stopcharging", None);
    assert!(
        until(&mut sim, 900, |s| recharge(s) == 0.0),
        "{}",
        sim.ai_debug(who)
    );
    order(&mut sim, who, "chargebatteries", "charge", None);
    assert!(
        until(&mut sim, 900, |s| (recharge(s) - 0.5).abs() < 0.01),
        "{}",
        sim.ai_debug(who)
    );
}

/// The items lying directly in a container.
fn inside(sim: &Simulation, container: EntityId) -> Vec<String> {
    let c = entity(sim, container);
    abyssal_sim::sim::ai::items::contained(sim.world(), c)
        .into_iter()
        .filter_map(|i| abyssal_sim::sim::ai::items::identifier(sim.world(), i))
        .collect()
}

/// §17.4 (A4): "load turret ammo" fills the loader from the cabinet and
/// takes nothing out of it again.
#[test]
fn loaders_are_filled() {
    let chars = characters();
    let mut sim = deck(GUN);
    let who = bot(&mut sim, &chars, "mechanic", -300.0);
    let (cabinet, loader) = (item(&sim, "cabinet"), item(&sim, "loader"));
    for _ in 0..3 {
        assert!(sim.spawn_item_in_container(cabinet, 0, "shell").is_some());
    }
    ticks(&mut sim, 5);
    order(&mut sim, who, "loaditems", "turretammo", None);
    assert!(
        until(&mut sim, 3600, |s| inside(s, loader).len() == 2),
        "{}",
        sim.ai_debug(who)
    );
    ticks(&mut sim, 600);
    assert_eq!(inside(&sim, loader).len(), 2);
    assert_eq!(inside(&sim, cabinet).len(), 1);
}

const CABINETS: &str = r#"
  <Item ID="14" name="" identifier="cabinet" rect="700,-100,40,40"/>
  <Item ID="15" name="" identifier="medcabinet" rect="-800,-100,40,40"/>"#;

/// §17.3 and `ai-human.md` §13.4 (A5, A6): a bot with nothing to do puts
/// loose things of its room where they belong; what the player marked to be
/// ignored stays.
#[test]
fn idle_bots_tidy_up() {
    let chars = characters();
    let mut sim = deck(CABINETS);
    let who = bot(&mut sim, &chars, "mechanic", 0.0);
    let wrench = sim
        .spawn_item_at("wrench", [200.0, -180.0], Some(0))
        .expect("wrench");
    let bandage = sim
        .spawn_item_at("bandage", [-200.0, -180.0], Some(0))
        .expect("bandage");
    let beam = sim
        .spawn_item_at("beam", [300.0, -180.0], Some(0))
        .expect("beam");
    let ignore = sim
        .order_prefabs()
        .get("ignorethis")
        .cloned()
        .expect("order");
    let mut o = abyssal_sim::sim::crew::Order::new(ignore);
    o.target = abyssal_sim::sim::crew::OrderTarget::Entity(beam);
    o.giver = Some(who);
    assert!(sim.issue_order(None, o, "", true));
    let (cabinet, medical) = (item(&sim, "cabinet"), item(&sim, "medcabinet"));
    let done = until(&mut sim, 5400, |s| {
        inside(s, cabinet).contains(&"wrench".to_owned())
            && inside(s, medical).contains(&"bandage".to_owned())
    });
    assert!(done, "{wrench:?} {bandage:?}\n{}", sim.ai_debug(who));
    assert_eq!(inside(&sim, cabinet), ["wrench"], "the ignored beam stays");
}

/// §17.3 (A4): the order to clean up works in other rooms too.
#[test]
fn ordered_cleanup_reaches_other_rooms() {
    let chars = characters();
    let mut sim = two_rooms(CABINETS);
    let who = bot(&mut sim, &chars, "mechanic", 500.0);
    sim.spawn_item_at("wrench", [-500.0, -180.0], Some(0))
        .expect("wrench");
    ticks(&mut sim, 5);
    order(&mut sim, who, "cleanupitems", "", None);
    let cabinet = item(&sim, "cabinet");
    assert!(
        until(&mut sim, 5400, |s| inside(s, cabinet) == ["wrench"]),
        "{}",
        sim.ai_debug(who)
    );
}

/// `ai-human.md` §7.4 step 3 (A5): what an idle bot has in its hands goes to
/// a pocket; what does not fit there to a container.
#[test]
fn idle_hands_are_emptied() {
    let chars = characters();
    let mut sim = deck(CABINETS);
    let who = bot(&mut sim, &chars, "mechanic", 0.0);
    let wrench = sim.spawn_item_in_inventory(who, "wrench").expect("wrench");
    assert!(sim.hold_item(who, wrench));
    let held = |s: &Simulation| abyssal_sim::sim::ai::items::held(s.world(), entity(s, who)).len();
    assert_eq!(held(&sim), 1);
    assert!(until(&mut sim, 600, |s| held(s) == 0));
    assert!(
        sim.carried_items(who).contains(&wrench),
        "it is in a pocket"
    );
    let beam = sim.spawn_item_in_inventory(who, "beam").expect("beam");
    assert!(sim.hold_item(who, beam));
    let cabinet = item(&sim, "cabinet");
    assert!(
        until(&mut sim, 1800, |s| inside(s, cabinet) == ["beam"]),
        "{}",
        sim.ai_debug(who)
    );
}

/// §17.5 (A4): items marked for it are carried to the deconstructor, which
/// is switched on.
#[test]
fn marked_items_are_taken_apart() {
    let chars = characters();
    let mut sim =
        deck(r#"<Item ID="16" name="" identifier="deconstructor" rect="600,-100,100,100"/>"#);
    let who = bot(&mut sim, &chars, "mechanic", 0.0);
    let wrench = sim
        .spawn_item_at("wrench", [-300.0, -180.0], Some(0))
        .expect("wrench");
    let mark = sim
        .order_prefabs()
        .get("deconstructthis")
        .cloned()
        .expect("order");
    let mut o = abyssal_sim::sim::crew::Order::new(mark);
    o.target = abyssal_sim::sim::crew::OrderTarget::Entity(wrench);
    o.giver = Some(who);
    let hints = |s: &Simulation| {
        let facts = s.hint_facts(who).expect("facts");
        (facts.marked, facts.deconstruct_order)
    };
    assert_eq!(hints(&sim), (0, false));
    assert!(sim.item_mark(wrench).is_none());
    assert!(sim.issue_order(None, o, "", true));
    // The slot shows the mark (`inventory-hud.md` §5.6), the hints know.
    assert!(sim.item_mark(wrench).is_some());
    ticks(&mut sim, 5);
    assert_eq!(hints(&sim), (1, false));
    order(&mut sim, who, "deconstructitems", "", None);
    assert_eq!(hints(&sim), (1, true));
    let gone = until(&mut sim, 5400, |s| condition(s, wrench).is_none());
    assert!(gone, "{}", sim.ai_debug(who));
    // Without a deconstructor the bot says so and the order is over.
    let mut sim = deck("");
    let who = bot(&mut sim, &chars, "mechanic", 0.0);
    ticks(&mut sim, 5);
    order(&mut sim, who, "deconstructitems", "", None);
    let said = until(&mut sim, 120, |s| {
        lines(s)
            .iter()
            .any(|l| l == "orderdialogself.deconstructitem.nodeconstructor")
    });
    assert!(said);
    assert!(sim.character_orders(who).is_empty());
}

/// §14 (A4): the order to find a weapon ends with the best one in hand: not
/// the stunner, which the order excludes, nor the club.
#[test]
fn find_weapon_takes_the_best() {
    let chars = characters();
    let mut sim = deck(CABINETS);
    let who = bot(&mut sim, &chars, "mechanic", 0.0);
    let cabinet = item(&sim, "cabinet");
    for i in ["club", "popgun", "stunstick"] {
        assert!(sim.spawn_item_in_container(cabinet, 0, i).is_some(), "{i}");
    }
    let gun = item(&sim, "popgun");
    assert!(sim.spawn_item_in_container(gun, 0, "pellet").is_some());
    ticks(&mut sim, 5);
    order(&mut sim, who, "findweapon", "", None);
    let armed = until(&mut sim, 1800, |s| {
        abyssal_sim::sim::ai::items::in_hands(s.world(), entity(s, who), entity(s, gun))
    });
    assert!(armed, "{}", sim.ai_debug(who));
    ticks(&mut sim, 5);
    assert!(sim.character_orders(who).is_empty(), "the order is over");
}

/// §14 (A4), for a crew that is not the player's: an enemy told to prepare
/// for boarding puts on a suit, takes a weapon and what else there is.
#[test]
fn an_enemy_prepares_for_boarding() {
    let chars = characters();
    let mut sim = deck(CABINETS);
    let who = bot(&mut sim, &chars, "gunner", 0.0);
    ticks(&mut sim, 5);
    sim.remove_from_crew(who, true, false);
    let e = entity(&sim, who);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = Team::None;
    sim.world_mut()
        .resource_mut::<abyssal_sim::sim::info::SubAccess>()
        .0[0]
        .team = Team::None;
    let cabinet = item(&sim, "cabinet");
    for i in ["suit", "club", "cap", "tank"] {
        assert!(sim.spawn_item_in_container(cabinet, 0, i).is_some(), "{i}");
    }
    ticks(&mut sim, 5);
    lines(&mut sim);
    order(&mut sim, who, "prepareforboarding", "", None);
    let mut said = Vec::new();
    let ready = until(&mut sim, 3600, |s| {
        said.extend(lines(s));
        let worn: Vec<String> = abyssal_sim::sim::ai::items::worn(s.world(), entity(s, who))
            .into_iter()
            .filter_map(|i| abyssal_sim::sim::ai::items::identifier(s.world(), i))
            .collect();
        worn.contains(&"suit".to_owned()) && s.carried_items(who).len() >= 4
    });
    assert!(ready, "{}", sim.ai_debug(who));
    assert!(said.is_empty(), "an enemy crew keeps quiet: {said:?}");
}

fn vitality(sim: &Simulation, who: EntityId) -> f32 {
    sim.character_health(who).expect("health").vitality_read()
}

/// §8 (audit A2): the doctor hears of a wounded crew member, fetches
/// bandages and treats it until it is well.
#[test]
fn a_doctor_treats_the_wounded() {
    let chars = characters();
    let mut sim = deck(CABINETS);
    let doctor = bot(&mut sim, &chars, "medicaldoctor", 400.0);
    let patient = bot(&mut sim, &chars, "mechanic", -200.0);
    let medical = item(&sim, "medcabinet");
    for _ in 0..4 {
        assert!(sim.spawn_item_in_container(medical, 0, "bandage").is_some());
    }
    ticks(&mut sim, 60);
    wound(&mut sim, patient, "internaldamage", 60.0);
    ticks(&mut sim, 2);
    assert!(vitality(&sim, patient) < 45.0);
    let mut said = Vec::new();
    let well = until(&mut sim, 5400, |s| {
        said.extend(lines(s));
        vitality(s, patient) > 75.0
    });
    assert!(well, "{}\n{said:?}", sim.ai_debug(doctor));
    assert!(
        said.iter().any(|l| l == "DialogFoundWoundedTarget"),
        "{said:?}"
    );
}

/// §8.2 step 2 (A2): an unconscious patient in a room without air is
/// dragged into the next one and treated there.
#[test]
fn the_unconscious_are_dragged_to_safety() {
    let chars = characters();
    let mut sim = two_rooms(CABINETS);
    let doctor = bot(&mut sim, &chars, "medicaldoctor", 600.0);
    let patient = bot(&mut sim, &chars, "mechanic", -300.0);
    for _ in 0..5 {
        assert!(sim.spawn_item_in_inventory(doctor, "bandage").is_some());
    }
    ticks(&mut sim, 30);
    wound(&mut sim, patient, "internaldamage", 110.0);
    order(&mut sim, doctor, "rescue", "", None);
    // The left room burns.
    let bad = entity(&sim, EntityId(1));
    let out = until(&mut sim, 5400, |s| {
        if let Some(mut h) = s
            .world_mut()
            .get_mut::<abyssal_sim::sim::water::HullState>(bad)
        {
            h.oxygen = 0.0;
        }
        if let Some(h) = s.character_health_mut(patient) {
            h.oxygen_available = 100.0;
        }
        s.npc_position(patient).is_some_and(|p| p[0] > 40.0)
    });
    assert!(
        out,
        "{:?}\n{}",
        sim.npc_position(patient),
        sim.ai_debug(doctor)
    );
}

/// §8.3, §8.1 (A2): without a medic aboard a bleeding bot looks after
/// itself; the doctor asks for nothing.
#[test]
fn a_wounded_doctor_treats_itself() {
    let chars = characters();
    let mut sim = deck(CABINETS);
    let doctor = bot(&mut sim, &chars, "medicaldoctor", 400.0);
    for _ in 0..4 {
        assert!(sim.spawn_item_in_inventory(doctor, "bandage").is_some());
    }
    ticks(&mut sim, 60);
    wound(&mut sim, doctor, "internaldamage", 50.0);
    let mut said = Vec::new();
    let well = until(&mut sim, 1800, |s| {
        said.extend(lines(s));
        vitality(s, doctor) > 80.0
    });
    assert!(well, "{} {}", vitality(&sim, doctor), sim.ai_debug(doctor));
    assert!(
        said.iter().any(|l| l == "OrderDialog.requestfirstaid"),
        "it reports its wounds: {said:?}"
    );
}

/// §8.2 step 2 (A2): welding fuel in an unconscious diver's suit goes out,
/// and a tank from its pocket goes in.
#[test]
fn a_rescuer_changes_the_tank() {
    let chars = characters();
    let mut sim = deck(CABINETS);
    let doctor = bot(&mut sim, &chars, "medicaldoctor", 100.0);
    let patient = bot(&mut sim, &chars, "mechanic", -100.0);
    let suit = sim.spawn_item_in_inventory(patient, "suit").expect("suit");
    assert!(sim.equip_item(patient, suit));
    assert!(sim.spawn_item_in_container(suit, 0, "fueltank").is_some());
    assert!(sim.spawn_item_in_inventory(patient, "tank").is_some());
    for _ in 0..5 {
        assert!(sim.spawn_item_in_inventory(doctor, "bandage").is_some());
    }
    ticks(&mut sim, 30);
    wound(&mut sim, patient, "internaldamage", 110.0);
    let changed = until(&mut sim, 1800, |s| inside(s, suit) == ["tank"]);
    assert!(
        changed,
        "{:?}\n{}",
        inside(&sim, suit),
        sim.ai_debug(doctor)
    );
}

/// `ai-human.md` §6.2 (audit A11): a bot outside turns on an enemy it sees.
#[test]
fn enemies_outside_are_spotted() {
    let chars = characters();
    let mut sim = deck("");
    let who = bot(&mut sim, &chars, "gunner", 0.0);
    ticks(&mut sim, 5);
    sim.teleport_character(who, [0.0, 2000.0]);
    let blob = sim
        .spawn_character(&chars, "Blob", [500.0, 2000.0])
        .expect("blob");
    order(&mut sim, who, "wait", "", None);
    let fights = until(&mut sim, 120, |s| s.ai_combat(who).is_some());
    assert!(fights, "{}", sim.ai_debug(who));
    assert_eq!(sim.ai_combat(who).map(|c| c.0), Some(blob));
}

/// `ai-human.md` §8.1 (A12): under a low ceiling a bot crouches, and stands
/// up again behind it.
#[test]
fn low_ceilings_make_bots_crouch() {
    let chars = characters();
    let mut sim = deck(r#"<Structure ID="40" name="" identifier="wall" rect="200,-15,300,32"/>"#);
    let who = bot(&mut sim, &chars, "mechanic", 0.0);
    ticks(&mut sim, 5);
    let crouching = |s: &Simulation| {
        s.world()
            .get::<abyssal_sim::sim::characters::Ragdoll>(entity(s, who))
            .is_some_and(|r| r.anim.crouching)
    };
    assert!(!crouching(&sim));
    let wait = sim.order_prefabs().get("wait").cloned().expect("order");
    let mut o = abyssal_sim::sim::crew::Order::new(wait);
    o.target = abyssal_sim::sim::crew::OrderTarget::Position {
        pos: [900.0, -150.0],
        hull: Some(EntityId(1)),
    };
    assert!(sim.set_character_order(who, o, true));
    assert!(until(&mut sim, 900, crouching_mut(&crouching)));
    let through = until(&mut sim, 1800, |s| {
        s.npc_position(who).is_some_and(|p| p[0] > 750.0) && !crouching(s)
    });
    assert!(through, "{:?} {}", sim.npc_position(who), sim.ai_debug(who));
}

fn crouching_mut<'a>(
    f: &'a dyn Fn(&Simulation) -> bool,
) -> impl FnMut(&mut Simulation) -> bool + 'a {
    move |s| f(s)
}

/// `ai-human.md` §13.5 step 4 (A6): an idle bot takes a free chair of its
/// room.
#[test]
fn idle_bots_sit_down() {
    let chars = characters();
    let mut sim = deck(r#"<Item ID="30" name="" identifier="chair" rect="-30,-100,60,90"/>"#);
    let who = bot(&mut sim, &chars, "mechanic", 0.0);
    let chair = entity(&sim, item(&sim, "chair"));
    let sits = until(&mut sim, 7200, |s| {
        s.world()
            .get::<abyssal_sim::sim::interaction::Interactor>(entity(s, who))
            .is_some_and(|i| i.secondary == Some(chair) || i.selected == Some(chair))
    });
    assert!(sits, "{}", sim.ai_debug(who));
}

/// `ai-objectives.md` §15 (A4): a security officer goes where it hears an
/// armed intruder.
#[test]
fn noises_are_inspected() {
    let chars = characters();
    let mut sim = two_rooms("");
    let who = bot(&mut sim, &chars, "watchman", 700.0);
    let foe = human(&mut sim, &chars, "mechanic", -700.0);
    let e = entity(&sim, foe);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = Team::Team2;
    let club = sim.spawn_item_in_inventory(foe, "club").expect("club");
    let club = entity(&sim, club);
    ticks(&mut sim, 60);
    let mut said = Vec::new();
    let came = until(&mut sim, 1800, |s| {
        abyssal_sim::sim::ai::targets::ensure_item(s.world_mut(), club);
        if let Some(mut t) = s
            .world_mut()
            .get_mut::<abyssal_sim::sim::ai::targets::AiTarget>(club)
        {
            t.sound = 3000.0;
        }
        said.extend(lines(s));
        s.npc_position(who).is_some_and(|p| p[0] < 100.0) || s.ai_combat(who).is_some()
    });
    assert!(said.iter().any(|l| l == "dialogheardenemy"), "{said:?}");
    assert!(came, "{}", sim.ai_debug(who));
}

/// `ai-objectives.md` §17.6 (A4): a guard searches a visitor that carries
/// stolen goods, warns it and gets them back.
#[test]
fn guards_search_visitors() {
    let chars = characters();
    let mut sim = deck(CABINETS);
    let guard = bot(&mut sim, &chars, "guard", 100.0);
    let thief = bot(&mut sim, &chars, "mechanic", -100.0);
    ticks(&mut sim, 5);
    let e = entity(&sim, guard);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = Team::FriendlyNpc;
    {
        let mut access = sim
            .world_mut()
            .resource_mut::<abyssal_sim::sim::info::SubAccess>();
        access.0[0].team = Team::FriendlyNpc;
        access.0[0].outpost = true;
    }
    let wrench = sim
        .spawn_item_in_inventory(thief, "wrench")
        .expect("wrench");
    sim.set_illegitimate_items([wrench]);
    let t = entity(&sim, thief);
    abyssal_sim::sim::ai::conduct::mark_criminal(sim.world_mut(), t);
    order(&mut sim, guard, "findthieves", "", None);
    let mut said = Vec::new();
    let searched = until(&mut sim, 5400, |s| {
        said.extend(lines(s));
        said.iter().any(|l| l == "dialogcheckstolenitems.comply")
    });
    assert!(searched, "{said:?}\n{}", sim.ai_debug(guard));
    assert!(!sim.carried_items(thief).contains(&wrench));
}

/// `ai-human.md` §17.2 (audit A1): somebody starts a conversation, others
/// answer; nobody talks in the test mode.
#[test]
fn the_crew_chats() {
    use abyssal_content::conversations::Conversations;
    use abyssal_sim::sim::crew::ChatEvent;
    use abyssal_sim::sim::crew::chatter::ChatterPlace;
    let xml = r#"<Conversations identifier="a" language="English">
      <Conversation line="Nice pump." speaker="0" flags="Inside" requirenextline="true">
        <Conversation line="Is it?" speaker="1" flags="Inside"/></Conversation>
      <Conversation line="Glub." speaker="0" flags="Underwater"/>
      <Conversation line="Aye." speaker="0" allowedjobs="captain"/></Conversations>"#;
    let doc = abyssal_xml::Document::parse(xml).expect("xml");
    let mut all = Conversations::default();
    all.add_file(&doc.root);
    let chars = characters();
    let mut sim = deck("");
    let a = bot(&mut sim, &chars, "mechanic", 0.0);
    bot(&mut sim, &chars, "mechanic", 100.0);
    sim.set_controlled(Some(a));
    sim.set_conversations(all.of("English"));
    let talk = |s: &mut Simulation, n: u32| -> Vec<String> {
        let mut out = Vec::new();
        for _ in 0..n {
            s.tick();
            for e in s.take_chat_events() {
                if let ChatEvent::Message(m) = e {
                    out.push(m.text);
                }
            }
        }
        out
    };
    assert!(talk(&mut sim, 900).is_empty(), "not in the test mode");
    sim.allow_chatter(ChatterPlace::default());
    assert_eq!(talk(&mut sim, 900), ["Nice pump.", "Is it?"]);
}

/// §17.2 (A1): an outpost NPC welcomes the first visitor in its room, once.
#[test]
fn outpost_people_greet() {
    use abyssal_content::conversations::Conversations;
    use abyssal_sim::sim::crew::ChatEvent;
    use abyssal_sim::sim::crew::chatter::ChatterPlace;
    let xml = r#"<Conversations identifier="a" language="English">
      <Conversation line="Welcome." speaker="0" flags="EnterOutpost,OutpostNPC"/></Conversations>"#;
    let doc = abyssal_xml::Document::parse(xml).expect("xml");
    let mut all = Conversations::default();
    all.add_file(&doc.root);
    let chars = characters();
    let mut sim = deck("");
    let visitor = bot(&mut sim, &chars, "mechanic", 0.0);
    let host = human(&mut sim, &chars, "mechanic", 100.0);
    let e = entity(&sim, host);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = Team::FriendlyNpc;
    sim.world_mut()
        .resource_mut::<abyssal_sim::sim::info::SubAccess>()
        .0[0]
        .outpost = true;
    sim.set_level_route(abyssal_sim::sim::level::LevelRoute {
        start_exit: [0.0; 2],
        end_exit: [0.0; 2],
        connection: false,
    });
    sim.set_controlled(Some(visitor));
    sim.set_conversations(all.of("English"));
    sim.allow_chatter(ChatterPlace::default());
    let mut heard = Vec::new();
    for _ in 0..600 {
        sim.tick();
        for e in sim.take_chat_events() {
            if let ChatEvent::Message(m) = e {
                heard.push(m.text);
            }
        }
    }
    assert_eq!(heard, ["Welcome."]);
}

/// Sets a room's water (share of its volume) and oxygen (percent).
fn set_room(sim: &mut Simulation, hull: u16, water: f32, oxygen: f32) {
    let e = entity(sim, EntityId(hull));
    if let Some(mut h) = sim
        .world_mut()
        .get_mut::<abyssal_sim::sim::water::HullState>(e)
    {
        let volume = h.volume();
        h.set_water(volume * water);
        h.oxygen = volume * oxygen / 100.0;
    }
}

fn wait_at(sim: &mut Simulation, who: EntityId, x: f32, hull: u16) {
    let wait = sim.order_prefabs().get("wait").cloned().expect("order");
    let mut o = abyssal_sim::sim::crew::Order::new(wait);
    o.target = abyssal_sim::sim::crew::OrderTarget::Position {
        pos: [x, -150.0],
        hull: Some(EntityId(hull)),
    };
    assert!(sim.set_character_order(who, o, true));
}

/// `ai-human.md` §15.2 step 6 (submarine audit N10): without orders a bot
/// does not go through a room without air to its work; ordered to, it does.
#[test]
fn unsafe_rooms_on_the_way_stop_bots_without_orders() {
    let chars = characters();
    let crosses = |ordered: bool| {
        let mut sim = three_rooms("");
        let doctor = bot(&mut sim, &chars, "medicaldoctor", -700.0);
        let patient = bot(&mut sim, &chars, "mechanic", 700.0);
        for _ in 0..5 {
            assert!(sim.spawn_item_in_inventory(doctor, "bandage").is_some());
        }
        for _ in 0..60 {
            set_room(&mut sim, 7, 0.0, 0.0);
            sim.tick();
        }
        wound(&mut sim, patient, "internaldamage", 60.0);
        if ordered {
            order(&mut sim, doctor, "rescue", "", None);
        }
        until(&mut sim, 1800, |s| {
            for (hull, oxygen) in [(1, 100.0), (7, 0.0), (8, 100.0)] {
                set_room(s, hull, 0.0, oxygen);
            }
            s.npc_position(doctor).is_some_and(|p| p[0] > 0.0)
        })
    };
    assert!(crosses(true), "ordered");
    assert!(!crosses(false), "of its own accord");
}

/// `ai-human.md` §15.2 step 9 (N11): the leader wears a suit and there is
/// none for the follower, who comes along all the same.
#[test]
fn a_follower_comes_without_a_suit() {
    let chars = characters();
    let mut sim = deck("");
    let leader = human(&mut sim, &chars, "mechanic", 700.0);
    let suit = sim.spawn_item_in_inventory(leader, "suit").expect("suit");
    assert!(sim.equip_item(leader, suit));
    assert!(sim.spawn_item_in_container(suit, 0, "tank").is_some());
    sim.set_controlled(Some(leader));
    let who = bot(&mut sim, &chars, "mechanic", -700.0);
    ticks(&mut sim, 5);
    let follow = sim.order_prefabs().get("follow").cloned().expect("order");
    let mut o = abyssal_sim::sim::crew::Order::new(follow);
    o.giver = Some(leader);
    assert!(sim.set_character_order(who, o, true));
    let came = until(&mut sim, 1200, |s| {
        s.npc_position(who).is_some_and(|p| p[0] > 400.0)
    });
    assert!(came, "{:?} {}", sim.npc_position(who), sim.ai_debug(who));
}

/// `ai-human.md` §15.5 (N19): a long way through water is made with the
/// scooter from the pocket, which gets a fresh battery; near the target it
/// is put away.
#[test]
fn swimmers_ride_their_scooter() {
    let chars = characters();
    let mut sim = deck("");
    let who = bot(&mut sim, &chars, "mechanic", -800.0);
    let suit = sim.spawn_item_in_inventory(who, "suit").expect("suit");
    assert!(sim.equip_item(who, suit));
    assert!(sim.spawn_item_in_container(suit, 0, "tank").is_some());
    let scooter = sim
        .spawn_item_in_inventory(who, "scooter")
        .expect("scooter");
    assert!(sim.spawn_item_in_inventory(who, "cell").is_some());
    for _ in 0..60 {
        set_room(&mut sim, 1, 1.0, 0.0);
        sim.tick();
    }
    wait_at(&mut sim, who, 900.0, 1);
    let holds = |s: &Simulation| {
        abyssal_sim::sim::ai::items::in_hands(s.world(), entity(s, who), entity(s, scooter))
    };
    let took = until(&mut sim, 300, |s| {
        set_room(s, 1, 1.0, 0.0);
        holds(s)
    });
    assert!(took, "{:?} {}", sim.npc_position(who), sim.ai_debug(who));
    assert_eq!(inside(&sim, scooter), ["cell"]);
    let away = until(&mut sim, 2400, |s| {
        set_room(s, 1, 1.0, 0.0);
        s.npc_position(who).is_some_and(|p| p[0] > 500.0) && !holds(s)
    });
    assert!(away, "{:?} {}", sim.npc_position(who), sim.ai_debug(who));
}

/// A dry room with a hole in its left wall, in open water.
fn breached(points: &str) -> Simulation {
    submarine(&format!(
        r#"<Submarine name="Breached" gameversion="1.15.40.0">
      <Hull ID="1" rect="0,200,800,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-16,-200,832,32"/>
      <Structure ID="3" name="" identifier="wall" rect="-16,216,832,16"/>
      <Structure ID="4" name="" identifier="wall" rect="-16,200,16,140"/>
      <Structure ID="5" name="" identifier="wall" rect="-16,-100,16,100"/>
      <Structure ID="7" name="" identifier="wall" rect="800,200,16,400"/>
      <Gap ID="6" rect="-16,60,16,160" horizontal="true"/>{points}
    </Submarine>"#
    ))
}

const HOLE_AND_WAY: &str = r#"
      <WayPoint ID="10" x="400" y="-142" spawn="Path" linkedto0="11"/>
      <WayPoint ID="11" x="-8" y="-20" spawn="Path" gap="6" linkedto0="10" linkedto1="12"/>
      <WayPoint ID="12" x="-300" y="-20" spawn="Path" linkedto0="11" linkedto1="13"/>
      <WayPoint ID="13" x="-700" y="700" spawn="Path" linkedto0="12" linkedto1="14"/>
      <WayPoint ID="14" x="-1100" y="-20" spawn="Path" linkedto0="13"/>"#;

/// `ai-human.md` §15.2 step 11 (N9): no waypoint leads through the hole,
/// but the bot sees it and swims in.
#[test]
fn swimmers_enter_through_a_hole() {
    let chars = characters();
    let mut sim = breached(r#"<WayPoint ID="10" x="400" y="-142" spawn="Path"/>"#);
    let who = bot(&mut sim, &chars, "mechanic", -350.0);
    sim.teleport_character(who, [-350.0, -20.0]);
    ticks(&mut sim, 5);
    let inside = until(&mut sim, 1800, |s| {
        s.npc_position(who).is_some_and(|p| p[0] > 60.0)
    });
    assert!(inside, "{:?} {}", sim.npc_position(who), sim.ai_debug(who));
}

/// `ai-objectives.md` §17.7 (A4): a trip leads out to a point of the level
/// and home again, and then it is over.
#[test]
fn a_trip_outside_ends_at_home() {
    let chars = characters();
    // Every room counts as an airlock when something marked so lies
    // elsewhere (`ai-human.md` §14.4, quirk).
    let mark = r#"<Item ID="60" name="" identifier="hatchmark" rect="1500,0,20,20"/>"#;
    let mut sim = breached(&format!("{HOLE_AND_WAY}{mark}"));
    let who = bot(&mut sim, &chars, "mechanic", 300.0);
    let suit = sim.spawn_item_in_inventory(who, "suit").expect("suit");
    assert!(sim.equip_item(who, suit));
    assert!(sim.spawn_item_in_container(suit, 0, "tank").is_some());
    ticks(&mut sim, 5);
    sim.world_mut()
        .insert_resource(abyssal_sim::sim::level::LevelWaypoints(vec![
            abyssal_sim::sim::level::LevelWaypoint {
                id: EntityId(9000),
                position: [-1100.0, 0.0],
                links: Vec::new(),
                obstructed: Vec::new(),
                cave: false,
                side_tunnel: false,
                submarine: None,
                path: true,
            },
        ]));
    // Not while a mission makes it too dangerous.
    sim.forbid_trips(true);
    order(&mut sim, who, "exploreoutside", "", None);
    let x = |s: &Simulation| s.npc_position(who).map_or(0.0, |p| p[0]);
    let mut said = Vec::new();
    let left = until(&mut sim, 900, |s| {
        said.extend(lines(s));
        x(s) < 0.0
    });
    assert!(!left, "{} {}", x(&sim), sim.ai_debug(who));
    assert!(
        said.iter().any(|l| l == "DialogNotSafeToGoOutside"),
        "{said:?}"
    );
    sim.forbid_trips(false);
    let out = until(&mut sim, 3600, |s| x(s) < -900.0);
    assert!(
        out,
        "{} alive {} {}",
        x(&sim),
        sim.character_alive(who),
        sim.ai_debug(who)
    );
    let home = until(&mut sim, 3600, |s| x(s) > 5.0);
    assert!(home, "{} {}", x(&sim), sim.ai_debug(who));
    ticks(&mut sim, 600);
    assert!(x(&sim) > 0.0, "it does not leave again: {}", x(&sim));
}

/// `ai-pathfinding.md` §7.1 step 3.1 (N29): a swimmer outside cuts the
/// corners of a path it can see across.
#[test]
fn swimmers_cut_corners_outside() {
    let chars = characters();
    let mut sim = breached(HOLE_AND_WAY);
    let who = bot(&mut sim, &chars, "mechanic", -1150.0);
    sim.teleport_character(who, [-1150.0, 0.0]);
    ticks(&mut sim, 5);
    let mut top = f32::MIN;
    let inside = until(&mut sim, 3600, |s| {
        let p = s.npc_position(who).unwrap_or_default();
        top = top.max(p[1]);
        p[0] > 40.0
    });
    assert!(inside, "{:?} {}", sim.npc_position(who), sim.ai_debug(who));
    assert!(top < 350.0, "it went round by the upper waypoint: {top}");
}

/// `ai-objectives.md` §14.3 step 2 (N38): in a room open to the sea the
/// crew fetches suits, the people of an outpost are content with masks.
#[test]
fn outpost_people_leave_the_suits_alone() {
    let chars = breathing_characters();
    // A room with a hole to the sea.
    let hole = format!(
        "{CABINETS}{}",
        r#"<Gap ID="50" rect="-1016,150,16,60" horizontal="true"/>"#
    );
    let takes = |npc: bool| {
        let mut sim = deck(&hole);
        let who = bot(&mut sim, &chars, "mechanic", 0.0);
        let cabinet = item(&sim, "cabinet");
        let suit = sim
            .spawn_item_in_container(cabinet, 0, "suit")
            .expect("suit");
        let mask = sim
            .spawn_item_in_container(cabinet, 0, "mask")
            .expect("mask");
        for gear in [suit, mask] {
            assert!(sim.spawn_item_in_container(gear, 0, "tank").is_some());
        }
        if npc {
            let e = entity(&sim, who);
            sim.world_mut()
                .get_mut::<abyssal_sim::sim::info::Info>(e)
                .expect("info")
                .0
                .team = Team::FriendlyNpc;
            let mut access = sim
                .world_mut()
                .resource_mut::<abyssal_sim::sim::info::SubAccess>();
            access.0[0].team = Team::FriendlyNpc;
            access.0[0].outpost = true;
            sim.world_mut()
                .resource_mut::<abyssal_sim::sim::ai::enemy::SubInfo>()
                .subs[0]
                .outpost = true;
        }
        until(&mut sim, 900, |s| {
            set_room(s, 1, 0.3, 5.0);
            let has = |i| s.carried_items(who).contains(&i);
            has(suit) || has(mask)
        });
        let has = |i| sim.carried_items(who).contains(&i);
        (has(suit), has(mask))
    };
    assert_eq!(takes(false), (true, false), "the crew");
    assert_eq!(takes(true), (false, true), "an outpost's people");
}

/// `ai-human.md` §11.4 (audit A9): work marked for it rests while the
/// submarine lies at a friendly outpost.
#[test]
fn off_duty_at_an_outpost() {
    let chars = characters();
    let on_duty = |at_outpost: bool| {
        let mut sim = deck("");
        let mut rules = sim.repair_config();
        rules.friendly_outpost = at_outpost;
        sim.set_repair_config(rules);
        let who = bot(&mut sim, &chars, "porter", 0.0);
        ticks(&mut sim, 60);
        let e = entity(&sim, who);
        sim.world().resource::<abyssal_sim::sim::ai::HumanAis>().0[&e]
            .manager
            .objectives
            .iter()
            .any(|o| o.identifier == "cleanupitems")
    };
    assert!(on_duty(false), "at sea");
    assert!(!on_duty(true), "at an outpost");
}

/// Audit A12, `ai-objectives.md` §10: who stands and shoots crouches, so
/// that others can shoot over it.
#[test]
fn shooters_crouch() {
    let chars = characters();
    let mut sim = deck("");
    let who = bot(&mut sim, &chars, "gunner", -400.0);
    let gun = sim.spawn_item_in_inventory(who, "popgun").expect("gun");
    assert!(sim.spawn_item_in_container(gun, 0, "pellet").is_some());
    for _ in 0..4 {
        sim.spawn_item_in_inventory(who, "pellet");
    }
    let foe = human(&mut sim, &chars, "mechanic", 300.0);
    let e = entity(&sim, foe);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = Team::Team2;
    assert!(sim.spawn_item_in_inventory(foe, "club").is_some());
    ticks(&mut sim, 5);
    order(&mut sim, who, "fightintruders", "", None);
    let low = until(&mut sim, 900, |s| {
        let e = entity(s, who);
        s.ai_combat(who).is_some()
            && abyssal_sim::sim::ai::items::in_hands(s.world(), e, entity(s, gun))
            && s.world()
                .get::<abyssal_sim::sim::characters::Ragdoll>(e)
                .is_some_and(|r| r.anim.crouching)
    });
    assert!(low, "{:?} {}", sim.npc_position(who), sim.ai_debug(who));
}

/// Audit A4: none of the wheel's orders is answered "cannot do".
#[test]
fn every_order_is_taken() {
    let chars = characters();
    let mut sim = deck(GUN);
    let who = bot(&mut sim, &chars, "mechanic", 0.0);
    let giver = human(&mut sim, &chars, "mechanic", 200.0);
    let turret = item(&sim, "turret");
    ticks(&mut sim, 5);
    let ids: Vec<String> = sim
        .order_prefabs()
        .orders
        .iter()
        .map(|o| o.identifier.clone())
        .collect();
    let mut taken = 0;
    for id in ids {
        let prefab = sim.order_prefabs().get(&id).cloned().expect("order");
        if prefab.is_dismissal() || prefab.target_all_characters || id.ends_with("this") {
            continue;
        }
        lines(&mut sim);
        let mut o = abyssal_sim::sim::crew::Order::new(prefab.clone());
        o.option = prefab.options.first().cloned().unwrap_or_default();
        o.giver = Some(giver);
        if id == "operatereactor" {
            continue;
        }
        if id == "operateweapons" {
            o.target = abyssal_sim::sim::crew::OrderTarget::Entity(turret);
        }
        assert!(sim.set_character_order(who, o, true), "{id}");
        ticks(&mut sim, 2);
        let said = lines(&mut sim);
        assert!(
            !said
                .iter()
                .any(|l| l.eq_ignore_ascii_case("DialogNegative")),
            "{id}: {said:?}"
        );
        taken += 1;
    }
    assert!(taken >= 16, "{taken}");
}

/// §5.5 (A3) for a crew that is not the player's: a pirate mans the gun of
/// its submarine against a swimmer of the player's crew, without a word.
#[test]
fn an_enemy_gunner_shoots_at_the_crew() {
    let chars = characters();
    let mut sim = deck(GUN);
    let gunner = bot(&mut sim, &chars, "gunner", 0.0);
    ticks(&mut sim, 5);
    sim.remove_from_crew(gunner, true, false);
    let e = entity(&sim, gunner);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = Team::None;
    sim.world_mut()
        .resource_mut::<abyssal_sim::sim::info::SubAccess>()
        .0[0]
        .team = Team::None;
    let loader = item(&sim, "loader");
    assert!(sim.spawn_item_in_container(loader, 0, "shell").is_some());
    let swimmer = human(&mut sim, &chars, "mechanic", 200.0);
    sim.teleport_character(swimmer, [500.0, 1500.0]);
    ticks(&mut sim, 5);
    lines(&mut sim);
    let turret = item(&sim, "turret");
    order(&mut sim, gunner, "operateweapons", "", Some(turret));
    ticks(&mut sim, 60);
    lines(&mut sim);
    let shots = fired(&mut sim, 900);
    assert!(shots > 0, "{}", sim.ai_debug(gunner));
    assert!(lines(&mut sim).is_empty());
}

/// `ship-command.md` §7 and `interaction.md` §9.4 step 6 (the boarding pods
/// of A4): the best shot of an enemy crew prepares, loads a pod, gets in and
/// is launched into the submarine below, where it attacks.
#[test]
fn an_enemy_boards_in_a_pod() {
    use abyssal_sim::sim::info::{Info, SubAccess};
    use abyssal_sim::sim::ship_command::{CLOSE_ENOUGH, CommandSetup};
    let chars = characters();
    let points: String = (0..19)
        .map(|i| {
            let back = if i > 0 {
                format!(r#" linkedto0="{}""#, 799 + i)
            } else {
                String::new()
            };
            let on = if i < 18 {
                format!(r#" linkedto1="{}""#, 801 + i)
            } else {
                String::new()
            };
            format!(
                r#"<WayPoint ID="{}" x="{}" y="-142" spawn="Path"{back}{on}/>"#,
                800 + i,
                i * 100 - 900
            )
        })
        .collect();
    let above = format!(
        r#"<Submarine name="Raider" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
      <Structure ID="3" name="" identifier="wall" rect="-1016,232,2032,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-1016,200,16,400"/>
      <Structure ID="5" name="" identifier="wall" rect="1000,200,16,400"/>
      {points}
      <Item ID="60" name="" identifier="tube" rect="-140,-260,80,80" linked="61"/>
      <Item ID="61" name="" identifier="cradle" rect="-150,-80,100,120" linked="60"/>
      <Item ID="62" name="" identifier="helm" rect="500,-80,100,100"/>
      <Item ID="63" name="" identifier="cabinet" rect="700,-100,40,40"/>
    </Submarine>"#
    );
    let below = r#"<Submarine name="Prey" gameversion="1.15.40.0">
      <Hull ID="1" rect="-300,200,600,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-316,-200,632,32"/>
      <Structure ID="3" name="" identifier="wall" rect="-316,232,632,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-316,200,16,400"/>
      <Structure ID="5" name="" identifier="wall" rect="300,200,16,400"/>
      <WayPoint ID="20" x="-100" y="-142" spawn="Path" linkedto0="21"/>
      <WayPoint ID="21" x="100" y="-142" spawn="Path" linkedto0="20"/>
    </Submarine>"#;
    let mut sim = submarines(&[(below, [0.0; 2]), (&above, [0.0, 680.0])]);
    let crew: Vec<EntityId> = (0..4)
        .map(|i| {
            let job = if i == 2 { "gunner" } else { "mechanic" };
            let id = bot(&mut sim, &chars, job, 200.0 + 150.0 * i as f32);
            sim.teleport_character(id, [200.0 + 150.0 * i as f32, 580.0]);
            id
        })
        .collect();
    ticks(&mut sim, 5);
    for &c in &crew {
        sim.remove_from_crew(c, true, false);
        let e = entity(&sim, c);
        sim.world_mut().get_mut::<Info>(e).expect("info").0.team = Team::None;
    }
    {
        let mut access = sim.world_mut().resource_mut::<SubAccess>();
        access.0[0].team = Team::Team1;
        access.0[1].team = Team::None;
    }
    let victim = human(&mut sim, &chars, "mechanic", 200.0);
    let cabinet = item(&sim, "cabinet");
    let pod = sim.spawn_item_in_container(cabinet, 0, "pod").expect("pod");
    let command = sim.add_ship_command(CommandSetup {
        commander: crew[0],
        crew: crew.clone(),
        sub: 1,
        enemies: vec![0],
        patrol: Vec::new(),
        close_enough: CLOSE_ENOUGH,
        may_patrol: true,
        enabled: true,
    });
    let boarder = crew[2];
    let sub_of = |s: &Simulation| {
        s.world()
            .get::<abyssal_sim::sim::characters::Ragdoll>(entity(s, boarder))
            .and_then(|r| r.sub)
    };
    let mut protected = 0.0f32;
    let there = until(&mut sim, 3600, |s| {
        if sub_of(s) != Some(1)
            && let Some(h) = s.character_health(boarder)
        {
            protected = protected.max(h.pressure_protection);
        }
        sub_of(s) == Some(0)
    });
    assert!(there, "{:?}", sim.ship_command(command));
    let attacks = until(&mut sim, 600, |s| s.ai_combat(boarder).is_some());
    assert!(attacks, "{}", sim.ai_debug(boarder));
    assert_eq!(sim.ai_combat(boarder).map(|c| c.0), Some(victim));
    assert!(condition(&sim, pod).is_none(), "the pod broke");
    assert!(protected >= 6500.0, "the pod protects: {protected}");
}

/// `ai-objectives.md` §5.3 steps 4 and 5 (submarine audit P6, P12): a skilled
/// bot runs the reactor by hand and is its last user, an unskilled one
/// leaves it to the automatic control. Only the reactor's own skill counts.
#[test]
fn bots_run_reactors_by_their_skill() {
    let chars = characters();
    let operated = |job: &str| {
        let mut sim = deck(r#"<Item ID="70" name="" identifier="pile" rect="100,-80,100,100"/>"#);
        let who = bot(&mut sim, &chars, job, 0.0);
        ticks(&mut sim, 5);
        let pile = item(&sim, "pile");
        order(&mut sim, who, "operatereactor", "powerup", Some(pile));
        ticks(&mut sim, 300);
        let r = sim
            .world()
            .get::<abyssal_sim::sim::ReactorState>(entity(&sim, pile))
            .cloned()
            .expect("reactor");
        assert_eq!(
            r.ai_user(),
            Some(entity(&sim, who)),
            "{}",
            sim.ai_debug(who)
        );
        assert!(r.power_on);
        (r.skill, r.auto_temp)
    };
    let (skill, automatic) = operated("engineer");
    assert!(
        (skill - 0.65).abs() < 0.001,
        "(80 − 50 + 100) / 200: {skill}"
    );
    assert!(!automatic, "by hand");
    let (skill, automatic) = operated("mechanic");
    assert!(skill < 0.5, "{skill}");
    assert!(automatic, "left to the machine");
}

/// `ai-objectives.md` §5.3 step 2, §11.2 (A10): the bot at the reactor
/// fetches the rod bots prefer, and says when few or none are left aboard.
#[test]
fn the_crew_says_when_rods_run_low() {
    let chars = characters();
    // A charging battery is the load that makes the reactor want fuel.
    let scene = r#"<Item ID="70" name="" identifier="core" rect="100,-80,100,100">
        <ConnectionPanel><output name="power_out"><link w="20" i="0"/></output></ConnectionPanel></Item>
      <Item ID="12" name="" identifier="capacitor" rect="-500,-100,32,32">
        <PowerContainer rechargespeed="500" charge="0"/>
        <ConnectionPanel><input name="power_in"><link w="20" i="1"/></input><output name="power_out"/></ConnectionPanel></Item>
      <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
      <Item ID="14" name="" identifier="cabinet" rect="700,-100,40,40"/>"#;
    let run = |rods: &[&str]| {
        let mut sim = deck(scene);
        let who = bot(&mut sim, &chars, "engineer", 0.0);
        let (cabinet, core) = (item(&sim, "cabinet"), item(&sim, "core"));
        for r in rods {
            assert!(sim.spawn_item_in_container(cabinet, 0, r).is_some());
        }
        ticks(&mut sim, 5);
        order(&mut sim, who, "operatereactor", "powerup", Some(core));
        let mut said = Vec::new();
        until(&mut sim, 1800, |s| {
            said.extend(lines(s));
            said.iter().any(|l| l.ends_with("FuelRods"))
        });
        (inside(&sim, core), said, sim.ai_debug(who))
    };
    let says = |said: &[String], line: &str| said.iter().any(|l| l == line);
    let (core, said, bot) = run(&["rod", "poorrod"]);
    assert_eq!(core, ["rod"], "{bot}");
    assert!(says(&said, "DialogLowOnFuelRods"), "{said:?} {bot}");
    let (core, said, bot) = run(&[]);
    assert!(core.is_empty());
    assert!(says(&said, "DialogOutOfFuelRods"), "{said:?} {bot}");
    let (core, said, bot) = run(&["rod", "rod", "rod"]);
    assert_eq!(core[0], "rod", "{bot}");
    assert!(!said.iter().any(|l| l.ends_with("FuelRods")), "{said:?}");
}

/// `ai-human.md` §17.1: an escorted passenger with bad psychosis goes
/// berserk, leaves its team and attacks; cured, it comes to its senses.
#[test]
fn passengers_lose_their_mind() {
    use abyssal_sim::sim::ai::mind::{Mind, Mood};
    use abyssal_sim::sim::ai::objectives::combat::Mode;
    let chars = characters();
    let mut sim = deck("");
    let passenger = bot(&mut sim, &chars, "mechanic", 300.0);
    let mate = human(&mut sim, &chars, "mechanic", -300.0);
    sim.set_controlled(Some(mate));
    ticks(&mut sim, 5);
    let mood = |s: &Simulation| {
        let mind = s.world().get::<Mind>(entity(s, passenger));
        mind.map_or(Mood::Normal, |m| m.mood)
    };
    let team = |s: &Simulation| s.character_info(passenger).map_or(Team::None, |i| i.team);
    let own = team(&sim);
    assert_ne!(own, Team::None);
    wound(&mut sim, passenger, "psychosis", 100.0);
    ticks(&mut sim, 1200);
    assert_eq!(mood(&sim), Mood::Normal, "only people under escort");
    sim.set_escorted(passenger);
    lines(&mut sim);
    let mut said = Vec::new();
    let mad = until(&mut sim, 1500, |s| {
        said.extend(lines(s));
        s.ai_combat(passenger) == Some((mate, Mode::Offensive))
    });
    assert!(mad, "{said:?} {}", sim.ai_debug(passenger));
    ticks(&mut sim, 5);
    said.extend(lines(&mut sim));
    for line in [
        "dialogmentalstateBerserk",
        "dialogmentalstatereactionOffensive",
    ] {
        assert!(said.iter().any(|l| l == line), "{line} in {said:?}");
    }
    assert_eq!(team(&sim), Team::None);
    sim.reduce_affliction(passenger, Some("psychosis"), 200.0);
    let sane = until(&mut sim, 900, |s| mood(s) == Mood::Normal);
    assert!(sane);
    assert_eq!(team(&sim), own);
    ticks(&mut sim, 120);
    assert_eq!(sim.ai_combat(passenger), None);
}

/// `misc-item-components.md` §14: with the remote control in hand the
/// reactor is in reach from the far end of the submarine, not from outside.
#[test]
fn a_remote_control_reaches_the_reactor() {
    use abyssal_sim::sim::interaction::reach::{Spaces, can_interact_with, who};
    let chars = characters();
    let mut sim = deck(r#"<Item ID="70" name="" identifier="core" rect="-900,-80,100,100"/>"#);
    let engineer = human(&mut sim, &chars, "engineer", 800.0);
    sim.set_controlled(Some(engineer));
    let core = item(&sim, "core");
    let pda = sim.spawn_item_in_inventory(engineer, "pda").expect("pda");
    ticks(&mut sim, 5);
    let reaches = |sim: &Simulation| {
        let world = sim.world();
        let spaces = Spaces::capture(world);
        let me = who(world, entity(sim, engineer), &spaces).expect("character");
        can_interact_with(world, &me, entity(sim, core), &spaces, true).is_some()
    };
    assert!(!reaches(&sim), "it is in a pocket");
    assert!(sim.equip_item(engineer, pda));
    assert_eq!(sim.remote_target(pda, engineer), Some(core));
    assert!(reaches(&sim));
    sim.sub_access_mut().0[0].team = Team::Team2;
    assert_eq!(sim.remote_target(pda, engineer), None, "not our submarine");
    assert!(!reaches(&sim));
}

/// `ship-command.md` §6: the commander starts with the best ammunition
/// aboard, also when the loader is full of something else.
#[test]
fn a_commander_loads_the_best_ammunition() {
    use abyssal_sim::sim::ship_command::{CLOSE_ENOUGH, CommandSetup};
    let chars = characters();
    let mut sim = deck(GUN);
    let captain = bot(&mut sim, &chars, "mechanic", -300.0);
    let (cabinet, loader) = (item(&sim, "cabinet"), item(&sim, "loader"));
    for _ in 0..2 {
        assert!(sim.spawn_item_in_container(loader, 0, "shell").is_some());
    }
    assert!(
        sim.spawn_item_in_container(cabinet, 0, "finershell")
            .is_some()
    );
    ticks(&mut sim, 5);
    sim.add_ship_command(CommandSetup {
        commander: captain,
        crew: vec![captain],
        sub: 0,
        enemies: Vec::new(),
        patrol: Vec::new(),
        close_enough: CLOSE_ENOUGH,
        may_patrol: false,
        enabled: true,
    });
    ticks(&mut sim, 60);
    assert_eq!(inside(&sim, loader), ["shell", "shell"], "not decided yet");
    ticks(&mut sim, 360);
    let mut loaded = inside(&sim, loader);
    loaded.sort();
    assert_eq!(loaded, ["finershell", "shell"]);
    assert!(inside(&sim, cabinet).is_empty());
}

/// `ai-human.md` §13.3 (D4): idle bots do not go to rooms marked for passing
/// through only.
#[test]
fn idle_bots_avoid_passages() {
    let chars = characters();
    let goes_left = |passage: bool| {
        let mut sim = two_rooms("");
        let left = entity(&sim, EntityId(1));
        sim.world_mut()
            .get_mut::<abyssal_sim::sim::water::HullState>(left)
            .expect("hull")
            .avoid_staying = passage;
        let who = bot(&mut sim, &chars, "mechanic", 600.0);
        until(&mut sim, 7200, |s| {
            s.npc_position(who).is_some_and(|p| p[0] < -100.0)
        })
    };
    assert!(goes_left(false), "an ordinary room");
    assert!(!goes_left(true), "a passage");
}

/// Makes a character a stranger of the outpost.
fn local(sim: &mut Simulation, who: EntityId, team: Team) {
    let e = entity(sim, who);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = team;
}

/// An outpost far below the crew's submarine: a room with a cabinet.
const OUTPOST: &str = r#"<Submarine name="Port" gameversion="1.15.40.0">
  <Hull ID="901" rect="-500,200,1000,400"/>
  <Structure ID="902" name="" identifier="wall" rect="-516,-200,1032,32"/>
  <Item ID="903" name="" identifier="cabinet" rect="200,-100,40,40"/>
  <WayPoint ID="904" x="-100" y="-142" spawn="Path" linkedto0="905"/>
  <WayPoint ID="905" x="100" y="-142" spawn="Path" linkedto0="904"/>
</Submarine>"#;

/// `ai-human.md` §7.6: the suit a bot takes off in somebody else's outpost
/// comes back to the crew's submarine; things of the outpost do not.
#[test]
fn things_left_in_an_outpost_come_back() {
    let deck = format!(
        r#"<Submarine name="Deck" gameversion="1.15.40.0">
          <Hull ID="1" rect="-500,200,1000,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-516,-200,1032,32"/>
          {CABINETS}<WayPoint ID="3" x="0" y="-142" spawn="Path"/></Submarine>"#
    );
    for foreign in [false, true] {
        let chars = characters();
        let mut sim = submarines(&[(&deck, [0.0; 2]), (OUTPOST, [0.0, -5000.0])]);
        {
            let mut access = sim
                .world_mut()
                .resource_mut::<abyssal_sim::sim::info::SubAccess>();
            access.0[1].team = Team::FriendlyNpc;
            access.0[1].outpost = true;
        }
        let who = bot(&mut sim, &chars, "mechanic", 0.0);
        assert!(sim.teleport_character(who, [0.0, -5100.0]));
        ticks(&mut sim, 5);
        sim.world_mut()
            .insert_resource(abyssal_sim::sim::ai::objectives::safety::AiTweaks {
                return_diving_gear: false,
                ..Default::default()
            });
        let suit = sim.spawn_item_in_inventory(who, "suit").expect("suit");
        if foreign {
            sim.set_foreign_items([suit]);
        }
        assert!(sim.equip_item(who, suit));
        let carried = |s: &Simulation| s.carried_items(who).contains(&suit);
        assert!(
            until(&mut sim, 3600, |s| !carried(s)),
            "{}",
            sim.ai_debug(who)
        );
        assert_eq!(sim.items_left_behind(), usize::from(!foreign));
        assert_eq!(sim.bring_back_items(), usize::from(!foreign));
        assert_eq!(sim.items_left_behind(), 0);
        // Nothing aboard asks for a suit: it lies in the room.
        let at = sim.item_world_position(suit).expect("somewhere");
        assert_eq!(at[1] > -1000.0, !foreign, "{at:?}");
    }
}

/// `ai-objectives.md` §16: a prisoner works on its handcuffs while nobody of
/// the crew looks, and gets rid of them; under guard it does not.
#[test]
fn prisoners_escape_unwatched() {
    let chars = characters();
    for watched in [false, true] {
        let mut sim = deck("");
        let prisoner = bot(&mut sim, &chars, "convict", 0.0);
        local(&mut sim, prisoner, Team::FriendlyNpc);
        let guard = watched.then(|| human(&mut sim, &chars, "guard", 200.0));
        let cuffs = sim
            .spawn_item_in_inventory(prisoner, "cuffs")
            .expect("cuffs");
        assert!(sim.equip_item(prisoner, cuffs));
        let free = until(&mut sim, 60 * 150, |s| {
            !s.carried_items(prisoner).contains(&cuffs)
        });
        assert_eq!(free, !watched, "{guard:?}\n{}", sim.ai_debug(prisoner));
    }
}

/// `ai-human.md` §3 step 12: somebody of the outpost lets a player drag it
/// for ten seconds, and half a second the next time.
#[test]
fn locals_break_free_of_being_dragged() {
    let chars = characters();
    let mut sim = deck("");
    let me = bot(&mut sim, &chars, "mechanic", 0.0);
    let local_one = bot(&mut sim, &chars, "guard", 40.0);
    local(&mut sim, local_one, Team::FriendlyNpc);
    sim.set_controlled(Some(me));
    ticks(&mut sim, 30);
    for patience in [600, 30] {
        assert!(sim.set_selected_character(me, Some(local_one)));
        let mut held = 0;
        let free = until(&mut sim, 900, |s| {
            held += 1;
            s.selected_by(local_one).is_none()
        });
        assert!(free, "{}", sim.ai_debug(local_one));
        assert!((patience - 30..patience + 30).contains(&held), "{held}");
        assert!(lines(&mut sim).contains(&"dialogrefusedragging".to_owned()));
    }
}

/// `outpost-generation.md` §17.2: devices of an outpost stay on their walls
/// and keep their wires; the crew's own can be taken.
#[test]
fn outpost_devices_stay_put() {
    let chars = characters();
    for secured in [false, true] {
        let mut sim = deck(r#"<Item ID="30" name="" identifier="lamp" rect="40,-140,20,20"/>"#);
        let who = bot(&mut sim, &chars, "engineer", 0.0);
        sim.set_controlled(Some(who));
        sim.set_character_input(who, Some(Default::default()));
        if secured {
            sim.secure_outpost(0, false);
        }
        ticks(&mut sim, 30);
        let lamp = item(&sim, "lamp");
        let _ = sim.try_interact(who, lamp, abyssal_sim::sim::interaction::Force::Select);
        ticks(&mut sim, 60);
        assert_eq!(sim.carried_items(who).contains(&lamp), !secured);
        let e = entity(&sim, lamp);
        let locked = sim
            .world()
            .get::<abyssal_sim::sim::wiring::PanelState>(e)
            .is_some_and(abyssal_sim::sim::wiring::PanelState::effectively_locked);
        assert_eq!(locked, secured);
    }
}

/// `turrets.md` §12: a turret with `AutoOperate` hunts by itself, here a
/// monster; without the setting it does nothing.
#[test]
fn an_automatic_turret_needs_nobody() {
    let chars = characters();
    for automatic in [true, false] {
        let gun = GUN.replacen(
            "<ConnectionPanel>",
            &format!(r#"<Turret autooperate="{automatic}" airange="3000"/><ConnectionPanel>"#),
            1,
        );
        let mut sim = deck(&gun);
        let loader = item(&sim, "loader");
        for _ in 0..2 {
            assert!(sim.spawn_item_in_container(loader, 0, "shell").is_some());
        }
        let prey = sim
            .spawn_character(&chars, "Blob", [500.0, 1500.0])
            .expect("blob");
        let hurt = until(&mut sim, 1800, |s| {
            s.character_health(prey)
                .is_some_and(|h| h.vitality_read() < 99.0)
        });
        assert_eq!(hurt, automatic);
    }
}

/// `character-hud.md` §12.3: who stands a deck lower shows no name tag to
/// somebody above; the other way round it does.
#[test]
fn people_a_deck_below_have_no_tag() {
    let chars = characters();
    let mut sim = deck(r#"<Structure ID="40" name="" identifier="wall" rect="-1000,40,900,32"/>"#);
    let above = bot(&mut sim, &chars, "mechanic", -500.0);
    let below = bot(&mut sim, &chars, "mechanic", 500.0);
    assert!(sim.teleport_character(above, [-500.0, 130.0]));
    ticks(&mut sim, 30);
    assert!(sim.stands_below(below, above));
    assert!(!sim.stands_below(above, below) && !sim.stands_below(above, above));
}

/// `ai-human.md` §17.2: a husk infection that impedes speech ends the small
/// talk from its first stage on.
#[test]
fn the_infected_do_not_chat() {
    use abyssal_content::conversations::Conversations;
    use abyssal_sim::sim::crew::ChatEvent;
    use abyssal_sim::sim::crew::chatter::ChatterPlace;
    let xml = r#"<Conversations identifier="a" language="English">
      <Conversation line="Nice pump." speaker="0"/></Conversations>"#;
    let doc = abyssal_xml::Document::parse(xml).expect("xml");
    let mut all = Conversations::default();
    all.add_file(&doc.root);
    let chars = characters();
    for infected in [false, true] {
        let mut sim = deck("");
        let a = bot(&mut sim, &chars, "mechanic", 0.0);
        sim.set_controlled(Some(a));
        sim.set_conversations(all.of("English"));
        if infected {
            assert!(sim.apply_affliction(a, "huskinfection", 20.0, None, true));
        }
        sim.allow_chatter(ChatterPlace::default());
        let mut said = 0;
        for _ in 0..900 {
            sim.tick();
            let events = sim.take_chat_events();
            said += events
                .iter()
                .filter(|e| matches!(e, ChatEvent::Message(_)))
                .count();
        }
        assert_eq!(said == 0, infected, "{said} lines");
    }
}

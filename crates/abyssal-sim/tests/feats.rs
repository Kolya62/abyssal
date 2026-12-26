// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What players do that Steam has an achievement for (`docs/specs/achievements.md` §3).

mod weapon_support;

use abyssal_physics::Vec2;
use abyssal_sim::sim::Physics;
use abyssal_sim::sim::characters::health::{CauseOfDeath, CauseOfDeathType};
use abyssal_sim::sim::feats::{Feat, Judge, Share};
use abyssal_sim::sim::interaction::InteractionInput;
use abyssal_sim::sim::level::{LevelInfo, LevelSetup};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use weapon_support::{characters, held, map_prefabs_with, walker};

const WORN: &str = r#"<sprite texture="v.png" limb="Head" sourcerect="0,0,8,8"/>"#;

fn items() -> String {
    format!(
        r#"
  <Item identifier="hammer" tags="tool"><Sprite texture="c.png" sourcerect="0,0,120,20"/>
    <Body width="120" height="20" density="10"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="45,10"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" aimpos="45,10" reload="1">
      <Attack targetimpulse="10"><Affliction identifier="gunshotwound" strength="10"/></Attack>
    </MeleeWeapon></Item>
  <Item identifier="clownmask"><Sprite texture="v.png" sourcerect="0,0,32,32"/>
    <Wearable slots="Any,Card">{WORN}</Wearable></Item>
  <Item identifier="clowncostume" tags="clowngear"><Sprite texture="v.png" sourcerect="0,0,32,32"/>
    <Wearable slots="Any,Bag">{WORN}</Wearable></Item>"#
    )
}

/// A room of the size of the weapon tests', in a level if there is one.
fn room(level: Option<LevelInfo>) -> Simulation {
    let xml = r#"<Submarine name="Room" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
    </Submarine>"#;
    let prefabs = map_prefabs_with(&items());
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    let loaded = world.load_submarine(&doc.root, &prefabs, [0.0; 2]);
    loaded.expect("loads");
    let setup = level.map(|info| LevelSetup {
        info,
        bodies: &[],
        submarine_slots: &[],
        waypoints: &[],
    });
    Simulation::with_level(&world, &prefabs, SimOptions::default(), setup)
}

fn wait(sim: &mut Simulation, ticks: u32) {
    for _ in 0..ticks {
        sim.tick();
    }
}

/// Swings a weapon once at whoever stands beside.
fn strike(sim: &mut Simulation, fighter: EntityId, target: EntityId, weapon: &str) {
    let weapon = { sim.spawn_item_in_inventory(fighter, weapon) }.expect("a weapon");
    assert!(sim.equip_item(fighter, weapon));
    wait(sim, 70);
    for t in 0..60 {
        let at = sim.character_brief(target).expect("the target").position;
        sim.set_character_cursor(fighter, Some(at));
        let input = InteractionInput {
            aim: held(true),
            shoot: held(t >= 20),
            ..InteractionInput::default()
        };
        sim.set_interaction_input(fighter, input);
        sim.tick();
    }
    sim.set_interaction_input(fighter, InteractionInput::default());
}

fn kill(sim: &mut Simulation, victim: EntityId, killer: Option<EntityId>) {
    let cause = CauseOfDeath {
        kind: CauseOfDeathType::Unknown,
        affliction: None,
        killer,
    };
    assert!(sim.net_kill(victim, cause));
    sim.tick();
}

/// The achievements, and who gets them.
fn honours(sim: &mut Simulation) -> Vec<(&'static str, Share)> {
    { sim.take_feats().into_iter() }
        .filter_map(|f| match f {
            Feat::Achievement { name, to } => Some((name, to)),
            _ => None,
        })
        .collect()
}

fn of(who: EntityId) -> Share {
    Share::These(vec![who])
}

const ALONE: Judge = Judge::Alone { campaign: true };

#[test]
fn a_kill_with_a_tool_counts_for_the_one_who_is_played() {
    let chars = characters();
    let mut sim = room(None);
    let me = walker(&mut sim, &chars, -60.0, true);
    let dummy = walker(&mut sim, &chars, 0.0, false);
    // Nobody has asked: nothing is kept.
    assert!(!sim.watches_feats());
    kill(&mut sim, dummy, Some(me));
    assert_eq!(sim.take_feats(), []);

    let dummy = walker(&mut sim, &chars, 0.0, false);
    sim.set_controlled(Some(me));
    sim.watch_feats(ALONE);
    strike(&mut sim, me, dummy, "hammer");
    assert_eq!(sim.take_feats(), [], "a blow is no deed");
    kill(&mut sim, dummy, Some(me));
    let kill_of = |by| Feat::Kill { by, human: false };
    let with = |name, who| Feat::Achievement { name, to: of(who) };
    assert_eq!(sim.take_feats(), [kill_of(me), with("killtool", me)]);

    // What a bot does is nobody's, and dying by oneself is no kill.
    let bot = walker(&mut sim, &chars, 120.0, false);
    let dummy = walker(&mut sim, &chars, 180.0, false);
    strike(&mut sim, bot, dummy, "hammer");
    kill(&mut sim, dummy, Some(bot));
    kill(&mut sim, me, Some(me));
    assert_eq!(sim.take_feats(), []);
}

#[test]
fn a_club_is_no_tool() {
    let chars = characters();
    let mut sim = room(None);
    let me = walker(&mut sim, &chars, -60.0, true);
    let dummy = walker(&mut sim, &chars, 0.0, false);
    sim.set_controlled(Some(me));
    sim.watch_feats(ALONE);
    // The last thing that has harmed them counts.
    strike(&mut sim, me, dummy, "hammer");
    let taken = sim.equipped_items(me);
    assert!(!taken.is_empty() && sim.drop_item(taken[0], None));
    strike(&mut sim, me, dummy, "club");
    kill(&mut sim, dummy, Some(me));
    assert_eq!(honours(&mut sim), []);
}

#[test]
fn a_server_tells_each_player_their_own() {
    let chars = characters();
    let mut sim = room(None);
    let ann = walker(&mut sim, &chars, -200.0, false);
    let ben = walker(&mut sim, &chars, 0.0, false);
    let eve = walker(&mut sim, &chars, 200.0, false);
    sim.set_client_characters(vec![ann, ben, eve]);
    sim.watch_feats(Judge::Server {
        campaign: true,
        permadeath: true,
    });
    for thing in ["clownmask", "clowncostume"] {
        let id = sim.spawn_item_in_inventory(ben, thing).expect("a costume");
        assert!(sim.equip_item(ben, id), "{thing}");
    }
    wait(&mut sim, 61);
    assert_eq!(honours(&mut sim), [("clowncostume", of(ben))]);
    // It is told again every second, even of the dead; the server tells each player once.
    let honours = |sim: &mut Simulation| {
        let mut all = honours(sim);
        all.retain(|(name, _)| *name != "clowncostume");
        all
    };
    kill(&mut sim, ben, Some(ann));
    let told = honours(&mut sim);
    assert_eq!(told, [("killclown", of(ann)), ("abyssbeckons", of(ben))]);

    // Whoever leaves is not lost to the abyss.
    let cause = CauseOfDeath {
        kind: CauseOfDeathType::Disconnected,
        affliction: None,
        killer: None,
    };
    assert!(sim.net_kill(eve, cause));
    sim.tick();
    assert_eq!(honours(&mut sim), []);

    // Unknown names go nowhere; known ones to whom they are for.
    sim.tell_feat("killwalker", Share::Everybody);
    sim.tell_feat("BeaconMission", Share::WithCharacter);
    let told = honours(&mut sim);
    assert_eq!(told, [("beaconmission", Share::WithCharacter)]);
}

/// A level whose world height 0 is `depth` metres deep.
fn level_at(depth: f32) -> LevelInfo {
    LevelInfo {
        width: 200_000.0,
        height: 100_000.0,
        params_height: depth * 100.0 - 80_000.0,
        bottom: -200_000.0,
        initial_depth: None,
    }
}

#[test]
fn down_and_up_again() {
    let chars = characters();
    // The crush depth of the level is 3500 m.
    let mut sim = room(Some(level_at(3600.0)));
    let me = walker(&mut sim, &chars, 0.0, true);
    sim.set_controlled(Some(me));
    sim.watch_feats(ALONE);
    wait(&mut sim, 32 * 60);
    assert_eq!(honours(&mut sim), []);
    // 300 m higher is not safe yet, 700 m higher is.
    for (up, told) in [(300.0, false), (400.0, true)] {
        sim.move_submarine(0, [0.0, up * 100.0]);
        wait(&mut sim, 62);
        let names: Vec<_> = honours(&mut sim).into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names.contains(&"survivecrushdepth"),
            told,
            "{up}: {names:?}"
        );
    }
}

#[test]
fn very_deep_and_very_fast() {
    let chars = characters();
    let mut sim = room(Some(level_at(5100.0)));
    let me = walker(&mut sim, &chars, 0.0, true);
    sim.set_controlled(Some(me));
    sim.watch_feats(ALONE);
    // At first depth does not count.
    wait(&mut sim, 20 * 60);
    assert_eq!(honours(&mut sim), []);
    wait(&mut sim, 11 * 60);
    assert_eq!(honours(&mut sim), [("subdeep", of(me))]);

    let mut fastest = Vec::new();
    for speed in [13.0, 15.0] {
        for _ in 0..62 {
            let mut physics = sim.world_mut().resource_mut::<Physics>();
            physics.0.set_submarine_velocity(0, Vec2::new(speed, 0.0));
            sim.tick();
        }
        let names = honours(&mut sim).into_iter().map(|(n, _)| n);
        fastest.push(names.filter(|n| *n == "subhighvelocity").count());
    }
    // 50 km/h are 13.9 m/s.
    assert_eq!(fastest[0], 0);
    assert!(fastest[1] > 0);
}

#[test]
fn an_end_counts_once_and_travels() {
    let chars = characters();
    let mut sim = room(None);
    let me = walker(&mut sim, &chars, 0.0, true);
    sim.set_controlled(Some(me));
    assert_eq!(sim.end_feats(), None, "nobody has asked");
    sim.watch_feats(ALONE);
    assert_eq!(sim.end_feats(), Some(ALONE));
    assert_eq!(sim.end_feats(), None, "it has ended");
    sim.feats_on_arrival(0, None, 120_000);
    let told = sim.take_feats();
    assert!(told.contains(&Feat::Travelled(120_000)), "{told:?}");
    let whole = Feat::Achievement {
        name: "nodamagerun",
        to: Share::Everybody,
    };
    assert!(told.contains(&whole), "{told:?}");
    assert!(sim.has_travelled(me, 0, None) && !sim.has_travelled(me, 5, Some(6)));
}

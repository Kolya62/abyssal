// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Attacks, creatures that hang on to something, what bots do, the crew and permanent stats
//! between a server's and a client's simulation (`docs/specs/net-client-simulation.md`,
//! "Characters").

mod stage;

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::{CharacterInfo, Team};
use abyssal_content::orders::OrderPrefabs;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_content::talents::stats::{StatChange, StatType};
use abyssal_net::EntityEventBody;
use abyssal_net::bridge::characters::{apply_character, crew_event, objective_event};
use abyssal_net::character_events::{CharacterEvent, CharacterLayout};
use abyssal_net::entity_spawner::SpawnerEvent;
use abyssal_net::{BitReader, BitWriter};
use abyssal_sim::level_bodies::{LEVEL_CELL_TAG, LevelBodySpec, LevelFixtureSpec, LevelShape};
use abyssal_sim::sim::ai::ObjectiveView;
use abyssal_sim::sim::ai::enemy::EnemyEvent;
use abyssal_sim::sim::ai::enemy::told::{NetAttack, NetLatch};
use abyssal_sim::sim::level::LevelInfo;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use stage::{Stage, creatures};

const ITEMS: &str = r#"<Items>
  <Item identifier="card"><Sprite texture="c.png" sourcerect="0,0,8,8"/><Body width="8" height="8" density="10"/>
    <IdCard slots="Card,Any"/></Item>
</Items>"#;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" tags="wall" body="true" width="16" height="16" health="100"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0">
  <Hull ID="1" rect="-500,500,1000,1000"/>
  <Structure ID="2" name="" identifier="wall" rect="500,500,16,1000"/>
  <Item ID="3" name="" identifier="card" rect="0,-480,8,8"/>
</Submarine>"#;

const WALL: EntityId = EntityId(2);
const CARD: EntityId = EntityId(3);

struct Scene {
    prefabs: Arc<MapPrefabs>,
    world: World,
}

impl Scene {
    fn new() -> Self {
        let none = |_: &str| -> Option<PathBuf> { None };
        let docs = [
            (ITEMS, PrefabKind::Item),
            (STRUCTURES, PrefabKind::Structure),
        ];
        let files = docs.map(|(xml, kind)| {
            let doc: &'static Document = Box::leak(Box::new(Document::parse(xml).expect("xml")));
            PrefabFile {
                root: &doc.root,
                priority: 0,
                package: "Test",
                folder: String::new(),
                resolve: &none,
                kind,
            }
        });
        let prefabs = MapPrefabs::build(&files);
        assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
        let doc = Document::parse(SUB).expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        Self {
            prefabs: Arc::new(prefabs),
            world,
        }
    }

    /// The room, and a rock at x = 52 to 54 m.
    fn sim(&self) -> Simulation {
        let mut sim = Simulation::new(&self.world, &self.prefabs, SimOptions::default());
        let mut rock = LevelBodySpec::new_static([53.0, 0.0], LEVEL_CELL_TAG);
        rock.fixtures.push(LevelFixtureSpec {
            shape: LevelShape::Polygon(vec![[-1.0, -4.0], [1.0, -4.0], [1.0, 4.0], [-1.0, 4.0]]),
            density: 5.0,
            user_data: LEVEL_CELL_TAG,
        });
        let info = LevelInfo {
            width: 100_000.0,
            height: 50_000.0,
            params_height: 50_000.0,
            bottom: -90_000.0,
            initial_depth: None,
        };
        sim.install_level(info, &[rock]);
        sim
    }

    fn stage(&self, characters: CharacterPrefabs) -> Stage {
        let content = stage::content(&self.prefabs, characters);
        Stage::new(content, &self.world, &|| self.sim(), &|_| {})
    }
}

/// The events of one kind a client has heard about a character.
fn heard<'a, T>(
    stage: &'a Stage,
    id: EntityId,
    pick: impl Fn(&'a CharacterEvent) -> Option<T> + 'a,
) -> Vec<T> {
    let all = stage.client.heard.iter().filter(|(e, _)| *e == id.0);
    let events = all.filter_map(|(_, e)| match e {
        EntityEventBody::Character(e) => Some(e),
        _ => None,
    });
    events.filter_map(pick).collect()
}

#[test]
fn a_bite_is_seen_on_the_client() {
    let scene = Scene::new();
    let chars = creatures::characters();
    let mut stage = scene.stage(chars.clone());
    let human = stage
        .server
        .spawn_character(&chars, "Human", [4000.0, 0.0])
        .expect("human");
    stage.play(3.0);
    let at = stage.server.npc_position(human).expect("somewhere");
    let leech = stage
        .server
        .spawn_character(&chars, "Leech", [at[0] - 150.0, at[1]])
        .expect("leech");
    let well = |sim: &Simulation| sim.character_health(human).expect("health").vitality;
    assert_eq!(well(&stage.client.sim), 100.0);
    let mut snarled = false;
    let hits = |e: &CharacterEvent| match e {
        CharacterEvent::ExecuteAttack(a) => Some(a.clone()),
        _ => None,
    };
    for _ in 0..100 {
        stage.play(0.1);
        let events = stage.client.sim.take_enemy_events();
        snarled |= events.contains(&EnemyEvent::AttackSound { character: leech });
        if !heard(&stage, leech, hits).is_empty() {
            break;
        }
    }
    let begins = heard(&stage, leech, |e| match e {
        CharacterEvent::SetAttackTarget(a) => Some(a.clone()),
        _ => None,
    });
    let hits = heard(&stage, leech, hits);
    assert_eq!((begins[0].limb, begins[0].target), (1, human.0));
    assert_eq!((hits[0].limb, hits[0].target), (1, human.0));
    // It was heard, and the bite has hurt.
    assert!(snarled);
    assert!(well(&stage.client.sim) < 100.0);
    // A bite ends the attack; the next one the server has to tell.
    let running = |sim: &Simulation| {
        let en = sim.enemy_ai(leech).expect("ai");
        en.limbs.iter().any(|l| l.running)
    };
    let before = well(&stage.client.sim);
    for _ in 0..60 {
        stage.client.sim.tick();
        assert!(!running(&stage.client.sim));
    }
    assert!((well(&stage.client.sim) - before).abs() < 1.0);
    // An attack that has only begun: the limb strikes out for a while and hurts nobody.
    let begun = NetAttack {
        character: leech,
        limb: 1,
        target: Some(human),
        target_limb: None,
        position: begins[0].position,
        hits: false,
    };
    let client = &mut stage.client.sim;
    client.as_told(|sim| sim.net_attack(&begun));
    client.tick();
    assert!(running(client));
    let mut ticks = 0;
    while running(client) {
        client.tick();
        ticks += 1;
        assert!(ticks < 300, "it never ends");
    }
    assert!((well(client) - before).abs() < 1.0);
}

#[test]
fn a_leech_hangs_on_and_lets_go() {
    let scene = Scene::new();
    let chars = creatures::characters();
    let mut stage = scene.stage(chars.clone());
    let mut spawn = |name: &str, at: [f32; 2]| {
        let made = stage.server.spawn_character(&chars, name, at);
        made.expect("spawns")
    };
    let human = spawn("Human", [4000.0, 0.0]);
    let leech = spawn("Leech", [3900.0, 0.0]);
    stage.pass();
    let holds = [
        // The human, the hull of the submarine, the rock.
        ([39.0, 0.0], [-1.0, 0.0], [39.8, 0.0], Some(human)),
        ([5.6, 1.0], [1.0, 0.0], [5.16, 1.0], Some(WALL)),
        ([51.4, 0.0], [-1.0, 0.0], [52.0, 0.0], None),
    ];
    for (position, normal, point, target) in holds {
        let hold = NetLatch {
            position,
            normal,
            point,
            target,
        };
        stage.server.net_set_latch(leech, Some(&hold));
        let there = stage.server.net_latch(leech).expect("it hangs on");
        assert_eq!(there.target, target);
        stage.pass();
        let here = stage.client.sim.net_latch(leech).expect("here too");
        assert_eq!(here.target, target);
        let off = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        assert!(
            off(here.position, there.position) < 0.2,
            "{here:?} {there:?}"
        );
        assert!(off(here.point, there.point) < 0.2, "{here:?} {there:?}");
        // It stays there until the server says otherwise.
        for _ in 0..60 {
            stage.client.sim.tick();
        }
        let later = stage.client.sim.net_latch(leech).expect("still");
        assert!(off(later.position, here.position) < 0.5, "{later:?}");
        stage.server.net_set_latch(leech, None);
        stage.pass();
        assert_eq!(stage.client.sim.net_latch(leech), None);
    }
}

#[test]
fn a_client_knows_what_a_bot_does() {
    const ORDERS: &str = r#"<Orders>
      <Order identifier="steer" options="hold,back" hiddenoptions="dock"/>
      <Order identifier="follow"/>
    </Orders>"#;
    let mut orders = OrderPrefabs::default();
    orders.add_file(&Document::parse(ORDERS).expect("orders").root);
    let scene = Scene::new();
    let mut stage = scene.stage(creatures::characters());
    let client = &mut stage.client.sim;
    client.set_order_prefabs(Arc::new(orders.clone()));
    let bot = EntityId(77);
    let doing = |identifier: &str, option: &str, is_order, item| ObjectiveView {
        identifier: identifier.to_owned(),
        option: option.to_owned(),
        is_order,
        item,
        priority: 0.0,
    };
    let all = [
        Some(doing("steer", "back", true, None)),
        Some(doing("steer", "dock", true, None)),
        Some(doing("follow", "", true, None)),
        Some(doing("operate item", "powerup", false, Some(CARD))),
        None,
    ];
    let layout = CharacterLayout { limb_healths: 1 };
    for does in all {
        let mut w = BitWriter::new();
        let event = objective_event(&orders, does.as_ref());
        event.write(layout, &mut w).expect("writes");
        let bytes = w.finish();
        let read = CharacterEvent::read(layout, &mut BitReader::new(&bytes)).expect("reads");
        assert!(apply_character(client, bot, &read));
        assert_eq!(client.ai_objective(bot), does);
    }
}

fn person(team: Team) -> CharacterInfo {
    CharacterInfo {
        team,
        ..CharacterInfo::with_job("Human", "Tester", None)
    }
}

#[test]
fn the_crew_is_the_same_on_the_client() {
    let scene = Scene::new();
    let chars = creatures::characters();
    let mut stage = scene.stage(chars.clone());
    let mut spawn = |team: Team, x: f32| {
        let made = stage.server.spawn_character(&chars, "Human", [x, 0.0]);
        let id = made.expect("spawns");
        assert!(stage.server.set_character_info(id, person(team)));
        stage.server.set_character_team(id, team);
        id
    };
    let (mate, stranger) = (spawn(Team::Team1, 4000.0), spawn(Team::FriendlyNpc, 4200.0));
    assert!(stage.server.add_to_crew(mate));
    stage.pass();
    // Who appears as one of the crew needs no word of its own.
    assert_eq!(stage.client.sim.crew_members(), [mate]);
    let changes = |e: &CharacterEvent| {
        let change = matches!(
            e,
            CharacterEvent::AddToCrew(_) | CharacterEvent::RemoveFromCrew(_)
        );
        change.then_some(())
    };
    assert!(heard(&stage, mate, changes).is_empty());
    stage.server.set_character_team(stranger, Team::Team1);
    assert!(stage.server.add_to_crew(stranger));
    stage.pass();
    assert_eq!(stage.client.sim.crew_members(), [mate, stranger]);
    let team = stage
        .client
        .sim
        .net_character(stranger)
        .expect("there")
        .team;
    assert_eq!(team, Team::Team1);
    stage.server.remove_from_crew(mate, true, true);
    stage.pass();
    assert_eq!(stage.client.sim.crew_members(), [stranger]);
    assert_eq!(stage.pass(), 0);
}

#[test]
fn belongings_change_hands_with_their_owner() {
    let scene = Scene::new();
    let mut stage = scene.stage(creatures::characters());
    let client = &mut stage.client.sim;
    let card = |sim: &Simulation| {
        let item = sim.net_item(CARD).expect("the card");
        (item.allow_stealing, item.card.expect("a card").team)
    };
    let who = EntityId(77);
    let left = crew_event(false, Team::FriendlyNpc, &[CARD]);
    assert!(apply_character(client, who, &left));
    assert_eq!(card(client), (false, Team::FriendlyNpc));
    let joined = crew_event(true, Team::Team1, &[CARD]);
    assert!(apply_character(client, who, &joined));
    assert_eq!(card(client), (true, Team::Team1));
}

#[test]
fn permanent_stats_reach_the_client() {
    let scene = Scene::new();
    let chars = creatures::characters();
    let mut stage = scene.stage(chars.clone());
    let made = stage.server.spawn_character(&chars, "Human", [4000.0, 0.0]);
    let who = made.expect("spawns");
    assert!(stage.server.set_character_info(who, person(Team::Team1)));
    stage.pass();
    let mut change = |stat: StatType, value: f32| {
        stage.server.edit_character_info(who, |info| {
            let change = StatChange::add(value);
            info.talents.saved.change(stat, "test~one", change);
        });
        stage.pass();
        let sims = [&stage.server, &stage.client.sim];
        let [a, b] = sims.map(|s| s.net_permanent_stats(who));
        assert_eq!(a, b);
        a.len()
    };
    assert_eq!(change(StatType::MovementSpeed, 0.5), 1);
    assert_eq!(change(StatType::AimWobble, 2.0), 2);
    assert_eq!(change(StatType::MovementSpeed, -0.5), 2);
}

#[test]
fn a_new_character_with_an_old_number_belongs_to_whom_it_is_given() {
    let scene = Scene::new();
    let chars = creatures::characters();
    let mut stage = scene.stage(chars.clone());
    let owners = |stage: &Stage| -> Vec<Option<u8>> {
        let events = stage.client.heard.iter();
        let spawned = events.filter_map(|(_, e)| match e {
            EntityEventBody::Spawner(SpawnerEvent::SpawnCharacter(c)) => Some(c),
            _ => None,
        });
        spawned
            .map(|c| c.person.as_ref().and_then(|p| p.owner))
            .collect()
    };
    let appear = |stage: &mut Stage, owner: Option<u8>| {
        let made = stage.server.spawn_character(&chars, "Human", [4000.0, 0.0]);
        let id = made.expect("spawns");
        assert!(stage.server.set_character_info(id, person(Team::Team1)));
        stage.watch.set_owner(&stage.server, id, owner);
        id
    };
    let first = appear(&mut stage, Some(3));
    stage.pass();
    // The old one goes and the new one comes between two looks, with the same number.
    stage.server.remove_character(first);
    let second = appear(&mut stage, Some(3));
    assert_eq!(first, second);
    stage.pass();
    assert_eq!(owners(&stage), [Some(3), Some(3)]);
    // Somebody nobody plays does not get the owner of who had the number before.
    stage.server.remove_character(second);
    let made = stage.server.spawn_character(&chars, "Human", [4000.0, 0.0]);
    let third = made.expect("spawns");
    assert_eq!(third, second);
    assert!(stage.server.set_character_info(third, person(Team::Team1)));
    stage.pass();
    assert_eq!(owners(&stage), [Some(3), Some(3), None]);
}

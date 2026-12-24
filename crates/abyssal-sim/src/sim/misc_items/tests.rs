// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Unit tests of `docs/specs/misc-item-components.md` on hand-written
//! fixtures: the node search (§9.2), random arcs, intermediate nodes, the
//! trigger force and fluctuation (§9.3), triggeredby parsing, label signals,
//! propulsion aim, child components and unknown component elements.

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_core::random::{GameRng, MtRandom};
use abyssal_xml::{Document, Element};

use super::discharger::{Params, Scene, SceneCharacter, SceneWall, SectionLookup, centre, search};
use super::label::Label;
use super::propulsion::{UsableIn, aim_factor};
use super::trigger::{Trigger, TriggeredBy, by};

/// A stream with fixed answers: every double is `d`, every int `n`.
struct Fixed {
    d: f64,
    n: i32,
}

impl GameRng for Fixed {
    fn next_double(&mut self) -> f64 {
        self.d
    }
    fn next_below(&mut self, max: i32) -> i32 {
        self.n.min(max - 1).max(0)
    }
}

fn params(range: f32, mult: f32, outdoors: bool) -> Params {
    Params {
        range,
        raycast_range: 0.0,
        mult,
        main_variance: 0.5,
        child_variance: 0.25,
        across_variance: 0.05,
        outdoors_only: outdoors,
    }
}

fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}

/// §9.2: one horizontal wall, one crawler.
fn fixture_9_2() -> Scene {
    let crawler = SceneCharacter {
        position: [230.0, -40.0],
        limbs: vec![[200.0, -60.0], [260.0, -20.0], [230.0, -40.0]],
    };
    Scene {
        walls: vec![SceneWall {
            horizontal: true,
            rect: [-480.0, 40.0, 960.0, 32.0],
            body_size: [960.0, 32.0],
            sub_position: None,
            sections: SectionLookup::Uniform {
                size: 96.0,
                count: 10,
            },
        }],
        characters: vec![crawler],
        hulls: Vec::new(),
    }
}

#[test]
fn arc_tree_worked_example() {
    let scene = fixture_9_2();
    let mut rng = MtRandom::from_u32(7);
    let tree = search(
        &scene,
        params(500.0, 25.0, false),
        [0.0; 2],
        [1.0, 0.0],
        &mut rng,
    );
    // Root and the wall node.
    assert!(near(tree.nodes[0].position, [0.0, 0.0]));
    assert_eq!(tree.nodes[0].parent, None);
    assert!(
        near(tree.nodes[1].position, [48.0, 8.0]),
        "{:?}",
        tree.nodes[1]
    );
    assert_eq!(tree.nodes[1].parent, Some(0));
    // The crawler is hit once, with the node before its own node: a node
    // at T ending the first continuation.
    assert_eq!(tree.hits.len(), 1);
    let (who, node) = tree.hits[0];
    assert_eq!(who, 0);
    assert!(near(tree.nodes[node].position, [48.0, 8.0]));
    let own = tree
        .nodes
        .iter()
        .position(|n| near(n.position, [230.0, -40.0]))
        .expect("crawler node");
    assert_eq!(tree.nodes[own].parent, Some(node));
    // The first continuation's intermediate nodes lie along the wall,
    // at most 0.625 × 0.05 × 480 = 15 px off the line y = 8.
    let first: Vec<_> = tree.nodes[2..node]
        .iter()
        .filter(|n| n.position[0] < 48.0)
        .collect();
    assert!(!first.is_empty() && first.len() <= 2, "{first:?}");
    for n in first {
        assert!((n.position[1] - 8.0).abs() <= 15.0 + 1e-3, "{n:?}");
    }
    // The drawn length of every child node is ≥ its segment length.
    for n in &tree.nodes {
        if let Some(p) = n.parent {
            let a = tree.nodes[p].position;
            let d = (a[0] - n.position[0]).hypot(a[1] - n.position[1]);
            assert!(n.length >= d - 1e-3 && n.length <= d * 1.25 + 1e-3);
        }
    }
}

#[test]
fn random_arc_counts() {
    // Int(4) = 0, 1, 2, 3 → 1, 1, 2, 3 arcs from the root.
    for (n, arcs) in [(0, 1), (1, 1), (2, 2), (3, 3)] {
        let mut rng = Fixed { d: 0.5, n };
        let tree = search(
            &Scene::default(),
            params(500.0, 25.0, false),
            [0.0; 2],
            [1.0, 0.0],
            &mut rng,
        );
        assert_eq!(tree.nodes.len(), 1 + arcs, "Int(4) = {n}");
        // Length 150 × U(0.5, 1.5) with U = 1 → 150 px.
        let p = tree.nodes[1].position;
        assert!((p[0].hypot(p[1]) - 150.0).abs() < 1e-2);
    }
    // OutdoorsOnly with the start inside a hull: no arcs at all.
    let scene = Scene {
        hulls: vec![[-100.0, 100.0, 200.0, 200.0]],
        ..Scene::default()
    };
    let mut rng = Fixed { d: 0.5, n: 3 };
    let tree = search(
        &scene,
        params(500.0, 25.0, true),
        [0.0; 2],
        [1.0, 0.0],
        &mut rng,
    );
    assert_eq!(tree.nodes.len(), 1);
}

#[test]
fn direct_hits_need_distance_within_range() {
    let character = |x: f32| SceneCharacter {
        position: [x, 0.0],
        limbs: vec![[x, 0.0]],
    };
    // Close enough: the arc reaches it straight away (no intermediate
    // node under 300 px).
    let scene = Scene {
        characters: vec![character(90.0)],
        ..Scene::default()
    };
    let mut rng = Fixed { d: 0.5, n: 0 };
    let tree = search(
        &scene,
        params(100.0, 25.0, false),
        [0.0; 2],
        [1.0, 0.0],
        &mut rng,
    );
    assert_eq!(tree.hits, vec![(0, 0)]);
    assert!(near(tree.nodes[1].position, [90.0, 0.0]));
    // A candidate (450² < 100² × 25) beyond the range is not hit.
    let scene = Scene {
        characters: vec![character(450.0)],
        ..Scene::default()
    };
    let tree = search(
        &scene,
        params(100.0, 25.0, false),
        [0.0; 2],
        [1.0, 0.0],
        &mut rng,
    );
    assert!(tree.hits.is_empty());
    // Intermediate nodes appear only beyond 300 px.
    let scene = Scene {
        characters: vec![character(400.0)],
        ..Scene::default()
    };
    let tree = search(
        &scene,
        params(500.0, 1.0, false),
        [0.0; 2],
        [1.0, 0.0],
        &mut rng,
    );
    assert_eq!(tree.hits.len(), 1);
    let (_, before) = tree.hits[0];
    assert!(
        near(tree.nodes[before].position, [150.0, 0.0]),
        "{:?}",
        tree.nodes
    );
}

/// §2.8.3: with a raycast main arc the first step starts at the search
/// centre C, with the main arc's last node only as its parent; no node is
/// placed at C.
#[test]
fn first_step_starts_at_the_search_centre() {
    // Item at 0, C = (400, 0): one main-arc node at (150, 0) (offset 0 with
    // U = 0.5, the next step 112.5 ends the arc).
    let scene = Scene {
        characters: vec![SceneCharacter {
            position: [480.0, 0.0],
            limbs: vec![[480.0, 0.0]],
        }],
        ..Scene::default()
    };
    let p = Params {
        raycast_range: 400.0,
        ..params(100.0, 1.0, false)
    };
    let mut rng = Fixed { d: 0.5, n: 0 };
    let tree = search(&scene, p, [0.0; 2], [1.0, 0.0], &mut rng);
    assert!(near(tree.nodes[0].position, [0.0, 0.0]), "root at the item");
    assert!(
        near(tree.nodes[1].position, [150.0, 0.0]),
        "{:?}",
        tree.nodes
    );
    assert!(
        !tree.nodes.iter().any(|n| near(n.position, [400.0, 0.0])),
        "no node at C: {:?}",
        tree.nodes
    );
    // From C the character is 80 px away (within R = 100): its node hangs
    // directly off the last main-arc node, with no intermediate nodes (a
    // start at (150, 0) would be 330 px away, out of range).
    let own = tree
        .nodes
        .iter()
        .position(|n| near(n.position, [480.0, 0.0]))
        .expect("character node");
    assert_eq!(tree.nodes[own].parent, Some(1));
    // The direct hit along the main arc came first (closest node: the
    // main-arc node).
    assert_eq!(tree.hits, vec![(0, 1)]);
}

/// §2.8.5 step 7: the near-wall loop walks the live candidate list by
/// index. The recursion for character X reaches X and removes it, so Y
/// (next in the list) moves into X's slot and is skipped: only X is hit.
#[test]
fn near_wall_loop_skips_the_candidate_after_a_removed_one() {
    let character = |x: f32| SceneCharacter {
        position: [x, -10.0],
        limbs: vec![[x - 10.0, -30.0], [x + 10.0, 10.0]],
    };
    let mut scene = fixture_9_2();
    // R 200, mult 4: the wall costs 24 (r = 176), each continuation
    // 16 ÷ 4 = 4 (range 172 from T = (48, 8)). X and Y are 203 and 298 px
    // from T, so no continuation reaches them; X is 55 px from the wall
    // node (198, 8).
    scene.characters = vec![character(250.0), character(-250.0)];
    let mut rng = Fixed { d: 0.5, n: 0 };
    let tree = search(
        &scene,
        params(200.0, 4.0, false),
        [0.0; 2],
        [1.0, 0.0],
        &mut rng,
    );
    // X is hit with the node before the wall node (the root), and reached:
    // the recursion from the wall node closest to it ends at X.
    assert_eq!(tree.hits, vec![(0, 0)], "{:?}", tree.nodes);
    let own = tree
        .nodes
        .iter()
        .position(|n| near(n.position, [250.0, -10.0]))
        .expect("X reached");
    let parent = tree.nodes[own].parent.expect("parent");
    assert!(
        near(tree.nodes[parent].position, [198.0, 8.0]),
        "from the closest wall node: {:?}",
        tree.nodes[parent]
    );
    // Y was never checked: no hit and no node at it.
    assert!(!tree.nodes.iter().any(|n| near(n.position, [-250.0, -10.0])));
}

#[test]
fn raycast_centre() {
    assert_eq!(centre([10.0, 0.0], [0.0, 1.0], 0.0), [10.0, 0.0]);
    assert_eq!(centre([10.0, 0.0], [0.0, 1.0], 200.0), [10.0, 200.0]);
}

fn trigger_from(xml: &str) -> Trigger {
    let doc = Document::parse(xml).expect("xml");
    let prefab = test_prefab();
    let item = crate::submarine::default_item_record(0, &prefab);
    let cx = super::BuildCx {
        prefab: &prefab,
        item: &item,
    };
    let mut world = bevy_ecs::world::World::new();
    Trigger::load(&mut world, &doc.root, None, &cx, 0)
}

fn test_prefab() -> std::sync::Arc<abyssal_content::prefabs::ItemPrefab> {
    weak_point_prefabs().items[0].clone()
}

const WEAK_POINT: &str = r#"<Items>
  <Item identifier="weak" scale="0.5"><Sprite texture="w.png" sourcerect="0,0,32,32"/>
    <Pump maxflow="500"/>
    <TriggerComponent triggeredby="Character,Item" relativedirectionalforce="true" verticalforce="false" directionalforce="-180,0" distancebasedforce="true">
      <IsActiveConditional targetitemcomponent="Pump" currflow="gt 0"/>
      <Conditional IsPlayer="false"/>
      <Attack onlyhumans="true"><Affliction identifier="slow" strength="30"/></Attack>
      <TriggerComponent triggeredby="Character" radius="75" relativedirectionalforce="true" ForceFluctuation="true" ForceFluctuationStrength="0.75" ForceFluctuationInterval="1.0" directionalforce="-200,0"/>
    </TriggerComponent>
    <TriggerComponent triggeredby="Character" relativedirectionalforce="true" verticalforce="false" directionalforce="-250,0" distancebasedforce="true">
      <TriggerComponent triggeredby="Character" radius="75" directionalforce="-450,0"/>
    </TriggerComponent>
    <Repairable/>
  </Item>
</Items>"#;

fn weak_point_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc: &'static Document = Box::leak(Box::new(Document::parse(WEAK_POINT).expect("items")));
    MapPrefabs::build(&[PrefabFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }])
}

#[test]
fn child_components_precede_their_parents() {
    let prefab = test_prefab();
    let names: Vec<&str> = prefab.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Pump",
            "TriggerComponent",
            "TriggerComponent",
            "TriggerComponent",
            "TriggerComponent",
            "Repairable"
        ]
    );
    assert_eq!(
        super::component_parents(&prefab),
        vec![None, Some(2), None, Some(4), None, None]
    );
}

#[test]
fn triggered_by_flags() {
    let p = TriggeredBy::parse;
    assert_eq!(p("Character,Item").flags, by::CHARACTER | by::ITEM);
    assert_eq!(p("Human, Item").flags, by::HUMAN | by::ITEM);
    assert_eq!(p("Submarine").flags, by::SUBMARINE);
    let species = p("Crawler");
    assert_eq!(species.species.as_deref(), Some("crawler"));
    // Flag names are case-sensitive: "character" is a species name.
    assert_eq!(p("character").species.as_deref(), Some("character"));
    assert_eq!(p("").flags, 0);
}

#[test]
fn trigger_body_and_force() {
    let b = trigger_from(
        r#"<TriggerComponent relativedirectionalforce="true" verticalforce="false" directionalforce="-250,0" distancebasedforce="true"/>"#,
    );
    // Radius 0 → a 1-px circle.
    assert_eq!(b.shape(0.5), ([0.01, 0.0], false));
    assert!((b.trigger_radius(0.5) - 1.0).abs() < 1e-6);
    // §9.3: a collider (extent 0.425 m) 10 px left of the centre.
    let f = b
        .force_on([10.0, 0.0], 0.425, 0.5, [false; 2], 0.0, 1.0)
        .expect("force");
    assert!((f[0] + 3062.5).abs() < 0.1, "{f:?}");
    assert_eq!(f[1], 0.0);
    // Beyond the overlap the factor is ≤ 0.
    assert!(
        b.force_on([23.0, 0.0], 0.425, 0.5, [false; 2], 0.0, 1.0)
            .is_none()
    );
    // The inner trigger: radius 75 × 0.5, plain directional force.
    let a = trigger_from(
        r#"<TriggerComponent radius="75" relativedirectionalforce="true" directionalforce="-200,0"/>"#,
    );
    assert_eq!(a.shape(0.5), ([0.375, 0.0], false));
    let f = a
        .force_on([10.0, 3.0], 0.425, 0.5, [false; 2], 0.0, 1.0)
        .expect("force");
    assert_eq!(f, [-200.0, 0.0]);
    // A sign of 0 gives 0; the result under 0.1 N is dropped.
    assert!(
        a.force_on([0.0, 3.0], 0.425, 0.5, [false; 2], 0.0, 1.0)
            .is_none()
    );
    // Absolute directional force: mirrored by flips, rotated by −rotation.
    let c = trigger_from(r#"<TriggerComponent radius="75" directionalforce="100,0"/>"#);
    let f = c
        .force_on([5.0, 5.0], 0.4, 1.0, [true, false], 0.0, 1.0)
        .expect("force");
    assert_eq!(f, [-100.0, 0.0]);
    let f = c
        .force_on(
            [5.0, 5.0],
            0.4,
            1.0,
            [false; 2],
            std::f32::consts::FRAC_PI_2,
            1.0,
        )
        .expect("force");
    assert!(f[0].abs() < 1e-3 && (f[1] + 100.0).abs() < 1e-3, "{f:?}");
    // A rectangle when width and height are both > 0.
    let r = trigger_from(r#"<TriggerComponent width="100" height="40"/>"#);
    let (half, rect) = r.shape(1.0);
    assert!(rect && (half[0] - 0.5).abs() < 1e-6 && (half[1] - 0.2).abs() < 1e-6);
    assert!((r.trigger_radius(1.0) - 40.0).abs() < 1e-3);
}

#[test]
fn fluctuation_interval_takes_61_ticks() {
    let mut t = trigger_from(
        r#"<TriggerComponent radius="75" ForceFluctuation="true" ForceFluctuationStrength="0.75" ForceFluctuationInterval="1.0" directionalforce="-200,0"/>"#,
    );
    t.trigger_active = true;
    let mut time = 0.0f32;
    let mut first = None;
    for tick in 1..=200u32 {
        time += super::STEP;
        if let Some(v) = t.fluctuate(super::STEP, time) {
            assert!((0.25..=1.0).contains(&v), "{v}");
            first.get_or_insert(tick);
            if tick > 61 {
                assert_eq!(tick, 122);
                break;
            }
        }
    }
    assert_eq!(first, Some(61));
    // Not while nothing is in the trigger.
    let mut idle = t.clone();
    idle.trigger_active = false;
    idle.fluctuation_timer = 5.0;
    assert_eq!(idle.fluctuate(super::STEP, 1.0), None);
    // Setters clamp.
    let s = trigger_from(
        r#"<TriggerComponent ForceFluctuationStrength="3" ForceFluctuationFrequency="0" ForceFluctuationInterval="0"/>"#,
    );
    assert_eq!(s.fluctuation_strength, 1.0);
    assert_eq!(s.fluctuation_frequency, 0.01);
    assert_eq!(s.fluctuation_interval, 0.01);
}

#[test]
fn trigger_attack_scaled_per_tick_and_defaults() {
    let t = trigger_from(
        r#"<TriggerComponent><Attack><Affliction identifier="slow" strength="30"/></Attack></TriggerComponent>"#,
    );
    let s = t.attack_defs[0].afflictions[0].strength;
    assert!((s - 0.5).abs() < 1e-6, "{s}");
    assert!(t.active && t.sensor);
    assert_eq!(t.triggered_by.flags, by::CHARACTER);
    assert_eq!(t.max_velocity, 64.0);
    let once = trigger_from(
        r#"<TriggerComponent triggeronce="true"><Attack><Affliction identifier="slow" strength="30"/></Attack></TriggerComponent>"#,
    );
    assert_eq!(once.attack_defs[0].afflictions[0].strength, 30.0);
}

#[test]
fn label_signals_and_debounce() {
    let doc =
        Document::parse(r#"<ItemLabel text="label.ballast" textcolor="1,1,1,1"/>"#).expect("xml");
    let mut l = Label::load(&doc.root, None);
    assert_eq!(l.color, [255, 255, 255, 255]);
    assert!(!l.set_text("label.ballast"));
    let long = "x".repeat(500);
    assert!(l.set_text(&long));
    assert_eq!(l.text.len(), 500);
    // A burst within the quiet time sends one event with the last text.
    assert!(l.set_text("A"));
    let mut sent = Vec::new();
    for i in 0..20 {
        if i == 3 {
            l.set_text("B");
        }
        if let Some(t) = l.tick(super::STEP) {
            sent.push((i, t));
        }
    }
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].1, "B");
    // Back to the sent text: no event.
    l.set_text("C");
    l.set_text("B");
    for _ in 0..10 {
        assert_eq!(l.tick(super::STEP), None);
    }
    // Colour: remembered text, failure → white.
    assert!(l.set_text_color("255,0,0,255"));
    assert_eq!(l.color, [255, 0, 0, 255]);
    assert!(!l.set_text_color("255,0,0,255"));
    assert!(l.set_text_color("not a colour"));
    assert_eq!(l.color, [255, 255, 255, 255]);
    assert_eq!(
        l.save_attributes()[1],
        ("TextColor".to_owned(), "255,255,255,255".to_owned())
    );
    // Defaults: black text.
    let doc = Document::parse("<ItemLabel/>").expect("xml");
    assert_eq!(Label::load(&doc.root, None).color, [0, 0, 0, 255]);
}

#[test]
fn propulsion_aim_and_environment() {
    assert_eq!(aim_factor([0.0; 2], [100.0, 0.0]), Some([0.5, 0.0]));
    let f = aim_factor([0.0; 2], [600.0, 800.0]).expect("aim");
    assert!((f[0] - 0.6).abs() < 1e-6 && (f[1] - 0.8).abs() < 1e-6);
    assert_eq!(aim_factor([0.0; 2], [f32::NAN, 0.0]), None);
    assert_eq!(UsableIn::parse("water"), Some(UsableIn::Water));
    assert_eq!(UsableIn::parse("BOTH"), Some(UsableIn::Both));
    assert_eq!(UsableIn::parse("x"), None);
}

#[test]
fn unknown_component_elements_go_back_in_place() {
    let prefab = test_prefab();
    let mut item = crate::submarine::default_item_record(0, &prefab);
    let el = |name: &str| Element {
        name: name.into(),
        attributes: Vec::new(),
        children: Vec::new(),
        text: None,
        tail: None,
        line: 0,
    };
    item.unknown_components = vec![
        crate::entities::UnknownComponent {
            after: None,
            element: el("First"),
        },
        crate::entities::UnknownComponent {
            after: Some(0),
            element: el("InfestableVentComponent"),
        },
        crate::entities::UnknownComponent {
            after: Some(3),
            element: el("AfterThree"),
        },
    ];
    let known = vec![(0, el("Pump")), (5, el("Repairable"))];
    let names: Vec<String> = item
        .component_elements_for_save(known)
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(
        names,
        [
            "First",
            "Pump",
            "InfestableVentComponent",
            "AfterThree",
            "Repairable"
        ]
    );
}

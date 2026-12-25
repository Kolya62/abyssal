// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The physics scene of a hand-written submarine (docs/specs/physics.md
//! §2.3, §3.2–§3.5, §3.11, §6.4, §6.5).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_physics::BodyType;
use abyssal_sim::physics::{category, item_density};
use abyssal_sim::{EntityId, EntityKind, PhysicsScene, SceneOptions, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="box"><Sprite texture="b.png" sourcerect="0,0,20,20"/><Body width="20" height="20" density="10"/></Item>
  <Item identifier="ball" damagedbyprojectiles="true"><Sprite texture="b.png" sourcerect="0,0,16,16"/><Body radius="8" mindensity="9" maxdensity="11"/></Item>
  <Item identifier="ghost"><Sprite texture="b.png" sourcerect="0,0,10,10"/><Body radius="5" ignorecollision="true"/></Item>
  <Item identifier="blocker"><Sprite texture="b.png" sourcerect="0,0,10,10"/><Body width="10" height="10" collisioncategory="itemblocking" collideswith="wall,character"/></Item>
  <Item identifier="bracket"><Sprite texture="b.png" sourcerect="0,0,10,10"/><Holdable attachable="true" attachedbydefault="true"/><Body width="10" height="10"/></Item>
  <Item identifier="crate"><Sprite texture="c.png" sourcerect="0,0,32,32"/><ItemContainer capacity="4"/></Item>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,8,8"/><Wire/><Body radius="14" width="60" density="15"/></Item>
  <Item identifier="panel"><Sprite texture="p.png" sourcerect="0,0,8,8"/><ConnectionPanel><input name="in"/></ConnectionPanel></Item>
  <Item identifier="door"><Sprite texture="d.png" sourcerect="0,0,10,80"/><Door/></Item>
  <Item identifier="statue"><Sprite texture="s.png" sourcerect="0,0,40,40"/><StaticBody width="40" height="40"/></Item>
</Items>"#;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
  <platform identifier="platform" body="true" platform="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></platform>
  <stairsright identifier="stairs" stairdirection="Right" width="100" height="80"><Sprite texture="s.png" sourcerect="0,0,100,80"/></stairsright>
</prefabs>"#;

/// A 400 × 200 hull (y −100…100) closed by walls; the floor's top is at
/// y = −84. A platform spans x 50…150 with its top at y = 20.
fn sub_xml(water: f32) -> String {
    format!(
        r#"<Submarine name="Fixture" gameversion="1.15.40.0">
  <Hull ID="1" rect="-200,100,400,200" water="{water}"/>
  <Structure ID="2" name="" identifier="wall" rect="-216,-84,432,32"/>
  <Structure ID="3" name="" identifier="wall" rect="-216,116,432,32"/>
  <Structure ID="4" name="" identifier="wall" rect="-216,116,32,232"/>
  <Structure ID="5" name="" identifier="wall" rect="184,116,32,232"/>
  <Structure ID="6" name="" identifier="platform" rect="50,20,100,16"/>
  <Structure ID="7" name="" identifier="stairs" rect="-180,0,100,80"/>
  <Item ID="10" name="" identifier="box" rect="-10,50,20,20"/>
  <Item ID="11" name="" identifier="ball" rect="100,60,16,16"/>
  <Item ID="12" name="" identifier="ghost" rect="-100,60,10,10"/>
  <Item ID="13" name="" identifier="blocker" rect="-60,60,10,10"/>
  <Item ID="14" name="" identifier="bracket" rect="-20,80,10,10"><Holdable attached="true"/></Item>
  <Item ID="15" name="" identifier="crate" rect="-150,-52,32,32"><ItemContainer contained="16"/></Item>
  <Item ID="16" name="" identifier="box" rect="-150,-52,20,20"/>
  <Item ID="17" name="" identifier="wire" rect="0,0,8,8"><Wire nodes="0;0;10;10"/></Item>
  <Item ID="18" name="" identifier="panel" rect="30,-60,8,8"><ConnectionPanel><input name="in"><link w="17" i="0"/></input></ConnectionPanel></Item>
  <Item ID="19" name="" identifier="door" rect="170,-4,10,80"><Door IsOpen="false"/></Item>
  <Item ID="20" name="" identifier="door" rect="-180,-4,10,80"><Door IsOpen="true"/></Item>
  <Item ID="21" name="" identifier="statue" rect="120,-44,40,40"/>
</Submarine>"#
    )
}

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
        PrefabFile {
            root: &structures.root,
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

struct Fixture {
    prefabs: MapPrefabs,
    world: World,
}

impl Fixture {
    fn new(water: f32) -> Self {
        let prefabs = prefabs();
        let doc = Document::parse(&sub_xml(water)).expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        assert!(
            world.submarines[0].issues.is_empty(),
            "{:?}",
            world.submarines[0].issues
        );
        Self { prefabs, world }
    }

    /// Entity ids of the items with this prefab identifier, in order.
    fn items(&self, identifier: &str) -> Vec<EntityId> {
        self.world.submarines[0]
            .entities
            .iter()
            .filter(|e| match &e.kind {
                EntityKind::Item(i) => self.prefabs.items[i.prefab].identifier == identifier,
                _ => false,
            })
            .map(|e| e.id)
            .collect()
    }

    fn structures(&self, identifier: &str) -> Vec<EntityId> {
        self.world.submarines[0]
            .entities
            .iter()
            .filter(|e| match &e.kind {
                EntityKind::Structure(s) => {
                    self.prefabs.structures[s.prefab].identifier == identifier
                }
                _ => false,
            })
            .map(|e| e.id)
            .collect()
    }

    fn scene(&self, options: SceneOptions) -> PhysicsScene {
        let scene = PhysicsScene::with_options(&self.world, &self.prefabs, options);
        assert!(scene.issues().is_empty(), "{:?}", scene.issues());
        scene
    }
}

/// Every fixture filter of a body as (categories, mask).
fn filters(scene: &PhysicsScene, id: EntityId) -> Vec<(u32, u32)> {
    let solver = scene.solver();
    let body = solver
        .body(scene.body(id).expect("has a body"))
        .expect("live");
    body.fixtures()
        .iter()
        .map(|&f| {
            let filter = solver.fixture(f).expect("fixture").filter();
            (filter.categories, filter.mask)
        })
        .collect()
}

#[test]
fn a_loose_item_falls_and_rests_on_the_floor() {
    let fx = Fixture::new(0.0);
    let mut scene = fx.scene(SceneOptions::default());
    let boxed = fx.items("box")[0];
    let ball = fx.items("ball")[0];
    let rest = scene.rest_transform(boxed).expect("rest");
    assert_eq!(rest.position, [0.0, 40.0]);
    assert_eq!(rest.rotation, 0.0);
    assert_eq!(scene.item_transform(boxed), Some(rest));
    for _ in 0..300 {
        scene.step();
    }
    assert_eq!(scene.ticks(), 300);
    // Floor top −84, half height 10, the two skins (1 px each) overlap by
    // the linear slop (0.5 px) at rest.
    let t = scene.item_transform(boxed).expect("transform");
    assert!((t.position[0]).abs() < 0.5, "{t:?}");
    assert!((t.position[1] - (-84.0 + 10.0 + 1.5)).abs() < 1.0, "{t:?}");
    assert!(t.rotation.abs() < 1e-3, "{t:?}");
    // The circle (no skin) lands on the platform (top 20, skin 1 px).
    let b = scene.item_transform(ball).expect("transform");
    assert!((b.position[0] - 108.0).abs() < 0.5, "{b:?}");
    assert!((b.position[1] - (20.0 + 8.0 + 0.5)).abs() < 1.0, "{b:?}");
    // The rest transform does not change.
    assert_eq!(scene.rest_transform(boxed), Some(rest));
    // Bodies fall asleep once at rest.
    let solver = scene.solver();
    assert!(
        !solver
            .body(scene.body(boxed).expect("body"))
            .expect("live")
            .is_awake()
    );
}

#[test]
fn which_items_get_bodies() {
    let fx = Fixture::new(0.0);
    let scene = fx.scene(SceneOptions::default());
    let dynamic: Vec<EntityId> = scene.dynamic_items().collect();
    let boxes = fx.items("box");
    let expected = vec![
        boxes[0],
        fx.items("ball")[0],
        fx.items("ghost")[0],
        fx.items("blocker")[0],
    ];
    assert_eq!(dynamic, expected);
    // Attached, contained and connected items have no body at all.
    for id in [fx.items("bracket")[0], boxes[1], fx.items("wire")[0]] {
        assert!(scene.body(id).is_none());
        assert!(scene.item_transform(id).is_none());
        assert!(scene.rest_transform(id).is_none());
    }
    assert!(scene.body(fx.items("panel")[0]).is_none());
    assert_eq!(scene.item_submarine(boxes[0]), Some(0));
}

#[test]
fn categories_and_masks_follow_the_table() {
    use category::*;
    let fx = Fixture::new(0.0);
    let scene = fx.scene(SceneOptions::default());
    for wall in fx.structures("wall") {
        assert_eq!(filters(&scene, wall), vec![(WALL, ALL)]);
    }
    assert_eq!(
        filters(&scene, fx.structures("platform")[0]),
        vec![(PLATFORM, ALL)]
    );
    assert_eq!(
        filters(&scene, fx.structures("stairs")[0]),
        vec![(STAIRS, ALL)]
    );
    let doors = fx.items("door");
    assert_eq!(filters(&scene, doors[0]), vec![(WALL, DOOR_COLLIDES_WITH)]);
    let solver = scene.solver();
    let enabled = |id| {
        solver
            .body(scene.body(id).expect("body"))
            .expect("live")
            .is_enabled()
    };
    assert!(enabled(doors[0]));
    assert!(!enabled(doors[1]), "an open door's body is disabled");
    assert_eq!(
        filters(&scene, fx.items("box")[0]),
        vec![(ITEM, DEFAULT_ITEM_COLLIDES_WITH)]
    );
    // Damageable items become characters that projectiles hit; a capsule
    // or circle has every fixture filtered alike.
    assert_eq!(
        filters(&scene, fx.items("ball")[0]),
        vec![(CHARACTER, DEFAULT_ITEM_COLLIDES_WITH | PROJECTILE)]
    );
    assert_eq!(filters(&scene, fx.items("ghost")[0]), vec![(NONE, NONE)]);
    assert_eq!(
        filters(&scene, fx.items("blocker")[0]),
        vec![(ITEM_BLOCKING, WALL | CHARACTER)]
    );
}

#[test]
fn submarine_body_and_hidden_space() {
    let fx = Fixture::new(0.0);
    let scene = fx.scene(SceneOptions::default());
    // First sub without a level: (−50 000, 10 000) → negate X, + 0 + 5 000.
    assert_eq!(scene.hidden_position(0), Some([50_000.0, 15_000.0]));
    assert_eq!(scene.submarine_world_position(0), Some([0.0, 0.0]));
    let solver = scene.solver();
    let sub = solver
        .body(scene.submarine_body(0).expect("sub body"))
        .expect("live");
    assert_eq!(sub.body_type(), BodyType::Dynamic);
    assert!(sub.is_fixed_rotation() && !sub.is_sleeping_allowed() && sub.ignores_gravity());
    assert!(sub.is_enabled() && sub.is_awake());
    // 4 walls (not the platform or the stairs), the hull, 2 doors, 1 static body.
    let fixtures: Vec<_> = sub
        .fixtures()
        .iter()
        .map(|&f| solver.fixture(f).expect("fixture"))
        .collect();
    assert_eq!(fixtures.len(), 8);
    let densities: Vec<f32> = fixtures.iter().map(|f| f.density()).collect();
    assert_eq!(
        densities,
        vec![50.0, 50.0, 50.0, 50.0, 100.0, 5.0, 5.0, 5.0]
    );
    for (i, f) in fixtures.iter().enumerate() {
        assert_eq!(f.filter().categories, category::WALL);
        assert_eq!(f.friction(), 0.2);
        assert_eq!(f.restitution(), 0.0);
        // The open door's outside fixture collides with nothing.
        let mask = if i == 6 {
            category::NONE
        } else {
            category::SUBMARINE_COLLIDES_WITH
        };
        assert_eq!(f.filter().mask, mask, "fixture {i}");
    }
    // Interior bodies sit at H + local, in sim units.
    let wall = solver
        .body(scene.body(fx.structures("wall")[0]).expect("wall"))
        .expect("live");
    let p = wall.position();
    assert!(
        (p.x - 500.0).abs() < 1e-3 && (p.y - 149.0).abs() < 1e-3,
        "{p:?}"
    );
}

/// §3.3 item 1: nothing from outside runs into it either.
#[test]
fn a_wall_without_collision_is_no_part_of_the_submarine_body() {
    let mut fx = Fixture::new(0.0);
    let ceiling = fx.structures("wall")[1];
    let wall = { fx.world.submarines[0].entities.iter_mut() }.find(|e| e.id == ceiling);
    if let EntityKind::Structure(s) = &mut wall.expect("the ceiling").kind {
        s.disable_collision = true;
    }
    let scene = fx.scene(SceneOptions::default());
    assert!(scene.body(ceiling).is_none());
    let outside = scene.submarine_body(0).expect("sub body");
    let outside = scene.solver().body(outside).expect("live");
    assert_eq!(outside.fixtures().len(), 7, "three walls are left");
}

#[test]
fn density_from_min_and_max_uses_the_entity_id() {
    let fx = Fixture::new(0.0);
    let scene = fx.scene(SceneOptions::default());
    let ball = fx.items("ball")[0];
    let spec = fx.prefabs.items[match &fx.world.submarines[0].entity(ball).expect("ball").kind {
        EntityKind::Item(i) => i.prefab,
        _ => unreachable!(),
    }]
    .body
    .clone()
    .expect("body");
    let solver = scene.solver();
    let body = solver.body(scene.body(ball).expect("body")).expect("live");
    let density = solver
        .fixture(body.fixtures()[0])
        .expect("fixture")
        .density();
    assert_eq!(density, item_density(&spec, ball));
    assert!((9.0..11.0).contains(&density));
}

#[test]
fn buoyancy_lifts_a_dry_sub_and_a_neutral_one_rests() {
    let options = SceneOptions {
        submarine_forces: true,
        ..SceneOptions::default()
    };
    let speed = |water: f32| {
        let fx = Fixture::new(water);
        let mut scene = fx.scene(options);
        for _ in 0..60 {
            scene.step();
        }
        let solver = scene.solver();
        solver
            .body(scene.submarine_body(0).expect("sub"))
            .expect("live")
            .linear_velocity()
    };
    let dry = speed(0.0);
    assert!(dry.y > 0.5, "{dry:?}");
    // 7 % of the 80 000 hull volume is neutral.
    let neutral = speed(5600.0);
    assert!(neutral.length() < 1e-4, "{neutral:?}");
    // Without forces the sub never moves.
    let fx = Fixture::new(0.0);
    let mut scene = fx.scene(SceneOptions::default());
    for _ in 0..60 {
        scene.step();
    }
    assert_eq!(scene.submarine_world_position(0), Some([0.0, 0.0]));
}

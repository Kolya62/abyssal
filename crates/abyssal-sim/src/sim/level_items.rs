// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items of the open level: the minerals and plants level generation hung
//! on the walls, and the `LevelResource` component of every such item, in a
//! submarine too (a trigger body that tools hit, the progress of cutting,
//! coming loose from a destroyed wall).
//!
//! Rules: `docs/specs/level-resources.md` §2.4, §8, §9; the tool's side in
//! `docs/specs/repair-tool.md` §7.4 step 3, §9.3.
//!
//! An item outside every submarine has no [`SubIndex`]; its rectangle and
//! its body are in world coordinates.

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::interaction::RequirementKind;
use abyssal_content::prefabs::inventory::PickableKind;
use abyssal_content::prefabs::level_resource::LevelResourceDef;
use abyssal_physics::BodyHandle;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::interaction::{ItemInteract, reach};
use super::inventory::InventoryDefs;
use super::level::LevelState;
use super::weapons::WeaponLibrary;
use super::{EntityIndex, EntityOrder, GameId, ItemRef, LocalRect, Physics, Simulation, SubIndex};
use crate::{EntityId, Rect};

/// An item level generation made outside the submarines.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelItemRecord {
    /// Entity id (already taken).
    pub id: EntityId,
    /// Item prefab index.
    pub prefab: usize,
    /// Rectangle in world coordinates.
    pub rect: Rect,
    /// Item rotation (radians, clockwise).
    pub rotation: f32,
    /// It hangs on a wall.
    pub attached: bool,
    /// Angle of its body when it does not (radians, counter-clockwise).
    pub body_angle: f32,
    /// The destructible extra wall it hangs on.
    pub host_wall: Option<usize>,
}

/// The `LevelResource` components by item prefab.
#[derive(Resource, Debug, Default)]
struct LevelResourceDefs(Vec<Option<LevelResourceDef>>);

/// Items whose component still has work to do: create the trigger, watch
/// the wall they hang on.
#[derive(Resource, Debug, Default)]
struct Watched {
    /// Before their first update.
    new: Vec<Entity>,
    /// Hanging on a destructible wall.
    hosted: Vec<Entity>,
}

/// The state of a `LevelResource` component.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct LevelResource {
    /// The component.
    pub def: LevelResourceDef,
    /// Cutting progress (s).
    pub timer: f32,
    /// The trigger body that tools hit.
    trigger: Option<BodyHandle>,
    /// The destructible extra wall the item hangs on.
    host_wall: Option<usize>,
}

/// Reads the components and prepares the loaded items (§2.4).
pub fn build(world: &mut World, prefabs: &MapPrefabs) {
    world.insert_resource(LevelResourceDefs(
        { prefabs.items.iter() }
            .map(|p| LevelResourceDef::of(p))
            .collect(),
    ));
    world.insert_resource(Watched::default());
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        if let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) {
            item_loaded(world, e, prefab);
        }
    }
}

/// The component's "item loaded" (§2.4): without a holdable it does nothing;
/// with required items the item cannot be picked by hand while attached.
pub(crate) fn item_loaded(world: &mut World, e: Entity, prefab: usize) {
    let Some(def) = world
        .get_resource::<LevelResourceDefs>()
        .and_then(|d| *d.0.get(prefab)?)
    else {
        return;
    };
    let holdable = world.get_resource::<InventoryDefs>().and_then(|d| {
        let p = &d.0.get(prefab)?.pickables;
        p.iter()
            .find(|p| p.kind == PickableKind::Holdable)
            .map(|p| p.component)
    });
    let Some(holdable) = holdable else {
        return;
    };
    if let Some(mut ii) = world.get_mut::<ItemInteract>(e) {
        let cutting = ii
            .components
            .get(def.component)
            .is_some_and(|c| !c.required.is_empty());
        if cutting && let Some(h) = ii.components.get_mut(holdable) {
            h.picking_time = f32::MAX;
        }
    }
    world.entity_mut(e).insert(LevelResource {
        def,
        timer: def.deattach_timer,
        trigger: None,
        host_wall: None,
    });
    if let Some(mut w) = world.get_resource_mut::<Watched>() {
        w.new.push(e);
    }
}

fn attached(world: &World, e: Entity) -> bool {
    world.get::<ItemInteract>(e).is_some_and(|i| i.attached)
        && reach::parent_inventory(world, e).is_none()
}

/// The item's position in its space's solver coordinates (display units).
fn solver_place(world: &World, e: Entity) -> Option<[f32; 2]> {
    let c = world.get::<LocalRect>(e)?.0.center();
    let hidden = match world.get::<SubIndex>(e) {
        Some(s) => world.get_resource::<Physics>()?.0.hidden_position(s.0)?,
        None => [0.0; 2],
    };
    Some([hidden[0] + c[0], hidden[1] + c[1]])
}

/// The component's update (§9.1), before the items' own; then items come
/// loose from destroyed walls (§8.2 step 3).
pub(crate) fn update(world: &mut World) {
    let new = world
        .get_resource_mut::<Watched>()
        .map(|mut w| std::mem::take(&mut w.new))
        .unwrap_or_default();
    for e in new {
        if attached(world, e) {
            create_trigger(world, e);
        }
    }
    let hosted = world
        .get_resource::<Watched>()
        .map(|w| w.hosted.clone())
        .unwrap_or_default();
    if hosted.is_empty() {
        return;
    }
    let walls = world
        .get_resource::<LevelState>()
        .and_then(|l| l.runtime.as_ref())
        .map(|r| r.wall_states())
        .unwrap_or_default();
    let mut left = Vec::with_capacity(hosted.len());
    for e in hosted {
        if !attached(world, e) {
            continue;
        }
        let gone = world
            .get::<LevelResource>(e)
            .and_then(|r| walls.get(r.host_wall?))
            .is_some_and(|w| w.destroyed);
        if !gone {
            left.push(e);
            continue;
        }
        detach(world, e);
        if let Some(id) = world.get::<GameId>(e).map(|g| g.0) {
            super::item_bodies::ensure_body(world, id, None, 0.0);
        }
    }
    if let Some(mut w) = world.get_resource_mut::<Watched>() {
        w.hosted = left;
    }
}

fn create_trigger(world: &mut World, e: Entity) {
    if world
        .get::<LevelResource>(e)
        .is_none_or(|r| r.trigger.is_some())
    {
        return;
    }
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let spec = world
        .get::<ItemRef>(e)
        .and_then(|r| world.get_resource::<WeaponLibrary>()?.facts.get(r.prefab))
        .and_then(|f| f.body.clone());
    let (Some(spec), Some(at)) = (spec, solver_place(world, e)) else {
        return;
    };
    let scale = super::weapons::item_scale(world, e);
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    match physics.0.create_tool_trigger(id, &spec, scale, at) {
        Ok(body) => {
            if let Some(mut r) = world.get_mut::<LevelResource>(e) {
                r.trigger = Some(body);
            }
        }
        Err(err) => tracing::warn!("item {}: level resource trigger: {err}", id.0),
    }
}

/// The item is not on its wall any more: the trigger goes.
pub(crate) fn detached(world: &mut World, e: Entity) {
    let trigger = world
        .get_mut::<LevelResource>(e)
        .and_then(|mut r| r.trigger.take());
    if let Some(body) = trigger
        && let Some(mut physics) = world.get_resource_mut::<Physics>()
    {
        physics.0.destroy_body(body);
    }
}

/// Takes the item off its wall (§9.3); it stays where it is.
pub(crate) fn detach(world: &mut World, e: Entity) {
    if let Some(mut i) = world.get_mut::<ItemInteract>(e) {
        i.attached = false;
    }
    detached(world, e);
}

/// What a tool did to a level resource.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cut {
    /// Progress 0…1 (can exceed 1).
    pub progress: f32,
}

/// `item` hangs on a wall and `tool` (or what `user` holds and carries) can
/// cut it (§9.2): `amount` seconds of progress. `None`: not such an item.
pub(crate) fn cut(
    world: &mut World,
    item: Entity,
    tool: Entity,
    user: Option<Entity>,
    amount: f32,
) -> Option<Cut> {
    let r = world.get::<LevelResource>(item)?;
    let (component, duration) = (r.def.component, r.def.deattach_duration);
    if !attached(world, item) {
        return None;
    }
    let c = world
        .get::<ItemInteract>(item)?
        .components
        .get(component)?
        .clone();
    if c.required.is_empty() {
        return None;
    }
    let by_tool = c
        .required
        .iter()
        .filter(|r| r.kind == RequirementKind::Equipped)
        .any(|r| reach::item_matches(world, item, r, tool));
    let by_user = || user.is_some_and(|u| reach::generic_required_items(world, u, item, &c).0);
    if !by_tool && !by_user() {
        return None;
    }
    let mut r = world.get_mut::<LevelResource>(item)?;
    r.timer = (r.timer + amount).max(0.0);
    let timer = r.timer;
    if timer >= duration {
        detach(world, item);
    }
    Some(Cut {
        progress: timer / duration,
    })
}

/// A group of resources the mineral scanner shows
/// (`sonar-level-content.md` §3.2).
#[derive(Debug, Clone, PartialEq)]
pub struct MineralCluster {
    /// Mean world position of its items when it was made.
    pub centre: [f32; 2],
    /// Its items.
    pub items: Vec<EntityId>,
}

/// The mineral cluster cache; nothing but missions adds to it later.
#[derive(Resource, Debug, Default)]
struct MineralClusters(Vec<MineralCluster>);

impl Simulation {
    /// The clusters of the generated level (path points, then the abyss) for
    /// the mineral scanner: those with at least one `ore`.
    pub fn set_mineral_clusters(&mut self, groups: &[Vec<EntityId>]) {
        self.world_mut().insert_resource(MineralClusters::default());
        for g in groups {
            let ore = g.iter().any(|&id| {
                let world = self.world();
                world
                    .resource::<EntityIndex>()
                    .get(id)
                    .is_some_and(|e| super::events::world::item_has_tag(world, e, "ore"))
            });
            if ore {
                self.add_mineral_cluster(g.clone());
            }
        }
    }

    /// How an item of the level is turned (rad).
    pub fn level_item_rotation(&self, id: EntityId) -> Option<f32> {
        let placements = self
            .world()
            .get_resource::<crate::sim::inventory::Placements>()?;
        placements.0.get(&id).map(|p| p.rotation)
    }

    /// Adds a mission's group of resources to what the scanner shows.
    pub fn add_mineral_cluster(&mut self, items: Vec<EntityId>) {
        let at: Vec<[f32; 2]> = items
            .iter()
            .filter_map(|&id| self.loose_item_position(id))
            .collect();
        if at.is_empty() {
            return;
        }
        let n = at.len() as f32;
        let sum = at
            .iter()
            .fold([0.0f32; 2], |a, p| [a[0] + p[0], a[1] + p[1]]);
        self.world_mut()
            .get_resource_or_insert_with(MineralClusters::default)
            .0
            .push(MineralCluster {
                centre: [sum[0] / n, sum[1] / n],
                items,
            });
    }

    /// The clusters with items still on their walls, with those items
    /// (`sonar-level-content.md` §8.6 step 1).
    pub fn mineral_clusters(&self) -> Vec<MineralCluster> {
        let world = self.world();
        let index = world.resource::<EntityIndex>();
        world
            .get_resource::<MineralClusters>()
            .map(|c| {
                c.0.iter()
                    .filter_map(|c| {
                        let items: Vec<EntityId> = c
                            .items
                            .iter()
                            .copied()
                            .filter(|&id| index.get(id).is_some_and(|e| attached(world, e)))
                            .collect();
                        (!items.is_empty()).then_some(MineralCluster {
                            centre: c.centre,
                            items,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Puts the items of the generated level into the round, in creation
    /// order (`level-resources.md` §6.2, §8.3). Unknown prefabs are
    /// reported and left out.
    pub fn add_level_items(&mut self, items: &[LevelItemRecord]) {
        let world = self.world_mut();
        for it in items {
            let Some(e) =
                super::weapons::spawn::create_item_with(world, it.prefab, None, it.rect, it.id)
            else {
                tracing::warn!("level item {}: unknown prefab {}", it.id.0, it.prefab);
                continue;
            };
            if let Some(p) = world
                .get_resource_mut::<super::inventory::Placements>()
                .as_mut()
                .and_then(|p| p.0.get_mut(&it.id))
            {
                p.rotation = it.rotation;
            }
            if it.attached {
                if let Some(mut i) = world.get_mut::<ItemInteract>(e) {
                    i.attached = true;
                }
            } else {
                super::item_bodies::ensure_body(world, it.id, None, it.body_angle);
            }
            if it.host_wall.is_some() && world.get::<LevelResource>(e).is_some() {
                if let Some(mut r) = world.get_mut::<LevelResource>(e) {
                    r.host_wall = it.host_wall;
                }
                if let Some(mut w) = world.get_resource_mut::<Watched>() {
                    w.hosted.push(e);
                }
            }
        }
    }

    /// The cutting progress of a level resource (s) and whether it still
    /// hangs on its wall; `None` for other items.
    pub fn level_resource(&self, id: EntityId) -> Option<(f32, bool)> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(id)?;
        let r = world.get::<LevelResource>(e)?;
        Some((r.timer, attached(world, e)))
    }

    /// World position of an item that still exists and is in no inventory
    /// (the mineral scanner's and the missions' view of a resource).
    pub fn loose_item_position(&self, id: EntityId) -> Option<[f32; 2]> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(id)?;
        reach::parent_inventory(world, e)
            .is_none()
            .then(|| super::weapons::item_world_position(world, e))
    }
}

#[cfg(test)]
mod tests {
    use abyssal_content::prefabs::{PrefabFile, PrefabKind};
    use abyssal_physics::Vec2;
    use abyssal_xml::Document;

    use super::super::level::{LevelInfo, LevelRuntime, LevelSetup, LevelWallState};
    use super::super::weapons::spawn::{Place, spawn_item};
    use super::*;
    use crate::{PhysicsScene, SimOptions};

    const ITEMS: &str = r#"<Items>
      <Item identifier="ore" tags="ore" scale="0.5"><Sprite texture="o.png" sourcerect="0,0,100,80"/>
        <Body radius="40" width="20" density="15"/>
        <LevelResource deattachduration="0.5"><RequiredItem items="cutting" type="Equipped"/></LevelResource>
        <Holdable attachable="true" reattachable="false" pickingtime="5"/></Item>
      <Item identifier="leaf" tags="plant"><Sprite texture="o.png" sourcerect="0,0,40,40"/>
        <Body radius="20"/>
        <LevelResource/>
        <Holdable attachable="true" pickingtime="1"/></Item>
      <Item identifier="saw" tags="cutting"><Sprite texture="o.png" sourcerect="0,0,40,20"/>
        <Holdable slots="Any"/></Item>
      <Item identifier="spoon"><Sprite texture="o.png" sourcerect="0,0,40,20"/>
        <Body width="20" height="20" density="15"/>
        <Holdable slots="Any"/></Item>
    </Items>"#;

    const ORE: EntityId = EntityId(20);
    const LEAF: EntityId = EntityId(21);

    fn sim() -> (Simulation, MapPrefabs) {
        let doc = Document::parse(ITEMS).expect("items");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        }]);
        assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
        let sub = Document::parse(
            r#"<Submarine name="Room" gameversion="1.15.40.0"><Hull ID="1" rect="-200,200,400,400"/></Submarine>"#,
        )
        .expect("sub");
        let mut world = crate::World::new();
        world
            .load_submarine(&sub.root, &prefabs, [10_000.0, 8000.0])
            .expect("loads");
        for id in [ORE, LEAF] {
            world.ids.take(id).expect("free id");
        }
        let info = LevelInfo {
            width: 50_000.0,
            height: 20_000.0,
            params_height: 20_000.0,
            bottom: -5000.0,
            initial_depth: None,
        };
        let mut sim = Simulation::with_level(
            &world,
            &prefabs,
            SimOptions::default(),
            Some(LevelSetup {
                info,
                bodies: &[],
                submarine_slots: &[],
                waypoints: &[],
            }),
        );
        let item = |id, name: &str, x| LevelItemRecord {
            id,
            prefab: prefabs.item(name).expect("prefab"),
            rect: Rect {
                x,
                y: 3000,
                w: 50,
                h: 40,
            },
            rotation: 0.5,
            attached: true,
            body_angle: 0.0,
            host_wall: (id == ORE).then_some(0),
        };
        sim.add_level_items(&[item(ORE, "ore", 1000), item(LEAF, "leaf", 1200)]);
        (sim, prefabs)
    }

    fn entity(sim: &Simulation, id: EntityId) -> Entity {
        sim.world().resource::<EntityIndex>().get(id).expect("item")
    }

    fn tool(sim: &mut Simulation, prefabs: &MapPrefabs, name: &str) -> Entity {
        let p = prefabs.item(name).expect("prefab");
        let place = Place::World {
            position: [10_000.0, 8000.0],
            sub: Some(0),
        };
        spawn_item(sim.world_mut(), p, place).expect("tool")
    }

    #[test]
    fn cutting_takes_the_right_tool_and_time() {
        let (mut sim, prefabs) = sim();
        let (ore, leaf) = (entity(&sim, ORE), entity(&sim, LEAF));
        let saw = tool(&mut sim, &prefabs, "saw");
        let spoon = tool(&mut sim, &prefabs, "spoon");
        // An attached ore cannot be picked by hand, a leaf can (§9.4).
        let time = |sim: &Simulation, e| {
            let i = sim.world().get::<ItemInteract>(e).expect("interaction");
            i.components[1].picking_time
        };
        assert_eq!((time(&sim, ore), time(&sim, leaf)), (f32::MAX, 1.0));
        // The trigger comes with the first update.
        let trigger = |sim: &Simulation| sim.world().get::<LevelResource>(ore).unwrap().trigger;
        assert!(trigger(&sim).is_none());
        sim.tick();
        let body = trigger(&sim).expect("trigger");
        let at = sim.physics().solver().body(body).expect("body").position();
        assert!((at - Vec2::new(10.25, 29.8)).length() < 1e-4, "{at:?}");
        let before = sim.loose_item_position(ORE);
        let w = sim.world_mut();
        assert_eq!(cut(w, ore, spoon, None, 1.0), None);
        assert_eq!(cut(w, leaf, saw, None, 1.0), None, "plants are not cut");
        assert_eq!(cut(w, ore, saw, None, 0.25), Some(Cut { progress: 0.5 }));
        assert_eq!(sim.level_resource(ORE), Some((0.25, true)));
        assert!(cut(sim.world_mut(), ore, saw, None, 0.25).is_some());
        assert_eq!(sim.level_resource(ORE), Some((0.5, false)));
        assert!(trigger(&sim).is_none());
        // It stays where it was, without a body (§9.3), and tools do
        // nothing to it any more.
        for _ in 0..30 {
            sim.tick();
        }
        assert_eq!(sim.loose_item_position(ORE), before);
        assert!(!sim.physics().has_item_body(ORE));
        assert_eq!(cut(sim.world_mut(), ore, saw, None, 0.25), None);
    }

    struct Broken;
    impl LevelRuntime for Broken {
        fn update(&mut self, _: &mut PhysicsScene, _: &[Option<BodyHandle>], _: f32) {}
        fn wall_states(&self) -> Vec<LevelWallState> {
            vec![LevelWallState {
                damage: 1.0,
                alpha: 1.0,
                destroyed: true,
            }]
        }
    }

    #[test]
    fn an_item_falls_from_a_destroyed_wall_through_the_water() {
        let (mut sim, _) = sim();
        sim.tick();
        let before = sim.loose_item_position(ORE).expect("ore");
        sim.set_level_runtime(Box::new(Broken));
        for _ in 0..120 {
            sim.tick();
        }
        assert_eq!(sim.level_resource(ORE), Some((0.0, false)));
        assert!(sim.physics().has_item_body(ORE));
        assert_eq!(sim.physics().item_submarine(ORE), None);
        let after = sim.loose_item_position(ORE).expect("ore");
        let fell = before[1] - after[1];
        // Free fall would be 1900 px in 2 s; density 15 in water sinks at a
        // third of it and drag slows it down.
        assert!((50.0..640.0).contains(&fell), "{fell}");
        // The leaf hangs on nothing destructible.
        assert_eq!(sim.level_resource(LEAF), Some((0.0, true)));
    }

    #[test]
    fn a_loose_item_changes_between_the_submarine_and_the_water() {
        let (mut sim, prefabs) = sim();
        let p = prefabs.item("spoon").expect("prefab");
        let place = Place::World {
            position: [10_000.0, 7700.0],
            sub: Some(0),
        };
        let e = spawn_item(sim.world_mut(), p, place).expect("item");
        let id = sim.world().get::<GameId>(e).expect("id").0;
        assert_eq!(sim.physics().item_submarine(id), Some(0));
        // Far below the hull, where something else put it: it belongs to
        // the water (`physics.md` §6.9.3).
        for _ in 0..60 {
            sim.tick();
        }
        assert_eq!(sim.physics().item_submarine(id), None);
        assert!(sim.world().get::<SubIndex>(e).is_none());
        let at = sim.loose_item_position(id).expect("item");
        assert!((at[0] - 10_000.0).abs() < 1.0, "{at:?}");
        assert!((7000.0..7800.0).contains(&at[1]), "{at:?}");
        let t = sim.physics().item_transform(id).expect("body");
        assert!((t.position[1] - at[1]).abs() < 1.5);
    }

    #[test]
    fn the_scanner_shows_clusters_with_ore_until_they_are_gone() {
        let (mut sim, prefabs) = sim();
        sim.set_mineral_clusters(&[vec![LEAF], vec![ORE, LEAF]]);
        let c = sim.mineral_clusters();
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].centre, [1125.0, 2980.0]);
        assert_eq!(c[0].items, [ORE, LEAF]);
        let ore = entity(&sim, ORE);
        let saw = tool(&mut sim, &prefabs, "saw");
        cut(sim.world_mut(), ore, saw, None, 9.0);
        assert_eq!(sim.mineral_clusters()[0].items, [LEAF]);
    }
}

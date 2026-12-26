// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What C# mods ask about the level, submarines, bodies, weapons and orders, and what the player's screen
//! shows (`docs/specs/plugins.md` §7).

use abyssal_sim::sim::components::{ItemRef, LocalRect, Physics};
use abyssal_sim::sim::crew::orders::{Order, OrderTarget};
use abyssal_sim::sim::crew::{CrewState, CurrentOrders};
use abyssal_sim::sim::events::world::EventWorld;
use abyssal_sim::sim::info::{self, SubAccess};
use abyssal_sim::sim::interaction::Interactor;
use abyssal_sim::sim::items::RuntimePrefabs;
use abyssal_sim::sim::level_map::{self, MapCell};
use abyssal_sim::sim::level_triggers;
use abyssal_sim::sim::mod_bodies::{self, Touch};
use abyssal_sim::sim::scripting::{self, Push, Solid, Target};
use abyssal_sim::sim::water::HullState;
use abyssal_sim::sim::weapons::{Weapon, sub_origin};
use abyssal_sim::{EntityId, Simulation};
use bevy_ecs::prelude::{Entity, World};

use super::Plugins;
use super::asked::Given;
use super::wire::{Value, list};
use crate::facts;

/// What the player sees and does: the viewer tells it before each tick. A server has none of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Screen {
    /// The middle of the picture in the world, and how large the world is drawn.
    pub camera: ([f32; 2], f32),
    /// Width and height of the picture.
    pub size: [f32; 2],
    /// Where the mouse is.
    pub mouse: [f32; 2],
    /// Of the left and the right button: just down, held, just up.
    pub buttons: [[bool; 3]; 2],
    /// How far the wheel has turned.
    pub wheel: i32,
    /// The keys that are held, by the numbers Windows gives them.
    pub keys: Vec<u32>,
}

impl Screen {
    /// Where a place of the world is on the screen.
    fn to_screen(&self, at: [f32; 2]) -> [f32; 2] {
        let (middle, zoom) = self.camera;
        [
            (at[0] - middle[0]) * zoom + self.size[0] / 2.0,
            (middle[1] - at[1]) * zoom + self.size[1] / 2.0,
        ]
    }

    /// The place of the world under a point of the screen.
    fn to_world(&self, at: [f32; 2]) -> [f32; 2] {
        let (middle, zoom) = self.camera;
        let zoom = if zoom > 0.0 { zoom } else { 1.0 };
        [
            middle[0] + (at[0] - self.size[0] / 2.0) / zoom,
            middle[1] - (at[1] - self.size[1] / 2.0) / zoom,
        ]
    }
}

/// A sound a mod plays.
#[derive(Debug, Clone, PartialEq)]
pub struct ModSound {
    /// Its file.
    pub file: std::path::PathBuf,
    /// Where in the world.
    pub at: [f32; 2],
    /// How loud.
    pub volume: f32,
    /// How far it is heard (display units).
    pub range: f32,
    /// How fast it plays.
    pub speed: f32,
}

/// What mods want of the viewer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wishes {
    /// How strongly the picture shakes.
    pub shake: f32,
    /// The player's keys do not reach the character this tick.
    pub no_controls: bool,
    /// Sounds.
    pub sounds: Vec<ModSound>,
}

impl Wishes {
    /// What a mod has written into a field of the player's screen: (nothing, which, its value).
    pub(super) fn take(&mut self, change: &Given<'_>) {
        match change.text(1) {
            "shake" => self.shake = self.shake.max(change.number(2)),
            "disable_controls" => self.no_controls = change.get(2).is_true(),
            _ => {}
        }
    }
}

/// An order a mod gives. It waits for the end of the tick.
#[derive(Debug, Clone)]
pub(super) struct GivenOrder {
    to: Option<EntityId>,
    order: Order,
}

fn flags(v: &Given<'_>, i: usize) -> u32 {
    v.get(i)
        .number()
        .map_or(0, |n| (n as i64 & i64::from(u32::MAX)) as u32)
}

/// Whose body is asked for: `body.*` of a limb or an item, `hull.*` of a submarine.
fn solid(world: &World, what: &str, v: &Given<'_>) -> Option<Solid> {
    if what == "hull" {
        return v.index(0).map(Solid::Submarine);
    }
    match v.thing(world, 0)? {
        Target::Limb(e, k) => Some(Solid::Limb(e, usize::from(k))),
        Target::Character(e) => Some(Solid::Limb(e, 0)),
        Target::Hull(_) => None,
        other => Some(Solid::Item(other.entity())),
    }
}

fn state(world: &World, of: Solid, what: &str) -> Option<Value> {
    if let ("there", Solid::Item(e)) = (what, of) {
        return Some(scripting::has_solid(world, e).into());
    }
    let now = scripting::solid(world, of);
    Some(match what {
        "there" => now.is_some().into(),
        "position" => now.map(|s| s.position).into(),
        "velocity" => now.map(|s| s.velocity).into(),
        "rotation" => now.map(|s| s.rotation).into(),
        "spin" => now.map(|s| s.spin).into(),
        "mass" => now.map(|s| s.mass).into(),
        "enabled" => now.is_some_and(|s| s.enabled).into(),
        "size" => {
            let now = now?;
            // A round body has no width.
            let [w, h] = if now.radius > 0.0 { [0.0; 2] } else { now.size };
            list![w, h, now.radius]
        }
        _ => return None,
    })
}

fn cells(of: &[MapCell]) -> Value {
    of.iter()
        .map(|c| {
            let points: Value = { c.sides.iter() }
                .flat_map(|(a, b, _)| [Value::from(*a), Value::from(*b)])
                .collect();
            let open: Value = c.sides.iter().map(|s| Value::from(s.2)).collect();
            list![c.translation, points, open]
        })
        .collect()
}

fn area(of: [f32; 4]) -> Value {
    of.map(Value::from).to_vec().into()
}

fn level(world: &World, what: &str, v: &Given<'_>) -> Option<Value> {
    match what {
        "there" => return Some(scripting::depth(world, 0.0).is_some().into()),
        "depth" => return Some(scripting::depth(world, v.number(0)).unwrap_or(0.0).into()),
        "solid" => {
            let at = v.get(0).point()?;
            return Some(level_map::in_rock(world, at).into());
        }
        "outpost" => return Some(outpost(world, v.get(0).is_true()).into()),
        "walls" | "floor" => {
            let walls = level_map::walls(world).into_iter();
            let walls = walls.filter(|w| what == "walls" || w.sea_floor);
            return Some(
                walls
                    .map(|w| list![w.position, w.rotation, cells(&w.cells)])
                    .collect(),
            );
        }
        _ => {}
    }
    let map = level_map::map(world)?;
    Some(match what {
        "seed" => map.seed.into(),
        "difficulty" => map.difficulty.into(),
        "abyss" => area(map.abyss),
        "point" => match v.text(0) {
            "size" => map.size,
            "start" => map.ends[0],
            "end" => map.ends[1],
            "start_exit" => map.exits[0],
            _ => map.exits[1],
        }
        .into(),
        "cells" => cells(&map.cells),
        "tunnels" => { map.tunnels.into_iter() }
            .map(|t| {
                let nodes: Value = t.nodes.into_iter().map(Value::from).collect();
                list![f64::from(t.kind), nodes, t.min_width, t.parent]
            })
            .collect(),
        "caves" => { map.caves.into_iter() }
            .map(|c| {
                let tunnels: Value = c.tunnels.into_iter().map(Value::from).collect();
                list![area(c.area), c.ends[0], c.ends[1], c.in_abyss, tunnels]
            })
            .collect(),
        "places" => { map.places.into_iter() }
            .map(|p| list![p.position, p.kind as f64, p.valid, p.submarine, p.cave])
            .collect(),
        "objects" => { map.objects.into_iter() }
            .map(|o| {
                let name = level_triggers::object_name(world, o.prefab).unwrap_or_default();
                let [x, y, z] = o.position;
                list![name, [x, y], z, o.rotation, o.scale]
            })
            .collect(),
        _ => return None,
    })
}

/// The outpost at the beginning or the end of the level: the nearest to that end.
fn outpost(world: &World, at_end: bool) -> Option<usize> {
    let map = level_map::map(world)?;
    let kinds = &world.get_resource::<EventWorld>()?.sub_types;
    let away = |sub: usize, end: [f32; 2]| {
        let at = sub_origin(world, sub);
        (at[0] - end[0]).hypot(at[1] - end[1])
    };
    let [mine, other] = [usize::from(at_end), usize::from(!at_end)].map(|i| map.ends[i]);
    { kinds.iter().enumerate() }
        .filter(|(_, kind)| kind.eq_ignore_ascii_case("outpost"))
        .map(|(sub, _)| sub)
        .filter(|&sub| away(sub, mine) < away(sub, other))
        .min_by(|&a, &b| away(a, mine).total_cmp(&away(b, mine)))
}

fn submarine(world: &World, what: &str, v: &Given<'_>) -> Option<Value> {
    let sub = v.index(0)?;
    let scene = &world.get_resource::<Physics>()?.0;
    Some(match what {
        "position" => sub_origin(world, sub).into(),
        "name" => { world.get_resource::<EventWorld>()? }
            .sub_names
            .get(sub)
            .map(String::as_str)
            .into(),
        "type" => {
            let kind = world.get_resource::<EventWorld>()?.sub_types.get(sub)?;
            let kinds = [
                "player",
                "outpost",
                "outpostmodule",
                "wreck",
                "beaconstation",
                "aicontrolled",
                "ruin",
            ];
            { kinds.iter().position(|k| k.eq_ignore_ascii_case(kind)) }
                .unwrap_or(0)
                .into()
        }
        "team" => {
            let access = world.get_resource::<SubAccess>()?;
            (access.0.get(sub)?.team as i32).into()
        }
        "borders" => {
            let b = scene.submarine_borders(sub)?;
            area([b.x, b.y, b.w, b.h].map(|n| n as f32))
        }
        "docked" => { scene.connected_set(sub).into_iter() }
            .filter(|&other| other != sub)
            .map(Value::from)
            .collect(),
        "outline" => {
            let outline = scripting::submarine_outline(world, sub);
            outline.into_iter().map(Value::from).collect()
        }
        _ => return None,
    })
}

/// What the attack of a shot says: (cool-down, damage to walls, how much of its blow a submarine feels).
fn attack(world: &World, shot: Entity) -> Option<Value> {
    let prefabs = world.get_resource::<RuntimePrefabs>()?;
    let prefab = prefabs.0.get(world.get::<ItemRef>(shot)?.prefab)?;
    let shot = { prefab.components.iter() }.find(|c| c.name.eq_ignore_ascii_case("projectile"))?;
    let attack = shot.element.child("attack")?;
    let number = |name: &str, or: f32| {
        { attack.attr(name) }
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(or)
    };
    Some(list![
        number("cooldown", 5.0),
        number("structuredamage", 0.0),
        number("submarineimpactmultiplier", 1.0)
    ])
}

fn orders(world: &World) -> Option<Value> {
    let all = &world.get_resource::<CrewState>()?.prefabs;
    let words = |all: &[String]| -> Value { all.iter().map(|w| Value::from(w.as_str())).collect() };
    Some(
        { all.orders.iter() }
            .map(|o| {
                let category = o.category.map(|c| format!("{c:?}"));
                let of_items: Vec<String> = { o.target_items.iter() }
                    .chain(o.option_target_items.iter().flatten())
                    .cloned()
                    .collect();
                list![
                    o.identifier.as_str(),
                    o.identifier.as_str(),
                    category,
                    words(&o.options),
                    words(&o.options),
                    o.must_set_target,
                    o.hidden,
                    o.traitor_mode_only,
                    o.target_item_type.as_deref(),
                    words(&of_items),
                    0
                ]
            })
            .collect(),
    )
}

fn item_of(world: &World, id: EntityId) -> Option<Value> {
    let e = facts::entity_of(world, id)?;
    Some(if facts::is_character(world, e) {
        Target::Character(e).into()
    } else {
        Target::Item(e).into()
    })
}

fn screen(world: &World, what: &str, v: &Given<'_>) -> Option<Value> {
    let screen = &world.get_resource::<Plugins>()?.screen;
    Some(match what {
        "position" => screen.camera.0.into(),
        "zoom" => screen.camera.1.into(),
        "screen" => screen.to_screen(v.get(0).point()?).into(),
        "world" => screen.to_world(v.get(0).point()?).into(),
        _ => return None,
    })
}

fn look(world: &World, what: &str, v: &Given<'_>) -> Option<Value> {
    if let Some((kind, what)) = what.split_once('.') {
        match kind {
            "body" | "hull" => return state(world, solid(world, kind, v)?, what),
            "level" => return level(world, what, v),
            "submarine" => return submarine(world, what, v),
            "camera" => return screen(world, what, v),
            _ => {}
        }
    }
    let weapon = |e: Entity| world.get::<Weapon>(e);
    Some(match what {
        "submarines" => { world.get_resource::<Physics>()? }
            .0
            .submarine_count()
            .into(),
        "rect" => {
            let e = v.entity(world, 0)?;
            let (rect, sub) = match world.get::<HullState>(e) {
                Some(h) => (h.rect, Some(h.sub)),
                None => (
                    world.get::<LocalRect>(e)?.0,
                    { world.get::<abyssal_sim::sim::SubIndex>(e) }.map(|s| s.0),
                ),
            };
            let by = { sub.filter(|_| v.get(1).is_true()) }
                .map_or([0.0; 2], |sub| sub_origin(world, sub));
            area([
                rect.x as f32 + by[0],
                rect.y as f32 + by[1],
                rect.w as f32,
                rect.h as f32,
            ])
        }
        "own.get" => state(world, Solid::Own(v.index(0)? as u32), v.text(1))?,
        "projectile.attack" => attack(world, v.entity(world, 0)?)?,
        "projectile.hitscan" => {
            let weapon = weapon(v.entity(world, 0)?)?;
            weapon.defs.defs.projectile.as_ref()?.hitscan.into()
        }
        "projectile.sub" => {
            let shot = weapon(v.entity(world, 0)?)?.projectile.as_ref()?;
            shot.launch.and_then(|(_, sub)| sub).into()
        }
        "turret.rotation" => {
            let weapon = weapon(v.entity(world, 0)?)?;
            weapon.turret.as_ref()?.rotation.into()
        }
        "turret.user" => {
            let weapon = weapon(v.entity(world, 0)?)?;
            weapon.turret.as_ref()?.user.map(Target::Character).into()
        }
        "character.selected" => {
            let hands = world.get::<Interactor>(v.entity(world, 0)?)?;
            hands.selected.map(Target::Item).into()
        }
        "orders" => orders(world)?,
        "character.orders" => {
            let orders = &world.get::<CurrentOrders>(v.entity(world, 0)?)?.0;
            { orders.iter() }
                .map(|o| {
                    let target = o.target_entity().and_then(|id| item_of(world, id));
                    let giver = o.giver.and_then(|id| item_of(world, id));
                    list![
                        o.identifier(),
                        o.option.as_str(),
                        target,
                        giver,
                        o.manual_priority
                    ]
                })
                .collect()
        }
        "job.name" => {
            let info = info::info_of(world, v.entity(world, 0)?)?;
            info.job.as_ref().map(|j| j.identifier()).into()
        }
        "input" => {
            let s = &world.get_resource::<Plugins>()?.screen;
            let [[ld, lh, lu], [rd, rh, ru]] = s.buttons;
            let keys: Value = s.keys.iter().map(|&k| Value::from(f64::from(k))).collect();
            list![s.mouse, ld, lh, lu, rd, rh, ru, s.wheel, keys]
        }
        _ => return None,
    })
}

/// Moves a body as C# says it.
fn push(world: &mut World, of: Solid, what: &str, v: &Given<'_>, first: usize) -> bool {
    let point = v.get(first).point();
    let how = match (what, point) {
        ("set_velocity" | "velocity", Some(to)) => Push::Velocity(to),
        ("place" | "transform", Some(to)) => Push::Place(to, v.number(first + 1)),
        ("impulse", Some(by)) => Push::Impulse(by),
        ("force", Some(by)) => Push::Force(by),
        ("spin", _) => Push::Spin(v.number(first)),
        ("rotation", _) => {
            let Some(now) = scripting::solid(world, of) else {
                return false;
            };
            Push::Place(now.position, v.number(first))
        }
        _ => return false,
    };
    scripting::push(world, of, how)
}

/// Answers a question, or does what is wanted. `None`: it is none of these.
pub(super) fn answer(world: &mut World, what: &str, v: &Given<'_>) -> Option<Value> {
    let done = Some(Value::Nothing);
    let own = v.index(0).map(|n| n as u32);
    match what {
        "own.new" => {
            let at = v.get(0).point().unwrap_or_default();
            let kind = v.index(2).unwrap_or(0).min(2) as u8;
            mod_bodies::create(world, at, v.number(1), kind).map(Value::from)
        }
        "own.shape" => {
            let corners: Vec<[f32; 2]> = v.get(2).list().iter().filter_map(Value::point).collect();
            let filter = (flags(v, 4), flags(v, 5));
            let shape = v.number(1) as i32;
            mod_bodies::add_shape(world, own?, shape, &corners, v.number(3), filter);
            done
        }
        "own.filter" => {
            let filter = (flags(v, 2), flags(v, 3));
            mod_bodies::set_filter(world, own?, v.number(1) as i32, filter);
            done
        }
        "own.unshape" => {
            mod_bodies::remove_shape(world, own?, v.number(1) as i32);
            done
        }
        "own.remove" => {
            mod_bodies::remove(world, own?);
            done
        }
        "own.set" => {
            push(world, Solid::Own(own?), v.text(1), v, 2);
            done
        }
        "body.stop" | "hull.stop" => {
            let of = solid(world, &what[..4], v)?;
            if let Solid::Limb(e, k) = of {
                scripting::place_limb(world, e, k, None);
            } else {
                scripting::push(world, of, Push::Velocity([0.0; 2]));
                scripting::push(world, of, Push::Spin(0.0));
            }
            done
        }
        "body.set_velocity" | "body.place" | "body.impulse" | "body.force"
        | "hull.set_velocity" | "hull.place" | "hull.impulse" | "hull.force" => {
            let (kind, what) = what.split_once('.')?;
            let of = solid(world, kind, v)?;
            Some(push(world, of, what, v, 1).into())
        }
        "submarine.place" => {
            let (sub, to) = (v.index(0)?, v.get(1).point()?);
            let from = sub_origin(world, sub);
            let by = [to[0] - from[0], to[1] - from[1]];
            let mut physics = world.get_resource_mut::<Physics>()?;
            if to.iter().all(|n| n.is_finite()) {
                // Those that are docked to it come with it.
                for sub in physics.0.connected_set(sub) {
                    if physics.0.submarine_dynamic(sub) {
                        physics.0.move_submarine(sub, by);
                    }
                }
            }
            done
        }
        "character.select" => {
            let (who, item) = (v.id(world, 0)?, v.id(world, 1));
            world
                .get_resource_mut::<Plugins>()?
                .selects
                .push((who, item));
            done
        }
        "order.give" => {
            let prefabs = world.get_resource::<CrewState>()?.prefabs.clone();
            let prefab =
                { prefabs.orders.iter() }.find(|o| o.identifier.eq_ignore_ascii_case(v.text(1)))?;
            let mut order = Order::new(prefab.clone());
            v.text(2).clone_into(&mut order.option);
            if let Some(target) = v.id(world, 3) {
                order.target = OrderTarget::Entity(target);
            }
            order.giver = v.id(world, 4);
            if v.number(5) >= 1.0 {
                order.manual_priority = v.number(5) as i32;
            }
            let given = GivenOrder {
                to: v.id(world, 0),
                order,
            };
            world.get_resource_mut::<Plugins>()?.orders.push(given);
            done
        }
        "sound.play" => {
            let sound = ModSound {
                file: v.text(0).into(),
                at: v.get(1).point()?,
                volume: v.number(2),
                range: v.number(3),
                speed: v.number(4),
            };
            let wishes = &mut world.get_resource_mut::<Plugins>()?.wishes;
            // Nobody may be fetching them.
            if wishes.sounds.len() < 256 {
                wishes.sounds.push(sound);
            }
            done
        }
        _ => look(world, what, v),
    }
}

/// The values C# gets when something touches a body of a mod.
pub(super) fn touched(world: &World, touch: &Touch) -> Vec<Value> {
    let other = match scripting::owner(world, touch.other) {
        Some(Solid::Item(e)) => Target::Item(e).into(),
        Some(Solid::Limb(e, k)) => {
            u16::try_from(k).map_or(Value::Nothing, |k| Target::Limb(e, k).into())
        }
        Some(Solid::Submarine(i)) => i.into(),
        _ => Value::Nothing,
    };
    vec![
        touch.body.into(),
        touch.shape.into(),
        touch.begins.into(),
        other,
        touch.at.into(),
        touch.normal.into(),
    ]
}

/// Gives the orders mods have given in this tick, and lets characters take hold of what they were told to.
pub fn carry_out(sim: &mut Simulation) {
    let Some(mut plugins) = sim.world_mut().get_resource_mut::<Plugins>() else {
        return;
    };
    let orders = std::mem::take(&mut plugins.orders);
    let selects = std::mem::take(&mut plugins.selects);
    for (who, item) in selects {
        sim.select_item(who, item);
    }
    for GivenOrder { to, order } in orders {
        sim.net_order(to, order);
    }
}

/// Tells the mods what the player sees and does.
pub fn tell_screen(world: &mut World, screen: Screen) {
    if let Some(mut plugins) = world.get_resource_mut::<Plugins>() {
        plugins.screen = screen;
    }
}

/// What the mods want of the viewer since the last time.
pub fn take_wishes(world: &mut World) -> Wishes {
    { world.get_resource_mut::<Plugins>() }
        .map(|mut p| std::mem::take(&mut p.wishes))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_and_the_world_lie_over_each_other() {
        let screen = Screen {
            camera: ([1000.0, -500.0], 0.5),
            size: [800.0, 600.0],
            ..Screen::default()
        };
        assert_eq!(screen.to_screen([1000.0, -500.0]), [400.0, 300.0]);
        // Up in the world is up on the screen.
        assert_eq!(screen.to_screen([1000.0, -400.0]), [400.0, 250.0]);
        assert_eq!(screen.to_world([400.0, 250.0]), [1000.0, -400.0]);
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The tool that links cabinets with the machines beside them
//! (`LinkToolComponent`, Home & Harbor).
//!
//! Rules: `docs/specs/home-harbor/08-devices.md` §9.

use abyssal_content::prefabs::ItemPrefab;
use abyssal_xml::Element;
use bevy_ecs::prelude::{Component, Entity, World};

use super::gid;
use crate::EntityId;
use crate::sim::ai::conduct::sub_team;
use crate::sim::ai::items;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::info::team_of;
use crate::sim::interaction::{Interactor, ItemInteract};
use crate::sim::items::RuntimePrefabs;
use crate::sim::net::{NetAction, actions};
use crate::sim::{EntityIndex, EntityOrder, ItemRef, LocalRect, Simulation, SubIndex};

/// Things that can be linked, by identifier or tag.
#[derive(Debug, Clone, PartialEq)]
struct Pair {
    sides: [Vec<String>; 2],
    /// Their windows open together.
    together: bool,
    /// So many links each of them can have.
    most: usize,
}

/// What a tool can do.
#[derive(Debug, Clone, PartialEq)]
struct Tool {
    reach: f32,
    any_team: bool,
    pairs: Vec<Pair>,
}

/// The links of the item were changed in the round.
#[derive(Component, Debug, Clone, Copy)]
struct Relinked;

/// Why two things cannot be linked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkRefusal {
    /// The submarine or outpost is somebody else's.
    Foreign,
    /// They do not belong together.
    Unfit,
    /// Too far from each other.
    TooFar,
    /// This one has as many as can be.
    Full(EntityId, usize),
}

/// Something the tool shows while it is in hand.
#[derive(Debug, Clone, PartialEq)]
pub struct Linkable {
    /// The item.
    pub item: EntityId,
    /// Its centre (world px).
    pub at: [f32; 2],
    /// Where it is (world px): left, bottom, right, top.
    pub rect: [f32; 4],
    /// What it is linked with.
    pub links: Vec<(EntityId, [f32; 2])>,
}

impl Tool {
    fn read(el: &Element) -> Self {
        let names = |e: &Element, name: &str| -> Vec<String> {
            let all = e.attr(name).unwrap_or_default().split([',', ';']);
            all.map(str::trim)
                .filter(|x| !x.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let number = |e: &Element, name: &str, d: f32| super::f32_attr(e, None, name, d);
        Self {
            reach: number(el, "linkmaximumdistance", 1000.0),
            any_team: super::bool_attr(el, None, "allowlinkingdifferentteam", false),
            pairs: { el.children_named("validlink") }
                .map(|e| Pair {
                    sides: [names(e, "first"), names(e, "second")],
                    together: super::bool_attr(e, None, "displaysidebyside", false),
                    most: number(e, "maxlinks", 3.0).max(0.0) as usize,
                })
                .collect(),
        }
    }

    fn of(prefab: &ItemPrefab) -> Option<Self> {
        let mut all = prefab.components.iter();
        let c = all.find(|c| c.name.eq_ignore_ascii_case("linktoolcomponent"))?;
        Some(Self::read(&c.element))
    }
}

fn is_one_of(world: &World, e: Entity, names: &[String]) -> bool {
    names.iter().any(|n| items::matches(world, e, n))
}

impl Pair {
    /// Whether it links these two, in either order; only one given: whether
    /// it can link it with anything.
    fn fits(&self, world: &World, a: Entity, b: Option<Entity>) -> bool {
        let side = |e, k: usize| is_one_of(world, e, &self.sides[k]);
        match b {
            Some(b) => (side(a, 0) && side(b, 1)) || (side(a, 1) && side(b, 0)),
            None => side(a, 0) || side(a, 1),
        }
    }
}

/// The tool in the hands of a character.
fn in_hands(world: &World, who: Entity) -> Option<Tool> {
    let prefabs = world.get_resource::<RuntimePrefabs>()?;
    let tool = |e: Entity| Tool::of(prefabs.0.get(world.get::<ItemRef>(e)?.prefab)?);
    items::held(world, who).into_iter().find_map(tool)
}

/// An item is linked with one more, or no longer with those that are gone.
pub(crate) fn relink(world: &mut World, e: Entity, more: Option<Entity>) {
    let Some(old) = world.get::<ItemInteract>(e).map(|i| i.links.clone()) else {
        return;
    };
    let mut new = old;
    let is_one = |l: Entity| super::singularity::strength(world, l).is_some();
    new.retain(|&l| world.get::<ItemRef>(l).is_some() && !is_one(l));
    new.extend(more);
    if let Some(mut i) = world.get_mut::<ItemInteract>(e) {
        i.links = new;
    }
    world.entity_mut(e).insert(Relinked);
}

fn links(world: &World, e: Entity) -> &[Entity] {
    world.get::<ItemInteract>(e).map_or(&[], |i| &i.links)
}

/// What linking or unlinking two items is for the network.
fn link_action(world: &World, who: Entity, a: Entity, b: Entity) -> Option<NetAction> {
    Some(NetAction::Link {
        first: gid(world, a)?,
        second: gid(world, b)?,
        unlink: links(world, a).contains(&b),
        user: gid(world, who)?,
    })
}

/// Whether the tool of `who` can link these two now, or unlink them: whether they are linked, and
/// whether linked ones are shown side by side.
fn check(world: &World, who: Entity, a: Entity, b: Entity) -> Result<(bool, bool), LinkRefusal> {
    let Some(tool) = in_hands(world, who) else {
        return Err(LinkRefusal::Unfit);
    };
    let foreign = |e: Entity| {
        let sub = world.get::<SubIndex>(e).map(|s| s.0);
        sub.map(|s| sub_team(world, s)) != Some(team_of(world, who))
    };
    if !tool.any_team && (foreign(a) || foreign(b)) {
        return Err(LinkRefusal::Foreign);
    }
    let pair = tool.pairs.iter().find(|p| p.fits(world, a, Some(b)));
    let pair = pair.ok_or(LinkRefusal::Unfit)?;
    let at = |e| items::world_pos(world, e).unwrap_or_default();
    let (pa, pb) = (at(a), at(b));
    if (pa[0] - pb[0]).hypot(pa[1] - pb[1]) > tool.reach {
        return Err(LinkRefusal::TooFar);
    }
    let linked = links(world, a).contains(&b);
    if !linked {
        for e in [a, b] {
            if links(world, e).len() >= pair.most {
                let id = gid(world, e).unwrap_or(EntityId(0));
                return Err(LinkRefusal::Full(id, pair.most));
            }
        }
    }
    Ok((linked, pair.together))
}

/// Links or unlinks two items; `Ok(true)`: they were linked.
fn link(world: &mut World, who: Entity, a: Entity, b: Entity) -> Result<bool, LinkRefusal> {
    let (linked, together) = check(world, who, a, b)?;
    set_link(world, a, b, !linked, together);
    Ok(!linked)
}

/// Links two items, or unlinks them, whoever does it.
pub(crate) fn set_link(world: &mut World, a: Entity, b: Entity, linked: bool, together: bool) {
    for (e, other) in [(a, b), (b, a)] {
        if let Some(mut i) = world.get_mut::<ItemInteract>(e) {
            i.links.retain(|x| *x != other);
            if linked {
                i.links.push(other);
                i.display_side_by_side |= together;
            }
        }
        world.entity_mut(e).insert(Relinked);
    }
}

impl Simulation {
    /// What the link tool in the hands of `who` can link in their
    /// submarine; `None` without the tool.
    pub fn linkable_items(&self, who: EntityId) -> Option<Vec<Linkable>> {
        let world = self.world();
        let me = world.resource::<EntityIndex>().get(who)?;
        let tool = in_hands(world, me)?;
        let sub = world.get::<Ragdoll>(me)?.sub?;
        if !tool.any_team && sub_team(world, sub) != team_of(world, me) {
            return Some(Vec::new());
        }
        let one = |e: Entity| {
            let here = world.get::<SubIndex>(e).is_some_and(|s| s.0 == sub);
            if !here || !tool.pairs.iter().any(|p| p.fits(world, e, None)) {
                return None;
            }
            let at = items::world_pos(world, e)?;
            let r = world.get::<LocalRect>(e)?.0;
            let half = [r.w as f32 / 2.0, r.h as f32 / 2.0];
            let other = |&l: &Entity| Some((gid(world, l)?, items::world_pos(world, l)?));
            Some(Linkable {
                item: gid(world, e)?,
                at,
                rect: [
                    at[0] - half[0],
                    at[1] - half[1],
                    at[0] + half[0],
                    at[1] + half[1],
                ],
                links: links(world, e).iter().filter_map(other).collect(),
            })
        };
        let all = &world.resource::<EntityOrder>().items;
        Some(all.iter().filter_map(|&e| one(e)).collect())
    }

    /// The tool in the hands of `who` could link these two.
    pub fn can_link(&self, who: EntityId, a: EntityId, b: EntityId) -> bool {
        let world = self.world();
        let of = |id| world.resource::<EntityIndex>().get(id);
        let (Some(who), Some(a), Some(b)) = (of(who), of(a), of(b)) else {
            return false;
        };
        let tool = in_hands(world, who);
        tool.is_some_and(|t| t.pairs.iter().any(|p| p.fits(world, a, Some(b))))
    }

    /// Links two items, or unlinks them if they are linked. `Ok(true)`: they
    /// are linked now.
    pub fn link_items(
        &mut self,
        who: EntityId,
        a: EntityId,
        b: EntityId,
    ) -> Result<bool, LinkRefusal> {
        let of = |id| self.world().resource::<EntityIndex>().get(id);
        let (Some(who), Some(a), Some(b)) = (of(who), of(a), of(b)) else {
            return Err(LinkRefusal::Unfit);
        };
        let asked = link_action(self.world(), who, a, b);
        if actions::asks(self.world()) {
            // Refused here at once if it cannot be.
            check(self.world(), who, a, b)?;
            if let Some(asked) = asked {
                actions::note(self.world_mut(), asked);
            }
            return Ok(!links(self.world(), a).contains(&b));
        }
        let linked = link(self.world_mut(), who, a, b)?;
        if actions::tells(self.world())
            && let Some(news) = asked
        {
            actions::note(self.world_mut(), news);
        }
        Ok(linked)
    }

    /// Whether `who` aims and presses the button now, and where to (world
    /// px).
    pub fn aims_and_shoots(&self, who: EntityId) -> (bool, Option<[f32; 2]>) {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(who);
        let input = e.and_then(|e| world.get::<Interactor>(e)).map(|i| &i.input);
        let cursor = e.and_then(|e| world.get::<Character>(e)?.cursor);
        (input.is_some_and(|i| i.aim.held && i.shoot.held), cursor)
    }

    /// What an item is linked with, if that was changed in the round, and
    /// whether their windows open together.
    pub fn changed_links(&self, item: EntityId) -> Option<(Vec<EntityId>, bool)> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(item)?;
        world.get::<Relinked>(e)?;
        let i = world.get::<ItemInteract>(e)?;
        let ids = i.links.iter().filter_map(|&l| gid(world, l)).collect();
        Some((ids, i.display_side_by_side))
    }
}

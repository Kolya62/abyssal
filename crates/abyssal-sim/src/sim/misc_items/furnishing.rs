// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Furnishing one's own outpost (Home & Harbor): the catalogs in the
//! players' hands and the blueprints of what they bought there.
//!
//! Rules: `docs/specs/home-harbor/11-catalogs.md` §1, §2. How a blueprint is
//! put up: `weapons/hold/attach.rs`.

use std::sync::Arc;

use abyssal_content::home_harbor::catalogs::{
    Blueprint as BlueprintDef, FurnishingCatalog, Limits, Offer, PlacingRules,
};
use abyssal_content::prefabs::ItemPrefab;
use abyssal_content::prefabs::weapons::AttachDef;
use abyssal_core::collections::HashMap;
use abyssal_xml::Element;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::{MiscEvent, MiscKind, MiscParts, STEP, attr, bool_attr, event, f32_attr, gid};
use crate::EntityId;
use crate::sim::ai::items;
use crate::sim::effects::{PropBags, Target, Value};
use crate::sim::hud::{ProgressKey, ProgressRequest, request_progress};
use crate::sim::interaction::{Interactor, ItemInteract};
use crate::sim::inventory::{Inventories, Owner, Placements};
use crate::sim::items::RuntimePrefabs;
use crate::sim::weapons::spawn::{self, Place};
use crate::sim::{EntityIndex, EntityOrder, ItemRef, LocalRect, Simulation, SubIndex};

/// What was put up from a catalog and can be taken back.
pub(crate) const TAKEN_BACK: &str = "detachable";
/// How long that takes (s).
const WORK: f32 = 5.0;

/// The catalogs, the modules of the rooms and the level.
#[derive(Resource, Debug, Default)]
pub(crate) struct Furnishing {
    /// By item prefab.
    catalogs: HashMap<usize, Arc<FurnishingCatalog>>,
    /// Which module a room of an outpost belongs to; a hallway counts as one
    /// of its own.
    pub modules: HashMap<Entity, usize>,
    /// In a campaign: the seed of the level, and whether it is an outpost's.
    level: Option<(String, bool)>,
    /// Something was put up or taken away.
    changed: bool,
}

/// A catalog in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct Catalog {
    /// The seed of the level it appeared in.
    pub seed: String,
    /// What somebody takes back with it, who, and how long it still takes.
    work: Option<(Entity, Entity, f32)>,
}

impl Catalog {
    /// From its saved element.
    pub(crate) fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        let seed = attr(prefab, saved, "originallevelseed").unwrap_or_default();
        Self {
            seed: seed.to_owned(),
            work: None,
        }
    }
}

/// A blueprint: an item that becomes another one when it is put up.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Blueprint {
    /// The item it is for: prefab and identifier.
    pub places: (usize, String),
    /// How that may be put up.
    pub rules: PlacingRules,
    /// Also in submarines of other teams.
    pub anywhere: bool,
    /// It was up before: its usual contents do not come again.
    pub before: bool,
    /// How far back it will be.
    pub depth: f32,
    /// It will be mirrored.
    pub mirrored: bool,
}

impl Blueprint {
    /// The rules of attaching for it.
    pub(crate) fn attach(&self, own: &AttachDef) -> AttachDef {
        let r = &self.rules;
        AttachDef {
            attachable: true,
            reattachable: true,
            attached_by_default: false,
            attaches_to_floor: r.on_floor,
            max_per_sub: r.most.submarine,
            max_per_hull: r.most.hull,
            max_per_outpost_module: r.most.module,
            max_per_outpost: r.most.outpost,
            allow_inside_doors: r.in_doorways,
            allow_in_other_teams_subs: self.anywhere,
            disallow_over_tags: r.not_over.clone(),
            disallow_over_size: [0.0; 2],
            depth_editing: r.depth_editing,
            flipping: r.flipping,
            min_sprite_depth: r.depths[0],
            max_sprite_depth: r.depths[1],
            attach_as: self.places.1.to_lowercase(),
            attach_tags: vec![TAKEN_BACK.to_owned()],
            ..own.clone()
        }
    }
}

fn prefab_of(world: &World, e: Entity) -> Option<&Arc<ItemPrefab>> {
    let k = world.get::<ItemRef>(e)?.prefab;
    world.get_resource::<RuntimePrefabs>()?.0.get(k)
}

fn find(world: &World, identifier: &str) -> Option<usize> {
    let all = &world.get_resource::<RuntimePrefabs>()?.0;
    all.iter()
        .position(|p| p.identifier.eq_ignore_ascii_case(identifier))
}

/// Reads the catalogs, and what the loaded blueprints are for.
pub(crate) fn build(world: &mut World, records: &crate::World) {
    let mut found = Furnishing::default();
    if let Some(p) = world.get_resource::<RuntimePrefabs>() {
        let all: Vec<&ItemPrefab> = p.0.iter().map(|p| &**p).collect();
        for (k, p) in all.iter().enumerate() {
            if let Some(c) = FurnishingCatalog::read(p, &all) {
                found.catalogs.insert(k, Arc::new(c));
            }
        }
    }
    world.insert_resource(found);
    let all = records.submarines.iter().flat_map(|s| s.entities.iter());
    for e in all {
        let crate::EntityKind::Item(item) = &e.kind else {
            continue;
        };
        if let Some(entity) = world.resource::<EntityIndex>().get(e.id) {
            item_loaded(world, entity, item);
        }
    }
}

/// A blueprint gets its rules: those of its catalog, or its own saved ones.
pub(crate) fn item_loaded(world: &mut World, e: Entity, item: &crate::entities::Item) {
    let prefabs = world.get_resource::<RuntimePrefabs>();
    let Some(prefab) = prefabs.and_then(|p| p.0.get(item.prefab)).cloned() else {
        return;
    };
    let Some(def) = BlueprintDef::read(&prefab) else {
        return;
    };
    if !world.contains_resource::<Furnishing>() {
        return;
    }
    let el = &prefab.components[def.component].element;
    let saved = item.components.get(def.component).and_then(Option::as_ref);
    let identifier = attr(el, saved, "itemtoplaceidentifier").unwrap_or_default();
    let Some(places) = find(world, identifier) else {
        if !identifier.is_empty() {
            tracing::warn!("a blueprint of {identifier:?}, which does not exist");
        }
        return;
    };
    let catalog = find(world, &def.catalog);
    let known = catalog.and_then(|k| world.resource::<Furnishing>().catalogs.get(&k));
    let rules = known.and_then(|c| Some(c.offer(identifier)?.rules.clone()));
    let rules = rules.unwrap_or_else(|| saved_rules(el, saved));
    let before = bool_attr(el, saved, "wasattachedbefore", false);
    prepare(world, e, places, rules, def.anywhere, before);
}

/// The rules in the attributes of a blueprint.
fn saved_rules(el: &Element, saved: Option<&Element>) -> PlacingRules {
    let most = |name: &str| f32_attr(el, saved, name, -1.0) as i32;
    let flag = |name: &str, d: bool| bool_attr(el, saved, name, d);
    let depth = f32_attr(el, saved, "defaultspritedepth", -1.0);
    let over = attr(el, saved, "disallowattachingovertags").unwrap_or_default();
    PlacingRules {
        most: Limits {
            outpost: most("maxperoutpost"),
            submarine: most("maxpersubmarine"),
            module: most("maxpermodule"),
            hull: most("maxperhull"),
        },
        on_floor: flag("attachestofloor", false),
        in_doorways: flag("allowattachinsidedoors", false),
        depth_editing: flag("allowingamespritedepthediting", true),
        flipping: flag("allowingameflipping", true),
        depths: [
            f32_attr(el, saved, "minspritedepth", 0.6),
            f32_attr(el, saved, "maxspritedepth", 0.9),
        ],
        depth: (depth >= 0.0).then_some(depth),
        not_over: abyssal_xml::values::identifier_list(over)
            .map(str::to_lowercase)
            .collect(),
    }
}

/// Makes a blueprint of an item for `places`.
fn prepare(
    world: &mut World,
    e: Entity,
    places: usize,
    rules: PlacingRules,
    anywhere: bool,
    before: bool,
) {
    let prefabs = world.get_resource::<RuntimePrefabs>();
    let Some(p) = prefabs.and_then(|p| p.0.get(places)).cloned() else {
        return;
    };
    let own = p.sprite.as_ref().map_or(0.8, |s| s.depth);
    let [near, far] = rules.depths;
    let depth = rules.depth.unwrap_or(own);
    let depth = if rules.depth_editing {
        depth.clamp(near, far.max(near))
    } else {
        depth
    };
    let size = p.size.map(|v| ((v * p.scale) as i32).max(1));
    // It takes the size of what it is for: the place is looked for with it.
    if let Some(mut r) = world.get_mut::<LocalRect>(e) {
        (r.0.w, r.0.h) = (size[0], size[1]);
    }
    world.entity_mut(e).insert(Blueprint {
        places: (places, p.identifier.clone()),
        rules,
        anywhere,
        before,
        depth,
        mirrored: false,
    });
}

/// What it saves (`ItemCatalogBlueprint`).
pub(crate) fn saved_attributes(world: &World, e: Entity) -> Vec<(&'static str, String)> {
    let Some(b) = world.get::<Blueprint>(e) else {
        return Vec::new();
    };
    let r = &b.rules;
    let flag = |v: bool| if v { "True" } else { "False" }.to_owned();
    let number = crate::sim::signals::text::float_text;
    vec![
        ("ItemToPlaceIdentifier", b.places.1.clone()),
        ("MaxPerOutpost", r.most.outpost.to_string()),
        ("MaxPerSubmarine", r.most.submarine.to_string()),
        ("MaxPerModule", r.most.module.to_string()),
        ("MaxPerHull", r.most.hull.to_string()),
        ("AttachesToFloor", flag(r.on_floor)),
        ("AllowAttachInsideDoors", flag(r.in_doorways)),
        ("AllowInGameSpriteDepthEditing", flag(r.depth_editing)),
        ("AllowInGameFlipping", flag(r.flipping)),
        ("MinSpriteDepth", number(r.depths[0])),
        ("MaxSpriteDepth", number(r.depths[1])),
        ("DefaultSpriteDepth", number(r.depth.unwrap_or(-1.0))),
        ("DisallowAttachingOverTags", r.not_over.join(",")),
        ("WasAttachedBefore", flag(b.before)),
    ]
}

/// The catalog that `who` has in hand: the item and what it offers.
fn in_hands(world: &World, who: Entity) -> Option<(Entity, Arc<FurnishingCatalog>)> {
    let known = world.get_resource::<Furnishing>()?;
    if known.catalogs.is_empty() {
        return None;
    }
    items::held(world, who).into_iter().find_map(|e| {
        let k = world.get::<ItemRef>(e)?.prefab;
        Some((e, Arc::clone(known.catalogs.get(&k)?)))
    })
}

fn is_taken_back(world: &World, c: &FurnishingCatalog, e: Entity) -> bool {
    items::has_tag(world, e, TAKEN_BACK)
        && prefab_of(world, e).is_some_and(|p| c.offer(&p.identifier).is_some())
}

/// `who` has a catalog in hand with which this can be taken back, however
/// little there is to do with it otherwise.
pub(crate) fn can_take_back(world: &World, who: Entity, e: Entity) -> bool {
    in_hands(world, who).is_some_and(|(_, c)| is_taken_back(world, &c, e))
}

/// The message of a catalog for what it can take back.
pub(crate) fn message(world: &World, who: Entity, e: Entity) -> Option<(usize, String)> {
    let (item, c) = in_hands(world, who)?;
    // What can be taken off by hand tells so itself.
    let by_hand =
        crate::sim::weapons::hold::holdable_def(world, e).is_some_and(|d| d.attach.attachable);
    if by_hand || !is_taken_back(world, &c, e) {
        return None;
    }
    let el = &prefab_of(world, item)?.components.get(c.component)?.element;
    Some((c.component, el.attr("msg")?.to_owned()))
}

/// Somebody uses a catalog on what they look at.
pub(crate) fn use_catalog(world: &mut World, item: Entity, index: usize, user: Option<Entity>) {
    let Some(user) = user else { return };
    let focus = world.get::<Interactor>(user).and_then(|i| i.focused_item);
    let Some((_, c)) = in_hands(world, user) else {
        return;
    };
    let Some(target) = focus.filter(|t| world.get::<ItemRef>(*t).is_some()) else {
        return;
    };
    if with(world, item, index, |c| c.work.is_some()) != Some(false) {
        return;
    }
    if !is_taken_back(world, &c, target) {
        if let Some(user) = gid(world, user) {
            event(world, MiscEvent::CannotTakeBack { user });
        }
        return;
    }
    with(world, item, index, |c| c.work = Some((target, user, WORK)));
}

fn with<R>(
    world: &mut World,
    e: Entity,
    index: usize,
    f: impl FnOnce(&mut Catalog) -> R,
) -> Option<R> {
    let mut parts = world.get_mut::<MiscParts>(e)?;
    match &mut parts.0.get_mut(index)?.kind {
        MiscKind::Catalog(c) => Some(f(c)),
        _ => None,
    }
}

/// One tick of a catalog.
pub(crate) fn update(world: &mut World, e: Entity, index: usize) {
    let client = crate::sim::net::is_client(world);
    if !client && vanishes(world, e, index) {
        spawn::remove_item(world, e);
        return;
    }
    let Some(Some((target, user, left))) = with(world, e, index, |c| c.work) else {
        return;
    };
    let looks = |i: &Interactor| {
        !i.input.aim.held && i.selected != Some(target) && i.focused_item == Some(target)
    };
    // What other players look at a client does not know: the server says when they stop.
    let other = client && !is_own_character(world, user);
    let goes_on = world.get::<ItemRef>(target).is_some()
        && (other
            || in_hands(world, user).is_some_and(|(i, _)| i == e)
                && world.get::<Interactor>(user).is_some_and(looks));
    if !goes_on {
        with(world, e, index, |c| c.work = None);
        return;
    }
    let left = left - STEP;
    if let (Some(who), Some(key), Some(at)) = (
        gid(world, user),
        gid(world, e),
        items::world_pos(world, target),
    ) {
        let mut bar = ProgressRequest::new(who, ProgressKey::Entity(key), at, left / WORK);
        bar.text = Some("progressbar.deattaching".to_owned());
        request_progress(world, bar);
    }
    if left > 0.0 {
        with(world, e, index, |c| c.work = Some((target, user, left)));
        return;
    }
    with(world, e, index, |c| c.work = None);
    if client {
        // The server gives the blueprint.
        return;
    }
    take_back(world, user, target);
}

fn is_own_character(world: &World, who: Entity) -> bool {
    let crew = world.get_resource::<crate::sim::crew::CrewState>();
    crew.is_some_and(|c| c.controlled.is_some() && c.controlled == gid(world, who))
}

/// In a campaign a catalog is only there for the outpost it was made in.
fn vanishes(world: &mut World, e: Entity, index: usize) -> bool {
    let Some((seed, outpost)) = world.resource::<Furnishing>().level.clone() else {
        return false;
    };
    let kind = world.get::<ItemRef>(e).map(|r| r.prefab);
    let Some(rules) =
        kind.and_then(|k| Some(world.resource::<Furnishing>().catalogs.get(&k)?.vanishes))
    else {
        return false;
    };
    let made = with(world, e, index, |c| {
        if c.seed.is_empty() {
            c.seed.clone_from(&seed);
        }
        c.seed.clone()
    });
    let carried = gid(world, e).is_some_and(|id| {
        let store = world.get_resource::<Inventories>();
        let inside = store.and_then(|s| s.get(s.parent(id)?));
        inside.is_some_and(|i| matches!(i.owner, Owner::Character(_)))
    });
    (rules[0] && !(carried && outpost)) || (rules[1] && made.is_some_and(|m| m != seed))
}

/// Something from a catalog goes away and is a blueprint again.
fn take_back(world: &mut World, user: Entity, target: Entity) {
    let Some((_, c)) = in_hands(world, user) else {
        return;
    };
    let offer = prefab_of(world, target).and_then(|p| c.offer(&p.identifier));
    let Some(offer) = offer.cloned() else { return };
    for i in items::contained(world, target) {
        items::drop_item(world, user, i);
    }
    spawn::remove_item(world, target);
    world.resource_mut::<Furnishing>().changed = true;
    give(world, user, &c, &offer, true);
}

/// A blueprint for something the catalog offers, in the inventory of
/// `who`, or at their feet when that is full.
fn give(
    world: &mut World,
    who: Entity,
    catalog: &FurnishingCatalog,
    offer: &Offer,
    before: bool,
) -> Option<Entity> {
    let kind = find(world, &offer.blueprint).or_else(|| find(world, &catalog.blueprint));
    let (Some(kind), Some(places), Some(id)) = (kind, find(world, &offer.item), gid(world, who))
    else {
        tracing::error!("no blueprint for {:?}", offer.item);
        return None;
    };
    let ready = |world: &mut World, e: Entity| {
        prepare(world, e, places, offer.rules.clone(), false, before);
    };
    let new = spawn::spawn_prepared(world, kind, Place::Character(id), ready);
    new.or_else(|| {
        let position = items::world_pos(world, who)
            .or_else(|| crate::sim::effects::target::character_world_position(world, who))?;
        let sub = world.get::<crate::sim::characters::Ragdoll>(who)?.sub;
        spawn::spawn_prepared(world, kind, Place::World { position, sub }, ready)
    })
}

/// A blueprint becomes what it is for, at `p` (world px) in submarine `sub`.
pub(crate) fn put_up(
    world: &mut World,
    blueprint: Entity,
    p: [f32; 2],
    sub: usize,
) -> Option<Entity> {
    let b = world.get::<Blueprint>(blueprint)?.clone();
    let before = b.before;
    let place = Place::World {
        position: p,
        sub: Some(sub),
    };
    let new = spawn::spawn_prepared(world, b.places.0, place, |world, e| {
        if before && let Some(id) = gid(world, e) {
            crate::sim::inventory::contents_came(world, id);
        }
    })?;
    if !before && let Some(id) = gid(world, new) {
        crate::sim::supplies::item_loaded(world, id);
    }
    crate::sim::effects::add_item_tag(world, new, TAKEN_BACK);
    let depth = b
        .depth
        .clamp(b.rules.depths[0], b.rules.depths[1].max(b.rules.depths[0]));
    if b.rules.depth_editing
        && let Some(mut bags) = world.get_resource_mut::<PropBags>()
    {
        let key = (Target::Item(new), "spritedepth".to_owned());
        bags.0.insert(key, Value::Float(depth));
    }
    if let Some(id) = gid(world, new)
        && let Some(mut all) = world.get_resource_mut::<Placements>()
        && let Some(p) = all.0.get_mut(&id)
    {
        p.flipped[0] = b.mirrored;
    }
    spawn::remove_item(world, blueprint);
    world.resource_mut::<Furnishing>().changed = true;
    Some(new)
}

/// Where something in hand would go if it was put up now.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacementView {
    /// The item in hand.
    pub item: EntityId,
    /// The prefab whose picture is shown.
    pub shown: usize,
    /// Its middle (world px).
    pub at: [f32; 2],
    /// Its size (px).
    pub size: [f32; 2],
    /// It can go there.
    pub fits: bool,
    /// What is in the way.
    pub in_the_way: Vec<EntityId>,
    /// How far back it would be.
    pub depth: f32,
    /// The player may change that.
    pub depth_editing: bool,
    /// It is mirrored; `None`: it cannot be.
    pub mirrored: Option<bool>,
    /// It keeps to the grid.
    pub snapping: bool,
    /// The middle of the grid to show (world px).
    pub grid: Option<[f32; 2]>,
    /// It stands on the floor.
    pub on_floor: bool,
}

/// What `who` aims to put up.
fn placed_by(world: &World, who: Entity) -> Option<(Entity, AttachDef)> {
    let aims = world.get::<Interactor>(who)?.input.aim.held;
    let mut held = items::held(world, who).into_iter().filter(|_| aims);
    held.find_map(|e| {
        let d = crate::sim::weapons::hold::holdable_def(world, e)?.attach;
        (d.attachable && d.reattachable).then_some((e, d))
    })
}

fn can_mirror(world: &World, e: Entity, d: &AttachDef) -> bool {
    let becomes = world.get::<Blueprint>(e).map(|b| b.places.0);
    let k = becomes.or_else(|| world.get::<ItemRef>(e).map(|r| r.prefab));
    let prefab = k.and_then(|k| world.get_resource::<RuntimePrefabs>()?.0.get(k));
    d.flipping
        && prefab.is_some_and(|p| p.can_flip[0] && p.sprite.as_ref().is_some_and(|s| s.can_flip[0]))
}

impl Simulation {
    /// Where the thing that `who` aims to put up would go.
    pub fn placement(&self, who: EntityId) -> Option<PlacementView> {
        use crate::sim::weapons::hold::attach::{GRID, Refusal, attach_position, check};
        let world = self.world();
        let who = world.resource::<EntityIndex>().get(who)?;
        let (e, d) = placed_by(world, who)?;
        let at = attach_position(world, who, e)?;
        let found = check(world, who, e, at);
        let blueprint = world.get::<Blueprint>(e);
        let own = world.get::<ItemRef>(e)?.prefab;
        let shown = blueprint.map_or(own, |b| b.places.0);
        let picture = world.get_resource::<RuntimePrefabs>()?.0.get(shown)?;
        let depth = picture.sprite.as_ref().map_or(0.5, |s| s.depth);
        let r = world.get::<LocalRect>(e)?.0;
        let in_the_way = match &found {
            Err(Refusal::InTheWay(list)) => list.iter().filter_map(|e| gid(world, *e)).collect(),
            _ => Vec::new(),
        };
        let snapping = !world.get::<Interactor>(who)?.input.label_mode;
        // Around the player, or on the floor the thing stands on.
        let grid = crate::sim::effects::target::character_world_position(world, who);
        let grid = grid.filter(|_| snapping).map(|[x, y]| {
            let y = if d.attaches_to_floor {
                at[1] - r.h as f32 / 2.0
            } else {
                y
            };
            let sub = world.get::<crate::sim::characters::Ragdoll>(who);
            let o = sub.and_then(|b| b.sub);
            let o = o.map_or([0.0; 2], |s| crate::sim::weapons::sub_origin(world, s));
            let near = |v: f32, o: f32| ((v - o) / GRID).round() * GRID + o;
            [near(x, o[0]), near(y, o[1])]
        });
        Some(PlacementView {
            item: gid(world, e)?,
            shown,
            at,
            size: [r.w as f32, r.h as f32],
            fits: found.is_ok(),
            in_the_way,
            depth: blueprint.map_or(depth, |b| b.depth),
            depth_editing: d.depth_editing && blueprint.is_some(),
            mirrored: can_mirror(world, e, &d).then(|| blueprint.is_some_and(|b| b.mirrored)),
            snapping,
            grid,
            on_floor: d.attaches_to_floor,
        })
    }

    /// The player moves what they aim to put up back or forward, or mirrors
    /// it.
    pub fn adjust_placement(&mut self, who: EntityId, back: f32, mirror: bool) {
        let world = self.world_mut();
        let who = world.resource::<EntityIndex>().get(who);
        let Some((e, d)) = who.and_then(|w| placed_by(world, w)) else {
            return;
        };
        let turns = mirror && can_mirror(world, e, &d);
        if let Some(mut b) = world.get_mut::<Blueprint>(e) {
            b.mirrored ^= turns;
            if d.depth_editing {
                let [near, far] = b.rules.depths;
                b.depth = (b.depth + back).clamp(near, far.max(near));
            }
        }
    }

    /// The catalog that an item is; `None`: it is none.
    pub fn catalog(&self, item: EntityId) -> Option<Arc<FurnishingCatalog>> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(item)?;
        let k = world.get::<ItemRef>(e)?.prefab;
        Some(Arc::clone(
            world.get_resource::<Furnishing>()?.catalogs.get(&k)?,
        ))
    }

    /// Gives `who` the blueprint of what a catalog offers.
    pub fn give_blueprint(
        &mut self,
        who: EntityId,
        catalog: EntityId,
        offer: usize,
    ) -> Option<EntityId> {
        let c = self.catalog(catalog)?;
        let world = self.world_mut();
        let e = world.resource::<EntityIndex>().get(who)?;
        let new = give(world, e, &c, c.offers.get(offer)?, false)?;
        gid(world, new)
    }

    /// What somebody takes back with a catalog, and who; the outer `None`: the component is no
    /// catalog.
    #[must_use]
    pub fn net_catalog_work(
        &self,
        item: EntityId,
        component: usize,
    ) -> Option<Option<(EntityId, EntityId)>> {
        let world = self.world();
        let parts = world.get::<MiscParts>(world.resource::<EntityIndex>().get(item)?)?;
        let slot = parts.0.iter().find(|s| s.component == component)?;
        let MiscKind::Catalog(c) = &slot.kind else {
            return None;
        };
        let ids = |&(target, user, _): &(Entity, Entity, f32)| {
            Some((gid(world, target)?, gid(world, user)?))
        };
        Some(c.work.as_ref().and_then(ids))
    }

    /// The server says what somebody takes back with a catalog; `None`: nothing any more.
    pub fn net_set_catalog_work(
        &mut self,
        item: EntityId,
        component: usize,
        work: Option<(EntityId, EntityId)>,
    ) {
        let world = self.world_mut();
        let all = world.resource::<EntityIndex>();
        let work = work.and_then(|(target, user)| Some((all.get(target)?, all.get(user)?)));
        let Some(e) = all.get(item) else {
            return;
        };
        let slot = world
            .get::<MiscParts>(e)
            .and_then(|p| p.0.iter().position(|s| s.component == component));
        let Some(slot) = slot else {
            return;
        };
        with(world, e, slot, |c| {
            // Somebody who has begun here already goes on.
            let same = |old: (Entity, Entity, f32)| Some((old.0, old.1)) == work;
            if !c.work.is_some_and(same) {
                c.work = work.map(|(target, user)| (target, user, WORK));
            }
        });
    }

    /// The server says what a blueprint is for. Its catalog knows the rules; `rules` are the
    /// server's, for a blueprint of no catalog.
    pub fn net_set_blueprint(&mut self, item: EntityId, places: &str, rules: PlacingRules) {
        let world = self.world_mut();
        let Some(e) = world.resource::<EntityIndex>().get(item) else {
            return;
        };
        let def = prefab_of(world, e).and_then(|p| BlueprintDef::read(p));
        let (Some(def), Some(kind)) = (def, find(world, places)) else {
            tracing::debug!("item {} is no blueprint of {places:?}", item.0);
            return;
        };
        let told = world.get::<Blueprint>(e).map(|b| b.places.0);
        if told == Some(kind) {
            // The player may have turned it already.
            return;
        }
        let catalog = find(world, &def.catalog);
        let known = world.get_resource::<Furnishing>();
        let known = catalog.and_then(|k| known?.catalogs.get(&k));
        let own = known.and_then(|c| Some(c.offer(places)?.rules.clone()));
        prepare(world, e, kind, own.unwrap_or(rules), def.anywhere, false);
    }

    /// What a blueprint is for (identifier).
    pub fn blueprint_of(&self, item: EntityId) -> Option<&str> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(item)?;
        Some(&world.get::<Blueprint>(e)?.places.1)
    }

    /// The things that `who` could take back with the catalog in hand.
    pub fn things_to_take_back(&self, who: EntityId) -> Vec<EntityId> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(who);
        let Some((who, (_, c))) = e.and_then(|e| Some((e, in_hands(world, e)?))) else {
            return Vec::new();
        };
        let sub = world
            .get::<crate::sim::characters::Ragdoll>(who)
            .and_then(|r| r.sub);
        let all = world.resource::<EntityOrder>().items.iter().copied();
        all.filter(|&e| sub.is_some() && world.get::<SubIndex>(e).map(|s| s.0) == sub)
            .filter(|&e| is_taken_back(world, &c, e))
            .filter_map(|e| gid(world, e))
            .collect()
    }

    /// Tells the round of a campaign about its level: its seed and whether
    /// it is an outpost's.
    pub fn set_furnishing_level(&mut self, seed: &str, outpost: bool) {
        if let Some(mut f) = self.world_mut().get_resource_mut::<Furnishing>() {
            f.level = Some((seed.to_owned(), outpost));
        }
    }

    /// Tells which module (or hallway) the rooms of an outpost belong to.
    pub fn set_modules(&mut self, rooms: impl IntoIterator<Item = (EntityId, usize)>) {
        let world = self.world_mut();
        let index = world.resource::<EntityIndex>();
        let found: Vec<(Entity, usize)> = { rooms.into_iter() }
            .filter_map(|(id, m)| Some((index.get(id)?, m)))
            .collect();
        if let Some(mut f) = world.get_resource_mut::<Furnishing>() {
            f.modules.extend(found);
        }
    }

    /// Something was put up or taken back since the last call.
    pub fn take_furnished(&mut self) -> bool {
        let f = self.world_mut().get_resource_mut::<Furnishing>();
        f.is_some_and(|mut f| std::mem::take(&mut f.changed))
    }

    /// How many there are of each thing a catalog offers: in the submarine
    /// or outpost of `who`, in the module and in the room, each with the
    /// most there may be (below 0: any number). Empty: `who` is in none.
    pub fn furnished(&self, who: EntityId, c: &FurnishingCatalog) -> Vec<Furnished> {
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(who) else {
            return Vec::new();
        };
        let body = world.get::<crate::sim::characters::Ragdoll>(e);
        let Some(sub) = body.and_then(|r| r.sub) else {
            return Vec::new();
        };
        let outpost = crate::sim::weapons::hold::attach::is_outpost(world, sub);
        let at = crate::sim::effects::target::character_world_position(world, e);
        let room = |p: [f32; 2]| crate::sim::effects::target::hull_at(world, p);
        let hull = at.and_then(room);
        let modules = &world.resource::<Furnishing>().modules;
        let module = hull.and_then(|h| modules.get(&h));
        let rooms = hull.map_or_else(Vec::new, |h| {
            let mut all = crate::sim::minimap::linked_hulls(world, h);
            all.push(h);
            all
        });
        let mut out = Vec::new();
        let mut names: HashMap<String, usize> = HashMap::default();
        for (k, o) in c.offers.iter().enumerate() {
            let most = o.rules.most;
            out.push(Furnished {
                outpost,
                sub: (
                    0,
                    if outpost {
                        most.outpost
                    } else {
                        most.submarine
                    },
                ),
                module: module.map(|_| (0, most.module)),
                hull: hull.map(|_| (0, most.hull)),
            });
            names.insert(o.item.to_ascii_lowercase(), k);
        }
        // Which offer a prefab is, once it was looked for.
        let mut kinds: HashMap<usize, Option<usize>> = HashMap::default();
        let prefabs = world.get_resource::<RuntimePrefabs>();
        for &i in &world.resource::<EntityOrder>().items {
            let Some(p) = world.get::<ItemRef>(i).map(|r| r.prefab) else {
                continue;
            };
            let kind = *kinds.entry(p).or_insert_with(|| {
                let id = &prefabs?.0.get(p)?.identifier;
                names.get(&id.to_ascii_lowercase()).copied()
            });
            let Some(f) = kind.and_then(|k| out.get_mut(k)) else {
                continue;
            };
            if !stands(world, i) {
                continue;
            }
            f.sub.0 += i32::from(world.get::<SubIndex>(i).is_some_and(|s| s.0 == sub));
            let Some(h) = room(crate::sim::weapons::item_world_position(world, i)) else {
                continue;
            };
            if let Some(n) = &mut f.module {
                n.0 += i32::from(modules.get(&h) == module);
            }
            if let Some(n) = &mut f.hull {
                n.0 += i32::from(rooms.contains(&h));
            }
        }
        out
    }
}

/// See [`Simulation::furnished`]: how many there are and how many there may
/// be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Furnished {
    /// The submarine is an outpost.
    pub outpost: bool,
    /// In it.
    pub sub: (i32, i32),
    /// In the module.
    pub module: Option<(i32, i32)>,
    /// In the room.
    pub hull: Option<(i32, i32)>,
}

/// How far back a thing is that was put up from a blueprint.
pub(crate) fn depth(world: &World, e: Entity) -> Option<f32> {
    let bags = world.get_resource::<PropBags>()?;
    if bags.0.is_empty() {
        return None;
    }
    match bags.0.get(&(Target::Item(e), "spritedepth".to_owned()))? {
        Value::Float(d) => Some(*d),
        _ => None,
    }
}

/// Whether a thing counts for how many there may be.
pub(crate) fn stands(world: &World, e: Entity) -> bool {
    // Something attachable counts once it is attached.
    let attachable = crate::sim::weapons::hold::holdable_def(world, e).is_some();
    !attachable || world.get::<ItemInteract>(e).is_some_and(|i| i.attached)
}

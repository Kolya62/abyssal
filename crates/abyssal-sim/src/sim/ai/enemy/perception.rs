// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Perception, targeting tags, candidate filters, entry choice, the value
//! formula, memory and the target update.
//!
//! Rules: docs/specs/ai-enemy.md §5 (perception), §6 (target selection),
//! §6.8 (memory), §6.9 (ignore list), §12.5 (being chased).
//!
//! Not implemented (no data or systems yet): the force-disable targeting
//! timer (§6.1 rules 4 and 7), mission-spawned exclusions, unattackable
//! subs (§6.10), the allowed zone (§13.6).

use abyssal_content::characters::CanEnterSubmarine;
use abyssal_content::characters::ai::{AiState, AttackPattern, TargetParams};
use abyssal_content::status_effects as se;
use bevy_ecs::prelude::{Entity, World};

use super::{Enemy, EnemyAis, EnemySettings, SubInfo, dist};
use crate::EntityId;
use crate::sim::ai::body::{Body, origin};
use crate::sim::ai::hulls::friendly;
use crate::sim::ai::targets::AiTarget;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::doors::DoorState;
use crate::sim::machines::sonar::SonarState;
use crate::sim::walls::WallState;
use crate::sim::water::{GapState, HullState};
use crate::sim::{Disabled, EntityOrder, GameId, ItemCondition, ItemRef};

// Matches original behaviour: constants of ai-enemy.md §20.
const DISTANCE_FLOOR: f32 = 100.0;
const MEMORY_DISTANCE: f32 = 0.9;
const STICKINESS: f32 = 1.1;
const FEAR_MEMORY_FADE: [f32; 3] = [0.5, 0.25, 0.0];

/// What kind of entity a target is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A character.
    Character,
    /// An item.
    Item,
    /// A wall.
    Wall,
    /// A hull.
    Hull,
}

/// The kind of an entity (`None`: never a target).
pub fn kind_of(world: &World, e: Entity) -> Option<Kind> {
    if world.get::<Character>(e).is_some() {
        Some(Kind::Character)
    } else if world.get::<ItemRef>(e).is_some() {
        Some(Kind::Item)
    } else if world.get::<WallState>(e).is_some() {
        Some(Kind::Wall)
    } else if world.get::<HullState>(e).is_some() {
        Some(Kind::Hull)
    } else {
        None
    }
}

/// Game id of an entity.
pub fn game_id(world: &World, e: Entity) -> Option<EntityId> {
    world
        .get::<GameId>(e)
        .map(|g| g.0)
        .or_else(|| world.get::<Character>(e).map(|c| c.id))
}

/// World position of a target (px).
pub fn world_pos(world: &World, e: Entity) -> Option<[f32; 2]> {
    match kind_of(world, e)? {
        Kind::Character | Kind::Item => crate::sim::ai::items::world_pos(world, e),
        Kind::Wall => {
            let w = world.get::<WallState>(e)?;
            let p = w.geometry.position();
            let o = origin(world, Some(w.sub));
            Some([p[0] + o[0], p[1] + o[1]])
        }
        Kind::Hull => {
            let h = world.get::<HullState>(e)?;
            let c = h.rect.center();
            let o = origin(world, Some(h.sub));
            Some([c[0] + o[0], c[1] + o[1]])
        }
    }
}

/// The submarine a target is in.
pub fn sub_of(world: &World, e: Entity) -> Option<usize> {
    match kind_of(world, e)? {
        Kind::Character => world.get::<Ragdoll>(e)?.sub,
        Kind::Item => {
            let root = crate::sim::ai::items::root_of(world, e);
            if let Some(rd) = world.get::<Ragdoll>(root) {
                return rd.sub;
            }
            world.get::<crate::sim::SubIndex>(root).map(|s| s.0)
        }
        Kind::Wall => Some(world.get::<WallState>(e)?.sub),
        Kind::Hull => Some(world.get::<HullState>(e)?.sub),
    }
}

/// The hull a target is in (itself for hulls).
pub fn hull_of(world: &World, e: Entity) -> Option<Entity> {
    match kind_of(world, e)? {
        Kind::Character => world.get::<Character>(e)?.hull,
        Kind::Item => crate::sim::ai::objectives::item_hull(world, e),
        Kind::Hull => Some(e),
        Kind::Wall => None,
    }
}

/// The character behind a target: the target, or the owner of an item.
pub fn character_behind(world: &World, t: Entity) -> Option<Entity> {
    match kind_of(world, t)? {
        Kind::Character => Some(t),
        Kind::Item => {
            let root = crate::sim::ai::items::root_of(world, t);
            world.get::<Character>(root).map(|_| root)
        }
        _ => None,
    }
}

/// `c`'s enemy AI has `me` selected in Attack or Aggressive (§12.5).
pub fn is_chasing(world: &World, c: Entity, me: Entity) -> bool {
    world
        .get_resource::<EnemyAis>()
        .and_then(|a| a.0.get(&c))
        .is_some_and(|en| {
            en.selected == Some(me) && matches!(en.state, AiState::Attack | AiState::Aggressive)
        })
}

/// The ranges of a target: (sight, sound, sector holder).
fn ranges(world: &World, t: Entity) -> Option<(f32, f32, Option<&AiTarget>)> {
    if let Some(w) = world.get::<WallState>(t) {
        return w.ai_target.then_some((w.ai_sight, 0.0, None));
    }
    let a = world.get::<AiTarget>(t)?;
    Some((a.sight, a.sound, Some(a)))
}

/// Effective sight and hearing (§5.1).
fn senses(en: &Enemy) -> (f32, f32) {
    match en.state {
        AiState::PlayDead | AiState::Hiding => (0.2, 0.2),
        _ if matches!(en.prev_state, AiState::PlayDead | AiState::Hiding) => {
            (en.params.sight * 1.5, en.params.hearing * 1.5)
        }
        _ => (en.params.sight, en.params.hearing),
    }
}

/// Perceiving range of a target (§5.3).
pub fn perceiving_range(world: &World, en: &Enemy, t: Entity) -> f32 {
    let (s, n) = senses(en);
    let Some((sight, sound, _)) = ranges(world, t) else {
        return 0.0;
    };
    let r = (sight * s).max(sound * n);
    if en.params.max_perception_distance >= 0.0 {
        r.min(en.params.max_perception_distance)
    } else {
        r
    }
}

pub(super) fn player_sub(world: &World, sub: usize) -> bool {
    world
        .get_resource::<SubInfo>()
        .and_then(|s| s.subs.get(sub))
        .is_some_and(|s| s.player)
}

/// Can perceive (§5.2). `d` = the caller's distance (real distance when
/// `None`).
pub fn can_perceive(
    world: &World,
    body: &Body,
    en: &Enemy,
    t: Entity,
    d: Option<f32>,
    check_visibility: bool,
) -> bool {
    let Some((sight, sound, _)) = ranges(world, t) else {
        return false;
    };
    let Some(pos) = world_pos(world, t) else {
        return false;
    };
    let d = d.unwrap_or_else(|| dist(body.world, pos));
    if en.params.max_perception_distance >= 0.0 && d > en.params.max_perception_distance {
        return false;
    }
    let (s, n) = senses(en);
    let in_sight = d <= sight * s;
    let in_sound = d <= sound * n;
    let target_sub = sub_of(world, t);
    let test = check_visibility
        && ((en.pet && (body.sub.is_some() || target_sub.is_some()))
            || body.sub.is_some_and(|my| {
                target_sub.is_none() || (target_sub == Some(my) && !player_sub(world, my))
            }));
    if !test {
        return in_sight || in_sound;
    }
    if !in_sight && !in_sound {
        return false;
    }
    let visible_hull = matches!(kind_of(world, t), Some(Kind::Character | Kind::Item))
        && hull_of(world, t).is_some_and(|h| en.visible.contains(&h));
    visible_hull || d <= sound * n / 2.0
}

/// Follows the selected target's location in memory (§6.8).
pub fn update_selected_memory(world: &World, e: Entity, body: &Body, en: &mut Enemy) {
    let _ = e;
    let Some(t) = en.selected else {
        return;
    };
    let removed =
        kind_of(world, t).is_none() || world.get::<Character>(t).is_some_and(|c| c.removed);
    if removed {
        en.memory.retain(|m| m.target != t);
        en.selected = None;
        return;
    }
    if can_perceive(world, body, en, t, None, false)
        && let Some(p) = world_pos(world, t)
        && let Some(m) = en.memory.iter_mut().find(|m| m.target == t)
    {
        m.location = p;
    }
}

/// The memory fade every 1 s (§6.8).
pub fn fade_memories(world: &World, en: &mut Enemy) {
    let sel = en.selected;
    let last = en.last;
    for m in &mut en.memory {
        let loss = if Some(m.target) == sel {
            FEAR_MEMORY_FADE[2]
        } else if Some(m.target) == last {
            FEAR_MEMORY_FADE[1]
        } else {
            FEAR_MEMORY_FADE[0]
        };
        m.priority = (m.priority - loss).clamp(1.0, 100.0);
    }
    en.memory.retain(|m| {
        m.priority > 1.0
            && kind_of(world, m.target).is_some()
            && world.get::<Character>(m.target).is_none_or(|c| !c.removed)
    });
}

/// The targeting tags of a candidate (§6.1).
pub fn tags_of(world: &World, en: &Enemy, me: Entity, t: Entity) -> Vec<String> {
    match kind_of(world, t) {
        Some(Kind::Character) => character_tag(world, en, me, t).into_iter().collect(),
        Some(Kind::Item) => {
            let have = crate::sim::ai::items::item_tags(world, t);
            let mut out: Vec<String> = Vec::new();
            for entry in &en.params.targets {
                if have.iter().any(|h| h.eq_ignore_ascii_case(&entry.tag))
                    && !out.contains(&entry.tag)
                {
                    out.push(entry.tag.clone());
                }
            }
            if out.is_empty() {
                if world.get::<SonarState>(t).is_some() {
                    out.push("sonar".to_owned());
                }
                if world.get::<DoorState>(t).is_some() {
                    out.push("door".to_owned());
                }
            }
            out
        }
        Some(Kind::Wall) => vec!["wall".to_owned()],
        Some(Kind::Hull) => vec!["room".to_owned()],
        None => Vec::new(),
    }
}

fn highest(en: &Enemy, f: impl Fn(&TargetParams) -> bool) -> Option<&TargetParams> {
    let mut best: Option<&TargetParams> = None;
    for t in en.params.targets.iter().filter(|t| f(t)) {
        if best.is_none_or(|b| t.priority > b.priority) {
            best = Some(t);
        }
    }
    best
}

/// The entry of the highest priority for a tag of one of the character's
/// active afflictions (§6.1 rule 5).
fn affliction_entry<'a>(world: &World, en: &'a Enemy, t: Entity) -> Option<&'a TargetParams> {
    use crate::sim::characters::health::{AfflictionRegistry, Healths};
    let id = world.get::<Character>(t)?.id;
    let health = world.get_resource::<Healths>()?.0.get(&id)?;
    let reg = &world.get_resource::<AfflictionRegistry>()?.0;
    let tags: Vec<&str> = health
        .afflictions()
        .filter_map(|(a, _)| a.active(&reg.prefabs[a.prefab]))
        .map(|e| e.tag.as_str())
        .filter(|t| !t.is_empty())
        .collect();
    if tags.is_empty() {
        return None;
    }
    highest(en, |p| tags.iter().any(|t| t.eq_ignore_ascii_case(&p.tag)))
}

/// Recent damage `t` did to this creature.
fn damage_done_by(en: &Enemy, t: Entity) -> f32 {
    en.attackers
        .iter()
        .rev()
        .find(|a| a.0 == t)
        .map_or(0.0, |a| a.1)
}

fn character_tag(world: &World, en: &Enemy, me: Entity, t: Entity) -> Option<String> {
    let ch = world.get::<Character>(t)?;
    if !ch.alive {
        return Some("dead".to_owned());
    }
    // Pets know their owner and who means them or the owner harm.
    if let Some(pet) = &en.pet_state {
        if crate::sim::pets::provoked_by(world, me, en, t) {
            return Some("hostile".to_owned());
        }
        if pet.owner == Some(t) {
            return Some("owner".to_owned());
        }
        let teams = [me, t].map(|c| crate::sim::info::team_of(world, c));
        let stranger = !crate::sim::ai::hulls::teams_friendly(teams[0], teams[1])
            && !world.get::<Ragdoll>(t).is_some_and(Ragdoll::hands_locked);
        let stranger = stranger && !crate::sim::makers::animals::is_quiet(world, t, me);
        if stranger || crate::sim::pets::fights_owner(world, pet.owner, t) {
            return Some("hostile".to_owned());
        }
    }
    // Tags of active afflictions come before the species (a husk infection),
    // unless the character has done this one more harm than it puts up with.
    if let Some(p) = affliction_entry(world, en, t)
        && p.threshold >= damage_done_by(en, t)
    {
        return Some(p.tag.clone());
    }
    let other = world.get_resource::<EnemyAis>().and_then(|a| a.0.get(&t));
    let (group, tags) = match other {
        Some(o) => (o.group.clone(), o.tags.clone()),
        None => (String::new(), Vec::new()),
    };
    let species = ch.species.to_lowercase();
    if let Some(e) = highest(en, |p| {
        p.tag == species
            || (!group.is_empty() && p.tag.eq_ignore_ascii_case(&group))
            || tags.iter().any(|g| g.eq_ignore_ascii_case(&p.tag))
    }) {
        return Some(e.tag.clone());
    }
    let o = other?;
    let has = |tag: &str| en.params.targets.iter().any(|p| p.tag == tag);
    if o.pet && (en.pet || has("pet")) {
        return Some("pet".to_owned());
    }
    if o.husk && has("husk") {
        return Some("husk".to_owned());
    }
    let same = o.species.eq_ignore_ascii_case(&en.species)
        || (!o.group.is_empty() && o.group.eq_ignore_ascii_case(&en.group));
    if same {
        return None;
    }
    let a = o.params.combat_strength;
    let b = en.params.combat_strength;
    Some(
        if a > b {
            "stronger"
        } else if a < b {
            "weaker"
        } else {
            "equal"
        }
        .to_owned(),
    )
}

/// Living friendly characters within `radius` of `me`, itself included.
fn group_size(world: &World, me: Entity, pos: [f32; 2], radius: f32) -> i32 {
    let chars = world.resource::<EntityOrder>().characters.clone();
    chars
        .iter()
        .filter(|&&c| {
            world
                .get::<Character>(c)
                .is_some_and(|ch| ch.alive && !ch.removed)
                && (c == me || friendly(world, me, c))
                && crate::sim::ai::items::world_pos(world, c)
                    .is_some_and(|p| dist(p, pos) <= radius)
        })
        .count() as i32
}

fn conditionals_pass(
    world: &World,
    list: &[abyssal_xml::Element],
    me: Entity,
    t: Entity,
    only_self: bool,
) -> bool {
    if list.is_empty() {
        return true;
    }
    let env = crate::sim::effects::WorldEnv { world };
    let target = |e: Entity| match kind_of(world, e) {
        Some(Kind::Character) => Some(crate::sim::effects::Target::Character(e)),
        Some(Kind::Item) => Some(crate::sim::effects::Target::Item(e)),
        Some(Kind::Wall) => Some(crate::sim::effects::Target::Structure(e)),
        Some(Kind::Hull) => Some(crate::sim::effects::Target::Hull(e)),
        None => None,
    };
    for el in list {
        let mut errors = Vec::new();
        for c in se::parse_conditional(el, &mut errors) {
            if only_self && !c.target_self {
                continue;
            }
            let subject = if c.target_self { me } else { t };
            if !se::matches(&env, &c, target(subject)) {
                return false;
            }
        }
    }
    true
}

/// Character conditionals of an attack: target ones on `t`, self ones on
/// `me`; `only_self` leaves the target ones out (targets that are no
/// characters).
pub fn attack_conditionals_pass(
    world: &World,
    list: &[abyssal_xml::Element],
    me: Entity,
    t: Entity,
    only_self: bool,
) -> bool {
    conditionals_pass(world, list, me, t, only_self)
}

/// What the AI judges about the creature itself in a target update.
struct Me<'a> {
    e: Entity,
    body: &'a Body,
    inside: bool,
    can_enter: CanEnterSubmarine,
    trying_inside: bool,
}

/// Candidate filters of §6.2; true = keep.
fn passes_filters(
    world: &World,
    me: &Me<'_>,
    en: &Enemy,
    t: Entity,
    settings: EnemySettings,
) -> bool {
    if t == me.e {
        return false;
    }
    let Some(kind) = kind_of(world, t) else {
        return false;
    };
    // 1.
    if world.get::<Disabled>(t).is_some() || en.ignored.contains(&t) {
        return false;
    }
    match ranges(world, t) {
        Some((sight, sound, holder)) => {
            if holder.is_some_and(|a| a.indetectable || a.human_only) {
                return false;
            }
            if sight <= 0.0 && sound <= 0.0 {
                return false;
            }
        }
        None => return false,
    }
    let subs = world.get_resource::<SubInfo>();
    let facts = |s: usize| {
        subs.and_then(|i| i.subs.get(s).copied())
            .unwrap_or_default()
    };
    let tsub = sub_of(world, t);
    // 2. Outposts are targets in outpost levels only.
    let outposts = facts(0).outpost
        || world
            .get_resource::<crate::sim::npcs::NpcState>()
            .is_some_and(|s| s.outpost_level);
    if !outposts && tsub.is_some_and(|s| facts(s).outpost) {
        return false;
    }
    // 3. Debug restrictions.
    if settings.ignore_player_subs() && tsub.is_some_and(|s| facts(s).player) {
        return false;
    }
    if settings.ignore_players()
        && character_behind(world, t).is_some_and(|c| player_character(world, c))
    {
        return false;
    }
    match kind {
        Kind::Character => {
            // Feigning death (a talent).
            if crate::sim::characters::drag::ability_flag(world, t, "ignoredbyenemyai") {
                return false;
            }
            // 4.
            if en.params.targets.is_empty() && friendly(world, me.e, t) {
                return false;
            }
        }
        _ => {
            // 5.
            if tsub.is_some_and(|s| facts(s).wreck) {
                return false;
            }
        }
    }
    match kind {
        Kind::Hull => {
            // 6.
            if me.inside || tsub.is_none_or(|s| facts(s).ruin) {
                return false;
            }
        }
        Kind::Item => {
            // 7.
            let item_inside = hull_of(world, t).is_some();
            let door = world.get::<DoorState>(t);
            if item_inside && !me.inside {
                if let Some(d) = door {
                    let _ = d;
                    if !en.caps.doors && !en.params.can_open_doors {
                        return false;
                    }
                } else if !en.caps.walls || tsub.is_some_and(|s| facts(s).ruin) {
                    return false;
                }
            } else if crate::sim::ai::items::has_tag(world, t, "nasonov") {
                let in_player = tsub.is_some_and(|s| facts(s).player);
                let held = crate::sim::ai::items::root_of(world, t) != t;
                if !in_player && !held {
                    return false;
                }
            }
            if me.inside && crate::sim::ai::items::has_tag(world, t, "decoy") {
                return false;
            }
            // 9. Doors.
            if let Some(d) = door {
                if tsub.is_none() {
                    return false;
                }
                let outdoor = d
                    .gap
                    .and_then(|g| world.get::<GapState>(g))
                    .is_some_and(|g| !g.is_room_to_room());
                if !outdoor && !me.inside {
                    return false;
                }
                let open = d.open || d.broken;
                if !open && !en.caps.doors {
                    return false;
                }
                if open && me.can_enter != CanEnterSubmarine::True {
                    return false;
                }
            }
            // 10.
            if world
                .get::<ItemCondition>(t)
                .is_some_and(|c| c.value <= 0.0)
                && door.is_none_or(|d| !d.broken)
            {
                return false;
            }
        }
        Kind::Wall => {
            // 8.
            let Some(w) = world.get::<WallState>(t) else {
                return false;
            };
            if !w.has_body || w.platform || tsub.is_some_and(|s| facts(s).ruin) {
                return false;
            }
            if !me.inside && wall_has_tag(world, t, "inner") {
                return false;
            }
            if w.all_holes() && !me.trying_inside {
                return false;
            }
        }
        Kind::Character => {}
    }
    true
}

fn wall_has_tag(world: &World, t: Entity, tag: &str) -> bool {
    world
        .get_resource::<WallTags>()
        .and_then(|w| w.0.get(&t))
        .is_some_and(|tags| tags.iter().any(|x| x.eq_ignore_ascii_case(tag)))
}

/// Prefab tags of every wall.
#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
pub struct WallTags(pub abyssal_core::collections::HashMap<Entity, Vec<String>>);

/// A character a player controls (`debug-console.md` §10.12.6).
fn player_character(world: &World, c: Entity) -> bool {
    let ch = world.get::<Character>(c);
    ch.is_some_and(|ch| ch.input.is_some())
        || world
            .get_resource::<crate::sim::crew::CrewState>()
            .is_some_and(|s| s.controlled.is_some() && s.controlled == ch.map(|c| c.id))
}

/// Entry choice (§6.3).
fn choose_entry(
    world: &World,
    me: &Me<'_>,
    en: &Enemy,
    t: Entity,
    tags: &[String],
) -> Option<usize> {
    let kind = kind_of(world, t)?;
    let health = super::health_pct(world, me.e).unwrap_or(100.0);
    let tsub = sub_of(world, t);
    let t_in_hull = hull_of(world, t).is_some() && kind != Kind::Hull;
    let t_inside = match kind {
        Kind::Hull | Kind::Wall => true,
        _ => t_in_hull,
    };
    let mut chosen: Option<usize> = None;
    for tag in tags {
        for (i, p) in en.params.targets.iter().enumerate() {
            if &p.tag != tag {
                continue;
            }
            if chosen.is_some_and(|c| en.params.targets[c].priority > p.priority) {
                continue;
            }
            if (p.ignore_inside && me.inside) || (p.ignore_outside && !me.inside) {
                continue;
            }
            if p.min_group_size > 1 || p.max_group_size > 0 {
                let n = group_size(world, me.e, me.body.world, p.group_radius);
                if (p.min_group_size > 1 && n < p.min_group_size)
                    || (p.max_group_size > 0 && n > p.max_group_size)
                {
                    continue;
                }
            }
            if p.ignore_incapacitated
                && world
                    .get::<Character>(t)
                    .is_some_and(|c| c.incapacitated || !c.alive)
            {
                continue;
            }
            if (p.ignore_target_inside && tsub.is_some())
                || (p.ignore_target_outside && tsub.is_none())
            {
                continue;
            }
            if !conditionals_pass(world, &p.conditionals, me.e, t, false) {
                continue;
            }
            if p.ignore_if_not_in_same_sub && (tsub != me.body.sub || t_inside != me.inside) {
                continue;
            }
            if matches!(p.state, AiState::Observe | AiState::Eat)
                && kind == Kind::Character
                && tsub != me.body.sub
            {
                continue;
            }
            if kind == Kind::Item {
                if p.ignore_contained && crate::sim::ai::items::root_of(world, t) != t {
                    continue;
                }
                if p.state == AiState::FleeTo {
                    let fleeing = en.state == AiState::FleeTo && en.entry == Some(i);
                    let th = if p.threshold_min > 0.0 && p.threshold_max > 0.0 {
                        if fleeing {
                            p.threshold_max
                        } else {
                            p.threshold_min
                        }
                    } else {
                        p.threshold
                    };
                    if health > th {
                        continue;
                    }
                }
                if matches!(p.state, AiState::Attack | AiState::Aggressive) && !en.caps.items {
                    continue;
                }
            }
            chosen = Some(i);
        }
    }
    chosen
}

/// Value modifier before distance (§6.4); `None` = skip.
fn modifier(
    world: &World,
    me: &Me<'_>,
    en: &Enemy,
    t: Entity,
    entry: &TargetParams,
    swarm_or_friends: &[(Entity, Option<Entity>)],
) -> Option<f32> {
    let mut m = 1.0f32;
    match kind_of(world, t)? {
        Kind::Character => {
            if entry.tag == "stronger"
                && matches!(en.state, AiState::Avoid | AiState::Escape | AiState::Flee)
                && world
                    .get_resource::<EnemyAis>()
                    .is_some_and(|a| a.0.contains_key(&t))
            {
                if en.selected == Some(t) {
                    m *= 2.0;
                }
                if is_chasing(world, t, me.e) {
                    m *= 2.0;
                }
                if me.inside && hull_of(world, t).is_none_or(|h| !en.visible.contains(&h)) {
                    m /= 2.0;
                }
            }
        }
        Kind::Wall => {
            let w = world.get::<WallState>(t)?;
            m = 200.0 / w.max_health.max(f32::EPSILON);
            let boarder = en.params.aggressive_boarding;
            for (k, s) in w.sections.iter().enumerate() {
                let Some(gap) = s.gap.and_then(|g| world.get::<GapState>(g)) else {
                    continue;
                };
                let leads_inside = !gap.is_room_to_room() && gap.flow_target.is_some();
                let open = gap.open;
                let outer = !gap.is_room_to_room();
                if me.trying_inside {
                    if !me.inside {
                        if super::walls::passable(w, k, en.sizes.holes) {
                            m *= match (leads_inside, boarder) {
                                (true, true) => 5.0,
                                (true, false) => 1.0,
                                (false, _) => 0.0,
                            };
                        } else if leads_inside && boarder && en.caps.walls {
                            m *= 1.0 + open;
                        }
                    } else if boarder {
                        if outer {
                            // "0 and stop": a zero value is skipped.
                            return None;
                        }
                        if super::walls::passable(w, k, en.sizes.holes) {
                            m *= 0.5;
                        } else if !en.caps.walls {
                            return None;
                        } else {
                            m = 0.1;
                        }
                    } else {
                        if !en.caps.walls {
                            return None;
                        }
                        m = (m * (1.0 - open * 0.25)).max(0.1);
                    }
                } else {
                    let inner = !outer;
                    if inner || !en.caps.walls {
                        return None;
                    }
                    if boarder {
                        m *= 1.0 + open;
                    }
                }
                m = m.clamp(0.0, 5.0);
            }
        }
        Kind::Item => {
            if let Some(d) = world.get::<DoorState>(t)
                && en.params.aggressive_boarding
            {
                let open = d.open || d.broken;
                let gap = d.gap.and_then(|g| world.get::<GapState>(g));
                let outdoor = gap.is_some_and(|g| !g.is_room_to_room());
                m = if !me.inside {
                    if open {
                        5.0
                    } else {
                        1.0 + gap.map_or(0.0, |g| g.open) * 4.0
                    }
                } else if open || outdoor {
                    0.0
                } else {
                    1.0
                };
            }
        }
        Kind::Hull => {}
    }
    if entry.state == AiState::Eat && en.regen_when_eating > 0.0 && !en.pet {
        let h = super::health_pct(world, me.e).unwrap_or(100.0);
        m *= 1.0 + (0.1 - 1.0) * (h / 100.0);
    }
    m *= entry.priority;
    if m == 0.0 {
        return None;
    }
    if entry.tag != "decoy" {
        let others = swarm_or_friends
            .iter()
            .filter(|(o, sel)| *o != me.e && *sel == Some(t))
            .count();
        m /= 2f32.powi(others as i32);
    }
    Some(m)
}

/// Other monsters (swarm members, or friendly characters in the level)
/// and their selected targets (§6.4 last rule).
fn sharing(world: &World, me: Entity, en: &Enemy) -> Vec<(Entity, Option<Entity>)> {
    let Some(ais) = world.get_resource::<EnemyAis>() else {
        return Vec::new();
    };
    if en.swarm.len() > 1 {
        return en
            .swarm
            .iter()
            .filter_map(|m| ais.0.get(m).map(|o| (*m, o.selected)))
            .collect();
    }
    let mut out: Vec<(Entity, Option<Entity>)> = ais
        .0
        .iter()
        .filter(|(o, _)| **o != me && friendly(world, me, **o))
        .map(|(o, a)| (*o, a.selected))
        .collect();
    out.sort_by_key(|(e, _)| e.index());
    out
}

/// All candidate targets in list order: hulls, walls, items, characters.
pub fn candidates(world: &World) -> Vec<Entity> {
    let o = world.resource::<EntityOrder>();
    let mut out: Vec<Entity> = Vec::new();
    out.extend(o.hulls.iter().copied());
    out.extend(o.structures.iter().copied());
    out.extend(o.items.iter().copied());
    out.extend(o.characters.iter().copied());
    out
}

fn outpost_level(world: &World) -> bool {
    world
        .get_resource::<crate::sim::npcs::NpcState>()
        .is_some_and(|s| s.outpost_level)
}

/// In an outpost level with enemies in the outpost and none in the
/// player's submarine the outpost comes first (§6.4).
fn outpost_first(world: &World, me: Entity) -> bool {
    if !outpost_level(world) {
        return false;
    }
    let Some(subs) = world.get_resource::<SubInfo>() else {
        return false;
    };
    let (mut outpost, mut player) = (false, false);
    for &c in &world.resource::<EntityOrder>().characters {
        if c == me || friendly(world, me, c) {
            continue;
        }
        let facts = sub_of(world, c).and_then(|s| subs.subs.get(s));
        outpost |= facts.is_some_and(|f| f.outpost);
        player |= facts.is_some_and(|f| f.player);
    }
    outpost && !player
}

/// Rock between two points outside (§6.6).
fn behind_rock(world: &World, from: [f32; 2], to: [f32; 2]) -> bool {
    let spaces = crate::sim::interaction::reach::Spaces::capture(world);
    crate::sim::ai::rays::cast(
        world,
        spaces.to_solver(from, None),
        spaces.to_solver(to, None),
        crate::physics::category::LEVEL,
        crate::sim::ai::rays::Hulls::Ignored,
        None,
    )
    .is_some()
}

/// The target update (§6).
pub fn update_targets(world: &mut World, e: Entity, body: &Body, en: &mut Enemy) {
    let settings = world
        .get_resource::<EnemySettings>()
        .copied()
        .unwrap_or_default();
    let ragdoll_can_enter = world
        .get::<Ragdoll>(e)
        .map_or(CanEnterSubmarine::False, |r| r.can_enter());
    let can_enter = en.can_enter(ragdoll_can_enter);
    let me = Me {
        e,
        body,
        inside: body.hull.is_some(),
        can_enter,
        trying_inside: can_enter == CanEnterSubmarine::True
            || (can_enter == CanEnterSubmarine::Partial && en.params.aggressive_boarding),
    };
    let share = sharing(world, e, en);
    let outpost_first = outpost_first(world, e);
    let mut best: Option<(Entity, usize, f32)> = None;
    let mut close_found = false;
    let mut drop_selected = false;
    let mut touched: Vec<(Entity, [f32; 2])> = Vec::new();
    for t in candidates(world) {
        if !passes_filters(world, &me, en, t, settings) {
            continue;
        }
        let tags = tags_of(world, en, e, t);
        if tags.is_empty() {
            continue;
        }
        let Some(ei) = choose_entry(world, &me, en, t, &tags) else {
            continue;
        };
        let entry = &en.params.targets[ei];
        let Some(mut modv) = modifier(world, &me, en, t, entry, &share) else {
            continue;
        };
        let kind = kind_of(world, t);
        let tsub = sub_of(world, t);
        let facts = tsub
            .and_then(|s| world.get_resource::<SubInfo>()?.subs.get(s).copied())
            .unwrap_or_default();
        if outpost_first && kind != Some(Kind::Character) && tsub.is_some() && !facts.outpost {
            modv *= 0.1;
        }
        let Some(pos) = world_pos(world, t) else {
            continue;
        };
        // §6.5.
        if let Some(a) = world.get::<AiTarget>(t)
            && !a.in_sector(pos, body.world)
        {
            continue;
        }
        let d0 = dist(body.world, pos);
        let mut d = d0;
        if en.memory_of(t).is_some() {
            d *= MEMORY_DISTANCE;
        }
        if entry.perception_distance_multiplier > 0.0 {
            d /= entry.perception_distance_multiplier;
        }
        if entry.max_perception_distance > 0.0 && d > entry.max_perception_distance {
            continue;
        }
        // Playing dead it reacts only to characters, and only to those it
        // notices with its dulled senses.
        if en.state == AiState::PlayDead && kind != Some(Kind::Character) {
            continue;
        }
        let check =
            en.selected != Some(t) || matches!(en.state, AiState::PlayDead | AiState::Hiding);
        let forced = en.params.enforce_aggressive_behavior_for_missions
            && outpost_level(world)
            && facts.outpost
            && matches!(kind, Some(Kind::Hull | Kind::Wall));
        if !forced && !can_perceive(world, body, en, t, Some(d), check) {
            continue;
        }
        if en.selected == Some(t) {
            if body.sub.is_none()
                && (entry.tag == "door" || entry.tag == "wall")
                && super::walls::other_side_of_sub(world, body, t)
            {
                drop_selected = true;
                continue;
            }
            // The value, not the distance: a monster stays with its target.
            modv *= STICKINESS;
        }
        let chased = world
            .resource::<EntityOrder>()
            .characters
            .iter()
            .any(|&c| is_chasing(world, c, e));
        if !chased
            && matches!(
                entry.state,
                AiState::Avoid | AiState::PassiveAggressive | AiState::Aggressive
            )
            && entry.react_distance > 0.0
            && entry.react_distance < d
        {
            continue;
        }
        // §6.6.
        d = d.max(DISTANCE_FLOOR);
        let existing = en.memory_of(t).map(|m| m.priority);
        let memory = if en.selected == Some(t) {
            existing.unwrap_or(10.0)
        } else {
            existing.unwrap_or(10.0).max(10.0)
        };
        touched.push((t, pos));
        let ruin = |s: usize| {
            world
                .get_resource::<SubInfo>()
                .and_then(|i| i.subs.get(s))
                .is_some_and(|f| f.ruin)
        };
        if let Some(h) = body.hull.and_then(|h| world.get::<HullState>(h))
            && body.sub.is_some_and(|s| !ruin(s))
        {
            let dy = (pos[1] - body.world[1]).abs();
            let excess = dy - h.rect.h as f32;
            if excess > 0.0 {
                d *= (excess / 100.0).clamp(2.0, 3.0);
            }
        }
        if body.sub.is_none()
            && kind != Some(Kind::Character)
            && tsub.is_some()
            && (entry.prioritize_sub_center
                || matches!(
                    entry.attack_pattern,
                    AttackPattern::Circle | AttackPattern::Sweep
                ))
            && !close_found
        {
            let s = tsub.unwrap_or(0);
            if player_sub(world, s) {
                let (c, _) = super::sub_extent(world, s);
                d *= 1.0 + 4.0 * ((pos[0] - c[0]).abs() / 10_000.0).clamp(0.0, 1.0);
            } else if entry.attack_pattern == AttackPattern::Circle {
                d *= 5.0;
            }
        }
        if kind == Some(Kind::Character) && body.hull.is_some() && hull_of(world, t) == body.hull {
            d /= 2.0;
        }
        // Not outside its own zone, unless it chases the target already.
        let chasing =
            entry.state == AiState::Attack && en.state == AiState::Attack && en.selected == Some(t);
        if !matches!(entry.state, AiState::Escape | AiState::Avoid)
            && !chasing
            && !super::bounds::may_target(world, en, body, t, pos)
        {
            continue;
        }
        let value = modv * memory / d.sqrt();
        // §6.7.
        if best.is_some_and(|(_, _, b)| value <= b) {
            continue;
        }
        if kind == Some(Kind::Item)
            && let Some(owner) = character_behind(world, t)
        {
            if owner == e
                || en.ignored.contains(&owner)
                || friendly(world, e, owner)
                || crate::sim::characters::drag::ability_flag(world, owner, "ignoredbyenemyai")
            {
                continue;
            }
            let owner_tags = tags_of(world, en, e, owner);
            if en
                .params
                .targets
                .iter()
                .any(|p| owner_tags.contains(&p.tag) && p.state == AiState::Idle)
            {
                continue;
            }
        }
        let mut value = value;
        if kind == Some(Kind::Character) {
            let thull = hull_of(world, t);
            if body.hull.is_some() && thull.is_some() && thull != body.hull {
                let restricted = matches!(entry.state, AiState::Observe | AiState::Eat)
                    || (matches!(
                        entry.state,
                        AiState::Follow | AiState::GoTo | AiState::Protect
                    ) && !(body.can_climb
                        && body.can_interact
                        && en.params.can_open_doors
                        && en.use_pathfinding));
                if restricted && thull.is_none_or(|h| !en.visible.contains(&h)) {
                    continue;
                }
            }
            let t_inside = thull.is_some();
            let me_inside = body.hull.is_some();
            if tsub != body.sub || t_inside != me_inside {
                if tsub.is_some() {
                    // Another submarine: only one docked to this one.
                    if body.sub.is_some()
                        && !crate::sim::ai::conduct::subs_connected(world, tsub, body.sub)
                    {
                        continue;
                    }
                    // Quirk: halved only after it has won.
                    value *= 0.5;
                } else if me_inside && en.selected != Some(t) {
                    continue;
                }
            } else if tsub.is_none()
                && body.sub.is_none()
                && d > (en.sizes.length * 10.0).clamp(1000.0, 5000.0)
                && behind_rock(world, body.world, pos)
            {
                continue;
            }
        }
        if d0 < en.sizes.length {
            close_found = true;
        }
        best = Some((t, ei, value));
    }
    for (t, pos) in touched {
        let selected = en.selected == Some(t);
        en.memory_mut(t, pos, !selected);
    }
    if drop_selected && let Some(t) = en.selected {
        super::ignore(world, en, t);
        super::set_target(world, e, en, None);
    }
    // After the loop.
    match best {
        Some((t, ei, _)) => {
            en.entry = Some(ei);
            let pos = world_pos(world, t).unwrap_or(body.world);
            en.memory_mut(t, pos, en.selected != Some(t));
            let state = en.params.targets[ei].state;
            super::set_state(world, e, en, state);
            super::set_target(world, e, en, Some(t));
        }
        None => {
            en.entry = None;
            super::set_state(world, e, en, AiState::Idle);
            super::set_target(world, e, en, None);
        }
    }
    if (!en.latch.attached || en.wall_target.is_some())
        && matches!(
            en.state,
            AiState::Attack | AiState::Aggressive | AiState::PassiveAggressive
        )
    {
        super::walls::update_wall_target(world, e, body, en);
    }
    en.target_timer = super::TARGET_INTERVAL * super::rand(world, 0.75, 1.25);
}

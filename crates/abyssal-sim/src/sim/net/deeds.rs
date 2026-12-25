// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What characters do for and against others: the facts a server judges its players by.
//!
//! Rules: `docs/specs/net-karma.md` §3.
//!
//! The simulation tells what happened and what only it can know about it. How much that weighs is
//! the server's business. Nothing is collected unless a server has asked for it.

use bevy_ecs::prelude::{Entity, Resource, World};

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::ai::arms::{Arm, ArmKind};
use crate::sim::ai::items;
use crate::sim::ai::objectives::combat::handcuffed;
use crate::sim::characters::Character;
use crate::sim::characters::health::{AfflictionRegistry, CharacterHealth, Healths};
use crate::sim::info;
use crate::sim::interaction::Interactor;
use crate::sim::repair::RepairStats;

/// The combat priority from which on an item is more than a tool.
const WEAPON_PRIORITY: f32 = 10.0;

/// Something a character has done.
#[derive(Debug, Clone, PartialEq)]
pub struct Deed {
    /// Who.
    pub by: EntityId,
    /// Wears the clown's mask and costume.
    pub clown: bool,
    /// What.
    pub what: What,
}

/// What a character has done.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// Hurt somebody, or healed them.
    Hurt(Hurt),
    /// Damaged a wall of the own team's submarine by this much; negative: repaired.
    Wall(f32),
    /// Repaired a machine by this much, with or without the skills for it.
    Repaired(f32, bool),
    /// Took a wire off its last connection to a panel, or off altogether.
    Unwired(EntityId),
    /// Held an extinguisher on this many fires for a tick.
    Extinguished(usize),
    /// Damaged ballast flora by this much.
    Flora(f32),
    /// Took a weapon or an identity card from somebody helpless.
    Took {
        /// Their owner.
        from: EntityId,
        /// The owner is a bot.
        bot: bool,
        /// It is a weapon, no card.
        weapon: bool,
    },
    /// Put oxygen into welding fuel.
    OxygenInFuel,
    /// The reactor this character has set is too hot; told every tick.
    Overheating,
    /// It has melted down.
    MeltedDown,
}

/// An attack or a treatment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hurt {
    /// The one it was done to.
    pub target: EntityId,
    /// The damage, with what the afflictions weigh on their own; negative: healed.
    pub damage: f32,
    /// The attack's stun in seconds.
    pub stun: f32,
    /// They are no friends: a monster, another team, a traitor, a husk.
    pub enemies: bool,
    /// The target wears the clown's mask and costume.
    pub clown: bool,
    /// The target aims a weapon.
    pub aims: bool,
}

/// What has been done since the server last asked.
#[derive(Resource, Debug, Default)]
struct Deeds(Vec<Deed>);

/// Whether anybody wants to know.
fn wanted(world: &World) -> bool {
    world.contains_resource::<Deeds>()
}

fn tell(world: &mut World, by: Entity, what: What) {
    let Some(id) = items::id_of(world, by).filter(|_| super::players::is_player(world, by)) else {
        return;
    };
    let clown = is_clown(world, by);
    if let Some(mut deeds) = world.get_resource_mut::<Deeds>() {
        deeds.0.push(Deed {
            by: id,
            clown,
            what,
        });
    }
}

/// Somebody was hurt (`damage` above 0) or healed. `afflictions` are what an attack has left:
/// some weigh more or less than the damage they do.
pub(crate) fn hurt(
    world: &mut World,
    target: Entity,
    by: Option<Entity>,
    damage: f32,
    stun: f32,
    afflictions: &[(usize, f32)],
) {
    let Some(by) = by.filter(|b| *b != target && wanted(world)) else {
        return;
    };
    let (Some(id), Some(health)) = (items::id_of(world, target), health_of(world, target)) else {
        return;
    };
    if health.dead {
        return;
    }
    let mut weight = damage;
    if let Some(reg) = world.get_resource::<AfflictionRegistry>() {
        for &(prefab, strength) in afflictions {
            weight -= reg.0.prefabs[prefab].karma_change_on_applied * strength;
        }
    }
    let monster = world
        .get_resource::<crate::sim::ai::enemy::EnemyAis>()
        .is_some_and(|a| a.0.contains_key(&target));
    let what = What::Hurt(Hurt {
        target: id,
        damage: weight,
        stun,
        enemies: monster
            || info::team_of(world, target) != info::team_of(world, by)
            || is_traitor(world, target)
            || is_traitor(world, by)
            || is_husk(world, target) != is_husk(world, by),
        clown: is_clown(world, target),
        aims: aims_weapon(world, target),
    });
    tell(world, by, what);
}

/// An affliction that somebody gave has grown so much that it weighs on them
/// (`character-health.md` §7.4).
pub(crate) fn grown(world: &mut World, target: Entity, by: EntityId, change: f32) {
    let by = items::entity_of(world, by);
    hurt(world, target, by, -change, 0.0, &[]);
}

/// A wall of the submarine `team` took damage, or was mended.
pub(crate) fn wall(world: &mut World, wall: Entity, by: Entity, damage: f32) {
    if !wanted(world) {
        return;
    }
    let team = world
        .get::<crate::sim::components::SubIndex>(wall)
        .map(|s| crate::sim::ai::conduct::sub_team(world, s.0));
    if team == Some(info::team_of(world, by)) && !(damage > 0.0 && is_traitor(world, by)) {
        tell(world, by, What::Wall(damage));
    }
}

/// The reactor is too hot, or has just melted down: whoever set it is to blame.
pub(crate) fn reactor(world: &mut World, reactor: Entity, by: Option<EntityId>, melted: bool) {
    let Some(by) = by
        .filter(|_| wanted(world))
        .and_then(|b| items::entity_of(world, b))
    else {
        return;
    };
    let team = world
        .get::<crate::sim::components::SubIndex>(reactor)
        .map(|s| crate::sim::ai::conduct::sub_team(world, s.0));
    let theirs = team.is_some_and(|t| {
        t == abyssal_content::jobs::Team::FriendlyNpc || t == info::team_of(world, by)
    });
    if theirs {
        let what = if melted {
            What::MeltedDown
        } else {
            What::Overheating
        };
        tell(world, by, what);
    }
}

/// Anything that needs no further facts.
pub(crate) fn plain(world: &mut World, by: Option<Entity>, what: What) {
    if let Some(by) = by.filter(|_| wanted(world)) {
        tell(world, by, what);
    }
}

/// An item went from somebody's inventory to somebody else's hands or to the floor.
pub(crate) fn took(world: &mut World, by: Entity, from: Entity, item: Entity) {
    if !wanted(world) || by == from || info::team_of(world, by) != info::team_of(world, from) {
        return;
    }
    let helpless = world.get::<Character>(from).is_some_and(|c| c.stun > 0.0)
        || unconscious(world, from)
        || handcuffed(world, from);
    let gone = health_of(world, from).is_none_or(|h| h.dead);
    if gone || !helpless || is_traitor(world, by) || is_traitor(world, from) {
        return;
    }
    let of_note = |i: &Entity| is_card(world, *i) || is_weapon(world, *i);
    let found = if of_note(&item) {
        Some(item)
    } else {
        items::contained(world, item).into_iter().find(of_note)
    };
    let Some(found) = found else {
        return;
    };
    if is_card(world, found) {
        // One's own card, wherever it was. A card without a name is nobody's, but still theirs.
        let own = items::item_tags(world, found)
            .iter()
            .rev()
            .find_map(|t| t.strip_prefix("name:").map(str::to_owned))
            .unwrap_or_default();
        if info::info_of(world, by).is_some_and(|i| i.name == own) {
            return;
        }
    }
    let Some(owner) = items::id_of(world, from) else {
        return;
    };
    let what = What::Took {
        from: owner,
        bot: !super::players::is_player(world, from),
        weapon: is_weapon(world, found),
    };
    tell(world, by, what);
}

/// Something was put into something.
pub(crate) fn contained(world: &mut World, by: Entity, item: Entity, into: Entity) {
    if wanted(world)
        && items::identifier(world, into).is_some_and(|i| i.eq_ignore_ascii_case("weldingfuel"))
        && items::has_tag(world, item, "oxygensource")
        && !is_traitor(world, by)
    {
        tell(world, by, What::OxygenInFuel);
    }
}

fn is_card(world: &World, item: Entity) -> bool {
    world.get::<info::IdCard>(item).is_some()
}

/// More than a tool.
fn is_weapon(world: &World, item: Entity) -> bool {
    items::has_tag(world, item, "weapon")
        || Arm::of(world, item)
            .iter()
            .any(|a| a.def.priority > WEAPON_PRIORITY)
}

fn health_of(world: &World, who: Entity) -> Option<&CharacterHealth> {
    let id = items::id_of(world, who)?;
    world.get_resource::<Healths>()?.0.get(&id)
}

fn unconscious(world: &World, who: Entity) -> bool {
    match (
        health_of(world, who),
        world.get_resource::<AfflictionRegistry>(),
    ) {
        (Some(h), Some(r)) => h.unconscious(&r.0),
        _ => false,
    }
}

fn is_traitor(world: &World, who: Entity) -> bool {
    world.get::<RepairStats>(who).is_some_and(|s| s.traitor)
}

/// A husk, or somebody whom the infection has got hold of.
fn is_husk(world: &World, who: Entity) -> bool {
    let creature = world.get::<crate::sim::ai::enemy::Creature>(who);
    if creature.is_some_and(|c| c.husk) {
        return true;
    }
    let (Some(health), Some(reg)) = (
        health_of(world, who),
        world.get_resource::<AfflictionRegistry>(),
    ) else {
        return false;
    };
    health.afflictions().any(|(a, _)| {
        let prefab = &reg.0.prefabs[a.prefab];
        let effect = prefab.effect_at(a.strength);
        effect.is_some_and(|k| prefab.effects[k].tag.eq_ignore_ascii_case("huskinfected"))
    })
}

fn is_clown(world: &World, who: Entity) -> bool {
    let worn = items::worn(world, who);
    let wears = |name: &str| {
        worn.iter()
            .any(|i| items::identifier(world, *i).is_some_and(|n| n.eq_ignore_ascii_case(name)))
    };
    wears("clownmask") && wears("clowncostume")
}

fn aims_weapon(world: &World, who: Entity) -> bool {
    world
        .get::<Interactor>(who)
        .is_some_and(|i| i.input.aim.held)
        && items::held(world, who).into_iter().any(|i| {
            Arm::of(world, i)
                .iter()
                .any(|a| matches!(a.def.kind, ArmKind::Melee | ArmKind::Ranged))
        })
}

/// What a server wants to know of a player's living character all the time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Conduct {
    /// The job.
    pub job: String,
    /// Something is selected that steers.
    pub steers: bool,
    /// Wears the clown's mask and costume.
    pub clown: bool,
}

impl Simulation {
    /// What a character is like, if it lives.
    #[must_use]
    pub fn conduct_of(&self, character: EntityId) -> Option<Conduct> {
        let world = self.world();
        let who = items::entity_of(world, character)?;
        health_of(world, who).filter(|h| !h.dead)?;
        let selected = world.get::<Interactor>(who).and_then(|i| i.selected);
        Some(Conduct {
            job: info::info_of(world, who)
                .and_then(|i| i.job.as_ref())
                .map(|j| j.prefab.identifier.clone())
                .unwrap_or_default(),
            steers: selected.is_some_and(|s| {
                world
                    .get::<crate::sim::machines::steering::SteeringState>(s)
                    .is_some()
            }),
            clown: is_clown(world, who),
        })
    }

    /// How strong a character's space herpes is.
    #[must_use]
    pub fn space_herpes(&self, character: EntityId) -> f32 {
        let world = self.world();
        let known = world.get_resource::<AfflictionRegistry>();
        let health = world.get_resource::<Healths>().map(|h| &h.0);
        match (known, health.and_then(|h| h.get(&character))) {
            (Some(reg), Some(h)) => h.strength_of(&reg.0, Some("spaceherpes"), false),
            _ => 0.0,
        }
    }

    /// Gives a character space herpes of this strength, or takes it away (`net-karma.md` §4).
    /// Returns true if it has just caught it.
    pub fn set_space_herpes(&mut self, character: EntityId, strength: f32) -> bool {
        let known = self.world().get_resource::<AfflictionRegistry>();
        let Some(prefab) = known.and_then(|r| r.0.index("spaceherpes")) else {
            return false;
        };
        let Some(who) = items::entity_of(self.world(), character) else {
            return false;
        };
        let has = { self.world().get_resource::<Healths>() }
            .and_then(|h| h.0.get(&character))
            .and_then(|h| h.afflictions().find(|(a, _)| a.prefab == prefab))
            .map(|(a, _)| a.strength);
        match has {
            None if strength > 0.0 => {
                self.apply_affliction(character, "spaceherpes", strength, None, true)
            }
            Some(now) if now != strength => {
                crate::sim::genetics::set_strength(self.world_mut(), who, prefab, strength);
                if strength <= 0.0 {
                    // What it has done to the controls goes with it.
                    self.reduce_affliction(character, Some("invertcontrols"), 100.0);
                }
                false
            }
            _ => false,
        }
    }

    /// Starts to note what players do, or stops.
    pub fn watch_deeds(&mut self, on: bool) {
        let world = self.world_mut();
        if !on {
            world.remove_resource::<Deeds>();
        } else if !wanted(world) {
            world.insert_resource(Deeds::default());
        }
    }

    /// Whose inventory an item is in, however deep.
    pub(super) fn carrier_of(&self, item: EntityId) -> Option<EntityId> {
        let store = self.inventories()?;
        let mut at = item;
        // A chain of containers ends sooner; this only keeps a broken one from never ending.
        for _ in 0..64 {
            let inventory = store.get(store.parent(at)?)?;
            if let Some(owner) = inventory.owner_character() {
                return Some(owner);
            }
            at = inventory.owner_item()?;
        }
        None
    }

    pub(super) fn note_deed(&mut self, by: EntityId, what: What) {
        let by = items::entity_of(self.world(), by);
        plain(self.world_mut(), by, what);
    }

    pub(super) fn note_taken(&mut self, by: EntityId, from: Option<EntityId>, item: EntityId) {
        let world = self.world_mut();
        let [by, from, item] =
            [Some(by), from, Some(item)].map(|id| id.and_then(|i| items::entity_of(world, i)));
        if let (Some(by), Some(from), Some(item)) = (by, from, item) {
            took(world, by, from, item);
        }
    }

    pub(super) fn note_contained(&mut self, by: EntityId, item: EntityId, into: EntityId) {
        let world = self.world_mut();
        let [by, item, into] = [by, item, into].map(|i| items::entity_of(world, i));
        if let (Some(by), Some(item), Some(into)) = (by, item, into) {
            contained(world, by, item, into);
        }
    }

    /// What players have done since the last call.
    pub fn take_deeds(&mut self) -> Vec<Deed> {
        self.world_mut()
            .get_resource_mut::<Deeds>()
            .map(|mut d| std::mem::take(&mut d.0))
            .unwrap_or_default()
    }
}

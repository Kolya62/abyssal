// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where mods with code come in, and what they may ask of the simulation.
//! The simulation knows no language: it asks a [`ModHost`] whether anybody
//! listens, and calls only then (ADR 0035).
//! Rules: `docs/specs/lua-mods.md` §4, §5.

mod bodies;

use std::sync::Arc;

pub use bodies::*;

use abyssal_content::characters::LimbType;
use abyssal_content::damage_modifier::DamageModifier;
use abyssal_content::jobs::Team;
use abyssal_xml::Element;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::characters::health::{AfflictionRegistry, AttackAffliction, HeldHit, with_healths};
use super::components::{EntityIndex, ItemRef};
use super::crew::chat::{ChatMessage, ChatSender};
pub use super::effects::Target;
use super::effects::{self, props, target};
use super::inventory::{PutOptions, with_world_inventories};
use super::weapons::spawn;
use crate::EntityId;

pub use super::effects::props::Value as Property;

/// A value that goes to a mod or comes from one.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Arg {
    /// Nothing.
    #[default]
    Nil,
    /// A truth value.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A text or an identifier.
    Text(String),
    /// A point or a direction.
    Vector([f32; 2]),
    /// Something of the world.
    Thing(Target),
    /// Something of the world whose kind only the world knows.
    Entity(Entity),
    /// Several things.
    Things(Vec<Target>),
    /// The health of a character.
    Health(Entity),
    /// An element of the content.
    Element(Arc<Element>),
    /// The body of a character.
    Body(Entity),
    /// An affliction by prefab and strength.
    Affliction(usize, f32),
    /// Several of them.
    Afflictions(Vec<(usize, f32)>),
    /// The same as the result of an attack, with the damage they mean.
    AttackResult(Vec<(usize, f32)>, f32),
    /// A line of the chat: whose it is by name, the text, its kind by number, and who has said it.
    Message(String, String, i32, Option<Entity>),
}

impl From<Option<Target>> for Arg {
    fn from(thing: Option<Target>) -> Self {
        thing.map_or(Self::Nil, Self::Thing)
    }
}

/// The arguments of a method by name.
pub type Args = Vec<(&'static str, Arg)>;

/// Whoever runs the mods' code. Its state lives in the world, so that code
/// that is called can cause more calls.
pub trait ModHost: Send + Sync {
    /// Whether anybody listens to an event.
    fn hears(&self, world: &World, event: &str) -> bool;

    /// Calls those who listen; the last value they give.
    fn event(&self, world: &mut World, event: &str, args: Vec<Arg>) -> Arg;

    /// Whether anybody has patched a method.
    fn patched(&self, world: &World, of: &str, method: &str) -> bool;

    /// Calls the patches before a method, which may change its arguments.
    /// `Some`: the method is left out, and this is its value.
    fn before(&self, world: &mut World, method: Method, this: Arg, args: &mut Args) -> Option<Arg>;

    /// Calls the patches after a method. `Some`: its new value.
    fn after(
        &self,
        world: &mut World,
        method: Method,
        this: Arg,
        args: &Args,
        value: Arg,
    ) -> Option<Arg>;

    /// Something happens to an item component that a mod has brought ([`super::mod_components`]). Whether it
    /// has agreed, where it is asked: when somebody uses, selects or picks it.
    fn component(&self, _: &mut World, _item: Entity, _component: usize, _: Moment<'_>) -> bool {
        false
    }

    /// What such a component wants to be kept in a save. `None`: nothing is known of it.
    fn saved(&self, _: &mut World, _item: Entity, _component: usize) -> Option<Element> {
        None
    }

    /// Something has touched a body of a mod ([`super::mod_bodies`]). Whether it is held up.
    fn touched(&self, _: &mut World, _: &super::mod_bodies::Touch) -> bool {
        true
    }
}

/// What happens to an item component of a mod (`docs/specs/plugins.md` §4).
#[derive(Debug, Clone, Copy)]
pub enum Moment<'a> {
    /// It is to be made.
    Made,
    /// All components of its item are made.
    Loaded,
    /// Its turn in a tick.
    Update,
    /// The same while the item is broken.
    UpdateBroken,
    /// A signal has come to this connection of the item.
    Signal(&'a str, &'a super::signals::Signal),
    /// Somebody uses the item, or a signal does.
    Use(Option<Entity>),
    /// The other use.
    SecondaryUse(Option<Entity>),
    /// Somebody wants to stand at it.
    Select(Entity),
    /// Somebody wants to take it.
    Pick(Entity),
    /// Somebody has it in their hands or wears it now.
    Equip(Entity),
    /// No longer.
    Unequip(Entity),
    /// It has been let go.
    Drop(Option<Entity>),
    /// Its item has broken.
    Broken,
    /// Its item goes out of the round.
    Removed,
}

/// A method of the original that can be patched: its type and its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Method {
    /// The type with its namespace.
    pub of: &'static str,
    /// The method.
    pub name: &'static str,
}

/// The methods that can be patched; each is a place of the simulation that
/// calls [`before`] or [`after`].
pub const METHODS: &[Method] = &[
    ITEM_USE,
    APPLY_TREATMENT,
    SPEAK,
    DAMAGE_LIMB,
    APPLY_DAMAGE,
    UPDATE_BLEEDING,
    SPEAK_ABOUT_ISSUES,
    REVIVE,
    CONTROLLER_UPDATE,
    SELECT_CHARACTER,
    AIM_WOBBLE,
    RESCUE_TARGET,
    STATUS_EFFECTS,
    PROJECTILE_COLLISION,
    CHAT_LINE,
];

/// A line comes into the chat of the player.
pub const CHAT_LINE: Method = Method {
    of: "Barotrauma.ChatBox",
    name: "AddMessage",
};

/// A limb is hit.
pub const DAMAGE_LIMB: Method = Method {
    of: "Barotrauma.Character",
    name: "DamageLimb",
};

/// What a hit has done is added to a health.
pub const APPLY_DAMAGE: Method = Method {
    of: "Barotrauma.CharacterHealth",
    name: "ApplyDamage",
};

/// A bleeding wound goes on.
pub const UPDATE_BLEEDING: Method = Method {
    of: "Barotrauma.AfflictionBleeding",
    name: "Update",
};

/// A bot says what is wrong with it or around it.
pub const SPEAK_ABOUT_ISSUES: Method = Method {
    of: "Barotrauma.HumanAIController",
    name: "SpeakAboutIssues",
};

/// Somebody comes back to life.
pub const REVIVE: Method = Method {
    of: "Barotrauma.Character",
    name: "Revive",
};

/// A chair, a bed or another thing that holds its user.
pub const CONTROLLER_UPDATE: Method = Method {
    of: "Barotrauma.Items.Components.Controller",
    name: "Update",
};

/// Somebody takes hold of somebody else, or lets go.
pub const SELECT_CHARACTER: Method = Method {
    of: "Barotrauma.Character",
    name: "set_SelectedCharacter",
};

/// How much a weapon in the hands sways.
pub const AIM_WOBBLE: Method = Method {
    of: "Barotrauma.AnimController",
    name: "GetAimWobble",
};

/// Whether bots help somebody.
pub const RESCUE_TARGET: Method = Method {
    of: "Barotrauma.AIObjectiveRescueAll",
    name: "IsValidTarget",
};

/// The effects of a character's kind at a moment.
pub const STATUS_EFFECTS: Method = Method {
    of: "Barotrauma.Character",
    name: "ApplyStatusEffects",
};

/// A projectile hits something.
pub const PROJECTILE_COLLISION: Method = Method {
    of: "Barotrauma.Items.Components.Projectile",
    name: "HandleProjectileCollision",
};

/// Using an item.
pub const ITEM_USE: Method = Method {
    of: "Barotrauma.Item",
    name: "Use",
};

/// Treating somebody with an item.
pub const APPLY_TREATMENT: Method = Method {
    of: "Barotrauma.Item",
    name: "ApplyTreatment",
};

/// Somebody says something.
pub const SPEAK: Method = Method {
    of: "Barotrauma.Character",
    name: "Speak",
};

/// The mods of this world.
#[derive(Resource, Clone)]
pub struct Mods(pub Arc<dyn ModHost>);

fn host(world: &World) -> Option<Arc<dyn ModHost>> {
    world.get_resource::<Mods>().map(|m| Arc::clone(&m.0))
}

/// Tells mods of an event; `args` is only asked when somebody listens.
pub fn event(world: &mut World, event: &str, args: impl FnOnce(&World) -> Vec<Arg>) -> Arg {
    let Some(host) = host(world).filter(|h| h.hears(world, event)) else {
        return Arg::Nil;
    };
    let args = args(world);
    host.event(world, event, args)
}

/// Tells mods of an event that they can stop; whether one did.
pub(crate) fn stopped(
    world: &mut World,
    name: &str,
    args: impl FnOnce(&World) -> Vec<Arg>,
) -> bool {
    event(world, name, args) == Arg::Bool(true)
}

/// Calls the patches before a method: its arguments as they have left them, or
/// the value that takes the method's place. `None`: nobody has patched it.
pub(crate) fn before(
    world: &mut World,
    method: Method,
    this: impl FnOnce(&World) -> (Arg, Args),
) -> Option<Result<Args, Arg>> {
    let host = host(world).filter(|h| h.patched(world, method.of, method.name))?;
    let (this, mut args) = this(world);
    Some(match host.before(world, method, this, &mut args) {
        Some(value) => Err(value),
        None => Ok(args),
    })
}

/// Calls the patches after a method; its value as they have left it.
pub(crate) fn after(
    world: &mut World,
    method: Method,
    value: Arg,
    this: impl FnOnce(&World) -> (Arg, Args),
) -> Arg {
    let Some(host) = host(world).filter(|h| h.patched(world, method.of, method.name)) else {
        return value;
    };
    let (this, args) = this(world);
    { host.after(world, method, this, &args, value.clone()) }.unwrap_or(value)
}

/// An item is about to be used; whether a mod does it itself, or does not want
/// it.
pub(crate) fn use_stopped(world: &mut World, item: Entity, user: Option<Entity>) -> bool {
    if !world.contains_resource::<Mods>() {
        return false;
    }
    let item = Arg::Thing(Target::Item(item));
    let user = Arg::from(user.map(Target::Character));
    let patched = before(world, ITEM_USE, |_| {
        let args = vec![
            ("deltaTime", Arg::Number(super::clock::STEP)),
            ("user", user.clone()),
            ("targetLimb", Arg::Nil),
            ("useTarget", Arg::Nil),
        ];
        (item.clone(), args)
    });
    matches!(patched, Some(Err(_)))
        || stopped(world, "item.use", |_| vec![item, user, Arg::Nil, Arg::Nil])
}

/// A line comes into the chat: as mods leave it, or not at all.
pub(crate) fn chat_line(world: &mut World, mut line: ChatMessage) -> Option<ChatMessage> {
    let index = world.get_resource::<EntityIndex>();
    let sender = line.sender.and_then(|s| {
        let (ChatSender::Character(id) | ChatSender::Item(id)) = s;
        index?.get(id)
    });
    let message = |line: &ChatMessage| {
        Arg::Message(
            line.sender_name.clone(),
            line.text.clone(),
            line.kind as i32,
            sender,
        )
    };
    match before(world, CHAT_LINE, |_| {
        (Arg::Nil, vec![("message", message(&line))])
    }) {
        Some(Err(_)) => return None,
        Some(Ok(args)) => {
            if let Arg::Message(_, text, ..) = arg(&args, "message") {
                line.text.clone_from(text);
            }
        }
        None => {}
    }
    Some(line)
}

/// The mods hear that it has come.
pub(crate) fn chat_line_shown(world: &mut World, line: &ChatMessage) {
    let sender = line.sender.and_then(|s| {
        let (ChatSender::Character(id) | ChatSender::Item(id)) = s;
        world.get_resource::<EntityIndex>()?.get(id)
    });
    after(world, CHAT_LINE, Arg::Nil, |_| {
        let (name, text) = (line.sender_name.clone(), line.text.clone());
        let message = Arg::Message(name, text, line.kind as i32, sender);
        (Arg::Nil, vec![("message", message)])
    });
}

/// Whether mods want a say in hits.
pub(crate) fn watches_damage(world: &World) -> bool {
    let events = ["character.applyDamage", "character.damageLimb"];
    let methods = [DAMAGE_LIMB, APPLY_DAMAGE];
    host(world).is_some_and(|h| {
        events.iter().any(|e| h.hears(world, e)) || {
            methods.iter().any(|m| h.patched(world, m.of, m.name))
        }
    })
}

/// The value of an argument.
fn arg<'a>(args: &'a Args, name: &str) -> &'a Arg {
    let found = args.iter().find(|(n, _)| *n == name);
    found.map_or(&Arg::Nil, |(_, a)| a)
}

fn strengths(afflictions: &[AttackAffliction]) -> Vec<(usize, f32)> {
    { afflictions.iter() }
        .map(|a| (a.prefab, a.strength))
        .collect()
}

/// The afflictions a mod wants. A list without any does not say what it is one of.
fn wanted(arg: &Arg) -> Option<&[(usize, f32)]> {
    match arg {
        Arg::Afflictions(all) | Arg::AttackResult(all, _) => Some(all),
        Arg::Things(none) if none.is_empty() => Some(&[]),
        _ => None,
    }
}

/// Puts what a mod has made of afflictions back: those that are still there keep the rest of what they were.
fn rewrite(old: &[AttackAffliction], new: &[(usize, f32)]) -> Vec<AttackAffliction> {
    let mut left: Vec<Option<&AttackAffliction>> = old.iter().map(Some).collect();
    let changed = new.iter().map(|&(prefab, strength)| {
        let same = left
            .iter_mut()
            .find(|a| a.is_some_and(|a| a.prefab == prefab));
        let known = same.and_then(Option::take).cloned();
        AttackAffliction {
            strength,
            ..known.unwrap_or_else(|| AttackAffliction::new(prefab, strength))
        }
    });
    changed.collect()
}

fn hit_limb(character: Entity, limb: usize) -> Arg {
    Arg::from({ u16::try_from(limb).ok() }.map(|l| Target::Limb(character, l)))
}

/// What the armour let through of a hit, with the damage it means.
fn attack_result(world: &World, held: &HeldHit) -> (Vec<(usize, f32)>, f32) {
    let through = { held.rolled.afflictions.iter() }.filter(|(_, admitted)| *admitted);
    let all: Vec<(usize, f32)> = through.map(|(a, _)| (a.prefab, a.strength)).collect();
    let registry = world.get_resource::<AfflictionRegistry>();
    let decrease = |&(p, s): &(usize, f32)| {
        registry
            .and_then(|r| r.0.prefabs.get(p))
            .map_or(0.0, |p| p.nominal_decrease(s))
    };
    let damage = all.iter().map(decrease).sum();
    (all, damage)
}

fn damage_limb_args(world: &World, character: Entity, held: &HeldHit) -> Args {
    let at = { held.hit.point }.or_else(|| target::character_world_position(world, character));
    let index = world.get_resource::<EntityIndex>();
    let attacker = held.attacker.and_then(|a| index.and_then(|i| i.get(a)));
    vec![
        ("worldPosition", at.map_or(Arg::Nil, Arg::Vector)),
        ("hitLimb", hit_limb(character, held.limb)),
        (
            "afflictions",
            Arg::Afflictions(strengths(&held.rolled.templates)),
        ),
        ("stun", Arg::Number(0.0)),
        ("playSound", Arg::Bool(true)),
        ("attackImpulse", Arg::Vector([0.0; 2])),
        ("attacker", Arg::from(attacker.map(Target::Character))),
        (
            "damageMultiplier",
            Arg::Number(f64::from(held.rolled.multiplier)),
        ),
        ("allowStacking", Arg::Bool(true)),
        ("penetration", Arg::Number(f64::from(held.hit.penetration))),
        ("shouldImplode", Arg::Bool(false)),
        ("ignoreDamageOverlay", Arg::Bool(false)),
        ("recalculateVitality", Arg::Bool(held.recalc)),
    ]
}

/// Asks mods about a hit before it does harm: what is left of it, and whether it harms the health at all. `None`:
/// there is no hit (`lua-mods.md` §4).
pub(crate) fn ask_hit(
    world: &mut World,
    character: Entity,
    mut held: HeldHit,
) -> Option<(HeldHit, bool)> {
    let whole = Arg::Thing(Target::Character(character));
    let patched = before(world, DAMAGE_LIMB, |world| {
        (whole.clone(), damage_limb_args(world, character, &held))
    });
    match patched {
        Some(Err(_)) => return None,
        Some(Ok(args)) => {
            let mut again = false;
            if let Some(new) = wanted(arg(&args, "afflictions"))
                && new != strengths(&held.rolled.templates)
            {
                held.rolled.templates = rewrite(&held.rolled.templates, new);
                again = true;
            }
            if let Arg::Number(k) = *arg(&args, "damageMultiplier")
                && k as f32 != held.rolled.multiplier
            {
                held.rolled.multiplier = k as f32;
                again = true;
            }
            if let Arg::Number(p) = *arg(&args, "penetration")
                && p as f32 != held.hit.penetration
            {
                held.hit.penetration = p as f32;
                again = true;
            }
            if let Arg::Thing(Target::Limb(c, l)) = *arg(&args, "hitLimb")
                && c == character
                && usize::from(l) != held.limb
            {
                held.limb = usize::from(l);
                again = true;
            }
            if again {
                super::characters::health::roll_again(world, character, &mut held);
            }
        }
        None => {}
    }
    let instead = event(world, "character.damageLimb", |world| {
        let args = damage_limb_args(world, character, &held);
        // The event has the first of them, the character before all.
        std::iter::once(whole)
            .chain(args.into_iter().map(|(_, a)| a))
            .collect()
    });
    if matches!(instead, Arg::AttackResult(..)) {
        return None;
    }
    let health = Arg::Health(character);
    let patched = before(world, APPLY_DAMAGE, |world| {
        (health.clone(), apply_damage_args(world, character, &held))
    });
    let mut counts = !matches!(patched, Some(Err(_)));
    if let Some(Ok(args)) = patched
        && let Some(new) = wanted(arg(&args, "attackResult"))
        && new != attack_result(world, &held).0
    {
        let through = { held.rolled.afflictions.iter() }.filter(|(_, admitted)| *admitted);
        let old: Vec<AttackAffliction> = through.map(|(a, _)| a.clone()).collect();
        held.rolled.afflictions = { rewrite(&old, new).into_iter() }
            .map(|a| (a, true))
            .collect();
    }
    // The event has them in another order than the method.
    counts &= !stopped(world, "character.applyDamage", |world| {
        let args = apply_damage_args(world, character, &held);
        let of = |name| arg(&args, name).clone();
        vec![
            health,
            of("attackResult"),
            of("hitLimb"),
            of("allowStacking"),
        ]
    });
    Some((held, counts))
}

fn apply_damage_args(world: &World, character: Entity, held: &HeldHit) -> Args {
    let (all, damage) = attack_result(world, held);
    vec![
        ("hitLimb", hit_limb(character, held.limb)),
        ("attackResult", Arg::AttackResult(all, damage)),
        ("allowStacking", Arg::Bool(true)),
        ("recalculateVitality", Arg::Bool(held.recalc)),
    ]
}

/// A hit has done its harm: the patches that come after it.
pub(crate) fn hit_landed(world: &mut World, character: Entity, held: &HeldHit, counts: bool) {
    if counts {
        after(world, APPLY_DAMAGE, Arg::Nil, |world| {
            (
                Arg::Health(character),
                apply_damage_args(world, character, held),
            )
        });
    }
    let (all, damage) = attack_result(world, held);
    after(
        world,
        DAMAGE_LIMB,
        Arg::AttackResult(all, damage),
        |world| {
            let whole = Arg::Thing(Target::Character(character));
            (whole, damage_limb_args(world, character, held))
        },
    );
}

/// Runs something the original has as a method with patches around it. `None`: a mod has left it out.
pub(crate) fn around<R>(
    world: &mut World,
    method: Method,
    this: impl Fn(&World) -> (Arg, Args),
    body: impl FnOnce(&mut World, Args) -> R,
) -> Option<R> {
    let args = match before(world, method, &this) {
        Some(Err(_)) => return None,
        Some(Ok(args)) => args,
        // Its arguments are not asked for when nobody wants them.
        None => Args::new(),
    };
    let done = body(world, args);
    after(world, method, Arg::Nil, this);
    Some(done)
}

/// A bleeding wound that a mod takes care of in this tick.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Wound {
    character: Entity,
    /// The character and the number of the affliction.
    pub id: (EntityId, u64),
    prefab: usize,
    strength: f32,
    limb: Option<usize>,
}

fn wound_args(wound: &Wound) -> (Arg, Args) {
    let limb = { wound.limb }.map_or(Arg::Nil, |l| hit_limb(wound.character, l));
    let args = vec![
        ("characterHealth", Arg::Health(wound.character)),
        ("targetLimb", limb),
        ("deltaTime", Arg::Number(super::clock::STEP)),
    ];
    (Arg::Affliction(wound.prefab, wound.strength), args)
}

/// Asks mods about every bleeding wound before the characters' tick: all of them, and which do not go on
/// by themselves.
pub(crate) fn wounds(world: &mut World) -> (Vec<Wound>, Vec<(EntityId, u64)>) {
    let patched = |h: Arc<dyn ModHost>| h.patched(world, UPDATE_BLEEDING.of, UPDATE_BLEEDING.name);
    if !host(world).is_some_and(patched) {
        return (Vec::new(), Vec::new());
    }
    let mut all = Vec::new();
    let order = world.get_resource::<super::EntityOrder>();
    for character in order.map_or_else(Vec::new, |o| o.characters.clone()) {
        let Some(id) = world
            .get::<super::characters::Character>(character)
            .map(|c| c.id)
        else {
            continue;
        };
        let limbs = { world.get::<super::characters::ragdoll::Ragdoll>(character) }
            .map_or(0, |r| r.limbs.len());
        let of: Vec<Option<usize>> = (0..limbs)
            .map(|l| limb_health(world, character, l))
            .collect();
        let healths = world.get_resource::<super::characters::health::Healths>();
        let registry = world.get_resource::<AfflictionRegistry>();
        let (Some(health), Some(registry)) = (healths.and_then(|h| h.0.get(&id)), registry) else {
            continue;
        };
        for (a, part) in health.afflictions() {
            let class = registry.0.prefabs.get(a.prefab).map(|p| p.class);
            if class == Some(abyssal_content::afflictions::AfflictionClass::Bleeding) {
                all.push(Wound {
                    character,
                    id: (id, a.id),
                    prefab: a.prefab,
                    strength: a.strength,
                    limb: part.and_then(|p| of.iter().position(|l| *l == Some(p))),
                });
            }
        }
    }
    let mut resting = Vec::new();
    for wound in &all {
        if let Some(Err(_)) = before(world, UPDATE_BLEEDING, |_| wound_args(wound)) {
            resting.push(wound.id);
        }
    }
    (all, resting)
}

/// The characters' tick is over: the patches after a bleeding wound's update.
pub(crate) fn wounds_updated(world: &mut World, wounds: &[Wound]) {
    for wound in wounds {
        after(world, UPDATE_BLEEDING, Arg::Nil, |_| wound_args(wound));
    }
}

/// How much a weapon sways in the hands, in radians: `own`, or what a mod wants.
pub(crate) fn aim_wobble(world: &mut World, holder: Entity, item: Entity, own: f32) -> f32 {
    let this = |world: &World| {
        let hand = |side| {
            let rd = world.get::<super::characters::ragdoll::Ragdoll>(holder);
            { rd.and_then(|r| r.limb_of_type(side)) }.map_or(Arg::Nil, |l| hit_limb(holder, l))
        };
        let args = vec![
            ("rightHand", hand(LimbType::RightHand)),
            ("leftHand", hand(LimbType::LeftHand)),
            ("heldItem", Arg::Thing(Target::Item(item))),
        ];
        (Arg::Body(holder), args)
    };
    let value = match before(world, AIM_WOBBLE, this) {
        Some(Err(instead)) => instead,
        _ => after(world, AIM_WOBBLE, Arg::Number(f64::from(own)), this),
    };
    match value {
        Arg::Number(wanted) => wanted as f32,
        _ => own,
    }
}

fn patient(patient: Entity) -> (Arg, Args) {
    (
        Arg::Nil,
        vec![("target", Arg::Thing(Target::Character(patient)))],
    )
}

/// Whether bots help somebody, if a mod says so before we have looked.
pub(crate) fn instead_of_rescue(world: &mut World, who: Entity) -> Option<bool> {
    match before(world, RESCUE_TARGET, |_| patient(who)) {
        Some(Err(instead)) => Some(instead == Arg::Bool(true)),
        _ => None,
    }
}

/// The same after we have looked: `own` is what we found.
pub(crate) fn rescue_target(world: &mut World, who: Entity, own: bool) -> bool {
    after(world, RESCUE_TARGET, Arg::Bool(own), |_| patient(who)) == Arg::Bool(true)
}

/// The damage of a fall or another impact as mods want it.
pub(crate) fn fall_damage(
    world: &mut World,
    character: Entity,
    amount: f32,
    at: [f32; 2],
    velocity: [f32; 2],
) -> f32 {
    let wanted = event(world, "changeFallDamage", |_| {
        vec![
            Arg::Number(f64::from(amount)),
            Arg::Thing(Target::Character(character)),
            Arg::Vector(at),
            Arg::Vector(velocity),
        ]
    });
    match wanted {
        Arg::Number(wanted) => wanted as f32,
        _ => amount,
    }
}

/// A try of resuscitation has worked, or not.
pub(crate) fn tell_cpr(world: &mut World, helper: Entity, worked: bool) {
    let name = if worked {
        "character.CPRSuccess"
    } else {
        "character.CPRFailed"
    };
    event(world, name, |_| vec![Arg::Body(helper)]);
}

/// A blow is about to count; whether a mod does not want it to.
pub(crate) fn blow_stopped(
    world: &mut World,
    weapon: Entity,
    component: usize,
    target: Option<Target>,
) -> bool {
    stopped(world, "meleeWeapon.handleImpact", |_| {
        let weapon = Target::Component(weapon, component as u16);
        vec![Arg::Thing(weapon), Arg::from(target)]
    })
}

/// A character has appeared.
pub fn created(world: &mut World, character: Entity) {
    for name in ["character.created", "characterCreated"] {
        event(world, name, |_| {
            vec![Arg::Thing(Target::Character(character))]
        });
    }
}

/// A character has got what its job gives it.
pub fn equipped_for_job(world: &mut World, character: Entity) {
    event(world, "character.giveJobItems", |_| {
        vec![Arg::Thing(Target::Character(character))]
    });
}

// --- what mods may ask ---

/// A property of a thing by the original's name.
#[must_use]
pub fn read(world: &World, thing: Target, name: &str) -> Option<Property> {
    props::read(world, thing, name)
}

/// Sets a property of a thing; `false`: it has none of this name, or not of
/// this kind.
pub fn write(world: &mut World, thing: Target, name: &str, value: Property) -> bool {
    let written = props::write(world, thing, name, value);
    if written == Ok(props::WriteOutcome::ConditionCrossed)
        && let Some(item) = thing.item()
    {
        effects::triggers::on_condition_changed(world, item);
    }
    written.is_ok()
}

/// Where a thing is in the world.
#[must_use]
pub fn world_position(world: &World, thing: Target) -> Option<[f32; 2]> {
    target::target_position(world, thing)
}

/// The room a thing is in.
#[must_use]
pub fn hull_of(world: &World, entity: Entity) -> Option<Entity> {
    target::entity_hull(world, entity)
}

/// Whether a thing has gone.
#[must_use]
pub fn removed(world: &World, thing: Target) -> bool {
    target::removed(world, thing)
}

/// The name of a component of an item as its element is written.
#[must_use]
pub fn component_name(world: &World, item: Entity, component: u16) -> Option<String> {
    target::component_name(world, item, component)
}

/// How many components an item has.
#[must_use]
pub fn component_count(world: &World, item: Entity) -> usize {
    effects::component_count(world, item)
}

/// The number of a thing.
#[must_use]
pub fn id_of(world: &World, entity: Entity) -> Option<EntityId> {
    target::game_id(world, entity)
}

/// The damage modifiers of a wearable component.
#[must_use]
pub fn damage_modifiers(world: &World, item: Entity, component: u16) -> Vec<Arc<DamageModifier>> {
    let worn = world.get::<ItemRef>(item).and_then(|r| {
        let library = world.get_resource::<super::weapons::WeaponLibrary>()?;
        Some(Arc::clone(&library.facts.get(r.prefab)?.worn))
    });
    { worn.iter().flat_map(|w| w.iter()) }
        .find(|w| w.component == usize::from(component))
        .map_or_else(Vec::new, |w| w.modifiers.to_vec())
}

/// Gives an item a tag.
pub fn add_tag(world: &mut World, item: Entity, tag: &str) {
    if !super::ai::items::has_tag(world, item, tag) {
        effects::add_item_tag(world, item, tag);
    }
}

/// Gives a character an affliction (`character-health.md` §5.1).
pub fn apply_affliction(
    world: &mut World,
    character: Entity,
    prefab: usize,
    strength: f32,
    limb: Option<usize>,
    allow_stacking: bool,
) {
    with_healths(world, &[character], |hc, _, _, _, _| {
        if prefab < hc.reg.prefabs.len() {
            let given = AttackAffliction::new(prefab, strength);
            hc.health.apply_affliction(
                hc.reg,
                hc.rng,
                hc.body,
                hc.out,
                limb,
                &given,
                allow_stacking,
            );
        }
    });
}

/// Sets the strength of an affliction somebody has, by its number.
pub fn set_affliction_strength(world: &mut World, character: Entity, id: u64, strength: f32) {
    with_healths(world, &[character], |hc, _, _, _, _| {
        let slots = hc.health.slots();
        let slot = slots
            .into_iter()
            .find(|&s| hc.health.aff_mut(s).is_some_and(|a| a.id == id));
        if let Some(slot) = slot {
            hc.health.set_strength(hc.reg, slot, strength, hc.out);
        }
    });
}

/// What a mod has changed about how others notice a character; `None`: as its
/// species.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Concealment {
    /// No sonar shows it.
    pub in_sonar: Option<bool>,
    /// No thermal goggles show it.
    pub in_thermal_goggles: Option<bool>,
}

fn conceal(world: &mut World, character: Entity, set: impl FnOnce(&mut Concealment)) -> bool {
    let Ok(mut character) = world.get_entity_mut(character) else {
        return false;
    };
    let mut hidden = character.get::<Concealment>().copied().unwrap_or_default();
    set(&mut hidden);
    character.insert(hidden);
    true
}

/// Lets sonars show a character, or not.
pub fn set_hidden_in_sonar(world: &mut World, character: Entity, on: bool) -> bool {
    conceal(world, character, |c| c.in_sonar = Some(on))
}

/// Lets thermal goggles show a character, or not.
pub fn set_hidden_in_thermal_goggles(world: &mut World, character: Entity, on: bool) -> bool {
    conceal(world, character, |c| c.in_thermal_goggles = Some(on))
}

/// How far a character is heard, compared with others (`noise`).
pub fn set_noise(world: &mut World, character: Entity, noise: f32) -> bool {
    let Some(mut target) = world.get_mut::<super::ai::targets::AiTarget>(character) else {
        return false;
    };
    target.noise = noise;
    true
}

/// How far a character is seen, compared with others (`visibility`).
pub fn set_visibility(world: &mut World, character: Entity, visibility: f32) -> bool {
    let Some(mut target) = world.get_mut::<super::ai::targets::AiTarget>(character) else {
        return false;
    };
    target.visibility = visibility;
    true
}

/// How others notice a character: (hidden in sonar, hidden in thermal goggles,
/// noise, visibility).
#[must_use]
pub fn concealment(world: &World, character: Entity) -> (bool, bool, f32, f32) {
    let hidden = super::sonar_view::species(world, character).hidden;
    let own = world
        .get::<Concealment>(character)
        .copied()
        .unwrap_or_default();
    let target = world.get::<super::ai::targets::AiTarget>(character);
    (
        hidden,
        own.in_thermal_goggles.unwrap_or(false),
        target.map_or(100.0, |t| t.noise),
        target.map_or(100.0, |t| t.visibility),
    )
}

/// The items bots repair and the player can repair (`Item.RepairableItems`).
#[must_use]
pub fn repairable_items(world: &World) -> Vec<Entity> {
    let order = world.resource::<super::EntityOrder>();
    { order.items.iter().copied() }
        .filter(|&e| world.get::<super::repair::ItemRepair>(e).is_some())
        .collect()
}

/// The main submarine of each team.
#[must_use]
pub fn main_submarines(world: &World) -> Vec<usize> {
    super::pvp::main_subs(world).collect()
}

/// Where an item is put that a mod has asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Put {
    /// Into an inventory of an item or a character.
    Into(EntityId),
    /// Loose at a point of the world.
    At([f32; 2]),
}

/// Makes an item; `None`: it does not fit there.
pub fn spawn_item(
    world: &mut World,
    prefab: usize,
    put: Put,
    condition: Option<f32>,
    quality: Option<i32>,
) -> Option<Entity> {
    let place = match put {
        Put::At(position) => {
            let hull = target::hull_at(world, position);
            let sub = hull.and_then(|h| Some(world.get::<super::water::HullState>(h)?.sub));
            spawn::Place::World { position, sub }
        }
        Put::Into(owner) => {
            let own = world.get_resource::<super::inventory::Inventories>()?;
            spawn::Place::Inventory(*own.owned_by(owner).first()?)
        }
    };
    spawn::spawn_prepared(world, prefab, place, |world, item| {
        if let Some(quality) = quality {
            write(world, Target::Item(item), "quality", Property::Int(quality));
        }
        if let Some(condition) = condition {
            write(
                world,
                Target::Item(item),
                "condition",
                Property::Float(condition),
            );
        }
    })
}

/// Removes an item from the game.
pub fn remove_item(world: &mut World, item: Entity) {
    spawn::remove_item(world, item);
}

/// Puts an item into an inventory, in a slot if one is named; whether it is
/// there now.
pub fn put_in(
    world: &mut World,
    owner: EntityId,
    item: EntityId,
    slot: Option<usize>,
    user: Option<EntityId>,
) -> bool {
    with_world_inventories(world, |s, f| {
        let Some(&inventory) = s.owned_by(owner).first() else {
            return false;
        };
        let options = PutOptions::plain(user);
        match slot {
            Some(slot) => s.put_at(f, item, inventory, slot, options),
            None => s.put_auto(f, item, inventory, user, None, options),
        }
    })
    .unwrap_or(false)
}

/// Drops an item where it is.
pub fn drop_item(world: &mut World, item: EntityId, dropper: Option<EntityId>) {
    with_world_inventories(world, |s, f| s.drop_item(f, item, dropper, true, false));
}

/// Lets an item send a signal from one of its connections; `false`: it has none
/// of this name.
pub fn send_signal(world: &mut World, item: EntityId, connection: &str, value: &str) -> bool {
    let Some(net) = world.get_resource::<super::power::PowerNet>() else {
        return false;
    };
    let Some(index) = net.item_index(item) else {
        return false;
    };
    if net.item_connection_named(index, connection).is_none() {
        return false;
    }
    super::signals::send_named(world, index, connection, super::signals::Signal::new(value));
    true
}

/// How much of an affliction a character resists, 0 to 1.
#[must_use]
pub fn resistance(world: &World, character: Entity, prefab: usize, limb: Option<usize>) -> f32 {
    let found = || {
        let id = world.get::<super::characters::Character>(character)?.id;
        let health = world
            .get_resource::<super::characters::health::Healths>()?
            .0
            .get(&id)?;
        let registry = &world.get_resource::<AfflictionRegistry>()?.0;
        let limb = limb.and_then(|l| {
            let body = world.get::<super::characters::Ragdoll>(character)?;
            Some(body.limbs.get(l)?.limb_type)
        });
        Some(health.resistance(registry, registry.prefabs.get(prefab)?, limb))
    };
    found().unwrap_or(0.0)
}

/// Whether a character has an ability flag (`character-health.md` §6).
#[must_use]
pub fn has_flag(world: &World, character: Entity, flag: &str) -> bool {
    let found = || {
        let id = world.get::<super::characters::Character>(character)?.id;
        let health = world
            .get_resource::<super::characters::health::Healths>()?
            .0
            .get(&id)?;
        let registry = &world.get_resource::<AfflictionRegistry>()?.0;
        Some(health.has_flag(registry, flag))
    };
    found().unwrap_or(false)
}

/// The place of a limb among the healths of a character's limbs.
#[must_use]
pub fn limb_health(world: &World, character: Entity, limb: usize) -> Option<usize> {
    let body = world.get::<super::characters::Ragdoll>(character)?;
    let index = body.params.limbs.get(limb)?.health_index;
    usize::try_from(index).ok()
}

/// How good somebody is at something.
#[must_use]
pub fn skill(world: &World, character: Entity, skill: &str) -> f32 {
    super::info::skills::skill_level(world, character, skill)
}

/// Whom somebody holds.
#[must_use]
pub fn held_character(world: &World, holder: Entity) -> Option<Entity> {
    super::characters::drag::selected(world, holder)
}

/// Who holds somebody.
#[must_use]
pub fn holder_of(world: &World, held: Entity) -> Option<Entity> {
    let order = world.get_resource::<super::EntityOrder>()?;
    { order.characters.iter().copied() }.find(|&c| held_character(world, c) == Some(held))
}

/// Changes the team of a character.
pub fn set_team(world: &mut World, character: Entity, team: Team) {
    super::spawner::set_team(world, character, team);
}

/// Kills a character.
pub fn kill(world: &mut World, character: Entity) {
    with_healths(world, &[character], |hc, _, _, _, _| {
        let cause = hc.health.cause_of_death(hc.reg, hc.rng);
        hc.health.kill(hc.reg, cause, hc.out);
    });
}

/// Lets a character say something (`chat.md` §4.2).
pub fn say(
    world: &mut World,
    character: Entity,
    text: &str,
    delay: f32,
    identifier: &str,
    interval: f32,
) {
    super::crew::say(
        world,
        character,
        text,
        None,
        delay,
        Some(identifier),
        interval,
    );
}

/// Whether every slot of an inventory has something; `whole`: as much of it as
/// a slot can take.
#[must_use]
pub fn is_full(world: &World, owner: EntityId, whole: bool) -> bool {
    use super::inventory::Facts;
    let full = || {
        let inventories = world.get_resource::<super::inventory::Inventories>()?;
        let first = *inventories.owned_by(owner).first()?;
        let facts = super::inventory::EcsFacts::new(world)?;
        let slots = &inventories.get(first)?.slots;
        Some(slots.iter().all(|stack| {
            let Some(item) = stack.first() else {
                return false;
            };
            let most = { facts.def(*item) }.map_or(1, |d| inventories.max_stack(&facts, d, first));
            !whole || stack.len() as i32 >= most
        }))
    };
    full().unwrap_or(true)
}

/// Whether an item cannot be taken out of the hand it is in.
#[must_use]
pub fn stuck_in_hand(world: &World, item: EntityId) -> bool {
    let inventories = world.get_resource::<super::inventory::Inventories>();
    let facts = super::inventory::EcsFacts::new(world);
    { inventories.zip(facts) }.is_some_and(|(i, f)| i.stuck_in_hand(&f, item))
}

/// Whether an item may be put into a slot of something's first inventory.
#[must_use]
pub fn fits(world: &World, owner: EntityId, item: EntityId, slot: usize) -> bool {
    let inventories = world.get_resource::<super::inventory::Inventories>();
    let facts = super::inventory::EcsFacts::new(world);
    { inventories.zip(facts) }.is_some_and(|(all, f)| {
        let first = all.owned_by(owner).first().copied();
        let known = first.and_then(|id| Some((id, all.get(id)?)));
        known.is_some_and(|(id, inventory)| {
            slot < inventory.slots.len() && all.can_put_in_slot(&f, item, id, slot, false, false)
        })
    })
}

/// Lessens an affliction of a character, on a limb or everywhere
/// (`character-health.md` §5.6).
pub fn reduce_affliction(
    world: &mut World,
    character: Entity,
    identifier: Option<&str>,
    amount: f32,
    limb: Option<usize>,
) {
    let limb = limb.and_then(|l| limb_health(world, character, l));
    with_healths(world, &[character], |hc, _, _, _, _| {
        hc.health.reduce(hc.reg, amount, identifier, limb, hc.out);
    });
}

/// The first limb of a kind, by its number among the kinds of limbs.
#[must_use]
pub fn limb_of_kind(world: &World, character: Entity, kind: i32) -> Option<usize> {
    let body = world.get::<super::characters::Ragdoll>(character)?;
    let limb = body.limbs.iter().find(|l| l.limb_type as i32 == kind)?;
    body.limb_of_type(limb.limb_type)
}

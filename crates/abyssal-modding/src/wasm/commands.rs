// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a Rust mod wants changed. It is done when its call is over (ADR 0036).

use abyssal_sim::sim::scripting::{self, Property, Put, Target};
use bevy_ecs::prelude::{Entity, World};

use crate::facts;

/// One change.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Set(Target, String, Wanted),
    AddTag(Entity, String),
    /// Adds to an affliction, or takes from it when the amount is below 0.
    Afflict(Entity, String, f32, Option<u16>),
    Spawn(String, Spot, Option<f32>),
    Remove(Entity),
    Put(Entity, Entity, Option<u32>),
    Drop(Entity),
    Signal(Entity, String, String),
    Say(Entity, String),
    Kill(Entity),
}

/// A value for a property; which kind of number it is, the property knows.
#[derive(Debug, Clone, PartialEq)]
pub enum Wanted {
    Flag(bool),
    Number(f64),
    Text(String),
    Point([f32; 2]),
}

/// Where something new is put.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    Into(Entity),
    At([f32; 2]),
}

impl Wanted {
    fn property(self, now: Option<&Property>) -> Property {
        match self {
            Self::Flag(v) => Property::Bool(v),
            Self::Number(v) if matches!(now, Some(Property::Int(_))) => Property::Int(v as i32),
            Self::Number(v) => Property::Float(v as f32),
            Self::Text(v) => Property::Text(v),
            Self::Point(v) => Property::Vec2(v),
        }
    }
}

impl Command {
    /// Does it. What is not possible is left out: the thing may have gone since it was asked for.
    pub fn apply(self, world: &mut World) -> bool {
        let id = |world: &World, e: Entity| scripting::id_of(world, e);
        match self {
            Self::Set(target, name, wanted) => {
                if scripting::removed(world, target) {
                    return false;
                }
                let name = name.to_lowercase();
                let now = scripting::read(world, target, &name);
                scripting::write(world, target, &name, wanted.property(now.as_ref()))
            }
            Self::AddTag(item, tag) => {
                let there = facts::item_prefab(world, item).is_some();
                if there {
                    scripting::add_tag(world, item, &tag);
                }
                there
            }
            Self::Afflict(character, affliction, amount, limb) => {
                if !facts::is_character(world, character) {
                    return false;
                }
                let limb = limb.map(usize::from);
                if amount < 0.0 {
                    scripting::reduce_affliction(
                        world,
                        character,
                        Some(&affliction),
                        -amount,
                        limb,
                    );
                    return true;
                }
                let Some(prefab) = facts::affliction_named(world, &affliction) else {
                    return false;
                };
                let limb = limb.and_then(|l| scripting::limb_health(world, character, l));
                scripting::apply_affliction(world, character, prefab, amount, limb, true);
                true
            }
            Self::Spawn(prefab, spot, condition) => {
                let Some(prefab) = facts::item_prefab_named(world, &prefab) else {
                    return false;
                };
                let put = match spot {
                    Spot::At(point) => Put::At(point),
                    Spot::Into(owner) => match id(world, owner) {
                        Some(owner) => Put::Into(owner),
                        None => return false,
                    },
                };
                scripting::spawn_item(world, prefab, put, condition, None).is_some()
            }
            Self::Remove(item) => {
                let there = facts::item_prefab(world, item).is_some();
                if there {
                    scripting::remove_item(world, item);
                }
                there
            }
            Self::Put(item, owner, slot) => {
                let (Some(item), Some(owner)) = (id(world, item), id(world, owner)) else {
                    return false;
                };
                scripting::put_in(world, owner, item, slot.map(|s| s as usize), None)
            }
            Self::Drop(item) => match id(world, item) {
                Some(item) => {
                    scripting::drop_item(world, item, None);
                    true
                }
                None => false,
            },
            Self::Signal(item, connection, value) => id(world, item)
                .is_some_and(|i| scripting::send_signal(world, i, &connection, &value)),
            Self::Say(character, text) => {
                let there = facts::is_character(world, character);
                if there {
                    scripting::say(world, character, &text, 0.0, "", 0.0);
                }
                there
            }
            Self::Kill(character) => {
                let there = facts::is_character(world, character);
                if there {
                    scripting::kill(world, character);
                }
                there
            }
        }
    }
}

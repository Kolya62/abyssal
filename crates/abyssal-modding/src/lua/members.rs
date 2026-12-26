// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What things have and what they can do, by the names scripts use.
//!
//! What is neither here nor among the properties the content can name
//! (`status-effects.md` §6) is reported once and is `nil`.

use abyssal_content::jobs::Team;
use abyssal_lua::{Args, Error};
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::Healths;
use abyssal_sim::sim::characters::{Character, Ragdoll};
use abyssal_sim::sim::components::ItemRef;
use abyssal_sim::sim::inventory::Inventories;
use abyssal_sim::sim::items::RuntimePrefabs;
use abyssal_sim::sim::machines::SonarState;
use abyssal_sim::sim::scripting::{self, Property, Target};
use abyssal_sim::sim::water::{GapState, HullState};
use abyssal_sim::sim::{SubIndex, ai, info};
use bevy_ecs::prelude::{Entity, World};

use super::engine::{lend, missing};
use super::enums::{SONAR_MODE, TEAM};
use super::things::Thing;
use super::{Game, Machine, Result, Stage, Value, Values, globals, gui, network};
use crate::facts::{affliction_prefab, character_name, entity_of, item_prefab, items_in};

/// A name as scripts may write it: LuaCs finds `worldPosition` as `WorldPosition`.
pub(super) fn proper(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// --- facts ---

fn hull(entity: Option<Entity>) -> Value {
    entity.map(|e| Thing::Target(Target::Hull(e))).into()
}

/// The submarine of a thing.
fn submarine_of(world: &World, thing: Target) -> Option<usize> {
    let hull = |e: Entity| Some(world.get::<HullState>(e)?.sub);
    match thing {
        Target::Hull(e) => hull(e),
        Target::Character(e) | Target::Limb(e, _) => hull(world.get::<Character>(e)?.hull?),
        Target::Item(e) | Target::Component(e, _) => {
            { scripting::hull_of(world, e).and_then(hull) }
                .or_else(|| world.get::<SubIndex>(e).map(|s| s.0))
        }
        Target::Structure(e) => world.get::<SubIndex>(e).map(|s| s.0),
    }
}

fn origin(world: &World, sub: usize) -> [f32; 2] {
    abyssal_sim::sim::weapons::sub_origin(world, sub)
}

fn property(value: Property) -> Value {
    match value {
        Property::Float(v) => Value::from(v),
        Property::Int(v) => Value::from(v),
        Property::Bool(v) => Value::Bool(v),
        Property::Text(v) => Value::text(&v),
        Property::Vec2(v) => Thing::point(v).into(),
        Property::Color(v) => Thing::Color(v).into(),
        Property::Null => Value::Nil,
    }
}

/// An inventory of a character or an item.
fn inventory_of(world: &World, e: Entity) -> Option<EntityId> {
    let id = scripting::id_of(world, e)?;
    let inventories = world.get_resource::<Inventories>()?;
    (!inventories.owned_by(id).is_empty()).then_some(id)
}

fn afflictions(world: &World, e: Entity) -> Vec<Thing> {
    let all = crate::facts::afflictions(world, e).into_iter();
    all.map(|(id, ..)| Thing::Affliction(e, id)).collect()
}

/// The prefab and the strength of an affliction somebody has.
fn affliction(world: &World, e: Entity, id: u64) -> Option<(usize, f32)> {
    let id_of = world.get::<Character>(e)?.id;
    let health = world.get_resource::<Healths>()?.0.get(&id_of)?;
    let (found, _) = health.afflictions().find(|(a, _)| a.id == id)?;
    Some((found.prefab, found.strength))
}

/// The first component of an item with a name.
fn component(world: &World, item: Entity, name: &str) -> Option<Thing> {
    (0..scripting::component_count(world, item))
        .filter_map(|k| u16::try_from(k).ok())
        .find(|&k| {
            { scripting::component_name(world, item, k) }
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
        .map(|k| Thing::Target(Target::Component(item, k)))
}

// --- reading ---

/// `thing.key`
pub(super) fn get(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    thing: &Thing,
    key: &Value,
) -> Result<Value> {
    if let Thing::Collection(of) = thing {
        let found = globals::element(cx.world, of, key);
        if !found.is_nil() {
            return Ok(found);
        }
        // Not an element: perhaps one of its functions.
        let name = proper(&name_of(key).unwrap_or_default());
        let method = METHODS.iter().find(|(of, m)| *m == name && of(thing));
        return Ok(method.map_or(Value::Nil, |m| thing.method(m.1)));
    }
    let Some(name) = name_of(key) else {
        return Ok(Value::Nil);
    };
    let name = proper(&name);
    if let Some(value) = field(vm, cx.world, thing, &name) {
        return Ok(value);
    }
    if let Some(method) = METHODS.iter().find(|(of, m)| *m == name && of(thing)) {
        return Ok(thing.method(method.1));
    }
    if let Thing::Widget(_) = thing
        && let Some(method) = gui::METHODS.iter().find(|m| **m == name)
    {
        return Ok(thing.method(method));
    }
    let methods = match thing {
        Thing::Message(_) => network::MESSAGE_METHODS,
        Thing::Client(_) => network::CLIENT_METHODS,
        Thing::WidgetFont(_) => &["MeasureString"],
        _ => &[],
    };
    if let Some(method) = methods.iter().find(|m| **m == name) {
        return Ok(thing.method(method));
    }
    if let Thing::Type(of) = thing
        && let Some(value) = globals::field(vm, cx.world, of, &name)
    {
        return Ok(value);
    }
    missing(vm, cx.world, thing, &name);
    Ok(Value::Nil)
}

fn name_of(key: &Value) -> Option<String> {
    match key {
        Value::Object(Thing::Identifier(text) | Thing::Text(text)) => Some(text.to_string()),
        other => other.string().map(|s| s.to_string()),
    }
}

type Kind = fn(&Thing) -> bool;

const ANY: Kind = |_| true;
const ITEM: Kind = |t| matches!(t, Thing::Target(Target::Item(_)));
const CHARACTER: Kind = |t| matches!(t, Thing::Target(Target::Character(_)));
const HULL: Kind = |t| matches!(t, Thing::Target(Target::Hull(_)));
const HEALTH: Kind = |t| matches!(t, Thing::Health(_));
const BODY: Kind = |t| matches!(t, Thing::Body(_));
const INVENTORY: Kind = |t| matches!(t, Thing::Inventory(_));
const PREFAB: Kind = |t| matches!(t, Thing::AfflictionPrefab(_));
const VECTOR: Kind = |t| matches!(t, Thing::Vector(_));
const COLLECTION: Kind = |t| matches!(t, Thing::Collection(_));
const ELEMENT: Kind = |t| matches!(t, Thing::Element(_));
const TEXT: Kind = |t| matches!(t, Thing::Identifier(_) | Thing::Text(_));

/// What can be called, and on what.
const METHODS: &[(Kind, &str)] = &[
    (ITEM, "AddTag"),
    (ITEM, "Drop"),
    (ITEM, "GetRootInventoryOwner"),
    (ITEM, "Remove"),
    (ITEM, "SendSignal"),
    (ITEM, "GetComponentString"),
    (ITEM, "HasTag"),
    (CHARACTER, "GetSkillLevel"),
    (CHARACTER, "HasAbilityFlag"),
    (CHARACTER, "HasEquippedItem"),
    (CHARACTER, "Kill"),
    (CHARACTER, "Speak"),
    (HULL, "GetConnectedHulls"),
    (HEALTH, "ApplyAffliction"),
    (HEALTH, "GetAffliction"),
    (HEALTH, "GetAfflictionStrength"),
    (HEALTH, "GetAfflictionStrengthByIdentifier"),
    (HEALTH, "GetAllAfflictions"),
    (HEALTH, "GetResistance"),
    (HEALTH, "ReduceAfflictionOnAllLimbs"),
    (HEALTH, "ReduceAfflictionOnLimb"),
    (BODY, "GetLimb"),
    (INVENTORY, "FindItemByIdentifier"),
    (INVENTORY, "FindItemByTag"),
    (INVENTORY, "FindIndex"),
    (INVENTORY, "ForceRemoveFromSlot"),
    (INVENTORY, "GetItemAt"),
    (INVENTORY, "GetItemInLimbSlot"),
    (INVENTORY, "GetItemsAt"),
    (INVENTORY, "IsFull"),
    (INVENTORY, "IsInLimbSlot"),
    (INVENTORY, "TryPutItem"),
    (PREFAB, "Instantiate"),
    (VECTOR, "Length"),
    (VECTOR, "LengthSquared"),
    (VECTOR, "Normalize"),
    (COLLECTION, "ContainsKey"),
    (COLLECTION, "TryGet"),
    (ELEMENT, "GetAttributeBool"),
    (ELEMENT, "GetAttributeFloat"),
    (ELEMENT, "GetAttributeString"),
    (TEXT, "Contains"),
    (TEXT, "EndsWith"),
    (TEXT, "StartsWith"),
    (ANY, "GetType"),
    (ANY, "ToString"),
];

fn field(vm: &mut Machine, world: &World, thing: &Thing, name: &str) -> Option<Value> {
    match thing {
        Thing::Target(target) => target_field(vm, world, *target, name),
        Thing::Gap(e) => gap_field(world, *e, name),
        Thing::Message(message) => network::message_field(message, name),
        Thing::Client(id) => network::client_field(world, *id, name),
        Thing::WidgetFont(id) => gui::font_field(world, *id, name),
        Thing::Part(_) => (name == "RectTransform").then(|| thing.clone().into()),
        Thing::Submarine(sub) => match name {
            "WorldPosition" | "DrawPosition" => Some(Thing::point(origin(world, *sub)).into()),
            _ => None,
        },
        Thing::Health(e) => match name {
            "Character" => Some(Thing::character(*e).into()),
            "Afflictions" => {
                let list = afflictions(world, *e).into_iter().map(Value::from);
                Some(vm.list(list).into())
            }
            "Vitality" => property_of(world, Target::Character(*e), "health"),
            "OxygenAmount" => property_of(world, Target::Character(*e), "oxygen"),
            _ => property_of(world, Target::Character(*e), name),
        },
        Thing::Body(e) => body_field(vm, world, *e, name),
        Thing::Job(e) => {
            let job = info::info_of(world, *e)?.job.as_ref()?;
            match name {
                "Prefab" => Some(thing.clone().into()),
                "Identifier" => Some(Thing::identifier(job.identifier()).into()),
                "Name" => Some(job.identifier().into()),
                _ => None,
            }
        }
        Thing::Info(e) => {
            let info = info::info_of(world, *e)?;
            match name {
                "Job" => Some(info.job.as_ref().map(|_| Thing::Job(*e)).into()),
                "UnlockedTalents" => {
                    let unlocked =
                        { info.talents.unlocked.iter() }.map(|t| Thing::identifier(t).into());
                    Some(vm.list(unlocked).into())
                }
                "Name" | "DisplayName" => Some(info.display_name().into()),
                "Character" => Some(Thing::character(*e).into()),
                "TeamID" => Some(team(world, *e)),
                _ => None,
            }
        }
        Thing::Inventory(owner) => match name {
            "AllItems" | "AllItemsMod" => {
                let items = items_in(world, *owner);
                Some(
                    vm.list(items.into_iter().map(|e| Thing::item(e).into()))
                        .into(),
                )
            }
            "Capacity" => {
                let inventories = world.get_resource::<Inventories>()?;
                let first = inventories.owned_by(*owner).first()?;
                Some(inventories.get(*first)?.slots.len().into())
            }
            // The component that holds the inventory of an item.
            "Container" => {
                let e = entity_of(world, *owner)?;
                Some(component(world, e, "ItemContainer").into())
            }
            "Owner" => {
                let e = entity_of(world, *owner)?;
                Some(if world.get::<Character>(e).is_some() {
                    Thing::character(e).into()
                } else {
                    Thing::item(e).into()
                })
            }
            _ => None,
        },
        Thing::Affliction(e, id) => {
            let (prefab, strength) = affliction(world, *e, *id).unwrap_or((usize::MAX, 0.0));
            affliction_field(world, prefab, strength, name)
        }
        Thing::NewAffliction(prefab, strength) => affliction_field(world, *prefab, *strength, name),
        Thing::AfflictionPrefab(i) => {
            let prefab = affliction_prefab(world, *i)?;
            Some(match name {
                "Identifier" => Thing::identifier(&prefab.identifier).into(),
                "AfflictionType" => Thing::identifier(&prefab.affliction_type).into(),
                "Name" => prefab.name.as_str().into(),
                "MaxStrength" => prefab.max_strength.into(),
                "LimbSpecific" => prefab.limb_specific.into(),
                "IsBuff" => prefab.is_buff.into(),
                _ => return None,
            })
        }
        Thing::ItemPrefab(i) => {
            let prefab = world.get_resource::<RuntimePrefabs>()?.0.get(*i)?;
            Some(match name {
                "Identifier" => Thing::identifier(&prefab.identifier).into(),
                "Name" => prefab.name.as_str().into(),
                // The element knows its package.
                "ConfigElement" => Thing::ItemPrefab(*i).into(),
                "ContentPackage" => {
                    let package = vm.new_table();
                    vm.set(package, "Name", prefab.package.as_str());
                    package.into()
                }
                "Tags" => {
                    let tags = prefab.tags.iter().map(|t| Thing::identifier(t).into());
                    vm.list(tags).into()
                }
                _ => return None,
            })
        }
        Thing::CharacterPrefab(e) => match name {
            "Identifier" => Some(Thing::identifier(&world.get::<Character>(*e)?.species).into()),
            _ => None,
        },
        Thing::Params(e) => {
            let (sonar, goggles, noise, visibility) = scripting::concealment(world, *e);
            Some(match name {
                "HideInSonar" => sonar.into(),
                "HideInThermalGoggles" => goggles.into(),
                "Noise" => noise.into(),
                "Visibility" => visibility.into(),
                "SpeciesName" => Thing::identifier(&world.get::<Character>(*e)?.species).into(),
                _ => return None,
            })
        }
        Thing::Modifier(modifier) => Some(match name {
            "DamageMultiplier" => modifier.damage_multiplier.into(),
            "ProbabilityMultiplier" => modifier.probability_multiplier.into(),
            "AfflictionTypes" => modifier.written_types.join(",").into(),
            "AfflictionIdentifiers" => modifier.written_identifiers.join(",").into(),
            "DeflectProjectiles" => modifier.deflect_projectiles.into(),
            _ => return None,
        }),
        Thing::Element(element) => match name {
            "Name" => Some(element.name.as_str().into()),
            _ => None,
        },
        Thing::Identifier(text) => match name {
            "Value" => Some(text.clone().into()),
            "IsEmpty" => Some(text.as_str().is_empty().into()),
            _ => None,
        },
        Thing::Text(text) => match name {
            "Value" | "SanitizedValue" => Some(text.clone().into()),
            _ => None,
        },
        Thing::Vector(point) => {
            let [x, y] = point.get();
            match name {
                "X" => Some(x.into()),
                "Y" => Some(y.into()),
                _ => None,
            }
        }
        Thing::Names(_) => Some(Thing::identifier(name).into()),
        Thing::Widget(id) => gui::widget_field(vm, world, *id, name),
        Thing::WidgetPlace(id) => gui::place_field(vm, world, *id, name),
        Thing::AttackResult(result) => match name {
            "Afflictions" => {
                let all = { result.0.iter() }.map(|(p, s)| Thing::NewAffliction(*p, *s).into());
                Some(vm.list(all).into())
            }
            "Damage" => Some(result.1.into()),
            _ => None,
        },
        Thing::Rectangle([x, y, w, h]) => Some(match name {
            "X" | "Left" => (*x).into(),
            "Y" | "Top" => (*y).into(),
            "Width" => (*w).into(),
            "Height" => (*h).into(),
            "Right" => (x + w).into(),
            "Bottom" => (y + h).into(),
            _ => return None,
        }),
        Thing::Color([r, g, b, a]) => Some(match name {
            "R" => (*r).into(),
            "G" => (*g).into(),
            "B" => (*b).into(),
            "A" => (*a).into(),
            _ => return None,
        }),
        _ => None,
    }
}

fn property_of(world: &World, target: Target, name: &str) -> Option<Value> {
    scripting::read(world, target, &name.to_lowercase()).map(property)
}

fn team(world: &World, e: Entity) -> Value {
    let team = match info::team_of(world, e) {
        Team::None => 0,
        Team::Team1 => 1,
        Team::Team2 => 2,
        Team::FriendlyNpc => 3,
    };
    Thing::Enum(&TEAM, team).into()
}

fn target_field(vm: &mut Machine, world: &World, target: Target, name: &str) -> Option<Value> {
    let known = match name {
        "ID" => Some(Value::from(
            scripting::id_of(world, target.entity()).map(|id| id.0),
        )),
        "WorldPosition" | "DrawPosition" => Some(
            scripting::world_position(world, target)
                .map(Thing::point)
                .into(),
        ),
        // In the space of its submarine.
        "Position" => {
            let at = scripting::world_position(world, target)?;
            let from = submarine_of(world, target).map_or([0.0; 2], |s| origin(world, s));
            Some(Thing::point([at[0] - from[0], at[1] - from[1]]).into())
        }
        "Submarine" => Some(submarine_of(world, target).map(Thing::Submarine).into()),
        "Removed" => Some(Value::Bool(scripting::removed(world, target))),
        _ => None,
    };
    known
        .or_else(|| match target {
            Target::Item(e) => item_field(vm, world, e, name),
            Target::Component(e, k) => component_field(vm, world, e, k, name),
            Target::Character(e) => character_field(vm, world, e, name),
            Target::Limb(e, k) => match name {
                "Character" => Some(Thing::character(e).into()),
                "Type" => {
                    let limb = world.get::<Ragdoll>(e)?.limbs.get(usize::from(k))?;
                    Some(Thing::Enum(&super::enums::LIMB_TYPE, limb.limb_type as i32).into())
                }
                "HealthIndex" => {
                    let index = scripting::limb_health(world, e, usize::from(k));
                    Some(index.unwrap_or(0).into())
                }
                _ => None,
            },
            Target::Hull(e) => hull_field(vm, world, e, name),
            Target::Structure(_) => None,
        })
        .or_else(|| property_of(world, target, name))
}

fn item_field(vm: &mut Machine, world: &World, e: Entity, name: &str) -> Option<Value> {
    Some(match name {
        "Prefab" => Thing::ItemPrefab(world.get::<ItemRef>(e)?.prefab).into(),
        "Name" => item_prefab(world, e)?.name.as_str().into(),
        "CurrentHull" => hull(scripting::hull_of(world, e)),
        "OwnInventory" => inventory_of(world, e).map(Thing::Inventory).into(),
        "Tags" => ai::items::item_tags(world, e).join(",").into(),
        "Components" => {
            let count = scripting::component_count(world, e) as u16;
            let all = (0..count).map(|k| Thing::Target(Target::Component(e, k)).into());
            vm.list(all).into()
        }
        "ParentInventory" => {
            let id = scripting::id_of(world, e)?;
            let inventories = world.get_resource::<Inventories>()?;
            let inventory = inventories.parent(id).and_then(|i| inventories.get(i));
            let owner = inventory.and_then(|i| i.owner_character().or(i.owner_item()));
            owner.map(Thing::Inventory).into()
        }
        _ => return None,
    })
}

fn component_field(
    vm: &mut Machine,
    world: &World,
    e: Entity,
    k: u16,
    name: &str,
) -> Option<Value> {
    if name == "Item" {
        return Some(Thing::item(e).into());
    }
    let kind = scripting::component_name(world, e, k)?.to_lowercase();
    if kind == "sonar"
        && let Some(sonar) = world.get::<SonarState>(e)
    {
        match name {
            "Range" => return Some(sonar.range().into()),
            "CurrentMode" => {
                return Some(Thing::Enum(&SONAR_MODE, i32::from(!sonar.active)).into());
            }
            // The original keeps it with y down.
            "PingDirection" => {
                let [x, y] = sonar.direction;
                return Some(Thing::point([x, -y]).into());
            }
            _ => {}
        }
    }
    if name == "DamageModifiers" {
        let modifiers = scripting::damage_modifiers(world, e, k);
        return Some(
            vm.list(modifiers.into_iter().map(|m| Thing::Modifier(m).into()))
                .into(),
        );
    }
    None
}

fn character_field(vm: &mut Machine, world: &World, e: Entity, name: &str) -> Option<Value> {
    let character = world.get::<Character>(e)?;
    Some(match name {
        "Name" | "DisplayName" | "LogName" => character_name(world, e).into(),
        "SpeciesName" => Thing::identifier(&character.species).into(),
        "Prefab" => Thing::CharacterPrefab(e).into(),
        "AnimController" => Thing::Body(e).into(),
        "CharacterHealth" => Thing::Health(e).into(),
        "Params" => Thing::Params(e).into(),
        "Info" => info::info_of(world, e).map(|_| Thing::Info(e)).into(),
        "Inventory" => inventory_of(world, e).map(Thing::Inventory).into(),
        "CurrentHull" => hull(character.hull),
        "TeamID" => team(world, e),
        "Enabled" => character.enabled.into(),
        "Vitality" => return property_of(world, Target::Character(e), "health"),
        "Stun" => character.stun_value().into(),
        "IsRagdolled" => character.ragdolled.into(),
        "IsClimbing" => world.get::<Ragdoll>(e)?.anim.state.climbing().into(),
        "SelectedCharacter" => scripting::held_character(world, e)
            .map(Thing::character)
            .into(),
        "SelectedBy" => scripting::holder_of(world, e).map(Thing::character).into(),
        "IsOnPlayerTeam" => matches!(info::team_of(world, e), Team::Team1 | Team::Team2).into(),
        "HeldItems" => {
            let held = world
                .get_resource::<Inventories>()?
                .held_items(character.id);
            let held = held.into_iter().filter_map(|id| entity_of(world, id));
            vm.list(held.map(|e| Thing::item(e).into())).into()
        }
        _ => return None,
    })
}

fn body_field(vm: &mut Machine, world: &World, e: Entity, name: &str) -> Option<Value> {
    let body = world.get::<Ragdoll>(e)?;
    let limb = |k: usize| Thing::Target(Target::Limb(e, k as u16));
    Some(match name {
        "CurrentHull" => hull(body.hull),
        "InWater" => body.in_water.into(),
        "MainLimb" => body.main_limb().map(limb).into(),
        "Limbs" => vm
            .list((0..body.limbs.len()).map(|k| limb(k).into()))
            .into(),
        "Character" => Thing::character(e).into(),
        _ => return None,
    })
}

fn hull_field(vm: &mut Machine, world: &World, e: Entity, name: &str) -> Option<Value> {
    let hull = world.get::<HullState>(e)?;
    Some(match name {
        "WaterPercentage" => hull.water_percentage().into(),
        "WaterVolume" => hull.water.into(),
        "Volume" => hull.volume().into(),
        "Surface" => hull.surface.into(),
        "LethalPressure" => hull.lethal.into(),
        "WaveY" => vm.list(hull.heights.iter().map(|h| (*h).into())).into(),
        "Rect" => rectangle(&hull.rect),
        "ConnectedGaps" => vm
            .list(hull.gaps.iter().map(|g| Thing::Gap(*g).into()))
            .into(),
        _ => return None,
    })
}

fn rectangle(r: &abyssal_sim::Rect) -> Value {
    Thing::Rectangle([r.x as f32, r.y as f32, r.w as f32, r.h as f32]).into()
}

fn gap_field(world: &World, e: Entity, name: &str) -> Option<Value> {
    let gap = world.get::<GapState>(e)?;
    Some(match name {
        "IsRoomToRoom" => gap.is_room_to_room().into(),
        "Open" => gap.open_value().into(),
        "Rect" => rectangle(&gap.rect),
        "Size" => gap.size().into(),
        "Submarine" => Thing::Submarine(gap.sub).into(),
        _ => return None,
    })
}

fn affliction_field(world: &World, prefab: usize, strength: f32, name: &str) -> Option<Value> {
    Some(match name {
        "Prefab" => Thing::AfflictionPrefab(prefab).into(),
        "Strength" | "NonClampedStrength" => strength.into(),
        "Identifier" => Thing::identifier(&affliction_prefab(world, prefab)?.identifier).into(),
        "Name" => affliction_prefab(world, prefab)?.name.as_str().into(),
        _ => return None,
    })
}

// --- setting ---

/// `thing.key = value`
pub(super) fn set(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    thing: &Thing,
    key: &Value,
    value: &Value,
) -> Result<()> {
    let name = proper(&name_of(key).unwrap_or_default());
    let number = value.number().map(|v| v as f32).or(match value {
        Value::Object(Thing::Enum(_, v)) => Some(*v as f32),
        _ => None,
    });
    let done = match (thing, name.as_str()) {
        (Thing::Affliction(e, id), "Strength") => {
            let (e, id) = (*e, *id);
            let strength = number.unwrap_or(0.0);
            lend(vm, cx, |w| {
                scripting::set_affliction_strength(w, e, id, strength)
            });
            true
        }
        (Thing::Part(_), _) => true,
        (Thing::Widget(id), _) => gui::set_widget(vm, cx, *id, &name, value)?,
        (Thing::WidgetPlace(id), _) => gui::set_place(cx.world, *id, &name, value),
        (Thing::Vector(point), "X" | "Y") => {
            let mut at = point.get();
            at[usize::from(name == "Y")] = number.unwrap_or(0.0);
            point.set(at);
            true
        }
        (Thing::Target(Target::Character(e)), "TeamID") => {
            let team = match number.unwrap_or(0.0) as i32 {
                1 => Team::Team1,
                2 => Team::Team2,
                3 => Team::FriendlyNpc,
                _ => Team::None,
            };
            lend(vm, cx, |w| scripting::set_team(w, *e, team));
            true
        }
        (Thing::Target(Target::Component(e, k)), _) => {
            let kind = scripting::component_name(cx.world, *e, *k).unwrap_or_default();
            set_component(cx.world, *e, &kind.to_lowercase(), &name, number)
                || set_property(vm, cx, Target::Component(*e, *k), &name, value)
        }
        (Thing::Target(target), _) => set_property(vm, cx, *target, &name, value),
        (Thing::Params(e), _) => set_params(cx.world, *e, &name, value),
        _ => false,
    };
    if !done {
        missing(vm, cx.world, thing, &format!("{name} = "));
    }
    Ok(())
}

fn set_component(
    world: &mut World,
    e: Entity,
    kind: &str,
    name: &str,
    number: Option<f32>,
) -> bool {
    if kind != "sonar" {
        return false;
    }
    let (Some(mut sonar), Some(number)) = (world.get_mut::<SonarState>(e), number) else {
        return false;
    };
    match name {
        "Range" => sonar.set_range(number),
        "CurrentMode" => sonar.active = number == 0.0,
        _ => return false,
    }
    true
}

fn set_property(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    target: Target,
    name: &str,
    value: &Value,
) -> bool {
    let name = name.to_lowercase();
    let new = match value {
        Value::Bool(v) => Property::Bool(*v),
        Value::Str(v) => Property::Text(v.to_string()),
        Value::Number(v) => match scripting::read(cx.world, target, &name) {
            Some(Property::Int(_)) => Property::Int(*v as i32),
            _ => Property::Float(*v as f32),
        },
        Value::Object(Thing::Identifier(v)) => Property::Text(v.to_string()),
        Value::Object(Thing::Vector(v)) => Property::Vec2(v.get()),
        Value::Object(Thing::Color(v)) => Property::Color(*v),
        Value::Object(Thing::Enum(of, v)) => Property::Text(of.text(*v)),
        _ => return false,
    };
    lend(vm, cx, |w| scripting::write(w, target, &name, new))
}

/// How well others notice a character.
fn set_params(world: &mut World, e: Entity, name: &str, value: &Value) -> bool {
    let number = value.number().map(|v| v as f32);
    match name {
        "HideInSonar" => scripting::set_hidden_in_sonar(world, e, value.truthy()),
        "HideInThermalGoggles" => {
            scripting::set_hidden_in_thermal_goggles(world, e, value.truthy())
        }
        "Noise" => number.is_some_and(|v| scripting::set_noise(world, e, v)),
        "Visibility" => number.is_some_and(|v| scripting::set_visibility(world, e, v)),
        _ => false,
    }
}

// --- doing ---

/// The things of a collection.
pub(super) fn items(vm: &mut Machine, cx: &mut Stage<'_>, thing: &Thing) -> Option<Values> {
    match thing {
        Thing::Inventory(_) => {
            let all = field(vm, cx.world, thing, "AllItems")?;
            let Value::Table(all) = all else {
                return None;
            };
            Some(vm.items(all))
        }
        Thing::Collection(of) => Some(globals::elements(cx.world, of)),
        _ => None,
    }
}

fn limb_of(value: &Value) -> Option<usize> {
    match value {
        Value::Object(Thing::Target(Target::Limb(_, k))) => Some(usize::from(*k)),
        _ => None,
    }
}

fn id_of(world: &World, value: &Value) -> Option<EntityId> {
    match value {
        Value::Object(Thing::Target(target)) => scripting::id_of(world, target.entity()),
        _ => None,
    }
}

/// Who has an item in the end: a character, or the outermost container.
fn root_owner(world: &World, item: Entity) -> Option<Thing> {
    let inventories = world.get_resource::<Inventories>()?;
    let id = scripting::id_of(world, item)?;
    let holder = { inventories.owning_character_inventory(id) }
        .and_then(|i| inventories.get(i)?.owner_character());
    if let Some(holder) = holder {
        return entity_of(world, holder).map(Thing::character);
    }
    let outermost = entity_of(world, inventories.root_container(id)?)?;
    Some(Thing::item(outermost))
}

/// The items in a slot, counted from 0.
fn stack_at(world: &World, owner: EntityId, slot: f64) -> Vec<Entity> {
    let stack = || {
        let inventories = world.get_resource::<Inventories>()?;
        let first = inventories.owned_by(owner).first()?;
        inventories.get(*first)?.slots.get(slot as usize)
    };
    { stack().into_iter().flatten() }
        .filter_map(|id| entity_of(world, *id))
        .collect()
}

/// `thing.method(…)`
pub(super) fn call(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    thing: &Thing,
    method: &'static str,
    values: &[Value],
) -> Result<Values> {
    let args: Args<'_, Game> = Args {
        name: method,
        values,
    };
    let text = |i: usize| name_of(&args.get(i)).unwrap_or_default();
    let one = |value: Value| Ok(vec![value]);
    match (thing, method) {
        (Thing::Type(of), _) => globals::call(vm, cx, of, method, &args),
        (Thing::Message(message), _) if network::MESSAGE_METHODS.contains(&method) => {
            network::call_message(message, method, &args)
        }
        (Thing::Client(id), _) if network::CLIENT_METHODS.contains(&method) => {
            network::call_client(cx, *id, method, &args)
        }
        (Thing::WidgetFont(id), "MeasureString") => one(gui::measure(cx.world, *id, &text(0))),
        (Thing::Widget(id), _) if gui::METHODS.contains(&method) => {
            gui::call_widget(vm, cx, *id, method, &args)
        }
        (_, "GetType") => one(Value::text(&thing.type_name(cx.world))),
        (_, "ToString") => one(Value::text(&thing.text(cx.world))),
        (Thing::Target(Target::Item(e)), _) => match method {
            "GetComponentString" => one(component(cx.world, *e, &text(0)).into()),
            "HasTag" => one(ai::items::has_tag(cx.world, *e, &text(0)).into()),
            "Drop" => {
                let dropper = id_of(cx.world, &args.get(0));
                if let Some(item) = scripting::id_of(cx.world, *e) {
                    lend(vm, cx, |w| scripting::drop_item(w, item, dropper));
                }
                Ok(Vec::new())
            }
            "Remove" => {
                lend(vm, cx, |w| scripting::remove_item(w, *e));
                Ok(Vec::new())
            }
            "GetRootInventoryOwner" => one(root_owner(cx.world, *e).into()),
            "SendSignal" => {
                let (value, connection) = (text(0), text(1));
                let item = scripting::id_of(cx.world, *e);
                let sent = item.is_some_and(|item| {
                    lend(vm, cx, |w| {
                        scripting::send_signal(w, item, &connection, &value)
                    })
                });
                one(sent.into())
            }
            "AddTag" => {
                scripting::add_tag(cx.world, *e, &text(0));
                Ok(Vec::new())
            }
            _ => unknown(vm, cx, thing, method),
        },
        (Thing::Target(Target::Character(e)), "HasEquippedItem") => {
            let wanted = args.get(0);
            let character = cx.world.get::<Character>(*e).map(|c| c.id);
            let has = character.is_some_and(|c| {
                items_in(cx.world, c).into_iter().any(|item| {
                    let fits = match &wanted {
                        Value::Object(Thing::Target(Target::Item(i))) => *i == item,
                        name => {
                            ai::items::matches(cx.world, item, &name_of(name).unwrap_or_default())
                        }
                    };
                    let id = scripting::id_of(cx.world, item);
                    fits && id.is_some_and(|id| {
                        { cx.world.get_resource::<Inventories>() }
                            .is_some_and(|i| i.has_equipped(c, id, None))
                    })
                })
            });
            one(has.into())
        }
        (Thing::Target(Target::Character(e)), "GetSkillLevel") => {
            one(scripting::skill(cx.world, *e, &text(0).to_lowercase()).into())
        }
        (Thing::Target(Target::Character(e)), "HasAbilityFlag") => {
            let flag = match args.get(0) {
                Value::Object(Thing::Enum(of, v)) => of.text(v),
                _ => text(0),
            };
            one(scripting::has_flag(cx.world, *e, &flag.to_lowercase()).into())
        }
        (Thing::Target(Target::Character(e)), "Kill") => {
            lend(vm, cx, |w| scripting::kill(w, *e));
            Ok(Vec::new())
        }
        (Thing::Target(Target::Character(e)), "Speak") => {
            // Message, kind of message, delay, identifier, least time between two.
            let delay = args.get(2).number().unwrap_or(0.0) as f32;
            let every = args.get(4).number().unwrap_or(0.0) as f32;
            let (message, name) = (text(0), text(3));
            lend(vm, cx, |w| {
                scripting::say(w, *e, &message, delay, &name, every)
            });
            Ok(Vec::new())
        }
        (Thing::Target(Target::Hull(e)), "GetConnectedHulls") => {
            let (itself, depth) = (args.get(0).truthy(), args.number_or(1, f64::MAX)?);
            let skip_closed = args.get(2).truthy();
            let mut hulls = ai::hulls::connected(cx.world, *e, depth as usize, skip_closed);
            hulls.retain(|h| itself || h != e);
            let hulls = hulls.into_iter().map(|h| hull(Some(h)));
            one(vm.list(hulls).into())
        }
        (Thing::Health(e), _) => health(vm, cx, *e, method, &args),
        (Thing::Collection(of), _) => {
            let found = globals::element(cx.world, of, &args.get(0));
            let there = Value::Bool(!found.is_nil());
            Ok(if method == "TryGet" {
                vec![there, found]
            } else {
                vec![there]
            })
        }
        (Thing::Vector(point), _) => {
            let [x, y] = point.get();
            let length = x.hypot(y);
            match method {
                "Length" => one(length.into()),
                "LengthSquared" => one((length * length).into()),
                _ => {
                    point.set([x / length, y / length]);
                    Ok(Vec::new())
                }
            }
        }
        (Thing::Body(e), "GetLimb") => {
            let wanted = match args.get(0) {
                Value::Object(Thing::Enum(_, v)) => v,
                other => other.number().unwrap_or(0.0) as i32,
            };
            // The limb of this type: the first one, as the original remembers them.
            let limb = cx.world.get::<Ragdoll>(*e).and_then(|body| {
                let kind = { body.limbs.iter() }.find(|l| l.limb_type as i32 == wanted)?;
                body.limb_of_type(kind.limb_type)
            });
            one(limb
                .map(|k| Thing::Target(Target::Limb(*e, k as u16)))
                .into())
        }
        (Thing::Inventory(owner), "GetItemInLimbSlot") => {
            let slot = match args.get(0) {
                Value::Object(Thing::Enum(_, v)) => v as u32,
                other => other.number().unwrap_or(0.0) as u32,
            };
            let item = { cx.world.get_resource::<Inventories>() }
                .and_then(|i| i.item_in_slot(*owner, slot))
                .and_then(|id| entity_of(cx.world, id));
            one(item.map(Thing::item).into())
        }
        (Thing::Inventory(owner), "FindItemByIdentifier" | "FindItemByTag") => {
            let wanted = text(0);
            let item = items_in(cx.world, *owner).into_iter().find(|&e| {
                if method == "FindItemByTag" {
                    ai::items::has_tag(cx.world, e, &wanted)
                } else {
                    item_prefab(cx.world, e)
                        .is_some_and(|p| p.identifier.eq_ignore_ascii_case(&wanted))
                }
            });
            one(item.map(Thing::item).into())
        }
        (Thing::Inventory(owner), "GetItemAt" | "GetItemsAt") => {
            let stack = stack_at(cx.world, *owner, args.number(0)?);
            let mut items = stack.into_iter().map(|e| Value::from(Thing::item(e)));
            one(if method == "GetItemAt" {
                items.next().unwrap_or_default()
            } else {
                vm.list(items).into()
            })
        }
        (Thing::Inventory(owner), "IsFull") => {
            let whole = args.get(0).truthy();
            one(scripting::is_full(cx.world, *owner, whole).into())
        }
        (Thing::Inventory(owner), "FindIndex") => {
            let item = id_of(cx.world, &args.get(0));
            let place = { cx.world.get_resource::<Inventories>() }.and_then(|i| {
                let first = i.owned_by(*owner).first()?;
                i.get(*first)?.find(item?)
            });
            one(place.map_or(-1.0, |p| p as f64).into())
        }
        (Thing::Inventory(owner), "IsInLimbSlot") => {
            let slot = match args.get(1) {
                Value::Object(Thing::Enum(_, v)) => v as u32,
                other => other.number().unwrap_or(0.0) as u32,
            };
            let item = id_of(cx.world, &args.get(0));
            let there = { cx.world.get_resource::<Inventories>() }
                .is_some_and(|i| item.is_some_and(|item| i.has_equipped(*owner, item, Some(slot))));
            one(there.into())
        }
        (Thing::Inventory(_), "ForceRemoveFromSlot") => {
            if let Some(item) = id_of(cx.world, &args.get(0)) {
                lend(vm, cx, |w| scripting::drop_item(w, item, None));
            }
            Ok(Vec::new())
        }
        // Item, slot, and whether it may swap and combine, then the user; or item, user, slots.
        (Thing::Inventory(owner), "TryPutItem") => {
            let Some(item) = id_of(cx.world, &args.get(0)) else {
                return one(false.into());
            };
            let slot = match args.get(1) {
                Value::Number(slot) => usize::try_from(slot as i64).ok(),
                _ => None,
            };
            let user = { 1..values.len() }.find_map(|i| match args.get(i) {
                user @ Value::Object(Thing::Target(Target::Character(_))) => id_of(cx.world, &user),
                _ => None,
            });
            let owner = *owner;
            one(lend(vm, cx, |w| scripting::put_in(w, owner, item, slot, user)).into())
        }
        (Thing::AfflictionPrefab(i), "Instantiate") => {
            one(Thing::NewAffliction(*i, args.number_or(0, 0.0)? as f32).into())
        }
        (Thing::Element(element), _) => {
            let given = element.attr(&text(0)).map(str::to_owned);
            one(match (method, given) {
                (_, None) => args.get(1),
                ("GetAttributeFloat", Some(v)) => Value::from(v.trim().parse::<f64>().ok()),
                ("GetAttributeBool", Some(v)) => Value::Bool(v.trim().eq_ignore_ascii_case("true")),
                (_, Some(v)) => Value::text(&v),
            })
        }
        (Thing::Identifier(this) | Thing::Text(this), _) => {
            let (this, other) = (this.as_str().to_lowercase(), text(0).to_lowercase());
            one(match method {
                "Contains" => this.contains(&other),
                "StartsWith" => this.starts_with(&other),
                _ => this.ends_with(&other),
            }
            .into())
        }
        _ => unknown(vm, cx, thing, method),
    }
}

fn unknown(vm: &mut Machine, cx: &mut Stage<'_>, thing: &Thing, method: &str) -> Result<Values> {
    missing(vm, cx.world, thing, &format!("{method}()"));
    Ok(vec![Value::Nil])
}

fn health(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    e: Entity,
    method: &'static str,
    args: &Args<'_, Game>,
) -> Result<Values> {
    let find = |world: &World| {
        let wanted = name_of(&args.get(0)).unwrap_or_default();
        // On a limb if one is named.
        let limb = { limb_of(&args.get(1)) }.and_then(|l| scripting::limb_health(world, e, l));
        let id = world.get::<Character>(e)?.id;
        let health = world.get_resource::<Healths>()?.0.get(&id)?;
        { health.afflictions() }
            .filter(|(_, at)| limb.is_none() || *at == limb || at.is_none())
            .find(|(a, _)| {
                affliction_prefab(world, a.prefab)
                    .is_some_and(|p| p.identifier.eq_ignore_ascii_case(&wanted))
            })
            .map(|(a, _)| Thing::Affliction(e, a.id))
    };
    Ok(match method {
        "GetAllAfflictions" => {
            let all = afflictions(cx.world, e).into_iter().map(Value::from);
            vec![vm.list(all).into()]
        }
        "GetAffliction" => vec![find(cx.world).into()],
        "GetResistance" => {
            let prefab = match args.get(0) {
                Value::Object(Thing::AfflictionPrefab(i)) => i,
                other => return Err(Error::argument(1, method, "AfflictionPrefab", &other)),
            };
            let limb = match args.get(1) {
                Value::Object(Thing::Enum(_, kind)) => scripting::limb_of_kind(cx.world, e, kind),
                limb => limb_of(&limb),
            };
            vec![scripting::resistance(cx.world, e, prefab, limb).into()]
        }
        "GetAfflictionStrength" | "GetAfflictionStrengthByIdentifier" => {
            let strength = find(cx.world).and_then(|a| match a {
                Thing::Affliction(e, id) => affliction(cx.world, e, id),
                _ => None,
            });
            vec![strength.map_or(0.0, |(_, s)| s).into()]
        }
        "ReduceAfflictionOnAllLimbs" | "ReduceAfflictionOnLimb" => {
            let first = usize::from(method == "ReduceAfflictionOnLimb");
            let limb = if first == 1 {
                limb_of(&args.get(0))
            } else {
                None
            };
            let identifier = name_of(&args.get(first));
            let amount = args.number(first + 1)? as f32;
            lend(vm, cx, |w| {
                scripting::reduce_affliction(w, e, identifier.as_deref(), amount, limb);
            });
            Vec::new()
        }
        "ApplyAffliction" => {
            let (prefab, strength) = match args.get(1) {
                Value::Object(Thing::NewAffliction(prefab, strength)) => (prefab, strength),
                Value::Object(Thing::Affliction(of, id)) => {
                    affliction(cx.world, of, id).unwrap_or((usize::MAX, 0.0))
                }
                other => return Err(Error::argument(2, method, "Affliction", &other)),
            };
            let limb = limb_of(&args.get(0));
            let stacking = args.get(2);
            let stacking = stacking.is_nil() || stacking.truthy();
            lend(vm, cx, |w| {
                scripting::apply_affliction(w, e, prefab, strength, limb, stacking);
            });
            Vec::new()
        }
        _ => {
            missing(vm, cx.world, &Thing::Health(e), &format!("{method}()"));
            vec![Value::Nil]
        }
    })
}

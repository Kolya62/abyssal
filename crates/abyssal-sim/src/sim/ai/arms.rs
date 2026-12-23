// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What bots know of weapons: which carried components fight, how good each
//! is against this enemy, whether it is loaded, and loading it.
//!
//! Rules: docs/specs/ai-objectives.md §10.6 (weapon list), §10.11 (weapon
//! priority), §10.12 (reloading), §10.13 (reload time).

use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::interaction::RequirementKind;
use abyssal_content::prefabs::repair_tool::UsableIn;
use abyssal_content::prefabs::weapons::AttackDef;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::items;
use super::objectives::combat::Mode;
use crate::sim::ItemRef;
use crate::sim::characters::Character;
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::weapons::item_use::has_contained;
use crate::sim::weapons::{CompiledAttack, Weapon};

// Matches original behaviour: weapon priority factors (§10.11).
const MELEE_BONUS: f32 = 5.0;
const EMPTY_IN_HAND: f32 = 0.75;
const EMPTY: f32 = 0.5;
const ARREST_STUNNER: f32 = 5.0;
/// Weapons at least this good need no replacement.
pub const GOOD: f32 = 30.0;
/// Tag of weapons that stun.
pub const STUNNER: &str = "stunner";
const BATTERY: &str = "mobilebattery";
const HEADSET: &str = "mobileradio";

/// The kind of a weapon component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmKind {
    /// `MeleeWeapon`.
    Melee,
    /// `RangedWeapon`.
    Ranged,
    /// `RepairTool`.
    Tool,
    /// Something else that is held.
    Other,
}

/// A component with a combat priority.
#[derive(Debug, Clone, PartialEq)]
pub struct ArmDef {
    /// Component index.
    pub component: usize,
    /// Its kind.
    pub kind: ArmKind,
    /// `combatpriority` (> 0).
    pub priority: f32,
    /// `range` (px; melee weapons and tools).
    pub range: f32,
    /// `reload` (s).
    pub reload: f32,
    /// `holdtrigger`.
    pub hold_trigger: bool,
    /// `aiholdaimtimer` (s).
    pub hold_aim: f32,
    /// `usablewhenempty` (melee).
    pub usable_when_empty: bool,
    /// `preferredcontaineditems` (melee).
    pub preferred: Vec<String>,
    /// Identifiers or tags of each `Contained` requirement.
    pub needs: Vec<Vec<String>>,
    /// Where a tool works.
    pub medium: UsableIn,
    /// Skills a user should have: (skill, level).
    pub skills: Vec<(String, f32)>,
    /// The largest stun of the component's own `OnUse` effects.
    pub stun: f32,
}

/// The weapon components of every item prefab.
#[derive(Resource, Debug, Default)]
pub struct ArmDefs(pub Vec<Vec<ArmDef>>);

fn list(value: Option<&str>) -> Vec<String> {
    value
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// The largest stun of `OnUse` effects among `effects`.
fn effect_stun<'a>(effects: impl Iterator<Item = &'a abyssal_xml::Element>) -> f32 {
    effects
        .filter(|e| {
            e.attr("type")
                .is_some_and(|t| t.trim().eq_ignore_ascii_case("onuse"))
        })
        .filter_map(|e| {
            e.children_named("affliction").find(|a| {
                a.attr("identifier")
                    .is_some_and(|i| i.trim().eq_ignore_ascii_case("stun"))
            })
        })
        .filter_map(|a| {
            a.attr("strength")
                .or_else(|| a.attr("amount"))?
                .trim()
                .parse::<f32>()
                .ok()
        })
        .fold(0.0, f32::max)
}

/// Reads the weapon components of every item prefab.
pub(crate) fn build(world: &mut World, prefabs: &MapPrefabs) {
    let defs = prefabs
        .items
        .iter()
        .map(|p| {
            p.components
                .iter()
                .enumerate()
                .filter_map(|(k, c)| {
                    let el = &c.element;
                    let num = |n: &str| el.attr(n).and_then(|v| v.trim().parse::<f32>().ok());
                    let flag = |n: &str| {
                        el.attr(n)
                            .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
                    };
                    let priority = num("combatpriority").filter(|p| *p > 0.0)?;
                    let kind = match c.name.to_ascii_lowercase().as_str() {
                        "meleeweapon" => ArmKind::Melee,
                        "rangedweapon" => ArmKind::Ranged,
                        "repairtool" => ArmKind::Tool,
                        _ => ArmKind::Other,
                    };
                    let interaction = p.interaction.components.get(k);
                    let hints = &p.interaction.skill_hints;
                    let skills = if hints.is_empty() {
                        interaction.map(|i| i.skills.as_slice()).unwrap_or_default()
                    } else {
                        hints.as_slice()
                    };
                    Some(ArmDef {
                        component: k,
                        kind,
                        priority,
                        range: num("range").unwrap_or(0.0),
                        reload: num("reload").unwrap_or(match kind {
                            ArmKind::Melee => 0.5,
                            ArmKind::Ranged => 1.0,
                            _ => 0.0,
                        }),
                        hold_trigger: flag("holdtrigger"),
                        hold_aim: num("aiholdaimtimer").unwrap_or(0.0),
                        usable_when_empty: flag("usablewhenempty"),
                        preferred: list(el.attr("preferredcontaineditems")),
                        needs: interaction
                            .map(|i| {
                                i.required
                                    .iter()
                                    .filter(|r| r.kind == RequirementKind::Contained)
                                    .map(|r| r.identifiers.clone())
                                    .collect()
                            })
                            .unwrap_or_default(),
                        medium: match el
                            .attr("usablein")
                            .map(|v| v.trim().to_ascii_lowercase())
                            .as_deref()
                        {
                            Some("air") => UsableIn::Air,
                            Some("water") => UsableIn::Water,
                            Some("none") => UsableIn::None,
                            _ => UsableIn::Both,
                        },
                        skills: skills
                            .iter()
                            .map(|s| (s.identifier.clone(), s.level))
                            .collect(),
                        stun: effect_stun(el.children_named("statuseffect")),
                    })
                })
                .collect()
        })
        .collect();
    world.insert_resource(ArmDefs(defs));
}

/// A weapon component of an item.
#[derive(Debug, Clone, PartialEq)]
pub struct Arm {
    /// The item.
    pub item: Entity,
    /// Its component's data.
    pub def: ArmDef,
}

impl Arm {
    /// Every weapon component of an item.
    pub fn of(world: &World, item: Entity) -> Vec<Self> {
        let prefab = world.get::<ItemRef>(item).map(|r| r.prefab);
        prefab
            .and_then(|p| world.get_resource::<ArmDefs>()?.0.get(p))
            .into_iter()
            .flatten()
            .map(|def| Self {
                item,
                def: def.clone(),
            })
            .collect()
    }

    /// Without the rounds it needs, or with nothing usable inside.
    pub fn is_empty(&self, world: &World) -> bool {
        if !has_contained(world, self.item, self.def.component) {
            return true;
        }
        has_container(world, self.item)
            && !items::contained(world, self.item)
                .into_iter()
                .any(|i| items::condition_pct(world, i) > 0.0)
    }

    /// Ready to fight as it is.
    pub fn ready(&self, world: &World) -> bool {
        self.def.usable_when_empty || !self.is_empty(world)
    }

    fn is_stunner(&self, world: &World) -> bool {
        items::has_tag(world, self.item, STUNNER)
    }

    /// The attack a hit makes: the melee weapon's, or the loaded round's.
    fn with_attack<R>(&self, world: &World, f: impl FnOnce(&CompiledAttack) -> R) -> Option<R> {
        let w = world.get::<Weapon>(self.item)?;
        match self.def.kind {
            ArmKind::Melee => w.defs.melee_attack.as_ref().map(f),
            ArmKind::Ranged => {
                let def = w.defs.defs.ranged.as_ref()?;
                let round = crate::sim::weapons::ranged::peek_round(world, self.item, def)?;
                world
                    .get::<Weapon>(round)?
                    .defs
                    .projectile_attack
                    .as_ref()
                    .map(f)
            }
            ArmKind::Tool | ArmKind::Other => None,
        }
    }

    /// Total damage of a hit on a character (`None` without an attack).
    pub fn lethal(&self, world: &World) -> Option<f32> {
        self.with_attack(world, |a| total_damage(world, &a.def))
    }

    /// The stun a hit may cause (an estimate: conditions are not looked
    /// at).
    fn stun(&self, world: &World) -> f32 {
        self.with_attack(world, |a| {
            let own: f32 = a
                .def
                .afflictions
                .iter()
                .filter(|x| x.identifier == "stun")
                .map(|x| x.strength)
                .sum();
            a.def.stun + own + effect_stun(a.def.status_effects.iter()).max(self.def.stun)
        })
        .unwrap_or(0.0)
    }

    /// A battery fits into it.
    fn takes_battery(&self, world: &World) -> bool {
        world.get::<ItemRef>(self.item).is_some_and(|r| {
            world
                .get_resource::<crate::sim::inventory::InventoryDefs>()
                .and_then(|d| d.0.get(r.prefab))
                .is_some_and(|d| {
                    d.containers.iter().any(|c| {
                        c.containables
                            .iter()
                            .any(|x| x.identifiers.iter().any(|t| t == BATTERY))
                    })
                })
        })
    }

    /// A charged battery is inside.
    fn charged(&self, world: &World) -> bool {
        items::contained(world, self.item)
            .into_iter()
            .any(|i| items::has_tag(world, i, BATTERY) && items::condition_pct(world, i) > 0.0)
    }

    /// A melee stunner that takes a battery needs a charged one.
    fn can_stun(&self, world: &World) -> bool {
        !self.takes_battery(world) || self.charged(world)
    }

    /// Abyssal (`AiTweaks::recharge_unnamed_batteries`): a gun that names no
    /// rounds of its own but runs on a battery, which is empty.
    fn wants_battery(&self, world: &World) -> bool {
        self.def.kind == ArmKind::Ranged
            && self.def.needs.is_empty()
            && world
                .get_resource::<super::objectives::safety::AiTweaks>()
                .is_some_and(|t| t.recharge_unnamed_batteries)
            && self.takes_battery(world)
            && !self.charged(world)
    }
}

fn has_container(world: &World, item: Entity) -> bool {
    items::id_of(world, item).is_some_and(|id| {
        world
            .get_resource::<crate::sim::inventory::Inventories>()
            .is_some_and(|s| !s.owned_by(id).is_empty())
    })
}

/// Vitality the afflictions of an attack cost a character.
fn total_damage(world: &World, attack: &AttackDef) -> f32 {
    let Some(reg) = world.get_resource::<AfflictionRegistry>() else {
        return 0.0;
    };
    attack
        .afflictions
        .iter()
        .filter_map(|a| {
            let p = reg
                .0
                .prefabs
                .iter()
                .find(|p| p.identifier == a.identifier)?;
            Some(p.vitality_decrease(p.effect_at(a.strength), a.strength, 100.0))
        })
        .sum()
}

/// The carried weapons: components of the inventory's items and of what
/// these contain; not inside a prosthesis that is not worn.
pub fn carried(world: &World, character: Entity, ignored: &[(Entity, usize)]) -> Vec<Arm> {
    items::inventory_items(world, character)
        .into_iter()
        .flat_map(|i| Arm::of(world, i))
        .filter(|a| !ignored.contains(&(a.item, a.def.component)))
        .collect()
}

/// What the choice of a weapon depends on.
#[derive(Debug, Clone, Copy)]
pub struct Situation {
    /// The bot.
    pub me: Entity,
    /// The enemy.
    pub enemy: Entity,
    /// The combat mode.
    pub mode: Mode,
    /// The bot is in water.
    pub in_water: bool,
    /// The enemy is on top of the bot.
    pub prefer_melee: bool,
    /// Rounds may be fetched.
    pub seek_ammo: bool,
    /// The bot holds its current weapon.
    pub armed: bool,
}

/// How good a weapon is now (§10.11); 0 = useless.
pub fn priority(world: &World, s: &Situation, arm: &Arm) -> f32 {
    let mut p = arm.def.priority;
    if p <= 0.0 {
        return 0.0;
    }
    if arm.def.kind == ArmKind::Tool {
        let usable = match arm.def.medium {
            UsableIn::Air => !s.in_water,
            UsableIn::Water => s.in_water,
            UsableIn::Both => true,
            UsableIn::None => false,
        };
        if !usable {
            return 0.0;
        }
    }
    let melee = arm.def.kind == ArmKind::Melee;
    if s.prefer_melee && melee {
        p *= MELEE_BONUS;
    }
    if !arm.ready(world) {
        if arm.def.kind == ArmKind::Ranged && !s.seek_ammo {
            return 0.0;
        }
        p *= if s.armed { EMPTY_IN_HAND } else { EMPTY };
    }
    let enemy = world.get::<Character>(s.enemy);
    let immune = enemy
        .and_then(|c| world.get_resource::<Healths>()?.0.get(&c.id))
        .is_some_and(|h| h.params.stun_immunity);
    let down = enemy.is_some_and(|c| c.stun > 0.0 || c.incapacitated);
    let stunner = arm.is_stunner(world);
    if immune {
        if stunner {
            p /= 2.0;
        }
    } else if down && s.mode != Mode::Arrest {
        // It lies already: damage counts, not the stun.
        if let Some(lethal) = arm.lethal(world) {
            let max = lethal + 1.0;
            p = if stunner {
                max
            } else {
                let waste = 2.0 * (arm.stun(world) - lethal);
                (p - waste.max(0.0)).min(max).max(1.0)
            };
        }
    } else if s.mode == Mode::Arrest {
        if stunner {
            p *= ARREST_STUNNER;
        } else if arm.lethal(world).is_some_and(|l| arm.stun(world) < l) {
            p /= 2.0;
        }
    } else if melee && stunner && !arm.can_stun(world) {
        p = arm.lethal(world).unwrap_or(p / 2.0);
    }
    let start = p;
    for (skill, level) in &arm.def.skills {
        p -= (level - crate::sim::info::skill_level(world, s.me, skill)).max(0.0);
    }
    p.max(start / 2.0)
}

/// The best weapon of `list` and the last good ranged one (§10.11).
pub fn choose(world: &World, s: &Situation, list: &[Arm]) -> (Option<Arm>, Option<Arm>) {
    let mut best: Option<(f32, &Arm)> = None;
    let mut good = None;
    for arm in list {
        let p = priority(world, s, arm);
        if matches!(arm.def.kind, ArmKind::Tool | ArmKind::Ranged) && p >= GOOD {
            good = Some(arm.clone());
        }
        if p > best.map_or(0.0, |b| b.0) {
            best = Some((p, arm));
        }
    }
    let best = best.filter(|b| b.0 >= 1.0).map(|b| b.1.clone());
    (best, good)
}

/// What came of loading a weapon (§10.12).
#[derive(Debug, Clone, PartialEq)]
pub enum Load {
    /// Ready to use; `true` = a round was put in just now.
    Ready(bool),
    /// Empty, and nothing in the inventory fits: one of these is needed.
    Needs(Vec<String>),
    /// It cannot be loaded.
    Failed,
}

/// Loads a weapon from the inventory (§10.12).
pub fn reload(world: &mut World, me: Entity, arm: &Arm) -> Load {
    if !has_container(world, arm.item) {
        return Load::Ready(false);
    }
    if !super::nav::interactable(world, me, arm.item) {
        return Load::Failed;
    }
    // Spent rounds and empty magazines go first; only the player's crew
    // keeps them.
    let team = crate::sim::info::team_of(world, me);
    let crew = matches!(
        team,
        abyssal_content::jobs::Team::Team1 | abyssal_content::jobs::Team::Team2
    );
    for i in items::contained(world, arm.item) {
        if items::condition_pct(world, i) > 0.0 {
            continue;
        }
        if !crew {
            crate::sim::weapons::spawn::remove_item(world, i);
        } else if !super::objectives::get_item::put_any(world, me, i) {
            items::drop_item(world, me, i);
        }
    }
    let inside = items::contained(world, arm.item);
    let wanted: Option<Vec<String>> = if arm.wants_battery(world) {
        Some(vec![BATTERY.to_owned()])
    } else if arm.def.needs.is_empty() {
        (arm.def.kind == ArmKind::Melee && !arm.def.preferred.is_empty())
            .then(|| arm.def.preferred.clone())
    } else {
        arm.def
            .needs
            .iter()
            .find(|need| {
                !inside.iter().any(|&i| {
                    items::condition_pct(world, i) > 0.0
                        && need.iter().any(|t| items::matches(world, i, t))
                })
            })
            .cloned()
    };
    let mut loaded = false;
    if let Some(wanted) = &wanted {
        let round = items::inventory_items(world, me).into_iter().find(|&i| {
            i != arm.item
                && !inside.contains(&i)
                && items::condition_pct(world, i) > 0.0
                && wanted.iter().any(|t| items::matches(world, i, t))
                && !in_headset(world, i)
                && super::nav::interactable(world, me, i)
        });
        if let Some(round) = round {
            loaded = items::contain(world, me, arm.item, round);
            if !loaded && !items::in_container(world, round) {
                items::drop_item(world, me, round);
            }
        }
    }
    if arm.ready(world) {
        return Load::Ready(loaded);
    }
    match wanted {
        Some(w) => Load::Needs(w),
        None => Load::Failed,
    }
}

fn in_headset(world: &World, item: Entity) -> bool {
    items::id_of(world, item)
        .and_then(|id| {
            world
                .get_resource::<crate::sim::inventory::Inventories>()?
                .container_of(id)
        })
        .and_then(|c| items::entity_of(world, c))
        .is_some_and(|c| items::has_tag(world, c, HEADSET))
}

/// The bot has both hands.
pub fn has_both_hands(world: &World, e: Entity) -> bool {
    world
        .get::<crate::sim::characters::Ragdoll>(e)
        .is_some_and(|rd| {
            [LimbType::RightHand, LimbType::LeftHand]
                .iter()
                .all(|t| rd.limbs.iter().any(|l| l.limb_type == *t && !l.severed))
        })
}

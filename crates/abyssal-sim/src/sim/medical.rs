// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Medical treatment through the health interface: `ApplyTreatment`
//! (per-component skill roll, the order of effect types, delete-on-use),
//! the limb a drop lands on, and the entry points the client calls.
//!
//! Rules: docs/specs/medical-treatment.md §1 (terms, item attributes,
//! degree of success, skill roll), §2.1 (algorithm), §2.2 (entry points
//! and the limb), §4 (targets and the broken guard, both done by the
//! effect application in [`crate::sim::effects`]).
//!
//! The other routes (melee hits, projectiles, self use) live with their
//! components (`sim::weapons`, `sim::interaction::usage`). The client
//! treatment cooldown (0.5 s wall clock) belongs to the client; the
//! server event and its cooldown wait for networking.

use crate::sim::net::NetAction;
use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::status_effects::ActionType;
use abyssal_content::talents::program::Trigger;
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Entity, Resource, World};

use crate::EntityId;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{ApplyArgs, ItemFx, Target, apply_component_effects};
use crate::sim::interaction::{InteractionEvent, ItemInteract};
use crate::sim::talents::AbilityObject;
use crate::sim::{EntityIndex, GameId, ItemRef, Simulation, Unsynced};

/// The skill roll's draw range (§1): success iff the draw < DoS.
// Matches original behaviour: an unsynced draw in [0, 0.5).
const ROLL_MAX: f32 = 0.5;

/// The health-interface attributes of one item prefab (§1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TreatmentFact {
    /// `useinhealthinterface`.
    pub use_in_health_interface: bool,
    /// `useinhealthinterfaceminhandsrequired` (default 1).
    pub min_hands: u32,
    /// `requireamputablelimb`.
    pub require_amputable_limb: bool,
}

/// [`TreatmentFact`] by item prefab index.
#[derive(Resource, Debug, Default, Clone)]
pub struct TreatmentFacts(pub Vec<TreatmentFact>);

fn attr<'a>(p: &'a abyssal_content::prefabs::ItemPrefab, name: &str) -> Option<&'a str> {
    p.attributes
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim())
}

fn parse_bool(v: Option<&str>, default: bool) -> bool {
    v.and_then(|v| abyssal_xml::values::parse_bool(v).ok())
        .unwrap_or(default)
}

/// Reads the treatment attributes of every item prefab.
pub fn build(world: &mut World, prefabs: &MapPrefabs) {
    let facts = prefabs
        .items
        .iter()
        .map(|p| TreatmentFact {
            use_in_health_interface: parse_bool(attr(p, "useinhealthinterface"), false),
            min_hands: attr(p, "useinhealthinterfaceminhandsrequired")
                .and_then(|v| v.parse::<i64>().ok())
                .map_or(1, |v| v.clamp(0, i64::from(u32::MAX)) as u32),
            require_amputable_limb: parse_bool(attr(p, "requireamputablelimb"), false),
        })
        .collect();
    world.insert_resource(TreatmentFacts(facts));
}

/// Why a treatment was refused (§2.1 step 1, §2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreatmentRefusal {
    /// Unknown character or item.
    Unknown,
    /// The patient is dead (the drop counts as handled).
    Dead,
    /// The item cannot be used in the health interface.
    NotTreatment,
    /// The healer has fewer functional hands than the item needs
    /// (`Warning.RequiresUserIntactHand` / its plural with `[count]`).
    Hands {
        /// Hands required.
        required: u32,
    },
    /// The selected limb health has an amputable limb but none is left
    /// to amputate (`Warning.NothingToAmputate`).
    NothingToAmputate,
    /// An amputable limb must be selected (`Warning.RequiresLimbSelection`).
    RequiresLimbSelection,
}

/// Degree of success (§1): ((mean over the component's required skills of
/// healer skill − level) + 100) / 200, unclamped; 1 without skills.
pub fn degree_of_success(levels: &[(f32, f32)]) -> f32 {
    if levels.is_empty() {
        return 1.0;
    }
    let sum: f32 = levels.iter().map(|(skill, level)| skill - level).sum();
    (sum / levels.len() as f32 + 100.0) / 200.0
}

/// The skill roll (§1): `draw` in [0, 0.5) against the degree of success.
pub fn roll_succeeds(draw: f32, dos: f32) -> bool {
    draw < dos
}

/// The healer's functional hands (non-severed hand limbs; a healer with
/// locked hands cannot interact at all).
fn hand_count(rd: &Ragdoll) -> u32 {
    rd.limbs
        .iter()
        .filter(|l| !l.severed && matches!(l.limb_type, LimbType::LeftHand | LimbType::RightHand))
        .count() as u32
}

fn fact_of(world: &World, item: Entity) -> Option<TreatmentFact> {
    let prefab = world.get::<ItemRef>(item)?.prefab;
    world
        .get_resource::<TreatmentFacts>()?
        .0
        .get(prefab)
        .copied()
}

/// The amputable flag of a limb (`isamputable`).
fn amputable(rd: &Ragdoll, limb: usize) -> bool {
    limb < rd.limbs.len() && crate::sim::characters::sever::limb_severance(rd, limb).amputable
}

/// The limb health index of each limb (by its limb params).
fn health_index(rd: &Ragdoll, limb: usize) -> Option<usize> {
    let l = rd.limbs.get(limb)?;
    rd.params
        .limbs
        .iter()
        .find(|p| p.id >= 0 && p.id as usize == l.id)
        .and_then(|p| usize::try_from(p.health_index).ok())
}

/// The limb a health-window drop lands on (§2.2): with
/// `requireamputablelimb` the first amputable limb of the selected limb
/// health that is neither severed nor `replaced` by a prosthesis, else the
/// first limb of that health, else the main limb.
pub fn drop_limb(
    rd: &Ragdoll,
    limb_health: Option<usize>,
    require_amputable: bool,
    replaced: &dyn Fn(usize) -> bool,
) -> Result<Option<usize>, TreatmentRefusal> {
    let of_health = |i: usize| limb_health.is_some() && health_index(rd, i) == limb_health;
    if require_amputable {
        let found = (0..rd.limbs.len())
            .find(|&i| of_health(i) && amputable(rd, i) && !rd.limbs[i].severed && !replaced(i));
        return match found {
            Some(i) => Ok(Some(i)),
            None if (0..rd.limbs.len()).any(|i| of_health(i) && amputable(rd, i)) => {
                Err(TreatmentRefusal::NothingToAmputate)
            }
            None => Err(TreatmentRefusal::RequiresLimbSelection),
        };
    }
    Ok((0..rd.limbs.len())
        .find(|&i| of_health(i))
        .or(rd.main_limb()))
}

/// Whether a mod does the treatment itself, or wants none (`lua-mods.md` §4).
fn treatment_stopped(
    world: &mut World,
    healer: Option<Entity>,
    patient: Entity,
    item: Entity,
    limb: Option<usize>,
) -> bool {
    use crate::sim::scripting::{self, Arg};
    let healer = Arg::from(healer.map(Target::Character));
    let part = { limb.and_then(|l| u16::try_from(l).ok()) }.map(|l| Target::Limb(patient, l));
    let (item, patient) = (
        Arg::Thing(Target::Item(item)),
        Arg::Thing(Target::Character(patient)),
    );
    let names = ["user", "character", "targetLimb"];
    let args = [healer.clone(), patient.clone(), Arg::from(part)];
    let patched = scripting::before(world, scripting::APPLY_TREATMENT, |_| {
        (item.clone(), names.into_iter().zip(args).collect())
    });
    matches!(patched, Some(Err(_)))
        || scripting::stopped(world, "item.applyTreatment", |_| {
            vec![item, healer, patient, Arg::from(part)]
        })
}

/// `ApplyTreatment(healer, patient, limb)` (§2.1, steps 1, 2, 4–6; the
/// client cooldown and the network event are the caller's). `limb` is a
/// ragdoll limb index of the patient.
pub fn apply_treatment(
    world: &mut World,
    healer: Option<Entity>,
    patient: Entity,
    item: Entity,
    limb: Option<usize>,
) -> Result<(), TreatmentRefusal> {
    // 1.
    let alive = world.get::<Character>(patient).map(|c| c.alive);
    match alive {
        None => return Err(TreatmentRefusal::Unknown),
        Some(false) => return Err(TreatmentRefusal::Dead),
        Some(true) => {}
    }
    let fact = fact_of(world, item).ok_or(TreatmentRefusal::Unknown)?;
    if !fact.use_in_health_interface {
        return Err(TreatmentRefusal::NotTreatment);
    }
    if let Some(h) = healer {
        let hands = world.get::<Ragdoll>(h).map_or(0, hand_count);
        if hands < fact.min_hands {
            return Err(TreatmentRefusal::Hands {
                required: fact.min_hands,
            });
        }
    }
    if fact.require_amputable_limb && limb.is_none() {
        return Err(TreatmentRefusal::RequiresLimbSelection);
    }
    if crate::sim::net::actions::asks(world) {
        let id = |e| world.get::<GameId>(e).map(|g| g.0);
        if let (Some(item), Some(target)) = (id(item), id(patient)) {
            let asked = NetAction::Treatment { item, target, limb };
            crate::sim::net::actions::note(world, asked);
        }
        return Ok(());
    }
    if treatment_stopped(world, healer, patient, item, limb) {
        return Ok(());
    }
    // 2. The analytics sample (no gameplay effect). The prefab does not
    // record its package, so every item draws (see the spec's status).
    {
        let mut rng = world.resource_mut::<Unsynced>();
        let _ = range_f32(&mut rng.0, 0.0, 1.0);
    }
    // 4.
    let components = world
        .get::<ItemFx>(item)
        .map_or(0, |f| f.effects.components.len());
    let user = healer.and_then(|h| world.get::<Character>(h).map(|c| c.id));
    let limb_target = limb.and_then(|l| u16::try_from(l).ok().map(|l| Target::Limb(patient, l)));
    let mut delete = false;
    for k in 0..components {
        if !crate::sim::weapons::item_use::has_contained(world, item, k) {
            continue;
        }
        let dos = match healer {
            Some(h) => crate::sim::weapons::degree_of_success(world, item, k, Some(h)),
            None => {
                tracing::error!("treatment: degree of success without a healer");
                0.0
            }
        };
        let draw = {
            let mut rng = world.resource_mut::<Unsynced>();
            range_f32(&mut rng.0, 0.0, ROLL_MAX)
        };
        let success = roll_succeeds(draw, dos);
        let conditional = if success {
            ActionType::OnSuccess
        } else {
            ActionType::OnFailure
        };
        if let Some(h) = healer {
            crate::sim::interaction::push_event(
                world,
                InteractionEvent::Treated {
                    healer: h,
                    patient,
                    item,
                    component: k,
                    success,
                },
            );
        }
        let args = ApplyArgs {
            character: Some(patient),
            user,
            limb: limb_target,
            use_target: Some(Target::Character(patient)),
            ..ApplyArgs::new(1.0)
        };
        for action in [conditional, ActionType::OnUse, ActionType::OnTreatment] {
            apply_component_effects(world, item, k, action, &args);
        }
        delete |= world
            .get::<ItemInteract>(item)
            .and_then(|ii| ii.components.get(k))
            .is_some_and(|c| c.delete_on_use);
    }
    // 5. The healer's talents.
    if let Some(healer) = healer {
        let mut about = AbilityObject {
            item: Some(item),
            limb: limb_target,
            ..AbilityObject::character(patient)
        };
        crate::sim::talents::raise(world, healer, Trigger::OnApplyTreatment, &mut about);
    }
    // 6.
    if delete && world.get_entity(item).is_ok() {
        crate::sim::weapons::spawn::remove_item(world, item);
    }
    Ok(())
}

impl Simulation {
    fn med_entity(&self, id: EntityId) -> Option<Entity> {
        self.world().get_resource::<EntityIndex>()?.get(id)
    }

    /// `ApplyTreatment` with a ragdoll limb index (`medical-treatment.md`
    /// §2.1): AI rescue, network and tests.
    pub fn apply_treatment(
        &mut self,
        healer: Option<EntityId>,
        patient: EntityId,
        item: EntityId,
        limb: Option<usize>,
    ) -> Result<(), TreatmentRefusal> {
        let p = self.med_entity(patient).ok_or(TreatmentRefusal::Unknown)?;
        let i = self.med_entity(item).ok_or(TreatmentRefusal::Unknown)?;
        let h = match healer {
            Some(h) => Some(self.med_entity(h).ok_or(TreatmentRefusal::Unknown)?),
            None => None,
        };
        apply_treatment(self.world_mut(), h, p, i, limb)
    }

    /// The health window's treatment (`medical-treatment.md` §2.2): the
    /// item dropped on the window (or applied by quick use or a
    /// recommended-treatment button) lands on the limb of the selected
    /// limb health.
    pub fn treat_limb_health(
        &mut self,
        healer: EntityId,
        patient: EntityId,
        item: EntityId,
        limb_health: Option<usize>,
    ) -> Result<(), TreatmentRefusal> {
        let p = self.med_entity(patient).ok_or(TreatmentRefusal::Unknown)?;
        let i = self.med_entity(item).ok_or(TreatmentRefusal::Unknown)?;
        let h = self.med_entity(healer).ok_or(TreatmentRefusal::Unknown)?;
        if !self.world().get::<Character>(p).is_some_and(|c| c.alive) {
            return Err(TreatmentRefusal::Dead);
        }
        let fact = fact_of(self.world(), i).ok_or(TreatmentRefusal::Unknown)?;
        if !fact.use_in_health_interface {
            return Err(TreatmentRefusal::NotTreatment);
        }
        let hands = self.world().get::<Ragdoll>(h).map_or(0, hand_count);
        if hands < fact.min_hands {
            return Err(TreatmentRefusal::Hands {
                required: fact.min_hands,
            });
        }
        let rd = self
            .world()
            .get::<Ragdoll>(p)
            .ok_or(TreatmentRefusal::Unknown)?;
        let fitted = self
            .world()
            .get_resource::<crate::sim::characters::prosthetics::Prostheses>();
        let replaced = |i: usize| fitted.is_some_and(|f| f.replaced(patient, i));
        let limb = drop_limb(rd, limb_health, fact.require_amputable_limb, &replaced)?;
        apply_treatment(self.world_mut(), Some(h), p, i, limb)
    }

    /// The first item (inventory order, contained items included) with
    /// prefab `identifier` a character carries: the recommended-treatment
    /// buttons' item search (§2.2).
    pub fn carried_item(&self, character: EntityId, identifier: &str) -> Option<EntityId> {
        let store = self.inventories()?;
        let lib = self
            .world()
            .get_resource::<crate::sim::weapons::WeaponLibrary>()?;
        let inv = store.character_inventory(character)?;
        let mut queue: Vec<EntityId> = store.get(inv)?.all_items();
        let mut seen = 0;
        while seen < queue.len() && seen < 4096 {
            let id = queue[seen];
            seen += 1;
            let e = self.med_entity(id)?;
            let matches = self
                .world()
                .get::<ItemRef>(e)
                .and_then(|r| lib.facts.get(r.prefab))
                .is_some_and(|f| f.identifier.eq_ignore_ascii_case(identifier));
            if matches {
                return Some(id);
            }
            for &c in store.owned_by(id) {
                if let Some(x) = store.get(c) {
                    queue.extend(x.all_items());
                }
            }
        }
        None
    }

    /// Whether an item can be used in the health interface.
    pub fn is_treatment_item(&self, item: EntityId) -> bool {
        self.med_entity(item)
            .and_then(|e| fact_of(self.world(), e))
            .is_some_and(|f| f.use_in_health_interface)
    }

    /// Whether an entity is still there (items removed by their use).
    pub fn entity_exists(&self, id: EntityId) -> bool {
        self.med_entity(id)
            .is_some_and(|e| self.world().get::<GameId>(e).is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degree_of_success_formula() {
        assert_eq!(degree_of_success(&[]), 1.0);
        assert_eq!(degree_of_success(&[(40.0, 40.0)]), 0.5);
        assert!((degree_of_success(&[(20.0, 40.0)]) - 0.4).abs() < 1e-6);
        assert!((degree_of_success(&[(200.0, 40.0)]) - 1.3).abs() < 1e-6);
        // Mean of several skills.
        assert!((degree_of_success(&[(50.0, 40.0), (10.0, 40.0)]) - 0.45).abs() < 1e-6);
    }

    #[test]
    fn skill_roll_boundaries() {
        // DoS 0.5: every draw in [0, 0.5) succeeds.
        assert!(roll_succeeds(0.499_999, 0.5));
        assert!(roll_succeeds(0.0, 0.5));
        // DoS 0 always fails; 0.25 is the threshold.
        assert!(!roll_succeeds(0.0, 0.0));
        assert!(roll_succeeds(0.249, 0.25));
        assert!(!roll_succeeds(0.25, 0.25));
    }
}

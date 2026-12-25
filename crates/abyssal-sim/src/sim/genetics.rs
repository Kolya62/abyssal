// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Alien genes: refining and combining them in the research station, what
//! they do to the character whose splicer holds them, and taint.
//! Rules: `docs/specs/genetics.md` §2–§5, §8.

use std::sync::Arc;

use abyssal_content::prefabs::ItemPrefab;
use abyssal_content::prefabs::genetics::GeneDef;
use abyssal_content::prefabs::inventory::slot;
use abyssal_content::status_effects::ActionType;
use abyssal_content::talents::stats::StatType;
use abyssal_core::random::{random_index, range_f32};
use abyssal_xml::format::bool_s;
use abyssal_xml::{Element, values};
use bevy_ecs::prelude::{Component, Entity, World};

use super::characters::Character;
use super::characters::health::{
    AfflictionRegistry, AttackAffliction, CauseOfDeathType, Healths, with_healths,
};
use super::effects::{ApplyArgs, apply_component_effects, apply_item_effects};
use super::inventory::{Inventories, InventoryDefs, PutOptions, with_world_inventories};
use super::weapons::{degree_of_success, entity_of, gid};
use super::{ItemCondition, ItemRef, Simulation, Unsynced};
use crate::EntityId;

// Matches original behaviour: genetics.md §3.3, §3.5.
const GOOD_QUALITY: f32 = 80.0;
const MOST_TAINT: f32 = 0.99;
const SKILLED_TAINT: f32 = 0.25;

/// The state of a gene.
#[derive(Component, Debug, Clone)]
pub struct Gene {
    /// Prefab data.
    pub def: Arc<GeneDef>,
    /// `effect`, `taintedeffect` of this gene.
    names: [String; 2],
    /// Its affliction (registry index), drawn when first needed.
    affliction: Option<usize>,
    /// The identifier of its drawback, once drawn.
    drawback: Option<String>,
    /// Tainted.
    pub tainted: bool,
    /// Death taints it.
    pub taints_on_death: bool,
    /// Refining with a perfect gene cleans it.
    pub can_be_cleaned: bool,
    /// It is in effect.
    active: bool,
    /// Whose body it changes.
    wearer: Option<Entity>,
}

/// What two genes make together (§3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mixing {
    /// They do not go together.
    Nothing,
    /// One better gene.
    Refined,
    /// One gene with two effects.
    Combined,
}

/// The rule of §3.1: whether each gene is a combined one, and whether they
/// share a species.
pub fn mixing(combined: [bool; 2], shared: bool) -> Mixing {
    match (combined, shared) {
        ([true, true], _) => Mixing::Nothing,
        (_, true) => Mixing::Refined,
        ([false, false], false) => Mixing::Combined,
        _ => Mixing::Nothing,
    }
}

/// The quality after refining (§3.3).
pub fn refined_quality(q: [f32; 2], def: &GeneDef, extra: f32, one_combined: bool) -> f32 {
    let [low, high] = def.refine_bonus;
    let k = (q[0].min(q[1]) / GOOD_QUALITY).clamp(0.0, 1.0);
    let bonus = low + (high - low) * k + extra;
    q[0].max(q[1]) + if one_combined { bonus / 2.0 } else { bonus }
}

/// The probability that refining taints (§3.5); `skill` = degree of
/// success.
pub fn refining_taint(best_quality: f32, skill: f32) -> f32 {
    let p = MOST_TAINT * best_quality / 100.0;
    (p * (1.0 + (SKILLED_TAINT - 1.0) * skill)).clamp(0.0, 1.0)
}

/// Gives a loaded or created item its gene.
pub(crate) fn item_loaded(
    world: &mut World,
    e: Entity,
    prefab: &ItemPrefab,
    record: &crate::entities::Item,
) {
    let Some(def) = &prefab.gene else { return };
    let mut gene = Gene {
        names: [def.effect.clone(), def.drawback.clone()],
        affliction: None,
        drawback: None,
        tainted: def.tainted,
        taints_on_death: def.taints_on_death,
        can_be_cleaned: def.can_be_cleaned,
        active: false,
        wearer: None,
        def: def.clone(),
    };
    if let Some(el) = record
        .components
        .get(def.component)
        .and_then(Option::as_ref)
    {
        gene.load(el);
    }
    world.entity_mut(e).insert(gene);
}

impl Gene {
    /// Applies a saved component element (§8).
    pub(crate) fn load(&mut self, el: &Element) {
        let flag = |name: &str| el.attr(name).and_then(|v| values::parse_bool(v).ok());
        // The saved affliction is not read back: the prefab's was drawn
        // when the item was made (§2).
        if let Some(v) = el.attr("taintedeffect") {
            v.trim().clone_into(&mut self.names[1]);
        }
        self.tainted = flag("tainted").unwrap_or(self.tainted);
        self.taints_on_death = flag("settaintedondeath").unwrap_or(self.taints_on_death);
        self.can_be_cleaned = flag("canbeuntainted").unwrap_or(self.can_be_cleaned);
        self.drawback = el
            .attr("selectedtaintedeffect")
            .map(|v| v.trim().to_owned())
            .filter(|v| self.tainted && !v.is_empty());
    }

    /// It changes somebody's body.
    pub fn active(&self) -> bool {
        self.active
    }

    /// The identifier of its drawback.
    pub fn drawback(&self) -> Option<&str> {
        self.drawback.as_deref()
    }

    /// The saved attributes that a round changes (§8).
    pub fn saved(&self) -> [(&'static str, String, &'static str); 2] {
        [
            ("Tainted", bool_s(self.tainted).to_owned(), "False"),
            (
                "SelectedTaintedEffect",
                self.drawback.clone().unwrap_or_default(),
                "",
            ),
        ]
    }
}

fn gene(world: &World, e: Entity) -> Option<&Gene> {
    world.get::<Gene>(e)
}

fn quality(world: &World, e: Entity) -> (f32, f32) {
    world
        .get::<ItemCondition>(e)
        .map_or((0.0, 100.0), |c| (c.value, c.max))
}

/// The gene inside a gene (§2).
pub fn inner(world: &World, e: Entity) -> Option<Entity> {
    let store = world.get_resource::<Inventories>()?;
    let own = store.get(store.own(gid(world, e)?)?)?;
    own.all_items()
        .into_iter()
        .filter_map(|i| entity_of(world, i))
        .find(|&i| gene(world, i).is_some())
}

fn combined(world: &World, e: Entity) -> bool {
    if inner(world, e).is_some() {
        return true;
    }
    world
        .get_resource::<Inventories>()
        .zip(gid(world, e))
        .and_then(|(s, id)| s.get(s.parent(id)?)?.owner_item())
        .and_then(|o| entity_of(world, o))
        .is_some_and(|outer| gene(world, outer).is_some() && inner(world, outer) == Some(e))
}

/// The prefabs of a gene and of the one inside it.
fn species(world: &World, e: Entity) -> Vec<usize> {
    std::iter::once(e)
        .chain(inner(world, e))
        .filter_map(|e| world.get::<ItemRef>(e).map(|r| r.prefab))
        .collect()
}

/// What two genes make together.
pub fn result_of(world: &World, a: Entity, b: Entity) -> Mixing {
    if gene(world, a).is_none() || gene(world, b).is_none() {
        return Mixing::Nothing;
    }
    let other = species(world, b);
    let shared = species(world, a).iter().any(|s| other.contains(s));
    mixing([combined(world, a), combined(world, b)], shared)
}

fn stat(world: &World, user: Option<Entity>, stat: StatType) -> f32 {
    user.map_or(0.0, |u| super::info::stat_value(world, u, stat.key()))
}

/// The probability that refining these two taints them (§3.5).
pub fn taint_risk(world: &World, a: Entity, b: Entity, user: Option<Entity>) -> f32 {
    let (Some(g), Some(user)) = (gene(world, a), user) else {
        return 1.0;
    };
    let best = quality(world, a).0.max(quality(world, b).0);
    refining_taint(
        best,
        degree_of_success(world, a, g.def.component, Some(user)),
    )
}

fn set_quality(world: &mut World, e: Entity, value: f32) {
    if let Some(mut c) = world.get_mut::<ItemCondition>(e) {
        c.value = value.clamp(0.0, c.max);
    }
}

fn put_inside(world: &mut World, outer: Entity, item: Entity) {
    let (Some(o), Some(i)) = (gid(world, outer), gid(world, item)) else {
        return;
    };
    let ok = with_world_inventories(world, |s, f| {
        s.own(o)
            .is_some_and(|inv| s.put_auto(f, i, inv, None, None, PutOptions::default()))
    });
    if ok != Some(true) {
        tracing::warn!("a gene does not fit into another one");
    }
}

/// The chance that combining taints: certain without the talent (§3.4).
fn combining_risk(world: &World, user: Option<Entity>) -> f32 {
    let less = StatType::GeneticMaterialTaintedProbabilityReductionOnCombine;
    if user.is_none() {
        return 1.0;
    }
    (1.0 - stat(world, user, less)).clamp(0.0, 1.0)
}

/// Refines or combines gene `this` with `other` (§3.2–§3.5). Returns the
/// result and the gene that is used up.
pub(crate) fn mix(
    world: &mut World,
    this: Entity,
    other: Entity,
    user: Option<Entity>,
) -> (Mixing, Option<Entity>) {
    let result = result_of(world, this, other);
    let Some(def) = gene(world, this).map(|g| g.def.clone()) else {
        return (Mixing::Nothing, None);
    };
    let random = {
        let [a, b] = def.random_bonus;
        range_f32(&mut world.resource_mut::<Unsynced>().0, a, b)
    };
    let extra = random + stat(world, user, StatType::GeneticMaterialRefineBonus);
    let (q1, m1) = quality(world, this);
    let (q2, m2) = quality(world, other);
    let perfect = q1 >= m1 || q2 >= m2;
    let mut used_up = None;
    let risk = match result {
        Mixing::Nothing => return (result, None),
        Mixing::Refined => {
            let was = [combined(world, this), combined(world, other)];
            let new = refined_quality([q1, q2], &def, extra, was[0] || was[1]);
            used_up = Some(other);
            if !was[0]
                && was[1]
                && let Some(nested) = inner(world, other)
            {
                let prefab = |e| world.get::<ItemRef>(e).map(|r: &ItemRef| r.prefab);
                if prefab(this) == prefab(other) {
                    put_inside(world, this, nested);
                } else {
                    put_inside(world, this, other);
                    take_out(world, other, nested);
                    used_up = Some(nested);
                }
            }
            set_quality(world, this, new);
            if let Some(nested) = inner(world, this) {
                set_quality(world, nested, new);
            }
            taint_risk(world, this, other, user)
        }
        Mixing::Combined => {
            let new = (q1 + q2) / 2.0 + extra;
            set_quality(world, this, new);
            set_quality(world, other, new);
            put_inside(world, this, other);
            combining_risk(world, user)
        }
    };
    if perfect && gene(world, this).is_some_and(|g| g.can_be_cleaned) {
        set_tainted(world, this, false);
        if let Some(nested) = inner(world, this) {
            set_tainted(world, nested, false);
        }
    } else if risk >= range_f32(&mut world.resource_mut::<Unsynced>().0, 0.0, 1.0) {
        set_tainted(world, this, true);
    }
    (result, used_up)
}

fn take_out(world: &mut World, outer: Entity, item: Entity) {
    if let (Some(o), Some(i)) = (gid(world, outer), gid(world, item)) {
        with_world_inventories(world, |s, f| {
            if let Some(inv) = s.own(o) {
                s.remove(f, i, inv);
            }
        });
    }
}

/// Draws an affliction by identifier or type.
fn draw(world: &mut World, name: &str) -> Option<usize> {
    let reg = world.get_resource::<AfflictionRegistry>()?.0.clone();
    let list: Vec<usize> = (0..reg.prefabs.len())
        .filter(|&i| !name.is_empty() && reg.prefabs[i].matches(name))
        .collect();
    let i = random_index(&mut world.resource_mut::<Unsynced>().0, list.len())?;
    Some(list[i])
}

/// The gene's affliction and, tainted, its drawback (registry indices).
fn afflictions(world: &mut World, e: Entity) -> [Option<usize>; 2] {
    let Some(g) = gene(world, e) else {
        return [None; 2];
    };
    let (mut effect, tainted, drawback) = (g.affliction, g.tainted, g.drawback.clone());
    let names = g.names.clone();
    if effect.is_none() {
        effect = draw(world, &names[0]);
        if effect.is_none() && world.contains_resource::<AfflictionRegistry>() {
            tracing::warn!("no affliction \"{}\" for a gene", names[0]);
        }
    }
    let index = |world: &World, id: &str| world.get_resource::<AfflictionRegistry>()?.0.index(id);
    let bad = match drawback {
        _ if !tainted => None,
        Some(id) => index(world, &id),
        None => draw(world, &names[1]),
    };
    let id = bad.and_then(|b| {
        let reg = world.get_resource::<AfflictionRegistry>()?;
        Some(reg.0.prefabs.get(b)?.identifier.clone())
    });
    if let Some(mut g) = world.get_mut::<Gene>(e) {
        g.affliction = effect;
        if id.is_some() {
            g.drawback = id;
        }
    }
    [effect, bad]
}

/// Taints or cleans a gene (§2).
pub fn set_tainted(world: &mut World, e: Entity, on: bool) {
    let Some(mut g) = world.get_mut::<Gene>(e) else {
        return;
    };
    g.tainted = on;
    g.drawback = None;
    let (affliction, wearer) = (g.affliction, g.wearer);
    if on {
        afflictions(world, e);
    } else if let (Some(a), Some(w)) = (affliction, wearer) {
        // Matches original behaviour: the gene's own effect goes, not the
        // drawback (§2).
        set_strength(world, w, a, 0.0);
    }
}

/// The affliction that counts for the network: the drawback of a tainted gene, else its own
/// effect; `None` before it was drawn.
pub(crate) fn shown_affliction(world: &World, e: Entity) -> Option<(bool, Option<usize>)> {
    let g = gene(world, e)?;
    let affliction = if g.tainted {
        let reg = world.get_resource::<AfflictionRegistry>()?;
        g.drawback.as_deref().and_then(|id| reg.0.index(id))
    } else {
        g.affliction
    };
    Some((g.tainted, affliction))
}

/// A gene as a server tells it: tainted or not, and what it does.
pub(crate) fn told(world: &mut World, e: Entity, tainted: bool, affliction: Option<usize>) {
    let name = affliction.and_then(|a| {
        let reg = world.get_resource::<AfflictionRegistry>()?;
        Some(reg.0.prefabs.get(a)?.identifier.clone())
    });
    let Some(mut g) = world.get_mut::<Gene>(e) else {
        return;
    };
    g.tainted = tainted;
    if tainted {
        g.drawback = name;
    } else {
        g.drawback = None;
        g.affliction = affliction;
    }
}

/// Sets the strength of an affliction the character has.
pub(crate) fn set_strength(world: &mut World, character: Entity, affliction: usize, strength: f32) {
    with_healths(world, &[character], |hc, _, _, _, _| {
        let slot = hc.health.slots().into_iter().find(|&s| {
            hc.health
                .entry(s)
                .is_some_and(|e| e.aff.prefab == affliction)
        });
        if let Some(slot) = slot {
            hc.health.set_strength(hc.reg, slot, strength, hc.out);
        }
    });
}

/// The strength of an affliction from all active genes of a character
/// (§4.1); `bad`: as a drawback.
fn total_strength(world: &World, character: Entity, affliction: usize, bad: bool) -> f32 {
    let Some(reg) = world.get_resource::<AfflictionRegistry>() else {
        return 0.0;
    };
    let Some(prefab) = reg.0.prefabs.get(affliction) else {
        return 0.0;
    };
    super::ai::items::inventory_items(world, character)
        .into_iter()
        .filter(|&i| {
            gene(world, i).is_some_and(|g| {
                g.active
                    && if bad {
                        g.drawback
                            .as_ref()
                            .is_some_and(|d| d.eq_ignore_ascii_case(&prefab.identifier))
                    } else {
                        g.affliction == Some(affliction)
                    }
            })
        })
        .map(|i| {
            let (v, m) = quality(world, i);
            if m > 0.0 {
                v / m * prefab.max_strength
            } else {
                0.0
            }
        })
        .sum()
}

/// Gives the wearer an affliction of exactly this strength (§4 step 2).
fn afflict(world: &mut World, character: Entity, affliction: usize, strength: f32) {
    with_healths(world, &[character], |hc, _, _, _, _| {
        let t = AttackAffliction::new(affliction, strength);
        hc.health
            .apply_affliction(hc.reg, hc.rng, hc.body, hc.out, None, &t, true);
        let slot = hc.health.slots().into_iter().find(|&s| {
            hc.health
                .entry(s)
                .is_some_and(|e| e.aff.prefab == affliction)
        });
        if let Some(a) = slot.and_then(|s| hc.health.aff_mut(s)) {
            a.set_strength_raw(&hc.reg.prefabs[affliction], strength);
        }
    });
}

fn effect_args(world: &World, character: Entity) -> ApplyArgs {
    ApplyArgs {
        character: Some(character),
        user: gid(world, character),
        ..ApplyArgs::new(1.0)
    }
}

/// A gene takes effect on a character (§4).
pub(crate) fn equip(world: &mut World, e: Entity, character: Entity) {
    let Some(mut g) = world.get_mut::<Gene>(e) else {
        return;
    };
    g.active = true;
    if g.wearer.is_some() {
        return;
    }
    let k = g.def.component;
    let [effect, bad] = afflictions(world, e);
    if let Some(a) = effect {
        if let Some(mut g) = world.get_mut::<Gene>(e) {
            g.wearer = Some(character);
        }
        let args = effect_args(world, character);
        apply_component_effects(world, e, k, ActionType::OnWearing, &args);
        let strength = total_strength(world, character, a, false);
        afflict(world, character, a, strength);
    }
    if let Some(a) = bad {
        let strength = total_strength(world, character, a, true);
        afflict(world, character, a, strength);
        if let Some(mut g) = world.get_mut::<Gene>(e) {
            g.wearer = Some(character);
        }
    }
    for i in super::ai::items::contained(world, e) {
        equip(world, i, character);
    }
}

/// The gene is where it has to be to work (§5.1 step 2).
fn in_place(world: &World, e: Entity, character: Entity) -> bool {
    let (Some(store), Some(c), Some(id)) = (
        world.get_resource::<Inventories>(),
        gid(world, character),
        gid(world, e),
    ) else {
        return false;
    };
    store.has_equipped(c, id, None)
        || store
            .root_container(id)
            .is_some_and(|root| store.has_equipped(c, root, Some(slot::HEALTH_INTERFACE)))
}

/// The update of an active gene (§5.1).
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some((wearer, taints)) = gene(world, e)
        .filter(|g| g.active)
        .and_then(|g| Some((g.wearer?, g.taints_on_death && !g.tainted)))
    else {
        return;
    };
    if world.get::<Character>(wearer).is_none() {
        // The body is gone.
        if let Some(mut g) = world.get_mut::<Gene>(e) {
            g.active = false;
            g.wearer = None;
        }
        return;
    }
    if taints && died(world, wearer) {
        set_tainted(world, e, true);
    }
    if in_place(world, e, wearer) {
        return;
    }
    let neighbours: Vec<Entity> = world
        .get_resource::<Inventories>()
        .zip(gid(world, e))
        .and_then(|(s, id)| entity_of(world, s.root_container(id)?))
        .map(|root| super::ai::items::contained(world, root))
        .unwrap_or_default();
    deactivate(world, e);
    for n in neighbours {
        if n != e && gene(world, n).is_some_and(|g| g.active) {
            deactivate(world, n);
        }
    }
    let args = effect_args(world, wearer);
    apply_item_effects(world, e, ActionType::OnSevered, &args);
}

fn died(world: &World, c: Entity) -> bool {
    world.get::<Character>(c).is_some_and(|x| {
        !x.alive
            && !world
                .get_resource::<Healths>()
                .and_then(|h| h.0.get(&x.id))
                .and_then(|h| h.cause_of_death.as_ref())
                .is_some_and(|c| c.kind == CauseOfDeathType::Disconnected)
    })
}

/// §5.2.
fn deactivate(world: &mut World, e: Entity) {
    let [effect, bad] = afflictions(world, e);
    let Some(mut g) = world.get_mut::<Gene>(e) else {
        return;
    };
    g.active = false;
    let wearer = g.wearer.take();
    if let Some(w) = wearer {
        for (a, bad) in [(effect, false), (bad, true)] {
            if let Some(a) = a {
                let left = total_strength(world, w, a, bad);
                set_strength(world, w, a, left);
            }
        }
    }
    if let Some(i) = inner(world, e) {
        deactivate(world, i);
    }
}

/// The body of a dead character goes away: its genes are torn out (§5.4).
pub(crate) fn body_removed(world: &mut World, character: Entity) {
    let args = effect_args(world, character);
    for i in super::ai::items::inventory_items(world, character) {
        if gene(world, i).is_some() {
            apply_item_effects(world, i, ActionType::OnSevered, &args);
        }
    }
}

/// What the interface shows of a gene (§6).
#[derive(Debug, Clone, PartialEq)]
pub struct GeneView {
    /// Text key of the species' name.
    pub species_name: String,
    /// Prefab.
    pub prefab: usize,
    /// Tainted.
    pub tainted: bool,
    /// The number of its description.
    pub value: i32,
    /// The drawback (developer mode).
    pub drawback: Option<String>,
}

fn view(world: &World, e: Entity) -> Option<GeneView> {
    let g = gene(world, e)?;
    let (v, m) = quality(world, e);
    let share = if m > 0.0 { v / m } else { 0.0 };
    let [a, b] = g.def.tooltip_value;
    Some(GeneView {
        species_name: g.def.species_name.clone(),
        prefab: world.get::<ItemRef>(e)?.prefab,
        tainted: g.tainted,
        value: (a + (b - a) * share) as i32,
        drawback: g.drawback.clone(),
    })
}

impl Simulation {
    /// A gene, followed by the one inside it; empty for other items.
    pub fn genes(&self, id: EntityId) -> Vec<GeneView> {
        let world = self.world();
        entity_of(world, id)
            .filter(|&e| gene(world, e).is_some())
            .into_iter()
            .flat_map(|e| std::iter::once(e).chain(inner(world, e)))
            .filter_map(|e| view(world, e))
            .collect()
    }

    /// The state of a gene.
    pub fn gene(&self, id: EntityId) -> Option<&Gene> {
        gene(self.world(), entity_of(self.world(), id)?)
    }

    /// What two genes would make, and the risk of tainting them (0…1).
    pub fn gene_mixing(
        &self,
        this: EntityId,
        other: EntityId,
        user: Option<EntityId>,
    ) -> Option<(Mixing, f32)> {
        let world = self.world();
        let (a, b) = (entity_of(world, this)?, entity_of(world, other)?);
        if gene(world, a).is_none() || gene(world, b).is_none() {
            return None;
        }
        let user = user.and_then(|u| entity_of(world, u));
        let mixing = result_of(world, a, b);
        let risk = match mixing {
            Mixing::Nothing => 0.0,
            Mixing::Refined => taint_risk(world, a, b, user),
            Mixing::Combined => combining_risk(world, user),
        };
        Some((mixing, risk))
    }

    /// Taints or cleans a gene (console command). False for other items.
    pub fn set_gene_tainted(&mut self, id: EntityId, on: bool) -> bool {
        let Some(e) = entity_of(self.world(), id).filter(|&e| gene(self.world(), e).is_some())
        else {
            return false;
        };
        set_tainted(self.world_mut(), e, on);
        true
    }

    /// Name of the item prefab a gene view speaks of.
    pub fn gene_prefab(&self, view: &GeneView) -> Option<String> {
        self.world()
            .get_resource::<InventoryDefs>()?
            .0
            .get(view.prefab)
            .map(|d| d.identifier.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def() -> GeneDef {
        let el = abyssal_xml::Document::parse("<GeneticMaterial/>").expect("xml");
        GeneDef::parse(&el.root, 0)
    }

    #[test]
    fn which_genes_go_together() {
        assert_eq!(mixing([true, true], true), Mixing::Nothing);
        assert_eq!(mixing([false, false], true), Mixing::Refined);
        assert_eq!(mixing([false, false], false), Mixing::Combined);
        assert_eq!(mixing([true, false], true), Mixing::Refined);
        assert_eq!(mixing([false, true], false), Mixing::Nothing);
    }

    #[test]
    fn good_genes_refine_better() {
        let d = def();
        assert_eq!(refined_quality([0.0, 10.0], &d, 0.0, false), 13.0);
        assert_eq!(refined_quality([50.0, 40.0], &d, 0.0, false), 64.0);
        assert_eq!(refined_quality([80.0, 60.0], &d, 0.0, false), 99.5);
        assert_eq!(refined_quality([90.0, 80.0], &d, 0.0, false), 115.0);
        assert_eq!(refined_quality([50.0, 40.0], &d, 10.0, true), 62.0);
    }

    #[test]
    fn skill_lowers_the_risk() {
        assert!((refining_taint(100.0, 0.0) - 0.99).abs() < 1e-6);
        assert!((refining_taint(100.0, 0.5) - 0.61875).abs() < 1e-6);
        assert!((refining_taint(50.0, 0.85) - 0.179_437_5).abs() < 1e-6);
        // More than enough skill for anything.
        assert_eq!(refining_taint(100.0, 2.0), 0.0);
    }
}

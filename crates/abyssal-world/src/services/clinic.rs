// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The medical clinic: who can be treated, what each affliction costs, the
//! pending heals and healing for money.
//!
//! Rules: `docs/specs/campaign-ui/04-medical-clinic.md` §1, §3, §4.2, §6,
//! §9; with a server `docs/specs/net-campaign.md` §8: the list is one for all, the server looks up what
//! a client wants to add, and a client changes nothing before it is told ([`told`]).

pub mod told;

use abyssal_content::afflictions::{AfflictionPrefab, AfflictionPrefabs};
use abyssal_content::jobs::Team;
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::health::CharacterHealth;

use crate::campaign::asks::{CampaignAsk, ClinicAsk};
use crate::campaign::round_state::CampaignRole;
use crate::round::{RoundContent, RoundView};

// Matches original behaviour: the largest discount of a friendly faction
// (`04-medical-clinic.md` §1).
const MOST_DISCOUNT: f32 = 0.1;

/// An affliction as the clinic lists it: every limb together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Treatment {
    /// Affliction identifier.
    pub affliction: String,
    /// Strength, all limbs together.
    pub strength: u16,
    /// Price.
    pub price: u16,
    /// Vitality it takes.
    pub vitality: i32,
}

/// The pending heals of one patient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Who: the identity hash of the original name, which outlives rounds
    /// and nicknames.
    pub patient: i32,
    /// The treatments in the order they were added.
    pub treatments: Vec<Treatment>,
}

/// The pending heals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clinic {
    /// Entries, the last changed one at the end.
    pub pending: Vec<Entry>,
    /// On a client: whom the server tells about, and what it has said.
    pub(crate) watched: Option<Watched>,
    /// On a client: what came of healing, until the window has shown it.
    pub(crate) outcome: Option<Healed>,
}

/// Somebody a client's window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Watched {
    patient: i32,
    /// What the server says they can be treated for, once it has.
    treatments: Option<Vec<Treatment>>,
}

/// Somebody the clinic can treat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Patient {
    /// The character.
    pub character: EntityId,
    /// Their name in [`Entry::patient`].
    pub identity: i32,
    /// Vitality in percent.
    pub health: f32,
}

/// The result of healing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Healed {
    /// Paid and healed.
    Done,
    /// The outpost is fighting the crew.
    Refused,
    /// Not enough money.
    TooExpensive,
}

impl Clinic {
    /// The entry of a patient.
    pub fn entry(&self, patient: i32) -> Option<&Entry> {
        self.pending.iter().find(|e| e.patient == patient)
    }

    /// A treatment is pending.
    pub fn is_pending(&self, patient: i32, affliction: &str) -> bool {
        self.entry(patient)
            .is_some_and(|e| e.treatments.iter().any(|t| t.is(affliction)))
    }

    /// Adds treatments to a patient's entry, which moves to the end;
    /// nothing changes when one of them is there already.
    pub fn add(&mut self, patient: i32, treatments: &[Treatment]) {
        if treatments
            .iter()
            .any(|t| self.is_pending(patient, &t.affliction))
        {
            return;
        }
        let mut all = self
            .entry(patient)
            .map(|e| e.treatments.clone())
            .unwrap_or_default();
        all.extend_from_slice(treatments);
        self.replace(patient, all);
    }

    fn replace(&mut self, patient: i32, treatments: Vec<Treatment>) {
        self.pending.retain(|e| e.patient != patient);
        self.pending.push(Entry {
            patient,
            treatments,
        });
    }

    /// Takes a treatment out; an entry without any goes too.
    pub fn remove(&mut self, patient: i32, affliction: &str) {
        for e in self.pending.iter_mut().filter(|e| e.patient == patient) {
            e.treatments.retain(|t| !t.is(affliction));
        }
        self.pending.retain(|e| !e.treatments.is_empty());
    }

    /// The price of everything pending.
    pub fn total(&self) -> i32 {
        self.pending
            .iter()
            .flat_map(|e| &e.treatments)
            .map(|t| i32::from(t.price))
            .fold(0, i32::wrapping_add)
    }
}

impl Treatment {
    /// It is for this affliction.
    pub fn is(&self, affliction: &str) -> bool {
        self.affliction.eq_ignore_ascii_case(affliction)
    }
}

/// The clinic treats this affliction at this strength.
pub fn healable(p: &AfflictionPrefab, strength: f32) -> bool {
    let shown = p
        .show_icon_to_others_threshold
        .min(p.show_in_health_scanner_threshold);
    p.healable_in_medical_clinic && strength > shown.max(0.0)
}

/// How the current location changes a price; `None`: it has no outpost.
fn terms(view: &RoundView<'_>, content: &RoundContent) -> Option<(f32, f32)> {
    let l = super::location(view)?;
    let outpost = content
        .map
        .location_type(&l.location_type)
        .is_some_and(|t| t.has_outpost);
    let let_off = super::discount(view, content, MOST_DISCOUNT);
    outpost.then_some((1.0 - let_off, l.price_multiplier))
}

fn adjusted(price: i32, terms: Option<(f32, f32)>) -> i32 {
    match terms {
        Some((rate, multiplier)) => f64::from(rate * price as f32 * multiplier).ceil() as i32,
        None => i32::MAX,
    }
}

/// Puts one more affliction into a list (§3): the prices are 16-bit
/// numbers that wrap.
fn collect(
    list: &mut Vec<Treatment>,
    p: &AfflictionPrefab,
    strength: f32,
    vitality: f32,
    terms: Option<(f32, f32)>,
) {
    let base = p.base_heal_cost as f32;
    match list.iter().position(|t| t.is(&p.identifier)) {
        // The same on another limb: it moves to the end of the list.
        Some(i) => {
            let mut t = list.remove(i);
            let raw = (base + p.heal_cost_multiplier * strength) as i32;
            t.strength = t.strength.wrapping_add(strength as i32 as u16);
            t.price = t.price.wrapping_add(adjusted(raw, terms) as u16);
            list.push(t);
        }
        None => {
            let whole = strength.ceil() as i32 as u16;
            let raw = (base + f32::from(whole) * p.heal_cost_multiplier) as i32 as u16;
            list.push(Treatment {
                affliction: p.identifier.clone(),
                strength: whole,
                price: adjusted(i32::from(raw), terms) as u16,
                vitality: vitality as i32,
            });
        }
    }
}

fn all_treatments(
    health: &CharacterHealth,
    prefabs: &AfflictionPrefabs,
    terms: Option<(f32, f32)>,
) -> Vec<Treatment> {
    let mut list = Vec::new();
    for (a, _) in health.afflictions() {
        let Some(p) = prefabs.prefabs.get(a.prefab) else {
            continue;
        };
        if healable(p, a.strength) {
            let vitality = a.vitality_decrease(p, health.max_vitality);
            collect(&mut list, p, a.strength, vitality, terms);
        }
    }
    list
}

/// What a character can be treated for and at what price (§3).
pub fn treatments(
    view: &RoundView<'_>,
    content: &RoundContent,
    character: EntityId,
) -> Vec<Treatment> {
    let terms = terms(view, content);
    view.sim
        .character_health(character)
        .zip(view.sim.affliction_prefabs())
        .map(|(h, p)| all_treatments(h, p, terms))
        .unwrap_or_default()
}

/// The living crew in the world, in character order.
pub fn patients(view: &RoundView<'_>) -> Vec<Patient> {
    view.sim
        .character_briefs()
        .into_iter()
        .filter(|b| b.alive && !b.removed && b.team == Team::Team1)
        .filter_map(|b| {
            Some(Patient {
                character: b.id,
                identity: view.sim.character_info(b.id)?.original_identity_hash(),
                health: b.vitality_ratio * 100.0,
            })
        })
        .collect()
}

/// The pending heals of the session.
pub fn pending<'a>(view: &'a RoundView<'_>) -> Option<&'a Clinic> {
    view.session.as_deref().map(|s| &s.services.clinic)
}

/// Forgets the heals of those who died or left; true when there were some.
pub fn prune(view: &mut RoundView<'_>) -> bool {
    if pending(view).is_none_or(|c| c.pending.is_empty()) {
        return false;
    }
    let here: Vec<i32> = patients(view).iter().map(|p| p.identity).collect();
    let Some(s) = view.session.as_deref_mut() else {
        return false;
    };
    let list = &mut s.services.clinic.pending;
    let before = list.len();
    list.retain(|e| here.contains(&e.patient));
    list.len() != before
}

fn is_client(view: &RoundView<'_>) -> bool {
    view.campaign.role == CampaignRole::Client
}

fn ask(view: &mut RoundView<'_>, what: ClinicAsk) {
    view.campaign.asks.push(CampaignAsk::Clinic(what));
}

/// The info id of a patient, which names them on the wire.
fn number_of(view: &RoundView<'_>, patient: i32) -> Option<u16> {
    let p = patients(view).into_iter().find(|p| p.identity == patient)?;
    view.sim.character_info(p.character).map(|i| i.id)
}

/// The patient with an info id.
fn patient_of(view: &RoundView<'_>, number: i32) -> Option<Patient> {
    let has = |p: &Patient| {
        { view.sim.character_info(p.character) }.is_some_and(|i| i32::from(i.id) == number)
    };
    patients(view).into_iter().find(has)
}

/// Puts treatments of somebody on the list.
pub fn add(view: &mut RoundView<'_>, patient: i32, treatments: &[Treatment]) {
    let client = is_client(view);
    let Some(s) = view.session.as_deref_mut() else {
        return;
    };
    let list = &mut s.services.clinic;
    if !client {
        list.add(patient, treatments);
        return;
    }
    let mut wish = list.clone();
    wish.add(patient, treatments);
    let entry = wish
        .entry(patient)
        .filter(|e| list.entry(patient) != Some(e));
    if let Some((entry, number)) = entry.cloned().zip(number_of(view, patient)) {
        ask(view, ClinicAsk::Put(number, entry.treatments));
    }
}

/// Takes a treatment off the list.
pub fn remove(view: &mut RoundView<'_>, patient: i32, affliction: &str) {
    let client = is_client(view);
    let Some(s) = view.session.as_deref_mut() else {
        return;
    };
    let list = &mut s.services.clinic;
    if !client {
        list.remove(patient, affliction);
        return;
    }
    let listed = list.entry(patient);
    let treatment = listed.and_then(|e| e.treatments.iter().find(|t| t.is(affliction)));
    if let Some((treatment, number)) = treatment.cloned().zip(number_of(view, patient)) {
        ask(view, ClinicAsk::Remove(number, treatment));
    }
}

/// Empties the list.
pub fn clear(view: &mut RoundView<'_>) {
    if is_client(view) {
        ask(view, ClinicAsk::Clear);
    } else if let Some(s) = view.session.as_deref_mut() {
        s.services.clinic.pending.clear();
    }
}

/// Puts everything of everybody on the list.
pub fn add_everybody(view: &mut RoundView<'_>, content: &RoundContent) {
    if is_client(view) {
        ask(view, ClinicAsk::Everybody);
        return;
    }
    for p in patients(view) {
        let all = treatments(view, content, p.character);
        if !all.is_empty()
            && let Some(s) = view.session.as_deref_mut()
        {
            s.services.clinic.replace(p.identity, all);
        }
    }
}

/// The outpost's people are fighting the crew; those of an event that began
/// the fight themselves do not count.
fn fighting(view: &RoundView<'_>, crew: &[Patient]) -> bool {
    let outpost = view
        .campaign
        .level
        .data
        .as_ref()
        .is_some_and(|d| d.level_type == crate::map::LevelType::Outpost);
    outpost
        && view
            .sim
            .character_briefs()
            .iter()
            .filter(|b| b.team == Team::FriendlyNpc && !view.sim.is_instigator(b.id))
            .filter_map(|b| view.sim.ai_fights(b.id))
            .any(|enemy| crew.iter().any(|p| p.character == enemy))
}

/// Pays for the pending heals and carries them out (§6 "Heal"). `None`: the server is asked, and
/// [`told::outcome`] has its answer later.
pub fn heal(view: &mut RoundView<'_>, content: &RoundContent) -> Option<Healed> {
    if is_client(view) {
        ask(view, ClinicAsk::Heal);
        return None;
    }
    Some(heal_here(view, content))
}

fn heal_here(view: &mut RoundView<'_>, content: &RoundContent) -> Healed {
    prune(view);
    let crew = patients(view);
    if fighting(view, &crew) {
        return Healed::Refused;
    }
    let Some(clinic) = pending(view).cloned() else {
        return Healed::Refused;
    };
    if !super::pay(view, content, clinic.total()) {
        return Healed::TooExpensive;
    }
    carry_out(view, &clinic, &crew);
    Healed::Done
}

/// Everybody on the list is healed, and the list is empty.
fn carry_out(view: &mut RoundView<'_>, clinic: &Clinic, crew: &[Patient]) {
    for e in &clinic.pending {
        let Some(p) = crew.iter().find(|p| p.identity == e.patient) else {
            continue;
        };
        for t in &e.treatments {
            let most = view
                .sim
                .affliction_prefabs()
                .and_then(|r| r.prefabs.iter().find(|a| t.is(&a.identifier)))
                .map_or(f32::from(t.strength), |a| a.max_strength);
            view.sim
                .reduce_affliction(p.character, Some(&t.affliction), most);
        }
    }
    if let Some(s) = view.session.as_deref_mut() {
        s.services.clinic.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::afflictions::AfflictionFile;
    use abyssal_xml::Document;

    fn prefabs() -> AfflictionPrefabs {
        let doc = Document::parse(
            r#"<Afflictions>
  <Affliction identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100" healcostmultiplier="2.5" showiconthreshold="1"/>
  <Affliction identifier="infection" type="infection" maxstrength="100" healcostmultiplier="2.5" basehealcost="200"/>
  <Affliction identifier="rush" type="rush" isbuff="true" maxstrength="10"/>
  <Affliction identifier="gene" type="geneticmaterialdebuff" maxstrength="10"/>
  <Affliction identifier="scar" type="scar" maxstrength="10" healableinmedicalclinic="false"/>
</Afflictions>"#,
        )
        .expect("fixture");
        AfflictionPrefabs::build(&[AfflictionFile {
            root: &doc.root,
            priority: 0,
            file: String::new(),
        }])
    }

    fn prefab<'a>(all: &'a AfflictionPrefabs, id: &str) -> &'a AfflictionPrefab {
        all.prefabs
            .iter()
            .find(|p| p.identifier == id)
            .expect("in the fixture")
    }

    #[test]
    fn not_everything_is_treated() {
        let all = prefabs();
        assert!(healable(prefab(&all, "infection"), 5.0));
        assert!(!healable(prefab(&all, "bleeding"), 1.0), "not shown yet");
        assert!(healable(prefab(&all, "bleeding"), 1.1));
        for id in ["rush", "gene", "scar"] {
            assert!(!healable(prefab(&all, id), 10.0), "{id}");
        }
    }

    #[test]
    fn limbs_are_added_up_with_their_own_rounding() {
        let all = prefabs();
        let bleeding = prefab(&all, "bleeding");
        for (rate, price) in [(0.95, 121), (1.1, 140)] {
            let mut list = Vec::new();
            let terms = Some((rate, 1.0));
            collect(&mut list, bleeding, 37.4, 12.9, terms);
            collect(&mut list, prefab(&all, "infection"), 40.0, 0.0, terms);
            collect(&mut list, bleeding, 12.6, 5.0, terms);
            assert_eq!(list[0].affliction, "infection", "the repeated one is last");
            assert_eq!(
                list[1],
                Treatment {
                    affliction: "bleeding".to_owned(),
                    strength: 50,
                    price,
                    vitality: 12,
                }
            );
        }
        let mut list = Vec::new();
        collect(
            &mut list,
            prefab(&all, "infection"),
            40.0,
            0.0,
            Some((1.0, 1.0)),
        );
        assert_eq!(list[0].price, 300);
        // Away from an outpost the price is a wrapped largest number.
        let mut list = Vec::new();
        collect(&mut list, bleeding, 5.0, 0.0, None);
        assert_eq!(list[0].price, u16::MAX);
        collect(&mut list, bleeding, 5.0, 0.0, None);
        assert_eq!(list[0].price, u16::MAX - 1);
    }

    fn t(affliction: &str, price: u16) -> Treatment {
        Treatment {
            affliction: affliction.to_owned(),
            strength: 1,
            price,
            vitality: 0,
        }
    }

    #[test]
    fn pending_heals_move_and_vanish() {
        let mut c = Clinic::default();
        c.add(1, &[t("a", 10)]);
        c.add(2, &[t("a", 20)]);
        c.add(1, &[t("b", 5), t("c", 7)]);
        let order = |c: &Clinic| c.pending.iter().map(|e| e.patient).collect::<Vec<_>>();
        assert_eq!(order(&c), [2, 1]);
        assert_eq!(c.total(), 42);
        // One known affliction and nothing is added.
        c.add(1, &[t("d", 1), t("B", 1)]);
        assert_eq!(c.total(), 42);
        assert!(!c.is_pending(1, "d"));
        c.remove(2, "a");
        assert_eq!(order(&c), [1]);
        c.remove(1, "nothing");
        c.remove(1, "a");
        assert_eq!(c.total(), 12);
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The clinic window's side of the game screen: what it shows of the crew's
//! health, the clock that keeps it current, and carrying out what the
//! player asks for.
//!
//! Rules: `docs/specs/campaign-ui/04-medical-clinic.md` §4.4, §6.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::afflictions::AfflictionPrefab;
use abyssal_ui::hud::character::window::{affliction_description, affliction_name};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::medical_clinic::{
    ClinicAction, ClinicModel, ClinicScreen, Patient, Treatable,
};
use abyssal_ui::{Color, UiSound};
use abyssal_world::round::RoundView;
use abyssal_world::services::clinic::{self, Healed, Treatment};

use super::Shared;

/// Seconds between looks at the crew.
const INTERVAL: f32 = 1.0;
/// Seconds after which a server is asked again; it forgets after a minute.
const RENEW: f32 = 50.0;

/// The clinic window and what it shows.
pub struct ClinicView {
    pub(super) screen: ClinicScreen,
    pub(super) model: ClinicModel,
    clock: f32,
    /// Seconds until the server is asked again about the patient who is shown.
    renew: f32,
    prefabs: HashMap<String, Arc<AfflictionPrefab>>,
}

impl ClinicView {
    pub(super) fn new(screen: ClinicScreen) -> Self {
        Self {
            screen,
            model: ClinicModel::default(),
            clock: INTERVAL,
            renew: 0.0,
            prefabs: HashMap::default(),
        }
    }

    /// Shows the window.
    pub(super) fn open(&mut self, view: &mut RoundView<'_>, sh: &mut Shared) {
        clinic::prune(view);
        clinic::told::ask_list(view);
        self.read(view, sh, false);
        self.screen.open();
    }

    /// One frame. The dead leave the pending list while the window is
    /// closed too.
    pub(super) fn frame(
        &mut self,
        view: &mut RoundView<'_>,
        dt: f32,
        sh: &mut Shared,
    ) -> Vec<UiSound> {
        self.clock -= dt;
        let look = self.clock <= 0.0;
        let mut changed = false;
        if look {
            self.clock = INTERVAL;
            changed = clinic::prune(view);
        }
        if !self.screen.is_open() {
            clinic::told::watch(view, None, false);
            return Vec::new();
        }
        self.watch(view, dt);
        if let Some(result) = clinic::told::outcome(view) {
            self.tell(result, sh);
        }
        let pending = clinic::pending(view).map_or(0, clinic::Clinic::total);
        changed |= self.model.total != pending;
        changed |= self.model.balance != abyssal_world::services::balance(view);
        if look || changed {
            self.read(view, sh, changed);
        } else {
            // The health in percent is always the current one.
            for p in clinic::patients(view) {
                if let Some(m) = self.model.crew.iter_mut().find(|m| m.id == p.identity) {
                    m.health = p.health;
                }
            }
        }
        let (actions, sounds) = self.screen.update(dt, &self.model, &sh.texts);
        let mut acted = false;
        for a in actions {
            acted |= a != ClinicAction::Closed;
            self.act(a, view, sh);
        }
        if acted {
            self.read(view, sh, true);
        }
        sounds
    }

    fn act(&mut self, action: ClinicAction, view: &mut RoundView<'_>, sh: &Shared) {
        let Some(content) = view.campaign.content.clone() else {
            return;
        };
        match action {
            ClinicAction::TreatEveryone => clinic::add_everybody(view, &content),
            ClinicAction::Heal => {
                if let Some(result) = clinic::heal(view, &content) {
                    self.tell(result, sh);
                }
            }
            ClinicAction::Add(patient, list) => {
                let list: Vec<Treatment> = list
                    .into_iter()
                    .map(|t| Treatment {
                        affliction: t.prefab.identifier.clone(),
                        strength: t.strength,
                        price: t.price,
                        vitality: t.vitality,
                    })
                    .collect();
                clinic::add(view, patient, &list);
            }
            ClinicAction::Remove(patient, affliction) => {
                clinic::remove(view, patient, &affliction);
            }
            ClinicAction::Clear => clinic::clear(view),
            ClinicAction::Closed => {}
        }
    }

    /// Says what came of healing.
    fn tell(&mut self, result: Healed, sh: &Shared) {
        let text = match result {
            Healed::Done => return,
            Healed::Refused => "medicalclinic.healrefused",
            Healed::TooExpensive => "medicalclinic.insufficientfunds",
        };
        self.screen.notify(text, &sh.texts);
    }

    /// The server knows better than this client what the patient suffers from whose afflictions are
    /// shown.
    fn watch(&mut self, view: &mut RoundView<'_>, dt: f32) {
        self.renew -= dt;
        let again = self.renew <= 0.0;
        if again {
            self.renew = RENEW;
        }
        clinic::told::watch(view, self.screen.shown(), again);
    }

    /// Reads the crew for the window; `updated`: the pending list is
    /// refreshed too (§6 "Clinic update action").
    fn read(&mut self, view: &RoundView<'_>, sh: &mut Shared, updated: bool) {
        let Some(content) = view.campaign.content.clone() else {
            return;
        };
        let pending = clinic::pending(view).cloned().unwrap_or_default();
        let mut crew = Vec::new();
        for p in clinic::patients(view) {
            let Some(info) = view.sim.character_info(p.character).cloned() else {
                continue;
            };
            let told = clinic::told::known(view, p.identity);
            let known = told.is_some();
            let offered = match told {
                Some(told) => told.to_vec(),
                None => clinic::treatments(view, &content, p.character),
            };
            let wanted = pending.entry(p.identity).map_or(&[][..], |e| &e.treatments);
            let job = info.job.as_ref();
            crew.push(Patient {
                id: p.identity,
                name: info.name.clone(),
                job: job.map_or_else(String::new, |j| {
                    sh.texts.game(&format!("JobName.{}", j.identifier()))
                }),
                job_color: job.map(|j| {
                    let [r, g, b, a] = j.prefab.ui_color;
                    Color::rgba(r, g, b, a)
                }),
                head: info.head.as_ref().map(|h| h.choice),
                health: p.health,
                afflictions: self.treatables(&offered, view, sh),
                pending: self.treatables(wanted, view, sh),
                told: known,
            });
        }
        crew.sort_by(|a, b| a.health.total_cmp(&b.health));
        let mut model = ClinicModel {
            revision: self.model.revision,
            updates: self.model.updates + u64::from(updated),
            balance: abyssal_world::services::balance(view),
            funds: super::funds(view),
            total: pending.total(),
            waiting: pending
                .pending
                .iter()
                .map(|e| e.patient)
                .filter(|id| crew.iter().any(|p| p.id == *id))
                .collect(),
            crew,
        };
        // Entries keep the order in which they first appeared (§5).
        let old = &self.model.waiting;
        model
            .waiting
            .sort_by_key(|id| old.iter().position(|o| o == id).unwrap_or(usize::MAX));
        // Only the health moved: nothing is built again.
        let mut same = self.model.clone();
        for (a, b) in same.crew.iter_mut().zip(&model.crew) {
            a.health = b.health;
        }
        if same != model {
            model.revision += 1;
        }
        self.model = model;
    }

    fn treatables(
        &mut self,
        list: &[Treatment],
        view: &RoundView<'_>,
        sh: &mut Shared,
    ) -> Vec<Treatable> {
        let registry = view.sim.affliction_prefabs();
        list.iter()
            .filter_map(|t| {
                let prefab = match self.prefabs.get(&t.affliction) {
                    Some(p) => Arc::clone(p),
                    None => {
                        let p = registry?.prefabs.iter().find(|p| t.is(&p.identifier))?;
                        let p = Arc::new(p.clone());
                        self.prefabs.insert(t.affliction.clone(), Arc::clone(&p));
                        p
                    }
                };
                let icon = prefab
                    .icon
                    .as_ref()
                    .and_then(|el| sh.icon(&format!("affliction {}", t.affliction), el));
                let strength = f32::from(t.strength);
                Some(Treatable {
                    icon,
                    name: affliction_name(&prefab, &sh.texts),
                    description: affliction_description(&prefab, strength, false, &sh.texts),
                    severity: sh.texts.game(severity(strength, prefab.max_strength)),
                    strength: t.strength,
                    vitality: t.vitality,
                    price: t.price,
                    prefab,
                })
            })
            .collect()
    }
}

/// The text of a strength in thirds of the strongest (`afflictions.md`).
fn severity(strength: f32, most: f32) -> &'static str {
    let share = if most > 0.0 { strength / most } else { 0.0 };
    match (share * 3.0).floor() as i32 {
        i32::MIN..=0 => "AfflictionStrengthLow",
        1 => "AfflictionStrengthMedium",
        _ => "AfflictionStrengthHigh",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strengths_have_three_names() {
        assert_eq!(severity(33.0, 100.0), "AfflictionStrengthLow");
        assert_eq!(severity(34.0, 100.0), "AfflictionStrengthMedium");
        assert_eq!(severity(67.0, 100.0), "AfflictionStrengthHigh");
        assert_eq!(severity(200.0, 100.0), "AfflictionStrengthHigh");
        assert_eq!(severity(5.0, 0.0), "AfflictionStrengthLow");
    }
}

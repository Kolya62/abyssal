// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The clinic with a server between it and the players: what the server does for a client, and what a
//! client takes over. Patients are named by the id of their info.
//!
//! Rules: `docs/specs/net-campaign.md` §8.

use super::*;

/// The treatments of somebody, as they go over the wire.
pub type Listed = (u16, Vec<Treatment>);

// ---- the server ----

/// What somebody can be treated for; `None`: nobody here has this number.
pub fn examine(view: &RoundView<'_>, content: &RoundContent, number: i32) -> Option<Listed> {
    let p = patient_of(view, number)?;
    let id = view.sim.character_info(p.character)?.id;
    Some((id, treatments(view, content, p.character)))
}

/// Puts these afflictions of somebody on the list, in place of their entry. Strengths and prices are
/// looked up here. `None`: they have none of them.
pub fn put(
    view: &mut RoundView<'_>,
    content: &RoundContent,
    number: i32,
    afflictions: &[String],
) -> Option<Listed> {
    let p = patient_of(view, number)?;
    let (id, mut all) = examine(view, content, number)?;
    all.retain(|t| afflictions.iter().any(|a| t.is(a)));
    if all.is_empty() {
        return None;
    }
    let s = view.session.as_deref_mut()?;
    s.services.clinic.replace(p.identity, all.clone());
    Some((id, all))
}

/// Takes a treatment off the list.
pub fn take_off(view: &mut RoundView<'_>, number: i32, affliction: &str) {
    if let Some(p) = patient_of(view, number)
        && let Some(s) = view.session.as_deref_mut()
    {
        s.services.clinic.remove(p.identity, affliction);
    }
}

/// The whole list.
pub fn list(view: &RoundView<'_>) -> Vec<Listed> {
    let entries = pending(view).into_iter().flat_map(|c| &c.pending);
    entries
        .filter_map(|e| Some((number_of(view, e.patient)?, e.treatments.clone())))
        .collect()
}

// ---- a client ----

/// The window shows somebody (or nobody any more): the server is to tell what they suffer from.
/// `again`: ask even if it was asked before, because it forgets after a while.
pub fn watch(view: &mut RoundView<'_>, patient: Option<i32>, again: bool) {
    if !is_client(view) {
        return;
    }
    let now = pending(view).and_then(|c| c.watched.as_ref().map(|e| e.patient));
    if now == patient && !(again && patient.is_some()) {
        return;
    }
    let number = patient.and_then(|p| number_of(view, p));
    match number {
        Some(number) => ask(view, ClinicAsk::Watch(number)),
        None if now.is_some() => ask(view, ClinicAsk::Unwatch),
        None => return,
    }
    if now != patient
        && let Some(s) = view.session.as_deref_mut()
    {
        s.services.clinic.watched = patient.filter(|_| number.is_some()).map(|patient| Watched {
            patient,
            treatments: None,
        });
    }
}

/// What the server has said of a patient. `None`: nothing, and what this client sees has to do.
pub fn known<'a>(view: &'a RoundView<'_>, patient: i32) -> Option<&'a [Treatment]> {
    let watched = pending(view)?.watched.as_ref()?;
    let told = watched.treatments.as_deref();
    told.filter(|_| watched.patient == patient)
}

/// The window opens: the server is to tell the list.
pub fn ask_list(view: &mut RoundView<'_>) {
    if is_client(view) {
        ask(view, ClinicAsk::Pending);
    }
}

/// The server has told what somebody suffers from.
pub fn heard(view: &mut RoundView<'_>, number: i32, treatments: Vec<Treatment>) {
    let patient = patient_of(view, number).map(|p| p.identity);
    if let Some(s) = view.session.as_deref_mut()
        && let Some(watched) = &mut s.services.clinic.watched
        && Some(watched.patient) == patient
    {
        watched.treatments = Some(treatments);
    }
}

/// Entries of the list are these now; `all`: there are no others.
pub fn follow(view: &mut RoundView<'_>, entries: Vec<(i32, Vec<Treatment>)>, all: bool) {
    let known: Vec<(i32, Vec<Treatment>)> = { entries.into_iter() }
        .filter_map(|(number, t)| Some((patient_of(view, number)?.identity, t)))
        .collect();
    let Some(s) = view.session.as_deref_mut() else {
        return;
    };
    let clinic = &mut s.services.clinic;
    if all {
        clinic.pending.clear();
    }
    for (patient, treatments) in known {
        clinic.replace(patient, treatments);
    }
}

/// The server has emptied the list.
pub fn cleared(view: &mut RoundView<'_>) {
    if let Some(s) = view.session.as_deref_mut() {
        s.services.clinic.pending.clear();
    }
}

/// Somebody has paid, or tried to. `mine`: this player, who is to read what came of it.
pub fn healed(view: &mut RoundView<'_>, result: Healed, mine: bool) {
    if result == Healed::Done
        && let Some(clinic) = pending(view).cloned()
    {
        // The server's word about everybody's health takes a moment.
        let crew = patients(view);
        carry_out(view, &clinic, &crew);
    }
    if let Some(s) = view.session.as_deref_mut().filter(|_| mine) {
        s.services.clinic.outcome = Some(result);
    }
}

/// What came of healing, once.
pub fn outcome(view: &mut RoundView<'_>) -> Option<Healed> {
    view.session.as_deref_mut()?.services.clinic.outcome.take()
}

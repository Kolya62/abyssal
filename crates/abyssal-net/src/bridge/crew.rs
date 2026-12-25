// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew's bots, the candidates and the clinic's list between a campaign and the wire.
//!
//! Rules: `docs/specs/net-campaign.md` §7, §8.

use abyssal_formats::save::session as saved;
use abyssal_world::campaign::asks::{ClinicAsk, CrewAsk};
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::clinic::Treatment;
use abyssal_world::services::hiring::told::Told;
use abyssal_world::services::hiring::{self, Candidate, Pending};

use super::people::{bot_status, info_of_state, info_state};
use crate::campaign::clinic::{ClinicRequest, Dropped, NetAffliction, Patient};
use crate::campaign::crew::{
    Candidate as Offered, CrewRequest, CrewState, PendingHire, PendingHires, Renaming,
};
use crate::character_events::CharacterInfoState;

/// The species of the crew.
const HUMAN: &str = "human";

fn pending_hire(p: &Pending) -> PendingHire {
    PendingHire {
        info: p.id,
        reserve: p.bench,
    }
}

/// The wish of a client's window for pending hires, back.
#[must_use]
pub fn pending_of(list: &PendingHires) -> Vec<Pending> {
    let one = |p: &PendingHire| Pending {
        id: p.info,
        bench: p.reserve,
    };
    list.0.iter().map(one).collect()
}

fn candidate_state(c: &Candidate, pending: Option<Pending>) -> CharacterInfoState {
    let (npc_set, npc) = c.npc.clone().unwrap_or_default();
    CharacterInfoState {
        bot_status: match pending {
            None => bot_status::ACTIVE,
            Some(p) if p.bench => bot_status::TO_BENCH,
            Some(_) => bot_status::TO_ACTIVE,
        },
        npc_set,
        npc,
        hire_reputation: c.requirement.clone(),
        ..info_state(&c.info)
    }
}

/// What the save knows of a character besides what the round does.
pub(crate) fn with_record(
    state: CharacterInfoState,
    record: &saved::CharacterInfo,
) -> CharacterInfoState {
    CharacterInfoState {
        renaming: record.renaming_enabled,
        npc_set: record.npc_set_id.clone().unwrap_or_default(),
        npc: record.npc_id.clone().unwrap_or_default(),
        hire_reputation: record.faction.clone(),
        permanently_dead: record.permanently_dead,
        ..state
    }
}

/// The bots and the candidates of a server's campaign.
#[must_use]
pub fn state_of(view: &RoundView<'_>, content: &RoundContent) -> CrewState {
    let offer = hiring::offer(view);
    let candidates = { offer.into_iter().flat_map(|o| &o.available) }
        .map(|c| Offered {
            info: candidate_state(c, offer.and_then(|o| o.pending(c.info.id))),
            salary: c.info.salary,
        })
        .collect();
    let pending = offer.into_iter().flat_map(|o| &o.pending);
    let campaign = view.session.as_deref().and_then(|s| s.campaign());
    let records = campaign.map_or(&[][..], |c| &c.crew.characters);
    let [mut crew, mut reserve] = [Vec::new(), Vec::new()];
    for m in hiring::members(view, content) {
        let state = CharacterInfoState {
            bot_status: if m.bench {
                bot_status::BENCH
            } else {
                bot_status::ACTIVE
            },
            ..info_state(&m.info)
        };
        let state = match records.get(m.record) {
            Some(r) => with_record(state, r),
            None => state,
        };
        if m.bench { &mut reserve } else { &mut crew }.push(state);
    }
    CrewState {
        notify: true,
        candidates,
        pending: PendingHires(pending.map(pending_hire).collect()),
        crew,
        reserve,
        renamed: None,
        fired: None,
    }
}

/// The same on a client.
#[must_use]
pub fn told_by(content: &RoundContent, state: &CrewState) -> Told {
    let candidate = |c: &Offered| {
        let mut info = info_of_state(content, HUMAN, &c.info);
        info.salary = c.salary;
        let npc = (!c.info.npc.is_empty()).then(|| (c.info.npc_set.clone(), c.info.npc.clone()));
        Candidate {
            info,
            npc,
            // The texts are this client's.
            title: None,
            requirement: c.info.hire_reputation.clone(),
        }
    };
    let member =
        |bench: bool| move |s: &CharacterInfoState| (info_of_state(content, HUMAN, s), bench);
    let crew = state.crew.iter().map(member(false));
    Told {
        candidates: state.candidates.iter().map(candidate).collect(),
        pending: pending_of(&state.pending),
        crew: crew.chain(state.reserve.iter().map(member(true))).collect(),
        renamed: { state.renamed.as_ref() }.map(|r| (r.info, r.name.clone())),
    }
}

/// What a client's window asks for. `None`: it has a message of its own (the reserve bench, going on as
/// somebody else).
#[must_use]
pub fn crew_request(ask: &CrewAsk) -> Option<CrewRequest> {
    let list = |l: &[Pending]| Some(PendingHires(l.iter().map(pending_hire).collect()));
    let nothing = CrewRequest::default();
    Some(match ask {
        CrewAsk::Pending(now) => CrewRequest {
            pending: list(now),
            ..nothing
        },
        CrewAsk::Hire { left } => CrewRequest {
            pending: list(left),
            hire: true,
            ..nothing
        },
        CrewAsk::Rename {
            info,
            name,
            in_crew,
        } => CrewRequest {
            rename: Some(Renaming {
                info: *info,
                name: name.clone(),
                in_crew: *in_crew,
            }),
            ..nothing
        },
        CrewAsk::Fire(info) => CrewRequest {
            fire: Some(*info),
            ..nothing
        },
        CrewAsk::Bench { .. } | CrewAsk::GoOnAs(_) => return None,
    })
}

// ---- the clinic ----

fn affliction(t: &Treatment) -> NetAffliction {
    NetAffliction {
        affliction: t.affliction.clone(),
        strength: t.strength,
        vitality: t.vitality,
        price: t.price,
    }
}

/// A patient as the wire has them.
#[must_use]
pub fn patient(number: u16, treatments: &[Treatment]) -> Patient {
    Patient {
        info: i32::from(number),
        afflictions: treatments.iter().map(affliction).collect(),
    }
}

/// The treatments the wire tells of.
#[must_use]
pub fn treatments(list: &[NetAffliction]) -> Vec<Treatment> {
    let one = |a: &NetAffliction| Treatment {
        affliction: a.affliction.clone(),
        strength: a.strength,
        price: a.price,
        vitality: a.vitality,
    };
    list.iter().map(one).collect()
}

/// What a client's window asks of the clinic.
#[must_use]
pub fn clinic_request(ask: &ClinicAsk) -> ClinicRequest {
    match ask {
        ClinicAsk::Watch(who) => ClinicRequest::Afflictions(patient(*who, &[])),
        ClinicAsk::Unwatch => ClinicRequest::Unsubscribe,
        ClinicAsk::Pending => ClinicRequest::Pending,
        ClinicAsk::Put(who, list) => ClinicRequest::Add(patient(*who, list)),
        ClinicAsk::Remove(who, treatment) => ClinicRequest::Remove(Dropped {
            patient: patient(*who, &[]),
            affliction: affliction(treatment),
        }),
        ClinicAsk::Clear => ClinicRequest::Clear,
        ClinicAsk::Heal => ClinicRequest::Heal,
        ClinicAsk::Everybody => ClinicRequest::AddEverything,
    }
}

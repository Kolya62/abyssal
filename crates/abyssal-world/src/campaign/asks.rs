// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a client's player wants of the campaign and cannot do in the client's copy: the server has to
//! do it. The session takes these wishes and sends them.
//!
//! Rules: ADR 0034 §1; `docs/specs/net-campaign.md` §6.2, §12.

use super::money::Pocket;
use crate::services::clinic::Treatment;
use crate::services::hiring::Pending;

/// What to do with a submarine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubDeal {
    /// Buy it and change to it.
    BuyAndSwitch,
    /// Buy it.
    Buy,
    /// Change to it.
    Switch,
}

/// What to do with the crew's bots (`net-campaign.md` §7.1, §7.3). Everybody is named by the id of
/// their info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrewAsk {
    /// The pending hires are these now.
    Pending(Vec<Pending>),
    /// Hire those who are pending.
    Hire {
        /// Who is pending afterwards.
        left: Vec<Pending>,
    },
    /// Give somebody another name.
    Rename {
        /// Who.
        info: u16,
        /// The name.
        name: String,
        /// They are of the crew, not a candidate.
        in_crew: bool,
    },
    /// Fire somebody.
    Fire(u16),
    /// Move somebody between active service and the reserve bench.
    Bench {
        /// Who.
        info: u16,
        /// They are a pending hire.
        pending: bool,
    },
    /// Hire this candidate and go on as them, after permanent death.
    GoOnAs(u16),
}

/// What to do at the clinic (`net-campaign.md` §8). Patients are named by the id of their info.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClinicAsk {
    /// Tell what somebody suffers from, and go on telling.
    Watch(u16),
    /// Stop telling.
    Unwatch,
    /// Tell the list.
    Pending,
    /// The entry of a patient is this.
    Put(u16, Vec<Treatment>),
    /// Take a treatment off the list.
    Remove(u16, Treatment),
    /// Empty the list.
    Clear,
    /// Pay and heal.
    Heal,
    /// Put everything of everybody on the list.
    Everybody,
}

/// A wish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CampaignAsk {
    /// The others are to vote about a submarine.
    Submarine {
        /// What to do with it.
        deal: SubDeal,
        /// Its name.
        name: String,
        /// What lies in the old one moves along.
        move_items: bool,
    },
    /// Move money.
    Money {
        /// Who pays.
        from: Pocket,
        /// Who gets it.
        to: Pocket,
        /// How much.
        amount: i32,
    },
    /// Change a salary.
    Salary {
        /// Whose; the bank stands for new characters.
        of: Pocket,
        /// Percent.
        salary: i32,
    },
    /// Everybody gets the salary of new characters.
    ResetSalaries,
    /// Something about the crew's bots.
    Crew(CrewAsk),
    /// Something at the clinic.
    Clinic(ClinicAsk),
}

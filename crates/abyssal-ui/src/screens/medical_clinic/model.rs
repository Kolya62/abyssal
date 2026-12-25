// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the clinic's window shows and asks for.

use std::sync::Arc;

use abyssal_content::afflictions::AfflictionPrefab;
use abyssal_content::characters::appearance::HeadChoice;

use crate::color::Color;
use crate::hud::inventory::Icon;
use crate::screens::service_window::Funds;

/// An affliction with its price.
#[derive(Debug, Clone, PartialEq)]
pub struct Treatable {
    /// The affliction (identifier, icon colours, strongest strength).
    pub prefab: Arc<AfflictionPrefab>,
    /// Its icon.
    pub icon: Option<Icon>,
    /// Display name.
    pub name: String,
    /// Description at this strength.
    pub description: String,
    /// Name of the strength.
    pub severity: String,
    /// Strength, all limbs together.
    pub strength: u16,
    /// Vitality it takes.
    pub vitality: i32,
    /// Price.
    pub price: u16,
}

impl Treatable {
    /// Both are the same affliction.
    pub fn same(&self, other: &Self) -> bool {
        self.prefab.identifier == other.prefab.identifier
    }
}

/// Somebody of the crew.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Patient {
    /// The client's name for them.
    pub id: i32,
    /// Name.
    pub name: String,
    /// Job name.
    pub job: String,
    /// Colour of the job.
    pub job_color: Option<Color>,
    /// The head.
    pub head: Option<HeadChoice>,
    /// Vitality in percent.
    pub health: f32,
    /// What can be treated (§3).
    pub afflictions: Vec<Treatable>,
    /// What is to be treated, at the price of when it was added.
    pub pending: Vec<Treatable>,
    /// A server has told the afflictions; else they are what is seen here.
    pub told: bool,
}

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClinicModel {
    /// Changes when anything but the health in percent does.
    pub revision: u64,
    /// Counts what refreshes the pending list (§6 "Clinic update action").
    pub updates: u64,
    /// The campaign's money.
    pub balance: i32,
    /// Whose money that is.
    pub funds: Funds,
    /// Price of everything pending.
    pub total: i32,
    /// The crew, the weakest first.
    pub crew: Vec<Patient>,
    /// The patients of the pending list, in its order.
    pub waiting: Vec<i32>,
}

impl ClinicModel {
    /// Somebody of the crew.
    pub fn patient(&self, id: i32) -> Option<&Patient> {
        self.crew.iter().find(|p| p.id == id)
    }
}

/// What the client must do.
#[derive(Debug, Clone, PartialEq)]
pub enum ClinicAction {
    /// Put treatments on somebody's pending list.
    Add(i32, Vec<Treatable>),
    /// Take one off again, by affliction identifier.
    Remove(i32, String),
    /// Put everything of everybody on the list.
    TreatEveryone,
    /// Empty the list.
    Clear,
    /// Pay and heal; answer with [`super::ClinicScreen::notify`] when it
    /// did not work.
    Heal,
    /// The window closed itself.
    Closed,
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the shipyard and the switch terminal show and ask for.

use crate::screens::service_window::Funds;
use std::path::PathBuf;

use abyssal_formats::sub_info::SubInfo;

pub use crate::screens::upgrade_store::SubLabel;

/// Which of the two screens it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// The shipyard: submarines for sale.
    #[default]
    Shop,
    /// The terminal: submarines the crew owns.
    Terminal,
}

/// A submarine on offer.
#[derive(Debug, Clone)]
pub struct Ship {
    /// Its header.
    pub info: SubInfo,
    /// It comes with the game.
    pub vanilla: bool,
    /// Display name, class, tier, description.
    pub label: SubLabel,
    /// The preview image as a file.
    pub preview: Option<PathBuf>,
    /// The price here.
    pub price: i32,
    /// The crew owns it.
    pub owned: bool,
    /// The reputation the crew lacks to buy it, in words.
    pub requirement: Option<String>,
}

impl PartialEq for Ship {
    fn eq(&self, o: &Self) -> bool {
        self.info.name == o.info.name
            && (self.vanilla, self.owned, self.price) == (o.vanilla, o.owned, o.price)
            && self.label == o.label
            && self.preview == o.preview
            && self.requirement == o.requirement
    }
}

/// Everything the window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShipyardModel {
    /// Changes when anything below does.
    pub revision: u64,
    /// Which screen.
    pub kind: Kind,
    /// The heading.
    pub title: String,
    /// The campaign's money.
    pub balance: i32,
    /// Whose money that is.
    pub funds: Funds,
    /// The submarines, by price and name.
    pub ships: Vec<Ship>,
    /// The submarine the crew has.
    pub current: String,
    /// The one it changes to, and whether the items move.
    pub pending: Option<(String, bool)>,
    /// Display name of the current or the coming submarine.
    pub current_label: String,
    /// Crush depth (m) of the chosen submarine, once it is known.
    pub crush: Option<(String, f32)>,
}

impl ShipyardModel {
    /// The submarine of the next journey.
    pub fn next(&self) -> &str {
        self.pending.as_ref().map_or(&self.current, |(n, _)| n)
    }
}

/// What the client must do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShipyardAction {
    /// Buy a submarine.
    Buy(String),
    /// Buy it and change to it; the items move or stay.
    BuyAndSwitch(String, bool),
    /// Change to it.
    Switch(String, bool),
    /// The window closed itself.
    Closed,
}

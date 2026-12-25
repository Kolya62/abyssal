// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The settings of a [`ServerSession`] that are more than a value: monsters, extra cargo, the rules
//! of karma, the password; and what the log says about changes.
//!
//! Rules: `docs/specs/net-admin.md` §6.

use abyssal_content::prefabs::recipes::identifier_hash;

use super::*;
use crate::karma::{CUSTOM, KarmaPresets};
use crate::server_settings::MAX_CARGO;

/// The longest name and message of the day.
const LONGEST: [(Setting, usize); 2] = [
    (Setting::ServerName, 60),
    (Setting::ServerMessageText, 2000),
];

/// What is known about the settings beyond their values.
#[derive(Debug, Default)]
pub(super) struct Rulebook {
    /// The monster species in the order in which they are sent.
    species: Vec<String>,
    karma: KarmaPresets,
}

impl<S: Datagram> ServerSession<S> {
    /// Names the monster species there are.
    pub fn set_species(&mut self, mut species: Vec<String>) {
        species.sort_by_key(|s| identifier_hash(s));
        self.monsters = species.len();
        self.rules.species = species;
    }

    /// The sets of karma rules; the chosen one is taken over.
    pub fn set_karma(&mut self, karma: KarmaPresets) {
        karma.apply(&mut self.settings);
        self.rules.karma = karma;
        self.karma_rules_changed();
    }

    /// The sets of karma rules, with the player's own as it is now.
    #[must_use]
    pub fn karma(&self) -> &KarmaPresets {
        &self.rules.karma
    }

    /// Per species whether it appears.
    pub(super) fn monsters_on(&self) -> Vec<bool> {
        let mut all = vec![true; self.monsters];
        for (on, name) in all.iter_mut().zip(&self.rules.species) {
            let off = |d: &String| d.eq_ignore_ascii_case(name);
            *on = !self.settings.disabled_monsters.iter().any(off);
        }
        all
    }

    /// Somebody who may changes the settings: the log says what.
    pub(super) fn settings_wanted(&mut self, who: &str, change: &SettingsChange) {
        let before = self.settings.clone();
        self.change_settings(change);
        // The rules of a set need no line each.
        let karma = before.text(Setting::KarmaPreset) != self.settings.text(Setting::KarmaPreset);
        let quiet = |s: Setting| karma && Setting::karma().any(|k| k == s);
        for &s in Setting::ALL {
            if before.get(s) != self.settings.get(s) && !quiet(s) {
                let value = self.settings.get(s).to_string();
                self.log(&format!("{who} changes {} to \"{value}\".", s.name()));
            }
        }
        if before.disabled_monsters != self.settings.disabled_monsters {
            let off = self.settings.disabled_monsters.join(", ");
            self.log(&format!(
                "{who} changes the monsters. Not to appear: {off}."
            ));
        }
        if before.extra_cargo != self.settings.extra_cargo {
            self.log(&format!("{who} changes the additional cargo."));
        }
    }

    /// Takes over the settings, the cargo and the monsters of a change.
    pub(super) fn take_rules(&mut self, change: &SettingsChange) {
        let preset = self.settings.text(Setting::KarmaPreset).to_owned();
        let name = self.settings.text(Setting::ServerName).to_owned();
        self.settings.apply(&change.properties);
        for (setting, most) in LONGEST {
            let text = self.settings.text(setting);
            if text.chars().count() > most {
                let short = text.chars().take(most).collect();
                self.settings.set(setting, Value::Text(short));
            }
        }
        if self.settings.text(Setting::ServerName).trim().is_empty() {
            self.settings.set(Setting::ServerName, Value::Text(name));
        }
        if self.settings.text(Setting::KarmaPreset) != preset {
            self.rules.karma.apply(&mut self.settings);
        } else if preset.eq_ignore_ascii_case(CUSTOM) {
            self.rules.karma.keep_custom(&self.settings);
        }
        if let Some(cargo) = &change.cargo {
            let [kinds, each] = MAX_CARGO.map(|n| u8::try_from(n).unwrap_or(u8::MAX));
            let mut all: Vec<(String, u8)> = Vec::new();
            for (item, amount) in cargo {
                if *amount > 0 && all.iter().all(|c| !c.0.eq_ignore_ascii_case(item)) {
                    all.push((item.clone(), (*amount).min(each)));
                }
            }
            all.truncate(usize::from(kinds));
            self.settings.extra_cargo = all;
        }
        if let Some(on) = &change.monsters
            && on.len() == self.rules.species.len()
        {
            let off = { self.rules.species.iter().zip(on) }.filter(|(_, on)| !**on);
            self.settings.disabled_monsters = off.map(|(name, _)| name.clone()).collect();
        }
    }

    /// The rules the simulation of a round has to know.
    pub(super) fn rules_of_the_round(&self, sim: &mut Simulation) {
        let mut wiring = sim.wiring_settings();
        wiring.multiplayer = true;
        wiring.allow_rewiring = self.settings.on(Setting::AllowRewiring);
        sim.set_wiring_settings(wiring);
    }

    /// Another password; empty: none.
    pub(super) fn set_password(&mut self, password: &str) {
        self.settings.password = password.to_owned();
        self.peer.config_mut().password = Some(password.to_owned()).filter(|p| !p.is_empty());
        self.lobby_changed();
        self.events.push_back(HostEvent::SettingsChanged);
    }

    /// Changes one setting as if somebody had asked for it.
    pub(super) fn set_one(&mut self, setting: Setting, value: Value) {
        let mut wanted = self.settings.clone();
        wanted.set(setting, value);
        self.change_settings(&SettingsChange {
            properties: wanted.properties(std::iter::once(setting)),
            ..SettingsChange::default()
        });
    }
}

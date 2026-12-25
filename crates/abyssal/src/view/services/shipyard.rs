// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The shipyard's side of the game screen: the submarines for sale, those
//! of the crew at the terminal, and carrying out what the player asks for.
//!
//! Rules: `docs/specs/campaign-ui/03-upgrades-shipyard.md` §8.

use abyssal_core::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::campaign_map::CampaignMapContent;
use abyssal_formats::sub_info::SubInfo;
use abyssal_sim::EntityId;
use abyssal_ui::UiSound;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::new_game::SubEntry;
use abyssal_ui::screens::shipyard::{Kind, Ship, ShipyardAction, ShipyardModel, ShipyardScreen};
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::shipyard;

use super::Shared;
use super::upgrades::sub_label;

/// The shipyard's window and what it shows.
pub struct ShipyardView {
    pub(super) screen: ShipyardScreen,
    pub(super) model: ShipyardModel,
    /// Every submarine of the enabled packages.
    installed: Vec<SubEntry>,
    looks: Arc<CampaignMapContent>,
    /// The terminal in use.
    terminal: Option<EntityId>,
    /// Crush depths, by submarine: reading them takes its whole file.
    depths: HashMap<String, f32>,
    /// Preview images of submarines in the save.
    previews: HashMap<String, Option<PathBuf>>,
}

impl ShipyardView {
    pub(super) fn new(
        screen: ShipyardScreen,
        installed: Vec<SubEntry>,
        looks: Arc<CampaignMapContent>,
    ) -> Self {
        Self {
            screen,
            model: ShipyardModel::default(),
            installed,
            looks,
            terminal: None,
            depths: HashMap::default(),
            previews: HashMap::default(),
        }
    }

    /// Shows the shipyard, or the window of a terminal.
    pub(super) fn open(
        &mut self,
        view: &mut RoundView<'_>,
        terminal: Option<EntityId>,
        sh: &Shared,
    ) {
        let Some(content) = view.campaign.content.clone() else {
            return;
        };
        self.terminal = terminal;
        self.model.kind = match terminal {
            Some(_) => Kind::Terminal,
            None => Kind::Shop,
        };
        self.depths.clear();
        self.read(view, &content, sh);
        self.screen.open(&self.model);
    }

    /// Opens the terminal the player uses and closes it when they leave
    /// it (§8.1).
    pub(super) fn follow_terminal(&mut self, view: &mut RoundView<'_>, sh: &Shared) {
        let used = view.sim.controlled().and_then(|me| {
            let item = view.sim.interaction(me)?.selected?;
            let content = view.campaign.content.as_ref()?;
            let friendly = view.info.friendly_outpost && view.session.is_some();
            (friendly && super::has_part(view, content, item, "OutpostTerminal")).then_some(item)
        });
        if used == self.terminal {
            return;
        }
        match used {
            Some(item) => self.open(view, Some(item), sh),
            None => {
                self.terminal = None;
                self.screen.close();
            }
        }
    }

    /// One frame.
    pub(super) fn frame(
        &mut self,
        view: &mut RoundView<'_>,
        dt: f32,
        sh: &mut Shared,
    ) -> Vec<UiSound> {
        self.follow_terminal(view, sh);
        if !self.screen.is_open() {
            return Vec::new();
        }
        let Some(content) = view.campaign.content.clone() else {
            return Vec::new();
        };
        let chosen = self.model.crush.as_ref().map(|(n, _)| n.as_str());
        if self.model.balance != abyssal_world::services::balance(view)
            || self.screen.selected() != chosen
        {
            self.read(view, &content, sh);
        }
        let (actions, sounds) = self.screen.update(dt, &self.model, &sh.texts);
        let mut acted = false;
        for a in actions {
            acted = true;
            match a {
                ShipyardAction::Buy(name) => {
                    self.buy(view, &content, &name);
                }
                ShipyardAction::BuyAndSwitch(name, transfer) => {
                    if let Some(s) = self.installed.iter().find(|s| s.info.name == name) {
                        shipyard::buy_and_switch(view, &content, &s.info, transfer);
                    }
                }
                ShipyardAction::Switch(name, transfer) => {
                    shipyard::switch(view, &content, &name, transfer);
                }
                ShipyardAction::Closed => {
                    // Leaving the window is leaving the terminal.
                    if self.terminal.take().is_some()
                        && let Some(me) = view.sim.controlled()
                    {
                        view.sim.select_item(me, None);
                    }
                }
            }
        }
        if acted && self.screen.is_open() {
            self.read(view, &content, sh);
        }
        sounds
    }

    fn buy(&self, view: &mut RoundView<'_>, content: &RoundContent, name: &str) -> bool {
        let Some(s) = self.installed.iter().find(|s| s.info.name == name) else {
            return false;
        };
        shipyard::buy(view, content, &s.info)
    }

    /// The crew's submarines. A client does not have the file of one that was
    /// bought in this round.
    fn owned(&self, view: &RoundView<'_>) -> Vec<SubInfo> {
        let mut out = shipyard::owned(view);
        let installed = self.installed.iter().map(|s| &s.info);
        let new: Vec<SubInfo> = installed
            .filter(|i| shipyard::is_owned(view, &i.name) && out.iter().all(|o| o.name != i.name))
            .cloned()
            .collect();
        out.extend(new);
        out
    }

    fn read(&mut self, view: &RoundView<'_>, content: &RoundContent, sh: &Shared) {
        let t = &sh.texts;
        let next = shipyard::current_or_pending(view);
        let mut infos: Vec<SubInfo> = match self.model.kind {
            Kind::Terminal => self.owned(view),
            Kind::Shop => self
                .installed
                .iter()
                .map(|s| &s.info)
                .filter(|i| shipyard::is_for_sale(view, content, &self.looks, i))
                .cloned()
                .collect(),
        };
        shipyard::sort(&mut infos);
        let title = match self.model.kind {
            Kind::Terminal => t.game("switchsubmarineheader"),
            Kind::Shop => t
                .game("outpostshipyard")
                .replace("[location]", &super::location_name(view)),
        };
        let faction = abyssal_world::services::location(view).and_then(|l| l.faction.clone());
        let ships: Vec<Ship> = infos
            .into_iter()
            .map(|mut info| {
                let known = self.installed.iter().find(|s| s.info.name == info.name);
                let own = info.preview_png.take();
                let preview = known.and_then(|k| k.preview.clone()).or_else(|| {
                    self.previews
                        .entry(info.name.clone())
                        .or_insert_with(|| crate::play::cache_preview(&own?))
                        .clone()
                });
                let owned = shipyard::is_owned(view, &info.name);
                let trusted = owned || shipyard::enough_reputation(view, content, &info);
                Ship {
                    vanilla: known.is_some_and(|k| k.vanilla),
                    label: sub_label(&info, t),
                    preview,
                    price: shipyard::price(view, content, &info),
                    owned,
                    requirement: (!trusted).then(|| {
                        let name = faction
                            .as_ref()
                            .map_or_else(|| "null".to_owned(), |f| t.game(&format!("faction.{f}")));
                        t.game("reputationrequirementforsubpurchase")
                            .replace("[value]", &(info.min_reputation as i32).to_string())
                            .replace("[faction]", &name)
                    }),
                    info,
                }
            })
            .collect();
        let chosen = self
            .screen
            .selected()
            .filter(|_| self.screen.is_open())
            .and_then(|n| ships.iter().find(|s| s.info.name == n));
        let crush = chosen.map(|s| {
            let depth = *self
                .depths
                .entry(s.info.name.clone())
                .or_insert_with(|| shipyard::crush_depth(view, content, &s.info));
            (s.info.name.clone(), depth)
        });
        let owned = self.owned(view);
        let current_label = { owned.iter() }
            .find(|i| i.name == next)
            .map_or_else(|| next.clone(), |i| sub_label(i, t).name);
        let mut model = ShipyardModel {
            revision: self.model.revision,
            kind: self.model.kind,
            title,
            balance: abyssal_world::services::balance(view),
            funds: super::funds(view),
            ships,
            current: shipyard::current(view),
            pending: shipyard::pending_switch(view).map(|p| (p.name.clone(), p.transfer)),
            current_label,
            crush,
        };
        if model != self.model {
            model.revision += 1;
        }
        self.model = model;
    }
}

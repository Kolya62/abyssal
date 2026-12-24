// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The management window of the player's outposts, seen from the game
//! screen: what it shows of the campaign, and carrying out what the player
//! asks for.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md`.

use abyssal_content::home_harbor::Resource;
use abyssal_sim::EntityId;
use abyssal_ui::parse_color;
use abyssal_ui::screens::campaign_map::{Gauge, OutpostModel};
use abyssal_ui::screens::harbor::{
    Block, Figure, Happening, HarborAction, HarborModel, HarborScreen, LogLine, Meter, Overview,
    Reload, Tab, Topic,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::store::currency;
use abyssal_ui::{Color, UiDrawList, UiSound};
use abyssal_world::home_harbor::log::Entry;
use abyssal_world::home_harbor::overview::{self, About, Forecast};
use abyssal_world::home_harbor::{Outpost, catalogs, orders, people, plan, shop};
use abyssal_world::map::CampaignMap;
use abyssal_world::round::{RoundContent, RoundView};

use super::{Shared, harbor_yard};

/// Seconds between looks at the outpost while the window is open.
const INTERVAL: f32 = 1.0;
/// New pictures of modules are shown together this long after the last look.
const PICTURES: f32 = 0.25;
/// Seconds between looks while it is closed.
const LOOK: f32 = 5.0;
/// Seconds of a work shift (`campaign-map.md` §10.4).
const SHIFT: f32 = 600.0;

/// The window and what it shows.
pub struct HarborView {
    pub(super) screen: HarborScreen,
    pub(super) model: HarborModel,
    /// The outpost the overview shows, by its location.
    shown: Option<usize>,
    clock: f32,
    /// The player wants the work ended.
    reload: bool,
    /// There is something to manage: the button is shown.
    pub(super) offered: bool,
    /// Something waits for the player there.
    notice: Option<String>,
    rest: f32,
    /// The tab the model was made for.
    seen: Tab,
    /// The plan of the last look, and pictures for it.
    pub(super) plan: Option<plan::Plan>,
    pub(super) gallery: harbor_yard::Gallery,
    new_pictures: bool,
    /// The management terminal the player uses.
    terminal: Option<EntityId>,
    /// The workstations of the last look.
    stations: Vec<abyssal_sim::sim::makers::MakerView>,
}

impl HarborView {
    pub(super) fn new(screen: HarborScreen) -> Self {
        Self {
            screen,
            model: HarborModel::default(),
            shown: None,
            clock: 0.0,
            reload: false,
            offered: false,
            notice: None,
            rest: 0.0,
            seen: Tab::default(),
            plan: None,
            gallery: harbor_yard::Gallery::default(),
            new_pictures: false,
            terminal: None,
            stations: Vec::new(),
        }
    }

    /// Shows the window with a tab.
    pub(super) fn open(&mut self, tab: Tab, view: &mut RoundView<'_>, sh: &mut Shared) {
        self.seen = tab;
        if let Some(content) = view.campaign.content.clone() {
            self.gallery.opened(view, &content);
        }
        self.read(view, sh);
        self.screen.open(tab);
        self.clock = INTERVAL;
    }

    /// The tab the button opens.
    pub(super) fn first_tab(view: &RoundView<'_>) -> Tab {
        if shop::outpost(view).is_some() {
            Tab::Overview
        } else {
            Tab::Research
        }
    }

    /// Whether the player has just begun to use a management terminal. The
    /// terminal is left when the window closes.
    pub(super) fn follow_terminal(&mut self, view: &mut RoundView<'_>) -> bool {
        let Some(me) = view.sim.controlled() else {
            return false;
        };
        let used = view.sim.interaction(me).and_then(|i| i.selected);
        let used = used.filter(|item| {
            let content = view.campaign.content.as_deref();
            let part = "OutpostManagementComponent";
            content.is_some_and(|c| super::has_part(view, c, *item, part))
        });
        let new = used.is_some() && used != self.terminal;
        if used.is_some() && !new && !self.screen.is_open() {
            view.sim.select_item(me, None);
            self.terminal = None;
            return false;
        }
        self.terminal = used;
        new
    }

    /// Looks from time to time whether the button is needed and has
    /// something to tell.
    pub(super) fn look(&mut self, view: &mut RoundView<'_>, dt: f32, sh: &mut Shared) {
        self.rest -= dt;
        if self.rest > 0.0 || self.screen.is_open() {
            return;
        }
        self.rest = LOOK;
        let session = view.session.as_deref();
        let progress = session.and_then(|s| s.home_harbor.as_ref());
        self.offered = progress.is_some_and(|p| p.has_owned);
        if self.offered {
            self.read(view, sh);
            let ready = self.model.reload.as_ref().filter(|r| r.ready);
            let ready = ready.map(|r| r.tooltip.clone());
            self.notice = ready.or_else(|| self.model.research_idle.clone());
        }
    }

    /// Draws the button.
    pub(super) fn draw_door(&mut self, list: &mut UiDrawList, sh: &Shared) {
        let title = sh.texts.game("outpostbuilderui.title");
        self.screen.draw_door(list, &title, self.notice.as_deref());
    }

    /// The player asked to end the building work: the outpost is to be
    /// saved and loaded again.
    pub(super) fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.reload)
    }

    /// One frame.
    pub(super) fn frame(
        &mut self,
        view: &mut RoundView<'_>,
        dt: f32,
        sh: &mut Shared,
    ) -> Vec<UiSound> {
        if !self.screen.is_open() {
            return Vec::new();
        }
        self.clock -= dt;
        self.new_pictures |= self.gallery.take();
        // Several at once, so that the window is not made anew for each.
        let pictures = self.new_pictures && self.clock < INTERVAL - PICTURES;
        let content = view.campaign.content.clone();
        if self.clock <= 0.0 || pictures || self.seen != self.screen.tab() {
            if self.seen != Tab::Building
                && self.screen.tab() == Tab::Building
                && let Some(content) = &content
            {
                self.gallery.opened(view, content);
            }
            self.seen = self.screen.tab();
            self.clock = INTERVAL;
            self.new_pictures = false;
            self.read(view, sh);
        }
        self.model.shifts = shifts(view);
        let site = harbor_yard::Site {
            plan: self.plan.as_ref(),
            content: content.as_deref(),
            gallery: &self.gallery,
            texts: &sh.texts,
        };
        let (actions, sounds) = self.screen.update(dt, &self.model, &site, &sh.texts);
        let mut acted = false;
        for a in actions {
            acted |= a != HarborAction::Closed;
            self.act(a, view);
        }
        if acted && self.screen.is_open() {
            self.read(view, sh);
        }
        sounds
    }

    fn act(&mut self, action: HarborAction, view: &mut RoundView<'_>) {
        match action {
            HarborAction::Closed => {}
            HarborAction::Show(k) => {
                let owned = view.session.as_deref().map(|s| owned(&s.map));
                self.shown = owned.and_then(|o| o.get(k).copied());
            }
            HarborAction::Research(id) => super::harbor_research::choose(view, Some(&id)),
            HarborAction::StopResearch => super::harbor_research::choose(view, None),
            HarborAction::Recipe { station, hash, on } => {
                if view.sim.switch_recipe(station, hash, on)
                    && let Some(content) = view.campaign.content.clone()
                {
                    abyssal_world::home_harbor::counting::settle(view, &content);
                }
            }
            HarborAction::Build {
                sale,
                gap,
                opening,
                hallway,
            } => build(view, &sale, gap, opening, hallway),
            HarborAction::Move(b, by) => {
                if let Some(content) = view.campaign.content.clone() {
                    let by = [by[0], -by[1]];
                    let moved = plan::shift(view, &content, harbor_yard::what(b), by);
                    if let Err(why) = moved {
                        tracing::warn!("the module stays where it is: {why:?}");
                    }
                }
            }
            HarborAction::TakeBack(Block::Ordered(k)) => {
                if let Some(content) = view.campaign.content.clone() {
                    shop::cancel(view, &content, k);
                }
            }
            HarborAction::TakeBack(Block::Placed(index)) => {
                let goes = shop::outpost(view).is_some_and(|o| o.orders.goes(index));
                if let Err(why) = shop::remove(view, index, !goes) {
                    tracing::warn!("the module cannot be removed: {why:?}");
                }
            }
            HarborAction::Assign { who, station } => {
                if let Some(content) = view.campaign.content.clone()
                    && let Err(why) = people::assign(view, &content, EntityId(who), station)
                {
                    tracing::warn!("they do not get the workstation: {why:?}");
                }
            }
            HarborAction::ToCrew(who) => {
                if let Some(content) = view.campaign.content.clone()
                    && let Err(why) = people::to_crew(view, &content, EntityId(who))
                {
                    tracing::warn!("they do not join the crew: {why:?}");
                }
            }
            HarborAction::ToOutpost(record) => {
                if let Some(content) = view.campaign.content.clone()
                    && let Err(why) = people::to_outpost(view, &content, record)
                {
                    tracing::warn!("they stay in the crew: {why:?}");
                }
            }
            HarborAction::Exchange { device, item } => {
                if let Some(content) = view.campaign.content.clone()
                    && let Err(why) = shop::swap(view, &content, EntityId(device), item)
                {
                    tracing::warn!("the device stays: {why:?}");
                }
            }
            HarborAction::Catalog(k) => {
                if let Some(content) = view.campaign.content.clone()
                    && let Some(c) = content.map.home_harbor.catalogs.get(k)
                    && !catalogs::get(view, &content, c)
                {
                    tracing::warn!("{} does not come into the hands", c.identifier);
                }
            }
            HarborAction::Rename(name) => shop::rename(view, &name),
            HarborAction::Reload => {
                self.reload = true;
                self.screen.close();
            }
        }
    }

    fn read(&mut self, view: &mut RoundView<'_>, sh: &mut Shared) {
        let Some(content) = view.campaign.content.clone() else {
            return;
        };
        let building = self.seen == Tab::Building;
        if self.seen == Tab::Dwellers {
            self.stations = super::harbor_people::stations(view, &content, sh);
        }
        self.plan = building.then(|| plan::plan(view, &content)).flatten();
        let mut model = self.model(view, &content, sh).unwrap_or_default();
        self.gallery.start(&content.prefabs, &sh.root);
        model.revision = self.model.revision;
        model.shifts = self.model.shifts;
        if model != self.model {
            model.revision += 1;
            self.model = model;
        }
    }

    fn model(
        &mut self,
        view: &RoundView<'_>,
        content: &RoundContent,
        sh: &mut Shared,
    ) -> Option<HarborModel> {
        let session = view.session.as_deref()?;
        let map = &session.map;
        let owned = owned(map);
        let tree = super::harbor_research::tree(session, content, sh);
        let here = view
            .campaign
            .level
            .start
            .filter(|_| shop::outpost(view).is_some());
        let known = self.shown.filter(|s| owned.contains(s));
        let shown = known.or(here).or(owned.first().copied());
        let t = &sh.texts;
        let mut out = HarborModel {
            at_home: here.is_some(),
            tree,
            ..HarborModel::default()
        };
        let of_title = here.or(owned.first().copied().filter(|_| owned.len() == 1));
        out.title = of_title.map_or_else(
            || t.game("outpostbuilderui.title"),
            |i| map.locations[i].display_name.clone(),
        );
        // The numbers belong to the outpost the player is at.
        let of_numbers = here.or(owned.first().copied());
        let outpost = |i: usize| map.locations.get(i).and_then(|l| l.outpost.as_deref());
        if let Some(i) = of_numbers
            && let Some(o) = outpost(i)
        {
            let at = At {
                map,
                content,
                index: i,
                o,
            };
            let works = |name: &str| {
                let mut all = o.generators.iter();
                all.any(|g| g.shown_on().eq_ignore_ascii_case(name))
            };
            let home = here.is_some();
            for (icon, id, shown, only_change) in [
                ("FoodIcon", "food", home, false),
                (
                    "EthanolFuelIcon",
                    "ethanol",
                    home && works("EthanolFuel"),
                    false,
                ),
                (
                    "NuclearFuelIcon",
                    "reactorfuel",
                    home && works("ReactorFuel"),
                    false,
                ),
                ("ResearchPointIcon", "researchpoints", true, true),
                ("PopulationIcon", "basepopulation", home, false),
            ] {
                if shown && let Some(m) = at.meter(t, icon, id, only_change) {
                    out.meters.push(m);
                }
            }
            if home {
                let money = abyssal_world::services::balance(view);
                let waits = o.wallet;
                let tip = (waits > 0).then(|| {
                    let text = t.game("outpostui.uncollectedtaxes");
                    text.replace("[amount]", &currency(t, waits))
                });
                out.money = Some((money, tip));
            }
            let points = at.forecast("researchpoints").up;
            let progress = session.home_harbor.as_ref();
            if points > 0.0 && progress.is_some_and(|p| p.active().is_none()) {
                out.research_idle = Some(t.game("outpostbuilderui.researchnotselected"));
            }
        }
        // What can be managed from here.
        let manager = here.and_then(outpost).is_some_and(|o| {
            let named = content.map.home_harbor.items.named("outpostmanagement");
            let there = o.devices.as_ref();
            there.is_some_and(|d| named.iter().any(|i| d.get(i).is_some_and(|n| *n > 0)))
        });
        for tab in Tab::ALL {
            let remote = matches!(tab, Tab::Overview | Tab::Research);
            out.locks[tab as usize] = if here.is_none() || shown != here {
                (!remote).then(|| t.game("outpostbuilderui.unavailablewhennotinoutpost"))
            } else {
                let free = remote || tab == Tab::Building || manager;
                (!free).then(|| t.game("outpostbuilderui.requiremoduleadmin"))
            };
        }
        if let Some(o) = here.and_then(outpost) {
            let ready = o.orders.ready(shifts(view).0);
            let key = match (ready, o.orders.removals.is_empty()) {
                (true, true) => "tooltip",
                (true, false) => "removemodule.tooltip",
                (false, _) => "tooltip.disabled",
            };
            out.reload = Some(Reload {
                ready,
                tooltip: t.game(&format!("outpostbuilderui.SaveAndReloadLevel.{key}")),
            });
        }
        if let Some(i) = shown
            && let Some(o) = outpost(i)
        {
            let at = At {
                map,
                content,
                index: i,
                o,
            };
            let staffed: Option<Vec<i32>> = (Some(i) == here).then(|| {
                let people = view.campaign.dwellers.iter();
                let works = people.filter_map(|d| Some(view.sim.workplace(d.character)?.1));
                works.collect()
            });
            out.overview = at.overview(session, staffed.as_deref(), sh);
            out.overview.outposts = owned
                .iter()
                .map(|i| map.locations[*i].display_name.clone())
                .collect();
            out.overview.shown = owned.iter().position(|k| *k == i).unwrap_or(0);
            // Much to look through: only while it is seen.
            if self.seen == Tab::Resources && Some(i) == here {
                out.stores = super::harbor_stores::stores(&at, view, sh);
            }
            if self.seen == Tab::Dwellers && Some(i) == here {
                out.household = super::harbor_people::household(&at, view, &self.stations, sh);
            }
            if let Some(plan) = self.plan.as_ref().filter(|_| Some(i) == here) {
                out.yard = harbor_yard::yard(&at, view, plan, &mut self.gallery, sh);
            }
        }
        Some(out)
    }
}

/// Buys a module for a gap, if there is room.
fn build(view: &mut RoundView<'_>, sale: &str, gap: u16, opening: usize, hallway: f32) {
    let Some(content) = view.campaign.content.clone() else {
        return;
    };
    let mut all = content.map.home_harbor.modules.iter();
    let Some(m) = all.find(|m| m.identifier.eq_ignore_ascii_case(sale)) else {
        return;
    };
    let gap = EntityId(gap);
    let place = { orders::openings(view).into_iter() }.find(|p| p.gap == gap);
    let own = plan::plan_of(&content, m);
    let room = plan::plan(view, &content).zip(own).and_then(|(plan, own)| {
        let at = own.openings.get(opening)?;
        let new = plan.block(&own, at, gap, hallway, m.nothing_above)?;
        plan.check(&new).ok()
    });
    let (Some(place), Some(())) = (place, room) else {
        tracing::warn!("no room for \"{sale}\" there");
        return;
    };
    if let Err(why) = shop::buy(view, &content, m, &place, opening, hallway) {
        tracing::warn!("\"{sale}\" is not bought: {why:?}");
    }
}

/// The player's outposts, by their locations.
fn owned(map: &CampaignMap) -> Vec<usize> {
    let of = |l: &abyssal_world::map::Location| l.outpost.as_ref().is_some_and(|o| o.player_owned);
    let all = map.locations.iter().enumerate();
    all.filter(|(_, l)| of(l)).map(|(i, _)| i).collect()
}

/// Work shifts the round has lasted, and seconds until the next.
fn shifts(view: &RoundView<'_>) -> (i32, i32) {
    let time = view.campaign.duration.max(0.0);
    // Matches original behaviour: at most five count.
    let steps = (time / SHIFT).min(5.0);
    let left = (1.0 - (steps - steps.floor())) * SHIFT;
    (steps.floor() as i32, left as i32)
}

/// A number as the windows write it: whole, or with one decimal.
pub(super) fn number(n: f32) -> String {
    let n = (n * 10.0).round() / 10.0;
    if (n - n.round()).abs() < 0.001 {
        (n.round() as i32).to_string()
    } else {
        n.to_string()
    }
}

/// A number as the log writes it.
fn logged(n: f32) -> String {
    if n < 1.0 {
        number(n)
    } else {
        (n.floor() as i32).to_string()
    }
}

/// The name of a resource.
pub(super) fn name_of(t: &dyn MenuTexts, r: &Resource) -> String {
    let own = if r.name.is_empty() {
        None
    } else {
        t.game_opt(&r.name).or(Some(r.name.clone()))
    };
    own.or_else(|| t.game_opt(&format!("resource.{}", r.identifier)))
        .unwrap_or_else(|| r.identifier.clone())
}

/// What a resource is.
pub(super) fn meaning_of(t: &dyn MenuTexts, r: &Resource) -> String {
    let key = if r.description.is_empty() {
        format!("resource.{}.description", r.identifier)
    } else {
        r.description.clone()
    };
    t.game_opt(&key).unwrap_or_default()
}

/// The two arrows with what the last shift changed.
pub(super) fn arrows(f: Forecast) -> String {
    let (up, down) = (f.up.round() as i32, f.down.round() as i32);
    if f.up < 0.0001 && f.down < 0.0001 {
        return "‖color:#808080‖‖icon:up‖‖end‖ ‖color:#808080‖‖icon:down‖‖end‖".to_owned();
    }
    let mut out = String::new();
    if f.up > 0.0 {
        out += &format!("‖color:gui.green‖‖icon:up‖‖end‖ {up}");
    }
    if f.down > 0.0 {
        out += &format!(" ‖color:gui.red‖‖icon:down‖‖end‖ {down}");
    }
    out
}

/// An outpost on the map.
pub(super) struct At<'a> {
    pub map: &'a CampaignMap,
    pub content: &'a RoundContent,
    pub index: usize,
    pub o: &'a Outpost,
}

impl At<'_> {
    fn forecast(&self, id: &str) -> Forecast {
        self.o.forecast(self.map, &self.content.map, self.index, id)
    }

    pub(super) fn amount(&self, id: &str) -> f32 {
        self.o
            .amount_of(self.map, &self.content.map, self.index, id)
    }

    fn resource(&self, id: &str) -> Option<&Resource> {
        let data = &self.content.map.home_harbor;
        let there = self.o.stock.as_ref().is_some_and(|s| s.has(data, id));
        let mut all = data.resources.iter();
        all.find(|r| r.identifier.eq_ignore_ascii_case(id))
            .filter(|_| there)
    }

    fn meter(&self, t: &dyn MenuTexts, icon: &'static str, id: &str, only: bool) -> Option<Meter> {
        let r = self.resource(id)?;
        let change = self.forecast(id).sum();
        let value = number(self.amount(id));
        let mut tooltip = t.game(&format!("outpostbuilderuitooltip.{id}"));
        let mut text = value.clone();
        if change.abs() > 0.0001 {
            let (way, sign) = if change > 0.0 {
                ("increasing", "+")
            } else {
                ("decreasing", "")
            };
            let rate = t.game(&format!("outpostbuilderui.generationtooltip.{way}"));
            tooltip += "\n\n";
            tooltip += &rate.replace("[generation]", &number(change.abs()));
            let key = if only {
                "pertickformat"
            } else {
                "pertickformatwithvalue"
            };
            text = t
                .game(&format!("outpostbuilderui.{key}"))
                .replace("[value]", &value)
                .replace("[generation]", &format!("{sign}{}", number(change)));
        }
        let meaning = meaning_of(t, r);
        if !meaning.is_empty() {
            tooltip += "\n\n";
            tooltip += &meaning;
        }
        Some(Meter {
            icon,
            text,
            tooltip,
        })
    }

    fn figure(&self, sh: &mut Shared, id: &str) -> Option<Figure> {
        let r = self.resource(id)?.clone();
        let icon = r.icon.as_ref();
        let icon = icon.and_then(|el| sh.icon(&format!("resource {}", r.identifier), el));
        let (t, bright) = (&sh.texts, "‖color:gui.textcolorbright‖");
        let amount = self.amount(id).floor() as i32;
        Some(Figure {
            icon,
            amount: amount.to_string(),
            change: arrows(self.o.last_change(&self.content.map, id)),
            tooltip: format!("{bright}{}‖end‖\n{}", name_of(t, &r), meaning_of(t, &r)),
        })
    }

    /// A line of the log.
    pub(super) fn line(&self, t: &dyn MenuTexts, e: &Entry) -> String {
        let named = |id: &str| {
            let icon = t.game_opt(&format!("resourceicon.{id}"));
            let name = t.game_opt(&format!("resource.{id}"));
            let name = name.unwrap_or_else(|| id.to_owned());
            icon.map_or(name.clone(), |i| format!("{i} {name}"))
        };
        let key = e.text_key();
        let Some(text) = t.game_opt(&key) else {
            return key;
        };
        let change = t.game(&format!("economylog.Change.{}", e.direction()));
        let change = change.replace("[change]", &logged(e.change.abs()));
        let other = e.location.and_then(|i| self.map.locations.get(i));
        let mut out = text
            .replace(
                "[resourcetype]",
                &format!("‖color:gui.orange‖{}‖color:end‖", named(&e.resource)),
            )
            .replace("[change]", &change);
        for (tag, value) in [
            ("[otherlocation]", other.map(|l| l.display_name.clone())),
            ("[relatedresource]", e.related.as_ref().map(|r| named(&r.0))),
            (
                "[relatedresourcevalue]",
                e.related.as_ref().map(|r| logged(r.1)),
            ),
        ] {
            if let Some(value) = value {
                out = replace_any_case(&out, tag, &value);
            }
        }
        out
    }

    fn overview(
        &self,
        session: &abyssal_world::session::GameSession,
        staffed: Option<&[i32]>,
        sh: &mut Shared,
    ) -> Overview {
        let mut out = Overview::default();
        for a in overview::alerts(session, &self.content.map, self.index, staffed) {
            let mut text = sh.texts.game(&format!("outpostoverview.{}", a.key));
            if let Some(station) = &a.station {
                let item = { self.content.prefabs.item(station) }
                    .and_then(|i| self.content.prefabs.items.get(i));
                let name = sh.texts.game_opt(&format!("EntityName.{station}"));
                let name = name.or_else(|| Some(item?.name.clone()));
                let name = name.unwrap_or_else(|| station.clone());
                let name = format!("‖color:gui.textcolorbright‖{name}‖end‖");
                text = text.replace("[workstation]", &name);
            }
            let topic = match a.about {
                About::Resources => Topic::Resources,
                About::Dwellers => Topic::Dwellers,
                About::Research => Topic::Research,
            };
            out.alerts.push((topic, text));
        }
        out.alerts.sort_by(|a, b| a.1.cmp(&b.1));
        for id in ["food", "wealth", "producedgoods", "security"] {
            out.resources.extend(self.figure(sh, id));
        }
        for id in ["currentpopulation", "bunks", "happiness"] {
            out.people.extend(self.figure(sh, id));
        }
        let data = &self.content.map.home_harbor;
        let t = &sh.texts;
        let building: Vec<String> = { self.o.orders.modules.iter() }
            .map(|order| {
                let mut all = data.modules.iter();
                let m = all.find(|m| m.identifier.eq_ignore_ascii_case(&order.module));
                let name =
                    m.map_or_else(|| order.module.clone(), |m| module_name(t, self.content, m));
                t.game("outpostoverview.modulebuildformat")
                    .replace("[module]", &name)
                    .replace("[steps]", &order.steps.to_string())
            })
            .collect();
        out.building = if building.is_empty() {
            t.game("outpostoverview.nomodulebuilding")
        } else {
            t.game("outpostoverview.modulebuilding")
                .replace("[modules]", &building.join(", "))
        };
        let active = session
            .home_harbor
            .as_ref()
            .and_then(|p| data.technology(p.active()?));
        let active = active.map_or_else(
            || format!("‖color:gui.red‖{}‖end‖", t.game("none")),
            |a| format!("‖color:gui.textcolorbright‖{}‖end‖", technology_name(t, a)),
        );
        out.research = t
            .game("outpostoverview.activeresearch")
            .replace("[research]", &active);
        (out.happenings, out.log) = self.known_for(sh);
        out
    }

    /// The states of the outpost and its log, the newest line first.
    pub(super) fn known_for(&self, sh: &mut Shared) -> (Vec<Happening>, Vec<LogLine>) {
        let data = &self.content.map.home_harbor;
        let (mut happenings, mut log) = (Vec::new(), Vec::new());
        let Some(stock) = &self.o.stock else {
            return (happenings, log);
        };
        let known = stock.indicators(data).filter(|(i, on)| *on && !i.hidden);
        for (i, _) in known {
            let icon = i.icon.as_ref().and_then(|el| {
                let color = el.attr("color");
                let color = color.and_then(|c| parse_color(c, &|_| None).ok());
                let icon = sh.icon(&format!("indicator {}", i.identifier), el)?;
                Some((icon, color.unwrap_or(Color::rgba(255, 0, 0, 255))))
            });
            let key = format!("ResourceStatusIndicator.{}", i.identifier);
            let text = |own: &str, key: &str| {
                let own = Some(own).filter(|o| !o.is_empty());
                let own = own.map(|o| sh.texts.game(o));
                own.unwrap_or_else(|| sh.texts.game(key))
            };
            happenings.push(Happening {
                icon,
                name: text(&i.name, &key),
                text: text(&i.description, &format!("{key}.description")),
            });
        }
        let now = self.map.world_step_count;
        for (step, lines) in stock.log.steps() {
            let ago = sh
                .texts
                .game("timestepago")
                .replace("[amount]", &(now - step).to_string());
            log.extend(lines.iter().rev().map(|e| LogLine {
                text: self.line(&sh.texts, e),
                ago: ago.clone(),
            }));
        }
        (happenings, log)
    }

    /// What the campaign map tells about the outpost.
    fn on_map(&self, sh: &mut Shared) -> Option<OutpostModel> {
        let content = &self.content.map;
        let listed = self.o.listed(self.map, content, self.index);
        if listed.is_empty() {
            return None;
        }
        let mut gauges = Vec::new();
        for s in listed {
            let r = s.resource;
            let icon = r.icon.as_ref();
            let icon = icon.and_then(|el| sh.icon(&format!("resource {}", r.identifier), el));
            let t = &sh.texts;
            let words = amount_words(t, r, s.amount);
            let whole = |n: f32| (n.round_ties_even() as i32).to_string();
            let label = match s.most {
                _ if s.amount < 0.0 => "?".to_owned(),
                Some(most) => t
                    .game("upgrades.progressformat")
                    .replace("[level]", &whole(s.amount))
                    .replace("[maxlevel]", &whole(most)),
                None => whole(s.amount),
            };
            gauges.push(Gauge {
                icon,
                tooltip: format!(
                    "‖color:gui.textcolorbright‖{}‖color:end‖\n{words}",
                    name_of(t, r)
                ),
                part: overview::fullness(self.o, self.map, content, self.index, &s),
                label,
            });
        }
        let (states, log) = self.known_for(sh);
        Some(OutpostModel {
            owned: self.o.player_owned,
            gauges,
            states,
            log,
        })
    }
}

/// What the campaign map tells about the economy of a location; `None`:
/// nothing is known.
pub(super) fn on_map(view: &RoundView<'_>, index: usize, sh: &mut Shared) -> Option<OutpostModel> {
    let content = view.campaign.content.as_deref()?;
    let map = &view.session.as_deref()?.map;
    let l = map.locations.get(index)?;
    let o = l.outpost.as_deref()?;
    if !l.has_outpost(&content.map, map.radiation.as_ref()) {
        return None;
    }
    let at = At {
        map,
        content,
        index,
        o,
    };
    at.on_map(sh)
}

/// An amount in words, with the number.
pub(super) fn amount_words(t: &dyn MenuTexts, r: &Resource, amount: f32) -> String {
    let words = match overview::amount_key(r, amount) {
        "" => number(amount),
        key => t.game(key),
    };
    format!("{words} ({})", amount.floor() as i32)
}

/// Replaces a tag however it is written.
fn replace_any_case(text: &str, tag: &str, value: &str) -> String {
    let low = text.to_ascii_lowercase();
    let mut out = String::new();
    let mut from = 0;
    while let Some(k) = low[from..].find(tag) {
        out += &text[from..from + k];
        out += value;
        from += k + tag.len();
    }
    out + &text[from..]
}

/// The name of a technology.
pub(super) fn technology_name(
    t: &dyn MenuTexts,
    a: &abyssal_content::home_harbor::research::Technology,
) -> String {
    let own = || Some(a.name.clone()).filter(|n| !n.is_empty());
    t.game_opt(&format!("TechnologyName.{}", a.identifier))
        .or_else(own)
        .unwrap_or_else(|| a.identifier.clone())
}

/// The name of a module.
pub(super) fn module_name(
    t: &dyn MenuTexts,
    content: &RoundContent,
    m: &abyssal_content::home_harbor::modules::Module,
) -> String {
    let own = t.game_opt(&m.name).filter(|_| !m.name.is_empty());
    let file = orders::file_of(content, m);
    own.or_else(|| t.game_opt(&format!("Submarine.Name.{}", file?.1.name)))
        .unwrap_or_else(|| t.game("submarinetype.outpostmodule"))
}

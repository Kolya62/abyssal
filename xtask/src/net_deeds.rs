// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the headless player of `cargo xtask net-play` does in the outpost of a campaign: it trades,
//! orders upgrades and exchanges, hires, asks for treatment and starts votes, through the same
//! functions as the game's windows. With a relay in between that records how a server answers
//! (`docs/specs/net-campaign.md`, test plan).

use abyssal_net::campaign::clinic::ClinicRequest;
use abyssal_net::campaign::crew::{CrewRequest, PendingHire, PendingHires, Renaming};
use abyssal_net::client_session::ClientSession;
use abyssal_net::transport::UdpTransport;
use abyssal_world::campaign::money;
use abyssal_world::round::{MultiplayerRound, RoundContent, RoundView};
use abyssal_world::services::hiring;
use abyssal_world::services::refit::{self, Offer, Repair, swaps};
use abyssal_world::services::shipyard;
use abyssal_world::store::{StoreContent, StoreRecord, Tab, desk};
use anyhow::{Context, Result, bail};

/// Something to do some seconds after a round has begun.
#[derive(Debug, Clone)]
pub struct Deed {
    /// When.
    pub at: f64,
    what: String,
    which: Option<String>,
}

/// What can be done.
const KNOWN: &[&str] = &[
    "buy",
    "order",
    "sell",
    "sellsub",
    "upgrade",
    "swap",
    "repair",
    "choose",
    "bench",
    "benchbot",
    "hire",
    "rename",
    "fire",
    "treat",
    "heal",
    "sub",
    "ask",
    "salary",
    "resetsalaries",
    "people",
    "ready",
    "wait",
    "now",
    "become",
    "another",
    "name",
];

impl Deed {
    /// `SECONDS:WHAT[=WHICH]`, for example `12:swap=railgun`.
    pub fn parse(text: &str) -> Result<Self> {
        let (at, what) = text.split_once(':').context("--deed SECONDS:WHAT")?;
        let (what, which) = match what.split_once('=') {
            Some((what, which)) => (what, Some(which.to_owned())),
            None => (what, None),
        };
        if !KNOWN.contains(&what) {
            bail!("--deed: {what} is none of {KNOWN:?}");
        }
        Ok(Self {
            at: at.parse().context("--deed SECONDS:WHAT")?,
            what: what.to_owned(),
            which,
        })
    }

    fn is(&self, item: &str) -> bool {
        let same = |w: &String| w.eq_ignore_ascii_case(item);
        self.which.as_ref().is_none_or(same)
    }

    fn number(&self, otherwise: i32) -> i32 {
        let given = self.which.as_ref().and_then(|w| w.parse().ok());
        given.unwrap_or(otherwise)
    }

    /// Does it. Returns what has come of it on this side.
    pub fn perform(
        &self,
        session: &mut ClientSession<UdpTransport>,
        round: &mut MultiplayerRound,
        stores: &StoreContent,
    ) -> String {
        let Some(content) = round.round.campaign.content.clone() else {
            return "no content".to_owned();
        };
        let view = &mut round.round.view();
        let done = match self.what.as_str() {
            "buy" => self.buy(view, &content, stores, true),
            "order" => self.buy(view, &content, stores, false),
            "sell" => self.sell(view, &content, stores, false),
            "sellsub" => self.sell(view, &content, stores, true),
            "upgrade" => self.upgrade(view, &content),
            "swap" => self.swap(view, &content),
            "repair" => Some(format!(
                "{:?}",
                [Repair::Hull, Repair::Items].map(|what| {
                    let price = refit::repair_price(view, &content, what);
                    (price, refit::buy_repair(view, &content, what))
                })
            )),
            "choose" => choose(session, self.number(1)),
            "hire" => {
                session.ask_crew(&CrewRequest {
                    hire: true,
                    ..CrewRequest::default()
                });
                Some("asked".to_owned())
            }
            "bench" => first_pending(session).map(|info| {
                session.toggle_bench(info, true);
                format!("{info}")
            }),
            "benchbot" => first_bot(session).map(|(info, name)| {
                session.toggle_bench(info, false);
                name
            }),
            "people" => Some(format!(
                "{}; {}",
                people(view, &content),
                after_death(session, view)
            )),
            "ready" => {
                session.start_ready_check();
                Some("asked".to_owned())
            }
            "rename" => first_bot(session).map(|(info, name)| {
                let renaming = Renaming {
                    info,
                    name: format!("{name} II"),
                    in_crew: true,
                };
                session.ask_crew(&CrewRequest {
                    rename: Some(renaming),
                    ..CrewRequest::default()
                });
                name
            }),
            "fire" => first_bot(session).map(|(info, name)| {
                session.ask_crew(&CrewRequest {
                    fire: Some(info),
                    ..CrewRequest::default()
                });
                name
            }),
            "salary" => {
                let me = view.sim.controlled();
                money::set_salary(view, me, self.number(15));
                money::set_salary(view, None, self.number(15) + 1);
                Some("asked".to_owned())
            }
            "resetsalaries" => {
                money::reset_salaries(view);
                Some("asked".to_owned())
            }
            "treat" => {
                session.ask_clinic(&ClinicRequest::AddEverything);
                Some("everything of everybody is to be treated".to_owned())
            }
            "heal" => {
                session.ask_clinic(&ClinicRequest::Heal);
                Some("asked".to_owned())
            }
            "wait" | "now" => {
                let wait = self.what == "wait";
                session.answer_after_death(wait);
                Some(after_death(session, view))
            }
            "become" => self.go_on(session, view, &content),
            "name" => {
                let me = { view.sim.controlled() }
                    .and_then(|c| view.sim.character_info(c))
                    .map_or(0, |i| i.id);
                let name = self.which.clone().unwrap_or_else(|| "Somebody".to_owned());
                let renaming = Renaming {
                    info: me,
                    name,
                    in_crew: true,
                };
                session.ask_crew(&CrewRequest {
                    rename: Some(renaming),
                    ..CrewRequest::default()
                });
                Some(after_death(session, view))
            }
            "another" => {
                session.change_character();
                Some(after_death(session, view))
            }
            "sub" => self.submarine(session, view, &content),
            "ask" => {
                let me = view.sim.controlled();
                let amount = self.number(100);
                Some(money::transfer(view, None, me, amount).to_string())
            }
            _ => None,
        };
        format!("{self:?}: {done:?}")
    }

    fn buy(
        &self,
        view: &mut RoundView<'_>,
        content: &RoundContent,
        stores: &StoreContent,
        now: bool,
    ) -> Option<String> {
        let session = view.session.as_deref_mut()?;
        let place = session.map.locations.get(session.map.current_location?)?;
        let cheap = |r: &StoreRecord| {
            let found = r.stock.iter().find(|s| {
                let item = stores.item(&s.item);
                let price = item.and_then(|i| i.price_info(r.price_key(&s.item)));
                let small = item.is_some_and(|i| i.tags.iter().any(|t| t == "smallitem"));
                let open = price.is_some_and(|p| p.reputation.is_empty());
                s.quantity > 2 && open && self.is(&s.item) && small
            })?;
            Some((r.key.clone(), found.item.clone()))
        };
        let (key, item) = place.stores.records().iter().find_map(cheap)?;
        let count = 2;
        let trade = &mut session.trade;
        if !trade.change_crate(&key, Tab::Buy, &item, count, 100) {
            return None;
        }
        let out = desk::purchase(view, content, stores, &key, now)?;
        let me = view
            .sim
            .controlled()
            .and_then(|c| view.sim.character_info(c));
        let hash = me.map(|i| i.identity_hash());
        Some(format!(
            "{count} {item} at {key} for {hash:?}: {:?}",
            out.money
        ))
    }

    fn sell(
        &self,
        view: &mut RoundView<'_>,
        content: &RoundContent,
        stores: &StoreContent,
        from_sub: bool,
    ) -> Option<String> {
        let items = view.sim.trade_items();
        let foreign = desk::foreign_items(view);
        let groups = desk::sellable(view, stores, &items, &foreign, from_sub);
        let session = view.session.as_deref_mut()?;
        let place = session.map.locations.get(session.map.current_location?)?;
        let takes = |r: &StoreRecord| {
            let group = groups.iter().find(|g| {
                let item = stores.item(&g.item);
                let known = item.is_some_and(|i| i.price_info(r.price_key(&g.item)).is_some());
                known && self.is(&g.item)
            })?;
            Some((r.key.clone(), group.item.clone()))
        };
        let (key, item) = place.stores.records().iter().find_map(takes)?;
        let tab = if from_sub { Tab::SellSub } else { Tab::Sell };
        session.trade.change_crate(&key, tab, &item, 1, 1);
        let out = desk::sell(view, content, stores, &key, tab, &groups)?;
        Some(format!("{item} at {key}: {:?}", out.money))
    }

    fn upgrade(&self, view: &mut RoundView<'_>, content: &RoundContent) -> Option<String> {
        let have = refit::materials(view);
        let u = &content.prefabs.upgrades;
        let modules = u.modules.len();
        let all = (0..u.categories.len())
            .flat_map(|category| (0..modules).map(move |module| Offer { category, module }));
        for offer in all {
            let Some((module, category)) = refit::names_of(content, offer) else {
                continue;
            };
            if self.is(&module)
                && refit::offer_named(content, &module, &category) == Some(offer)
                && refit::applies(view, content, offer)
                && refit::can_buy(view, content, offer, &have)
            {
                let price = refit::price(view, content, offer);
                let done = refit::buy(view, content, offer);
                return Some(format!("{module} in {category} for {price}: {done}"));
            }
        }
        None
    }

    fn swap(&self, view: &mut RoundView<'_>, content: &RoundContent) -> Option<String> {
        let slots = &view.session.as_deref()?.services.refit.slots;
        let ids: Vec<i64> = slots.keys().copied().collect();
        if self.which.as_deref() == Some("list") {
            let names = |id: &i64| {
                let choices = swaps::choices(view, content, *id).into_iter();
                let names = choices.filter_map(|i| content.prefabs.items.get(i));
                let names: Vec<&str> = names.map(|p| p.identifier.as_str()).collect();
                let slot = swaps::slot(view, *id)?;
                let own = &content.prefabs.items.get(slot.prefab)?.identifier;
                Some(format!("{own} {:?}: {names:?}", slot.entity))
            };
            return Some(ids.iter().filter_map(names).collect::<Vec<_>>().join("; "));
        }
        for id in ids {
            let new = swaps::choices(view, content, id).into_iter().find(|&i| {
                let item = content.prefabs.items.get(i);
                item.is_some_and(|p| self.is(&p.identifier))
            });
            let Some(new) = new else { continue };
            let entity = swaps::slot(view, id).map(|s| s.entity);
            let cost = swaps::cost(view, content, id, new);
            let done = swaps::swap(view, content, id, new);
            let name = &content.prefabs.items[new].identifier;
            return Some(format!("{entity:?} ({id}) for {name} at {cost}: {done}"));
        }
        None
    }

    /// Goes on as somebody else after permanent death: `candidate`, `bench`, or a bot of the crew.
    fn go_on(
        &self,
        session: &mut ClientSession<UdpTransport>,
        view: &RoundView<'_>,
        content: &RoundContent,
    ) -> Option<String> {
        let members = hiring::members(view, content).into_iter();
        let bench = self.which.as_deref() == Some("bench");
        let chosen = if self.which.as_deref() == Some("candidate") {
            let first = hiring::offer(view)?.available.first()?;
            (first.info.id, first.info.name.clone())
        } else {
            { members }
                .find(|m| m.bench == bench)
                .map(|m| (m.info.id, m.info.name))?
        };
        session.go_on_as(chosen.0);
        Some(format!("{chosen:?}, {}", after_death(session, view)))
    }

    fn submarine(
        &self,
        session: &ClientSession<UdpTransport>,
        view: &mut RoundView<'_>,
        content: &RoundContent,
    ) -> Option<String> {
        let offered = session.subs().offered();
        let sub = offered.map(|s| &s.info).find(|i| {
            self.is(&i.name) && i.campaign_compatible() && !shipyard::is_owned(view, &i.name)
        })?;
        shipyard::buy_and_switch(view, content, sub, true);
        let price = shipyard::price(view, content, sub);
        Some(format!("{} for {price}", sub.name))
    }
}

/// How the player stands after their character has died.
fn after_death(session: &ClientSession<UdpTransport>, view: &RoundView<'_>) -> String {
    let round = session.round();
    let own = round.and_then(|r| r.own());
    let known = session.campaign().and_then(|c| c.own_character());
    let known = known.map(|c| (c.id, c.name.clone(), c.permanently_dead, c.renaming));
    let alive = own.map(|c| (c, view.sim.character_alive(c), view.sim.purse(c)));
    format!(
        "{alive:?}, the campaign knows {known:?}, waits {:?}, asked {:?} times",
        session.waits(),
        round.map(|r| r.questions()),
    )
}

/// The crew and the candidates as this client's windows would show them.
fn people(view: &RoundView<'_>, content: &RoundContent) -> String {
    let offer = hiring::offer(view);
    let pending = offer.map(|o| o.pending.clone()).unwrap_or_default();
    let members = hiring::members(view, content).into_iter();
    let members: Vec<_> = members
        .map(|m| (m.info.id, m.info.name, m.bench, m.character))
        .collect();
    format!(
        "{} candidates, pending {pending:?}, {} in service, {members:?}",
        offer.map_or(0, |o| o.available.len()),
        hiring::crew_size(view),
    )
}

/// Who is first on the list of those to be hired.
fn first_pending(session: &ClientSession<UdpTransport>) -> Option<u16> {
    let pending = &session.crew_state()?.pending.0;
    pending.first().map(|p| p.info)
}

/// The first bot of the crew.
fn first_bot(session: &ClientSession<UdpTransport>) -> Option<(u16, String)> {
    let bot = session.crew_state()?.crew.first()?;
    Some((bot.id, bot.name.clone()))
}

/// Puts the first people there are on the list of those to be hired. The server hires who was on it
/// before a message came, so that takes another one.
fn choose(session: &mut ClientSession<UdpTransport>, count: i32) -> Option<String> {
    let count = usize::try_from(count).ok()?;
    let candidates = &session.crew_state()?.candidates;
    let chosen: Vec<_> = { candidates.iter().take(count) }
        .map(|c| (c.info.id, c.info.name.clone(), c.salary))
        .collect();
    let pending = { chosen.iter() }
        .map(|(info, ..)| PendingHire {
            info: *info,
            reserve: false,
        })
        .collect();
    session.ask_crew(&CrewRequest {
        pending: Some(PendingHires(pending)),
        ..CrewRequest::default()
    });
    Some(format!("{chosen:?}"))
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a client's player does in the campaign during a round: its own copy changes at once, the
//! server hears of it, and its word is waited for. Money, the stores of the location, votes.
//!
//! Rules: `docs/specs/net-campaign.md` §4.3, §5, §6, §12; ADR 0034 §2.

use super::*;
use crate::bridge::campaign::{self as bridge, CampaignParts, Route};
use crate::campaign::CampaignRequest;
use crate::campaign::fields::{NetFields, read_fields, write_fields};
use crate::campaign::flags::{CampaignFlag, FlagSet};
use crate::campaign::money::{MoneyTransfer, SalaryChange, WalletNews};
use crate::campaign::trade::{PurchaseLine, SoldLine, StoreLines, StoreRejection, StoresMessage};
use crate::campaign::update::{PaidRepairs, SwapLine};
use crate::campaign::votes::{
    Ballot, CampaignVote, RunningVote, SubChange, VoteStage, VoteSubject, VoteTopic,
};
use crate::codec::read_wire;
use crate::server_settings::Setting;
use abyssal_sim::sim::purse::Purse;
use abyssal_world::campaign::asks::{CampaignAsk, SubDeal};
use abyssal_world::campaign::money::Actor;
use abyssal_world::campaign::reputation::{self, Change};
use abyssal_world::campaign::round_state::{Rights, RoundNotice};
use abyssal_world::round::{RoundContent, RoundView};
use abyssal_world::services::shipyard;
use abyssal_world::session::GameSession;
use abyssal_world::store::stores_from_xml;
use std::sync::Arc;

/// Seconds after a change of one's own during which the server's word for the same parts waits: it
/// may be from before the server knew.
const HOLD: f32 = 1.0;
/// Seconds a vote is shown beyond its time if nothing is heard of its end.
const VOTE_PATIENCE: f64 = 10.0;

/// The parts a player changes.
const MINE: [CampaignFlag; 7] = [
    CampaignFlag::Repairs,
    CampaignFlag::Map,
    CampaignFlag::Upgrades,
    CampaignFlag::BuyCrate,
    CampaignFlag::SubSellCrate,
    CampaignFlag::Purchases,
    CampaignFlag::Sales,
];

/// Everything of the campaign a player can change, as the server was told last.
#[derive(Debug, Clone, Default, PartialEq)]
struct Choices {
    route: Route,
    repairs: PaidRepairs,
    buy_crate: StoreLines<PurchaseLine>,
    sub_sell_crate: StoreLines<PurchaseLine>,
    purchases: StoreLines<PurchaseLine>,
    sales: StoreLines<SoldLine>,
    swaps: Vec<SwapLine>,
}

impl Choices {
    fn of(session: &GameSession, content: &RoundContent) -> Self {
        let parts = CampaignParts::of(session, content, &[]);
        Self {
            route: bridge::route_of(session),
            repairs: parts.repairs,
            buy_crate: parts.buy_crate.lines,
            sub_sell_crate: parts.sub_sell_crate.lines,
            purchases: parts.purchases.lines,
            sales: parts.sales.lines,
            swaps: parts.refit.swaps,
        }
    }
}

/// What a client's player has done in the running round, and what came about it from the server.
#[derive(Debug, Default)]
pub(super) struct Dealings {
    told: Option<Choices>,
    /// Seconds for which the server's word about [`MINE`] waits.
    hold: f32,
    money: Vec<WalletNews>,
    stores: Option<StoresMessage>,
    /// Votes that have passed.
    passed: Vec<(VoteTopic, SubChange)>,
}

impl Dealings {
    /// Whether the server's word for a part waits.
    pub(super) fn holds(&self, flag: CampaignFlag) -> bool {
        self.hold > 0.0 && MINE.contains(&flag)
    }

    /// Time passes. True when the server may be asked again how things are.
    fn step(&mut self, dt: f32) -> bool {
        let held = self.hold > 0.0;
        self.hold = (self.hold - dt).max(0.0);
        held && self.hold <= 0.0
    }

    /// What there is to tell the server, if anything. The bought levels of upgrades are taken: they
    /// are sent once.
    fn news(
        &mut self,
        session: &mut GameSession,
        content: &RoundContent,
    ) -> Option<CampaignRequest> {
        let now = Choices::of(session, content);
        let ordered = std::mem::take(&mut session.services.refit.ordered);
        let changed = self.told.as_ref().is_some_and(|t| *t != now) || !ordered.is_empty();
        self.told = Some(now);
        changed.then(|| {
            self.hold = HOLD;
            bridge::request_of(session, content, &ordered)
        })
    }

    /// The copy is as the server says.
    pub(super) fn agree(&mut self, session: &GameSession, content: &RoundContent) {
        self.told = Some(Choices::of(session, content));
    }
}

/// A vote of the crew as the player sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct OngoingVote {
    /// What it is about.
    pub topic: VoteTopic,
    /// What exactly.
    pub about: VoteSubject,
    /// Who began it (session number).
    pub starter: u8,
    /// When it began, and how many seconds there are.
    pub since: f64,
    /// Its time.
    pub seconds: u8,
    /// How many are for it, how many against it, how many may vote.
    pub counts: [u8; 3],
    /// What this player has answered.
    pub mine: Ballot,
}

/// A vote that is over.
#[derive(Debug, Clone, PartialEq)]
pub struct VoteResult {
    /// The vote as it was.
    pub vote: OngoingVote,
    /// It has passed.
    pub passed: bool,
}

impl<S: Datagram> ClientSession<S> {
    /// The crew's vote that runs.
    #[must_use]
    pub fn crew_vote(&self) -> Option<&OngoingVote> {
        self.crew_vote.as_ref()
    }

    /// Answers the vote that runs.
    pub fn answer_vote(&mut self, ballot: Ballot) {
        if let Some(vote) = &mut self.crew_vote {
            vote.mine = ballot;
            let answer = CampaignVote::Answer(vote.topic, ballot);
            self.vote(&ClientVote::Campaign(answer));
        }
    }

    /// The server tells how the votes stand.
    pub(super) fn take_votes(&mut self, status: VoteStatus) {
        self.vote_news.extend(status.running.clone());
        self.lobby.votes = status;
    }

    /// Goes through what has been told of the crew's votes.
    pub(super) fn follow_votes(&mut self, now: f64) {
        for told in std::mem::take(&mut self.vote_news) {
            self.follow_vote(told, now);
        }
        // The word about its end may have been lost with the round.
        let late = |v: &OngoingVote| now - v.since > f64::from(v.seconds) + VOTE_PATIENCE;
        if self.round.is_none() || self.crew_vote.as_ref().is_some_and(late) {
            self.crew_vote = None;
        }
    }

    fn follow_vote(&mut self, told: RunningVote, now: f64) {
        let me = self.lobby.my_session_id;
        let RunningVote {
            topic,
            yes,
            no,
            voters,
            stage,
        } = told;
        let count = |list: &[u8]| u8::try_from(list.len()).unwrap_or(u8::MAX);
        let counts = [count(&yes), count(&no), voters];
        match stage {
            VoteStage::Started {
                starter,
                seconds,
                about,
            } => {
                let known =
                    |v: &OngoingVote| v.topic == topic && v.starter == starter && v.about == about;
                if !self.crew_vote.as_ref().is_some_and(known) {
                    let mine = if starter == me {
                        Ballot::Yes
                    } else {
                        Ballot::None
                    };
                    self.crew_vote = Some(OngoingVote {
                        topic,
                        about,
                        starter,
                        since: now,
                        seconds,
                        counts,
                        mine,
                    });
                }
            }
            VoteStage::Running => {}
            VoteStage::Over { passed, sub } => {
                if let Some(vote) = self.crew_vote.take() {
                    let vote = OngoingVote { counts, ..vote };
                    let result = VoteResult { vote, passed };
                    self.events
                        .push_back(SessionEvent::VoteOver(Box::new(result)));
                }
                let sub = sub.filter(|_| passed);
                if let Some((campaign, sub)) = self.campaign.as_mut().zip(sub) {
                    campaign.dealings.passed.push((topic, sub));
                }
            }
        }
        if let Some(vote) = &mut self.crew_vote {
            vote.counts = counts;
        }
    }

    /// The server tells of money.
    pub(super) fn read_money(&mut self, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let news: WalletNews = read_fields(r)?;
        let Some(campaign) = &mut self.campaign else {
            return Ok(());
        };
        if campaign.in_round {
            campaign.dealings.money.push(news);
        } else if let Some(session) = &mut campaign.session {
            for w in news.0.iter().filter(|w| w.character.is_none()) {
                set_bank(session, w.balance, w.salary);
            }
            self.events.push_back(SessionEvent::CampaignChanged);
        }
        Ok(())
    }

    /// The server tells of the stores.
    pub(super) fn read_stores(&mut self, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let message: StoresMessage = read_wire(r)?;
        if let Some(campaign) = &mut self.campaign
            && message.campaign_id == campaign.number()
        {
            campaign.dealings.stores = Some(message);
        }
        Ok(())
    }

    /// The server has not done what this client believes to have done at a store.
    pub(super) fn read_rejection(&mut self, r: &mut BitReader) -> NetResult<()> {
        r.read_byte()?;
        let message: StoreRejection = read_wire(r)?;
        if let Some(campaign) = &mut self.campaign {
            campaign.dealings.hold = 0.0;
            campaign.parts.step_back(message.parts);
        }
        Ok(())
    }

    /// Who this player is in the campaign and what they may do.
    pub(super) fn take_role(&self, round: &mut RoundView<'_>) {
        let may = |what| self.may_manage_in(round.sim, what);
        let lobby = &self.lobby;
        let owner = lobby.me().is_some_and(|me| me.is_owner);
        let looks_on = round.session.is_some() && !may(permission::MANAGE_MAP);
        let rights = Rights {
            sell_own: may(permission::SELL_INVENTORY_ITEMS),
            sell_sub: may(permission::SELL_SUB_ITEMS),
            deliver_now: owner
                || lobby.may(permission::MANAGE_CAMPAIGN)
                || lobby.settings.on(Setting::AllowImmediateItemDelivery),
            refit: may(permission::MANAGE_CAMPAIGN),
            hire: may(permission::MANAGE_HIRES),
            from_afar: lobby.settings.on(Setting::AllowRemoteCampaignInteractions),
        };
        let actor = Actor {
            character: round.sim.controlled(),
            number: lobby.my_session_id,
            bank: may(permission::MANAGE_MONEY),
        };
        let [forever, ironman] = self.permadeath();
        let replacing = self.replacing(round.sim);
        let campaign = &mut *round.campaign;
        campaign.looks_on = looks_on;
        campaign.dead_become_bots = forever && !ironman;
        campaign.replacing = replacing;
        if round.session.is_some() {
            let characters = lobby.clients.iter().filter(|c| c.in_game);
            campaign.player_characters = { characters.map(|c| EntityId(c.character_id)) }
                .filter(|c| c.0 != 0)
                .collect();
            campaign.rights = rights;
            campaign.actor = Some(actor);
            let most = lobby.settings.number(Setting::MaximumMoneyTransferRequest);
            campaign.most_to_ask_for = most as i32;
        }
    }

    /// What the player has done goes to the server; what the server says is taken over.
    pub(super) fn deal(&mut self, round: &mut RoundView<'_>, dt: f32) {
        let asks = std::mem::take(&mut round.campaign.asks);
        let Some(campaign) = self.campaign.as_mut().filter(|c| c.in_round) else {
            return;
        };
        let (Some(session), Some(content)) = (round.session.as_deref_mut(), &campaign.content)
        else {
            return;
        };
        let content = Arc::clone(content);
        // What the player has done goes out before the server's word is taken over.
        let request = campaign.dealings.news(session, &content);
        if campaign.dealings.step(dt) {
            // If the server does not agree, it says so by telling how things are.
            campaign
                .parts
                .step_back(MINE.into_iter().collect::<FlagSet>());
        }
        if let Some(update) = campaign.waiting.take() {
            let subs: Vec<&str> = self.lobby.subs.iter().map(|s| s.name.as_str()).collect();
            let before = standings(session, &content);
            if campaign.take_into(session, &update, &subs) {
                campaign.dealings.agree(session, &content);
                self.events.push_back(SessionEvent::CampaignChanged);
            }
            let after = standings(session, &content).into_iter();
            for ((faction, old), (_, new)) in before.into_iter().zip(after) {
                let change = Change { faction, old, new };
                if change.increase() != 0 {
                    round.campaign.notices.push(RoundNotice::Reputation(change));
                }
            }
        }
        let save = campaign.save;
        let message = campaign.dealings.stores.take();
        campaign.dealings.stores = message.filter(|m| !take_stores(session, &content, m, save));
        for news in std::mem::take(&mut campaign.dealings.money) {
            take_money(round, &news);
        }
        for (topic, sub) in std::mem::take(&mut campaign.dealings.passed) {
            let deal = match topic {
                VoteTopic::BuyAndSwitch => SubDeal::BuyAndSwitch,
                VoteTopic::Switch => SubDeal::Switch,
                _ => SubDeal::Buy,
            };
            shipyard::follow(round, &content, deal, &sub.name, sub.move_items);
        }
        self.follow_people(round, &content);
        if let Some(request) = request {
            self.command(&ServerCommand::Campaign(Box::new(request)));
        }
        for ask in asks {
            self.ask(ask);
        }
    }

    fn ask(&mut self, ask: CampaignAsk) {
        use ClientPacketHeader as H;
        let number = |p: Option<EntityId>| p.map(|c| c.0);
        match ask {
            CampaignAsk::Submarine {
                deal,
                name,
                move_items,
            } => {
                let topic = match deal {
                    SubDeal::BuyAndSwitch => VoteTopic::BuyAndSwitch,
                    SubDeal::Buy => VoteTopic::Buy,
                    SubDeal::Switch => VoteTopic::Switch,
                };
                let sub = SubChange { name, move_items };
                self.vote(&ClientVote::Campaign(CampaignVote::Sub(topic, sub)));
            }
            CampaignAsk::Money { from, to, amount } => {
                let transfer = MoneyTransfer {
                    from: number(from),
                    to: number(to),
                    amount,
                };
                self.send_fields(H::TransferMoney, &transfer);
            }
            CampaignAsk::Salary { of, salary } => {
                let change = SalaryChange {
                    character: number(of),
                    salary,
                };
                self.send_fields(H::RewardDistribution, &change);
            }
            CampaignAsk::ResetSalaries => self.send(H::ResetRewardDistribution, |_| {}),
            CampaignAsk::Crew(ask) => self.ask_about_crew(&ask),
            CampaignAsk::Clinic(ask) => self.ask_at_clinic(&ask),
        }
    }

    fn send_fields<T: NetFields + Clone>(&mut self, header: ClientPacketHeader, value: &T) {
        self.send(header, |w| write_fields(value, w));
    }
}

/// Every faction's reputation.
fn standings(session: &GameSession, content: &RoundContent) -> Vec<(String, f32)> {
    let factions = content.map.factions.iter();
    let Some(c) = session.campaign() else {
        return Vec::new();
    };
    factions
        .map(|f| (f.identifier.clone(), reputation::value(c, f)))
        .collect()
}

fn set_bank(session: &mut GameSession, balance: i32, salary: i32) {
    if let Some(c) = session.campaign_mut() {
        c.wallet.set_balance(balance);
        c.wallet.reward_distribution = salary;
    }
}

/// Takes over what the server says about money.
fn take_money(round: &mut RoundView<'_>, news: &WalletNews) {
    for w in &news.0 {
        let Some(id) = w.character.map(EntityId) else {
            if let Some(session) = round.session.as_deref_mut() {
                set_bank(session, w.balance, w.salary);
            }
            continue;
        };
        let purse = Purse {
            money: w.balance,
            salary: w.salary,
        };
        // Somebody this client does not know yet brings the money along.
        let known = round.sim.set_purse(id, purse);
        if let Some(amount) = w.balance_change.filter(|a| known && *a != 0) {
            round.campaign.notices.push(RoundNotice::Money {
                character: id,
                amount,
            });
        }
    }
}

/// Takes over the stores the server has told of. False if they are newer than the save this client
/// has: loading that save would undo it.
fn take_stores(
    session: &mut GameSession,
    content: &RoundContent,
    message: &StoresMessage,
    save: u16,
) -> bool {
    if is_newer(message.save_id, save) {
        return false;
    }
    let at = usize::from(message.location);
    if message.save_id != save || session.map.current_location != Some(at) {
        return true;
    }
    let Some(place) = session.map.locations.get_mut(at) else {
        return true;
    };
    let ty = content.map.location_type(&place.location_type);
    let balance = ty.map_or(0, |t| t.store.initial_balance);
    match stores_from_xml(&message.xml, &place.stores, balance) {
        Ok(stores) => {
            place.stores = stores;
            session.trade.revision = session.trade.revision.wrapping_add(1);
        }
        Err(e) => tracing::error!("the server's stores: {e}"),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_servers_word_waits_for_a_second_after_a_change() {
        let mut d = Dealings::default();
        assert!(!d.holds(CampaignFlag::Map));
        assert!(!d.step(0.5), "nothing to ask for");
        d.hold = HOLD;
        assert!(d.holds(CampaignFlag::Purchases));
        assert!(
            !d.holds(CampaignFlag::Reputation),
            "nobody changes that here"
        );
        assert!(!d.step(0.6));
        assert!(d.holds(CampaignFlag::Map));
        assert!(d.step(0.6), "now it counts");
        assert!(!d.holds(CampaignFlag::Map));
        assert!(!d.step(0.6), "asked once");
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The money of a multiplayer campaign on the server: what the clients are told of the bank and the
//! wallets, moving money, salaries; and the stores of the location when they change.
//!
//! Rules: `docs/specs/net-campaign.md` §5, §6.

use super::*;
use crate::campaign::fields::{read_fields, write_fields};
use crate::campaign::money::{MoneyTransfer, SalaryChange, WalletNews, WalletUpdate};
use crate::campaign::trade::StoresMessage;
use crate::campaign::votes::{VoteSubject, VoteTopic};
use crate::codec::write_wire;
use abyssal_sim::sim::purse::Purse;
use abyssal_world::campaign::money;
use abyssal_world::round::RoundView;
use abyssal_world::store::{LocationStores, stores_to_xml};
use campaign_requests::Wish;

/// Seconds between two looks at the stores of the location.
const STORES_INTERVAL: f64 = 1.0;

/// Whose money it is on the wire; `None` is the bank.
type Pocket = Option<EntityId>;

/// What the clients know of everybody's money.
#[derive(Debug, Default)]
pub(super) struct PurseWatch {
    told: Vec<(Pocket, Purse)>,
    /// To be told although nothing has changed: a client may have been wrong.
    again: Vec<Pocket>,
    /// The clients who know it.
    clients: Vec<u8>,
}

impl PurseWatch {
    /// Everybody is told of this money with the next news.
    pub(super) fn tell_again(&mut self, whose: Pocket) {
        if !self.again.contains(&whose) {
            self.again.push(whose);
        }
    }

    /// Looks at the money: what has changed since the last look, and everything there is.
    fn look(&mut self, now: Vec<(Pocket, Purse)>) -> [WalletNews; 2] {
        let again = std::mem::take(&mut self.again);
        let mut news = WalletNews::default();
        let mut all = WalletNews::default();
        for (whose, purse) in &now {
            let known = self.told.iter().find(|(w, _)| w == whose);
            // A new character's money comes with the news of its appearance.
            let before = known.map_or(*purse, |(_, p)| *p);
            let change = |now: i32, before: i32| (now != before).then(|| now - before);
            let update = WalletUpdate {
                character: whose.map(|c| c.0),
                salary_change: change(purse.salary, before.salary),
                balance_change: change(purse.money, before.money),
                salary: purse.salary,
                balance: purse.money,
            };
            if *purse != before || again.contains(whose) {
                news.0.push(update.clone());
            }
            all.0.push(WalletUpdate {
                salary_change: None,
                balance_change: None,
                ..update
            });
        }
        self.told = now;
        [news, all]
    }
}

/// What the clients know of the stores of the location.
#[derive(Debug, Default)]
pub(super) struct StoresWatch {
    /// The stores as they were at the last look, and where.
    seen: Option<(usize, LocationStores)>,
    next_look: f64,
    /// They have changed since the campaign was saved: whoever comes has to be told.
    changed: bool,
    clients: Vec<u8>,
}

/// The bank and the living players' money.
fn all_money(view: &RoundView<'_>) -> Vec<(Pocket, Purse)> {
    let campaign = view.session.as_deref().and_then(|s| s.campaign());
    let bank = campaign.map(|c| Purse {
        money: c.wallet.balance,
        salary: c.wallet.reward_distribution,
    });
    let players = money::living_players(view).into_iter();
    { bank.map(|b| (None, b)).into_iter() }
        .chain(players.map(|c| (Some(c), view.sim.purse(c))))
        .collect()
}

/// The same stores, whatever money they have.
fn same_goods(a: &LocationStores, b: &LocationStores) -> bool {
    let goods = |s: &LocationStores| {
        let mut s = s.clone();
        for r in s.records.iter_mut().flatten() {
            r.balance = 0;
        }
        s
    };
    goods(a) == goods(b)
}

impl<S: Datagram> ServerSession<S> {
    /// Tells the clients of money and stores that have changed. Call after every tick.
    pub(super) fn tell_money(&mut self, round: &mut BuiltRound) {
        let view = round.view();
        let [news, all] = self.desk.purses.look(all_money(&view));
        let here: Vec<u8> = { self.clients.iter() }
            .filter(|c| c.in_game)
            .map(|c| c.id)
            .collect();
        for k in 0..self.clients.len() {
            let id = self.clients[k].id;
            let knows = self.desk.purses.clients.contains(&id);
            // Whoever has just come may have a campaign that is older.
            let news = if knows || !here.contains(&id) {
                &news
            } else {
                &all
            };
            if !news.0.is_empty() {
                self.send(k, ServerPacketHeader::Money, |w| write_fields(news, w));
            }
        }
        self.desk.purses.clients = here;
        self.tell_stores(&view);
    }

    fn tell_stores(&mut self, view: &RoundView<'_>) {
        let watch = &mut self.desk.seen_stores;
        if self.now < watch.next_look {
            return;
        }
        watch.next_look = self.now + STORES_INTERVAL;
        let Some(session) = view.session.as_deref() else {
            return;
        };
        let here = session.map.current_location;
        let Some((at, place)) = here.and_then(|l| Some((l, session.map.locations.get(l)?))) else {
            return;
        };
        // On the way to another place it has other stores, but the save says which.
        let mut news = false;
        if let Some((was, seen)) = &watch.seen
            && *was == at
            && !same_goods(seen, &place.stores)
        {
            news = true;
            watch.changed = true;
        }
        if news || watch.seen.as_ref().is_none_or(|(was, _)| *was != at) {
            watch.seen = Some((at, place.stores.clone()));
        }
        let now_here: Vec<u8> = { self.clients.iter() }
            .filter(|c| c.in_game)
            .map(|c| c.id)
            .collect();
        let knew = std::mem::replace(&mut watch.clients, now_here.clone());
        let (changed, campaign) = (watch.changed, self.desk.current.as_ref());
        let Some((campaign, location)) = campaign.zip(u16::try_from(at).ok()) else {
            return;
        };
        let new = |id: &u8| news || (changed && !knew.contains(id));
        if !now_here.iter().any(new) {
            return;
        }
        let message = StoresMessage {
            campaign_id: campaign.number(),
            save_id: campaign.save_number(),
            location,
            xml: stores_to_xml(&place.stores),
        };
        for k in 0..self.clients.len() {
            if now_here.contains(&self.clients[k].id) && new(&self.clients[k].id) {
                self.send(k, ServerPacketHeader::Stores, |w| write_wire(&message, w));
            }
        }
    }

    /// The campaign was saved, or a round begins: the clients have the same again.
    pub(super) fn forget_money(&mut self) {
        self.desk.purses = PurseWatch::default();
        self.desk.seen_stores = StoresWatch::default();
    }

    /// A client wants to move money or to change salaries.
    pub(super) fn read_money_wish(
        &mut self,
        k: usize,
        header: ClientPacketHeader,
        r: &mut BitReader,
    ) -> NetResult<()> {
        let wish = match header {
            ClientPacketHeader::TransferMoney => Wish::Transfer(read_fields(r)?),
            ClientPacketHeader::RewardDistribution => Wish::Salary(read_fields(r)?),
            _ => Wish::ResetSalaries,
        };
        self.wish(k, wish);
        Ok(())
    }

    /// Moves money for a client (§6.2).
    pub(super) fn transfer(&mut self, round: &mut BuiltRound, k: usize, wish: &MoneyTransfer) {
        let me = self.actor(&round.sim, k);
        let [from, to] = [wish.from, wish.to].map(|p| p.map(EntityId));
        if wish.amount <= 0 {
            return;
        }
        let name = self.clients[k].name.clone();
        if from.is_none() && !me.bank {
            let most = self.settings.number(Setting::MaximumMoneyTransferRequest) as i32;
            if to.is_some() && to == me.character && wish.amount <= most {
                let about = VoteSubject::Money {
                    from: 0,
                    to: me.number,
                    amount: wish.amount,
                };
                self.open_vote(k, VoteTopic::Money, about);
            }
            return;
        }
        if from.is_some() && from != me.character && !me.bank {
            return;
        }
        // Unlike the original the money does not vanish if there is nobody to get it.
        if money::transfer(&mut round.view(), from, to, wish.amount) {
            let of = |p: Pocket| match p {
                Some(c) => { round.sim.character_info(c) }
                    .map_or_else(|| "somebody".to_owned(), |i| i.name.clone()),
                None => "the bank".to_owned(),
            };
            let (from, to) = (of(from), of(to));
            self.log(&format!(
                "{name} moves {} marks from {from} to {to}.",
                wish.amount
            ));
        }
    }

    /// Changes a salary for a client.
    pub(super) fn set_salary(&mut self, round: &mut BuiltRound, k: usize, wish: &SalaryChange) {
        if !self.may_manage_in(&round.sim, k, permission::MANAGE_MONEY) {
            return;
        }
        let whose = wish.character.map(EntityId);
        if whose.is_some_and(|c| !round.sim.players().contains(&c)) {
            return;
        }
        money::set_salary(&mut round.view(), whose, wish.salary);
        self.log(&format!(
            "{} sets a salary to {} %.",
            self.clients[k].name, wish.salary
        ));
    }

    /// Everybody gets the salary of new characters.
    pub(super) fn reset_salaries(&mut self, round: &mut BuiltRound, k: usize) {
        if self.may_manage_in(&round.sim, k, permission::MANAGE_MONEY) {
            money::reset_salaries(&mut round.view());
            self.log(&format!("{} resets the salaries.", self.clients[k].name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn purse(money: i32, salary: i32) -> Purse {
        Purse { money, salary }
    }

    #[test]
    fn money_is_told_when_it_changes_and_when_somebody_was_wrong() {
        let mut watch = PurseWatch::default();
        let ann = Some(EntityId(7));
        // The first look only learns: the clients know this from the save and the characters.
        let [news, all] = watch.look(vec![(None, purse(100, 5)), (ann, purse(10, 5))]);
        assert!(news.0.is_empty());
        assert_eq!(all.0.len(), 2);

        let [news, _] = watch.look(vec![(None, purse(70, 5)), (ann, purse(10, 5))]);
        assert_eq!(news.0.len(), 1);
        assert_eq!(news.0[0].balance_change, Some(-30));
        assert_eq!((news.0[0].character, news.0[0].balance), (None, 70));

        watch.tell_again(ann);
        let [news, _] = watch.look(vec![(None, purse(70, 5)), (ann, purse(10, 5))]);
        assert_eq!(news.0.len(), 1);
        assert_eq!(news.0[0].balance_change, None, "nothing has changed");
        assert_eq!(news.0[0].character, Some(7));

        let [news, _] = watch.look(vec![(None, purse(70, 5)), (ann, purse(10, 20))]);
        assert_eq!(news.0[0].salary_change, Some(15));
        let [news, _] = watch.look(vec![(None, purse(70, 5)), (ann, purse(10, 20))]);
        assert!(news.0.is_empty());
    }
}

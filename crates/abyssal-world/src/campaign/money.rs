// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Whose money it is. Alone there is only the bank. In a multiplayer campaign every player's character
//! has a purse of its own, and somebody acts: whoever a request comes from on the server, the player
//! of this machine on a client.
//!
//! Rules: `docs/specs/net-campaign.md` §6; ADR 0034 §1.

use abyssal_formats::save::session::Wallet;
use abyssal_sim::EntityId;
use abyssal_sim::sim::events::Payee;
use abyssal_sim::sim::net::death::Fate;
use abyssal_sim::sim::purse::{MAX_SALARY, Purse};

use super::asks::CampaignAsk;
use super::players::Seat;
use super::round_state::CampaignRole;
use crate::round::RoundView;

/// On whose behalf something is done.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Actor {
    /// Their character. Without one they have no money of their own.
    pub character: Option<EntityId>,
    /// Their number in the session (whose sales are whose).
    pub number: u8,
    /// They may use the bank.
    pub bank: bool,
}

/// Does something on behalf of a player.
pub fn on_behalf_of<R>(
    view: &mut RoundView<'_>,
    actor: Actor,
    f: impl FnOnce(&mut RoundView<'_>) -> R,
) -> R {
    let before = view.campaign.actor.replace(actor);
    let result = f(view);
    view.campaign.actor = before;
    result
}

/// The character that buys, sells and hands things over.
#[must_use]
pub fn acting(view: &RoundView<'_>) -> Option<EntityId> {
    match view.campaign.actor {
        Some(actor) => actor.character,
        None => view.sim.controlled(),
    }
}

/// The money in the bank.
#[must_use]
pub fn bank(view: &RoundView<'_>) -> i32 {
    let campaign = view.session.as_deref().and_then(|s| s.campaign());
    campaign.map_or(0, |c| c.wallet.balance)
}

/// The money of the acting player's own; `None` alone, where all money is the bank's.
#[must_use]
pub fn own(view: &RoundView<'_>) -> Option<i32> {
    let who = view.campaign.actor?.character;
    Some(who.map_or(0, |c| view.sim.purse(c).money))
}

/// What can be spent.
#[must_use]
pub fn balance(view: &RoundView<'_>) -> i32 {
    match (view.campaign.actor, own(view)) {
        (Some(actor), Some(own)) if !actor.bank => own,
        (_, own) => own.unwrap_or(0).saturating_add(bank(view)),
    }
}

fn change_bank(view: &mut RoundView<'_>, amount: i32) {
    if let Some(c) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
        c.wallet
            .set_balance(c.wallet.balance.saturating_add(amount));
    }
}

/// Takes a price: from the own purse first, the rest from the bank for those who may use it. False
/// (and nothing taken) when there is not enough.
pub fn spend(view: &mut RoundView<'_>, price: i32) -> bool {
    if view.session.as_deref().and_then(|s| s.campaign()).is_none() || balance(view) < price {
        return false;
    }
    let who = view.campaign.actor.and_then(|a| a.character);
    let own = own(view).unwrap_or(0).min(price.max(0));
    if let Some(who) = who.filter(|_| own > 0) {
        view.sim.add_money(who, -own);
    }
    if price != own {
        change_bank(view, own.saturating_sub(price));
    }
    true
}

/// Money earned by a sale: the acting player's own, alone the bank's.
pub fn earn(view: &mut RoundView<'_>, amount: i32) {
    // The server pays; until it has, a client has nothing.
    if view.campaign.role == CampaignRole::Client || amount == 0 {
        return;
    }
    match view.campaign.actor.and_then(|a| a.character) {
        Some(who) => {
            view.sim.add_money(who, amount);
        }
        None => change_bank(view, amount),
    }
}

/// Money an event, a talent or a body gives, or an event takes.
pub fn give(view: &mut RoundView<'_>, payee: Payee, amount: i32) {
    let server = view.campaign.role == CampaignRole::Server;
    match payee {
        Payee::Player(who) if server && view.sim.players().contains(&who) => {
            view.sim.add_money(who, amount);
        }
        Payee::Looter { who, body } => {
            if server && view.campaign.loot_is_private {
                view.sim.add_money(who, amount);
            } else {
                change_bank(view, amount);
            }
            // Or the dead player would get it a second time.
            forget_money_of(view, body);
        }
        Payee::Bank | Payee::Player(_) => change_bank(view, amount),
    }
}

/// A dead player's money has been taken: their record has none.
fn forget_money_of(view: &mut RoundView<'_>, body: EntityId) {
    let theirs = |s: &&mut Seat| s.character == body && s.fate(view.sim) != Fate::Gone;
    let seat = view.campaign.seats.iter_mut().find(theirs);
    let players = view.session.as_deref_mut().and_then(|s| s.players.as_mut());
    let Some((seat, players)) = seat.zip(players) else {
        return;
    };
    if let Some(fallen) = &mut seat.fallen {
        fallen.lose_money();
    }
    let who = &seat.who;
    for record in &mut players.records {
        if record.belongs_to(&who.account, &who.address)
            && let Some(wallet) = &mut record.wallet
        {
            wallet.balance = 0;
        }
    }
}

/// Divides a reward among the players by their salaries. Returns what is left for the bank.
pub fn share_reward(view: &mut RoundView<'_>, reward: i32) -> i32 {
    if view.campaign.role != CampaignRole::Server || reward <= 0 {
        return reward;
    }
    let players = living_players(view);
    let salaries: Vec<i32> = players.iter().map(|&p| view.sim.purse(p).salary).collect();
    let (shares, rest) = divide(reward, &salaries);
    for (who, share) in players.into_iter().zip(shares) {
        view.sim.add_money(who, share);
    }
    rest
}

/// The players' characters that are alive.
#[must_use]
pub fn living_players(view: &RoundView<'_>) -> Vec<EntityId> {
    let alive = |c: &EntityId| {
        view.sim
            .character_brief(*c)
            .is_some_and(|b| b.alive && !b.removed)
    };
    view.sim.players().into_iter().filter(alive).collect()
}

/// What everybody gets of a reward, and what is left.
#[must_use]
pub fn divide(reward: i32, salaries: &[i32]) -> (Vec<i32>, i32) {
    let sum: i32 = salaries.iter().sum();
    let mut left = reward;
    let shares = { salaries.iter() }
        .map(|&s| {
            let share = (reward as f32 * share_of(s, sum)) as i32;
            let share = share.min(left);
            left -= share;
            share
        })
        .collect();
    (shares, left)
}

/// The part of a reward somebody with this salary gets, if all salaries together are `sum`.
#[must_use]
pub fn share_of(salary: i32, sum: i32) -> f32 {
    if sum <= 0 {
        return 0.0;
    }
    // Matches original behaviour: nobody gets more because others get little.
    salary as f32 / sum.max(MAX_SALARY) as f32
}

/// Where money is moved from or to; `None` is the bank.
pub type Pocket = Option<EntityId>;

/// Moves money between two pockets; a client asks the server to. False when the giver does not have
/// it or one of them is unknown.
pub fn transfer(view: &mut RoundView<'_>, from: Pocket, to: Pocket, amount: i32) -> bool {
    if view.campaign.role == CampaignRole::Client {
        view.campaign
            .asks
            .push(CampaignAsk::Money { from, to, amount });
        return true;
    }
    let exists = |p: Pocket| p.is_none_or(|c| view.sim.character_brief(c).is_some());
    let has = from.map_or_else(|| bank(view), |c| view.sim.purse(c).money);
    if amount <= 0 || has < amount || !exists(from) || !exists(to) {
        return false;
    }
    for (pocket, change) in [(from, -amount), (to, amount)] {
        match pocket {
            Some(who) => {
                view.sim.add_money(who, change);
            }
            None => change_bank(view, change),
        }
    }
    true
}

/// Sets the salary of a player's character, or what new ones get.
pub fn set_salary(view: &mut RoundView<'_>, of: Pocket, salary: i32) {
    let salary = salary.clamp(0, MAX_SALARY);
    if view.campaign.role == CampaignRole::Client {
        view.campaign.asks.push(CampaignAsk::Salary { of, salary });
        return;
    }
    match of {
        Some(who) => {
            let purse = view.sim.purse(who);
            view.sim.set_purse(who, Purse { salary, ..purse });
        }
        None => {
            if let Some(c) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
                c.wallet.reward_distribution = salary;
            }
        }
    }
}

/// Gives every living player the salary of new characters.
pub fn reset_salaries(view: &mut RoundView<'_>) {
    if view.campaign.role == CampaignRole::Client {
        view.campaign.asks.push(CampaignAsk::ResetSalaries);
        return;
    }
    let campaign = view.session.as_deref().and_then(|s| s.campaign());
    let salary = campaign.map_or(0, |c| c.wallet.reward_distribution);
    for who in living_players(view) {
        set_salary(view, Some(who), salary);
    }
}

/// A purse as a record keeps it.
#[must_use]
pub fn to_wallet(purse: Purse, saved: Option<Wallet>) -> Wallet {
    Wallet {
        balance: purse.money,
        reward_distribution: purse.salary,
        ..saved.unwrap_or_default()
    }
}

/// The purse of a record.
#[must_use]
pub fn of_wallet(wallet: Option<&Wallet>) -> Purse {
    wallet.map_or_else(Purse::default, |w| Purse {
        money: w.balance,
        salary: w.reward_distribution,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reward_is_divided_by_the_salaries() {
        // Up to 100 percent in all everybody gets theirs and the bank the rest.
        assert_eq!(divide(1000, &[10, 25]), (vec![100, 250], 650));
        // Beyond that they share it.
        assert_eq!(divide(1000, &[100, 100]), (vec![500, 500], 0));
        assert_eq!(divide(1000, &[]), (vec![], 1000));
        assert_eq!(divide(1000, &[0, 0]), (vec![0, 0], 1000));
        // Cut to whole marks; never more than there is.
        assert_eq!(divide(10, &[33, 33, 33]), (vec![3, 3, 3], 1));
        let (shares, left) = divide(7, &[100, 100, 100]);
        assert_eq!(shares.iter().sum::<i32>() + left, 7);
        assert!(left >= 0);
    }
}

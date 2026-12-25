// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The parts of the campaign's state that are numbered and sent on their own.
//!
//! Rules: `docs/specs/net-campaign.md` §2.

use crate::codec::{Codec, Wire};
use crate::error::{NetError, NetResult};
use crate::ids::is_newer;
use crate::replication::CAMPAIGN_NET_FLAG_COUNT;

/// A part of the campaign's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum CampaignFlag {
    /// Which repairs are paid for.
    Repairs = 0x1,
    /// Where the crew is, where it goes, and the missions.
    Map = 0x2,
    /// Upgrades and exchanged items waiting for the next round.
    Upgrades = 0x4,
    /// The submarines the crew owns.
    OwnedSubs = 0x8,
    /// What lies in the crates for buying.
    BuyCrate = 0x10,
    /// What lies in the crates for selling from the submarine.
    SubSellCrate = 0x20,
    /// What was bought.
    Purchases = 0x80,
    /// What was sold.
    Sales = 0x100,
    /// The reputation with every faction.
    Reputation = 0x200,
    /// The character of the client that reads it.
    Character = 0x800,
}

impl CampaignFlag {
    /// Every part in the order of its number, which is the order of the ids on the wire.
    pub const ALL: [Self; CAMPAIGN_NET_FLAG_COUNT] = [
        Self::Repairs,
        Self::Map,
        Self::Upgrades,
        Self::OwnedSubs,
        Self::BuyCrate,
        Self::SubSellCrate,
        Self::Purchases,
        Self::Sales,
        Self::Reputation,
        Self::Character,
    ];

    /// Where its id stands among the others.
    fn index(self) -> usize {
        // Every value is in the list.
        Self::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }
}

/// A set of parts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FlagSet(u16);

impl FlagSet {
    /// Whether the part is in it.
    #[must_use]
    pub fn has(self, flag: CampaignFlag) -> bool {
        self.0 & flag as u16 != 0
    }

    /// Puts the part in.
    pub fn insert(&mut self, flag: CampaignFlag) {
        self.0 |= flag as u16;
    }

    /// Nothing is in it.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The parts in it.
    pub fn iter(self) -> impl Iterator<Item = CampaignFlag> {
        CampaignFlag::ALL.into_iter().filter(move |f| self.has(*f))
    }
}

impl FromIterator<CampaignFlag> for FlagSet {
    fn from_iter<I: IntoIterator<Item = CampaignFlag>>(flags: I) -> Self {
        let mut set = Self::default();
        flags.into_iter().for_each(|f| set.insert(f));
        set
    }
}

impl Wire for FlagSet {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.u16(&mut self.0)?;
        // A part nobody knows would leave the rest of the message unreadable.
        let known: Self = CampaignFlag::ALL.into_iter().collect();
        if self.0 & !known.0 != 0 {
            return Err(NetError::Malformed(format!(
                "unknown parts of a campaign: {:#x}",
                self.0
            )));
        }
        Ok(())
    }
}

/// The number of the newest state of every part: what the server has, or what a client knows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UpdateIds(pub [u16; CAMPAIGN_NET_FLAG_COUNT]);

impl UpdateIds {
    /// Every part at the same number.
    #[must_use]
    pub fn all_at(id: u16) -> Self {
        Self([id; CAMPAIGN_NET_FLAG_COUNT])
    }

    /// The number of a part.
    #[must_use]
    pub fn get(&self, flag: CampaignFlag) -> u16 {
        self.0[flag.index()]
    }

    /// Sets the number of a part.
    pub fn set(&mut self, flag: CampaignFlag, id: u16) {
        self.0[flag.index()] = id;
    }

    /// A part has changed.
    pub fn bump(&mut self, flag: CampaignFlag) {
        self.set(flag, self.get(flag).wrapping_add(1));
    }

    /// Everything counts as changed.
    pub fn bump_all(&mut self) {
        self.0.iter_mut().for_each(|id| *id = id.wrapping_add(1));
    }

    /// Goes one back, so that the other side sends these parts again.
    pub fn step_back(&mut self, flags: FlagSet) {
        for flag in flags.iter() {
            self.set(flag, self.get(flag).wrapping_sub(1));
        }
    }

    /// The parts of which `self` has a newer state than `known`.
    #[must_use]
    pub fn newer_than(&self, known: &Self) -> FlagSet {
        CampaignFlag::ALL
            .into_iter()
            .filter(|f| is_newer(self.get(*f), known.get(*f)))
            .collect()
    }
}

impl Wire for UpdateIds {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        self.0.code(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::testing::{bytes_of, refuses, round_trip};

    #[test]
    fn sets_are_the_numbers_together() {
        let set: FlagSet = [CampaignFlag::Character, CampaignFlag::Map]
            .into_iter()
            .collect();
        assert_eq!(bytes_of(&set), [0x02, 0x08]);
        assert_eq!(
            set.iter().collect::<Vec<_>>(),
            [CampaignFlag::Map, CampaignFlag::Character]
        );
        round_trip(&set);
        // 0x40 and 0x400 are no parts.
        refuses::<FlagSet>(&[0x40, 0]);
        refuses::<FlagSet>(&[0, 0x04]);
    }

    #[test]
    fn a_change_is_newer_even_past_the_largest_number() {
        let known = UpdateIds::all_at(u16::MAX);
        let mut server = known;
        assert!(server.newer_than(&known).is_empty());
        server.bump(CampaignFlag::Purchases);
        assert_eq!(server.get(CampaignFlag::Purchases), 0);
        assert_eq!(
            server.newer_than(&known).iter().collect::<Vec<_>>(),
            [CampaignFlag::Purchases]
        );
        assert!(known.newer_than(&server).is_empty());
    }

    #[test]
    fn a_step_back_asks_for_the_same_state_again() {
        let mut client = UpdateIds::all_at(5);
        client.step_back([CampaignFlag::Sales].into_iter().collect());
        let server = UpdateIds::all_at(5);
        assert_eq!(
            server.newer_than(&client).iter().collect::<Vec<_>>(),
            [CampaignFlag::Sales]
        );
        round_trip(&client);
    }
}

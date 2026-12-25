// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What is bought and sold: the lists of goods per store, the stores' money, and the two messages
//! about the stores themselves.
//!
//! Rules: `docs/specs/net-campaign.md` §3.3, §3.4, §5.

use super::flags::FlagSet;
use crate::codec::{Codec, Wire, list_u8, list_u16, wire_struct};
use crate::error::{NetError, NetResult};

/// The most of one item in a line.
pub const MAX_QUANTITY: i32 = 100;
/// The most stores in a list a client sends.
pub const MAX_STORES: usize = 32;
/// The most lines in all stores of a list of purchases a client sends.
pub const MAX_PURCHASE_LINES: usize = 5000;
/// The most items in all stores of a list of sales a client sends.
pub const MAX_SOLD_ITEMS: usize = 10_000;

/// How many of an item a line is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quantity(pub i32);

impl Wire for Quantity {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.ranged_i32(&mut self.0, 0, MAX_QUANTITY)?;
        // Its seven bits hold more than the range.
        if C::READING && self.0 > MAX_QUANTITY {
            return Err(NetError::Malformed(format!("{} of one item", self.0)));
        }
        Ok(())
    }
}

wire_struct! {
    /// So many of an item, in a crate or bought.
    pub struct PurchaseLine {
        /// The item.
        pub item: String,
        /// The buyer gets it at once instead of finding it on board in the next round.
        pub immediate: bool,
        /// How many.
        pub quantity: Quantity,
    }
}

wire_struct! {
    /// One sold item.
    pub struct SoldLine {
        /// The item.
        pub item: String,
        /// The entity (0: from the submarine, the server chooses which).
        pub entity: u16,
        /// The entity is gone already.
        pub removed: bool,
        /// The session number of the client who sells it.
        pub seller: u8,
        /// Where it came from: 0 somebody's pockets, 1 the submarine.
        pub origin: u8,
    }
}

impl SoldLine {
    /// [`Self::origin`]: somebody's pockets.
    pub const FROM_POCKETS: u8 = 0;
    /// [`Self::origin`]: the submarine.
    pub const FROM_SUB: u8 = 1;
}

/// The goods of one store.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreGoods<T> {
    /// The store.
    pub store: String,
    /// Its goods.
    pub lines: Vec<T>,
}

/// A line of goods, for bounding how many there can be.
pub trait Goods: Wire + Default {
    /// The fewest bits a line takes.
    const MIN_BITS: usize;
    /// The most lines in all stores together a client may send.
    const MOST: usize;
    /// What may be there only once per store, if anything.
    fn key(&self) -> Option<(&str, bool)>;
}

impl Goods for PurchaseLine {
    const MIN_BITS: usize = 8 + 1 + 7;
    const MOST: usize = MAX_PURCHASE_LINES;
    fn key(&self) -> Option<(&str, bool)> {
        Some((&self.item, self.immediate))
    }
}

impl Goods for SoldLine {
    const MIN_BITS: usize = 8 + 16 + 1 + 8 + 8;
    const MOST: usize = MAX_SOLD_ITEMS;
    fn key(&self) -> Option<(&str, bool)> {
        None
    }
}

impl<T: Goods> Wire for StoreGoods<T> {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        c.string(&mut self.store)?;
        list_u16(&mut self.lines, T::MIN_BITS, c)
    }
}

/// The goods of every store.
#[derive(Debug, Clone, PartialEq)]
pub struct StoreLines<T>(pub Vec<StoreGoods<T>>);

impl<T> Default for StoreLines<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T: Goods> Wire for StoreLines<T> {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        list_u8(&mut self.0, 8 + 16, c)
    }
}

impl<T: Goods> StoreLines<T> {
    /// Whether there are any goods at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|s| s.lines.is_empty())
    }

    /// Refuses a list that no honest client sends: too long, or with something in it twice.
    /// What a server sends is not measured by this.
    pub fn check(&self) -> NetResult<()> {
        let bad = |why: String| Err(NetError::Malformed(format!("a list of goods with {why}")));
        if self.0.len() > MAX_STORES {
            return bad(format!("{} stores", self.0.len()));
        }
        let lines: usize = self.0.iter().map(|s| s.lines.len()).sum();
        if lines > T::MOST {
            return bad(format!("{lines} lines"));
        }
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        for (i, goods) in self.0.iter().enumerate() {
            if self.0[..i].iter().any(|s| same(&s.store, &goods.store)) {
                return bad(format!("the store \"{}\" twice", goods.store));
            }
            let mut keys = std::collections::HashSet::new();
            for (item, immediate) in goods.lines.iter().filter_map(Goods::key) {
                if !keys.insert((item.to_ascii_lowercase(), immediate)) {
                    return bad(format!("\"{item}\" twice"));
                }
            }
        }
        Ok(())
    }
}

wire_struct! {
    /// The money a store has left.
    pub struct StoreBalance {
        /// The store.
        pub store: String,
        /// Its money.
        pub balance: u16,
    }
}

/// The money of the stores where the crew is; empty when there are none.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreBalances(pub Vec<StoreBalance>);

impl Wire for StoreBalances {
    fn code<C: Codec>(&mut self, c: &mut C) -> NetResult<()> {
        let mut any = !self.0.is_empty();
        c.bool(&mut any)?;
        if any {
            return list_u8(&mut self.0, 8 + 16, c);
        }
        self.0.clear();
        Ok(())
    }
}

wire_struct! {
    /// The stores of a location as they are now (`Stores`): what a client has from the save is
    /// older.
    pub struct StoresMessage {
        /// The campaign.
        pub campaign_id: u8,
        /// The save these stores are newer than.
        pub save_id: u16,
        /// The location.
        pub location: u16,
        /// The stores as the save writes them: an XML element `stores`.
        pub xml: String,
    }
}

wire_struct! {
    /// The server did not do what a client did at a store (`StoreChangesRejected`): the client must
    /// ask for these parts again.
    pub struct StoreRejection {
        /// The parts.
        pub parts: FlagSet,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::flags::CampaignFlag;
    use crate::campaign::testing::{bytes_of, refuses, round_trip};

    fn line(item: &str, immediate: bool, quantity: i32) -> PurchaseLine {
        PurchaseLine {
            item: item.to_owned(),
            immediate,
            quantity: Quantity(quantity),
        }
    }

    fn goods<T>(store: &str, lines: Vec<T>) -> StoreGoods<T> {
        StoreGoods {
            store: store.to_owned(),
            lines,
        }
    }

    #[test]
    fn purchases_byte_by_byte() {
        let list = StoreLines(vec![goods("s", vec![line("ab", true, 5)])]);
        // One store "s"; one line: "ab", then the flag and 7 bits of quantity share a byte.
        let bytes = [1, 1, b's', 1, 0, 2, b'a', b'b', 1 | 5 << 1];
        assert_eq!(bytes_of(&list), bytes);
        round_trip(&list);
        round_trip(&StoreLines::<PurchaseLine>::default());
    }

    #[test]
    fn sales_byte_by_byte() {
        let list = StoreLines(vec![goods(
            "s",
            vec![SoldLine {
                item: "a".to_owned(),
                entity: 0x0201,
                removed: true,
                seller: 3,
                origin: 1,
            }],
        )]);
        // Behind the flag everything is shifted by one bit.
        let bytes = [1, 1, b's', 1, 0, 1, b'a', 0x01, 0x02, 1 | 3 << 1, 1 << 1, 0];
        assert_eq!(bytes_of(&list), bytes);
        round_trip(&list);
    }

    #[test]
    fn impossible_lists_are_refused() {
        // 65535 lines in a message that ends there.
        refuses::<StoreLines<PurchaseLine>>(&[1, 1, b's', 0xFF, 0xFF, 1, b'a', 0]);
        // More than a hundred of an item.
        refuses::<StoreLines<PurchaseLine>>(&[1, 1, b's', 1, 0, 1, b'a', 101 << 1]);
        let twice = StoreLines(vec![goods(
            "s",
            vec![line("a", false, 1), line("A", false, 2)],
        )]);
        assert!(twice.check().is_err());
        let both_ways = StoreLines(vec![goods(
            "s",
            vec![line("a", false, 1), line("a", true, 2)],
        )]);
        assert!(both_ways.check().is_ok());
        let store = || goods("s", vec![line("a", false, 1)]);
        assert!(StoreLines(vec![store(), store()]).check().is_err());
        let many: Vec<_> = (0..33)
            .map(|i| goods::<SoldLine>(&i.to_string(), Vec::new()))
            .collect();
        assert!(StoreLines(many).check().is_err());
        let long = vec![SoldLine::default(); MAX_SOLD_ITEMS + 1];
        assert!(StoreLines(vec![goods("s", long)]).check().is_err());
    }

    #[test]
    fn balances_have_a_flag_in_front() {
        let some = StoreBalances(vec![StoreBalance {
            store: "s".to_owned(),
            balance: 0x0102,
        }]);
        // The flag, then everything one bit further on.
        assert_eq!(
            bytes_of(&some),
            [1 | 1 << 1, 1 << 1, b's' << 1, 0x02 << 1, 0x01 << 1, 0]
        );
        round_trip(&some);
        assert_eq!(bytes_of(&StoreBalances::default()), [0]);
    }

    #[test]
    fn messages_about_stores() {
        let stores = StoresMessage {
            campaign_id: 2,
            save_id: 0x0304,
            location: 5,
            xml: "<a/>".to_owned(),
        };
        assert_eq!(
            bytes_of(&stores),
            [2, 0x04, 0x03, 5, 0, 4, b'<', b'a', b'/', b'>']
        );
        round_trip(&stores);
        let rejection = StoreRejection {
            parts: [CampaignFlag::Purchases, CampaignFlag::Sales]
                .into_iter()
                .collect(),
        };
        assert_eq!(bytes_of(&rejection), [0x80, 0x01]);
        round_trip(&rejection);
    }
}

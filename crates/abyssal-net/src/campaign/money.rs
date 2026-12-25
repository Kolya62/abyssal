// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wallets: the server tells how much is in them, clients ask to move money and to set salaries.
//!
//! Rules: `docs/specs/net-campaign.md` §6. Everywhere here `None` for a character means the bank.

use super::fields::{NetCodec, NetFields, list, net_struct};
use crate::error::NetResult;

/// The most wallets in one message.
const MAX_WALLETS: i32 = 256;
/// The largest salary, in percent.
pub const MAX_SALARY: i32 = 100;

net_struct! {
    /// A wallet that has changed.
    pub struct WalletUpdate {
        /// Whose it is.
        pub character: Option<u16>,
        /// By how much the salary has changed.
        pub salary_change: Option<i32>,
        /// By how much the money has changed (players see it above the character).
        pub balance_change: Option<i32>,
        /// The salary now, in percent.
        pub salary: i32,
        /// The money now.
        pub balance: i32,
    }
}

/// The wallets that have changed (`Money`, server to client).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WalletNews(pub Vec<WalletUpdate>);

impl NetFields for WalletNews {
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        list(&mut self.0, MAX_WALLETS, c)
    }
}

net_struct! {
    /// A client moves money (`TransferMoney`).
    pub struct MoneyTransfer {
        /// Who pays.
        pub from: Option<u16>,
        /// Who gets it.
        pub to: Option<u16>,
        /// How much.
        pub amount: i32,
    }
}

/// A client sets somebody's salary (`RewardDistribution`): the share of a mission's reward that
/// goes into their own wallet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SalaryChange {
    /// Whose; `None`: what new characters get.
    pub character: Option<u16>,
    /// The new salary, 0 to 100 percent.
    pub salary: i32,
}

impl NetFields for SalaryChange {
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        self.character.fields(c)?;
        c.ranged(&mut self.salary, 0, MAX_SALARY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitstream::BitReader;
    use crate::campaign::fields::read_fields;
    use crate::campaign::fields::testing::{bytes_of, round_trip};

    #[test]
    fn a_wallet_byte_by_byte() {
        let news = WalletNews(vec![WalletUpdate {
            character: Some(0x0102),
            salary_change: None,
            balance_change: Some(-2),
            salary: 10,
            balance: 500,
        }]);
        assert_eq!(
            bytes_of(&news),
            [
                // One wallet in 9 bits, then: has a character, no salary change, a change of money.
                0b0000_0001,
                0b1001_0100,
                0x02,
                0x01,
                0xFE,
                0xFF,
                0xFF,
                0xFF,
                10,
                0,
                0,
                0,
                0xF4,
                0x01,
                0,
                0
            ]
        );
        round_trip(&news);
        round_trip(&WalletNews::default());
    }

    #[test]
    fn too_many_wallets_are_refused() {
        // 257 in 9 bits.
        let bytes = [0b0000_0001, 0b1000_0010];
        assert!(read_fields::<WalletNews>(&mut BitReader::new(&bytes)).is_err());
    }

    #[test]
    fn a_transfer_byte_by_byte() {
        let transfer = MoneyTransfer {
            from: None,
            to: Some(7),
            amount: 300,
        };
        assert_eq!(bytes_of(&transfer), [0b1000_0010, 7, 0, 0x2C, 0x01, 0, 0]);
        round_trip(&transfer);
    }

    #[test]
    fn a_salary_is_a_percentage() {
        let change = SalaryChange {
            character: Some(3),
            salary: 100,
        };
        // The flag, then 100 in seven bits: 0010011.
        assert_eq!(bytes_of(&change), [0b0100_1001, 0b1000_0001, 3, 0]);
        round_trip(&change);
        round_trip(&SalaryChange::default());
        // 101 percent.
        let bytes = [0b0100_1010, 0b1000_0001];
        assert!(read_fields::<SalaryChange>(&mut BitReader::new(&bytes)).is_err());
    }
}

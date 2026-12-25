// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! By what a server knows a player again: an account or an address.
//!
//! Rules: `docs/specs/net-admin.md` §1.2, §3.1.

use std::fmt;
use std::net::IpAddr;

use abyssal_steam::{SteamId, account_from_text, account_text};

/// How the text of an account begins that is nothing but a name.
const UNPROVEN: &str = "UNAUTHENTICATED_";

/// An account, in the one way of writing it that the game uses.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Account(String);

impl Account {
    /// The account that stands for a name on a server without authentication. It proves nothing.
    #[must_use]
    pub fn of_name(name: &str) -> Self {
        Self(format!("{UNPROVEN}{name}"))
    }

    /// Reads an account as people write it; `None` if it is none.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if let Some(name) = strip_start(text, UNPROVEN) {
            return Some(Self::of_name(name));
        }
        account_from_text(text).map(Self::of_steam)
    }

    /// Reads an account from a file: what is not known is kept as it is.
    #[must_use]
    pub fn from_file(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::parse(text).or_else(|| (!text.is_empty()).then(|| Self(text.to_owned())))
    }

    /// The account of a Steam id.
    #[must_use]
    pub fn of_steam(id: SteamId) -> Self {
        Self(account_text(id))
    }

    /// Whether it is nothing but a name.
    #[must_use]
    pub fn is_unproven(&self) -> bool {
        self.0.starts_with(UNPROVEN)
    }

    /// As it is written in files and messages.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn strip_start<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (head, rest) = text.split_at_checked(start.len())?;
    head.eq_ignore_ascii_case(start).then_some(rest)
}

/// An account or an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    /// Where somebody comes from.
    Address(IpAddr),
    /// Who somebody is.
    Account(Account),
}

impl Who {
    /// An address, written one way whatever socket it came over.
    #[must_use]
    pub fn address(address: IpAddr) -> Self {
        let address = address.to_canonical();
        Self::Address(if address.is_loopback() {
            std::net::Ipv4Addr::LOCALHOST.into()
        } else {
            address
        })
    }

    /// Reads an address as people write it, with or without a port.
    #[must_use]
    pub fn parse_address(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("localhost") {
            return Some(Self::address(std::net::Ipv4Addr::LOCALHOST.into()));
        }
        let with_port = || text.parse::<std::net::SocketAddr>().map(|a| a.ip());
        text.parse()
            .or_else(|_| with_port())
            .ok()
            .map(Self::address)
    }

    /// Reads what a file says with its attributes `accountid` and `address` (or their old names).
    #[must_use]
    pub fn from_file(account: Option<&str>, address: Option<&str>) -> Option<Self> {
        let account = account.and_then(Account::from_file).map(Self::Account);
        account.or_else(|| {
            let address = address?;
            // Players over Steam have an account for an address.
            Self::parse_address(address).or_else(|| Account::parse(address).map(Self::Account))
        })
    }

    /// Whether it is this machine.
    #[must_use]
    pub fn is_here(&self) -> bool {
        matches!(self, Self::Address(a) if a.is_loopback())
    }
}

impl fmt::Display for Who {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(a) => a.fmt(f),
            Self::Account(a) => f.write_str(a.as_str()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_has_one_way_of_being_written() {
        let text = |s: &str| Account::parse(s).map(|a| a.as_str().to_owned());
        // Universe 1, usual type and instance, number 12345 × 2 + 1.
        let id = 1u64 << 56 | 1 << 52 | 1 << 32 | 24_691;
        let usual = Some("STEAM_1:1:12345".to_owned());
        assert_eq!(text("STEAM_1:1:12345"), usual);
        assert_eq!(text(" steam_1:1:12345 "), usual);
        assert_eq!(text(&id.to_string()), usual);
        assert_eq!(text(&format!("STEAM64_{id}")), usual);
        // Another type of account needs all its digits.
        let odd = id | 2 << 52;
        assert_eq!(text(&odd.to_string()), Some(format!("STEAM64_{odd}")));
        assert_eq!(
            text("unauthenticated_Ann B"),
            Some("UNAUTHENTICATED_Ann B".to_owned())
        );
        for bad in [
            "",
            "7",
            "Ann",
            "STEAM_1:1",
            "STEAM_1:5:3",
            "STEAM_1:1:1:1",
            "STEAM_é",
        ] {
            assert_eq!(text(bad), None, "{bad}");
        }
        assert!(Account::of_name("Ann").is_unproven());
        assert_eq!(
            Account::of_name("Ann"),
            Account::parse("UNAUTHENTICATED_Ann").expect("one")
        );
        let kept = Account::from_file("EPIC_abc").expect("kept");
        assert_eq!(kept.as_str(), "EPIC_abc");
    }

    #[test]
    fn an_address_is_the_same_over_every_socket() {
        let who = |s: &str| Who::parse_address(s).expect("an address");
        assert_eq!(who("10.0.0.5"), who("::ffff:10.0.0.5"));
        assert_eq!(who("10.0.0.5:27015"), who("10.0.0.5"));
        assert_eq!(who("[fe80::1]:27015"), who("fe80::1"));
        for here in [
            "localhost",
            "127.0.0.1",
            "127.3.2.1",
            "::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(who(here).is_here(), "{here}");
            assert_eq!(who(here).to_string(), "127.0.0.1");
        }
        assert_eq!(Who::parse_address("Ann"), None);
        assert_eq!(
            Who::from_file(None, Some("STEAM_1:1:12345")),
            Who::from_file(Some("steam_1:1:12345"), Some("10.0.0.5"))
        );
        assert_eq!(Who::from_file(Some(""), None), None);
    }
}

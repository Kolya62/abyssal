// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where a player is and who they are.
//!
//! Rules: `docs/specs/net-steam.md` §8, `docs/specs/net-admin.md` §3.1.

use std::fmt;
use std::net::SocketAddr;

use abyssal_steam::{SteamId, account_text};

use crate::who::{Account, Who};

/// The other end of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Endpoint {
    /// Over UDP.
    Udp(SocketAddr),
    /// Over Steam's relay.
    Steam(SteamId),
}

impl From<SocketAddr> for Endpoint {
    fn from(addr: SocketAddr) -> Self {
        Self::Udp(addr)
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Udp(addr) => addr.fmt(f),
            Self::Steam(id) => f.write_str(&account_text(*id)),
        }
    }
}

impl Endpoint {
    /// By what it is banned and known again.
    #[must_use]
    pub fn who(&self) -> Who {
        match self {
            Self::Udp(addr) => Who::address(addr.ip()),
            Self::Steam(id) => Who::Account(Account::of_steam(*id)),
        }
    }

    /// The address without the port, as files keep it.
    #[must_use]
    pub fn address_text(&self) -> String {
        match self {
            Self::Udp(addr) => addr.ip().to_canonical().to_string(),
            Self::Steam(id) => account_text(*id),
        }
    }
}

/// Who somebody is, as far as the server knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// Where they are.
    pub endpoint: Endpoint,
    /// The accounts they have proven: their own, then that of the copy's owner. Mostly none on a
    /// server that asks for no proof.
    pub accounts: Vec<Account>,
}

impl Identity {
    /// Somebody who has proven nothing.
    #[must_use]
    pub fn unproven(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            accounts: Vec::new(),
        }
    }

    /// Everything a ban or a right can be kept by: the accounts, then the endpoint.
    #[must_use]
    pub fn all(&self) -> Vec<Who> {
        let accounts = self.accounts.iter().cloned().map(Who::Account);
        let mut all: Vec<Who> = accounts.collect();
        let endpoint = self.endpoint.who();
        if !all.contains(&endpoint) {
            all.push(endpoint);
        }
        all
    }

    /// Whether this is somebody known by `who`.
    #[must_use]
    pub fn is(&self, who: &Who) -> bool {
        self.all().contains(who)
    }

    /// By what something about them is kept: their account, or the endpoint without one.
    #[must_use]
    pub fn best(&self) -> Who {
        let account = self.accounts.first().cloned().map(Who::Account);
        account.unwrap_or_else(|| self.endpoint.who())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: SteamId = SteamId(76_561_197_960_265_999);

    #[test]
    fn an_account_comes_before_the_address() {
        let addr: SocketAddr = "192.0.2.7:5000".parse().unwrap();
        let mut udp = Identity::unproven(addr.into());
        assert_eq!(udp.best(), Who::address(addr.ip()));
        let account = Account::of_steam(ID);
        let owner = Account::of_steam(SteamId(ID.0 + 2));
        udp.accounts = vec![account.clone(), owner.clone()];
        assert_eq!(udp.best(), Who::Account(account.clone()));
        assert_eq!(udp.all().len(), 3);
        assert!(udp.is(&Who::Account(owner)) && udp.is(&Who::address(addr.ip())));

        let mut relay = Identity::unproven(Endpoint::Steam(ID));
        assert_eq!(relay.best(), Who::Account(account.clone()));
        relay.accounts = vec![account];
        assert_eq!(relay.all().len(), 1);
        assert_eq!(relay.endpoint.address_text(), "STEAM_1:1:135");
        assert_eq!(relay.endpoint.to_string(), "STEAM_1:1:135");
    }
}

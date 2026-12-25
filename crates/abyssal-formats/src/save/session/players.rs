// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The characters of the players of a multiplayer campaign: the file beside
//! the save, one record for each player.
//! Rules: `docs/specs/net-campaign.md` §14, §15.2.

use std::net::{IpAddr, Ipv4Addr};

use abyssal_xml::{RawDocument, RawElement};

use super::campaign::Wallet;
use super::character::{CharacterInfo, Health, Inventory, Orders};
use super::record::{self, Ctx, Out, Source};
use super::{ContentIndex, Issue, Layout, SessionError};

/// What the account of a player starts with whom nobody has authenticated;
/// the player's name follows.
pub const UNAUTHENTICATED: &str = "UNAUTHENTICATED_";

/// The root element's name.
const ROOT: &str = "CharacterData";
/// A record's name.
const RECORD: &str = "CharacterCampaignData";

/// The players' characters of a campaign.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CharacterData {
    /// The records in file order.
    pub records: Vec<PlayerRecord>,
    /// Records that cannot be read, written back where they were.
    broken: Vec<(usize, RawElement)>,
    source: Source,
    layout: Layout,
}

/// One player's character.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerRecord {
    /// `name`: the player's.
    pub name: String,
    /// `address`: where they came from.
    pub address: String,
    /// `accountid`; empty if unknown.
    pub account: String,
    /// `waitingforshuttle`: took over a bot and comes with the next shuttle.
    pub waiting_for_shuttle: bool,
    /// The character, without the parts below.
    pub character: Option<CharacterInfo>,
    /// `inventory`.
    pub inventory: Option<Inventory>,
    /// `health`.
    pub health: Option<Health>,
    /// `orders`.
    pub orders: Option<Orders>,
    /// `Wallet`.
    pub wallet: Option<Wallet>,
    /// Source form.
    pub source: Source,
    /// Position in the source parent; `None` for records created by Abyssal.
    pub slot: Option<usize>,
}

const P_CHARACTER: u8 = 0;
const P_INVENTORY: u8 = 1;
const P_HEALTH: u8 = 2;
const P_ORDERS: u8 = 3;
const P_WALLET: u8 = 4;

impl CharacterData {
    /// Reads the file; returns it with the issues found. A record that
    /// cannot be read is an issue, not an error.
    pub fn parse(bytes: &[u8]) -> Result<(Self, Vec<Issue>), SessionError> {
        let (layout, root) = Layout::split(RawDocument::parse_bytes(bytes)?);
        let mut ctx = Ctx::default();
        ctx.enter(root.name().to_owned());
        let (source, cuts) = record::split(root, |_| Some(0));
        let mut data = Self {
            source,
            layout,
            ..Self::default()
        };
        for (i, cut) in cuts.into_iter().enumerate() {
            ctx.enter(format!("{}[{i}]", cut.el.name()));
            let raw = cut.el.clone();
            match PlayerRecord::parse(&mut ctx, cut.el, Some(cut.slot)) {
                Ok(record) => data.records.push(record),
                Err(e) => {
                    ctx.error(format!("{e}; the record is kept but not used"));
                    data.broken.push((cut.slot, raw));
                }
            }
            ctx.leave();
        }
        Ok((data, ctx.issues))
    }

    /// The document as a lossless XML tree.
    #[must_use]
    pub fn to_document(&self) -> RawDocument {
        let mut out = Out::new(&self.source, ROOT);
        for (slot, el) in &self.broken {
            out.child(0, Some(*slot), el.clone());
        }
        for record in &self.records {
            out.child(0, record.slot, record.write());
        }
        self.layout.wrap(out.finish())
    }

    /// The file's bytes.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_document().to_bytes()
    }

    /// Finds records of content that is missing from the enabled set, see
    /// [`super::Session::resolve`].
    pub fn resolve(&mut self, content: &dyn ContentIndex) -> Vec<Issue> {
        let mut ctx = Ctx::default();
        ctx.enter(ROOT.to_owned());
        for record in &mut self.records {
            ctx.enter(format!("{RECORD} {:?}", record.name));
            if let Some(c) = &mut record.character {
                c.resolve(&mut ctx, content);
            }
            if let Some(inventory) = &mut record.inventory {
                inventory.resolve(&mut ctx, content);
            }
            if let Some(health) = &mut record.health {
                health.resolve(&mut ctx, content);
            }
            ctx.leave();
        }
        ctx.issues
    }

    /// The record of a player.
    #[must_use]
    pub fn of(&self, account: &str, address: &str) -> Option<&PlayerRecord> {
        self.records.iter().find(|r| r.belongs_to(account, address))
    }

    /// Puts a record in the place of its duplicates.
    pub fn set(&mut self, mut record: PlayerRecord) {
        let old = self.records.iter().position(|r| r.is_duplicate(&record));
        self.records.retain(|r| !r.is_duplicate(&record));
        match old {
            Some(at) => self.records.insert(at.min(self.records.len()), record),
            None => {
                record.slot = None;
                self.records.push(record);
            }
        }
    }
}

impl PlayerRecord {
    fn parse(ctx: &mut Ctx, el: RawElement, slot: Option<usize>) -> Result<Self, SessionError> {
        let first = |names: &[&str]| {
            names
                .iter()
                .find_map(|n| el.attr(n))
                .unwrap_or_default()
                .to_owned()
        };
        let mut r = Self {
            name: record::text(&el, "name").unwrap_or("Unnamed").to_owned(),
            address: first(&["address", "endpoint", "ip"]),
            account: first(&["accountid", "steamid"]),
            waiting_for_shuttle: record::boolean(ctx, &el, "waitingforshuttle", false),
            slot,
            ..Self::default()
        };
        let (source, cuts) = record::split(el, |c| {
            Some(match c.name().to_ascii_lowercase().as_str() {
                "character" | "characterinfo" => P_CHARACTER,
                "inventory" => P_INVENTORY,
                "health" => P_HEALTH,
                "orders" => P_ORDERS,
                "wallet" => P_WALLET,
                _ => return None,
            })
        });
        r.source = source;
        for cut in cuts {
            let slot = Some(cut.slot);
            match cut.rank {
                P_CHARACTER => r.character = Some(CharacterInfo::parse(ctx, cut.el, slot)?),
                P_INVENTORY => r.inventory = Some(Inventory::parse(ctx, cut.el, slot)),
                P_HEALTH => r.health = Some(Health::parse(ctx, cut.el, slot)),
                P_ORDERS => r.orders = Some(Orders::parse(ctx, cut.el, slot)),
                _ => r.wallet = Some(Wallet::parse(ctx, cut.el, slot)),
            }
        }
        Ok(r)
    }

    fn write(&self) -> RawElement {
        let name = self.source.element().map_or(RECORD, RawElement::name);
        let mut out = Out::new(&self.source, name);
        out.string("name", &self.name);
        out.string("address", &self.address);
        out.string("accountid", &self.account);
        out.bool_x("waitingforshuttle", self.waiting_for_shuttle);
        for legacy in ["endpoint", "ip", "steamid"] {
            out.remove(legacy);
        }
        if let Some(character) = &self.character {
            let (slot, el) = character.write();
            out.child(P_CHARACTER, slot, el);
        }
        if let Some(inventory) = &self.inventory {
            let (slot, el) = inventory.write();
            out.child(P_INVENTORY, slot, el);
        }
        if let Some(health) = &self.health {
            let (slot, el) = health.write();
            out.child(P_HEALTH, slot, el);
        }
        if let Some(orders) = &self.orders {
            out.child(P_ORDERS, orders.slot, orders.write());
        }
        if let Some(wallet) = &self.wallet {
            out.child(P_WALLET, wallet.slot, wallet.write());
        }
        out.finish()
    }

    /// Whether this is the character of the player with this account and
    /// address: the account decides if both have one.
    #[must_use]
    pub fn belongs_to(&self, account: &str, address: &str) -> bool {
        same_account(&self.account, account).unwrap_or_else(|| same_address(&self.address, address))
    }

    /// Whether another record is of the same player.
    #[must_use]
    pub fn is_duplicate(&self, other: &Self) -> bool {
        let accounts = match (
            Account::parse(&self.account),
            Account::parse(&other.account),
        ) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        };
        accounts && same_address(&self.address, &other.address)
    }

    /// Takes away what the character carries, their injuries and money.
    pub fn reset(&mut self) {
        self.inventory = None;
        self.health = None;
        self.wallet = None;
    }
}

/// Whom an account text names.
#[derive(Debug, PartialEq, Eq)]
enum Account<'a> {
    Steam(u64),
    Name(&'a str),
}

impl<'a> Account<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        after(text, UNAUTHENTICATED)
            .map(Self::Name)
            .or_else(|| steam_id(text).map(Self::Steam))
    }
}

/// What follows a prefix, written in any case.
fn after<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// The number of a Steam account in any of its notations.
fn steam_id(text: &str) -> Option<u64> {
    let number = after(text, "STEAM64_").unwrap_or(text);
    if let Ok(id) = number.trim().parse::<u64>() {
        // An account always has an instance: bits 32 to 51.
        return ((id >> 32) & 0xF_FFFF != 0).then_some(id);
    }
    let mut parts = after(text, "STEAM_")?.split(':').map(str::parse::<u64>);
    let (Some(Ok(universe)), Some(Ok(y)), Some(Ok(rest)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    // An individual's account (type 1) at its first instance.
    Some((universe << 56) | (1 << 52) | (1 << 32) | (rest << 1) | y)
}

/// Whether two texts name the same account; `None` if one of them names none.
#[must_use]
pub fn same_account(a: &str, b: &str) -> Option<bool> {
    Some(Account::parse(a)? == Account::parse(b)?)
}

/// Whom an address text names.
#[derive(Debug, PartialEq, Eq)]
enum Address {
    Ip(IpAddr),
    Steam(u64),
}

impl Address {
    fn parse(text: &str) -> Option<Self> {
        let local = IpAddr::V4(Ipv4Addr::LOCALHOST);
        if text.eq_ignore_ascii_case("localhost") {
            return Some(Self::Ip(local));
        }
        if let Ok(ip) = text.trim().parse::<IpAddr>() {
            let ip = ip.to_canonical();
            return Some(Self::Ip(if ip.is_loopback() { local } else { ip }));
        }
        steam_id(text).map(Self::Steam)
    }
}

/// Whether two texts name the same address. One that is hidden or cannot be
/// read is equal to nothing.
#[must_use]
pub fn same_address(a: &str, b: &str) -> bool {
    match (Address::parse(a), Address::parse(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
#[path = "players_tests.rs"]
mod tests;

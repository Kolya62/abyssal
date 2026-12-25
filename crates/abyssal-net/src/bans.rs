// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who may not join the server.
//!
//! Rules: `docs/specs/net-admin.md` §3.
//!
//! Players are banned by their account if they have proven one, else by the address they came from.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use abyssal_xml::Document;
use abyssal_xml::lossless::{RawDocument, RawElement};

use crate::server_settings::BanRecord;
use crate::who::Who;

/// The file of the bans, beside the server's settings.
pub const FILE_NAME: &str = "bannedplayers.xml";

/// A ban.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ban {
    /// The number it is lifted by; only good until the server stops.
    pub id: u32,
    /// The player's name at that time.
    pub name: String,
    /// The account or the address.
    pub who: Who,
    /// Why.
    pub reason: String,
    /// Until when, in seconds since 1970; `None`: for good.
    pub until: Option<u64>,
}

/// The bans of a server.
#[derive(Debug, Clone, Default)]
pub struct BanList {
    bans: Vec<Ban>,
    next: u32,
}

/// Seconds since 1970.
#[must_use]
pub fn today() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The seconds since 1970 of a date as the original's file has it: 100 ns since the year 1, under
/// two bits that say what it is relative to.
fn dotnet_date(text: &str) -> Option<u64> {
    const TICKS: u64 = 10_000_000;
    const TO_1970: u64 = 62_135_596_800;
    let bits = text.trim().parse::<i64>().ok()?.cast_unsigned();
    ((bits & (u64::MAX >> 2)) / TICKS).checked_sub(TO_1970)
}

impl BanList {
    /// Bans somebody, for some seconds or for good. The address of this machine cannot be banned.
    pub fn ban(
        &mut self,
        name: &str,
        who: Who,
        reason: &str,
        seconds: Option<f64>,
        now: u64,
    ) -> bool {
        if who.is_here() {
            return false;
        }
        // Not even a century: a time that long is meant to be forever.
        let until = seconds
            .filter(|s| s.is_finite() && *s > 0.0 && *s < 3.0e9)
            .map(|s| now + s as u64);
        self.add(name, who, reason, until);
        true
    }

    fn add(&mut self, name: &str, who: Who, reason: &str, until: Option<u64>) {
        self.bans.retain(|b| b.who != who);
        self.bans.push(Ban {
            id: self.next,
            name: name.to_owned(),
            who,
            reason: reason.to_owned(),
            until,
        });
        self.next = self.next.wrapping_add(1);
    }

    /// Why somebody who is all of these is banned, if they are.
    #[must_use]
    pub fn reason(&self, who: &[Who], now: u64) -> Option<&str> {
        self.valid(now)
            .find(|b| who.contains(&b.who))
            .map(|b| b.reason.as_str())
    }

    fn valid(&self, now: u64) -> impl Iterator<Item = &Ban> {
        self.bans
            .iter()
            .filter(move |b| b.until.is_none_or(|t| t > now))
    }

    fn lift_where(&mut self, meant: impl Fn(&Ban) -> bool) -> Option<Ban> {
        let k = self.bans.iter().position(meant)?;
        Some(self.bans.remove(k))
    }

    /// Lifts the ban with a number.
    pub fn lift(&mut self, id: u32) -> Option<Ban> {
        self.lift_where(|b| b.id == id)
    }

    /// Lifts the (first) ban of a player of this name.
    pub fn lift_name(&mut self, name: &str) -> Option<Ban> {
        self.lift_where(|b| b.name == name)
    }

    /// Lifts the ban of an account or address.
    pub fn lift_who(&mut self, who: &Who) -> Option<Ban> {
        self.lift_where(|b| b.who == *who)
    }

    /// The bans as somebody who may see them is told; only the owner gets to know the addresses.
    #[must_use]
    pub fn records(&self, owner: bool, now: u64) -> Vec<BanRecord> {
        self.valid(now)
            .map(|b| BanRecord {
                name: b.name.clone(),
                id: b.id,
                hours_left: b.until.map(|t| (t - now) as f64 / 3600.0),
                reason: b.reason.clone(),
                who: owner.then(|| (matches!(b.who, Who::Address(_)), b.who.to_string())),
            })
            .collect()
    }

    /// Reads the bans; without a (good) file there are none.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        let mut list = Self::default();
        let Ok(bytes) = std::fs::read(path) else {
            return list;
        };
        let doc = match Document::parse_bytes(&bytes) {
            Ok(doc) => doc,
            Err(e) => {
                tracing::error!("{}: {e}", path.display());
                return list;
            }
        };
        for ban in doc.root.children_named("ban") {
            let text = |name| ban.attr(name).unwrap_or_default();
            let Some(who) = Who::from_file(ban.attr("accountid"), ban.attr("address")) else {
                tracing::warn!("{}: a ban of nobody", path.display());
                continue;
            };
            let ours = ban.attr("until").and_then(|t| t.parse().ok());
            let until = ours.or_else(|| dotnet_date(text("expirationtime")));
            list.add(text("name"), who, text("reason"), until);
        }
        list
    }

    /// Writes the bans that still hold.
    pub fn save(&self, path: &Path, now: u64) -> std::io::Result<()> {
        let mut root = RawElement::new("bannedplayers");
        for b in self.valid(now) {
            let mut ban = RawElement::new("ban");
            ban.set_attr("name", b.name.as_str());
            let kind = match &b.who {
                Who::Address(_) => "address",
                Who::Account(_) => "accountid",
            };
            ban.set_attr(kind, b.who.to_string());
            ban.set_attr("reason", b.reason.as_str());
            if let Some(until) = b.until {
                ban.set_attr("until", until.to_string());
            }
            root.push(ban);
        }
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(path, RawDocument::with_declaration(root).to_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::who::Account;

    fn ip(s: &str) -> Who {
        Who::parse_address(s).expect("an address")
    }

    #[test]
    fn a_ban_holds_until_it_ends_or_is_lifted() {
        let mut list = BanList::default();
        assert!(list.ban("Ann", ip("10.0.0.5"), "noise", Some(60.0), 1000));
        assert!(list.ban("Ben", ip("10.0.0.6"), "", None, 1000));
        assert_eq!(list.reason(&[ip("10.0.0.5")], 1059), Some("noise"));
        // The same address over a socket for both kinds.
        assert_eq!(list.reason(&[ip("::ffff:10.0.0.5")], 1059), Some("noise"));
        assert_eq!(list.reason(&[ip("10.0.0.5")], 1060), None);
        assert_eq!(list.reason(&[ip("10.0.0.6")], 9_000_000), Some(""));
        assert_eq!(list.reason(&[ip("10.0.0.7")], 1000), None);
        let told = list.records(false, 1000);
        assert_eq!(told.len(), 2);
        assert!(told.iter().all(|b| b.who.is_none()));
        let id = told[1].id;
        assert_eq!(
            list.records(true, 1000)[1].who,
            Some((true, "10.0.0.6".to_owned()))
        );
        assert_eq!(list.lift(id).map(|b| b.name), Some("Ben".to_owned()));
        assert_eq!(list.reason(&[ip("10.0.0.6")], 1000), None);
        assert_eq!(list.lift(id), None);
        // A new ban takes the place of the old one.
        list.ban("Ann", ip("10.0.0.5"), "again", Some(f64::INFINITY), 1000);
        assert_eq!(list.records(true, 1000).len(), 1);
        assert_eq!(list.reason(&[ip("10.0.0.5")], u64::MAX), Some("again"));
        assert!(list.lift_name("ann").is_none() && list.lift_name("Ann").is_some());
        assert!(list.records(true, 1000).is_empty());
    }

    #[test]
    fn accounts_and_names_can_be_banned_too() {
        let mut list = BanList::default();
        let account = |s| Who::Account(Account::parse(s).expect("an account"));
        let name = |s| Who::Account(Account::of_name(s));
        assert!(list.ban("Ann", account("STEAM_1:1:12345"), "a", None, 0));
        assert!(list.ban("Ben", name("Ben"), "b", None, 0));
        assert_eq!(
            list.reason(&[ip("10.0.0.5"), account("steam_1:1:12345")], 1),
            Some("a")
        );
        assert_eq!(list.reason(&[ip("127.0.0.1"), name("Ben")], 1), Some("b"));
        assert_eq!(list.reason(&[ip("127.0.0.1"), name("Ann")], 1), None);
        let told = &list.records(true, 1)[1];
        assert_eq!(told.who, Some((false, "UNAUTHENTICATED_Ben".to_owned())));
        assert!(list.lift_who(&name("Ben")).is_some() && list.lift_who(&name("Ben")).is_none());
    }

    #[test]
    fn this_machine_cannot_be_banned() {
        let mut list = BanList::default();
        assert!(!list.ban("me", ip("127.0.0.1"), "", None, 0));
        assert!(!list.ban("me", ip("::1"), "", None, 0));
        assert!(!list.ban("me", ip("::ffff:127.0.0.1"), "", None, 0));
    }

    #[test]
    fn bans_survive_a_restart() {
        let path = std::env::temp_dir().join(format!("abyssal-bans-{}.xml", std::process::id()));
        let mut list = BanList::default();
        list.ban("A <\"&", ip("10.0.0.5"), "x > y", None, 1000);
        list.ban("Ben", ip("fe80::1"), "", Some(500.0), 1000);
        list.ban("old", ip("10.0.0.9"), "", Some(1.0), 1000);
        list.ban(
            "Cleo",
            Who::Account(Account::of_name("Cleo")),
            "",
            None,
            1000,
        );
        list.save(&path, 1100).expect("writes");
        let read = BanList::load(&path);
        assert_eq!(read.bans.len(), 3);
        assert_eq!(read.bans[0].name, "A <\"&");
        assert_eq!(read.bans[0].reason, "x > y");
        assert_eq!(read.bans[1].until, Some(1500));
        assert_eq!(read.bans[2].who, list.bans[3].who);
        assert_eq!(read.reason(&[ip("fe80::1")], 1499), Some(""));

        // The original's file. 2020-01-01T00:00:00Z is 637134336000000000 ticks after the year 1;
        // the highest bit says "local", the one below "UTC".
        let ticks = 637_134_336_000_000_000u64;
        let local = (ticks | 1 << 63).cast_signed();
        let utc = ticks | 1 << 62;
        let xml = format!(
            r#"<bannedplayers>
              <ban name="a" address="10.0.0.1" reason="r" expirationtime="{local}"/>
              <ban name="b" accountid="STEAM_1:1:12345" expirationtime="{utc}"/>
              <ban name="c" address="10.0.0.3" expirationtime=""/><ban name="d"/></bannedplayers>"#
        );
        std::fs::write(&path, xml).expect("writes");
        let read = BanList::load(&path);
        std::fs::remove_file(&path).expect("removes");
        let until: Vec<Option<u64>> = read.bans.iter().map(|b| b.until).collect();
        assert_eq!(until, [Some(1_577_836_800), Some(1_577_836_800), None]);
        assert!(BanList::load(&path).bans.is_empty());
    }
}

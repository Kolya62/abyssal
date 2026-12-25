// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which of the server's packages this machine has, and what a session enables.
//!
//! Rules: `docs/specs/net-mods.md` §3, §4, §5.

use std::path::Path;

use abyssal_content::{ContentPackage, EnabledSet, Md5Hash, PackageOrigin, package_hash_of};
use abyssal_core::GameVersion;
use abyssal_platform::CaseInsensitiveResolver;
use rayon::prelude::*;

use super::shelf::Shelf;
use super::told_hash;
use crate::structs::ServerContentPackage;

/// What is said about a missing package beside its name (§4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remark {
    /// It is a DLC.
    Dlc,
    /// Only the server has it.
    NotOnWorkshop,
    /// The Workshop has it.
    OnWorkshop,
    /// This machine has an older one.
    UpdateAvailable,
    /// This machine has the same version with other content.
    HashMismatch,
    /// This machine has a newer one.
    ServerOutdated,
    /// This machine has another one; which is newer cannot be told.
    Other,
}

/// A package the server has and this machine lacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    /// What the server says.
    pub package: ServerContentPackage,
    /// What there is to say about it.
    pub remark: Remark,
    /// The version of the installed package from the same Workshop page.
    pub own_version: Option<String>,
}

impl Missing {
    /// The number of its Workshop page.
    #[must_use]
    pub fn workshop_id(&self) -> Option<u64> {
        abyssal_content::parse_workshop_id(&self.package.ugc_id)
    }

    /// The number of its DLC.
    #[must_use]
    pub fn dlc(&self) -> Option<u32> {
        { self.package.steam_app_id.trim().parse().ok() }.filter(|id| *id != 0)
    }
}

/// The server's list beside this machine's packages.
#[derive(Debug, Clone, Default)]
pub struct Comparison {
    /// The server's packages.
    told: Vec<ServerContentPackage>,
    /// Where each of them is among this machine's.
    places: Vec<Option<usize>>,
    /// This machine's packages: the installed ones, then downloaded ones that are used.
    pub packages: Vec<ContentPackage>,
}

impl Comparison {
    /// Looks for the server's packages: among `packages`, of which some hashes are known already,
    /// and on the shelf. Reads the files of installed packages, so it takes a moment.
    #[must_use]
    pub fn new(
        told: &[ServerContentPackage],
        packages: Vec<ContentPackage>,
        known: &[(usize, Md5Hash)],
        shelf: &Shelf,
        install_root: &Path,
    ) -> Self {
        let mut it = Self::known(told, packages, known);
        if it.places.iter().all(Option::is_some) {
            return it;
        }
        let resolver = CaseInsensitiveResolver::new();
        let hashes: Vec<(usize, Md5Hash)> = it
            .packages
            .par_iter()
            .enumerate()
            .map(|(i, p)| {
                let old = known.iter().find(|k| k.0 == i).map(|k| k.1);
                let new = || package_hash_of(p, &it.packages, install_root, &resolver);
                (i, old.unwrap_or_else(new))
            })
            .collect();
        it = Self::known(told, it.packages, &hashes);
        for i in 0..it.told.len() {
            // Boats alone are not worth a mod; they come one by one.
            if it.places[i].is_none()
                && it.told[i].is_mandatory
                && let Some(found) = shelf.find(&it.told[i], &it.packages, install_root)
            {
                it.add(i, found);
            }
        }
        it
    }

    /// The comparison with nothing but known hashes: what they do not say counts as missing.
    #[must_use]
    pub fn known(
        told: &[ServerContentPackage],
        packages: Vec<ContentPackage>,
        hashes: &[(usize, Md5Hash)],
    ) -> Self {
        let place = |wanted: &ServerContentPackage| {
            let hash = told_hash(wanted)?;
            let usable = |i: &usize| packages.get(*i).is_some_and(|p| p.fatal_errors.is_empty());
            let same: Vec<usize> = hashes
                .iter()
                .filter(|h| h.1 == hash)
                .map(|h| h.0)
                .filter(usable)
                .collect();
            // Regular packages before core ones, the same name before another.
            let named = |i: &&usize| packages[**i].name == wanted.name;
            let regular = || same.iter().filter(|i| !packages[**i].is_core);
            { regular().find(named) }
                .or_else(|| regular().next())
                .or_else(|| same.iter().find(named))
                .or(same.first())
                .copied()
        };
        Self {
            places: told.iter().map(place).collect(),
            told: told.to_vec(),
            packages,
        }
    }

    /// The server's package number `i` has come.
    pub fn add(&mut self, i: usize, package: ContentPackage) {
        if let Some(place) = self.places.get_mut(i) {
            *place = Some(self.packages.len());
            self.packages.push(package);
        }
    }

    /// The numbers of the packages without which there is no playing.
    #[must_use]
    pub fn missing_numbers(&self) -> Vec<usize> {
        (0..self.told.len())
            .filter(|&i| self.places[i].is_none() && self.told[i].is_mandatory)
            .collect()
    }

    /// What the server says of its package number `i`.
    #[must_use]
    pub fn told(&self, i: usize) -> &ServerContentPackage {
        &self.told[i]
    }

    /// Whether the game itself is another one.
    #[must_use]
    pub fn other_game(&self) -> bool {
        { self.told.iter().zip(&self.places) }.any(|(p, place)| p.is_vanilla && place.is_none())
    }

    /// Whether all that is missing may be downloaded.
    #[must_use]
    pub fn can_download(&self) -> bool {
        let missing = self.missing_numbers();
        missing.iter().all(|&i| self.told[i].can_be_downloaded)
    }

    /// What is missing, for the question: first what cannot be downloaded.
    #[must_use]
    pub fn missing(&self) -> Vec<Missing> {
        let mut list: Vec<Missing> = self
            .missing_numbers()
            .into_iter()
            .map(|i| self.remark(&self.told[i]))
            .collect();
        list.sort_by_key(|m| m.package.can_be_downloaded);
        list
    }

    fn remark(&self, package: &ServerContentPackage) -> Missing {
        let mut it = Missing {
            package: package.clone(),
            remark: Remark::Dlc,
            own_version: None,
        };
        let id = it.workshop_id();
        let same = self
            .packages
            .iter()
            .find(|p| id.is_some() && p.workshop_id == id && p.origin == PackageOrigin::Workshop);
        it.own_version = same.map(|p| p.mod_version.clone());
        it.remark = if it.dlc().is_some() {
            Remark::Dlc
        } else if id.is_none() {
            Remark::NotOnWorkshop
        } else if let Some(own) = &it.own_version {
            match (
                own.parse::<GameVersion>(),
                package.version.parse::<GameVersion>(),
            ) {
                (Ok(own), Ok(server)) if server > own => Remark::UpdateAvailable,
                (Ok(own), Ok(server)) if server == own => Remark::HashMismatch,
                (Ok(_), Ok(_)) => Remark::ServerOutdated,
                _ => Remark::Other,
            }
        } else {
            Remark::OnWorkshop
        };
        it
    }

    /// What a session on this server enables, beside the player's own packages that nobody else
    /// has to have; `None` while something is missing.
    #[must_use]
    pub fn enabled(&self, own: &EnabledSet) -> Option<EnabledSet> {
        if !self.missing_numbers().is_empty() {
            return None;
        }
        let here = || self.places.iter().flatten().copied();
        let core = here().find(|&i| self.packages[i].is_core)?;
        let mut regular: Vec<usize> = Vec::new();
        let mine = own.regular.iter().copied().filter(|&i| {
            let p = self.packages.get(i);
            p.is_some_and(|p| !p.has_synced_content())
        });
        for i in here().filter(|&i| !self.packages[i].is_core).chain(mine) {
            if !regular.contains(&i) {
                regular.push(i);
            }
        }
        Some(EnabledSet {
            core,
            regular,
            language: own.language.clone(),
            auto_order: false,
            notes: Vec::new(),
        })
    }

    /// Whether `set` is worth building the content anew for a player who has enabled `own`: packages
    /// nobody has to have may stand in another order.
    #[must_use]
    pub fn changes(&self, own: &EnabledSet, set: &EnabledSet) -> bool {
        let synced = |set: &EnabledSet| -> Vec<usize> {
            let counts = |i: &usize| self.packages[*i].has_synced_content();
            set.regular.iter().copied().filter(counts).collect()
        };
        set.core != own.core
            || synced(set) != synced(own)
            || set.regular.iter().any(|i| !own.regular.contains(i))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{describe, tests::package};
    use super::*;

    fn regular(name: &str, version: &str, id: u64, origin: PackageOrigin) -> ContentPackage {
        let xml = format!(
            r#"<contentpackage name="{name}" modversion="{version}" steamworkshopid="{id}"><Item file="i.xml"/></contentpackage>"#
        );
        package(&xml, Path::new("/m"), origin)
    }

    fn core() -> ContentPackage {
        let xml = r#"<contentpackage name="Vanilla" corepackage="true"><Item file="i.xml"/></contentpackage>"#;
        ContentPackage {
            // Hand-written, so it lacks most of what a real one must have.
            fatal_errors: Vec::new(),
            ..package(xml, Path::new("/g"), PackageOrigin::Vanilla)
        }
    }

    fn hash(k: u8) -> Md5Hash {
        Md5Hash([k; 16])
    }

    #[test]
    fn the_server_decides_what_is_enabled_and_in_which_order() {
        let words = package(
            r#"<contentpackage name="Words"><Text file="t.xml"/></contentpackage>"#,
            Path::new("/m"),
            PackageOrigin::Local,
        );
        let own = vec![
            core(),
            regular("A", "1.0.0", 1, PackageOrigin::Workshop),
            regular("B", "1.0.0", 2, PackageOrigin::Workshop),
            words,
            regular("B", "1.0.0", 0, PackageOrigin::Local),
        ];
        let hashes: Vec<(usize, Md5Hash)> = (0..5).map(|i| (i, hash(i as u8))).collect();
        let mine = EnabledSet {
            core: 0,
            regular: vec![1, 3],
            language: None,
            auto_order: true,
            notes: Vec::new(),
        };
        let told = describe(&[(&own[0], hash(0)), (&own[2], hash(2)), (&own[1], hash(1))]);
        let c = Comparison::known(&told, own.clone(), &hashes);
        assert!(c.missing().is_empty() && !c.other_game());
        let set = c.enabled(&mine).expect("all there");
        assert!(c.changes(&mine, &set));
        assert_eq!((set.core, set.regular), (0, vec![2, 1, 3]));
        assert!(!set.auto_order);

        // Nothing changes for somebody who has the same, with words of their own in between.
        let same = EnabledSet {
            regular: vec![2, 3, 1],
            ..mine.clone()
        };
        let set = c.enabled(&same).expect("all there");
        assert_eq!(set.regular, [2, 1, 3]);
        assert!(!c.changes(&same, &set));

        // Only the enabled ones have been hashed so far.
        let c = Comparison::known(&told, own.clone(), &hashes[..2]);
        assert_eq!(c.missing_numbers(), [1]);
        assert!(c.enabled(&mine).is_none());

        // Another game.
        let told = describe(&[(&own[0], hash(9))]);
        assert!(Comparison::known(&told, own.clone(), &hashes).other_game());

        // The same content under another name will do; with both the name decides.
        let mut renamed = describe(&[(&own[0], hash(0)), (&own[2], hash(4))]);
        renamed[1].name = "Q".to_owned();
        let c = Comparison::known(&renamed, own.clone(), &hashes);
        assert_eq!(c.enabled(&mine).expect("all there").regular, [4, 3]);
        let twins: Vec<(usize, Md5Hash)> = vec![(0, hash(0)), (1, hash(7)), (2, hash(7))];
        let told = describe(&[(&own[0], hash(0)), (&own[2], hash(7))]);
        let c = Comparison::known(&told, own, &twins);
        assert_eq!(c.enabled(&mine).expect("all there").regular, [2, 3]);
    }

    #[test]
    fn what_is_said_about_a_missing_mod() {
        let own = vec![
            core(),
            regular("Old", "1.0.0", 1, PackageOrigin::Workshop),
            regular("Same", "1.2.0", 2, PackageOrigin::Workshop),
            regular("New", "2.0.0", 3, PackageOrigin::Workshop),
            regular("Odd", "beta", 4, PackageOrigin::Workshop),
        ];
        let server = [
            core(),
            regular("Old", "1.0.1", 1, PackageOrigin::Workshop),
            regular("Same", "1.2.0", 2, PackageOrigin::Workshop),
            regular("New", "1.9.0", 3, PackageOrigin::Workshop),
            regular("Odd", "1.0.0", 4, PackageOrigin::Workshop),
            regular("Page", "1.0.0", 5, PackageOrigin::Workshop),
            regular("Local", "1.0.0", 0, PackageOrigin::Local),
            package(
                r#"<contentpackage name="DLC" steamappid="5"><Item file="i.xml"/><PluginInfo file="p.xml"/></contentpackage>"#,
                Path::new("/d"),
                PackageOrigin::Dlc,
            ),
            package(
                r#"<contentpackage name="Boats"><Submarine file="b.sub"/></contentpackage>"#,
                Path::new("/b"),
                PackageOrigin::Local,
            ),
        ];
        let enabled: Vec<_> = { server.iter().zip(100u8..) }
            .map(|(p, k)| (p, if p.is_core { hash(0) } else { hash(k) }))
            .collect();
        let c = Comparison::known(&describe(&enabled), own, &[(0, hash(0))]);
        let missing = c.missing();
        let said: Vec<(&str, Remark, Option<&str>)> = missing
            .iter()
            .map(|m| (m.package.name.as_str(), m.remark, m.own_version.as_deref()))
            .collect();
        assert_eq!(
            said,
            [
                ("DLC", Remark::Dlc, None),
                ("Old", Remark::UpdateAvailable, Some("1.0.0")),
                ("Same", Remark::HashMismatch, Some("1.2.0")),
                ("New", Remark::ServerOutdated, Some("2.0.0")),
                ("Odd", Remark::Other, Some("beta")),
                ("Page", Remark::OnWorkshop, None),
                ("Local", Remark::NotOnWorkshop, None),
            ],
            "boats alone are not missing"
        );
        assert!(!c.can_download(), "there is a plugin in the DLC");
        assert_eq!(
            (missing[0].dlc(), missing[1].workshop_id()),
            (Some(5), Some(1))
        );
    }
}

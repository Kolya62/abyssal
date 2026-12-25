// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The content packages of a server and its clients: what the server tells of them, how a client
//! gets the ones it lacks, and with which it plays then.
//!
//! Rules: `docs/specs/net-mods.md`.

pub mod archive;
pub mod compare;
pub mod fetch;
pub mod shelf;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use abyssal_content::{ContentPackage, Md5Hash, PackageOrigin};

use crate::structs::ServerContentPackage;

/// How the file of a packed mod ends.
pub const ENDING: &str = ".barodir.gz";

/// Why a mod cannot be sent or used.
#[derive(Debug, thiserror::Error)]
pub enum ModError {
    /// Something with the files on this machine.
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
    /// Nobody waits for it any more.
    #[error("given up")]
    Stopped,
    /// Too many bytes or files.
    #[error("the mod is too large")]
    TooLarge,
    /// The archive cannot be read.
    #[error("the archive is broken: {0}")]
    Broken(String),
    /// A file wants to lie somewhere it must not.
    #[error("the archive has a file that is not allowed: {0:?}")]
    BadPath(String),
    /// The manifest is missing or refused.
    #[error("the mod cannot be loaded: {0}")]
    Manifest(String),
    /// It has a plugin, which no server may send.
    #[error("the mod contains a plugin")]
    Plugin,
    /// It is not what the server has told of.
    #[error("the mod is not the server's: hash {found} instead of {wanted}")]
    WrongHash {
        /// What it has.
        found: String,
        /// What it should have.
        wanted: String,
    },
}

impl ModError {
    /// The key of the sentence that tells the player (`i18n/<lang>/game.ftl`).
    #[must_use]
    pub fn text_key(&self) -> &'static str {
        match self {
            Self::Io(..) | Self::Stopped => "net-mods-error-disk",
            Self::TooLarge => "net-mods-error-large",
            Self::Broken(_) | Self::BadPath(_) => "net-mods-error-broken",
            Self::Manifest(_) => "net-mods-error-manifest",
            Self::Plugin => "net-mods-error-plugin",
            Self::WrongHash { .. } => "net-mods-error-hash",
        }
    }
}

/// The enabled packages, core first, each with its hash, as a server tells its clients of them (§1).
#[must_use]
pub fn describe(enabled: &[(&ContentPackage, Md5Hash)]) -> Vec<ServerContentPackage> {
    let mut ids = Vec::new();
    enabled
        .iter()
        .filter(|(p, _)| {
            let counts = p.has_synced_content() || p.has_only_submarines();
            let again = p.workshop_id.is_some_and(|id| ids.contains(&id));
            ids.extend(p.workshop_id);
            !p.files.is_empty() && counts && !again
        })
        .map(|(p, hash)| ServerContentPackage {
            name: p.name.clone(),
            version: p.mod_version.clone(),
            hash_bytes: hash.0.to_vec(),
            ugc_id: p.workshop_id.map(|id| id.to_string()).unwrap_or_default(),
            install_time_diff_secs: 0,
            is_mandatory: !p.has_only_submarines(),
            can_be_downloaded: !p.has_plugin(),
            steam_app_id: p.steam_app_id.map(|id| id.to_string()).unwrap_or_default(),
            is_vanilla: p.origin == PackageOrigin::Vanilla,
        })
        .collect()
}

/// A mod this machine's server sends to those who lack it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedMod {
    /// Its name.
    pub name: String,
    /// Its hash.
    pub hash: Md5Hash,
    /// Its folder.
    pub folder: PathBuf,
    /// What the packed file is called.
    pub file_name: String,
}

/// What a server sends, and where it keeps the packed files while it runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offer {
    /// The mods.
    pub mods: Vec<OfferedMod>,
    /// The folder of the packed files. It is the server's alone and removed at the end.
    pub folder: PathBuf,
}

/// How the folders of packed files begin.
const PACKED: &str = "packed-mods-";
/// Seconds after which such a folder belongs to nobody any more.
const STALE: Duration = Duration::from_secs(24 * 60 * 60);

impl Offer {
    /// An offer whose packed files lie in a new folder below `parent`. What a server that was
    /// killed has left there is removed.
    #[must_use]
    pub fn new(mods: Vec<OfferedMod>, parent: &Path) -> Self {
        let left = std::fs::read_dir(parent).into_iter().flatten();
        for entry in left.filter_map(Result::ok) {
            let ours = entry.file_name().to_string_lossy().starts_with(PACKED);
            let age = entry.metadata().and_then(|m| m.modified()).ok();
            let age = age.and_then(|t| SystemTime::now().duration_since(t).ok());
            if ours && age.is_some_and(|a| a > STALE) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let own = format!("{PACKED}{}-{:08x}", std::process::id(), fastrand::u32(..));
        Self {
            mods,
            folder: parent.join(own),
        }
    }
}

/// What a server may send of the enabled packages (§8).
#[must_use]
pub fn offered(enabled: &[(&ContentPackage, Md5Hash)]) -> Vec<OfferedMod> {
    enabled
        .iter()
        .filter(|(p, _)| {
            matches!(p.origin, PackageOrigin::Local | PackageOrigin::Workshop)
                && p.steam_app_id.is_none()
                && p.has_synced_content()
                && !p.has_plugin()
        })
        .map(|(p, hash)| OfferedMod {
            name: p.name.clone(),
            hash: *hash,
            folder: p.dir.clone(),
            file_name: packed_name(p),
        })
        .collect()
}

/// The name of the packed file (§2).
fn packed_name(package: &ContentPackage) -> String {
    let name = match (package.origin, package.workshop_id) {
        (PackageOrigin::Local, _) => format!("Local_{}", package.name),
        (_, Some(id)) => format!("Workshop_{}_{id}", package.name),
        (_, None) => format!("Workshop_{}_NULL", package.name),
    };
    let name: String = name
        .chars()
        .map(|c| if matches!(c, '/' | '\\') { '_' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '"' | '<' | '>' | '|' | ':' | '*' | '?'))
        .collect();
    format!("{name}{ENDING}")
}

/// The hash the server has told, if it is one.
#[must_use]
pub fn told_hash(package: &ServerContentPackage) -> Option<Md5Hash> {
    let bytes = <[u8; 16]>::try_from(package.hash_bytes.as_slice()).ok()?;
    Some(Md5Hash(bytes))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::Path;

    /// A package from hand-written XML.
    pub(crate) fn package(xml: &str, folder: &Path, origin: PackageOrigin) -> ContentPackage {
        let doc = abyssal_xml::Document::parse(xml).expect("xml");
        ContentPackage::from_element(&doc.root, &folder.join("filelist.xml"), origin)
    }

    #[test]
    fn a_server_tells_what_matters_and_sends_what_it_may() {
        let p = |xml: &str, origin| package(xml, Path::new("/m/x"), origin);
        let list = [
            p(
                r#"<contentpackage name="Vanilla"><Item file="i.xml"/></contentpackage>"#,
                PackageOrigin::Vanilla,
            ),
            p(
                r#"<contentpackage name="DLC" steamappid="5"><Item file="i.xml"/><PluginInfo file="p.xml"/></contentpackage>"#,
                PackageOrigin::Dlc,
            ),
            p(
                r#"<contentpackage name="A/B: C?" modversion="2.1"><Item file="i.xml"/></contentpackage>"#,
                PackageOrigin::Local,
            ),
            p(
                r#"<contentpackage name="W" steamworkshopid="77"><Item file="i.xml"/></contentpackage>"#,
                PackageOrigin::Workshop,
            ),
            p(
                r#"<contentpackage name="W again" steamworkshopid="77"><Item file="i.xml"/></contentpackage>"#,
                PackageOrigin::Workshop,
            ),
            p(
                r#"<contentpackage name="Boats"><Submarine file="b.sub"/></contentpackage>"#,
                PackageOrigin::Local,
            ),
            p(
                r#"<contentpackage name="Words"><Text file="t.xml"/></contentpackage>"#,
                PackageOrigin::Local,
            ),
            p(r#"<contentpackage name="Empty"/>"#, PackageOrigin::Local),
            p(
                r#"<contentpackage name="Code"><Item file="i.xml"/><PluginInfo file="p.xml"/></contentpackage>"#,
                PackageOrigin::Local,
            ),
            p(
                r#"<contentpackage name="Got"><Item file="i.xml"/></contentpackage>"#,
                PackageOrigin::Downloaded,
            ),
        ];
        let enabled: Vec<(&ContentPackage, Md5Hash)> = { list.iter().zip(0u8..) }
            .map(|(p, k)| (p, Md5Hash([k; 16])))
            .collect();
        let told = describe(&enabled);
        let facts: Vec<(&str, bool, bool)> = told
            .iter()
            .map(|p| (p.name.as_str(), p.is_mandatory, p.can_be_downloaded))
            .collect();
        assert_eq!(
            facts,
            [
                ("Vanilla", true, true),
                ("DLC", true, false),
                ("A/B: C?", true, true),
                ("W", true, true),
                ("Boats", false, true),
                ("Code", true, false),
                ("Got", true, true),
            ]
        );
        assert!(told[0].is_vanilla && !told[1].is_vanilla);
        assert_eq!(
            (told[1].steam_app_id.as_str(), told[3].ugc_id.as_str()),
            ("5", "77")
        );
        assert_eq!(told[2].version, "2.1");
        assert_eq!(told_hash(&told[2]), Some(Md5Hash([2; 16])));
        assert_eq!(told_hash(&ServerContentPackage::default()), None);

        let sent: Vec<String> = offered(&enabled).into_iter().map(|m| m.file_name).collect();
        assert_eq!(
            sent,
            [
                "Local_A_B C.barodir.gz",
                "Workshop_W_77.barodir.gz",
                "Workshop_W again_77.barodir.gz"
            ]
        );
    }
}

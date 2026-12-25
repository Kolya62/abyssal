// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarines a server offers and a client has.
//!
//! Rules: `docs/specs/net-lobby.md` §2.
//!
//! Both sides name a submarine by its name and the hash of its content; a client that has another
//! version of the file cannot play the round.

use std::io::Read;
use std::path::{Path, PathBuf};

use abyssal_content::hash::submarine_hash;
use abyssal_formats::sub_info::{SubClass, SubInfo, SubType};
use rayon::prelude::*;

use crate::lobby::LobbySub;
use crate::round_messages::SubRef;

/// A submarine file on this machine.
#[derive(Debug, Clone)]
pub struct ListedSub {
    /// Its header.
    pub info: SubInfo,
    /// The hash of its content, 32 hexadecimal digits.
    pub hash: String,
    /// The value both sides compare at the start of a round (0 if the file has none).
    pub check_value: i32,
}

/// The most text a downloaded submarine may unpack to: the largest vanilla one has 20 MB.
const MAX_TEXT: u64 = 200 * 1024 * 1024;

impl ListedSub {
    fn read(path: &Path) -> Option<Self> {
        match abyssal_formats::sub_file::read_submarine_file(path) {
            Ok(doc) => Some(Self::of(path, &doc)),
            Err(e) => {
                tracing::error!("{}: {e}", path.display());
                None
            }
        }
    }

    /// Keeps a submarine that a server has sent, in `folder`. It has to be the `wanted` one; what
    /// else the server says about it, its file name above all, does not matter.
    pub fn from_download(folder: &Path, wanted: &SubRef, data: &[u8]) -> Result<Self, String> {
        let mut text = Vec::new();
        flate2::read::GzDecoder::new(data)
            .take(MAX_TEXT + 1)
            .read_to_end(&mut text)
            .map_err(|e| format!("the file cannot be unpacked: {e}"))?;
        if text.len() as u64 > MAX_TEXT {
            return Err("the file is too large".to_owned());
        }
        let path = folder.join(download_name(wanted));
        let doc = abyssal_formats::sub_file::parse_submarine_bytes(&path, &text, false)
            .map_err(|e| e.to_string())?;
        let mut sub = Self::of(&path, &doc);
        if !sub.hash.eq_ignore_ascii_case(&wanted.hash) {
            return Err("the server sent another submarine".to_owned());
        }
        std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::write(&path, data))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        sub.info.name.clone_from(&wanted.name);
        Ok(sub)
    }

    fn of(path: &Path, doc: &abyssal_xml::Document) -> Self {
        let mut info = SubInfo::from_root(path, &doc.root);
        // Nobody shows the picture from here, and it is the largest part.
        info.preview_png = None;
        Self {
            info,
            hash: submarine_hash(&doc.root).to_hex(),
            check_value: doc
                .root
                .attr("checkval")
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(0),
        }
    }

    /// What it is called in messages.
    #[must_use]
    pub fn reference(&self) -> SubRef {
        SubRef {
            name: self.info.name.clone(),
            hash: self.hash.clone(),
        }
    }
}

/// The name a downloaded submarine is kept under: readable, but without anything that means
/// something in a path, and different for every content.
fn download_name(sub: &SubRef) -> String {
    let keep = |c: char| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_';
    let name: String = sub.name.chars().filter(|c| keep(*c)).take(48).collect();
    let hash = sub.hash.chars().filter(char::is_ascii_hexdigit).take(32);
    let hash: String = hash.collect();
    format!("{} {}.sub", name.trim(), hash.to_lowercase())
}

/// The submarines of this machine.
#[derive(Debug, Clone, Default)]
pub struct SubList {
    /// Every submarine that could be read, in the order of the files.
    pub subs: Vec<ListedSub>,
}

/// The number of a class on the wire.
fn class_number(class: SubClass) -> u8 {
    match class {
        SubClass::Undefined => 0,
        SubClass::Scout => 1,
        SubClass::Attack => 2,
        SubClass::Transport => 3,
        SubClass::Other(n) => u8::try_from(n).unwrap_or(0),
    }
}

impl SubList {
    /// Reads the headers and hashes of `files`, in parallel: a submarine's text is megabytes long.
    #[must_use]
    pub fn read(files: &[PathBuf]) -> Self {
        Self {
            subs: files
                .par_iter()
                .filter_map(|p| ListedSub::read(p))
                .collect(),
        }
    }

    /// The submarine another machine means: the same name and the same content.
    #[must_use]
    pub fn find(&self, sub: &SubRef) -> Option<&ListedSub> {
        self.subs
            .iter()
            .find(|s| s.info.name == sub.name && s.hash.eq_ignore_ascii_case(&sub.hash))
    }

    /// Adds a submarine this machine has got.
    pub fn add(&mut self, sub: ListedSub) {
        self.subs.push(sub);
    }

    /// The submarine called `name`.
    #[must_use]
    pub fn by_name(&self, name: &str) -> Option<&ListedSub> {
        self.offered()
            .find(|s| s.info.name.eq_ignore_ascii_case(name))
    }

    /// The ones a lobby offers: made for players and not hidden from menus.
    pub fn offered(&self) -> impl Iterator<Item = &ListedSub> {
        self.subs
            .iter()
            .filter(|s| s.info.kind == SubType::Player && !s.info.hide_in_menus)
    }

    /// The list for a client that joins. `packages` are the enabled content packages.
    #[must_use]
    pub fn for_clients(&self, packages: &[String]) -> Vec<LobbySub> {
        self.offered()
            .map(|s| LobbySub {
                name: s.info.name.clone(),
                hash: s.hash.clone(),
                sub_class: class_number(s.info.class),
                is_shuttle: s.info.shuttle,
                required_content_installed: s
                    .info
                    .required_packages
                    .iter()
                    .all(|p| packages.iter().any(|q| q.eq_ignore_ascii_case(p))),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_download_is_kept_only_if_it_is_the_right_one() {
        let text =
            r#"<Submarine name="Boat" type="Player" checkval="7"><Hull ID="1"/></Submarine>"#;
        let pack = |text: &str| {
            let mut w = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            w.write_all(text.as_bytes()).expect("packs");
            w.finish().expect("packs")
        };
        let doc = abyssal_xml::Document::parse(text).expect("xml");
        let wanted = SubRef {
            name: "../../Boat/..".to_owned(),
            hash: submarine_hash(&doc.root).to_hex(),
        };
        let folder = std::env::temp_dir().join(format!("abyssal-subs-{}", std::process::id()));
        let sub = ListedSub::from_download(&folder, &wanted, &pack(text)).expect("kept");
        assert_eq!(sub.info.path.parent(), Some(folder.as_path()));
        assert_eq!(sub.check_value, 7);
        assert_eq!(sub.reference(), wanted);
        assert!(ListedSub::read(&sub.info.path).is_some());
        let mut list = SubList::default();
        list.add(sub);
        assert!(list.find(&wanted).is_some());
        let other = text.replace("Hull", "Gap");
        assert!(ListedSub::from_download(&folder, &wanted, &pack(&other)).is_err());
        assert!(ListedSub::from_download(&folder, &wanted, b"not packed").is_err());
        let files = std::fs::read_dir(&folder).expect("the folder").count();
        assert_eq!(files, 1);
        std::fs::remove_dir_all(&folder).expect("removes");
    }

    /// Every submarine of the install is read and found again by what it is called in messages.
    /// (`cargo xtask net-round` compares the hashes with an original server's.)
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn submarines_are_found_by_name_and_hash() {
        let root = PathBuf::from(std::env::var("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
        let files: Vec<PathBuf> = std::fs::read_dir(root.join("Content/Submarines"))
            .expect("the folder")
            .filter_map(|e| Some(e.ok()?.path()))
            .collect();
        let list = SubList::read(&files);
        assert_eq!(list.subs.len(), files.len());
        for sub in &list.subs {
            let found = list.find(&sub.reference()).expect("found");
            assert_eq!(found.info.path, sub.info.path);
        }
        let offered = list.for_clients(&[]);
        assert!(offered.iter().any(|s| s.is_shuttle));
        assert!(offered.iter().any(|s| s.sub_class != 0));
        let mut other = list.subs[0].reference();
        other.hash = list.subs[1].hash.clone();
        assert!(list.find(&other).is_none());
    }
}

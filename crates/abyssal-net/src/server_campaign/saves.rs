// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The saved campaigns of a server.
//!
//! Rules: `docs/specs/net-campaign.md` §11, §15.3; ADR 0034 §5: a client can only name a save the
//! server would list.

use std::path::{Path, PathBuf};

use abyssal_formats::save::name::{DEFAULT_NAME, filter_save_name, numbered_save_name};
use abyssal_formats::save::{SaveRecord, find_backups, list_saves};

use crate::campaign::setup::SaveList;
use crate::campaign::setup::{BackupEntry, BackupList, Date, LevelKind, RespawnKind, SaveEntry};

/// The most saves the message has room for.
const MAX_SAVES: usize = 255;

/// Where the saves are.
#[derive(Debug, Clone, Default)]
pub struct SaveShelf {
    /// Where campaigns are saved.
    pub folder: Option<PathBuf>,
    /// Folders whose saves are offered but never written: the game's own install.
    pub read_only: Vec<PathBuf>,
}

impl SaveShelf {
    fn folders(&self) -> Vec<PathBuf> {
        self.folder.iter().chain(&self.read_only).cloned().collect()
    }

    /// The saves a client can choose from.
    #[must_use]
    pub fn list(&self) -> SaveList {
        let saves = list_saves(&self.folders()).into_iter();
        let entries = saves
            .filter_map(|path| SaveRecord::read(&path))
            .filter(|r| r.multiplayer && r.compatible)
            .take(MAX_SAVES)
            .map(|r| SaveEntry {
                path: r.path.to_string_lossy().into_owned(),
                date: r.time.map(Date::from_unix),
                respawn: respawn_kind(&r.respawn_mode),
                color: r
                    .accent
                    .and_then(|a| abyssal_xml::color::parse_color(&a, &|_| None).ok())
                    .map(|[red, green, blue, _]| [red, green, blue]),
                submarine: r.submarine,
                packages: r.packages,
            });
        SaveList(entries.collect())
    }

    /// The save with the path a client has named, if it is one of the listed.
    #[must_use]
    pub fn find(&self, path: &str) -> Option<PathBuf> {
        let same = |p: &PathBuf| p.to_string_lossy() == path;
        list_saves(&self.folders()).into_iter().find(same)
    }

    /// The backups of a listed save.
    #[must_use]
    pub fn backups(&self, path: &str) -> Option<BackupList> {
        let backups = find_backups(&self.find(path)?).into_iter();
        Some(BackupList {
            path: path.to_owned(),
            backups: backups
                .map(|b| BackupEntry {
                    index: b.index,
                    location: b.location,
                    name_format: b.name_format,
                    location_type: b.location_type,
                    level: if b.next_level.eq_ignore_ascii_case("Outpost") {
                        LevelKind::Outpost
                    } else {
                        LevelKind::Connection
                    },
                    date: Date::from_unix(b.time),
                })
                .collect(),
        })
    }

    /// The file of a backup of a listed save.
    #[must_use]
    pub fn backup(&self, save: &Path, index: u32) -> Option<PathBuf> {
        let mut backups = find_backups(save).into_iter();
        backups.find(|b| b.index == index).map(|b| b.path)
    }

    /// Where a loaded save is saved again: in its place, or beside the others if that must not
    /// be written (`save-format.md` §16 item 1).
    #[must_use]
    pub fn home_of(&self, save: &Path) -> Option<PathBuf> {
        let foreign = |folder: &PathBuf| save.parent() == Some(folder.as_path());
        if !self.read_only.iter().any(foreign) {
            return Some(save.to_owned());
        }
        let folder = self.folder.as_deref()?;
        let name = numbered_save_name(folder, &abyssal_formats::save::save_name(save));
        Some(folder.join(format!("{name}.save")))
    }

    /// Where a new campaign with this name is saved. `default_name`: what a campaign without a name
    /// is called.
    #[must_use]
    pub fn free_path(&self, name: &str, default_name: &str) -> Option<PathBuf> {
        let folder = self.folder.as_deref()?;
        let clean = filter_save_name(name);
        // A name with a dot in front would be hidden from every list.
        let clean = clean.trim().trim_start_matches('.').trim();
        let base = if clean.is_empty() || clean == DEFAULT_NAME {
            default_name
        } else {
            clean
        };
        let name = numbered_save_name(folder, base);
        Some(folder.join(format!("{name}.save")))
    }
}

fn respawn_kind(name: &str) -> RespawnKind {
    match name.to_ascii_lowercase().as_str() {
        "midround" => RespawnKind::MidRound,
        "betweenrounds" => RespawnKind::BetweenRounds,
        "permadeath" => RespawnKind::Permadeath,
        _ => RespawnKind::Never,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_formats::save::Entry;
    use abyssal_formats::save::write::{WriteOptions, write_archive, write_save_file};

    fn save(root: &str) -> Vec<u8> {
        let entry = Entry {
            name: "gamesession.xml".to_owned(),
            data: format!("<Gamesession {root}></Gamesession>").into_bytes(),
        };
        write_archive(&[entry]).expect("packs")
    }

    #[test]
    fn only_multiplayer_saves_of_the_folder_can_be_chosen() {
        let name = format!("abyssal-shelf-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).expect("a folder");
        let shelf = SaveShelf {
            folder: Some(dir.clone()),
            read_only: Vec::new(),
        };
        let write = |file: &str, root: &str| {
            let options = WriteOptions::default();
            write_save_file(&dir.join(file), &save(root), options).expect("writes");
        };
        let good = "ismultiplayer=\"true\" version=\"1.15.41.0\" savetime=\"1000\" submarine=\"Tug\" respawnmode=\"MidRound\" nextleveltype=\"Outpost\" currentlocation=\"here\" accentcolor=\"10,20,30,255\"";
        write("a.save", good);
        write("a.save", &good.replace("1000", "2000"));
        write(
            "alone.save",
            "ismultiplayer=\"false\" version=\"1.15.41.0\"",
        );
        write("old.save", "ismultiplayer=\"true\"");
        write("sub/hidden.save", good);

        let list = shelf.list().0;
        assert_eq!(list.len(), 1, "{list:?}");
        let a = &list[0];
        assert_eq!(a.submarine, "Tug");
        assert_eq!(a.respawn, RespawnKind::MidRound);
        assert_eq!(a.date.map(Date::unix), Some(2000));
        assert_eq!(a.color, Some([10, 20, 30]));

        let path = shelf.find(&a.path).expect("listed");
        for other in [
            "",
            "a.save",
            "/etc/passwd",
            &format!("{}/../a.save", a.path),
        ] {
            assert_eq!(shelf.find(other), None, "{other}");
        }
        let backups = shelf.backups(&a.path).expect("listed").backups;
        assert_eq!(backups.len(), 1);
        assert_eq!((backups[0].index, backups[0].date.unix()), (0, 1000));
        assert_eq!(backups[0].level, LevelKind::Outpost);
        assert!(shelf.backup(&path, 0).is_some_and(|p| p.exists()));
        assert_eq!(shelf.backup(&path, 7), None);

        let free = |name: &str| {
            let path = shelf.free_path(name, "Save").expect("a folder");
            assert_eq!(path.parent(), Some(dir.as_path()));
            path.file_name().map(|n| n.to_string_lossy().into_owned())
        };
        assert_eq!(free("a").as_deref(), Some("a 0.save"));
        assert_eq!(free("../../b").as_deref(), Some("b.save"));
        assert_eq!(free("Save_Default").as_deref(), Some("Save.save"));
        assert_eq!(free(" .. ").as_deref(), Some("Save.save"));

        // A save of the install is loaded, but goes on elsewhere.
        assert_eq!(shelf.home_of(&path).as_ref(), Some(&path));
        let shelf = SaveShelf {
            folder: Some(dir.join("sub")),
            read_only: vec![dir.clone()],
        };
        assert_eq!(shelf.list().0.len(), 2);
        assert_eq!(shelf.home_of(&path), Some(dir.join("sub/a.save")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Writing `.save` files: the container, backups and the atomic replace.
//! Rules: `docs/specs/save-format.md` §3, §8.4, §12.7, §12.9; the file with
//! the players' characters: `docs/specs/net-campaign.md` §15.3.
//!
//! Abyssal builds the archive in memory and never touches the original's
//! `temp` folder (§12.9).

use std::io::Write;
use std::path::{Path, PathBuf};

use super::{Entry, SaveError, character_data_path, find_backups, save_name};

/// Longest entry name in UTF-16 code units (§3.2).
pub const MAX_NAME_UNITS: usize = 255;

/// The decompressed record stream of `entries` (§3.2).
pub fn encode_entries(entries: &[Entry]) -> Result<Vec<u8>, SaveError> {
    let mut raw = Vec::with_capacity(entries.iter().map(|e| e.data.len() + 64).sum());
    for e in entries {
        let units: Vec<u16> = e.name.encode_utf16().collect();
        if units.len() > MAX_NAME_UNITS {
            return Err(SaveError::NameTooLong(e.name.clone()));
        }
        // The length byte and three zero bytes: a 32-bit little-endian int.
        raw.extend((units.len() as u32).to_le_bytes());
        for u in units {
            raw.extend(u.to_le_bytes());
        }
        let len = i32::try_from(e.data.len())
            .map_err(|_| SaveError::Corrupt(format!("entry {} is too large", e.name)))?;
        raw.extend(len.to_le_bytes());
        raw.extend(&e.data);
    }
    Ok(raw)
}

/// One gzip member at the default level with the observed header: mtime 0,
/// extra flags 0, OS byte 3 (§3.1, §12.7).
pub fn gzip(raw: &[u8]) -> Vec<u8> {
    let mut gz = flate2::GzBuilder::new().operating_system(3).write(
        Vec::with_capacity(raw.len() / 3 + 64),
        flate2::Compression::default(),
    );
    // Writing into a Vec cannot fail.
    let _ = gz.write_all(raw);
    gz.finish().unwrap_or_default()
}

/// The bytes of a `.save` file holding `entries` in order.
pub fn write_archive(entries: &[Entry]) -> Result<Vec<u8>, SaveError> {
    Ok(gzip(&encode_entries(entries)?))
}

/// The temporary file used for the atomic replace of `save` (§12.9).
pub fn temp_path(save: &Path) -> PathBuf {
    let folder = save.parent().unwrap_or_else(|| Path::new(""));
    folder.join(format!(".{}.save.abyssal-tmp", save_name(save)))
}

/// The temporary file for the players' characters of `save`.
fn characters_temp_path(save: &Path) -> PathBuf {
    save.with_file_name(format!(
        ".{}_CharacterData.xml.abyssal-tmp",
        save_name(save)
    ))
}

/// The path of backup `index` of `save` (§8.4).
pub fn backup_path(save: &Path, index: u32) -> PathBuf {
    let folder = save.parent().unwrap_or_else(|| Path::new(""));
    folder.join(format!(".{}.save.bk{index}", save_name(save)))
}

/// Chooses the backup index (§8.4) from the readable backups as (index,
/// save time) and a test for "a file with this index exists".
pub fn choose_backup_index(backups: &[(u32, i64)], exists: impl Fn(u32) -> bool) -> u32 {
    let Some(highest) = backups.iter().map(|b| b.0).max() else {
        return 0;
    };
    if backups.len() < 3 {
        let next = highest.saturating_add(1);
        if !exists(next) {
            return next;
        }
        return (0..=2)
            .find(|i| !exists(*i) && !backups.iter().any(|b| b.0 == *i))
            .unwrap_or(next);
    }
    // The oldest save time is overwritten; on a tie the lowest index.
    let mut sorted = backups.to_vec();
    sorted.sort_by_key(|b| (b.1, b.0));
    sorted[0].0
}

/// Copies `save`, and the players' characters if there are any, to its next
/// backup (§8.4). Failures are logged; the save goes on (returns `None`).
pub fn backup(save: &Path) -> Option<PathBuf> {
    let found: Vec<(u32, i64)> = find_backups(save)
        .iter()
        .map(|b| (b.index, b.time))
        .collect();
    let index = choose_backup_index(&found, |i| backup_path(save, i).exists());
    let path = backup_path(save, index);
    let copy = |from: &Path, to: &Path| -> std::io::Result<()> {
        if to.exists() {
            std::fs::remove_file(to)?;
        }
        if from.exists() {
            std::fs::copy(from, to)?;
        }
        // TODO(windows): set the hidden attribute like the original (§8.4);
        // the leading dot already hides the file on Linux and macOS.
        Ok(())
    };
    // Without characters an older backup's must go too: they are not of
    // this save.
    let result = copy(save, &path)
        .and_then(|()| copy(&character_data_path(save), &character_data_path(&path)));
    match result {
        Ok(()) => Some(path),
        Err(e) => {
            tracing::error!("backing up {} failed: {e}", save.display());
            None
        }
    }
}

/// How a save is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WriteOptions {
    /// An on-load save (§1): no backup.
    pub on_load: bool,
}

/// Writes a `.save` file: backup (unless on-load), then the atomic replace
/// through the temporary file (§12.9). Returns the backup made, if any.
pub fn write_save_file(
    save: &Path,
    bytes: &[u8],
    options: WriteOptions,
) -> Result<Option<PathBuf>, SaveError> {
    write_with_hook(save, bytes, None, options, |_| Ok(()))
}

/// [`write_save_file`] with the players' characters beside it
/// (`net-campaign.md` §15.3): both files are complete before either
/// replaces the old one.
pub fn write_multiplayer_save(
    save: &Path,
    bytes: &[u8],
    characters: &[u8],
    options: WriteOptions,
) -> Result<Option<PathBuf>, SaveError> {
    write_with_hook(save, bytes, Some(characters), options, |_| Ok(()))
}

/// Replaces only the players' characters beside `save` (`net-campaign.md` §14.3, ironman mode). There is
/// no backup: the older characters are what must not come back.
pub fn write_characters(save: &Path, characters: &[u8]) -> Result<(), SaveError> {
    let tmp = characters_temp_path(save);
    let path = character_data_path(save);
    write_temp(&tmp, characters)
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            SaveError::Io(path, e)
        })
}

fn write_temp(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// [`write_save_file`] with a hook run between the flush and the rename
/// (tests inject failures there).
pub(crate) fn write_with_hook(
    save: &Path,
    bytes: &[u8],
    characters: Option<&[u8]>,
    options: WriteOptions,
    before_rename: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<Option<PathBuf>, SaveError> {
    let tmp = temp_path(save);
    let characters_tmp = characters_temp_path(save);
    // Leftovers from a crash are removed first.
    for old in [&tmp, &characters_tmp] {
        if old.exists()
            && let Err(e) = std::fs::remove_file(old)
        {
            return Err(SaveError::Io(old.clone(), e));
        }
    }
    let backup = if !options.on_load && save.exists() {
        backup(save)
    } else {
        None
    };
    let result = (|| -> std::io::Result<()> {
        write_temp(&tmp, bytes)?;
        if let Some(characters) = characters {
            write_temp(&characters_tmp, characters)?;
        }
        before_rename(&tmp)?;
        std::fs::rename(&tmp, save)?;
        if characters.is_some() {
            std::fs::rename(&characters_tmp, character_data_path(save))?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(&characters_tmp);
        return Err(SaveError::Io(save.to_owned(), e));
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::super::read_entries;
    use super::*;

    fn entry(name: &str, data: &[u8]) -> Entry {
        Entry {
            name: name.to_owned(),
            data: data.to_vec(),
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("abyssal-save-write-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    /// C1: write → read of two entries; name length bytes `n 00 00 00`.
    #[test]
    fn c1_round_trip() {
        let entries = [
            entry("Орка.sub", b"\x1f\x8bdata"),
            entry("gamesession.xml", b"<a/>"),
        ];
        let raw = encode_entries(&entries).expect("encodes");
        assert_eq!(&raw[..4], &[8, 0, 0, 0]);
        let bytes = write_archive(&entries).expect("writes");
        assert_eq!(read_entries(&bytes).expect("reads"), entries);
        // The worked example of §3.2.
        let raw = encode_entries(&[entry("gamesession.xml", &[7; 42])]).expect("encodes");
        assert_eq!(&raw[..6], &[0x0F, 0, 0, 0, 0x67, 0]);
        assert_eq!(&raw[34..38], &[0x2A, 0, 0, 0]);
    }

    /// C2: 255 code units are written, 256 refused without touching a file.
    #[test]
    fn c2_name_lengths() {
        let ok = "a".repeat(255);
        let bytes = write_archive(&[entry(&ok, b"x")]).expect("255 is fine");
        assert_eq!(read_entries(&bytes).expect("reads")[0].name, ok);
        let dir = scratch("c2");
        let save = dir.join("s.save");
        let result = write_archive(&[entry(&"a".repeat(256), b"x")])
            .and_then(|b| write_save_file(&save, &b, WriteOptions::default()));
        assert!(matches!(result, Err(SaveError::NameTooLong(_))));
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 0);
        // A surrogate pair counts two code units.
        assert!(encode_entries(&[entry(&"😀".repeat(128), b"")]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// C3: reader errors are reported; duplicate names are all listed in
    /// order, so a full extraction keeps the last one.
    #[test]
    fn c3_reader_errors() {
        let mut raw = encode_entries(&[entry("a", b"12345")]).expect("encodes");
        raw.truncate(raw.len() - 2);
        assert!(read_entries(&gzip(&raw)).is_err(), "content past the end");
        let mut raw = Vec::new();
        raw.extend((-1_i32).to_le_bytes());
        assert!(read_entries(&gzip(&raw)).is_err(), "negative name length");
        assert!(
            read_entries(&gzip(&[3, 0])).is_err(),
            "truncated length field"
        );
        let dup = write_archive(&[entry("x", b"1"), entry("x", b"2")]).expect("writes");
        let entries = read_entries(&dup).expect("reads");
        assert_eq!(entries.last().map(|e| e.data.clone()), Some(b"2".to_vec()));
    }

    /// C4: header bytes; the output inflates with a standard gzip reader.
    #[test]
    fn c4_gzip_header() {
        let bytes = gzip(b"hello");
        assert_eq!(&bytes[..10], &[0x1F, 0x8B, 0x08, 0, 0, 0, 0, 0, 0, 0x03]);
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::MultiGzDecoder::new(&bytes[..]), &mut out)
            .expect("inflates");
        assert_eq!(out, b"hello");
    }

    fn session_save(time: i64) -> Vec<u8> {
        let xml = format!("<Gamesession savetime=\"{time}\" version=\"1.15.41.0\"></Gamesession>");
        write_archive(&[entry("gamesession.xml", xml.as_bytes())]).expect("writes")
    }

    /// F1: backup index choice.
    #[test]
    fn f1_backup_index() {
        let none = |_| false;
        assert_eq!(choose_backup_index(&[], none), 0);
        assert_eq!(choose_backup_index(&[(0, 5)], none), 1);
        assert_eq!(choose_backup_index(&[(0, 5), (1, 6)], none), 2);
        assert_eq!(
            choose_backup_index(&[(0, 5), (1, 6)], |i| i == 2),
            2,
            "nothing free"
        );
        assert_eq!(choose_backup_index(&[(1, 5)], |i| i == 2), 0, "next taken");
        assert_eq!(choose_backup_index(&[(0, 9), (1, 3), (2, 7)], none), 1);
        assert_eq!(choose_backup_index(&[(0, 3), (1, 3), (2, 7)], none), 0);

        let dir = scratch("f1");
        let save = dir.join("Сохранение.save");
        std::fs::write(&save, session_save(100)).expect("fixture");
        for (i, expected) in [(0, 0), (1, 1), (2, 2)] {
            let b = write_save_file(&save, &session_save(200 + i), WriteOptions::default())
                .expect("writes");
            assert_eq!(b, Some(backup_path(&save, expected)));
        }
        // Three backups with times 100, 200, 201: the oldest (bk0) goes.
        let b =
            write_save_file(&save, &session_save(300), WriteOptions::default()).expect("writes");
        assert_eq!(b, Some(backup_path(&save, 0)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F2: a failure before the rename leaves the save unchanged and the
    /// backup present; a leftover temporary file is removed by the next save.
    #[test]
    fn f2_atomic_write() {
        let dir = scratch("f2");
        let save = dir.join("a.save");
        let old = session_save(1);
        std::fs::write(&save, &old).expect("fixture");
        let result = write_with_hook(
            &save,
            &session_save(2),
            None,
            WriteOptions::default(),
            |_| Err(std::io::Error::other("injected")),
        );
        assert!(result.is_err());
        assert_eq!(std::fs::read(&save).expect("save"), old);
        assert!(backup_path(&save, 0).exists());
        assert!(!temp_path(&save).exists());
        std::fs::write(temp_path(&save), b"leftover").expect("leftover");
        write_save_file(&save, &session_save(3), WriteOptions { on_load: true }).expect("writes");
        assert!(!temp_path(&save).exists());
        assert!(
            !backup_path(&save, 1).exists(),
            "on-load saves skip the backup"
        );
        assert_eq!(std::fs::read(&save).expect("save"), session_save(3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F3: nothing is written outside the folder; no `temp` folder.
    #[test]
    fn f3_only_the_folder() {
        let root = scratch("f3");
        let dir = root.join("saves");
        std::fs::create_dir_all(&dir).expect("dir");
        let save = dir.join("b.save");
        write_save_file(&save, &session_save(1), WriteOptions::default()).expect("writes");
        write_save_file(&save, &session_save(2), WriteOptions::default()).expect("writes");
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .expect("dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, [".b.save.bk0", "b.save"]);
        assert_eq!(std::fs::read_dir(&root).expect("root").count(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// `net-campaign.md` §15.3: the characters go with the save and with
    /// its backups, and are deleted with it.
    #[test]
    fn the_players_characters_follow_the_save() {
        let dir = scratch("players").join(super::super::MULTIPLAYER_FOLDER);
        std::fs::create_dir_all(&dir).expect("folder");
        let save = dir.join("Trip.1.save");
        let characters = dir.join("Trip.1_CharacterData.xml");
        assert_eq!(character_data_path(&save), characters);
        let read = |p: &Path| std::fs::read(p).expect("reads");
        for n in 0..3_i64 {
            let text = format!("<CharacterData n=\"{n}\" />");
            write_multiplayer_save(
                &save,
                &session_save(n),
                text.as_bytes(),
                WriteOptions::default(),
            )
            .expect("writes");
        }
        assert_eq!(read(&characters), b"<CharacterData n=\"2\" />");
        let first = character_data_path(&backup_path(&save, 0));
        assert_eq!(first, dir.join(".Trip.1_CharacterData.xml.bk0"));
        assert_eq!(read(&first), b"<CharacterData n=\"0\" />");
        assert_eq!(read(&backup_path(&save, 1)), session_save(1));
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 6);

        super::super::delete_save(&save).expect("deletes");
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 0);
        let _ = std::fs::remove_dir_all(dir.parent().expect("parent"));
    }
}

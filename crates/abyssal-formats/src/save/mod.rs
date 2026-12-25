// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Save archives (`.save`): the container, the session header, save
//! records, save times, folders and backups.
//! Rules: `docs/specs/save-list.md` §1–§2; writing, the session model and
//! whole saves: `docs/specs/save-format.md` ([`write`], [`session`],
//! [`archive`]).
//!
//! Every read failure is reported as an error or "no root"; nothing here
//! panics on a broken file (Abyssal deviation, §5).

pub mod archive;
pub mod name;
pub mod session;
pub mod write;

use std::io::Read;
use std::path::{Path, PathBuf};

use abyssal_xml::{Document, Element, values};

/// Largest decompressed archive accepted (§2.1).
pub const MAX_INFLATED: u64 = 512 * 1024 * 1024;

/// Name of the session entry (§2.3).
pub const SESSION_ENTRY: &str = "gamesession.xml";

/// Error while reading a save archive.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The file cannot be read.
    #[error("cannot read {0}: {1}")]
    Io(PathBuf, std::io::Error),
    /// Not gzip, broken deflate data or over the size cap.
    #[error("invalid compressed data: {0}")]
    Inflate(String),
    /// A length field is out of range or the archive is truncated.
    #[error("the save file may be corrupted: {0}")]
    Corrupt(String),
    /// An entry name longer than 255 UTF-16 code units (`save-format.md` §3.2).
    #[error("entry name longer than 255 characters: {0:?}")]
    NameTooLong(String),
}

/// One file inside an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Relative path with `/` separators.
    pub name: String,
    /// The file's bytes.
    pub data: Vec<u8>,
}

/// Inflates a whole gzip stream, refusing more than [`MAX_INFLATED`] bytes.
pub fn inflate(bytes: &[u8]) -> Result<Vec<u8>, SaveError> {
    inflate_up_to(bytes, MAX_INFLATED)
}

fn inflate_up_to(bytes: &[u8], max: u64) -> Result<Vec<u8>, SaveError> {
    let mut out = Vec::with_capacity(bytes.len().saturating_mul(4));
    flate2::read::GzDecoder::new(bytes)
        .take(max + 1)
        .read_to_end(&mut out)
        .map_err(|e| SaveError::Inflate(e.to_string()))?;
    if out.len() as u64 > max {
        return Err(SaveError::Inflate(format!(
            "decompressed size above {} MiB",
            max / 1024 / 1024
        )));
    }
    Ok(out)
}

/// Walks the entries of an inflated archive (§2.2), calling `f` for each;
/// `f` returns false to stop early.
fn walk(raw: &[u8], mut f: impl FnMut(String, &[u8]) -> bool) -> Result<(), SaveError> {
    let mut pos = 0;
    let read_i32 = |pos: &mut usize| -> Result<i32, SaveError> {
        let bytes = raw
            .get(*pos..*pos + 4)
            .ok_or_else(|| SaveError::Corrupt("truncated length field".to_owned()))?;
        *pos += 4;
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    };
    while pos < raw.len() {
        let name_len = read_i32(&mut pos)?;
        if !(0..=255).contains(&name_len) {
            return Err(SaveError::Corrupt(format!("name length {name_len}")));
        }
        let name_bytes = raw
            .get(pos..pos + name_len as usize * 2)
            .ok_or_else(|| SaveError::Corrupt("truncated name".to_owned()))?;
        pos += name_bytes.len();
        let units: Vec<u16> = name_bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let name = String::from_utf16_lossy(&units).replace('\\', "/");
        let len = read_i32(&mut pos)?;
        if len < 0 || len as usize > raw.len() - pos {
            return Err(SaveError::Corrupt(format!("content length {len}")));
        }
        let data = &raw[pos..pos + len as usize];
        pos += data.len();
        if !f(name, data) {
            break;
        }
    }
    Ok(())
}

/// Reads every entry of an archive file's bytes.
pub fn read_entries(bytes: &[u8]) -> Result<Vec<Entry>, SaveError> {
    read_entries_up_to(bytes, MAX_INFLATED)
}

fn read_entries_up_to(bytes: &[u8], max: u64) -> Result<Vec<Entry>, SaveError> {
    let raw = inflate_up_to(bytes, max)?;
    let mut out = Vec::new();
    walk(&raw, |name, data| {
        out.push(Entry {
            name,
            data: data.to_vec(),
        });
        true
    })?;
    Ok(out)
}

/// The root start tag of a session document without a full parse (§2.5):
/// the first `<…>` that is not a declaration, closed with `/>`.
pub(crate) fn scan_root(data: &[u8]) -> Option<Element> {
    let mut open: Option<usize> = None;
    let mut i = 0;
    while i < data.len() {
        match data[i] {
            b'<' if open.is_some() => return None,
            b'<' => {
                if data.get(i + 1) == Some(&b'?') {
                    i += 2;
                    continue;
                }
                open = Some(i);
            }
            b'>' => {
                if let Some(start) = open {
                    let tag = String::from_utf8_lossy(&data[start..i]);
                    return match Document::parse(&format!("{tag}/>")) {
                        Ok(doc) => Some(doc.root),
                        Err(e) => {
                            tracing::error!("failed to parse a root start tag: {e}");
                            None
                        }
                    };
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The session root of an archive file's bytes (§2.5): `Ok(None)` when
/// there is no readable root.
pub fn session_root(bytes: &[u8]) -> Result<Option<Element>, SaveError> {
    let raw = inflate(bytes)?;
    let mut root = None;
    walk(&raw, |name, data| {
        if name == SESSION_ENTRY {
            root = scan_root(data);
        }
        root.is_none()
    })?;
    Ok(root)
}

/// Reads a save file and returns its session root; every failure is
/// logged and gives `None` (Abyssal, §5).
pub fn read_session_root(path: &Path) -> Option<Element> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            tracing::error!("{}", SaveError::Io(path.to_owned(), e));
            return None;
        }
    };
    match session_root(&bytes) {
        Ok(root) => root,
        Err(e) => {
            tracing::error!("{}: {e}", path.display());
            None
        }
    }
}

// ---- dates ----------------------------------------------------------------

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    // Shift the year to start in March so the leap day is last.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = (month + 9) % 12;
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Year, month, day of a day count since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Seconds of 9999-12-31 23:59:59 UTC, the largest date the original can
/// represent.
const MAX_TIME: i64 = 253_402_300_799;

/// Parses `savetime` (§2.8) into Unix seconds (UTC).
pub fn parse_save_time(value: &str) -> Option<i64> {
    let v = value.trim();
    if let Ok(n) = v.parse::<i64>() {
        return (n > 0 && n < MAX_TIME).then_some(n);
    }
    let (mut y, mut mo, mut d, mut h, mut mi, mut s) = (0, 0, 0, 0, 0, 0);
    let mut zone_minutes = 0_i64;
    for part in v.split(' ').filter(|p| !p.is_empty()) {
        if let Some(zone) = part
            .get(..3)
            .filter(|p| p.eq_ignore_ascii_case("utc"))
            .map(|_| &part[3..])
        {
            if zone.is_empty() {
                continue;
            }
            let (sign, rest) = match zone.as_bytes()[0] {
                b'+' => (1, &zone[1..]),
                b'-' => (-1, &zone[1..]),
                _ => continue,
            };
            let (hh, mm) = rest.split_once(':').unwrap_or((rest, "0"));
            if let (Ok(hh), Ok(mm)) = (hh.parse::<i64>(), mm.parse::<i64>()) {
                zone_minutes = sign * (hh * 60 + mm);
            }
            continue;
        }
        let split = part
            .find(|c: char| !(c.is_ascii_digit() || c == '-'))
            .unwrap_or(part.len());
        let (number, suffix) = part.split_at(split);
        let Ok(n) = number.parse::<i64>() else {
            continue;
        };
        match suffix.to_ascii_uppercase().as_str() {
            "Y" => y = n,
            "M" => mo = n,
            "D" => d = n,
            "HR" => h = n,
            "MIN" => mi = n,
            "SEC" => s = n,
            _ => {}
        }
    }
    // Abyssal (§2.8): out-of-range parts give no time instead of an error.
    if y <= 0
        || y > 9999
        || !(1..=12).contains(&mo)
        || d <= 0
        || d > days_in_month(y, mo)
        || !(0..24).contains(&h)
        || !(0..60).contains(&mi)
        || !(0..60).contains(&s)
    {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - zone_minutes * 60)
}

/// The display string of a save time (§2.8): local time at the given
/// current UTC offset, as `MM/dd/yyyy HH:mm:ss`.
pub fn format_save_time(unix: i64, offset_seconds: i64) -> String {
    let t = unix + offset_seconds;
    let (year, month, day) = civil_from_days(t.div_euclid(86_400));
    let secs = t.rem_euclid(86_400);
    format!(
        "{month:02}/{day:02}/{year:04} {:02}:{:02}:{:02}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

// ---- records ----------------------------------------------------------------

/// Everything the save list derives from a session root (§2.7, §2.9).
#[derive(Debug, Clone, PartialEq)]
pub struct SaveRecord {
    /// Full path.
    pub path: PathBuf,
    /// File name without its last extension.
    pub name: String,
    /// `savetime` in Unix seconds.
    pub time: Option<i64>,
    /// `submarine`.
    pub submarine: String,
    /// Package names (legacy paths first, then `selectedcontentpackagenames`).
    pub packages: Vec<String>,
    /// `accentcolor` as written.
    pub accent: Option<String>,
    /// Has an attribute named exactly `version`.
    pub compatible: bool,
    /// `ismultiplayer` is true.
    pub multiplayer: bool,
    /// `respawnmode` as written (`None` when absent).
    pub respawn_mode: String,
    /// `mapseed`, empty when absent.
    pub map_seed: String,
    /// `currentlocation` (a text key).
    pub location: String,
    /// `currentlocationnameformatindex` (−1 = none).
    pub name_format: i32,
    /// `locationtype`.
    pub location_type: String,
    /// `nextleveltype` as written (`LocationConnection` when absent).
    pub next_level: String,
}

/// The file name without its last extension.
pub fn save_name(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Splits `selectedcontentpackagenames` on `|` not preceded by `\`.
pub(crate) fn split_package_names(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut prev = None;
    for c in value.chars() {
        if c == '|' && prev != Some('\\') {
            out.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
        prev = Some(c);
    }
    out.push(current);
    out.into_iter()
        .filter(|n| !n.is_empty())
        .map(|n| n.replace("\\|", "|"))
        .collect()
}

impl SaveRecord {
    /// Builds a record from a session root.
    pub fn from_root(path: &Path, root: &Element) -> Self {
        let attr = |name: &str| root.attr(name).unwrap_or_default();
        let mut packages = Vec::new();
        for item in attr("selectedcontentpackages")
            .split('|')
            .filter(|i| !i.is_empty())
        {
            let p = Path::new(item);
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if stem.eq_ignore_ascii_case("filelist") {
                if let Some(dir) = p.parent().and_then(Path::file_name) {
                    packages.push(dir.to_string_lossy().into_owned());
                }
            } else {
                packages.push(stem);
            }
        }
        packages.extend(split_package_names(attr("selectedcontentpackagenames")));
        Self {
            path: path.to_owned(),
            name: save_name(path),
            time: root.attr("savetime").and_then(parse_save_time),
            submarine: attr("submarine").to_owned(),
            packages,
            accent: root.attr("accentcolor").map(str::to_owned),
            compatible: root.attributes.iter().any(|(n, _)| n == "version"),
            multiplayer: root
                .attr("ismultiplayer")
                .is_some_and(|v| values::parse_bool(v).unwrap_or(false)),
            respawn_mode: root
                .attr("respawnmode")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or("None")
                .to_owned(),
            map_seed: attr("mapseed").to_owned(),
            location: attr("currentlocation").to_owned(),
            name_format: root
                .attr("currentlocationnameformatindex")
                .and_then(|v| values::parse_i32(v).ok())
                .unwrap_or(-1),
            location_type: attr("locationtype").to_owned(),
            next_level: root
                .attr("nextleveltype")
                .filter(|v| !v.trim().is_empty())
                .unwrap_or("LocationConnection")
                .to_owned(),
        }
    }

    /// Reads a save file; `None` when it has no readable root.
    pub fn read(path: &Path) -> Option<Self> {
        read_session_root(path).map(|root| Self::from_root(path, &root))
    }
}

// ---- folders ----------------------------------------------------------------

fn name_matches_save(name: &str) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        name.to_lowercase().ends_with(".save")
    } else {
        name.ends_with(".save")
    }
}

/// The `.save` files directly inside `folders`, each folder sorted by file
/// name, hidden (dot) files skipped, duplicates by exact path removed
/// (§1.2, §5).
pub fn list_saves(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for folder in folders {
        let Ok(dir) = std::fs::read_dir(folder) else {
            continue;
        };
        let mut found: Vec<PathBuf> = dir
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                !name.starts_with('.') && name_matches_save(&name)
            })
            .map(|e| e.path())
            .collect();
        found.sort();
        for path in found {
            if !out.contains(&path) {
                out.push(path);
            }
        }
    }
    out
}

/// A backup of a save (§2.10).
#[derive(Debug, Clone, PartialEq)]
pub struct Backup {
    /// The backup file.
    pub path: PathBuf,
    /// `N` of `.bk<N>`.
    pub index: u32,
    /// Save time in Unix seconds (missing → 0, i.e. 1970).
    pub time: i64,
    /// `currentlocation`.
    pub location: String,
    /// `currentlocationnameformatindex`.
    pub name_format: i32,
    /// `locationtype`.
    pub location_type: String,
    /// `nextleveltype`.
    pub next_level: String,
}

/// Backup files of a save, unsorted pairs of (path, index); names whose
/// index does not parse are logged and skipped.
pub fn backup_files(save: &Path) -> Vec<(PathBuf, u32)> {
    let Some(folder) = save.parent() else {
        return Vec::new();
    };
    let prefix = format!(".{}.save.bk", save_name(save));
    let Ok(dir) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in dir.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let rest = if cfg!(any(windows, target_os = "macos")) {
            (name.to_lowercase().starts_with(&prefix.to_lowercase()))
                .then(|| name[prefix.len()..].to_owned())
        } else {
            name.strip_prefix(&prefix).map(str::to_owned)
        };
        let Some(rest) = rest else { continue };
        let digits = rest.trim();
        match digits.strip_prefix('+').unwrap_or(digits).parse::<u32>() {
            Ok(index) => out.push((entry.path(), index)),
            Err(_) => tracing::error!("invalid backup file name {name:?}"),
        }
    }
    out.sort();
    out
}

/// The readable backups of a save, newest first (§2.10, §3.10).
pub fn find_backups(save: &Path) -> Vec<Backup> {
    let mut out: Vec<Backup> = backup_files(save)
        .into_iter()
        .filter_map(|(path, index)| {
            let Some(root) = read_session_root(&path) else {
                tracing::warn!("cannot read backup {}", path.display());
                return None;
            };
            let r = SaveRecord::from_root(&path, &root);
            Some(Backup {
                path,
                index,
                time: r.time.unwrap_or(0),
                location: r.location,
                name_format: r.name_format,
                location_type: r.location_type,
                next_level: r.next_level,
            })
        })
        .collect();
    out.sort_by_key(|b| std::cmp::Reverse(b.time));
    out
}

/// Name of the folder with multiplayer saves below a save folder
/// (`save-format.md` §2.2).
pub const MULTIPLAYER_FOLDER: &str = "Multiplayer";

/// The file with the players' characters that belongs to a save or to a
/// backup of one (`net-campaign.md` §15.3).
#[must_use]
pub fn character_data_path(save: &Path) -> PathBuf {
    let name = save
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let companion = match name.rsplit_once(".save.bk") {
        Some((stem, index)) if index.parse::<u32>().is_ok() => {
            format!("{stem}_CharacterData.xml.bk{index}")
        }
        _ => format!("{}_CharacterData.xml", save_name(save)),
    };
    save.with_file_name(companion)
}

/// Deletes a save and then its backups (§3.9), with the players' characters
/// if it is a multiplayer save. Backups stay when the save itself cannot be
/// deleted.
pub fn delete_save(save: &Path) -> std::io::Result<()> {
    let backups = backup_files(save);
    std::fs::remove_file(save)?;
    let folder = save.parent().and_then(Path::file_name);
    let multiplayer = folder.is_some_and(|f| f == MULTIPLAYER_FOLDER);
    let mut rest: Vec<PathBuf> = backups.into_iter().map(|(path, _)| path).collect();
    if multiplayer {
        let characters: Vec<PathBuf> = std::iter::once(save)
            .chain(rest.iter().map(PathBuf::as_path))
            .map(character_data_path)
            .filter(|p| p.exists())
            .collect();
        rest.extend(characters);
    }
    for path in rest {
        if let Err(e) = std::fs::remove_file(&path) {
            tracing::error!("deleting save file {} failed: {e}", path.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut raw = Vec::new();
        for (name, data) in entries {
            let units: Vec<u16> = name.encode_utf16().collect();
            raw.extend((units.len() as i32).to_le_bytes());
            for u in units {
                raw.extend(u.to_le_bytes());
            }
            raw.extend((data.len() as i32).to_le_bytes());
            raw.extend(*data);
        }
        gzip(&raw)
    }

    fn gzip(raw: &[u8]) -> Vec<u8> {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(raw).expect("in-memory write");
        gz.finish().expect("in-memory gzip")
    }

    const SESSION: &[u8] = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Gamesession savetime=\"1700000000\" version=\"1.15.41.0\" submarine=\"Orca\" mapseed=\"abc\" selectedcontentpackagenames=\"Vanilla|My\\|Mod\" ismultiplayer=\"false\"><child/></Gamesession>".as_bytes();

    #[test]
    fn reads_entries_and_root() {
        let bytes = archive(&[
            ("Орка.sub", b"\x1f\x8bsub"),
            ("dir\\gamesession.xml", b""),
            ("gamesession.xml", SESSION),
        ]);
        let entries = read_entries(&bytes).expect("archive reads");
        assert_eq!(entries[0].name, "Орка.sub");
        assert_eq!(entries[1].name, "dir/gamesession.xml");
        let root = session_root(&bytes).expect("reads").expect("has root");
        assert!(root.children.is_empty());
        let r = SaveRecord::from_root(Path::new("/x/Save 1.save"), &root);
        assert_eq!(r.name, "Save 1");
        assert_eq!(r.time, Some(1_700_000_000));
        assert_eq!(r.packages, ["Vanilla", "My|Mod"]);
        assert!(r.compatible && !r.multiplayer);
        assert_eq!(r.next_level, "LocationConnection");
    }

    #[test]
    fn broken_archives() {
        let mut raw = Vec::new();
        raw.extend(256_i32.to_le_bytes());
        assert!(session_root(&gzip(&raw)).is_err());
        let mut raw = Vec::new();
        raw.extend(1_i32.to_le_bytes());
        raw.extend(b"a\0");
        raw.extend(100_i32.to_le_bytes());
        assert!(session_root(&gzip(&raw)).is_err());
        assert!(session_root(&gzip(&[1, 0])).is_err(), "truncated length");
        assert!(session_root(b"not gzip").is_err());
        assert!(
            session_root(&archive(&[]))
                .expect("empty archive")
                .is_none()
        );
    }

    #[test]
    fn root_scanner_cases() {
        let ok = |s: &str| scan_root(s.as_bytes()).is_some();
        assert!(ok("\u{feff}<?xml version=\"1.0\"?>\n<Any a=\"x &gt; y\">"));
        assert!(!ok("<!-- c --><Root a=\"1\">"));
        assert!(!ok("<Root a=\"1\"/>"));
        assert!(!ok("<Root a=\"x > y\">"));
        assert!(!ok("<<Root>"));
        let bytes = archive(&[("GameSession.xml", SESSION)]);
        assert!(
            session_root(&bytes).expect("reads").is_none(),
            "name is exact"
        );
    }

    #[test]
    fn save_times() {
        assert_eq!(parse_save_time("0"), None);
        assert_eq!(parse_save_time("-5"), None);
        assert_eq!(parse_save_time(""), None);
        assert_eq!(
            parse_save_time("2024Y 2M 29D 10HR 5MIN 7SEC"),
            Some(1_709_201_107)
        );
        assert_eq!(
            parse_save_time("2024Y 2M 29D 10HR UTC+2"),
            Some(1_709_200_800 - 7200)
        );
        assert_eq!(parse_save_time("2024Y 2M"), None, "day missing");
        assert_eq!(parse_save_time("2024Y 13M 1D"), None);
        assert_eq!(format_save_time(1_709_201_107, 0), "02/29/2024 10:05:07");
        assert_eq!(format_save_time(1_709_201_107, 3600), "02/29/2024 11:05:07");
        assert_eq!(format_save_time(0, -1), "12/31/1969 23:59:59");
    }

    #[test]
    fn legacy_package_paths() {
        let root = Document::parse(
            r#"<G selectedcontentpackages="Mods/Cool/filelist.xml|Data/ContentPackages/Vanilla 0.9.xml||" selectedcontentpackagenames="A\|"/>"#,
        )
        .expect("fixture")
        .root;
        let r = SaveRecord::from_root(Path::new("a.save"), &root);
        assert_eq!(r.packages, ["Cool", "Vanilla 0.9", "A|"]);
        assert!(!r.compatible, "no version attribute");
    }

    #[test]
    fn folders_and_backups() {
        let dir = std::env::temp_dir().join(format!("abyssal-save-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Multiplayer")).expect("temp dir");
        let bytes = archive(&[("gamesession.xml", SESSION)]);
        for name in [
            "b.save",
            "a.save",
            ".hidden.save",
            "c.SAVE",
            ".a.save.bk0",
            ".a.save.bk2",
            ".a.save.bkold",
            "Multiplayer/m.save",
        ] {
            std::fs::write(dir.join(name), &bytes).expect("write fixture");
        }
        let saves = list_saves(&[dir.clone(), dir.clone()]);
        let names: Vec<String> = saves.iter().map(|p| save_name(p)).collect();
        if cfg!(any(windows, target_os = "macos")) {
            assert_eq!(names, ["a", "b", "c"]);
        } else {
            assert_eq!(names, ["a", "b"]);
        }
        let backups = find_backups(&dir.join("a.save"));
        assert_eq!(backups.iter().map(|b| b.index).collect::<Vec<_>>().len(), 2);
        delete_save(&dir.join("a.save")).expect("delete");
        assert!(backup_files(&dir.join("a.save")).is_empty());
        assert!(dir.join(".a.save.bkold").exists(), "unparsable names stay");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

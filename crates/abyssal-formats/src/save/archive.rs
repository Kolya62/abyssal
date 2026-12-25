// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A whole save: the session model, the submarine entries and any other
//! entries, read and written losslessly.
//! Rules: `docs/specs/save-format.md` §3.3, §7, §12.1, §12.7; a save a
//! server sends: `docs/specs/net-campaign.md` §13.4.

use std::path::Path;

use super::session::{Issue, Session, SessionError};
use super::write::{WriteOptions, write_archive, write_save_file};
use super::{Entry, SESSION_ENTRY, SaveError, read_entries, read_entries_up_to};

/// Largest decompressed save accepted from a server.
const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

/// Error while loading a save.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// The container is broken.
    #[error(transparent)]
    Container(#[from] SaveError),
    /// The session document is refused.
    #[error(transparent)]
    Session(#[from] SessionError),
    /// No `gamesession.xml` entry.
    #[error("the save has no session document")]
    NoSession,
    /// The current submarine's entry is missing (§12.1: refused).
    #[error("the save has no entry for the current submarine {0:?}")]
    NoCurrentSub(String),
    /// A save from a server with something in it that is not part of one.
    #[error("the save has the unexpected entry {0:?}")]
    Foreign(String),
}

/// A submarine entry (`<name>.sub`), kept as compressed bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubEntry {
    /// Submarine name (the entry name without `.sub`).
    pub name: String,
    /// Entry name as stored.
    pub entry_name: String,
    /// The entry's bytes (a gzip-compressed submarine file), written back
    /// unchanged unless replaced (§12.7).
    pub data: Vec<u8>,
}

/// A loaded save.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveArchive {
    /// The session document.
    pub session: Session,
    /// Submarine entries: the current one first, then the other owned ones.
    pub subs: Vec<SubEntry>,
    /// Entries Abyssal does not use, in source order (§3.3, §12.7).
    pub other: Vec<Entry>,
}

fn find<'a>(entries: &'a [Entry], name: &str) -> Option<&'a Entry> {
    // Duplicates: the last one wins, as on extraction (§3.2).
    entries.iter().rev().find(|e| e.name == name).or_else(|| {
        entries
            .iter()
            .rev()
            .find(|e| e.name.eq_ignore_ascii_case(name))
    })
}

impl SaveArchive {
    /// Reads a save from the bytes of a `.save` file; returns it with the
    /// issues found (§12.1).
    pub fn read(bytes: &[u8]) -> Result<(Self, Vec<Issue>), LoadError> {
        Self::from_entries(&read_entries(bytes)?)
    }

    /// Reads a save that has come from a server. It is trusted less than a
    /// file of the player's: only a session document and submarines may be
    /// in it, and it must not unpack to an absurd size.
    pub fn read_download(bytes: &[u8]) -> Result<(Self, Vec<Issue>), LoadError> {
        let entries = read_entries_up_to(bytes, MAX_DOWNLOAD)?;
        let known = |name: &str| {
            name == SESSION_ENTRY || (name.ends_with(".sub") && !name.contains(['/', ':']))
        };
        match entries.iter().find(|e| !known(&e.name)) {
            Some(e) => Err(LoadError::Foreign(e.name.clone())),
            None => Self::from_entries(&entries),
        }
    }

    fn from_entries(entries: &[Entry]) -> Result<(Self, Vec<Issue>), LoadError> {
        let session_entry = find(entries, SESSION_ENTRY).ok_or(LoadError::NoSession)?;
        let (mut session, mut issues) = Session::parse(&session_entry.data)?;
        let mut used = vec![session_entry.name.clone()];
        let mut subs = Vec::new();
        if !session.submarine.is_empty() {
            let name = format!("{}.sub", session.submarine);
            let e = find(entries, &name)
                .ok_or_else(|| LoadError::NoCurrentSub(session.submarine.clone()))?;
            used.push(e.name.clone());
            subs.push(SubEntry {
                name: session.submarine.clone(),
                entry_name: e.name.clone(),
                data: e.data.clone(),
            });
        }
        let mut kept = Vec::new();
        for owned in std::mem::take(&mut session.owned_submarines) {
            if subs.iter().any(|s| s.name == owned.name) {
                kept.push(owned);
                continue;
            }
            match find(entries, &format!("{}.sub", owned.name)) {
                Some(e) => {
                    used.push(e.name.clone());
                    subs.push(SubEntry {
                        name: owned.name.clone(),
                        entry_name: e.name.clone(),
                        data: e.data.clone(),
                    });
                    kept.push(owned);
                }
                None => {
                    let message = format!(
                        "could not find the submarine {:?}; removing it from owned submarines",
                        owned.name
                    );
                    tracing::error!("save: {message}");
                    issues.push(Issue {
                        level: super::session::Level::Error,
                        path: "ownedsubmarines".to_owned(),
                        message,
                    });
                }
            }
        }
        session.owned_submarines = kept;
        // Unknown entries in source order; for duplicates only the last.
        let mut other: Vec<Entry> = Vec::new();
        for e in entries {
            if used.contains(&e.name) {
                continue;
            }
            other.retain(|o| o.name != e.name);
            other.push(e.clone());
        }
        Ok((
            Self {
                session,
                subs,
                other,
            },
            issues,
        ))
    }

    /// Reads a save file.
    pub fn read_file(path: &Path) -> Result<(Self, Vec<Issue>), LoadError> {
        let bytes = std::fs::read(path).map_err(|e| SaveError::Io(path.to_owned(), e))?;
        Self::read(&bytes)
    }

    /// The entries in the order Abyssal writes them (§12.7): submarines
    /// (current first, then owned in list order), the session, then unknown
    /// entries; an unknown entry named like one of those is replaced.
    pub fn entries(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = Vec::new();
        let mut push = |name: &str, data: Vec<u8>| {
            if !out.iter().any(|e| e.name == name) {
                out.push(Entry {
                    name: name.to_owned(),
                    data,
                });
            }
        };
        let order = std::iter::once(self.session.submarine.as_str()).chain(
            self.session
                .owned_submarines
                .iter()
                .map(|o| o.name.as_str()),
        );
        for name in order {
            if let Some(s) = self.subs.iter().find(|s| s.name == name) {
                push(&s.entry_name, s.data.clone());
            }
        }
        push(SESSION_ENTRY, self.session.to_bytes());
        let written: Vec<String> = out.iter().map(|e| e.name.clone()).collect();
        for e in &self.other {
            if !written.iter().any(|w| w.eq_ignore_ascii_case(&e.name)) {
                out.push(e.clone());
            }
        }
        out
    }

    /// The bytes of the `.save` file.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        write_archive(&self.entries())
    }

    /// Writes the save to `path` with backup and atomic replace (§8.3,
    /// §12.9); returns the backup made, if any.
    pub fn write_file(
        &self,
        path: &Path,
        options: WriteOptions,
    ) -> Result<Option<std::path::PathBuf>, SaveError> {
        write_save_file(path, &self.to_bytes()?, options)
    }
}

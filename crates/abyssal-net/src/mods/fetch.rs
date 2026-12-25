// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Getting the missing mods from the server, one after the other.
//!
//! Rules: `docs/specs/net-mods.md` §4, §6.

use std::path::PathBuf;
use std::thread::JoinHandle;

use abyssal_content::ContentPackage;

use super::ModError;
use super::archive::Unpacked;
use super::compare::Comparison;
use super::shelf::Shelf;
use crate::client_session::ClientSession;
use crate::files::{FileKind, FileNews};
use crate::structs::ServerContentPackage;
use crate::transport::Datagram;

/// Seconds until a request nobody answers is repeated: the server may still be packing.
const RETRY: f64 = 2.0;
/// How often a transfer of the same mod may break off.
const MAX_FAILURES: u32 = 5;

/// How far a mod is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// Its turn has not come.
    Waiting,
    /// It is coming: bytes here, and all.
    Coming(usize, usize),
    /// It is here.
    Here,
}

type Confirmed = Result<Vec<(usize, ContentPackage)>, (String, ModError)>;

/// The download of everything a comparison lacks.
#[derive(Debug)]
pub struct Fetch {
    shelf: Shelf,
    install_root: PathBuf,
    /// The mods by their numbers in the server's list.
    wanted: Vec<(usize, ServerContentPackage)>,
    /// How many are here.
    here: usize,
    asked: Option<f64>,
    failures: u32,
    arrived: Option<PathBuf>,
    unpacking: Option<JoinHandle<Result<Unpacked, ModError>>>,
    confirming: Option<JoinHandle<Confirmed>>,
    /// The mods in which there was code, which has been left out.
    pub code: Vec<String>,
}

impl Fetch {
    /// Prepares to get what `comparison` lacks.
    #[must_use]
    pub fn new(comparison: &Comparison, shelf: Shelf, install_root: PathBuf) -> Self {
        let numbers = comparison.missing_numbers().into_iter();
        Self {
            shelf,
            install_root,
            wanted: numbers.map(|i| (i, comparison.told(i).clone())).collect(),
            here: 0,
            asked: None,
            failures: 0,
            arrived: None,
            unpacking: None,
            confirming: None,
            code: Vec::new(),
        }
    }

    /// The mods and how far they are. `download` is the running transfer: what is here and all.
    #[must_use]
    pub fn rows(&self, download: Option<(usize, usize)>) -> Vec<(String, Row)> {
        let row = |k: usize| match k.cmp(&self.here) {
            std::cmp::Ordering::Less => Row::Here,
            std::cmp::Ordering::Equal if self.arrived.is_some() || self.unpacking.is_some() => {
                Row::Here
            }
            std::cmp::Ordering::Equal => {
                let (here, all) = download.unwrap_or_default();
                Row::Coming(here, all)
            }
            std::cmp::Ordering::Greater => Row::Waiting,
        };
        let names = self.wanted.iter().map(|(_, p)| p.name.clone());
        names.enumerate().map(|(k, n)| (n, row(k))).collect()
    }

    /// Passes on what the session says about a file.
    pub fn take(&mut self, news: FileNews, now: f64) {
        match news {
            FileNews::Stored {
                kind: FileKind::Mod,
                path,
                ..
            } => self.arrived = Some(path),
            FileNews::Failed { name } => {
                tracing::warn!("{name:?} does not come");
                self.failures += 1;
                self.asked = Some(now);
            }
            other => tracing::debug!("not a mod: {other:?}"),
        }
    }

    /// Goes on. Returns once when all are here and are the right ones, or with the name of the one
    /// that is not, and why.
    pub fn update<S: Datagram>(
        &mut self,
        session: &mut ClientSession<S>,
        comparison: &mut Comparison,
        now: f64,
    ) -> Option<Result<(), (String, ModError)>> {
        if let Some(job) = self.unpacking.take_if(|j| j.is_finished()) {
            let name = self.wanted[self.here].1.name.clone();
            match job.join().unwrap_or(Err(ModError::Stopped)) {
                Ok(done) => {
                    if !done.code.is_empty() {
                        self.code.push(name);
                    }
                    self.here += 1;
                    self.asked = None;
                    self.failures = 0;
                }
                Err(e) => return Some(Err((name, e))),
            }
        }
        if let Some(job) = self.confirming.take_if(|j| j.is_finished()) {
            let crashed = |_| Err((String::new(), ModError::Stopped));
            let found = match job.join().unwrap_or_else(crashed) {
                Ok(found) => found,
                Err(e) => return Some(Err(e)),
            };
            for (i, package) in found {
                comparison.add(i, package);
            }
            return Some(Ok(()));
        }
        if self.unpacking.is_some() || self.confirming.is_some() {
            return None;
        }
        let Some((_, next)) = self.wanted.get(self.here).cloned() else {
            return self.confirm(comparison).map(Err);
        };
        if let Some(path) = self.arrived.take() {
            return self.unpack(next, path).map(Err);
        }
        if self.failures >= MAX_FAILURES {
            let e = ModError::Broken("the transfer breaks off again and again".to_owned());
            return Some(Err((next.name, e)));
        }
        let due = self.asked.is_none_or(|at| now - at >= RETRY);
        if due && session.download().is_none() {
            self.asked = Some(now);
            session.request_mod(&next, self.shelf.folder());
        }
        None
    }

    fn unpack(
        &mut self,
        package: ServerContentPackage,
        path: PathBuf,
    ) -> Option<(String, ModError)> {
        let (shelf, name) = (self.shelf.clone(), package.name.clone());
        let job = move || {
            let done = shelf.unpack(&package, &path);
            if let Err(e) = std::fs::remove_file(&path) {
                tracing::warn!("{}: {e}", path.display());
            }
            done
        };
        let thread = std::thread::Builder::new().name("mod".to_owned());
        match thread.spawn(job) {
            Ok(job) => {
                self.unpacking = Some(job);
                None
            }
            Err(e) => Some((name, ModError::Io(self.shelf.folder().to_path_buf(), e))),
        }
    }

    /// Checks all of them, now that each can find the files of the others.
    fn confirm(&mut self, comparison: &Comparison) -> Option<(String, ModError)> {
        let (shelf, root) = (self.shelf.clone(), self.install_root.clone());
        let (wanted, mut all) = (self.wanted.clone(), comparison.packages.clone());
        let job = move || {
            let fail = |p: &ServerContentPackage, e| (p.name.clone(), e);
            for (_, p) in &wanted {
                all.push(shelf.read(p).map_err(|e| fail(p, e))?);
            }
            let confirm = |(i, p): &(usize, ServerContentPackage)| {
                let found = shelf.confirm(p, &all, &root).map_err(|e| fail(p, e))?;
                Ok((*i, found))
            };
            wanted.iter().map(confirm).collect()
        };
        let thread = std::thread::Builder::new().name("mods".to_owned());
        match thread.spawn(job) {
            Ok(job) => {
                self.confirming = Some(job);
                None
            }
            Err(e) => Some((
                String::new(),
                ModError::Io(self.shelf.folder().to_path_buf(), e),
            )),
        }
    }
}

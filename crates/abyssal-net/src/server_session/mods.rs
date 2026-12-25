// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server's mods for clients that lack them.
//!
//! Rules: `docs/specs/net-mods.md` §2, §8.

use std::collections::HashMap;
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use abyssal_content::Md5Hash;

use super::*;
use crate::mods::archive::{LIMITS, pack};
use crate::mods::{ModError, Offer};

type Packing = JoinHandle<Result<u64, ModError>>;

/// What has become of a mod somebody has asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Packed {
    /// Its turn comes, or it is being packed.
    Waiting,
    /// It is ready and has so many bytes.
    Ready(usize),
    /// It cannot be sent.
    Never,
}

/// The mods the server sends. They are packed when somebody asks for them for the first time.
#[derive(Debug, Default)]
pub(super) struct ModDesk {
    offer: Offer,
    /// By the number in the offer.
    asked: HashMap<usize, Packed>,
    packing: Option<(usize, Packing)>,
    stop: Arc<AtomicBool>,
}

impl Drop for ModDesk {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some((_, job)) = self.packing.take() {
            let _ = job.join();
        }
        if !self.asked.is_empty()
            && let Err(e) = std::fs::remove_dir_all(&self.offer.folder)
        {
            tracing::warn!("{}: {e}", self.offer.folder.display());
        }
    }
}

impl<S: Datagram> ServerSession<S> {
    /// Gives the session the mods it may send. Without this it sends none.
    pub fn offer_mods(&mut self, offer: Offer) {
        self.mods = ModDesk {
            offer,
            asked: HashMap::new(),
            packing: None,
            stop: Arc::default(),
        };
        self.mods_allowed();
    }

    /// Tells those who join whether they can get mods here.
    pub(super) fn mods_allowed(&mut self) {
        let on = self.settings.on(Setting::AllowModDownloads);
        self.peer.config_mut().allow_mod_downloads = on;
    }

    /// A client wants the mod with this hash. It repeats that until something comes.
    pub(super) fn mod_wanted(&mut self, k: usize, hash: &str) {
        if !self.settings.on(Setting::AllowModDownloads) {
            return;
        }
        let same = |h: &Md5Hash| h.to_hex().eq_ignore_ascii_case(hash.trim());
        let offered = &self.mods.offer.mods;
        let Some(i) = offered.iter().position(|m| same(&m.hash)) else {
            tracing::debug!("a request for a mod that is not sent: {hash}");
            return;
        };
        let (client, to) = (self.clients[k].id, self.clients[k].name.clone());
        let (name, file_name) = (offered[i].name.clone(), offered[i].file_name.clone());
        match self.mods.asked.get(&i) {
            None => {
                self.mods.asked.insert(i, Packed::Waiting);
                self.log(&format!("Packing the mod {name} for {to}."));
            }
            Some(Packed::Waiting | Packed::Never) => {}
            Some(&Packed::Ready(size)) => {
                if self.files.sends(client, FileKind::Mod, &file_name) {
                    return;
                }
                let path = self.packed_path(i);
                match File::open(&path) {
                    Ok(file) => {
                        if self
                            .files
                            .start_file(client, FileKind::Mod, &file_name, file, size)
                        {
                            let mb = size as f64 / 1e6;
                            self.log(&format!("Sending the mod {name} ({mb:.1} MB) to {to}."));
                        }
                    }
                    Err(e) => tracing::error!("{}: {e}", path.display()),
                }
            }
        }
    }

    fn packed_path(&self, i: usize) -> std::path::PathBuf {
        self.mods.offer.folder.join(format!("{i}.gz"))
    }

    /// Packs what has been asked for, one after the other.
    pub(super) fn step_mods(&mut self) {
        if let Some((i, job)) = self.mods.packing.take_if(|(_, j)| j.is_finished()) {
            let done = job.join().unwrap_or(Err(ModError::Stopped));
            let name = self.mods.offer.mods[i].name.clone();
            let state = match done {
                Ok(size) => usize::try_from(size).map_or(Packed::Never, Packed::Ready),
                Err(e) => {
                    self.log(&format!("The mod {name} cannot be sent: {e}"));
                    let _ = std::fs::remove_file(self.packed_path(i));
                    Packed::Never
                }
            };
            self.mods.asked.insert(i, state);
        }
        if self.mods.packing.is_some() {
            return;
        }
        let waiting = |(i, state): (&usize, &Packed)| (*state == Packed::Waiting).then_some(*i);
        let Some(i) = self.mods.asked.iter().filter_map(waiting).min() else {
            return;
        };
        let (from, to) = (self.mods.offer.mods[i].folder.clone(), self.packed_path(i));
        let stop = Arc::clone(&self.mods.stop);
        let job = move || {
            if let Some(folder) = to.parent() {
                std::fs::create_dir_all(folder)
                    .map_err(|e| ModError::Io(folder.to_path_buf(), e))?;
            }
            pack(&from, &to, LIMITS, &stop)
        };
        let thread = std::thread::Builder::new().name("packing".to_owned());
        match thread.spawn(job) {
            Ok(job) => self.mods.packing = Some((i, job)),
            Err(e) => tracing::error!("no thread for packing: {e}"),
        }
    }
}

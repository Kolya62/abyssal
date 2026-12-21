// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The save writer: encoding, compression, backup and the atomic replace of
//! a captured save run on a `save-writer` thread, one write at a time, in
//! order.
//!
//! Rules: `docs/adr/0021-round-flow-state-machine.md` §7 (part 2),
//! `docs/specs/save-format.md` §8.3–§8.5, §12.9.

use std::collections::VecDeque;
use std::path::PathBuf;

use super::JobMode;

/// A captured save, ready to be written. The payload does the encoding and
/// the file work on the writer thread.
pub struct SaveRequest {
    /// The save path *P*.
    pub path: PathBuf,
    /// An on-load save (no backup, `save-format.md` §8.1 trigger 1).
    pub on_load: bool,
    /// Writes the save to `path`.
    pub payload: Box<dyn SavePayload>,
}

impl std::fmt::Debug for SaveRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveRequest")
            .field("path", &self.path)
            .field("on_load", &self.on_load)
            .finish_non_exhaustive()
    }
}

/// The part of a save that is encoded and written on the writer thread.
pub trait SavePayload: Send {
    /// Encodes and writes the save; returns the backup made, if any.
    fn write(
        self: Box<Self>,
        path: &std::path::Path,
        on_load: bool,
    ) -> Result<Option<PathBuf>, String>;
}

/// The outcome of one write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteOutcome {
    /// The save path.
    pub path: PathBuf,
    /// The backup made, or the error (`save-format.md` §8.5: a console
    /// error, the flow continues).
    pub result: Result<Option<PathBuf>, String>,
}

/// A write in progress: the save path and its thread.
type Writing = (
    PathBuf,
    std::thread::JoinHandle<Result<Option<PathBuf>, String>>,
);

/// Writes saves in order, at most one at a time.
pub struct SaveWriter {
    mode: JobMode,
    queue: VecDeque<SaveRequest>,
    current: Option<Writing>,
    done: Vec<WriteOutcome>,
}

impl std::fmt::Debug for SaveWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SaveWriter")
            .field("queued", &self.queue.len())
            .field("writing", &self.current.as_ref().map(|c| &c.0))
            .finish()
    }
}

fn log(outcome: &WriteOutcome) {
    match &outcome.result {
        Ok(backup) => tracing::info!(
            "saved {} (backup {:?})",
            outcome.path.display(),
            backup.as_ref().map(|b| b.display().to_string())
        ),
        Err(e) => tracing::error!("saving {} failed: {e}", outcome.path.display()),
    }
}

impl SaveWriter {
    /// An idle writer.
    pub fn new(mode: JobMode) -> Self {
        Self {
            mode,
            queue: VecDeque::new(),
            current: None,
            done: Vec::new(),
        }
    }

    /// Queues a save; it starts once the earlier ones are written.
    pub fn submit(&mut self, request: SaveRequest) {
        self.queue.push_back(request);
        self.pump();
    }

    /// A save is queued or being written.
    pub fn busy(&mut self) -> bool {
        self.pump();
        self.current.is_some() || !self.queue.is_empty()
    }

    /// Writes finished since the last call, in order.
    pub fn take_finished(&mut self) -> Vec<WriteOutcome> {
        self.pump();
        std::mem::take(&mut self.done)
    }

    /// Waits until every queued save is written.
    pub fn wait(&mut self) {
        loop {
            if let Some((path, handle)) = self.current.take() {
                let result = handle
                    .join()
                    .unwrap_or_else(|_| Err("the save writer panicked".to_owned()));
                let outcome = WriteOutcome { path, result };
                log(&outcome);
                self.done.push(outcome);
            }
            if self.queue.is_empty() {
                return;
            }
            self.start_next();
        }
    }

    fn pump(&mut self) {
        loop {
            if let Some((_, handle)) = &self.current {
                if !handle.is_finished() {
                    return;
                }
                if let Some((path, handle)) = self.current.take() {
                    let result = handle
                        .join()
                        .unwrap_or_else(|_| Err("the save writer panicked".to_owned()));
                    let outcome = WriteOutcome { path, result };
                    log(&outcome);
                    self.done.push(outcome);
                }
            }
            if self.queue.is_empty() {
                return;
            }
            self.start_next();
        }
    }

    fn start_next(&mut self) {
        let Some(request) = self.queue.pop_front() else {
            return;
        };
        let SaveRequest {
            path,
            on_load,
            payload,
        } = request;
        match self.mode {
            JobMode::Inline => {
                let result = payload.write(&path, on_load);
                let outcome = WriteOutcome { path, result };
                log(&outcome);
                self.done.push(outcome);
            }
            JobMode::Thread => {
                let p = path.clone();
                let spawned = std::thread::Builder::new()
                    .name("save-writer".into())
                    .spawn(move || payload.write(&p, on_load));
                match spawned {
                    Ok(h) => self.current = Some((path, h)),
                    Err(e) => {
                        let outcome = WriteOutcome {
                            path,
                            result: Err(format!("cannot start the save writer: {e}")),
                        };
                        log(&outcome);
                        self.done.push(outcome);
                    }
                }
            }
        }
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Files on their way from the server to a client that lacks them.
//!
//! Rules: `docs/specs/net-files.md`.
//!
//! The server's owner supplies the bytes, the client's owner gets them once they are complete. Mods
//! are too large for the memory: they are read from a file and written into one.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::sync::Arc;

use crate::bitstream::{BitReader, BitWriter};
use crate::error::{NetError, NetResult};
use ends::{Sink, Source};

mod ends;

/// The bytes of a file in one message.
pub const CHUNK: usize = 1000;
/// Transfers of a server at once, and to one client.
const MAX_TRANSFERS: [usize; 2] = [16, 6];
/// Packets of one transfer in one step at most.
const MAX_RATE: f32 = 10.0;
/// How much the rate grows with every packet that went out.
const RATE_GROWTH: f32 = 0.05;
/// Seconds between two steps.
const STEP: f64 = 1.0 / 60.0;
/// Seconds between two announcements of a file.
const ANNOUNCE: f64 = 0.1;
/// Seconds to wait for the other side when everything is under way, or something is lost.
const PATIENCE: f64 = 1.0;
/// Chunks a client may have seen past the first missing one before that is sent again.
const MAX_AHEAD: usize = 10;
/// Seconds between two unreliable answers of a client.
const ANSWER: f64 = 1.0;
/// Chunks a client keeps that came too early.
const MAX_EARLY: usize = 50;
/// Seconds for which late data of a finished transfer is no error.
const AFTERGLOW: f64 = 5.0;
/// The largest file.
const MAX_SIZE: usize = 50 * 1024 * 1024;
/// The largest packed mod.
const MAX_MOD: usize = 500 * 1024 * 1024;

/// What a file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// A submarine.
    Submarine = 0,
    /// The save of the campaign.
    CampaignSave = 1,
    /// A packed mod.
    Mod = 2,
}

impl FileKind {
    fn from_u8(n: u8) -> NetResult<Self> {
        match n {
            0 => Ok(Self::Submarine),
            1 => Ok(Self::CampaignSave),
            2 => Ok(Self::Mod),
            n => Err(NetError::Malformed(format!("no file type {n}"))),
        }
    }
}

mod message {
    pub const INITIATE: u8 = 1;
    pub const DATA: u8 = 2;
    pub const SAME_MACHINE: u8 = 3;
    pub const CANCEL: u8 = 4;
}

/// What a client asks for or answers (`FileRequest`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRequest {
    /// It wants a file; a save has neither name nor hash.
    Want {
        /// What it is.
        kind: FileKind,
        /// Its name and hash.
        what: Option<(String, String)>,
    },
    /// It has everything before `expects`, and has seen the chunk at `seen`.
    Progress {
        /// The transfer.
        id: u8,
        /// The first missing byte.
        expects: usize,
        /// The last chunk that came.
        seen: usize,
    },
    /// It does not want the file any more.
    Cancel {
        /// The transfer.
        id: u8,
    },
}

fn offset(w: &mut BitWriter, n: usize) {
    w.write_i32(i32::try_from(n).unwrap_or(i32::MAX));
}

fn read_offset(r: &mut BitReader) -> NetResult<usize> {
    let n = r.read_i32()?;
    usize::try_from(n).map_err(|_| NetError::Malformed(format!("a file offset of {n}")))
}

impl FileRequest {
    /// Writes the request.
    pub fn write(&self, w: &mut BitWriter) {
        match self {
            Self::Want { kind, what } => {
                w.write_byte(message::INITIATE);
                w.write_byte(*kind as u8);
                if let Some((name, hash)) = what {
                    w.write_string(name);
                    w.write_string(hash);
                }
            }
            Self::Progress { id, expects, seen } => {
                w.write_byte(message::DATA);
                w.write_byte(*id);
                offset(w, *expects);
                offset(w, *seen);
            }
            Self::Cancel { id } => {
                w.write_byte(message::CANCEL);
                w.write_byte(*id);
            }
        }
    }

    /// Reads a request.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(match r.read_byte()? {
            message::INITIATE => {
                let kind = FileKind::from_u8(r.read_byte()?)?;
                let what = if kind == FileKind::CampaignSave {
                    None
                } else {
                    Some((r.read_string()?, r.read_string()?))
                };
                Self::Want { kind, what }
            }
            message::DATA => Self::Progress {
                id: r.read_byte()?,
                expects: read_offset(r)?,
                seen: read_offset(r)?,
            },
            message::CANCEL => Self::Cancel { id: r.read_byte()? },
            n => return Err(NetError::Malformed(format!("no file request {n}"))),
        })
    }
}

/// What a server says about a file (`FileTransfer`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileMessage {
    /// A file is about to come.
    Announce {
        /// The transfer.
        id: u8,
        /// What it is.
        kind: FileKind,
        /// Its size.
        size: usize,
        /// Its name on the server.
        name: String,
    },
    /// A part of it.
    Data {
        /// The transfer.
        id: u8,
        /// Where the part belongs.
        offset: usize,
        /// The part.
        bytes: Vec<u8>,
    },
    /// Server and client share a disk: this is where the file is.
    SameMachine {
        /// The transfer.
        id: u8,
        /// What it is.
        kind: FileKind,
        /// The path.
        path: String,
    },
    /// The server has given up.
    Cancel {
        /// The transfer.
        id: u8,
    },
}

impl FileMessage {
    /// Writes the message.
    pub fn write(&self, w: &mut BitWriter) {
        match self {
            Self::Announce {
                id,
                kind,
                size,
                name,
            } => {
                w.write_byte(message::INITIATE);
                w.write_byte(*id);
                w.write_byte(*kind as u8);
                offset(w, *size);
                w.write_string(name);
            }
            Self::Data {
                id,
                offset: at,
                bytes,
            } => {
                w.write_byte(message::DATA);
                w.write_byte(*id);
                offset(w, *at);
                w.write_u16(u16::try_from(bytes.len()).unwrap_or(u16::MAX));
                w.write_bytes(bytes);
            }
            Self::SameMachine { id, kind, path } => {
                w.write_byte(message::SAME_MACHINE);
                w.write_byte(*id);
                w.write_byte(*kind as u8);
                w.write_string(path);
            }
            Self::Cancel { id } => {
                w.write_byte(message::CANCEL);
                w.write_byte(*id);
            }
        }
    }

    /// Reads a message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(match r.read_byte()? {
            message::INITIATE => Self::Announce {
                id: r.read_byte()?,
                kind: FileKind::from_u8(r.read_byte()?)?,
                size: read_offset(r)?,
                name: r.read_string()?,
            },
            message::DATA => {
                let (id, offset) = (r.read_byte()?, read_offset(r)?);
                let size = usize::from(r.read_u16()?);
                Self::Data {
                    id,
                    offset,
                    bytes: r.read_bytes(size)?,
                }
            }
            message::SAME_MACHINE => Self::SameMachine {
                id: r.read_byte()?,
                kind: FileKind::from_u8(r.read_byte()?)?,
                path: r.read_string()?,
            },
            message::CANCEL => Self::Cancel { id: r.read_byte()? },
            n => return Err(NetError::Malformed(format!("no file message {n}"))),
        })
    }
}

#[derive(Debug)]
struct Outgoing {
    client: u8,
    id: u8,
    kind: FileKind,
    name: String,
    data: Source,
    /// The client has answered.
    acknowledged: bool,
    /// The next byte to send.
    at: usize,
    /// The client has everything before this.
    known: usize,
    wait_until: f64,
    rate: f32,
}

impl Outgoing {
    /// Something is slow or lost: wait, and go on more slowly.
    fn wait(&mut self, now: f64, seconds: f64) {
        self.wait_until = now + seconds;
        self.rate = (self.rate / 4.0).max(1.0);
    }
}

/// The server's side.
#[derive(Debug, Default)]
pub struct FileSender {
    transfers: Vec<Outgoing>,
    /// Transfers the clients have to be told are over.
    stopped: Vec<(u8, u8)>,
    next_step: f64,
}

impl FileSender {
    /// Begins to send a file; false if there is too much going on already or this client is
    /// getting it.
    pub fn start(&mut self, client: u8, kind: FileKind, name: &str, data: Arc<[u8]>) -> bool {
        self.begin(client, kind, name, Source::Memory(data))
    }

    /// The same with an open file of `size` bytes, which is read piece by piece.
    pub fn start_file(
        &mut self,
        client: u8,
        kind: FileKind,
        name: &str,
        file: File,
        size: usize,
    ) -> bool {
        self.begin(client, kind, name, Source::Disk(file, size))
    }

    fn begin(&mut self, client: u8, kind: FileKind, name: &str, data: Source) -> bool {
        let mine = || self.transfers.iter().filter(|t| t.client == client);
        if self.transfers.len() >= MAX_TRANSFERS[0]
            || mine().count() >= MAX_TRANSFERS[1]
            || mine().any(|t| t.kind == kind && t.name == name)
        {
            return false;
        }
        // Nor the number of one the client does not know yet to be over.
        let free = |id: &u8| mine().all(|t| t.id != *id) && !self.stopped.contains(&(client, *id));
        let Some(id) = (1..=u8::MAX).find(free) else {
            return false;
        };
        self.transfers.push(Outgoing {
            client,
            id,
            kind,
            name: name.to_owned(),
            data,
            acknowledged: false,
            at: 0,
            known: 0,
            wait_until: 0.0,
            rate: 1.0,
        });
        true
    }

    /// How many files are on their way.
    #[must_use]
    pub fn count(&self) -> usize {
        self.transfers.len()
    }

    /// Whether a client is getting this file.
    #[must_use]
    pub fn sends(&self, client: u8, kind: FileKind, name: &str) -> bool {
        { self.transfers.iter() }.any(|t| t.client == client && t.kind == kind && t.name == name)
    }

    /// Whether anything is being sent to a client.
    #[must_use]
    pub fn busy_with(&self, client: u8) -> bool {
        self.transfers.iter().any(|t| t.client == client)
    }

    /// Stops sending files of a kind: there is nothing in them any more.
    pub fn stop(&mut self, kind: FileKind) {
        self.stopped.extend(
            self.transfers
                .iter()
                .filter(|t| t.kind == kind)
                .map(|t| (t.client, t.id)),
        );
        self.transfers.retain(|t| t.kind != kind);
    }

    /// A client is gone.
    pub fn forget(&mut self, client: u8) {
        self.transfers.retain(|t| t.client != client);
    }

    /// The client has given up a transfer.
    pub fn cancel(&mut self, client: u8, id: u8) {
        self.transfers.retain(|t| (t.client, t.id) != (client, id));
    }

    /// The client has said how far it is.
    pub fn progress(&mut self, client: u8, id: u8, expects: usize, seen: usize, now: f64) {
        let Some(k) = { self.transfers.iter() }.position(|t| (t.client, t.id) == (client, id))
        else {
            return;
        };
        let t = &mut self.transfers[k];
        t.acknowledged = true;
        let seen = seen.min(t.at);
        t.known = t.known.max(expects.min(t.data.len()));
        if t.known >= t.data.len() {
            self.transfers.remove(k);
            return;
        }
        if t.at < t.known {
            t.at = t.known;
            t.wait_until = now;
        }
        if seen.saturating_sub(t.known) >= CHUNK * MAX_AHEAD || t.at >= t.data.len() {
            t.at = t.known;
            t.wait(now, PATIENCE);
        }
    }

    /// Sends what is due.
    pub fn update(&mut self, now: f64, send: &mut dyn FnMut(u8, &FileMessage)) {
        if now < self.next_step {
            return;
        }
        self.next_step = now + STEP;
        for (client, id) in self.stopped.drain(..) {
            send(client, &FileMessage::Cancel { id });
        }
        let mut lost = Vec::new();
        for t in &mut self.transfers {
            if now < t.wait_until {
                continue;
            }
            if !t.acknowledged {
                let announcement = FileMessage::Announce {
                    id: t.id,
                    kind: t.kind,
                    size: t.data.len(),
                    name: t.name.clone(),
                };
                send(t.client, &announcement);
                t.wait(now, ANNOUNCE);
                continue;
            }
            for _ in 0..t.rate as usize {
                let end = (t.at + CHUNK).min(t.data.len());
                let bytes = match t.data.part(t.at, end) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        tracing::error!("\"{}\" cannot be read any more: {e}", t.name);
                        lost.push((t.client, t.id));
                        break;
                    }
                };
                let part = FileMessage::Data {
                    id: t.id,
                    offset: t.at,
                    bytes,
                };
                send(t.client, &part);
                t.at = end;
                t.rate = (t.rate + RATE_GROWTH).min(MAX_RATE);
                if t.at >= t.data.len() {
                    // From the first missing one again, unless the client says that it has all.
                    t.at = t.known;
                    t.wait(now, PATIENCE);
                    break;
                }
            }
        }
        self.transfers.retain(|t| !lost.contains(&(t.client, t.id)));
        self.stopped.extend(lost);
    }
}

#[derive(Debug)]
struct Incoming {
    id: u8,
    kind: FileKind,
    name: String,
    size: usize,
    data: Sink,
    seen: usize,
    early: BTreeMap<usize, Vec<u8>>,
    answered: f64,
}

/// What has become of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileNews {
    /// It is complete.
    Received {
        /// What it is.
        kind: FileKind,
        /// Its name on the server: not to be trusted.
        name: String,
        /// Its content.
        data: Vec<u8>,
    },
    /// It is complete and has been stored in the folder for such files.
    Stored {
        /// What it is.
        kind: FileKind,
        /// Its name on the server: not to be trusted.
        name: String,
        /// Where.
        path: PathBuf,
    },
    /// It is on this machine's disk already.
    Here {
        /// What it is.
        kind: FileKind,
        /// Where, as the server says.
        path: String,
    },
    /// It will not come.
    Failed {
        /// Its name on the server: not to be trusted.
        name: String,
    },
}

/// An answer to the server, and whether it has to arrive.
pub type Answer = (FileRequest, bool);

/// The client's side.
#[derive(Debug, Default)]
pub struct FileReceiver {
    transfers: Vec<Incoming>,
    finished: Vec<(u8, f64)>,
    /// Where mods go; without it none are taken.
    mods: Option<PathBuf>,
    /// This is no time for a campaign's save.
    pub refuse_saves: bool,
}

impl Drop for FileReceiver {
    fn drop(&mut self) {
        for transfer in self.transfers.drain(..) {
            transfer.data.discard();
        }
    }
}

impl FileReceiver {
    /// Takes mods and stores them in a folder, or takes none any more.
    pub fn store_mods_in(&mut self, folder: Option<PathBuf>) {
        self.mods = folder;
    }

    /// The transfer that is shown: its name, what has come and the size (bytes).
    #[must_use]
    pub fn current(&self) -> Option<(&str, usize, usize)> {
        let t = self.transfers.first()?;
        Some((&t.name, t.data.len(), t.size))
    }

    /// The player does not want the shown file any more.
    pub fn cancel(&mut self) -> Option<FileRequest> {
        if self.transfers.is_empty() {
            return None;
        }
        let transfer = self.transfers.remove(0);
        transfer.data.discard();
        Some(FileRequest::Cancel { id: transfer.id })
    }

    /// Takes a message of the server.
    pub fn take(
        &mut self,
        message: FileMessage,
        now: f64,
        answers: &mut Vec<Answer>,
    ) -> Option<FileNews> {
        match message {
            FileMessage::Announce {
                id,
                kind,
                size,
                name,
            } => self.announced(id, kind, size, name, now, answers),
            FileMessage::Data { id, offset, bytes } => {
                return self.data(id, offset, bytes, now, answers);
            }
            FileMessage::SameMachine { kind, path, .. } => {
                return Some(FileNews::Here { kind, path });
            }
            FileMessage::Cancel { id } => {
                let k = self.transfers.iter().position(|t| t.id == id)?;
                return Some(self.give_up(k));
            }
        }
        None
    }

    fn give_up(&mut self, k: usize) -> FileNews {
        let transfer = self.transfers.remove(k);
        transfer.data.discard();
        FileNews::Failed {
            name: transfer.name,
        }
    }

    /// Where to put a file, if it is wanted at all.
    fn sink(&self, id: u8, kind: FileKind) -> Option<Sink> {
        match (kind, &self.mods) {
            (FileKind::CampaignSave, _) if self.refuse_saves => None,
            (FileKind::Submarine | FileKind::CampaignSave, _) => {
                // Not its size: nothing has come yet that would be worth so much memory.
                Some(Sink::Memory(Vec::new()))
            }
            (FileKind::Mod, None) => None,
            (FileKind::Mod, Some(folder)) => {
                let path = folder.join(format!("{}-{id}.part", std::process::id()));
                let file = std::fs::create_dir_all(folder).and_then(|()| File::create(&path));
                match file {
                    Ok(file) => Some(Sink::Disk {
                        file: BufWriter::new(file),
                        path,
                        size: 0,
                    }),
                    Err(e) => {
                        tracing::error!("{}: {e}", path.display());
                        None
                    }
                }
            }
        }
    }

    fn announced(
        &mut self,
        id: u8,
        kind: FileKind,
        size: usize,
        name: String,
        now: f64,
        answers: &mut Vec<Answer>,
    ) {
        self.finished.retain(|f| f.0 != id);
        if let Some(t) = self.transfers.iter_mut().find(|t| t.id == id) {
            if (t.kind, t.size, &t.name) == (kind, size, &name) {
                t.answer(now, false, answers);
            } else {
                answers.push((FileRequest::Cancel { id }, true));
            }
            return;
        }
        let most = if kind == FileKind::Mod {
            MAX_MOD
        } else {
            MAX_SIZE
        };
        if size > most {
            tracing::warn!("the server's file \"{name}\" is too large ({size} bytes)");
            answers.push((FileRequest::Cancel { id }, true));
            return;
        }
        let Some(data) = self.sink(id, kind) else {
            tracing::debug!("the server's file \"{name}\" is not wanted now");
            answers.push((FileRequest::Cancel { id }, true));
            return;
        };
        let mut transfer = Incoming {
            id,
            kind,
            name,
            size,
            data,
            seen: 0,
            early: BTreeMap::new(),
            answered: f64::NEG_INFINITY,
        };
        transfer.answer(now, false, answers);
        self.transfers.push(transfer);
    }

    fn data(
        &mut self,
        id: u8,
        offset: usize,
        bytes: Vec<u8>,
        now: f64,
        answers: &mut Vec<Answer>,
    ) -> Option<FileNews> {
        let Some(k) = self.transfers.iter().position(|t| t.id == id) else {
            self.finished.retain(|f| now - f.1 < AFTERGLOW);
            if self.finished.iter().all(|f| f.0 != id) {
                answers.push((FileRequest::Cancel { id }, true));
            }
            return None;
        };
        let t = &mut self.transfers[k];
        if offset != t.data.len() {
            t.seen = t.seen.max(offset);
            if offset > t.data.len() && t.early.len() < MAX_EARLY {
                t.early.entry(offset).or_insert(bytes);
            }
            t.answer(now, false, answers);
            return None;
        }
        t.seen = offset;
        let mut stored = Ok(());
        let mut next = Some(bytes);
        while let Some(part) = next.filter(|_| stored.is_ok()) {
            stored = if t.data.len() + part.len() > t.size {
                Err(io::Error::other("there is more than there should be"))
            } else {
                t.data.add(&part)
            };
            next = t.early.remove(&t.data.len());
        }
        let have = t.data.len();
        t.early.retain(|&at, _| at > have);
        if let Err(e) = stored {
            tracing::warn!("the server's file \"{}\" is given up: {e}", t.name);
            answers.push((FileRequest::Cancel { id }, true));
            return Some(self.give_up(k));
        }
        let complete = have == t.size;
        t.answer(now, complete, answers);
        complete.then(|| {
            let t = self.transfers.remove(k);
            self.finished.push((id, now));
            let (kind, name) = (t.kind, t.name);
            match t.data {
                Sink::Memory(data) => FileNews::Received { kind, name, data },
                Sink::Disk { mut file, path, .. } => match file.flush() {
                    Ok(()) => FileNews::Stored { kind, name, path },
                    Err(e) => {
                        tracing::error!("{}: {e}", path.display());
                        FileNews::Failed { name }
                    }
                },
            }
        })
    }
}

impl Incoming {
    /// Says how far it is, but not all the time.
    fn answer(&mut self, now: f64, complete: bool, answers: &mut Vec<Answer>) {
        if complete || now - self.answered >= ANSWER {
            self.answered = now;
            let progress = FileRequest::Progress {
                id: self.id,
                expects: self.data.len(),
                seen: self.seen,
            };
            answers.push((progress, complete));
        }
    }
}

#[cfg(test)]
mod tests;

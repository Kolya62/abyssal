// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Where the bytes of a transfer come from and where they go: the memory, or a file.

use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::Arc;

/// Where the bytes of a file on its way come from.
#[derive(Debug)]
pub(super) enum Source {
    Memory(Arc<[u8]>),
    Disk(File, usize),
}

impl Source {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Memory(data) => data.len(),
            Self::Disk(_, size) => *size,
        }
    }

    pub(super) fn part(&mut self, from: usize, to: usize) -> io::Result<Vec<u8>> {
        match self {
            Self::Memory(data) => Ok(data[from..to].to_vec()),
            Self::Disk(file, _) => {
                let mut part = vec![0; to - from];
                file.seek(SeekFrom::Start(from as u64))?;
                file.read_exact(&mut part)?;
                Ok(part)
            }
        }
    }
}

/// Where the bytes of a file that comes go.
#[derive(Debug)]
pub(super) enum Sink {
    Memory(Vec<u8>),
    Disk {
        file: BufWriter<File>,
        path: PathBuf,
        size: usize,
    },
}

impl Sink {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Memory(data) => data.len(),
            Self::Disk { size, .. } => *size,
        }
    }

    pub(super) fn add(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Memory(data) => data.extend_from_slice(bytes),
            Self::Disk { file, size, .. } => {
                file.write_all(bytes)?;
                *size += bytes.len();
            }
        }
        Ok(())
    }

    /// Nobody wants it any more.
    pub(super) fn discard(self) {
        if let Self::Disk { file, path, .. } = self {
            drop(file);
            if let Err(e) = std::fs::remove_file(&path) {
                tracing::warn!("{}: {e}", path.display());
            }
        }
    }
}

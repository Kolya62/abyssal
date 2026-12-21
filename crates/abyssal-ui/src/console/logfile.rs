// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The console log file. Abyssal writes it into its own data folder,
//! never into the game install.
//! Rules: docs/specs/debug-console.md §7, §13.

use std::path::{Path, PathBuf};

use super::message::{Message, Stamp};

/// Messages buffered before a file is written.
pub const BUFFER: usize = 800;

/// Characters removed from file names (`SafeIO`'s cross-platform set,
/// §7), besides control characters.
const INVALID: &[char] = &['"', '<', '>', '|', ':', '*', '?', '\\', '/'];

/// Removes the characters a file name may not contain.
pub fn sanitize_file_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control() && !INVALID.contains(c))
        .collect()
}

/// `[<time>] <text>` (§7).
pub fn line(m: &Message) -> String {
    format!("[{}] {}", m.time, m.text)
}

/// The first free file name in `dir` for a log written at `now`:
/// `DebugConsoleLog_Client_<MMddyyyy_HHmm>.txt`, then ` (2)`, ` (3)`, ….
pub fn file_path(dir: &Path, now: &Stamp, exists: &dyn Fn(&Path) -> bool) -> PathBuf {
    let base = sanitize_file_name(&format!("DebugConsoleLog_Client_{}", now.file_part()));
    let mut path = dir.join(format!("{base}.txt"));
    let mut n = 2;
    while exists(&path) {
        path = dir.join(format!("{base} ({n}).txt"));
        n += 1;
    }
    path
}

/// Why the log could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogError {
    /// The folder could not be created (else: the file not written).
    pub folder: bool,
    /// The folder or file.
    pub path: PathBuf,
    /// The system's error text.
    pub error: String,
}

/// The unsaved buffer and where it goes.
#[derive(Debug, Default)]
pub struct LogFile {
    /// Folder of the files (`None`: logs are not written).
    pub dir: Option<PathBuf>,
    buffer: Vec<String>,
}

impl LogFile {
    /// A log writing into `dir`.
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            buffer: Vec::new(),
        }
    }

    /// Unsaved lines.
    pub fn pending(&self) -> usize {
        self.buffer.len()
    }

    /// Buffers a message; true when the buffer is full and should be
    /// written.
    pub fn push(&mut self, m: &Message) -> bool {
        self.buffer.push(line(m));
        self.buffer.len() >= BUFFER
    }

    /// Writes the buffer to a new file. Nothing happens for an empty
    /// buffer. A missing folder that cannot be created keeps the buffer;
    /// a failed write clears it.
    pub fn write(&mut self, now: &Stamp) -> Result<Option<PathBuf>, LogError> {
        if self.buffer.is_empty() {
            return Ok(None);
        }
        let Some(dir) = &self.dir else {
            self.buffer.clear();
            return Ok(None);
        };
        if let Err(e) = std::fs::create_dir_all(dir) {
            return Err(LogError {
                folder: true,
                path: dir.clone(),
                error: e.to_string(),
            });
        }
        let path = file_path(dir, now, &|p| p.exists());
        let mut text = self.buffer.join("\n");
        text.push('\n');
        self.buffer.clear();
        std::fs::write(&path, text)
            .map(|()| Some(path.clone()))
            .map_err(|e| LogError {
                folder: false,
                path: path.clone(),
                error: e.to_string(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp() -> Stamp {
        Stamp {
            year: 2026,
            month: 12,
            day: 20,
            hour: 15,
            minute: 30,
            second: 0,
        }
    }

    #[test]
    fn names_and_collisions() {
        assert_eq!(sanitize_file_name("a:b/c*d?\u{1}e"), "abcde");
        let dir = Path::new("/logs");
        let taken = |p: &Path| {
            let n = p.file_name().unwrap().to_string_lossy();
            n == "DebugConsoleLog_Client_12202026_1530.txt"
                || n == "DebugConsoleLog_Client_12202026_1530 (2).txt"
        };
        assert_eq!(
            file_path(dir, &stamp(), &taken),
            dir.join("DebugConsoleLog_Client_12202026_1530 (3).txt")
        );
    }

    #[test]
    fn buffer_flushes_into_a_file() {
        let dir = std::env::temp_dir().join(format!("abyssal-console-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut log = LogFile::new(Some(dir.clone()));
        assert_eq!(log.write(&stamp()), Ok(None));
        let m = Message {
            text: "hello\nworld".into(),
            color: crate::color::Color::WHITE,
            command: false,
            error: false,
            time: "12/20/2026 15:30:00".into(),
        };
        let mut full = false;
        for _ in 0..BUFFER {
            full = log.push(&m);
        }
        assert!(full);
        let path = log.write(&stamp()).unwrap().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("[12/20/2026 15:30:00] hello\nworld\n"));
        assert_eq!(log.pending(), 0);
        log.push(&m);
        let second = log.write(&stamp()).unwrap().unwrap();
        assert!(second.to_string_lossy().ends_with(" (2).txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

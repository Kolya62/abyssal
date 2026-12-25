// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The log of a server: what its lines are about, and the files it is kept in.
//!
//! Rules: `docs/specs/net-admin.md` §8.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The folder of the files, beside the server's settings.
pub const FOLDER: &str = "ServerLogs";

/// What a line is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogKind {
    /// What somebody has said.
    Chat,
    /// Somebody uses something.
    ItemInteraction,
    /// Somebody takes something or puts it away.
    Inventory,
    /// Somebody is hurt or dies.
    Attack,
    /// Something appears.
    Spawning,
    /// Somebody changes the wiring.
    Wiring,
    /// The server itself.
    ServerMessage,
    /// Somebody uses the console.
    ConsoleUsage,
    /// Money moves.
    Money,
    /// Somebody sends too much.
    DoSProtection,
    /// Somebody's karma changes.
    Karma,
    /// Somebody learns a talent.
    Talent,
    /// The traitors.
    Traitors,
    /// Something has gone wrong.
    Error,
}

impl LogKind {
    /// All of them, in the order in which they are shown.
    pub const ALL: [Self; 14] = [
        Self::Chat,
        Self::ItemInteraction,
        Self::Inventory,
        Self::Attack,
        Self::Spawning,
        Self::Wiring,
        Self::ServerMessage,
        Self::ConsoleUsage,
        Self::Money,
        Self::DoSProtection,
        Self::Karma,
        Self::Talent,
        Self::Traitors,
        Self::Error,
    ];

    /// The name that travels as the sender of a line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::ItemInteraction => "ItemInteraction",
            Self::Inventory => "Inventory",
            Self::Attack => "Attack",
            Self::Spawning => "Spawning",
            Self::Wiring => "Wiring",
            Self::ServerMessage => "ServerMessage",
            Self::ConsoleUsage => "ConsoleUsage",
            Self::Money => "Money",
            Self::DoSProtection => "DoSProtection",
            Self::Karma => "Karma",
            Self::Talent => "Talent",
            Self::Traitors => "Traitors",
            Self::Error => "Error",
        }
    }

    /// The kind with this name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// A line without the marks for names in it (`‖metadata:3‖Ann‖end‖`).
#[must_use]
pub fn plain(line: &str) -> String {
    // The marks stand between the signs, so every other part is text.
    line.split('‖').step_by(2).collect()
}

/// The files of the log. A new one begins after so many lines.
#[derive(Debug)]
pub struct LogFiles {
    folder: PathBuf,
    file: Option<(File, usize)>,
}

impl LogFiles {
    /// Files in this folder; it is made with the first line.
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, file: None }
    }

    /// Writes a line; `server` is the name for a new file, `most` its number of lines.
    pub fn write(&mut self, line: &str, server: &str, most: usize) -> std::io::Result<()> {
        let now = jiff::Zoned::now();
        if self.file.as_ref().is_none_or(|f| f.1 >= most.max(10)) {
            std::fs::create_dir_all(&self.folder)?;
            let time = now.strftime("%Y-%m-%d_%H-%M").to_string();
            self.file = Some((new_file(&self.folder, &format!("{server}_{time}"))?, 0));
        }
        if let Some((file, lines)) = &mut self.file {
            *lines += 1;
            writeln!(file, "[{}] {line}", now.strftime("%Y-%m-%d %H:%M:%S"))?;
        }
        Ok(())
    }
}

/// A file of this name that has not been there.
fn new_file(folder: &Path, name: &str) -> std::io::Result<File> {
    let allowed = |c: char| {
        if c.is_control() || "<>:\"/\\|?*".contains(c) {
            '_'
        } else {
            c
        }
    };
    let name: String = name.chars().map(allowed).collect();
    let mut n = 1;
    loop {
        let more = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let path = folder.join(format!("{name}{more}.txt"));
        match File::create_new(path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_their_marks() {
        assert_eq!(
            plain("‖metadata:3‖Ann B‖end‖ has joined."),
            "Ann B has joined."
        );
        assert_eq!(plain("no marks"), "no marks");
        let named = |k: &LogKind| LogKind::named(k.name()) == Some(*k);
        assert!(LogKind::ALL.iter().all(named));
        assert_eq!(LogKind::named("chat"), None);
    }

    #[test]
    fn a_full_file_is_followed_by_another() {
        let folder = std::env::temp_dir().join(format!("abyssal-log-{}", std::process::id()));
        let mut files = LogFiles::new(folder.clone());
        for i in 0..25 {
            files
                .write(&format!("line {i}"), "a/b: c", 1)
                .expect("writes");
        }
        let mut texts: Vec<(String, String)> = { std::fs::read_dir(&folder).expect("a folder") }
            .map(|e| e.expect("an entry").path())
            .map(|p| {
                let name = p
                    .file_name()
                    .expect("a name")
                    .to_string_lossy()
                    .into_owned();
                (name, std::fs::read_to_string(p).expect("text"))
            })
            .collect();
        std::fs::remove_dir_all(&folder).expect("removes");
        texts.sort_by_key(|t| t.1.lines().count());
        let counts: Vec<usize> = texts.iter().map(|t| t.1.lines().count()).collect();
        assert_eq!(counts, [5, 10, 10], "never fewer than ten");
        assert!(
            texts.iter().all(|t| t.0.starts_with("a_b_ c_")),
            "{texts:?}"
        );
        assert!(texts[0].1.starts_with('[') && texts[0].1.contains("] line 20\n"));
    }
}

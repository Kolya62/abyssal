// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask license-check`: every source file starts with the licence header.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

/// The SPDX line every source file must carry near its top.
pub const SPDX: &str =
    "SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception";

/// Folders that hold our sources.
const ROOTS: &[&str] = &[
    "crates", "xtask", "i18n", "compat", "shaders", "tools", "mods",
];

/// File extensions that must carry the header.
const EXTENSIONS: &[&str] = &[
    "rs", "ftl", "cs", "glsl", "slang", "vert", "frag", "comp", "py", "sh", "wit",
];

/// How many leading lines may come before the SPDX line.
const HEADER_LINES: usize = 5;

pub fn check(root: &Path) -> Result<()> {
    let mut files = Vec::new();
    for dir in ROOTS {
        collect(&root.join(dir), &mut files);
    }
    let missing: Vec<&PathBuf> = files
        .iter()
        .filter(|path| {
            std::fs::read_to_string(path)
                .map(|text| !text.lines().take(HEADER_LINES).any(|l| l.contains(SPDX)))
                .unwrap_or(true)
        })
        .collect();
    log(&format!("license-check: {} source files", files.len()));
    if missing.is_empty() {
        return Ok(());
    }
    for path in &missing {
        log(&format!(
            "missing licence header: {}",
            path.strip_prefix(root).unwrap_or(path).display()
        ));
    }
    bail!(
        "{} files without the GPL-3.0-or-later header",
        missing.len()
    )
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_none_or(|n| n != "target") {
                collect(&path, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTENSIONS.contains(&e))
        {
            out.push(path);
        }
    }
}

#[allow(clippy::print_stderr)] // xtask reports to the terminal.
pub fn log(message: &str) {
    eprintln!("{message}");
}

// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Steam library discovery (`libraryfolders.vdf`).

use std::path::{Path, PathBuf};

/// Returns every Steam library folder found on this machine, without duplicates.
pub fn library_folders() -> Vec<PathBuf> {
    let mut libraries = Vec::new();
    for root in steam_roots() {
        let vdf = root.join("steamapps/libraryfolders.vdf");
        if let Ok(text) = std::fs::read_to_string(&vdf) {
            libraries.extend(parse_library_paths(&text).into_iter().map(PathBuf::from));
        }
        libraries.push(root);
    }
    let mut unique: Vec<PathBuf> = Vec::new();
    for lib in libraries {
        let canonical = lib.canonicalize().unwrap_or(lib);
        if canonical.is_dir() && !unique.contains(&canonical) {
            unique.push(canonical);
        }
    }
    unique
}

/// Candidate Steam installation folders for this OS.
fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam")
            && let Ok(path) = key.get_value::<String, _>("SteamPath")
        {
            roots.push(PathBuf::from(path));
        }
        roots.push(PathBuf::from("C:\\Program Files (x86)\\Steam"));
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join(".local/share/Steam"));
            roots.push(home.join(".steam/steam"));
            roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        }
    }
    roots.retain(|p| Path::is_dir(p));
    roots
}

/// Extracts the values of every `"path"` key from a `libraryfolders.vdf` file.
///
/// The file is Valve's KeyValues text format. Only `"path" "<value>"` pairs are
/// needed, so this reads quoted tokens and does not build the full tree.
pub fn parse_library_paths(vdf: &str) -> Vec<String> {
    let tokens = quoted_tokens(vdf);
    tokens
        .windows(2)
        .filter(|pair| pair[0].eq_ignore_ascii_case("path"))
        .map(|pair| pair[1].clone())
        .collect()
}

/// Splits KeyValues text into its quoted strings, handling `\\` and `\"` escapes.
fn quoted_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut token = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        token.push(escaped);
                    }
                }
                _ => token.push(c),
            }
        }
        tokens.push(token);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_library_paths() {
        let vdf = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"/home/user/.local/share/Steam"
		"label"		""
		"apps" { "602960" "123" }
	}
	"1"
	{
		"path"		"D:\\SteamLibrary"
	}
}"#;
        assert_eq!(
            parse_library_paths(vdf),
            ["/home/user/.local/share/Steam", "D:\\SteamLibrary"]
        );
    }
}

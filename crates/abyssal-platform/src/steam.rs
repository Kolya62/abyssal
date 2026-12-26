// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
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

/// The game's Steam app id.
pub const APP_ID: u32 = 602960;

/// Where Steam is below the user's home folder; `os` as in
/// [`std::env::consts::OS`]. The BSDs run the Linux Steam, in the same places.
fn places_below_home(os: &str) -> &'static [&'static str] {
    match os {
        // Found through the registry and on the drives.
        "windows" => &[],
        "macos" => &["Library/Application Support/Steam"],
        _ => &[
            ".local/share/Steam",
            ".steam/steam",
            ".steam/root",
            ".steam/debian-installation",
            // Flatpak and Snap packages of Steam.
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            "snap/steam/common/.local/share/Steam",
        ],
    }
}

/// Candidate Steam installation folders and library folders for this OS,
/// most likely first (`libraryfolders.vdf` adds the rest).
fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Valve\\Steam")
            && let Ok(path) = key.get_value::<String, _>("SteamPath")
        {
            roots.push(PathBuf::from(path));
        }
        for sub in [
            "SOFTWARE\\WOW6432Node\\Valve\\Steam",
            "SOFTWARE\\Valve\\Steam",
        ] {
            if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(sub)
                && let Ok(path) = key.get_value::<String, _>("InstallPath")
            {
                roots.push(PathBuf::from(path));
            }
        }
        // Usual places of Steam and extra libraries on every drive.
        for drive in b'C'..=b'Z' {
            let d = format!("{}:\\", drive as char);
            if !Path::new(&d).is_dir() {
                continue;
            }
            for rel in [
                "Program Files (x86)\\Steam",
                "Program Files\\Steam",
                "Steam",
                "SteamLibrary",
                "Games\\Steam",
                "Games\\SteamLibrary",
            ] {
                roots.push(Path::new(&d).join(rel));
            }
        }
    }
    if let Some(home) = dirs::home_dir() {
        let places = places_below_home(std::env::consts::OS);
        roots.extend(places.iter().map(|rel| home.join(rel)));
    }
    roots.retain(|p| Path::is_dir(p));
    roots
}

/// Game folders Steam itself knows about, outside the libraries: Windows'
/// uninstall entry of the app (`InstallLocation`).
pub fn registered_install_dirs() -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        let sub =
            format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Steam App {APP_ID}");
        for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            if let Ok(key) = RegKey::predef(hive).open_subkey(&sub)
                && let Ok(path) = key.get_value::<String, _>("InstallLocation")
            {
                dirs.push(PathBuf::from(path));
            }
        }
    }
    dirs
}

/// The game folder in a library: the `installdir` of the app manifest
/// (`steamapps/appmanifest_602960.acf`) when present, else the default
/// folder name.
pub fn game_dir_in(library: &Path) -> PathBuf {
    let common = library.join("steamapps").join("common");
    let manifest = library
        .join("steamapps")
        .join(format!("appmanifest_{APP_ID}.acf"));
    std::fs::read_to_string(manifest)
        .ok()
        .and_then(|text| parse_install_dir(&text))
        .map_or_else(|| common.join("Barotrauma"), |dir| common.join(dir))
}

/// The folder a library keeps its Workshop items of the game in, one folder for
/// each item its user has subscribed to.
pub fn workshop_dir_in(library: &Path) -> PathBuf {
    let content = library.join("steamapps").join("workshop").join("content");
    content.join(APP_ID.to_string())
}

/// The library a folder lies in: that with `steamapps/common` above it.
pub fn library_of(dir: &Path) -> Option<PathBuf> {
    let named = |dir: &Path, name: &str| {
        { dir.file_name().and_then(|n| n.to_str()) }.is_some_and(|n| n.eq_ignore_ascii_case(name))
    };
    dir.ancestors().skip(1).find_map(|common| {
        let apps = common.parent().filter(|_| named(common, "common"))?;
        Some(
            apps.parent()
                .filter(|_| named(apps, "steamapps"))?
                .to_owned(),
        )
    })
}

/// The `installdir` value of an app manifest.
pub fn parse_install_dir(acf: &str) -> Option<String> {
    quoted_tokens(acf)
        .windows(2)
        .find(|pair| pair[0].eq_ignore_ascii_case("installdir"))
        .map(|pair| pair[1].clone())
        .filter(|d| !d.is_empty() && !d.contains(['/', '\\']) && d != "..")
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
    fn steam_is_looked_for_on_every_system() {
        assert!(places_below_home("windows").is_empty());
        assert_eq!(
            places_below_home("macos"),
            ["Library/Application Support/Steam"]
        );
        for os in ["linux", "freebsd", "openbsd", "netbsd", "dragonfly"] {
            assert!(
                places_below_home(os).contains(&".local/share/Steam"),
                "{os}"
            );
        }
    }

    #[test]
    fn a_library_is_known_by_its_folders() {
        let of = |dir: &str| library_of(Path::new(dir));
        let library = Some(PathBuf::from("/games/lib"));
        assert_eq!(of("/games/lib/steamapps/common/Barotrauma"), library);
        assert_eq!(of("/games/lib/SteamApps/common/Barotrauma"), library);
        let bundle = "/games/lib/steamapps/common/Barotrauma/Barotrauma.app/Contents/MacOS";
        assert_eq!(of(bundle), library);
        assert_eq!(of("/games/common/Barotrauma"), None);
        assert_eq!(of("/games/lib/steamapps/common"), None);
        assert_eq!(
            workshop_dir_in(Path::new("/lib")),
            Path::new("/lib/steamapps/workshop/content/602960")
        );
    }

    #[test]
    fn reads_the_install_dir_of_a_manifest() {
        let acf = r#""AppState" { "appid" "602960" "installdir" "Barotrauma" }"#;
        assert_eq!(parse_install_dir(acf).as_deref(), Some("Barotrauma"));
        assert_eq!(parse_install_dir(r#""installdir" "../x""#), None);
    }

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

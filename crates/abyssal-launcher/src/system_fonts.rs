// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fonts of the operating system, for a launcher that has not found the game
//! yet: egui brings none, and without one the window would stay empty.
//! (`docs/ARCHITECTURE.md` §14)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Fonts for Latin, Cyrillic and Greek texts, the best first.
const TEXT: [&str; 12] = [
    "notosans-regular.ttf",
    "segoeui.ttf",
    "sfns.ttf",
    "dejavusans.ttf",
    "liberationsans-regular.ttf",
    "ubuntu-r.ttf",
    "roboto-regular.ttf",
    "opensans-regular.ttf",
    "freesans.otf",
    "freesans.ttf",
    "arial.ttf",
    "helvetica.ttc",
];

/// The same in bold.
const BOLD: [&str; 9] = [
    "notosans-bold.ttf",
    "segoeuib.ttf",
    "dejavusans-bold.ttf",
    "liberationsans-bold.ttf",
    "ubuntu-b.ttf",
    "roboto-bold.ttf",
    "opensans-bold.ttf",
    "arialbd.ttf",
    "arial bold.ttf",
];

/// Fonts for Chinese, Japanese and Korean.
const CJK: [&str; 10] = [
    "notosanscjk-regular.ttc",
    "notosanscjksc-regular.otf",
    "sourcehansans-regular.ttc",
    "sourcehansanssc-regular.otf",
    "msyh.ttc",
    "pingfang.ttc",
    "hiragino sans gb.ttc",
    "wqy-microhei.ttc",
    "droidsansfallbackfull.ttf",
    "droidsansfallback.ttf",
];

/// How deep font folders are nested at most (`/usr/share/fonts/a/b/c`).
const DEPTH: usize = 4;

/// The font files of the system by their names in small letters.
pub struct SystemFonts {
    files: BTreeMap<String, PathBuf>,
}

impl SystemFonts {
    /// Looks through the places where systems keep their fonts.
    pub fn find() -> Self {
        Self::in_folders(&folders())
    }

    fn in_folders(folders: &[PathBuf]) -> Self {
        let mut files = BTreeMap::new();
        for folder in folders {
            collect(folder, DEPTH, &mut files);
        }
        Self { files }
    }

    fn first(&self, names: &[&str]) -> Option<&Path> {
        names
            .iter()
            .find_map(|n| self.files.get(*n))
            .map(PathBuf::as_path)
    }

    /// A font for usual texts. When none of the known ones is there, any
    /// regular one without serifs.
    pub fn text(&self) -> Option<&Path> {
        self.first(&TEXT).or_else(|| {
            let plain = |name: &str| {
                name.contains("sans")
                    && ![
                        "bold", "italic", "oblique", "mono", "cjk", "emoji", "symbol",
                    ]
                    .iter()
                    .any(|other| name.contains(other))
            };
            let mut all = self.files.iter();
            all.find(|(name, _)| plain(name))
                .map(|(_, path)| path.as_path())
        })
    }

    /// A bold font for usual texts.
    pub fn bold(&self) -> Option<&Path> {
        self.first(&BOLD)
    }

    /// A font for Chinese, Japanese and Korean.
    pub fn cjk(&self) -> Option<&Path> {
        self.first(&CJK)
    }
}

/// The folders with fonts on Linux, the BSDs, macOS and Windows; those that
/// do not exist are skipped.
fn folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = [
        "/usr/share/fonts",
        "/usr/local/share/fonts",
        "/usr/X11R6/lib/X11/fonts",
        "/usr/pkg/share/fonts",
        "/run/current-system/sw/share/X11/fonts",
        "/System/Library/Fonts",
        "/Library/Fonts",
    ]
    .map(PathBuf::from)
    .to_vec();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        out.extend([".local/share/fonts", ".fonts", "Library/Fonts"].map(|f| home.join(f)));
    }
    if let Some(windows) = std::env::var_os("WINDIR") {
        out.push(PathBuf::from(windows).join("Fonts"));
    }
    out
}

/// Adds the font files of a folder; the first one of a name stays.
fn collect(folder: &Path, depth: usize, files: &mut BTreeMap<String, PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    // The order of a folder is up to the file system.
    paths.sort();
    for path in paths {
        if path.is_dir() {
            if depth > 0 {
                collect(&path, depth - 1, files);
            }
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let name = name.to_string_lossy().to_lowercase();
        if [".ttf", ".otf", ".ttc"].iter().any(|e| name.ends_with(e)) {
            files.entry(name).or_insert(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_font_is_taken_however_deep_it_lies() {
        let root = std::env::temp_dir().join(format!("abyssal-fonts-{}", std::process::id()));
        let deep = root.join("truetype/some/maker");
        std::fs::create_dir_all(&deep).expect("folders");
        for name in ["Odd-Sans-Bold.ttf", "Odd-Sans.ttf", "notes.txt"] {
            std::fs::write(root.join(name), b"").expect("a file");
        }
        let found = |root: &Path| SystemFonts::in_folders(&[root.join("missing"), root.to_owned()]);
        let fonts = found(&root);
        assert_eq!(fonts.text(), Some(root.join("Odd-Sans.ttf").as_path()));
        assert_eq!((fonts.bold(), fonts.cjk()), (None, None));

        for name in [
            "DejaVuSans.ttf",
            "LiberationSans-Bold.ttf",
            "NotoSansCJK-Regular.ttc",
        ] {
            std::fs::write(deep.join(name), b"").expect("a file");
        }
        let fonts = found(&root);
        assert_eq!(fonts.text(), Some(deep.join("DejaVuSans.ttf").as_path()));
        assert_eq!(
            fonts.bold(),
            Some(deep.join("LiberationSans-Bold.ttf").as_path())
        );
        assert_eq!(
            fonts.cjk(),
            Some(deep.join("NotoSansCJK-Regular.ttc").as_path())
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

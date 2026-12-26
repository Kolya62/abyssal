// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The files a script may touch (`docs/specs/lua-mods.md` §6).
//!
//! Scripts read what is in the folders of enabled packages. What they write goes to a folder of ours,
//! under the name of the package it is meant for, and is found there first when it is read again: a
//! package's own folder is never written to. Names are found whatever the case of their letters: most mods
//! are made on Windows.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use abyssal_platform::CaseInsensitiveResolver;

/// The most a script may write into one file.
const LARGEST: usize = 16 * 1024 * 1024;

/// Why a file cannot be read or written.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// Neither in a package nor in the mod's own folder.
    #[error("'{0}' is not in the folder of a mod that is switched on")]
    Outside(String),
    /// More than [`LARGEST`].
    #[error("'{0}' is too large to be written")]
    TooLarge(String),
    /// What the system says.
    #[error("'{0}': {1}")]
    System(String, std::io::Error),
}

/// A package whose files scripts may read.
#[derive(Debug, Clone)]
struct Package {
    root: PathBuf,
    /// Where what is written into it goes.
    own: PathBuf,
}

/// The files of all enabled packages.
#[derive(Debug, Clone, Default)]
pub struct Files {
    packages: Vec<Package>,
}

/// A path with `.` and `..` worked out by its letters. `None`: it leads out of where it begins.
fn plain(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    return None;
                }
                out.pop();
            }
            part => out.push(part),
        }
    }
    Some(out)
}

/// A name for a folder of any package.
fn folder_name(name: &str) -> OsString {
    let safe = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')');
    let name: String = { name.chars() }
        .map(|c| if safe(c) { c } else { '_' })
        .take(80)
        .collect();
    let name = name.trim_matches(['.', ' ']);
    OsString::from(if name.is_empty() { "mod" } else { name })
}

/// Where a path really is: links of the part that exists are followed.
fn real(path: &Path) -> Option<PathBuf> {
    let mut rest = Vec::new();
    let mut there = path;
    loop {
        if let Ok(found) = there.canonicalize() {
            return Some(rest.iter().rev().fold(found, |p, part| p.join(part)));
        }
        rest.push(there.file_name()?.to_owned());
        there = there.parent()?;
    }
}

impl Files {
    /// The packages, each with its name and folder; `data` is our folder for all of them.
    pub fn new<'a>(packages: impl IntoIterator<Item = (&'a str, &'a Path)>, data: &Path) -> Self {
        let packages = packages.into_iter().map(|(name, root)| Package {
            root: plain(root).unwrap_or_else(|| root.to_owned()),
            own: data.join(folder_name(name)),
        });
        Self {
            packages: packages.collect(),
        }
    }

    /// The package a path belongs to, and the path inside it.
    fn locate(&self, path: &str) -> Result<(&Package, PathBuf), FileError> {
        let outside = || FileError::Outside(path.to_owned());
        let plain = plain(Path::new(&path.replace('\\', "/"))).ok_or_else(outside)?;
        for package in &self.packages {
            for root in [&package.root, &package.own] {
                if let Ok(inside) = plain.strip_prefix(root) {
                    return Ok((package, inside.to_owned()));
                }
            }
        }
        Err(outside())
    }

    /// The file or folder a path means: ours if there is one, else the package's.
    fn find(&self, path: &str) -> Result<PathBuf, FileError> {
        let (package, inside) = self.locate(path)?;
        let own = package.own.join(&inside);
        let (root, found) = if own.exists() {
            (&package.own, own)
        } else {
            let path = package.root.join(&inside);
            let known = CaseInsensitiveResolver::new()
                .resolve(&path)
                .map(|r| r.path);
            (&package.root, known.unwrap_or(path))
        };
        // A link inside a package must not lead out of it.
        match (real(root), real(&found)) {
            (Some(root), Some(real)) if real.starts_with(&root) => Ok(found),
            _ => Err(FileError::Outside(path.to_owned())),
        }
    }

    /// The content of a file.
    pub fn read_bytes(&self, path: &str) -> Result<Vec<u8>, FileError> {
        std::fs::read(self.find(path)?).map_err(|e| FileError::System(path.to_owned(), e))
    }

    /// The text of a file. What is no proper text in it is replaced.
    pub fn read(&self, path: &str) -> Result<String, FileError> {
        Ok(String::from_utf8_lossy(&self.read_bytes(path)?).into_owned())
    }

    /// Whether there is such a file.
    #[must_use]
    pub fn exists(&self, path: &str) -> bool {
        self.find(path).is_ok_and(|p| p.is_file())
    }

    /// Whether there is such a folder.
    #[must_use]
    pub fn folder_exists(&self, path: &str) -> bool {
        self.find(path).is_ok_and(|p| p.is_dir())
    }

    /// Where a script writes when it names a path.
    fn target(&self, path: &str) -> Result<PathBuf, FileError> {
        let (package, inside) = self.locate(path)?;
        let target = package.own.join(inside);
        let inside = |root: PathBuf| real(&target).is_some_and(|t| t.starts_with(root));
        if real(&package.own).is_some_and(inside) {
            return Ok(target);
        }
        Err(FileError::Outside(path.to_owned()))
    }

    /// Writes a text into a file of the mod's own.
    pub fn write(&self, path: &str, text: &str) -> Result<(), FileError> {
        self.write_bytes(path, text.as_bytes())
    }

    /// Writes a file of the mod's own.
    pub fn write_bytes(&self, path: &str, content: &[u8]) -> Result<(), FileError> {
        if content.len() > LARGEST {
            return Err(FileError::TooLarge(path.to_owned()));
        }
        let target = self.target(path)?;
        let folder = target.parent().unwrap_or(&target);
        { std::fs::create_dir_all(folder) }
            .and_then(|()| std::fs::write(&target, content))
            .map_err(|e| FileError::System(path.to_owned(), e))
    }

    /// Makes a folder of the mod's own.
    pub fn create_folder(&self, path: &str) -> Result<(), FileError> {
        std::fs::create_dir_all(self.target(path)?)
            .map_err(|e| FileError::System(path.to_owned(), e))
    }

    /// Deletes a file the mod has written. One of the package stays, and is seen again.
    pub fn delete(&self, path: &str) -> Result<(), FileError> {
        let target = self.target(path)?;
        if !target.is_file() {
            return Ok(());
        }
        std::fs::remove_file(target).map_err(|e| FileError::System(path.to_owned(), e))
    }

    /// The files or folders in a folder, by name, as paths a script can use.
    pub fn list(&self, path: &str, folders: bool) -> Result<Vec<String>, FileError> {
        let (package, inside) = self.locate(path)?;
        let mut names = Vec::new();
        let resolver = CaseInsensitiveResolver::new();
        for root in [&package.root, &package.own] {
            let path = root.join(&inside);
            let path = resolver.resolve(&path).map_or(path, |r| r.path);
            let Ok(entries) = std::fs::read_dir(path) else {
                continue;
            };
            for entry in entries.flatten() {
                let kind = entry.file_type();
                if kind.is_ok_and(|k| if folders { k.is_dir() } else { k.is_file() })
                    && let Some(name) = entry.file_name().to_str()
                {
                    names.push(name.to_owned());
                }
            }
        }
        names.sort();
        names.dedup();
        let folder = path.trim_end_matches(['/', '\\']);
        Ok(names.into_iter().map(|n| format!("{folder}/{n}")).collect())
    }

    /// All files below a folder.
    pub fn search(&self, path: &str) -> Result<Vec<String>, FileError> {
        let mut found = Vec::new();
        let mut open = vec![path.to_owned()];
        while let Some(folder) = open.pop() {
            found.extend(self.list(&folder, false)?);
            open.extend(self.list(&folder, true)?);
        }
        found.sort();
        Ok(found)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A folder of a test's own, gone afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(tag: &str) -> Self {
            let name = format!("abyssal-mod-files-{tag}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::create_dir_all(path.join("mod/Lua")).unwrap();
            std::fs::write(path.join("mod/Lua/a.lua"), "a").unwrap();
            std::fs::write(path.join("secret.txt"), "s").unwrap();
            Self(path)
        }

        fn files(&self) -> Files {
            Files::new([("My: Mod", &*self.0.join("mod"))], &self.0.join("data"))
        }

        fn path(&self, path: &str) -> String {
            self.0.join(path).to_str().unwrap().to_owned()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_is_written_is_read_again_and_the_package_stays() {
        let f = Folder::new("write");
        let (files, config) = (f.files(), f.path("mod/config.json"));
        assert!(!files.exists(&config));
        files.write(&config, "{}").unwrap();
        assert_eq!(files.read(&config).unwrap(), "{}");
        assert_eq!(files.read(&f.path("mod/lua/A.lua")).unwrap(), "a");
        assert!(!f.0.join("mod/config.json").exists());
        assert!(f.0.join("data/My_ Mod/config.json").exists());
        let script = f.path("mod/Lua/a.lua");
        files.write(&script, "b").unwrap();
        assert_eq!(files.read(&script).unwrap(), "b");
        files.delete(&script).unwrap();
        assert_eq!(files.read(&script).unwrap(), "a");
        files.delete(&script).unwrap();
        assert!(files.exists(&script));
    }

    #[test]
    fn nothing_outside_can_be_touched() {
        let f = Folder::new("outside");
        let files = f.files();
        for path in [
            "mod/../secret.txt",
            "secret.txt",
            "mod/../../x",
            "data/other/x",
        ] {
            let path = f.path(path);
            assert!(
                matches!(files.read(&path), Err(FileError::Outside(_))),
                "{path}"
            );
            assert!(files.write(&path, "x").is_err(), "{path}");
            assert!(!files.exists(&path));
        }
        assert!(files.read("/etc/hostname").is_err());
        assert!(files.read("relative.txt").is_err());
        assert_eq!(
            std::fs::read_to_string(f.0.join("secret.txt")).unwrap(),
            "s"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_does_not_lead_out() {
        let f = Folder::new("link");
        let files = f.files();
        std::os::unix::fs::symlink(f.0.join("secret.txt"), f.0.join("mod/link.txt")).unwrap();
        std::os::unix::fs::symlink(&f.0, f.0.join("mod/up")).unwrap();
        assert!(files.read(&f.path("mod/link.txt")).is_err());
        assert!(files.read(&f.path("mod/up/secret.txt")).is_err());
        std::fs::create_dir_all(f.0.join("data/My_ Mod")).unwrap();
        std::os::unix::fs::symlink(&f.0, f.0.join("data/My_ Mod/out")).unwrap();
        assert!(files.write(&f.path("mod/out/secret.txt"), "x").is_err());
    }

    #[test]
    fn folders() {
        let f = Folder::new("folders");
        let files = f.files();
        files.write(&f.path("mod/Lua/sub/b.lua"), "b").unwrap();
        files.create_folder(&f.path("mod/New")).unwrap();
        assert!(files.folder_exists(&f.path("mod/New")));
        let all = files.search(&f.path("mod/Lua")).unwrap();
        assert_eq!(all, [f.path("mod/Lua/a.lua"), f.path("mod/Lua/sub/b.lua")]);
        assert_eq!(
            files.list(&f.path("mod/Lua"), true).unwrap(),
            [f.path("mod/Lua/sub")]
        );
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A mod's folder as one file, and back.
//!
//! Rules: `docs/specs/net-mods.md` §2, §6.
//!
//! Both directions go through the files piece by piece: a mod may be larger than what a machine has
//! to spare, and what a server sends may claim any size.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

use super::ModError;

/// The longest path in UTF-16 units.
const MAX_PATH: usize = 255;

/// How much an archive may bring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Bytes packed.
    pub packed: u64,
    /// Bytes unpacked, names and sizes included.
    pub unpacked: u64,
    /// Files.
    pub files: usize,
}

/// The limits for mods (§6).
pub const LIMITS: Limits = Limits {
    packed: 500 * 1024 * 1024,
    unpacked: 1024 * 1024 * 1024,
    files: 20_000,
};

/// Endings of files that are programs or scripts, for the game or for the system.
const CODE: &[&str] = &[
    "appimage", "bat", "cmd", "com", "cpl", "cs", "csproj", "csx", "desktop", "dll", "dylib",
    "elf", "exe", "fish", "hta", "jar", "js", "jse", "lnk", "lua", "msi", "ps1", "psm1", "py",
    "pyc", "reg", "scr", "sh", "sln", "so", "vbe", "vbs", "wasm", "wat", "wsf",
];

/// What an archive has brought.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unpacked {
    /// How many files.
    pub files: usize,
    /// Those that are code: empty files have taken their place.
    pub code: Vec<String>,
}

/// Packs all files below `folder` into `out`. Links are left out: they may lead to files that are
/// nobody else's business. Returns the size of the packed file.
pub fn pack(folder: &Path, out: &Path, limits: Limits, stop: &AtomicBool) -> Result<u64, ModError> {
    let mut files = Vec::new();
    list(folder, "", &mut files, limits.files)?;
    let at = |e| ModError::Io(out.to_path_buf(), e);
    let target = BufWriter::new(File::create(out).map_err(at)?);
    let mut w = GzEncoder::new(target, Compression::default());
    let mut total = 0u64;
    for (path, name) in files {
        if stop.load(Ordering::Relaxed) {
            return Err(ModError::Stopped);
        }
        let here = |e| ModError::Io(path.clone(), e);
        let units: Vec<u16> = name.encode_utf16().collect();
        if units.len() > MAX_PATH {
            return Err(ModError::BadPath(name));
        }
        let mut file = File::open(&path).map_err(here)?;
        let size = file.metadata().map_err(here)?.len();
        total += size + 8 + 2 * units.len() as u64;
        let Some(length) = i32::try_from(size)
            .ok()
            .filter(|_| total <= limits.unpacked)
        else {
            return Err(ModError::TooLarge);
        };
        w.write_all(&(units.len() as i32).to_le_bytes())
            .map_err(at)?;
        for unit in units {
            w.write_all(&unit.to_le_bytes()).map_err(at)?;
        }
        w.write_all(&length.to_le_bytes()).map_err(at)?;
        let written = io::copy(&mut (&mut file).take(size), &mut w).map_err(here)?;
        if written != size {
            // It has just been changed; the rest would be read as nonsense.
            return Err(here(io::ErrorKind::UnexpectedEof.into()));
        }
    }
    let target = w.finish().map_err(at)?;
    let file = target.into_inner().map_err(|e| at(e.into_error()))?;
    let size = file.metadata().map_err(at)?.len();
    if size > limits.packed {
        return Err(ModError::TooLarge);
    }
    Ok(size)
}

/// The files below a folder with their names in the archive, in a fixed order.
fn list(
    folder: &Path,
    prefix: &str,
    files: &mut Vec<(PathBuf, String)>,
    most: usize,
) -> Result<(), ModError> {
    let here = |e| ModError::Io(folder.to_path_buf(), e);
    let mut entries = std::fs::read_dir(folder)
        .and_then(Iterator::collect::<io::Result<Vec<_>>>)
        .map_err(here)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        // The type of the entry itself, not of what a link leads to.
        let kind = entry.file_type().map_err(here)?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            tracing::warn!("{}: the name cannot be sent", entry.path().display());
            continue;
        };
        let name = format!("{prefix}{name}");
        if kind.is_dir() {
            list(&entry.path(), &format!("{name}/"), files, most)?;
        } else if kind.is_file() {
            files.push((entry.path(), name));
        }
        if files.len() > most {
            return Err(ModError::TooLarge);
        }
    }
    Ok(())
}

/// Unpacks the file `packed` into `folder`, which must be new.
pub fn unpack(packed: &Path, folder: &Path, limits: Limits) -> Result<Unpacked, ModError> {
    let at = |e| ModError::Io(packed.to_path_buf(), e);
    let file = File::open(packed).map_err(at)?;
    if file.metadata().map_err(at)?.len() > limits.packed {
        return Err(ModError::TooLarge);
    }
    unpack_from(BufReader::new(file), folder, limits)
}

/// Unpacks an archive into `folder`, which must be new. Whatever goes wrong, nothing outside
/// `folder` has been touched.
pub fn unpack_from(packed: impl Read, folder: &Path, limits: Limits) -> Result<Unpacked, ModError> {
    let broken = |e: io::Error| ModError::Broken(e.to_string());
    let mut r = Counted {
        inner: GzDecoder::new(packed),
        left: limits.unpacked,
    };
    let mut done = Unpacked::default();
    while let Some(first) = r.byte()? {
        done.files += 1;
        if done.files > limits.files {
            return Err(ModError::TooLarge);
        }
        let mut rest = [0; 3];
        r.fill(&mut rest)?;
        let units = i32::from_le_bytes([first, rest[0], rest[1], rest[2]]);
        let units = usize::try_from(units)
            .ok()
            .filter(|n| *n <= MAX_PATH)
            .ok_or_else(|| ModError::Broken(format!("a name of {units} characters")))?;
        let mut name = vec![0; units * 2];
        r.fill(&mut name)?;
        let (pairs, _) = name.as_chunks::<2>();
        let name: Vec<u16> = pairs.iter().map(|p| u16::from_le_bytes(*p)).collect();
        let name = String::from_utf16(&name)
            .map_err(|_| ModError::Broken("a name is no text".to_owned()))?;
        let mut size = [0; 4];
        r.fill(&mut size)?;
        let size = u64::try_from(i32::from_le_bytes(size))
            .map_err(|_| ModError::Broken(format!("{name:?} has a negative size")))?;
        if size > r.left {
            return Err(ModError::TooLarge);
        }

        let name = name.replace('\\', "/");
        let Some(path) = safe_path(&name) else {
            return Err(ModError::BadPath(name));
        };
        let path = folder.join(path);
        let here = |e| ModError::Io(path.clone(), e);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(here)?;
        }
        // Two files of the same name, or a file where a folder is, are errors here.
        let mut file = File::create_new(&path).map_err(here)?;
        let mut content = (&mut r).take(size);
        let written = if is_code(&name) {
            done.code.push(name);
            io::copy(&mut content, &mut io::sink()).map_err(broken)?
        } else {
            io::copy(&mut content, &mut file).map_err(here)?
        };
        if written != size {
            return Err(ModError::Broken("it ends too early".to_owned()));
        }
    }
    Ok(done)
}

/// Whether a file is a program or a script.
#[must_use]
pub fn is_code(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, e)| CODE.iter().any(|c| c.eq_ignore_ascii_case(e)))
}

/// The path of a file in the mod's folder, if it stays there and means the same on every system.
fn safe_path(name: &str) -> Option<PathBuf> {
    let plain = |part: &str| {
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part
                .chars()
                .any(|c| c.is_control() || matches!(c, ':' | '<' | '>' | '"' | '|' | '?' | '*'))
            && !is_device(part)
    };
    name.split('/')
        .all(plain)
        .then(|| name.split('/').collect())
}

/// Names that mean a device on Windows, whatever follows the first dot.
fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end();
    let stem = stem.to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" => true,
        s => ["COM", "LPT"].iter().any(|d| {
            s.strip_prefix(d).is_some_and(|n| {
                let mut n = n.chars();
                matches!(n.next(), Some('0'..='9' | '¹' | '²' | '³')) && n.next().is_none()
            })
        }),
    }
}

/// Unpacked bytes, no more than allowed.
struct Counted<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Counted<R> {
    /// The next byte, or `None` at the end.
    fn byte(&mut self) -> Result<Option<u8>, ModError> {
        let mut byte = [0];
        loop {
            return match self.read(&mut byte) {
                Ok(0) => Ok(None),
                Ok(_) => Ok(Some(byte[0])),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::FileTooLarge => Err(ModError::TooLarge),
                Err(e) => Err(ModError::Broken(e.to_string())),
            };
        }
    }

    fn fill(&mut self, to: &mut [u8]) -> Result<(), ModError> {
        self.read_exact(to).map_err(|e| match e.kind() {
            io::ErrorKind::FileTooLarge => ModError::TooLarge,
            _ => ModError::Broken(e.to_string()),
        })
    }
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(to)?;
        self.left = { self.left.checked_sub(n as u64) }.ok_or(io::ErrorKind::FileTooLarge)?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("abyssal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        path
    }

    /// An archive with these names and contents.
    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = GzEncoder::new(Vec::new(), Compression::fast());
        for (name, content) in files {
            let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            w.write_all(&(units.len() as i32 / 2).to_le_bytes())
                .expect("writes");
            w.write_all(&units).expect("writes");
            w.write_all(&(content.len() as i32).to_le_bytes())
                .expect("writes");
            w.write_all(content).expect("writes");
        }
        w.finish().expect("packs")
    }

    #[test]
    fn a_folder_comes_out_as_it_went_in() {
        let root = folder("mod-archive");
        let from = root.join("from");
        std::fs::create_dir_all(from.join("Items/Лампы")).expect("folders");
        std::fs::write(from.join("filelist.xml"), "<contentpackage/>").expect("writes");
        std::fs::write(from.join("Items/Лампы/a b.png"), [0u8, 1, 255]).expect("writes");
        std::fs::write(from.join("Items/empty.xml"), "").expect("writes");
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hostname", from.join("Items/link.xml")).expect("a link");
        let (packed, to) = (root.join("m.gz"), root.join("to"));
        let stop = AtomicBool::new(false);
        let size = pack(&from, &packed, LIMITS, &stop).expect("packs");
        assert_eq!(size, std::fs::metadata(&packed).expect("a file").len());
        let done = unpack(&packed, &to, LIMITS).expect("unpacks");
        assert_eq!((done.files, done.code.len()), (3, 0), "links do not travel");
        assert_eq!(
            std::fs::read(to.join("Items/Лампы/a b.png")).expect("the file"),
            [0, 1, 255]
        );
        assert_eq!(
            std::fs::read(to.join("Items/empty.xml")).expect("the file"),
            b""
        );

        // The original's reader takes it for a save's container, and so does ours.
        let bytes = std::fs::read(&packed).expect("the file");
        let entries = abyssal_formats::save::read_entries(&bytes).expect("entries");
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            ["Items/empty.xml", "Items/Лампы/a b.png", "filelist.xml"]
        );

        let small = Limits { files: 2, ..LIMITS };
        assert!(matches!(
            pack(&from, &packed, small, &stop),
            Err(ModError::TooLarge)
        ));
        let small = Limits {
            unpacked: 20,
            ..LIMITS
        };
        assert!(matches!(
            pack(&from, &packed, small, &stop),
            Err(ModError::TooLarge)
        ));
        stop.store(true, Ordering::Relaxed);
        assert!(matches!(
            pack(&from, &packed, LIMITS, &stop),
            Err(ModError::Stopped)
        ));
        std::fs::remove_dir_all(&root).expect("removes");
    }

    #[test]
    fn nothing_gets_out_of_the_folder() {
        let root = folder("mod-paths");
        let inside = root.join("inside");
        for name in [
            "../evil.xml",
            "Items/../../evil.xml",
            "..\\evil.xml",
            "/tmp/evil.xml",
            "C:/evil.xml",
            "a.txt:stream",
            "Items//a.xml",
            "Items/./a.xml",
            "Items/a.xml.",
            "Items /a.xml",
            "nul",
            "Items/Com1.xml",
            "a\u{0}b",
            "",
        ] {
            let packed = archive(&[(name, b"x")]);
            let got = unpack_from(&packed[..], &inside, LIMITS);
            assert!(
                matches!(got, Err(ModError::BadPath(_))),
                "{name:?}: {got:?}"
            );
        }
        assert!(!root.join("evil.xml").exists());
        assert!(!inside.exists(), "nothing was written");
        for name in ["Common/a.xml", "comet.xml", "a..b/c.d.xml", ".copying"] {
            let packed = archive(&[(name, b"x")]);
            unpack_from(&packed[..], &inside, LIMITS).expect(name);
        }
        std::fs::remove_dir_all(&root).expect("removes");
    }

    #[test]
    fn limits_hold_while_it_is_unpacked() {
        let root = folder("mod-limits");
        let zeros = vec![0u8; 3_000_000];
        let bomb = archive(&[("a.bin", &zeros), ("b.bin", &zeros)]);
        assert!(bomb.len() < 100_000);
        let limits = Limits {
            unpacked: 4_000_000,
            ..LIMITS
        };
        let got = unpack_from(&bomb[..], &root.join("a"), limits);
        assert!(matches!(got, Err(ModError::TooLarge)), "{got:?}");
        assert!(
            !root.join("a/b.bin").exists(),
            "refused before it is written"
        );
        let limits = Limits { files: 1, ..LIMITS };
        let got = unpack_from(&bomb[..], &root.join("b"), limits);
        assert!(matches!(got, Err(ModError::TooLarge)), "{got:?}");
        // Cut off, not an archive at all, and names that claim too much.
        let got = unpack_from(&bomb[..bomb.len() / 2], &root.join("c"), LIMITS);
        assert!(got.is_err(), "{got:?}");
        assert!(unpack_from(&b"no archive"[..], &root.join("d"), LIMITS).is_err());
        let mut w = GzEncoder::new(Vec::new(), Compression::fast());
        w.write_all(&i32::MAX.to_le_bytes()).expect("writes");
        let long = w.finish().expect("packs");
        let got = unpack_from(&long[..], &root.join("e"), LIMITS);
        assert!(matches!(got, Err(ModError::Broken(_))), "{got:?}");
        let twice = archive(&[("a.xml", b"1"), ("a.xml", b"2")]);
        assert!(unpack_from(&twice[..], &root.join("f"), LIMITS).is_err());
        std::fs::remove_dir_all(&root).expect("removes");
    }

    #[test]
    fn code_is_not_even_written() {
        let root = folder("mod-code");
        let packed = archive(&[
            ("Lua/Autorun/init.lua", b"os.execute('x')"),
            ("bin/Client/Mod.DLL", b"MZ"),
            ("mod.wasm", b"\0asm"),
            ("Items/a.xml", b"<Items/>"),
        ]);
        let done = unpack_from(&packed[..], &root, LIMITS).expect("unpacks");
        assert_eq!(done.files, 4);
        assert_eq!(
            done.code,
            ["Lua/Autorun/init.lua", "bin/Client/Mod.DLL", "mod.wasm"]
        );
        for name in &done.code {
            assert_eq!(std::fs::metadata(root.join(name)).expect("a file").len(), 0);
        }
        assert_eq!(
            std::fs::read(root.join("Items/a.xml")).expect("the file"),
            b"<Items/>"
        );
        std::fs::remove_dir_all(&root).expect("removes");
    }
}

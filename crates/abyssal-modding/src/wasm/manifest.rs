// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `abyssal-mod.toml`: what a package says of the Rust mod in it (ADR 0036).

use std::path::Path;

use super::ModuleError;

/// The version of the interface this Abyssal has: its first two numbers.
pub const API: &str = "0.1";
/// The name of the file, beside `filelist.xml`.
pub const FILE: &str = abyssal_content::RUST_MANIFEST;

/// Where a mod runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    /// Alone, on a server and on its clients.
    #[default]
    Both,
    /// Alone and on a server.
    Server,
    /// Alone and on clients.
    Client,
}

impl Side {
    /// Whether it runs here.
    #[must_use]
    pub fn runs(self, server: bool, multiplayer: bool) -> bool {
        match self {
            Self::Both => true,
            Self::Server => server || !multiplayer,
            Self::Client => !server,
        }
    }
}

/// The content of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The mod's name.
    pub name: String,
    /// Its version, as its author counts.
    pub version: String,
    /// The file with the module.
    pub module: String,
    /// Where it runs.
    pub side: Side,
    /// It changes what all players see, so all of them need it.
    pub synced: bool,
}

impl Manifest {
    /// Reads the file's text.
    pub fn parse(text: &str) -> Result<Self, ModuleError> {
        let wrong = |what: &str| ModuleError::Manifest(what.to_owned());
        let table: toml::Table = text
            .parse()
            .map_err(|e: toml::de::Error| ModuleError::Manifest(e.message().to_owned()))?;
        let word = |key: &str| table.get(key).and_then(toml::Value::as_str);
        let api = word("api").ok_or_else(|| wrong("`api` is missing"))?;
        if api != API {
            return Err(ModuleError::Api(api.to_owned()));
        }
        let module = word("module").ok_or_else(|| wrong("`module` is missing"))?;
        let side = match word("side") {
            None | Some("both") => Side::Both,
            Some("server") => Side::Server,
            Some("client") => Side::Client,
            Some(_) => return Err(wrong("`side` is none of both, server and client")),
        };
        Ok(Self {
            name: { word("name") }
                .ok_or_else(|| wrong("`name` is missing"))?
                .to_owned(),
            version: word("version").unwrap_or("0.0.0").to_owned(),
            module: module.to_owned(),
            side,
            synced: { table.get("synced") }.and_then(toml::Value::as_bool) == Some(true),
        })
    }

    /// Reads the file of a package and the module it names.
    pub fn load(package: &Path) -> Result<(Self, Vec<u8>), ModuleError> {
        let read = |name: &str| {
            // Neither out of the package nor from somewhere else.
            let plain = { Path::new(name).components() }
                .all(|c| matches!(c, std::path::Component::Normal(_)));
            if !plain {
                return Err(ModuleError::Manifest(format!(
                    "`{name}` is no file of the package"
                )));
            }
            let path = package.join(name);
            std::fs::read(&path).map_err(|e| ModuleError::File(name.to_owned(), e))
        };
        let text = read(FILE)?;
        let manifest = Self::parse(&String::from_utf8_lossy(&text))?;
        let module = read(&manifest.module)?;
        Ok((manifest, module))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest() {
        let read = Manifest::parse(
            "name = \"Lamps\"\nversion = \"1.2.0\"\napi = \"0.1\"\nmodule = \"lamps.wasm\"\nside = \"server\"\nsynced = true",
        );
        let manifest = read.expect("a good one");
        assert_eq!(
            (manifest.name.as_str(), manifest.side),
            ("Lamps", Side::Server)
        );
        assert!(manifest.synced);
        assert!(manifest.side.runs(true, true) && manifest.side.runs(false, false));
        assert!(!manifest.side.runs(false, true));
    }

    #[test]
    fn what_is_wrong_is_said() {
        for (text, what) in [
            ("name = 1 2", "manifest"),
            ("name = \"a\"\nmodule = \"a.wasm\"", "`api`"),
            ("name = \"a\"\napi = \"9.0\"\nmodule = \"a.wasm\"", "9.0"),
            ("name = \"a\"\napi = \"0.1\"", "`module`"),
            (
                "name = \"a\"\napi = \"0.1\"\nmodule = \"a.wasm\"\nside = \"x\"",
                "`side`",
            ),
        ] {
            let error = Manifest::parse(text).expect_err(text).to_string();
            assert!(error.contains(what), "{error}");
        }
    }

    #[test]
    fn a_module_lies_in_its_package() {
        let folder = std::env::temp_dir().join(format!("abyssal-manifest-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let text = "name = \"a\"\napi = \"0.1\"\nmodule = \"../a.wasm\"";
        std::fs::write(folder.join(FILE), text).expect("a file");
        let error = Manifest::load(&folder).expect_err("outside");
        assert!(matches!(error, ModuleError::Manifest(_)), "{error}");
        let _ = std::fs::remove_dir_all(&folder);
    }
}

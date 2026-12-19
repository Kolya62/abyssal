// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Embeds `i18n/languages.toml` and every `i18n/<code>/*.ftl` file into the
//! crate, so the binary carries abyssal's own strings for all languages.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize)]
struct Languages {
    language: Vec<Language>,
}

#[derive(serde::Deserialize)]
struct Language {
    code: String,
    original: String,
    native: String,
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let i18n = manifest.join("../../i18n");
    let list_path = i18n.join("languages.toml");
    println!("cargo::rerun-if-changed={}", i18n.display());
    let list: Languages =
        toml::from_str(&std::fs::read_to_string(&list_path).expect("read i18n/languages.toml"))
            .expect("parse i18n/languages.toml");

    let mut out = String::from(
        "/// Languages: (code, original identifier, native name, Fluent sources).\npub static LANGUAGES: &[(&str, &str, &str, &[&str])] = &[\n",
    );
    for lang in &list.language {
        let dir = i18n.join(&lang.code);
        println!("cargo::rerun-if-changed={}", dir.display());
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "ftl"))
            .collect();
        files.sort();
        let sources: Vec<String> = files
            .iter()
            .map(|f| format!("include_str!({:?})", absolute(f)))
            .collect();
        writeln!(
            out,
            "    ({:?}, {:?}, {:?}, &[{}]),",
            lang.code,
            lang.original,
            lang.native,
            sources.join(", ")
        )
        .expect("write to string");
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo")).join("i18n_data.rs");
    std::fs::write(dest, out).expect("write generated i18n data");
}

fn absolute(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

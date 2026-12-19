// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask i18n-check`.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Languages {
    language: Vec<Language>,
}

#[derive(Debug, Deserialize)]
struct Language {
    code: String,
}

/// Source language whose message ids every other language must match.
const SOURCE: &str = "en";

pub fn check(root: &Path) -> Result<()> {
    let i18n = root.join("i18n");
    let list: Languages = toml::from_str(
        &std::fs::read_to_string(i18n.join("languages.toml"))
            .context("reading i18n/languages.toml")?,
    )?;
    let source = message_ids(&i18n.join(SOURCE))?;
    let mut problems = Vec::new();
    let mut review = 0;
    for lang in &list.language {
        let dir = i18n.join(&lang.code);
        if !dir.is_dir() {
            problems.push(format!(
                "{}: folder i18n/{} is missing",
                lang.code, lang.code
            ));
            continue;
        }
        let ids = message_ids(&dir)?;
        for missing in source.ids.difference(&ids.ids) {
            problems.push(format!("{}: missing `{missing}`", lang.code));
        }
        for extra in ids.ids.difference(&source.ids) {
            problems.push(format!(
                "{}: `{extra}` does not exist in {SOURCE}",
                lang.code
            ));
        }
        review += ids.review;
    }
    log(&format!(
        "i18n: {} languages, {} messages, {} marked for review",
        list.language.len(),
        source.ids.len(),
        review
    ));
    if problems.is_empty() {
        Ok(())
    } else {
        for p in &problems {
            log(p);
        }
        bail!("{} i18n problems", problems.len())
    }
}

struct Ids {
    ids: BTreeSet<String>,
    review: usize,
}

/// Collects Fluent message ids (`id = …` at the start of a line) from every
/// `.ftl` file in `dir`, and counts `# review` markers.
fn message_ids(dir: &Path) -> Result<Ids> {
    let mut ids = Ids {
        ids: BTreeSet::new(),
        review: 0,
    };
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "ftl") {
            continue;
        }
        let text = std::fs::read_to_string(&path)?;
        for line in text.lines() {
            if line.trim() == "# review" {
                ids.review += 1;
            }
            let Some((id, _)) = line.split_once('=') else {
                continue;
            };
            let id = id.trim_end();
            let is_id = id.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if is_id && !line.starts_with(char::is_whitespace) {
                ids.ids.insert(id.to_owned());
            }
        }
    }
    Ok(ids)
}

#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn log(message: &str) {
    eprintln!("{message}");
}

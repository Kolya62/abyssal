// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Location names: random names from the name pools, name formats and
//! display names.
//!
//! Rules: `docs/specs/campaign-map.md` §3.5.

use abyssal_core::collections::HashMap;

use abyssal_core::random::MtRandom;
use abyssal_l10n::TextStore;

use super::content::LocationTypeDef;

/// The texts the map needs.
pub trait MapTexts {
    /// True if the **English** texts have `key` (name pools ignore the
    /// selected language).
    fn english_has(&self, key: &str) -> bool;
    /// Every variant of `key` in the current language only (no English
    /// fallback; name formats).
    fn current_variants(&self, key: &str) -> Vec<String>;
    /// `key` in the current language with English fallback.
    fn text(&self, key: &str) -> Option<String>;
    /// Lines of a legacy name file (`namefile`).
    fn name_file_lines(&self, _path: &str) -> Vec<String> {
        Vec::new()
    }
}

/// [`MapTexts`] over the English store and the current language's store
/// (the same store when the current language is English).
#[derive(Debug, Clone, Copy)]
pub struct StoreTexts<'a> {
    /// Texts built for English.
    pub english: &'a TextStore,
    /// Texts built for the current language.
    pub current: &'a TextStore,
}

impl MapTexts for StoreTexts<'_> {
    fn english_has(&self, key: &str) -> bool {
        self.english.has_in_selected(key)
    }

    fn current_variants(&self, key: &str) -> Vec<String> {
        if !self.current.has_in_selected(key) {
            return Vec::new();
        }
        self.current
            .variants(key)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn text(&self, key: &str) -> Option<String> {
        self.current.get_pinned(key).map(str::to_owned)
    }
}

/// [`MapTexts`] from plain key lists (tests, tools). Keys compare
/// case-insensitively.
#[derive(Debug, Clone, Default)]
pub struct SimpleTexts {
    /// English texts: key → variants.
    pub english: HashMap<String, Vec<String>>,
    /// Current-language texts (empty = English is current).
    pub current: HashMap<String, Vec<String>>,
}

impl SimpleTexts {
    /// Adds an English text.
    pub fn add_english(&mut self, key: &str, text: &str) {
        self.english
            .entry(key.to_lowercase())
            .or_default()
            .push(text.to_owned());
    }

    fn current_map(&self) -> &HashMap<String, Vec<String>> {
        if self.current.is_empty() {
            &self.english
        } else {
            &self.current
        }
    }
}

impl MapTexts for SimpleTexts {
    fn english_has(&self, key: &str) -> bool {
        self.english.contains_key(&key.to_lowercase())
    }

    fn current_variants(&self, key: &str) -> Vec<String> {
        self.current_map()
            .get(&key.to_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    fn text(&self, key: &str) -> Option<String> {
        let key = key.to_lowercase();
        self.current_map()
            .get(&key)
            .or_else(|| self.english.get(&key))
            .and_then(|v| v.first().cloned())
    }
}

/// The name parts a random name sets (§3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamePick {
    /// New name identifier.
    pub name_identifier: String,
    /// New format index; `None` = unchanged.
    pub format_index: Option<i32>,
    /// Raw name (legacy name files).
    pub raw_name: Option<String>,
}

fn format_key(type_id: &str) -> String {
    format!("LocationNameFormat.{type_id}")
}

/// A random name for a location of type `ty` (§3.5), drawing from `g`.
/// `used_ids` and `used_names` are the name identifiers and display names of
/// the locations currently in the map's list.
pub fn random_name(
    ty: &LocationTypeDef,
    g: &mut MtRandom,
    used_ids: &[&str],
    used_names: &[&str],
    texts: &dyn MapTexts,
) -> NamePick {
    if let Some(forced) = &ty.forced_name {
        return NamePick {
            name_identifier: forced.clone(),
            format_index: None,
            raw_name: None,
        };
    }
    let mut pool: Vec<String> = Vec::new();
    for n in &ty.name_identifiers {
        let mut i = 0;
        loop {
            let key = format!("LocationName.{n}.{i}");
            if !texts.english_has(&key) {
                break;
            }
            pool.push(key);
            i += 1;
        }
        if i == 0 {
            tracing::error!(
                "map: no location names for \"{n}\" (type \"{}\")",
                ty.identifier
            );
        }
    }
    let pick = |g: &mut MtRandom, list: &[String]| -> String {
        let n = i32::try_from(list.len()).unwrap_or(i32::MAX);
        let idx = usize::try_from(g.next_int() % n).unwrap_or(0);
        list[idx].clone()
    };
    let formats = texts.current_variants(&format_key(&ty.identifier));
    let format_draw = |g: &mut MtRandom| -> Option<i32> {
        (!formats.is_empty())
            .then(|| g.next_int() % i32::try_from(formats.len()).unwrap_or(i32::MAX))
    };
    if !pool.is_empty() {
        let unused: Vec<String> = pool
            .iter()
            .filter(|p| !used_ids.iter().any(|u| u.eq_ignore_ascii_case(p)))
            .cloned()
            .collect();
        let name = if unused.is_empty() {
            pick(g, &pool)
        } else {
            pick(g, &unused)
        };
        return NamePick {
            name_identifier: name,
            format_index: format_draw(g),
            raw_name: None,
        };
    }
    let lines: Vec<String> = ty
        .name_file
        .as_deref()
        .map(|f| texts.name_file_lines(f))
        .unwrap_or_default();
    if lines.is_empty() {
        tracing::error!("map: location type \"{}\" has no names", ty.identifier);
        return NamePick {
            name_identifier: "none".to_owned(),
            format_index: format_draw(g),
            raw_name: Some("none".to_owned()),
        };
    }
    let unused: Vec<String> = lines
        .iter()
        .filter(|l| !used_names.iter().any(|u| u == *l))
        .cloned()
        .collect();
    let raw = if unused.is_empty() {
        pick(g, &lines)
    } else {
        pick(g, &unused)
    };
    NamePick {
        name_identifier: raw.clone(),
        format_index: format_draw(g),
        raw_name: Some(raw),
    }
}

/// Display name of a location (§3.5 "Display name").
pub fn display_name(
    ty: Option<&LocationTypeDef>,
    name_identifier: &str,
    raw_name: Option<&str>,
    format_index: i32,
    texts: &dyn MapTexts,
) -> String {
    let name = match raw_name {
        Some(r) => r.to_owned(),
        None => texts
            .text(name_identifier)
            .unwrap_or_else(|| name_identifier.to_owned()),
    };
    let Some(ty) = ty else { return name };
    let formats = texts.current_variants(&format_key(&ty.identifier));
    if formats.is_empty() || format_index < 0 {
        return name;
    }
    let n = i32::try_from(formats.len()).unwrap_or(i32::MAX);
    let f = &formats[usize::try_from(format_index % n).unwrap_or(0)];
    f.replace("[name]", &name)
}

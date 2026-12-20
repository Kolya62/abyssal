// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Name tables and name generation.
//! Rules: docs/specs/character-info.md §5.3.

use abyssal_core::random::{GameRng, range_i32};
use abyssal_xml::{Element, values};

/// One entry of a name group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameEntry {
    /// Required head tags, lower-cased (empty = always).
    pub tags: Vec<String>,
    /// `value`.
    pub value: String,
}

/// A name table: a format with `[group]` placeholders and the groups'
/// entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NameTable {
    /// `format` (default empty).
    pub format: String,
    /// Groups by element name (lower-cased), in order of first appearance.
    pub groups: Vec<(String, Vec<NameEntry>)>,
}

impl NameTable {
    /// Reads a names file's root element (§5.3 steps 4–5).
    pub fn read(root: &Element) -> Self {
        let mut groups: Vec<(String, Vec<NameEntry>)> = Vec::new();
        for child in &root.children {
            let key = child.name.to_lowercase();
            let entry = NameEntry {
                tags: values::identifier_list(child.attr("tags").unwrap_or(""))
                    .map(str::to_lowercase)
                    .collect(),
                value: child.attr("value").unwrap_or("").to_owned(),
            };
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, list)) => list.push(entry),
                None => groups.push((key, vec![entry])),
            }
        }
        Self {
            format: root.attr("format").unwrap_or("").to_owned(),
            groups,
        }
    }

    /// The legacy table from two text files (§5.3 step 3): format
    /// `[firstname] [lastname]`, one untagged entry per line.
    pub fn legacy(first_names: &str, last_names: &str) -> Self {
        let lines = |text: &str| -> Vec<NameEntry> {
            text.lines()
                .map(|l| NameEntry {
                    tags: Vec::new(),
                    value: l.trim_end_matches('\r').to_owned(),
                })
                .collect()
        };
        Self {
            format: "[firstname] [lastname]".to_owned(),
            groups: vec![
                ("firstname".to_owned(), lines(first_names)),
                ("lastname".to_owned(), lines(last_names)),
            ],
        }
    }

    /// The candidates of a group for a head (entries whose tags are all in
    /// `head_tags`), in table order.
    pub fn candidates<'a>(&'a self, group: &str, head_tags: &[String]) -> Vec<&'a str> {
        self.groups
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(group))
            .map(|(_, list)| {
                list.iter()
                    .filter(|e| e.tags.iter().all(|t| head_tags.iter().any(|h| h == t)))
                    .map(|e| e.value.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Generates a name (§5.3 step 6): for every group in order one
    /// `GetRandom` draw on `rng` (none for an empty candidate list), and
    /// every `[group]` replaced case-insensitively. `head_tags` lower-case.
    pub fn generate(&self, head_tags: &[String], rng: &mut impl GameRng) -> String {
        let mut name = self.format.clone();
        for (group, _) in &self.groups {
            let list = self.candidates(group, head_tags);
            let pick = if list.is_empty() {
                ""
            } else {
                let i = range_i32(rng, 0, list.len() as i32).clamp(0, list.len() as i32 - 1);
                list[i as usize]
            };
            name = replace_ignore_case(&name, &format!("[{group}]"), pick);
        }
        name
    }
}

/// Replaces every occurrence of `pattern` (ASCII case-insensitive).
fn replace_ignore_case(text: &str, pattern: &str, with: &str) -> String {
    if pattern.is_empty() {
        return text.to_owned();
    }
    let lower = text.to_ascii_lowercase();
    let pat = pattern.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut from = 0;
    while let Some(pos) = lower[from..].find(&pat) {
        let at = from + pos;
        out.push_str(&text[last..at]);
        out.push_str(with);
        last = at + pat.len();
        from = last;
    }
    out.push_str(&text[last..]);
    out
}

/// Where a species' names come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeciesNames {
    /// One table for every head (`<names path>` or the vanilla fallback).
    Table(NameTable),
    /// Legacy `<name firstname lastname>` text files, resolved per head
    /// preset (the paths use `[VAR]`s): one table per preset.
    PerPreset(Vec<NameTable>),
}

impl SpeciesNames {
    /// The table for head preset `preset`.
    pub fn table(&self, preset: usize) -> Option<&NameTable> {
        match self {
            Self::Table(t) => Some(t),
            Self::PerPreset(v) => v.get(preset),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    /// A stub stream returning fixed doubles and counting draws.
    struct Fixed(Vec<f64>, usize);
    impl GameRng for Fixed {
        fn next_double(&mut self) -> f64 {
            let v = self.0.get(self.1).copied().unwrap_or(0.0);
            self.1 += 1;
            v
        }
        fn next_below(&mut self, max: i32) -> i32 {
            (self.next_double() * f64::from(max)) as i32
        }
    }

    const NAMES: &str = r#"<names format="[FirstName] [lastname] [FIRSTNAME]">
        <firstname value="Sam"/>
        <firstname tags="female" value="Ann"/>
        <FirstName tags="male" value="Bob"/>
        <title tags="nobody" value="Sir"/>
        <lastname value="Smith"/>
        <lastname value="Jones"/>
        <middle value="X"/>
      </names>"#;

    fn table() -> NameTable {
        NameTable::read(&Document::parse(NAMES).unwrap().root)
    }

    #[test]
    fn groups_in_first_appearance_order() {
        let t = table();
        let keys: Vec<_> = t.groups.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["firstname", "title", "lastname", "middle"]);
        let male = ["head1".to_owned(), "male".to_owned()];
        assert_eq!(t.candidates("firstname", &male), ["Sam", "Bob"]);
        assert!(t.candidates("title", &male).is_empty());
    }

    #[test]
    fn draws_per_group_even_when_unused_and_none_for_empty() {
        let t = table();
        let male = ["male".to_owned()];
        // firstname (0.6 of 2 → Bob), title (empty: no draw), lastname
        // (0.9 of 2 → Jones), middle (draw although not in the format).
        let mut rng = Fixed(vec![0.6, 0.9, 0.1], 0);
        let name = t.generate(&male, &mut rng);
        assert_eq!(name, "Bob Jones Bob");
        assert_eq!(rng.1, 3);
    }

    #[test]
    fn legacy_tables() {
        let t = NameTable::legacy("A\r\nB\n", "C\n");
        let mut rng = Fixed(vec![0.9, 0.0], 0);
        assert_eq!(t.generate(&[], &mut rng), "B C");
        assert_eq!(rng.1, 2);
        assert_eq!(replace_ignore_case("[A][a]x", "[a]", "1"), "11x");
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Key → command bindings (`<debugconsolemapping>`).
//! Rules: docs/specs/debug-console.md §9.

use abyssal_config::keys::{MOUSE_BUTTONS, key_code, key_name, normalize};

/// Bindings by written key name, in insertion order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bindings {
    entries: Vec<(String, String)>,
}

impl Bindings {
    /// Builds the bindings from config entries (`key`, `command`): keys
    /// parsed like key bindings with "no key" as the fall-back; entries
    /// without a key or command are skipped; a later entry for the same
    /// key replaces an earlier one.
    pub fn from_config(entries: &[(String, String)]) -> Self {
        let mut b = Self::default();
        for (key, command) in entries {
            let key = normalize(key, "");
            if key.is_empty() || command.is_empty() {
                continue;
            }
            b.set(key, command.clone());
        }
        b
    }

    fn set(&mut self, key: String, command: String) {
        match self.entries.iter_mut().find(|(k, _)| *k == key) {
            Some(e) => e.1 = command,
            None => self.entries.push((key, command)),
        }
    }

    /// The bindings as config entries.
    pub fn entries(&self) -> &[(String, String)] {
        &self.entries
    }

    /// `bindkey`: keyboard key name (ignoring case), else a mouse button
    /// name (ignoring case). Returns the written key name.
    pub fn bind(&mut self, key: &str, command: &str) -> Option<String> {
        let name = parse_key(key)?;
        self.set(name.clone(), command.to_owned());
        Some(name)
    }

    /// `unbindkey`: true if a binding was removed.
    pub fn unbind(&mut self, key: &str) -> bool {
        let Some(name) = parse_key(key) else {
            return false;
        };
        let before = self.entries.len();
        self.entries.retain(|(k, _)| *k != name);
        self.entries.len() != before
    }

    /// Commands of the bindings whose keys were hit (written key names).
    pub fn fired<'a>(&'a self, hits: &'a [String]) -> impl Iterator<Item = &'a str> + 'a {
        self.entries
            .iter()
            .filter(|(k, _)| hits.iter().any(|h| h.eq_ignore_ascii_case(k)))
            .map(|(_, c)| c.as_str())
    }
}

/// A key name as `bindkey` accepts it.
pub fn parse_key(key: &str) -> Option<String> {
    if let Some(code) = key_code(key) {
        return key_name(code);
    }
    MOUSE_BUTTONS
        .iter()
        .find(|m| m.eq_ignore_ascii_case(key.trim()))
        .map(|m| (*m).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_parsing_skips_and_replaces() {
        let entries = [
            ("g", "heal"),
            ("NotAKey", "kill"),
            ("H", ""),
            ("G", "godmode"),
            ("primarymouse", "fire"),
            ("PrimaryMouse", "explosion"),
        ]
        .map(|(k, c)| (k.to_owned(), c.to_owned()));
        let b = Bindings::from_config(&entries);
        // Mouse names are exact in the config (key-bindings.md §5.3).
        assert_eq!(
            b.entries(),
            [
                ("G".to_owned(), "godmode".to_owned()),
                ("PrimaryMouse".to_owned(), "explosion".to_owned())
            ]
        );
    }

    #[test]
    fn bindkey_parsing_and_firing() {
        let mut b = Bindings::default();
        assert_eq!(b.bind("f4", "heal").as_deref(), Some("F4"));
        assert_eq!(
            b.bind("secondarymouse", "fire").as_deref(),
            Some("SecondaryMouse")
        );
        assert_eq!(b.bind("nonsense", "x"), None);
        let hits = vec!["F4".to_owned()];
        assert_eq!(b.fired(&hits).collect::<Vec<_>>(), ["heal"]);
        assert!(b.unbind("F4"));
        assert!(!b.unbind("F4"));
    }
}

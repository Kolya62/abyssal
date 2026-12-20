// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The console input's history (Up/Down).
//! Rules: docs/specs/debug-console.md §4.2.

/// Slots in total, the draft slot included.
pub const SLOTS: usize = 64;

/// Slot 0 holds the text being typed; slots 1… the submitted lines, newest
/// first. Navigation wraps around and never returns to slot 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    lines: Vec<String>,
    edits: Vec<Option<String>>,
    index: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            lines: vec![String::new()],
            edits: vec![None],
            index: 0,
        }
    }
}

impl History {
    /// Stored lines, newest first (without the draft slot).
    pub fn lines(&self) -> &[String] {
        &self.lines[1..]
    }

    /// Navigation back to slot 0, local edits dropped.
    pub fn reset(&mut self) {
        self.index = 0;
        self.edits = vec![None; self.lines.len()];
    }

    /// Stores a submitted line (Enter).
    pub fn store(&mut self, line: &str) {
        self.reset();
        // Matches original behaviour: the part after the first `;` must
        // not be blank (the chat history's prefix rule).
        let message = line.split_once(';').map_or(line, |(_, m)| m);
        if message.trim().is_empty() || self.lines.get(1).is_some_and(|l| l == line) {
            return;
        }
        self.lines.insert(1, line.to_owned());
        self.lines.truncate(SLOTS);
        self.edits = vec![None; self.lines.len()];
    }

    fn shown(&self, i: usize) -> String {
        self.edits[i]
            .clone()
            .unwrap_or_else(|| self.lines[i].clone())
    }

    /// Up (older) or Down (newer) from `current`; the new input text, or
    /// `None` to leave it unchanged.
    pub fn navigate(&mut self, current: &str, up: bool) -> Option<String> {
        let n = self.lines.len();
        if n <= 1 {
            return None;
        }
        self.edits[self.index] = Some(current.to_owned());
        let browsing = self.index != 0;
        let mut i = self.index;
        for _ in 0..n {
            i = if up {
                if i + 1 >= n { 1 } else { i + 1 }
            } else if i <= 1 {
                n - 1
            } else {
                i - 1
            };
            if !(browsing && self.shown(i) == current) {
                break;
            }
        }
        self.index = i;
        Some(self.shown(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worked_example_wraps_through_the_lines() {
        // §15.4.
        let mut h = History::default();
        for l in ["heal", "godmode", "fixwalls"] {
            h.store(l);
        }
        let mut text = String::new();
        let mut seen = Vec::new();
        for _ in 0..4 {
            text = h.navigate(&text, true).unwrap();
            seen.push(text.clone());
        }
        assert_eq!(seen, ["fixwalls", "godmode", "heal", "fixwalls"]);
        // A new message resets the navigation to the newest line.
        h.reset();
        assert_eq!(h.navigate("", true).as_deref(), Some("fixwalls"));
    }

    #[test]
    fn store_rules() {
        let mut h = History::default();
        h.store("r; ");
        h.store("   ");
        assert!(h.lines().is_empty());
        h.store("heal");
        h.store("heal");
        assert_eq!(h.lines(), ["heal"]);
        for i in 0..100 {
            h.store(&format!("l{i}"));
        }
        assert_eq!(h.lines().len(), SLOTS - 1);
        assert_eq!(h.lines()[0], "l99");
    }

    #[test]
    fn down_wraps_to_the_oldest_and_draft_is_lost() {
        let mut h = History::default();
        assert_eq!(h.navigate("abc", true), None);
        assert_eq!(h.navigate("abc", false), None);
        h.store("a");
        h.store("b");
        assert_eq!(h.navigate("draft", false).as_deref(), Some("a"));
        assert_eq!(h.navigate("a", false).as_deref(), Some("b"));
        assert_eq!(h.navigate("b", false).as_deref(), Some("a"));
    }

    #[test]
    fn local_edits_and_equal_slots() {
        let mut h = History::default();
        h.store("x");
        h.store("x2");
        h.store("x");
        // Lines newest first: x, x2, x.
        assert_eq!(h.navigate("", true).as_deref(), Some("x"));
        // The next slot equals the current text: skipped while browsing.
        assert_eq!(h.navigate("x", true).as_deref(), Some("x2"));
        // A local edit is kept for its slot.
        assert_eq!(h.navigate("x2 edited", false).as_deref(), Some("x"));
        assert_eq!(h.navigate("x", true).as_deref(), Some("x2 edited"));
    }
}

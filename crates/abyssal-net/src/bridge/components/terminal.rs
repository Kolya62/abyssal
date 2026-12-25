// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a terminal that has just appeared already says: one event for each line.
//!
//! Rules: `docs/specs/net-client-simulation.md`, "Item components" §2.

use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::{EntityId, Simulation};

/// The most characters in one event (UTF-16 units, as everywhere on a terminal).
const MOST: usize = 200;

/// The lines of a terminal that a client cannot know: it writes the welcome message itself.
#[must_use]
pub fn past_lines(sim: &Simulation, item: EntityId, index: usize) -> Vec<String> {
    let logic = sim.net_entity(item).and_then(|e| sim.net_logic(e, index));
    let Some(Logic::Terminal(terminal)) = logic else {
        return Vec::new();
    };
    let own = terminal.history.iter().filter(|line| !line.welcome);
    own.flat_map(|line| parts(&line.text)).collect()
}

/// Cuts a long line, between two words if it can.
fn parts(line: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut size = 0;
    for word in line.split_inclusive(' ') {
        let length = word.encode_utf16().count();
        if size > 0 && size + length > MOST {
            parts.push(String::new());
            size = 0;
        }
        for c in word.chars() {
            if size + c.len_utf16() > MOST {
                parts.push(String::new());
                size = 0;
            }
            size += c.len_utf16();
            if let Some(part) = parts.last_mut() {
                part.push(c);
            }
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_are_cut_between_words() {
        assert_eq!(parts("short"), ["short"]);
        assert_eq!(parts(""), [""]);
        let words = "seven77 ".repeat(60);
        let cut = parts(&words);
        assert_eq!(cut.concat(), words);
        assert_eq!(cut.len(), 3);
        assert!(cut.iter().all(|p| p.len() <= MOST && p.ends_with(' ')));
        let word = "ж".repeat(450);
        let cut = parts(&word);
        let lengths: Vec<usize> = cut.iter().map(|p| p.chars().count()).collect();
        assert_eq!(lengths, [200, 200, 50]);
    }
}

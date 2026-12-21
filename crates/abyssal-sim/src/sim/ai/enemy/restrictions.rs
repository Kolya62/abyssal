// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The monster targeting restriction set of the debug console: flag
//! parsing, the toggle and the formatting.
//!
//! Rules: docs/specs/debug-console.md §10.12.6; the targeting side is
//! docs/specs/ai-enemy.md §6.2 filter 3.

/// Monsters skip player-controlled characters (and items they own).
pub const PLAYER_CHARACTERS: u32 = 1;
/// Monsters skip everything in a player submarine.
pub const PLAYER_SUBMARINES: u32 = 2;

const NAMES: [(&str, u32); 3] = [
    ("None", 0),
    ("PlayerCharacters", PLAYER_CHARACTERS),
    ("PlayerSubmarines", PLAYER_SUBMARINES),
];

/// Parses a flags-enum token (§10.12.6): a number (starting with a digit,
/// `+` or `-`) gives its bits as they are; otherwise comma-separated names,
/// each trimmed and matched ignoring case. `None` when it does not parse
/// (unknown name, empty piece, trailing comma, bad number).
pub fn parse(token: &str) -> Option<u32> {
    let t = token.trim();
    let first = t.chars().next()?;
    if first.is_ascii_digit() || first == '+' || first == '-' {
        return t.parse::<i32>().ok().map(|v| v as u32);
    }
    let mut bits = 0;
    for piece in t.split(',') {
        let piece = piece.trim();
        let (_, v) = NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(piece))?;
        bits |= v;
    }
    Some(bits)
}

/// The toggle every restriction command goes through: an empty argument
/// set clears; a set fully contained is removed; otherwise it is added.
pub fn toggle(current: u32, argument: u32) -> u32 {
    if argument == 0 {
        0
    } else if current & argument == argument {
        current & !argument
    } else {
        current | argument
    }
}

/// The set as the original writes it: `None`, the flag names joined by
/// ", ", or the plain number when unknown bits are set.
pub fn format(set: u32) -> String {
    if set == 0 {
        return "None".to_owned();
    }
    if set & !(PLAYER_CHARACTERS | PLAYER_SUBMARINES) != 0 {
        return (set as i32).to_string();
    }
    NAMES
        .iter()
        .filter(|(_, v)| *v != 0 && set & v == *v)
        .map(|(n, _)| *n)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// debug-console.md §10.12.6 worked example (test plan item 10c).
    #[test]
    fn worked_example_sequence() {
        let mut set = 0;
        set = toggle(set, PLAYER_CHARACTERS);
        assert_eq!(format(set), "PlayerCharacters");
        set = toggle(set, parse("playersubmarines,playercharacters").unwrap());
        assert_eq!(format(set), "PlayerCharacters, PlayerSubmarines");
        set = toggle(set, parse("playersubmarines,playercharacters").unwrap());
        assert_eq!(format(set), "None");
        set = toggle(set, PLAYER_SUBMARINES);
        assert_eq!(format(set), "PlayerSubmarines");
        // No argument: toggles the current set, which clears it.
        set = toggle(set, set);
        assert_eq!(format(set), "None");
    }

    #[test]
    fn partial_set_is_completed_and_numbers_keep_bits() {
        assert_eq!(toggle(PLAYER_CHARACTERS, 3), 3);
        assert_eq!(toggle(3, 0), 0);
        assert_eq!(parse("3"), Some(3));
        assert_eq!(parse("+2"), Some(2));
        let s = toggle(0, parse("4").unwrap());
        assert_eq!(format(s), "4");
        assert_eq!(format(toggle(s, PLAYER_CHARACTERS)), "5");
        assert_eq!(parse("None"), Some(0));
        assert_eq!(parse("PLAYERCHARACTERS,None"), Some(1));
    }

    #[test]
    fn bad_tokens_fail() {
        assert_eq!(parse("PlayerCharacters,"), None, "trailing comma");
        assert_eq!(parse("players"), None);
        assert_eq!(parse(",PlayerSubmarines"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("1x"), None);
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lines typed into a console.
//! Rules: `docs/specs/debug-console.md` §4.4.

/// Splits a line into tokens: quotes group spaces, `\` escapes the next
/// `\` or `"` (an escaped ordinary character is dropped), whitespace-only
/// tokens disappear.
pub fn split_command(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut escaping = false;
    for c in line.trim().chars() {
        match c {
            '\\' if !escaping => {
                escaping = true;
                continue;
            }
            '\\' => current.push('\\'),
            '"' if escaping => current.push('"'),
            '"' => quoted = !quoted,
            ' ' if !quoted => tokens.push(std::mem::take(&mut current)),
            _ if escaping => {}
            _ => current.push(c),
        }
        escaping = false;
    }
    tokens.push(current);
    tokens.retain(|t| !t.trim().is_empty());
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_hold_words_together() {
        assert_eq!(
            split_command(r#" kick  "Ann B" being "very  rude" "#),
            ["kick", "Ann B", "being", "very  rude"]
        );
        assert!(split_command("  ").is_empty());
    }
}

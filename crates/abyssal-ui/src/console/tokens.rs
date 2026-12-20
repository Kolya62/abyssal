// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Splitting a console line into tokens.
//! Rules: docs/specs/debug-console.md §4.4.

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

/// Re-joins tokens with single spaces, quoting those that contain a space
/// (completion, §4.3).
pub fn join_quoted<S: AsRef<str>>(tokens: &[S]) -> String {
    tokens
        .iter()
        .map(|t| quote(t.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Wraps a token in quotes if it contains a space.
pub fn quote(token: &str) -> String {
    if token.contains(' ') {
        format!("\"{token}\"")
    } else {
        token.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(s: &str) -> Vec<String> {
        split_command(s)
    }

    #[test]
    fn quotes_escapes_and_whitespace_tokens() {
        assert_eq!(split("  spawnitem  revolver "), ["spawnitem", "revolver"]);
        assert_eq!(
            split(r#"give "Harpoon Gun" 2"#),
            ["give", "Harpoon Gun", "2"]
        );
        // An unclosed quote runs to the end.
        assert_eq!(split(r#"say "a b c"#), ["say", "a b c"]);
        assert_eq!(split(r#"a \"b\""#), ["a", "\"b\""]);
        assert_eq!(split(r"a \\b"), ["a", "\\b"]);
        // An escaped ordinary character is dropped.
        assert_eq!(split(r"x\ay"), ["xy"]);
        // A space outside quotes ends the token even when escaped.
        assert_eq!(split(r"a\ b"), ["a", "b"]);
        // Whitespace-only quoted tokens disappear.
        assert_eq!(split(r#"a " " b"#), ["a", "b"]);
        assert_eq!(split(r#"ab"c d"e"#), ["abc de"]);
        assert!(split(r#""""#).is_empty());
    }

    #[test]
    fn join_quotes_spaces() {
        assert_eq!(
            join_quoted(&["give", "Harpoon Gun"]),
            r#"give "Harpoon Gun""#
        );
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Texts a server sends as keys with values, put into words in the reader's language.
//!
//! Rules: `docs/specs/net-lobby.md` §6. `Key~[name]=value~[other]=§Key2` stands for the text of
//! `Key` with `[name]` replaced by the value and `[other]` by the text of `Key2`. Several of them
//! are joined by `/`; a part `[name]=…` is not shown but fills `[name]` in the later ones.

/// The most characters of one part that is looked up.
const LONGEST_KEY: usize = 200;

/// The words of a server's message. `get` looks up a game text. What is no message of this kind,
/// like what players write, comes back unchanged (without markup).
#[must_use]
pub fn server_message(message: &str, get: &dyn Fn(&str) -> Option<String>) -> String {
    let mut known: Vec<(String, String)> = Vec::new();
    let mut out = String::new();
    let mut translated = false;
    for part in message.split('/') {
        let part = part.strip_suffix('~').unwrap_or(part);
        let (name, mut text) = match definition(part) {
            Some((name, text)) => (Some(name), text.to_owned()),
            None => (None, part.to_owned()),
        };
        for (variable, value) in &known {
            text = text.replace(variable, value);
        }
        let mut pieces = text.split('~');
        let key = pieces.next().unwrap_or_default();
        let found = (!key.contains(' ') && key.len() <= LONGEST_KEY)
            .then(|| get(key))
            .flatten();
        let text = match found {
            Some(mut words) => {
                translated = true;
                for (variable, value) in pieces.filter_map(|p| p.split_once('=')) {
                    let value = match value.strip_prefix('§') {
                        Some(key) => get(key).unwrap_or_else(|| key.to_owned()),
                        None => value.to_owned(),
                    };
                    words = words.replace(variable, &value);
                }
                words
            }
            None => text,
        };
        match name {
            Some(name) => known.push((name.to_owned(), text)),
            None => out.push_str(&text),
        }
    }
    plain(if translated { &out } else { message })
}

/// `[name]=text`.
fn definition(part: &str) -> Option<(&str, &str)> {
    let (name, text) = part.split_once('=')?;
    let inner = name.strip_prefix('[')?.strip_suffix(']')?;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_');
    (!inner.is_empty() && inner.chars().all(plain)).then_some((name, text))
}

/// The text without the marks around coloured or clickable words (`‖color:…‖text‖end‖`).
#[must_use]
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // Every other piece is a mark.
    for (i, piece) in text.split('‖').enumerate() {
        let mark = i % 2 == 1;
        if !mark {
            out.push_str(piece);
        }
    }
    if text.matches('‖').count() % 2 == 1 {
        // Not what it looked like.
        return text.replace('‖', "");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(key: &str) -> Option<String> {
        Some(
            match key {
                "Joined" => "[client] has joined.",
                "Kicked" => "[client] was kicked. [reason]",
                "Reason" => "Reason: [reason]",
                "Spam" => "too much talk",
                _ => return None,
            }
            .to_owned(),
        )
    }

    #[test]
    fn values_and_keys_are_filled_in() {
        let of = |m: &str| server_message(m, &get);
        assert_eq!(
            of("Joined~[client]=‖metadata:1‖Ann‖end‖"),
            "Ann has joined."
        );
        assert_eq!(
            of("Kicked~[client]=Ann~[reason]=§Spam"),
            "Ann was kicked. too much talk"
        );
        assert_eq!(
            of("[x]=Reason~[reason]=§Spam/Kicked~[client]=Ann~[reason]=[x]"),
            "Ann was kicked. Reason: too much talk"
        );
        assert_eq!(of("Spam~"), "too much talk");
    }

    #[test]
    fn what_players_write_stays() {
        let of = |m: &str| server_message(m, &get);
        assert_eq!(of("1/2 of it = 3 ~ [a]"), "1/2 of it = 3 ~ [a]");
        assert_eq!(of("hello"), "hello");
        assert_eq!(of("odd ‖ mark"), "odd  mark");
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Names of new saves.
//! Rules: `docs/specs/save-format.md` §2.3.

use std::path::Path;

/// The name of a save nobody has named; the game shows a text instead.
pub const DEFAULT_NAME: &str = "Save_Default";

/// The name without the characters file names must not have.
#[must_use]
pub fn filter_save_name(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !matches!(
                c,
                '"' | '<' | '>' | '|' | '\0' | ':' | '*' | '?' | '\\' | '/' | ';'
            )
        })
        .filter(|c| !('\u{1}'..='\u{1f}').contains(c))
        .collect()
}

/// `<base>`, else `<base> <i>` for the smallest free i.
#[must_use]
pub fn numbered_save_name(folder: &Path, base: &str) -> String {
    let free = |name: &str| !folder.join(format!("{name}.save")).exists();
    if free(base) {
        return base.to_owned();
    }
    (0..)
        .map(|i| format!("{base} {i}"))
        .find(|n| free(n))
        .unwrap_or_else(|| base.to_owned())
}

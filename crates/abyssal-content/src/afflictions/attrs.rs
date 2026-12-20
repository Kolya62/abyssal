// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lenient attribute getters for affliction elements
//! (`docs/specs/xml-reading.md` §4: names ignore case, a missing or
//! unparsable value gives the default).

use abyssal_xml::{Element, color, values};

/// Attribute access on one element.
#[derive(Clone, Copy)]
pub(crate) struct Attrs<'a>(pub &'a Element);

impl<'a> Attrs<'a> {
    /// Whether the attribute exists.
    pub fn has(&self, name: &str) -> bool {
        self.0.attr(name).is_some()
    }

    /// A raw value.
    pub fn raw(&self, name: &str) -> Option<&'a str> {
        self.0.attr(name)
    }

    /// A float.
    pub fn f32(&self, name: &str, default: f32) -> f32 {
        self.0
            .attr(name)
            .and_then(|v| values::parse_f32(v.trim()).ok())
            .unwrap_or(default)
    }

    /// An integer.
    pub fn i32(&self, name: &str, default: i32) -> i32 {
        self.0
            .attr(name)
            .and_then(|v| values::parse_i32(v).ok())
            .unwrap_or(default)
    }

    /// A boolean.
    pub fn bool(&self, name: &str, default: bool) -> bool {
        self.0
            .attr(name)
            .and_then(|v| values::parse_bool(v).ok())
            .unwrap_or(default)
    }

    /// A string, empty when missing.
    pub fn string(&self, name: &str) -> &'a str {
        self.0.attr(name).unwrap_or("")
    }

    /// An identifier list: trimmed, empty items dropped, lower-cased
    /// (identifiers compare ignoring case).
    pub fn ids(&self, name: &str) -> Vec<String> {
        self.0
            .attr(name)
            .map(|v| {
                values::identifier_list(v)
                    .map(str::to_ascii_lowercase)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A colour (white when malformed).
    pub fn color(&self, name: &str, default: [u8; 4]) -> [u8; 4] {
        self.0
            .attr(name)
            .map(color::parse_color_or_white)
            .unwrap_or(default)
    }
}

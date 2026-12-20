// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Small attribute getters with the lenient rules of
//! `docs/specs/xml-reading.md` §4 (missing or unparsable → default).

use abyssal_xml::{Element, color, values};

/// A float attribute.
pub fn f32_or(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

/// An integer attribute.
pub fn i32_or(el: &Element, name: &str, default: i32) -> i32 {
    el.attr(name)
        .and_then(|v| values::parse_i32(v).ok())
        .unwrap_or(default)
}

/// A boolean attribute (`true`/`false` in any case).
pub fn bool_or(el: &Element, name: &str, default: bool) -> bool {
    el.attr(name)
        .and_then(|v| values::parse_bool(v).ok())
        .unwrap_or(default)
}

/// A two-component vector; a wrong component count gives zero.
pub fn vec2_or(el: &Element, name: &str, default: [f32; 2]) -> [f32; 2] {
    el.attr(name)
        .map(|v| values::parse_vec2(v).unwrap_or([0.0; 2]))
        .unwrap_or(default)
}

/// A four-component vector (at least 3 components, a missing 4th is 0);
/// otherwise zero.
pub fn vec4(value: &str) -> [f32; 4] {
    let parts: Vec<f32> = value
        .split(',')
        .map(|c| values::parse_f32(c.trim()).unwrap_or(0.0))
        .collect();
    match parts.as_slice() {
        [x, y, z] => [*x, *y, *z, 0.0],
        [x, y, z, w, ..] => [*x, *y, *z, *w],
        _ => [0.0; 4],
    }
}

/// A colour attribute (UI style colours give white).
pub fn color_or(el: &Element, name: &str, default: [u8; 4]) -> [u8; 4] {
    el.attr(name)
        .map(color::parse_color_or_white)
        .unwrap_or(default)
}

/// A string attribute, empty if missing.
pub fn str_or<'a>(el: &'a Element, name: &str) -> &'a str {
    el.attr(name).unwrap_or("")
}

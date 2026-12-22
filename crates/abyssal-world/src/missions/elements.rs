// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reading the class-specific part of a mission's element. The content is
//! untrusted: bad values become the default.
//!
//! Rules: `docs/specs/missions.md` §6.3 (amounts), §6.9 (item prefabs).

use abyssal_sim::Simulation;
use abyssal_xml::{Element, values};

/// An int attribute.
pub fn int(el: &Element, name: &str, default: i32) -> i32 {
    el.attr(name)
        .and_then(|v| values::parse_i32(v).ok())
        .unwrap_or(default)
}

/// A float attribute.
pub fn float(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

/// A bool attribute.
pub fn flag(el: &Element, name: &str, default: bool) -> bool {
    el.attr(name)
        .and_then(|v| values::parse_bool(v).ok())
        .unwrap_or(default)
}

/// A trimmed text attribute, empty when absent.
pub fn text<'a>(el: &'a Element, name: &str) -> &'a str {
    el.attr(name).unwrap_or("").trim()
}

/// The amount range of a creature or character entry (§6.3 step 3).
pub fn amount(el: &Element) -> [i32; 2] {
    let default = match int(el, "count", -1) {
        c if c >= 0 => c,
        _ => int(el, "amount", 1),
    };
    let min = int(el, "min", default).min(255);
    let max = int(el, "max", default).max(min).min(255);
    [min, max]
}

/// The item prefab an element names (§6.9); problems are reported.
pub fn item_prefab(sim: &mut Simulation, el: &Element, mission: &str) -> Option<usize> {
    let (id, tag) = (text(el, "identifier"), text(el, "tag"));
    if id.is_empty() && tag.is_empty() {
        tracing::error!(
            "mission \"{mission}\", line {}: items need an identifier or a tag",
            el.line
        );
        return None;
    }
    let found = sim.mission_item_prefab(id, tag);
    if found.is_none() {
        tracing::error!("mission \"{mission}\": no item prefab \"{id}\" (tag \"{tag}\")");
    }
    found
}

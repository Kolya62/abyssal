// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The components of an item in its element, and the values of properties.
//! Rules: `docs/specs/submarine-format.md` §3.3.2 (which element is which component),
//! `docs/specs/sub-editor/06-saving.md` §5.5, §5.7.

use abyssal_content::prefabs::ItemPrefab;
use abyssal_xml::lossless::RawElement;
use abyssal_xml::{Element, format::float_s};

use crate::catalogue::Property;

/// Where the element of the prefab's component number `part` is among the children; `None`: the item has none, and the
/// component is as in the prefab.
#[must_use]
pub fn place_of(element: &RawElement, prefab: &ItemPrefab, part: usize) -> Option<usize> {
    let mut taken = vec![false; prefab.components.len()];
    for (place, child) in element.elements() {
        // An element belongs to the first component of its name that has none yet.
        let of = { prefab.components.iter().enumerate() }
            .find(|(k, c)| !taken[*k] && c.name == child.name())
            .map(|(k, _)| k);
        let Some(k) = of else { continue };
        if k == part {
            return Some(place);
        }
        taken[k] = true;
    }
    None
}

fn copy(element: &Element) -> RawElement {
    let mut raw = RawElement::new(&element.name);
    for (name, value) in &element.attributes {
        raw.set_attr(name, value.clone());
    }
    for child in &element.children {
        raw.push(copy(child));
    }
    raw
}

/// The element of a component, made if the item has none. The items it requires come along: an element without any
/// says that nothing is required.
pub fn part_mut<'a>(
    element: &'a mut RawElement,
    prefab: &ItemPrefab,
    part: usize,
) -> Option<&'a mut RawElement> {
    let def = prefab.components.get(part)?;
    let place = match place_of(element, prefab, part) {
        Some(place) => place,
        None => {
            // An element for this one would be taken for an earlier one of the same name without any.
            for k in 0..part {
                if prefab.components[k].name == def.name && place_of(element, prefab, k).is_none() {
                    part_mut(element, prefab, k)?;
                }
            }
            let mut new = RawElement::new(&def.name);
            let required = { def.element.children.iter() }
                .filter(|c| c.is("requireditem") || c.is("requireditems"));
            required.for_each(|c| new.push(copy(c)));
            // Behind the others of the same name, else behind all components.
            let of_parts = { element.elements() }
                .filter(|(_, e)| prefab.components.iter().any(|c| c.name == e.name()));
            let after = of_parts.map(|(i, _)| i + 1).last().unwrap_or(0);
            element.insert(after, new);
            after
        }
    };
    let child = element.children_mut().get_mut(place)?;
    match &mut child.node {
        abyssal_xml::lossless::RawNode::Element(e) => Some(e),
        _ => None,
    }
}

/// Writes a value of a property into the element that has it; `false`: it is none of its type, and nothing changes.
/// An empty text is a value too.
pub fn set(element: &mut RawElement, property: &Property, value: &str) -> bool {
    let Some(mut text) = property.text(value) else {
        return false;
    };
    if let Some((least, most)) = property.range {
        let within = |part: &str| {
            let number = part.parse::<f32>().ok()?;
            Some(float_s(number.clamp(least, most)))
        };
        let parts: Option<Vec<String>> = text.split(',').map(within).collect();
        if let Some(parts) = parts {
            text = parts.join(",");
        }
    }
    // It stands in the file under the name it has now, whatever it was written like.
    if { element.attrs().iter() }
        .any(|a| a.name.eq_ignore_ascii_case(property.name) && a.name != property.name)
    {
        element.remove_attr(property.name);
    }
    element.set_attr(property.name, text);
    true
}

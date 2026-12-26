// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Elements of the content as text, which C# mods read again.

use std::fmt::Write as _;

use abyssal_content::prefabs::ItemPrefab;
use abyssal_xml::Element;
use abyssal_xml::lossless::escape_attr;

/// An element with everything in it.
#[must_use]
pub fn text(of: &Element) -> String {
    let mut out = String::new();
    write(&mut out, of);
    out
}

fn begin(out: &mut String, name: &str, attributes: &[(String, String)]) {
    let _ = write!(out, "<{name}");
    let mut known: Vec<&str> = Vec::new();
    for (key, value) in attributes {
        // Written twice, the first counts; .NET would refuse the whole element.
        if !known.contains(&key.as_str()) {
            let _ = write!(out, " {key}=\"{}\"", escape_attr(value));
            known.push(key);
        }
    }
    out.push('>');
}

fn write(out: &mut String, of: &Element) {
    begin(out, &of.name, &of.attributes);
    for child in &of.children {
        write(out, child);
    }
    let _ = write!(out, "</{}>", of.name);
}

/// The element of an item prefab, as far as it is kept: its attributes and its components.
#[must_use]
pub fn of_prefab(prefab: &ItemPrefab) -> String {
    let mut out = String::new();
    begin(&mut out, "Item", &prefab.attributes);
    for component in &prefab.components {
        write(&mut out, &component.element);
    }
    out.push_str("</Item>");
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_element_comes_back() {
        let xml = r#"<A b="1 &lt; 2" c="&quot;"><D/><E f="g"/></A>"#;
        let root = abyssal_xml::Document::parse(xml).unwrap().root;
        let again = abyssal_xml::Document::parse(&text(&root)).unwrap().root;
        assert_eq!(again.attr("b"), Some("1 < 2"));
        assert_eq!(again.attr("c"), Some("\""));
        assert_eq!(again.children.len(), 2);
        assert_eq!(again.children[1].attr("f"), Some("g"));
    }
}

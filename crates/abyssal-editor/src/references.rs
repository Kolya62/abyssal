// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The ids of other entities in an element: links, contents of containers,
//! wires in connections, what waypoints belong to.
//! Rules: `docs/specs/submarine-format.md` §3.3.3, §3.6, §3.7, §6;
//! `docs/specs/sub-editor/06-saving.md` §5.6.1, §5.7.1, §5.10, §5.11.

use abyssal_xml::lossless::{RawElement, RawNode};

use crate::document::{EntityType, components_mut};

/// Rewrites every id with `new`; one that becomes `None` goes, and with it the wire of a connection.
pub fn rewrite(element: &mut RawElement, kind: EntityType, new: &dyn Fn(u16) -> Option<u16>) {
    let one = |text: &str| -> Option<String> {
        let id = text.trim().parse::<u16>().ok().filter(|id| *id > 0)?;
        new(id).map(|id| id.to_string())
    };
    // `a,b,c`: those that are gone leave no hole.
    let list = |text: &str| {
        text.split(',')
            .filter_map(one)
            .collect::<Vec<_>>()
            .join(",")
    };
    let set_list = |element: &mut RawElement, name: &str| {
        let Some(old) = element.attr(name).map(str::to_owned) else {
            return;
        };
        let now = list(&old);
        if now.is_empty() && !old.trim().is_empty() {
            element.remove_attr(name);
        } else if now != old {
            element.set_attr(name, now);
        }
    };
    match kind {
        EntityType::LinkedSubmarine => {
            set_list(element, "linkedto");
            set_list(element, "originallinkedto");
        }
        EntityType::WayPoint => {
            set_list(element, "gap");
            set_list(element, "ladders");
            waypoint_links(element, &one);
        }
        _ => set_list(element, "linked"),
    }
    if kind != EntityType::Item {
        return;
    }
    for part in components_mut(element) {
        if part.is("ItemContainer")
            && let Some(old) = part.attr("contained").map(str::to_owned)
        {
            // Slots with commas between them, items of a stack with semicolons: slots stay, also empty ones.
            let slot = |s: &str| s.split(';').filter_map(one).collect::<Vec<_>>().join(";");
            let now: Vec<String> = old.split(',').map(slot).collect();
            part.set_attr("contained", now.join(","));
        }
        if part.is("ConnectionPanel") {
            set_list(part, "disconnectedwires");
            for connection in components_mut(part) {
                wires(connection, &one);
            }
        }
    }
}

/// `linkedto0`, `linkedto1`, …: they are counted without holes.
fn waypoint_links(element: &mut RawElement, one: &dyn Fn(&str) -> Option<String>) {
    let is_link = |name: &str| {
        let name = name.to_ascii_lowercase();
        let number = name.strip_prefix("linkedto");
        number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    let links = element.attrs().iter().filter(|a| is_link(&a.name));
    let now: Vec<String> = links.filter_map(|a| one(a.value())).collect();
    element.retain_attrs(|a| !is_link(&a.name));
    for (i, id) in now.into_iter().enumerate() {
        element.set_attr(&format!("linkedto{i}"), id);
    }
}

fn wires(connection: &mut RawElement, one: &dyn Fn(&str) -> Option<String>) {
    let mut gone = false;
    for link in components_mut(connection).filter(|l| l.is("link")) {
        let Some(old) = link.attr("w").map(str::to_owned) else {
            continue;
        };
        // 0: a wire that was there once.
        match one(&old) {
            Some(id) => link.set_attr("w", id),
            None => {
                link.set_name("");
                gone = true;
            }
        }
    }
    if gone {
        connection.drop_holes();
    }
}

/// The ids in the containers of an item, in order.
#[must_use]
pub fn contents(element: &RawElement) -> Vec<u16> {
    let parts = element
        .elements()
        .map(|(_, e)| e)
        .filter(|e| e.is("ItemContainer"));
    parts
        .filter_map(|e| e.attr("contained"))
        .flat_map(|t| t.split([',', ';']))
        .filter_map(|id| id.trim().parse().ok().filter(|id| *id > 0))
        .collect()
}

/// Adds a link to another entity.
pub fn link(element: &mut RawElement, id: u16) {
    let old = element.attr("linked").unwrap_or_default();
    let id = id.to_string();
    if old.split(',').any(|o| o.trim() == id) {
        return;
    }
    let now = if old.trim().is_empty() {
        id
    } else {
        format!("{old},{id}")
    };
    element.set_attr("linked", now);
}

/// Whether an element is one that counts (holes do not).
#[must_use]
pub fn is_element(node: &RawNode) -> bool {
    matches!(node, RawNode::Element(e) if !e.is_hole())
}

#[cfg(test)]
mod tests {
    use abyssal_xml::lossless::RawDocument;

    use super::*;

    fn after(xml: &str, kind: EntityType, new: &dyn Fn(u16) -> Option<u16>) -> String {
        let mut element = RawDocument::parse(xml).unwrap().root;
        rewrite(&mut element, kind, new);
        element.reset_layout();
        let text = RawDocument::bare(element).write();
        text.lines().map(str::trim).collect::<String>()
    }

    #[test]
    fn ids_change_everywhere() {
        // 1 becomes 11 and so on; 5 is gone.
        let new = |id: u16| (id != 5).then_some(id + 10);
        let item = r#"<Item ID="1" linked="2,5,3"><ItemContainer contained="4;5,,5,6"/>
            <ConnectionPanel disconnectedwires="5"><input name="a"><link w="7" i="0"/><link w="5" i="1"/></input>
            <output name="b"/></ConnectionPanel></Item>"#;
        assert_eq!(
            after(item, EntityType::Item, &new),
            "<Item ID=\"1\" linked=\"12,13\"><ItemContainer contained=\"14,,,16\"/><ConnectionPanel>\
             <input name=\"a\"><link w=\"17\" i=\"0\"/></input><output name=\"b\"/></ConnectionPanel></Item>"
        );
        let point = r#"<WayPoint ID="1" gap="5" ladders="2" linkedto0="5" linkedto1="8"/>"#;
        let wanted = "<WayPoint ID=\"1\" ladders=\"12\" linkedto0=\"18\"/>";
        assert_eq!(after(point, EntityType::WayPoint, &new), wanted);
        let sub = r#"<LinkedSubmarine linkedto="3" originallinkedto="5"/>"#;
        let wanted = "<LinkedSubmarine linkedto=\"13\"/>";
        assert_eq!(after(sub, EntityType::LinkedSubmarine, &new), wanted);
        let old = RawDocument::parse(item).unwrap().root;
        assert_eq!(contents(&old), [4, 5, 5, 6]);
    }

    #[test]
    fn links_are_added_once() {
        let mut element = RawElement::new("Item");
        link(&mut element, 4);
        link(&mut element, 6);
        link(&mut element, 4);
        assert_eq!(element.attr("linked"), Some("4,6"));
    }
}

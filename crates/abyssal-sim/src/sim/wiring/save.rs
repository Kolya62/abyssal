// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The wiring part of the save records: what a save writer puts into each
//! item's `ConnectionPanel` element and each wire's `nodes` attribute.
//! Rules: `docs/specs/signals.md` §12.1–§12.2, `docs/specs/wiring.md` §10.

use abyssal_xml::Element;

use crate::EntityId;

/// One connection of a panel as saved.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectionSave {
    /// Connection name.
    pub name: String,
    /// An `output` element (else `input`).
    pub output: bool,
    /// `(wire id, end)` links sorted by wire id.
    pub links: Vec<(EntityId, u8)>,
}

/// A connection panel as saved (§12.1).
#[derive(Debug, Clone, PartialEq)]
pub struct PanelSave {
    /// The item.
    pub item: EntityId,
    /// `Locked`.
    pub locked: bool,
    /// Connections in panel order.
    pub connections: Vec<ConnectionSave>,
    /// Hanging wires connected at neither end here (`disconnectedwires`).
    pub disconnected: Vec<EntityId>,
}

impl PanelSave {
    /// The `ConnectionPanel` element's wiring part: `Locked`, the
    /// connection children with their links, `disconnectedwires`.
    pub fn to_element(&self) -> Element {
        let mut el = Element {
            name: "ConnectionPanel".into(),
            attributes: vec![(
                "Locked".into(),
                if self.locked { "True" } else { "False" }.into(),
            )],
            children: Vec::new(),
            text: None,
            tail: None,
            line: 0,
        };
        for c in &self.connections {
            el.children.push(Element {
                name: if c.output { "output" } else { "input" }.into(),
                attributes: vec![("name".into(), c.name.clone())],
                children: c
                    .links
                    .iter()
                    .map(|(w, i)| Element {
                        name: "link".into(),
                        attributes: vec![
                            ("w".into(), w.0.to_string()),
                            ("i".into(), i.to_string()),
                        ],
                        children: Vec::new(),
                        text: None,
                        tail: None,
                        line: 0,
                    })
                    .collect(),
                text: None,
                tail: None,
                line: 0,
            });
        }
        if !self.disconnected.is_empty() {
            let list: Vec<String> = self.disconnected.iter().map(|w| w.0.to_string()).collect();
            el.attributes
                .push(("disconnectedwires".into(), list.join(",")));
        }
        el
    }
}

/// A wire as saved (§12.2).
#[derive(Debug, Clone, PartialEq)]
pub struct WireSave {
    /// The wire item.
    pub item: EntityId,
    /// Sub-local nodes.
    pub nodes: Vec<[f32; 2]>,
    /// `NoAutoLock`.
    pub no_auto_lock: bool,
    /// `UseSpriteDepth`.
    pub use_sprite_depth: bool,
    /// `Width`.
    pub width: f32,
}

impl WireSave {
    /// The `nodes` attribute (`x1;y1;x2;y2;…`), `None` without nodes.
    pub fn nodes_attr(&self) -> Option<String> {
        if self.nodes.is_empty() {
            return None;
        }
        let parts: Vec<String> = self
            .nodes
            .iter()
            .flat_map(|n| [format_float(n[0]), format_float(n[1])])
            .collect();
        Some(parts.join(";"))
    }
}

/// Invariant shortest round-trip float text (`signals.md` §15.2 for node
/// coordinates, `circuit-box.md` §9.1).
pub fn format_float(v: f32) -> String {
    if v == 0.0 {
        return "0".into();
    }
    format!("{v}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worked_example_panel_and_nodes() {
        let p = PanelSave {
            item: EntityId(1012),
            locked: false,
            connections: vec![ConnectionSave {
                name: "set_state".into(),
                output: false,
                links: vec![(EntityId(665), 1), (EntityId(1015), 1)],
            }],
            disconnected: vec![],
        };
        let el = p.to_element();
        assert_eq!(el.children[0].children.len(), 2);
        assert_eq!(el.children[0].children[0].attr("w"), Some("665"));
        let w = WireSave {
            item: EntityId(665),
            nodes: vec![[-696.0, 128.0], [-480.0, 128.0], [-264.0, 32.0]],
            no_auto_lock: true,
            use_sprite_depth: false,
            width: 0.3,
        };
        assert_eq!(w.nodes_attr().as_deref(), Some("-696;128;-480;128;-264;32"));
        assert_eq!(format_float(437.09766), "437.09766");
    }
}

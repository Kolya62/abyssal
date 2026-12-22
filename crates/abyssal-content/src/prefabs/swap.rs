// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `<SwappableItem>`: items an outpost exchanges for others (turrets,
//! fabricators).
//!
//! Rules: docs/specs/campaign-ui/03-upgrades-shipyard.md §4.3, §4.6;
//! docs/specs/upgrades.md §13.4.

use abyssal_xml::{Element, values};

use super::attrs::{bool_or, str_or};
use super::sprite::{SpriteDef, TextureContext, parse_sprite};

/// Another item exchanged together with a swapped one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectedSwap {
    /// Tag of the item.
    pub tag: String,
    /// What it becomes.
    pub swap_to: String,
}

/// Component values that apply when an item is swapped in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterOverride {
    /// Submarine type it applies to.
    pub sub_type: String,
    /// Component name.
    pub component: String,
    /// Property names and values.
    pub values: Vec<(String, String)>,
}

/// What makes an item swappable.
#[derive(Debug, Clone, PartialEq)]
pub struct SwappableItem {
    /// `price` (0, never negative).
    pub price: i32,
    /// `canbebought` (default: it has a price).
    pub can_be_bought: bool,
    /// `swapidentifier`: only items with the same one replace each other.
    pub swap_identifier: String,
    /// `requiredfactions` and `requiredfaction`; `None` stands for a
    /// location without a faction.
    pub required_factions: Vec<String>,
    /// `replacementonuninstall`.
    pub replacement_on_uninstall: String,
    /// `blockedsubmarinetypes`.
    pub blocked_sub_types: Vec<String>,
    /// `origin`: the point that stays in place (1, 1).
    pub origin: [f32; 2],
    /// `spawnwithid`: what a new one comes with.
    pub spawn_with: Vec<String>,
    /// `<SwapConnectedItem>` children.
    pub connected: Vec<ConnectedSwap>,
    /// `<ParameterOverride>` children.
    pub overrides: Vec<ParameterOverride>,
    /// `<SchematicSprite>`.
    pub schematic: Option<SpriteDef>,
}

fn list(el: &Element, name: &str) -> Vec<String> {
    values::identifier_list(str_or(el, name))
        .map(str::to_owned)
        .collect()
}

impl SwappableItem {
    /// Reads the element; mistakes of its item `owner` go to `errors`.
    pub fn parse(
        el: &Element,
        owner: &str,
        ctx: TextureContext<'_>,
        errors: &mut Vec<String>,
    ) -> Self {
        let price = el
            .attr("price")
            .and_then(|v| values::parse_i32(v).ok())
            .unwrap_or(0)
            .max(0);
        let mut required_factions = list(el, "requiredfactions");
        required_factions.extend(list(el, "requiredfaction"));
        let origin = el
            .attr("origin")
            .and_then(|v| values::parse_vec2(v).ok())
            .unwrap_or([1.0; 2]);
        let mut out = Self {
            price,
            can_be_bought: bool_or(el, "canbebought", price != 0),
            swap_identifier: str_or(el, "swapidentifier").trim().to_owned(),
            required_factions,
            replacement_on_uninstall: str_or(el, "replacementonuninstall").trim().to_owned(),
            blocked_sub_types: list(el, "blockedsubmarinetypes"),
            origin,
            spawn_with: list(el, "spawnwithid"),
            connected: Vec::new(),
            overrides: Vec::new(),
            schematic: None,
        };
        for c in &el.children {
            if c.is("schematicsprite") {
                out.schematic = parse_sprite(c, ctx, false).ok();
            } else if c.is("swapconnecteditem") {
                out.connected.push(ConnectedSwap {
                    tag: str_or(c, "tag").trim().to_owned(),
                    swap_to: str_or(c, "swapto").trim().to_owned(),
                });
            } else if c.is("parameteroverride") {
                let sub_type = str_or(c, "submarinetype").trim().to_owned();
                let component = str_or(c, "targetcomponent").trim().to_owned();
                if sub_type.is_empty() || component.is_empty() {
                    errors.push(format!(
                        "item \"{owner}\": ParameterOverride without a submarine type or a \
                         target component"
                    ));
                    continue;
                }
                let own = ["submarinetype", "targetcomponent"];
                out.overrides.push(ParameterOverride {
                    sub_type,
                    component,
                    values: c
                        .attributes
                        .iter()
                        .filter(|(n, _)| !own.iter().any(|o| n.eq_ignore_ascii_case(o)))
                        .cloned()
                        .collect(),
                });
            }
        }
        out
    }

    /// It cannot be installed in a submarine of this type.
    pub fn is_blocked_in(&self, sub_type: &str) -> bool {
        self.blocked_sub_types
            .iter()
            .any(|t| t.eq_ignore_ascii_case(sub_type))
    }

    /// Whether it is for sale where these factions are (the location's, its
    /// second and its original one).
    pub fn sold_at(&self, factions: [Option<&str>; 3]) -> bool {
        if !self.can_be_bought {
            return false;
        }
        self.required_factions.is_empty()
            || self.required_factions.iter().any(|r| {
                factions.iter().flatten().any(|f| f.eq_ignore_ascii_case(r))
                    || (factions[0].is_none() && r.eq_ignore_ascii_case("none"))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn read(xml: &str) -> (SwappableItem, Vec<String>) {
        let doc = Document::parse(xml).expect("fixture");
        let none = |_: &str| None;
        let ctx = TextureContext {
            folder: "",
            resolve: &none,
        };
        let mut errors = Vec::new();
        let s = SwappableItem::parse(&doc.root, "gun", ctx, &mut errors);
        (s, errors)
    }

    #[test]
    fn everything_is_read() {
        let (s, errors) = read(
            r#"<SwappableItem price="5000" replacementonuninstall="mount" origin="12,34"
                swapidentifier="small" blockedsubmarinetypes="Player, Wreck" spawnwithid="box,box">
              <SwapConnectedItem tag="scope" swapto="scope2"/>
              <ParameterOverride submarinetype="Outpost" targetcomponent="Gun" Reload="3"/>
              <ParameterOverride targetcomponent="Gun" Reload="3"/>
            </SwappableItem>"#,
        );
        assert_eq!((s.price, s.can_be_bought), (5000, true));
        assert_eq!(s.origin, [12.0, 34.0]);
        assert!(s.is_blocked_in("player") && !s.is_blocked_in("Outpost"));
        assert_eq!(s.spawn_with, ["box", "box"]);
        assert_eq!(s.connected[0].swap_to, "scope2");
        assert_eq!(s.overrides.len(), 1);
        assert_eq!(
            s.overrides[0].values,
            [("Reload".to_owned(), "3".to_owned())]
        );
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn things_without_a_price_are_not_for_sale() {
        let (s, _) = read(r#"<SwappableItem price="-5"/>"#);
        assert_eq!((s.price, s.can_be_bought), (0, false));
        assert!(!s.sold_at([None; 3]));
        let (s, _) = read(r#"<SwappableItem canbebought="true"/>"#);
        assert!(s.sold_at([None; 3]) && s.sold_at([Some("a"), None, None]));
    }

    #[test]
    fn factions_sell_their_own_things() {
        let (s, _) = read(r#"<SwappableItem price="1" requiredfactions="clowns,None"/>"#);
        assert!(s.sold_at([Some("Clowns"), None, None]));
        assert!(s.sold_at([Some("coalition"), None, Some("clowns")]));
        assert!(!s.sold_at([Some("coalition"), None, None]));
        assert!(s.sold_at([None; 3]), "nobody's outpost");
        let (s, _) = read(r#"<SwappableItem price="1" requiredfaction="clowns"/>"#);
        assert!(!s.sold_at([None; 3]));
    }
}

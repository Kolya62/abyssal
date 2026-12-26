// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What only the submarine editor wants to know of a prefab.
//! Rules: `docs/specs/map-entity-prefabs.md` §1.6; `docs/specs/sub-editor/01-screen.md` §5.2,
//! `03-properties.md` §6.2.

use abyssal_xml::Element;
use abyssal_xml::values::{identifier_list, parse_bool};

/// Where a prefab stands in the editor's menu, and what it may be linked with.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditingDef {
    /// Its categories, one bit each, in the order of `MapEntityCategory`.
    pub categories: u32,
    /// Its subcategory as it is written.
    pub subcategory: String,
    /// It is in no menu (`hideinmenus`, `hideineditors`).
    pub hidden: bool,
    /// Its own description; texts of the game go before it.
    pub description: String,
    /// Identifiers and tags of what it may be linked with.
    pub allowed_links: Vec<String>,
    /// It can be linked at all.
    pub linkable: bool,
    /// It can be turned in the editor (`allowrotatingineditor`).
    pub rotatable: bool,
    /// It can be swapped for another item (`<SwappableItem>`).
    pub swappable: bool,
    /// It feels what the submarine hits (`receivesubmarineimpacts`).
    pub impacts: bool,
}

impl EditingDef {
    /// Reads it from the root element of a prefab.
    #[must_use]
    pub fn parse(el: &Element) -> Self {
        let flag = |name: &str| {
            el.attr(name)
                .is_some_and(|v| parse_bool(v).unwrap_or(false))
        };
        let text = |name: &str| el.attr(name).unwrap_or_default().to_owned();
        let subcategory =
            crate::level_subs::subcategory(el.attr("category"), el.attr("subcategory"));
        Self {
            categories: super::recipes::parse_categories(el),
            subcategory: subcategory.to_owned(),
            hidden: flag("hideinmenus") || flag("hideineditors"),
            description: text("description"),
            allowed_links: identifier_list(&text("allowedlinks"))
                .map(str::to_owned)
                .collect(),
            linkable: flag("linkable"),
            rotatable: el.attr("allowrotatingineditor").is_none() || flag("allowrotatingineditor"),
            swappable: el.child("swappableitem").is_some(),
            impacts: flag("receivesubmarineimpacts"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_from_a_prefab() {
        let xml = r#"<Item category="Machine,Weapon" subcategory="Guns" hideineditors="true"
            allowedlinks="ammo, loader" linkable="true" description="Big"/>"#;
        let def = EditingDef::parse(&abyssal_xml::Document::parse(xml).unwrap().root);
        assert_eq!(def.categories, 1 << 2 | 1 << 4);
        assert_eq!(
            (def.subcategory.as_str(), def.hidden, def.linkable),
            ("Guns", true, true)
        );
        assert_eq!(def.allowed_links, ["ammo", "loader"]);
        let none = EditingDef::parse(&abyssal_xml::Document::parse("<Item/>").unwrap().root);
        assert_eq!((none.categories, none.hidden), (1 << 14, false));
    }
}

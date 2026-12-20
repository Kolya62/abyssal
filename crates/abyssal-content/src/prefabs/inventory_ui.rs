// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the inventory interface reads from an item prefab: the inventory
//! icon and its colour, the condition bar and tooltip switches, the text
//! keys of the name and description, and the slot icons of its containers.
//! Rules: `docs/specs/inventory-hud.md` §5.2, §5.3, §6, §9;
//! `docs/specs/map-entity-prefabs.md` §1.6 (names).

use abyssal_xml::Element;

use super::attrs::{bool_or, color_or, i32_or, str_or};
use super::sprite::{SpriteDef, TextureContext, parse_sprite};

/// A `<SlotIcon>` of a container (`item-containers.md` §2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct SlotIconDef {
    /// `slotindex` (−1 = every slot). For an icon inside a `<SubContainer>`
    /// the index is that sub-container's first slot, and `count` its slot
    /// count.
    pub slot: i32,
    /// Number of slots the icon covers when it belongs to a sub-container
    /// (0 = use `slot` alone, or every slot for −1).
    pub count: usize,
    /// The sprite.
    pub sprite: SpriteDef,
}

/// Inventory interface data of an item prefab.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemInventoryUi {
    /// `<InventoryIcon>`.
    pub icon: Option<SpriteDef>,
    /// `inventoryiconcolor` (white).
    pub icon_color: [u8; 4],
    /// `containercolor` (white): the colour a container takes from this
    /// item when it uses `usecontainedinventoryiconcolor`.
    pub container_color: [u8; 4],
    /// `usecontainedinventoryiconcolor`.
    pub use_contained_icon_color: bool,
    /// `hideconditionbar`.
    pub hide_condition_bar: bool,
    /// `hideconditionintooltip` (default: `hideconditionbar`).
    pub hide_condition_in_tooltip: bool,
    /// `showcontentsintooltip`.
    pub show_contents_in_tooltip: bool,
    /// `nameidentifier`.
    pub name_identifier: Option<String>,
    /// `fallbacknameidentifier`.
    pub fallback_name_identifier: Option<String>,
    /// `descriptionidentifier`.
    pub description_identifier: Option<String>,
    /// `description` as written.
    pub description: String,
    /// The item is in the `Wrecked` category (`wreckeditemformat` names).
    pub wrecked: bool,
    /// Slot icons per `ItemContainer` (component order).
    pub slot_icons: Vec<Vec<SlotIconDef>>,
}

fn opt_identifier(el: &Element, name: &str) -> Option<String> {
    el.attr(name)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

/// Reads the inventory interface data of an item element (variants
/// merged); `containers` are its `<ItemContainer>` elements in order.
pub fn parse_inventory_ui(
    el: &Element,
    containers: &[&Element],
    ctx: TextureContext<'_>,
) -> ItemInventoryUi {
    let hide_bar = bool_or(el, "hideconditionbar", false);
    let icon = el
        .children
        .iter()
        .find(|c| c.is("inventoryicon"))
        .and_then(|c| parse_sprite(c, ctx, true).ok());
    let category = str_or(el, "category");
    let slot_icons = containers
        .iter()
        .map(|c| {
            let mut out: Vec<SlotIconDef> = c
                .children_named("sloticon")
                .filter_map(|s| {
                    Some(SlotIconDef {
                        slot: i32_or(s, "slotindex", -1),
                        count: 0,
                        sprite: parse_sprite(s, ctx, true).ok()?,
                    })
                })
                .collect();
            let mut first = usize::try_from(i32_or(c, "capacity", 5)).unwrap_or(0);
            for sub in c.children_named("subcontainer") {
                let capacity = usize::try_from(i32_or(sub, "capacity", 1)).unwrap_or(0);
                if let Some(s) = sub.child("sloticon")
                    && let Ok(sprite) = parse_sprite(s, ctx, true)
                {
                    out.push(SlotIconDef {
                        slot: i32::try_from(first).unwrap_or(i32::MAX),
                        count: capacity,
                        sprite,
                    });
                }
                first += capacity;
            }
            out
        })
        .collect();
    ItemInventoryUi {
        icon,
        icon_color: color_or(el, "inventoryiconcolor", [255; 4]),
        container_color: color_or(el, "containercolor", [255; 4]),
        use_contained_icon_color: bool_or(el, "usecontainedinventoryiconcolor", false),
        hide_condition_bar: hide_bar,
        hide_condition_in_tooltip: bool_or(el, "hideconditionintooltip", hide_bar),
        show_contents_in_tooltip: bool_or(el, "showcontentsintooltip", false),
        name_identifier: opt_identifier(el, "nameidentifier"),
        fallback_name_identifier: opt_identifier(el, "fallbacknameidentifier"),
        description_identifier: opt_identifier(el, "descriptionidentifier"),
        description: str_or(el, "description").to_owned(),
        wrecked: category.split(',').any(|c| {
            c.trim().eq_ignore_ascii_case("wrecked") || c.trim().eq_ignore_ascii_case("thalamus")
        }),
        slot_icons,
    }
}

impl SlotIconDef {
    /// Does this icon apply to slot `index`?
    pub fn covers(&self, index: usize) -> bool {
        match usize::try_from(self.slot) {
            Err(_) => true,
            Ok(first) if self.count > 0 => (first..first + self.count).contains(&index),
            Ok(only) => only == index,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn resolve(p: &str) -> Option<PathBuf> {
        Some(PathBuf::from(p))
    }

    #[test]
    fn reads_icon_colours_and_slot_icons() {
        let doc = Document::parse(
            r#"<Item identifier="cab" category="Wrecked" hideconditionbar="true" inventoryiconcolor="10,20,30,255"
                     nameidentifier="other" showcontentsintooltip="true">
                <InventoryIcon texture="icons.png" sourcerect="0,0,64,64"/>
                <ItemContainer capacity="3">
                  <SlotIcon slotindex="1" texture="Content/UI/a.png" sourcerect="1,2,3,4"/>
                  <SubContainer capacity="2"><SlotIcon texture="Content/UI/b.png"/></SubContainer>
                </ItemContainer>
            </Item>"#,
        )
        .unwrap();
        let containers: Vec<&Element> = doc.root.children_named("itemcontainer").collect();
        let ctx = TextureContext {
            folder: "Content/Items",
            resolve: &resolve,
        };
        let ui = parse_inventory_ui(&doc.root, &containers, ctx);
        assert_eq!(ui.icon_color, [10, 20, 30, 255]);
        assert!(ui.hide_condition_bar && ui.hide_condition_in_tooltip);
        assert!(ui.wrecked && ui.show_contents_in_tooltip);
        assert_eq!(ui.name_identifier.as_deref(), Some("other"));
        assert_eq!(
            ui.icon.unwrap().texture_raw,
            "icons.png",
            "raw value kept; the folder is prepended when resolving"
        );
        let icons = &ui.slot_icons[0];
        assert_eq!(icons.len(), 2);
        assert!(icons[0].covers(1) && !icons[0].covers(0));
        assert!(icons[1].covers(3) && icons[1].covers(4) && !icons[1].covers(2));
    }
}

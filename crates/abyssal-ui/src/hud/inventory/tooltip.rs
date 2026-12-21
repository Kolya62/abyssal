// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Slot tooltip texts (rich text).
//! Rules: `docs/specs/inventory-hud.md` §9.2, §9.3, §9.4.4–§9.4.5.

use super::model::{HudItem, HudModel, HudTexts};
use super::{InventoryHud, SlotRef};
use crate::color::Color;

fn colored(text: &str, color: &str) -> String {
    format!("\u{2016}color:{color}\u{2016}{text}\u{2016}end\u{2016}")
}

fn rgba(c: Color) -> String {
    format!("{},{},{},{}", c.r, c.g, c.b, c.a)
}

/// Block 6 of §9.3: the description, then the component hook lines (only
/// `Wearable` produces any yet, §9.4), then the contents list.
fn description_block(item: &HudItem) -> String {
    let mut block = item.description.clone();
    for line in &item.equipment {
        // §9.4.5: a line break only after a non-blank text.
        if !block.trim().is_empty() {
            block.push('\n');
        }
        block.push_str("  ");
        block.push_str(&colored(&line.number, "gui.Green"));
        block.push(' ');
        block.push_str(&line.label);
    }
    for (name, count) in &item.contents {
        block.push_str("\n    ");
        block.push_str(name);
        if *count > 1 {
            block.push_str(&format!(" x{count}"));
        }
    }
    block
}

/// The tooltip of an item slot (§9.3). `slot_items` are the slot's items;
/// `gradient` maps a condition fraction to the indicator colour.
pub fn item_tooltip(
    item: &HudItem,
    slot_items: &[&HudItem],
    model: &HudModel,
    texts: &dyn HudTexts,
    contextual: bool,
    gradient: &dyn Fn(f32) -> Color,
) -> String {
    let mut out = String::new();
    let name_color = if item.illegitimate {
        "gui.Red"
    } else {
        "255,255,255,255"
    };
    out.push_str(&colored(&item.name, name_color));
    if item.has_quality {
        let q = texts
            .text(&format!("itemname.quality{}", item.quality))
            .or_else(|| texts.text("itemname.quality3"));
        if let Some(q) = q {
            out.push('\n');
            out.push_str(q.replace("[itemname]", "").trim_start());
        }
    }
    if !slot_items.iter().any(|i| i.interactable)
        && let Some(t) = texts.text("connectionlocked")
    {
        out.push(' ');
        out.push_str(&t);
    }
    if item.damaged() && !item.hide_condition_in_tooltip {
        let percent = (item.condition_fraction() * 100.0) as i32;
        out.push_str(&colored(
            &format!(" ({percent} %)"),
            &rgba(gradient(item.condition_fraction())),
        ));
    }
    if let Some((package, color)) = &item.package {
        out.push('\n');
        out.push_str(&colored(package, &rgba(*color)));
    }
    let block = description_block(item);
    if !block.is_empty() {
        out.push('\n');
        out.push_str(&block);
    }
    if slot_items.len() > 1 {
        let one = texts
            .text("inputtype.takeonefrominventoryslot")
            .unwrap_or_default();
        let half = texts
            .text("inputtype.takehalffrominventoryslot")
            .unwrap_or_default();
        out.push('\n');
        out.push_str(&colored(
            &format!(
                "[{}] {one}\n[{}] {half}",
                model.take_keys[0], model.take_keys[1]
            ),
            "gui.Blue",
        ));
    }
    if contextual {
        if let Some(t) = texts.text("itemmsgcontextualorders") {
            out.push('\n');
            out.push_str(&colored(
                &t.replace("[command]", &model.command_key),
                "gui.Blue",
            ));
        }
    } else if let Some(t) = texts.text("itemmsg.morreoptionsavailable") {
        out.push('\n');
        // Light grey × 0.7.
        out.push_str(&colored(&t, "211,211,211,178"));
    }
    out
}

impl InventoryHud {
    /// The tooltip of a shown slot (§9.2, §9.3).
    pub(super) fn slot_tooltip(
        &self,
        model: &HudModel,
        texts: &dyn HudTexts,
        s: SlotRef,
    ) -> String {
        let items: Vec<&HudItem> = self
            .slot_items(model, s)
            .iter()
            .filter_map(|i| model.items.get(i))
            .collect();
        let Some(first) = items.first() else {
            // Empty character slots name their type; empty item slots have
            // no tooltip.
            let Some(view) = self.character_view(s.inv) else {
                return String::new();
            };
            let Some(t) = view.types.get(s.slot).copied() else {
                return String::new();
            };
            let Some(name) = super::draw::slot_type_name(t) else {
                return String::new();
            };
            return texts
                .text(&format!("slottype.{name}"))
                .map(|t| colored(&t, "gui.TextColorBright"))
                .unwrap_or_default();
        };
        let styles_gradient = |v: f32| self.gradient_color(v);
        item_tooltip(
            first,
            &items,
            model,
            texts,
            self.contextual,
            &styles_gradient,
        )
    }

    fn gradient_color(&self, v: f32) -> Color {
        let v = v.clamp(0.0, 1.0);
        let empty = Color::rgba(245, 105, 105, 255);
        let half = Color::rgba(243, 162, 50, 255);
        let full = Color::rgba(96, 222, 146, 255);
        if v < 0.5 {
            empty.lerp(half, v * 2.0)
        } else {
            half.lerp(full, (v - 0.5) * 2.0)
        }
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Slot tooltip texts (rich text).
//! Rules: `docs/specs/inventory-hud.md` §9.2, §9.3, §9.4.4–§9.4.5.

use abyssal_content::prefabs::inventory::slot;

use super::equipment::EquipmentLine;
use super::model::{HudItem, HudModel, HudTexts};
use super::{InventoryHud, SlotRef};
use crate::color::Color;

fn colored(text: &str, color: &str) -> String {
    format!("\u{2016}color:{color}\u{2016}{text}\u{2016}end\u{2016}")
}

fn rgba(c: Color) -> String {
    format!("{},{},{},{}", c.r, c.g, c.b, c.a)
}

/// A description with what wearing the item changes below it (§9.4).
pub fn with_equipment(description: &str, lines: &[EquipmentLine]) -> String {
    let mut block = description.to_owned();
    for line in lines {
        // §9.4.5: a line break only after a non-blank text.
        if !block.trim().is_empty() {
            block.push('\n');
        }
        block.push_str("  ");
        block.push_str(&colored(&line.number, "gui.Green"));
        block.push(' ');
        block.push_str(&line.label);
    }
    block
}

/// Block 6 of §9.3: the description, then the component hook lines (only
/// `Wearable` produces any yet, §9.4), then the contents list.
fn description_block(item: &HudItem) -> String {
    let mut block = with_equipment(&item.description, &item.equipment);
    for (name, count) in &item.contents {
        block.push_str("\n    ");
        block.push_str(name);
        if *count > 1 {
            block.push_str(&format!(" x{count}"));
        }
    }
    block
}

/// Block 9 of §9.3: the skills the item asks for beside the character's own.
/// `hints`: name, level and the character's own level of each skill.
pub fn skill_lines(hints: &[(String, f32, i32)], texts: &dyn HudTexts) -> String {
    let title = texts.text("requiredrepairskills").unwrap_or_default();
    let mut out = String::new();
    for (i, (name, level, own)) in hints.iter().enumerate() {
        if i == 0 {
            out.push_str("\n\n");
            out.push_str(&colored(&title, "gui.Orange"));
        }
        let have = *own as f32;
        let color = if have >= *level {
            "gui.Green"
        } else if have < level / 2.0 {
            "gui.Red"
        } else {
            "gui.Yellow"
        };
        let own = colored(&own.to_string(), color);
        out.push_str(&format!("\n{name} {level} ({own})"));
    }
    out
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
    // `fabricators.md` §10: what a blueprint would teach.
    if let Some(known) = item.recipes_known {
        let (key, color) = if known {
            ("unlockedrecipe.true", "gui.Green")
        } else {
            ("unlockedrecipe.false", "gui.Yellow")
        };
        if let Some(t) = texts.text(key) {
            out.push('\n');
            out.push_str(&colored(&t, color));
        }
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
    out.push_str(&skill_lines(&item.skill_hints, texts));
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
            let mut tip = texts
                .text(&format!("slottype.{name}"))
                .map(|t| colored(&t, "gui.TextColorBright"))
                .unwrap_or_default();
            if t & slot::PROSTHETICS != 0 {
                let intact = [&model.own, &model.grabbed]
                    .into_iter()
                    .flatten()
                    .any(|c| c.inv == s.inv && c.intact_limbs & t != 0);
                let about = if intact {
                    "slottype.prosthetic.limbintact"
                } else {
                    "slottype.prosthetic.tooltip"
                };
                if let Some(line) = texts.text(about) {
                    tip.push('\n');
                    tip.push_str(&line);
                }
            }
            return tip;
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

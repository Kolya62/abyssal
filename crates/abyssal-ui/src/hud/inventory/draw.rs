// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Drawing the inventory interface.
//! Rules: `docs/specs/inventory-hud.md` §3.4, §3.5, §4.2, §5, §6, §7, §8.4,
//! §9.1.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::prefabs::inventory::slot;

use super::layout::{CharLayout, inflate, int, offset};
use super::model::{HudCharacter, HudContainer, HudModel, HudTexts, Icon, ItemId, ItemMark};
use super::{ButtonState, InventoryHud, SlotRef, gradient, layout};
use crate::color::Color;
use crate::draw::{DrawCmd, TextureKey, UiDrawList};
use crate::paint;
use crate::rect::Rect;
use crate::style::{State, UiSprite};
use crate::ui::{TooltipPlacement, Ui};

// Matches original behaviour: fixed sprites of `InventoryUIAtlas.png`
// (inventory-hud.md §2.1, §5.7, §6.4).
pub(super) const SLOT_SOURCE: [f32; 4] = [10.0, 6.0, 119.0, 120.0];
/// The small slot of the atlas.
pub const SMALL_SLOT: [f32; 4] = [10.0, 6.0, 119.0, 120.0];
const HOTKEY_SOURCE: [f32; 4] = [258.0, 7.0, 120.0, 120.0];
const EQUIP_X: f32 = 550.0;
const EQUIP_SIZE: [f32; 2] = [87.0, 16.0];
/// Equip indicator rows: (equipped, state) → source y.
fn equip_source_y(equipped: bool, state: ButtonState) -> f32 {
    match (equipped, state) {
        (true, ButtonState::None) => 137.0,
        (true, ButtonState::Hover) => 157.0,
        (true, ButtonState::Pressed) => 177.0,
        (false, ButtonState::None) => 197.0,
        (false, ButtonState::Hover) => 217.0,
        (false, ButtonState::Pressed) => 237.0,
    }
}

/// The text a slot type's tooltip and limb icon use.
pub fn slot_type_name(t: u32) -> Option<&'static str> {
    slot::NAMES.iter().find(|(_, v)| *v == t).map(|(n, _)| *n)
}

pub(super) fn quad(
    list: &mut UiDrawList,
    texture: &Arc<Path>,
    src: [f32; 4],
    dst: [f32; 4],
    color: Color,
) {
    list.quad(
        TextureKey::File(Arc::clone(texture)),
        dst,
        Some(src),
        color.to_f32(),
    );
}

/// Draws an icon with its origin at `pos`, scaled.
pub(super) fn icon_at(list: &mut UiDrawList, icon: &Icon, pos: [f32; 2], scale: f32, color: Color) {
    let [_, _, w, h] = icon.source;
    let dst = [
        pos[0] - icon.origin[0] * w * scale,
        pos[1] - icon.origin[1] * h * scale,
        w * scale,
        h * scale,
    ];
    quad(list, &icon.texture, icon.source, dst, color);
}

/// A style sprite resolved as an icon (texture and source).
pub(super) fn style_icon(ui: &mut Ui, sprite: &UiSprite, origin: [f32; 2]) -> Option<Icon> {
    let language = ui.resources().language.clone();
    let r = paint::resolve(&sprite.sprite, &language, ui.textures())?;
    Some(Icon {
        texture: r.texture,
        source: r.source.to_f32(),
        origin,
    })
}

/// A named style's first sprite for a state.
pub(super) fn style_sprite(ui: &Ui, style: &str, state: State) -> Option<UiSprite> {
    ui.resources()
        .styles
        .style(style)
        .and_then(|s| s.sprites_for(state).next().cloned())
}

pub(super) fn named_color(ui: &Ui, name: &str, fallback: Color) -> Color {
    ui.resources().styles.color(name).unwrap_or(fallback)
}

pub(super) fn nine_slice(
    ui: &mut Ui,
    list: &mut UiDrawList,
    sprite: &UiSprite,
    rect: Rect,
    color: Color,
) {
    let language = ui.resources().language.clone();
    let slice = ui.scale().slice_scale;
    paint::draw_ui_sprite(list, sprite, rect, color, &language, slice, ui.textures());
}

/// Draws the `UIGlow` sprite over a rectangle.
pub(crate) fn glow(ui: &mut Ui, list: &mut UiDrawList, rect: Rect, color: Color) {
    if let Some(s) = ui.resources().styles.sprite("UIGlow").cloned() {
        nine_slice(ui, list, &s, rect, color);
    }
}

fn text(
    ui: &mut Ui,
    list: &mut UiDrawList,
    font: &str,
    s: &str,
    origin: [f32; 2],
    color: Color,
    scale: f32,
) -> [f32; 2] {
    let font_slot: &'static str = match font {
        "HotkeyFont" => "HotkeyFont",
        "SubHeadingFont" => "SubHeadingFont",
        "Font" => "Font",
        _ => "SmallFont",
    };
    let Some(f) = ui.font(font_slot) else {
        return [0.0; 2];
    };
    let size = ui
        .text_renderer()
        .measure(&f, s)
        .map_or([0.0; 2], |(w, h)| [w * scale, h * scale]);
    list.cmds.push(DrawCmd::Text {
        font: f,
        text: s.to_owned(),
        origin: [origin[0].trunc(), origin[1].trunc()],
        color: color.to_f32(),
        scale,
        align: abyssal_font::LineAlign::Left,
        colors: None,
    });
    size
}

fn measure(ui: &mut Ui, font: &'static str, s: &str) -> [f32; 2] {
    let Some(f) = ui.font(font) else {
        return [0.0; 2];
    };
    ui.text_renderer()
        .measure(&f, s)
        .map_or([0.0; 2], |(w, h)| [w, h])
}

/// What one slot draw needs (§5.1).
struct SlotDraw<'a> {
    s: SlotRef,
    rect: Rect,
    dir: i32,
    items: &'a [ItemId],
    locked: bool,
    greyed: bool,
    draw_item: bool,
    hotkey: Option<usize>,
    slot_icon: Option<&'a Icon>,
    own_character: bool,
    item_inventory: bool,
}

/// What the crew is told about the first item of a slot.
fn first_mark(model: &HudModel, items: &[ItemId]) -> Option<ItemMark> {
    model.items.get(items.first()?)?.mark
}

impl InventoryHud {
    /// Draws the interface: character inventories, the container window
    /// and the front layer (§7). Applies a pending layout change after the
    /// character inventory was drawn (§2.3).
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        model: &HudModel,
        texts: &dyn HudTexts,
        list: &mut UiDrawList,
    ) {
        self.draw_characters(ui, model, texts, list);
        self.draw_windows(ui, model, texts, list);
        self.draw_front_layer(ui, model, texts, list);
    }

    /// §7 step 1: the character inventories (applies a pending layout
    /// change afterwards, §2.3).
    pub fn draw_characters(
        &mut self,
        ui: &mut Ui,
        model: &HudModel,
        texts: &dyn HudTexts,
        list: &mut UiDrawList,
    ) {
        if let (Some(view), Some(chr)) = (self.own.clone(), model.own.as_ref())
            && !model.own_hidden
        {
            self.draw_character(ui, model, texts, list, &view, chr, true);
        }
        if let (Some(view), Some(chr)) = (self.grabbed.clone(), model.grabbed.as_ref()) {
            self.draw_character(ui, model, texts, list, &view, chr, false);
        }
        self.apply_layout(Self::wanted_layout(model));
    }

    /// The slots of the open prosthesis panel, over the health window
    /// (`character-hud.md` §7.3).
    pub fn draw_health_panel(&mut self, ui: &mut Ui, model: &HudModel, list: &mut UiDrawList) {
        for (view, chr) in [
            (self.own.clone(), model.own.as_ref()),
            (self.grabbed.clone(), model.grabbed.as_ref()),
        ] {
            let (Some(view), Some(chr)) = (view, chr) else {
                continue;
            };
            let Some(panel) = model
                .health_panel
                .as_ref()
                .filter(|p| p.owner == view.owner && view.panel.is_some())
            else {
                continue;
            };
            for (i, &t) in view.types.iter().enumerate() {
                if view.hidden.get(i).copied().unwrap_or(true) || !layout::is_health(t) {
                    continue;
                }
                let s = SlotRef {
                    inv: view.inv,
                    slot: i,
                };
                let items = chr.slots.get(i).map_or(&[][..], Vec::as_slice);
                let dragged = !items.is_empty() && items.iter().all(|x| self.dragged.contains(x));
                let rect = view.geoms[i].rect;
                let d = SlotDraw {
                    s,
                    rect,
                    dir: view.dirs[i],
                    items,
                    locked: chr.locked,
                    greyed: false,
                    draw_item: !dragged || self.hovered.contains(&s),
                    hotkey: None,
                    slot_icon: None,
                    own_character: false,
                    item_inventory: false,
                };
                self.draw_slot(ui, model, list, &d);
                let c = rect.center();
                let centre = [c[0] as f32, c[1] as f32];
                let fit = |i: &Icon| (rect.w as f32 / i.source[2]).min(rect.h as f32 / i.source[3]);
                if t == slot::HEALTH_INTERFACE
                    && let Some(icon) = &panel.overlay
                {
                    icon_at(
                        list,
                        icon,
                        centre,
                        fit(icon),
                        Color::rgba(128, 128, 128, 255),
                    );
                }
                if let Some(name) = slot_type_name(t)
                    && let Some(sprite) =
                        style_sprite(ui, &format!("InventorySlot.{name}"), State::None)
                    && let Some(icon) = style_icon(ui, &sprite, [0.5, 0.5])
                {
                    let scale = fit(&icon) * 0.6;
                    icon_at(list, &icon, centre, scale, Color::WHITE.mul_alpha(0.5));
                }
                if chr.intact_limbs & t != 0 {
                    list.rect(rect.to_f32(), Color::BLACK.mul_alpha(0.65).to_f32());
                }
            }
        }
    }

    /// §7 step 2: the container window and the containers inside machine
    /// interfaces (their slots only; the interface draws the frame).
    pub fn draw_windows(
        &mut self,
        ui: &mut Ui,
        model: &HudModel,
        texts: &dyn HudTexts,
        list: &mut UiDrawList,
    ) {
        self.draw_window(ui, model, texts, list);
        for e in self.embedded.clone() {
            let Some(c) = self.container_of_inv(model, e.inv).cloned() else {
                continue;
            };
            for (k, g) in e.grid.slots.iter().enumerate() {
                let s = SlotRef {
                    inv: e.inv,
                    slot: k,
                };
                let items = c.slots.get(k).map_or(&[][..], Vec::as_slice);
                let mouse_on = self.hovered.contains(&s);
                let all_dragged =
                    !items.is_empty() && items.iter().all(|x| self.dragged.contains(x));
                let d = SlotDraw {
                    s,
                    rect: g.rect,
                    dir: -1,
                    items,
                    locked: c.locked,
                    greyed: c.non_interactable,
                    draw_item: !(!self.dragged.is_empty() && all_dragged && !mouse_on),
                    hotkey: None,
                    slot_icon: c.slot_icons.get(k).and_then(Option::as_ref),
                    own_character: false,
                    item_inventory: true,
                };
                self.draw_slot(ui, model, list, &d);
            }
        }
    }

    /// §7 step 3: open sub-inventories, the dragged item and the slot
    /// tooltip.
    pub fn draw_front_layer(
        &mut self,
        ui: &mut Ui,
        model: &HudModel,
        texts: &dyn HudTexts,
        list: &mut UiDrawList,
    ) {
        if model.own.is_some() && !model.own_hidden {
            self.draw_front(ui, model, texts, list);
        }
        if let Some((r, tip)) = self.type_tooltip() {
            ui.draw_tooltip_at(list, r, &tip, TooltipPlacement::BelowCenter);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_character(
        &mut self,
        ui: &mut Ui,
        model: &HudModel,
        texts: &dyn HudTexts,
        list: &mut UiDrawList,
        view: &super::CharView,
        chr: &HudCharacter,
        own: bool,
    ) {
        let mut area: Option<Rect> = None;
        for i in 0..view.geoms.len() {
            if view.hidden.get(i).copied().unwrap_or(true) || layout::is_health(view.types[i]) {
                continue;
            }
            let s = SlotRef {
                inv: view.inv,
                slot: i,
            };
            let items = chr.slots.get(i).map_or(&[][..], Vec::as_slice);
            let mouse_on = self.hovered.contains(&s);
            let all_dragged = !items.is_empty() && items.iter().all(|x| self.dragged.contains(x));
            let d = SlotDraw {
                s,
                rect: view.geoms[i].rect,
                dir: view.dirs[i],
                items,
                locked: chr.locked,
                greyed: false,
                draw_item: !(!self.dragged.is_empty() && all_dragged && !mouse_on),
                hotkey: if own {
                    view.keys.get(i).copied().flatten()
                } else {
                    None
                },
                slot_icon: None,
                own_character: own,
                item_inventory: false,
            };
            self.draw_slot(ui, model, list, &d);
            area = Some(area.map_or(view.geoms[i].interact, |a| {
                layout::union(a, view.geoms[i].interact)
            }));
        }
        // Second pass: limb and hand icons, equip buttons (§6.2–§6.4). The
        // health window covers those of its slots.
        for i in 0..view.geoms.len() {
            if view.hidden.get(i).copied().unwrap_or(true) || layout::is_health(view.types[i]) {
                continue;
            }
            let rect = view.geoms[i].rect;
            let t = view.types[i];
            let items = chr.slots.get(i).map_or(&[][..], Vec::as_slice);
            let dragged_away = !items.is_empty()
                && items.iter().all(|x| self.dragged.contains(x))
                && !view.geoms[i].interact.contains(self.mouse);
            let first = items.first().and_then(|x| model.items.get(x));
            let only_any = first.is_some_and(|x| x.allowed_slots == [slot::ANY]);
            if (items.is_empty() || dragged_away || only_any)
                && t & slot::PROSTHETICS == 0
                && let Some(name) = slot_type_name(t)
                && let Some(sprite) =
                    style_sprite(ui, &format!("InventorySlot.{name}"), State::None)
                && let Some(icon) = style_icon(ui, &sprite, [0.5, 0.5])
            {
                let color = named_color(ui, "EquipmentSlotIconColor", Color::rgba(99, 70, 64, 255));
                let scale = rect.w as f32 / icon.source[2];
                let c = rect.center();
                icon_at(list, &icon, [c[0] as f32, c[1] as f32], scale, color);
            }
            if let Some(x) = first
                && !dragged_away
            {
                for (hand, origin, at) in [
                    (slot::LEFT_HAND, [0.35, 0.75], [rect.x, rect.bottom()]),
                    (
                        slot::RIGHT_HAND,
                        [0.65, 0.75],
                        [rect.right(), rect.bottom()],
                    ),
                ] {
                    if !chr.in_slot_type(x.id, hand) {
                        continue;
                    }
                    let name = if hand == slot::LEFT_HAND {
                        "LeftHand"
                    } else {
                        "RightHand"
                    };
                    if let Some(sprite) =
                        style_sprite(ui, &format!("InventorySlot.{name}"), State::None)
                        && let Some(icon) = style_icon(ui, &sprite, origin)
                    {
                        let scale = rect.w as f32 / icon.source[2] * 0.7;
                        icon_at(
                            list,
                            &icon,
                            [at[0] as f32, at[1] as f32],
                            scale,
                            Color::WHITE.mul_alpha(0.6),
                        );
                    }
                }
                if super::show_equip_button(x, chr) {
                    let s = SlotRef {
                        inv: view.inv,
                        slot: i,
                    };
                    let state = self.equip_states.get(&s).copied().unwrap_or_default();
                    let r = self.m.equip_button(rect, view.dirs[i], [0.0; 2]);
                    if let Some(atlas) = &model.atlas.inventory {
                        let mut color = Color::WHITE;
                        if chr.locked {
                            color = color.mul_alpha(0.5);
                        }
                        quad(
                            list,
                            atlas,
                            [
                                EQUIP_X,
                                equip_source_y(chr.has_equipped(x.id), state),
                                EQUIP_SIZE[0],
                                EQUIP_SIZE[1],
                            ],
                            r.to_f32(),
                            color,
                        );
                    }
                }
            }
        }
        // Locked overlay (§6.5), else the hovered equip button's tooltip.
        if chr.locked {
            if let Some(a) = area {
                list.rect(a.to_f32(), Color::rgba(30, 30, 30, 100).to_f32());
                if let Some(sprite) = style_sprite(ui, "LockIcon", State::None)
                    && let Some(icon) = style_icon(ui, &sprite, [0.5, 0.5])
                {
                    let scale = (a.h as f32 / 43.0 * 0.7).min(1.0);
                    let c = a.center();
                    let color = ui
                        .resources()
                        .styles
                        .style("LockIcon")
                        .map_or(Color::WHITE, |s| s.color);
                    icon_at(list, &icon, [c[0] as f32, c[1] as f32], scale, color);
                }
                if a.contains(self.mouse) {
                    let tag = if chr.handcuffed {
                        "handcuffed"
                    } else {
                        "inventorylocked.handslost"
                    };
                    if let Some(t) = texts.text(tag) {
                        let side = a.h;
                        let c = a.center();
                        let target = Rect::new(c[0] - side / 2, c[1] - side / 2, side, side);
                        ui.draw_tooltip_at(list, target, &t, TooltipPlacement::BelowCenter);
                    }
                }
            }
        } else if let Some(s) = self.hovered_equip
            && s.inv == view.inv
            && let Some(key) = self.equip_tooltips.get(&s)
            && !key.is_empty()
        {
            let (tag, held) = key.split_once('\u{1f}').unwrap_or((key.as_str(), ""));
            if let Some(t) = texts.text(tag) {
                let t = t.replace("[equippeditem]", held);
                if let Some(r) = self.equip_rect(s) {
                    ui.draw_tooltip_at(list, r, &t, TooltipPlacement::BelowCenter);
                }
            }
        }
    }

    /// One slot (§5.1).
    fn draw_slot(&self, ui: &mut Ui, model: &HudModel, list: &mut UiDrawList, d: &SlotDraw<'_>) {
        let mut r = d.rect;
        let flash = self.flashes.get(&d.s);
        if let Some(f) = flash {
            let c = f.current();
            if c.a > 0 {
                let k = f32::from(c.a) / 255.0 * f.scale_up * 0.5;
                r = inflate(r, int(r.w as f32 * k), int(r.h as f32 * k));
            }
        }
        let mut slot_color = if d.greyed {
            Color::rgba(128, 128, 128, 255)
        } else {
            Color::WHITE
        };
        if d.locked {
            slot_color = Color::rgba(128, 128, 128, 255).mul_alpha(0.5);
        }
        if let Some(atlas) = &model.atlas.inventory {
            quad(list, atlas, SLOT_SOURCE, r.to_f32(), slot_color);
        }
        let first = d.items.first().and_then(|x| model.items.get(x));
        // Drop target glow.
        if !self.dragged.is_empty()
            && self.hovered.contains(&d.s)
            && self.drop_glow == Some(d.s)
            && let Some(glow) = ui.resources().styles.sprite("UIGlow").cloned()
        {
            let green = named_color(ui, "Green", Color::rgba(154, 213, 163, 255));
            nine_slice(ui, list, &glow, r, green);
        }
        if let (Some(x), true) = (first, d.draw_item) {
            let indicator = x.container.as_ref().and_then(|c| c.indicator.clone());
            if x.damaged()
                && !x.hide_condition_bar
                && !x
                    .container
                    .as_ref()
                    .is_some_and(|c| c.condition_in_indicator && c.indicator.is_some())
            {
                let area = if indicator.is_some() {
                    self.m.inside_strip(r)
                } else {
                    self.m.outside_strip(r, d.dir)
                };
                self.draw_bar(
                    ui,
                    list,
                    area,
                    x.condition_fraction(),
                    "Default",
                    false,
                    d.locked,
                );
            }
            if let Some(ind) = &indicator {
                let pulsate = ind.custom_style
                    && ind.value < 0.25
                    && d.own_character
                    && model.own.as_ref().is_some_and(|o| o.has_equipped(x.id));
                self.draw_bar(
                    ui,
                    list,
                    self.m.outside_strip(r, d.dir),
                    ind.value,
                    &ind.style,
                    pulsate,
                    d.locked,
                );
            }
            if x.quality != 0
                && let Some(glow) = style_sprite(ui, "InnerGlowSmall", State::None)
            {
                let name = match x.quality {
                    -1 => "ItemQualityColorPoor",
                    1 => "ItemQualityColorGood",
                    2 => "ItemQualityColorExcellent",
                    3 => "ItemQualityColorMasterwork",
                    _ => "ItemQualityColorNormal",
                };
                let c = named_color(ui, name, Color::WHITE).mul_alpha(0.5);
                nine_slice(ui, list, &glow, r, c);
            }
        } else if d.item_inventory
            && let Some(icon) = d.slot_icon
        {
            let color = named_color(ui, "EquipmentSlotIconColor", Color::rgba(99, 70, 64, 255));
            let scale = (r.w as f32 / icon.source[2]).min(r.h as f32 / icon.source[3]) * 0.8;
            let c = r.center();
            let centred = Icon {
                origin: [0.5, 0.5],
                ..icon.clone()
            };
            icon_at(list, &centred, [c[0] as f32, c[1] as f32], scale, color);
        }
        if let Some(f) = flash {
            let c = f.current();
            if c.a > 0
                && let Some(glow) = ui.resources().styles.sprite("UIGlow").cloned()
            {
                nine_slice(ui, list, &glow, r, c);
            }
        }
        if let (Some(x), true) = (first, d.draw_item) {
            if let Some(icon) = &x.icon {
                let [_, _, w, h] = icon.source;
                let scale = ((r.w as f32 - 10.0) / w)
                    .min((r.h as f32 - 10.0) / h)
                    .min(2.0);
                let c = r.center();
                let pos = [c[0] as f32, c[1] as f32];
                let all_stuck = d
                    .items
                    .iter()
                    .all(|i| model.items.get(i).is_some_and(|x| x.stuck_in_hand));
                let none_interactable = d
                    .items
                    .iter()
                    .all(|i| model.items.get(i).is_some_and(|x| !x.interactable));
                let mut color = x.color;
                if d.locked || all_stuck || none_interactable {
                    color = color.mul_alpha(0.5);
                }
                // The wobble of a highlight (§5.2) needs rotated quads; the
                // UI draw list has none, so the icon stays upright.
                if x.dimmed {
                    color = color.lerp(Color::TRANSPARENT, 0.5);
                } else {
                    icon_at(
                        list,
                        icon,
                        [pos[0] + 2.0, pos[1] + 2.0],
                        scale,
                        Color::BLACK.mul_alpha(0.6),
                    );
                }
                icon_at(list, icon, pos, scale, color);
            }
            // Stack count (§5.4).
            let limit = d
                .items
                .first()
                .map_or(1, |_| self.slot_limit_of(model, d.s));
            let count = if self.hovered.contains(&d.s) {
                d.items.len()
            } else {
                d.items.iter().filter(|i| !self.dragged.contains(i)).count()
            };
            if limit > 1 && (!x.damaged() || x.condition <= 0.0001 || count > 1) {
                let s = format!("x{count}");
                let size = measure(ui, "SmallFont", &s);
                let at = [
                    r.right() as f32 - size[0] - 4.0,
                    r.bottom() as f32 - size[1] - 2.0,
                ];
                text(
                    ui,
                    list,
                    "SmallFont",
                    &s,
                    [at[0] + 1.0, at[1] + 1.0],
                    Color::BLACK,
                    1.0,
                );
                text(ui, list, "SmallFont", &s, at, Color::WHITE, 1.0);
            }
        }
        // Told to be left alone or taken apart (§5.6 steps 1–2).
        if let Some(mark) = first_mark(model, d.items) {
            if let Some((icon, color)) = &model.marks[mark as usize] {
                let (at, size) = self.order_mark(r);
                let hovered = self.on_side_icon(self.order_mark(r));
                let color = if hovered {
                    color.lerp(Color::WHITE, 0.5)
                } else {
                    *color
                };
                icon_at(list, icon, at, size / icon.source[2], color);
            }
        }
        // Stolen (§5.6 step 3): a red hand on the left.
        else if d
            .items
            .iter()
            .any(|i| model.items.get(i).is_some_and(|x| x.illegitimate))
            && let Some(sprite) = style_sprite(ui, "InventorySlot.LeftHand", State::None)
            && let Some(icon) = style_icon(ui, &sprite, [0.5, 0.5])
        {
            let (at, size) = self.stolen_icon(r);
            let mut color = named_color(ui, "Red", Color::rgba(255, 0, 0, 255));
            if self.on_side_icon(self.stolen_icon(r)) {
                color = color.lerp(Color::WHITE, 0.5);
            }
            icon_at(list, &icon, at, size / icon.source[2], color);
        }
        // Hotkey (§5.7).
        if d.own_character
            && !d.locked
            && let Some(k) = d.hotkey
            && k < 10
            && let Some(atlas) = &model.atlas.inventory
        {
            let dst = [
                r.x as f32,
                r.y as f32,
                int(r.w as f32 * 1.15) as f32,
                int(r.h as f32 * 1.15) as f32,
            ];
            quad(list, atlas, HOTKEY_SOURCE, dst, slot_color);
            if let Some(name) = model.hotkey_names.get(k) {
                let at = [
                    (r.x + int(4.25 * self.m.u)) as f32,
                    (r.y + int((0.5 * self.m.u).ceil())) as f32,
                ];
                text(ui, list, "HotkeyFont", name, at, Color::BLACK, self.m.a);
            }
        }
    }

    /// Centre and size of the icon of a stolen item in slot `r` (§5.6).
    pub(super) fn stolen_icon(&self, r: Rect) -> ([f32; 2], f32) {
        let size = 25.0 * self.m.g;
        let at = [r.x as f32 + 0.2 * size, r.bottom() as f32 - 1.2 * size];
        (at, size)
    }

    /// Centre and size of the icon of an order about the item in slot `r`.
    pub(super) fn order_mark(&self, r: Rect) -> ([f32; 2], f32) {
        let size = 25.0 * self.m.g;
        let at = [
            r.right() as f32 - 0.2 * size,
            r.bottom() as f32 - 1.2 * size,
        ];
        (at, size)
    }

    /// The order the icon under the mouse in slot `s` offers.
    pub(super) fn offered_order(
        &self,
        model: &HudModel,
        s: SlotRef,
    ) -> Option<(ItemId, &'static str)> {
        let items = self.slot_items(model, s);
        let mark = first_mark(model, items)?;
        let r = self.slot_rect(s)?;
        self.on_side_icon(self.order_mark(r))
            .then(|| Some((*items.first()?, mark.undo())))?
    }

    fn on_side_icon(&self, ([x, y], size): ([f32; 2], f32)) -> bool {
        let d = [self.mouse[0] - x, self.mouse[1] - y];
        d[0].hypot(d[1]) < size / 2.0
    }

    fn slot_limit_of(&self, model: &HudModel, s: SlotRef) -> i32 {
        if let Some(c) = model.own.as_ref().filter(|c| c.inv == s.inv) {
            return c.slot_limits.get(s.slot).copied().unwrap_or(1);
        }
        if let Some(c) = model.grabbed.as_ref().filter(|c| c.inv == s.inv) {
            return c.slot_limits.get(s.slot).copied().unwrap_or(1);
        }
        self.container_of_inv(model, s.inv)
            .and_then(|c| c.slot_limits.get(s.slot).copied())
            .unwrap_or(1)
    }

    /// A condition or contained-state bar (§5.3).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_bar(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        area: Rect,
        value: f32,
        style: &str,
        pulsate: bool,
        locked: bool,
    ) {
        let styles = Arc::clone(&ui.resources().styles);
        let half = |c: Color| if locked { c.mul_alpha(0.5) } else { c };
        let background = half(named_color(
            ui,
            "ColorInventoryBackground",
            Color::rgba(56, 56, 56, 255),
        ));
        let fill = half(gradient(value, &styles));
        let name = format!("ContainedStateIndicator.{style}");
        let resolved = styles
            .style(&name)
            .or_else(|| styles.style("ContainedStateIndicator.Default"));
        let sprite = resolved
            .and_then(|s| s.sprites_for(State::None).next().cloned())
            .and_then(|s| style_icon(ui, &s, [0.5, 0.5]));
        let empty = resolved
            .and_then(|s| s.sprites_for(State::Hover).next().cloned())
            .and_then(|s| style_icon(ui, &s, [0.5, 0.5]));
        let Some(sprite) = sprite else {
            // Without a sprite: a plain bar.
            let a = inflate(area, 0, -2);
            list.rect(a.to_f32(), background.to_f32());
            let w = int(a.w as f32 * value);
            list.rect(
                [a.x as f32, a.y as f32, w as f32, a.h as f32],
                fill.mul_alpha(0.8).to_f32(),
            );
            list.rect(
                [(a.x + w) as f32, a.y as f32, 1.0, a.h as f32],
                Color::BLACK.mul_alpha(0.8).to_f32(),
            );
            return;
        };
        let [sx, sy, sw, sh] = sprite.source;
        let mut scale = (area.w as f32 / sw).min(area.h as f32 / sh);
        if pulsate {
            scale += ((self.time * 5.0).sin() + 1.0) * 0.2;
        }
        let c = area.center();
        let centre = [c[0] as f32, c[1] as f32];
        let left = centre[0] - sw * scale / 2.0;
        let top = centre[1] - sh * scale / 2.0;
        quad(
            list,
            &sprite.texture,
            sprite.source,
            [left, top, sw * scale, sh * scale],
            background,
        );
        if value > 0.0 {
            let fw = sw * value.min(1.0);
            quad(
                list,
                &sprite.texture,
                [sx, sy, fw, sh],
                [left, top, fw * scale, sh * scale],
                fill,
            );
            let sliver = (1.0 / scale).ceil().max(2.0);
            quad(
                list,
                &sprite.texture,
                [sx + fw, sy, sliver, sh],
                [left + fw * scale, top, sliver * scale, sh * scale],
                half(Color::BLACK),
            );
        } else if let Some(e) = empty {
            let overlay = half(named_color(
                ui,
                "ColorInventoryEmptyOverlay",
                Color::rgba(125, 125, 125, 255),
            ));
            let [_, _, ew, eh] = e.source;
            quad(
                list,
                &e.texture,
                e.source,
                [
                    centre[0] - ew * scale / 2.0,
                    centre[1] - eh * scale / 2.0,
                    ew * scale,
                    eh * scale,
                ],
                overlay,
            );
        }
    }

    // ---- container window (§4.2) ----

    fn draw_window(
        &mut self,
        ui: &mut Ui,
        model: &HudModel,
        _texts: &dyn HudTexts,
        list: &mut UiDrawList,
    ) {
        let Some(w) = self.window.clone() else { return };
        let Some(c) = self.container_of_inv(model, w.inv).cloned() else {
            return;
        };
        if w.style.is_empty() {
            // No `<GuiFrame>`: a black × 0.8 background behind the grid.
            if let Some(bg) = w.grid.background([0.0; 2]) {
                list.rect(bg.to_f32(), Color::BLACK.mul_alpha(0.8).to_f32());
            }
        } else if let Some(style) = ui.resources().styles.style(&w.style).cloned() {
            // The item frame margin is capped by the frame sprite's borders
            // (§4.2 step 1); a new cap rebuilds the window.
            let cap = style.sprites_for(State::None).next().and_then(|sp| {
                let [x0, y0, x1, y1] = sp.slice?;
                let [sx, sy, sw, sh] = sp.sprite.source?;
                Some([(x0 - sx) + (sx + sw - x1), (y0 - sy) + (sy + sh - y1)])
            });
            if cap != self.frame_border_cap {
                self.frame_border_cap = cap;
                self.window = None;
            }
            for sprite in style.sprites_for(State::None) {
                nine_slice(ui, list, sprite, w.frame, style.color.with_own_alpha());
            }
            if w.draggable
                && let Some(sprite) = style_sprite(ui, "GUIDragIndicatorHorizontal", State::None)
                && let Some(icon) = style_icon(ui, &sprite, [0.5, 0.5])
            {
                let h = (w.margin[1] / 4) as f32;
                let scale = h / icon.source[3];
                let color = ui
                    .resources()
                    .styles
                    .style("GUIDragIndicatorHorizontal")
                    .map_or(Color::WHITE, |s| s.color);
                let c = w.frame.center();
                icon_at(
                    list,
                    &icon,
                    [c[0] as f32, w.frame.y as f32 + w.margin[1] as f32 / 4.0],
                    scale,
                    color,
                );
            }
        }
        // Label (§4.2 step 2).
        if let Some((label, at, _)) = &w.label {
            let width = w.content.w - w.buttons.iter().map(|(r, _)| r.w + 3).sum::<i32>();
            if let Some(font) = ui.font("SubHeadingFont") {
                let wrapped = ui
                    .text_renderer()
                    .wrap(&font, label, width.max(1) as f32)
                    .unwrap_or_else(|_| label.clone());
                let size = ui
                    .text_renderer()
                    .measure(&font, &wrapped)
                    .map_or([0.0; 2], |(w, h)| [w, h]);
                let color = ui
                    .resources()
                    .styles
                    .style("GUITextBlock")
                    .map_or(Color::rgba(228, 217, 167, 255), |s| s.text_color);
                list.cmds.push(DrawCmd::Text {
                    font,
                    text: wrapped,
                    origin: [at[0] as f32, at[1] as f32],
                    color: color.to_f32(),
                    scale: 1.0,
                    align: abyssal_font::LineAlign::Left,
                    colors: None,
                });
                let mut height = size[1].ceil() as i32;
                // The container type line under the label (§4.5).
                let mut type_rect = None;
                if let Some((line, _)) = w.type_line.clone()
                    && let Some(small) = ui.font("SmallFont")
                {
                    let wrapped = ui
                        .text_renderer()
                        .wrap(&small, &line, width.max(1) as f32)
                        .unwrap_or_else(|_| line.clone());
                    let tsize = ui
                        .text_renderer()
                        .measure(&small, &wrapped)
                        .map_or([0.0; 2], |(w, h)| [w, h]);
                    let dim = ui
                        .resources()
                        .styles
                        .color("TextColorDim")
                        .unwrap_or(Color::rgba(153, 153, 153, 153));
                    let y = at[1] + height;
                    list.cmds.push(DrawCmd::Text {
                        font: small,
                        text: wrapped,
                        origin: [at[0] as f32, y as f32],
                        color: dim.to_f32(),
                        scale: 1.0,
                        align: abyssal_font::LineAlign::Left,
                        colors: None,
                    });
                    let th = tsize[1].ceil() as i32;
                    type_rect = Some(Rect::new(at[0], y, width.max(1), th));
                    height += th;
                }
                self.set_type_rect(type_rect);
                self.set_label_height(height);
            }
        }
        // Sort and merge buttons.
        for (i, (r, sort)) in w.buttons.iter().enumerate() {
            let name = if *sort {
                "SortItemsButton"
            } else {
                "MergeStacksButton"
            };
            let Some(style) = ui.resources().styles.style(name).cloned() else {
                continue;
            };
            let hovered = self.button_hover == Some(i);
            let color = if hovered {
                style.hover_color
            } else {
                style.color
            };
            if let Some(sprite) = style.sprites_for(State::None).next()
                && let Some(icon) = style_icon(ui, sprite, [0.5, 0.5])
            {
                let scale = (r.w as f32 / icon.source[2]).min(r.h as f32 / icon.source[3]);
                let c = r.center();
                icon_at(list, &icon, [c[0] as f32, c[1] as f32], scale, color);
            }
        }
        let w = self.window.clone().unwrap_or(w);
        for (k, g) in w.grid.slots.iter().enumerate() {
            let s = SlotRef {
                inv: w.inv,
                slot: k,
            };
            let items = c.slots.get(k).map_or(&[][..], Vec::as_slice);
            let mouse_on = self.hovered.contains(&s);
            let all_dragged = !items.is_empty() && items.iter().all(|x| self.dragged.contains(x));
            let d = SlotDraw {
                s,
                rect: g.rect,
                dir: -1,
                items,
                locked: c.locked,
                greyed: c.non_interactable,
                draw_item: !(!self.dragged.is_empty() && all_dragged && !mouse_on),
                hotkey: None,
                slot_icon: c.slot_icons.get(k).and_then(Option::as_ref),
                own_character: false,
                item_inventory: true,
            };
            self.draw_slot(ui, model, list, &d);
        }
    }

    // ---- front layer (§7 step 3) ----

    fn draw_front(
        &mut self,
        ui: &mut Ui,
        model: &HudModel,
        texts: &dyn HudTexts,
        list: &mut UiDrawList,
    ) {
        for idx in 0..self.subs.len() {
            let sub = self.subs[idx].clone();
            let Some(l) = &sub.layout else { continue };
            let Some(c) = model
                .items
                .get(&sub.item)
                .and_then(|x| x.container.as_ref())
            else {
                continue;
            };
            let moved = sub.movable.is_some_and(|m| m.placed);
            let parent = self.slot_rect(sub.parent);
            let dir = self.geom(sub.parent).map_or(-1, |g| g.2);
            // §3.4: slide out from behind the parent slot.
            let clip = match (moved, parent) {
                (false, Some(p)) if dir > 0 => Some([
                    0.0,
                    p.bottom() as f32,
                    self.m.w as f32,
                    (self.m.h - p.bottom()).max(0) as f32,
                ]),
                (false, Some(p)) => Some([0.0, 0.0, self.m.w as f32, p.y.max(0) as f32]),
                _ => None,
            };
            list.clip(clip);
            if let Some(bg) = sub.background {
                list.rect(bg.to_f32(), Color::BLACK.mul_alpha(0.8).to_f32());
            }
            self.draw_sub_slots(ui, model, list, &sub, l, c);
            list.clip(None);
            if let Some(mv) = sub.movable.filter(|m| m.placed) {
                let base = Color::rgba(60, 60, 60, 255);
                let hovered = mv.handle.contains(self.mouse);
                let color = if self.sub_drag.is_some() && self.sub_drag != Some(idx) {
                    base.mul_alpha(0.7)
                } else if hovered {
                    base.lerp(Color::WHITE, 0.25)
                } else {
                    base
                };
                list.rect(mv.handle.to_f32(), color.to_f32());
                if let Some(sprite) = style_sprite(ui, "GUIDragIndicator", State::None)
                    && let Some(icon) = style_icon(ui, &sprite, [0.0, 0.5])
                {
                    let c = mv.handle.center();
                    icon_at(
                        list,
                        &icon,
                        [mv.handle.x as f32, c[1] as f32],
                        1.25 * self.m.u,
                        Color::WHITE,
                    );
                }
            }
        }
        self.draw_dragged(ui, model, texts, list);
        // Slot tooltip (§9).
        if let Some(sel) = self.selected.clone()
            && self.dragged.is_empty()
            && let Some(rect) = self.slot_rect(sel.slot)
        {
            let items = self.slot_items(model, sel.slot);
            let about = match first_mark(model, items) {
                Some(m) => self
                    .on_side_icon(self.order_mark(rect))
                    .then(|| m.tooltip()),
                None => (self.on_side_icon(self.stolen_icon(rect))
                    && items
                        .iter()
                        .any(|i| model.items.get(i).is_some_and(|x| x.illegitimate)))
                .then_some("tooltip.stolenitem"),
            };
            let tip = match about.and_then(|k| texts.text(k)) {
                Some(t) => t,
                None => self.slot_tooltip(model, texts, sel.slot),
            };
            if !tip.trim().is_empty() {
                ui.draw_tooltip_at(list, rect, &tip, TooltipPlacement::BottomRight);
            }
        }
    }

    fn draw_sub_slots(
        &self,
        ui: &mut Ui,
        model: &HudModel,
        list: &mut UiDrawList,
        sub: &super::OpenSub,
        l: &layout::SubLayout,
        c: &HudContainer,
    ) {
        for (k, g) in l.slots.iter().enumerate() {
            let s = SlotRef {
                inv: sub.inv,
                slot: k,
            };
            let items = c.slots.get(k).map_or(&[][..], Vec::as_slice);
            let mouse_on = self.hovered.contains(&s);
            let all_dragged = !items.is_empty() && items.iter().all(|x| self.dragged.contains(x));
            let d = SlotDraw {
                s,
                rect: offset(g.rect, l.draw_offset),
                dir: -1,
                items,
                locked: c.locked,
                greyed: c.non_interactable,
                draw_item: !(!self.dragged.is_empty() && all_dragged && !mouse_on),
                hotkey: None,
                slot_icon: c.slot_icons.get(k).and_then(Option::as_ref),
                own_character: false,
                item_inventory: true,
            };
            self.draw_slot(ui, model, list, &d);
        }
    }

    /// The dragged item and its label (§8.4).
    fn draw_dragged(
        &self,
        ui: &mut Ui,
        model: &HudModel,
        texts: &dyn HudTexts,
        list: &mut UiDrawList,
    ) {
        let Some(&first) = self.dragged.first() else {
            return;
        };
        if self
            .dragging_slot
            .is_some_and(|s| self.hovered.contains(&s))
        {
            return;
        }
        let Some(x) = model.items.get(&first) else {
            return;
        };
        let i = int(64.0 * self.m.g) as f32;
        let mouse = self.mouse;
        if let Some(icon) = &x.icon {
            let [_, _, w, h] = icon.source;
            let scale = (i / w).min(i / h).min(1.5);
            icon_at(
                list,
                icon,
                [mouse[0] + 2.0, mouse[1] + 2.0],
                scale,
                Color::BLACK,
            );
            icon_at(list, icon, mouse, scale, x.color);
        }
        if x.prefab_max_stack > 1 {
            let mut n = self.dragged.len() as i32;
            if let Some(sel) = &self.selected {
                n = n.min(self.slot_limit_drag(model, sel.slot, first));
            }
            let s = format!("x{n}");
            let at = [mouse[0] + 0.25 * i, mouse[1] + 0.25 * i];
            text(
                ui,
                list,
                "SmallFont",
                &s,
                [at[0] + 1.0, at[1] + 1.0],
                Color::BLACK,
                1.0,
            );
            let bright = named_color(ui, "TextColorBright", Color::WHITE);
            text(ui, list, "SmallFont", &s, at, bright, 1.0);
        }
        // The label, when nothing on the GUI is under the mouse and no slot
        // is selected.
        if self.selected.is_some() {
            return;
        }
        let green = Color::rgba(144, 238, 144, 255);
        let red = named_color(ui, "Red", Color::rgba(245, 105, 105, 255));
        let to_world = !model.has_selected_item && !model.health_window_open;
        let planting = model.planting.as_ref().filter(|p| match p.slot {
            Some(r) => p.fits && r.contains(mouse),
            None => p.seed && to_world,
        });
        let (action, color) = match (&model.focused_item, &model.focused_character) {
            _ if planting.is_some_and(|p| p.fits) => (
                texts
                    .text("PlantItemIn")
                    .unwrap_or_default()
                    .replace("[seedname]", &x.name)
                    .replace("[plantername]", planting.map_or("", |p| &p.name)),
                green,
            ),
            _ if planting.is_some() => (texts.text("DropItem").unwrap_or_default(), red),
            (Some((_, name)), _) if to_world => (
                texts
                    .text("PutItemIn")
                    .unwrap_or_default()
                    .replace("[itemname]", name),
                green,
            ),
            (None, Some((id, name)))
                if to_world && model.own.as_ref().is_none_or(|o| o.owner != *id) =>
            {
                (
                    texts
                        .text("GiveItemTo")
                        .unwrap_or_default()
                        .replace("[character]", name),
                    green,
                )
            }
            _ => (texts.text("DropItem").unwrap_or_default(), red),
        };
        let name_size = measure(ui, "Font", &x.name);
        let action_size = measure(ui, "SmallFont", &action);
        let tw = name_size[0].max(action_size[0]);
        let spacing = int(15.0 * self.m.g) as f32;
        let pad = [int(40.0 * self.m.g) as f32, int(20.0 * self.m.g) as f32];
        let flip = mouse[0] + 1.5 * tw > self.m.w as f32;
        let text_x = if flip {
            mouse[0] - i / 2.0 - spacing - tw
        } else {
            mouse[0] + i / 2.0 + spacing
        };
        let box_x = if flip { text_x } else { mouse[0] - i / 2.0 };
        let bg = [
            box_x - pad[0],
            mouse[1] - i / 2.0 - pad[1],
            i + tw + spacing + 2.0 * pad[0],
            i + 2.0 * pad[1],
        ];
        if let Some(glow) = style_sprite(ui, "OuterGlow", State::None) {
            let r = Rect::new(bg[0] as i32, bg[1] as i32, bg[2] as i32, bg[3] as i32);
            nine_slice(ui, list, &glow, r, Color::BLACK.mul_alpha(0.8));
        }
        let top = mouse[1] - (name_size[1] + action_size[1]) / 2.0;
        text(ui, list, "Font", &x.name, [text_x, top], Color::WHITE, 1.0);
        text(
            ui,
            list,
            "SmallFont",
            &action,
            [text_x, top + name_size[1]],
            color,
            1.0,
        );
    }

    fn slot_limit_drag(&self, model: &HudModel, s: SlotRef, _item: ItemId) -> i32 {
        let limit = self.slot_limit_of(model, s);
        if limit > 0 { limit } else { i32::MAX }
    }

    /// Is the own inventory in a non-default layout?
    pub fn own_layout(&self) -> Option<CharLayout> {
        self.own.as_ref().map(|v| v.layout)
    }
}

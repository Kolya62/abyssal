// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The radio channel panel above the chat box: arrows, the channel field,
//! the ten presets, the memory button and the jam warning.
//! Rules: docs/specs/chat.md §9.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::rect::Rect;
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

use super::layout::ChannelLayout;
use super::{CrewAction, Tip, draw_style};

/// The arrow and preset colour (`chat.md` §9).
const DEVICE_TEXT: Color = Color::rgba(51, 59, 46, 255);
/// Seconds of a green flash.
const FLASH: f32 = 0.5;

/// The radio the panel controls (C's transmitting chat-linked radio).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RadioModel {
    /// The radio item.
    pub item: u16,
    /// Its channel.
    pub channel: i32,
    /// Its presets.
    pub memory: [i32; 10],
    /// Jammed (jam timer > 0).
    pub jammed: bool,
}

/// Texts of the panel (game texts).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChannelTexts {
    /// `currentradiochannel`.
    pub field_tooltip: String,
    /// `radiochannelpreset` (`[index]`, `[channel]`).
    pub preset_tooltip: String,
    /// `saveradiochannelbutton`.
    pub memory: String,
    /// `saveradiochannelbuttontooltip`.
    pub memory_tooltip: String,
    /// `radiojammedwarning`.
    pub jammed: String,
    /// `hint.radiojammed`.
    pub jammed_hint: String,
}

/// The pure state rules of the panel (§9), separate from drawing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChannelState {
    /// Memory (store) mode.
    pub memory_mode: bool,
    /// The channel the field shows.
    pub shown: i32,
    /// The radio the panel was last filled from.
    pub radio: Option<u16>,
    /// Green flash of the strip and field (seconds left).
    pub flash: f32,
}

impl ChannelState {
    /// Follows the radio (§9 "when C's radio changes").
    pub fn sync(&mut self, radio: Option<&RadioModel>) {
        match radio {
            Some(r) if self.radio != Some(r.item) => {
                self.radio = Some(r.item);
                self.shown = r.channel;
            }
            Some(r) if !self.memory_mode => self.shown = r.channel,
            Some(_) => {}
            None => {
                self.radio = None;
                self.memory_mode = false;
            }
        }
    }

    /// Is preset `i` selected (§9 "set channel")?
    pub fn preset_selected(&self, radio: &RadioModel, i: usize) -> bool {
        !self.memory_mode && radio.memory.get(i) == Some(&radio.channel)
    }

    /// Can preset `i` be clicked (preset 0 cannot be overwritten)?
    pub fn preset_enabled(&self, i: usize) -> bool {
        !(self.memory_mode && i == 0)
    }

    /// A preset click: in memory mode the field's channel is stored first.
    /// Returns (store into preset, then set channel).
    pub fn preset_click(&mut self, radio: &RadioModel, i: usize) -> (Option<(usize, i32)>, i32) {
        if self.memory_mode {
            self.memory_mode = false;
            self.flash = FLASH;
            let ch = self.shown;
            return (Some((i, ch)), ch);
        }
        (None, radio.memory.get(i).copied().unwrap_or(0))
    }

    /// The memory button (§9): memory mode on, presets deselected.
    pub fn memory_click(&mut self) {
        self.memory_mode = true;
    }

    /// A primary click outside the strip cancels memory mode and restores
    /// the channel display.
    pub fn cancel(&mut self, radio: &RadioModel) {
        self.memory_mode = false;
        self.shown = radio.channel;
    }
}

/// Parses the field: digits only, unparsable → 0 (§9 field deselect).
pub fn parse_channel(text: &str) -> i32 {
    text.trim().parse::<i32>().unwrap_or(0).clamp(0, 10_000)
}

/// The channel field text: padded to 4 digits.
pub fn channel_text(channel: i32) -> String {
    format!("{channel:04}")
}

/// The panel.
#[derive(Debug, Default)]
pub struct ChannelPanel {
    /// Rules state.
    pub state: ChannelState,
    /// The field (a text box in the HUD's GUI tree).
    pub field: Option<NodeId>,
    field_text: String,
}

impl ChannelPanel {
    /// Per update. `panel` = the panel rect with the slide applied;
    /// `shown` = the panel is visible.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        ui: &mut Ui,
        panel: Rect,
        shown: bool,
        radio: Option<&RadioModel>,
        events: &[UiEvent],
        input: &super::CrewInput,
        actions: &mut Vec<CrewAction>,
        mouse_on: &mut bool,
    ) {
        let l = ChannelLayout::new(panel);
        self.state.flash = (self.state.flash - input.dt).max(0.0);
        if self.state.memory_mode && self.state.flash <= 0.0 {
            self.state.flash = FLASH;
        }
        self.state.sync(radio);
        let field = match self.field {
            Some(f) => f,
            None => {
                let f = ui.text_box(
                    None,
                    Layout::abs(l.field.w, l.field.h),
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("DigitalFrameLight"),
                );
                ui.set_text_box_max_len(f, Some(4));
                if let Some(block) = super::text_box_block(ui, f) {
                    ui.set_text_options(block, Some("DigitalFont"), false, None);
                    ui.set_text_color(block, DEVICE_TEXT);
                    // Text scale = min(height ÷ height of "0000" × 0.9, 1).
                    let h = ui
                        .font("DigitalFont")
                        .and_then(|font| ui.text_renderer().measure(&font, "0000").ok())
                        .map_or(0.0, |m| m.1);
                    if h > 0.0 {
                        ui.set_text_scale(block, (l.field.h as f32 / h * 0.9).min(1.0));
                    }
                }
                self.field = Some(f);
                f
            }
        };
        let visible = shown && radio.is_some();
        ui.set_visible(field, visible);
        ui.set_offset(field, [l.field.x, l.field.y]);
        ui.set_abs_size(field, [l.field.w, l.field.h]);
        let focused = ui.keyboard_focus() == Some(field);
        let Some(radio) = radio.filter(|_| visible) else {
            return;
        };
        if !focused {
            let t = channel_text(self.state.shown);
            if t != self.field_text {
                ui.set_text_box_text(field, &t);
                self.field_text = t;
            }
        }
        if panel.contains(input.mouse) {
            *mouse_on = true;
        }
        let usable = !radio.jammed;
        for ev in events {
            match *ev {
                UiEvent::TextChanged(id) if id == field => {
                    let text = ui.text_box_text(field);
                    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                    if digits != text {
                        ui.set_text_box_text(field, &digits);
                    }
                }
                UiEvent::Submitted(id) if id == field => ui.release_focus(),
                UiEvent::FocusLost(id) if id == field => {
                    let ch = parse_channel(&ui.text_box_text(field));
                    self.field_text.clear();
                    if usable {
                        actions.push(CrewAction::SetChannel {
                            item: radio.item,
                            channel: ch,
                        });
                        self.state.shown = ch;
                    }
                    actions.push(CrewAction::Sound(UiSound::PopupMenu));
                }
                _ => {}
            }
        }
        if !input.primary_clicked {
            return;
        }
        let m = input.mouse;
        if self.state.memory_mode && !l.presets.contains(m) && !l.memory.contains(m) {
            self.state.cancel(radio);
        }
        if l.left.contains(m) || l.right.contains(m) {
            let d = if l.left.contains(m) { -1 } else { 1 };
            if usable {
                let ch = (radio.channel + d).clamp(0, 10_000);
                self.state.shown = ch;
                actions.push(CrewAction::SetChannel {
                    item: radio.item,
                    channel: ch,
                });
            }
            actions.push(CrewAction::Sound(UiSound::PopupMenu));
        } else if l.memory.contains(m) && !self.state.memory_mode {
            self.state.memory_click();
            actions.push(CrewAction::Sound(UiSound::Select));
        } else if let Some(i) = (0..10).find(|&i| l.preset(i).contains(m))
            && self.state.preset_enabled(i)
        {
            let (store, ch) = self.state.preset_click(radio, i);
            if let Some((index, channel)) = store {
                actions.push(CrewAction::StorePreset {
                    item: radio.item,
                    index,
                    channel,
                });
            }
            if usable {
                self.state.shown = ch;
                actions.push(CrewAction::SetChannel {
                    item: radio.item,
                    channel: ch,
                });
            }
            actions.push(CrewAction::Sound(UiSound::PopupMenu));
        }
    }

    /// Draws the panel (its field is drawn by the GUI tree).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        panel: Rect,
        radio: &RadioModel,
        texts: &ChannelTexts,
        tip: &mut Option<Tip>,
        mouse: [f32; 2],
    ) {
        let l = ChannelLayout::new(panel);
        draw_style(ui, list, "GUIFrameBottom", State::None, panel, None);
        for (r, flip) in [(l.left, true), (l.right, false)] {
            let state = if r.contains(mouse) {
                State::Hover
            } else {
                State::None
            };
            draw_style(ui, list, "DeviceButton", state, r, None);
            let s = (r.h as f32 * 0.4) as i32;
            let ir = Rect::new(r.x + (r.w - s) / 2, r.y + (r.h - s) / 2, s, s);
            if let Some(sprite) = paint::style_sprite(ui, "GUIButtonHorizontalArrow", State::None) {
                let language = ui.resources().language.clone();
                let slice = ui.scale().slice_scale;
                crate::paint::draw_ui_sprite_flipped(
                    flip,
                    list,
                    &sprite,
                    ir,
                    DEVICE_TEXT,
                    &language,
                    slice,
                    ui.textures(),
                );
            }
        }
        if self.state.flash > 0.0 && self.state.memory_mode {
            let mut c = Color::rgba(0, 255, 0, 255);
            c.a = (120.0 * self.state.flash / FLASH) as u8;
            let g = (5.0 * ui.scale().scale) as i32;
            list.rect(
                Rect::new(
                    l.presets.x - g,
                    l.presets.y - g,
                    l.presets.w + 2 * g,
                    l.presets.h + 2 * g,
                )
                .to_f32(),
                c.to_f32(),
            );
        }
        draw_style(ui, list, "InnerFrame", State::None, l.presets, None);
        let green = paint::named(ui, "gui.Green", Color::rgba(0, 255, 0, 255));
        for i in 0..10 {
            let r = l.preset(i);
            let selected = self.state.preset_selected(radio, i);
            let enabled = self.state.preset_enabled(i);
            let hover = r.contains(mouse);
            let base = if selected {
                green
            } else {
                DEVICE_TEXT.lerp(Color::WHITE, 0.35)
            };
            let color = if !enabled {
                base.mul_alpha(0.4)
            } else if hover {
                base.lerp(Color::WHITE, 0.4)
            } else {
                base
            };
            let t = i.to_string();
            let s = paint::measure(ui, "SmallFont", &t);
            paint::text(
                ui,
                list,
                "SmallFont",
                &t,
                [
                    r.x as f32 + (r.w as f32 - s[0]) / 2.0,
                    r.y as f32 + (r.h as f32 - s[1]) / 2.0,
                ],
                color,
                1.0,
            );
            if hover {
                let ch = radio.memory.get(i).copied().unwrap_or(0);
                *tip = Some(Tip(
                    r,
                    texts
                        .preset_tooltip
                        .replace("[index]", &t)
                        .replace("[channel]", &channel_text(ch)),
                ));
            }
        }
        let mr = l.memory;
        let state = if self.state.memory_mode {
            State::Pressed
        } else if mr.contains(mouse) {
            State::Hover
        } else {
            State::None
        };
        draw_style(ui, list, "DeviceButton", state, mr, None);
        let s = paint::measure(ui, "Font", &texts.memory);
        paint::text(
            ui,
            list,
            "Font",
            &texts.memory,
            [
                mr.x as f32 + (mr.w as f32 - s[0]) / 2.0,
                mr.y as f32 + (mr.h as f32 - s[1]) / 2.0,
            ],
            if self.state.memory_mode {
                DEVICE_TEXT.mul_alpha(0.5)
            } else {
                DEVICE_TEXT
            },
            1.0,
        );
        if mr.contains(mouse) {
            *tip = Some(Tip(mr, texts.memory_tooltip.clone()));
        }
        if l.field.contains(mouse) {
            *tip = Some(Tip(l.field, texts.field_tooltip.clone()));
        }
        if radio.jammed {
            let s = paint::measure(ui, "Font", &texts.jammed);
            let at = [
                panel.x as f32 + (panel.w as f32 - s[0]) / 2.0,
                panel.y as f32 + (panel.h as f32 - s[1]) / 2.0,
            ];
            draw_style(
                ui,
                list,
                "OuterGlow",
                State::None,
                Rect::new(
                    at[0] as i32 - 10,
                    at[1] as i32 - 5,
                    s[0] as i32 + 20,
                    s[1] as i32 + 10,
                ),
                Some(Color::BLACK),
            );
            paint::text(
                ui,
                list,
                "Font",
                &texts.jammed,
                at,
                Color::rgba(255, 165, 0, 255),
                1.0,
            );
            if panel.contains(mouse) {
                *tip = Some(Tip(panel, texts.jammed_hint.clone()));
            }
        }
    }
}

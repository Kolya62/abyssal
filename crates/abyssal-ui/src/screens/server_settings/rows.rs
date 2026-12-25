// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The lines of the settings window: a setting with the control that
//! changes it.
//! Rules: `docs/specs/net-admin.md` §6.

use super::model::{Control, RowSpec, SettingValue, Shown};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::widgets::{
    Carousel, Number, Slider, SliderSpec, fit_row, named, percent, px, readable_time,
};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Marks a setting that does nothing on this server.
pub(super) const MARK: &str = " *";
/// At most this many packets means "no limit", fewer than that is risky.
const PACKETS: [f32; 2] = [1200.0, 3500.0];

/// How a line is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// The control in the right half; a slider at the left of its value.
    Plain,
    /// Small letters and the control in the last third (karma).
    Small,
}

#[derive(Debug)]
enum Widget {
    Nothing,
    Tick(NodeId),
    Slider(Slider, Shown),
    Options(Carousel, Vec<SettingValue>),
    Number(Number),
    Drop(NodeId, &'static [(&'static str, &'static str)]),
}

/// A line.
#[derive(Debug)]
pub(super) struct Row {
    spec: RowSpec,
    /// The whole line.
    pub root: NodeId,
    label: String,
    widget: Widget,
    /// The value when nobody has touched the control.
    base: Option<SettingValue>,
}

/// The heights of the controls.
fn line_height(ui: &Ui, style: &str) -> i32 {
    ui.style_height(style).unwrap_or(px(ui, 30.0)).max(1)
}

/// A line's group of width `w`, `h` high.
pub(super) fn line(ui: &mut Ui, list: NodeId, w: i32, h: i32) -> NodeId {
    let row = ui.group(Some(list), Layout::abs(w, h), true, Anchor::CenterLeft);
    ui.set_fixed_size(row, true);
    row
}

/// Text of a line that wraps and never leaves it; the line grows with it.
pub(super) fn label(
    ui: &mut Ui,
    row: NodeId,
    [w, least]: [i32; 2],
    text: &str,
    font: &'static str,
    tip: Option<String>,
) -> NodeId {
    let id = ui.text(
        Some(row),
        Layout::abs(w, least),
        text,
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_text_options(id, Some(font), true, None);
    ui.set_text_padding(id, [0.0; 4]);
    ui.set_tooltip(id, tip);
    ui.keep_words(id, 0.7);
    let h = (ui.text_height(id).ceil() as i32).max(least);
    ui.set_abs_size(id, [w, h]);
    let r = ui.rect(row);
    if h > r.h {
        ui.set_abs_size(row, [r.w, h]);
    }
    id
}

impl Row {
    /// Builds the line `w` wide into a list. Its text ends with `mark`.
    pub fn build(
        ui: &mut Ui,
        t: &dyn MenuTexts,
        list: NodeId,
        w: i32,
        spec: RowSpec,
        look: Look,
        mark: bool,
    ) -> Self {
        let mut text = t.game(spec.label);
        if mark {
            text.push_str(MARK);
        }
        let tip = (!spec.tip.is_empty())
            .then(|| t.game_opt(spec.tip))
            .flatten();
        let small = look == Look::Small;
        let font = if small { "SmallFont" } else { "Font" };
        let beside = if small { w * 3 / 10 } else { w / 2 };
        let height = line_height(ui, "GUITextBox");
        let (root, widget) = match spec.control {
            Control::Header => {
                let row = line(ui, list, w, px(ui, 34.0));
                let id = label(ui, row, [w, px(ui, 34.0)], &text, "SubHeadingFont", tip);
                ui.set_text_align(
                    id,
                    if small {
                        Alignment::CENTER
                    } else {
                        Alignment::BOTTOM_LEFT
                    },
                );
                let bright = named(ui, "TextColorBright");
                ui.set_text_color(id, bright);
                (row, Widget::Nothing)
            }
            Control::Tick => {
                let h = line_height(ui, "GUITickBox");
                let id = tick(ui, list, [w, h], &text, font);
                ui.set_tooltip(id, tip);
                (id, Widget::Tick(id))
            }
            Control::Slider([from, to, step], shown) => {
                let slider = SliderSpec {
                    header: "",
                    tooltip: "",
                    range: [from, to],
                    step,
                };
                let slider = if small {
                    Slider::beside(ui, list, slider, w)
                } else {
                    Slider::build(ui, list, t, slider)
                };
                ui.set_tooltip(slider.bar, tip.clone());
                (slider.root, Widget::Slider(slider, shown))
            }
            Control::Options(options) => {
                let row = line(ui, list, w, height);
                label(ui, row, [w - beside, height], &text, font, tip);
                let words = |(_, key, tip): &(&str, &str, &str)| {
                    let tip = (!tip.is_empty()).then(|| t.game_opt(tip)).flatten();
                    (t.game(key), tip.unwrap_or_default())
                };
                let holder = control(ui, row, beside, height);
                let it = Carousel::build(ui, holder, 1.0, options.iter().map(words).collect());
                let values = options.iter().map(|o| SettingValue::Text(o.0.to_owned()));
                (row, Widget::Options(it, values.collect()))
            }
            Control::Numbers(options) => {
                let row = line(ui, list, w, height);
                label(ui, row, [w - beside, height], &text, font, tip.clone());
                let words = |(n, key): &(i32, &str)| {
                    let text = if key.is_empty() {
                        n.to_string()
                    } else {
                        t.game(key)
                    };
                    (text, tip.clone().unwrap_or_default())
                };
                let holder = control(ui, row, beside, height);
                let it = Carousel::build(ui, holder, 1.0, options.iter().map(words).collect());
                let values = options.iter().map(|o| SettingValue::Int(o.0)).collect();
                (row, Widget::Options(it, values))
            }
            Control::Number(most) => {
                let row = line(ui, list, w, height);
                let beside = (w * 3 / 10).max(px(ui, 110.0));
                label(ui, row, [w - beside, height], &text, font, tip);
                (
                    row,
                    Widget::Number(Number::build(ui, row, beside, height, most)),
                )
            }
            Control::Drop(options) => {
                let row = line(ui, list, w, line_height(ui, "GUIDropDown"));
                let h = ui.rect(row).h;
                label(ui, row, [w - beside, h], &text, font, tip);
                let names: Vec<String> = options.iter().map(|o| t.game(o.1)).collect();
                let id = drop(ui, row, [beside, h], &names);
                (row, Widget::Drop(id, options))
            }
        };
        Self {
            spec,
            root,
            label: text,
            widget,
            base: None,
        }
    }

    /// The setting (empty for a header).
    pub fn setting(&self) -> &'static str {
        self.spec.setting
    }

    /// What the control says.
    pub fn value(&self, ui: &Ui) -> Option<SettingValue> {
        Some(match &self.widget {
            Widget::Nothing => return None,
            Widget::Tick(id) => SettingValue::Bool(ui.ticked(*id)),
            Widget::Slider(s, shown) => {
                let v = s.value(ui);
                match shown {
                    Shown::Packets => SettingValue::Int(v.floor() as i32),
                    _ => SettingValue::Float(v),
                }
            }
            Widget::Options(c, values) => values.get(c.index())?.clone(),
            Widget::Number(n) => SettingValue::Int(i32::try_from(n.value(ui)).ok()?),
            Widget::Drop(id, options) => {
                let chosen = options.get(ui.drop_down_selected(*id)?)?;
                SettingValue::Text(chosen.0.to_owned())
            }
        })
    }

    /// The new value, if the player has changed it.
    pub fn changed(&self, ui: &Ui) -> Option<(&'static str, SettingValue)> {
        let now = self.value(ui)?;
        let base = self.base.as_ref()?;
        (!now.same(base)).then_some((self.spec.setting, now))
    }

    /// The server says this value: it is shown unless the player has changed
    /// the control.
    pub fn take(&mut self, ui: &mut Ui, t: &dyn MenuTexts, value: &SettingValue) {
        if self.changed(ui).is_some() {
            self.base = Some(value.clone());
        } else {
            self.show(ui, t, value);
        }
    }

    /// Shows a value and counts it as unchanged.
    pub fn show(&mut self, ui: &mut Ui, t: &dyn MenuTexts, value: &SettingValue) {
        match &mut self.widget {
            Widget::Nothing => {}
            Widget::Tick(id) => ui.set_ticked(*id, value.on()),
            Widget::Slider(s, _) => s.set(ui, value.number()),
            Widget::Options(c, values) => {
                let same = |v: &SettingValue| match (v, value) {
                    (SettingValue::Text(a), SettingValue::Text(b)) => a.eq_ignore_ascii_case(b),
                    _ => v.same(value),
                };
                if let Some(i) = values.iter().position(same) {
                    c.select(ui, i);
                }
            }
            Widget::Number(n) => {
                let number = match value {
                    SettingValue::Int(v) => *v,
                    _ => value.number() as i32,
                };
                ui.set_text_box_text(n.field, &number.to_string());
            }
            Widget::Drop(id, options) => {
                let same = |o: &(&str, &str)| o.0.eq_ignore_ascii_case(value.text());
                if let Some(i) = options.iter().position(same) {
                    ui.select_drop_down(*id, i);
                }
            }
        }
        self.write(ui, t);
        self.base = self.value(ui);
    }

    /// Writes a slider's value beside it.
    fn write(&self, ui: &mut Ui, t: &dyn MenuTexts) {
        let Widget::Slider(s, shown) = &self.widget else {
            return;
        };
        let (label, v) = (&self.label, s.value(ui));
        let text = match shown {
            Shown::Percent => format!("{label} {}", percent(t, v)),
            Shown::PercentIn => label.replace("[percentage]", &format!("{:.0}", v * 100.0)),
            Shown::Time => format!("{label} {}", readable_time(t, v)),
            Shown::Hundred => format!("{label}: {}", percent(t, v / 100.0)),
            Shown::Packets if v <= PACKETS[0] => {
                format!("{label} {}", t.game("ServerSettingsNoLimit"))
            }
            Shown::Packets => format!("{label} {:.0}", v.floor()),
            Shown::Digits(n) => format!("{label}: {v:.n$}"),
        };
        if *shown == Shown::Packets {
            let color = if v <= PACKETS[0] {
                "Green"
            } else if v < PACKETS[1] {
                "Red"
            } else {
                "TextColorNormal"
            };
            let color = named(ui, color);
            ui.set_text_color(s.label, color);
            let mut tip = t.game(self.spec.tip);
            if v > PACKETS[0] && v < PACKETS[1] {
                tip = format!("{tip}\n\n{}", t.game("PacketLimitWarning"));
            }
            ui.set_tooltip(s.bar, Some(tip));
        }
        s.show(ui, &text);
    }

    /// Handles an event; true if it was this line's.
    pub fn event(&mut self, ui: &mut Ui, t: &dyn MenuTexts, event: &UiEvent) -> bool {
        match &mut self.widget {
            Widget::Nothing => false,
            Widget::Tick(id) => matches!(event, UiEvent::Toggled(i, _) if i == id),
            Widget::Slider(s, _) => {
                let mine = s.moved(event);
                if mine {
                    self.write(ui, t);
                }
                mine
            }
            Widget::Options(c, _) => c.event(ui, event, &|_| true),
            Widget::Number(n) => {
                n.event(ui, event);
                false
            }
            Widget::Drop(id, _) => matches!(event, UiEvent::Chosen(i, _) if i == id),
        }
    }
}

/// The content of a list and the width its lines may have, also when there is
/// a scroll bar beside them.
pub(super) fn list_room(ui: &mut Ui, list: NodeId) -> (NodeId, i32) {
    ui.set_list_scroll_always(list, true);
    ui.recompute();
    let content = ui.list_content(list);
    let w = ui.rect(content).w;
    ui.set_list_scroll_always(list, false);
    ui.recompute();
    (content, w)
}

/// Room for a control at the end of a line.
pub(super) fn control(ui: &mut Ui, row: NodeId, w: i32, h: i32) -> NodeId {
    let id = ui.group(Some(row), Layout::abs(w, h), true, Anchor::CenterLeft);
    ui.set_fixed_size(id, true);
    ui.recompute();
    id
}

/// A drop-down whose texts stay in it.
pub(super) fn drop(ui: &mut Ui, row: NodeId, [w, h]: [i32; 2], names: &[String]) -> NodeId {
    let id = ui.drop_down(Some(row), Layout::abs(w, h), names, None, StyleRef::Default);
    if let Some((button, list)) = ui.drop_down_parts(id) {
        ui.set_auto_scale(button, true, false);
        for item in ui.list_items(list) {
            ui.set_auto_scale(item, true, false);
        }
    }
    id
}

/// A tick box whose text is small, or on two lines, rather than cut off.
pub(super) fn tick(
    ui: &mut Ui,
    parent: NodeId,
    [w, h]: [i32; 2],
    text: &str,
    font: &'static str,
) -> NodeId {
    let id = ui.tick_box(Some(parent), Layout::abs(w, h), text, StyleRef::Default);
    ui.set_fixed_size(id, true);
    ui.set_text_options(id, Some(font), false, None);
    ui.set_auto_scale(id, true, false);
    if let Some(words) = ui.tick_box_label(id)
        && ui.text_scale(words) < 0.75
    {
        ui.set_text_options(id, None, true, None);
        fit_row(ui, id, words, h);
    }
    id
}

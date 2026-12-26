// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The windows of C# mods (`docs/specs/lua-mods.md` §11): the same model as for scripts ([`crate::windows`]). The
//! other end is `compat/src/Game/Gui.cs`.

use bevy_ecs::prelude::World;

use super::Plugins;
use super::asked::Given;
use super::wire::{Value, list};
use crate::windows::{Deed, Kind, Place, Widget, WidgetId, Windows};

/// What the player has done, as C# is told.
pub(super) fn deed(deed: Deed) -> &'static str {
    match deed {
        Deed::Clicked => "clicked",
        Deed::Ticked => "ticked",
        Deed::Moved => "moved",
        Deed::Typed => "typed",
        Deed::Entered => "entered",
        Deed::Focused => "focused",
        Deed::Chosen => "chosen",
    }
}

fn id(value: &Value) -> Option<WidgetId> {
    value.number().map(|n| WidgetId(n as u32))
}

fn whole([x, y]: [f32; 2]) -> [i32; 2] {
    [x as i32, y as i32]
}

fn text(value: &Value) -> Option<String> {
    Some(value.text().to_owned()).filter(|t| !t.is_empty())
}

fn color(value: &Value) -> Option<[u8; 4]> {
    match value.list() {
        [r, g, b, a] => Some([r, g, b, a].map(|c| c.number().unwrap_or(0.0) as u8)),
        _ => None,
    }
}

/// `Alignment.Center` and others: C# writes a combination as "Top, Left".
fn align(value: &Value) -> Option<String> {
    let text = text(value)?;
    Some(match text.as_str() {
        "CenterY, Left" => "CenterLeft".to_owned(),
        _ => text.replace(", ", ""),
    })
}

/// A new control: (kind, place, style, more).
fn make(windows: &mut Windows<()>, v: &Given<'_>) -> Value {
    let more = Given(v.get(3).list());
    let kind = match v.text(0) {
        "Group" => Kind::Group {
            horizontal: more.get(0).is_true(),
        },
        "Text" => Kind::Text,
        "Button" => Kind::Button,
        "TickBox" => Kind::TickBox,
        "Slider" => Kind::Slider,
        "List" => Kind::List,
        "TextBox" => Kind::TextBox,
        "Number" => Kind::Number,
        "MessageBox" => Kind::MessageBox,
        "Own" => Kind::Own,
        _ => Kind::Frame,
    };
    let at = Given(v.get(1).list());
    let mut place = Place {
        absolute: at.get(2).point().map(whole),
        pivot: text(at.get(4)),
        min: at.get(5).point().map(whole),
        max: at.get(6).point().map(whole),
        offset: at.get(7).point().unwrap_or_default(),
        shift: at.get(8).point().map(whole).unwrap_or_default(),
        ..Place::default()
    };
    place.relative = at.get(1).point().unwrap_or(place.relative);
    place.anchor = text(at.get(3)).unwrap_or(place.anchor);
    let mut widget = Widget::new(kind, id(at.get(0)), place);
    widget.style = text(v.get(2));
    match kind {
        Kind::Text | Kind::TextBox => {
            widget.text = more.text(0).to_owned();
            widget.text_color = color(more.get(1));
            widget.font = text(more.get(2));
            widget.align = align(more.get(3)).unwrap_or(widget.align);
            widget.wrap = more.get(4).is_true();
        }
        Kind::Button => {
            widget.text = more.text(0).to_owned();
            widget.align = align(more.get(1)).unwrap_or(widget.align);
        }
        Kind::TickBox => {
            widget.text = more.text(0).to_owned();
            widget.font = text(more.get(1));
        }
        Kind::Number => {
            widget.range = [f32::MIN, f32::MAX];
            if more.get(0).is_true() {
                (widget.decimals, widget.step) = (0, 1.0);
            }
        }
        Kind::MessageBox => {
            widget.title = more.text(0).to_owned();
            widget.text = more.text(1).to_owned();
        }
        _ => {}
    }
    let made = windows.add(widget);
    match kind {
        Kind::List => {
            windows.add(Widget::new(Kind::Content, Some(made), Place::default()));
        }
        Kind::MessageBox => {
            for label in more.get(2).list() {
                let mut button = Widget::new(Kind::BoxButton, Some(made), Place::default());
                button.text = label.text().to_owned();
                windows.add(button);
            }
        }
        _ => {}
    }
    made.0.into()
}

fn get(windows: &Windows<()>, of: WidgetId, what: &str) -> Option<Value> {
    let widget = windows.get(of)?;
    Some(match what {
        "rect" => {
            let [w, h] = windows.size(of);
            let [x, y, ..] = widget.shown.unwrap_or_default();
            list![x, y, w, h]
        }
        "enabled" => widget.enabled.into(),
        "visible" => widget.visible.into(),
        "selected" => widget.ticked.into(),
        "tooltip" => widget.tooltip.as_deref().into(),
        "text" => widget.text.as_str().into(),
        "value" => widget.value.into(),
        "content" => windows.content(of).0.into(),
        "children" => widget.children.iter().map(|c| c.0.into()).collect(),
        "caret" => [
            widget.shown.map_or(0.0, |s| s[0] as f32),
            widget.writing.caret,
        ]
        .into(),
        _ => return None,
    })
}

fn set(widget: &mut Widget<()>, what: &str, value: &Value) {
    let number = value.number().map(|n| n as f32);
    match (what, number) {
        ("enabled", _) => widget.enabled = value.is_true(),
        ("visible", _) => widget.visible = value.is_true(),
        ("selected", _) => widget.ticked = value.is_true(),
        ("tooltip", _) => widget.tooltip = text(value),
        ("text", _) => widget.text = value.text().to_owned(),
        ("align", _) => widget.align = align(value).unwrap_or_default(),
        ("color", _) => widget.color = color(value),
        ("text_color", _) => widget.text_color = color(value),
        ("stretch", _) => widget.stretch = value.is_true(),
        ("absolute_spacing", Some(v)) => widget.spacing.1 = v as i32,
        ("relative_spacing", Some(v)) => widget.spacing.0 = v,
        ("step", Some(v)) if v > 0.0 => widget.step = v,
        ("min", _) => {
            widget.range[0] = number.unwrap_or(f32::MIN);
            widget.value = widget.value.max(widget.range[0]);
        }
        ("max", _) => {
            widget.range[1] = number.unwrap_or(f32::MAX);
            widget.value = widget.value.min(widget.range[1]);
        }
        ("value", Some(v)) if widget.kind == Kind::Number => {
            widget.value = v.max(widget.range[0]).min(widget.range[1]);
        }
        ("value", Some(v)) => widget.value = v.clamp(0.0, 1.0),
        // As high as its text needs, plus what is asked for.
        ("fit_height", Some(padding)) if widget.writing.size[1] > 0.0 => {
            let [w, _] = widget.shown.map_or([0, 0], |s| [s[2], s[3]]);
            widget.place.absolute = Some([w, (widget.writing.size[1] + padding) as i32]);
        }
        _ => {}
    }
}

fn set_place(widget: &mut Widget<()>, what: &str, value: &Value) {
    let Some(at) = value.point() else {
        return;
    };
    let place = &mut widget.place;
    match what {
        "relative_size" => {
            place.relative = at;
            place.absolute = None;
        }
        "absolute_size" => place.absolute = Some(whole(at)),
        "relative_offset" => place.offset = at,
        "absolute_offset" => place.shift = whole(at),
        "min_size" => place.min = Some(whole(at)),
        "max_size" => place.max = Some(whole(at)),
        _ => {}
    }
}

/// Answers a request whose name begins with `gui.`; `None`: nobody knows it.
pub(super) fn answer(world: &mut World, what: &str, v: &Given<'_>) -> Option<Value> {
    let mut plugins = world.get_resource_mut::<Plugins>()?;
    let windows = &mut plugins.windows;
    Some(match what {
        "make" => make(windows, v),
        "remove" => {
            windows.remove(id(v.get(0))?);
            Value::Nothing
        }
        "get" => get(windows, id(v.get(0))?, v.text(1)).unwrap_or_default(),
        "set" => {
            if let Some(widget) = windows.change(id(v.get(0))?) {
                set(widget, v.text(1), v.get(2));
            }
            Value::Nothing
        }
        "place" => {
            if let Some(widget) = windows.change(id(v.get(0))?) {
                set_place(widget, v.text(1), v.get(2));
            }
            Value::Nothing
        }
        "pause_open" => windows.pause_menu().is_some().into(),
        "toggle_pause" => {
            windows.toggle_pause = true;
            Value::Nothing
        }
        "width" => windows.screen[0].into(),
        "height" => windows.screen[1].into(),
        // The interface is made for this height.
        "scale" => (windows.screen[1] as f32 / 1080.0).into(),
        // The fonts of the original's sizes, as the screen scales them.
        "line_height" => (line(v.text(0)) * windows.screen[1] as f32 / 1080.0).into(),
        "measure" => {
            let line = line(v.text(0)) * windows.screen[1] as f32 / 1080.0;
            let longest = v
                .text(1)
                .lines()
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(0);
            let lines = v.text(1).split('\n').count();
            [longest as f32 * line * 0.5, lines as f32 * line].into()
        }
        "color" => match v.text(0) {
            "Red" => list![255, 100, 100, 255],
            "Green" => list![100, 255, 100, 255],
            "Orange" => list![255, 165, 0, 255],
            "TextColorBright" => list![255, 255, 255, 255],
            _ => list![228, 217, 167, 255],
        },
        _ => return None,
    })
}

/// About how high a line of a font is at 1080 lines of the screen.
fn line(font: &str) -> f32 {
    match font {
        "SmallFont" => 16.0,
        "LargeFont" => 30.0,
        "SubHeadingFont" => 21.0,
        _ => 18.0,
    }
}

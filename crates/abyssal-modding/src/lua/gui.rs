// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `GUI`: windows built by scripts (`docs/specs/lua-mods.md` §11). The controls themselves are in
//! [`crate::windows`].

use std::sync::Arc;

use abyssal_lua::{Args, Error, KeptId};
use bevy_ecs::prelude::World;

use super::engine::{Scripts, missing, run};
use super::things::Thing;
use super::{Game, Machine, Result, Stage, Value, Values};
use crate::windows::{Deed, Kind, Place, Widget, WidgetId, Windows};

/// The types scripts make controls of.
pub(super) const TYPES: &[(&str, &str)] = &[
    ("Button", "Barotrauma.GUIButton"),
    ("DropDown", "Barotrauma.GUIDropDown"),
    ("Frame", "Barotrauma.GUIFrame"),
    ("Image", "Barotrauma.GUIImage"),
    ("LayoutGroup", "Barotrauma.GUILayoutGroup"),
    ("ListBox", "Barotrauma.GUIListBox"),
    ("MessageBox", "Barotrauma.GUIMessageBox"),
    ("NumberInput", "Barotrauma.GUINumberInput"),
    ("RectTransform", "Barotrauma.RectTransform"),
    ("ScrollBar", "Barotrauma.GUIScrollBar"),
    ("TextBlock", "Barotrauma.GUITextBlock"),
    ("TextBox", "Barotrauma.GUITextBox"),
    ("TickBox", "Barotrauma.GUITickBox"),
];

/// `GUI` itself.
pub(super) const GUI: &str = "Barotrauma.GUI";
const COMPONENT: &str = "Barotrauma.GUIComponent";

/// The place a script has worked out for a control it is about to make.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    place: Place,
    parent: Option<WidgetId>,
}

fn windows<R>(world: &mut World, act: impl FnOnce(&mut Windows<KeptId>) -> R) -> Result<R> {
    match world.get_resource_mut::<Scripts>() {
        Some(mut scripts) => Ok(act(&mut scripts.windows)),
        None => Err(Error::new("the scripts have ended")),
    }
}

/// The name of a point or an alignment; `nil` when none was given.
fn name(value: &Value) -> Option<String> {
    match value {
        Value::Object(Thing::Identifier(name)) => Some(name.to_string()),
        Value::Str(name) => Some(name.to_string()),
        _ => None,
    }
}

fn whole([x, y]: [f32; 2]) -> [i32; 2] {
    [x as i32, y as i32]
}

fn color(value: &Value) -> Option<[u8; 4]> {
    match value {
        Value::Object(Thing::Color(color)) => Some(*color),
        _ => None,
    }
}

/// A text as controls show it.
fn text(vm: &mut Machine, cx: &mut Stage<'_>, value: &Value) -> Result<String> {
    if value.is_nil() {
        return Ok(String::new());
    }
    Ok(vm.text(cx, value)?.to_string())
}

/// `GUI.name`
pub(super) fn field(
    vm: &mut Machine,
    world: &World,
    of: &'static str,
    field: &str,
) -> Option<Value> {
    let windows = &world.get_resource::<Scripts>()?.windows;
    if of == COMPONENT {
        return (field == "ComponentState").then(|| Thing::Names("ComponentState").into());
    }
    let own = TYPES.iter().find(|(name, _)| *name == field);
    if let Some((_, of)) = own {
        return Some(Thing::Type(of).into());
    }
    Some(match field {
        "Alignment" | "Anchor" | "Pivot" | "GUIStyle" | "Style" => {
            let of = ["Alignment", "Anchor", "Pivot", "GUIStyle"];
            let of = of.into_iter().find(|n| *n == field).unwrap_or("GUIStyle");
            Thing::Names(of).into()
        }
        "Component" => Thing::Type(COMPONENT).into(),
        // `GUI.GUI` is the class, `GUI` LuaCs' table around it.
        "GUI" => Thing::Type(GUI).into(),
        "PauseMenuOpen" => windows.pause_menu().is_some().into(),
        "PauseMenu" => windows.pause_menu().map(|p| Thing::Widget(p.root)).into(),
        "UIWidth" => windows.screen[0].into(),
        "Scale" | "SlicedSpriteScale" => (windows.screen[1] as f32 / 1080.0).into(),
        "ReferenceResolution" => {
            let _ = vm;
            Thing::point([1920.0, 1080.0]).into()
        }
        "TogglePauseMenu" | "AddMessage" => {
            let method = ["TogglePauseMenu", "AddMessage"]
                .into_iter()
                .find(|m| *m == field)?;
            Thing::Type(GUI).method(method)
        }
        _ => return None,
    })
}

/// `GUI.GUI.TogglePauseMenu()`
pub(super) fn call(
    _vm: &mut Machine,
    cx: &mut Stage<'_>,
    method: &str,
    args: &Args<'_, Game>,
) -> Result<Values> {
    if method == "TogglePauseMenu" {
        windows(cx.world, |w| w.toggle_pause = true)?;
    } else if let Some(text) = args.get(0).string()
        && let Some(mut scripts) = cx.world.get_resource_mut::<Scripts>()
    {
        scripts.write(text.to_string(), false);
    }
    Ok(Vec::new())
}

/// `GUI.RectTransform(size, parent, anchor, pivot, least size, largest size)`
fn draft(args: &Args<'_, Game>) -> Result<Thing> {
    let mut place = Place::default();
    match args.get(0) {
        Value::Object(Thing::Vector(size)) => place.relative = size.get(),
        // A point: pixels.
        Value::Object(Thing::Rectangle([w, h, ..])) => place.absolute = Some(whole([w, h])),
        other => return Err(Error::argument(1, "RectTransform", "Vector2", &other)),
    }
    let parent = match args.get(1) {
        Value::Object(Thing::WidgetPlace(id) | Thing::Widget(id)) => Some(id),
        _ => None,
    };
    if let Some(anchor) = name(&args.get(2)) {
        place.anchor = anchor;
    }
    place.pivot = name(&args.get(3));
    let limit = |value: Value| super::things::vector(&value).map(whole);
    place.min = limit(args.get(4));
    place.max = limit(args.get(5));
    Ok(Thing::Draft(Arc::new(Draft { place, parent })))
}

/// `GUI.Button(place, …)`: makes a control. `None`: it is no type of controls.
pub(super) fn construct(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    of: &str,
    args: &Args<'_, Game>,
) -> Option<Result<Values>> {
    if of == "Barotrauma.RectTransform" {
        return Some(draft(args).map(|d| vec![d.into()]));
    }
    if of == "Barotrauma.GUIMessageBox" {
        return Some(message_box(vm, cx, args));
    }
    let kind = match of {
        "Barotrauma.GUIFrame" => Kind::Frame,
        "Barotrauma.GUILayoutGroup" => Kind::Group {
            horizontal: args.get(1).truthy(),
        },
        "Barotrauma.GUITextBlock" => Kind::Text,
        "Barotrauma.GUIButton" => Kind::Button,
        "Barotrauma.GUITickBox" => Kind::TickBox,
        "Barotrauma.GUIScrollBar" => Kind::Slider,
        "Barotrauma.GUIListBox" => Kind::List,
        "Barotrauma.GUITextBox" => Kind::TextBox,
        "Barotrauma.GUINumberInput" => Kind::Number,
        "Barotrauma.GUIDropDown" => Kind::DropDown,
        "Barotrauma.GUIImage" => Kind::Image,
        _ => return None,
    };
    Some(make(vm, cx, kind, args))
}

/// `GUI.MessageBox(title, text, {buttons})`: a question over the open menu. Without a menu there is nowhere
/// to show it yet, and the console says what it says.
fn message_box(vm: &mut Machine, cx: &mut Stage<'_>, args: &Args<'_, Game>) -> Result<Values> {
    let mut labels = Vec::new();
    if let Value::Table(table) = args.get(2) {
        for label in vm.items(table) {
            labels.push(text(vm, cx, &label)?);
        }
    }
    if labels.is_empty() {
        labels.push("OK".to_owned());
    }
    let mut widget = Widget::new(Kind::MessageBox, None, Place::default());
    widget.title = text(vm, cx, &args.get(0))?;
    widget.text = text(vm, cx, &args.get(1))?;
    let said = [widget.title.as_str(), widget.text.as_str()].join("\n");
    let (id, shown) = windows(cx.world, |w| {
        let id = w.add(widget);
        for label in labels {
            let mut button = Widget::new(Kind::BoxButton, Some(id), Place::default());
            button.text = label;
            w.add(button);
        }
        (id, w.pause_menu().is_some())
    })?;
    if !shown && let Some(mut scripts) = cx.world.get_resource_mut::<Scripts>() {
        scripts.write(said.trim().to_owned(), false);
    }
    Ok(vec![Thing::Widget(id).into()])
}

fn make(vm: &mut Machine, cx: &mut Stage<'_>, kind: Kind, args: &Args<'_, Game>) -> Result<Values> {
    let place = match args.get(0) {
        Value::Object(Thing::Draft(draft)) => draft,
        other => return Err(Error::argument(1, "new", "RectTransform", &other)),
    };
    let mut widget = Widget::new(kind, place.parent, place.place.clone());
    // Which argument is what: each type has an order of its own.
    let style_at = match kind {
        Kind::Frame | Kind::Image => Some(1),
        Kind::Text => Some(6),
        Kind::Button => Some(3),
        Kind::TickBox | Kind::Slider | Kind::List => Some(3),
        Kind::TextBox => Some(6),
        _ => None,
    };
    widget.style = { style_at.and_then(|i| args.get(i).string()) }
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
    match kind {
        Kind::Text | Kind::TextBox => {
            widget.text = text(vm, cx, &args.get(1))?;
            widget.text_color = color(&args.get(2));
            widget.font = name(&args.get(3));
            widget.align = name(&args.get(4)).unwrap_or(widget.align);
            widget.wrap = args.get(5).truthy();
        }
        Kind::Button => {
            widget.text = text(vm, cx, &args.get(1))?;
            widget.align = name(&args.get(2)).unwrap_or(widget.align);
            widget.color = color(&args.get(4));
        }
        Kind::TickBox => {
            widget.text = text(vm, cx, &args.get(1))?;
            widget.font = name(&args.get(2));
        }
        Kind::Number => {
            widget.range = [f32::MIN, f32::MAX];
            // `NumberType.Int` or `NumberType.Float`
            let whole = name(&args.get(1)).is_some_and(|n| n.eq_ignore_ascii_case("Int"));
            if whole {
                (widget.decimals, widget.step) = (0, 1.0);
            }
        }
        _ => {}
    }
    let id = windows(cx.world, |w| {
        let id = w.add(widget);
        if kind == Kind::List {
            w.add(Widget::new(Kind::Content, Some(id), Place::default()));
        }
        id
    })?;
    Ok(vec![Thing::Widget(id).into()])
}

/// The functions of a control.
pub(super) const METHODS: &[&str] = &[
    "AddItem",
    "AddToGUIUpdateList",
    "Add_OnSelected",
    "ClearChildren",
    "Close",
    "Flash",
    "GetAllChildren",
    "GetChild",
    "RecalculateChildren",
    "RemoveChild",
    "Select",
    "UpdateDimensions",
    "UpdateScrollBarSize",
];

/// `widget.name`
pub(super) fn widget_field(
    vm: &mut Machine,
    world: &World,
    id: WidgetId,
    field: &str,
) -> Option<Value> {
    let windows = &world.get_resource::<Scripts>()?.windows;
    let widget = windows.get(id)?;
    Some(match field {
        "RectTransform" => Thing::WidgetPlace(id).into(),
        "Rect" | "MouseRect" => rect(windows, id),
        // The text of a message box is a control in the original.
        "Text" | "Header" if widget.kind == Kind::MessageBox => Thing::Part(id).into(),
        "Buttons" if widget.kind == Kind::MessageBox => children(vm, windows, id, false),
        "Text" if widget.kind == Kind::DropDown => {
            let chosen = widget.chosen.and_then(|i| widget.entries.get(i));
            chosen.map_or("", String::as_str).into()
        }
        // Lines break where the interface breaks them.
        "Text" | "WrappedText" => widget.text.as_str().into(),
        "SelectedIndex" => widget.chosen.map_or(-1.0, |i| i as f64).into(),
        "FloatValue" | "IntValue" => widget.value.into(),
        "MinValueFloat" | "MinValueInt" => widget.range[0].into(),
        "MaxValueFloat" | "MaxValueInt" => widget.range[1].into(),
        "Font" => Thing::WidgetFont(id).into(),
        "CaretScreenPos" => {
            let left = widget.shown.map_or(0, |s| s[0]);
            Thing::point([left as f32, widget.writing.caret]).into()
        }
        // What of a control is a control of its own in the original.
        "ScrollBar" | "TextBox" => Thing::Widget(id).into(),
        "ListBox" | "PlusButton" | "MinusButton" => Thing::Part(id).into(),
        // The label is the control itself here.
        "TextBlock" | "Label" | "Frame" => Thing::Widget(id).into(),
        "Content" => Thing::Widget(windows.content(id)).into(),
        "ToolTip" => widget.tooltip.as_deref().into(),
        "Enabled" => widget.enabled.into(),
        "Visible" => widget.visible.into(),
        "Selected" => widget.ticked.into(),
        "State" => {
            let state = if widget.ticked { "Selected" } else { "None" };
            Thing::identifier(state).into()
        }
        "BarScroll" => widget.value.into(),
        "BarScrollValue" => widget.reading().into(),
        "Range" => Thing::point(widget.range).into(),
        "Children" => children(vm, windows, id, false),
        "CountChildren" => widget.children.len().into(),
        "Parent" => widget.parent.map(Thing::Widget).into(),
        "TextColor" => widget.text_color.map(Thing::Color).into(),
        "Color" => widget.color.map(Thing::Color).into(),
        "UserData" => Value::Nil,
        _ => return None,
    })
}

fn rect(windows: &Windows<KeptId>, id: WidgetId) -> Value {
    let [w, h] = windows.size(id);
    let [x, y, ..] = { windows.get(id) }
        .and_then(|w| w.shown)
        .unwrap_or_default();
    Thing::Rectangle([x, y, w, h].map(|v| v as f32)).into()
}

fn children(vm: &mut Machine, windows: &Windows<KeptId>, id: WidgetId, all: bool) -> Value {
    let mut found = Vec::new();
    let mut open: Vec<WidgetId> = windows
        .get(id)
        .map_or_else(Vec::new, |w| w.children.clone());
    open.reverse();
    while let Some(id) = open.pop() {
        found.push(Value::from(Thing::Widget(id)));
        if all && let Some(widget) = windows.get(id) {
            open.extend(widget.children.iter().rev());
        }
    }
    vm.list(found).into()
}

/// `widget.RectTransform.name`
pub(super) fn place_field(
    vm: &mut Machine,
    world: &World,
    id: WidgetId,
    field: &str,
) -> Option<Value> {
    let windows = &world.get_resource::<Scripts>()?.windows;
    let widget = windows.get(id)?;
    Some(match field {
        "Rect" => rect(windows, id),
        "NonScaledSize" | "ScaledSize" => Thing::point(windows.size(id).map(|v| v as f32)).into(),
        "RelativeSize" => Thing::point(widget.place.relative).into(),
        "RelativeOffset" => Thing::point(widget.place.offset).into(),
        "GUIComponent" => Thing::Widget(id).into(),
        "Children" => {
            let children = widget.children.iter();
            vm.list(children.map(|c| Thing::WidgetPlace(*c).into()))
                .into()
        }
        "Parent" => widget.parent.map(Thing::WidgetPlace).into(),
        _ => return None,
    })
}

/// `widget.RectTransform.name = value`
pub(super) fn set_place(world: &mut World, id: WidgetId, field: &str, value: &Value) -> bool {
    let Some(at) = super::things::vector(value) else {
        return false;
    };
    let changed = windows(world, |w| {
        let place = &mut w.change(id)?.place;
        match field {
            "RelativeSize" => {
                place.relative = at;
                place.absolute = None;
            }
            "NonScaledSize" => place.absolute = Some(whole(at)),
            "RelativeOffset" => place.offset = at,
            "AbsoluteOffset" => place.shift = whole(at),
            "MinSize" => place.min = Some(whole(at)),
            "MaxSize" => place.max = Some(whole(at)),
            _ => return None,
        }
        Some(())
    });
    changed.ok().flatten().is_some()
}

/// `widget.name = value`
pub(super) fn set_widget(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    id: WidgetId,
    field: &str,
    value: &Value,
) -> Result<bool> {
    let deed = match field {
        "OnClicked" => Some(Deed::Clicked),
        "OnSelected" => Some(Deed::Ticked),
        "OnMoved" => Some(Deed::Moved),
        "OnTextChanged" | "OnTextChangedDelegate" => Some(Deed::Typed),
        "OnEnterPressed" => Some(Deed::Entered),
        "OnValueChanged" => Some(Deed::Moved),
        _ => None,
    };
    let folded = windows(cx.world, |w| {
        w.get(id).is_some_and(|w| w.kind == Kind::DropDown)
    })?;
    let deed = deed.map(|d| {
        if folded && d == Deed::Ticked {
            Deed::Chosen
        } else {
            d
        }
    });
    if let Some(deed) = deed {
        let function = (!value.is_nil()).then(|| vm.keep(value.clone()));
        let old = windows(cx.world, |w| w.set_deed(id, deed, function))?;
        if let Some(old) = old {
            vm.release(old);
        }
        return Ok(true);
    }
    let words = match field {
        "Text" | "ToolTip" => text(vm, cx, value)?,
        _ => String::new(),
    };
    let number = value.number().map(|v| v as f32);
    windows(cx.world, |w| {
        let Some(widget) = w.change(id) else {
            // It is gone already.
            return true;
        };
        match (field, number) {
            ("Text", _) => widget.text = words,
            ("ToolTip", _) => widget.tooltip = Some(words).filter(|t| !t.is_empty()),
            ("Enabled", _) => widget.enabled = value.truthy(),
            ("Visible", _) => widget.visible = value.truthy(),
            ("Selected", _) => widget.ticked = value.truthy(),
            ("BarScroll", Some(v)) => widget.value = v.clamp(0.0, 1.0),
            ("FloatValue" | "IntValue", Some(v)) => {
                widget.value = v.max(widget.range[0]).min(widget.range[1]);
            }
            ("MinValueFloat" | "MinValueInt", Some(v)) => {
                widget.range[0] = v;
                widget.value = widget.value.max(v);
            }
            ("MaxValueFloat" | "MaxValueInt", Some(v)) => {
                widget.range[1] = v;
                widget.value = widget.value.min(v);
            }
            ("ValueStep", Some(v)) => widget.step = v,
            ("DecimalsToDisplay", Some(v)) => widget.decimals = v.max(0.0) as usize,
            ("BarScrollValue", Some(v)) => widget.value = widget.place_of(v),
            ("Step", Some(v)) => widget.step = v,
            ("Range", _) => {
                let reading = widget.reading();
                widget.range = super::things::vector(value).unwrap_or(widget.range);
                widget.value = widget.place_of(reading);
            }
            ("RelativeSpacing", Some(v)) => widget.spacing.0 = v,
            ("AbsoluteSpacing" | "Spacing", Some(v)) => widget.spacing.1 = v as i32,
            ("Stretch", _) => widget.stretch = value.truthy(),
            ("Font", _) => widget.font = name(value),
            ("TextAlignment", _) => widget.align = name(value).unwrap_or_default(),
            ("Wrap", _) => widget.wrap = value.truthy(),
            ("TextColor", _) => widget.text_color = color(value),
            ("Color", _) => widget.color = color(value),
            // What only matters to the original's own drawing.
            (
                "CanBeFocused"
                | "CaretIndex"
                | "DrawOnTop"
                | "Padding"
                | "OverflowClip"
                | "UserData"
                | "HoverCursor"
                | "SmoothScroll"
                | "KeepSpaceForScrollBar"
                | "IsFixedSize"
                | "UnclampedBarSize",
                _,
            ) => {}
            _ => return false,
        }
        true
    })
}

/// `widget.Font.LineHeight`
pub(super) fn font_field(world: &World, id: WidgetId, field: &str) -> Option<Value> {
    let widget = world.get_resource::<Scripts>()?.windows.get(id)?;
    (field == "LineHeight").then(|| widget.writing.line.into())
}

/// `widget.Font.MeasureString(text)`: what the interface has said of the control's own text; of another
/// text only its lines are known.
pub(super) fn measure(world: &World, id: WidgetId, text: &str) -> Value {
    let windows = world.get_resource::<Scripts>().map(|s| &s.windows);
    let size = windows.and_then(|w| w.get(id)).map_or([0.0; 2], |w| {
        if w.text == text {
            return w.writing.size;
        }
        let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
        let lines = text.split('\n').count();
        [
            longest as f32 * w.writing.line * 0.5,
            lines as f32 * w.writing.line,
        ]
    });
    Thing::point(size).into()
}

/// `widget.method(…)`
pub(super) fn call_widget(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    id: WidgetId,
    method: &'static str,
    args: &Args<'_, Game>,
) -> Result<Values> {
    match method {
        "GetAllChildren" => {
            let Some(scripts) = cx.world.get_resource::<Scripts>() else {
                return Ok(Vec::new());
            };
            Ok(vec![children(vm, &scripts.windows, id, false)])
        }
        "AddItem" => {
            let entry = text(vm, cx, &args.get(0))?;
            windows(cx.world, |w| {
                if let Some(widget) = w.change(id) {
                    widget.entries.push(entry);
                }
            })?;
            Ok(Vec::new())
        }
        "Select" => {
            let at = args.number(0)?.max(0.0) as usize;
            windows(cx.world, |w| {
                let widget = w.change(id)?;
                widget.chosen = Some(at).filter(|i| *i < widget.entries.len());
                Some(())
            })?;
            Ok(Vec::new())
        }
        // `textBox.add_OnSelected(…)`
        "Add_OnSelected" => {
            let function = vm.keep(args.get(0));
            let old = windows(cx.world, |w| w.set_deed(id, Deed::Focused, Some(function)))?;
            if let Some(old) = old {
                vm.release(old);
            }
            Ok(Vec::new())
        }
        "GetChild" => {
            let at = args.number(0)?.max(0.0) as usize;
            let child = windows(cx.world, |w| w.get(id)?.children.get(at).copied())?;
            Ok(vec![child.map(Thing::Widget).into()])
        }
        "ClearChildren" | "RemoveChild" => {
            let gone = match args.get(0) {
                Value::Object(Thing::Widget(child)) => vec![child],
                _ => windows(cx.world, |w| {
                    w.get(w.content(id))
                        .map_or_else(Vec::new, |w| w.children.clone())
                })?,
            };
            for child in gone {
                for function in windows(cx.world, |w| w.remove(child))? {
                    vm.release(function);
                }
            }
            Ok(Vec::new())
        }
        "Close" => {
            for function in windows(cx.world, |w| w.remove(id))? {
                vm.release(function);
            }
            Ok(Vec::new())
        }
        // Nothing has to be asked for here.
        "AddToGUIUpdateList"
        | "Flash"
        | "RecalculateChildren"
        | "UpdateDimensions"
        | "UpdateScrollBarSize" => Ok(Vec::new()),
        _ => {
            missing(vm, cx.world, &Thing::Widget(id), &format!("{method}()"));
            Ok(vec![Value::Nil])
        }
    }
}

/// The player has done something to a control: notes it, and calls the script.
pub(super) fn done(
    vm: &mut Machine,
    cx: &mut Stage<'_>,
    id: WidgetId,
    deed: Deed,
    value: f32,
    typed: Option<String>,
) {
    let function = windows(cx.world, |w| {
        let widget = w.note(id)?;
        match deed {
            Deed::Ticked => widget.ticked = value != 0.0,
            Deed::Moved => widget.value = value,
            Deed::Typed => widget.text = typed.clone().unwrap_or_default(),
            Deed::Chosen => widget.chosen = Some(value as usize),
            Deed::Clicked | Deed::Entered | Deed::Focused => {}
        }
        w.deed(id, deed)
    });
    let Ok(Some(function)) = function else {
        return;
    };
    let second = match deed {
        Deed::Typed => typed.map_or(Value::Nil, Value::from),
        Deed::Moved => value.into(),
        _ => Value::Nil,
    };
    run(vm, cx, function, vec![Thing::Widget(id).into(), second]);
}

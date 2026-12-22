// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Terminals, button terminals, custom interfaces and the controller's
//! signal outputs, as far as they work without a user interface: their
//! inputs, their updates, and the actions a user (or a test) triggers.
//! Rules: `docs/specs/signal-components.md` §25.

use std::borrow::Cow;

use abyssal_xml::Element;
use abyssal_xml::color::parse_color_or_white;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::Entity;

use super::Signal;
use super::logic::{BuildCx, Out, Outs, fresh};
use super::text::truncated_utf16;
use crate::sim::power::PowerNet;

// Matches original behaviour: terminal limits (§25.1).
const TERMINAL_MAX_LINE: usize = 200;
const TERMINAL_HISTORY: usize = 60;
const TERMINAL_DEFAULT_COLOR: [u8; 4] = [50, 205, 50, 255];

/// One terminal history entry.
#[derive(Debug, Clone, PartialEq)]
pub struct TerminalLine {
    /// Text.
    pub text: String,
    /// Colour.
    pub color: [u8; 4],
    /// A welcome message entry.
    pub welcome: bool,
}

/// Terminal (§25.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Terminal {
    /// `WelcomeMessage` (a text tag or a literal).
    pub welcome_message: String,
    /// `WelcomeMessageDisplayed`.
    pub welcome_displayed: bool,
    /// `UseMonospaceFont`.
    pub monospace: bool,
    /// `TextColor`.
    pub text_color: [u8; 4],
    /// `LineStartSymbol`.
    pub line_start: String,
    /// `Readonly`.
    pub readonly: bool,
    /// History, oldest first.
    pub history: Vec<TerminalLine>,
    /// The last text a player entered.
    pub output_value: String,
    last_color: Option<String>,
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            welcome_message: String::new(),
            welcome_displayed: false,
            monospace: false,
            text_color: TERMINAL_DEFAULT_COLOR,
            line_start: "> ".into(),
            readonly: false,
            history: Vec::new(),
            output_value: String::new(),
            last_color: None,
        }
    }
}

impl Terminal {
    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        match name {
            "welcomemessage" => self.welcome_message = value.to_owned(),
            "welcomemessagedisplayed" => self.welcome_displayed = parse_serialized_bool(value),
            "usemonospacefont" => self.monospace = parse_serialized_bool(value),
            "textcolor" => self.text_color = parse_color_or_white(value),
            "linestartsymbol" => self.line_start = value.to_owned(),
            "readonly" => self.readonly = parse_serialized_bool(value),
            _ => {}
        }
    }

    /// Item load: the saved history, then the welcome message.
    pub(crate) fn loaded(&mut self, saved: Option<&Element>) {
        if let Some(el) = saved {
            for n in 0..TERMINAL_HISTORY {
                let Some(text) = el.attr(&format!("msg{n}")) else {
                    break;
                };
                let color = el
                    .attr(&format!("color{n}"))
                    .map_or(self.text_color, parse_color_or_white);
                let welcome = el
                    .attr(&format!("welcomemessage{n}"))
                    .is_some_and(parse_serialized_bool);
                self.history.push(TerminalLine {
                    text: text.to_owned(),
                    color,
                    welcome,
                });
            }
        }
        if !self.welcome_message.is_empty() && !self.welcome_displayed {
            // Text tags need the localisation layer; the literal is kept.
            self.history.push(TerminalLine {
                text: self.welcome_message.replace("\\n", "\n"),
                color: self.text_color,
                welcome: true,
            });
            self.welcome_displayed = true;
        }
    }

    /// `ShowMessage`, written by status effects: another line; reading it
    /// gives the last one (§25.1).
    pub(crate) fn show(&mut self, text: &str) {
        if !text.is_empty() {
            self.push(text.to_owned());
        }
    }

    fn push(&mut self, text: String) {
        self.history.push(TerminalLine {
            text,
            color: self.text_color,
            welcome: false,
        });
        if self.history.len() > TERMINAL_HISTORY {
            let extra = self.history.len() - TERMINAL_HISTORY;
            self.history.drain(..extra);
        }
    }

    pub(crate) fn receive(&mut self, name: &str, value: &str) {
        match name {
            "signal_in" | "set_text" => {
                if value.is_empty() {
                    return;
                }
                let text = truncated_utf16(value, TERMINAL_MAX_LINE).replace("\\n", "\n");
                self.push(text);
            }
            "set_text_color" => {
                if self.last_color.as_deref() != Some(value) {
                    self.text_color = parse_color_or_white(value);
                    self.last_color = Some(value.to_owned());
                }
            }
            "clear_text" if value != "0" => self.history.clear(),
            _ => {}
        }
    }

    /// A player enters `text`: remembered, added to the history and sent
    /// once on `signal_out`.
    pub fn enter(&mut self, text: &str) -> Outs {
        let text = truncated_utf16(text, TERMINAL_MAX_LINE);
        self.output_value = text.clone();
        self.push(text.clone());
        vec![fresh("signal_out", text, None)]
    }
}

/// Button terminal (§25.2).
#[derive(Debug, Clone, PartialEq)]
pub struct ButtonTerminal {
    /// `Signals`, one per button.
    pub signals: Vec<String>,
    /// `ActivatingItems`.
    pub activating_items: Vec<String>,
    defaults: Vec<String>,
}

impl ButtonTerminal {
    pub(crate) fn new(prefab: &Element) -> Self {
        let defaults = prefab
            .children_named("terminalbutton")
            .map(|b| b.attr("signal").unwrap_or_default().to_owned())
            .collect();
        Self {
            signals: Vec::new(),
            activating_items: Vec::new(),
            defaults,
        }
    }

    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        match name {
            // A string array: `;`-separated, entries kept untrimmed; an
            // empty attribute is an empty array.
            "signals" => self.signals = split_signals(value),
            "activatingitems" => {
                self.activating_items = value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            _ => {}
        }
    }

    pub(crate) fn loaded(&mut self, _cx: &BuildCx<'_>, _prefab: &Element) {
        let n = self.defaults.len();
        self.signals.resize(n, String::new());
        for (s, d) in self.signals.iter_mut().zip(&self.defaults) {
            if s.is_empty() {
                s.clone_from(d);
            }
        }
    }

    /// Activated: no activating items listed. With a list, the container
    /// contents decide, which are not modelled yet (never activated).
    pub fn activated(&self) -> bool {
        self.activating_items.is_empty()
    }

    pub(crate) fn update(&mut self, outs: &mut Outs) {
        let v = if self.activated() { "1" } else { "0" };
        outs.push(fresh("state_out", v, None));
    }

    /// Pressing button `i` (0-based) by `sender`.
    pub fn press(&self, i: usize, sender: Option<Entity>) -> Outs {
        if !self.activated() {
            return Outs::new();
        }
        let Some(signal) = self.signals.get(i) else {
            return Outs::new();
        };
        vec![Out {
            connection: Cow::Owned(format!("signal_out{}", i + 1)),
            signal: Signal::from_sender(signal.clone(), sender),
        }]
    }
}

/// The button terminal's `Signals` array (§25.2).
fn split_signals(value: &str) -> Vec<String> {
    if value.is_empty() {
        Vec::new()
    } else {
        value.split(';').map(str::to_owned).collect()
    }
}

/// Kind of a custom interface element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    /// Button.
    Button,
    /// Text box.
    TextBox,
    /// Number input (integer or float).
    NumberInput,
    /// Tick box.
    TickBox,
}

/// One custom interface element (§25.3).
#[derive(Debug, Clone, PartialEq)]
pub struct UiElement {
    /// Kind.
    pub kind: ElementKind,
    /// Label.
    pub label: String,
    /// Output connection name.
    pub connection: Option<String>,
    /// Linked property name.
    pub property: Option<String>,
    /// Current signal.
    pub signal: String,
    /// `ContinuousSignal`.
    pub continuous: bool,
    /// Tick box state (false for the other kinds).
    pub state: bool,
    /// `GetValueInterval` (s, negative = never).
    pub get_value_interval: f32,
}

impl UiElement {
    /// It sends its signal and applies its effects in every update.
    pub(crate) fn runs_always(&self) -> bool {
        self.continuous
            || self
                .property
                .as_deref()
                .is_some_and(|p| p.eq_ignore_ascii_case("voltage"))
    }
}

fn kind_of(el: &Element) -> Option<ElementKind> {
    Some(match el.name.to_ascii_lowercase().as_str() {
        "button" => ElementKind::Button,
        "textbox" => ElementKind::TextBox,
        "numberinput" | "integerinput" => ElementKind::NumberInput,
        "tickbox" => ElementKind::TickBox,
        _ => return None,
    })
}

/// The child of a custom interface is one of its elements.
pub(crate) fn is_element(el: &Element) -> bool {
    kind_of(el).is_some()
}

/// Custom interface (§25.3).
#[derive(Debug, Clone, PartialEq)]
pub struct CustomInterface {
    /// Elements in definition order.
    pub elements: Vec<UiElement>,
    /// `IsEnabled`.
    pub enabled: bool,
}

impl CustomInterface {
    pub(crate) fn new(prefab: &Element) -> Self {
        let elements = prefab
            .children
            .iter()
            .filter_map(|c| {
                let kind = kind_of(c)?;
                let property = c.attr("propertyname").map(str::to_owned);
                Some(UiElement {
                    kind,
                    label: c.attr("text").unwrap_or_default().to_owned(),
                    connection: c.attr("connection").map(str::to_owned),
                    // Signals of property-linked elements start from the
                    // property's value, which needs property access (not
                    // modelled): the default is used.
                    signal: c.attr("signal").unwrap_or("1").to_owned(),
                    continuous: c
                        .attr("continuoussignal")
                        .map_or(kind == ElementKind::TickBox, parse_serialized_bool),
                    state: false,
                    get_value_interval: c
                        .attr("getvalueinterval")
                        .and_then(crate::sim::power::math::parse_serialized_f32)
                        .unwrap_or(-1.0),
                    property,
                })
            })
            .collect();
        Self {
            elements,
            enabled: true,
        }
    }

    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        match name {
            "labels" => {
                for (e, l) in self.elements.iter_mut().zip(value.split(',')) {
                    e.label = l.to_owned();
                }
            }
            "signals" => {
                for (e, s) in self.elements.iter_mut().zip(value.split(';')) {
                    e.signal = s.to_owned();
                }
            }
            "elementstates" => {
                let mut states = value
                    .split(',')
                    .filter_map(|v| abyssal_xml::values::parse_bool(v).ok());
                for e in self
                    .elements
                    .iter_mut()
                    .filter(|e| e.kind == ElementKind::TickBox)
                {
                    match states.next() {
                        Some(s) => e.state = s,
                        None => break,
                    }
                }
            }
            "isenabled" => self.enabled = parse_serialized_bool(value),
            _ => {}
        }
    }

    pub(crate) fn loaded(&mut self) {}

    /// Active if any element is continuous or reads its property.
    pub(crate) fn has_update(&self) -> bool {
        self.elements
            .iter()
            .any(|e| e.continuous || e.get_value_interval >= 0.0)
    }

    pub(crate) fn receive(&mut self, name: &str, value: &str) {
        match name {
            "toggle" => {
                if value != "0" {
                    self.enabled = !self.enabled;
                }
            }
            "set_active" | "set_state" | "set_enabled" => self.enabled = value != "0",
            _ => {}
        }
    }

    pub(crate) fn update(&mut self, _dt: f32, outs: &mut Outs) {
        for e in &self.elements {
            if !e.runs_always() || e.signal.is_empty() {
                continue;
            }
            if let Some(c) = &e.connection {
                let value = if e.state {
                    e.signal.clone()
                } else {
                    "0".into()
                };
                outs.push(Out {
                    connection: Cow::Owned(c.clone()),
                    signal: Signal::new(value),
                });
            }
        }
    }

    /// Pressing button element `i` by `sender`.
    pub fn press(&self, i: usize, sender: Option<Entity>) -> Outs {
        let Some(e) = self.elements.get(i) else {
            return Outs::new();
        };
        match &e.connection {
            Some(c) if e.kind == ElementKind::Button => vec![Out {
                connection: Cow::Owned(c.clone()),
                signal: Signal::from_sender(e.signal.clone(), sender),
            }],
            _ => Outs::new(),
        }
    }

    /// Toggling tick box element `i`.
    pub fn set_tick_box(&mut self, i: usize, state: bool) {
        if let Some(e) = self.elements.get_mut(i)
            && e.kind == ElementKind::TickBox
        {
            e.state = state;
            e.signal = if state { "True" } else { "False" }.to_owned();
        }
    }
}

/// Controller signal outputs (§25.4).
#[derive(Debug, Clone, PartialEq)]
pub struct Controller {
    /// `IsToggle`.
    pub is_toggle: bool,
    /// `Output`.
    pub output: String,
    /// `FalseOutput`.
    pub false_output: String,
    /// `State` (toggle state).
    pub state: bool,
    /// `RequirePower` (prefab only, not saved).
    pub require_power: bool,
    /// The item has a connection panel (wired or not).
    pub has_connections: bool,
    /// The item's first powered component in component order (index in
    /// the power net's powered list).
    pub power_device: Option<usize>,
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            is_toggle: false,
            output: "1".into(),
            false_output: "0".into(),
            state: false,
            require_power: false,
            has_connections: false,
            power_device: None,
        }
    }
}

impl Controller {
    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        match name {
            "istoggle" => self.is_toggle = parse_serialized_bool(value),
            "output" => self.output = value.to_owned(),
            "falseoutput" => self.false_output = value.to_owned(),
            "state" => self.state = parse_serialized_bool(value),
            "requirepower" => self.require_power = parse_serialized_bool(value),
            _ => {}
        }
    }

    /// Item load; returns whether the component updates.
    pub(crate) fn loaded(&mut self, cx: &BuildCx<'_>, net: &PowerNet) -> bool {
        self.has_connections = cx
            .prefab
            .components
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case("connectionpanel"));
        self.power_device = cx.power.and_then(|p| {
            let item = net.items().get(p)?;
            item.devices
                .iter()
                .copied()
                .filter(|&d| net.devices().get(d).is_some())
                .min_by_key(|&d| net.devices()[d].component)
        });
        self.is_toggle
    }

    /// "Out of power": only with `RequirePower`, when the item has no
    /// powered component or the first one's voltage is below its minimum.
    pub fn out_of_power(&self, net: &PowerNet) -> bool {
        if !self.require_power {
            return false;
        }
        match self.power_device.and_then(|d| net.devices().get(d)) {
            Some(device) => !net.has_power(device),
            None => true,
        }
    }

    /// Toggle switches send their state's text every update while the
    /// item has a connection panel and power.
    pub(crate) fn update(&mut self, net: &PowerNet, outs: &mut Outs) {
        if !self.is_toggle || !self.has_connections {
            return;
        }
        let text = if self.state {
            &self.output
        } else {
            &self.false_output
        };
        if text.is_empty() || self.out_of_power(net) {
            return;
        }
        outs.push(fresh("signal_out", text.clone(), None));
        outs.push(fresh("trigger_out", text.clone(), None));
    }

    /// A press by `sender`: toggles flip their state (their update sends);
    /// momentary buttons send `Output` on `signal_out` unless
    /// `out_of_power`.
    pub fn press(&mut self, sender: Option<Entity>, out_of_power: bool) -> Outs {
        if self.is_toggle {
            self.state = !self.state;
            return Outs::new();
        }
        if self.output.is_empty() || out_of_power {
            return Outs::new();
        }
        vec![Out {
            connection: Cow::Borrowed("signal_out"),
            signal: Signal::from_sender(self.output.clone(), sender),
        }]
    }
}

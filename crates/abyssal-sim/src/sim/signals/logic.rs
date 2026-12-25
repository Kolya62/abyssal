// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Signal item components: their state, construction from the prefab and
//! saved elements, signal handlers and updates, and the dispatch from the
//! item loop and the delivery.
//! Rules: `docs/specs/signal-components.md` §1–§20 (sensors, wifi and
//! panels in their own modules).

use std::borrow::Cow;
use std::collections::VecDeque;

use abyssal_content::prefabs::ItemPrefab;
use abyssal_content::status_effects::ActionType;
use abyssal_xml::Element;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Component, Entity, World};

use super::interface_effects;
use super::panels::{ButtonTerminal, Controller, CustomInterface, Terminal};
use super::sensors::{self, MotionSensor, SmokeDetector, WaterDetector};
use super::text::{
    double_text, float_text, parse_any_float, parse_float, parse_float_or_zero, parse_int,
    truncated_utf16,
};
use super::wifi::{self, Wifi};
use super::{Signal, SignalBus, send_named};
use crate::entities::{Item, MapEntity};
use crate::sim::effects::{ApplyArgs, apply_component_effects};
use crate::sim::machines::hulls::HullRect;
use crate::sim::power::PowerNet;
use crate::sim::power::math::{nclamp, nmax, parse_serialized_f32};
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, ItemCondition};

/// One tick in seconds as a 32-bit float (0.016666668).
pub(crate) const DT: f32 = crate::sim::clock::STEP as f32;

// Matches original behaviour: defaults and limits of signal-components.md.
const DEFAULT_MAX_OUTPUT: usize = 200;
const CONCAT_MAX_OUTPUT: usize = 256;
const MIN_STALE_TIMER: f32 = 0.1;
const NEAR_ZERO: f32 = 1e-4;
const ARITH_CLAMP: f32 = 999_999.0;
const MAX_FREQUENCY: f32 = 240.0;
const MAX_DELAY: f32 = 60.0;
const ATAN_TIMEOUT: f32 = 0.1;
const TOGGLE_REPEAT: f64 = 0.1;
const MAX_FACTORIAL: f32 = 20.0;

/// A signal a component sends: the connection name and the record.
#[derive(Debug, Clone, PartialEq)]
pub struct Out {
    /// Output connection name.
    pub connection: Cow<'static, str>,
    /// The signal.
    pub signal: Signal,
}

/// Signals a handler or update sends, in order.
pub type Outs = Vec<Out>;

/// A fresh signal (§S5.1) on `connection`.
pub(crate) fn fresh(
    connection: &'static str,
    value: impl Into<String>,
    sender: Option<Entity>,
) -> Out {
    Out {
        connection: Cow::Borrowed(connection),
        signal: Signal::from_sender(value, sender),
    }
}

/// The received record forwarded with a new value.
fn forward(
    connection: impl Into<Cow<'static, str>>,
    signal: &Signal,
    value: impl Into<String>,
) -> Out {
    Out {
        connection: connection.into(),
        signal: signal.with_value(value),
    }
}

/// "Nearly equal" (`signals.md` §2.1) with ε = 10⁻⁴: exact equality, an
/// absolute test when either side is 0, a tiny magnitude sum, else a
/// relative test. NaN is never nearly equal to anything.
pub(crate) fn nearly_equal(a: f32, b: f32) -> bool {
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    if a == 0.0 || b == 0.0 {
        return diff < NEAR_ZERO;
    }
    let sum = a.abs() + b.abs();
    if sum < NEAR_ZERO {
        return true;
    }
    diff / sum < NEAR_ZERO
}

/// A float property value (`[Serialize]` parsing).
fn prop_f32(value: &str) -> Option<f32> {
    parse_serialized_f32(value)
}

/// An integer property value.
fn prop_i32(value: &str) -> Option<i32> {
    abyssal_xml::values::parse_i32(value).ok()
}

/// What the handlers and updates may touch besides their own state.
pub struct Cx<'a> {
    /// The power net (lights' active flag, wiring queries), for the kinds
    /// that ask for it ([`LogicSlot::uses_net`]).
    pub net: Option<&'a mut PowerNet>,
    /// The item's index in the power net.
    pub item: usize,
    /// Game time (s).
    pub now: f64,
    /// Delta time (s).
    pub dt: f32,
}

impl Cx<'_> {
    /// Some connection of the item with this exact name has a wire.
    fn named_connected(&self, name: &str) -> bool {
        let Some(net) = self.net.as_deref() else {
            return false;
        };
        net.items().get(self.item).is_some_and(|i| {
            i.connections.iter().any(|&c| {
                net.connections()
                    .get(c.0 as usize)
                    .is_some_and(|x| x.name == name)
                    && net.has_wires(c)
            })
        })
    }
}

/// The two-input timing pattern (§1.2).
#[derive(Debug, Clone, PartialEq)]
pub struct TwoInputs {
    /// Time since a qualifying signal per input.
    pub t: [f32; 2],
    /// `TimeFrame`.
    pub time_frame: f32,
}

impl Default for TwoInputs {
    fn default() -> Self {
        Self {
            t: [MIN_STALE_TIMER; 2],
            time_frame: 0.0,
        }
    }
}

impl TwoInputs {
    /// `TimeFrame` setter.
    pub fn set_time_frame(&mut self, v: f32) {
        if v > self.time_frame {
            let stale = (2.0 * v).max(MIN_STALE_TIMER);
            self.t = [stale; 2];
        }
        self.time_frame = nmax(0.0, v);
    }

    fn fresh(&self, i: usize) -> bool {
        self.t[i] <= self.time_frame
    }

    fn advance(&mut self, dt: f32) {
        self.t[0] += dt;
        self.t[1] += dt;
    }
}

fn input_index(name: &str) -> Option<usize> {
    match name {
        "signal_in1" => Some(0),
        "signal_in2" => Some(1),
        _ => None,
    }
}

/// Logic gate kinds (§2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateOp {
    /// Both inputs fresh.
    And,
    /// At least one.
    Or,
    /// Exactly one.
    Xor,
}

/// AND / OR / XOR (§2).
#[derive(Debug, Clone, PartialEq)]
pub struct Gate {
    /// Kind.
    pub op: GateOp,
    /// Input timing.
    pub inputs: TwoInputs,
    /// Last sender per input.
    pub senders: [Option<Entity>; 2],
    /// `Output`.
    pub output: String,
    /// `FalseOutput`.
    pub false_output: String,
    /// `MaxOutputLength`.
    pub max_output_length: usize,
}

/// Arithmetic kinds (§4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithOp {
    /// a + b.
    Add,
    /// a − b.
    Subtract,
    /// a × b.
    Multiply,
    /// a ÷ b.
    Divide,
}

/// Adder, subtract, multiply, divide (§4).
#[derive(Debug, Clone, PartialEq)]
pub struct Arithmetic {
    /// Kind.
    pub op: ArithOp,
    /// Received values.
    pub values: [f32; 2],
    /// Input timing.
    pub inputs: TwoInputs,
    /// Last sender per input.
    pub senders: [Option<Entity>; 2],
    /// `ClampMax`.
    pub clamp_max: f32,
    /// `ClampMin`.
    pub clamp_min: f32,
}

/// Function kinds (§7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionKind {
    /// Round half to even.
    Round,
    /// Ceiling.
    Ceil,
    /// Floor.
    Floor,
    /// Factorial.
    Factorial,
    /// Absolute value.
    AbsoluteValue,
    /// Square root.
    SquareRoot,
}

/// Trigonometric kinds (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrigKind {
    /// Sine.
    Sin,
    /// Cosine.
    Cos,
    /// Tangent.
    Tan,
    /// Arcsine.
    Asin,
    /// Arccosine.
    Acos,
    /// Arctangent.
    Atan,
}

/// Trigonometric function (§8).
#[derive(Debug, Clone, PartialEq)]
pub struct Trig {
    /// Kind.
    pub kind: TrigKind,
    /// `UseRadians`.
    pub use_radians: bool,
    /// Stored x, y (atan2 inputs).
    pub xy: [f32; 2],
    /// Timers of x, y.
    pub timers: [f32; 2],
    /// Last sender.
    pub sender: Option<Entity>,
}

/// Equals (§9) and greater (§10).
#[derive(Debug, Clone, PartialEq)]
pub struct Compare {
    /// Greater (numbers) instead of equals (texts).
    pub greater: bool,
    /// Stored texts (equals; `None` = nothing received).
    pub texts: [Option<String>; 2],
    /// Stored numbers (greater).
    pub numbers: [f32; 2],
    /// `Value1`, `Value2`.
    pub fixed: [String; 2],
    /// Fixed values as numbers (greater).
    pub fixed_numbers: [f32; 2],
    /// Input timing.
    pub inputs: TwoInputs,
    /// Last sender per input (equals).
    pub senders: [Option<Entity>; 2],
    /// `Output`.
    pub output: String,
    /// `FalseOutput`.
    pub false_output: String,
    /// `MaxOutputLength`.
    pub max_output_length: usize,
}

/// Memory (§11).
#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    /// `Value`.
    pub value: String,
    /// `Writeable`.
    pub writeable: bool,
    /// `MaxValueLength`.
    pub max_value_length: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct DelayEntry {
    id: u64,
    signal: Signal,
    countdown: i32,
    duration: i32,
}

/// Delay (§12).
#[derive(Debug, Clone, PartialEq)]
pub struct Delay {
    /// `Delay` (s).
    pub delay: f32,
    /// Delay in ticks (D).
    pub ticks: i32,
    /// `ResetWhenSignalReceived`.
    pub reset_when_received: bool,
    /// `ResetWhenDifferentSignalReceived`.
    pub reset_when_different: bool,
    capacity: usize,
    queue: VecDeque<DelayEntry>,
    last: Option<u64>,
    detached: Option<DelayEntry>,
    next_id: u64,
}

/// Oscillator wave types by raw value (§13: Pulse, Sawtooth, Sine, Square,
/// Triangle).
const WAVE_NAMES: [&str; 5] = ["Pulse", "Sawtooth", "Sine", "Square", "Triangle"];

/// Oscillator (§13).
#[derive(Debug, Clone, PartialEq)]
pub struct Oscillator {
    /// Raw wave type value (0 … 4 known; others send nothing).
    pub output_type: i32,
    /// `Frequency` (Hz).
    pub frequency: f32,
    /// Phase (s for pulse, cycles otherwise).
    pub phase: f32,
}

impl Oscillator {
    /// `OutputType` as text.
    pub fn type_text(&self) -> String {
        usize::try_from(self.output_type)
            .ok()
            .and_then(|i| WAVE_NAMES.get(i))
            .map_or_else(|| self.output_type.to_string(), |n| (*n).to_owned())
    }
}

/// Signal check (§14).
#[derive(Debug, Clone, PartialEq)]
pub struct SignalCheck {
    /// `Output`.
    pub output: String,
    /// `FalseOutput`.
    pub false_output: String,
    /// `TargetSignal`.
    pub target: String,
    /// `MaxOutputLength`.
    pub max_output_length: usize,
}

/// Concatenation (§15).
#[derive(Debug, Clone, PartialEq)]
pub struct Concat {
    /// Stored texts.
    pub values: [String; 2],
    /// Input timing.
    pub inputs: TwoInputs,
    /// `Separator`.
    pub separator: String,
    /// `MaxOutputLength`.
    pub max_output_length: usize,
}

/// A compiled expression. Only plain literals (no character with a special
/// meaning in the .NET dialect) are supported: they match the same text in
/// every dialect. Anything else needs a .NET-compatible engine (OPEN,
/// `signal-components.md` §16) and is treated as an expression that does
/// not compile.
#[derive(Debug, Clone, PartialEq)]
enum Compiled {
    Literal(String),
}

fn compile(expression: &str) -> Option<Compiled> {
    // Characters with a meaning in the .NET dialect with default options
    // (white space and `#` are literal without the `x` option, which needs
    // an inline group).
    const SPECIAL: &[char] = &[
        '\\', '^', '$', '.', '|', '?', '*', '+', '(', ')', '[', ']', '{', '}',
    ];
    if expression.contains(SPECIAL) {
        return None;
    }
    Some(Compiled::Literal(expression.to_owned()))
}

/// Regular-expression find (§16), literal expressions only.
#[derive(Debug, Clone, PartialEq)]
pub struct RegexFind {
    /// `Output` (the group name in capture mode).
    pub output: String,
    /// `FalseOutput`.
    pub false_output: String,
    /// `UseCaptureGroup`.
    pub use_capture_group: bool,
    /// `OutputEmptyCaptureGroup`.
    pub output_empty_capture_group: bool,
    /// `ContinuousOutput`.
    pub continuous: bool,
    /// `Expression`.
    pub expression: String,
    /// `MaxOutputLength`.
    pub max_output_length: usize,
    compiled: Option<Compiled>,
    received: Option<String>,
    previous_input: Option<String>,
    result: bool,
    whole_match: Option<String>,
    timed_out: bool,
    sent: bool,
    warned: bool,
}

/// Colour (§17).
#[derive(Debug, Clone, PartialEq)]
pub struct ColorComp {
    /// `UseHSV`.
    pub use_hsv: bool,
    /// Inputs r/h, g/s, b/v, a.
    pub channels: [f32; 4],
    /// The output text.
    pub text: String,
}

/// Multiplexer / demultiplexer (§18).
#[derive(Debug, Clone, PartialEq)]
pub struct Selector {
    /// Multiplexer (else demultiplexer).
    pub mux: bool,
    /// `SelectedConnection`.
    pub selected: i32,
    /// `WrapAround`.
    pub wrap: bool,
    /// `SkipEmptyConnections`.
    pub skip_empty: bool,
    /// Connection count N, known after item load.
    pub count: Option<i32>,
    /// Name of the selected connection.
    pub selected_name: String,
    /// Index text of the selection.
    pub selected_text: String,
}

/// The light component's signal inputs (§20); its on/off state is the
/// powered component's active flag.
#[derive(Debug, Clone, PartialEq)]
pub struct LightInputs {
    /// The light's powered component.
    pub device: Option<usize>,
    /// `IgnoreContinuousToggle`.
    pub ignore_continuous_toggle: bool,
    /// Time of the last `toggle` signal.
    pub last_toggle: Option<f64>,
    /// The last `set_color` text.
    pub last_color: Option<String>,
    /// Light colour (RGBA).
    pub color: [u8; 4],
}

/// The state of a signal component.
#[derive(Debug, Clone, PartialEq)]
pub enum Logic {
    /// AND/OR/XOR.
    Gate(Gate),
    /// NOT (§3): `ContinuousOutput`, received since the last update.
    Not {
        /// `ContinuousOutput`.
        continuous: bool,
        /// A signal arrived since the last update.
        received: bool,
    },
    /// Arithmetic.
    Arithmetic(Arithmetic),
    /// Modulo (§5).
    Modulo {
        /// `Modulus`.
        modulus: f32,
    },
    /// Exponentiation (§6).
    Pow {
        /// `Exponent`.
        exponent: f32,
    },
    /// Function (§7).
    Function(FunctionKind),
    /// Trigonometry.
    Trig(Trig),
    /// Equals/greater.
    Compare(Compare),
    /// Memory.
    Memory(Memory),
    /// Delay.
    Delay(Delay),
    /// Oscillator.
    Oscillator(Oscillator),
    /// Signal check.
    SignalCheck(SignalCheck),
    /// Concatenation.
    Concat(Concat),
    /// Regular expression.
    Regex(Box<RegexFind>),
    /// Colour.
    Color(ColorComp),
    /// Multiplexer/demultiplexer.
    Selector(Selector),
    /// Light inputs.
    Light(LightInputs),
    /// Wireless.
    Wifi(Wifi),
    /// Motion sensor.
    Motion(MotionSensor),
    /// Water detector.
    Water(WaterDetector),
    /// Oxygen detector.
    Oxygen,
    /// Smoke detector.
    Smoke(SmokeDetector),
    /// Terminal.
    Terminal(Box<Terminal>),
    /// Button terminal.
    ButtonTerminal(ButtonTerminal),
    /// Custom interface.
    CustomInterface(Box<CustomInterface>),
    /// Controller (signal outputs).
    Controller(Controller),
}

/// A signal component of an item.
#[derive(Debug, Clone, PartialEq)]
pub struct LogicSlot {
    /// Index among the prefab's components.
    pub component: usize,
    /// Active (updates only while active).
    pub active: bool,
    /// `UpdateWhenBroken`.
    pub update_when_broken: bool,
    /// State.
    pub kind: Logic,
}

/// The signal components of an item, in component order.
#[derive(Component, Debug, Clone, Default, PartialEq)]
pub struct LogicParts(pub Vec<LogicSlot>);

/// Load-time facts for building a component.
pub struct BuildCx<'a> {
    /// Item prefab.
    pub prefab: &'a ItemPrefab,
    /// Item record.
    pub item: &'a Item,
    /// Map entity record.
    pub entity: &'a MapEntity,
    /// Submarine index.
    pub sub: usize,
    /// Index in the power net.
    pub power: Option<usize>,
    /// Hull at load.
    pub hull: Option<Entity>,
    /// The component's powered part.
    pub device: Option<usize>,
    /// Index of this light among the item's light components.
    pub light_index: usize,
}

/// Hull rects for the item hull lookup.
pub fn hull_rects(world: &World) -> Vec<HullRect> {
    world
        .resource::<EntityOrder>()
        .hulls
        .iter()
        .filter_map(|&e| {
            let h = world.get::<HullState>(e)?;
            Some(HullRect {
                entity: e,
                sub: h.sub,
                rect: h.rect,
            })
        })
        .collect()
}

/// Attributes of the prefab element, then the saved element, in file
/// order, names lowercased (§1.1).
fn attributes<'a>(
    prefab: &'a Element,
    saved: Option<&'a Element>,
) -> impl Iterator<Item = (String, &'a str)> {
    std::iter::once(prefab)
        .chain(saved)
        .flat_map(|e| e.attributes.iter())
        .map(|(n, v)| (n.to_ascii_lowercase(), v.as_str()))
}

/// Builds the signal component for element `name` (lowercased), or `None`
/// when it is not one.
pub fn build_slot(
    name: &str,
    component: usize,
    prefab: &Element,
    saved: Option<&Element>,
    cx: &BuildCx<'_>,
    net: &PowerNet,
) -> Option<LogicSlot> {
    let gate = |op| {
        Logic::Gate(Gate {
            op,
            inputs: TwoInputs::default(),
            senders: [None; 2],
            output: "1".into(),
            false_output: "0".into(),
            max_output_length: DEFAULT_MAX_OUTPUT,
        })
    };
    let arith = |op| {
        Logic::Arithmetic(Arithmetic {
            op,
            values: [0.0; 2],
            inputs: TwoInputs::default(),
            senders: [None; 2],
            clamp_max: ARITH_CLAMP,
            clamp_min: -ARITH_CLAMP,
        })
    };
    let compare = |greater| {
        Logic::Compare(Compare {
            greater,
            texts: [None, None],
            numbers: [0.0; 2],
            fixed: [String::new(), String::new()],
            fixed_numbers: [0.0; 2],
            inputs: TwoInputs::default(),
            senders: [None; 2],
            output: "1".into(),
            false_output: "0".into(),
            max_output_length: DEFAULT_MAX_OUTPUT,
        })
    };
    let (kind, active) = match name {
        "andcomponent" => (gate(GateOp::And), true),
        "orcomponent" => (gate(GateOp::Or), true),
        "xorcomponent" => (gate(GateOp::Xor), true),
        "notcomponent" => (
            Logic::Not {
                continuous: false,
                received: false,
            },
            false,
        ),
        "addercomponent" => (arith(ArithOp::Add), false),
        "subtractcomponent" => (arith(ArithOp::Subtract), false),
        "multiplycomponent" => (arith(ArithOp::Multiply), false),
        "dividecomponent" => (arith(ArithOp::Divide), false),
        "modulocomponent" => (Logic::Modulo { modulus: 1.0 }, true),
        "exponentiationcomponent" => (Logic::Pow { exponent: 1.0 }, true),
        "functioncomponent" => (Logic::Function(FunctionKind::Round), true),
        "trigonometricfunctioncomponent" => (
            Logic::Trig(Trig {
                kind: TrigKind::Sin,
                use_radians: false,
                xy: [0.0; 2],
                timers: [0.0; 2],
                sender: None,
            }),
            true,
        ),
        "equalscomponent" => (compare(false), true),
        "greatercomponent" => (compare(true), true),
        "memorycomponent" => (
            Logic::Memory(Memory {
                value: String::new(),
                writeable: true,
                max_value_length: DEFAULT_MAX_OUTPUT,
            }),
            true,
        ),
        "delaycomponent" => (Logic::Delay(Delay::new()), false),
        "oscillatorcomponent" => (
            Logic::Oscillator(Oscillator {
                output_type: 0,
                frequency: 1.0,
                phase: 0.0,
            }),
            true,
        ),
        "signalcheckcomponent" => (
            Logic::SignalCheck(SignalCheck {
                output: "1".into(),
                false_output: "0".into(),
                target: String::new(),
                max_output_length: DEFAULT_MAX_OUTPUT,
            }),
            false,
        ),
        "concatcomponent" => (
            Logic::Concat(Concat {
                values: [String::new(), String::new()],
                inputs: TwoInputs::default(),
                separator: String::new(),
                max_output_length: CONCAT_MAX_OUTPUT,
            }),
            false,
        ),
        "regexfindcomponent" => (Logic::Regex(Box::new(RegexFind::new())), true),
        "colorcomponent" => (
            Logic::Color(ColorComp {
                use_hsv: false,
                channels: [0.0; 4],
                text: "0,0,0,0".into(),
            }),
            true,
        ),
        "multiplexercomponent" | "demultiplexercomponent" => {
            let mux = name == "multiplexercomponent";
            (Logic::Selector(Selector::new(mux)), false)
        }
        "lightcomponent" => {
            let color = cx
                .item
                .lights
                .iter()
                .find(|l| l.light == cx.light_index)
                .map_or([255; 4], |l| l.color);
            (
                Logic::Light(LightInputs {
                    device: cx.device,
                    // `IgnoreContinuousToggle` (§20; e.g. the searchlight).
                    ignore_continuous_toggle: saved
                        .and_then(|e| e.attr("ignorecontinuoustoggle"))
                        .or_else(|| prefab.attr("ignorecontinuoustoggle"))
                        .is_some_and(parse_serialized_bool),
                    last_toggle: None,
                    last_color: None,
                    color,
                }),
                false,
            )
        }
        "wificomponent" => (Logic::Wifi(Wifi::default()), false),
        "motionsensor" => (Logic::Motion(MotionSensor::new(cx)), true),
        "waterdetector" => (Logic::Water(WaterDetector::new()), true),
        "oxygendetector" => (Logic::Oxygen, true),
        "smokedetector" => (Logic::Smoke(SmokeDetector::new()), true),
        "terminal" => (Logic::Terminal(Box::default()), false),
        "buttonterminal" => (Logic::ButtonTerminal(ButtonTerminal::new(prefab)), true),
        "custominterface" => (
            Logic::CustomInterface(Box::new(CustomInterface::new(prefab))),
            false,
        ),
        "controller" => (Logic::Controller(Controller::default()), false),
        _ => return None,
    };
    let mut slot = LogicSlot {
        component,
        active,
        update_when_broken: false,
        kind,
    };
    for (attr, value) in attributes(prefab, saved) {
        slot.apply(&attr, value, saved.is_none());
    }
    slot.loaded(cx, net, prefab, saved);
    Some(slot)
}

impl LogicSlot {
    /// The kind reads or changes the power net while it runs.
    fn uses_net(&self) -> bool {
        matches!(
            self.kind,
            Logic::Light(_) | Logic::Selector(_) | Logic::Controller(_)
        )
    }

    /// True for a wifi component.
    pub fn is_wifi(&self) -> bool {
        matches!(self.kind, Logic::Wifi(_))
    }

    /// Load steps that need the world (random start timers).
    pub fn init(&mut self, world: &mut World) {
        if let Logic::Motion(m) = &mut self.kind {
            m.init(&mut world.resource_mut::<crate::sim::Unsynced>().0);
        }
    }

    /// Changes one property during a round (its name in lower case). Returns whether that has made
    /// a difference.
    pub(crate) fn change(&mut self, name: &str, value: &str) -> bool {
        let before = self.clone();
        self.apply(name, value, false);
        *self != before
    }

    /// Applies one property (prefab then saved attributes; truncation is off
    /// while loading, §1.1).
    fn apply(&mut self, name: &str, value: &str, _prefab_only: bool) {
        if name == "updatewhenbroken" {
            self.update_when_broken = parse_serialized_bool(value);
            return;
        }
        let b = || parse_serialized_bool(value);
        match &mut self.kind {
            Logic::Gate(g) => match name {
                "timeframe" => {
                    if let Some(v) = prop_f32(value) {
                        g.inputs.set_time_frame(v);
                    }
                }
                "maxoutputlength" => {
                    if let Some(v) = prop_i32(value) {
                        g.max_output_length = v.max(0) as usize;
                    }
                }
                "output" => g.output = value.to_owned(),
                "falseoutput" => g.false_output = value.to_owned(),
                _ => {}
            },
            Logic::Not { continuous, .. } => {
                if name == "continuousoutput" {
                    *continuous = b();
                    self.active = *continuous;
                }
            }
            Logic::Arithmetic(a) => match name {
                "timeframe" => {
                    if let Some(v) = prop_f32(value) {
                        a.inputs.set_time_frame(v);
                    }
                }
                "clampmax" => {
                    if let Some(v) = prop_f32(value) {
                        a.clamp_max = v;
                    }
                }
                "clampmin" => {
                    if let Some(v) = prop_f32(value) {
                        a.clamp_min = v;
                    }
                }
                _ => {}
            },
            Logic::Modulo { modulus } => {
                if name == "modulus"
                    && let Some(v) = prop_f32(value)
                {
                    *modulus = modulus_value(v);
                }
            }
            Logic::Pow { exponent } => {
                if name == "exponent"
                    && let Some(v) = prop_f32(value)
                {
                    *exponent = v;
                }
            }
            Logic::Function(f) => {
                if name == "function" {
                    let v = value.trim();
                    let found = [
                        ("round", FunctionKind::Round),
                        ("ceil", FunctionKind::Ceil),
                        ("floor", FunctionKind::Floor),
                        ("factorial", FunctionKind::Factorial),
                        ("absolutevalue", FunctionKind::AbsoluteValue),
                        ("squareroot", FunctionKind::SquareRoot),
                    ]
                    .into_iter()
                    .find(|(n, _)| v.eq_ignore_ascii_case(n));
                    if let Some((_, k)) = found {
                        *f = k;
                    }
                }
            }
            Logic::Trig(t) => match name {
                "function" => {
                    let v = value.trim();
                    let found = [
                        ("sin", TrigKind::Sin),
                        ("cos", TrigKind::Cos),
                        ("tan", TrigKind::Tan),
                        ("asin", TrigKind::Asin),
                        ("acos", TrigKind::Acos),
                        ("atan", TrigKind::Atan),
                    ]
                    .into_iter()
                    .find(|(n, _)| v.eq_ignore_ascii_case(n));
                    if let Some((_, k)) = found {
                        t.kind = k;
                    }
                }
                "useradians" => t.use_radians = b(),
                _ => {}
            },
            Logic::Compare(c) => match name {
                "timeframe" => {
                    if let Some(v) = prop_f32(value) {
                        c.inputs.set_time_frame(v);
                    }
                }
                "maxoutputlength" => {
                    if let Some(v) = prop_i32(value) {
                        c.max_output_length = v.max(0) as usize;
                    }
                }
                "output" => c.output = value.to_owned(),
                "falseoutput" => c.false_output = value.to_owned(),
                "value1" => c.set_fixed(0, value),
                "value2" => c.set_fixed(1, value),
                _ => {}
            },
            Logic::Memory(m) => match name {
                "maxvaluelength" => {
                    if let Some(v) = prop_i32(value) {
                        m.max_value_length = v.max(0) as usize;
                    }
                }
                "value" => m.value = value.to_owned(),
                "writeable" => m.writeable = b(),
                _ => {}
            },
            Logic::Delay(d) => match name {
                "delay" => {
                    if let Some(v) = prop_f32(value) {
                        d.set_delay(v);
                    }
                }
                "resetwhensignalreceived" => d.reset_when_received = b(),
                "resetwhendifferentsignalreceived" => d.reset_when_different = b(),
                _ => {}
            },
            Logic::Oscillator(o) => match name {
                "outputtype" => {
                    if let Some(v) = parse_enum(value, true) {
                        o.output_type = v;
                    }
                }
                "frequency" => {
                    if let Some(v) = prop_f32(value) {
                        o.frequency = nclamp(v, 0.0, MAX_FREQUENCY);
                    }
                }
                _ => {}
            },
            Logic::SignalCheck(c) => match name {
                "maxoutputlength" => {
                    if let Some(v) = prop_i32(value) {
                        c.max_output_length = v.max(0) as usize;
                    }
                }
                "output" => c.output = value.to_owned(),
                "falseoutput" => c.false_output = value.to_owned(),
                "targetsignal" => c.target = value.to_owned(),
                _ => {}
            },
            Logic::Concat(c) => match name {
                "timeframe" => {
                    if let Some(v) = prop_f32(value) {
                        c.inputs.set_time_frame(v);
                    }
                }
                "maxoutputlength" => {
                    if let Some(v) = prop_i32(value) {
                        c.max_output_length = v.max(0) as usize;
                    }
                }
                "separator" => c.separator = value.to_owned(),
                _ => {}
            },
            Logic::Regex(r) => match name {
                "maxoutputlength" => {
                    if let Some(v) = prop_i32(value) {
                        r.max_output_length = v.max(0) as usize;
                    }
                }
                "output" => r.output = value.to_owned(),
                "falseoutput" => r.false_output = value.to_owned(),
                "usecapturegroup" => r.use_capture_group = b(),
                "outputemptycapturegroup" => r.output_empty_capture_group = b(),
                "continuousoutput" => r.continuous = b(),
                "expression" => r.set_expression(value),
                _ => {}
            },
            Logic::Color(c) => {
                if name == "usehsv" {
                    c.use_hsv = b();
                    c.recompute();
                }
            }
            Logic::Selector(s) => match name {
                "selectedconnection" => {
                    if let Some(v) = prop_i32(value) {
                        s.set_selection(v);
                    }
                }
                "wraparound" => s.wrap = b(),
                "skipemptyconnections" => s.skip_empty = b(),
                _ => {}
            },
            Logic::Light(l) => {
                if name == "ignorecontinuoustoggle" {
                    l.ignore_continuous_toggle = b();
                }
            }
            Logic::Wifi(w) => w.apply(name, value),
            Logic::Motion(m) => m.apply(name, value),
            Logic::Water(w) => w.apply(name, value),
            Logic::Smoke(s) => s.apply(name, value),
            Logic::Oxygen => {}
            Logic::Terminal(t) => t.apply(name, value),
            Logic::ButtonTerminal(t) => t.apply(name, value),
            Logic::CustomInterface(c) => c.apply(name, value),
            Logic::Controller(c) => c.apply(name, value),
        }
    }

    /// Steps after all properties are set (the item's load hooks).
    fn loaded(
        &mut self,
        cx: &BuildCx<'_>,
        net: &PowerNet,
        prefab: &Element,
        saved: Option<&Element>,
    ) {
        match &mut self.kind {
            Logic::Selector(s) => {
                let (prefix, output) = if s.mux {
                    ("signal_in", false)
                } else {
                    ("signal_out", true)
                };
                let count = cx
                    .item
                    .connections
                    .iter()
                    .filter(|c| c.output == output && c.name.starts_with(prefix))
                    .count();
                s.count = Some(count as i32);
                let out = if s.mux {
                    "selected_input_out"
                } else {
                    "selected_output_out"
                };
                self.active = cx.item.connections.iter().any(|c| c.name == out);
            }
            Logic::Motion(m) => m.loaded(),
            Logic::Terminal(t) => t.loaded(saved),
            Logic::ButtonTerminal(t) => t.loaded(cx, prefab),
            Logic::CustomInterface(c) => {
                c.loaded();
                self.active = c.has_update();
            }
            Logic::Controller(c) => {
                self.active = c.loaded(cx, net);
            }
            Logic::Light(l) => {
                // `IsOn` lives in the powered part; a light without one is
                // never on.
                let _ = l;
            }
            _ => {}
        }
    }

    /// The signal handler (`signals.md` §7 step 2).
    pub fn receive(&mut self, name: &str, signal: &Signal, cx: &mut Cx<'_>) -> Outs {
        let mut outs = Outs::new();
        let value = signal.value.as_str();
        match &mut self.kind {
            Logic::Gate(g) => {
                if let Some(i) = input_index(name) {
                    if value != "0" {
                        g.inputs.t[i] = 0.0;
                        g.senders[i] = signal.sender;
                        self.active = true;
                    }
                } else if name == "set_output" {
                    g.output = value.to_owned();
                } else if name == "set_falseoutput" {
                    g.false_output = value.to_owned();
                }
            }
            Logic::Not { received, .. } => {
                if name == "signal_in" {
                    let v = if value == "0" || value.is_empty() {
                        "1"
                    } else {
                        "0"
                    };
                    let mut s = signal.with_value(v);
                    s.power = 0.0;
                    outs.push(Out {
                        connection: Cow::Borrowed("signal_out"),
                        signal: s,
                    });
                    *received = true;
                }
            }
            Logic::Arithmetic(a) => {
                if let Some(i) = input_index(name) {
                    a.values[i] = parse_float_or_zero(value);
                    a.senders[i] = signal.sender;
                    a.inputs.t[i] = 0.0;
                    self.active = true;
                }
            }
            Logic::Modulo { modulus } => match name {
                "set_modulus" | "modulus" => *modulus = modulus_value(parse_float_or_zero(value)),
                "signal_in" => {
                    let r = parse_float_or_zero(value) % *modulus;
                    outs.push(forward("signal_out", signal, float_text(r)));
                }
                _ => {}
            },
            Logic::Pow { exponent } => match name {
                "set_exponent" | "exponent" => *exponent = parse_float_or_zero(value),
                "signal_in" => {
                    let v = parse_float_or_zero(value);
                    let r = f64::from(v).powf(f64::from(*exponent)) as f32;
                    outs.push(forward("signal_out", signal, float_text(r)));
                }
                _ => {}
            },
            Logic::Function(f) => {
                if name == "signal_in"
                    && let Some(v) = parse_float(value)
                    && let Some(r) = function(*f, v)
                {
                    outs.push(forward("signal_out", signal, float_text(r)));
                }
            }
            Logic::Trig(t) => {
                if let Some(out) = t.receive(name, signal) {
                    outs.push(out);
                }
            }
            Logic::Compare(c) => {
                if let Some(i) = input_index(name) {
                    if c.greater {
                        c.numbers[i] = parse_float_or_zero(value);
                    } else {
                        c.texts[i] = Some(value.to_owned());
                        c.senders[i] = signal.sender;
                    }
                    c.inputs.t[i] = 0.0;
                } else if name == "set_output" {
                    c.output = value.to_owned();
                } else if name == "set_falseoutput" {
                    c.false_output = value.to_owned();
                }
            }
            Logic::Memory(m) => match name {
                "signal_in" => {
                    if m.writeable {
                        // The state sync of a changed value (§14) is a
                        // server matter.
                        m.value = truncated_utf16(value, m.max_value_length);
                    }
                }
                "signal_store" | "lock_state" => m.writeable = value == "1",
                _ => {}
            },
            Logic::Delay(d) => match name {
                "signal_in" => {
                    if d.receive(signal) {
                        self.active = true;
                    }
                }
                "set_delay" => {
                    if let Some(v) = parse_any_float(value) {
                        let v = nclamp(v, 0.0, MAX_DELAY);
                        if !d.queue.is_empty() && v != d.delay {
                            d.clear(false);
                        }
                        d.set_delay(v);
                    }
                }
                _ => {}
            },
            Logic::Oscillator(o) => match name {
                "set_frequency" | "frequency_in" => {
                    if let Some(v) = parse_float(value) {
                        o.frequency = nclamp(v, 0.0, MAX_FREQUENCY);
                    }
                    self.active = true;
                }
                "set_outputtype" | "set_wavetype" => {
                    if let Some(v) = parse_enum(value, false) {
                        o.output_type = v;
                    }
                }
                _ => {}
            },
            Logic::SignalCheck(c) => match name {
                "signal_in" => {
                    let text = if value == c.target {
                        &c.output
                    } else {
                        &c.false_output
                    };
                    if !text.is_empty() {
                        outs.push(forward("signal_out", signal, text.clone()));
                    }
                }
                "set_output" => c.output = truncated_utf16(value, c.max_output_length),
                "set_falseoutput" => c.false_output = value.to_owned(),
                "set_targetsignal" => c.target = value.to_owned(),
                _ => {}
            },
            Logic::Concat(c) => {
                if let Some(i) = input_index(name) {
                    c.values[i] = value.to_owned();
                    c.inputs.t[i] = 0.0;
                    self.active = true;
                }
            }
            Logic::Regex(r) => match name {
                "signal_in" => {
                    r.received = Some(value.to_owned());
                    r.sent = false;
                }
                "set_output" => r.output = truncated_utf16(value, r.max_output_length),
                "set_falseoutput" => r.false_output = value.to_owned(),
                _ => {}
            },
            Logic::Color(c) => {
                let i = match name {
                    "signal_r" => 0,
                    "signal_g" => 1,
                    "signal_b" => 2,
                    "signal_a" => 3,
                    _ => return outs,
                };
                c.channels[i] = parse_float_or_zero(value);
                c.recompute();
            }
            Logic::Selector(s) => s.receive(name, signal, cx, &mut outs),
            Logic::Light(l) => l.receive(name, value, cx),
            Logic::Terminal(t) => t.receive(name, value),
            Logic::CustomInterface(c) => c.receive(name, value),
            // Wifi is handled with world access (wifi.rs); sensors, button
            // terminals and controllers have no inputs.
            Logic::Wifi(_)
            | Logic::Motion(_)
            | Logic::Water(_)
            | Logic::Oxygen
            | Logic::Smoke(_)
            | Logic::ButtonTerminal(_)
            | Logic::Controller(_) => {}
        }
        outs
    }

    /// The update (only while active; the caller handles broken items,
    /// delays, wifi and the sensors' world queries).
    pub fn update(&mut self, cx: &mut Cx<'_>, env: &sensors::Env) -> Outs {
        let dt = cx.dt;
        let mut outs = Outs::new();
        match &mut self.kind {
            Logic::Gate(g) => {
                let fresh = [g.inputs.fresh(0), g.inputs.fresh(1)];
                let both_stale = !fresh[0] && !fresh[1];
                g.inputs.advance(dt);
                let n = fresh.iter().filter(|f| **f).count();
                let state = match g.op {
                    GateOp::And => n == 2,
                    GateOp::Or => n >= 1,
                    GateOp::Xor => n == 1,
                };
                let text = if state { &g.output } else { &g.false_output };
                if text.is_empty() {
                    if !state && both_stale {
                        self.active = false;
                    }
                } else {
                    outs.push(fresh_signal(text.clone(), g.senders[0].or(g.senders[1])));
                }
            }
            Logic::Not { received, .. } => {
                if !*received {
                    outs.push(fresh("signal_out", "1", None));
                }
                *received = false;
            }
            Logic::Arithmetic(a) => {
                let stale = [!a.inputs.fresh(0), !a.inputs.fresh(1)];
                a.inputs.advance(dt);
                if stale[0] && stale[1] {
                    self.active = false;
                }
                if stale[0] || stale[1] {
                    return outs;
                }
                let [x, y] = a.values;
                let r = match a.op {
                    ArithOp::Add => x + y,
                    ArithOp::Subtract => x - y,
                    ArithOp::Multiply => x * y,
                    ArithOp::Divide => {
                        if nearly_equal(y, 0.0) {
                            f32::NAN
                        } else {
                            x / y
                        }
                    }
                };
                if !r.is_finite() {
                    return outs;
                }
                let mut r = r;
                if r > a.clamp_max {
                    r = a.clamp_max;
                }
                if r < a.clamp_min {
                    r = a.clamp_min;
                }
                outs.push(fresh_signal(float_text(r), a.senders[0].or(a.senders[1])));
            }
            Logic::Trig(t) => {
                if t.kind == TrigKind::Atan
                    && let Some(out) = t.update(dt)
                {
                    outs.push(out);
                }
            }
            Logic::Compare(c) => {
                let mut send = false;
                let mut numbers = c.numbers;
                for (i, number) in numbers.iter_mut().enumerate() {
                    if c.inputs.fresh(i) {
                        send = true;
                    } else if !c.fixed[i].is_empty() {
                        send = true;
                        if c.greater {
                            *number = c.fixed_numbers[i];
                        } else {
                            c.texts[i] = Some(c.fixed[i].clone());
                        }
                    }
                }
                c.inputs.advance(dt);
                if send {
                    let state = if c.greater {
                        numbers[0] > numbers[1]
                    } else {
                        c.texts[0] == c.texts[1]
                    };
                    let text = if state { &c.output } else { &c.false_output };
                    if !text.is_empty() {
                        let sender = if c.greater {
                            None
                        } else {
                            c.senders[0].or(c.senders[1])
                        };
                        outs.push(fresh_signal(text.clone(), sender));
                    }
                }
            }
            Logic::Memory(m) => outs.push(fresh("signal_out", m.value.clone(), None)),
            Logic::Oscillator(o) => {
                if let Some(text) = o.step(dt) {
                    for t in text {
                        outs.push(fresh("signal_out", t, None));
                    }
                }
            }
            Logic::Concat(c) => {
                let stale = [!c.inputs.fresh(0), !c.inputs.fresh(1)];
                c.inputs.advance(dt);
                if stale[0] && stale[1] {
                    self.active = false;
                }
                if stale[0] || stale[1] {
                    return outs;
                }
                let mut out = c.values[0].clone();
                out.push_str(&c.separator);
                out.push_str(&c.values[1]);
                outs.push(fresh(
                    "signal_out",
                    truncated_utf16(&out, c.max_output_length),
                    None,
                ));
            }
            Logic::Regex(r) => {
                if let Some(out) = r.update() {
                    outs.push(fresh("signal_out", out, None));
                }
            }
            Logic::Color(c) => outs.push(fresh("signal_out", c.text.clone(), None)),
            Logic::Selector(s) => {
                let out = if s.mux {
                    "selected_input_out"
                } else {
                    "selected_output_out"
                };
                outs.push(fresh(out, s.selected_text.clone(), None));
            }
            Logic::Water(w) => w.update(dt, env, &mut outs),
            Logic::Oxygen => sensors::oxygen_update(env, &mut outs),
            Logic::Smoke(s) => s.update(dt, env, &mut outs),
            Logic::Motion(m) => m.update(dt, env, &mut outs),
            Logic::ButtonTerminal(t) => t.update(&mut outs),
            Logic::CustomInterface(c) => c.update(dt, &mut outs),
            Logic::Controller(c) => {
                if let Some(net) = cx.net.as_deref_mut() {
                    c.update(net, &mut outs);
                }
            }
            Logic::Modulo { .. }
            | Logic::Pow { .. }
            | Logic::Function(_)
            | Logic::SignalCheck(_)
            | Logic::Light(_)
            | Logic::Delay(_)
            | Logic::Wifi(_)
            | Logic::Terminal(_) => {}
        }
        outs
    }
}

fn fresh_signal(value: String, sender: Option<Entity>) -> Out {
    Out {
        connection: Cow::Borrowed("signal_out"),
        signal: Signal::from_sender(value, sender),
    }
}

/// §5: a modulus nearly 0 becomes 1.
fn modulus_value(v: f32) -> f32 {
    if nearly_equal(v, 0.0) { 1.0 } else { v }
}

/// §7 table; `None` = no output.
fn function(f: FunctionKind, v: f32) -> Option<f32> {
    let positive_zero = |r: f32| if r == 0.0 { 0.0 } else { r };
    Some(match f {
        FunctionKind::Round => positive_zero(v.round_ties_even()),
        FunctionKind::Ceil => positive_zero(v.ceil()),
        FunctionKind::Floor => v.floor(),
        FunctionKind::Factorial => {
            // min with NaN propagating; NaN → the most negative integer
            // (.NET 8 x64), which like every n ≤ 0 gives 1.
            let m = if v.is_nan() { v } else { v.min(MAX_FACTORIAL) };
            let n = if m.is_nan() { i32::MIN } else { m as i32 };
            let mut product: u64 = 1;
            for k in 2..=n.max(0) as u64 {
                product = product.wrapping_mul(k);
            }
            product as f32
        }
        FunctionKind::AbsoluteValue => v.abs(),
        FunctionKind::SquareRoot => {
            if v < 0.0 {
                return None;
            }
            v.sqrt()
        }
    })
}

/// Degrees → radians in double, rounded once (§8).
fn to_radians(v: f32) -> f32 {
    (f64::from(v) * (std::f64::consts::PI / 180.0)) as f32
}

/// Radians → degrees in double, rounded once (§8).
fn to_degrees(v: f32) -> f32 {
    (f64::from(v) * (180.0 / std::f64::consts::PI)) as f32
}

impl Trig {
    fn receive(&mut self, name: &str, signal: &Signal) -> Option<Out> {
        if self.kind == TrigKind::Atan {
            let axis = match name {
                "signal_in_x" => Some(0),
                "signal_in_y" => Some(1),
                _ => None,
            };
            if let Some(i) = axis {
                self.xy[i] = parse_float_or_zero(&signal.value);
                self.timers[i] = 0.0;
                self.sender = signal.sender;
                return None;
            }
        }
        let v = parse_float_or_zero(&signal.value);
        self.sender = signal.sender;
        let rad = |v| if self.use_radians { v } else { to_radians(v) };
        let deg = |v| if self.use_radians { v } else { to_degrees(v) };
        let r = match self.kind {
            TrigKind::Sin => rad(v).sin(),
            TrigKind::Cos => rad(v).cos(),
            TrigKind::Tan => {
                let x = rad(v);
                let pi = std::f32::consts::PI;
                if nearly_equal(x % pi, pi / 2.0) {
                    x
                } else {
                    x.tan()
                }
            }
            TrigKind::Asin => {
                if (-1.0..=1.0).contains(&v) {
                    deg(v.asin())
                } else {
                    v
                }
            }
            TrigKind::Acos => {
                if (-1.0..=1.0).contains(&v) {
                    deg(v.acos())
                } else {
                    v
                }
            }
            TrigKind::Atan => deg(v.atan()),
        };
        Some(forward("signal_out", signal, float_text(r)))
    }

    fn update(&mut self, dt: f32) -> Option<Out> {
        for i in 0..2 {
            self.timers[i] += dt;
            if self.timers[i] > ATAN_TIMEOUT {
                self.xy[i] = f32::NAN;
            }
        }
        if self.xy.iter().any(|v| v.is_nan()) {
            return None;
        }
        let angle = f64::from(self.xy[1]).atan2(f64::from(self.xy[0])) as f32;
        let angle = if self.use_radians {
            angle
        } else {
            to_degrees(angle)
        };
        Some(fresh_signal(float_text(angle), self.sender))
    }
}

impl Compare {
    fn set_fixed(&mut self, i: usize, value: &str) {
        if self.greater {
            match parse_float(value) {
                Some(v) => {
                    self.fixed[i] = value.to_owned();
                    self.fixed_numbers[i] = v;
                }
                None => {
                    self.fixed[i] = String::new();
                    self.fixed_numbers[i] = 0.0;
                }
            }
        } else {
            self.fixed[i] = value.to_owned();
        }
    }
}

impl Delay {
    fn new() -> Self {
        let mut d = Self {
            delay: f32::NAN,
            ticks: 0,
            reset_when_received: false,
            reset_when_different: false,
            capacity: 2,
            queue: VecDeque::new(),
            last: None,
            detached: None,
            next_id: 0,
        };
        d.set_delay(1.0);
        d
    }

    /// `Delay` setter: derived values when the value differs.
    pub fn set_delay(&mut self, v: f32) {
        if v == self.delay {
            return;
        }
        self.delay = v;
        // Matches original behaviour: truncated whole ticks of the delay.
        let ticks = (f64::from(v) / crate::sim::clock::STEP).trunc();
        self.ticks = if ticks.is_nan() { 0 } else { ticks as i32 };
        self.capacity = 2 * self.ticks.max(1) as usize;
        self.clear(false);
    }

    /// Clears the queue; `reset_last` also forgets the last entry.
    fn clear(&mut self, reset_last: bool) {
        if reset_last {
            self.last = None;
            self.detached = None;
        } else if let Some(id) = self.last
            && let Some(e) = self.queue.iter().find(|e| e.id == id)
        {
            self.detached = Some(e.clone());
        }
        self.queue.clear();
    }

    /// Entries waiting.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    fn last_mut(&mut self) -> Option<&mut DelayEntry> {
        let id = self.last?;
        if let Some(e) = self.queue.iter_mut().find(|e| e.id == id) {
            return Some(e);
        }
        self.detached.as_mut().filter(|e| e.id == id)
    }

    /// `signal_in`; returns true when an entry was created.
    fn receive(&mut self, signal: &Signal) -> bool {
        if self.queue.len() >= self.capacity {
            return false;
        }
        if self.reset_when_received {
            self.clear(true);
        }
        if self.reset_when_different
            && self
                .queue
                .front()
                .is_some_and(|h| h.signal.value != signal.value)
        {
            self.clear(true);
        }
        let d = self.ticks;
        if let Some(l) = self.last_mut()
            && l.signal.value == signal.value
            && nearly_equal(l.signal.strength, signal.strength)
            && (l.countdown + l.duration == d || (l.countdown <= 0 && l.duration > 0))
        {
            l.duration += 1;
            return false;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.queue.push_back(DelayEntry {
            id,
            signal: signal.clone(),
            countdown: d,
            duration: 1,
        });
        self.last = Some(id);
        self.detached = None;
        true
    }

    /// Update steps 1–2; false when the queue is empty (deactivate).
    fn begin_update(&mut self) -> bool {
        if self.queue.is_empty() {
            return false;
        }
        for e in &mut self.queue {
            e.countdown -= 1;
        }
        true
    }

    /// Step 3: the next emission, if the head is due.
    fn next_emission(&mut self) -> Option<(u64, Signal)> {
        let head = self.queue.front_mut()?;
        if head.countdown > 0 {
            return None;
        }
        head.duration -= 1;
        let mut s = Signal::from_sender(head.signal.value.clone(), head.signal.sender);
        s.strength = head.signal.strength;
        Some((head.id, s))
    }

    /// After emitting entry `id`: removes it when done. Returns whether to
    /// continue with the next head.
    fn after_emission(&mut self, id: u64) -> bool {
        match self.queue.front() {
            Some(h) if h.id == id => {
                if h.duration <= 0 {
                    if let Some(e) = self.queue.pop_front()
                        && self.last == Some(e.id)
                    {
                        self.detached = Some(e);
                    }
                    true
                } else {
                    false
                }
            }
            // Cleared meanwhile by a re-entrant reset: nothing to remove.
            _ => true,
        }
    }
}

impl Oscillator {
    /// One update; the texts to send.
    fn step(&mut self, dt: f32) -> Option<Vec<String>> {
        let f = self.frequency;
        let cycle = |phase: f32| (phase + dt * f) % 1.0;
        match self.output_type {
            0 => {
                if f <= 0.0 || f.is_nan() {
                    return None;
                }
                self.phase += dt;
                let interval = 1.0 / f;
                let mut out = Vec::new();
                while self.phase >= interval {
                    out.push("1".to_owned());
                    self.phase -= interval;
                }
                Some(out)
            }
            1 => {
                self.phase = cycle(self.phase);
                Some(vec![float_text(self.phase)])
            }
            2 => {
                self.phase = cycle(self.phase);
                let x = self.phase * std::f32::consts::TAU;
                Some(vec![double_text(f64::from(x).sin())])
            }
            3 => {
                self.phase = cycle(self.phase);
                Some(vec![if self.phase < 0.5 { "0" } else { "1" }.to_owned()])
            }
            4 => {
                self.phase = cycle(self.phase);
                let shifted = (((self.phase - 0.25) % 1.0) + 1.0) % 1.0;
                let out = 4.0 * (shifted - 0.5).abs() - 1.0;
                Some(vec![float_text(out)])
            }
            _ => None,
        }
    }
}

/// Enum parse of a wave type (§S15.5): names (case-sensitive for signals,
/// case-insensitive for XML), decimal integers, comma lists OR-ed.
fn parse_enum(value: &str, ignore_case: bool) -> Option<i32> {
    let mut result = 0i32;
    for part in value.split(',') {
        let p = part.trim();
        let named = WAVE_NAMES.iter().position(|n| {
            if ignore_case {
                n.eq_ignore_ascii_case(p)
            } else {
                *n == p
            }
        });
        let v = match named {
            Some(i) => i as i32,
            None => parse_int(p)?,
        };
        result |= v;
    }
    Some(result)
}

impl RegexFind {
    fn new() -> Self {
        Self {
            output: "1".into(),
            false_output: "0".into(),
            use_capture_group: false,
            output_empty_capture_group: false,
            continuous: true,
            expression: String::new(),
            max_output_length: DEFAULT_MAX_OUTPUT,
            compiled: None,
            received: None,
            previous_input: None,
            result: false,
            whole_match: None,
            timed_out: false,
            sent: true,
            warned: false,
        }
    }

    fn set_expression(&mut self, value: &str) {
        if value == self.expression {
            return;
        }
        self.expression = value.to_owned();
        self.previous_input = Some(String::new());
        match compile(value) {
            Some(c) => {
                self.compiled = Some(c);
                self.timed_out = false;
            }
            None => {
                if !self.warned && !value.trim().is_empty() {
                    self.warned = true;
                    tracing::warn!(
                        expression = value,
                        "regex component: only literal expressions are supported yet"
                    );
                }
            }
        }
    }

    fn update(&mut self) -> Option<String> {
        if self.timed_out {
            return Some("TIMEOUT".into());
        }
        if self.expression.trim().is_empty() {
            return None;
        }
        let compiled = self.compiled.as_ref()?;
        if !self.continuous && self.sent {
            return None;
        }
        if let Some(r) = &self.received
            && self.previous_input.as_ref() != Some(r)
        {
            let Compiled::Literal(lit) = compiled;
            let found = r.find(lit.as_str()).map(|i| r[i..i + lit.len()].to_owned());
            self.result = found.is_some();
            if self.use_capture_group {
                self.whole_match = found;
            }
            self.previous_input = Some(r.clone());
        }
        let mut allow_empty = false;
        let text = if self.result && self.received.is_some() {
            if self.use_capture_group {
                match (&self.whole_match, self.output.as_str()) {
                    (Some(m), "0") => {
                        allow_empty = self.output_empty_capture_group;
                        m.clone()
                    }
                    _ => self.false_output.clone(),
                }
            } else {
                self.output.clone()
            }
        } else {
            self.false_output.clone()
        };
        if !self.continuous {
            self.sent = true;
        }
        (!text.is_empty() || allow_empty).then_some(text)
    }
}

impl ColorComp {
    fn recompute(&mut self) {
        let [r, g, b, a] = self.channels;
        self.text = if self.use_hsv {
            let [r, g, b] = hsv_bytes(r, g, b);
            format!(
                "{},{},{},{}",
                float_text(r),
                float_text(g),
                float_text(b),
                float_text(a)
            )
        } else {
            format!(
                "{},{},{},{}",
                float_text(r),
                float_text(g),
                float_text(b),
                float_text(a)
            )
        };
    }
}

/// HSV → byte channels as floats (§17).
fn hsv_bytes(hue: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let h = nclamp(hue, 0.0, 360.0) / 60.0;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = if (0.0..=1.0).contains(&h) {
        (c, x, 0.0)
    } else if h > 1.0 && h <= 2.0 {
        (x, c, 0.0)
    } else if h > 2.0 && h <= 3.0 {
        (0.0, c, x)
    } else if h > 3.0 && h <= 4.0 {
        (0.0, x, c)
    } else if h > 4.0 && h <= 5.0 {
        (x, 0.0, c)
    } else if h > 5.0 && h <= 6.0 {
        (c, 0.0, x)
    } else {
        (0.0, 0.0, 0.0)
    };
    let m = v - c;
    let byte = |ch: f32| {
        let p = (ch + m) * 255.0;
        if p.is_nan() {
            0.0
        } else {
            p.trunc().clamp(0.0, 255.0)
        }
    };
    [byte(r), byte(g), byte(b)]
}

impl Selector {
    fn new(mux: bool) -> Self {
        let mut s = Self {
            mux,
            selected: 0,
            wrap: true,
            skip_empty: true,
            count: None,
            selected_name: String::new(),
            selected_text: String::new(),
        };
        s.set_selection(0);
        s
    }

    /// Selection setter (§18).
    pub fn set_selection(&mut self, k: i32) {
        let mut k = k.max(0);
        if let Some(n) = self.count {
            k = k.min(n - 1);
        }
        let prefix = if self.mux { "signal_in" } else { "signal_out" };
        self.selected = k;
        self.selected_name = format!("{prefix}{k}");
        self.selected_text = k.to_string();
    }

    fn step(&mut self, m: i32) {
        let n = self.count.unwrap_or(0);
        if self.wrap {
            if n == 0 {
                return;
            }
            let k = (i64::from(self.selected) + i64::from(m)).rem_euclid(i64::from(n));
            self.set_selection(k as i32);
        } else {
            self.set_selection(self.selected.saturating_add(m));
        }
    }

    fn receive(&mut self, name: &str, signal: &Signal, cx: &Cx<'_>, outs: &mut Outs) {
        let (set, mv) = if self.mux {
            if name.starts_with("signal_in") {
                if name == self.selected_name {
                    outs.push(forward("signal_out", signal, signal.value.clone()));
                }
                return;
            }
            ("set_input", "move_input")
        } else {
            if name == "signal_in" {
                outs.push(forward(
                    Cow::Owned(self.selected_name.clone()),
                    signal,
                    signal.value.clone(),
                ));
                return;
            }
            ("set_output", "move_output")
        };
        if name == set {
            if let Some(k) = parse_int(&signal.value) {
                self.set_selection(k);
            }
        } else if name == mv
            && let Some(m) = parse_int(&signal.value)
        {
            if self.skip_empty {
                for _ in 0..self.count.unwrap_or(0).max(0) {
                    self.step(m);
                    if cx.named_connected(&self.selected_name) {
                        break;
                    }
                }
            } else {
                self.step(m);
            }
        }
    }
}

impl LightInputs {
    fn receive(&mut self, name: &str, value: &str, cx: &mut Cx<'_>) {
        let Some(d) = self.device else {
            return;
        };
        let set = |cx: &mut Cx<'_>, on: bool| {
            if let Some(dev) = cx
                .net
                .as_deref_mut()
                .and_then(|n| n.devices_mut().get_mut(d))
            {
                dev.set_active(on);
            }
        };
        match name {
            "toggle" => {
                if value == "0" {
                    return;
                }
                if !self.ignore_continuous_toggle
                    || self.last_toggle.is_none_or(|t| cx.now - t > TOGGLE_REPEAT)
                {
                    let on = cx
                        .net
                        .as_deref()
                        .and_then(|n| n.devices().get(d))
                        .is_some_and(|dev| dev.is_active());
                    set(cx, !on);
                }
                self.last_toggle = Some(cx.now);
            }
            "set_state" => set(cx, value != "0"),
            "set_color" if self.last_color.as_deref() != Some(value) => {
                self.color = abyssal_xml::color::parse_color_or_white(value);
                self.last_color = Some(value.to_owned());
            }
            _ => {}
        }
    }
}

/// Sends the outputs of a handler or update in order.
pub(crate) fn send_outs(world: &mut World, item: usize, outs: Outs) {
    for out in outs {
        send_named(world, item, &out.connection, out.signal);
    }
}

/// Runs a handler or update of signal component `index` of item `entity`.
/// Only the few kinds that ask for the power net pay for taking it out of
/// the world.
fn with_slot(
    world: &mut World,
    item: usize,
    entity: Entity,
    index: usize,
    f: impl FnOnce(&mut LogicSlot, &mut Cx<'_>) -> Outs,
) -> Outs {
    let now = world.resource::<SignalBus>().time;
    let run = |world: &mut World, net: Option<&mut PowerNet>| {
        let mut cx = Cx {
            net,
            item,
            now,
            dt: DT,
        };
        world
            .get_mut::<LogicParts>(entity)
            .and_then(|mut parts| parts.0.get_mut(index).map(|slot| f(slot, &mut cx)))
            .unwrap_or_default()
    };
    let uses_net = world
        .get::<LogicParts>(entity)
        .and_then(|p| p.0.get(index))
        .is_some_and(LogicSlot::uses_net);
    if uses_net {
        world.resource_scope(|world, mut net: bevy_ecs::world::Mut<PowerNet>| {
            run(world, Some(&mut net))
        })
    } else {
        run(world, None)
    }
}

/// Delivers a signal into signal component `index` of item `entity`.
pub(crate) fn receive(
    world: &mut World,
    item: usize,
    entity: Entity,
    index: usize,
    _conn: crate::sim::power::ConnId,
    name: &str,
    signal: &Signal,
) {
    let is_wifi = world
        .get::<LogicParts>(entity)
        .and_then(|p| p.0.get(index))
        .is_some_and(LogicSlot::is_wifi);
    if is_wifi {
        wifi::receive(world, item, entity, index, name, signal);
        return;
    }
    let outs = with_slot(world, item, entity, index, |slot, cx| {
        slot.receive(name, signal, cx)
    });
    send_outs(world, item, outs);
}

/// A motion sensor that detects something uses itself (§21): a banana peel
/// waits for a foot this way.
fn use_sensor(world: &mut World, entity: Entity, index: usize) {
    let component = world
        .get::<LogicParts>(entity)
        .and_then(|p| p.0.get(index))
        .filter(|s| s.active && matches!(&s.kind, Logic::Motion(m) if m.detected))
        .map(|s| s.component);
    if let Some(k) = component {
        let args = ApplyArgs::new(DT);
        apply_component_effects(world, entity, k, ActionType::OnUse, &args);
    }
}

/// Runs signal component `index` of item `entity` in the item loop.
pub(crate) fn update(world: &mut World, item: usize, entity: Entity, index: usize) {
    let broken = world
        .get::<ItemCondition>(entity)
        .is_some_and(|c| c.value <= 0.0);
    let env = {
        let Some(slot) = world.get::<LogicParts>(entity).and_then(|p| p.0.get(index)) else {
            return;
        };
        if !slot.active {
            return;
        }
        // The custom interface's broken update runs its normal update.
        let updates_broken =
            slot.update_when_broken || matches!(slot.kind, Logic::CustomInterface(_));
        if broken && !updates_broken {
            return;
        }
        match &slot.kind {
            Logic::Delay(_) => {
                update_delay(world, item, entity, index);
                return;
            }
            Logic::Wifi(_) => {
                wifi::update(world, entity, index);
                return;
            }
            kind => sensors::gather(world, entity, kind),
        }
    };
    use_sensor(world, entity, index);
    let outs = with_slot(world, item, entity, index, |slot, cx| slot.update(cx, &env));
    send_outs(world, item, outs);
    interface_effects::update(world, entity, index);
}

/// The update of a component whose item has no connections at all: nobody
/// hears it, but conditionals still read what a motion sensor detects (the
/// proximity fuse of flak bolts, `signal-components.md` §21), and the tick
/// box of a carried beacon switches it.
pub(crate) fn update_unwired(world: &mut World, entity: Entity, index: usize) {
    let broken = world
        .get::<ItemCondition>(entity)
        .is_some_and(|c| c.value <= 0.0);
    let env = {
        let Some(slot) = world.get::<LogicParts>(entity).and_then(|p| p.0.get(index)) else {
            return;
        };
        if !slot.active
            || (broken && !slot.update_when_broken)
            || !matches!(slot.kind, Logic::Motion(_) | Logic::CustomInterface(_))
        {
            return;
        }
        sensors::gather(world, entity, &slot.kind)
    };
    use_sensor(world, entity, index);
    interface_effects::update(world, entity, index);
    if let Some(mut parts) = world.get_mut::<LogicParts>(entity)
        && let Some(Logic::Motion(m)) = parts.0.get_mut(index).map(|s| &mut s.kind)
    {
        m.update(DT, &env, &mut Outs::new());
    }
}

fn with_delay<R>(
    world: &mut World,
    entity: Entity,
    index: usize,
    f: impl FnOnce(&mut bool, &mut Delay) -> R,
) -> Option<R> {
    let mut parts = world.get_mut::<LogicParts>(entity)?;
    let LogicSlot { active, kind, .. } = parts.0.get_mut(index)?;
    match kind {
        Logic::Delay(d) => Some(f(active, d)),
        _ => None,
    }
}

/// The delay update (§12), re-entrant: the borrow is released for each
/// emission.
fn update_delay(world: &mut World, item: usize, entity: Entity, index: usize) {
    let started = with_delay(world, entity, index, |active, d| {
        let ok = d.begin_update();
        if !ok {
            *active = false;
        }
        ok
    });
    if started != Some(true) {
        return;
    }
    while let Some(Some((id, signal))) = with_delay(world, entity, index, |_, d| d.next_emission())
    {
        send_named(world, item, "signal_out", signal);
        if with_delay(world, entity, index, |_, d| d.after_emission(id)) != Some(true) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_ticks_table() {
        for (delay, ticks) in [
            (1.0, 60),
            (0.1, 6),
            (0.05, 3),
            (0.3, 18),
            (0.7, 41),
            (0.01, 0),
            (60.0, 3600),
        ] {
            let mut d = Delay::new();
            d.set_delay(delay);
            assert_eq!(d.ticks, ticks, "{delay}");
        }
    }

    #[test]
    fn function_table() {
        let t = |f, v| function(f, v).map(float_text);
        use FunctionKind as F;
        assert_eq!(t(F::Round, 2.5).as_deref(), Some("2"));
        assert_eq!(t(F::Round, 3.5).as_deref(), Some("4"));
        assert_eq!(t(F::Round, -2.5).as_deref(), Some("-2"));
        assert_eq!(t(F::Round, -0.4).as_deref(), Some("0"));
        assert_eq!(t(F::Ceil, -0.5).as_deref(), Some("0"));
        assert_eq!(t(F::Floor, -0.0).as_deref(), Some("-0"));
        assert_eq!(t(F::Factorial, 5.0).as_deref(), Some("120"));
        assert_eq!(t(F::Factorial, 10.0).as_deref(), Some("3628800"));
        assert_eq!(t(F::Factorial, 12.0).as_deref(), Some("479001600"));
        assert_eq!(t(F::Factorial, 13.0).as_deref(), Some("6.227021E+09"));
        assert_eq!(t(F::Factorial, 20.0).as_deref(), Some("2.432902E+18"));
        assert_eq!(t(F::Factorial, 99.0).as_deref(), Some("2.432902E+18"));
        assert_eq!(t(F::Factorial, 3.9).as_deref(), Some("6"));
        assert_eq!(t(F::Factorial, -3.0).as_deref(), Some("1"));
        assert_eq!(t(F::Factorial, f32::NAN).as_deref(), Some("1"));
        assert_eq!(t(F::AbsoluteValue, -0.0).as_deref(), Some("0"));
        assert_eq!(t(F::SquareRoot, -1.0), None);
        assert_eq!(t(F::SquareRoot, -0.0).as_deref(), Some("-0"));
        assert_eq!(t(F::SquareRoot, f32::NAN).as_deref(), Some("NaN"));
    }

    #[test]
    fn hsv_examples() {
        assert_eq!(hsv_bytes(60.0, 1.0, 1.0), [255.0, 255.0, 0.0]);
        assert_eq!(hsv_bytes(120.0, 1.0, 1.0), [0.0, 255.0, 0.0]);
        assert_eq!(hsv_bytes(0.0, 0.0, 0.5), [127.0, 127.0, 127.0]);
        assert_eq!(hsv_bytes(f32::NAN, 1.0, 1.0), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn wave_enum_parse() {
        assert_eq!(parse_enum("Sine", false), Some(2));
        assert_eq!(parse_enum("sine", false), None);
        assert_eq!(parse_enum("sine", true), Some(2));
        assert_eq!(parse_enum(" 7 ", false), Some(7));
        assert_eq!(parse_enum("Pulse, Sine", false), Some(2));
        assert_eq!(parse_enum("", false), None);
    }

    /// `signals.md` §2.1 in its evaluation order.
    #[test]
    fn nearly_equal_rules() {
        // 1. Exact equality, infinities included.
        assert!(nearly_equal(f32::INFINITY, f32::INFINITY));
        assert!(nearly_equal(-0.0, 0.0));
        // 2. Absolute test against 0.
        assert!(nearly_equal(0.0, 0.000_09));
        assert!(nearly_equal(-0.000_09, 0.0));
        assert!(!nearly_equal(0.0, 0.0001));
        // 3. Tiny magnitude sum: opposite signs still count as equal.
        assert!(nearly_equal(0.000_04, -0.000_04));
        assert!(nearly_equal(1e-30, -1e-30));
        // 4. Relative test.
        assert!(nearly_equal(10_000.0, 10_000.5));
        assert!(!nearly_equal(10_000.0, 10_003.0));
        assert!(!nearly_equal(1.0, -1.0));
        // NaN never.
        assert!(!nearly_equal(f32::NAN, f32::NAN));
        assert!(!nearly_equal(f32::NAN, 0.0));
        assert!(!nearly_equal(0.0, f32::NAN));
        // Divide and modulo guards.
        assert!(nearly_equal(0.000_09, 0.0));
        assert!(!nearly_equal(-0.0001, 0.0));
        assert_eq!(modulus_value(0.000_05), 1.0);
        assert_eq!(modulus_value(-0.0002), -0.0002);
        // Tan guard: π/2 itself and a value within ~3.1 × 10⁻⁴.
        let half_pi = std::f32::consts::FRAC_PI_2;
        assert!(nearly_equal(half_pi, half_pi));
        assert!(nearly_equal(half_pi + 0.0003, half_pi));
        assert!(!nearly_equal(half_pi + 0.0004, half_pi));
    }

    /// `signals.md` §2: equality ignores the creation time and compares
    /// power and strength nearly.
    #[test]
    fn signal_equality() {
        let a = Signal::new("x");
        let mut b = a.clone();
        b.created = 5.0;
        b.strength = 1.000_01;
        assert!(a.equals(&b));
        assert_ne!(a, b, "the structural comparison sees the time");
        b.step = 1;
        assert!(!a.equals(&b));
        let mut c = a.clone();
        c.strength = 0.5;
        assert!(!a.equals(&c));
        c.strength = f32::NAN;
        assert!(!c.equals(&c.clone()), "NaN strength is never equal");
    }

    #[test]
    fn literal_expressions_only() {
        assert!(compile("abc").is_some());
        assert!(compile("a.c").is_none());
        assert!(compile("(?<n>x)").is_none());
    }
}

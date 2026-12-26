// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Powered components: their saved properties and the rules the solve asks
//! them for (consumption, output range, output, grid resolved, voltage).
//! Rules: `docs/specs/power.md` §2.2, §4.2, §5, §6, §7.1–7.2, §8.1–8.4,
//! §9, §10.

use super::View;
use super::math::{CONST_STEP, nclamp, nmax, nmin, parse_serialized_f32, xclamp, xmax};
use super::{ConnId, GridIdx};

/// A source's output range: minimum, maximum and reactor maximum (§4.5).
pub type Range3 = [f32; 3];

// Matches original behaviour: source priorities of §2.2 / §14.
const PRIORITY_REACTOR: i32 = 1;
const PRIORITY_RELAY: i32 = 3;
const PRIORITY_BATTERY: i32 = 5;
const DEFAULT_MIN_VOLTAGE: f32 = 0.5;

/// Which plain consumer a component is. Consumers with their own
/// consumption rule (§5.1) use the generic rule until their spec exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsumerKind {
    /// `Powered`.
    Plain,
    /// `LightComponent` (active follows `IsOn`).
    Light,
    /// `Pump`.
    Pump,
    /// `Engine`.
    Engine,
    /// `Sonar`.
    Sonar,
    /// `SonarTransducer`.
    SonarTransducer,
    /// `Steering`.
    Steering,
    /// `Fabricator`.
    Fabricator,
    /// `Deconstructor`.
    Deconstructor,
    /// `OxygenGenerator`.
    OxygenGenerator,
    /// `MiniMap`.
    MiniMap,
    /// `Turret`.
    Turret,
    /// `ElectricalDischarger`.
    ElectricalDischarger,
}

/// The kind of a powered component, without its state (for read-only
/// extraction).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoweredKind {
    /// A consumer.
    Consumer(ConsumerKind),
    /// `PowerContainer`.
    Battery,
    /// `PowerTransfer` (junction boxes, docking-port power).
    Transfer,
    /// `RelayComponent`.
    Relay,
    /// `PowerDistributor`.
    Distributor,
    /// `Reactor`.
    Reactor,
}

impl PoweredKind {
    /// The kind for a component element name (case-insensitive); `None`
    /// for components that are not powered (§2.2).
    pub fn from_element(name: &str) -> Option<Self> {
        use ConsumerKind as C;
        Some(match name.to_ascii_lowercase().as_str() {
            "powered" => Self::Consumer(C::Plain),
            "lightcomponent" => Self::Consumer(C::Light),
            "pump" => Self::Consumer(C::Pump),
            "engine" => Self::Consumer(C::Engine),
            "sonar" => Self::Consumer(C::Sonar),
            "sonartransducer" => Self::Consumer(C::SonarTransducer),
            "steering" => Self::Consumer(C::Steering),
            "fabricator" => Self::Consumer(C::Fabricator),
            "deconstructor" => Self::Consumer(C::Deconstructor),
            "oxygengenerator" => Self::Consumer(C::OxygenGenerator),
            "minimap" => Self::Consumer(C::MiniMap),
            "turret" => Self::Consumer(C::Turret),
            "electricaldischarger" => Self::Consumer(C::ElectricalDischarger),
            "powercontainer" => Self::Battery,
            "powertransfer" => Self::Transfer,
            "relaycomponent" => Self::Relay,
            "powerdistributor" => Self::Distributor,
            "reactor" | "singularityreactor" => Self::Reactor,
            _ => return None,
        })
    }

    /// Junction-box-like (power transfer and its subtypes, §2.3).
    pub fn is_transfer(self) -> bool {
        matches!(self, Self::Transfer | Self::Relay | Self::Distributor)
    }
}

/// An integer signal reading cached as text with the junction box
/// hysteresis (§12).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SignalCache {
    value: i32,
    text: Option<String>,
}

impl SignalCache {
    /// The text for `reading`: regenerated only when the truncated reading
    /// differs from the stored integer, which is the rounded reading.
    pub fn text(&mut self, reading: f32) -> String {
        if self.text.is_none() || super::math::trunc_i32(reading) != self.value {
            self.value = super::math::round_i32(reading);
            self.text = Some(self.value.to_string());
        }
        self.text.clone().unwrap_or_default()
    }
}

/// Battery and supercapacitor state (§6).
#[derive(Debug, Clone, PartialEq)]
pub struct Battery {
    /// Maximum output at ≥ 10 % charge (kW).
    pub max_output: f32,
    capacity: f32,
    /// The item's talent stat (1 = none).
    pub talent_capacity: f32,
    charge: f32,
    max_recharge_speed: f32,
    recharge_speed: f32,
    /// Draw = (rate ÷ max)² × max.
    pub exponential: bool,
    efficiency: f32,
    /// Charge at the end of the last output resolution (§6.3).
    pub prev_charge: f32,
    /// Output of this tick (kW).
    pub current_output: f32,
    /// `disable_output` signal state.
    pub output_disabled: bool,
    /// Charge at the last network send (§6.5 step 1, tracked only).
    pub last_sent_charge: f32,
    /// Somebody set the recharge speed since the round began; bots without
    /// an order leave it alone then.
    pub tuned: bool,
}

impl Default for Battery {
    fn default() -> Self {
        // Matches original behaviour: battery defaults (§6.1, §14).
        Self {
            max_output: 10.0,
            capacity: 10.0,
            talent_capacity: 1.0,
            charge: 0.0,
            max_recharge_speed: 10.0,
            recharge_speed: 0.0,
            exponential: false,
            efficiency: 0.95,
            prev_charge: 0.0,
            current_output: 0.0,
            output_disabled: false,
            last_sent_charge: 0.0,
            tuned: false,
        }
    }
}

impl Battery {
    /// Capacity × talent multiplier.
    pub fn effective_capacity(&self) -> f32 {
        self.capacity * self.talent_capacity
    }

    /// Stored energy (kW·min).
    pub fn charge(&self) -> f32 {
        self.charge
    }

    /// Selected charging draw (kW).
    pub fn recharge_speed(&self) -> f32 {
        self.recharge_speed
    }

    /// Maximum charging draw (kW).
    pub fn max_recharge_speed(&self) -> f32 {
        self.max_recharge_speed
    }

    /// Capacity setter: at least 1.
    pub fn set_capacity(&mut self, v: f32) {
        self.capacity = nmax(v, 1.0);
    }

    /// Charge setter: clamped to [0, effective capacity]; NaN/∞ ignored.
    pub fn set_charge(&mut self, v: f32) {
        if v.is_finite() {
            self.charge = nclamp(v, 0.0, self.effective_capacity());
        }
    }

    /// Max recharge speed setter: at least 1.
    pub fn set_max_recharge_speed(&mut self, v: f32) {
        self.max_recharge_speed = nmax(v, 1.0);
    }

    /// Recharge speed setter: clamped, then rounded to the nearest multiple
    /// of max(10 % of max, 1) (half to even); NaN/∞ ignored.
    pub fn set_recharge_speed(&mut self, v: f32) {
        if !v.is_finite() {
            return;
        }
        let v = nclamp(v, 0.0, self.max_recharge_speed);
        let step = nmax(self.max_recharge_speed * 0.1, 1.0);
        self.recharge_speed = (v / step).round_ties_even() * step;
        self.tuned = true;
    }

    /// Efficiency setter: [0, 1].
    pub fn set_efficiency(&mut self, v: f32) {
        self.efficiency = nclamp(v, 0.0, 1.0);
    }

    /// Fraction of drawn energy stored.
    pub fn efficiency(&self) -> f32 {
        self.efficiency
    }

    /// Charging draw for the power-in (§6.2).
    fn draw(&mut self, condition: f32) -> f32 {
        let cap = self.effective_capacity();
        if self.charge >= cap {
            self.charge = cap;
            return 0.0;
        }
        if condition <= 0.0 {
            return 0.0;
        }
        let mut target = if self.exponential {
            let r = self.recharge_speed / self.max_recharge_speed;
            r * r * self.max_recharge_speed
        } else {
            self.recharge_speed
        };
        let missing = cap - self.charge;
        if missing < 1.0 {
            target *= missing;
        }
        nclamp(target, 0.0, self.max_recharge_speed)
    }

    /// Maximum output from the previous charge (§6.3).
    fn output_limit(&self) -> f32 {
        let r = self.prev_charge / self.effective_capacity();
        let max = if r < 0.1 {
            nmax(r * 10.0, 0.0) * self.max_output
        } else {
            self.max_output
        };
        nmin(max, self.prev_charge * 60.0 / CONST_STEP)
    }

    /// The power the battery could give at once to a directly wired device
    /// (§5.4).
    pub fn direct_output(&self) -> f32 {
        nmin(self.charge * 3600.0, self.max_output / 60.0)
    }
}

/// Junction-box-like state shared by power transfer, relays and
/// distributors (§7).
#[derive(Debug, Clone, PartialEq)]
pub struct Transfer {
    /// Overvoltage can damage it.
    pub can_be_overloaded: bool,
    /// Voltage above which it is overloaded.
    pub overload_voltage: f32,
    /// Fire chance when it breaks from overvoltage.
    pub fire_probability: f32,
    /// Externally set extra load (kW, §7.2).
    pub extra_load: f32,
    /// Game time of the last extra-load set.
    pub extra_load_set: Option<f64>,
    /// Stored consumption of its power-outs (§4.3).
    pub transfer_load: f32,
    /// Currently overloaded.
    pub overload: bool,
    /// Overload damage cooldown (s).
    pub cooldown: f32,
    /// Remembered broken state (§7.4).
    pub was_broken: bool,
    /// `power_value_out` text cache (junction boxes).
    pub power_signal: SignalCache,
    /// `load_value_out` text cache (junction boxes).
    pub load_signal: SignalCache,
}

impl Default for Transfer {
    fn default() -> Self {
        // Matches original behaviour: power transfer defaults (§7.1).
        Self {
            can_be_overloaded: true,
            overload_voltage: 2.0,
            fire_probability: 0.15,
            extra_load: 0.0,
            extra_load_set: None,
            transfer_load: 0.0,
            overload: false,
            cooldown: 0.0,
            was_broken: false,
            power_signal: SignalCache::default(),
            load_signal: SignalCache::default(),
        }
    }
}

/// A pending one-sided relay buffer update (§8.4).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pending {
    voltage: f32,
    diff: f32,
}

/// Relay state (§8.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Relay {
    max_power: f32,
    k1: f32,
    k2: f32,
    /// On (forwards power and signals).
    pub is_on: bool,
    /// Internal load buffer (kW).
    pub buffer: f32,
    /// Input voltage of the last completed tick.
    pub prev_voltage: f32,
    prev_internal_load: f32,
    prev_external_load: f32,
    pending: Option<Pending>,
}

impl Default for Relay {
    fn default() -> Self {
        let mut r = Self {
            max_power: 0.0,
            k1: 0.0,
            k2: 0.0,
            is_on: true,
            buffer: 0.0,
            prev_voltage: 0.0,
            prev_internal_load: 0.0,
            prev_external_load: 0.0,
            pending: None,
        };
        // Matches original behaviour: relay max power 1000 (§14).
        r.set_max_power(1000.0);
        r
    }
}

impl Relay {
    /// Maximum power through the relay (kW).
    pub fn max_power(&self) -> f32 {
        self.max_power
    }

    /// Max power setter: ≥ 0; resets the buffer to 2 × max power and
    /// precomputes the draw curve constants.
    pub fn set_max_power(&mut self, v: f32) {
        let m = nmax(v, 0.0);
        self.max_power = m;
        self.buffer = 2.0 * m;
        self.k1 = 1.0 / (3.0 * m);
        self.k2 = 8.0 * m / 3.0;
    }

    /// Input draw before extra load (§8.2).
    fn draw(&mut self) -> f32 {
        let (m, b) = (self.max_power, self.buffer);
        if b <= m {
            return m;
        }
        let raw = xclamp(b * b * self.k1 - 2.0 * b + self.k2, 0.001, m);
        let draw = xclamp((raw + self.prev_internal_load * 0.1) / 1.1, 0.001, m);
        self.prev_internal_load = draw;
        draw
    }
}

/// One output group of a power distributor (§9).
#[derive(Debug, Clone, PartialEq)]
pub struct PowerGroup {
    /// Saved name (`None` = the default "group N" text).
    pub name: Option<String>,
    ratio: f32,
    /// Output grid load seen in the last output computation.
    pub load: f32,
}

impl Default for PowerGroup {
    fn default() -> Self {
        Self {
            name: None,
            ratio: 1.0,
            load: 0.0,
        }
    }
}

impl PowerGroup {
    /// Supply ratio 0…1.
    pub fn ratio(&self) -> f32 {
        self.ratio
    }

    /// Ratio setter: [0, 1], rounded to steps of 0.05.
    pub fn set_ratio(&mut self, v: f32) {
        if v.is_nan() {
            return;
        }
        let v = nclamp(v, 0.0, 1.0);
        self.ratio = (v / 0.05).round_ties_even() * 0.05;
    }
}

/// Power distributor state (§9).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Distributor {
    /// One group per power-out, in power-out order.
    pub groups: Vec<PowerGroup>,
}

/// The power side of a reactor (§10). The temperature, fuel and control
/// model is a later spec; its outputs are plain fields here.
#[derive(Debug, Clone, PartialEq)]
pub struct Reactor {
    /// `MaxPowerOutput` (kW).
    pub max_power_output: f32,
    /// `PowerOn`.
    pub power_on: bool,
    /// Temperature 0…100.
    pub temperature: f32,
    /// Turbine output 0…100.
    pub turbine_output: f32,
    /// Optimal turbine range (open interval), from the reactor model.
    pub optimal_turbine: (f32, f32),
    /// Optimal temperature range (open interval), from the reactor model.
    pub optimal_temperature: (f32, f32),
    /// Demand share the reactor follows (`Load`).
    pub load: f32,
    /// The least and the most it gives, when that does not depend on
    /// temperature and turbine (a singularity).
    pub generated: Option<[f32; 2]>,
    /// Minimum of the last computed range.
    pub min_output: f32,
    /// Maximum of the last computed range.
    pub max_output: f32,
}

impl Default for Reactor {
    fn default() -> Self {
        Self {
            // Matches original behaviour: default max output 10 000 (§14).
            max_power_output: 10_000.0,
            power_on: false,
            temperature: 0.0,
            turbine_output: 0.0,
            optimal_turbine: (0.0, 0.0),
            optimal_temperature: (0.0, 0.0),
            load: 0.0,
            generated: None,
            min_output: 0.0,
            max_output: 0.0,
        }
    }
}

impl Reactor {
    /// Max power output with the talent factor the reactor put in.
    pub fn max_power(&self) -> f32 {
        self.max_power_output
    }

    fn range(&mut self) -> Range3 {
        let p = self.max_power();
        if let Some([min, max]) = self.generated {
            (self.min_output, self.max_output) = (min, max);
            return [min, max, p];
        }
        let (t, temp) = (self.turbine_output, self.temperature);
        let inside = |(lo, hi): (f32, f32), x: f32| x > lo && x < hi;
        let tolerance = if inside(self.optimal_turbine, t) && inside(self.optimal_temperature, temp)
        {
            3.0
        } else {
            1.0
        };
        let f = nmin(temp / 50.0, 1.0);
        let min = p * nclamp(nmin((t - tolerance) / 100.0, f), 0.0, 1.0);
        let max = p * nmin((t + tolerance) / 100.0, f);
        self.min_output = min;
        self.max_output = max;
        [min, max, if self.power_on { p } else { max }]
    }

    /// Output given the power so far, the group range and the load; also
    /// stores the load share (§10.2).
    fn output(&mut self, power: f32, group: Range3, load: f32) -> f32 {
        let p = self.max_power();
        let left = xmax(load - power, 0.0);
        let expected = xclamp(left, group[0], group[1]);
        let mut ratio = xmax((left - group[0]) / (group[1] - group[0]), 0.0);
        if ratio.is_infinite() {
            ratio = 0.0;
        }
        let (lo, hi) = (self.min_output, self.max_output);
        let output = xclamp(ratio * (hi - lo) + lo, lo, hi);
        let mut share = left;
        if p != group[2] {
            let ideal = p / group[2] * left;
            let adjust = xclamp(
                (ratio - 0.5) * 25.0 + ideal - (self.turbine_output / 100.0 * p),
                -p / 100.0,
                p / 100.0,
            );
            share = xclamp(left - (expected - output) + adjust, 0.0, left);
        }
        if share.is_sign_negative() {
            share = 0.0;
        }
        self.load = share;
        output
    }
}

/// Subtype state of a powered component.
#[derive(Debug, Clone, PartialEq)]
pub enum Role {
    /// A consumer with the generic rules.
    Consumer(ConsumerKind),
    /// A battery.
    Battery(Battery),
    /// A junction box or docking-port power.
    Transfer(Transfer),
    /// A relay.
    Relay(Transfer, Relay),
    /// A power distributor.
    Distributor(Transfer, Distributor),
    /// A reactor.
    Reactor(Reactor),
}

impl Role {
    fn new(kind: PoweredKind) -> Self {
        match kind {
            PoweredKind::Consumer(c) => Self::Consumer(c),
            PoweredKind::Battery => Self::Battery(Battery::default()),
            PoweredKind::Transfer => Self::Transfer(Transfer::default()),
            PoweredKind::Relay => Self::Relay(Transfer::default(), Relay::default()),
            PoweredKind::Distributor => {
                Self::Distributor(Transfer::default(), Distributor::default())
            }
            PoweredKind::Reactor => Self::Reactor(Reactor::default()),
        }
    }

    /// The kind without state.
    pub fn kind(&self) -> PoweredKind {
        match self {
            Self::Consumer(c) => PoweredKind::Consumer(*c),
            Self::Battery(_) => PoweredKind::Battery,
            Self::Transfer(_) => PoweredKind::Transfer,
            Self::Relay(..) => PoweredKind::Relay,
            Self::Distributor(..) => PoweredKind::Distributor,
            Self::Reactor(_) => PoweredKind::Reactor,
        }
    }

    /// The junction-box-like state, if any.
    pub fn transfer(&self) -> Option<&Transfer> {
        match self {
            Self::Transfer(t) | Self::Relay(t, _) | Self::Distributor(t, _) => Some(t),
            _ => None,
        }
    }

    /// The junction-box-like state, mutable.
    pub fn transfer_mut(&mut self) -> Option<&mut Transfer> {
        match self {
            Self::Transfer(t) | Self::Relay(t, _) | Self::Distributor(t, _) => Some(t),
            _ => None,
        }
    }
}

/// One powered component of an item (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Device {
    /// Index of the item in the power net.
    pub item: usize,
    /// Index of the component among the prefab's components.
    pub component: usize,
    /// Subtype state.
    pub role: Role,
    /// Maximum draw when active (kW).
    pub power_consumption: f32,
    min_voltage: f32,
    active: bool,
    /// Last computed draw (kW); negative = providing.
    pub curr_consumption: f32,
    voltage: f32,
    /// EMP hook (§11).
    pub vulnerable_to_emp: bool,
    /// Repair tinkering hook: voltage reads 1, input load 0 (§11).
    pub powered_by_tinkering: bool,
    /// Power-in connection (§2.3).
    pub power_in: Option<ConnId>,
    /// Power-out connections (§2.3).
    pub power_outs: Vec<ConnId>,
    /// Source priority of its outputs.
    pub priority: i32,
    /// OnActive effects applied in this tick's item update (hook for status
    /// effects, §5.2).
    pub on_active: bool,
    /// Inputs of the pump and oxygen generator draw rules, written by the
    /// machine systems before each solve (`pumps-vents-oxygen.md` §3.6,
    /// §5.4). Unused by other consumers.
    pub machine: MachineDraw,
}

/// Consumer state the pump and oxygen generator draw rules read
/// (`pumps-vents-oxygen.md` §3.6, §5.4). The machine systems own the
/// authoritative values and copy them here before each solve.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MachineDraw {
    /// Pump flow percentage (−100 … 100; a `set_speed` signal may leave a
    /// fraction or NaN).
    pub flow_percentage: f32,
    /// Pump `Disabled`.
    pub disabled: bool,
    /// The item's repair threshold in percent (`Repairable`
    /// `RepairThreshold`); below it the draw is multiplied by
    /// lerp(1.5, 1, condition ratio) (`power.md` §11).
    pub repair_threshold: Option<f32>,
    /// Draw factor of engines ((|f*| ÷ 100)^1.5), sonars (1 active, 0.1
    /// passive) and transducers (by their sonar's mode), written by
    /// `machines::devices` before each solve (`engine-steering.md` §3,
    /// `sonar.md` §3, §5.1).
    pub ratio: f32,
}

impl Device {
    /// A component with the declared defaults of its kind.
    pub fn new(item: usize, component: usize, kind: PoweredKind) -> Self {
        let priority = match kind {
            PoweredKind::Reactor => PRIORITY_REACTOR,
            PoweredKind::Relay | PoweredKind::Distributor => PRIORITY_RELAY,
            PoweredKind::Battery => PRIORITY_BATTERY,
            _ => 0,
        };
        Self {
            item,
            component,
            role: Role::new(kind),
            power_consumption: 0.0,
            min_voltage: DEFAULT_MIN_VOLTAGE,
            active: false,
            curr_consumption: 0.0,
            voltage: 0.0,
            vulnerable_to_emp: true,
            powered_by_tinkering: false,
            power_in: None,
            power_outs: Vec::new(),
            priority,
            on_active: false,
            machine: MachineDraw::default(),
        }
    }

    /// The kind.
    pub fn kind(&self) -> PoweredKind {
        self.role.kind()
    }

    /// Junction-box-like.
    pub fn is_transfer(&self) -> bool {
        self.kind().is_transfer()
    }

    /// Active (inactive devices draw nothing).
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The battery, if it is one.
    pub fn battery(&self) -> Option<&Battery> {
        match &self.role {
            Role::Battery(b) => Some(b),
            _ => None,
        }
    }

    /// The same to change it.
    pub fn battery_mut(&mut self) -> Option<&mut Battery> {
        match &mut self.role {
            Role::Battery(b) => Some(b),
            _ => None,
        }
    }

    /// Sets active; inactive also zeroes the current consumption.
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
        if !active {
            self.curr_consumption = 0.0;
        }
    }

    /// Min voltage as read: 0 when the power consumption is ≤ 0.
    pub fn min_voltage(&self) -> f32 {
        if self.power_consumption <= 0.0 {
            0.0
        } else {
            self.min_voltage
        }
    }

    /// The stored min voltage.
    pub fn stored_min_voltage(&self) -> f32 {
        self.min_voltage
    }

    /// The stored fallback voltage (§4.2 rule 5).
    pub fn stored_voltage(&self) -> f32 {
        self.voltage
    }

    /// Voltage setter: max(0, value).
    pub fn set_voltage(&mut self, v: f32) {
        self.voltage = nmax(0.0, v);
    }

    /// Construction-time defaults that subtypes set after reading the
    /// prefab element (§2.2 "active", §6.3 previous charge).
    pub fn finish_construction(&mut self) {
        match &mut self.role {
            Role::Battery(b) => {
                self.active = true;
                b.prev_charge = b.charge;
            }
            Role::Transfer(_) | Role::Relay(..) | Role::Distributor(..) | Role::Reactor(_) => {
                self.active = true;
            }
            // pumps-vents-oxygen.md §5.1: made active at construction.
            Role::Consumer(ConsumerKind::OxygenGenerator) => self.active = true,
            // engine-steering.md §2, §7, sonar.md §2.1, §5.1: active from
            // construction.
            Role::Consumer(
                ConsumerKind::Engine
                | ConsumerKind::Steering
                | ConsumerKind::Sonar
                | ConsumerKind::SonarTransducer,
            ) => self.active = true,
            // status-monitor.md §2.2: active from construction.
            Role::Consumer(ConsumerKind::MiniMap) => self.active = true,
            Role::Consumer(_) => {}
        }
    }

    /// Applies one saved attribute (name matched case-insensitively, value
    /// read as a `[Serialize]` property); unknown names are ignored.
    pub fn apply_attribute(&mut self, name: &str, value: &str) {
        let name = name.to_ascii_lowercase();
        let f = || parse_serialized_f32(value);
        let b = || abyssal_xml::values::parse_serialized_bool(value);
        match name.as_str() {
            "powerconsumption" => {
                if let Some(v) = f() {
                    self.power_consumption = v;
                }
                return;
            }
            "minvoltage" => {
                if let Some(v) = f() {
                    self.min_voltage = v;
                }
                return;
            }
            "isactive" => {
                self.set_active(b());
                return;
            }
            "currpowerconsumption" => {
                if let Some(v) = f() {
                    self.curr_consumption = v;
                }
                return;
            }
            "voltage" => {
                if let Some(v) = f() {
                    self.set_voltage(v);
                }
                return;
            }
            "vulnerabletoemp" => {
                self.vulnerable_to_emp = b();
                return;
            }
            _ => {}
        }
        match &mut self.role {
            // pumps-vents-oxygen.md §3.1: a pump's `IsOn` is the same field
            // as `IsActive`.
            Role::Consumer(ConsumerKind::Light | ConsumerKind::Pump) if name == "ison" => {
                let on = b();
                self.set_active(on);
            }
            Role::Consumer(_) => {}
            Role::Battery(bat) => match name.as_str() {
                "maxoutput" => {
                    if let Some(v) = f() {
                        bat.max_output = v;
                    }
                }
                "capacity" => {
                    if let Some(v) = f() {
                        bat.set_capacity(v);
                    }
                }
                "charge" => {
                    if let Some(v) = f() {
                        bat.set_charge(v);
                    }
                }
                "maxrechargespeed" => {
                    if let Some(v) = f() {
                        bat.set_max_recharge_speed(v);
                    }
                }
                "rechargespeed" => {
                    if let Some(v) = f() {
                        bat.set_recharge_speed(v);
                        bat.tuned = false;
                    }
                }
                "exponentialrechargespeed" => bat.exponential = b(),
                "efficiency" => {
                    if let Some(v) = f() {
                        bat.set_efficiency(v);
                    }
                }
                _ => {}
            },
            Role::Transfer(t) => apply_transfer(t, &name, value),
            Role::Relay(t, r) => match name.as_str() {
                "maxpower" => {
                    if let Some(v) = f() {
                        r.set_max_power(v);
                    }
                }
                "ison" => {
                    r.is_on = b();
                    if !r.is_on {
                        self.curr_consumption = 0.0;
                    }
                }
                _ => apply_transfer(t, &name, value),
            },
            Role::Distributor(t, _) => apply_transfer(t, &name, value),
            Role::Reactor(r) => match name.as_str() {
                "maxpoweroutput" => {
                    if let Some(v) = f() {
                        r.max_power_output = v;
                    }
                }
                "poweron" => r.power_on = b(),
                "load" => {
                    if let Some(v) = f() {
                        r.load = v;
                    }
                }
                "temperature" => {
                    if let Some(v) = f() {
                        r.temperature = nclamp(v, 0.0, 100.0);
                    }
                }
                "turbineoutput" => {
                    if let Some(v) = f() {
                        r.turbine_output = nclamp(v, 0.0, 100.0);
                    }
                }
                _ => {}
            },
        }
    }

    /// The voltage the device sees (§4.2).
    pub fn voltage(&self, view: &View<'_>) -> f32 {
        if self.powered_by_tinkering {
            return 1.0;
        }
        if let Some(pin) = self.power_in {
            if let Some(g) = view.grid(pin) {
                return g.voltage;
            }
        } else {
            // Matches original behaviour: the mean is summed in f64
            // (`power.md` §4.2).
            let mut sum = 0.0f64;
            let mut n = 0u32;
            for &o in &self.power_outs {
                if let Some(g) = view.grid(o) {
                    sum += f64::from(g.voltage);
                    n += 1;
                }
            }
            if n > 0 {
                return (sum / f64::from(n)) as f32;
            }
        }
        if self.is_transfer() && view.condition(self.item) <= 0.0 {
            return 0.0;
        }
        if self.power_consumption <= 0.0 {
            1.0
        } else {
            self.voltage
        }
    }

    /// Has power: voltage ≥ min voltage (§5.2).
    pub fn has_power(&self, view: &View<'_>) -> bool {
        self.voltage(view) >= self.min_voltage()
    }

    /// Relative voltage 0…1 (§5.2).
    pub fn relative_voltage(&self, view: &View<'_>) -> f32 {
        if self.min_voltage <= 0.0 {
            1.0
        } else {
            nclamp(self.voltage(view) / self.min_voltage, 0.0, 1.0)
        }
    }

    fn is_out(&self, conn: ConnId) -> bool {
        self.power_outs.contains(&conn)
    }

    /// Relay "can output" (§8.3).
    fn relay_can_output(&self, relay: &Relay, view: &View<'_>) -> bool {
        let (Some(pin), Some(&pout)) = (self.power_in, self.power_outs.first()) else {
            return false;
        };
        let (gi, go) = (view.grid_idx(pin), view.grid_idx(pout));
        relay.is_on && gi.is_some() && go.is_some() && relay.buffer > 0.0 && gi != go
    }

    /// Current consumption for `conn` (§4.3, §5.1 and the subtype rules).
    pub fn consumption(&mut self, conn: ConnId, view: &View<'_>) -> f32 {
        let is_in = self.power_in == Some(conn);
        let is_out = self.is_out(conn);
        let has_any = self.power_in.is_some() || !self.power_outs.is_empty();
        let pc = self.power_consumption;
        match &mut self.role {
            // pumps-vents-oxygen.md §3.6: ∝ |flow %|, 0 while disabled. The
            // rule stores its own result, so a NaN draw (§3.5) stays as the
            // current consumption even though the classification then takes
            // the source branch and does not store it.
            Role::Consumer(ConsumerKind::Pump) => {
                if is_in && self.active && !self.machine.disabled {
                    let draw = pc * self.machine.flow_percentage.abs() / 100.0;
                    let draw = draw
                        * self.machine.repair_factor(
                            view.condition_ratio(self.item),
                            view.default_condition_percent(self.item),
                        );
                    self.curr_consumption = draw;
                    draw
                } else {
                    0.0
                }
            }
            // pumps-vents-oxygen.md §5.4: constant while active.
            Role::Consumer(ConsumerKind::OxygenGenerator) => {
                if is_in && self.active {
                    pc * self.machine.repair_factor(
                        view.condition_ratio(self.item),
                        view.default_condition_percent(self.item),
                    )
                } else {
                    0.0
                }
            }
            // engine-steering.md §3: ∝ (|f*| / 100)^1.5 with the repair
            // factor.
            Role::Consumer(ConsumerKind::Engine) => {
                if is_in && self.active {
                    self.machine.ratio
                        * pc
                        * self.machine.repair_factor(
                            view.condition_ratio(self.item),
                            view.default_condition_percent(self.item),
                        )
                } else {
                    0.0
                }
            }
            // status-monitor.md §3.1: × lerp(1.5, 1, condition ratio) at any
            // condition.
            Role::Consumer(ConsumerKind::MiniMap) => {
                if has_any && is_in && self.active {
                    pc * super::math::lerp(1.5, 1.0, view.condition_ratio(self.item))
                } else {
                    0.0
                }
            }
            // fabricators.md §3.14: constant while active, with the repair
            // factor (the deconstructor takes the generic rule).
            Role::Consumer(ConsumerKind::Fabricator) => {
                if has_any && is_in && self.active {
                    pc * self.machine.repair_factor(
                        view.condition_ratio(self.item),
                        view.default_condition_percent(self.item),
                    )
                } else {
                    0.0
                }
            }
            // turrets.md §10.1: a turret never loads the grid (each shot
            // takes energy from directly wired batteries).
            Role::Consumer(ConsumerKind::Turret) => 0.0,
            // misc-item-components.md §2.6: a discharger never loads the
            // grid either (each discharge takes energy from directly wired
            // batteries).
            Role::Consumer(ConsumerKind::ElectricalDischarger) => 0.0,
            // sonar.md §3, §5.1: mode factor, no repair adjustment.
            Role::Consumer(ConsumerKind::Sonar | ConsumerKind::SonarTransducer) => {
                if is_in && self.active {
                    pc * self.machine.ratio
                } else {
                    0.0
                }
            }
            Role::Consumer(_) => {
                if has_any && is_in && self.active {
                    pc
                } else {
                    0.0
                }
            }
            Role::Transfer(t) => {
                if has_any {
                    pc + t.extra_load
                } else {
                    0.0
                }
            }
            Role::Battery(b) => {
                if is_in {
                    b.draw(view.condition(self.item))
                } else if is_out {
                    b.current_output = 0.0;
                    if b.charge > 0.0 { -1.0 } else { 0.0 }
                } else {
                    0.0
                }
            }
            Role::Relay(t, r) => {
                if t.was_broken {
                    0.0
                } else if is_in {
                    r.draw() + t.extra_load
                } else if is_out {
                    -1.0
                } else {
                    0.0
                }
            }
            Role::Distributor(t, d) => {
                if is_in {
                    if t.was_broken {
                        return 0.0;
                    }
                    let gin = view.grid_idx(conn);
                    let mut sum = 0.0f32;
                    for (group, &o) in d.groups.iter().zip(&self.power_outs) {
                        if view.grid_idx(o) != gin {
                            sum += group.load * group.ratio;
                        }
                    }
                    sum + t.extra_load
                } else if is_out {
                    -1.0
                } else {
                    0.0
                }
            }
            Role::Reactor(_) => {
                let c = view.conn(conn);
                if c.is_some_and(|c| c.is_output && c.is_power) {
                    -1.0
                } else {
                    0.0
                }
            }
        }
    }

    /// Output range for `conn` given the grid load (§4.5).
    pub fn range(&mut self, conn: ConnId, load: f32, view: &View<'_>) -> Range3 {
        if !self.is_out(conn) {
            return [0.0; 3];
        }
        let can_output = match &self.role {
            Role::Relay(_, r) => self.relay_can_output(r, view),
            _ => false,
        };
        match &mut self.role {
            Role::Battery(b) if !b.output_disabled => [0.0, b.output_limit(), 0.0],
            Role::Relay(_, r) if can_output => {
                let m = r.max_power;
                let bp = nmin(r.buffer, m);
                let mut limit = nmin(m, load) * r.prev_voltage;
                if r.prev_voltage < 1.0 {
                    limit *= r.prev_voltage;
                }
                [0.0, nmin(limit, bp), 0.0]
            }
            Role::Reactor(r) => r.range(),
            _ => [0.0; 3],
        }
    }

    /// Output for `conn` given the power so far, the group range and the
    /// grid load (§4.5 and the subtype rules).
    pub fn output(
        &mut self,
        conn: ConnId,
        power: f32,
        group: Range3,
        load: f32,
        view: &View<'_>,
    ) -> f32 {
        let is_out = self.is_out(conn);
        let relay_can_output = match &self.role {
            Role::Relay(_, r) => self.relay_can_output(r, view),
            _ => false,
        };
        let distributor_voltage = match &self.role {
            Role::Distributor(..) => self.voltage(view),
            _ => 0.0,
        };
        let pin_grid = self.power_in.and_then(|p| view.grid_idx(p));
        let out_index = self.power_outs.iter().position(|&o| o == conn);
        let pc = self.power_consumption;
        match &mut self.role {
            Role::Consumer(_) => {
                if is_out {
                    nmax(-self.curr_consumption, 0.0)
                } else {
                    0.0
                }
            }
            Role::Transfer(t) => {
                if is_out {
                    nmax(-(pc + t.extra_load), 0.0)
                } else {
                    0.0
                }
            }
            Role::Battery(b) => {
                if b.output_disabled || !is_out || group[1] <= 0.0 {
                    return 0.0;
                }
                b.current_output = xclamp((load - power) / group[1], 0.0, 1.0) * b.output_limit();
                b.current_output
            }
            Role::Relay(t, r) => {
                if !is_out {
                    return 0.0;
                }
                if !relay_can_output {
                    t.transfer_load = 0.0;
                    return 0.0;
                }
                let m = r.max_power;
                let bp = nmin(r.buffer, m);
                let limit = nmin(m, load) * r.prev_voltage;
                let max_out = nmin(limit, bp);
                if max_out < 0.0 {
                    t.transfer_load = 0.0;
                    return 0.0;
                }
                r.prev_external_load = load;
                t.transfer_load = xclamp(
                    (load * r.prev_voltage - power) / xmax(group[1], 1e-20) * -max_out,
                    -max_out,
                    0.0,
                );
                -t.transfer_load
            }
            Role::Distributor(t, d) => {
                let Some(i) = out_index else {
                    return 0.0;
                };
                let Some(group) = d.groups.get_mut(i) else {
                    return 0.0;
                };
                group.load = load;
                if t.was_broken || pin_grid.is_none() || view.grid_idx(conn) == pin_grid {
                    return 0.0;
                }
                nmax(group.load * group.ratio * distributor_voltage, 0.0)
            }
            Role::Reactor(r) => {
                if !is_out {
                    return 0.0;
                }
                let out = r.output(power, group, load);
                self.curr_consumption = -out;
                out
            }
        }
    }

    /// Stores the consumption of a power-out (§4.3 step 3, §4.4).
    pub fn store_out_consumption(&mut self, c: f32) {
        match &mut self.role {
            Role::Battery(_) => {}
            Role::Transfer(t) | Role::Relay(t, _) | Role::Distributor(t, _) => t.transfer_load = c,
            _ => self.curr_consumption = c,
        }
    }

    /// "This connection's grid is resolved" (§4.7).
    pub fn resolved(&mut self, conn: ConnId, view: &View<'_>) {
        let is_in = self.power_in == Some(conn);
        let is_out = self.is_out(conn);
        if !is_in && !is_out {
            return;
        }
        let voltage = self.voltage(view);
        let relay_can_output = match &self.role {
            Role::Relay(_, r) => self.relay_can_output(r, view),
            _ => false,
        };
        let curr = self.curr_consumption;
        match &mut self.role {
            Role::Battery(b) => {
                if is_in {
                    let added = curr * voltage / 60.0 * CONST_STEP * b.efficiency;
                    b.set_charge(b.charge + added);
                }
                if is_out {
                    let cap = b.effective_capacity();
                    b.set_charge(nclamp(
                        b.charge - b.current_output / 60.0 * CONST_STEP,
                        0.0,
                        cap,
                    ));
                    b.prev_charge = b.charge;
                }
            }
            Role::Relay(t, r) => {
                let m = r.max_power;
                let (add, side_voltage) = if is_in {
                    let net = curr - t.extra_load;
                    let mut add = voltage * net;
                    if voltage > 1.0 {
                        add = r.prev_voltage * net;
                    }
                    (nmin(add, m), voltage)
                } else {
                    (t.transfer_load, -1.0)
                };
                match r.pending.take() {
                    None => {
                        r.pending = Some(Pending {
                            voltage: side_voltage,
                            diff: add,
                        });
                    }
                    Some(p) => {
                        let mut v = if is_in { side_voltage } else { p.voltage };
                        let mut limit = 2.0 * m;
                        if relay_can_output && voltage > 2.0 {
                            limit = nmin(
                                limit,
                                3.0 * m - ((3.0 * r.prev_external_load + m) * m).sqrt(),
                            );
                        }
                        r.buffer = nclamp(r.buffer + p.diff + add, 0.0, limit);
                        if v > 1.0 {
                            v = nmax(v - 0.0005, 1.0);
                        }
                        r.prev_voltage = v;
                    }
                }
            }
            _ => {}
        }
    }

    /// Grid membership of the power-in, for tests and extraction.
    pub fn power_in_grid(&self, view: &View<'_>) -> Option<GridIdx> {
        self.power_in.and_then(|p| view.grid_idx(p))
    }
}

impl MachineDraw {
    /// The repair adjustment (`power.md` §5.1): lerp(1.5, 1, condition ÷
    /// max) while the percentage of the default max condition (`percent`,
    /// `repair.md` §2) is below the repair threshold, else 1.
    pub fn repair_factor(&self, ratio: f32, percent: f32) -> f32 {
        match self.repair_threshold {
            Some(t) if percent < t => super::math::lerp(1.5, 1.0, ratio),
            _ => 1.0,
        }
    }
}

fn apply_transfer(t: &mut Transfer, name: &str, value: &str) {
    match name {
        "canbeoverloaded" => {
            t.can_be_overloaded = abyssal_xml::values::parse_serialized_bool(value)
        }
        "overloadvoltage" => {
            if let Some(v) = parse_serialized_f32(value) {
                t.overload_voltage = v;
            }
        }
        "fireprobability" => {
            if let Some(v) = parse_serialized_f32(value) {
                t.fire_probability = v;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `repair.md` §2: the threshold test uses the percentage of the
    /// default max (M ÷ m): m 1.2, M 120, c 90 → 90 % ≥ 80 → factor 1.
    #[test]
    fn repair_factor_uses_the_default_max_percentage() {
        let m = MachineDraw {
            repair_threshold: Some(80.0),
            ..MachineDraw::default()
        };
        let (c, max, mult) = (90.0f32, 120.0f32, 1.2f32);
        assert_eq!(m.repair_factor(c / max, c / (max / mult) * 100.0), 1.0);
        // Below the threshold of the default max: lerp(1.5, 1, c ÷ M).
        let c = 60.0f32;
        let f = m.repair_factor(c / max, c / (max / mult) * 100.0);
        assert!((f - 1.25).abs() < 1e-6, "{f}");
    }

    #[test]
    fn recharge_speed_rounds_to_ten_percent_steps() {
        let mut b = Battery::default();
        b.set_max_recharge_speed(500.0);
        b.set_recharge_speed(260.0);
        assert_eq!(b.recharge_speed(), 250.0, "half to even: 5.2 steps → 5");
        b.set_recharge_speed(275.0);
        assert_eq!(b.recharge_speed(), 300.0);
        b.set_recharge_speed(f32::NAN);
        assert_eq!(b.recharge_speed(), 300.0);
        b.set_recharge_speed(9999.0);
        assert_eq!(b.recharge_speed(), 500.0);
        b.set_max_recharge_speed(0.0);
        assert_eq!(b.max_recharge_speed(), 1.0);
    }

    #[test]
    fn battery_output_limit_low_charge_zone() {
        let mut b = Battery {
            max_output: 60.0,
            ..Battery::default()
        };
        b.set_capacity(100.0);
        b.prev_charge = 5.0;
        assert_eq!(b.output_limit(), 30.0);
        b.prev_charge = 2.0;
        // 0.02 × 10 × 60 in single precision (the spec rounds to 12).
        assert_eq!(b.output_limit(), 11.999_999);
        b.prev_charge = 0.0;
        assert_eq!(b.output_limit(), 0.0);
    }

    #[test]
    fn relay_draw_curve() {
        let mut r = Relay::default();
        assert_eq!(r.buffer, 2000.0);
        assert_eq!(r.draw(), 0.001, "a full buffer draws the floor");
        r.buffer = 1000.0;
        assert_eq!(r.draw(), 1000.0);
        r.set_max_power(0.0);
        assert_eq!((r.buffer, r.draw()), (0.0, 0.0));
    }

    #[test]
    fn cold_reactor_outputs_nothing() {
        let mut r = Reactor {
            power_on: true,
            ..Reactor::default()
        };
        let range = r.range();
        assert_eq!(range, [0.0, 0.0, 10_000.0]);
        let out = r.output(0.0, range, 500.0);
        assert_eq!(out, 0.0);
        assert!(!r.load.is_nan());
    }

    #[test]
    fn junction_box_signal_hysteresis() {
        let mut c = SignalCache::default();
        assert_eq!(c.text(10.4), "10");
        assert_eq!(c.text(10.7), "10");
        assert_eq!(c.text(11.2), "11");
        assert_eq!(c.text(-3.0), "-3");
    }

    #[test]
    fn distributor_ratio_steps() {
        let mut g = PowerGroup::default();
        g.set_ratio(0.33);
        assert!((g.ratio() - 0.35).abs() < 1e-6);
        g.set_ratio(2.0);
        assert_eq!(g.ratio(), 1.0);
    }
}

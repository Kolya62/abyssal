// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The nuclear reactor model: saved state, fuel from the contained rods,
//! fission and turbine rates, heat and temperature, the correct turbine
//! output that follows the grid load, the skill-dependent ranges,
//! automatic and signal control, the boost, failure timers and meltdown.
//! Rules: `docs/specs/reactor.md` §2–§9, §12, §14; grid side
//! `docs/specs/power.md` §10.
//!
//! [`ReactorState`] is the authoritative model on the reactor item. The
//! grid reads turbine output, temperature, the optimal ranges, power on
//! and P from the reactor's powered component, which
//! [`super::devices`] refreshes from this state right before each solve;
//! the grid's answer (`Load`, current consumption) stays on the powered
//! component and is read back here.

use abyssal_content::prefabs::ItemPrefab;
use abyssal_xml::Element;
use abyssal_xml::values::{identifier_list, parse_serialized_bool};
use bevy_ecs::prelude::{Component, Entity};

use crate::EntityId;
use crate::sim::power::math::{lerp, nclamp, nmin, parse_serialized_f32};

// Matches original behaviour: reactor constants of reactor.md §16.
const BOOST_AMOUNT: f32 = 25.0;
const BOOST_ALLOWED: f32 = 0.9 * BOOST_AMOUNT;
const BOOST_DECAY: f32 = 1.0;
const SIGNAL_SPEED: f32 = 5.0;
const SIGNAL_HOLD: f64 = 1.0;
const CORRECT_TURBINE_STEP: f32 = 20.0;
const TEMPERATURE_SPEED: f32 = 10.0;
const AUTO_SPEED: f32 = 2.0;
/// Bots at least this good steer by hand (§11).
const MANUAL_SKILL: f32 = 0.5;
const RAPID_SPEED: f32 = 100.0;
const RAPID_WINDOW: f64 = 5.0;
const RAPID_STEP_TICKS: f32 = 10.0;
const FISSION_WINDOW: f32 = 5.0;
const BROKEN_TARGET_DECAY: f32 = 10.0;
const BROKEN_TEMPERATURE_DECAY: f32 = 1000.0;
// Matches original behaviour: the default "nearly equal" epsilon; with one
// side 0 the test is |P| < 1e-4 (reactor.md §4.2 step 3).
const NEAR_ZERO_POWER: f32 = 1e-4;

/// An open interval (low, high).
pub type Interval = (f32, f32);

fn mid((lo, hi): Interval) -> f32 {
    (lo + hi) / 2.0
}

fn lerp2(a: Interval, b: Interval, t: f32) -> Interval {
    (lerp(a.0, b.0, t), lerp(a.1, b.1, t))
}

/// Moves `value` towards `target` by at most `step` without overshooting.
pub(super) fn approach(value: f32, target: f32, step: f32) -> f32 {
    let diff = target - value;
    if diff.abs() <= step {
        target
    } else {
        value + step.copysign(diff)
    }
}

/// The optimal and allowed ranges (§5), recomputed in every update.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Ranges {
    /// Optimal turbine output.
    pub optimal_turbine: Interval,
    /// Allowed turbine output (HUD only).
    pub allowed_turbine: Interval,
    /// Optimal temperature.
    pub optimal_temperature: Interval,
    /// Allowed temperature.
    pub allowed_temperature: Interval,
    /// Optimal fission rate.
    pub optimal_fission: Interval,
    /// Allowed fission rate.
    pub allowed_fission: Interval,
}

impl Ranges {
    /// §5 for skill factor `s`, correct turbine output `c` and available
    /// fuel `af`.
    pub fn compute(s: f32, c: f32, af: f32) -> Self {
        let ot = lerp(2.5, 10.0, s);
        let at = lerp(5.0, 20.0, s);
        let mut optimal_fission = lerp2((30.0, af - 20.0), (20.0, af - 10.0), s);
        optimal_fission.0 = nmin(optimal_fission.0, optimal_fission.1 - 10.0);
        let mut allowed_fission = lerp2((20.0, af), (10.0, af), s);
        allowed_fission.0 = nmin(allowed_fission.0, allowed_fission.1 - 10.0);
        Self {
            optimal_turbine: (c - ot, c + ot),
            allowed_turbine: (c - at, c + at),
            optimal_temperature: lerp2((40.0, 60.0), (30.0, 70.0), s),
            allowed_temperature: lerp2((30.0, 70.0), (10.0, 90.0), s),
            optimal_fission,
            allowed_fission,
        }
    }
}

/// An item in the reactor's own inventory (§3).
#[derive(Debug, Clone, PartialEq)]
pub struct FuelItem {
    /// The contained item.
    pub entity: Entity,
    /// Its game id.
    pub id: EntityId,
    /// What its matching `Containable`'s OnContaining effect adds to the
    /// reactor's available fuel (`None` = no such effect).
    pub fuel: Option<f32>,
    /// The containable skips the item at condition ≤ 0 (`excludebroken`).
    pub exclude_broken: bool,
    /// Tagged `reactorfuel` (loses condition, counts in
    /// `fuel_percentage_left`).
    pub reactor_fuel: bool,
}

/// What a bot does at the reactor (§11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReactorJob {
    /// Keep it running.
    PowerUp,
    /// Turn it off.
    ShutDown,
    /// Make it melt down.
    BlowUp,
}

/// A signal target with the game time it arrived (§7.2).
#[derive(Debug, Clone, Copy, PartialEq)]
struct SignalTarget {
    value: f32,
    time: f64,
}

/// State of a `Reactor` component (§2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct ReactorState {
    /// Index of the reactor component among the prefab's components.
    pub component: usize,
    /// Index of the item's first `ItemContainer` (its own inventory).
    pub container: Option<usize>,
    /// `PowerOn`.
    pub power_on: bool,
    /// `AutoTemp`.
    pub auto_temp: bool,
    /// `LastUserWasPlayer` (saved).
    pub last_user_was_player: bool,
    /// The last user of this round is a player (not saved).
    player_operates: bool,
    /// The player's character who has last made it hotter, or switched it on (§10.2).
    pub blame: Option<EntityId>,
    /// It has been too hot for so long that somebody is to blame for it.
    pub overheats: bool,
    /// The bot at the controls (§11).
    ai_user: Option<Entity>,
    /// It is told to blow the reactor up.
    blowing_up: bool,
    max_power_output: f32,
    fuel_consumption_rate: f32,
    /// The item's talent stats: output and fuel consumption (1 = none).
    pub talents: [f32; 2],
    /// `AvailableFuel`: sum added by the container this tick (§3.1).
    pub available_fuel: f32,
    meltdown_delay: f32,
    fire_delay: f32,
    temperature: f32,
    fission_rate: f32,
    turbine_output: f32,
    /// `TargetFissionRate` (not clamped by its setter).
    pub target_fission_rate: f32,
    /// `TargetTurbineOutput` (not clamped by its setter).
    pub target_turbine_output: f32,
    /// `CorrectTurbineOutput` C.
    pub correct_turbine_output: f32,
    /// `ExplosionDamagesOtherSubs`.
    pub explosion_damages_other_subs: bool,
    /// Available fuel captured at the start of the update (A).
    pub previous_fuel: f32,
    /// Meltdown timer (s, not saved).
    pub meltdown_timer: f32,
    /// Fire timer (s, not saved).
    pub fire_timer: f32,
    boost: f32,
    signal_fission: Option<SignalTarget>,
    signal_turbine: Option<SignalTarget>,
    /// Degree of success of the last user, 0…1 (§2.3).
    pub skill: f32,
    /// The ranges of the last update.
    pub ranges: Ranges,
    /// Melted down this round.
    pub melted_down: bool,
    /// The item's own inventory in slot order (as of the last update).
    pub contents: Vec<FuelItem>,
    /// Fuel facts of every loaded item the containables accept or that is
    /// tagged `reactorfuel`, by game id.
    pub catalog: abyssal_core::collections::HashMap<EntityId, FuelItem>,
    /// Sum of the condition percentages of the contained `reactorfuel`
    /// items in the last update.
    pub fuel_left: f32,
    /// What it has besides when it lives off a singularity
    /// (`home-harbor/10-singularity.md` §1): the fission rate is its feeding
    /// rate, the turbine output 100 − its containment rate.
    pub singular: Option<Box<super::singular::Singular>>,
}

impl ReactorState {
    /// A reactor with the declared defaults (§2.1).
    pub fn new(component: usize) -> Self {
        Self {
            component,
            container: None,
            power_on: false,
            auto_temp: false,
            last_user_was_player: false,
            player_operates: false,
            blame: None,
            overheats: false,
            ai_user: None,
            blowing_up: false,
            // Matches original behaviour: declared defaults (§16).
            max_power_output: 10_000.0,
            fuel_consumption_rate: 0.2,
            talents: [1.0; 2],
            available_fuel: 0.0,
            meltdown_delay: 120.0,
            fire_delay: 30.0,
            temperature: 0.0,
            fission_rate: 0.0,
            turbine_output: 0.0,
            target_fission_rate: 0.0,
            target_turbine_output: 0.0,
            correct_turbine_output: 0.0,
            explosion_damages_other_subs: true,
            previous_fuel: 0.0,
            meltdown_timer: 0.0,
            fire_timer: 0.0,
            boost: 0.0,
            signal_fission: None,
            signal_turbine: None,
            skill: 0.0,
            ranges: Ranges::default(),
            melted_down: false,
            contents: Vec::new(),
            catalog: abyssal_core::collections::HashMap::default(),
            fuel_left: 0.0,
            singular: None,
        }
    }

    /// Builds the state from the prefab element and the saved element
    /// (attributes in element order through the setters), then the
    /// map-loaded step: A := available fuel and the ranges of the loaded
    /// state (assumption: the first update's auto control reads ranges, so
    /// they exist from load on).
    pub fn load(component: usize, prefab: &Element, saved: Option<&Element>) -> Self {
        let mut r = Self::new(component);
        if prefab.is("singularityreactor") {
            r.singular = Some(Box::new(super::singular::Singular::load(prefab, saved)));
            // Matches original behaviour: the defaults of its rates.
            r.turbine_output = 80.0;
            r.target_turbine_output = 100.0;
        }
        for el in std::iter::once(prefab).chain(saved) {
            for (name, value) in &el.attributes {
                r.apply_attribute(name, value);
            }
        }
        r.previous_fuel = r.available_fuel;
        r.ranges = Ranges::compute(r.skill, r.correct_turbine_output, r.available_fuel);
        r
    }

    /// Applies one attribute through its setter; unknown names are
    /// ignored (`Load` belongs to the powered component).
    pub fn apply_attribute(&mut self, name: &str, value: &str) {
        let f = || parse_serialized_f32(value);
        let b = || parse_serialized_bool(value);
        match name.to_ascii_lowercase().as_str() {
            "poweron" => self.power_on = b(),
            "autotemp" => self.auto_temp = b(),
            "lastuserwasplayer" => self.last_user_was_player = b(),
            "maxpoweroutput" => {
                if let Some(v) = f() {
                    self.set_max_power_output(v);
                }
            }
            "fuelconsumptionrate" => {
                if let Some(v) = f() {
                    self.set_fuel_consumption_rate(v);
                }
            }
            "availablefuel" => {
                if let Some(v) = f() {
                    self.available_fuel = v;
                }
            }
            "meltdowndelay" => {
                if let Some(v) = f() {
                    self.meltdown_delay = v.max(0.0);
                }
            }
            "firedelay" => {
                if let Some(v) = f() {
                    self.fire_delay = v.max(0.0);
                }
            }
            "temperature" => {
                if let Some(v) = f() {
                    self.set_temperature(v);
                }
            }
            "fissionrate" => {
                if let Some(v) = f() {
                    self.set_fission_rate(v);
                }
            }
            "turbineoutput" => {
                if let Some(v) = f() {
                    self.set_turbine_output(v);
                }
            }
            "targetfissionrate" => {
                if let Some(v) = f() {
                    self.target_fission_rate = v;
                }
            }
            "targetturbineoutput" => {
                if let Some(v) = f() {
                    self.target_turbine_output = v;
                }
            }
            "correctturbineoutput" => {
                if let Some(v) = f() {
                    self.correct_turbine_output = v;
                }
            }
            "explosiondamagesothersubs" => self.explosion_damages_other_subs = b(),
            "feedingrate" => {
                if let Some(v) = f() {
                    self.set_fission_rate(v);
                }
            }
            "targetfeedingrate" => {
                if let Some(v) = f().filter(|v| v.is_finite()) {
                    self.target_fission_rate = v.clamp(0.0, 100.0);
                }
            }
            "containmentrate" => {
                if let Some(v) = f() {
                    self.set_turbine_output(100.0 - v);
                }
            }
            "targetcontainmentrate" => {
                if let Some(v) = f() {
                    self.set_target_containment(v);
                }
            }
            // `TemperatureCritical`'s setter ignores the value.
            _ => {}
        }
    }

    /// `MaxPowerOutput`.
    pub fn max_power_output(&self) -> f32 {
        self.max_power_output
    }

    /// `MaxPowerOutput` setter (≥ 0).
    pub fn set_max_power_output(&mut self, v: f32) {
        self.max_power_output = v.max(0.0);
    }

    /// `FuelConsumptionRate`.
    pub fn fuel_consumption_rate(&self) -> f32 {
        self.fuel_consumption_rate
    }

    /// `FuelConsumptionRate` setter (≥ 0, invalid ignored).
    pub fn set_fuel_consumption_rate(&mut self, v: f32) {
        if v.is_finite() {
            self.fuel_consumption_rate = v.max(0.0);
        }
    }

    /// `MeltdownDelay`.
    pub fn meltdown_delay(&self) -> f32 {
        self.meltdown_delay
    }

    /// `FireDelay`.
    pub fn fire_delay(&self) -> f32 {
        self.fire_delay
    }

    /// Temperature T, 0…100.
    pub fn temperature(&self) -> f32 {
        self.temperature
    }

    /// Temperature setter (clamped, invalid ignored).
    pub fn set_temperature(&mut self, v: f32) {
        if v.is_finite() {
            self.temperature = v.clamp(0.0, 100.0);
        }
    }

    /// Fission rate F, 0…100.
    pub fn fission_rate(&self) -> f32 {
        self.fission_rate
    }

    /// Fission rate setter (clamped, invalid ignored).
    pub fn set_fission_rate(&mut self, v: f32) {
        if v.is_finite() {
            self.fission_rate = v.clamp(0.0, 100.0);
        }
    }

    /// Turbine output t, 0…100.
    pub fn turbine_output(&self) -> f32 {
        self.turbine_output
    }

    /// Turbine output setter (clamped, invalid ignored).
    pub fn set_turbine_output(&mut self, v: f32) {
        if v.is_finite() {
            self.turbine_output = v.clamp(0.0, 100.0);
        }
    }

    /// `TemperatureCritical`: T above the allowed maximum.
    pub fn temperature_critical(&self) -> bool {
        self.temperature > self.ranges.allowed_temperature.1
    }

    /// Temperature boost b (−25…25).
    pub fn boost(&self) -> f32 {
        self.boost
    }

    /// A boost button (§6): b := ±25, accepted only while |b| < 22.5 (the
    /// server rule; a local client sets it unconditionally). Returns
    /// whether it was applied.
    pub fn press_boost(&mut self, up: bool) -> bool {
        if self.boost.abs() >= BOOST_ALLOWED {
            return false;
        }
        self.boost = if up { BOOST_AMOUNT } else { -BOOST_AMOUNT };
        true
    }

    /// The temperature boost as the network tells it.
    pub fn set_boost(&mut self, boost: f32) {
        if boost.is_finite() {
            self.boost = boost.clamp(-BOOST_AMOUNT, BOOST_AMOUNT);
        }
    }

    /// Sets the last user (§2.3): `None` = nobody (s := 0); otherwise the
    /// user's degree of success for this component and whether it is a
    /// player. Degree of success is computed by the caller (character
    /// skills are another spec).
    pub fn set_last_user(&mut self, user: Option<(f32, bool)>) {
        match user {
            None => {
                self.skill = 0.0;
                self.last_user_was_player = false;
                self.player_operates = false;
            }
            Some((success, player)) => {
                self.skill = success.min(1.0);
                self.last_user_was_player = player;
                self.player_operates = player;
            }
        }
    }

    /// The bot at the controls (§11), until [`Self::release_ai`].
    pub fn ai_user(&self) -> Option<Entity> {
        self.ai_user
    }

    /// The bot left (§4.1 step 2): automatic control goes on again, unless
    /// it was told to blow the reactor up.
    pub fn release_ai(&mut self) {
        if !self.blowing_up {
            self.auto_temp = true;
        }
        self.blowing_up = false;
        self.ai_user = None;
    }

    /// A bot of skill `success` works the controls for one AI step (§11,
    /// the numbers of the summary), once the player's claim is settled; `override_control`:
    /// it acts on an order. Returns whether the job is done.
    pub fn ai_operate(
        &mut self,
        user: Entity,
        success: f32,
        job: ReactorJob,
        override_control: bool,
        output: f32,
        load: f32,
    ) -> bool {
        self.set_last_user(Some((success, false)));
        self.ai_user = Some(user);
        self.blowing_up = job == ReactorJob::BlowUp;
        match job {
            ReactorJob::BlowUp => {
                self.power_on = true;
                self.target_fission_rate = 100.0;
                self.target_turbine_output = 0.0;
                self.auto_temp = false;
                false
            }
            ReactorJob::ShutDown => {
                self.power_on = false;
                self.target_fission_rate = 0.0;
                self.target_turbine_output = 0.0;
                true
            }
            ReactorJob::PowerUp => {
                self.power_on = true;
                if override_control || !self.auto_temp {
                    // The unskilled leave it to the automatic control.
                    self.auto_temp = self.skill < MANUAL_SKILL;
                    if !self.auto_temp {
                        self.auto_control(1.0, 1.0, true, output, load);
                    }
                }
                false
            }
        }
    }

    /// P: max output × the "reactor max output" talent stat (§2.4).
    pub fn effective_max_output(&self) -> f32 {
        self.max_power_output * self.talents[0]
    }

    /// r: fuel consumption rate × the talent stat.
    pub fn effective_fuel_rate(&self) -> f32 {
        self.fuel_consumption_rate * self.talents[1]
    }

    /// heat(f) of §4.3 with the captured fuel A.
    pub fn heat(&self, f: f32) -> f32 {
        let fission = f * (self.previous_fuel / 100.0) * 2.0;
        fission + nmin(self.boost, fission)
    }

    /// A signal target is active: received within the last second.
    fn fresh(target: Option<SignalTarget>, now: f64) -> bool {
        target.is_some_and(|t| now - t.time < SIGNAL_HOLD)
    }

    /// Signal controlled (§7.2).
    pub fn signal_controlled(&self, now: f64) -> bool {
        Self::fresh(self.signal_fission, now) || Self::fresh(self.signal_turbine, now)
    }

    /// Automatic control (§4.4) with speed `speed` and step `dt`;
    /// `operator` scales the speed by the stored skill. `output` is the
    /// reactor's output (−current consumption), `load` its grid share.
    pub fn auto_control(&mut self, speed: f32, dt: f32, operator: bool, output: f32, load: f32) {
        if self.singular.is_some() {
            self.singular_control(speed, dt, operator, load);
            return;
        }
        let mut v = speed;
        if operator {
            v *= lerp(0.5, 2.0, self.skill);
        }
        let desired = mid(self.ranges.optimal_turbine);
        let tt =
            self.target_turbine_output + nclamp(desired - self.target_turbine_output, -v, v) * dt;
        self.target_turbine_output = nclamp(tt, 0.0, 100.0);
        let desired = mid(self.ranges.optimal_fission);
        let mut tf =
            self.target_fission_rate + nclamp(desired - self.target_fission_rate, -v, v) * dt;
        if self.temperature > mid(self.ranges.optimal_temperature) {
            tf = nmin(tf - 2.0 * v * dt, self.ranges.allowed_fission.1);
        } else if output < load {
            tf = nmin(tf + 2.0 * v * dt, 100.0);
        }
        tf = nclamp(tf, 0.0, 100.0);
        let f = self.fission_rate;
        self.target_fission_rate = nclamp(tf, f - FISSION_WINDOW, f + FISSION_WINDOW);
    }

    /// The base update up to the fuel loop (§4.1 steps 1–6). `round_time`
    /// is the game time of the round (rapid adjustment in its first 5 s;
    /// a game session is assumed to exist).
    pub fn base_update(&mut self, dt: f32, now: f64, round_time: f64, output: f32, load: f32) {
        self.previous_fuel = self.available_fuel;
        // Step 2 (an AI user walking away): the caller, `release_ai`.
        if round_time < RAPID_WINDOW
            && !self.player_operates
            && self.power_on
            && self.auto_temp
            && !self.signal_controlled(now)
        {
            self.auto_control(RAPID_SPEED, RAPID_STEP_TICKS * dt, false, output, load);
        }
        // Step 4: OnActive effects (none on the vanilla reactor): hook.
        if !self.power_on {
            self.target_fission_rate = 0.0;
            // Nothing holds the singularity in any more.
            let open = self.singular.is_some();
            self.target_turbine_output = if open { 100.0 } else { 0.0 };
        } else if self.auto_temp {
            self.auto_control(AUTO_SPEED, dt, self.ai_user.is_some(), output, load);
        }
        let f = self.fission_rate;
        self.set_fission_rate(f + (nmin(self.target_fission_rate, self.available_fuel) - f) * dt);
        let t = self.turbine_output;
        self.set_turbine_output(t + (self.target_turbine_output - t) * dt);
    }

    /// Rod condition loss per second for each `reactorfuel` item (§3.2);
    /// 0 when the fission rate is 0.
    pub fn rod_loss_rate(&self) -> f32 {
        if self.fission_rate > 0.0 {
            self.fission_rate / 100.0 * self.effective_fuel_rate()
        } else {
            0.0
        }
    }

    /// The rates go to where signals want them (§7.2).
    pub(super) fn signal_targets(&mut self, dt: f32, now: f64) {
        if Self::fresh(self.signal_fission, now) {
            if let Some(s) = self.signal_fission {
                self.target_fission_rate =
                    approach(self.target_fission_rate, s.value, SIGNAL_SPEED * dt);
            }
        } else {
            self.signal_fission = None;
        }
        if Self::fresh(self.signal_turbine, now) {
            if let Some(s) = self.signal_turbine {
                self.target_turbine_output =
                    approach(self.target_turbine_output, s.value, SIGNAL_SPEED * dt);
            }
        } else {
            self.signal_turbine = None;
        }
    }

    /// The reactor update after the base part (§4.2 steps 2–7).
    pub fn reactor_update(&mut self, dt: f32, now: f64, load: f32) {
        self.signal_targets(dt, now);
        let p = self.effective_max_output();
        if p.abs() >= NEAR_ZERO_POWER {
            let c = self.correct_turbine_output;
            self.correct_turbine_output = c + nclamp(
                load / p * 100.0 - c,
                -CORRECT_TURBINE_STEP,
                CORRECT_TURBINE_STEP,
            ) * dt;
        }
        self.ranges = Ranges::compute(self.skill, self.correct_turbine_output, self.available_fuel);
        let heat = self.heat(self.fission_rate);
        let d = (heat - self.turbine_output) - self.temperature;
        let step = if d > 0.0 {
            TEMPERATURE_SPEED * dt
        } else if d < 0.0 {
            -TEMPERATURE_SPEED * dt
        } else {
            0.0
        };
        let t = self.temperature;
        self.set_temperature(t + nclamp(step, -d.abs(), d.abs()));
        self.boost = approach(self.boost, 0.0, BOOST_DECAY * dt);
    }

    /// The failure timers after the warning signal (§8.1). `k` is
    /// lerp(2, 1, condition ratio). Returns (meltdown, fire): meltdown
    /// skips the fire timer.
    pub fn failure_timers(&mut self, dt: f32, cf: f32, invulnerable: bool) -> (bool, bool) {
        // Matches original behaviour: the step is lerp(2·dt, dt, cf) in f32,
        // not lerp(2, 1, cf) × dt (they differ by an ulp at some conditions).
        let step = lerp(2.0 * dt, dt, cf);
        self.overheats = false;
        if self.temperature > self.ranges.allowed_temperature.1 {
            if !invulnerable {
                self.meltdown_timer += step;
                if self.meltdown_timer > self.meltdown_delay {
                    return (true, false);
                }
            }
        } else {
            self.meltdown_timer = (self.meltdown_timer - dt).max(0.0);
        }
        let mut fire = false;
        if self.temperature > self.ranges.optimal_temperature.1 {
            self.fire_timer += step;
            self.overheats = self.fire_timer > (self.fire_delay / 2.0).min(5.0);
            if self.fire_timer >= self.fire_delay {
                fire = true;
                self.fire_timer = 0.0;
            }
        } else {
            self.fire_timer = (self.fire_timer - dt).max(0.0);
        }
        (false, fire)
    }

    /// The state part of a meltdown (§8.2 step 3).
    pub fn melt_down(&mut self) {
        self.fire_timer = 0.0;
        self.meltdown_timer = 0.0;
        self.melted_down = true;
    }

    /// The broken update (§9 steps 2 and 5); returns the temperature
    /// before the drop for `temperature_out`.
    pub fn broken_update(&mut self, dt: f32) -> f32 {
        self.target_fission_rate = (self.target_fission_rate - BROKEN_TARGET_DECAY * dt).max(0.0);
        self.target_turbine_output =
            (self.target_turbine_output - BROKEN_TARGET_DECAY * dt).max(0.0);
        let before = self.temperature;
        self.set_temperature(before - BROKEN_TEMPERATURE_DECAY * dt);
        before
    }

    /// `set_fissionrate` / `set_turbineoutput` (§7.2). Returns whether the
    /// signal was taken.
    pub fn signal_target(&mut self, fission: bool, value: Option<f32>, now: f64) -> bool {
        let Some(v) = value.filter(|_| self.power_on) else {
            return false;
        };
        let target = Some(SignalTarget {
            value: nclamp(v, 0.0, 100.0),
            time: now,
        });
        if fission {
            self.signal_fission = target;
        } else {
            self.signal_turbine = target;
        }
        true
    }

    /// `shutdown` (§7.2): only while a target is above 0.
    pub fn shutdown(&mut self) -> bool {
        if self.target_fission_rate > 0.0 || self.target_turbine_output > 0.0 {
            self.power_on = false;
            self.auto_temp = false;
            self.target_fission_rate = 0.0;
            self.target_turbine_output = 0.0;
            true
        } else {
            false
        }
    }
}

/// One `Containable` of the reactor's item container with its
/// OnContaining "this item" fuel value (§3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Containable {
    /// Identifiers or tags it accepts (lowercase).
    pub items: Vec<String>,
    /// AvailableFuel added per tick (delta time disabled).
    pub fuel: Option<f32>,
    /// `excludebroken` (default true).
    pub exclude_broken: bool,
}

/// The containables of an `ItemContainer` element, in declaration order.
/// Only effects with type OnContaining, a target list naming `This`, an
/// `AvailableFuel` value and no `setvalue` count (the vanilla form;
/// conditionals are not evaluated).
pub fn containables(container: &Element) -> Vec<Containable> {
    container
        .children_named("containable")
        .map(|c| {
            let items = c
                .attr("items")
                .map(|v| identifier_list(v).map(str::to_ascii_lowercase).collect())
                .unwrap_or_default();
            let fuel = c
                .children_named("statuseffect")
                .filter(|s| {
                    s.attr("type")
                        .is_some_and(|t| t.eq_ignore_ascii_case("oncontaining"))
                        && s.attr("target").is_some_and(|t| {
                            identifier_list(t).any(|x| x.eq_ignore_ascii_case("this"))
                        })
                        && !s.attr("setvalue").is_some_and(parse_serialized_bool)
                })
                .filter_map(|s| s.attr("availablefuel").and_then(parse_serialized_f32))
                .reduce(|a, b| a + b);
            let exclude_broken = c.attr("excludebroken").is_none_or(parse_serialized_bool);
            Containable {
                items,
                fuel,
                exclude_broken,
            }
        })
        .collect()
}

/// The first containable that accepts an item with this identifier and
/// these tags (assumption: the first match in declaration order wins).
pub fn matching<'a>(
    list: &'a [Containable],
    prefab: &ItemPrefab,
    tags: &[String],
) -> Option<&'a Containable> {
    list.iter().find(|c| {
        c.items.iter().any(|i| {
            i.eq_ignore_ascii_case(&prefab.identifier)
                || tags.iter().any(|t| t.eq_ignore_ascii_case(i))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = (1.0f64 / 60.0) as f32;

    #[test]
    fn ranges_table() {
        let r = Ranges::compute(0.0, 20.0, 80.0);
        assert_eq!(r.optimal_turbine, (17.5, 22.5));
        assert_eq!(r.allowed_turbine, (15.0, 25.0));
        assert_eq!(r.optimal_temperature, (40.0, 60.0));
        assert_eq!(r.allowed_temperature, (30.0, 70.0));
        assert_eq!(r.optimal_fission, (30.0, 60.0));
        assert_eq!(r.allowed_fission, (20.0, 80.0));
        let r = Ranges::compute(0.5, 0.0, 160.0);
        assert_eq!(r.optimal_turbine, (-6.25, 6.25));
        assert_eq!(r.optimal_temperature, (35.0, 65.0));
        assert_eq!(r.allowed_temperature, (20.0, 80.0));
        assert_eq!(r.optimal_fission, (25.0, 145.0));
        assert_eq!(r.allowed_fission, (15.0, 160.0));
        let r = Ranges::compute(1.0, 0.0, 0.0);
        assert_eq!(r.optimal_turbine, (-10.0, 10.0));
        assert_eq!(r.optimal_temperature, (30.0, 70.0));
        assert_eq!(r.allowed_temperature, (10.0, 90.0));
        // Low := min(low, high − 10).
        assert_eq!(r.optimal_fission, (-20.0, -10.0));
        assert_eq!(r.allowed_fission, (-10.0, 0.0));
        // Empty reactor at s = 0 (§5 example).
        let r = Ranges::compute(0.0, 0.0, 0.0);
        assert_eq!(r.optimal_fission, (-30.0, -20.0));
        assert_eq!(r.allowed_fission, (-10.0, 0.0));
    }

    #[test]
    fn heat_and_boost() {
        let mut r = ReactorState::new(0);
        r.previous_fuel = 80.0;
        assert!((r.heat(10.0) - 16.0).abs() < 1e-5);
        r.boost = 25.0;
        // A positive boost adds at most the fission heat.
        assert!((r.heat(10.0) - 32.0).abs() < 1e-5);
        assert!((r.heat(50.0) - 105.0).abs() < 1e-4);
        r.boost = -25.0;
        assert!((r.heat(10.0) + 9.0).abs() < 1e-5);
        assert!(!r.press_boost(true));
        r.boost = 22.0;
        assert!(r.press_boost(true));
        assert_eq!(r.boost(), 25.0);
    }

    #[test]
    fn temperature_moves_ten_per_second_without_overshoot() {
        let mut r = ReactorState::new(0);
        r.previous_fuel = 100.0;
        r.fission_rate = 50.0; // heat 100
        r.reactor_update(DT, 0.0, 0.0);
        assert!((r.temperature() - 10.0 * DT).abs() < 1e-6);
        // Close to equilibrium: no overshoot.
        r.fission_rate = 0.05; // heat 0.1
        r.temperature = 0.15;
        r.reactor_update(DT, 0.0, 0.0);
        assert!((r.temperature() - 0.1).abs() < 1e-6);
        // Clamp at 0.
        r.turbine_output = 50.0;
        r.temperature = 0.01;
        r.reactor_update(DT, 0.0, 0.0);
        assert_eq!(r.temperature(), 0.0);
    }

    #[test]
    fn rates_follow_targets_with_fuel_cap() {
        let mut r = ReactorState::new(0);
        r.power_on = true;
        r.target_fission_rate = 100.0;
        r.available_fuel = 40.0;
        for _ in 0..2000 {
            r.base_update(DT, 100.0, 100.0, 0.0, 0.0);
            r.available_fuel = 40.0;
        }
        assert!((r.fission_rate() - 40.0).abs() < 1e-3);
        // Power off forces the targets to 0.
        r.power_on = false;
        r.base_update(DT, 100.0, 100.0, 0.0, 0.0);
        assert_eq!(r.target_fission_rate, 0.0);
    }

    #[test]
    fn correct_turbine_output_steps() {
        let mut r = ReactorState::new(0);
        r.set_max_power_output(5000.0);
        r.reactor_update(DT, 0.0, 5000.0);
        assert!((r.correct_turbine_output - 20.0 * DT).abs() < 1e-6);
        let mut z = ReactorState::new(0);
        z.set_max_power_output(0.0);
        z.correct_turbine_output = 7.0;
        z.reactor_update(DT, 0.0, 5000.0);
        assert_eq!(z.correct_turbine_output, 7.0);
    }

    #[test]
    fn auto_control_branches() {
        let mut r = ReactorState::new(0);
        r.ranges = Ranges::compute(0.0, 20.0, 80.0);
        r.fission_rate = 40.0;
        r.target_fission_rate = 40.0;
        // T above the optimal midpoint: fission target pushed down.
        r.temperature = 55.0;
        r.auto_control(2.0, DT, false, 0.0, 1000.0);
        let expected = 40.0 + 2.0 * DT - 4.0 * DT;
        assert!((r.target_fission_rate - expected).abs() < 1e-5);
        // Output below load: pushed up.
        r.temperature = 45.0;
        r.target_fission_rate = 40.0;
        r.auto_control(2.0, DT, false, 0.0, 1000.0);
        assert!((r.target_fission_rate - (40.0 + 6.0 * DT)).abs() < 1e-5);
        // Neither: only the approach to the midpoint 45.
        r.target_fission_rate = 40.0;
        r.auto_control(2.0, DT, false, 1000.0, 1000.0);
        assert!((r.target_fission_rate - (40.0 + 2.0 * DT)).abs() < 1e-5);
        // Window ±5 around the current rate.
        r.fission_rate = 0.0;
        r.target_fission_rate = 30.0;
        r.auto_control(2.0, DT, false, 1000.0, 1000.0);
        assert_eq!(r.target_fission_rate, 5.0);
        // Operator speed lerp(0.5, 2, s).
        r.skill = 1.0;
        r.fission_rate = 40.0;
        r.target_fission_rate = 40.0;
        r.auto_control(2.0, DT, true, 1000.0, 1000.0);
        assert!((r.target_fission_rate - (40.0 + 4.0 * DT)).abs() < 1e-5);
    }

    #[test]
    fn signal_control_hold_and_rate() {
        let mut r = ReactorState::new(0);
        assert!(!r.signal_target(true, Some(80.0), 0.0), "ignored while off");
        r.power_on = true;
        assert!(r.signal_target(true, Some(180.0), 0.0));
        r.reactor_update(DT, 0.5, 0.0);
        assert!((r.target_fission_rate - 5.0 * DT).abs() < 1e-6);
        assert!(r.signal_controlled(0.5));
        r.reactor_update(DT, 1.0, 0.0);
        assert!(!r.signal_controlled(1.0));
        let before = r.target_fission_rate;
        r.reactor_update(DT, 1.0, 0.0);
        assert_eq!(r.target_fission_rate, before);
        // No overshoot.
        r.signal_target(false, Some(0.01), 2.0);
        r.reactor_update(DT, 2.0, 0.0);
        assert_eq!(r.target_turbine_output, 0.01);
        // Shutdown only with a target above 0.
        let mut s = ReactorState::new(0);
        s.power_on = true;
        assert!(!s.shutdown());
        assert!(s.power_on);
        s.target_turbine_output = 1.0;
        s.auto_temp = true;
        assert!(s.shutdown());
        assert!(!s.power_on && !s.auto_temp);
    }

    /// §17.2: T held at 75, s = 0: fire on tick 1201, meltdown on tick
    /// 7200; at condition 50 %: fire on 801, meltdown on 4800.
    #[test]
    fn failure_timer_ticks() {
        for (ratio, fire_tick, melt_tick) in [(1.0f32, 1201, 7200), (0.5, 801, 4800)] {
            let mut r = ReactorState::new(0);
            r.apply_attribute("FireDelay", "20");
            r.ranges = Ranges::compute(0.0, 0.0, 0.0);
            r.temperature = 75.0;
            let mut first_fire = None;
            let mut melt = None;
            for tick in 1..=10_000 {
                let (m, f) = r.failure_timers(DT, ratio, false);
                if f && first_fire.is_none() {
                    first_fire = Some(tick);
                }
                if m {
                    melt = Some(tick);
                    break;
                }
            }
            assert_eq!(first_fire, Some(fire_tick), "fire at ratio {ratio}");
            assert_eq!(melt, Some(melt_tick), "meltdown at ratio {ratio}");
        }
        // Invulnerable: no meltdown timer, fires still.
        let mut r = ReactorState::new(0);
        r.ranges = Ranges::compute(0.0, 0.0, 0.0);
        r.temperature = 75.0;
        for _ in 0..10_000 {
            assert!(!r.failure_timers(DT, 1.0, true).0);
        }
        assert_eq!(r.meltdown_timer, 0.0);
        // s = 0.5: T = 75 is not critical.
        let mut r = ReactorState::new(0);
        r.ranges = Ranges::compute(0.5, 0.0, 0.0);
        r.temperature = 75.0;
        assert!(!r.temperature_critical());
    }

    #[test]
    fn broken_update_decays() {
        let mut r = ReactorState::new(0);
        r.temperature = 50.0;
        r.target_fission_rate = 1.0;
        r.target_turbine_output = 0.1;
        let before = r.broken_update(DT);
        assert_eq!(before, 50.0);
        assert!((r.temperature() - (50.0 - 1000.0 * DT)).abs() < 1e-4);
        assert!((r.target_fission_rate - (1.0 - 10.0 * DT)).abs() < 1e-6);
        assert_eq!(r.target_turbine_output, 0.0);
    }

    #[test]
    fn saved_attributes_through_setters() {
        let el = abyssal_xml::Document::parse(
            r#"<Reactor Temperature="150" FissionRate="NaN" TurbineOutput="-3" TargetFissionRate="150"
                 FuelConsumptionRate="Infinity" MaxPowerOutput="-5" TemperatureCritical="True"
                 PowerOn="True" AvailableFuel="80"/>"#,
        )
        .expect("xml");
        let r = ReactorState::load(0, &el.root, None);
        assert_eq!(r.temperature(), 100.0);
        assert_eq!(r.fission_rate(), 0.0);
        assert_eq!(r.turbine_output(), 0.0);
        assert_eq!(r.target_fission_rate, 150.0);
        assert_eq!(r.fuel_consumption_rate(), 0.2);
        assert_eq!(r.max_power_output(), 0.0);
        assert!(r.power_on);
        assert_eq!(r.previous_fuel, 80.0);
        assert_eq!(r.ranges.optimal_fission, (30.0, 60.0));
    }
}

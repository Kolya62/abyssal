// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Sonar and sonar transducers, simulation side: mode, power draw factor,
//! the ping cycle, the range monsters hear, transducer links and their
//! timeout, and the transducer's data signal.
//! Rules: `docs/specs/sonar.md` §2–§5, §8 (saved flags). Drawing is a hook.

use abyssal_xml::Element;
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Component, Entity};

use crate::sim::power::math::parse_serialized_f32;

// Matches original behaviour: sonar constants (sonar.md §10).
const DEFAULT_RANGE: f32 = 10_000.0;
const MAX_RANGE: f32 = 100_000.0;
const PASSIVE_FACTOR: f32 = 0.1;
const PING_SPEED: f32 = 0.5;
const MAX_PINGS: usize = 8;
const DIRECTIONAL_SECTOR: f32 = 30.0;
const FULL_SECTOR: f32 = 360.0;
const MIN_ZOOM: f32 = 1.0;
const MAX_ZOOM: f32 = 4.0;
const TRANSDUCER_TIMEOUT: f32 = 1.0;
const TRANSDUCER_INTERVAL: f32 = 0.5;
/// The transducer's `data_out` value.
pub const TRANSDUCER_DATA: &str = "0101101101101011010";

/// One expanding ping (§2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ping {
    /// Fraction of the range reached, 0…1 (expires above 1).
    pub state: f32,
    /// Directional ping.
    pub directional: bool,
    /// Direction (unit vector).
    pub direction: [f32; 2],
    /// Display hook.
    pub previous_radius: f32,
}

/// A connected transducer (§5.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinkedTransducer {
    /// The transducer item.
    pub item: Entity,
    /// Signal strength of its last signal (display noise).
    pub strength: f32,
    /// Seconds until it counts as disconnected.
    pub timer: f32,
}

/// What a ping start asks of the other systems (hooks).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PingStart {
    /// AI target sector in degrees (30 or 360).
    pub sector: f32,
    /// Sector direction (y up, like every direction here; the original
    /// keeps the ping's direction with y down and turns it over for the
    /// sector).
    pub direction: [f32; 2],
}

/// State of a `Sonar` component (§2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct SonarState {
    /// Index of the component among the prefab's components.
    pub component: usize,
    range: f32,
    /// `DetectSubmarineWalls`.
    pub detect_submarine_walls: bool,
    /// `UseTransducers`.
    pub use_transducers: bool,
    /// `CenterOnTransducers`.
    pub center_on_transducers: bool,
    /// `HasMineralScanner`.
    pub has_mineral_scanner: bool,
    /// `UseMineralScanner`.
    pub use_mineral_scanner: bool,
    /// Active mode (not saved: loads passive).
    pub active: bool,
    zoom: f32,
    /// Directional pings.
    pub directional: bool,
    /// Ping direction (unit vector, y up).
    pub direction: [f32; 2],
    /// Ping records; the first `active_pings` are live.
    pub pings: Vec<Ping>,
    /// Live pings.
    pub active_pings: usize,
    /// The ping that is still expanding from the last start.
    pub current_ping: Option<usize>,
    /// AI ping check pending (AI report hook).
    pub ai_ping_pending: bool,
    /// Connected transducers in connection order.
    pub transducers: Vec<LinkedTransducer>,
    /// The largest range × state ÷ zoom of this tick's pings: what the AI
    /// targets of §4.1 are raised to (clamped by their own min/max).
    pub heard_range: Option<f32>,
}

impl SonarState {
    /// Builds the state from the prefab and saved elements.
    pub fn load(component: usize, prefab: &Element, saved: Option<&Element>) -> Self {
        let mut s = Self {
            component,
            range: DEFAULT_RANGE,
            detect_submarine_walls: false,
            use_transducers: false,
            center_on_transducers: false,
            has_mineral_scanner: false,
            use_mineral_scanner: true,
            active: false,
            zoom: MIN_ZOOM,
            directional: false,
            direction: [1.0, 0.0],
            pings: Vec::new(),
            active_pings: 0,
            current_ping: None,
            ai_ping_pending: false,
            transducers: Vec::new(),
            heard_range: None,
        };
        for (k, el) in std::iter::once(prefab).chain(saved).enumerate() {
            for (name, value) in &el.attributes {
                let b = || parse_serialized_bool(value);
                match name.to_ascii_lowercase().as_str() {
                    // `Range` and `DetectSubmarineWalls` are never saved:
                    // prefab values only.
                    "range" if k == 0 => {
                        if let Some(v) = parse_serialized_f32(value) {
                            s.set_range(v);
                        }
                    }
                    "detectsubmarinewalls" if k == 0 => s.detect_submarine_walls = b(),
                    "usetransducers" => s.use_transducers = b(),
                    "centerontransducers" => s.center_on_transducers = b(),
                    "hasmineralscanner" => s.has_mineral_scanner = b(),
                    "usemineralscanner" => s.use_mineral_scanner = b(),
                    _ => {}
                }
            }
        }
        s
    }

    /// `Range` (px).
    pub fn range(&self) -> f32 {
        self.range
    }

    /// `Range` setter (0…100 000).
    pub fn set_range(&mut self, v: f32) {
        if !v.is_nan() {
            self.range = v.clamp(0.0, MAX_RANGE);
        }
    }

    /// Zoom 1…4.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Zoom setter (clamped 1…4).
    pub fn set_zoom(&mut self, v: f32) {
        if !v.is_nan() {
            self.zoom = v.clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    /// The draw factor of §3: 1 active, 0.1 passive.
    pub fn draw_ratio(&self) -> f32 {
        if self.active { 1.0 } else { PASSIVE_FACTOR }
    }

    /// The transducers that still count as connected after this tick's
    /// timers (§4 step 2).
    pub fn tick_transducers(&mut self, dt: f32) {
        if !self.use_transducers {
            return;
        }
        for t in &mut self.transducers {
            t.timer -= dt;
        }
        self.transducers.retain(|t| t.timer > 0.0);
    }

    /// `transducer_in` from transducer `item` with signal strength
    /// `strength` (§5.2).
    pub fn link_transducer(&mut self, item: Entity, strength: f32) {
        match self.transducers.iter_mut().find(|t| t.item == item) {
            Some(t) => {
                t.strength = strength;
                t.timer = TRANSDUCER_TIMEOUT;
            }
            None => self.transducers.push(LinkedTransducer {
                item,
                strength,
                timer: TRANSDUCER_TIMEOUT,
            }),
        }
    }

    /// §4 steps 3–5 after the transducer timers. Returns the ping started
    /// this tick, if any (AI target sector and item use are hooks).
    pub fn ping_step(&mut self, dt: f32, has_power: bool) -> Option<PingStart> {
        for p in &mut self.pings[..self.active_pings] {
            p.state += PING_SPEED * dt;
        }
        let mut started = None;
        if self.active {
            if has_power && (!self.use_transducers || !self.transducers.is_empty()) {
                if let Some(i) = self.current_ping
                    && self.pings.get(i).is_some_and(|p| p.state > 1.0)
                {
                    self.ai_ping_pending = true;
                    self.current_ping = None;
                }
                if self.current_ping.is_none() && self.active_pings < MAX_PINGS {
                    let index = self.active_pings;
                    self.active_pings += 1;
                    let ping = Ping {
                        state: 0.0,
                        directional: self.directional,
                        direction: self.direction,
                        previous_radius: 0.0,
                    };
                    if index < self.pings.len() {
                        self.pings[index] = ping;
                    } else {
                        self.pings.push(ping);
                    }
                    self.current_ping = Some(index);
                    started = Some(PingStart {
                        sector: if self.directional {
                            DIRECTIONAL_SECTOR
                        } else {
                            FULL_SECTOR
                        },
                        direction: self.direction,
                    });
                }
            } else {
                self.ai_ping_pending = false;
            }
        }
        self.heard_range = None;
        let mut i = 0;
        while i < self.active_pings {
            let heard = self.range * self.pings[i].state / self.zoom;
            self.heard_range = Some(self.heard_range.map_or(heard, |h: f32| h.max(heard)));
            if self.pings[i].state > 1.0 {
                let last = self.active_pings - 1;
                self.pings.swap(i, last);
                self.active_pings = last;
                if self.current_ping == Some(last) {
                    self.current_ping = Some(i);
                }
            } else {
                i += 1;
            }
        }
        started
    }
}

/// State of a `SonarTransducer` component (§5.1).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct TransducerState {
    /// Index of the component among the prefab's components.
    pub component: usize,
    /// Send timer (frozen without power).
    pub timer: f32,
    /// The last sonar that received a signal from it (never cleared).
    pub connected_sonar: Option<Entity>,
}

impl TransducerState {
    /// A transducer at construction.
    pub fn new(component: usize) -> Self {
        Self {
            component,
            timer: 0.0,
            connected_sonar: None,
        }
    }

    /// The powered update: true when `data_out` is sent this tick.
    pub fn tick(&mut self, dt: f32) -> bool {
        self.timer += dt;
        if self.timer > TRANSDUCER_INTERVAL {
            self.timer = TRANSDUCER_INTERVAL;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = (1.0f64 / 60.0) as f32;

    fn sonar() -> SonarState {
        let el = abyssal_xml::Document::parse(r#"<Sonar powerconsumption="100"/>"#).expect("xml");
        SonarState::load(0, &el.root, None)
    }

    /// §4: the period is 121 ticks; the next ping starts in the tick the
    /// previous one passes 1.
    #[test]
    fn ping_period_121_ticks() {
        let mut s = sonar();
        s.active = true;
        let mut starts = Vec::new();
        for tick in 1..=400 {
            if s.ping_step(DT, true).is_some() {
                starts.push(tick);
            }
            assert!(s.active_pings <= MAX_PINGS);
        }
        assert_eq!(starts[0], 1);
        assert_eq!(starts[1] - starts[0], 121);
        assert_eq!(starts[2] - starts[1], 121);
        // The current index follows the swapped ping.
        let current = s.current_ping.expect("current");
        assert!(current < s.active_pings);
        assert_eq!(
            s.pings[current].state,
            s.pings[..s.active_pings]
                .iter()
                .map(|p| p.state)
                .fold(f32::MAX, f32::min)
        );
    }

    #[test]
    fn heard_range_and_passive_mode() {
        let mut s = sonar();
        s.active = true;
        s.ping_step(DT, true);
        assert_eq!(s.heard_range, Some(0.0));
        let mut cap = None;
        for tick in 2..=200 {
            s.ping_step(DT, true);
            if cap.is_none() && s.heard_range.is_some_and(|h| h.min(8000.0) >= 8000.0) {
                cap = Some(tick);
            }
        }
        // 10000 × state reaches the 8000 cap on the 97th increment after
        // the start tick (96 increments of 1/120 sum to just below 0.8 in
        // single precision).
        assert_eq!(cap, Some(98));
        s.set_zoom(2.0);
        s.active = false;
        for _ in 0..200 {
            assert!(s.ping_step(DT, true).is_none());
        }
        assert_eq!(s.active_pings, 0);
        assert_eq!(s.heard_range, None);
        // No power clears the AI flag.
        s.active = true;
        s.ai_ping_pending = true;
        s.ping_step(DT, false);
        assert!(!s.ai_ping_pending);
        assert_eq!(s.draw_ratio(), 1.0);
        s.active = false;
        assert_eq!(s.draw_ratio(), 0.1);
    }

    #[test]
    fn directional_sector() {
        let mut s = sonar();
        s.active = true;
        s.directional = true;
        s.direction = [0.0, 1.0];
        let start = s.ping_step(DT, true).expect("ping");
        assert_eq!(start.sector, 30.0);
        // Up is up: what is above hears a ping sent upwards.
        assert_eq!(start.direction, [0.0, 1.0]);
    }

    #[test]
    fn transducers_link_and_time_out() {
        let mut s = sonar();
        s.use_transducers = true;
        s.active = true;
        assert!(s.ping_step(DT, true).is_none(), "no transducers");
        let a = bevy_ecs::world::World::new().spawn_empty().id();
        s.link_transducer(a, 0.5);
        s.link_transducer(a, 1.0);
        assert_eq!(s.transducers.len(), 1);
        assert_eq!(s.transducers[0].strength, 1.0);
        for _ in 0..59 {
            s.tick_transducers(DT);
        }
        assert_eq!(s.transducers.len(), 1);
        s.tick_transducers(DT);
        s.tick_transducers(DT);
        assert!(s.transducers.is_empty());
        let mut t = TransducerState::new(0);
        let sends: Vec<i32> = (1..=40).filter(|_| t.tick(DT)).collect();
        // 30 × (1/60) exceeds 0.5 in single precision.
        assert_eq!(sends.first(), Some(&30));
        assert_eq!(sends.len(), 11);
    }

    #[test]
    fn saved_flags() {
        let prefab = abyssal_xml::Document::parse(r#"<Sonar range="200000"/>"#).expect("xml");
        let saved = abyssal_xml::Document::parse(
            r#"<Sonar UseTransducers="True" UseMineralScanner="False" Range="5"/>"#,
        )
        .expect("xml");
        let s = SonarState::load(0, &prefab.root, Some(&saved.root));
        assert_eq!(s.range(), 100_000.0);
        assert!(s.use_transducers && !s.use_mineral_scanner && !s.active);
    }
}

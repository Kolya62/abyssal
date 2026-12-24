// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The view of the map: panning, zooming, its limits, hovering and the
//! animations after a location change.
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §3, §6.1, §9.

use std::collections::VecDeque;

use abyssal_core::perlin::noise01;

use crate::rect::Rect;

// Matches original behaviour: `01-campaign-map.md` §3, §6.1.
/// Zoom of a map that was never shown.
const FIRST_ZOOM: f32 = 3.0;
/// Part of the map area's width that may lie beyond the map's edge.
const EDGE: f32 = 0.05;
/// Keyboard panning in pixels per second.
const PAN_SPEED: f32 = 1000.0;
/// A location is hovered within its icon's radius times this.
const HOVER_RADIUS: f32 = 1.1;
/// Zoom steps per wheel notch (120 wheel units ÷ 500).
const WHEEL: f32 = 0.24;
/// Seconds over a location before its information shows.
pub(super) const HOVER_DELAY: f32 = 0.5;

/// XNA's clamp: "above the maximum" is tested first, so an inverted range
/// gives the maximum or, below it, the minimum.
fn clamp(v: f32, min: f32, max: f32) -> f32 {
    if v > max {
        max
    } else if v < min {
        min
    } else {
        v
    }
}

pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(super) fn lerp2(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t)]
}

pub(super) fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The direction from `a` to `b` (none for the same point).
pub(super) fn dir(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let d = dist(a, b);
    if d > 0.0 {
        [(b[0] - a[0]) / d, (b[1] - a[1]) / d]
    } else {
        [0.0; 2]
    }
}

fn smooth_step(a: f32, b: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    lerp(a, b, t * t * (3.0 - 2.0 * t))
}

/// Position on a range (0 for an empty one).
pub(super) fn inverse_lerp(a: f32, b: f32, v: f32) -> f32 {
    if a == b { 0.0 } else { (v - a) / (b - a) }
}

/// The limits of the draw offset (§3.2 **A** and **B**).
pub(super) fn offset_limits(area: [f32; 2], zoom: f32, map: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let edge = area[0] * EDGE;
    let half = [area[0] / zoom / 2.0, area[1] / zoom / 2.0];
    (
        [half[0] - map[0] - edge, half[1] - map[1] - edge],
        [edge - half[0], edge - half[1]],
    )
}

/// Clamps the draw offset the way the original does, mixing up the limits'
/// components (§3.2 "clamp quirk").
fn clamp_offset(offset: [f32; 2], area: [f32; 2], zoom: f32, map: [f32; 2]) -> [f32; 2] {
    let (a, b) = offset_limits(area, zoom, map);
    [clamp(offset[0], a[0], a[1]), clamp(offset[1], b[0], b[1])]
}

/// Two noise channels around 0 (§3.2, §9 step 4).
fn wobble(t: f64, speed: [[f64; 2]; 2], amount: f32) -> [f32; 2] {
    let n = |s: [f64; 2], z: f64| (noise01(t * s[0] % 255.0, t * s[1] % 255.0, z) - 0.5) as f32;
    [n(speed[0], 0.0) * amount, n(speed[1], 0.5) * amount]
}

/// A camera move over the map (§9).
#[derive(Debug, Clone, PartialEq)]
struct Animation {
    /// Where it starts (`None`: the current view).
    from: Option<[f32; 2]>,
    to: [f32; 2],
    /// Zoom between the limits (0–1), taken from the view at the first step.
    start_zoom: Option<f32>,
    end_zoom: f32,
    /// Starts below zero to wait.
    timer: f32,
    duration: f32,
}

/// What an update of the view needs to know.
#[derive(Debug, Clone, Copy)]
pub(super) struct ViewInput {
    pub dt: f32,
    /// `MinZoom` and `MaxZoom`.
    pub limits: [f32; 2],
    /// GUI scale.
    pub gui_scale: f32,
    /// Where the current-location indicator belongs.
    pub indicator: [f32; 2],
    /// A destination is selected.
    pub selected: bool,
    /// A message box is open.
    pub boxes: bool,
}

/// The mouse and keyboard over the map area.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Pan {
    /// Held direction keys: right − left, down − up.
    pub keys: [f32; 2],
    /// Wheel notches over the map.
    pub wheel: f32,
    /// Mouse movement in pixels while dragging.
    pub drag: [f32; 2],
}

/// A location the mouse can hover.
#[derive(Debug, Clone, Copy)]
pub(super) struct Target {
    pub location: usize,
    pub position: [f32; 2],
    /// Icon width in unscaled pixels.
    pub size: f32,
}

/// The view state (§3.1).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct View {
    /// Draw offset in map units.
    pub offset: [f32; 2],
    /// Zoom, including the GUI scale.
    pub zoom: f32,
    /// Zoom the view eases to, without the GUI scale.
    pub target: f32,
    /// The current-location indicator in map units.
    pub indicator: Option<[f32; 2]>,
    /// Offset noise of this frame.
    noise: [f32; 2],
    /// Visibility of the read-outs.
    pub hud: f32,
    /// How far the selected connection's highlight has run (0–1).
    pub sweep: f32,
    /// How long a location has been hovered.
    pub hover_time: f32,
    /// The location under the mouse.
    pub hovered: Option<usize>,
    animations: VecDeque<Animation>,
    /// Seconds since the screen exists.
    pub time: f64,
}

impl View {
    /// A view that was never shown, looking at `at`.
    pub fn new(at: [f32; 2]) -> Self {
        Self {
            offset: [-at[0], -at[1]],
            zoom: FIRST_ZOOM,
            target: 0.0,
            indicator: None,
            noise: [0.0; 2],
            hud: 0.0,
            sweep: 0.0,
            hover_time: 0.0,
            hovered: None,
            animations: VecDeque::new(),
            time: 0.0,
        }
    }

    /// Map point → screen pixels (§1).
    pub fn screen(&self, area: Rect, p: [f32; 2]) -> [f32; 2] {
        let c = area.center();
        let o = self.view_offset();
        [0, 1].map(|i| c[i] as f32 + (p[i] + o[i]) * self.zoom)
    }

    /// Draw offset with this frame's noise.
    pub fn view_offset(&self) -> [f32; 2] {
        [
            self.offset[0] + self.noise[0],
            self.offset[1] + self.noise[1],
        ]
    }

    /// Before drawing: clamps the offset and takes new noise (§3.2).
    pub fn prepare(&mut self, area: Rect, map: [f32; 2]) {
        let size = [area.w as f32, area.h as f32];
        self.offset = clamp_offset(self.offset, size, self.zoom, map);
        self.noise = wobble(self.time, [[0.1, 0.1], [0.2, 0.2]], 10.0);
    }

    /// The camera follows the party from one location to the next (§9
    /// "Queued by a location change").
    pub fn follow(&mut self, from: [f32; 2], to: [f32; 2]) {
        let away = dist([-self.offset[0], -self.offset[1]], from);
        self.animations.push_back(Animation {
            from: None,
            to: from,
            start_zoom: None,
            end_zoom: 1.0,
            timer: 0.0,
            duration: (away / 1000.0).clamp(0.1, 0.5),
        });
        self.animations.push_back(Animation {
            from: Some(from),
            to,
            start_zoom: None,
            end_zoom: 0.5,
            timer: -0.5,
            duration: 2.0,
        });
    }

    /// The camera goes to a point; `limits` and `gui_scale` as in
    /// [`ViewInput`].
    pub fn look_at(&mut self, to: [f32; 2], [min, max]: [f32; 2], gui_scale: f32) {
        self.animations.clear();
        self.animations.push_back(Animation {
            from: None,
            to,
            start_zoom: None,
            end_zoom: inverse_lerp(min, max, self.zoom / gui_scale),
            timer: 0.0,
            duration: 0.5,
        });
    }

    /// An animation runs: the map takes no input.
    pub fn animating(&self) -> bool {
        !self.animations.is_empty()
    }

    fn animate(&mut self, i: &ViewInput) {
        let Some(a) = self.animations.front_mut() else {
            return;
        };
        if i.boxes {
            return;
        }
        let [min, max] = i.limits;
        let start_zoom =
            *a.start_zoom
                .get_or_insert(inverse_lerp(min, max, self.zoom / i.gui_scale));
        let from = a.from.unwrap_or([-self.offset[0], -self.offset[1]]);
        a.timer = (a.timer + i.dt).min(a.duration);
        let t = if a.duration <= 0.0 {
            1.0
        } else {
            (a.timer / a.duration).max(0.0)
        };
        let noise = wobble(self.time, [[0.3, 0.4], [0.4, 0.3]], 50.0);
        let fade = (t * std::f32::consts::PI).sin();
        self.offset = [0, 1].map(|k| -smooth_step(from[k], a.to[k], t) + noise[k] * fade);
        self.zoom = lerp(min, max, smooth_step(start_zoom, a.end_zoom, t)) * i.gui_scale;
        if a.timer >= a.duration {
            self.animations.pop_front();
        }
    }

    /// Time, the indicator, the animations and the highlight (§3.3 steps 4,
    /// 7, 8, 10). False while an animation runs.
    pub fn advance(&mut self, i: &ViewInput) -> bool {
        self.time += f64::from(i.dt);
        self.indicator = Some(match self.indicator {
            Some(p) => lerp2(p, i.indicator, i.dt.min(1.0)),
            None => i.indicator,
        });
        if self.animating() {
            self.hud = (self.hud - i.dt).max(0.0);
            self.animate(i);
            return false;
        }
        let pulse = 0.75 + 0.25 * (self.time * 3.0).sin() as f32;
        self.hud = (self.hud + i.dt).min(pulse);
        self.sweep = if i.selected {
            (self.sweep + i.dt).min(1.0)
        } else {
            0.0
        };
        true
    }

    /// Panning and zooming (§3.3 steps 11–13).
    pub fn pan(&mut self, i: &ViewInput, pan: Pan) {
        for k in 0..2 {
            self.offset[k] -= pan.keys[k] * PAN_SPEED / self.zoom * i.dt;
        }
        self.target = clamp(self.target, i.limits[0], i.limits[1]);
        self.zoom = lerp(self.zoom, self.target * i.gui_scale, 0.1);
        self.target += pan.wheel * WHEEL;
        for k in 0..2 {
            self.offset[k] += pan.drag[k] / self.zoom;
        }
    }

    /// Finds the location under the mouse (§6.1 step 4): the nearest one
    /// within its icon. The hover time grows with every nearer candidate.
    pub fn hover(&mut self, area: Rect, mouse: [f32; 2], targets: &[Target], dt: f32) -> bool {
        let mut best = f32::MAX;
        for t in targets {
            let p = self.screen(area, t.position);
            if !area.contains(p) {
                continue;
            }
            let d = dist(mouse, p);
            if d <= t.size * self.zoom / 2.0 * HOVER_RADIUS && d < best {
                best = d;
                self.hovered = Some(t.location);
                self.hover_time += dt;
            }
        }
        best < f32::MAX
    }

    /// Nothing is hovered.
    pub fn leave(&mut self) {
        self.hovered = None;
        self.hover_time = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(121, 82, 1678, 916);
    const MAP: [f32; 2] = [8000.0, 800.0];

    fn input() -> ViewInput {
        ViewInput {
            dt: 0.1,
            limits: [1.0, 1.4],
            gui_scale: 1.0,
            indicator: [0.0; 2],
            selected: false,
            boxes: false,
        }
    }

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01, "{a} is not {b}");
    }

    #[test]
    fn the_offset_is_clamped_with_mixed_components() {
        // §13.1.
        let size = [1678.0, 916.0];
        let c = |x, y| clamp_offset([x, y], size, 1.0, MAP);
        near(c(-9000.0, 0.0)[0], -7244.9);
        near(c(0.0, 0.0)[0], -425.9);
        near(c(0.0, -800.0)[1], -755.1);
        near(c(0.0, -100.0)[1], -374.1);
        assert_eq!(c(-3000.0, -700.0), [-3000.0, -700.0]);
        // A smaller window.
        let c = |x, y| clamp_offset([x, y], [1100.0, 600.0], 1.0, MAP);
        near(c(0.0, 0.0)[0], 300.0 - 800.0 - 55.0);
        near(c(0.0, 0.0)[1], 55.0 - 300.0);
        // A portrait window inverts the vertical range: the lower limit
        // only applies below the upper one.
        let c = |y| clamp_offset([0.0, y], [600.0, 1600.0], 1.0, MAP)[1];
        near(c(0.0), 30.0 - 800.0);
        near(c(-900.0), 30.0 - 300.0);
    }

    #[test]
    fn the_first_opening_zooms_out() {
        let mut v = View::new([100.0, 700.0]);
        assert_eq!((v.offset, v.zoom), ([-100.0, -700.0], 3.0));
        v.pan(&input(), Pan::default());
        near(v.zoom, 2.8);
        v.pan(&input(), Pan::default());
        near(v.zoom, 2.62);
        for _ in 0..200 {
            v.pan(&input(), Pan::default());
        }
        near(v.zoom, 1.0);
        // The wheel moves the target; it stops at the limit.
        let wheel = Pan {
            wheel: 1.0,
            ..Pan::default()
        };
        v.pan(&input(), wheel);
        near(v.target, 1.24);
        v.pan(&input(), wheel);
        v.pan(&input(), Pan::default());
        near(v.target, 1.4);
    }

    #[test]
    fn keys_and_dragging_move_the_map() {
        let mut v = View::new([0.0; 2]);
        (v.zoom, v.target) = (2.0, 1.0);
        let i = ViewInput {
            gui_scale: 2.0,
            ..input()
        };
        let keys = Pan {
            keys: [1.0, -1.0],
            ..Pan::default()
        };
        v.pan(&i, keys);
        assert_eq!(v.offset, [-50.0, 50.0], "right and up");
        let drag = Pan {
            drag: [10.0, -4.0],
            ..Pan::default()
        };
        v.pan(&i, drag);
        assert_eq!(v.offset, [-45.0, 48.0]);
    }

    #[test]
    fn hovering_takes_the_nearest_icon() {
        let mut v = View::new([0.0; 2]);
        v.zoom = 1.0;
        let c = AREA.center().map(|x| x as f32);
        let t = |location, x, size| Target {
            location,
            position: [x, 0.0],
            size,
        };
        let targets = [t(4, 40.0, 50.0), t(7, 0.0, 60.0), t(9, 5000.0, 50.0)];
        // 60 px wide: 33 px around it.
        assert!(v.hover(AREA, [c[0] - 32.9, c[1]], &targets, 0.1));
        assert_eq!(v.hovered, Some(7));
        v.leave();
        assert!(!v.hover(AREA, [c[0] - 33.1, c[1]], &targets, 0.1));
        // Two in reach: the nearer one, and the time counts twice when it
        // comes second.
        assert!(v.hover(AREA, [c[0] + 15.0, c[1]], &targets, 0.1));
        assert_eq!(v.hovered, Some(7));
        near(v.hover_time, 0.2);
        assert!(v.hover(AREA, [c[0] + 30.0, c[1]], &targets, 0.1));
        assert_eq!(v.hovered, Some(4));
    }

    #[test]
    fn a_move_shows_the_old_location_then_the_new_one() {
        let mut v = View::new([0.0; 2]);
        v.zoom = 1.2;
        v.follow([300.0, 0.0], [600.0, 200.0]);
        let mut i = input();
        i.boxes = true;
        assert!(!v.advance(&i));
        assert_eq!(v.offset, [0.0; 2], "a message box stops it");
        i.boxes = false;
        // 300 units: 0.3 s to the old location, at the largest zoom.
        for _ in 0..3 {
            assert!(!v.advance(&i));
        }
        near(v.offset[0], -300.0);
        near(v.zoom, 1.4);
        // Half a second of waiting, then two seconds.
        i.dt = 0.25;
        v.advance(&i);
        v.advance(&i);
        near(v.offset[0], -300.0);
        for _ in 0..8 {
            assert!(v.animating());
            v.advance(&i);
        }
        near(v.offset[0], -600.0);
        near(v.offset[1], -200.0);
        near(v.zoom, 1.2);
        assert!(!v.animating());
        assert!(v.advance(&i));
    }

    #[test]
    fn smooth_steps_are_half_way_in_the_middle() {
        assert_eq!(smooth_step(2.0, 4.0, 0.0), 2.0);
        assert_eq!(smooth_step(2.0, 4.0, 0.5), 3.0);
        assert_eq!(smooth_step(2.0, 4.0, 1.0), 4.0);
    }

    #[test]
    fn the_highlight_runs_for_a_second() {
        let mut v = View::new([0.0; 2]);
        let mut i = input();
        i.selected = true;
        for _ in 0..5 {
            v.advance(&i);
        }
        near(v.sweep, 0.5);
        i.selected = false;
        v.advance(&i);
        assert_eq!(v.sweep, 0.0);
    }
}

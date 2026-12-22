// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The blips of a sonar display: what an active ping meets, what noises
//! reveal to a passive sonar, jamming, currents and creatures far away.
//! Rules: `docs/specs/machine-interfaces.md` §7.5, §7.6,
//! `docs/specs/sonar-level-content.md` §3.4–§3.8, §4.4.

use std::f32::consts::{PI, TAU};

use super::model::{
    SonarContact, SonarCurrentView, SonarDistantView, SonarEcho, SonarJammerView, SonarLine,
    SonarNoiseView,
};
use crate::color::Color;

/// Half the sector of a directional ping.
pub(super) const SECTOR: f32 = 15.0 * PI / 180.0;
const BLIP_DEFAULT: [[u8; 3]; 4] = [[0, 50, 160], [0, 133, 166], [2, 159, 30], [255, 255, 255]];
const BLIP_DOOR: [[u8; 3]; 4] = [[73, 78, 86], [66, 94, 100], [47, 115, 58], [255, 255, 255]];

// Matches original behaviour: §7.5 ping strengths (active 2, passive 0.5).
pub(super) const ACTIVE_PING_STRENGTH: f32 = 2.0;
const PASSIVE_PING_STRENGTH: f32 = 0.5;
/// More blips than this thin out the new ones (§4.4 step 1, §7.5).
const CROWDED: usize = 500;

/// Client-only randomness, U(0, 1).
pub(super) type Rand<'a> = &'a mut dyn FnMut() -> f32;

fn between(rand: Rand<'_>, lo: f32, hi: f32) -> f32 {
    lo + (hi - lo) * rand()
}

/// A vector of the given length in a random direction.
fn vector(rand: Rand<'_>, length: f32) -> [f32; 2] {
    let a = rand() * TAU;
    [a.cos() * length, a.sin() * length]
}

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn length(v: [f32; 2]) -> f32 {
    v[0].hypot(v[1])
}

/// The rotation of a blip that flies along `v` (y up).
fn heading(v: [f32; 2]) -> Option<f32> {
    Some((-v[1]).atan2(v[0]))
}

/// One blip on the display (§7.5–§7.6).
#[derive(Debug, Clone, Copy)]
pub(super) struct Blip {
    /// World position (px, y up).
    pub pos: [f32; 2],
    pub fade: f32,
    pub scale: f32,
    /// Size (default (0.5, 1)), velocity (world px/s), fixed rotation.
    pub size: [f32; 2],
    pub velocity: [f32; 2],
    pub rotation: Option<f32>,
    pub alpha: f32,
    pub kind: BlipKind,
}

/// Blip colour lists (§7.6 table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BlipKind {
    Default,
    Disruption,
    Destructible,
    Door,
    LongRange,
}

impl BlipKind {
    /// Every kind, in the order of [`Self::palettes`].
    const ALL: [Self; 5] = [
        Self::Default,
        Self::Disruption,
        Self::Destructible,
        Self::Door,
        Self::LongRange,
    ];

    /// The colours of every kind; index with `kind as usize`.
    pub fn palettes() -> [Vec<Color>; 5] {
        Self::ALL.map(Self::colors)
    }

    fn colors(self) -> Vec<Color> {
        let t = Color::rgba(0, 0, 0, 0);
        let solid = |list: [[u8; 3]; 4]| {
            let colors = list.map(|c| Color::rgba(c[0], c[1], c[2], 255));
            std::iter::once(t).chain(colors).collect()
        };
        match self {
            Self::Default => solid(BLIP_DEFAULT),
            Self::Door => solid(BLIP_DOOR),
            Self::Disruption => vec![
                t,
                Color::rgba(254, 68, 19, 255),
                Color::rgba(255, 220, 62, 255),
                Color::WHITE,
            ],
            Self::Destructible => vec![
                t,
                Color::rgba(94, 114, 73, 204),
                Color::rgba(255, 236, 151, 204),
                Color::rgba(242, 243, 194, 204),
            ],
            Self::LongRange => vec![t, t, Color::rgba(254, 68, 19, 204), t],
        }
    }
}

impl Blip {
    pub fn new(pos: [f32; 2], fade: f32, scale: f32, kind: BlipKind) -> Self {
        Self {
            pos,
            fade: fade.max(0.0),
            scale,
            size: [0.5, 1.0],
            velocity: [0.0; 2],
            rotation: None,
            alpha: 1.0,
            kind,
        }
    }
}

/// Where a ping's blips may appear.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Limit {
    /// An active ping: inside the display, and in the sector of a
    /// directional one (its direction).
    Display(Option<[f32; 2]>),
    /// A passive ping: in the sector the noise goes to (direction, width),
    /// all round without one.
    Noise(Option<([f32; 2], f32)>),
}

/// A ping's geometry on the display (§7.6 notation).
pub(super) struct PingGeometry {
    /// Transducer centre (world px).
    pub center: [f32; 2],
    /// Where the ping starts: the transducer centre, or a noise.
    pub source: [f32; 2],
    /// Display scale (display px per world px).
    pub scale: f32,
    /// Display radius R.
    pub radius: f32,
    /// Previous and current ping radius (display px).
    pub prev: f32,
    pub current: f32,
    /// Its range L (world px).
    pub range: f32,
    pub zoom: f32,
    pub strength: f32,
    pub limit: Limit,
}

/// The angle between two directions.
fn angle_between(a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = a[1].atan2(a[0]) - b[1].atan2(b[0]);
    ((d + PI).rem_euclid(TAU) - PI).abs()
}

impl PingGeometry {
    /// A blip at `pos` shows.
    fn shows(&self, pos: [f32; 2]) -> bool {
        match self.limit {
            Limit::Display(sector) => {
                let v = sub(pos, self.center);
                length(v) * self.scale <= self.radius
                    && sector.is_none_or(|dir| angle_between(v, dir) <= SECTOR)
            }
            Limit::Noise(sector) => sector.is_none_or(|(dir, width)| {
                angle_between(sub(pos, self.source), dir) <= width / 2.0
            }),
        }
    }
}

/// The directions something jams: unit vector from the transducer centre
/// and strength (§3.7).
#[derive(Debug, Clone, Default)]
pub(super) struct Jammed(Vec<([f32; 2], f32)>);

impl Jammed {
    /// A direction (unit) is blanked.
    pub fn blanks(&self, dir: [f32; 2]) -> bool {
        self.0.iter().any(|&(d, s)| dot(dir, d) > 1.0 - s)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The jammers of one active ping, with the noise around them; `sources`
    /// is counted once for each of the `pings` that run (§3.7).
    pub fn rebuild(
        &mut self,
        center: [f32; 2],
        sources: &[SonarJammerView],
        reach: f32,
        pings: usize,
        blips: &mut Vec<Blip>,
        rand: Rand<'_>,
    ) {
        self.0.clear();
        for _ in 0..pings {
            for j in sources {
                let to = sub(j.position, center);
                let d = length(to);
                if (j.limited && d > reach) || d <= 0.0 {
                    continue;
                }
                self.0.push((to.map(|v| v / d), j.mask));
                let s = j.strength.min(10.0);
                for _ in 0..(s * 10.0).ceil() as usize {
                    let off = rand() * 8000.0 * s;
                    let q = add(j.position, vector(rand, off));
                    if -dot(sub(q, center), to) > 1.0 - s {
                        continue;
                    }
                    let fade = 0.1 + 1.4 * s.min(1.0);
                    let scale = between(rand, 0.2, 1.0 + s);
                    blips.push(Blip::new(q, fade, scale, BlipKind::Disruption));
                }
            }
        }
    }
}

/// Point blips of one ping (§7.6): sources in the annulus prev² < D² <
/// current² (D = distance × display scale from the ping source); characters
/// skip D² > R²; the blip is offset by a random vector of exactly the
/// source's offset length, its fade clamp(fade, 0.1, p).
pub(super) fn point_blips(
    sources: &[SonarContact],
    g: &PingGeometry,
    blips: &mut Vec<Blip>,
    rand: Rand<'_>,
) {
    for c in sources {
        let d = length(sub(c.position, g.source)) * g.scale;
        if (c.radius_check && d > g.radius) || !(g.prev < d && d < g.current) {
            continue;
        }
        let pos = if c.offset > 0.0 {
            add(c.position, vector(rand, c.offset))
        } else {
            c.position
        };
        if g.shows(pos) {
            let fade = c.fade.clamp(0.1, g.strength);
            blips.push(Blip::new(pos, fade, c.scale, BlipKind::Default));
        }
    }
}

/// The line routine (`sonar-level-content.md` §4.4) of a ping. Adds blips
/// to `blips`.
pub(super) fn line_blips(
    line: &SonarLine,
    g: &PingGeometry,
    jammed: &Jammed,
    blips: &mut Vec<Blip>,
    rand: Rand<'_>,
) {
    let zoom = g.zoom.max(f32::EPSILON);
    let s = g.scale;
    let step = line.line_step / zoom;
    let mut column = line.z_step / zoom;
    let reach = g.range * s;
    let strength = line.strength.unwrap_or(g.strength);
    let (a, b) = if line.blur > 0.0 {
        (
            add(line.a, vector(rand, line.blur)),
            add(line.b, vector(rand, line.blur)),
        )
    } else {
        (line.a, line.b)
    };
    let len = length(sub(b, a));
    if len <= 0.0 || step <= 0.0 {
        return;
    }
    let along = sub(b, a).map(|v| v / len);
    let jitter = 150.0 / zoom;
    let square = (200.0 / zoom).trunc();
    let kind = match line.echo {
        SonarEcho::Plain => BlipKind::Default,
        SonarEcho::Destructible => BlipKind::Destructible,
        SonarEcho::Door => BlipKind::Door,
    };
    let mut x = 0.0;
    while x < len {
        let point = add(a, along.map(|v| v * x));
        x += step * between(rand, 0.8, 1.2);
        // 1. Throttle.
        if !blips.is_empty() && (rand() * blips.len() as f32) as usize > CROWDED {
            continue;
        }
        // 2. Farther than the range from the centre, whatever the zoom.
        let out = sub(point, g.center);
        let far = length(out);
        if far * s / zoom > g.radius || far <= 0.0 {
            continue;
        }
        // 3. The annulus in unzoomed display units (inclusive).
        let d = length(sub(point, g.source)) * s / zoom;
        if d < g.prev || d > g.current {
            continue;
        }
        // 4. The direction is jammed.
        let dir = out.map(|v| v / far);
        if jammed.blanks(dir) {
            continue;
        }
        let mut alpha = strength * between(rand, 1.5, 2.0);
        let mut z = 0.0f32;
        while z < g.radius - far * s {
            let pos = add(add(point, vector(rand, jitter)), dir.map(|v| v * z / s));
            // The sector of a noise does not hold back walls and doors
            // (§5.2).
            if !(g.shows(pos) || line.everywhere && matches!(g.limit, Limit::Noise(_))) {
                z += column;
                continue;
            }
            let fade = alpha * (1.0 - d / reach);
            let blip = Blip::new(pos, fade, 1.0 + (d + z) / g.radius, kind);
            blips.retain(|o| {
                !(o.fade < blip.fade
                    && (o.pos[0] - pos[0]).abs() < square
                    && (o.pos[1] - pos[1]).abs() < square)
            });
            blips.push(blip);
            // The step keeps growing over the whole line.
            column += 0.5 / zoom;
            alpha = if z == 0.0 {
                (alpha - 0.5).min(1.5)
            } else {
                alpha - 0.1
            };
            if alpha < 0.0 {
                break;
            }
            z += column;
        }
    }
}

/// What a noise reveals to a passive sonar at `center` with range `range`
/// (§7.5): the lines and contacts around it, and itself when it goes
/// towards the sonar.
pub(super) fn noise_blips(
    n: &SonarNoiseView,
    view: &PingGeometry,
    contacts: &[SonarContact],
    jammed: &Jammed,
    blips: &mut Vec<Blip>,
    rand: Rand<'_>,
) {
    if !blips.is_empty() && (rand() * blips.len() as f32) as usize >= CROWDED {
        return;
    }
    let g = PingGeometry {
        source: n.position,
        prev: 0.0,
        current: n.range * view.scale,
        strength: PASSIVE_PING_STRENGTH,
        limit: Limit::Noise(n.sector),
        ..*view
    };
    for line in &n.lines {
        line_blips(line, &g, jammed, blips, rand);
    }
    point_blips(contacts, &g, blips, rand);
    if g.shows(view.center) {
        let scale = (n.range / 2000.0).clamp(1.0, 5.0);
        blips.push(Blip::new(n.position, 1.0, scale, BlipKind::Default));
    }
}

/// The streaks of water currents (§3.4) and the spores of ballast flora
/// (§3.5) while `pings` active pings run; `reach`: how far each of them has
/// come (world px).
pub(super) fn current_blips(
    currents: &[SonarCurrentView],
    center: [f32; 2],
    reach: &[f32],
    blips: &mut Vec<Blip>,
    rand: Rand<'_>,
) {
    if reach.is_empty() {
        return;
    }
    let flows = |c: &&SonarCurrentView| dot(c.flow, c.flow) >= 1.0;
    for (i, c) in currents.iter().enumerate().filter(|(_, c)| flows(c)) {
        let speed = length(c.flow);
        if rand() >= speed / 1000.0 {
            continue;
        }
        let off = c.radius * rand();
        let q = add(c.position, vector(rand, off));
        let mut v = c.flow;
        for (_, other) in currents
            .iter()
            .enumerate()
            .filter(|&(k, o)| k != i && flows(&o))
        {
            let d = length(sub(q, other.position));
            if d < other.radius {
                let k = if other.falloff {
                    1.0 - d / other.radius
                } else {
                    1.0
                };
                v = add(v, other.flow.map(|x| x * k));
            }
        }
        let mut blip = Blip::new(q, between(rand, 0.5, 1.0), 1.0, BlipKind::Default);
        let k = between(rand, 1.0, 5.0);
        blip.velocity = v.map(|x| x * k);
        blip.size = [0.4 + 4.6 * speed / 500.0, 0.2];
        blip.rotation = heading(v);
        blips.push(blip);
    }
    for w in reach {
        for c in currents.iter().filter(|c| c.spores) {
            if length(sub(c.position, center)) >= w / 2.0 {
                continue;
            }
            let off = c.radius * rand();
            let q = add(c.position, vector(rand, off));
            let mut blip = Blip::new(q, between(rand, 0.1, 0.5), 0.5, BlipKind::Default);
            blip.rotation = Some(between(rand, -TAU, TAU));
            blip.velocity = vector(rand, 100.0);
            blips.push(blip);
        }
    }
}

/// Beyond the level's side edges streaks drift back towards it (§3.6);
/// `drift`: 0.001 × the distance outside, towards the level.
pub(super) fn drift_blip(
    drift: f32,
    center: [f32; 2],
    range: f32,
    blips: &mut Vec<Blip>,
    rand: Rand<'_>,
) {
    if rand() * 100.0 >= drift.abs() {
        return;
    }
    let off = rand() * range;
    let q = add(center, vector(rand, off));
    let mut blip = Blip::new(q, between(rand, 0.5, 1.0), 1.0, BlipKind::Default);
    blip.velocity = [drift * between(rand, 50.0, 100.0), 0.0];
    blip.size = [between(rand, 0.4, 5.0), 0.2];
    blip.rotation = Some(0.0);
    blips.push(blip);
}

/// The orange front of creatures too far for the display (§3.8).
pub(super) fn distant_blips(
    creatures: &[SonarDistantView],
    view: &PingGeometry,
    range: f32,
    blips: &mut Vec<Blip>,
    rand: Rand<'_>,
) {
    for c in creatures {
        let to = sub(c.position, view.center);
        let d = length(to);
        if d * view.scale <= view.radius || d > c.range {
            continue;
        }
        let turned = |a: f32| {
            let (sin, cos) = a.sin_cos();
            [
                (to[0] * cos - to[1] * sin) / d,
                (to[0] * sin + to[1] * cos) / d,
            ]
        };
        for _ in 0..c.mass.clamp(50.0, 200.0) as usize {
            let a = between(rand, -0.5, 0.5);
            let (out, back) = (turned(a), turned(-a).map(|v| -v));
            let speed = (between(rand, 8000.0, 15_000.0) / 2000.0).trunc() * 2000.0;
            let speed = speed - a * a * 10_000.0;
            let start = add(view.center, out.map(|v| v * range * 0.9));
            let fade = between(rand, 1.9, 2.1);
            let scale = between(rand, 1.0, 1.5);
            let mut blip = Blip::new(start, fade, scale, BlipKind::LongRange);
            blip.velocity = back.map(|v| v * speed);
            blip.rotation = heading(back);
            blip.alpha = ((c.range - d) / c.range).powi(2);
            blip.size = [0.5, 5.0];
            blips.push(blip);
        }
    }
}

/// xorshift64*: client-only randomness (blip jitter, distortion).
pub(super) fn next_rand(state: &mut u64) -> f32 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    let v = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
    (v >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Display radius 500 for a range of 10 000 at zoom 1: S = 0.05.
    fn ping() -> PingGeometry {
        PingGeometry {
            center: [0.0; 2],
            source: [0.0; 2],
            scale: 0.05,
            radius: 500.0,
            prev: 0.0,
            current: 250.0,
            range: 10_000.0,
            zoom: 1.0,
            strength: ACTIVE_PING_STRENGTH,
            limit: Limit::Display(None),
        }
    }

    /// A wall 4000 px below the transducer, 8000 px long.
    fn wall(echo: SonarEcho) -> SonarLine {
        SonarLine {
            a: [-4000.0, -4000.0],
            b: [4000.0, -4000.0],
            line_step: 350.0,
            z_step: 3.0,
            echo,
            ..SonarLine::default()
        }
    }

    fn blips_of(line: &SonarLine, g: &PingGeometry, jammed: &Jammed) -> Vec<Blip> {
        let mut state = 7u64;
        let mut out = Vec::new();
        line_blips(line, g, jammed, &mut out, &mut || next_rand(&mut state));
        out
    }

    #[test]
    fn a_line_walks_the_ping_annulus() {
        let none = Jammed::default();
        let blips = blips_of(&wall(SonarEcho::Destructible), &ping(), &none);
        assert!(!blips.is_empty());
        for b in &blips {
            assert_eq!(b.kind, BlipKind::Destructible);
            // Inside the display, below the transducer (columns go
            // outward from the wall), fade ≤ p × 2 (α starts at p × U(1.5, 2)).
            assert!(length(b.pos) * 0.05 <= 500.0 + 1e-3);
            assert!(b.pos[1] < -4000.0 + 151.0);
            assert!(b.fade <= 4.0 && b.scale >= 1.0);
        }
        // Points beyond the current radius (5000 px world) make nothing.
        let far = SonarLine {
            a: [-1000.0, -6000.0],
            b: [1000.0, -6000.0],
            ..wall(SonarEcho::Plain)
        };
        assert!(blips_of(&far, &ping(), &none).is_empty());
    }

    /// SN1: a hull outline echoes with strength 1, a door in its own
    /// colours.
    #[test]
    fn submarines_echo_weaker_than_rock() {
        let none = Jammed::default();
        let hull = SonarLine {
            strength: Some(1.0),
            ..wall(SonarEcho::Plain)
        };
        let blips = blips_of(&hull, &ping(), &none);
        assert!(!blips.is_empty() && blips.iter().all(|b| b.fade <= 2.0));
        let door = blips_of(&wall(SonarEcho::Door), &ping(), &none);
        assert!(door.iter().all(|b| b.kind == BlipKind::Door));
        // Every kind has its own colours (SN7: destructible ice too).
        let palettes = BlipKind::palettes();
        for (i, k) in BlipKind::ALL.iter().enumerate() {
            assert_eq!(*k as usize, i);
            assert!(palettes.iter().filter(|p| **p == palettes[i]).count() == 1);
        }
    }

    /// SN8: a jammer blanks its direction and puts noise around itself.
    #[test]
    fn jammers_blank_their_direction() {
        let mut jammed = Jammed::default();
        let mut noise = Vec::new();
        let mut state = 7u64;
        let jammer = |mask: f32, y: f32| SonarJammerView {
            position: [0.0, y],
            strength: 1.0,
            mask,
            limited: true,
        };
        let mut rebuild = |j: SonarJammerView, jammed: &mut Jammed| {
            noise.clear();
            let mut rand = || next_rand(&mut state);
            jammed.rebuild([0.0; 2], &[j], 5000.0, 1, &mut noise, &mut rand);
            noise.len()
        };
        let made = rebuild(jammer(1.0, -3000.0), &mut jammed);
        assert!((1..=10).contains(&made), "{made}");
        assert!(jammed.blanks([0.0, -1.0]) && !jammed.blanks([0.0, 1.0]));
        assert!(blips_of(&wall(SonarEcho::Plain), &ping(), &jammed).is_empty());
        // A creature makes noise but blanks nothing; one too far away does
        // neither.
        assert!(rebuild(jammer(0.0, -3000.0), &mut jammed) > 0);
        assert!(!jammed.blanks([0.0, -1.0]));
        assert_eq!(rebuild(jammer(1.0, -6000.0), &mut jammed), 0);
    }

    /// SN9: the worked example of §3.4 and the drift of §3.6.
    #[test]
    fn currents_and_the_level_edge_make_streaks() {
        let vent = SonarCurrentView {
            position: [100.0, 0.0],
            radius: 300.0,
            flow: [0.0, 200.0],
            falloff: true,
            spores: false,
        };
        let mut state = 7u64;
        let mut rand = || next_rand(&mut state);
        let mut blips = Vec::new();
        for _ in 0..1000 {
            current_blips(&[vent], [0.0; 2], &[1000.0], &mut blips, &mut rand);
        }
        assert!((150..250).contains(&blips.len()), "{}", blips.len());
        let b = &blips[0];
        assert!((b.size[0] - 2.24).abs() < 1e-5 && b.size[1] == 0.2);
        assert!((200.0..=1000.0).contains(&b.velocity[1]) && b.velocity[0].abs() < 1e-3);
        // Without an active ping nothing shows.
        blips.clear();
        current_blips(&[vent], [0.0; 2], &[], &mut blips, &mut rand);
        for _ in 0..1000 {
            drift_blip(0.0, [0.0; 2], 1000.0, &mut blips, &mut rand);
        }
        assert!(blips.is_empty());
        for _ in 0..1000 {
            drift_blip(-20.0, [0.0; 2], 1000.0, &mut blips, &mut rand);
        }
        assert!((150..250).contains(&blips.len()), "{}", blips.len());
        assert!(blips.iter().all(|b| b.velocity[0] < 0.0));
    }

    /// §7.5: a noise shows itself and the walls around it; one that goes
    /// the other way shows only what lies there.
    #[test]
    fn noises_reveal_their_surroundings() {
        let view = ping();
        let mut state = 7u64;
        let mut hear = |sector: Option<([f32; 2], f32)>| {
            let noise = SonarNoiseView {
                position: [0.0, -3500.0],
                range: 3000.0,
                sector,
                lines: vec![wall(SonarEcho::Plain)],
            };
            let mut blips = Vec::new();
            let mut rand = || next_rand(&mut state);
            noise_blips(
                &noise,
                &view,
                &[],
                &Jammed::default(),
                &mut blips,
                &mut rand,
            );
            let own = blips.iter().any(|b| b.pos == [0.0, -3500.0]);
            (own, blips.len())
        };
        let (own, all) = hear(None);
        assert!(own && all > 3);
        let (own, below) = hear(Some(([0.0, -1.0], 1.0)));
        assert!(!own && below > 0 && below < all);
    }

    /// §3.8: 0.9 × the range away, coming in; fainter the farther.
    #[test]
    fn huge_creatures_show_from_afar() {
        let far = |x: f32| SonarDistantView {
            position: [x, 0.0],
            mass: 1000.0,
            range: 30_000.0,
        };
        let mut state = 7u64;
        let mut rand = || next_rand(&mut state);
        let mut blips = Vec::new();
        let creatures = [far(15_000.0), far(5000.0), far(31_000.0)];
        distant_blips(&creatures, &ping(), 10_000.0, &mut blips, &mut rand);
        assert_eq!(blips.len(), 200, "only the first");
        for b in &blips {
            assert!((length(b.pos) - 9000.0).abs() < 1.0);
            assert!(b.velocity[0] < 0.0 && (b.alpha - 0.25).abs() < 1e-5);
        }
    }

    /// §7.6 worked examples: a depth charge (sonar size 5) under an
    /// active ping gives fade 2, scale 0.5, exactly 5 px away; a 70-mass
    /// simplified creature gives fade 2 and scale 2; a 0.05-mass limb fade
    /// and scale 0.1.
    #[test]
    fn point_blip_worked_examples() {
        let g = PingGeometry {
            scale: 1.0,
            radius: 1000.0,
            current: 500.0,
            ..ping()
        };
        let of = |sources: &[SonarContact]| {
            let mut out = Vec::new();
            point_blips(sources, &g, &mut out, &mut || 0.25);
            out
        };
        let charge = SonarContact {
            position: [100.0, 0.0],
            offset: 5.0,
            fade: 5.0,
            scale: (5.0f32 * 0.1).clamp(0.1, 10.0),
            radius_check: false,
        };
        let b = of(&[charge]);
        assert_eq!((b.len(), b[0].fade, b[0].scale), (1, 2.0, 0.5));
        assert!((length(sub(b[0].pos, [100.0, 0.0])) - 5.0).abs() < 1e-4);
        let creature = SonarContact {
            position: [200.0, 0.0],
            offset: 0.0,
            fade: 70.0,
            scale: (70.0f32 * 0.03).clamp(0.1, 2.0),
            radius_check: true,
        };
        let limb = SonarContact {
            position: [0.0, 300.0],
            offset: 0.005,
            fade: 0.05,
            scale: (0.05f32 * 0.1).clamp(0.1, 2.0),
            radius_check: true,
        };
        let b = of(&[creature, limb]);
        assert_eq!((b[0].fade, b[0].scale, b[0].pos), (2.0, 2.0, [200.0, 0.0]));
        assert_eq!((b[1].fade, b[1].scale), (0.1, 0.1));
        // Outside the annulus: nothing.
        let far = SonarContact {
            position: [600.0, 0.0],
            ..creature
        };
        assert!(of(&[far]).is_empty());
    }
}

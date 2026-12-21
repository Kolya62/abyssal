// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The pure rules of docking ports: data, door choice, the adjacent-port
//! search, the docking direction, offsets, the soft-phase nudge and the
//! docking hull geometry. Nothing here touches the ECS world, so every rule
//! is unit-tested with plain numbers.
//!
//! Rules: `docs/specs/docking-port.md` §1.1, §2.2, §3, §4, §6, §6.1, §8.1,
//! §8.2.

use abyssal_xml::Element;
use abyssal_xml::values;

use crate::Rect;

// Matches original behaviour: docking-port.md §17 constants.
/// Docking cooldown after a dock or undock (s).
pub const COOLDOWN: f32 = 0.1;
/// Longest soft phase before the port locks anyway (s).
pub const FORCE_LOCK_TIME: f32 = 1.0;
/// Squared anchor distance (m²) below which the soft phase locks.
pub const LOCK_DISTANCE_SQUARED: f32 = 0.04 * 0.04;
/// Lerp rate of the docking state (per second).
pub const STATE_RATE: f32 = 10.0;
/// Docking state below which an unpartnered port reads as undocked.
pub const STATE_UNDOCKED: f32 = 0.01;
/// Docking state from which obstructed waypoints are refreshed.
pub const STATE_WAYPOINTS: f32 = 0.99;
/// Distance joint length (m), frequency (Hz) and damping ratio.
pub const DISTANCE_JOINT: (f32, f32, f32) = (0.01, 1.0, 0.8);
/// Weld joint frequency (Hz).
pub const WELD_FREQUENCY: f32 = 1.0;
/// Hull search slack and hull expansion (px).
pub const SLACK: i32 = 5;
/// Largest hull extension before hull creation gives up (px).
pub const MAX_EXTENSION: i32 = 100;
/// Edge body friction.
pub const EDGE_FRICTION: f32 = 0.5;
/// Score multiplier of non-interactable ports in the adjacent search.
pub const NON_INTERACTABLE_PENALTY: f32 = 2.0;

/// `ForceDockingDirection` (§1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ForceDir {
    /// Not forced.
    #[default]
    None,
    /// Up (+1 on a vertical port).
    Top,
    /// Down (−1 on a vertical port).
    Bottom,
    /// Left (−1 on a horizontal port).
    Left,
    /// Right (+1 on a horizontal port).
    Right,
}

impl ForceDir {
    /// Parses the enum name (case ignored); unknown names give `None`.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => Self::None,
        }
    }

    /// The direction it forces: Right/Top +1, Left/Bottom −1, None 0.
    pub fn value(self) -> i32 {
        match self {
            Self::None => 0,
            Self::Top | Self::Right => 1,
            Self::Bottom | Self::Left => -1,
        }
    }
}

/// The `<DockingPort>` data of an item (§1.1): prefab values, then the
/// saved element's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockingDef {
    /// `DistanceTolerance` (px).
    pub tolerance: [f32; 2],
    /// `DockedDistance` (px, before the item scale).
    pub docked_distance: f32,
    /// `IsHorizontal`.
    pub horizontal: bool,
    /// `MainDockingPort`.
    pub main: bool,
    /// `ApplyEffectsOnDocking`.
    pub apply_effects: bool,
    /// `ForceDockingDirection`.
    pub force: ForceDir,
    /// `WasDocked`.
    pub was_docked: bool,
}

impl Default for DockingDef {
    fn default() -> Self {
        Self {
            tolerance: [32.0, 32.0],
            docked_distance: 32.0,
            horizontal: true,
            main: false,
            apply_effects: true,
            force: ForceDir::None,
            was_docked: false,
        }
    }
}

impl DockingDef {
    /// Reads the prefab element, then the saved component element (when
    /// the item has one).
    pub fn parse(prefab: &Element, saved: Option<&Element>) -> Self {
        let mut def = Self::default();
        def.apply(prefab);
        if let Some(s) = saved {
            def.apply(s);
        }
        def
    }

    fn apply(&mut self, el: &Element) {
        for (name, value) in &el.attributes {
            let v = value.trim();
            match name.to_ascii_lowercase().as_str() {
                "distancetolerance" => {
                    if let Ok(t) = values::parse_vec2(v) {
                        self.tolerance = t;
                    }
                }
                "dockeddistance" => {
                    if let Ok(d) = values::parse_f32(v) {
                        self.docked_distance = d;
                    }
                }
                "ishorizontal" => self.horizontal = values::parse_serialized_bool(v),
                "maindockingport" => self.main = values::parse_serialized_bool(v),
                "applyeffectsondocking" => self.apply_effects = values::parse_serialized_bool(v),
                "forcedockingdirection" => self.force = ForceDir::parse(v),
                "wasdocked" => self.was_docked = values::parse_serialized_bool(v),
                _ => {}
            }
        }
    }
}

/// `lerp(a, b, t)` without clamping t (§6).
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The integer sign of a float (0 for 0).
pub fn sign(v: f32) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// The component of a vector on a port's axis: x for horizontal ports,
/// y for hatches.
pub fn axis(horizontal: bool, v: [f32; 2]) -> f32 {
    if horizontal { v[0] } else { v[1] }
}

// ---------------------------------------------------------------------------
// §2.2 door search
// ---------------------------------------------------------------------------

/// A door candidate of the door search, in item-list order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorCandidate {
    /// Local centre of the door item.
    pub position: [f32; 2],
    /// The door is a hatch (its leaf lies horizontally).
    pub hatch: bool,
    /// The door is in the port's editor links.
    pub linked: bool,
}

/// §2.2 step 1: the index of the port's door among `doors`. `port` is the
/// port's local centre, `size` its prefab sprite size × prefab scale.
/// Only doors of the opposite orientation qualify (a horizontal port pairs
/// with an ordinary door, a hatch with a hatch door); the closest in y
/// within half the width wins, later equal distances win, a linked door is
/// always close enough.
pub fn find_door(
    port: [f32; 2],
    horizontal: bool,
    size: [f32; 2],
    doors: &[DoorCandidate],
) -> Option<usize> {
    let half_width = size[0] / 2.0;
    let mut best_y = size[1] / 2.0;
    let mut found = None;
    for (i, d) in doors.iter().enumerate() {
        // A horizontal port wants a vertical door (not a hatch).
        if d.hatch != !horizontal {
            continue;
        }
        let mut yd = (d.position[1] - port[1]).abs();
        if d.linked {
            yd = yd.min(best_y);
        } else if (d.position[0] - port[0]).abs() > half_width {
            continue;
        }
        if yd <= best_y {
            found = Some(i);
            best_y = yd;
        }
    }
    found
}

// ---------------------------------------------------------------------------
// §3 adjacent port
// ---------------------------------------------------------------------------

/// A port as the adjacent search sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortCandidate {
    /// World position of the item.
    pub position: [f32; 2],
    /// Submarine index.
    pub sub: Option<usize>,
    /// `IsHorizontal`.
    pub horizontal: bool,
    /// The item can be interacted with.
    pub interactable: bool,
}

/// §3: the index (in `ports`, the global port list) of the port adjacent to
/// `ports[me]` within its tolerance; docked ports are not skipped.
pub fn adjacent(ports: &[PortCandidate], me: usize, tolerance: [f32; 2]) -> Option<usize> {
    let p = ports.get(me)?;
    let mut best: Option<(f32, usize)> = None;
    for (i, q) in ports.iter().enumerate() {
        if i == me || q.sub == p.sub || q.horizontal != p.horizontal {
            continue;
        }
        let dx = (q.position[0] - p.position[0]).abs();
        let dy = (q.position[1] - p.position[1]).abs();
        if dx > tolerance[0] || dy > tolerance[1] {
            continue;
        }
        let mut score = dx + dy;
        if !q.interactable {
            score *= NON_INTERACTABLE_PENALTY;
        }
        if best.is_none_or(|(b, _)| score < b) {
            best = Some((score, i));
        }
    }
    best.map(|(_, i)| i)
}

// ---------------------------------------------------------------------------
// §4 direction and offsets
// ---------------------------------------------------------------------------

/// What the direction rules read of one port.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DirInput {
    /// `ForceDockingDirection`.
    pub force: ForceDir,
    /// The stored direction.
    pub dir: i32,
    /// Rule 4 for this port: sign(door − largest hull of its door gap) on
    /// the axis, when the port has a door whose gap has links.
    pub door_sign: Option<i32>,
    /// World position of the item.
    pub position: [f32; 2],
    /// World position of its submarine, if it has one.
    pub sub_position: Option<[f32; 2]>,
}

/// §4.1: the docking direction of `p` (towards `q` when given).
pub fn direction(p: &DirInput, q: Option<&DirInput>, horizontal: bool) -> i32 {
    if p.force != ForceDir::None {
        return p.force.value();
    }
    if let Some(q) = q
        && q.force != ForceDir::None
    {
        return -q.force.value();
    }
    if p.dir != 0 {
        return p.dir;
    }
    if let Some(s) = p.door_sign {
        return s;
    }
    if let Some(q) = q {
        // Rule 5: sign(hull − Q's door) = −(Q's own door sign).
        if let Some(s) = q.door_sign {
            return -s;
        }
        let s = sign(axis(
            horizontal,
            [q.position[0] - p.position[0], q.position[1] - p.position[1]],
        ));
        if s != 0 {
            return s;
        }
    }
    if let Some(sp) = p.sub_position {
        return sign(axis(
            horizontal,
            [p.position[0] - sp[0], p.position[1] - sp[1]],
        ));
    }
    0
}

/// §4.2 `offsetFrom`: axis unit × dir × `DockedDistance` × item scale (px).
pub fn offset_from(horizontal: bool, dir: i32, docked_distance: f32, scale: f32) -> [f32; 2] {
    let d = dir as f32 * docked_distance * scale;
    if horizontal { [d, 0.0] } else { [0.0, d] }
}

// ---------------------------------------------------------------------------
// §6.1 nudge
// ---------------------------------------------------------------------------

/// One body of the nudge: velocity (m/s), mass (kg), dynamic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NudgeBody {
    /// Linear velocity.
    pub velocity: [f32; 2],
    /// Mass.
    pub mass: f32,
    /// Dynamic body.
    pub dynamic: bool,
}

/// §6.1: the new velocities of P's sub and the partner's sub, given the
/// anchor difference `d` (anchor B − anchor A, m).
pub fn nudge(p: NudgeBody, q: NudgeBody, d: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let total = p.mass + q.mass;
    let (r1, r2) = if !p.dynamic {
        (0.0, 1.0)
    } else if !q.dynamic {
        (1.0, 0.0)
    } else if total > 0.0 {
        (q.mass / total, p.mass / total)
    } else {
        (0.5, 0.5)
    };
    let rel = [q.velocity[0] - p.velocity[0], q.velocity[1] - p.velocity[1]];
    let len = d[0].hypot(d[1]);
    let want = if len > 0.0 {
        [d[0] / len, d[1] / len]
    } else {
        [0.0, 0.0]
    };
    let vp = [
        p.velocity[0] + (rel[0] + want[0]) * r1,
        p.velocity[1] + (rel[1] + want[1]) * r1,
    ];
    let vq = [
        q.velocity[0] + (-rel[0] - want[0]) * r2,
        q.velocity[1] + (-rel[1] - want[1]) * r2,
    ];
    (vp, vq)
}

// ---------------------------------------------------------------------------
// §8 docking hull geometry
// ---------------------------------------------------------------------------

/// A hull as the hull geometry scan sees it: its world rect and side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScanHull {
    /// World rect (Y = top edge).
    pub rect: Rect,
    /// Submarine index.
    pub sub: usize,
}

/// Everything §8.1/§8.2 creates, in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HullGeometry {
    /// The two docking hull rects: index 0 = left (horizontal) / lower
    /// (vertical).
    pub rects: [Rect; 2],
    /// The submarine of each rect.
    pub subs: [usize; 2],
    /// P (the locking port) ended up at index 1.
    pub swapped: bool,
    /// The outside blocker on `subs[0]`'s body: world centre and size.
    pub blocker: Option<([f32; 2], [f32; 2])>,
    /// The docking gap (belongs to `subs[0]`).
    pub gap: Rect,
}

/// Why hull creation gave up (§8.1 steps 4–5, §8.2 steps 4–6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HullFailure {
    /// No hull on one side.
    NoHull,
    /// A side would grow by more than 100 px.
    TooFar,
}

fn cx(r: &Rect) -> i32 {
    r.x + r.w / 2
}

fn cy(r: &Rect) -> i32 {
    r.y - r.h / 2
}

fn right(r: &Rect) -> i32 {
    r.x + r.w
}

fn bottom(r: &Rect) -> i32 {
    r.y - r.h
}

/// §8.1 / §8.2. `ports` are the world rects of P and Q, `subs` their
/// submarines, `sd` = int(`DockedDistance` / 2 × P's scale), `hulls` every
/// hull in global list order.
pub fn hull_geometry(
    horizontal: bool,
    ports: [Rect; 2],
    subs: [usize; 2],
    sd: i32,
    hulls: &[ScanHull],
) -> Result<HullGeometry, HullFailure> {
    if horizontal {
        horizontal_geometry(ports, subs, sd, hulls)
    } else {
        vertical_geometry(ports, subs, sd, hulls)
    }
}

fn horizontal_geometry(
    ports: [Rect; 2],
    subs: [usize; 2],
    sd: i32,
    hulls: &[ScanHull],
) -> Result<HullGeometry, HullFailure> {
    let (mut r, s, swapped) = if cx(&ports[0]) > cx(&ports[1]) {
        ([ports[1], ports[0]], [subs[1], subs[0]], true)
    } else {
        (ports, subs, false)
    };
    r[0] = Rect {
        x: cx(&r[0]),
        y: r[0].y,
        w: sd,
        h: r[0].h,
    };
    r[1] = Rect {
        x: cx(&r[1]) - sd,
        y: r[1].y,
        w: sd,
        h: r[1].h,
    };
    let overlaps = |h: &Rect, p: &Rect| h.y - SLACK >= bottom(p) && bottom(h) + SLACK <= p.y;
    let mut left_right: Option<i32> = None;
    let mut right_left: Option<i32> = None;
    for h in hulls {
        if h.sub == s[0] && overlaps(&h.rect, &r[0]) && cx(&h.rect) <= cx(&r[0]) {
            left_right = Some(left_right.map_or(right(&h.rect), |v| v.max(right(&h.rect))));
        }
        if h.sub == s[1] && overlaps(&h.rect, &r[1]) && cx(&h.rect) >= cx(&r[1]) {
            right_left = Some(right_left.map_or(h.rect.x, |v| v.min(h.rect.x)));
        }
    }
    let (Some(left_right), Some(right_left)) = (left_right, right_left) else {
        return Err(HullFailure::NoHull);
    };
    let ld = (r[0].x - left_right) + SLACK;
    if ld > 0 {
        if ld > MAX_EXTENSION {
            return Err(HullFailure::TooFar);
        }
        r[0].x -= ld;
        r[0].w += ld;
    }
    let rd = (right_left - right(&r[1])) + SLACK;
    if rd > 0 {
        if rd > MAX_EXTENSION {
            return Err(HullFailure::TooFar);
        }
        r[1].w += rd;
    }
    for x in &mut r {
        x.x -= SLACK;
        x.w += 2 * SLACK;
    }
    let blocker = (
        [right(&r[0]) as f32, (r[0].y - r[0].h / 2) as f32],
        [(r[0].w + r[1].w) as f32, r[0].h as f32],
    );
    let gap = Rect {
        x: right(&r[0]) - 2,
        y: r[0].y,
        w: 4,
        h: r[0].h,
    };
    Ok(HullGeometry {
        rects: r,
        subs: s,
        swapped,
        blocker: Some(blocker),
        gap,
    })
}

fn vertical_geometry(
    ports: [Rect; 2],
    subs: [usize; 2],
    sd: i32,
    hulls: &[ScanHull],
) -> Result<HullGeometry, HullFailure> {
    let (mut r, s, swapped) = if cy(&ports[0]) > cy(&ports[1]) {
        ([ports[1], ports[0]], [subs[1], subs[0]], true)
    } else {
        (ports, subs, false)
    };
    r[0] = Rect {
        x: r[0].x,
        y: r[0].y - r[0].h / 2 + sd,
        w: r[0].w,
        h: sd,
    };
    r[1] = Rect {
        x: r[1].x,
        y: r[1].y - r[1].h / 2,
        w: r[1].w,
        h: sd,
    };
    let overlaps = |h: &Rect, p: &Rect| right(h) - SLACK >= p.x && h.x + SLACK <= right(p);
    let mut lower_top: Option<i32> = None;
    let mut upper_bottom: Option<i32> = None;
    for h in hulls {
        if h.sub == s[0] && overlaps(&h.rect, &r[0]) && cy(&h.rect) <= r[0].y - r[0].h / 2 {
            lower_top = Some(lower_top.map_or(h.rect.y, |v| v.max(h.rect.y)));
        }
        if h.sub == s[1] && overlaps(&h.rect, &r[1]) && cy(&h.rect) >= r[1].y - r[1].h / 2 {
            upper_bottom = Some(upper_bottom.map_or(bottom(&h.rect), |v| v.min(bottom(&h.rect))));
        }
    }
    let (Some(lower_top), Some(upper_bottom)) = (lower_top, upper_bottom) else {
        return Err(HullFailure::NoHull);
    };
    let lo = (bottom(&r[0]) - lower_top) + SLACK;
    if lo > 0 {
        if lo > MAX_EXTENSION {
            return Err(HullFailure::TooFar);
        }
        r[0].h += lo;
    }
    let up = (upper_bottom - r[1].y) + SLACK;
    if up > 0 {
        if up > MAX_EXTENSION {
            return Err(HullFailure::TooFar);
        }
        r[1].y += up;
        r[1].h += up;
    }
    let mid = (bottom(&r[1]) - r[0].y) + 2;
    if mid > MAX_EXTENSION {
        return Err(HullFailure::TooFar);
    }
    if mid > 0 {
        // Matches original behaviour: the lower hull grows at its bottom
        // (§19 quirk 5).
        r[0].h += mid / 2 + 1;
        r[1].y -= mid / 2 + 1;
        r[1].h += mid / 2 + 1;
    }
    for x in &mut r {
        x.y += SLACK;
        x.h += 2 * SLACK;
    }
    let blocker = (
        [(r[0].x + r[0].w / 2) as f32, r[0].y as f32],
        [r[0].w as f32, (r[0].h + r[1].h) as f32],
    );
    let gap = Rect {
        x: r[0].x,
        y: r[0].y + 2,
        w: r[0].w,
        h: 4,
    };
    Ok(HullGeometry {
        rects: r,
        subs: s,
        swapped,
        blocker: Some(blocker),
        gap,
    })
}

/// §8.3 step 2: the docking gap's two links in order: horizontal left
/// first (by world rect x), vertical upper first (by world rect y).
/// Returns the order of `rects` indices.
pub fn gap_link_order(horizontal: bool, rects: &[Rect; 2]) -> [usize; 2] {
    let first = if horizontal {
        usize::from(rects[1].x < rects[0].x)
    } else {
        usize::from(rects[1].y > rects[0].y)
    };
    [first, 1 - first]
}

/// §8.3 step 3: which docking hull (index into the geometry rects) a door
/// gap on one side gets: horizontal: the left one if the door gap's centre
/// x is left of the docking gap's, else the right one; vertical: the upper
/// one if its centre y is above the docking gap's, else the lower one.
/// `order` is [`gap_link_order`]'s result.
pub fn door_gap_side(
    horizontal: bool,
    door_gap: [f32; 2],
    docking_gap: [f32; 2],
    order: [usize; 2],
) -> usize {
    let first = if horizontal {
        door_gap[0] < docking_gap[0]
    } else {
        door_gap[1] > docking_gap[1]
    };
    if first { order[0] } else { order[1] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn data_defaults_and_saved_values() {
        let prefab = abyssal_xml::Document::parse(
            r#"<DockingPort IsHorizontal="false" DistanceTolerance="64,200" DockedDistance="172"/>"#,
        )
        .expect("test value");
        let saved = abyssal_xml::Document::parse(
            r#"<DockingPort MainDockingPort="True" ForceDockingDirection="Bottom" WasDocked="true"/>"#,
        )
        .expect("test value");
        let d = DockingDef::parse(&prefab.root, Some(&saved.root));
        assert!(!d.horizontal);
        assert_eq!(d.tolerance, [64.0, 200.0]);
        assert_eq!(d.docked_distance, 172.0);
        assert!(d.main && d.was_docked && d.apply_effects);
        assert_eq!(d.force, ForceDir::Bottom);
        assert_eq!(d.force.value(), -1);
        let empty = abyssal_xml::Document::parse("<DockingPort/>").expect("test value");
        assert_eq!(DockingDef::parse(&empty.root, None), DockingDef::default());
        assert_eq!(ForceDir::parse("RIGHT").value(), 1);
        assert_eq!(ForceDir::parse("sideways"), ForceDir::None);
    }

    #[test]
    fn door_search_rules() {
        // Vanilla hatch: 256×224 × 0.5 → half width 64, initial best 56.
        let size = [128.0, 112.0];
        let door = |x: f32, y: f32, hatch: bool, linked: bool| DoorCandidate {
            position: [x, y],
            hatch,
            linked,
        };
        // A hatch port takes hatch doors only; nearest in y wins.
        let doors = [
            door(0.0, 10.0, false, false),
            door(0.0, 30.0, true, false),
            door(10.0, 5.0, true, false),
            door(100.0, 0.0, true, false),
        ];
        assert_eq!(find_door([0.0, 0.0], false, size, &doors), Some(2));
        // Equal distances: the later door wins.
        let doors = [door(0.0, 5.0, true, false), door(0.0, -5.0, true, false)];
        assert_eq!(find_door([0.0, 0.0], false, size, &doors), Some(1));
        // A linked door is accepted even far away; beyond 56 in y nothing.
        let doors = [door(500.0, 500.0, true, true), door(0.0, 60.0, true, false)];
        assert_eq!(find_door([0.0, 0.0], false, size, &doors), Some(0));
        assert_eq!(find_door([0.0, 0.0], false, size, &doors[1..]), None);
        // A horizontal port pairs with ordinary doors.
        let doors = [door(0.0, 0.0, true, false), door(0.0, 3.0, false, false)];
        assert_eq!(find_door([0.0, 0.0], true, [113.0, 209.0], &doors), Some(1));
    }

    #[test]
    fn adjacent_search_rules() {
        let port = |x: f32, y: f32, sub: usize, interactable: bool| PortCandidate {
            position: [x, y],
            sub: Some(sub),
            horizontal: false,
            interactable,
        };
        let ports = [
            port(0.0, 0.0, 0, true),
            port(10.0, 150.0, 1, true),
            port(0.0, 100.0, 2, false),
            port(5.0, 100.0, 0, true),
            port(70.0, 0.0, 3, true),
            port(0.0, 120.0, 4, true),
        ];
        // Same sub and beyond the tolerance skipped; the non-interactable
        // port's 100 doubles to 200, so 120 wins over it.
        assert_eq!(adjacent(&ports, 0, [64.0, 200.0]), Some(5));
        // Ties keep the earlier port.
        let ports = [
            port(0.0, 0.0, 0, true),
            port(0.0, 50.0, 1, true),
            port(0.0, -50.0, 2, true),
        ];
        assert_eq!(adjacent(&ports, 0, [64.0, 200.0]), Some(1));
        let mut other = ports;
        other[1].horizontal = true;
        assert_eq!(adjacent(&other, 0, [64.0, 200.0]), Some(2));
    }

    #[test]
    fn direction_rules_in_order() {
        let base = DirInput {
            position: [0.0, 0.0],
            sub_position: Some([0.0, 10.0]),
            ..DirInput::default()
        };
        let q = DirInput {
            position: [0.0, 50.0],
            ..DirInput::default()
        };
        // 1. forced.
        let p = DirInput {
            force: ForceDir::Bottom,
            door_sign: Some(1),
            ..base
        };
        assert_eq!(direction(&p, Some(&q), false), -1);
        // 2. partner forced (negated).
        let qf = DirInput {
            force: ForceDir::Bottom,
            ..q
        };
        assert_eq!(direction(&base, Some(&qf), false), 1);
        // 3. kept.
        let kept = DirInput { dir: -1, ..base };
        assert_eq!(direction(&kept, Some(&q), false), -1);
        // 4. own door.
        let door = DirInput {
            door_sign: Some(-1),
            ..base
        };
        assert_eq!(direction(&door, Some(&q), false), -1);
        // 5. partner door (negated).
        let qd = DirInput {
            door_sign: Some(1),
            ..q
        };
        assert_eq!(direction(&base, Some(&qd), false), -1);
        // 6. relative position.
        assert_eq!(direction(&base, Some(&q), false), 1);
        // 7. relative to the own sub (no partner, or coincident ports).
        assert_eq!(direction(&base, None, false), -1);
        let same = DirInput {
            position: [0.0, 0.0],
            ..q
        };
        assert_eq!(direction(&base, Some(&same), false), -1);
        // 8. nothing.
        let bare = DirInput::default();
        assert_eq!(direction(&bare, None, true), 0);
        assert_eq!(offset_from(false, 1, 172.0, 0.5), [0.0, 86.0]);
        assert_eq!(offset_from(true, -1, 172.0, 0.5), [-86.0, 0.0]);
    }

    #[test]
    fn nudge_example() {
        // §18.4: masses 1:3, at rest, d along +y.
        let p = NudgeBody {
            velocity: [0.0, 0.0],
            mass: 1.0,
            dynamic: true,
        };
        let q = NudgeBody { mass: 3.0, ..p };
        let (vp, vq) = nudge(p, q, [0.0, 0.5]);
        assert_eq!(vp, [0.0, 0.75]);
        assert_eq!(vq, [0.0, -0.25]);
        // A static partner: P takes the whole correction.
        let s = NudgeBody {
            dynamic: false,
            ..q
        };
        let (vp, vq) = nudge(p, s, [0.0, 0.5]);
        assert_eq!(vp, [0.0, 1.0]);
        assert_eq!(vq, [0.0, 0.0]);
        // P static: the partner moves.
        let (vp, vq) = nudge(
            NudgeBody {
                dynamic: false,
                ..p
            },
            q,
            [0.0, 0.5],
        );
        assert_eq!(vp, [0.0, 0.0]);
        assert_eq!(vq, [0.0, -1.0]);
    }

    /// §18.1 world numbers: KastrullDrone (sub 1) under Kastrull (sub 0).
    #[test]
    fn kastrull_drone_hulls() {
        let drone_port = rect(1332, -516, 128, 112);
        let kastrull_port = rect(1332, -430, 128, 112);
        let hulls = [
            ScanHull {
                rect: rect(576, -192, 1161, 259),
                sub: 0,
            },
            ScanHull {
                // Drone hull 125: local (−160, 152, 288, 222) + (1428, −733).
                rect: rect(1268, -581, 288, 222),
                sub: 1,
            },
        ];
        let g = hull_geometry(false, [drone_port, kastrull_port], [1, 0], 43, &hulls)
            .expect("test value");
        assert!(!g.swapped);
        assert_eq!(g.subs, [1, 0]);
        assert_eq!(g.rects[0], rect(1332, -524, 128, 69));
        assert_eq!(g.rects[1], rect(1332, -443, 128, 95));
        assert_eq!(g.gap, rect(1332, -522, 128, 4));
        assert_eq!(g.blocker, Some(([1396.0, -524.0], [128.0, 164.0])));
        // Gap links: upper (Kastrull) first.
        assert_eq!(gap_link_order(false, &g.rects), [1, 0]);
        // Drone door gap centre y −572.5 is below the docking gap's −524.
        assert_eq!(
            door_gap_side(false, [1396.0, -572.5], [1396.0, -524.0], [1, 0]),
            0
        );
        assert_eq!(
            door_gap_side(false, [1396.0, -479.5], [1396.0, -524.0], [1, 0]),
            1
        );
        // The locking port being the upper one swaps the pair.
        let g2 = hull_geometry(false, [kastrull_port, drone_port], [0, 1], 43, &hulls)
            .expect("test value");
        assert!(g2.swapped);
        assert_eq!(g2.rects, g.rects);
    }

    #[test]
    fn hull_failures() {
        let a = rect(0, 0, 128, 112);
        let b = rect(0, 86, 128, 112);
        // No hull below.
        let hulls = [ScanHull {
            rect: rect(-100, 400, 400, 200),
            sub: 1,
        }];
        assert_eq!(
            hull_geometry(false, [a, b], [0, 1], 43, &hulls),
            Err(HullFailure::NoHull)
        );
        // A lower hull 200 px further down: too far.
        let hulls = [
            ScanHull {
                rect: rect(-100, -300, 400, 100),
                sub: 0,
            },
            ScanHull {
                rect: rect(-100, 400, 400, 200),
                sub: 1,
            },
        ];
        assert_eq!(
            hull_geometry(false, [a, b], [0, 1], 43, &hulls),
            Err(HullFailure::TooFar)
        );
    }

    #[test]
    fn horizontal_hulls() {
        // Two horizontal ports 86 px apart, hulls right next to them.
        let left = rect(0, 100, 56, 104);
        let right = rect(86, 100, 56, 104);
        let hulls = [
            ScanHull {
                rect: rect(-200, 120, 220, 200),
                sub: 0,
            },
            ScanHull {
                rect: rect(100, 120, 220, 200),
                sub: 1,
            },
        ];
        let g = hull_geometry(true, [right, left], [1, 0], 43, &hulls).expect("test value");
        assert!(g.swapped);
        assert_eq!(g.subs, [0, 1]);
        // R0 from the left port's centre 28 rightwards: ld = 28 − 20 + 5 =
        // 13 → x 15, w 56; expand → (10, 100, 66, 104).
        assert_eq!(g.rects[0], rect(10, 100, 66, 104));
        // R1 = (114 − 43 = 71, w 43); rd = 100 − 114 + 5 < 0; expand.
        assert_eq!(g.rects[1], rect(66, 100, 53, 104));
        assert_eq!(g.gap, rect(74, 100, 4, 104));
        assert_eq!(g.blocker, Some(([76.0, 48.0], [119.0, 104.0])));
        assert_eq!(gap_link_order(true, &g.rects), [0, 1]);
    }
}

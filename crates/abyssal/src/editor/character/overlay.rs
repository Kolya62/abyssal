// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What is drawn over the character: bodies, joints with their limits, pull
//! points, armour; and what the mouse does with them.
//! Rules: `docs/specs/character-editor/02-ragdoll-editing.md` §3, §6, §7.1, §8.

use abyssal_content::characters::ragdoll::Shape;
use abyssal_content::characters::{JointParams, LimbType};
use abyssal_editor::character::File;
use abyssal_render::world::Camera;
use abyssal_sim::sim::characters::{BodySnapshot, CharacterSnapshot, LimbSnapshot};
use abyssal_ui::{DrawCmd, TextureKey, UiDrawList};

use super::{
    ARMOUR, COLLIDERS, CharacterEditor, JOINTS, LIMBS, PAIRS, SKELETON, TARGETS, sheet, turned,
};

type Rgba = [f32; 4];

const WHITE: Rgba = [1.0; 4];
const BLACK: Rgba = [0.0, 0.0, 0.0, 1.0];
const RED: Rgba = [0.957, 0.337, 0.337, 1.0];
const GREEN: Rgba = [0.604, 0.835, 0.639, 1.0];
const YELLOW: Rgba = [1.0, 1.0, 0.0, 1.0];
const CYAN: Rgba = [0.0, 1.0, 1.0, 1.0];
/// The sides of handles, and how long the lines of limits are.
const HANDLE: f32 = 10.0;
const REACH: [f32; 2] = [60.0, 42.0];

/// A handle of the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The part of the texture as a whole.
    Place,
    /// Its size.
    Size,
    /// The point the limb turns about.
    Origin,
}

/// What the mouse holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Grab {
    /// A handle of the sheet.
    Sheet {
        /// The limb.
        place: usize,
        /// The handle.
        part: Part,
        /// The part of the texture when the drag began.
        from: [f32; 4],
        /// The mouse then.
        mouse: [f32; 2],
        /// Something has been written.
        begun: bool,
    },
    /// An end of a joint.
    Anchor {
        /// The joint.
        place: usize,
        /// The end at its first limb.
        first: bool,
        /// Something has been written.
        begun: bool,
    },
    /// A limit of a joint: the upper one, or the lower one.
    Limit {
        /// The joint.
        place: usize,
        /// Which one.
        upper: bool,
        /// Something has been written.
        begun: bool,
    },
    /// The point a limb is pulled at.
    Pull {
        /// The limb.
        place: usize,
        /// Something has been written.
        begun: bool,
    },
}

/// Where a body is drawn between two ticks, and its angle.
pub fn drawn(b: &BodySnapshot, alpha: f32) -> ([f32; 2], f32) {
    let mix = |a: f32, b: f32| a + (b - a) * alpha;
    let place = [0, 1].map(|i| mix(b.prev_position[i], b.position[i]));
    let whole = std::f32::consts::TAU;
    let by = (b.rotation - b.prev_rotation + whole / 2.0).rem_euclid(whole) - whole / 2.0;
    (place, b.prev_rotation + by * alpha)
}

/// A line on the screen.
pub fn line(list: &mut UiDrawList, a: [f32; 2], b: [f32; 2], color: Rgba, width: f32) {
    let along = [b[0] - a[0], b[1] - a[1]];
    let length = along[0].hypot(along[1]);
    if length <= 0.0 || !length.is_finite() {
        return;
    }
    list.cmds.push(DrawCmd::Rotated {
        texture: TextureKey::White,
        dst: [a[0], a[1] - width / 2.0, length, width],
        src: None,
        color,
        rotation: along[1].atan2(along[0]),
        pivot: a,
    });
}

/// The outline of a rectangle on the screen.
pub fn frame(list: &mut UiDrawList, [x, y, w, h]: [f32; 4], color: Rgba, width: f32) {
    let points = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    for i in 0..4 {
        line(list, points[i], points[(i + 1) % 4], color, width);
    }
}

/// A square handle, or a cross.
pub fn square(list: &mut UiDrawList, at: [f32; 2], side: f32, color: Rgba, cross: bool) {
    let h = side / 2.0;
    if cross {
        line(
            list,
            [at[0] - side, at[1]],
            [at[0] + side, at[1]],
            color,
            1.5,
        );
        line(
            list,
            [at[0], at[1] - side],
            [at[0], at[1] + side],
            color,
            1.5,
        );
    } else {
        list.rect([at[0] - h, at[1] - h, side, side], [0.0, 0.0, 0.0, 0.5]);
        frame(list, [at[0] - h, at[1] - h, side, side], color, 1.5);
    }
}

/// The outline of a body in its own frame.
fn outline(shape: Shape) -> Vec<[f32; 2]> {
    const STEPS: usize = 8;
    let arc = |middle: [f32; 2], radius: f32, from: f32| {
        (0..=STEPS).map(move |i| {
            let a = from + std::f32::consts::PI * i as f32 / STEPS as f32;
            [middle[0] + a.cos() * radius, middle[1] + a.sin() * radius]
        })
    };
    let (up, left) = (0.0, std::f32::consts::FRAC_PI_2);
    let turn = std::f32::consts::PI;
    match shape {
        Shape::Circle { radius } => {
            let o = [0.0; 2];
            arc(o, radius, up)
                .chain(arc(o, radius, up + turn))
                .collect()
        }
        Shape::Capsule { radius, height } => {
            let h = height / 2.0;
            let low = arc([0.0, -h], radius, up + turn);
            arc([0.0, h], radius, up).chain(low).collect()
        }
        Shape::HorizontalCapsule { radius, width } => {
            let w = width / 2.0;
            let right = arc([w, 0.0], radius, left + turn);
            arc([-w, 0.0], radius, left).chain(right).collect()
        }
        Shape::Rectangle { width, height } => {
            let (w, h) = (width / 2.0, height / 2.0);
            vec![[-w, -h], [w, -h], [w, h], [-w, h]]
        }
    }
}

/// How far a body reaches from its middle, to each side.
fn half(shape: Shape) -> [f32; 2] {
    match shape {
        Shape::Circle { radius } => [radius; 2],
        Shape::Capsule { radius, height } => [radius, height / 2.0 + radius],
        Shape::HorizontalCapsule { radius, width } => [width / 2.0 + radius, radius],
        Shape::Rectangle { width, height } => [width / 2.0, height / 2.0],
    }
}

/// The limb type of the other side; `None`: it has no side.
fn other_side(kind: LimbType) -> Option<LimbType> {
    use LimbType as L;
    let pairs = [
        (L::LeftHand, L::RightHand),
        (L::LeftArm, L::RightArm),
        (L::LeftForearm, L::RightForearm),
        (L::LeftLeg, L::RightLeg),
        (L::LeftFoot, L::RightFoot),
        (L::LeftThigh, L::RightThigh),
    ];
    pairs.into_iter().find_map(|(a, b)| match kind {
        k if k == a => Some(b),
        k if k == b => Some(a),
        _ => None,
    })
}

/// What the overlay is drawn of.
pub(super) struct Shot {
    body: CharacterSnapshot,
    camera: Camera,
    alpha: f32,
    size: (u32, u32),
}

impl Shot {
    pub(super) fn at(&self, p: [f32; 2]) -> [f32; 2] {
        self.camera.world_to_screen(p, self.size)
    }

    fn limb(&self, i: usize) -> Option<([f32; 2], f32, &LimbSnapshot)> {
        let limb = self.body.limbs.iter().find(|l| l.index == i)?;
        let (place, angle) = drawn(&limb.body, self.alpha);
        Some((place, angle, limb))
    }
}

impl CharacterEditor {
    /// The number of the limb that an element of the ragdoll file is.
    pub(super) fn limb_of(&self, place: usize) -> Option<usize> {
        let element = self.files.as_ref()?.element(File::Ragdoll, &[place])?;
        if !element.is("limb") {
            return None;
        }
        let id = element
            .attr("id")
            .unwrap_or("0")
            .trim()
            .parse::<i32>()
            .ok()?;
        self.body.limbs.iter().position(|l| l.id == id)
    }

    /// The element of a limb.
    pub(super) fn place_of(&self, limb: usize) -> Option<usize> {
        let all = self.files.as_ref()?.places("limb");
        all.into_iter().find(|p| self.limb_of(*p) == Some(limb))
    }

    /// The number of the joint that an element is, and the joint.
    fn joint_number(&self, place: usize) -> Option<usize> {
        { self.files.as_ref()?.places("joint").into_iter() }.position(|p| p == place)
    }

    pub(super) fn joint_of(&self, place: usize) -> Option<&JointParams> {
        self.body.joints.get(self.joint_number(place)?)
    }

    pub(super) fn shot(&self) -> Option<Shot> {
        let body = self.snapshot()?;
        Some(Shot {
            camera: self.camera(Some(&body)),
            body,
            alpha: self.alpha(),
            size: self.size,
        })
    }

    /// An end of a joint in the world, with the number of the limb it is on.
    pub(super) fn anchor(
        &self,
        shot: &Shot,
        joint: &JointParams,
        first: bool,
    ) -> Option<([f32; 2], usize)> {
        let (id, a) = if first {
            (joint.limb1, joint.limb1_anchor)
        } else {
            (joint.limb2, joint.limb2_anchor)
        };
        let i = self.body.limbs.iter().position(|l| l.id == id)?;
        let (place, angle, _) = shot.limb(i)?;
        let k = joint.scale * self.body.joint_scale;
        let by = turned([a[0] * k * shot.body.dir, a[1] * k], angle);
        Some(([place[0] + by[0], place[1] + by[1]], i))
    }

    /// Where the handle of a limit is on the screen: the second limb would lie there (§6.4).
    fn limit(&self, shot: &Shot, joint: &JointParams, upper: bool) -> Option<[f32; 2]> {
        let (at, _) = self.anchor(shot, joint, false)?;
        let angle = self.limit_base(shot, joint)?;
        let limit = if upper {
            joint.upper_limit
        } else {
            joint.lower_limit
        };
        let limit = if limit.is_finite() {
            limit.to_radians()
        } else {
            0.0
        };
        let (s, c) = (angle + limit * shot.body.dir).sin_cos();
        let at = shot.at(at);
        let reach = REACH[usize::from(!upper)];
        Some([at[0] + c * reach, at[1] - s * reach])
    }

    /// The direction the second limb has when the joint is not bent.
    fn limit_base(&self, shot: &Shot, joint: &JointParams) -> Option<f32> {
        let first = self.body.limbs.iter().position(|l| l.id == joint.limb1)?;
        let (_, angle, _) = shot.limb(first)?;
        let a = joint.limb2_anchor;
        let away = [-a[0] * shot.body.dir, -a[1]];
        let own = if away == [0.0; 2] {
            -std::f32::consts::FRAC_PI_2
        } else {
            away[1].atan2(away[0])
        };
        Some(angle + own)
    }

    /// Where a limb is pulled, in the world.
    fn pull_point(&self, shot: &Shot, limb: usize) -> Option<[f32; 2]> {
        let params = self.body.limbs.get(limb)?;
        let (place, angle, _) = shot.limb(limb)?;
        let k = params.scale * self.body.limb_scale;
        let by = turned(
            [
                params.pull_pos[0] * k * shot.body.dir,
                params.pull_pos[1] * k,
            ],
            angle,
        );
        Some([place[0] + by[0], place[1] + by[1]])
    }

    /// The limbs with a pull point: hands and feet.
    fn pulled(&self) -> Vec<usize> {
        use LimbType as L;
        let is = |k: LimbType| matches!(k, L::LeftHand | L::RightHand | L::LeftFoot | L::RightFoot);
        let all = self.body.limbs.iter().enumerate();
        all.filter(|(_, l)| is(l.limb_type))
            .map(|(i, _)| i)
            .collect()
    }

    /// The limb whose body is under the mouse.
    fn limb_at(&self, shot: &Shot, p: [f32; 2]) -> Option<usize> {
        let p = shot.camera.screen_to_world(p, shot.size);
        let mut found: Option<(f32, usize)> = None;
        for (i, params) in self.body.limbs.iter().enumerate() {
            let Some((place, angle, limb)) = shot.limb(i) else {
                continue;
            };
            let Some(shape) = params.shape().filter(|_| !limb.severed) else {
                continue;
            };
            let half = half(shape.scaled(params.scale * self.body.limb_scale));
            let q = turned([p[0] - place[0], p[1] - place[1]], -angle);
            let area = half[0] * half[1];
            let inside = q[0].abs() <= half[0] && q[1].abs() <= half[1];
            if inside && found.is_none_or(|(a, _)| area < a) {
                found = Some((area, i));
            }
        }
        found.map(|(_, i)| i)
    }

    /// The elements an edit of one is also for: those of the other side (§8).
    fn partners(&self, place: usize) -> Vec<usize> {
        if !self.facts.options[PAIRS] {
            return Vec::new();
        }
        let Some(files) = &self.files else {
            return Vec::new();
        };
        let kind = |limb: usize| self.body.limbs.get(limb).map(|l| l.limb_type);
        if let Some(limb) = self.limb_of(place) {
            let wanted = kind(limb).and_then(other_side);
            let all = files.places("limb").into_iter();
            return all
                .filter(|p| wanted.is_some() && self.limb_of(*p).and_then(kind) == wanted)
                .collect();
        }
        let ends = |j: &JointParams| {
            [j.limb1, j.limb2].map(|id| {
                let limb = self.body.limbs.iter().find(|l| l.id == id);
                limb.map(|l| l.limb_type)
            })
        };
        let Some([Some(a), Some(b)]) = self.joint_of(place).map(ends) else {
            return Vec::new();
        };
        if other_side(a).or(other_side(b)).is_none() {
            return Vec::new();
        }
        let wanted = [a, b].map(|k| Some(other_side(k).unwrap_or(k)));
        let all = files.places("joint").into_iter();
        all.filter(|p| self.joint_of(*p).map(ends) == Some(wanted))
            .collect()
    }

    /// Writes a value of a limb or a joint, and of its partner; `begins`: it is the first of a drag.
    pub(super) fn write(&mut self, place: usize, field: &str, value: &str, begins: bool) {
        let partners = self.partners(place);
        let Some(files) = &mut self.files else { return };
        let mut done = files.drag(place, field, value, begins);
        for partner in partners {
            done |= files.drag(partner, field, value, begins && !done);
        }
        if !done {
            tracing::warn!("no field {field} here");
        }
    }

    /// Selects a limb or a joint; with Ctrl one more, or one less.
    pub(super) fn choose(&mut self, place: usize) {
        if !self.controls.modifiers.ctrl {
            if self.chosen == [place] {
                return;
            }
            self.chosen = vec![place];
        } else if let Some(i) = self.chosen.iter().position(|p| *p == place) {
            self.chosen.remove(i);
        } else {
            self.chosen.push(place);
        }
        self.stale = true;
    }

    /// What the mouse does with the character and the sheet.
    pub(super) fn mouse(&mut self) {
        let c = &self.controls;
        let Some(p) = c.cursor else { return };
        let (pressed, held, alt) = (c.pressed, c.primary, c.modifiers.alt);
        let secondary = c.secondary_clicked;
        let view = self.sheet_view();
        if let Some(grab) = self.grab {
            if held {
                self.drag(grab, view, p);
            } else {
                self.grab = None;
                // The body has the new values at once.
                self.due = self.due.map(|_| 0.0);
            }
            return;
        }
        if self.ui.mouse_on().is_some() {
            return;
        }
        if secondary && !self.chosen.is_empty() {
            self.chosen.clear();
            self.stale = true;
        }
        if !pressed {
            return;
        }
        if self.ui.keyboard_focus().is_some() {
            self.ui.release_focus();
        }
        if let Some(grab) = view.and_then(|v| self.handle_on_sheet(&v, p)) {
            self.grab = Some(grab);
            return;
        }
        if let Some(limb) = view.and_then(|v| self.limb_on_sheet(&v, p)) {
            return self.choose_limb(limb);
        }
        if view.is_some_and(|v| v.has(p)) {
            return;
        }
        let Some(shot) = self.shot() else { return };
        let near = |at: [f32; 2]| (0..2).all(|i| (at[i] - p[i]).abs() <= HANDLE);
        if self.facts.mode == Some(JOINTS) {
            for &place in &self.chosen {
                let Some(joint) = self.joint_of(place).filter(|j| j.limit_enabled) else {
                    continue;
                };
                let of = |upper: bool| self.limit(&shot, joint, upper).is_some_and(near);
                if let Some(upper) = [true, false].into_iter().find(|u| of(*u)) {
                    self.grab = Some(Grab::Limit {
                        place,
                        upper,
                        begun: false,
                    });
                    return;
                }
            }
            let joints = self
                .files
                .as_ref()
                .map(|f| f.places("joint"))
                .unwrap_or_default();
            let found = joints.into_iter().find(|place| {
                let joint = self.joint_of(*place);
                let at = joint.and_then(|j| self.anchor(&shot, j, alt));
                at.is_some_and(|(at, _)| near(shot.at(at)))
            });
            if let Some(place) = found {
                self.choose(place);
                self.grab = Some(Grab::Anchor {
                    place,
                    first: alt,
                    begun: false,
                });
            }
            return;
        }
        if self.facts.show[TARGETS] {
            let of = |i: &usize| self.pull_point(&shot, *i).is_some_and(|w| near(shot.at(w)));
            if let Some(place) = { self.pulled().into_iter() }
                .find(of)
                .and_then(|i| self.place_of(i))
            {
                self.grab = Some(Grab::Pull {
                    place,
                    begun: false,
                });
                return;
            }
        }
        if self.facts.mode == Some(LIMBS)
            && let Some(limb) = self.limb_at(&shot, p)
        {
            self.choose_limb(limb);
        }
    }

    /// Selecting a limb turns the mode for limbs on (§3.1).
    fn choose_limb(&mut self, limb: usize) {
        let Some(place) = self.place_of(limb) else {
            return;
        };
        if self.facts.mode != Some(LIMBS) {
            self.set_mode(Some(LIMBS));
        }
        self.choose(place);
    }

    /// The mouse moves something.
    fn drag(&mut self, grab: Grab, view: Option<sheet::View>, p: [f32; 2]) {
        let Some(shot) = self.shot() else { return };
        let world = shot.camera.screen_to_world(p, shot.size);
        // A point of the world in the frame of a limb, in the units of the file.
        let local = |limb: usize, k: f32| {
            let (place, angle, _) = shot.limb(limb)?;
            let q = turned([world[0] - place[0], world[1] - place[1]], -angle);
            (k > 0.0).then(|| format!("{:.1},{:.1}", q[0] * shot.body.dir / k, q[1] / k))
        };
        match grab {
            Grab::Sheet {
                place,
                part,
                from,
                mouse,
                begun,
            } => {
                let Some(view) = view.filter(|_| begun || p != mouse) else {
                    return;
                };
                self.grab = Some(Grab::Sheet {
                    place,
                    part,
                    from,
                    mouse,
                    begun: true,
                });
                self.drag_sheet(&view, (place, part, from), (mouse, p), !begun);
            }
            Grab::Anchor {
                place,
                first,
                begun,
            } => {
                let Some(joint) = self.joint_of(place) else {
                    return;
                };
                let Some((at, limb)) = self.anchor(&shot, joint, first) else {
                    return;
                };
                let at = shot.at(at);
                // A click only selects it.
                if !begun && (at[0] - p[0]).hypot(at[1] - p[1]) < 4.0 {
                    return;
                }
                let Some(value) = local(limb, joint.scale * self.body.joint_scale) else {
                    return;
                };
                self.grab = Some(Grab::Anchor {
                    place,
                    first,
                    begun: true,
                });
                let field = if first { "Limb1Anchor" } else { "Limb2Anchor" };
                self.write(place, field, &value, !begun);
                self.edited(File::Ragdoll);
            }
            Grab::Limit {
                place,
                upper,
                begun,
            } => {
                let Some(joint) = self.joint_of(place) else {
                    return;
                };
                let (Some((at, _)), Some(base)) = (
                    self.anchor(&shot, joint, false),
                    self.limit_base(&shot, joint),
                ) else {
                    return;
                };
                let at = shot.at(at);
                let angle = (at[1] - p[1]).atan2(p[0] - at[0]);
                let whole = std::f32::consts::TAU;
                let bent = (angle - base + whole / 2.0).rem_euclid(whole) - whole / 2.0;
                let degrees = (bent * shot.body.dir).to_degrees().round();
                // The upper limit is never below the lower one.
                let degrees = if upper {
                    degrees.max(joint.lower_limit)
                } else {
                    degrees.min(joint.upper_limit)
                };
                self.grab = Some(Grab::Limit {
                    place,
                    upper,
                    begun: true,
                });
                let field = if upper { "UpperLimit" } else { "LowerLimit" };
                self.write(place, field, &degrees.to_string(), !begun);
                self.edited(File::Ragdoll);
            }
            Grab::Pull { place, begun } => {
                let Some(limb) = self.limb_of(place) else {
                    return;
                };
                let k = self.body.limbs[limb].scale * self.body.limb_scale;
                let Some(value) = local(limb, k) else { return };
                self.grab = Some(Grab::Pull { place, begun: true });
                self.write(place, "PullPos", &value, !begun);
                self.edited(File::Ragdoll);
            }
        }
    }

    /// The name of a limb or a joint beside the mouse.
    pub(super) fn draw_name(&mut self, list: &mut UiDrawList, place: usize, at: [f32; 2]) {
        let Some(name) = self.files.as_ref().map(|f| f.name_of(place)) else {
            return;
        };
        let at = abyssal_ui::Rect::new(at[0] as i32, at[1] as i32, 1, 1);
        let place = abyssal_ui::TooltipPlacement::BottomRight;
        self.ui.draw_tooltip_at(list, at, &name, place);
    }

    /// Draws everything that is over the character but under the panels.
    pub(super) fn draw_overlay(&mut self, list: &mut UiDrawList) {
        let view = self.sheet_view();
        let cursor = self
            .controls
            .cursor
            .filter(|_| self.ui.mouse_on().is_none());
        let shot = self.shot();
        if let Some(shot) = &shot {
            self.draw_bodies(list, shot);
        }
        let on_sheet = view
            .zip(cursor)
            .and_then(|(v, p)| self.limb_on_sheet(&v, p));
        if let Some(view) = &view {
            self.draw_sheet(list, view, on_sheet);
        }
        let (Some(shot), Some(p)) = (shot, cursor) else {
            return;
        };
        if view.is_some_and(|v| v.has(p)) || self.grab.is_some() {
            return;
        }
        if self.facts.mode == Some(LIMBS)
            && let Some(limb) = self.limb_at(&shot, p)
        {
            self.draw_body(list, &shot, limb, WHITE, 1.0);
            if let Some(place) = self.place_of(limb) {
                self.draw_name(list, place, [p[0] + 14.0, p[1] - 14.0]);
            }
        }
    }

    fn draw_body(&self, list: &mut UiDrawList, shot: &Shot, limb: usize, color: Rgba, width: f32) {
        let params = &self.body.limbs[limb];
        let Some((place, angle, _)) = shot.limb(limb) else {
            return;
        };
        let Some(shape) = params.shape() else { return };
        let shape = shape.scaled(params.scale * self.body.limb_scale);
        self.draw_shape(list, shot, (shape, place, angle), (color, width));
    }

    fn draw_shape(
        &self,
        list: &mut UiDrawList,
        shot: &Shot,
        (shape, place, angle): (Shape, [f32; 2], f32),
        (color, width): (Rgba, f32),
    ) {
        let points: Vec<[f32; 2]> = { outline(shape).into_iter() }
            .map(|q| {
                let q = turned(q, angle);
                shot.at([place[0] + q[0], place[1] + q[1]])
            })
            .collect();
        for i in 0..points.len() {
            line(
                list,
                points[i],
                points[(i + 1) % points.len()],
                color,
                width,
            );
        }
    }

    fn draw_bodies(&self, list: &mut UiDrawList, shot: &Shot) {
        let show = &self.facts.show;
        let limbs = 0..self.body.limbs.len();
        if show[COLLIDERS] {
            for i in limbs.clone().filter(|i| !self.body.limbs[*i].hide) {
                self.draw_body(list, shot, i, GREEN, 1.0);
            }
            if let Some(shape) = self.body.colliders.first().and_then(|c| c.shape()) {
                let (place, angle) = drawn(&shot.body.collider, shot.alpha);
                let shape = shape.scaled(self.body.limb_scale);
                self.draw_shape(list, shot, (shape, place, angle), (WHITE, 1.0));
            }
        }
        if show[ARMOUR] {
            self.draw_armour(list, shot);
        }
        if show[SKELETON] {
            for joint in &self.body.joints {
                for first in [true, false] {
                    let Some((at, limb)) = self.anchor(shot, joint, first) else {
                        continue;
                    };
                    let Some((place, ..)) = shot.limb(limb) else {
                        continue;
                    };
                    let (a, b) = (shot.at(place), shot.at(at));
                    line(list, a, b, BLACK, 3.0);
                    line(list, a, b, WHITE, 1.0);
                }
            }
            for i in limbs {
                if let Some((place, ..)) = shot.limb(i) {
                    let [x, y] = shot.at(place);
                    list.rect([x - 2.5, y - 2.5, 5.0, 5.0], BLACK);
                    list.rect([x - 1.0, y - 1.0, 2.0, 2.0], WHITE);
                }
            }
        }
        match self.facts.mode {
            Some(LIMBS) => {
                for &place in &self.chosen {
                    if let Some(limb) = self.limb_of(place) {
                        self.draw_body(list, shot, limb, YELLOW, 3.0);
                    }
                }
            }
            Some(JOINTS) => self.draw_joints(list, shot),
            _ => {}
        }
        if show[TARGETS] {
            for i in self.pulled() {
                if let Some(at) = self.pull_point(shot, i) {
                    square(list, shot.at(at), HANDLE, CYAN, false);
                }
            }
        }
    }

    fn draw_joints(&self, list: &mut UiDrawList, shot: &Shot) {
        let first = self.controls.modifiers.alt;
        let places = self
            .files
            .as_ref()
            .map(|f| f.places("joint"))
            .unwrap_or_default();
        for place in places {
            let Some(joint) = self.joint_of(place) else {
                continue;
            };
            let Some((at, _)) = self.anchor(shot, joint, first) else {
                continue;
            };
            let chosen = self.chosen.contains(&place);
            square(
                list,
                shot.at(at),
                HANDLE,
                if chosen { YELLOW } else { RED },
                false,
            );
            if !chosen || !joint.limit_enabled {
                continue;
            }
            let Some((from, _)) = self.anchor(shot, joint, false) else {
                continue;
            };
            for (upper, color) in [(true, CYAN), (false, YELLOW)] {
                if let Some(to) = self.limit(shot, joint, upper) {
                    line(list, shot.at(from), to, color, 1.5);
                    square(list, to, HANDLE * 0.8, color, false);
                }
            }
        }
    }

    /// The arcs of what protects limbs, and of what makes them weak (§3.5).
    fn draw_armour(&self, list: &mut UiDrawList, shot: &Shot) {
        const STEPS: usize = 24;
        let chosen: Vec<usize> = self
            .chosen
            .iter()
            .filter_map(|p| self.limb_of(*p))
            .collect();
        for (i, limb) in self.body.limbs.iter().enumerate() {
            if !chosen.is_empty() && !chosen.contains(&i) {
                continue;
            }
            let (Some((place, angle, _)), Some(shape)) = (shot.limb(i), limb.shape()) else {
                continue;
            };
            let half = half(shape.scaled(limb.scale * self.body.limb_scale));
            let radius = half[0].hypot(half[1]);
            for m in limb
                .element
                .children
                .iter()
                .filter(|c| c.is("damagemodifier"))
            {
                let number = |v: &str| v.trim().parse::<f32>().ok();
                let sector: Vec<f32> = { m.attr("armorsector").unwrap_or("0,360").split(',') }
                    .filter_map(number)
                    .collect();
                let [from, to] = sector[..] else { continue };
                let weak = m
                    .attr("damagemultiplier")
                    .and_then(number)
                    .is_some_and(|v| v > 1.0);
                let color = if weak { RED } else { GREEN };
                let at = |step: usize| {
                    let part = step as f32 / STEPS as f32;
                    let a = (from + (to - from) * part).to_radians() * shot.body.dir;
                    // Zero is above the limb.
                    let a = angle + std::f32::consts::FRAC_PI_2 - a;
                    shot.at([place[0] + a.cos() * radius, place[1] + a.sin() * radius])
                };
                for step in 0..STEPS {
                    line(list, at(step), at(step + 1), color, 2.0);
                }
            }
        }
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The textures of a character with the parts that its limbs show.
//! Rules: `docs/specs/character-editor/02-ragdoll-editing.md` §2, §4.

use std::path::Path;
use std::sync::Arc;

use abyssal_editor::character::File;
use abyssal_ui::{TextureKey, UiDrawList};

use super::overlay::{Grab, Part, frame, square};
use super::{
    ADJUST, CharacterEditor, JOINTS, LIMBS, LOCK_ORIGIN, LOCK_PLACE, LOCK_SIZE, ONLY_CHOSEN,
};
use crate::view::characters::LimbFile;

/// The side of a handle.
const HANDLE: f32 = 9.0;

const WHITE: [f32; 4] = [1.0; 4];
const RED: [f32; 4] = [0.957, 0.337, 0.337, 1.0];
const YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];

/// The textures one below the other.
#[derive(Debug, Default)]
pub struct Sheet {
    /// The files, their sizes, and where they begin, in their own pixels.
    textures: Vec<(Arc<Path>, [f32; 2], f32)>,
    /// What each limb shows: the texture and the part of it.
    limbs: Vec<Option<(usize, [f32; 4])>>,
    known: bool,
}

impl Sheet {
    fn fill(&mut self, limbs: Vec<Option<LimbFile>>) {
        self.known = !limbs.is_empty();
        self.limbs = limbs
            .into_iter()
            .map(|limb| {
                let LimbFile { path, size, source } = limb?;
                let found = self.textures.iter().position(|(p, ..)| *p == path);
                let i = found.unwrap_or_else(|| {
                    let top = self.textures.last().map_or(0.0, |(_, s, t)| t + s[1]);
                    self.textures.push((path, size, top));
                    self.textures.len() - 1
                });
                Some((i, source))
            })
            .collect();
    }

    /// The size of all of it, in pixels of the textures.
    pub(super) fn size(&self) -> [f32; 2] {
        let wide = self
            .textures
            .iter()
            .map(|(_, s, _)| s[0])
            .fold(1.0, f32::max);
        let high = self.textures.last().map_or(1.0, |(_, s, t)| t + s[1]);
        [wide, high.max(1.0)]
    }
}

/// Where the sheet is on the screen, and how large its pixels are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    at: [f32; 2],
    scale: f32,
    size: [f32; 2],
}

impl View {
    /// Where it ends at the right.
    pub fn right(&self) -> f32 {
        self.at[0] + self.size[0] * self.scale
    }

    /// Whether a point is on the sheet.
    pub fn has(&self, p: [f32; 2]) -> bool {
        (0..2).all(|i| p[i] >= self.at[i] && p[i] <= self.at[i] + self.size[i] * self.scale)
    }
}

fn inside([x, y, w, h]: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= x && p[1] >= y && p[0] <= x + w && p[1] <= y + h
}

impl CharacterEditor {
    /// The sheet as it is shown; `None`: it is not.
    pub(super) fn sheet_view(&mut self) -> Option<View> {
        if !self.facts.show[super::SHEET] {
            return None;
        }
        if !self.sheet.known {
            let id = self.me?;
            let limbs = self.views.limb_sprites(id);
            self.sheet.fill(limbs);
        }
        if self.sheet.textures.is_empty() {
            return None;
        }
        let size = self.sheet.size();
        // Beside the panels at the left and above its controls; the character has the larger half.
        let left = self.screen.left_edge(&self.ui) as f32 + 10.0;
        let right = self.size.0 as f32 - self.panel_width() as f32;
        let controls = self.ui.rect(self.screen.sheet_controls()).y as f32;
        let free = [(right - left) * 0.45, controls - 30.0];
        let most = (free[0] / size[0]).min(free[1] / size[1]);
        let scale = most * (0.25 + 0.75 * self.facts.zoom.clamp(0.0, 1.0));
        Some(View {
            at: [left, 20.0],
            scale,
            size,
        })
    }

    /// Where the part of a limb is on the screen, and its origin there.
    pub(super) fn on_sheet(&self, view: &View, limb: usize) -> Option<([f32; 4], [f32; 2])> {
        let (texture, s) = self.sheet.limbs.get(limb).copied().flatten()?;
        let top = self.sheet.textures.get(texture)?.2;
        let k = view.scale;
        let r = [
            view.at[0] + s[0] * k,
            view.at[1] + (top + s[1]) * k,
            s[2] * k,
            s[3] * k,
        ];
        let origin = self.looks.limbs.get(limb)?.default_sprite()?.origin;
        Some((r, [r[0] + r[2] * origin[0], r[1] + r[3] * origin[1]]))
    }

    /// The part of the texture a limb shows, as its file has it.
    pub(super) fn source_of(&self, place: usize) -> Option<[f32; 4]> {
        let limb = self.limb_of(place)?;
        let sprite = self.looks.limbs.get(limb)?.default_sprite()?;
        if sprite.source[2] > 0.0 {
            return Some(sprite.source);
        }
        self.sheet
            .limbs
            .get(limb)
            .copied()
            .flatten()
            .map(|(_, s)| s)
    }

    /// Writes the part of a texture that a limb shows; `begins`: it is the first of a drag. The origin stays where it
    /// is on the texture (§4.3), or the share of the part does.
    pub(super) fn set_source(&mut self, place: usize, r: [f32; 4], begins: bool) {
        let old = self.source_of(place);
        let origin = { self.limb_of(place) }
            .and_then(|l| Some(self.looks.limbs.get(l)?.default_sprite()?.origin));
        let scale = self.body.source_rect_scale;
        let written = r.map(|v| {
            let v = v.max(0.0).round();
            if (scale - 1.0).abs() > f32::EPSILON {
                v / scale
            } else {
                v
            }
        });
        let text = written.map(|v| (v as i32).to_string()).join(",");
        self.write(place, "SourceRect", &text, begins);
        let lock = self.facts.sheet[LOCK_ORIGIN];
        if let (Some(old), Some(origin)) = (old, origin)
            && lock
            && old[2..] != r[2..]
            && r[2] > 0.0
            && r[3] > 0.0
        {
            // The same pixels from the corner, so another share.
            let share = [origin[0] * old[2] / r[2], origin[1] * old[3] / r[3]];
            let share = share.map(|v| v.clamp(0.0, 1.0));
            self.write(
                place,
                "Origin",
                &format!("{},{}", share[0], share[1]),
                false,
            );
        }
        if self.facts.sheet[ADJUST] && old.is_none_or(|o| o[2..] != r[2..]) {
            self.fit_collider(place, [r[2], r[3]]);
        }
    }

    /// The body of a limb gets the size of what it shows, a little smaller (§4.6).
    fn fit_collider(&mut self, place: usize, size: [f32; 2]) {
        use abyssal_content::characters::ragdoll::Shape;
        let Some(limb) = self.limb_of(place).and_then(|l| self.body.limbs.get(l)) else {
            return;
        };
        // Matches original behaviour: nine tenths of the part.
        let [w, h] = size.map(|v| v * self.body.texture_scale * 0.9);
        let (radius, width, height) = match limb.shape() {
            Some(Shape::Capsule { .. }) => (w / 2.0, 0.0, (h - w).max(0.0)),
            Some(Shape::HorizontalCapsule { .. }) => (h / 2.0, (w - h).max(0.0), 0.0),
            Some(Shape::Rectangle { .. }) => (0.0, w, h),
            _ => (w.min(h) / 2.0, 0.0, 0.0),
        };
        for (name, value) in [("Radius", radius), ("Width", width), ("Height", height)] {
            self.write(place, name, &format!("{value:.1}"), false);
        }
    }

    /// The part of the texture a limb shows, as it is drawn.
    #[cfg(test)]
    pub(super) fn sheet_part(&self, limb: usize) -> Option<[f32; 4]> {
        self.sheet
            .limbs
            .get(limb)
            .copied()
            .flatten()
            .map(|(_, s)| s)
    }

    /// The limb under the mouse on the sheet.
    pub(super) fn limb_on_sheet(&self, view: &View, p: [f32; 2]) -> Option<usize> {
        // The smallest: large parts may lie around it.
        (0..self.sheet.limbs.len())
            .filter_map(|i| Some((i, self.on_sheet(view, i)?.0)))
            .filter(|(_, r)| inside(*r, p))
            .min_by(|(_, a), (_, b)| (a[2] * a[3]).total_cmp(&(b[2] * b[3])))
            .map(|(i, _)| i)
    }

    /// The handles of a selected limb: what they do and where they are.
    fn handles(&self, view: &View, limb: usize) -> Vec<(Part, [f32; 2])> {
        let Some(([x, y, w, h], origin)) = self.on_sheet(view, limb) else {
            return Vec::new();
        };
        let half = HANDLE / 2.0;
        let locks = &self.facts.sheet;
        [
            (Part::Size, [x + w + half, y + h + half], locks[LOCK_SIZE]),
            (Part::Place, [x - half, y - half], locks[LOCK_PLACE]),
            (Part::Origin, origin, locks[LOCK_ORIGIN]),
        ]
        .into_iter()
        .filter(|(.., locked)| !locked)
        .map(|(part, at, _)| (part, at))
        .collect()
    }

    /// The handle under the mouse.
    pub(super) fn handle_on_sheet(&self, view: &View, p: [f32; 2]) -> Option<Grab> {
        if self.facts.mode != Some(LIMBS) {
            return None;
        }
        for &place in &self.chosen {
            let limb = self.limb_of(place)?;
            let near = |at: &[f32; 2]| (0..2).all(|i| (at[i] - p[i]).abs() <= HANDLE);
            if let Some((part, _)) = self
                .handles(view, limb)
                .into_iter()
                .find(|(_, at)| near(at))
            {
                return Some(Grab::Sheet {
                    place,
                    part,
                    from: self.source_of(place)?,
                    mouse: p,
                    begun: false,
                });
            }
        }
        None
    }

    /// The mouse has a handle of the sheet: the values follow it (§4.2).
    pub(super) fn drag_sheet(
        &mut self,
        view: &View,
        (place, part, from): (usize, Part, [f32; 4]),
        (mouse, now): ([f32; 2], [f32; 2]),
        begins: bool,
    ) {
        let by = [0, 1].map(|i| (now[i] - mouse[i]) / view.scale);
        match part {
            Part::Place | Part::Size => {
                let mut r = from;
                let i = if part == Part::Place { 0 } else { 2 };
                r[i] = (from[i] + by[0]).max(0.0);
                r[i + 1] = (from[i + 1] + by[1]).max(0.0);
                self.set_source(place, r, begins);
            }
            Part::Origin => {
                let part = self.limb_of(place).and_then(|l| self.on_sheet(view, l));
                let Some(([x, y, w, h], _)) = part.filter(|(r, _)| r[2] > 0.0 && r[3] > 0.0) else {
                    return;
                };
                let share = [(now[0] - x) / w, (now[1] - y) / h].map(|v| v.clamp(0.0, 1.0));
                let text = format!("{:.3},{:.3}", share[0], share[1]);
                self.write(place, "Origin", &text, begins);
            }
        }
        self.edited(File::Ragdoll);
    }

    /// Draws the sheet (§2.1). `hovered`: the limb under the mouse.
    pub(super) fn draw_sheet(
        &mut self,
        list: &mut UiDrawList,
        view: &View,
        hovered: Option<usize>,
    ) {
        let k = view.scale;
        for (path, size, top) in &self.sheet.textures {
            let dst = [view.at[0], view.at[1] + top * k, size[0] * k, size[1] * k];
            list.rect(dst, [0.0, 0.0, 0.0, 0.35]);
            list.quad(TextureKey::File(Arc::clone(path)), dst, None, WHITE);
            frame(list, dst, WHITE, 1.0);
        }
        let limbs = self.facts.mode == Some(LIMBS);
        let mut names = Vec::new();
        for i in 0..self.sheet.limbs.len() {
            let Some((r, origin)) = self.on_sheet(view, i) else {
                continue;
            };
            let place = self.place_of(i);
            let chosen = place.is_some_and(|p| self.chosen.contains(&p));
            let color = match (chosen && limbs, hovered == Some(i)) {
                (true, _) => YELLOW,
                (false, true) => WHITE,
                (false, false) if limbs && self.facts.sheet[ONLY_CHOSEN] => continue,
                (false, false) if limbs => RED,
                (false, false) => [0.5, 0.5, 0.5, 1.0],
            };
            frame(list, r, color, if chosen { 2.0 } else { 1.0 });
            if chosen && limbs {
                for (part, at) in self.handles(view, i) {
                    square(list, at, HANDLE, YELLOW, part == Part::Origin);
                }
            }
            if hovered == Some(i) {
                names.extend(place.map(|p| (p, [origin[0] + 10.0, origin[1] - 10.0])));
            }
        }
        if self.facts.mode == Some(JOINTS) {
            self.draw_joints_on_sheet(list, view);
        }
        for (place, at) in names {
            self.draw_name(list, place, at);
        }
    }

    /// The ends of the selected joints on the sheet, and a line between them (§6.3).
    fn draw_joints_on_sheet(&self, list: &mut UiDrawList, view: &View) {
        for &place in &self.chosen {
            let Some(joint) = self.joint_of(place) else {
                continue;
            };
            let ends = [
                (joint.limb1, joint.limb1_anchor),
                (joint.limb2, joint.limb2_anchor),
            ];
            let ends = ends.map(|(limb, anchor)| {
                let i = self.body.limbs.iter().position(|l| l.id == limb)?;
                let (_, origin) = self.on_sheet(view, i)?;
                let k = view.scale / (self.body.limbs[i].scale * self.body.texture_scale).max(0.01);
                Some([origin[0] + anchor[0] * k, origin[1] - anchor[1] * k])
            });
            for end in ends.into_iter().flatten() {
                square(list, end, HANDLE, YELLOW, false);
            }
            if let [Some(a), Some(b)] = ends {
                super::overlay::line(list, a, b, YELLOW, 1.5);
            }
        }
    }
}

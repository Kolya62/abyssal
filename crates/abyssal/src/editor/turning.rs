// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The handle beside the selection that turns and scales it.
//! Rules: `docs/specs/sub-editor/02-entity-editing.md` §5.1 to §5.3.

use abyssal_editor::session::Session;
use abyssal_editor::tool::Input;
use abyssal_editor::transform::Transform;

use super::overlay::Paint;

/// From the middle of the selection to the handle, in pixels at the usual scale.
const FAR: f32 = 300.0;
/// Half the side of the handle, and how far around it the mouse still counts.
const HALF: f32 = 8.0;
const AROUND: f32 = 20.0;

/// The tool's state.
#[derive(Debug, Clone, Default)]
pub struct Turning {
    rotate: bool,
    scale: bool,
    /// The point the selection is turned about while the mouse holds the handle.
    held: Option<[f32; 2]>,
    now: Option<Transform>,
}

impl Turning {
    /// Which of the two the player wants.
    pub fn set(&mut self, rotate: bool, scale: bool) {
        *self = Self {
            rotate,
            scale,
            ..Self::default()
        };
    }

    fn is_on(&self) -> bool {
        self.rotate || self.scale
    }

    /// Where the handle is in the world while nobody holds it.
    fn handle(session: &Session, input: &Input) -> Option<[f32; 2]> {
        let [x, y] = session.turning_point()?;
        Some([x + FAR * input.gui * input.unit, y])
    }

    fn transform(&self, session: &Session, pivot: [f32; 2], input: &Input) -> Transform {
        let d = [input.at[0] - pivot[0], input.at[1] - pivot[1]];
        let angle = self.rotate.then(|| {
            // Y goes up in the world and down on the screen, where the angle is counted.
            let angle = (-d[1]).atan2(d[0]);
            let step = 5.0_f32.to_radians();
            if input.shift {
                angle
            } else {
                (angle / step).round_ties_even() * step
            }
        });
        let scale = self.scale.then(|| {
            let scale = d[0].hypot(d[1]) / (FAR * input.gui * input.unit);
            let scale = if input.shift {
                scale
            } else {
                (scale * 10.0).round() / 10.0
            };
            let [least, most] = session.scale_limits();
            scale.clamp(least, most)
        });
        Transform {
            pivot,
            angle,
            scale,
        }
    }

    /// One frame; whether the mouse belongs to the handle.
    pub fn update(&mut self, session: &mut Session, input: &Input) -> bool {
        if !self.is_on() {
            return false;
        }
        if let Some(pivot) = self.held {
            let now = self.transform(session, pivot, input);
            self.now = Some(now);
            if !input.held {
                self.held = None;
                self.now = None;
                session.transform(&now);
            }
            return true;
        }
        let Some(handle) = Self::handle(session, input) else {
            return false;
        };
        let reach = (HALF + AROUND) * input.gui * input.unit;
        let near = (0..2).all(|i| (handle[i] - input.at[i]).abs() <= reach);
        if near && input.pressed && !input.on_gui {
            self.held = session.turning_point();
        }
        near && !input.on_gui
    }

    /// Draws the handle, and where the selection would go.
    pub fn draw(&self, paint: &mut Paint<'_>, session: &Session, input: &Input) {
        if !self.is_on() {
            return;
        }
        let (from, to, color) = match (self.held, session.turning_point()) {
            (Some(pivot), _) => {
                let d = [input.at[0] - pivot[0], input.at[1] - pivot[1]];
                let far = d[0].hypot(d[1]).max(0.001);
                let reach = if self.scale {
                    far
                } else {
                    FAR * input.gui * input.unit
                };
                let to = [pivot[0] + d[0] / far * reach, pivot[1] + d[1] / far * reach];
                (pivot, to, [0.0, 0.5, 1.0, 1.0])
            }
            (None, Some(middle)) => {
                let Some(handle) = Self::handle(session, input) else {
                    return;
                };
                (middle, handle, [1.0, 1.0, 0.0, 1.0])
            }
            _ => return,
        };
        paint.line(from, to, [0.0, 0.0, 0.0, 1.0], 7.0);
        paint.line(from, to, [1.0, 0.0, 0.0, 1.0], 3.0);
        if let Some(now) = &self.now {
            for shape in session
                .selection
                .iter()
                .filter_map(|h| session.shapes().get(h))
            {
                let turned = now.outline(shape, session.can_turn(shape.handle));
                let c = turned.corners();
                for i in 0..4 {
                    paint.line(c[i], c[(i + 1) % 4], [1.0; 4], 2.0);
                }
            }
        }
        let [x, y] = paint.at(to);
        let half = HALF * input.gui;
        paint
            .list
            .rect([x - half, y - half, 2.0 * half, 2.0 * half], color);
    }

    /// What the handle does right now, for the text beside it.
    pub fn now(&self) -> Option<Transform> {
        self.now
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Turning and scaling the selection about its middle.
//! Rules: `docs/specs/sub-editor/02-entity-editing.md` §5.

use abyssal_xml::format::float_s;

use crate::document::{EntityType, Handle};
use crate::history::{Edit, Label};
use crate::session::{Session, change_nodes};
use crate::shapes::{Shape, Sort, Turned, rotate};

/// How far the selection is turned (radians, clockwise on the screen) and how much larger it becomes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// The point that stays.
    pub pivot: [f32; 2],
    /// `None`: it is not turned.
    pub angle: Option<f32>,
    /// `None`: it is not scaled.
    pub scale: Option<f32>,
}

impl Transform {
    /// Where a point goes.
    #[must_use]
    pub fn point(&self, p: [f32; 2]) -> [f32; 2] {
        let k = self.scale.unwrap_or(1.0);
        let d = [(p[0] - self.pivot[0]) * k, (p[1] - self.pivot[1]) * k];
        let d = rotate(d, -self.angle.unwrap_or(0.0));
        [self.pivot[0] + d[0], self.pivot[1] + d[1]]
    }

    /// The outline of an entity afterwards.
    #[must_use]
    pub fn outline(&self, shape: &Shape, turns: bool) -> Turned {
        let k = if scales(shape) {
            self.scale.unwrap_or(1.0)
        } else {
            1.0
        };
        let angle = if turns {
            self.angle.unwrap_or(0.0)
        } else {
            0.0
        };
        Turned {
            center: self.point(shape.quad.center),
            half: shape.quad.half.map(|h| h * k),
            angle: shape.quad.angle - angle,
        }
    }

    /// Whether nothing would change.
    #[must_use]
    pub fn is_nothing(&self) -> bool {
        self.angle.unwrap_or(0.0) == 0.0 && self.scale.unwrap_or(1.0) == 1.0
    }
}

fn scales(shape: &Shape) -> bool {
    matches!(shape.sort, Sort::Wall | Sort::Structure | Sort::Item)
}

impl Session {
    /// The middle of the selection that it is turned about; wires do not count.
    #[must_use]
    pub fn turning_point(&self) -> Option<[f32; 2]> {
        let shapes = self.selection.iter().filter_map(|h| self.shapes().get(h));
        let points: Vec<[f32; 2]> = shapes
            .filter(|s| s.sort != Sort::Wire)
            .map(Shape::position)
            .collect();
        let ends = |i: usize| {
            let all = points.iter().map(|p| p[i]);
            (all.clone().fold(f32::INFINITY, f32::min) + all.fold(f32::NEG_INFINITY, f32::max))
                / 2.0
        };
        (!points.is_empty()).then(|| [ends(0), ends(1)])
    }

    /// Whether the prefab of an entity lets it be turned.
    #[must_use]
    pub fn can_turn(&self, handle: Handle) -> bool {
        let Some(entity) = self.document().get(handle) else {
            return false;
        };
        let identifier = entity.element.attr("identifier").unwrap_or_default().trim();
        match entity.kind {
            EntityType::Item => { self.prefabs().item(identifier) }
                .is_some_and(|i| self.prefabs().items[i].allow_rotating),
            EntityType::Structure => { self.prefabs().structure(identifier) }
                .is_some_and(|i| self.prefabs().structures[i].editing.rotatable),
            _ => false,
        }
    }

    /// How small and how large the selection can be made.
    #[must_use]
    pub fn scale_limits(&self) -> [f32; 2] {
        let shapes = self.selection.iter().filter_map(|h| self.shapes().get(h));
        let scales: Vec<f32> = shapes.filter(|s| scales(s)).map(|s| s.scale[0]).collect();
        let least = scales.iter().copied().fold(f32::INFINITY, f32::min);
        let most = scales.iter().copied().fold(0.0, f32::max);
        [
            0.01 / least.clamp(0.01, 10.0),
            10.0 / most.clamp(0.01, 10.0),
        ]
    }

    /// Turns and scales the selection (§5.4).
    pub fn transform(&mut self, by: &Transform) {
        if by.is_nothing() {
            return;
        }
        let all: Vec<(Shape, bool)> = { self.selection.iter() }
            .filter_map(|h| Some((self.shapes().get(h)?.clone(), self.can_turn(h))))
            .collect();
        let label = Label {
            key: "undo.transformtool",
            args: Vec::new(),
        };
        self.command(label, |edit: &mut Edit<'_>| {
            for (shape, turns) in &all {
                if shape.sort == Sort::Wire {
                    edit.change(shape.handle, |e| change_nodes(e, |_, p| by.point(p)));
                    continue;
                }
                let center = shape.position();
                let to = by.point(center);
                if !scales(shape) {
                    edit.shift(
                        shape.handle,
                        [0, 1].map(|i| (to[i] - center[i]).round() as i32),
                    );
                    continue;
                }
                let k = by.scale.unwrap_or(1.0);
                // A mirrored wall turns the other way round.
                let way = match shape.kind {
                    EntityType::Structure if shape.flipped[0] != shape.flipped[1] => -1.0,
                    _ => 1.0,
                };
                let size = [shape.rect.w as f32 * k, shape.rect.h as f32 * k];
                edit.change(shape.handle, |element| {
                    let numbers: Vec<i32> = { element.attr("rect").unwrap_or_default().split(',') }
                        .filter_map(|v| v.trim().parse().ok())
                        .collect();
                    let file = |i: usize| numbers.get(2 + i).copied().unwrap_or(size[i] as i32);
                    // What cannot be stretched keeps the size of its prefab in the file.
                    let sides = [0, 1].map(|i| {
                        if shape.resize[i] {
                            (size[i] as i32).max(1)
                        } else {
                            file(i)
                        }
                    });
                    let corner =
                        [to[0] - size[0] / 2.0, to[1] + size[1] / 2.0].map(|v| v.round() as i32);
                    element.set_attr(
                        "rect",
                        format!("{},{},{},{}", corner[0], corner[1], sides[0], sides[1]),
                    );
                    if by.scale.is_some() {
                        let scale = (shape.scale[0] * k).clamp(0.01, 10.0);
                        element.set_attr("Scale", float_s(scale));
                        if let Some(offset) = element.attr("TextureOffset").map(str::to_owned) {
                            let parts = offset
                                .split(',')
                                .filter_map(|v| v.trim().parse::<f32>().ok());
                            let parts: Vec<String> = parts.map(|v| float_s(v * k)).collect();
                            element.set_attr("TextureOffset", parts.join(","));
                        }
                    }
                    if let Some(angle) = by.angle.filter(|_| *turns) {
                        let old = element
                            .attr("Rotation")
                            .and_then(|v| v.trim().parse::<f32>().ok());
                        let turned = old.unwrap_or(0.0) + angle.to_degrees() * way;
                        let turned = (turned + 180.0).rem_euclid(360.0) - 180.0;
                        element.set_attr("Rotation", float_s(turned));
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{handle, session};

    #[test]
    fn two_lamps_turn_about_their_middle() {
        let mut s = session();
        let (a, b) = (handle(&s, 3), handle(&s, 4));
        s.choose(&[a, b], false);
        assert_eq!(s.turning_point(), Some([88.0, -8.0]));
        let by = Transform {
            pivot: [88.0, -8.0],
            angle: Some(std::f32::consts::FRAC_PI_2),
            scale: None,
        };
        s.transform(&by);
        // Clockwise: the left one is above now.
        assert_eq!(s.shapes().get(a).unwrap().position(), [88.0, 72.0]);
        assert_eq!(s.shapes().get(b).unwrap().position(), [88.0, -88.0]);
        let element = &s.document().get(a).unwrap().element;
        assert_eq!(element.attr("Rotation"), Some("90"));
        // The cable went along with both.
        assert_eq!(s.wire_nodes(handle(&s, 5))[0], [88.0, 72.0]);
        assert!(s.undo());
        assert_eq!(s.shapes().get(a).unwrap().position(), [8.0, -8.0]);
    }

    #[test]
    fn walls_grow_with_their_scale() {
        let mut s = session();
        let wall = handle(&s, 2);
        s.choose(&[wall, handle(&s, 1)], false);
        let limits = s.scale_limits();
        assert!((limits[0] - 0.01).abs() < 1e-6 && (limits[1] - 10.0).abs() < 1e-6);
        let by = Transform {
            pivot: [0.0, 0.0],
            angle: None,
            scale: Some(2.0),
        };
        s.transform(&by);
        let shape = s.shapes().get(wall).unwrap();
        assert_eq!(
            (shape.rect.w, shape.rect.h, shape.scale[0]),
            (1280, 32, 2.0)
        );
        assert_eq!(shape.position(), [0.0, 336.0]);
        // A room only moves.
        let hull = s.shapes().get(handle(&s, 1)).unwrap();
        assert_eq!((hull.rect.w, hull.rect.h), (640, 320));
        s.transform(&Transform {
            pivot: [0.0; 2],
            angle: Some(0.0),
            scale: Some(1.0),
        });
        assert_eq!(s.history().steps().1, 1);
    }
}

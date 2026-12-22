// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The console's global debug drawing (`debugdraw`, `debug-console.md`
//! §10.5) in the submarine view: physics bodies, hull and gap outlines, the
//! waypoint graph and the AI paths, AI targets with their sight and sound
//! ranges (`ai-core.md` §4.7.5), and the "Damage: N%" text of damaged wall
//! sections (`wall-damage.md` §12). Lines go to the renderer's debug pass
//! in world space; texts go to the GUI list. Debug only: the original's
//! exact look is not reproduced (`physics-body-net.md` §9).

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_font::{FontDef, ResolvedFont};
use abyssal_l10n::fluent::Localizer;
use abyssal_render::world::{Camera, DebugLine, DebugShapes, WorldScene};
use abyssal_sim::sim::Simulation;
use abyssal_sim::sim::debug_view::{
    self, BodyState, DebugAiTarget, DebugBody, DebugPath, DebugShape, DebugWaypoint, TargetKind,
};
use abyssal_ui::UiDrawList;

/// Wall damage texts appear only closer than this zoom (`wall-damage.md`
/// §12).
// Matches original behaviour: the debug text needs a zoom above 0.5.
const LABEL_ZOOM: f32 = 0.5;

const HULL: [f32; 4] = [0.4, 0.8, 1.0, 0.8];
const WATER: [f32; 4] = [0.2, 0.4, 1.0, 0.8];
const GAP_OPEN: [f32; 4] = [1.0, 0.3, 0.2, 0.9];
const GAP_CLOSED: [f32; 4] = [0.6, 0.6, 0.6, 0.6];
const NODE: [f32; 4] = [0.3, 1.0, 0.3, 0.9];
const NODE_DOOR: [f32; 4] = [1.0, 1.0, 0.0, 0.9];
const NODE_LADDER: [f32; 4] = [1.0, 0.6, 0.0, 0.9];
const NODE_OUTDOOR: [f32; 4] = [0.0, 1.0, 1.0, 0.9];
const LINK: [f32; 4] = [0.3, 0.8, 0.3, 0.35];
const PATH: [f32; 4] = [1.0, 0.2, 1.0, 1.0];
const UNREACHABLE: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
// `ai-core.md` §4.7.5: sound yellow / orange / orange-red, sight blue /
// cadet blue (XNA colours).
const SOUND_CHARACTER: [f32; 4] = [1.0, 1.0, 0.0, 0.6];
const SOUND_ITEM: [f32; 4] = [1.0, 165.0 / 255.0, 0.0, 0.6];
const SOUND_OTHER: [f32; 4] = [1.0, 69.0 / 255.0, 0.0, 0.6];
const SIGHT_CHARACTER: [f32; 4] = [0.0, 0.0, 1.0, 0.6];
const SIGHT_ITEM: [f32; 4] = [95.0 / 255.0, 158.0 / 255.0, 160.0 / 255.0, 0.6];
const BODY_DISABLED: [f32; 4] = [0.0, 0.0, 0.0, 0.9];
const BODY_ASLEEP: [f32; 4] = [0.2, 0.4, 1.0, 0.9];
const BODY_STATIC: [f32; 4] = [0.7, 0.7, 0.7, 0.6];
const BODY_AWAKE: [f32; 4] = [1.0, 1.0, 1.0, 0.9];
/// "Damage: N%" colour (yellow).
const LABEL: [f32; 4] = [1.0, 1.0, 0.0, 1.0];

/// A point in simulation world space where it is drawn.
fn drawn(p: [f32; 2], drift: [f32; 2]) -> [f32; 2] {
    [p[0] - drift[0], p[1] - drift[1]]
}

/// Physics body outlines.
pub fn body_shapes(out: &mut DebugShapes, bodies: &[DebugBody], drift: [f32; 2]) {
    for b in bodies {
        let color = match b.state {
            BodyState::Disabled => BODY_DISABLED,
            BodyState::Asleep => BODY_ASLEEP,
            BodyState::Static => BODY_STATIC,
            BodyState::Awake => BODY_AWAKE,
        };
        for s in &b.shapes {
            match s {
                DebugShape::Circle { centre, radius } => {
                    out.circle(drawn(*centre, drift), *radius, color, 1.0);
                }
                DebugShape::Polygon(p) => {
                    let p: Vec<[f32; 2]> = p.iter().map(|&v| drawn(v, drift)).collect();
                    out.polygon(&p, color, 1.0);
                }
                DebugShape::Polyline(p) => {
                    for w in p.windows(2) {
                        out.line(drawn(w[0], drift), drawn(w[1], drift), color, 1.0);
                    }
                }
            }
        }
    }
}

/// Hull outlines with their water surface (drawn frame), and gap
/// outlines: `(rect in the drawn frame, open amount)`.
pub fn hull_shapes(
    out: &mut DebugShapes,
    scene: &WorldScene,
    surfaces: &[f32],
    gaps: &[([f32; 4], f32)],
) {
    for (i, h) in scene.hulls.iter().enumerate() {
        out.rect(h.rect, HULL, 1.0);
        let [x, top, w, hgt] = h.rect;
        if let Some(&s) = surfaces.get(i)
            && s.is_finite()
            && s > top - hgt
            && s <= top
        {
            out.line([x, s], [x + w, s], WATER, 1.0);
        }
    }
    for &(rect, open) in gaps {
        let color = if open > 0.0 { GAP_OPEN } else { GAP_CLOSED };
        out.rect(rect, color, 2.0);
    }
}

/// The waypoint graph: a cross per node (coloured by kind), each link
/// once.
pub fn waypoint_shapes(out: &mut DebugShapes, nodes: &[DebugWaypoint], drift: [f32; 2]) {
    for (i, n) in nodes.iter().enumerate() {
        for &j in &n.connections {
            if j > i
                && let Some(m) = nodes.get(j)
            {
                out.line(
                    drawn(n.position, drift),
                    drawn(m.position, drift),
                    LINK,
                    1.0,
                );
            }
        }
    }
    for n in nodes {
        let color = if n.door {
            NODE_DOOR
        } else if n.ladder {
            NODE_LADDER
        } else if n.outdoor {
            NODE_OUTDOOR
        } else {
            NODE
        };
        out.cross(drawn(n.position, drift), 12.0, color, 2.0);
    }
}

/// The AI paths: a thick line from the character through the nodes ahead;
/// an unreachable path marks the character with a red cross.
pub fn path_shapes(out: &mut DebugShapes, paths: &[DebugPath], drift: [f32; 2]) {
    for p in paths {
        for w in p.points.windows(2) {
            out.line(drawn(w[0], drift), drawn(w[1], drift), PATH, 3.0);
        }
        if p.unreachable
            && let Some(&at) = p.points.first()
        {
            out.cross(drawn(at, drift), 40.0, UNREACHABLE, 3.0);
        }
    }
}

/// AI target ranges (`ai-core.md` §4.7.5): sound circles (or sectors) and
/// sight circles.
pub fn ai_target_shapes(out: &mut DebugShapes, targets: &[DebugAiTarget], drift: [f32; 2]) {
    for t in targets {
        let at = drawn(t.position, drift);
        let (sound, sight) = match t.kind {
            TargetKind::Character => (SOUND_CHARACTER, Some(SIGHT_CHARACTER)),
            TargetKind::Item => (SOUND_ITEM, Some(SIGHT_ITEM)),
            TargetKind::Other => (SOUND_OTHER, None),
        };
        let full = t.sector >= std::f32::consts::TAU - 1e-3;
        if t.sound > 0.0 {
            if full {
                out.circle(at, t.sound, sound, 1.0);
            } else {
                out.sector(at, t.sound, t.sector_dir, t.sector, sound, 1.0);
            }
        }
        if let Some(color) = sight
            && t.draw_sight
            && t.sight > 0.0
        {
            if full {
                out.circle(at, t.sight, color, 1.0);
            } else {
                out.sector(at, t.sight, t.sector_dir, t.sector, color, 1.0);
            }
        }
    }
}

/// The damaged wall sections' texts: world position (drawn frame) and the
/// whole percent `int(damage ÷ max health × 100)`; none at zoom ≤ 0.5.
pub fn wall_labels(scene: &WorldScene, wall_damage: &[f32], zoom: f32) -> Vec<([f32; 2], i32)> {
    if zoom <= LABEL_ZOOM {
        return Vec::new();
    }
    let mut out = Vec::new();
    for w in &scene.walls {
        for i in 0..w.count as usize {
            let ratio = wall_damage.get(w.base as usize + i).copied().unwrap_or(0.0);
            if ratio > 0.0
                && let Some(p) = w.section_centre(&scene.wall_sections, i)
            {
                out.push((p, (ratio * 100.0) as i32));
            }
        }
    }
    out
}

/// Everything the debug draw reads in one frame.
pub struct DebugInputs<'a> {
    /// The simulation after the last tick.
    pub sim: &'a Simulation,
    /// The static scene.
    pub scene: &'a WorldScene,
    /// Hull water surfaces in scene hull order (drawn frame; NaN = none).
    pub surfaces: &'a [f32],
    /// The sub's drift since load (simulation → drawn frame).
    pub drift: [f32; 2],
    /// A submarine's origin in the drawn frame.
    pub origin: &'a dyn Fn(usize) -> [f32; 2],
}

/// The world lines of the debug draw for one frame.
pub fn lines(inputs: &DebugInputs<'_>) -> Vec<DebugLine> {
    let world = inputs.sim.world();
    let drift = inputs.drift;
    let mut out = DebugShapes::default();
    body_shapes(&mut out, &debug_view::bodies(world), drift);
    let gaps: Vec<([f32; 4], f32)> = inputs
        .sim
        .snapshot()
        .gaps
        .iter()
        .map(|g| {
            let o = (inputs.origin)(g.sub);
            let r = g.rect;
            (
                [o[0] + r.x as f32, o[1] + r.y as f32, r.w as f32, r.h as f32],
                g.open,
            )
        })
        .collect();
    hull_shapes(&mut out, inputs.scene, inputs.surfaces, &gaps);
    waypoint_shapes(&mut out, &debug_view::waypoints(world), drift);
    path_shapes(&mut out, &debug_view::paths(world), drift);
    ai_target_shapes(&mut out, &debug_view::ai_targets(world), drift);
    out.lines
}

/// The debug draw's texts (`SmallFont`, Abyssal's own Fluent strings).
#[derive(Default)]
pub struct DebugTexts {
    font: Option<Arc<ResolvedFont>>,
    own: Option<Localizer>,
}

impl DebugTexts {
    /// Texts in the `SmallFont` slot of the language.
    pub fn new(
        fonts: &HashMap<&'static str, FontDef>,
        language: &str,
        size: (u32, u32),
        settings: &Settings,
        root: &Path,
    ) -> Self {
        let font = fonts.get("SmallFont").map(|def| {
            Arc::new(ResolvedFont::resolve(
                def,
                language,
                size.0,
                size.1,
                settings.graphics.text_scale,
                root,
            ))
        });
        Self {
            font,
            own: Some(Localizer::new(settings.language.as_deref())),
        }
    }

    /// Draws "Damage: N%" at each damaged section (yellow).
    pub fn draw_wall_labels(
        &self,
        list: &mut UiDrawList,
        labels: &[([f32; 2], i32)],
        camera: &Camera,
        size: (u32, u32),
    ) {
        let (Some(font), Some(own)) = (&self.font, &self.own) else {
            return;
        };
        for (p, percent) in labels {
            let s = camera.world_to_screen(*p, size);
            let text = own.tr_args(
                "console-debug-wall-damage",
                &[("percent", &percent.to_string())],
            );
            list.text(Arc::clone(font), text, [s[0].trunc(), s[1].trunc()], LABEL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_render::world::{HullView, WallView};

    #[test]
    fn wall_labels_need_damage_and_zoom() {
        let scene = WorldScene {
            walls: vec![WallView {
                center: [0.0, 0.0],
                rotation: 0.0,
                horizontal: 1.0,
                base: 0,
                count: 2,
                pad: [0; 2],
            }],
            wall_sections: vec![[-100.0, 0.0], [0.0, 100.0]],
            ..WorldScene::default()
        };
        let labels = wall_labels(&scene, &[0.0, 0.456], 1.0);
        assert_eq!(labels, vec![([50.0, 0.0], 45)]);
        assert!(wall_labels(&scene, &[0.0, 0.456], 0.5).is_empty());
        assert!(wall_labels(&scene, &[], 1.0).is_empty());
    }

    #[test]
    fn hulls_and_gaps_give_outlines() {
        let scene = WorldScene {
            hulls: vec![HullView {
                rect: [0.0, 100.0, 200.0, 100.0],
                surface: 0.0,
                ambient: [0.0; 4],
            }],
            ..WorldScene::default()
        };
        let mut out = DebugShapes::default();
        hull_shapes(
            &mut out,
            &scene,
            &[40.0],
            &[
                ([200.0, 60.0, 20.0, 40.0], 1.0),
                ([0.0, 0.0, 10.0, 10.0], 0.0),
            ],
        );
        // Hull rect 4 + water line 1 + two gap rects 8.
        assert_eq!(out.lines.len(), 13);
        assert_eq!(out.lines[4].a, [0.0, 40.0]);
        assert_eq!(out.lines[5].color, GAP_OPEN);
        assert_eq!(out.lines[9].color, GAP_CLOSED);
        // A dry hull (surface at the bottom) has no water line.
        let mut dry = DebugShapes::default();
        hull_shapes(&mut dry, &scene, &[0.0], &[]);
        assert_eq!(dry.lines.len(), 4);
    }

    #[test]
    fn graph_paths_and_targets_give_lines() {
        let node = |x: f32, connections: Vec<usize>| DebugWaypoint {
            position: [x, 0.0],
            connections,
            outdoor: false,
            door: x > 150.0,
            ladder: false,
        };
        let nodes = [
            node(0.0, vec![1]),
            node(100.0, vec![0, 2]),
            node(200.0, vec![1]),
        ];
        let mut out = DebugShapes::default();
        waypoint_shapes(&mut out, &nodes, [10.0, 0.0]);
        // Two links (each once) and a cross (2 lines) per node.
        assert_eq!(out.lines.len(), 2 + 6);
        assert_eq!(out.lines[0].a, [-10.0, 0.0], "drift applied");
        assert_eq!(out.lines[6].color, NODE_DOOR);
        let mut p = DebugShapes::default();
        path_shapes(
            &mut p,
            &[
                DebugPath {
                    character: None,
                    points: vec![[0.0; 2], [10.0, 0.0], [20.0, 0.0]],
                    unreachable: false,
                },
                DebugPath {
                    character: None,
                    points: vec![[5.0, 5.0]],
                    unreachable: true,
                },
            ],
            [0.0; 2],
        );
        assert_eq!(p.lines.len(), 2 + 2);
        assert_eq!(p.lines[2].color, UNREACHABLE);
        let target = |kind, sector| DebugAiTarget {
            kind,
            position: [0.0; 2],
            sight: 500.0,
            sound: 1000.0,
            draw_sight: kind != TargetKind::Other,
            sector,
            sector_dir: 0.0,
        };
        let mut t = DebugShapes::default();
        ai_target_shapes(
            &mut t,
            &[target(TargetKind::Character, std::f32::consts::TAU)],
            [0.0; 2],
        );
        assert_eq!(t.lines.len(), 48, "sound and sight circles");
        assert_eq!(t.lines[0].color, SOUND_CHARACTER);
        assert_eq!(t.lines[24].color, SIGHT_CHARACTER);
        let mut o = DebugShapes::default();
        ai_target_shapes(
            &mut o,
            &[target(TargetKind::Other, std::f32::consts::FRAC_PI_2)],
            [0.0; 2],
        );
        assert_eq!(o.lines.len(), 14, "a sound sector only");
        assert_eq!(o.lines[0].color, SOUND_OTHER);
    }

    #[test]
    fn bodies_are_coloured_by_state() {
        let bodies = [
            DebugBody {
                state: BodyState::Asleep,
                shapes: vec![DebugShape::Polygon(vec![[0.0; 2], [1.0, 0.0], [1.0, 1.0]])],
            },
            DebugBody {
                state: BodyState::Disabled,
                shapes: vec![
                    DebugShape::Circle {
                        centre: [0.0; 2],
                        radius: 5.0,
                    },
                    DebugShape::Polyline(vec![[0.0; 2], [1.0, 0.0], [2.0, 0.0]]),
                ],
            },
        ];
        let mut out = DebugShapes::default();
        body_shapes(&mut out, &bodies, [0.0; 2]);
        assert_eq!(out.lines.len(), 3 + 24 + 2);
        assert_eq!(out.lines[0].color, BODY_ASLEEP);
        assert_eq!(out.lines[3].color, BODY_DISABLED);
    }
}

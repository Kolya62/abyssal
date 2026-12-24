// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The plan of the outpost: looking around in it, joining and moving
//! modules with the mouse, exchanging devices.
//!
//! Rules: `docs/specs/home-harbor/06-windows.md` §5.

use super::model::{Block, Drawn, Edge, HarborAction, Place, Planner, Sale, Yard};
use super::parts::Shape;
use crate::color::Color;
use crate::rect::Rect;

/// Matches original behaviour: how near and far the plan is seen, and how
/// near the mouse has to come to a door (scaled pixels).
const ZOOM: [f32; 2] = [0.4, 2.5];
const FIRST_ZOOM: f32 = 0.8;
const NOTCH: f32 = 120.0 / 1000.0;
const SNAP: f32 = 15.0;
/// The button that moves a module.
const HANDLE: f32 = 64.0;

const GREY: Color = Color::rgba(128, 128, 128, 255);

/// What is chosen.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) enum Chosen {
    #[default]
    Nothing,
    /// A module for sale.
    Sale(String),
    /// A module of the plan.
    Block(Block),
}

/// Where a bought module would be joined.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    gap: u16,
    opening: usize,
    hallway: f32,
    place: Place,
    refused: Option<String>,
}

/// How the plan is looked at and what is being done in it.
#[derive(Debug, Clone)]
pub(super) struct Table {
    zoom: f32,
    aim: f32,
    /// The middle of the view, in the plan; `None`: that of the outpost.
    middle: Option<[f32; 2]>,
    pub chosen: Chosen,
    /// A module that is dragged and where the mouse took it.
    drag: Option<(Block, [f32; 2])>,
    /// The gap the new module is held to.
    held: Option<u16>,
    spot: Option<Spot>,
    last: Option<[f32; 2]>,
    time: f32,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            zoom: FIRST_ZOOM,
            aim: FIRST_ZOOM,
            middle: None,
            chosen: Chosen::Nothing,
            drag: None,
            held: None,
            spot: None,
            last: None,
            time: 0.0,
        }
    }
}

/// The mouse in one frame.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Mouse {
    pub at: [f32; 2],
    /// Nothing lies over the plan there.
    pub free: bool,
    /// The primary button was pressed, is held, was released.
    pub primary: [bool; 3],
    pub middle: bool,
    pub secondary: bool,
    pub wheel: f32,
}

/// What a frame did.
#[derive(Debug, Default)]
pub(super) struct Done {
    pub actions: Vec<HarborAction>,
    /// Something else is chosen: the panel is built again.
    pub chosen: bool,
    /// A device to exchange.
    pub device: Option<u16>,
    /// Told beside the mouse.
    pub tooltip: Option<String>,
}

fn around(all: impl Iterator<Item = Place>) -> Option<Place> {
    let corners = all.map(|[x, y, w, h]| [x, y, x + w, y + h]);
    let [a, b, c, d] = corners.reduce(|p, q| {
        [
            p[0].min(q[0]),
            p[1].min(q[1]),
            p[2].max(q[2]),
            p[3].max(q[3]),
        ]
    })?;
    Some([a, b, c - a, d - b])
}

fn holds(r: Place, p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]
}

fn meet(a: Place, b: Place) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn wider(r: Place, by: f32) -> Place {
    [r[0] - by, r[1] - by, r[2] + 2.0 * by, r[3] + 2.0 * by]
}

fn centre(r: Place) -> [f32; 2] {
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

fn sale<'a>(yard: &'a Yard, id: &str) -> Option<&'a Sale> {
    let mut all = yard.kinds.iter().flat_map(|k| &k.sales);
    all.find(|s| s.id == id)
}

/// From the plan to the screen.
#[derive(Clone, Copy)]
struct View {
    screen: [f32; 2],
    middle: [f32; 2],
    scale: f32,
}

impl View {
    fn to_screen(self, r: Place) -> Place {
        let p = [0, 1].map(|i| self.screen[i] + (r[i] - self.middle[i]) * self.scale);
        [p[0], p[1], r[2] * self.scale, r[3] * self.scale]
    }

    fn to_plan(self, p: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| self.middle[i] + (p[i] - self.screen[i]) / self.scale)
    }
}

impl Table {
    /// Nothing is chosen or in the mouse's hand any more.
    pub(super) fn let_go(&mut self) {
        self.chosen = Chosen::Nothing;
        self.drag = None;
        self.held = None;
        self.spot = None;
    }

    fn view(&self, yard: &Yard, area: Rect) -> View {
        let all = around(yard.drawn.iter().map(|d| d.place)).unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let [_, _, w, h] = area.to_f32();
        let fit = (w / all[2].max(1.0)).min(h / all[3].max(1.0));
        View {
            screen: centre(area.to_f32()),
            middle: self.middle.unwrap_or_else(|| centre(all)),
            scale: fit * self.zoom,
        }
    }

    /// Where a place of the plan is on the screen.
    pub(super) fn on_screen(&self, yard: &Yard, area: Rect, place: Place) -> Rect {
        let [x, y, w, h] = self.view(yard, area).to_screen(place);
        Rect::new(x as i32, y as i32, w as i32, h as i32)
    }

    /// One frame: looks around, chooses, moves and joins.
    pub(super) fn update(
        &mut self,
        dt: f32,
        yard: &Yard,
        area: Rect,
        m: Mouse,
        unit: f32,
        planner: &dyn Planner,
    ) -> Done {
        let mut done = Done::default();
        self.time += dt;
        let inside = m.free && area.contains(m.at);
        if inside && m.wheel != 0.0 {
            self.aim = (self.aim + m.wheel * NOTCH * self.zoom).clamp(ZOOM[0], ZOOM[1]);
        }
        if (self.aim - self.zoom).abs() > 0.001 {
            // What is under the mouse stays there.
            let under = self.view(yard, area).to_plan(m.at);
            self.zoom += (self.aim - self.zoom) * (dt * 30.0).min(0.5);
            let now = self.view(yard, area);
            let moved = now.to_plan(m.at);
            self.middle = Some([0, 1].map(|i| now.middle[i] + under[i] - moved[i]));
        }
        let mut view = self.view(yard, area);
        if let Some(last) = self.last.filter(|_| m.middle) {
            let by = [0, 1].map(|i| (m.at[i] - last[i]) / view.scale);
            view.middle = [0, 1].map(|i| view.middle[i] - by[i]);
        }
        // Some of the outpost always stays in sight.
        if let Some(all) = around(yard.drawn.iter().map(|d| d.place)) {
            let half = [area.w, area.h].map(|n| n as f32 * 0.4 / view.scale);
            for i in 0..2 {
                let (low, high) = (all[i] - half[i], all[i] + all[i + 2] + half[i]);
                view.middle[i] = view.middle[i].clamp(low, high);
            }
            self.middle = self
                .middle
                .map(|_| view.middle)
                .or(m.middle.then_some(view.middle));
        }
        self.last = m.middle.then_some(m.at);

        if m.secondary && inside {
            self.let_go();
            done.chosen = true;
            return done;
        }
        if let Some((what, from)) = self.drag {
            let by = [0, 1].map(|i| (m.at[i] - from[i]) / view.scale);
            let (_, by, fits) = planner.drag(what, by);
            if m.primary[2] || !m.primary[1] {
                self.drag = None;
                if fits && by.iter().any(|b| b.abs() >= 1.0) {
                    done.actions.push(HarborAction::Move(what, by));
                }
            }
            return done;
        }
        if let Chosen::Sale(id) = &self.chosen {
            let new = sale(yard, id).filter(|s| s.open && inside).cloned();
            self.spot = new.as_ref().and_then(|s| {
                self.held = hold(yard, view, s, m.at, self.held, unit);
                let at = view.to_plan(m.at);
                spot(yard, s, self.held?, at, planner)
            });
            if new.is_none() {
                self.held = None;
            }
            done.tooltip = self.spot.as_ref().and_then(|s| s.refused.clone());
            if m.primary[2] && inside {
                if let Some(s) = self.spot.take().filter(|s| s.refused.is_none())
                    && let Some(new) = new
                {
                    done.actions.push(HarborAction::Build {
                        sale: new.id,
                        gap: s.gap,
                        opening: s.opening,
                        hallway: s.hallway,
                    });
                }
                self.let_go();
                done.chosen = true;
            }
            return done;
        }
        if !inside {
            return done;
        }
        let at = view.to_plan(m.at);
        if m.primary[0]
            && let Chosen::Block(what) = self.chosen
            && let Some(d) = yard.drawn.iter().find(|d| d.what == what && d.moves)
            && holds(handle(view.to_screen(d.place), unit), m.at)
        {
            self.drag = Some((what, m.at));
            return done;
        }
        // The last one is on top.
        let over = yard.drawn.iter().rev().find(|d| holds(d.place, at));
        let device = over.and_then(|d| d.devices.iter().find(|x| holds(x.place, at)));
        done.tooltip = match (device, over) {
            (Some(d), _) => Some(d.name.clone()),
            (None, Some(d)) => Some(d.about.name.clone()),
            _ => None,
        };
        if m.primary[2] {
            if let Some(d) = device {
                done.device = Some(d.id);
                return done;
            }
            self.chosen = over.map_or(Chosen::Nothing, |d| Chosen::Block(d.what));
            done.chosen = true;
        }
        done
    }

    /// The plan as it is now, for the screen.
    pub(super) fn shapes(
        &self,
        yard: &Yard,
        area: Rect,
        unit: f32,
        mouse: [f32; 2],
        colors: [Color; 3],
        planner: &dyn Planner,
    ) -> Vec<Shape> {
        let [green, orange, red] = colors;
        let view = self.view(yard, area);
        let mut out = Vec::new();
        let dragged = self.drag.map(|(what, from)| {
            let by = [0, 1].map(|i| (mouse[i] - from[i]) / view.scale);
            planner.drag(what, by)
        });
        let place_of = |d: &Drawn| {
            let moved = dragged.as_ref();
            let found = moved.and_then(|(all, _, _)| all.iter().find(|(w, _)| *w == d.what));
            found.map_or(d.place, |(_, p)| *p)
        };
        for d in &yard.drawn {
            if let Some(h) = d.hallway.filter(|_| place_of(d) == d.place) {
                out.push(Shape::Lines(view.to_screen(h), GREY.scale(0.7)));
            }
        }
        for d in &yard.drawn {
            let place = place_of(d);
            let by = [place[0] - d.place[0], place[1] - d.place[1]];
            let ordered = matches!(d.what, Block::Ordered(_));
            let wave = |speed: f32| (f32::sin(self.time * speed) + 1.0) / 2.0;
            let mut color = if ordered {
                Color::TRANSPARENT.lerp(GREY.scale(0.75), wave(5.51))
            } else if d.leaves {
                GREY.lerp(Color::rgba(255, 0, 0, 255).scale(0.75), wave(2.0))
            } else {
                green
            };
            if let Some((all, _, fits)) = &dragged
                && all.iter().any(|(w, _)| *w == d.what)
            {
                color = if *fits { GREY.scale(0.75) } else { red };
            }
            let chosen = self.chosen == Chosen::Block(d.what);
            let on = view.to_screen(place);
            let fill = if chosen { Color::WHITE } else { color };
            out.push(Shape::Lines(on, fill.scale(0.5)));
            out.push(Shape::Border(on, fill, 2.0));
            if let Some(p) = &d.portrait {
                let mid = centre(place);
                let r = [
                    mid[0] + p.place[0],
                    mid[1] + p.place[1],
                    p.place[2],
                    p.place[3],
                ];
                let tint = if ordered {
                    GREY.scale(0.37)
                } else {
                    Color::WHITE.scale(0.5)
                };
                out.push(Shape::Image(view.to_screen(r), p.lines.clone(), tint));
            }
            for g in &d.gates {
                let r = [
                    g.place[0] + by[0],
                    g.place[1] + by[1],
                    g.place[2],
                    g.place[3],
                ];
                let color = if g.free {
                    orange
                } else {
                    GREY.scale(if ordered { 0.5 } else { 1.0 })
                };
                let on = view.to_screen(r);
                out.push(Shape::Lines(on, color));
                out.push(Shape::Border(on, color, 2.0));
            }
            for x in &d.devices {
                let r = [
                    x.place[0] + by[0],
                    x.place[1] + by[1],
                    x.place[2],
                    x.place[3],
                ];
                let on = view.to_screen(r);
                match &x.icon {
                    Some((i, _)) => out.push(Shape::Icon(on, i.clone(), Color::WHITE)),
                    None => out.push(Shape::Border(on, green, 2.0)),
                }
            }
            let badge = |style| Shape::Style(handle(on, unit * 80.0 / HANDLE), style);
            if d.leaves && !chosen {
                out.push(badge("ModulePendingRemovalIcon"));
            } else if ordered && !chosen {
                out.push(badge("ModuleUnderConstructionIcon"));
            }
            if chosen && d.moves {
                out.push(Shape::Style(handle(on, unit), "MoveModuleButton"));
            }
        }
        if let Chosen::Sale(id) = &self.chosen
            && let Some(s) = sale(yard, id).filter(|s| s.open)
            && area.contains(mouse)
        {
            let at = view.to_plan(mouse);
            let [w, h] = s.size;
            let loose = [at[0] - w / 2.0, at[1] - h / 2.0, w, h];
            let place = self.spot.as_ref().map_or(loose, |s| s.place);
            let color = match &self.spot {
                Some(s) if s.refused.is_none() => Color::WHITE,
                _ => red,
            };
            let on = view.to_screen(place);
            out.push(Shape::Lines(on, color.scale(0.5)));
            out.push(Shape::Border(on, color, 2.0));
            let mid = centre(place);
            if let Some(p) = &s.portrait {
                let r = [
                    mid[0] + p.place[0],
                    mid[1] + p.place[1],
                    p.place[2],
                    p.place[3],
                ];
                let tint = Color::WHITE.scale(0.5);
                out.push(Shape::Image(view.to_screen(r), p.lines.clone(), tint));
            }
            for (from, size, _) in &s.openings {
                let c = [mid[0] + from[0], mid[1] + from[1]];
                let r = [c[0] - size[0] / 2.0, c[1] - size[1] / 2.0, size[0], size[1]];
                out.push(Shape::Border(view.to_screen(r), orange, 2.0));
            }
        }
        out
    }
}

/// The place of the button in the middle of a module.
fn handle(on: Place, unit: f32) -> Place {
    let side = HANDLE * unit;
    let c = centre(on);
    [c[0] - side / 2.0, c[1] - side / 2.0, side, side]
}

/// The gap a new module is held to: it stays while the mouse is on the
/// right side of it; else the nearest free one it touches.
fn hold(
    yard: &Yard,
    view: View,
    s: &Sale,
    mouse: [f32; 2],
    held: Option<u16>,
    unit: f32,
) -> Option<u16> {
    let snap = SNAP * unit;
    let size = s.size.map(|n| n * view.scale);
    let free = || {
        let of = yard
            .drawn
            .iter()
            .filter(|d| !d.leaves)
            .flat_map(|d| &d.gates);
        of.filter(|g| g.free)
    };
    if let Some(g) = held.and_then(|h| free().find(|g| g.gap == h)) {
        let c = centre(view.to_screen(g.place));
        let (dx, dy) = (mouse[0] - c[0], mouse[1] - c[1]);
        let stays = match g.edge {
            Edge::Right => dx >= -snap && dy.abs() <= size[1] / 2.0,
            Edge::Left => dx <= snap && dy.abs() <= size[1] / 2.0,
            Edge::Top => dy <= snap && dx.abs() <= size[0] / 2.0,
            Edge::Bottom => dy >= -snap && dx.abs() <= size[0] / 2.0,
        };
        if stays {
            return held;
        }
    }
    let mine = [
        mouse[0] - size[0] / 2.0,
        mouse[1] - size[1] / 2.0,
        size[0],
        size[1],
    ];
    let mine = wider(mine, snap);
    let near = free()
        .filter(|g| s.openings.iter().any(|o| o.2 == g.edge.opposite()))
        .map(|g| (g, view.to_screen(g.place)))
        .filter(|(_, r)| meet(mine, *r));
    let far = |r: Place| {
        let c = centre(r);
        (c[0] - mouse[0]).hypot(c[1] - mouse[1])
    };
    near.min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
        .map(|(g, _)| g.gap)
}

/// Where the new module stands at a gap: the hallway reaches to the mouse.
fn spot(yard: &Yard, s: &Sale, gap: u16, at: [f32; 2], planner: &dyn Planner) -> Option<Spot> {
    let mut gates = yard.drawn.iter().flat_map(|d| &d.gates);
    let g = gates.find(|g| g.gap == gap)?;
    let c = centre(g.place);
    let across = matches!(g.edge, Edge::Left | Edge::Right);
    let side = usize::from(across);
    // Of its openings on that side the one nearest to the door.
    let openings = s.openings.iter().enumerate();
    let (opening, (from, ..)) =
        openings
            .filter(|(_, o)| o.2 == g.edge.opposite())
            .min_by(|a, b| {
                let far = |o: &([f32; 2], [f32; 2], Edge)| (at[side] + o.0[side] - c[side]).abs();
                far(a.1).total_cmp(&far(b.1))
            })?;
    let way = usize::from(!across);
    let outward = if matches!(g.edge, Edge::Right | Edge::Bottom) {
        1.0
    } else {
        -1.0
    };
    // Its middle is this far from the door without a hallway.
    let own = from[way].abs();
    let length = ((at[way] - c[way]) * outward - own).max(0.0);
    // Towards the left and down it is counted below zero.
    let sign = if matches!(g.edge, Edge::Right | Edge::Top) {
        1.0
    } else {
        -1.0
    };
    let hallway = length * sign;
    let (place, room) = planner.place(&s.id, gap, opening, hallway)?;
    Some(Spot {
        gap,
        opening,
        hallway,
        place,
        refused: room.err(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::model::{About, Gate, Kind};
    use super::*;

    /// Room everywhere right of 0.
    struct Room;

    impl Planner for Room {
        fn place(
            &self,
            _: &str,
            _: u16,
            _: usize,
            hallway: f32,
        ) -> Option<(Place, Result<(), String>)> {
            Some(([100.0 + hallway, -50.0, 200.0, 100.0], Ok(())))
        }

        fn drag(&self, what: Block, by: [f32; 2]) -> (Vec<(Block, Place)>, [f32; 2], bool) {
            let by = [by[0].max(0.0), 0.0];
            (
                vec![(what, [-100.0 + by[0], -50.0, 200.0, 100.0])],
                by,
                true,
            )
        }
    }

    fn yard() -> Yard {
        let gate = Gate {
            gap: 7,
            place: [95.0, -10.0, 10.0, 20.0],
            edge: Edge::Right,
            free: true,
        };
        let drawn = Drawn {
            what: Block::Placed(0),
            place: [-100.0, -50.0, 200.0, 100.0],
            gates: vec![gate],
            hallway: None,
            leaves: false,
            moves: true,
            portrait: None,
            devices: Vec::new(),
            about: About::default(),
        };
        let sale = Sale {
            id: "new".to_owned(),
            secret: false,
            steps: String::new(),
            price: (String::new(), true),
            research: None,
            open: true,
            full: false,
            tooltip: String::new(),
            size: [200.0, 100.0],
            openings: vec![([-100.0, 0.0], [10.0, 20.0], Edge::Left)],
            portrait: None,
            about: About::default(),
        };
        Yard {
            drawn: vec![drawn],
            kinds: vec![Kind {
                id: String::new(),
                name: String::new(),
                count: None,
                known: true,
                sales: vec![sale],
            }],
            catalogs: Vec::new(),
        }
    }

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        w: 1000,
        h: 500,
    };

    fn frame(t: &mut Table, y: &Yard, at: [f32; 2], primary: [bool; 3]) -> Done {
        let m = Mouse {
            at,
            free: true,
            primary,
            ..Mouse::default()
        };
        t.update(0.02, y, AREA, m, 1.0, &Room)
    }

    #[test]
    fn a_module_is_held_to_a_door_and_bought() {
        let (y, mut t) = (yard(), Table::default());
        t.chosen = Chosen::Sale("new".to_owned());
        // The outpost fills the area at zoom 1: 5 px a unit, here 4.
        let view = t.view(&y, AREA);
        assert_eq!((view.scale, view.middle), (4.0, [0.0, 0.0]));
        // Near the door, its middle 100 units right of it and 30 more.
        let at: [f32; 2] = [500.0 + 230.0 * 4.0, 250.0];
        let at = [at[0].min(999.0), at[1]];
        let far = (at[0] - 500.0) / 4.0 - 100.0 - 100.0;
        frame(&mut t, &y, [900.0, 250.0], [false; 3]);
        assert_eq!(t.held, Some(7));
        frame(&mut t, &y, at, [false; 3]);
        let s = t.spot.clone().expect("a spot");
        assert!((s.hallway - far.max(0.0)).abs() < 0.01, "{s:?}");
        let done = frame(&mut t, &y, at, [false, false, true]);
        assert!(matches!(
            &done.actions[..],
            [HarborAction::Build {
                gap: 7,
                opening: 0,
                ..
            }]
        ));
        assert_eq!(t.chosen, Chosen::Nothing);
    }

    #[test]
    fn a_module_is_chosen_and_dragged_by_its_handle() {
        let (y, mut t) = (yard(), Table::default());
        let middle = [500.0, 250.0];
        frame(&mut t, &y, middle, [true, true, false]);
        assert!(t.drag.is_none(), "not chosen yet");
        frame(&mut t, &y, middle, [false, false, true]);
        assert_eq!(t.chosen, Chosen::Block(Block::Placed(0)));
        frame(&mut t, &y, middle, [true, true, false]);
        assert!(t.drag.is_some());
        let done = frame(&mut t, &y, [600.0, 300.0], [false, false, true]);
        assert_eq!(
            done.actions,
            [HarborAction::Move(Block::Placed(0), [25.0, 0.0])]
        );
    }
}

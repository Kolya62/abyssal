// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The progress bars of missions and the health bars of bosses: the newest
//! at the top of the screen, the others at the right side; and the icons
//! over a mission's targets.
//! Rules: `docs/specs/character-hud.md` §11.3, §15.

use super::indicators::{BROKEN_RANGE, Indicators, distance_alpha};
use super::layout::int;
use super::model::HudCamera;
use super::paint;
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::Icon;
use crate::rect::Rect;
use crate::ui::Ui;

// Matches original behaviour: how long a bar stays (§15).
/// Seconds after the mission is over or given up.
const INTERRUPTED: f32 = 1.0;
/// Seconds after its last state.
const COMPLETED: f32 = 5.0;
/// Seconds after the first hit on a boss, whatever happens then.
const BOSS: f32 = 120.0;
/// Most bars at once; the emptiest one leaves for another.
const MOST: usize = 5;

/// How a boss stands.
#[derive(Debug, Clone, PartialEq)]
pub struct BossHealth {
    /// The character.
    pub id: u16,
    /// Its name.
    pub name: String,
    /// Vitality, 0–1.
    pub ratio: f32,
    /// It is poisoned or paralysed.
    pub poisoned: bool,
    /// It is dead.
    pub dead: bool,
    /// Its bar may appear: it was hit now.
    pub hit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Mission(usize),
    Boss(u16),
}

/// What a bar shows.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    key: Key,
    label: String,
    value: f32,
    numbers: Option<String>,
    color: BarColor,
    done: bool,
    over: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BarColor {
    Own([u8; 4]),
    /// A style colour and its fallback.
    Style(&'static str, Color),
}

impl From<&MissionProgress> for Shown {
    fn from(m: &MissionProgress) -> Self {
        Self {
            key: Key::Mission(m.key),
            label: m.label.clone(),
            value: m.state[0] as f32 / m.state[1].max(1) as f32,
            numbers: m.numbers.then(|| format!("{}/{}", m.state[0], m.state[1])),
            color: m.color.map_or(
                BarColor::Style("gui.Blue", Color::rgba(30, 144, 255, 255)),
                BarColor::Own,
            ),
            done: m.state[0] >= m.state[1],
            over: m.over,
        }
    }
}

impl From<&BossHealth> for Shown {
    fn from(b: &BossHealth) -> Self {
        Self {
            key: Key::Boss(b.id),
            label: b.name.clone(),
            value: b.ratio.clamp(0.0, 1.0),
            numbers: None,
            color: if b.poisoned {
                BarColor::Style("gui.HealthBarColorPoisoned", Color::rgba(100, 150, 0, 255))
            } else {
                BarColor::Style("gui.Red", Color::rgba(245, 105, 105, 255))
            },
            done: b.dead,
            over: false,
        }
    }
}

/// How a mission stands.
#[derive(Debug, Clone, PartialEq)]
pub struct MissionProgress {
    /// Its place in the round's list.
    pub key: usize,
    /// Label (may be empty).
    pub label: String,
    /// State and last state.
    pub state: [i32; 2],
    /// Also as numbers.
    pub numbers: bool,
    /// Colour; `None` = the style's blue.
    pub color: Option<[u8; 4]>,
    /// The bar may appear: the state changed and nothing is decided.
    pub running: bool,
    /// It failed or is no longer in the round.
    pub over: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Bar {
    shown: Shown,
    fade: f32,
}

/// The bars on the screen, oldest first.
#[derive(Debug, Clone, Default)]
pub struct MissionBars {
    bars: Vec<Bar>,
    /// Last state of every mission.
    states: Vec<(usize, i32)>,
}

/// Where a bar's parts go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parts {
    /// Label.
    pub label: Rect,
    /// Bar.
    pub bar: Rect,
}

/// The bar at the top (§15), `push` px further down.
pub fn top(screen: [i32; 2], push: i32) -> Parts {
    let (w, h) = (screen[0] as f32, screen[1] as f32);
    let size = [int(w * 0.18).max(100), int(h * 0.03).max(50)];
    let x = screen[0] / 2 - size[0] / 2;
    let y = int(h * 0.01) + push;
    let label = int(size[1] as f32 * 0.4);
    Parts {
        label: Rect::new(x, y, size[0], label),
        bar: Rect::new(x, y + label, size[0], size[1] - label),
    }
}

/// The `i`-th bar at the side; `g` = GUI scale.
pub fn side(screen: [i32; 2], i: i32, g: f32) -> Parts {
    let (w, h) = (screen[0] as f32, screen[1] as f32);
    let area = [int(w * 0.15), int(h * 0.5)];
    let left = screen[0] - area[0] - int(w * 0.005);
    let size = [area[0].max(80), int(area[1] as f32 * 0.05).max(60)];
    let y = (screen[1] - area[1]) / 2 + i * (size[1] + int(10.0 * g));
    let label = int(size[1] as f32 * 0.3);
    Parts {
        label: Rect::new(left, y, size[0], label),
        bar: Rect::new(left, y + label, size[0], size[1] - label),
    }
}

impl MissionBars {
    /// One frame of `dt` seconds with the round's missions.
    pub fn update(&mut self, missions: &[MissionProgress], dt: f32) {
        for m in missions {
            let before = self.states.iter_mut().find(|(k, _)| *k == m.key);
            let changed = match before {
                Some((_, s)) => std::mem::replace(s, m.state[0]) != m.state[0],
                None => {
                    self.states.push((m.key, m.state[0]));
                    m.state[0] != 0
                }
            };
            self.show(m.into(), changed && m.running, f32::INFINITY);
        }
        let listed = |k: usize| missions.iter().any(|m| m.key == k);
        self.age(dt, &|k| matches!(k, Key::Mission(m) if !listed(m)), &|k| {
            matches!(k, Key::Mission(_))
        });
    }

    /// One frame of `dt` seconds with every boss that was hit now or has a
    /// bar ([`Self::bosses`]) and still exists. `hidden`: the player wants
    /// no such bars.
    pub fn update_bosses(&mut self, bosses: &[BossHealth], hidden: bool, dt: f32) {
        if hidden {
            self.bars.retain(|b| matches!(b.shown.key, Key::Mission(_)));
            return;
        }
        for b in bosses {
            self.show(b.into(), b.hit && !b.dead, BOSS);
        }
        let there = |id: u16| bosses.iter().any(|b| b.id == id);
        self.age(dt, &|k| matches!(k, Key::Boss(b) if !there(b)), &|k| {
            matches!(k, Key::Boss(_))
        });
    }

    /// The bosses with a bar.
    pub fn bosses(&self) -> Vec<u16> {
        self.bars
            .iter()
            .filter_map(|b| match b.shown.key {
                Key::Boss(id) => Some(id),
                Key::Mission(_) => None,
            })
            .collect()
    }

    fn show(&mut self, shown: Shown, new: bool, fade: f32) {
        if let Some(b) = self.bars.iter_mut().find(|b| b.shown.key == shown.key) {
            b.shown = shown;
        } else if new {
            self.bars.push(Bar { shown, fade });
            if self.bars.len() > MOST {
                let least = self
                    .bars
                    .iter_mut()
                    .reduce(|a, b| if b.shown.value < a.shown.value { b } else { a });
                if let Some(b) = least {
                    b.fade = b.fade.min(INTERRUPTED);
                }
            }
        }
    }

    /// The bars of one kind (`mine`) grow older; `gone`: there is nothing to
    /// show any more.
    fn age(&mut self, dt: f32, gone: &dyn Fn(Key) -> bool, mine: &dyn Fn(Key) -> bool) {
        for b in self.bars.iter_mut().filter(|b| mine(b.shown.key)) {
            if b.shown.over || gone(b.shown.key) {
                b.fade = b.fade.min(INTERRUPTED);
            } else if b.shown.done {
                b.fade = b.fade.min(COMPLETED);
            }
            b.fade -= dt;
        }
        self.bars.retain(|b| b.fade > 0.0);
    }

    /// How many bars there are.
    pub fn len(&self) -> usize {
        self.bars.len()
    }

    /// There is none.
    pub fn is_empty(&self) -> bool {
        self.bars.is_empty()
    }

    /// Draws the bars; `push` = px the top one makes room for a button.
    pub fn draw(&self, ui: &mut Ui, list: &mut UiDrawList, screen: [i32; 2], push: i32) {
        let g = ui.scale().scale;
        let Some((last, others)) = self.bars.split_last() else {
            return;
        };
        draw_bar(ui, list, last, top(screen, push), true);
        for (i, b) in others.iter().enumerate() {
            draw_bar(ui, list, b, side(screen, i as i32, g), false);
        }
    }
}

/// Text that fits a width: smaller first, then cut with "…".
fn fitted(ui: &mut Ui, s: &str, width: f32) -> (&'static str, String) {
    for font in ["SubHeadingFont", "Font", "SmallFont"] {
        if paint::measure(ui, font, s)[0] <= width {
            return (font, s.to_owned());
        }
    }
    let mut cut: String = s.to_owned();
    while !cut.is_empty() && paint::measure(ui, "SmallFont", &format!("{cut}…"))[0] > width {
        cut.pop();
    }
    ("SmallFont", format!("{cut}…"))
}

/// Where a label's text goes inside its rectangle.
pub fn label_origin(r: Rect, size: [f32; 2], centred: bool) -> [f32; 2] {
    let free = r.w as f32 - size[0];
    let x = r.x as f32 + if centred { free / 2.0 } else { free };
    [x, r.y as f32 + (r.h as f32 - size[1]) / 2.0]
}

fn draw_bar(ui: &mut Ui, list: &mut UiDrawList, b: &Bar, p: Parts, centred: bool) {
    let alpha = b.fade.min(1.0);
    let color = match b.shown.color {
        BarColor::Own([r, g, b, a]) => Color::rgba(r, g, b, a),
        BarColor::Style(name, fallback) => paint::named(ui, name, fallback),
    };
    let label_color = if b.shown.done {
        Color::rgba(128, 128, 128, 255)
    } else {
        paint::named(ui, "gui.Red", Color::rgba(245, 105, 105, 255))
    };
    let (font, text) = fitted(ui, &b.shown.label, p.label.w as f32);
    let size = paint::measure(ui, font, &text);
    let at = label_origin(p.label, size, centred);
    paint::text(ui, list, font, &text, at, label_color.mul_alpha(alpha), 1.0);
    let style = if centred {
        "CharacterHealthBarCentered"
    } else {
        "CharacterHealthBar"
    };
    let value = b.shown.value;
    let color = color.mul_alpha(alpha);
    paint::progress_bar(ui, list, style, p.bar, value, color, color, true);
    if let Some(s) = &b.shown.numbers {
        let size = paint::measure(ui, "Font", s);
        let at = label_origin(p.bar, size, true);
        for (offset, name, fallback) in [
            (2.0, "gui.TextColorDark", Color::BLACK),
            (0.0, "gui.TextColorBright", Color::WHITE),
        ] {
            let c = paint::named(ui, name, fallback).mul_alpha(alpha);
            paint::text(
                ui,
                list,
                "Font",
                s,
                [at[0] + offset, at[1] + offset],
                c,
                1.0,
            );
        }
    }
}

/// An icon over a mission's target.
#[derive(Debug, Clone)]
pub struct TargetIcon {
    /// Drawn world position.
    pub position: [f32; 2],
    /// The mission's icon.
    pub icon: Icon,
    /// Its colour.
    pub color: Color,
    /// The icon is gone at this distance from the character.
    pub max_distance: f32,
}

/// Draws the target icons (§11.3); `character` = the viewer's position.
pub fn draw_targets(
    ui: &mut Ui,
    list: &mut UiDrawList,
    camera: &HudCamera,
    character: [f32; 2],
    targets: &[TargetIcon],
) {
    let mut used = Indicators::default();
    let g = ui.scale().scale;
    for t in targets {
        let alpha = distance_alpha(character, t.position, t.max_distance);
        if alpha <= 0.0 {
            continue;
        }
        let (w, h) = (t.icon.source[2], t.icon.source[3]);
        let Some(p) = used.place(t.position, camera, BROKEN_RANGE, w, 1.0, g, None) else {
            continue;
        };
        let (w, h) = (w * p.scale, h * p.scale);
        paint::icon_quad(
            list,
            &t.icon,
            [p.centre[0] - w / 2.0, p.centre[1] - h / 2.0, w, h],
            t.color.mul_alpha(alpha * p.alpha),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mission(key: usize, state: i32) -> MissionProgress {
        MissionProgress {
            key,
            label: "Scanned".to_owned(),
            state: [state, 3],
            numbers: true,
            color: None,
            running: true,
            over: false,
        }
    }

    /// §15: a bar appears with the first change of the state and goes 5 s
    /// after the last one.
    #[test]
    fn bars_come_and_go_with_the_state() {
        let mut b = MissionBars::default();
        b.update(&[mission(0, 0)], 0.1);
        assert!(b.is_empty());
        b.update(&[mission(0, 1), mission(1, 0)], 0.1);
        b.update(&[mission(0, 1), mission(1, 2)], 100.0);
        assert_eq!(b.len(), 2, "they stay as long as the mission runs");
        b.update(&[mission(0, 3), mission(1, 2)], 4.0);
        assert_eq!(b.len(), 2);
        b.update(&[mission(0, 3), mission(1, 2)], 1.1);
        assert_eq!(b.len(), 1, "done for five seconds");
        b.update(&[], 0.5);
        assert_eq!(b.len(), 1);
        b.update(&[], 0.6);
        assert!(b.is_empty());
    }

    /// §15: a boss's bar goes two minutes after the first hit, soon after
    /// its death, at once with the setting; the sixth pushes the emptiest
    /// one out.
    #[test]
    fn bars_of_bosses() {
        let boss = |id, ratio, hit| BossHealth {
            id,
            name: "Moloch".to_owned(),
            ratio,
            poisoned: false,
            dead: ratio <= 0.0,
            hit,
        };
        let mut b = MissionBars::default();
        b.update_bosses(&[boss(1, 1.0, false)], false, 0.1);
        assert!(b.is_empty(), "nobody hit it");
        b.update_bosses(&[boss(1, 0.9, true)], false, 0.1);
        assert_eq!(b.bosses(), [1]);
        b.update_bosses(&[boss(1, 0.8, true)], false, 119.0);
        assert_eq!(b.len(), 1);
        b.update_bosses(&[boss(1, 0.8, false)], false, 1.0);
        assert!(b.is_empty(), "two minutes after the first hit");
        b.update_bosses(&[boss(1, 0.5, true)], false, 0.1);
        b.update_bosses(&[boss(1, 0.0, false)], false, 4.0);
        assert_eq!(b.len(), 1);
        b.update_bosses(&[boss(1, 0.0, false)], false, 1.1);
        assert!(b.is_empty(), "dead for five seconds");
        let all: Vec<_> = (0..6)
            .map(|i| boss(i, 0.9 - 0.1 * f32::from(i), true))
            .collect();
        b.update_bosses(&all, false, 0.1);
        b.update(&[mission(0, 1)], 0.1);
        assert_eq!(b.len(), 7);
        b.update_bosses(&all, false, 1.0);
        assert_eq!(b.bosses(), [0, 1, 2, 3, 4], "the weakest one left");
        b.update_bosses(&all, true, 0.1);
        assert_eq!((b.len(), b.bosses().len()), (1, 0), "the mission stays");
    }

    /// The rectangles of §15 at 1080p, and inside the screen at 720p with
    /// labels as long as they can be.
    #[test]
    fn bars_lie_inside_the_screen() {
        let p = top([1920, 1080], 0);
        assert_eq!((p.label.x, p.label.y, p.label.w), (788, 10, 345));
        assert_eq!(p.label.h + p.bar.h, 50);
        let s = side([1920, 1080], 0, 1.0);
        assert_eq!((s.label.x, s.label.y, s.label.w), (1623, 270, 288));
        for screen in [[1920, 1080], [1280, 720]] {
            let whole = Rect::new(0, 0, screen[0], screen[1]);
            for p in [top(screen, 40), side(screen, 4, 1.0)] {
                for r in [p.label, p.bar] {
                    assert!(r.x >= 0 && r.y >= 0);
                    assert!(r.x + r.w <= whole.w && r.y + r.h <= whole.h, "{r:?}");
                }
                for w in [10.0, p.label.w as f32] {
                    for centred in [false, true] {
                        let at = label_origin(p.label, [w, 10.0], centred);
                        assert!(at[0] >= p.label.x as f32);
                        assert!(at[0] + w <= (p.label.x + p.label.w) as f32 + 0.01);
                    }
                }
            }
        }
    }
}

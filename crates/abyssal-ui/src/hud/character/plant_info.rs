// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the botanist's goggles tell about a planter: its water, fertilizer,
//! salt and light, and how the plant fares. Rules: `docs/specs/growables.md`
//! §16.

use super::paint;
use crate::color::{Color, xna_color};
use crate::draw::UiDrawList;
use crate::hud::inventory::HudTexts;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::Ui;

/// A level with the thresholds the plant can stand.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Level {
    /// 0…1.
    pub value: f32,
    /// Lowest and highest good value.
    pub range: Option<[f32; 2]>,
}

/// The plant of the planter's first place.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlantFacts {
    /// Name.
    pub name: String,
    /// Health and its maximum.
    pub health: [f32; 2],
    /// Dead.
    pub decayed: bool,
    /// Fully grown.
    pub grown: bool,
    /// The conditions are optimal.
    pub optimal: bool,
    /// What changes its health now: text key and health per second.
    pub effects: Vec<(&'static str, f32)>,
    /// Oxygen it makes.
    pub oxygen: f32,
    /// Names of what it bears.
    pub products: Vec<String>,
    /// Products per hour.
    pub rate: f32,
}

/// What the panel shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlantInfo {
    /// Water.
    pub water: Level,
    /// Fertilizer.
    pub fertilizer: Level,
    /// Salinity in percent and as a share of seawater's.
    pub salinity: [f32; 2],
    /// Light, in a hull.
    pub light: Option<Level>,
    /// What grows.
    pub plant: Option<PlantFacts>,
}

/// One text of the panel.
#[derive(Debug, Clone, PartialEq)]
struct Words {
    text: String,
    font: &'static str,
    /// Its cell.
    cell: Rect,
    /// Left, middle or right: 0, 0.5 or 1.
    align: f32,
    color: Color,
}

/// Where everything of a panel goes.
#[derive(Debug, Clone, PartialEq, Default)]
struct Placed {
    frame: Rect,
    words: Vec<Words>,
    /// Backgrounds of rows.
    fills: Vec<(Rect, Color)>,
    /// Bars with their value, colour and thresholds.
    bars: Vec<(Rect, f32, Color, Option<[f32; 2]>)>,
}

/// A number with at most `digits` decimals and no trailing zeros.
fn number(v: f32, digits: i32) -> String {
    let k = 10f64.powi(digits);
    let r = (f64::from(v) * k).round_ties_even() / k;
    // No "-0".
    (r + 0.0).to_string()
}

/// A column that is filled from the top.
struct Column<'a> {
    x: i32,
    width: i32,
    y: i32,
    line: i32,
    gap: i32,
    out: &'a mut Placed,
}

impl Column<'_> {
    fn row(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.line)
    }

    fn step(&mut self, lines: i32) {
        self.y += lines * self.line + self.gap;
    }

    /// Label left and value right; the value keeps its width, the label
    /// takes the rest.
    fn pair(&mut self, ui: &mut Ui, label: (String, Color), value: (String, Color)) {
        let row = self.row();
        let need = paint::measure(ui, "SmallFont", &value.0)[0].ceil() as i32;
        let gap = if need > 0 { self.gap / 2 } else { 0 };
        let right = need.min(row.w * 2 / 3);
        let left = row.w - right - gap;
        for (words, cell, align) in [
            (label, Rect::new(row.x, row.y, left, row.h), 0.0),
            (
                value,
                Rect::new(row.right() - right, row.y, right, row.h),
                1.0,
            ),
        ] {
            self.out.words.push(Words {
                text: words.0,
                font: "SmallFont",
                cell,
                align,
                color: words.1,
            });
        }
    }

    fn background(&mut self, color: Color) {
        let r = self.row();
        let (w, h) = ((r.w as f32 * 1.05) as i32, (r.h as f32 * 1.55) as i32);
        let at = Rect::new(r.x - (w - r.w) / 2, r.y - (h - r.h) / 2, w, h);
        self.out.fills.push((at, color));
    }

    fn title(&mut self, text: String, color: Color) {
        self.out.words.push(Words {
            text,
            font: "Font",
            cell: self.row(),
            align: 0.0,
            color,
        });
        self.step(1);
    }

    /// A label and a value over a bar.
    fn meter(
        &mut self,
        ui: &mut Ui,
        label: (String, Color),
        value: (String, Color),
        level: Level,
        color: Color,
    ) {
        self.pair(ui, label, value);
        let r = self.row();
        let bar = Rect::new(r.x, r.y + r.h, r.w, r.h);
        self.out.bars.push((bar, level.value, color, level.range));
        self.step(2);
    }
}

/// Lays the panel out.
#[allow(clippy::too_many_lines)]
fn place(ui: &mut Ui, info: &PlantInfo, texts: &dyn HudTexts) -> Placed {
    let t = |k: &str| {
        let key = format!("planter.info.{k}");
        texts.text(&key).unwrap_or(key)
    };
    let g = ui.scale().scale;
    let int = |v: f32| (v * g) as i32;
    let bright = paint::named(ui, "TextColorBright", Color::WHITE);
    let red = paint::named(ui, "Red", Color::rgba(245, 105, 105, 255));
    let green = paint::named(ui, "Green", Color::rgba(154, 213, 163, 255));
    let orange = paint::named(ui, "Orange", Color::rgba(243, 162, 50, 255));
    let yellow = paint::named(ui, "Yellow", Color::rgba(247, 211, 82, 255));
    let normal = paint::named(ui, "TextColorNormal", Color::rgba(228, 217, 167, 255));
    let xna = |n: &str| xna_color(n).unwrap_or(Color::WHITE);
    let (line, gap) = (int(20.0), int(15.0));
    let width = int(if info.plant.is_some() { 700.0 } else { 400.0 });
    let inner = (width as f32 * 0.9) as i32;
    let column = if info.plant.is_some() {
        (inner - 2 * gap) / 2
    } else {
        inner
    };
    let mut out = Placed::default();
    let mut left = Column {
        x: 0,
        width: column,
        y: 0,
        line,
        gap,
        out: &mut out,
    };
    let share = |v: f32| format!("{}%", number(100.0 * v, 1));
    let off = |l: Level| l.range.is_some_and(|[a, b]| l.value < a || l.value > b);
    let fits = |l: Level, fine: Color| match l.range {
        Some([a, _]) if l.value < a => red,
        Some([_, b]) if l.value > b => orange,
        _ => fine,
    };
    let told = |l: Level| if off(l) { red } else { bright };
    for (key, level, color) in [
        ("water", info.water, fits(info.water, xna("LightBlue"))),
        (
            "fertilizer",
            info.fertilizer,
            fits(info.fertilizer, xna("LightGreen")),
        ),
    ] {
        let value = (share(level.value), told(level));
        left.meter(ui, (t(key), bright), value, level, color);
    }
    let salt = Level {
        value: info.salinity[1],
        range: None,
    };
    let value = (format!("{}%", number(info.salinity[0], 1)), bright);
    left.meter(
        ui,
        (t("salinity"), bright),
        value,
        salt,
        xna("LightSeaGreen"),
    );
    if let Some(l) = info.light {
        let color = if off(l) { red } else { xna("LightYellow") };
        left.meter(
            ui,
            (t("light"), bright),
            (share(l.value), told(l)),
            l,
            color,
        );
    }
    if let Some(p) = &info.plant {
        let share_left = p.health[0] / p.health[1].max(f32::EPSILON);
        let stops = [xna("DarkRed"), red, orange, yellow, green];
        let color = paint::gradient(share_left, &stops);
        left.out.words.push(Words {
            text: format!("{} / {}", number(p.health[0], 1), number(p.health[1], 1)),
            font: "SmallFont",
            cell: Rect::new(column / 3, left.y, column / 3, line),
            align: 0.5,
            color: Color::WHITE.mul_alpha(0.8),
        });
        let level = Level {
            value: share_left,
            range: None,
        };
        let value = (share(share_left), color);
        left.meter(ui, (t("health"), bright), value, level, color);
        let status = match p {
            p if p.decayed => "status.decayed",
            p if p.grown => "status.fullygrown",
            p if !p.optimal => "status.notgrowing",
            _ => "status.growing",
        };
        left.pair(ui, (t("status"), bright), (t(status), bright));
        left.step(1);
    }
    let mut height = left.y;
    if let Some(p) = &info.plant {
        let mut right = Column {
            x: column + 2 * gap,
            y: 0,
            width: column,
            line,
            gap,
            out: &mut out,
        };
        let change = |v: f32| t("healthchange").replace("[amount]", &number(v, 2));
        right.title(p.name.clone(), green);
        let total: f32 = p.effects.iter().map(|e| e.1).sum();
        let (key, color) = if total >= 0.0 {
            ("gaininghealth", green)
        } else {
            ("losinghealth", red)
        };
        right.background(color.mul_alpha(0.7));
        right.pair(ui, (t(key), bright), (change(total), bright));
        right.step(1);
        for (key, v) in &p.effects {
            let color = if *v > 0.0 { green } else { red };
            right.background(color.mul_alpha(0.5));
            right.pair(
                ui,
                (format!("   - {}", t(key)), color),
                (change(*v), bright),
            );
            right.step(1);
        }
        right.title(t("production"), normal);
        let rate = t("productionrate.value").replace("[amount]", &number(p.rate, 2));
        let mut rows = vec![
            (t("oxygengenerated"), number(p.oxygen, 2)),
            (t("produceditems"), String::new()),
        ];
        rows.extend(
            p.products
                .iter()
                .map(|n| (format!("    - {n}"), String::new())),
        );
        rows.push((t("productionrate"), rate));
        for (label, value) in rows {
            right.pair(ui, (label, bright), (value, bright));
            right.step(1);
        }
        height = height.max(right.y);
    }
    // Right of the middle, whatever is in it.
    let (sw, sh) = ui.screen();
    let h = (height as f32 / 0.8) as i32;
    let x = (sw as f32 * 0.95) as i32 - width;
    let y = (sh as f32 * 0.5) as i32 - h / 2;
    let (dx, dy) = (x + (width - inner) / 2, y + (h - height) / 2);
    let shift = |r: &mut Rect| *r = Rect::new(r.x + dx, r.y + dy, r.w, r.h);
    out.words.iter_mut().for_each(|w| shift(&mut w.cell));
    out.fills.iter_mut().for_each(|f| shift(&mut f.0));
    out.bars.iter_mut().for_each(|b| shift(&mut b.0));
    out.frame = Rect::new(x, y, width, h);
    out
}

/// Size and scale of a text that has to stay in its cell.
fn fitted(ui: &mut Ui, w: &Words) -> ([f32; 2], f32) {
    let size = paint::measure(ui, w.font, &w.text);
    let scale = (w.cell.w as f32 / size[0].max(1.0)).min(1.0);
    ([size[0] * scale, size[1] * scale], scale)
}

/// The rectangle of the panel.
pub fn frame(ui: &mut Ui, info: &PlantInfo, texts: &dyn HudTexts) -> Rect {
    place(ui, info, texts).frame
}

/// The cells with text and the rectangles of the texts in them (layout
/// tests).
pub fn text_rects(ui: &mut Ui, info: &PlantInfo, texts: &dyn HudTexts) -> Vec<(Rect, [f32; 4])> {
    let placed = place(ui, info, texts);
    placed
        .words
        .iter()
        .map(|w| {
            let (size, _) = fitted(ui, w);
            (w.cell, spot(w, size))
        })
        .collect()
}

/// Where a text of `size` stands.
fn spot(w: &Words, size: [f32; 2]) -> [f32; 4] {
    let c = w.cell.to_f32();
    let x = c[0] + (c[2] - size[0]) * w.align;
    [x, c[1] + (c[3] - size[1]) / 2.0, size[0], size[1]]
}

/// Draws the panel.
pub fn draw(ui: &mut Ui, list: &mut UiDrawList, info: &PlantInfo, texts: &dyn HudTexts) {
    let placed = place(ui, info, texts);
    if let Some(s) = paint::style_sprite(ui, "GUIFrameListBox", State::None) {
        paint::ui_sprite(ui, list, &s, placed.frame, Color::WHITE);
    }
    for (r, c) in &placed.fills {
        list.rect(r.to_f32(), c.to_f32());
    }
    let (fine, crossed) = (
        xna_color("LightGray").unwrap_or(Color::WHITE),
        paint::named(ui, "Red", Color::rgba(245, 105, 105, 255)),
    );
    for &(r, v, c, range) in &placed.bars {
        let h = (r.h as f32 * 0.8) as i32;
        let bar = Rect::new(r.x, r.y + (r.h - h) / 2, r.w, h);
        paint::progress_bar(ui, list, "GUIProgressBar", bar, v, c, Color::WHITE, true);
        let Some([low, high]) = range else { continue };
        for (at, over) in [(low, v < low), (high, v > high)] {
            let x = (r.x as f32 + at.clamp(0.0, 1.0) * r.w as f32 - 1.0).trunc();
            let color = if over { crossed } else { fine };
            list.rect([x, r.y as f32, 2.0, r.h as f32], color.to_f32());
        }
    }
    for w in &placed.words {
        let (size, scale) = fitted(ui, w);
        let [x, y, ..] = spot(w, size);
        paint::text(ui, list, w.font, &w.text, [x, y], w.color, scale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_no_trailing_zeros() {
        assert_eq!(number(12.0, 1), "12");
        assert_eq!(number(12.345, 2), "12.35");
        assert_eq!(number(-0.001, 2), "0");
        assert_eq!(number(-0.35, 2), "-0.35");
    }
}

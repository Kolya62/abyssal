// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The score of two teams at the right edge of the screen, and the name of the player's team above
//! the crew list.
//!
//! Rules: `docs/specs/net-pvp.md` §6.

use super::draw_style;
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::events::{FLASH_TIME, Flash, draw_flash};
use crate::hud::machines::frame::limit_string;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::Ui;

/// The signs of the teams.
pub const SIGNS: [&str; 2] = ["CoalitionIcon", "SeparatistIcon"];

// Matches original behaviour: heights and distances at 1080 lines.
const LINE: f32 = 80.0;
const TEXT_FROM_RIGHT: f32 = 40.0;
const SHADOW: f32 = 2.0;
const GAP: f32 = 10.0;
/// How much something swells while its line flashes.
const SWELL: f32 = 0.2;
/// From this share of the winning score on a team is about to win.
const CLOSE: f32 = 0.9;
const FONT: &str = "SubHeadingFont";

/// The player's team as it stands above the crew list.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamHeading {
    /// Its name.
    pub name: String,
    /// It is the second one (the separatists).
    pub second: bool,
    /// Its colour.
    pub color: Color,
}

impl TeamHeading {
    /// The height of the heading.
    #[must_use]
    pub fn height(g: f32) -> i32 {
        (30.0 * g) as i32
    }

    /// Draws it at the top of the crew's area.
    pub fn draw(&self, ui: &mut Ui, list: &mut UiDrawList, area: Rect) {
        let g = ui.scale().scale;
        let (h, w) = (Self::height(g), area.w - (GAP * g) as i32);
        let x = area.x + (area.w - w) / 2;
        let sign = Rect::new(x, area.y, h, h);
        draw_style(
            ui,
            list,
            SIGNS[usize::from(self.second)],
            State::None,
            sign,
            Some(self.color),
        );
        let pad = { ui.resources().styles.style("GUITextBlock") }.map_or(0.0, |s| s.padding[0]);
        let from = sign.right() as f32 + pad;
        let room = (x + w) as f32 - from;
        let name = self.name.to_uppercase();
        let name = limit_string(&name, room, &mut |s| paint::measure(ui, "Font", s)[0]);
        let size = paint::measure(ui, "Font", &name);
        let y = area.y as f32 + (h as f32 - size[1]) / 2.0;
        paint::text(ui, list, "Font", &name, [from, y], self.color, 1.0);
    }
}

/// How a fight stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Score {
    /// The points of the teams.
    pub teams: [i32; 2],
    /// The points that win.
    pub to_win: i32,
}

impl Score {
    fn close(&self, k: usize) -> bool {
        let s = self.teams[k];
        s as f32 > self.to_win as f32 * CLOSE || s == self.to_win - 1
    }

    fn text(&self, k: usize) -> String {
        format!("{}/{}", self.teams[k], self.to_win)
    }
}

/// The two lines with the score.
#[derive(Debug, Clone, Default)]
pub struct ScoreBoard {
    score: Option<Score>,
    /// Per team: the seconds a flash goes on, and whether it means a new score.
    flashes: [Option<(f32, bool)>; 2],
}

/// One line as it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Everything.
    pub frame: Rect,
    /// The sign.
    pub sign: Rect,
    /// The upper left corner of the text.
    pub text: [f32; 2],
    /// Its size.
    pub size: [f32; 2],
}

impl ScoreBoard {
    /// Takes the score, or that there is none. True if a team has another one: that sounds.
    pub fn set(&mut self, score: Option<Score>) -> bool {
        let before = std::mem::replace(&mut self.score, score);
        let Some(now) = score else {
            self.flashes = [None; 2];
            return false;
        };
        let mut news = false;
        for k in 0..2 {
            if before.is_none_or(|b| b.teams[k] != now.teams[k]) {
                self.flashes[k] = Some((FLASH_TIME, true));
                news = true;
            }
        }
        news
    }

    /// The score shown.
    #[must_use]
    pub fn score(&self) -> Option<Score> {
        self.score
    }

    /// Lets time pass.
    pub fn update(&mut self, dt: f32) {
        let Some(score) = self.score else { return };
        for (k, flash) in self.flashes.iter_mut().enumerate() {
            if let Some((left, _)) = flash {
                *left -= dt;
            }
            if flash.is_none_or(|(left, _)| left <= 0.0) {
                *flash = score.close(k).then_some((FLASH_TIME, false));
            }
        }
    }

    /// Where the lines are: under each other at the right edge of `area`.
    pub fn lines(&self, ui: &mut Ui, area: Rect) -> Option<[Line; 2]> {
        let score = self.score?;
        let g = ui.scale().scale;
        let whole = |v: f32| (v * g) as i32;
        let h = whole(LINE);
        let pad = { ui.resources().styles.style("GUITextBlock") }.map_or(0.0, |s| s.padding[2]);
        Some([0, 1].map(|k| {
            let size = paint::measure(ui, FONT, &score.text(k as usize));
            let w = (size[0] + 2.0 * pad) as i32 + h + whole(GAP);
            let frame = Rect::new(area.right() - w, area.y + k * h, w, h);
            let right = (frame.right() - whole(TEXT_FROM_RIGHT)) as f32 - pad;
            Line {
                frame,
                sign: Rect::new(frame.right() - h, frame.y, h, h),
                text: [right - size[0], frame.y as f32 + (h as f32 - size[1]) / 2.0],
                size,
            }
        }))
    }

    /// Draws the lines.
    pub fn draw(&self, ui: &mut Ui, list: &mut UiDrawList, area: Rect) {
        let (Some(score), Some(lines)) = (self.score, self.lines(ui, area)) else {
            return;
        };
        let g = ui.scale().scale;
        let light =
            { ui.resources().styles.style("GUITextBlock") }.map_or(Color::WHITE, |s| s.text_color);
        let dark = paint::named(ui, "gui.TextColorDark", Color::rgba(30, 30, 30, 255));
        for (k, line) in lines.into_iter().enumerate() {
            let (mut sign_scale, mut text_scale) = (1.0, 1.0);
            if let Some((left, news)) = self.flashes[k] {
                let t = (1.0 - left / FLASH_TIME).clamp(0.0, 1.0);
                let swell = 1.0 + SWELL * (t * std::f32::consts::PI).sin();
                let (name, usual) = if news {
                    sign_scale = swell;
                    ("gui.Green", Color::rgba(154, 213, 163, 255))
                } else {
                    text_scale = swell;
                    ("gui.Orange", Color::rgba(255, 165, 0, 255))
                };
                let color = paint::named(ui, name, usual);
                let flash = Flash {
                    color,
                    left,
                    duration: FLASH_TIME,
                };
                draw_flash(ui, list, line.frame, flash);
            }
            let s = line.sign;
            let grown = (s.w as f32 * (sign_scale - 1.0) / 2.0) as i32;
            let sign = Rect::new(s.x - grown, s.y - grown, s.w + 2 * grown, s.h + 2 * grown);
            draw_style(ui, list, SIGNS[k], State::None, sign, None);
            let text = score.text(k);
            // It swells around its middle.
            let [x, y] = [0, 1].map(|i| line.text[i] - line.size[i] * (text_scale - 1.0) / 2.0);
            let off = SHADOW * g;
            let shadow = [x + off, y + off];
            paint::text(ui, list, FONT, &text, shadow, dark, text_scale);
            paint::text(ui, list, FONT, &text, [x, y], light, text_scale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(a: i32, b: i32) -> Option<Score> {
        Some(Score {
            teams: [a, b],
            to_win: 20,
        })
    }

    #[test]
    fn a_new_score_flashes_and_sounds_once() {
        let mut board = ScoreBoard::default();
        assert!(!board.set(None));
        assert!(board.set(score(0, 0)), "it appears");
        assert!(!board.set(score(0, 0)));
        board.update(2.0);
        assert_eq!(board.flashes, [None; 2]);
        assert!(board.set(score(0, 10)));
        assert_eq!(board.flashes, [None, Some((FLASH_TIME, true))]);
    }

    #[test]
    fn whoever_is_about_to_win_goes_on_flashing() {
        let mut board = ScoreBoard::default();
        board.set(score(18, 19));
        board.update(2.0);
        assert_eq!(board.flashes, [None, Some((FLASH_TIME, false))]);
        board.update(2.0);
        assert!(board.flashes[1].is_some());
        board.set(None);
        assert_eq!(board.flashes, [None; 2]);
    }
}

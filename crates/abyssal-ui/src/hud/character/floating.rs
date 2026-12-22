// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Messages floating above characters: skills, experience, money,
//! reputation. Rules: docs/specs/character-hud.md §10.7.

use super::model::HudCamera;
use super::paint;
use super::world::HUD_INFO_HEIGHT;
use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::inventory::layout::smooth_step;
use crate::ui::Ui;

/// What to show above a character.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    /// The text; `[value]` stands for the number.
    pub text: String,
    /// Colour.
    pub color: Color,
    /// Messages of one kind with a number add up.
    pub kind: Option<(String, i32)>,
    /// Seconds on screen.
    pub lifetime: f32,
}

#[derive(Debug, Clone)]
struct Message {
    character: u16,
    notice: Notice,
    /// Below 0 while it waits for the ones before it.
    timer: f32,
    sound: bool,
}

impl Message {
    fn text(&self) -> String {
        match &self.notice.kind {
            Some((_, n)) => self.notice.text.replace("[value]", &n.to_string()),
            None => self.notice.text.clone(),
        }
    }
}

/// The messages of all characters, a character's newest first.
#[derive(Debug, Clone, Default)]
pub struct Floating {
    messages: Vec<Message>,
}

// Matches original behaviour: §10.7.
const STEP: f32 = 0.5;
const CROWD: usize = 5;
const LINE: f32 = 1.2;

impl Floating {
    /// Adds a message; true when its sound (`sound`) plays now.
    pub fn add(&mut self, character: u16, notice: Notice, sound: bool) -> bool {
        let own = |m: &&mut Message| m.character == character;
        if let Some((kind, n)) = &notice.kind
            && let Some(m) = self.messages.iter_mut().filter(own).find(|m| {
                m.timer < m.notice.lifetime * 0.5
                    && m.notice.kind.as_ref().is_some_and(|(k, _)| k == kind)
            })
        {
            if let Some((_, sum)) = &mut m.notice.kind {
                *sum += n;
            }
            return false;
        }
        let timers = self.messages.iter().filter(|m| m.character == character);
        let count = timers.clone().count();
        let first = timers.map(|m| m.timer).fold(f32::INFINITY, f32::min);
        let wait = if count > 0 {
            (STEP - first).max(0.0)
        } else {
            0.0
        };
        if wait > 0.0 && count > CROWD {
            for m in self.messages.iter_mut().filter(own) {
                if m.timer < 0.0 {
                    m.timer *= 0.9;
                }
            }
        }
        self.messages.insert(
            0,
            Message {
                character,
                notice,
                timer: -wait,
                sound: sound && wait > 0.0,
            },
        );
        sound && wait <= 0.0
    }

    /// One frame; how many waiting messages came up with a sound.
    pub fn update(&mut self, dt: f32) -> usize {
        let mut sounds = 0;
        for m in &mut self.messages {
            let waited = m.timer < 0.0;
            m.timer += dt;
            sounds += usize::from(waited && m.timer >= 0.0 && m.sound);
        }
        self.messages.retain(|m| m.timer < m.notice.lifetime);
        sounds
    }

    /// The texts shown now (tests).
    pub fn shown(&self) -> Vec<(u16, String)> {
        let up = self.messages.iter().filter(|m| m.timer >= 0.0);
        up.map(|m| (m.character, m.text())).collect()
    }

    /// Draws them; `at` = where a character is drawn (world), `None`: not.
    pub fn draw(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        camera: &HudCamera,
        at: &dyn Fn(u16) -> Option<[f32; 2]>,
    ) {
        let offset = (60.0 * ui.scale().scale) as i32 as f32;
        let mut above: Vec<(u16, f32)> = Vec::new();
        for m in self.messages.iter().filter(|m| m.timer >= 0.0) {
            let Some(p) = at(m.character) else { continue };
            let base = camera.to_screen([p[0], p[1] + HUD_INFO_HEIGHT]);
            let text = m.text();
            let size = paint::measure(ui, "Font", &text);
            let k = above.iter().position(|(c, _)| *c == m.character);
            let k = k.unwrap_or_else(|| {
                above.push((m.character, 0.0));
                above.len() - 1
            });
            let alpha = 1.0 - smooth_step(m.timer / m.notice.lifetime);
            paint::text(
                ui,
                list,
                "Font",
                &text,
                [
                    (base[0] + offset - size[0]).trunc(),
                    (base[1] - offset - above[k].1).trunc(),
                ],
                m.notice.color.mul_alpha(alpha),
                1.0,
            );
            above[k].1 += size[1] * LINE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(text: &str, kind: Option<(&str, i32)>) -> Notice {
        Notice {
            text: text.into(),
            color: Color::WHITE,
            kind: kind.map(|(k, n)| (k.into(), n)),
            lifetime: 3.0,
        }
    }

    #[test]
    fn numbers_add_up_and_others_wait_their_turn() {
        let mut f = Floating::default();
        let rep = || notice("[value] Guild", Some(("guild", -1)));
        assert!(f.add(1, rep(), true));
        assert!(!f.add(1, rep(), true), "added to the first");
        assert_eq!(f.shown(), [(1, "-2 Guild".to_owned())]);
        // Another kind comes half a second later, another character's now.
        assert!(!f.add(1, notice("+[value] xp", Some(("exp", 5))), true));
        assert!(f.add(2, notice("Talent", None), true));
        assert_eq!(f.shown().len(), 2);
        assert_eq!(f.update(0.4), 0);
        assert_eq!(f.update(0.2), 1);
        assert_eq!(f.shown().len(), 3);
        // Past half of its time a message stands alone.
        f.update(1.0);
        f.add(1, rep(), true);
        f.update(0.6);
        assert_eq!(
            f.shown()
                .iter()
                .filter(|(_, t)| t.ends_with("Guild"))
                .count(),
            2
        );
        f.update(3.0);
        assert!(f.shown().is_empty());
    }
}

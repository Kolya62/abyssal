// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Somebody's head as the interface shows it: of people with skin colour,
//! hair and beard, of other creatures as their sprite is.
//!
//! Rules: `docs/specs/character-hud.md` §5, `docs/specs/campaign-setup.md`
//! §6.3.1.

use crate::color::Color;
use crate::draw::{TextureKey, UiDrawList};
use crate::hud::inventory::Icon;
use crate::screens::new_game::Face;

/// A head.
#[derive(Debug, Clone, PartialEq)]
pub enum Portrait {
    /// A person's.
    Face(Face),
    /// The head's sprite.
    Sprite(Icon),
}

impl Portrait {
    /// Its size in pixels.
    #[must_use]
    pub fn size(&self) -> [f32; 2] {
        match self {
            Self::Face(face) => face.size(),
            Self::Sprite(icon) => [icon.source[2], icon.source[3]],
        }
    }

    /// The largest size it has inside `room`.
    #[must_use]
    pub fn fitted(&self, room: [f32; 2]) -> [f32; 2] {
        let [w, h] = self.size();
        if w <= 0.0 || h <= 0.0 {
            return [0.0; 2];
        }
        let k = (room[0] / w).min(room[1] / h);
        [w * k, h * k]
    }

    /// Draws it fitted into the middle of `rect`; `flipped`: it looks the other way.
    pub fn draw(&self, list: &mut UiDrawList, rect: [f32; 4], flipped: bool, alpha: f32) {
        let icon = match self {
            Self::Face(face) => return face.draw(list, rect, flipped, alpha),
            Self::Sprite(icon) => icon,
        };
        let [w, h] = self.fitted([rect[2], rect[3]]);
        if w <= 0.0 {
            return;
        }
        let [sx, sy, sw, sh] = icon.source;
        list.quad(
            TextureKey::File(icon.texture.clone()),
            [
                rect[0] + (rect[2] - w) / 2.0,
                rect[1] + (rect[3] - h) / 2.0,
                w,
                h,
            ],
            Some(if flipped {
                [sx + sw, sy, -sw, sh]
            } else {
                icon.source
            }),
            Color::WHITE.mul_alpha(alpha).to_f32(),
        );
    }
}

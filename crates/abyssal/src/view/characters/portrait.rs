// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The heads of drawn characters for the interface: the portrait box, the
//! health window (`character-hud.md` §5 step 3, §7.3), the tab menu, the
//! command menu and conversations.

use abyssal_content::characters::LimbType;
use abyssal_sim::EntityId;
use abyssal_ui::hud::inventory::Icon;
use abyssal_ui::hud::portrait::Portrait;

use super::{CharacterViews, FRAME_TEXTURE_BASE};

/// Tells these portraits from other screens' (`HeadPainter::new`).
pub(super) const PORTRAITS: u8 = 8;

/// The species whose heads the painter knows.
const HUMAN: &str = "human";

impl CharacterViews {
    /// The head of a character drawn at least once. People have their skin
    /// colour, hair and beard; of others it is the head limb's sprite.
    pub fn portrait(&self, id: EntityId) -> Option<Portrait> {
        let v = self.visuals.get(&id)?;
        let head = { v.head }.filter(|_| v.species.eq_ignore_ascii_case(HUMAN));
        if let Some(face) = head.and_then(|h| self.faces.borrow_mut().face(h)) {
            return Some(Portrait::Face(face));
        }
        let k = v.art.limb_of_type(LimbType::Head)?;
        let t = v.textures.get(k)?;
        let index = t.base?.checked_sub(FRAME_TEXTURE_BASE)?;
        let texture = self.textures.get(index as usize)?;
        Some(Portrait::Sprite(Icon {
            texture: texture.clone(),
            source: t.src,
            origin: [0.5, 0.5],
        }))
    }
}

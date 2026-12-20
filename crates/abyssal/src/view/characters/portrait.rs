// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The head sprite of a drawn character for the HUD's portrait and health
//! window name row (`character-hud.md` §5 step 3, §7.3). Head attachments
//! and the tint mask are not drawn there yet.

use std::path::Path;
use std::sync::Arc;

use abyssal_content::characters::LimbType;
use abyssal_sim::EntityId;

use super::{CharacterViews, FRAME_TEXTURE_BASE};

impl CharacterViews {
    /// The head limb's texture and source rectangle (head cell applied) of
    /// a character drawn at least once.
    pub fn head_sprite(&self, id: EntityId) -> Option<(Arc<Path>, [f32; 4])> {
        let v = self.visuals.get(&id)?;
        let k = v.art.limb_of_type(LimbType::Head)?;
        let t = v.textures.get(k)?;
        let index = t.base?.checked_sub(FRAME_TEXTURE_BASE)?;
        let texture = self.textures.get(index as usize)?;
        Some((Arc::clone(texture), t.src))
    }
}

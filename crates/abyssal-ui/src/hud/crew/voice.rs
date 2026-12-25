// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The loudspeaker that shows who talks, in the crew list and in the lobby, and the menu that turns
//! a player's voice off.
//! Rules: docs/specs/net-voice.md §7; docs/specs/crew-and-orders.md §4.11.

use super::{CrewAction, CrewModel};
use crate::ui::{MenuOption, NodeId, Ui, UiEvent};

/// The style of the icon.
pub(crate) const ICON: &str = "GUISoundIcon";
/// The style of the icon of somebody who cannot be heard.
pub(crate) const ICON_MUTED: &str = "GUISoundIconDisabled";
/// The `GUISoundIcon` style's `sheetindices` (vanilla: (0,1), (1,1),
/// (0,2), (1,2)), quietest first (`crew-and-orders.md` §4.11).
const CELLS: [(u32, u32); 4] = [(0, 1), (1, 1), (0, 2), (1, 2)];

/// The cell (column, row) of the icon's sheet for a level; `None`: the icon is hidden.
pub(crate) fn cell(level: f32) -> Option<(u32, u32)> {
    let step = (level * CELLS.len() as f32).floor().max(0.0) as usize;
    (level > 0.0).then(|| CELLS[step.min(CELLS.len() - 1)])
}

/// The voice of a player's character in the crew list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MemberVoice {
    /// The tool tip of the mark that they cannot be heard, if so.
    pub muted: Option<String>,
    /// The entry of their menu (`Mute` or `Unmute`); `None` for the player's own character.
    pub menu: Option<String>,
}

/// The open menu of a player: whose, and whether they are to be muted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PlayerMenu {
    node: NodeId,
    character: u16,
    mute: bool,
}

impl PlayerMenu {
    /// Opens the menu of the player a row belongs to.
    pub fn open(ui: &mut Ui, model: &CrewModel, character: u16) -> Option<Self> {
        let member = model.member(character)?;
        let voice = member.voice.as_ref()?;
        let entry = MenuOption::new(voice.menu.clone()?);
        Some(Self {
            node: ui.open_context_menu(&member.name, vec![entry]),
            character,
            mute: voice.muted.is_none(),
        })
    }

    /// The menu's id (tests).
    #[cfg(test)]
    pub fn node(&self) -> NodeId {
        self.node
    }

    /// What was chosen in it.
    pub fn chosen(&self, events: &[UiEvent]) -> Option<CrewAction> {
        let here = |e: &UiEvent| matches!(e, UiEvent::MenuChosen(node, _) if *node == self.node);
        events.iter().any(here).then_some(CrewAction::Mute {
            character: self.character,
            muted: self.mute,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_has_four_steps() {
        assert_eq!(cell(0.0), None);
        assert_eq!(cell(-1.0), None);
        assert_eq!(cell(0.01), Some((0, 1)));
        assert_eq!(cell(0.3), Some((1, 1)));
        assert_eq!(cell(0.5), Some((0, 2)));
        assert_eq!(cell(1.0), Some((1, 2)));
        assert_eq!(cell(7.0), Some((1, 2)));
    }
}

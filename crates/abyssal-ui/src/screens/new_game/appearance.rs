// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew page's appearance menu for one character on another screen
//! (the multiplayer lobby): the menu with a portrait beside it.
//! Rules: `docs/specs/campaign-setup.md` §6.6,
//! `docs/specs/net-lobby-screen.md` §8.2.

use std::sync::Arc;

use abyssal_core::random::MtRandom;

use super::crew::{CrewArt, CrewPage, Look, Member, Menu};
use crate::draw::UiDrawList;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::net_lobby::Appearance;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Width of the menu; the portrait has the rest.
const MENU_WIDTH: f32 = 0.75;
/// Size of the randomise button, and what the crew page makes of its row.
const RANDOMIZE: f32 = 0.12 / 1.3;

/// The menu and every portrait of its character.
#[derive(Debug)]
pub struct AppearanceMenu {
    page: CrewPage,
    /// More components that show the portrait.
    portraits: Vec<NodeId>,
    reported: Option<Look>,
}

impl Look {
    /// The look with these tags and indices; a random one when no head has
    /// the tags.
    fn from_appearance(art: &CrewArt, a: &Appearance) -> Self {
        let has = |tags: &[String]| {
            tags.len() == a.tags.len()
                && tags
                    .iter()
                    .all(|t| a.tags.iter().any(|o| o.eq_ignore_ascii_case(t)))
        };
        match art.looks.presets.iter().position(|p| has(&p.tags)) {
            Some(preset) => Self {
                preset,
                indices: [a.hair, a.beard, a.moustache, a.face_attachment],
                colors: [a.hair_color, a.facial_hair_color, a.skin_color],
            },
            None => {
                let mut rng = MtRandom::from_u32(fastrand::u32(..));
                Self::from_choice(art, art.looks.roll(&mut rng))
            }
        }
    }

    fn appearance(&self, art: &CrewArt) -> Appearance {
        let [hair, beard, moustache, face_attachment] = self.indices;
        let [hair_color, facial_hair_color, skin_color] = self.colors;
        let preset = art.looks.presets.get(self.preset);
        Appearance {
            tags: preset.map(|p| p.tags.clone()).unwrap_or_default(),
            hair,
            beard,
            moustache,
            face_attachment,
            hair_color,
            facial_hair_color,
            skin_color,
        }
    }
}

impl CrewArt {
    /// A random look for somebody who has never chosen one.
    #[must_use]
    pub fn random_appearance(&self) -> Appearance {
        Look::from_appearance(self, &Appearance::default()).appearance(self)
    }
}

impl AppearanceMenu {
    /// Builds the menu into `parent`; `screen` tells its images from those
    /// of other painters (see [`super::HeadPainter::new`]).
    pub fn build(
        ui: &mut Ui,
        parent: NodeId,
        t: &dyn MenuTexts,
        art: Option<Arc<CrewArt>>,
        look: &Appearance,
        screen: u8,
    ) -> Self {
        let mut page = CrewPage::new(parent, art.clone(), None);
        page.for_screen(screen, 1.0 / MENU_WIDTH);
        let appearance = ui.frame(
            Some(parent),
            Layout::rel(MENU_WIDTH, 1.0).anchor(Anchor::CenterLeft),
            StyleRef::None,
        );
        ui.set_focusable(appearance, false);
        let portrait = ui.custom(
            Some(parent),
            Layout::rel(1.0 - MENU_WIDTH, 1.0)
                .anchor(Anchor::CenterRight)
                .rel_offset(-0.01, 0.0),
        );
        let corner = ui.frame(
            Some(parent),
            Layout::rel(RANDOMIZE, RANDOMIZE)
                .basis(ScaleBasis::Smallest)
                .anchor(Anchor::BottomRight)
                .rel_offset(0.01, 0.005),
            StyleRef::None,
        );
        ui.set_focusable(corner, false);
        let look = art
            .as_ref()
            .filter(|a| !a.looks.presets.is_empty())
            .map(|a| Look::from_appearance(a, look));
        page.members.push(Member {
            job: 0,
            variant: 0,
            name: String::new(),
            // Its name is not the menu's to make up.
            named_by_user: true,
            look,
            head_preview: None,
            color_preview: None,
            shown: None,
            portrait,
            job_row: corner,
            job_name: portrait,
            name_box: portrait,
            appearance,
            menu: Menu::default(),
        });
        page.build_menu(ui, t, 0);
        ui.recompute();
        page.update(ui);
        Self {
            page,
            portraits: Vec::new(),
            reported: look,
        }
    }

    /// A further component that shows the portrait.
    pub fn portrait(&mut self, ui: &mut Ui, parent: NodeId, layout: Layout) -> NodeId {
        let id = ui.custom(Some(parent), layout);
        self.portraits.push(id);
        id
    }

    /// Shows another look, unless it is the present one.
    pub fn set(&mut self, ui: &mut Ui, t: &dyn MenuTexts, look: &Appearance) {
        let Some(art) = self.page.art() else { return };
        let Some(m) = self.page.members.first_mut() else {
            return;
        };
        if m.look.is_some_and(|l| l.appearance(&art) == *look) || art.looks.presets.is_empty() {
            return;
        }
        m.look = Some(Look::from_appearance(&art, look));
        self.reported = m.look;
        self.page.build_menu(ui, t, 0);
        ui.recompute();
        self.page.update(ui);
    }

    /// The present look (a hovered one does not count).
    pub fn appearance(&self) -> Option<Appearance> {
        let art = self.page.art()?;
        let look = self.page.members.first()?.look?;
        Some(look.appearance(&art))
    }

    /// Handles one event; true if it was the menu's.
    pub fn handle(&mut self, ui: &mut Ui, t: &dyn MenuTexts, event: &UiEvent) -> bool {
        self.page.handle(ui, t, event)
    }

    /// Each update: previews and portraits. Returns the look when the
    /// player has changed it and let go of the sliders.
    pub fn update(&mut self, ui: &mut Ui) -> Option<Appearance> {
        self.page.update(ui);
        let m = self.page.members.first()?;
        let held = m.menu.sliders.iter().any(|s| ui.scroll_dragging(s.0));
        if held || m.look == self.reported {
            return None;
        }
        self.reported = m.look;
        self.appearance()
    }

    /// Draws a custom component if it belongs to the menu.
    pub fn draw_custom(&self, ui: &Ui, id: NodeId, list: &mut UiDrawList) {
        if self.portraits.contains(&id) {
            self.page.draw_portrait(0, ui.rect(id), list);
        } else {
            self.page.draw_custom(ui, id, list);
        }
    }

    /// The menu's parts (tests).
    #[cfg(test)]
    pub(crate) fn randomize_button(&self) -> Option<NodeId> {
        self.page.members.first()?.menu.randomize
    }
}

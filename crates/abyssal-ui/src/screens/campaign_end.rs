// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The credits at the end of the campaign, after its slideshow: the whole
//! screen scrolls by once, and a button at the bottom right ends it.
//!
//! Rules: `docs/specs/round-flow.md` §15.

use abyssal_xml::Element;

use super::credits::Credits;
use super::xml_layout::XmlContext;
use crate::rect::Anchor;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};
use crate::{InputEvent, UiDrawList, UiResources, UiSound};

/// Largest size of the button and its distance from the edges (GUI units).
const BUTTON: [f32; 2] = [300.0, 50.0];
const MARGIN: f32 = 20.0;

/// The credits screen.
pub struct CampaignEndUi {
    ui: Ui,
    credits: Credits,
    close: NodeId,
}

impl std::fmt::Debug for CampaignEndUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CampaignEndUi").finish_non_exhaustive()
    }
}

impl CampaignEndUi {
    /// The credits from the top; `root` is the root of `Credits.xml` and
    /// `close` the button's text.
    pub fn new(
        res: UiResources,
        screen: (u32, u32),
        root: Option<&Element>,
        xml: &XmlContext<'_>,
        close: &str,
    ) -> Result<Self, abyssal_font::FontError> {
        let mut ui = Ui::new(res, screen)?;
        let g = ui.scale().scale;
        let px = |v: f32| (v * g) as i32;
        let canvas = ui.canvas();
        // The whole screen, also where the interface is narrower.
        let whole = screen.0 as f32 / ui.ui_rect().w.max(1) as f32;
        let frame = ui.frame(
            Some(canvas),
            Layout::rel(whole, 1.0).anchor(Anchor::Center),
            StyleRef::None,
        );
        ui.set_focusable(frame, false);
        let credits = Credits::build(&mut ui, frame, root, xml);
        let share = |side: u32| (side as f32 * 0.1) as i32;
        let close = ui.button(
            Some(frame),
            Layout::abs(
                share(screen.0).min(px(BUTTON[0])),
                share(screen.1).min(px(BUTTON[1])),
            )
            .anchor(Anchor::BottomRight)
            .offset(px(MARGIN), px(MARGIN)),
            close,
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.recompute();
        Ok(Self { ui, credits, close })
    }

    /// Input; the wheel does not scroll.
    pub fn event(&mut self, ev: &InputEvent) {
        if !matches!(ev, InputEvent::Wheel(_)) {
            self.ui.input(ev);
        }
    }

    /// One frame; true when the credits are over.
    pub fn update(&mut self, dt: f32) -> bool {
        self.credits.advance(&mut self.ui, dt);
        if self.ui.update(dt).contains(&UiEvent::Clicked(self.close)) {
            self.credits.finish(&mut self.ui);
        }
        self.credits.finished(&self.ui)
    }

    /// UI sounds of the last update.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        self.ui.take_sounds()
    }

    /// Draws the credits; `cursor`: with the mouse cursor.
    pub fn draw(&mut self, list: &mut UiDrawList, cursor: bool) {
        if cursor {
            self.ui.draw(list);
        } else {
            self.ui.draw_layers(list, &mut |_, _, _| {});
        }
    }

    /// The mouse cursor alone, for the slides shown before the credits.
    pub fn draw_cursor(&mut self, list: &mut UiDrawList) {
        if let Some(at) = self.ui.pointer() {
            self.ui
                .draw_cursor_at(list, at, crate::style::CursorKind::Default);
        }
    }

    /// The button's rectangle (tests).
    pub fn close_button(&self) -> crate::Rect {
        self.ui.rect(self.close)
    }

    /// Texts that stick out of the button (`AGENTS.md` §5): the layout
    /// tests expect none.
    pub fn layout_problems(&self) -> Vec<String> {
        let (r, w) = (self.ui.rect(self.close), self.ui.text_width(self.close));
        (w > r.w as f32)
            .then(|| format!("{w} px of text in {r:?}"))
            .into_iter()
            .collect()
    }
}

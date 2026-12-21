// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round summary frame, the end-round button and the destination
//! picker of a campaign round. Plain data in, actions out: the content
//! comes from `abyssal-world` through the client.
//!
//! Rules: `docs/specs/campaign-ui/05-round-summary.md` §1–§5 (frame,
//! panels, header, placement, buttons), `docs/specs/round-flow.md` §7.6
//! (end-round button), §11 (the summary screen's waiting text).
//!
//! Simplified (status in `docs/specs/round-flow.md` §28): the crew rows
//! show the job's name instead of its icon and do not fade in; the
//! reputation rows are text lines without bars; the mission panel shows
//! `nomission` (missions are not modelled yet). The destination picker is
//! an Abyssal stand-in for the campaign map's destination choice
//! (`campaign-ui/01-campaign-map.md`) until the map screen exists.

use crate::color::Color;
use crate::rect::Anchor;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};
use crate::{InputEvent, UiDrawList, UiResources};

/// A crew row (`round-flow.md` §12 "Crew panel").
#[derive(Debug, Clone, PartialEq)]
pub struct SummaryCrewRow {
    /// Name (job colour).
    pub name: String,
    /// Job display name.
    pub job: String,
    /// Name colour.
    pub name_color: Color,
    /// Status text.
    pub status: String,
    /// Status colour.
    pub status_color: Color,
    /// The controlled character's row.
    pub own: bool,
}

/// A faction line of the reputation panel.
#[derive(Debug, Clone, PartialEq)]
pub struct SummaryReputationRow {
    /// Faction name.
    pub name: String,
    /// Formatted value (`reputationformat`).
    pub value: String,
    /// Change since the round start (integer parts).
    pub change: i32,
}

/// Everything the summary shows, already in the player's language.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SummaryModel {
    /// Header text.
    pub header: String,
    /// `crew`.
    pub crew_title: String,
    /// `reputation`.
    pub reputation_title: String,
    /// Crew rows.
    pub crew: Vec<SummaryCrewRow>,
    /// Faction rows.
    pub reputation: Vec<SummaryReputationRow>,
    /// `timeonmission.label` and its value when the round had world steps.
    pub steps: Option<(String, String)>,
    /// `nomission`.
    pub no_mission: String,
    /// Game-over state (§13.1): Close hidden, Quit and Load shown.
    pub game_over: bool,
    /// `Close`.
    pub close: String,
    /// `QuitButton`.
    pub quit: String,
    /// `LoadGameButton`.
    pub load: String,
}

/// A button of the summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryAction {
    /// Close (continue).
    Close,
    /// Quit to the main menu (game over).
    Quit,
    /// Load the previous save (game over).
    Load,
}

/// The summary frame (`campaign-ui/05-round-summary.md`).
pub struct RoundSummaryUi {
    ui: Ui,
    root: Option<NodeId>,
    /// The crew and reputation lists' row holders.
    rows: Vec<NodeId>,
    buttons: Vec<(NodeId, SummaryAction)>,
    waiting: Option<NodeId>,
    waiting_text: String,
    time: f32,
}

impl std::fmt::Debug for RoundSummaryUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoundSummaryUi")
            .field("open", &self.root.is_some())
            .finish_non_exhaustive()
    }
}

/// Status and change colours (`gui.Green`, `gui.Red`, dark orange).
pub const GREEN: Color = Color::rgba(0, 255, 0, 255);
/// Red.
pub const RED: Color = Color::rgba(255, 0, 0, 255);
/// Dark red (causes of death).
pub const DARK_RED: Color = Color::rgba(139, 0, 0, 255);
/// Dark orange (injured, unconscious).
pub const DARK_ORANGE: Color = Color::rgba(255, 140, 0, 255);
/// Blue (new hires).
pub const BLUE: Color = Color::rgba(0, 120, 255, 255);

impl RoundSummaryUi {
    /// A closed summary.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(res, screen)?,
            root: None,
            rows: Vec::new(),
            buttons: Vec::new(),
            waiting: None,
            waiting_text: String::new(),
            time: 0.0,
        })
    }

    /// The summary is shown.
    pub fn is_open(&self) -> bool {
        self.root.is_some()
    }

    /// Shows the summary (replacing an open one).
    pub fn open(&mut self, m: &SummaryModel) {
        self.close();
        let ui = &mut self.ui;
        let canvas = ui.canvas();
        let g = ui.scale().scale;
        let pd = (25.0 * g) as i32;
        let ps = (20.0 * g) as i32;
        let (sw, sh) = ui.screen();
        let full_w = sw as f32 / ui.ui_rect().w.max(1) as f32;
        let root = ui.frame(
            Some(canvas),
            Layout::rel(full_w, 1.0).anchor(Anchor::Center),
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        let panel = |w: f32, h: f32, min: [i32; 2]| -> [i32; 2] {
            [
                ((sw as f32 * w) as i32).max(min[0]),
                ((sh as f32 * h) as i32).max(min[1]),
            ]
        };
        let crew_size = panel(0.35, 0.4, [400, 350]);
        let mission_size = panel(0.5, 0.4, [400, 87]);
        // §5 placement.
        let total_h = crew_size[1] + ps + mission_size[1];
        let top = (sh as i32 - total_h) / 2;
        let crew_x = -(crew_size[0] + ps) / 2;
        let crew_frame = ui.frame(
            Some(root),
            Layout::abs(crew_size[0], crew_size[1])
                .anchor(Anchor::TopCenter)
                .offset(crew_x, top),
            StyleRef::Default,
        );
        let rep_frame = ui.frame(
            Some(root),
            Layout::abs(crew_size[0], crew_size[1])
                .anchor(Anchor::TopCenter)
                .offset((crew_size[0] + ps) / 2, top),
            StyleRef::Default,
        );
        let mission_frame = ui.frame(
            Some(root),
            Layout::abs(mission_size[0], mission_size[1])
                .anchor(Anchor::TopCenter)
                .offset(0, top + crew_size[1] + ps),
            StyleRef::Default,
        );
        // §3 header: above the crew frame, spanning both panels.
        if !m.header.is_empty() {
            let header = ui.text(
                Some(root),
                Layout::abs(2 * crew_size[0] + ps, crew_size[1] / 2)
                    .anchor(Anchor::TopCenter)
                    .pivot(Anchor::BottomCenter)
                    .offset(0, top),
                &m.header,
                Alignment::BOTTOM_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(header, Some("LargeFont"), true, None);
        }
        // §2 crew panel.
        let inner = |ui: &mut Ui, frame: NodeId, size: [i32; 2]| {
            let f = ui.frame(
                Some(frame),
                Layout::abs(size[0] - 2 * pd, size[1] - 2 * pd).anchor(Anchor::Center),
                StyleRef::Named("InnerFrame"),
            );
            let content = ui.group(
                Some(f),
                Layout::rel(0.95, 0.95).anchor(Anchor::Center),
                false,
                Anchor::TopLeft,
            );
            ui.set_group(content, 0, 0.0, true);
            content
        };
        let crew_content = inner(ui, crew_frame, crew_size);
        let title = |ui: &mut Ui, parent: NodeId, text: &str| {
            let t = ui.text(
                Some(parent),
                Layout::rel(1.0, 0.0),
                text,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(t, Some("SubHeadingFont"), false, None);
            let h = ui.fit_text_height(t);
            ui.set_abs_size(t, [ui.rect(parent).w, (2.0 * h as f32 * g) as i32]);
            ui.set_fixed_size(t, true);
        };
        title(ui, crew_content, &m.crew_title);
        let crew_list = ui.list_box(Some(crew_content), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_scroll_always(crew_list, true);
        ui.recompute();
        let row_h = (45.0 * g) as i32;
        let crew_rows = ui.list_content(crew_list);
        let list_w = ui.rect(crew_rows).w.max(1);
        for r in &m.crew {
            let row = ui.frame(
                Some(crew_rows),
                Layout::abs(list_w, row_h),
                StyleRef::Named("ListBoxElement"),
            );
            if r.own {
                ui.set_color(row, Color::rgba(255, 255, 255, 40));
            }
            let cols = [
                (0.2, &r.job, Color::rgba(200, 200, 200, 255)),
                (0.45, &r.name, r.name_color),
                (0.35, &r.status, r.status_color),
            ];
            let mut x = 0.0;
            for (w, text, color) in cols {
                let t = ui.text(
                    Some(row),
                    Layout::rel(w, 0.9)
                        .anchor(Anchor::CenterLeft)
                        .rel_offset(x, 0.0),
                    text,
                    Alignment::CENTER,
                    StyleRef::Default,
                );
                ui.set_text_color(t, color);
                ui.set_text_truncated(t, text);
                x += w;
            }
        }
        // §4.1 reputation panel.
        let rep_content = inner(ui, rep_frame, crew_size);
        title(ui, rep_content, &m.reputation_title);
        let rep_list = ui.list_box(Some(rep_content), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.recompute();
        let rep_rows = ui.list_content(rep_list);
        let rep_w = ui.rect(rep_rows).w.max(1);
        for r in &m.reputation {
            let row = ui.frame(Some(rep_rows), Layout::abs(rep_w, row_h), StyleRef::None);
            let name = ui.text(
                Some(row),
                Layout::rel(0.5, 1.0).anchor(Anchor::CenterLeft),
                &r.name,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_truncated(name, &r.name);
            let value = if r.change == 0 {
                r.value.clone()
            } else {
                format!("{} ({:+})", r.value, r.change)
            };
            let v = ui.text(
                Some(row),
                Layout::rel(0.5, 1.0).anchor(Anchor::CenterRight),
                &value,
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            if r.change != 0 {
                ui.set_text_color(v, if r.change > 0 { GREEN } else { RED });
            }
        }
        // §4.2 mission panel.
        let mcontent = ui.group(
            Some(mission_frame),
            Layout::abs(mission_size[0] - 2 * pd, mission_size[1] - 2 * pd).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(mcontent, 0, 0.03, true);
        let minner = ui.frame(
            Some(mcontent),
            Layout::rel(1.0, 0.9),
            StyleRef::Named("InnerFrame"),
        );
        let mgroup = ui.group(
            Some(minner),
            Layout::rel(0.98, 0.93).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(mgroup, 0, 0.0, true);
        if let Some((label, value)) = &m.steps {
            let l = ui.text(
                Some(mgroup),
                Layout::rel(1.0, 0.0),
                label,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(l, Some("SubHeadingFont"), false, None);
            ui.fit_text_height(l);
            ui.set_fixed_size(l, true);
            let v = ui.text(
                Some(l),
                Layout::rel(1.0, 1.0),
                value,
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            ui.set_focusable(v, false);
        }
        let none = ui.text(
            Some(mgroup),
            Layout::rel(1.0, 0.4),
            &m.no_mission,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(none, Some("LargeFont"), false, None);
        // Buttons: right to left.
        let area = ui.group(
            Some(mcontent),
            Layout::rel(1.0, 0.1).anchor(Anchor::BottomCenter),
            true,
            Anchor::BottomRight,
        );
        ui.set_group(area, 0, 0.025, false);
        let button_h = ui.style_height("GUIButton").unwrap_or(35);
        ui.set_abs_size(area, [ui.rect(mcontent).w, button_h]);
        ui.set_fixed_size(area, true);
        let mut buttons = Vec::new();
        let labels: Vec<(&str, SummaryAction)> = if m.game_over {
            vec![
                (&m.quit, SummaryAction::Quit),
                (&m.load, SummaryAction::Load),
            ]
        } else {
            vec![(&m.close, SummaryAction::Close)]
        };
        for (text, action) in labels {
            let b = ui.button(
                Some(area),
                Layout::rel(0.25, 1.0),
                text,
                Alignment::CENTER,
                StyleRef::Default,
            );
            buttons.push((b, action));
        }
        self.root = Some(root);
        self.rows = vec![crew_rows, rep_rows];
        self.buttons = buttons;
        self.ui.recompute();
    }

    /// Shows `campaignstartingpleasewait` with 1–3 dots at 95 % of the
    /// height (round-flow §11 step 1); `None` hides it.
    pub fn set_waiting(&mut self, text: Option<&str>) {
        match (text, self.waiting) {
            (Some(t), None) => {
                let canvas = self.ui.canvas();
                let id = self.ui.text(
                    Some(canvas),
                    Layout::rel(1.0, 0.0)
                        .anchor(Anchor::TopCenter)
                        .rel_offset(0.0, 0.95),
                    t,
                    Alignment::CENTER,
                    StyleRef::Default,
                );
                self.ui.set_text_options(id, Some("LargeFont"), false, None);
                self.ui.set_text_color(id, Color::rgba(255, 255, 255, 255));
                self.waiting = Some(id);
                self.waiting_text = t.to_owned();
            }
            (None, Some(id)) => {
                self.ui.remove(id);
                self.waiting = None;
            }
            _ => {}
        }
    }

    /// Hides the summary.
    pub fn close(&mut self) {
        if let Some(r) = self.root.take() {
            self.ui.remove(r);
        }
        self.buttons.clear();
    }

    /// Input.
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::Resized(w, h) = ev {
            self.ui.resize((*w, *h));
        }
        if self.root.is_some() {
            self.ui.input(ev);
        }
    }

    /// One frame: the clicked button, if any. Escape and the secondary
    /// button close it while Close is shown (round-flow §7.3 step 3) —
    /// the caller passes those as `dismiss`.
    pub fn update(&mut self, dt: f32, dismiss: bool) -> Option<SummaryAction> {
        self.time += dt;
        if let Some(id) = self.waiting {
            let dots = (self.time as i64).rem_euclid(3) as usize + 1;
            let text = format!("{}{}", self.waiting_text, ".".repeat(dots));
            self.ui.set_text(id, &text);
        }
        let events = self.ui.update(dt);
        let clicked = events.iter().find_map(|e| match e {
            UiEvent::Clicked(id) => self.buttons.iter().find(|(b, _)| b == id).map(|(_, a)| *a),
            _ => None,
        });
        if clicked.is_some() {
            return clicked;
        }
        let can_close = self.buttons.iter().any(|(_, a)| *a == SummaryAction::Close);
        (dismiss && can_close && self.root.is_some()).then_some(SummaryAction::Close)
    }

    /// UI sounds of the last update.
    pub fn take_sounds(&mut self) -> Vec<crate::UiSound> {
        self.ui.take_sounds()
    }

    /// Draws the summary.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.ui.draw(list);
    }
}

/// What the end-round controls report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndRoundAction {
    /// The end-round button was clicked.
    Clicked,
    /// A destination of the picker was chosen (index into its entries).
    Destination(usize),
    /// The picker was cancelled.
    Cancel,
}

/// The end-round button (round-flow §7.6) and the destination picker.
pub struct EndRoundUi {
    ui: Ui,
    button: NodeId,
    label: Option<String>,
    /// The picker's entry buttons and its cancel button.
    picker: Option<(Vec<NodeId>, NodeId)>,
    picker_box: Option<super::message_box::MessageBox>,
}

impl std::fmt::Debug for EndRoundUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EndRoundUi")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl EndRoundUi {
    /// The hidden button.
    pub fn new(res: UiResources, screen: (u32, u32)) -> Result<Self, abyssal_font::FontError> {
        let mut ui = Ui::new(res, screen)?;
        let canvas = ui.canvas();
        let s = ui.scale();
        let w = (450.0 * s.x_scale) as i32;
        let h = (40.0 * s.y_scale) as i32;
        let style = if ui.resources().styles.style("EndRoundButton").is_some() {
            StyleRef::Named("EndRoundButton")
        } else {
            StyleRef::Default
        };
        let button = ui.button(
            Some(canvas),
            Layout::abs(w, h)
                .anchor(Anchor::TopCenter)
                .offset(0, (10.0 * s.y_scale) as i32),
            "",
            Alignment::CENTER,
            style,
        );
        ui.set_visible(button, false);
        Ok(Self {
            ui,
            button,
            label: None,
            picker: None,
            picker_box: None,
        })
    }

    /// Shows the button with a label, or hides it (`None`). The label is
    /// truncated to the button width − 5 with the full text as tooltip.
    pub fn set_label(&mut self, label: Option<&str>) {
        if self.label.as_deref() == label {
            return;
        }
        self.label = label.map(str::to_owned);
        match label {
            Some(t) => {
                self.ui.set_visible(self.button, true);
                self.ui.set_text_truncated(self.button, t);
                self.ui.set_tooltip(self.button, Some(t.to_owned()));
            }
            None => self.ui.set_visible(self.button, false),
        }
    }

    /// The picker is open.
    pub fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    /// Opens the destination picker: a list of entries and a cancel
    /// button.
    pub fn open_picker(&mut self, title: &str, entries: &[String], cancel: &str) {
        self.close_picker();
        let mut labels = entries.to_vec();
        labels.push(cancel.to_owned());
        let (mb, _) = super::message_box::MessageBox::build_custom(
            &mut self.ui,
            title,
            &labels,
            [0.3, 0.5],
            [400, 300],
        );
        let buttons = mb.buttons().to_vec();
        let (entry_buttons, cancel_button) = buttons.split_at(buttons.len().saturating_sub(1));
        if let Some(&cancel) = cancel_button.first() {
            self.picker = Some((entry_buttons.to_vec(), cancel));
            self.picker_box = Some(mb);
        } else {
            mb.close(&mut self.ui);
        }
    }

    /// Closes the picker.
    pub fn close_picker(&mut self) {
        if let Some(mb) = self.picker_box.take() {
            mb.close(&mut self.ui);
        }
        self.picker = None;
    }

    /// Input; true when the controls took it (the open picker takes all
    /// input except resizes, focus changes and scripted frame barriers).
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        if let InputEvent::Resized(w, h) = ev {
            self.ui.resize((*w, *h));
            return false;
        }
        if matches!(ev, InputEvent::Barrier | InputEvent::Focused(_)) {
            return false;
        }
        let visible = self.label.is_some() || self.picker.is_some();
        if !visible {
            return false;
        }
        self.ui.input(ev);
        let over = self.ui.mouse_on().is_some();
        self.picker.is_some() || (over && matches!(ev, InputEvent::Button { .. }))
    }

    /// One frame.
    pub fn update(&mut self, dt: f32) -> Option<EndRoundAction> {
        let events = self.ui.update(dt);
        for e in &events {
            if let UiEvent::Clicked(id) = e {
                if *id == self.button && self.picker.is_none() {
                    return Some(EndRoundAction::Clicked);
                }
                if let Some((entries, cancel)) = &self.picker {
                    if id == cancel {
                        return Some(EndRoundAction::Cancel);
                    }
                    if let Some(i) = entries.iter().position(|b| b == id) {
                        return Some(EndRoundAction::Destination(i));
                    }
                }
            }
        }
        None
    }

    /// UI sounds of the last update.
    pub fn take_sounds(&mut self) -> Vec<crate::UiSound> {
        self.ui.take_sounds()
    }

    /// The mouse is on the button or the open picker: GUI under the mouse
    /// for the game HUD (a weapon's crosshair gives way to the cursor,
    /// `character-hud.md` §13.3).
    pub fn mouse_on_ui(&self) -> bool {
        self.picker.is_some() || (self.label.is_some() && self.ui.mouse_on().is_some())
    }

    /// The cursor these controls ask for while the mouse is on them
    /// (`gui-layout.md` §6), else `None`. The game HUD draws the one
    /// cursor, last (`character-hud.md` §14).
    pub fn cursor_kind(&self) -> Option<crate::style::CursorKind> {
        self.mouse_on_ui().then(|| self.ui.cursor_kind())
    }

    /// Draws the controls and the button's tool tip, without a cursor:
    /// the game HUD draws the only cursor after everything (a second one
    /// here showed the arrow over a turret's crosshair, user report
    /// 2026-12-21).
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.ui.draw_layers(list, &mut |_, _, _| {});
        self.ui.draw_tooltip_layer(list);
    }
}

#[cfg(test)]
mod tests_support {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use crate::UiResources;
    use crate::style::{StyleRegistry, StyleSource};

    const STYLE: &str = r#"<style>
  <GUIButton color="255,255,255,255"/>
  <GUIFrame color="255,255,255,255"/>
  <InnerFrame color="255,255,255,255"/>
  <ListBoxElement color="0,0,0,0"/>
  <GUIMessageBox color="0,0,0,128"><GUIFrame color="255,255,255,255"/></GUIMessageBox>
</style>"#;

    /// Resources with a hand-written style.
    pub fn res() -> UiResources {
        let doc = abyssal_xml::Document::parse(STYLE).expect("style fixture");
        let resolve = |_: &str| -> Option<PathBuf> { None };
        let styles = StyleRegistry::build(&[StyleSource {
            root: &doc.root,
            priority: 0,
            resolve: &resolve,
        }]);
        UiResources {
            styles: Arc::new(styles),
            fonts: Arc::new(HashMap::new()),
            install_root: Arc::from(Path::new("/nonexistent")),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use super::*;
    use crate::input::MouseButton;
    use crate::style::{StyleRegistry, StyleSource};

    const STYLE: &str = r#"<style>
  <GUIButton color="255,255,255,255"/>
  <GUIFrame color="255,255,255,255"/>
  <InnerFrame color="255,255,255,255"/>
  <ListBoxElement color="0,0,0,0"/>
  <GUIMessageBox color="0,0,0,128"><GUIFrame color="255,255,255,255"/></GUIMessageBox>
</style>"#;

    fn res() -> UiResources {
        let doc = abyssal_xml::Document::parse(STYLE).expect("style fixture");
        let resolve = |_: &str| -> Option<PathBuf> { None };
        let styles = StyleRegistry::build(&[StyleSource {
            root: &doc.root,
            priority: 0,
            resolve: &resolve,
        }]);
        UiResources {
            styles: Arc::new(styles),
            fonts: Arc::new(HashMap::new()),
            install_root: Arc::from(Path::new("/nonexistent")),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        }
    }

    /// A click as a player makes it: the pointer arrives first (one
    /// update), then press and release.
    fn click(ui: &mut EndRoundUi, at: [f32; 2]) {
        ui.event(&InputEvent::PointerMoved(at));
        ui.update(0.016);
        ui.event(&InputEvent::Button {
            button: MouseButton::Left,
            pressed: true,
        });
        ui.event(&InputEvent::Button {
            button: MouseButton::Left,
            pressed: false,
        });
    }

    #[test]
    fn the_end_round_button_clicks_and_the_picker_chooses() {
        let mut ui = EndRoundUi::new(res(), (1920, 1080)).unwrap();
        // Hidden: clicks do nothing.
        click(&mut ui, [960.0, 30.0]);
        assert_eq!(ui.update(0.016), None);
        ui.set_label(Some("Leave Somewhere"));
        assert_eq!(ui.update(0.016), None);
        let b = ui.ui.rect(ui.button);
        assert_eq!((b.w, b.h), (450, 40), "450 × 40 at 1080p");
        let at = [(b.x + b.w / 2) as f32, (b.y + b.h / 2) as f32];
        click(&mut ui, at);
        assert_eq!(ui.update(0.016), Some(EndRoundAction::Clicked));
        ui.open_picker("Destination", &["A".into(), "B".into()], "Cancel");
        assert!(ui.picker_open());
        ui.update(0.016);
        let (entries, _) = ui.picker.clone().unwrap();
        let r = ui.ui.rect(entries[1]);
        click(&mut ui, [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32]);
        assert_eq!(ui.update(0.016), Some(EndRoundAction::Destination(1)));
    }

    #[test]
    fn the_summary_places_panels_and_offers_its_buttons() {
        let mut s = RoundSummaryUi::new(res(), (1920, 1080)).unwrap();
        let mut m = SummaryModel {
            header: "Header".into(),
            crew: vec![SummaryCrewRow {
                name: "Ann".into(),
                job: "Captain".into(),
                name_color: GREEN,
                status: "OK".into(),
                status_color: GREEN,
                own: true,
            }],
            close: "Close".into(),
            ..SummaryModel::default()
        };
        m.crew.push(m.crew[0].clone());
        s.open(&m);
        assert!(s.is_open());
        assert_eq!(s.buttons.len(), 1);
        // Rows stack down the list (45 px at GUI scale 1).
        s.ui.recompute();
        let rows = s.ui.children(s.rows[0]);
        assert_eq!(rows.len(), 2);
        let (a, b) = (s.ui.rect(rows[0]), s.ui.rect(rows[1]));
        assert_eq!(a.h, 45);
        assert!(b.y >= a.y + a.h, "{a:?} {b:?}");
        // Escape closes while Close is shown.
        assert_eq!(s.update(0.016, true), Some(SummaryAction::Close));
        m.game_over = true;
        s.open(&m);
        assert_eq!(
            s.buttons.iter().map(|b| b.1).collect::<Vec<_>>(),
            vec![SummaryAction::Quit, SummaryAction::Load]
        );
        assert_eq!(s.update(0.016, true), None, "no Escape in game over");
    }
}

#[cfg(test)]
mod frame_tests {
    use super::tests_support::res;
    use super::*;
    use crate::input::MouseButton;

    #[test]
    fn a_scripted_click_over_frames_opens_the_picker_that_stays_open() {
        let mut ui = EndRoundUi::new(res(), (1920, 1080)).unwrap();
        let frame = |ui: &mut EndRoundUi, ev: Option<InputEvent>| {
            let open = ui.picker_open();
            ui.set_label((!open).then_some("Leave"));
            if let Some(e) = ev {
                ui.event(&e);
            }
            ui.update(0.016)
        };
        frame(&mut ui, None);
        frame(&mut ui, Some(InputEvent::PointerMoved([960.0, 29.0])));
        frame(
            &mut ui,
            Some(InputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
            }),
        );
        let a = frame(
            &mut ui,
            Some(InputEvent::Button {
                button: MouseButton::Left,
                pressed: false,
            }),
        );
        assert_eq!(a, Some(EndRoundAction::Clicked));
        ui.open_picker("Destination", &["A".into()], "Cancel");
        for _ in 0..30 {
            assert_eq!(frame(&mut ui, None), None);
        }
        assert!(ui.picker_open());
    }
}

#[cfg(test)]
mod cursor_tests {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use super::tests_support::res;
    use super::*;
    use crate::draw::{DrawCmd, TextureKey};
    use crate::style::{CursorKind, StyleRegistry, StyleSource};

    /// Hovered, the button is GUI under the mouse and asks for its cursor;
    /// elsewhere (or hidden) it asks for nothing.
    #[test]
    fn the_end_round_button_reports_the_mouse_and_its_cursor() {
        let mut ui = EndRoundUi::new(res(), (1920, 1080)).unwrap();
        ui.event(&InputEvent::PointerMoved([960.0, 29.0]));
        ui.update(0.016);
        assert!(!ui.mouse_on_ui(), "hidden button");
        assert_eq!(ui.cursor_kind(), None);
        ui.set_label(Some("Leave"));
        ui.event(&InputEvent::PointerMoved([960.0, 29.0]));
        ui.update(0.016);
        assert!(ui.mouse_on_ui());
        assert_eq!(ui.cursor_kind(), Some(CursorKind::Hand));
        ui.event(&InputEvent::PointerMoved([960.0, 600.0]));
        ui.update(0.016);
        assert!(!ui.mouse_on_ui());
        assert_eq!(ui.cursor_kind(), None);
    }

    /// With the install's cursor sprites: the controls never draw a cursor
    /// of their own (user report 2026-12-21: the arrow over a turret's
    /// crosshair came from here). Needs `ABYSSAL_GAME_DIR`.
    #[test]
    #[ignore = "needs ABYSSAL_GAME_DIR"]
    fn the_end_round_controls_draw_no_cursor() {
        let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
        let bytes = std::fs::read(root.join("Content/UI/style.xml")).expect("style.xml");
        let doc = abyssal_xml::Document::parse_bytes(&bytes).expect("style.xml");
        let resolve_root = root.clone();
        let resolve = move |p: &str| -> Option<PathBuf> {
            let path = resolve_root.join(p);
            path.exists().then_some(path)
        };
        let styles = StyleRegistry::build(&[StyleSource {
            root: &doc.root,
            priority: 0,
            resolve: &resolve,
        }]);
        let cursors: Vec<_> = [CursorKind::Default, CursorKind::Hand]
            .iter()
            .filter_map(|k| styles.cursor(*k))
            .filter_map(|c| c.sprite.texture.clone().zip(c.sprite.source))
            .collect();
        assert!(!cursors.is_empty(), "the install has cursor sprites");
        let res = UiResources {
            styles: Arc::new(styles),
            fonts: Arc::new(HashMap::new()),
            install_root: Arc::from(Path::new(&root)),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        };
        let mut ui = EndRoundUi::new(res, (1920, 1080)).unwrap();
        ui.set_label(Some("Leave"));
        for at in [[960.0, 29.0], [960.0, 600.0]] {
            ui.event(&InputEvent::PointerMoved(at));
            ui.update(0.016);
            let mut list = UiDrawList::default();
            ui.draw(&mut list);
            let cursor_quads = list.cmds.iter().filter(|c| match c {
                DrawCmd::Quad {
                    texture: TextureKey::File(t),
                    src: Some(src),
                    ..
                } => cursors
                    .iter()
                    .any(|(ct, cs)| ct == t && cs.map(|v| v as f32) == *src),
                _ => false,
            });
            assert_eq!(cursor_quads.count(), 0, "no cursor at {at:?}");
        }
    }
}

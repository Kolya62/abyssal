// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round summary frame and the end-round button of a campaign round.
//! Plain data in, actions out: the content comes from `abyssal-world`
//! through the client.
//!
//! Rules: `docs/specs/campaign-ui/05-round-summary.md` §1–§5 (frame,
//! panels, header, placement, buttons), `docs/specs/round-flow.md` §7.6
//! (end-round button), §11 (the summary screen's waiting text).
//!
//! The faction elements are the tab menu's (`docs/specs/tab-menu.md` §7).

use abyssal_core::collections::HashMap;

use crate::color::Color;
use crate::hud::character::paint::{measure, named};
use crate::hud::inventory::Icon;
use crate::hud::tab_menu::build::{OWN_ROW, limit};
use crate::hud::tab_menu::rules::{difficulty_color, mission_icon_size};
use crate::hud::tab_menu::{Custom, FactionView, draw_custom, faction_list};
use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
pub use crate::style::SpriteDef;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};
use crate::{InputEvent, UiDrawList, UiResources};

/// A crew row (`round-flow.md` §12 "Crew panel").
#[derive(Debug, Clone, PartialEq)]
pub struct SummaryCrewRow {
    /// Name (job colour).
    pub name: String,
    /// Job display name (the icon's tooltip).
    pub job: String,
    /// The job's icon, drawn in the name's colour.
    pub icon: Option<Icon>,
    /// Name colour (the job's).
    pub name_color: Color,
    /// Status text.
    pub status: String,
    /// Status colour.
    pub status_color: Color,
    /// The controlled character's row.
    pub own: bool,
}

/// A mission of the mission panel (`campaign-ui/05-round-summary.md` §4.2,
/// `missions.md` §9.4).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SummaryMissionRow {
    /// Name (rich text).
    pub header: String,
    /// Difficulty icons.
    pub difficulty: u32,
    /// Texts in order (rich).
    pub texts: Vec<String>,
    /// The mission's icon and its colour.
    pub icon: Option<(SpriteDef, Color)>,
    /// Completed (`Some(true)`) or failed (`Some(false)`) mark over it.
    pub state: Option<bool>,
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
    /// The factions with their values now and at the round start.
    pub factions: Vec<FactionView>,
    /// `timeonmission.label` and its value when the round had world steps.
    pub steps: Option<(String, String)>,
    /// The missions (§4.2); empty: `nomission`.
    pub missions: Vec<SummaryMissionRow>,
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
    /// The row holders of the crew, the reputation and the mission list.
    rows: Vec<NodeId>,
    buttons: Vec<(NodeId, SummaryAction)>,
    waiting: Option<NodeId>,
    waiting_text: String,
    time: f32,
    header: Option<NodeId>,
    closable: bool,
    /// What still fades in, and the seconds since the summary opened.
    appearing: Vec<Appearing>,
    shown: f32,
    /// Parts with their own drawing, and when they appear.
    custom: HashMap<NodeId, (Custom, f32)>,
}

impl std::fmt::Debug for RoundSummaryUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoundSummaryUi")
            .field("open", &self.root.is_some())
            .finish_non_exhaustive()
    }
}

/// The original's built-in `gui.Green`, for a style without that slot.
pub const GREEN: Color = Color::rgba(154, 213, 163, 255);
/// The original's built-in `gui.Red`.
pub const RED: Color = Color::rgba(245, 105, 105, 255);
/// Dark red (causes of death).
pub const DARK_RED: Color = Color::rgba(139, 0, 0, 255);
/// Dark orange (injured, unconscious).
pub const DARK_ORANGE: Color = Color::rgba(255, 140, 0, 255);
/// The original's built-in `gui.Blue` (new hires).
pub const BLUE: Color = Color::rgba(126, 211, 224, 255);

/// One mission of the list (`tab-menu.md` §6.5): the icon with its mark, and
/// beside it the name, the difficulty and the texts, as high as they need.
fn mission_row(ui: &mut Ui, list: NodeId, m: &SummaryMissionRow, g: f32) -> MissionRowNodes {
    let line = |ui: &mut Ui, font: &str| measure(ui, font, "T")[1];
    let (large, small) = (line(ui, "SubHeadingFont"), line(ui, "Font"));
    let size = mission_icon_size(large, small) as i32;
    let gap = (5.0 * g) as i32;
    let width = ui.rect(list).w;
    let row = ui.group(Some(list), Layout::abs(width, size), true, Anchor::TopLeft);
    ui.set_group(row, gap, 0.0, true);
    let icon = ui.image(Some(row), Layout::abs(size, size), StyleRef::None);
    ui.set_fixed_size(icon, true);
    ui.set_focusable(icon, false);
    if let Some((sprite, color)) = &m.icon {
        ui.set_image_sprite(icon, Some(sprite.clone()));
        ui.set_color(icon, *color);
    }
    let mut mark = None;
    if let Some(done) = m.state {
        let style = if done {
            "MissionCompletedIcon"
        } else {
            "MissionFailedIcon"
        };
        let layout = Layout::rel(1.0, 1.0).anchor(Anchor::Center);
        let node = ui.image(Some(icon), layout, StyleRef::Named(style));
        ui.set_focusable(node, false);
        mark = Some(node);
    }
    let column = ui.group(Some(row), Layout::rel(0.744, 1.0), false, Anchor::TopLeft);
    ui.set_group(column, gap, 0.0, false);
    ui.recompute();
    let add = |ui: &mut Ui, text: &str, font: &'static str| {
        let t = ui.text(
            Some(column),
            Layout::rel(1.0, 0.0),
            text,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(t, Some(font), true, None);
    };
    if !m.header.is_empty() {
        add(ui, &m.header, "SubHeadingFont");
    }
    if m.difficulty > 0 {
        let h = small.ceil() as i32;
        let icons = ui.group(
            Some(column),
            Layout::abs(ui.rect(column).w, h),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(icons, 1, 0.0, false);
        ui.indent_like_text(icons, column);
        let color = difficulty_color(
            m.difficulty,
            named(ui, "gui.Green", Color::rgba(0, 255, 0, 255)),
            named(ui, "gui.Orange", Color::rgba(255, 165, 0, 255)),
            named(ui, "gui.Red", Color::rgba(255, 0, 0, 255)),
        );
        for _ in 0..m.difficulty {
            let d = ui.image(
                Some(icons),
                Layout::abs(h, h),
                StyleRef::Named("DifficultyIndicator"),
            );
            ui.set_color(d, color);
        }
    }
    for t in &m.texts {
        add(ui, t, "Font");
    }
    let nodes = MissionRowNodes {
        mark,
        row,
        column,
        gap,
        size,
    };
    nodes.fit(ui);
    nodes
}

/// What a mission's row needs to take its height from its texts again.
struct MissionRowNodes {
    /// The completed or failed mark on the icon.
    mark: Option<NodeId>,
    row: NodeId,
    column: NodeId,
    gap: i32,
    size: i32,
}

impl MissionRowNodes {
    fn fit(&self, ui: &mut Ui) {
        ui.fit_text_column(self.row, self.column, self.gap, self.size);
    }
}

// Matches original behaviour: `campaign-ui/05-round-summary.md` §2, §4.2.
/// Seconds between two things that appear, and how long each takes.
const APPEAR_STEP: f32 = 0.25;
const APPEAR_TIME: f32 = 0.15;
/// A mark swells to this size and back until this long after it appeared.
const PULSE: f32 = 1.5;
const PULSE_TIME: f32 = 1.0;

/// Something that appears a while after the summary.
#[derive(Debug, Clone)]
struct Appearing {
    after: f32,
    /// Its colours when it is there.
    colors: [Color; 5],
    node: NodeId,
    /// A text (its colour is the first).
    text: bool,
    /// A mark: its size, for the pulse.
    pulse: Option<i32>,
}

impl Appearing {
    fn show(&self, ui: &mut Ui, time: f32) {
        let alpha = ((time - self.after) / APPEAR_TIME).clamp(0.0, 1.0);
        let faded = |c: Color| Color::rgba(c.r, c.g, c.b, (f32::from(c.a) * alpha) as u8);
        if self.text {
            ui.set_text_color(self.node, faded(self.colors[0]));
        } else {
            ui.set_state_colors(self.node, self.colors.map(faded));
        }
        if let Some(size) = self.pulse {
            let t = (time / (PULSE_TIME + self.after)).clamp(0.0, 1.0);
            let swell = 1.0 + (PULSE - 1.0) * (t * std::f32::consts::PI).sin();
            let size = (size as f32 * swell) as i32;
            ui.set_abs_size(self.node, [size, size]);
        }
    }

    /// Nothing changes any more.
    fn done(&self, time: f32) -> bool {
        time > self.after + APPEAR_TIME.max(self.pulse.map_or(0.0, |_| PULSE_TIME))
    }
}

/// The header stays on the screen: a text that is too high for the room
/// above the panels gets a smaller font, then a smaller scale.
fn fit_header(ui: &mut Ui, id: NodeId, room: i32) {
    for (font, scale) in [
        ("LargeFont", 1.0),
        ("SubHeadingFont", 1.0),
        ("SubHeadingFont", 0.8),
        ("SubHeadingFont", 0.65),
    ] {
        ui.set_text_options(id, Some(font), true, None);
        ui.set_text_scale(id, scale);
        if ui.text_size(id)[1] <= room as f32 {
            return;
        }
    }
}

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
            header: None,
            closable: true,
            appearing: Vec::new(),
            shown: 0.0,
            custom: HashMap::default(),
        })
    }

    /// The summary is shown.
    pub fn is_open(&self) -> bool {
        self.root.is_some()
    }

    /// Shows the summary (replacing an open one); `t`: the texts of the
    /// column heads and the faction elements.
    pub fn open(&mut self, m: &SummaryModel, t: &dyn MenuTexts) {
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
        let mut header_node = None;
        let mut appearing: Vec<Appearing> = Vec::new();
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
            fit_header(ui, header, top);
            header_node = Some(header);
        }
        // §2 crew panel.
        let inner = |ui: &mut Ui, frame: NodeId, size: [i32; 2], width: f32| {
            let f = ui.frame(
                Some(frame),
                Layout::abs(size[0] - 2 * pd, size[1] - 2 * pd).anchor(Anchor::Center),
                StyleRef::Named("InnerFrame"),
            );
            let content = ui.group(
                Some(f),
                Layout::rel(width, 0.95).anchor(Anchor::Center),
                false,
                Anchor::TopLeft,
            );
            ui.set_group(content, 0, 0.0, true);
            content
        };
        let crew_content = inner(ui, crew_frame, crew_size, 0.95);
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
        // The column heads; the rows below use their widths.
        let heads = ui.group(
            Some(crew_content),
            Layout::rel(1.0, 0.0),
            true,
            Anchor::TopLeft,
        );
        let head_h = (30.0 * g) as i32;
        ui.set_limits(heads, [0, head_h], [i32::MAX, head_h]);
        ui.set_group(heads, 2, 0.0, true);
        let columns = [
            ("tabmenu.job", 0.05),
            ("name", 0.35),
            ("label.statuslabel", 0.25),
        ]
        .map(|(key, w)| {
            let b = ui.button(
                Some(heads),
                Layout::rel(w, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Named("GUIButtonSmallFreeScale"),
            );
            ui.set_text_options(b, Some("HotkeyFont"), false, Some(true));
            ui.set_focusable(b, false);
            b
        });
        let crew_list = ui.list_box(Some(crew_content), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_scroll_always(crew_list, true);
        let pad = [4.0 * g, 10.0 * g].map(|v| v as i32);
        ui.set_list_padding(crew_list, [pad[0], pad[1], 0, 0]);
        ui.recompute();
        let row_h = (45.0 * g) as i32;
        let crew_rows = ui.list_content(crew_list);
        let list_w = ui.rect(crew_rows).w.max(1);
        // The heads end where the scroll bar begins.
        ui.set_abs_size(heads, [list_w + pad[0], head_h]);
        ui.set_fixed_size(heads, true);
        // The job column holds its head's word, also a long one.
        let job = columns[0];
        let needed = ui.text_width(job).ceil() as i32 + 26;
        ui.recompute();
        if ui.rect(job).w < needed {
            let rest = list_w - needed - 4;
            let name = (rest as f32 * 0.35 / 0.6) as i32;
            for (c, w) in columns.into_iter().zip([needed, name, rest - name]) {
                ui.set_abs_size(c, [w, head_h]);
                ui.set_fixed_size(c, true);
            }
            ui.recompute();
        }
        let columns = columns.map(|c| ui.rect(c).w);
        let mut custom: HashMap<NodeId, (Custom, f32)> = HashMap::default();
        for (i, r) in m.crew.iter().enumerate() {
            let after = APPEAR_STEP * (i + 1) as f32;
            let row = ui.frame(
                Some(crew_rows),
                Layout::abs(list_w, row_h),
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_normal_color(row, if r.own { OWN_ROW } else { Color::TRANSPARENT });
            let cells = ui.group(
                Some(row),
                Layout::rel(1.0, 0.9).anchor(Anchor::Center),
                true,
                Anchor::TopLeft,
            );
            ui.set_group(cells, 2, 0.0, true);
            ui.recompute();
            let h = ui.rect(cells).h;
            let job = ui.frame(Some(cells), Layout::abs(columns[0], h), StyleRef::None);
            if let Some(icon) = r.icon.clone() {
                let node = ui.custom(Some(job), Layout::rel(1.0, 1.0));
                let color = r.name_color;
                custom.insert(node, (Custom::Icon { icon, color }, after));
                ui.set_tooltip(node, Some(r.job.clone()));
            }
            let texts = [
                (columns[1], &r.name, r.name_color, "Font"),
                (columns[2], &r.status, r.status_color, "SmallFont"),
            ];
            for (w, text, color, font) in texts {
                let shown = limit(ui, font, text, w as f32 - 4.0);
                let id = ui.text(
                    Some(cells),
                    Layout::abs(w, h),
                    &shown,
                    Alignment::CENTER,
                    StyleRef::Default,
                );
                ui.set_text_options(id, Some(font), false, None);
                ui.set_text_padding(id, [0.0; 4]);
                ui.set_text_color(id, color);
                if font == "SmallFont" {
                    ui.set_tooltip(id, Some(text.clone()));
                }
                appearing.push(Appearing {
                    after,
                    colors: [color; 5],
                    node: id,
                    text: true,
                    pulse: None,
                });
            }
            if let Some(colors) = ui.state_colors(row) {
                appearing.push(Appearing {
                    after,
                    colors,
                    node: row,
                    text: false,
                    pulse: None,
                });
            }
        }
        // §4.1 reputation panel.
        let rep_content = inner(ui, rep_frame, crew_size, 0.98);
        title(ui, rep_content, &m.reputation_title);
        let rep_list = ui.list_box(Some(rep_content), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_selectable(rep_list, false);
        ui.recompute();
        let rep_rows = ui.list_content(rep_list);
        for (node, part) in faction_list(ui, rep_rows, &m.factions, t) {
            custom.insert(node, (part, f32::NEG_INFINITY));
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
            ui.set_tooltip(l, Some(t.game("timeonmission.tooltip")));
            let h = 2 * ui.fit_text_height(l);
            ui.set_abs_size(l, [ui.rect(mgroup).w, h]);
            ui.set_fixed_size(l, true);
            let v = ui.text(
                Some(l),
                Layout::rel(1.0, 1.0),
                value,
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            ui.set_focusable(v, false);
            let line = ui.frame(
                Some(mgroup),
                Layout::rel(1.0, 0.01),
                StyleRef::Named("HorizontalLine"),
            );
            ui.set_focusable(line, false);
        }
        let mut mission_rows = None;
        if m.missions.is_empty() {
            let row = ui.group(Some(mgroup), Layout::rel(1.0, 0.4), true, Anchor::TopLeft);
            ui.set_group(row, 0, 0.025, true);
            ui.recompute();
            let side = ui.rect(row).h;
            let icon = ui.image(
                Some(row),
                Layout::abs(side, side),
                StyleRef::Named("NoMissionIcon"),
            );
            ui.set_fixed_size(icon, true);
            let none = ui.text(
                Some(row),
                Layout::rel(1.0, 1.0),
                &m.no_mission,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(none, Some("LargeFont"), true, None);
        } else {
            let list = ui.list_box(Some(mgroup), Layout::rel(1.0, 1.0), StyleRef::None);
            ui.set_list_selectable(list, false);
            ui.set_list_spacing(list, (15.0 * g) as i32);
            ui.recompute();
            let rows = ui.list_content(list);
            mission_rows = Some(rows);
            let mut built = Vec::new();
            for (i, row) in m.missions.iter().enumerate() {
                if i > 0 {
                    let line = ui.frame(
                        Some(rows),
                        Layout::rel(0.5, 0.1),
                        StyleRef::Named("HorizontalLine"),
                    );
                    ui.set_focusable(line, false);
                }
                built.push(mission_row(ui, rows, row, g));
            }
            // The scroll bar may have made the list narrower.
            ui.recompute();
            for b in &built {
                b.fit(ui);
            }
            // One mark after another, after the crew.
            let mut after = APPEAR_STEP * (m.crew.len() + 1) as f32;
            for (b, node) in built.iter().filter_map(|b| Some((b, b.mark?))) {
                appearing.push(Appearing {
                    after,
                    colors: ui.state_colors(node).unwrap_or([Color::WHITE; 5]),
                    node,
                    text: false,
                    pulse: Some(b.size),
                });
                after += APPEAR_STEP;
            }
        }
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
        self.rows.extend(mission_rows);
        self.buttons = buttons;
        self.header = header_node;
        self.appearing = appearing;
        self.custom = custom;
        self.shown = 0.0;
        for a in &self.appearing {
            a.show(&mut self.ui, 0.0);
        }
        self.ui.recompute();
    }

    /// Everything has appeared (tests and still pictures).
    pub fn skip_animation(&mut self) {
        self.advance(f32::MAX);
    }

    fn advance(&mut self, to: f32) {
        self.shown = to;
        for a in &self.appearing {
            a.show(&mut self.ui, to);
        }
        self.appearing.retain(|a| !a.done(to));
    }

    /// How much the marks of the missions are there, 0–255 (tests).
    pub fn marks(&self) -> Vec<u8> {
        let marks = self.appearing.iter().filter(|a| a.pulse.is_some());
        marks
            .filter_map(|a| Some(self.ui.state_colors(a.node)?[0].a))
            .collect()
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
        self.header = None;
        self.appearing.clear();
        self.custom.clear();
        self.buttons.clear();
    }

    /// Whether the Close button is there: not while the next round loads
    /// (round-flow §8 step 6, §11 step 3).
    pub fn set_closable(&mut self, on: bool) {
        for (b, a) in &self.buttons {
            if *a == SummaryAction::Close {
                self.ui.set_visible(*b, on);
            }
        }
        self.closable = on;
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

    /// Texts of the lists that stick out of their entry or of the list, or
    /// a header that leaves the screen (`AGENTS.md` §5): the layout tests
    /// expect none.
    pub fn layout_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for &list in self.rows.iter().take(2) {
            for row in self.ui.children(list) {
                self.texts_outside(row, row, &mut out);
            }
        }
        if let Some(h) = self.header {
            let (r, [w, high]) = (self.ui.rect(h), self.ui.text_size(h));
            if high > r.bottom() as f32 || w > r.w as f32 + 1.0 {
                out.push(format!(
                    "header: {w} × {high} px of text above {}",
                    r.bottom()
                ));
            }
        }
        let Some(&list) = self.rows.get(2) else {
            return out;
        };
        let ui = &self.ui;
        let width = ui.rect(list);
        for row in ui.children(list) {
            let outer = ui.rect(row);
            let mut bottom = i32::MIN;
            let texts = ui.children(row).into_iter().skip(1).take(1);
            for id in texts.flat_map(|column| ui.children(column)) {
                let r = ui.rect(id);
                let w = ui.text_width(id);
                // Wrapped lines end with their space, which nobody sees.
                let room = if ui.text_line_count(id) > 1 {
                    outer.right() - r.x
                } else {
                    r.w
                };
                if w > room as f32 + 1.0 {
                    out.push(format!("{w} px of text in {r:?}"));
                }
                if r.x < outer.x
                    || r.right() > outer.right().min(width.right())
                    || r.y < outer.y.max(bottom)
                    || r.bottom() > outer.bottom()
                {
                    out.push(format!("{r:?} outside {outer:?} or over its neighbour"));
                }
                bottom = r.bottom();
            }
        }
        out
    }

    /// Texts below `node` that leave the entry `row` or their own place.
    fn texts_outside(&self, row: NodeId, node: NodeId, out: &mut Vec<String>) {
        let ui = &self.ui;
        let outer = ui.rect(row);
        for id in ui.children(node) {
            let ([w, h], r) = (ui.text_size(id), ui.rect(id));
            let inside = r.x >= outer.x
                && r.right() <= outer.right()
                && r.y >= outer.y
                && r.bottom() <= outer.bottom();
            if w > 0.0 && (w > r.w as f32 + 1.0 || h > r.h as f32 + 1.0 || !inside) {
                out.push(format!("{w} × {h} px of text in {r:?} of {outer:?}"));
            }
            self.texts_outside(row, id, out);
        }
    }

    /// One frame: the clicked button, if any. Escape and the secondary
    /// button close it while Close is shown (round-flow §7.3 step 3) —
    /// the caller passes those as `dismiss`.
    pub fn update(&mut self, dt: f32, dismiss: bool) -> Option<SummaryAction> {
        self.time += dt;
        if !self.appearing.is_empty() {
            self.advance(self.shown + dt);
        }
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
        let can_close =
            self.closable && self.buttons.iter().any(|(_, a)| *a == SummaryAction::Close);
        (dismiss && can_close && self.root.is_some()).then_some(SummaryAction::Close)
    }

    /// UI sounds of the last update.
    pub fn take_sounds(&mut self) -> Vec<crate::UiSound> {
        self.ui.take_sounds()
    }

    /// Draws the summary.
    /// `cursor`: nothing above it draws one.
    pub fn draw(&mut self, list: &mut UiDrawList, cursor: bool) {
        let custom = std::mem::take(&mut self.custom);
        let shown = self.shown;
        let mut part = |ui: &mut Ui, id: NodeId, list: &mut UiDrawList| {
            let Some((part, after)) = custom.get(&id) else {
                return;
            };
            let there = ((shown - after) / APPEAR_TIME).clamp(0.0, 1.0);
            let r = ui.rect(id);
            match part {
                Custom::Icon { icon, color } => {
                    let a = (f32::from(color.a) * there) as u8;
                    let color = Color::rgba(color.r, color.g, color.b, a);
                    let icon = icon.clone();
                    draw_custom(ui, list, &Custom::Icon { icon, color }, r);
                }
                part => draw_custom(ui, list, part, r),
            }
        };
        if cursor {
            self.ui.draw_with(list, &mut part);
        } else {
            self.ui.draw_layers(list, &mut part);
        }
        self.custom = custom;
    }
}

/// The end-round button (round-flow §7.6).
pub struct EndRoundUi {
    ui: Ui,
    button: NodeId,
    label: Option<String>,
    /// Why leaving now is a bad idea.
    warning: Option<String>,
    /// The button's own colours.
    colors: Option<[Color; 5]>,
    /// How far down it has moved (px).
    shift: i32,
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
            colors: ui.state_colors(button),
            ui,
            button,
            label: None,
            warning: None,
            shift: 0,
        })
    }

    /// Shows the button with a label, or hides it (`None`). The label is
    /// truncated to the button width − 5 with the full text as tooltip.
    /// `warning` is the tooltip of a red button instead.
    pub fn set_label(&mut self, label: Option<&str>, warning: Option<&str>) {
        if self.label.as_deref() == label && self.warning.as_deref() == warning {
            return;
        }
        self.label = label.map(str::to_owned);
        self.warning = warning.map(str::to_owned);
        match label {
            Some(t) => {
                self.ui.set_visible(self.button, true);
                self.ui.set_text_truncated(self.button, t);
                let tip = warning.unwrap_or(t).to_owned();
                self.ui.set_tooltip(self.button, Some(tip));
                if let Some(own) = self.colors {
                    let red = named(&self.ui, "Red", RED);
                    let colors = match warning {
                        // Matches original behaviour: 0.7 of the red.
                        Some(_) => {
                            let part = |v: u8| (f32::from(v) * 0.7) as u8;
                            let dark =
                                Color::rgba(part(red.r), part(red.g), part(red.b), part(red.a));
                            [dark, red, own[2], own[3], own[4]]
                        }
                        None => own,
                    };
                    self.ui.set_state_colors(self.button, colors);
                }
            }
            None => self.ui.set_visible(self.button, false),
        }
    }

    /// Moves the button down by `y` px (another button is above it).
    pub fn set_shift(&mut self, y: i32) {
        let top = (10.0 * self.ui.scale().y_scale) as i32;
        if self.shift != y {
            self.shift = y;
            self.ui.set_offset(self.button, [0, top + y]);
            self.ui.recompute();
        }
    }

    /// Input; true when the button took it.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        if let InputEvent::Resized(w, h) = ev {
            self.ui.resize((*w, *h));
            return false;
        }
        if matches!(ev, InputEvent::Barrier | InputEvent::Focused(_)) {
            return false;
        }
        if self.label.is_none() {
            // The button may appear under a resting mouse.
            if matches!(ev, InputEvent::PointerMoved(_) | InputEvent::PointerLeft) {
                self.ui.input(ev);
            }
            return false;
        }
        self.ui.input(ev);
        let over = self.ui.mouse_on().is_some();
        over && matches!(ev, InputEvent::Button { .. })
    }

    /// One frame: the button was clicked.
    pub fn update(&mut self, dt: f32) -> bool {
        let events = self.ui.update(dt);
        events.contains(&UiEvent::Clicked(self.button))
    }

    /// UI sounds of the last update.
    pub fn take_sounds(&mut self) -> Vec<crate::UiSound> {
        self.ui.take_sounds()
    }

    /// The mouse is on the button: GUI under the mouse for the game HUD (a
    /// weapon's crosshair gives way to the cursor, `character-hud.md`
    /// §13.3).
    pub fn mouse_on_ui(&self) -> bool {
        self.label.is_some() && self.ui.mouse_on().is_some()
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
    use abyssal_core::collections::HashMap;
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
            fonts: Arc::new(HashMap::default()),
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
    use abyssal_core::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use super::*;

    struct Keys;

    impl MenuTexts for Keys {
        fn game(&self, key: &str) -> String {
            key.to_owned()
        }
        fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
            key.to_owned()
        }
    }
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
            fonts: Arc::new(HashMap::default()),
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

    /// The crew's rows appear one after another, then the marks of the
    /// missions (`campaign-ui/05-round-summary.md` §2, §4.2).
    #[test]
    fn marks_come_one_after_another() {
        let mission = |state| SummaryMissionRow {
            header: "A job".to_owned(),
            state,
            ..SummaryMissionRow::default()
        };
        let crew = SummaryCrewRow {
            name: "Ann".to_owned(),
            job: "Captain".to_owned(),
            icon: None,
            name_color: Color::WHITE,
            status: "OK".to_owned(),
            status_color: GREEN,
            own: true,
        };
        let m = SummaryModel {
            header: "Done".to_owned(),
            missions: vec![mission(Some(true)), mission(None), mission(Some(false))],
            crew: vec![crew],
            ..SummaryModel::default()
        };
        let mut ui = RoundSummaryUi::new(res(), (1920, 1080)).unwrap();
        ui.open(&m, &Keys);
        let mut run = |seconds: f32| {
            for _ in 0..(seconds * 100.0).round() as u32 {
                ui.update(0.01, false);
            }
            ui.marks()
        };
        assert_eq!(run(0.4), [0, 0], "the crew comes first");
        let later = run(0.3);
        assert!(later[0] == 255 && later[1] == 0, "{later:?}");
        assert_eq!(run(0.3), [255, 255]);
        assert!(run(1.0).is_empty(), "nothing moves any more");
    }

    /// Escape and the button wait until the next round is there.
    #[test]
    fn the_summary_closes_only_when_it_may() {
        let mut ui = RoundSummaryUi::new(res(), (1920, 1080)).unwrap();
        ui.open(&SummaryModel::default(), &Keys);
        ui.set_closable(false);
        assert_eq!(ui.update(0.1, true), None);
        ui.set_closable(true);
        assert_eq!(ui.update(0.1, true), Some(SummaryAction::Close));
    }

    /// The box grows with its text; its buttons stay inside.
    #[test]
    fn message_boxes_hold_their_buttons() {
        use crate::screens::message_box::MessageBox;
        for screen in [(1920, 1080), (1280, 720)] {
            for buttons in 1..=3 {
                for text in ["", "short", &"many words ".repeat(60)] {
                    let mut ui = Ui::new(res(), screen).unwrap();
                    let labels = vec!["Yes".to_owned(); buttons];
                    let b = MessageBox::build(&mut ui, "Header", text, &labels, None);
                    ui.update(0.016);
                    assert_eq!(b.layout_problems(&ui), Vec::<String>::new());
                }
            }
        }
    }

    #[test]
    fn the_end_round_button_clicks() {
        let mut ui = EndRoundUi::new(res(), (1920, 1080)).unwrap();
        // Hidden: clicks do nothing.
        click(&mut ui, [960.0, 30.0]);
        assert!(!ui.update(0.016));
        ui.set_label(Some("Leave Somewhere"), None);
        assert!(!ui.update(0.016));
        let b = ui.ui.rect(ui.button);
        assert_eq!((b.w, b.h), (450, 40), "450 × 40 at 1080p");
        let at = [(b.x + b.w / 2) as f32, (b.y + b.h / 2) as f32];
        click(&mut ui, at);
        assert!(ui.update(0.016));
    }

    #[test]
    fn the_summary_places_panels_and_offers_its_buttons() {
        let mut s = RoundSummaryUi::new(res(), (1920, 1080)).unwrap();
        let mut m = SummaryModel {
            header: "Header".into(),
            crew: vec![SummaryCrewRow {
                name: "Ann".into(),
                job: "Captain".into(),
                icon: None,
                name_color: GREEN,
                status: "OK".into(),
                status_color: GREEN,
                own: true,
            }],
            close: "Close".into(),
            ..SummaryModel::default()
        };
        m.crew.push(m.crew[0].clone());
        s.open(&m, &Keys);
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
        s.open(&m, &Keys);
        assert_eq!(
            s.buttons.iter().map(|b| b.1).collect::<Vec<_>>(),
            vec![SummaryAction::Quit, SummaryAction::Load]
        );
        assert_eq!(s.update(0.016, true), None, "no Escape in game over");
    }

    #[test]
    fn missions_are_listed_with_their_result() {
        for size in [(1920, 1080), (1280, 720)] {
            let mut s = RoundSummaryUi::new(res(), size).unwrap();
            let long = "Ladungsübergabebestätigung ".repeat(20);
            let row = |state| SummaryMissionRow {
                header: long.clone(),
                difficulty: 4,
                texts: vec![long.clone(), "Short.".into()],
                icon: None,
                state,
            };
            s.open(
                &SummaryModel {
                    missions: vec![row(Some(true)), row(Some(false)), row(None)],
                    no_mission: "None".into(),
                    ..SummaryModel::default()
                },
                &Keys,
            );
            s.ui.recompute();
            let list = s.rows[2];
            let rows = s.ui.children(list);
            assert_eq!(rows.len(), 5, "three missions, two separators");
            let list = s.ui.rect(list);
            for (i, r) in rows.iter().step_by(2).enumerate() {
                let parts = s.ui.children(*r);
                let marks = s.ui.children(parts[0]).len();
                assert_eq!(marks, usize::from(i < 2), "the mark over the icon");
                let outer = s.ui.rect(*r);
                let texts = s.ui.children(parts[1]);
                assert_eq!(texts.len(), 4);
                assert_eq!(s.ui.children(texts[1]).len(), 4, "difficulty icons");
                for t in texts {
                    let t = s.ui.rect(t);
                    assert!(
                        t.x >= outer.x
                            && t.x + t.w <= outer.x + outer.w
                            && t.x + t.w <= list.x + list.w
                            && t.y >= outer.y
                            && t.y + t.h <= outer.y + outer.h,
                        "{size:?}: {t:?} outside {outer:?}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod cursor_tests {
    use abyssal_core::collections::HashMap;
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
        ui.set_label(Some("Leave"), None);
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
            fonts: Arc::new(HashMap::default()),
            install_root: Arc::from(Path::new(&root)),
            language: "English".into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        };
        let mut ui = EndRoundUi::new(res, (1920, 1080)).unwrap();
        ui.set_label(Some("Leave"), None);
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

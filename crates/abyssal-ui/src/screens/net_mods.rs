// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a player sees who lacks the server's mods: the question whether to
//! download them, and how far the download is.
//! Rules: `docs/specs/net-mods.md` §4, §6.

use crate::color::Color;
use crate::rect::{Anchor, scale_i};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::net_lobby::widgets::{gap, named, px};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// The name of a DLC.
const DLC_COLOR: Color = Color::rgba(239, 115, 15, 255);
/// The columns of the table.
const COLUMNS: [f32; 5] = [0.35, 0.3, 0.1, 0.1, 0.15];

/// What is said about a missing mod.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ModRemark {
    /// It is a DLC.
    Dlc,
    /// Only the server has it.
    #[default]
    NotOnWorkshop,
    /// The Workshop has it.
    OnWorkshop,
    /// This machine has an older one.
    UpdateAvailable,
    /// This machine has the same version with other content.
    HashMismatch,
    /// This machine has a newer one.
    ServerOutdated,
    /// Nothing can be said.
    Other,
}

impl ModRemark {
    /// The text and its colour; the tip has the same key with `.Tooltip`.
    fn look(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Self::Dlc => ("ModDownload.Dlc", "Blue"),
            Self::NotOnWorkshop => ("ModDownload.NotOnWorkshop", "Yellow"),
            Self::OnWorkshop => ("ModDownload.AvailableOnWorkshop", "Blue"),
            Self::UpdateAvailable => ("ModDownload.WorkshopUpdateAvailable", "Blue"),
            Self::HashMismatch => ("ModDownload.HashMismatch", "Yellow"),
            Self::ServerOutdated => ("ModDownload.ServerOutdated", "Yellow"),
            Self::Other => return None,
        })
    }
}

/// A mod in the question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissingMod {
    /// Its name.
    pub name: String,
    /// The server's version.
    pub version: String,
    /// The version of this machine's package from the same page.
    pub own_version: Option<String>,
    /// The server may send it.
    pub can_be_downloaded: bool,
    /// What else there is to say.
    pub remark: ModRemark,
    /// The page of the mod or the DLC.
    pub link: Option<String>,
}

/// The question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModQuestionData {
    /// The server sends mods at all.
    pub server_sends: bool,
    /// The mods, in the order in which they are shown.
    pub mods: Vec<MissingMod>,
}

/// What the player wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModAnswer {
    /// Download them.
    Download,
    /// Leave the server.
    Leave,
    /// Open this page.
    OpenLink(String),
}

/// The box with the question.
#[derive(Debug)]
pub struct ModQuestion {
    frame: MessageBox,
    download: Option<NodeId>,
    cancel: NodeId,
    links: Vec<(NodeId, String)>,
}

/// A text over several lines, as wide as its parent and as high as it needs.
fn paragraph(ui: &mut Ui, parent: NodeId, words: &str, font: &'static str) -> (NodeId, i32) {
    let id = ui.text(
        Some(parent),
        Layout::rel(1.0, 0.0),
        words,
        Alignment::CENTER,
        StyleRef::Default,
    );
    ui.set_text_options(id, Some(font), true, None);
    ui.set_text_padding(id, [0.0; 4]);
    ui.set_focusable(id, false);
    let h = ui.fit_text_height(id);
    ui.set_fixed_size(id, true);
    (id, h)
}

impl ModQuestion {
    /// Builds the box over everything built before.
    pub fn build(ui: &mut Ui, t: &dyn MenuTexts, data: &ModQuestionData) -> Self {
        let button = ui.style_height("GUIButton").unwrap_or(35);
        let (frame, content) = MessageBox::build_custom(
            ui,
            &t.game("ModDownloadTitle"),
            &[],
            [0.57, 0.75],
            [px(ui, 560.0), px(ui, 460.0)],
        );
        ui.recompute();
        let room = ui.rect(content);
        let title = ui.children(content).first().map_or(0, |id| ui.rect(*id).h);
        let (_, header) = paragraph(ui, content, &t.game("ModDownload.Header"), "Font");
        let head_h = ui.style_height("GUIButtonSmall").unwrap_or(px(ui, 24.0));
        let head = row(ui, content, head_h);
        let keys = [
            "name",
            "infobutton",
            "ModDownload.Server",
            "ModDownload.Client",
            "",
        ];
        for (key, w) in keys.into_iter().zip(COLUMNS) {
            let words = if key.is_empty() {
                String::new()
            } else {
                t.game(key)
            };
            let id = ui.button(
                Some(head),
                Layout::rel(w, 1.0),
                &words,
                Alignment::CENTER,
                StyleRef::Named("GUIButtonSmall"),
            );
            ui.set_auto_scale(id, true, false);
            ui.set_focusable(id, false);
        }
        let list = ui.list_box(Some(content), Layout::abs(room.w, 10), StyleRef::Default);
        ui.set_fixed_size(list, true);
        ui.set_list_selectable(list, false);
        let footer = if data.server_sends {
            t.game("ModDownload.Footer")
        } else {
            t.game("ModDownloadFooterFail")
        };
        let (note, note_h) = paragraph(ui, content, &t.own("net-mods-code-note", &[]), "SmallFont");
        let quiet = named(ui, "TextColorNormal");
        ui.set_text_color(note, quiet);
        let (_, footer) = paragraph(ui, content, &footer, "Font");
        // Seven parts with 5 px between them; the list gets what is left.
        let rest = room.h - title - header - head_h - note_h - footer - 6 * 5;
        ui.set_abs_size(list, [room.w, rest.max(px(ui, 60.0))]);
        ui.recompute();
        let links = data
            .mods
            .iter()
            .filter_map(|m| mod_row(ui, list, t, m))
            .collect();

        let inner = frame.inner();
        let at = ui.rect(inner);
        let bottom = ui.group(
            Some(inner),
            Layout::abs(scale_i(at.w, 0.9), button)
                .anchor(Anchor::BottomCenter)
                .offset(0, (at.h - scale_i(at.h, 0.85)) / 2),
            true,
            Anchor::CenterLeft,
        );
        let choice = |ui: &mut Ui, w: f32, key: &str| {
            let id = ui.button(
                Some(bottom),
                Layout::rel(w, 1.0),
                &t.game(key),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_auto_scale(id, true, false);
            id
        };
        let (download, cancel) = if data.server_sends {
            gap(ui, bottom, 0.1, 1.0);
            let yes = choice(ui, 0.3, "ModDownload.DownloadFromServer");
            if !data.mods.iter().all(|m| m.can_be_downloaded) {
                ui.set_enabled(yes, false);
                let why = t.game("ModDownload.DownloadFromServer.Disabled.ToolTip");
                ui.set_tooltip(yes, Some(why));
            }
            gap(ui, bottom, 0.2, 1.0);
            (Some(yes), choice(ui, 0.3, "Cancel"))
        } else {
            gap(ui, bottom, 0.15, 1.0);
            (None, choice(ui, 0.7, "Cancel"))
        };
        ui.recompute();
        Self {
            frame,
            download,
            cancel,
            links,
        }
    }

    /// Handles this update's events; the caller closes the box after an answer that ends it.
    pub fn update(&self, events: &[UiEvent]) -> Option<ModAnswer> {
        events.iter().find_map(|e| {
            let UiEvent::Clicked(id) = e else {
                return None;
            };
            if Some(*id) == self.download {
                return Some(ModAnswer::Download);
            }
            if *id == self.cancel {
                return Some(ModAnswer::Leave);
            }
            let link = self.links.iter().find(|l| l.0 == *id)?;
            Some(ModAnswer::OpenLink(link.1.clone()))
        })
    }

    /// Removes the box.
    pub fn close(self, ui: &mut Ui) {
        self.frame.close(ui);
    }
}

fn row(ui: &mut Ui, parent: NodeId, h: i32) -> NodeId {
    let row = ui.group(
        Some(parent),
        Layout::rel(1.0, 0.0),
        true,
        Anchor::CenterLeft,
    );
    ui.set_limits(row, [0, h], [i32::MAX, h]);
    ui.set_group(row, 0, 0.0, false);
    ui.set_focusable(row, false);
    row
}

/// A row of the table; returns its button if there is a page to open.
fn mod_row(
    ui: &mut Ui,
    list: NodeId,
    t: &dyn MenuTexts,
    m: &MissingMod,
) -> Option<(NodeId, String)> {
    let content = ui.list_content(list);
    let h = (ui.rect(list).h / 10).max(px(ui, 30.0));
    let row = row(ui, content, h);
    let dlc = m.remark == ModRemark::Dlc;
    let cell = |ui: &mut Ui, w: f32, words: &str, align: Alignment| {
        let id = ui.text(
            Some(row),
            Layout::rel(w, 1.0),
            words,
            align,
            StyleRef::Default,
        );
        ui.set_text_padding(id, [px(ui, 5.0) as f32, 0.0, px(ui, 5.0) as f32, 0.0]);
        id
    };
    let name = cell(ui, COLUMNS[0], "", Alignment::CENTER_LEFT);
    let mut tip = m.name.clone();
    if dlc {
        ui.set_text_color(name, DLC_COLOR);
    } else if !m.can_be_downloaded {
        let red = named(ui, "Red");
        ui.set_text_color(name, red);
        sign(ui, name, "GUIButtonWarningRed", h / 2);
        tip.push_str("\n\n");
        tip.push_str(&t.game("ModDownload.NotAllowedToBeDownloaded"));
    }
    ui.set_tooltip(name, Some(tip));

    let info = cell(ui, COLUMNS[1], "", Alignment::CENTER_LEFT);
    if let Some((key, color)) = m.remark.look() {
        sign(ui, info, "GUIButtonInfo", h * 3 / 5);
        let color = named(ui, color);
        ui.set_text_color(info, color);
        ui.set_text(info, &t.game(key));
        ui.set_auto_scale(info, true, false);
        ui.set_rich_tooltip(info, Some(t.game(&format!("{key}.Tooltip"))));
    }
    let version = |ui: &mut Ui, w: f32, words: &str, key: &str| {
        let id = cell(ui, w, words, Alignment::CENTER);
        ui.set_auto_scale(id, true, false);
        ui.set_tooltip(id, Some(t.game(key)));
        id
    };
    version(ui, COLUMNS[2], &m.version, "ModDownload.ServerVersion");
    let own = m.own_version.as_deref().unwrap_or("0.0.0");
    let own = version(ui, COLUMNS[3], own, "ModDownload.ClientVersion");
    if m.own_version.is_none() {
        let quiet = named(ui, "TextColorNormal").mul_alpha(0.4);
        ui.set_text_color(own, quiet);
    }
    let key = if dlc {
        "ModDownload.OpenSteamPage"
    } else {
        "ModDownload.OpenOnWorkshopButton"
    };
    let button = ui.button(
        Some(row),
        Layout::rel(COLUMNS[4], 0.9),
        &t.game(key),
        Alignment::CENTER,
        StyleRef::Named("GUIButtonSmall"),
    );
    ui.set_auto_scale(button, true, false);
    ui.set_enabled(button, m.link.is_some());
    ui.recompute();
    ui.set_text_truncated(name, &m.name);
    m.link.clone().map(|link| (button, link))
}

/// A sign at the left end of a cell; the cell's text makes room for it.
fn sign(ui: &mut Ui, cell: NodeId, style: &'static str, size: i32) {
    let icon = ui.image(
        Some(cell),
        Layout::abs(size, size).anchor(Anchor::CenterLeft),
        StyleRef::Named(style),
    );
    ui.set_focusable(icon, false);
    let [_, top, right, bottom] = ui.text_padding(cell);
    let left = (size + px(ui, 5.0)) as f32;
    ui.set_text_padding(cell, [left, top, right, bottom]);
}

/// How far a mod is.
#[derive(Debug, Clone, PartialEq)]
pub enum ModState {
    /// Its turn has not come.
    Waiting,
    /// It is coming.
    Coming {
        /// How much of it is here (0–1).
        part: f32,
        /// What stands on the bar.
        text: String,
    },
    /// It is here.
    Here,
}

/// The mods that are coming.
#[derive(Debug)]
pub struct ModProgress {
    canvas: NodeId,
    leave: NodeId,
    bars: Vec<(NodeId, NodeId)>,
}

impl ModProgress {
    /// Builds the frame for mods of these names.
    pub fn build(ui: &mut Ui, t: &dyn MenuTexts, server: &str, mods: &[String]) -> Self {
        let canvas = ui.canvas();
        let frame = ui.frame(
            Some(canvas),
            Layout::rel(0.6, 0.8).anchor(Anchor::Center),
            StyleRef::Default,
        );
        let inside = ui.group(
            Some(frame),
            Layout::rel(0.93, 0.93).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        let name = ui.text(
            Some(inside),
            Layout::rel(1.0, 0.08),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(name, Some("LargeFont"), false, None);
        ui.set_focusable(name, false);
        gap(ui, inside, 1.0, 0.02);
        let list = ui.list_box(Some(inside), Layout::rel(1.0, 0.76), StyleRef::Default);
        ui.set_list_selectable(list, false);
        gap(ui, inside, 1.0, 0.02);
        let leave = ui.button(
            Some(inside),
            Layout::rel(0.3, 0.1),
            &t.game("Disconnect"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_auto_scale(leave, true, false);
        ui.recompute();
        ui.set_text_truncated(name, server);
        let h = (ui.rect(list).h * 6 / 100).max(px(ui, 26.0));
        let bars = mods.iter().map(|m| progress_row(ui, list, m, h)).collect();
        ui.recompute();
        Self {
            canvas,
            leave,
            bars,
        }
    }

    /// Shows how far the mods are.
    pub fn show(&self, ui: &mut Ui, states: &[ModState]) {
        let green = named(ui, "Green");
        for ((bar, label), state) in self.bars.iter().zip(states) {
            let (part, text) = match state {
                ModState::Waiting => (0.0, ""),
                ModState::Coming { part, text } => (*part, text.as_str()),
                ModState::Here => (1.0, ""),
            };
            ui.set_progress(*bar, part, Some(green));
            ui.set_text(*label, text);
        }
    }

    /// Whether the player wants to leave.
    pub fn wants_to_leave(&self, events: &[UiEvent]) -> bool {
        events.contains(&UiEvent::Clicked(self.leave))
    }

    /// Removes the frame.
    pub fn close(self, ui: &mut Ui) {
        ui.remove(self.canvas);
    }
}

fn progress_row(ui: &mut Ui, list: NodeId, name: &str, h: i32) -> (NodeId, NodeId) {
    let content = ui.list_content(list);
    let row = ui.frame(
        Some(content),
        Layout::rel(1.0, 0.0).limits([0, h], [i32::MAX, h]),
        StyleRef::Named("ListBoxElement"),
    );
    ui.set_focusable(row, false);
    let title = ui.text(
        Some(row),
        Layout::rel(0.49, 1.0),
        "",
        Alignment::CENTER_LEFT,
        StyleRef::Default,
    );
    ui.set_focusable(title, false);
    let bar = ui.progress_bar(
        Some(row),
        Layout::rel(0.5, 0.75).anchor(Anchor::CenterRight),
        StyleRef::Default,
    );
    let label = ui.text(
        Some(bar),
        Layout::rel(1.0, 1.0),
        "",
        Alignment::CENTER,
        StyleRef::Default,
    );
    ui.set_text_options(label, Some("SmallFont"), false, None);
    ui.set_auto_scale(label, true, true);
    ui.set_focusable(label, false);
    ui.recompute();
    ui.set_text_truncated(title, name);
    (bar, label)
}

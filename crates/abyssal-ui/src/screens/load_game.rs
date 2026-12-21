// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The main menu's Load Game panel: the save list with its filter and sort
//! header, the save-info frame, delete, the backups popup and the missing
//! fresh-save package prompt. Rules: `docs/specs/save-list.md` §3. Loading
//! the campaign itself belongs to the game session; the panel ends in
//! [`LoadAction::Load`].

use std::path::PathBuf;

use abyssal_formats::save::{self, Backup, SaveRecord};

use crate::color::Color;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// An enabled content package, as the save checks need it (§2.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageInfo {
    /// `name`.
    pub name: String,
    /// `altnames`.
    pub alt_names: Vec<String>,
    /// Has multiplayer-synced content.
    pub synced: bool,
    /// `requiresfreshsave`.
    pub fresh: bool,
}

impl PackageInfo {
    fn matches(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
            || self.alt_names.iter().any(|a| a.eq_ignore_ascii_case(name))
    }
}

/// Sort orders of the sort dropdown, in item order (§3.3–3.4).
const SORTS: [&str; 4] = [
    "LastPlayedDescending",
    "LastPlayedAscending",
    "NameDescending",
    "NameAscending",
];

/// The package check message of a save (§2.9), `None` when compatible.
pub fn package_mismatch(
    saved: &[String],
    enabled: &[PackageInfo],
    t: &dyn MenuTexts,
) -> Option<String> {
    if saved.is_empty() {
        return None;
    }
    let missing: Vec<&String> = saved
        .iter()
        .filter(|n| !enabled.iter().any(|p| p.matches(n)))
        .collect();
    let synced: Vec<&PackageInfo> = enabled.iter().filter(|p| p.synced).collect();
    let excess: Vec<&PackageInfo> = synced
        .iter()
        .copied()
        .filter(|p| !saved.iter().any(|n| p.matches(n)))
        .collect();
    let order = missing.is_empty()
        && excess.is_empty()
        && synced.iter().zip(saved).any(|(p, n)| !p.matches(n));
    let mut lines = Vec::new();
    match missing.as_slice() {
        [] => {}
        [one] => lines.push(
            t.game("campaignmode.missingcontentpackage")
                .replace("[missingcontentpackage]", one),
        ),
        many => lines.push(
            t.game("campaignmode.missingcontentpackages").replace(
                "[missingcontentpackages]",
                &many
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        ),
    }
    match excess.as_slice() {
        [] => {}
        [one] => lines.push(
            t.game("campaignmode.incompatiblecontentpackage")
                .replace("[incompatiblecontentpackage]", &one.name),
        ),
        many => lines.push(
            t.game("campaignmode.incompatiblecontentpackages").replace(
                "[incompatiblecontentpackages]",
                &many
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
        ),
    }
    if order {
        lines.push(
            t.game("campaignmode.contentpackageordermismatch")
                .replace("[loadorder]", &saved.join(", ")),
        );
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Enabled fresh-save packages the save does not list (§2.9).
pub fn missing_fresh(saved: &[String], enabled: &[PackageInfo]) -> Vec<String> {
    enabled
        .iter()
        .filter(|p| p.fresh && !saved.iter().any(|n| p.matches(n)))
        .map(|p| p.name.clone())
        .collect()
}

/// Compares two records for a sort order (§3.4); records without a time
/// compare equal to everything.
fn compare(a: &SaveRecord, b: &SaveRecord, sort: usize) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (Some(ta), Some(tb)) = (a.time, b.time) else {
        return Ordering::Equal;
    };
    let name = |r: &SaveRecord| -> Vec<u16> { r.name.to_uppercase().encode_utf16().collect() };
    match sort {
        0 => tb.cmp(&ta),
        1 => ta.cmp(&tb),
        2 => name(a).cmp(&name(b)),
        _ => name(b).cmp(&name(a)),
    }
}

/// The display name of a location (§3.6). Without location type prefabs,
/// a type counts as known when it has name formats (Abyssal
/// approximation).
fn location_name(t: &dyn MenuTexts, location: &str, location_type: &str, index: i32) -> String {
    let formats = t.selected_variants(&format!("LocationNameFormat.{location_type}"));
    let name = t.game_opt(location);
    if formats.is_empty() || index < 0 {
        return name.unwrap_or_else(|| location.to_owned());
    }
    let format = &formats[index as usize % formats.len()];
    format.replace("[name]", &name.unwrap_or_default())
}

/// Backup age text (§3.10).
fn backup_age(t: &dyn MenuTexts, now: i64, time: i64) -> String {
    let diff = now - time;
    let minutes = diff.div_euclid(60);
    if minutes < 1 {
        t.game("subeditor.savedjustnow")
    } else if minutes > 60 {
        t.game("saveagehours")
            .replace("[hours]", &(diff / 3600).to_string())
    } else {
        t.game("subeditor.saveageminutes")
            .replace("[minutes]", &(minutes % 60).to_string())
    }
}

/// What the panel asks the client to do.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadAction {
    /// Open the save folder in the system's file manager (§3.8).
    ShowFolder(PathBuf),
    /// Ask whether to delete this save (§3.9); answer with
    /// [`LoadGamePanel::delete`].
    ConfirmDelete {
        /// The save file.
        path: PathBuf,
        /// Its name.
        name: String,
    },
    /// Load the save (from the backup with this index, if given).
    Load {
        /// The save file.
        path: PathBuf,
        /// Backup index.
        backup: Option<u32>,
    },
}

/// Data the panel is built from.
#[derive(Debug, Clone, Default)]
pub struct LoadData {
    /// Readable single-player saves, in scan order.
    pub records: Vec<SaveRecord>,
    /// Enabled packages, core first, in load order.
    pub packages: Vec<PackageInfo>,
    /// The machine's current UTC offset in seconds (§2.8).
    pub utc_offset: i64,
    /// Folder the Show-in-folder button opens.
    pub folder: PathBuf,
}

#[derive(Debug)]
struct Info {
    frame: NodeId,
    delete: NodeId,
    backups: NodeId,
}

#[derive(Debug)]
struct Popup {
    mb: MessageBox,
    list: NodeId,
    backups: Vec<Backup>,
    selected: Option<usize>,
    /// The save whose backups these are.
    record: SaveRecord,
}

#[derive(Debug)]
struct Prompt {
    mb: MessageBox,
    path: PathBuf,
    backup: Option<u32>,
}

/// The Load Game panel's content.
#[derive(Debug)]
pub struct LoadGamePanel {
    pad: NodeId,
    filter: NodeId,
    placeholder: NodeId,
    clear: NodeId,
    sort: NodeId,
    list: NodeId,
    show_folder: NodeId,
    load: NodeId,
    info: Option<Info>,
    data: LoadData,
    /// Row component → record index.
    rows: Vec<(NodeId, usize)>,
    selected: Option<usize>,
    sort_index: usize,
    popup: Option<Popup>,
    prompt: Option<Prompt>,
}

impl LoadGamePanel {
    /// Builds the panel into the Load Game frame (§3.1–3.2,
    /// `main-menu.md` §5.9).
    pub fn build(ui: &mut Ui, frame: NodeId, t: &dyn MenuTexts, data: LoadData) -> Self {
        let pad = ui.frame(
            Some(frame),
            Layout::rel(0.9, 0.9).anchor(Anchor::Center).offset(0, 10),
            StyleRef::None,
        );
        ui.set_focusable(pad, false);
        let mut panel = Self {
            pad,
            filter: pad,
            placeholder: pad,
            clear: pad,
            sort: pad,
            list: pad,
            show_folder: pad,
            load: pad,
            info: None,
            data,
            rows: Vec::new(),
            selected: None,
            sort_index: 0,
            popup: None,
            prompt: None,
        };
        panel.rebuild(ui, t);
        panel
    }

    /// Replaces the records (the panel was opened again) and rebuilds.
    pub fn reload(&mut self, ui: &mut Ui, t: &dyn MenuTexts, data: LoadData) {
        self.data = data;
        self.rebuild(ui, t);
    }

    /// Builds the content from the remembered records (§3.1).
    fn rebuild(&mut self, ui: &mut Ui, t: &dyn MenuTexts) {
        for child in ui.children(self.pad) {
            ui.remove(child);
        }
        self.info = None;
        self.rows.clear();
        self.selected = None;
        self.sort_index = 0;
        let pad = self.pad;

        let column = ui.group(Some(pad), Layout::rel(0.5, 1.0), false, Anchor::TopCenter);
        ui.set_group(column, 0, 0.03, true);
        let header = ui.group(Some(column), Layout::rel(1.0, 0.0), true, Anchor::TopLeft);
        ui.set_group(header, 0, 0.0, true);
        let filter = ui.text_box(
            Some(header),
            Layout::rel(0.6, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        let (box_frame, icon) = ui.text_box_parts(filter).unwrap_or((filter, None));
        // UNVERIFIED: the pen icon is assumed to give way to the clear button.
        if let Some(icon) = icon {
            ui.set_visible(icon, false);
        }
        let placeholder = ui.text(
            Some(box_frame),
            Layout::rel(1.0, 1.0).anchor(Anchor::CenterLeft),
            &t.game("serverlog.filter"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_focusable(placeholder, false);
        let normal = ui
            .resources()
            .styles
            .color("TextColorNormal")
            .unwrap_or(Color::WHITE);
        let scaled = |c: u8| (f32::from(c) * 0.75) as u8;
        ui.set_text_color(
            placeholder,
            Color {
                r: scaled(normal.r),
                g: scaled(normal.g),
                b: scaled(normal.b),
                a: scaled(normal.a),
            },
        );
        let clear = ui.button(
            Some(box_frame),
            Layout::rel(0.6, 0.6)
                .anchor(Anchor::CenterRight)
                .offset(5, 0)
                .basis(ScaleBasis::BothHeight),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUICancelButton"),
        );
        let labels: Vec<String> = SORTS
            .iter()
            .map(|s| t.game(&format!("SaveSortingType.{s}")))
            .collect();
        let sort = ui.drop_down(
            Some(header),
            Layout::rel(0.4, 1.0),
            &labels,
            Some(0),
            StyleRef::Default,
        );
        let header_h = ui.rect(filter).h.max(ui.rect(sort).h);
        let header_w = ui.rect(column).w;
        ui.set_abs_size(header, [header_w, header_h]);
        ui.set_fixed_size(header, true);
        let list = ui.list_box(Some(column), Layout::rel(1.0, 1.0), StyleRef::Default);
        let show_folder = ui.button(
            Some(column),
            Layout::rel(0.6, 0.08),
            &t.game("showinfolder"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        self.filter = filter;
        self.placeholder = placeholder;
        self.clear = clear;
        self.sort = sort;
        self.list = list;
        self.show_folder = show_folder;
        ui.recompute();

        let content = ui.list_content(list);
        for index in 0..self.data.records.len() {
            let row = self.build_row(ui, t, content, index);
            self.rows.push((row, index));
        }
        self.apply_sort(ui);
        self.load = ui.button(
            Some(pad),
            Layout::rel(0.45, 0.12).anchor(Anchor::BottomRight),
            &t.game("LoadButton"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_enabled(self.load, false);
    }

    /// One list row (§3.5).
    fn build_row(&self, ui: &mut Ui, t: &dyn MenuTexts, content: NodeId, index: usize) -> NodeId {
        let r = &self.data.records[index];
        let row = ui.frame(
            Some(content),
            Layout::rel(1.0, 0.1).limits([0, 45], [i32::MAX, i32::MAX]),
            StyleRef::Named("ListBoxElement"),
        );
        let mut warnings = Vec::new();
        if !r.compatible {
            warnings.push(format!(
                "\u{2016}color:gui.Red\u{2016}{}\u{2016}end\u{2016}",
                t.game("campaignmode.incompatiblesave")
            ));
        }
        if let Some(message) = package_mismatch(&r.packages, &self.data.packages, t) {
            warnings.push(format!(
                "\u{2016}color:gui.Yellow\u{2016}{message}\u{2016}end\u{2016}"
            ));
            warnings.push(t.game("campaignmode.contentpackagemismatchwarning"));
        }
        if !warnings.is_empty() {
            ui.set_rich_tooltip(row, Some(warnings.join("\n")));
        }
        let line = ui.group(Some(row), Layout::rel(1.0, 0.5), true, Anchor::TopLeft);
        ui.set_focusable(line, false);
        let line_h = ui.rect(line).h;
        if !warnings.is_empty() {
            let scale = ui.scale().scale;
            let spacer = ui.frame(
                Some(line),
                Layout::abs((8.0 * scale) as i32, line_h),
                StyleRef::None,
            );
            ui.set_focusable(spacer, false);
            let font_h = ui
                .font("Font")
                .and_then(|f| ui.text_renderer().measure(&f, "A").ok())
                .map_or(0.0, |m| m.1);
            let width = (font_h * ui.resources().text_scale) as i32;
            let icon = ui.image(
                Some(line),
                Layout::abs(width, line_h),
                StyleRef::Named("CommandShortcutNode"),
            );
            ui.set_focusable(icon, false);
            if let Some(red) = ui.resources().styles.color("Red") {
                ui.set_color(icon, red);
            }
        }
        let name = ui.text(
            Some(line),
            Layout::rel(0.66, 1.0),
            &r.name,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_focusable(name, false);
        if let Some(accent) = r
            .accent
            .as_deref()
            .and_then(|a| ui.resources().styles.parse_color(a).ok())
        {
            ui.set_text_color(name, accent);
        }
        let sub_text = if r.submarine.is_empty() {
            String::new()
        } else {
            t.game_opt(&format!("submarine.name.{}", r.submarine))
                .unwrap_or_else(|| r.submarine.clone())
        };
        let sub = ui.text(
            Some(row),
            Layout::rel(1.0, 0.5).anchor(Anchor::BottomLeft),
            &sub_text,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(sub, Some("SmallFont"), false, None);
        ui.set_focusable(sub, false);
        let time_text = r
            .time
            .map(|s| save::format_save_time(s, self.data.utc_offset))
            .unwrap_or_default();
        let time = ui.text(
            Some(row),
            Layout::rel(1.0, 1.0),
            &time_text,
            Alignment::CENTER_RIGHT,
            StyleRef::Default,
        );
        ui.set_text_options(time, Some("SmallFont"), false, None);
        ui.set_focusable(time, false);
        row
    }

    /// Sorts the rows in place with a stable sort (§3.4, §5).
    fn apply_sort(&mut self, ui: &mut Ui) {
        let mut rows = self.rows.clone();
        let records = &self.data.records;
        let sort = self.sort_index;
        rows.sort_by(|a, b| compare(&records[a.1], &records[b.1], sort));
        let content = ui.list_content(self.list);
        ui.set_children_order(content, rows.iter().map(|r| r.0).collect());
        self.rows = rows;
        if let Some(sel) = self.selected
            && let Some(pos) = self.rows.iter().position(|r| r.1 == sel)
        {
            ui.select_list_item(self.list, pos);
        }
    }

    /// Shows rows whose name contains the trimmed filter (§3.3).
    fn apply_filter(&self, ui: &mut Ui) {
        let filter = ui.text_box_text(self.filter).trim().to_lowercase();
        for (row, index) in &self.rows {
            let visible = filter.is_empty()
                || self.data.records[*index]
                    .name
                    .to_lowercase()
                    .contains(&filter);
            ui.set_visible(*row, visible);
        }
    }

    /// Selecting a row (§3.6): the save is read again; an unreadable one is
    /// refused.
    fn select(&mut self, ui: &mut Ui, t: &dyn MenuTexts, position: usize) {
        let Some(&(_, index)) = self.rows.get(position) else {
            return;
        };
        let path = self.data.records[index].path.clone();
        let Some(fresh) = SaveRecord::read(&path) else {
            tracing::error!(
                "error loading save file {} (may be corrupted)",
                path.display()
            );
            let previous = self
                .selected
                .and_then(|s| self.rows.iter().position(|r| r.1 == s));
            match previous {
                Some(p) => ui.select_list_item(self.list, p),
                None => ui.select_list_item(self.list, usize::MAX),
            }
            return;
        };
        self.data.records[index] = fresh;
        self.selected = Some(index);
        let r = self.data.records[index].clone();
        ui.set_enabled(self.load, r.compatible);
        if let Some(info) = self.info.take() {
            ui.remove(info.frame);
        }
        let frame = ui.frame(
            Some(self.pad),
            Layout::rel(0.45, 0.6)
                .anchor(Anchor::TopRight)
                .rel_offset(0.0, 0.1),
            StyleRef::Named("InnerFrame"),
        );
        let title = ui.text(
            Some(frame),
            Layout::rel(0.9, 0.2)
                .anchor(Anchor::TopCenter)
                .rel_offset(0.0, 0.05),
            "",
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        ui.set_text_truncated(title, &r.name);
        let group = ui.group(
            Some(frame),
            Layout::rel(0.8, 0.5)
                .anchor(Anchor::Center)
                .rel_offset(0.0, 0.1),
            false,
            Anchor::TopLeft,
        );
        let line = |ui: &mut Ui, text: &str, truncate: bool| {
            let id = ui.text(
                Some(group),
                Layout::rel(1.0, 0.0),
                "",
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, Some("SmallFont"), false, None);
            if truncate {
                ui.set_text_truncated(id, text);
            } else {
                ui.set_text(id, text);
            }
            ui.fit_text_height(id);
            ui.set_fixed_size(id, true);
        };
        if !r.location_type.is_empty() && !r.location.is_empty() {
            let name = location_name(t, &r.location, &r.location_type, r.name_format);
            line(ui, &name, false);
            line(ui, &t.game(&format!("savestate.{}", r.next_level)), false);
            ui.frame(Some(group), Layout::rel(0.0, 0.05), StyleRef::None);
        }
        let sub = if r.submarine.is_empty() {
            String::new()
        } else {
            t.game_opt(&format!("submarine.name.{}", r.submarine))
                .unwrap_or_else(|| r.submarine.clone())
        };
        let time = r.time.map_or_else(
            || t.game("Unknown"),
            |s| save::format_save_time(s, self.data.utc_offset),
        );
        let seed = if r.map_seed.is_empty() {
            "unknown".to_owned()
        } else {
            r.map_seed.clone()
        };
        line(ui, &format!("{} : {sub}", t.game("Submarine")), true);
        line(ui, &format!("{} : {time}", t.game("LastSaved")), true);
        line(ui, &format!("{} : {seed}", t.game("MapSeed")), true);
        let buttons = ui.group(
            Some(frame),
            Layout::rel(0.85, 0.15)
                .anchor(Anchor::BottomCenter)
                .rel_offset(0.0, 0.1),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(buttons, 0, 0.05, true);
        let delete = ui.button(
            Some(buttons),
            Layout::rel(0.5, 1.0),
            &t.game("Delete"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        let backups = ui.button(
            Some(buttons),
            Layout::rel(0.5, 1.0),
            &t.game("rollbackbutton"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_tooltip(backups, Some(t.game("backuptooltip")));
        self.info = Some(Info {
            frame,
            delete,
            backups,
        });
    }

    /// The backups popup (§3.10).
    fn open_backups(&mut self, ui: &mut Ui, t: &dyn MenuTexts, record: SaveRecord) {
        let backups = save::find_backups(&record.path);
        let (mb, content) = MessageBox::build_custom(
            ui,
            "",
            &[t.game("Load"), t.game("Cancel")],
            [0.3, 0.5],
            [500, 500],
        );
        mb.set_button_enabled(ui, 0, false);
        let group = ui.group(
            Some(content),
            Layout::rel(1.0, 0.8).anchor(Anchor::TopCenter),
            false,
            Anchor::TopCenter,
        );
        let list = ui.list_box(Some(group), Layout::rel(1.0, 1.0), StyleRef::Default);
        if backups.is_empty() {
            let note = ui.text(
                Some(group),
                Layout::rel(1.0, 1.0),
                &t.game("nobackups"),
                Alignment::CENTER,
                StyleRef::Default,
            );
            ui.set_ignore_layout(note, true);
            ui.set_text_options(note, Some("SubHeadingFont"), false, None);
            if let Some(red) = ui.resources().styles.color("Red") {
                ui.set_text_color(note, red);
            }
            if ui.text_width(note) > ui.rect(group).w as f32 {
                ui.set_text_options(note, Some("SubHeadingFont"), true, None);
            }
        }
        ui.recompute();
        let rows = ui.list_content(list);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        for b in &backups {
            let row = ui.frame(
                Some(rows),
                Layout::rel(1.0, 1.0 / 3.0),
                StyleRef::Named("ListBoxElement"),
            );
            let h = ui.group(Some(row), Layout::rel(1.0, 1.0), true, Anchor::CenterLeft);
            ui.set_group(h, 0, 0.05, true);
            ui.set_focusable(h, false);
            let column = |ui: &mut Ui| {
                let c = ui.group(Some(h), Layout::rel(0.5, 0.8), false, Anchor::TopCenter);
                ui.set_group(c, 0, 0.05, true);
                ui.set_focusable(c, false);
                c
            };
            let left = column(ui);
            let location = if b.location_type.is_empty() || b.location.is_empty() {
                t.game("unknown")
            } else {
                location_name(t, &b.location, &b.location_type, b.name_format)
            };
            let loc = ui.text(
                Some(left),
                Layout::rel(1.0, 0.5),
                "",
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_text_color(loc, Color::WHITE);
            ui.set_focusable(loc, false);
            let state = ui.text(
                Some(left),
                Layout::rel(1.0, 0.5),
                &t.game(&format!("savestate.{}", b.next_level)),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_focusable(state, false);
            let right = column(ui);
            let age = ui.text(
                Some(right),
                Layout::rel(1.0, 1.0),
                &backup_age(t, now, b.time),
                Alignment::CENTER_RIGHT,
                StyleRef::Default,
            );
            ui.set_focusable(age, false);
            ui.recompute();
            ui.set_text_truncated(loc, &location);
        }
        self.popup = Some(Popup {
            mb,
            list,
            backups,
            selected: None,
            record,
        });
    }

    /// Runs the fresh-save check, then loads or asks (§3.11).
    fn request_load(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        main: &SaveRecord,
        path: PathBuf,
        backup: Option<u32>,
    ) -> Option<LoadAction> {
        let missing = missing_fresh(&main.packages, &self.data.packages);
        if missing.is_empty() {
            return Some(LoadAction::Load { path, backup });
        }
        let (mb, content) = MessageBox::build_custom(
            ui,
            &t.game("warning"),
            &[t.game("loadbutton"), t.game("cancel")],
            [0.25, 0.4],
            [480, 430],
        );
        let wrapped = |ui: &mut Ui, text: &str| {
            let id = ui.text(
                Some(content),
                Layout::rel(1.0, 0.0),
                text,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, None, true, None);
            ui.fit_text_height(id);
            ui.set_fixed_size(id, true);
        };
        wrapped(
            ui,
            &t.game("promptincompatiblesavefilewarning")
                .replace("[savefile]", &main.name),
        );
        let list = ui.list_box(Some(content), Layout::rel(1.0, 0.3), StyleRef::Default);
        ui.set_fixed_size(list, true);
        ui.recompute();
        let rows = ui.list_content(list);
        for name in &missing {
            let row = ui.frame(
                Some(rows),
                Layout::rel(1.0, 0.33),
                StyleRef::Named("ListBoxElement"),
            );
            let text = ui.text(
                Some(row),
                Layout::rel(1.0, 1.0),
                name,
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_focusable(text, false);
        }
        wrapped(ui, &t.game("promptincompatiblesavefilewarning.footer"));
        self.prompt = Some(Prompt { mb, path, backup });
        None
    }

    /// Handles this update's events.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        t: &dyn MenuTexts,
    ) -> Vec<LoadAction> {
        let mut actions = Vec::new();
        if let Some(popup) = &mut self.popup {
            for event in events {
                if let UiEvent::Chosen(list, index) = *event
                    && list == popup.list
                {
                    popup.selected = Some(index);
                    popup.mb.set_button_enabled(ui, 0, true);
                }
            }
            if let Some(button) = popup.mb.clicked(events) {
                let Some(popup) = self.popup.take() else {
                    return actions;
                };
                let chosen = popup.selected.and_then(|i| popup.backups.get(i)).cloned();
                popup.mb.close(ui);
                if button == 0
                    && let Some(b) = chosen
                {
                    let path = popup.record.path.clone();
                    actions.extend(self.request_load(ui, t, &popup.record, path, Some(b.index)));
                }
            }
            return actions;
        }
        if let Some(prompt) = &self.prompt
            && let Some(button) = prompt.mb.clicked(events)
        {
            let Some(prompt) = self.prompt.take() else {
                return actions;
            };
            prompt.mb.close(ui);
            if button == 0 {
                actions.push(LoadAction::Load {
                    path: prompt.path,
                    backup: prompt.backup,
                });
            }
            return actions;
        }
        for event in events {
            match *event {
                UiEvent::TextChanged(id) if id == self.filter => self.apply_filter(ui),
                UiEvent::Submitted(id) if id == self.filter => ui.release_focus(),
                UiEvent::Clicked(id) if id == self.clear => {
                    ui.set_text_box_text(self.filter, "");
                    ui.flash(self.filter, Some(Color::WHITE));
                    self.apply_filter(ui);
                }
                UiEvent::Chosen(id, index) if id == self.sort => {
                    self.sort_index = index.min(SORTS.len() - 1);
                    self.apply_sort(ui);
                }
                UiEvent::Chosen(id, index) if id == self.list => self.select(ui, t, index),
                UiEvent::Clicked(id) if id == self.show_folder => {
                    actions.push(LoadAction::ShowFolder(self.data.folder.clone()));
                }
                UiEvent::Clicked(id) if id == self.load => {
                    if let Some(r) = self.selected.map(|i| self.data.records[i].clone())
                        && !r.path.as_os_str().is_empty()
                    {
                        let path = r.path.clone();
                        actions.extend(self.request_load(ui, t, &r, path, None));
                    }
                }
                UiEvent::Clicked(id) if self.info.as_ref().is_some_and(|i| i.delete == id) => {
                    if let Some(r) = self.selected.map(|i| &self.data.records[i]) {
                        actions.push(LoadAction::ConfirmDelete {
                            path: r.path.clone(),
                            name: r.name.clone(),
                        });
                    }
                }
                UiEvent::Clicked(id) if self.info.as_ref().is_some_and(|i| i.backups == id) => {
                    if let Some(r) = self.selected.map(|i| self.data.records[i].clone()) {
                        self.open_backups(ui, t, r);
                    }
                }
                _ => {}
            }
        }
        // The placeholder shows only on an unfocused, empty filter (§3.3).
        let show =
            ui.keyboard_focus() != Some(self.filter) && ui.text_box_text(self.filter).is_empty();
        if ui.is_visible(self.placeholder) != show {
            ui.set_visible(self.placeholder, show);
        }
        actions
    }

    /// Deletes a save after the confirmation and rebuilds from the
    /// remembered records without scanning again (§3.9).
    pub fn delete(&mut self, ui: &mut Ui, t: &dyn MenuTexts, path: &std::path::Path) {
        if let Err(e) = save::delete_save(path) {
            tracing::error!("deleting save file {} failed: {e}", path.display());
        }
        self.data.records.retain(|r| r.path != path);
        self.rebuild(ui, t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Keys;
    impl MenuTexts for Keys {
        fn game(&self, key: &str) -> String {
            key.to_owned()
        }
        fn own(&self, key: &str, _: &[(&str, &str)]) -> String {
            key.to_owned()
        }
        fn game_opt(&self, _key: &str) -> Option<String> {
            None
        }
    }

    fn pkg(name: &str, synced: bool, fresh: bool) -> PackageInfo {
        PackageInfo {
            name: name.to_owned(),
            alt_names: vec![format!("{name} old")],
            synced,
            fresh,
        }
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn package_checks() {
        let enabled = [
            pkg("Vanilla", true, false),
            pkg("Dlc", true, true),
            pkg("Looks", false, false),
        ];
        assert_eq!(package_mismatch(&[], &enabled, &Keys), None);
        assert_eq!(
            package_mismatch(&names(&["vanilla", "DLC OLD"]), &enabled, &Keys),
            None,
            "case and alt names match; unsynced packages are ignored"
        );
        let m = package_mismatch(&names(&["Vanilla", "Gone"]), &enabled, &Keys).expect("mismatch");
        assert_eq!(
            m,
            "campaignmode.missingcontentpackage\ncampaignmode.incompatiblecontentpackage"
        );
        let m = package_mismatch(&names(&["Dlc", "Vanilla"]), &enabled, &Keys).expect("order");
        assert_eq!(m, "campaignmode.contentpackageordermismatch");
        assert_eq!(missing_fresh(&names(&["Vanilla"]), &enabled), ["Dlc"]);
        assert_eq!(missing_fresh(&[], &enabled), ["Dlc"]);
    }

    #[test]
    fn sorting_rules() {
        let rec = |name: &str, time: Option<i64>| SaveRecord {
            path: PathBuf::from(format!("{name}.save")),
            name: name.to_owned(),
            time,
            submarine: String::new(),
            packages: Vec::new(),
            accent: None,
            compatible: true,
            multiplayer: false,
            map_seed: String::new(),
            location: String::new(),
            name_format: -1,
            location_type: String::new(),
            next_level: String::new(),
        };
        use std::cmp::Ordering::*;
        let (a, b, none) = (
            rec("save 10", Some(5)),
            rec("Save 2", Some(9)),
            rec("x", None),
        );
        assert_eq!(compare(&a, &b, 0), Greater, "newer first");
        assert_eq!(compare(&a, &b, 1), Less);
        assert_eq!(compare(&a, &b, 2), Less, "ordinal, not natural");
        assert_eq!(compare(&a, &b, 3), Greater);
        assert_eq!(compare(&a, &none, 2), Equal, "no time compares equal");
    }

    #[test]
    fn backup_ages() {
        let now = 1_000_000;
        assert_eq!(backup_age(&Keys, now, now - 59), "subeditor.savedjustnow");
        assert_eq!(backup_age(&Keys, now, now + 500), "subeditor.savedjustnow");
        assert_eq!(
            backup_age(&Keys, now, now - 30 * 60),
            "subeditor.saveageminutes"
        );
        assert_eq!(backup_age(&Keys, now, now - 61 * 60), "saveagehours");
    }
}

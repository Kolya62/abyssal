// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The list of saves with its filter and sort header, the box with the
//! backups of a save and the warning about missing packages: shared by the
//! main menu and the lobby of a server.
//! Rules: `docs/specs/save-list.md` §3.3–§3.5, §3.10, §3.11.

use abyssal_formats::save::{self, Backup, SaveRecord};

use crate::color::Color;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::load_game::{PackageInfo, package_mismatch};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Sort orders of the sort dropdown, in item order (§3.3–3.4).
const SORTS: [&str; 4] = [
    "LastPlayedDescending",
    "LastPlayedAscending",
    "NameDescending",
    "NameAscending",
];

/// Compares two records for a sort order (§3.4); records without a time
/// compare equal to everything.
pub(crate) fn compare(a: &SaveRecord, b: &SaveRecord, sort: usize) -> std::cmp::Ordering {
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
pub(crate) fn location_name(
    t: &dyn MenuTexts,
    location: &str,
    location_type: &str,
    index: i32,
) -> String {
    let formats = t.selected_variants(&format!("LocationNameFormat.{location_type}"));
    let name = t.game_opt(location);
    if formats.is_empty() || index < 0 {
        return name.unwrap_or_else(|| location.to_owned());
    }
    let format = &formats[index as usize % formats.len()];
    format.replace("[name]", &name.unwrap_or_default())
}

/// Backup age text (§3.10).
pub(crate) fn backup_age(t: &dyn MenuTexts, now: i64, time: i64) -> String {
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

/// The list of saves.
#[derive(Debug)]
pub(crate) struct SaveTable {
    filter: NodeId,
    placeholder: NodeId,
    clear: NodeId,
    sort: NodeId,
    list: NodeId,
    /// Row component → record index.
    rows: Vec<(NodeId, usize)>,
    records: Vec<SaveRecord>,
    /// The filter is above the sort order, and the date below the name.
    narrow: bool,
    sort_index: usize,
    selected: Option<usize>,
}

impl SaveTable {
    /// The header and an empty list in a column. `narrow`: the column is too
    /// narrow for the usual rows.
    pub fn build(ui: &mut Ui, t: &dyn MenuTexts, column: NodeId, narrow: bool) -> Self {
        let header = ui.group(
            Some(column),
            Layout::rel(1.0, 0.0),
            !narrow,
            Anchor::TopLeft,
        );
        ui.set_group(header, 0, 0.0, true);
        let parts = if narrow {
            [[1.0, 0.5]; 2]
        } else {
            [[0.6, 1.0], [0.4, 1.0]]
        };
        let [filter_size, sort_size] = parts.map(|[w, h]| Layout::rel(w, h));
        let filter = ui.text_box(
            Some(header),
            filter_size,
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
        let sort = ui.drop_down(Some(header), sort_size, &labels, Some(0), StyleRef::Default);
        let (filter_h, sort_h) = (ui.rect(filter).h, ui.rect(sort).h);
        let header_h = if narrow {
            filter_h + sort_h
        } else {
            filter_h.max(sort_h)
        };
        let header_w = ui.rect(column).w;
        ui.set_abs_size(header, [header_w, header_h]);
        ui.set_fixed_size(header, true);
        let list = ui.list_box(Some(column), Layout::rel(1.0, 1.0), StyleRef::Default);
        Self {
            filter,
            placeholder,
            clear,
            sort,
            list,
            rows: Vec::new(),
            records: Vec::new(),
            narrow,
            sort_index: 0,
            selected: None,
        }
    }

    /// Fills the list, once the column has its size.
    pub fn fill(
        &mut self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        records: &[SaveRecord],
        packages: &[PackageInfo],
        utc_offset: i64,
    ) {
        let content = ui.list_content(self.list);
        self.rows = records
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let row = self.build_row(ui, t, content, r, packages, utc_offset);
                (row, i)
            })
            .collect();
        self.records = records.to_vec();
        self.apply_sort(ui);
    }

    /// One list row (§3.5).
    fn build_row(
        &self,
        ui: &mut Ui,
        t: &dyn MenuTexts,
        content: NodeId,
        r: &SaveRecord,
        packages: &[PackageInfo],
        utc_offset: i64,
    ) -> NodeId {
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
        if let Some(message) = package_mismatch(&r.packages, packages, t) {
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
        let name_w = match (self.narrow, warnings.is_empty()) {
            (false, _) => 0.66,
            (true, true) => 0.95,
            // The icon takes some room.
            (true, false) => 0.85,
        };
        let name = ui.text(
            Some(line),
            Layout::rel(name_w, 1.0),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_truncated(name, &r.name);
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
        let sub_w = if self.narrow { 0.5 } else { 1.0 };
        let sub = ui.text(
            Some(row),
            Layout::rel(sub_w, 0.5).anchor(Anchor::BottomLeft),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(sub, Some("SmallFont"), false, None);
        ui.set_text_truncated(sub, &sub_text);
        ui.set_focusable(sub, false);
        let time_text = r
            .time
            .map(|s| save::format_save_time(s, utc_offset))
            .unwrap_or_default();
        let time_h = if self.narrow { 0.5 } else { 1.0 };
        let time = ui.text(
            Some(row),
            Layout::rel(1.0, time_h).anchor(Anchor::BottomLeft),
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
        let records = &self.records;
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
            let visible =
                filter.is_empty() || self.records[*index].name.to_lowercase().contains(&filter);
            ui.set_visible(*row, visible);
        }
    }

    /// The filter's text box (tests).
    #[cfg(test)]
    pub fn filter(&self) -> NodeId {
        self.filter
    }

    /// The list itself (tests).
    #[cfg(test)]
    pub fn list(&self) -> NodeId {
        self.list
    }

    /// Marks the row of a record, or none.
    pub fn mark(&self, ui: &mut Ui, record: Option<usize>) {
        let place = record.and_then(|r| self.rows.iter().position(|x| x.1 == r));
        ui.select_list_item(self.list, place.unwrap_or(usize::MAX));
    }

    /// Handles an event; returns the record the player has chosen.
    pub fn event(&mut self, ui: &mut Ui, event: &UiEvent) -> Option<usize> {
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
            UiEvent::Chosen(id, index) if id == self.list => {
                self.selected = self.rows.get(index).map(|r| r.1);
                return self.selected;
            }
            _ => {}
        }
        None
    }

    /// Call every frame.
    pub fn update(&self, ui: &mut Ui) {
        // The placeholder shows only on an unfocused, empty filter (§3.3).
        let show =
            ui.keyboard_focus() != Some(self.filter) && ui.text_box_text(self.filter).is_empty();
        if ui.is_visible(self.placeholder) != show {
            ui.set_visible(self.placeholder, show);
        }
    }
}

/// The box with the backups of a save (§3.10).
#[derive(Debug)]
pub(crate) struct BackupBox {
    mb: MessageBox,
    list: NodeId,
    indices: Vec<u32>,
    selected: Option<u32>,
}

impl BackupBox {
    /// Opens the box.
    pub fn open(ui: &mut Ui, t: &dyn MenuTexts, backups: &[Backup]) -> Self {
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
        for b in backups {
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
        Self {
            mb,
            list,
            indices: backups.iter().map(|b| b.index).collect(),
            selected: None,
        }
    }

    /// Handles events. `Some` when a button was pressed: with the backup to
    /// load, or `None` to go back.
    pub fn update(&mut self, ui: &mut Ui, events: &[UiEvent]) -> Option<Option<u32>> {
        for event in events {
            if let UiEvent::Chosen(list, index) = *event
                && list == self.list
            {
                self.selected = self.indices.get(index).copied();
                self.mb.set_button_enabled(ui, 0, self.selected.is_some());
            }
        }
        let button = self.mb.clicked(events)?;
        Some(self.selected.filter(|_| button == 0))
    }

    /// The list (tests).
    #[cfg(test)]
    pub fn list(&self) -> NodeId {
        self.list
    }

    /// The buttons (tests).
    #[cfg(test)]
    pub fn buttons(&self) -> Vec<NodeId> {
        self.mb.buttons().to_vec()
    }

    /// Closes the box.
    pub fn close(self, ui: &mut Ui) {
        self.mb.close(ui);
    }
}

/// Warns that the save knows nothing of packages that want a new campaign
/// (§3.11). The first button loads it all the same.
pub(crate) fn fresh_box(
    ui: &mut Ui,
    t: &dyn MenuTexts,
    save_name: &str,
    missing: &[String],
) -> MessageBox {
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
            .replace("[savefile]", save_name),
    );
    let list = ui.list_box(Some(content), Layout::rel(1.0, 0.3), StyleRef::Default);
    ui.set_fixed_size(list, true);
    ui.recompute();
    let rows = ui.list_content(list);
    for name in missing {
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
    mb
}

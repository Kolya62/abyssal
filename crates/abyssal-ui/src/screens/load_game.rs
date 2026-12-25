// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The main menu's Load Game panel: the save list
//! ([`crate::screens::save_table`]), the save-info frame, delete, the
//! backups popup and the missing fresh-save package prompt. Rules: `docs/specs/save-list.md` §3. Loading
//! the campaign itself belongs to the game session; the panel ends in
//! [`LoadAction::Load`].

use std::path::PathBuf;

use abyssal_formats::save::{self, SaveRecord};

use crate::rect::Anchor;
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::save_table::{BackupBox, SaveTable, fresh_box, location_name};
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
    backups: BackupBox,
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
    table: Option<SaveTable>,
    show_folder: NodeId,
    load: NodeId,
    info: Option<Info>,
    data: LoadData,
    selected: Option<usize>,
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
            table: None,
            show_folder: pad,
            load: pad,
            info: None,
            data,
            selected: None,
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
        self.table = None;
        self.selected = None;
        let pad = self.pad;

        let column = ui.group(Some(pad), Layout::rel(0.5, 1.0), false, Anchor::TopCenter);
        ui.set_group(column, 0, 0.03, true);
        let mut table = SaveTable::build(ui, t, column, false);
        let show_folder = ui.button(
            Some(column),
            Layout::rel(0.6, 0.08),
            &t.game("showinfolder"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        self.show_folder = show_folder;
        ui.recompute();
        let data = &self.data;
        table.fill(ui, t, &data.records, &data.packages, data.utc_offset);
        self.table = Some(table);
        self.load = ui.button(
            Some(pad),
            Layout::rel(0.45, 0.12).anchor(Anchor::BottomRight),
            &t.game("LoadButton"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_enabled(self.load, false);
    }

    /// Selecting a row (§3.6): the save is read again; an unreadable one is
    /// refused.
    fn select(&mut self, ui: &mut Ui, t: &dyn MenuTexts, index: usize) {
        let Some(table) = &self.table else {
            return;
        };
        let path = self.data.records[index].path.clone();
        let Some(fresh) = SaveRecord::read(&path) else {
            tracing::error!(
                "error loading save file {} (may be corrupted)",
                path.display()
            );
            table.mark(ui, self.selected);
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
        let mb = fresh_box(ui, t, &main.name, &missing);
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
            if let Some(chosen) = popup.backups.update(ui, events)
                && let Some(popup) = self.popup.take()
            {
                popup.backups.close(ui);
                if let Some(index) = chosen {
                    let path = popup.record.path.clone();
                    actions.extend(self.request_load(ui, t, &popup.record, path, Some(index)));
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
            let chosen = self.table.as_mut().and_then(|x| x.event(ui, event));
            if let Some(index) = chosen {
                self.select(ui, t, index);
            }
            match *event {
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
                        let backups = save::find_backups(&r.path);
                        self.popup = Some(Popup {
                            backups: BackupBox::open(ui, t, &backups),
                            record: r,
                        });
                    }
                }
                _ => {}
            }
        }
        if let Some(table) = &self.table {
            table.update(ui);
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
    use crate::input::{InputEvent, MouseButton};
    use crate::screens::net_lobby::tests::plain_ui;
    use crate::screens::save_table::{backup_age, compare};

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
            respawn_mode: String::new(),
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

    /// The panel in an interface without fonts.
    struct Shown {
        ui: Ui,
        panel: LoadGamePanel,
    }

    impl Shown {
        fn run(&mut self, frames: usize) -> Vec<LoadAction> {
            let mut out = Vec::new();
            for _ in 0..frames {
                let events = self.ui.update(0.1);
                out.extend(self.panel.update(&mut self.ui, &events, &Keys));
            }
            out
        }

        fn click(&mut self, id: NodeId) -> Vec<LoadAction> {
            let [x, y] = self.ui.rect(id).center();
            self.ui
                .input(&InputEvent::PointerMoved([x as f32, y as f32]));
            // Not a double click.
            let mut out = self.run(6);
            for pressed in [true, false] {
                let button = MouseButton::Left;
                self.ui.input(&InputEvent::Button { button, pressed });
                out.extend(self.run(1));
            }
            out.extend(self.run(2));
            out
        }

        fn table(&self) -> &SaveTable {
            self.panel.table.as_ref().expect("a list")
        }
    }

    #[test]
    fn a_save_is_filtered_chosen_and_loaded() {
        use abyssal_formats::save::Entry;
        use abyssal_formats::save::write::{WriteOptions, write_archive, write_save_file};
        let name = format!("abyssal-load-panel-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let write = |name: &str, time: i64| {
            let root =
                format!("<Gamesession version=\"1.15.41.0\" savetime=\"{time}\"></Gamesession>");
            let entry = Entry {
                name: "gamesession.xml".into(),
                data: root.into_bytes(),
            };
            let bytes = write_archive(&[entry]).expect("packs");
            let path = dir.join(format!("{name}.save"));
            write_save_file(&path, &bytes, WriteOptions::default()).expect("writes");
            path
        };
        write("Old", 10);
        write("New", 20);
        let new = write("New", 30);
        let records = save::list_saves(std::slice::from_ref(&dir));
        let records = records.iter().filter_map(|p| SaveRecord::read(p));
        let data = LoadData {
            records: records.collect(),
            ..LoadData::default()
        };
        let mut ui = plain_ui((1920, 1080));
        let canvas = ui.canvas();
        let frame = ui.frame(Some(canvas), Layout::abs(1200, 800), StyleRef::Default);
        let panel = LoadGamePanel::build(&mut ui, frame, &Keys, data);
        let mut s = Shown { ui, panel };
        s.run(2);

        // The newest first.
        let rows = s.ui.children(s.ui.list_content(s.table().list()));
        assert_eq!(rows.len(), 2);
        let load = s.panel.load;
        assert_eq!(s.click(load), [], "nothing is chosen");
        s.click(rows[0]);
        let action = |backup| LoadAction::Load {
            path: new.clone(),
            backup,
        };
        assert_eq!(s.click(load), [action(None)]);

        let backups = s.panel.info.as_ref().expect("the save's window").backups;
        s.click(backups);
        let popup = s.panel.popup.as_ref().expect("the backups");
        let (list, buttons) = (popup.backups.list(), popup.backups.buttons());
        let backup = s.ui.children(s.ui.list_content(list))[0];
        s.click(backup);
        assert_eq!(s.click(buttons[0]), [action(Some(0))]);
        assert!(s.panel.popup.is_none());

        let filter = s.table().filter();
        s.ui.set_text_box_text(filter, " OL ");
        s.panel
            .update(&mut s.ui, &[UiEvent::TextChanged(filter)], &Keys);
        assert!(!s.ui.is_visible(rows[0]) && s.ui.is_visible(rows[1]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

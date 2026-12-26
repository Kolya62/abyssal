// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Opening, saving, deleting and trying out submarines.
//! Rules: `docs/specs/sub-editor/05-sub-info-and-load.md`, `06-saving.md`, `01-screen.md` §17, §18. Packages and autosaves lie in
//! Abyssal's own data folder; nothing is ever written into the game's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::ContentPackage;
use abyssal_content::container_tags::ContainerTag;
use abyssal_editor::check::{self, Subject};
use abyssal_editor::document::Document;
use abyssal_editor::header::{Facts as Measured, write};
use abyssal_editor::package::{self, AutoSave, SaveError};
use abyssal_formats::sub_info::{SubClass, SubInfo, SubType};
use abyssal_ui::Color;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::new_game::SubOrigin;
use abyssal_ui::screens::sub_editor::files::{
    OpenAnswer, OpenDialog, OpenRow, SaveAnswer, SaveDialog, SaveModel, file_image,
};
use abyssal_ui::{TextureKey, UiEvent};
use abyssal_xml::lossless::RawElement;

use super::header::{self, Lists, Place};
use super::{Editor, Question, picture};
use crate::play::Content;

/// Seconds between autosaves, and how many are kept.
const AUTOSAVE: f32 = 300.0;
const AUTOSAVES: usize = 8;
/// Seconds between the first day of the year 1 and that of 1970.
const YEAR_ONE: i64 = 62_135_596_800;

/// What the editor needs of the content for its files.
#[derive(Debug)]
pub struct Files {
    lists: Lists,
    tags: Vec<ContainerTag>,
    /// Abyssal's folder for the player's packages.
    pub mods: Option<PathBuf>,
    /// Its folder for autosaves.
    autosaves: Option<PathBuf>,
    /// The file the submarine is from.
    pub path: Option<PathBuf>,
    subs: Vec<Known>,
    packages: Vec<ContentPackage>,
    saves: Vec<AutoSave>,
    open: Option<OpenDialog>,
    save: Option<Saving>,
    /// Until the next autosave.
    pub next: f32,
    pub suppressed: Vec<&'static str>,
    /// Packages that a save has made or changed: the content is loaded anew afterwards.
    pub changed: Vec<PathBuf>,
}

/// The dialog for saving: what its rows write, the packages of its list, and those that can be required.
type Saving = (SaveDialog, Vec<Place>, Vec<Option<usize>>, Vec<String>);

/// A submarine that can be opened.
#[derive(Debug, Clone)]
struct Known {
    path: PathBuf,
    info: SubInfo,
    origin: SubOrigin,
}

/// The order of the kinds in the list.
const ORDER: [SubType; 7] = [
    SubType::Player,
    SubType::Outpost,
    SubType::OutpostModule,
    SubType::Wreck,
    SubType::BeaconStation,
    SubType::AiControlled,
    SubType::Ruin,
];

fn milliseconds() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let since = since.map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    since + YEAR_ONE * 1000
}

impl Files {
    /// Looks at what there is.
    pub fn new(content: &Content) -> Self {
        let data = crate::play::console::data_dir();
        let subs = content.new_game.subs.iter().map(|s| Known {
            path: s.info.path.clone(),
            info: s.info.clone(),
            origin: s.origin.clone(),
        });
        Self {
            lists: Lists {
                factions: Arc::clone(&content.factions),
                outposts: Arc::clone(&content.outposts),
            },
            tags: content.container_tags.clone(),
            mods: abyssal_config::own_mods_dir(),
            autosaves: data.map(|d| d.join("AutoSaves")),
            path: None,
            subs: subs.collect(),
            packages: content.mods.packages.clone(),
            saves: Vec::new(),
            open: None,
            save: None,
            next: AUTOSAVE,
            suppressed: Vec::new(),
            changed: Vec::new(),
        }
    }

    /// A dialog covers the editor.
    pub fn is_open(&self) -> bool {
        self.open.is_some() || self.save.is_some()
    }

    /// The names of the submarines that can be added to another one.
    pub fn addable(&self) -> Vec<String> {
        self.player_subs().map(|s| s.info.name.clone()).collect()
    }

    fn player_subs(&self) -> impl Iterator<Item = &Known> {
        self.subs.iter().filter(|s| s.info.kind == SubType::Player)
    }

    /// Draws the picture in the dialog; whether the part is one of theirs.
    pub fn draw_part(
        &self,
        ui: &abyssal_ui::Ui,
        id: abyssal_ui::NodeId,
        list: &mut abyssal_ui::UiDrawList,
    ) -> bool {
        self.save
            .as_ref()
            .is_some_and(|(dialog, ..)| dialog.draw_part(ui, id, list))
    }

    /// The package of the player's own that a file lies in; never one in the game's folder.
    fn own_package(&self, path: &Path) -> Option<usize> {
        let mods = self.mods.as_ref().filter(|m| path.starts_with(m))?;
        self.packages
            .iter()
            .position(|p| p.dir.starts_with(mods) && path.starts_with(&p.dir))
    }

    /// Reads the player's packages again.
    fn rescan(&mut self) {
        let Some(mods) = &self.mods else { return };
        self.packages.retain(|p| !p.dir.starts_with(mods));
        self.subs.retain(|s| !s.path.starts_with(mods));
        for (package, subs) in package::own(mods) {
            let name = package.name.clone();
            self.packages.push(package);
            for path in subs {
                if let Some(info) = SubInfo::read(&path) {
                    let origin = SubOrigin::Local(name.clone());
                    self.subs.push(Known { path, info, origin });
                }
            }
        }
    }
}

fn origin_color(origin: &SubOrigin) -> Color {
    match origin {
        SubOrigin::Vanilla => Color::rgba(228, 217, 167, 255),
        SubOrigin::Local(_) | SubOrigin::Unknown => Color::rgba(255, 255, 255, 255),
        SubOrigin::Dlc(..) | SubOrigin::Workshop(_) => Color::rgba(147, 112, 219, 255),
    }
}

impl Editor {
    /// Opens the dialog with all submarines.
    pub(super) fn open_dialog(&mut self) {
        self.close_dialogs();
        self.files.rescan();
        let order = |k: SubType| ORDER.iter().position(|o| *o == k).unwrap_or(ORDER.len());
        self.files.subs.sort_by(|a, b| {
            (order(a.info.kind), &a.info.name).cmp(&(order(b.info.kind), &b.info.name))
        });
        let t = &self.texts;
        let rows = { self.files.subs.iter() }
            .map(|s| {
                let kind = abyssal_editor::header::type_name(s.info.kind);
                let class = match (s.info.shuttle, s.info.kind, &s.info.class) {
                    (true, ..) => t.game("Shuttle"),
                    (_, SubType::Player, class) => {
                        t.game(&format!("submarineclass.{}", class.key()))
                    }
                    _ => String::new(),
                };
                let delete = match &s.origin {
                    _ if self.files.own_package(&s.path).is_some() => Ok(()),
                    SubOrigin::Vanilla => Err(t.game("cantdeletevanillasub")),
                    SubOrigin::Dlc(name, _)
                    | SubOrigin::Workshop(name)
                    | SubOrigin::Local(name) => {
                        Err(t.game("cantdeletemodsub").replace("[modname]", name))
                    }
                    SubOrigin::Unknown => Err(String::new()),
                };
                OpenRow {
                    kind: t
                        .game_opt(&format!("SubmarineType.{kind}"))
                        .unwrap_or_default(),
                    name: s.info.name.clone(),
                    class,
                    tip: s.path.display().to_string(),
                    color: origin_color(&s.origin),
                    delete,
                }
            })
            .collect();
        self.files.saves = { self.files.autosaves.as_ref() }
            .map(|f| package::autosaves(f))
            .unwrap_or_default();
        let now = milliseconds() / 1000;
        let saves: Vec<String> = { self.files.saves.iter() }
            .map(|s| {
                let minutes = (now - s.time).max(0) / 60;
                let age = match minutes {
                    0 => t.game("subeditor.savedjustnow"),
                    1..=60 => t
                        .game("subeditor.saveageminutes")
                        .replace("[minutes]", &minutes.to_string()),
                    _ => t.game("subeditor.savedmorethanhour"),
                };
                let name = if s.name.trim().is_empty() {
                    t.game("unspecifiedsubfilename")
                } else {
                    s.name.clone()
                };
                let text = t.game("subeditor.autosaveentry");
                text.replace("[submarine]", &name)
                    .replace("[saveage]", &age)
            })
            .collect();
        self.files.open = Some(OpenDialog::new(&mut self.ui, &self.texts, rows, &saves));
    }

    /// Closes both dialogs.
    pub(super) fn close_dialogs(&mut self) {
        if let Some(open) = self.files.open.take() {
            open.close(&mut self.ui);
        }
        if let Some((save, ..)) = self.files.save.take() {
            save.close(&mut self.ui);
        }
    }

    /// One frame of the open dialog.
    pub(super) fn update_dialogs(&mut self, events: &[UiEvent], dt: f32) {
        let answer = self
            .files
            .open
            .as_mut()
            .and_then(|o| o.update(&mut self.ui, events));
        match answer {
            Some(OpenAnswer::Closed) => self.close_dialogs(),
            Some(OpenAnswer::Open(i)) => {
                let Some(known) = self.files.subs.get(i).cloned() else {
                    return;
                };
                let kind = match &known.origin {
                    SubOrigin::Vanilla => "Vanilla",
                    SubOrigin::Dlc(..) => "DLC",
                    SubOrigin::Workshop(_) => "Subscribed",
                    _ => return self.load(&known.path),
                };
                let t = &self.texts;
                let header = t.game(&format!("Loading{kind}SubmarineHeader"));
                let body = t.game(&format!("Loading{kind}SubmarineDesc"));
                self.ask(
                    Question::Load(known.path),
                    &header,
                    &body,
                    &["LoadAnyway", "Cancel"],
                );
            }
            Some(OpenAnswer::AutoSave(i)) => {
                let save = self.files.saves.get(i).cloned();
                if let Some(save) = save {
                    self.load(&save.path);
                    // It belongs to no package: it is saved as a new one.
                    self.files.path = None;
                }
            }
            Some(OpenAnswer::Delete(i)) => {
                if let Some(known) = self.files.subs.get(i).cloned() {
                    let header = self.texts.game("DeleteDialogLabel");
                    let body = self
                        .texts
                        .game("DeleteDialogQuestion")
                        .replace("[file]", &known.info.name);
                    self.ask(
                        Question::Delete(known.path),
                        &header,
                        &body,
                        &["Yes", "Cancel"],
                    );
                }
            }
            None => {}
        }
        let answers = match &mut self.files.save {
            Some((dialog, ..)) => dialog.update(&mut self.ui, events, dt),
            None => return,
        };
        for answer in answers {
            self.save_answer(answer);
        }
    }

    /// A file was dropped on the window (`05-sub-info-and-load.md` §16).
    pub(super) fn dropped(&mut self, path: &Path) {
        let kind = path.extension().map(|e| e.to_string_lossy().to_lowercase());
        match kind.as_deref() {
            Some("sub") => {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let header = self.texts.game("Load");
                let body = self
                    .texts
                    .game("SubEditor.LoadConfirmBody")
                    .replace("[submarine]", &name);
                self.ask(
                    Question::Load(path.to_owned()),
                    &header,
                    &body,
                    &["Ok", "Cancel"],
                );
            }
            Some("png" | "jpg" | "jpeg") if self.files.save.is_some() => {
                let read = image::open(path).ok().map(|i| i.to_rgba8());
                let Some(png) = read.as_ref().and_then(picture::png) else {
                    return tracing::error!("{}: no picture", path.display());
                };
                self.session
                    .header_mut()
                    .set_attr("previewimage", picture::base64(&png));
                let image = self.stored_picture();
                if let Some((dialog, ..)) = &mut self.files.save {
                    dialog.image = image;
                }
            }
            _ => tracing::error!(
                "{}: the editor takes .sub files, and pictures while saving",
                path.display()
            ),
        }
    }

    /// Loads a file into the editor (`05-sub-info-and-load.md` §14).
    pub fn load(&mut self, path: &Path) {
        let raw = abyssal_formats::sub_file::read_submarine_raw(path).map_err(|e| e.to_string());
        let document = raw.and_then(|raw| {
            Document::from_root(raw.root, self.session.prefabs()).map_err(|e| e.to_string())
        });
        match document {
            Ok(document) => {
                self.close_dialogs();
                self.session.open(document);
                self.files.path = Some(path.to_owned());
                self.tool.place(None);
                self.look_at_all();
                for issue in &self.session.shapes().issues {
                    tracing::warn!("{}: {issue}", path.display());
                }
            }
            Err(e) => {
                tracing::error!("{}: {e}", path.display());
                let body = format!("{}\n{e}", path.display());
                self.tell(&body);
            }
        }
    }

    /// Deletes a file of a package of the player's own (§12).
    pub(super) fn delete_file(&mut self, path: &Path) {
        let Some(package) = self.files.own_package(path) else {
            return;
        };
        let manifest = self.files.packages[package].manifest.clone();
        if let Err(e) = package::remove_from_package(&manifest, path) {
            tracing::error!("{e}");
            let body = self
                .texts
                .game("DeleteFileError")
                .replace("[file]", &path.display().to_string());
            self.tell(&body);
        }
        if self.files.path.as_deref() == Some(path) {
            self.files.path = None;
        }
        self.files.changed.push(manifest);
        self.open_dialog();
    }

    fn sub_type(&self) -> SubType {
        let root = self.session.document().header().to_element();
        SubInfo::from_root(Path::new(""), &root).kind
    }

    /// Opens the dialog for saving (§2.1).
    pub(super) fn save_dialog(&mut self) {
        if self.files.save.is_some() {
            return;
        }
        self.close_dialogs();
        self.files.rescan();
        let content = self.files.lists.clone();
        let session = &mut self.session;
        let layers = session.layers.clone();
        let price = header::base_price(session);
        let name = session
            .document()
            .header()
            .attr("name")
            .unwrap_or_default()
            .to_owned();
        // The texts of the game's own submarines are in the languages' files.
        let texts = &self.texts;
        if let Some(text) = texts.game_opt(&format!("submarine.description.{name}")) {
            session.header_mut().set_attr("description", text);
        }
        let (rows, places) =
            header::rows(session.document().header(), &layers, price, &content, texts);
        // What a value is at least is so at once.
        for (row, place) in rows.iter().zip(&places) {
            if let (Place::Attribute("price"), Some(value)) = (place, &row.value) {
                header::set(session.header_mut(), &layers, *place, value);
            }
        }
        let own = self
            .files
            .path
            .as_deref()
            .and_then(|p| self.files.own_package(p));
        let mut targets: Vec<Option<usize>> = own.map(Some).into_iter().collect();
        targets.push(None);
        let mods = self.files.mods.clone();
        let local = |p: &ContentPackage| mods.as_ref().is_some_and(|m| p.dir.starts_with(m));
        targets.extend(
            { self.files.packages.iter().enumerate() }
                .filter(|(i, p)| local(p) && Some(*i) != own)
                .map(|(i, _)| Some(i)),
        );
        let packages = { targets.iter() }
            .map(|target| match target {
                None => texts.game("CreateNewLocalPackage"),
                Some(i) if Some(*i) == own => texts
                    .game("UpdateExistingLocalPackage")
                    .replace("[mod]", &self.files.packages[*i].name),
                Some(i) => self.files.packages[*i].name.clone(),
            })
            .collect();
        let root = session.document().header();
        let required = SubInfo::from_root(Path::new(""), &root.to_element()).required_packages;
        let mut needs = required.clone();
        for package in self
            .files
            .packages
            .iter()
            .filter(|p| !p.has_only_submarines())
        {
            if !needs.contains(&package.name) {
                needs.push(package.name.clone());
            }
        }
        let player = SubInfo::from_root(Path::new(""), &root.to_element()).kind == SubType::Player;
        let model = SaveModel {
            name: root.attr("name").unwrap_or_default().to_owned(),
            description: root.attr("description").unwrap_or_default().to_owned(),
            rows,
            packages,
            needs: needs
                .iter()
                .map(|n| (n.clone(), required.contains(n)))
                .collect(),
            picture: player,
        };
        let mut dialog = SaveDialog::new(&mut self.ui, &self.texts, &model);
        dialog.image = self.stored_picture();
        self.files.save = Some((dialog, places, targets, needs));
    }

    /// The picture that the header has.
    fn stored_picture(&self) -> Option<(TextureKey, [u32; 2])> {
        let text = self.session.document().header().attr("previewimage")?;
        let png = abyssal_formats::sub_info::decode_base64(text)?;
        let path = crate::play::cache_preview(&png)?;
        let size = image::image_dimensions(&path).ok()?;
        Some(file_image(&path, [size.0, size.1]))
    }

    fn save_answer(&mut self, answer: SaveAnswer) {
        match answer {
            SaveAnswer::Closed => self.close_dialogs(),
            SaveAnswer::Save(name, target) => {
                let target = self
                    .files
                    .save
                    .as_ref()
                    .and_then(|(_, _, t, _)| t.get(target).copied());
                self.begin_save(&name, target.flatten(), false);
            }
            SaveAnswer::Changed(row, value) => {
                let place = self
                    .files
                    .save
                    .as_ref()
                    .and_then(|(_, p, ..)| p.get(row).copied());
                let Some(place) = place else { return };
                let layers = self.session.layers.clone();
                header::set(self.session.header_mut(), &layers, place, &value);
                if place == Place::Kind {
                    // Another kind has other rows.
                    self.close_dialogs();
                    self.save_dialog();
                }
            }
            SaveAnswer::Description(text) => {
                self.session.header_mut().set_attr("description", text);
            }
            SaveAnswer::Needs(i, on) => {
                let Some((.., needs)) = &self.files.save else {
                    return;
                };
                let Some(name) = needs.get(i).cloned() else {
                    return;
                };
                self.set_needs(|all| {
                    all.retain(|n| *n != name);
                    if on {
                        all.push(name);
                    }
                });
            }
            SaveAnswer::Detect => {
                let used = self.used_packages();
                self.set_needs(|all| *all = used.clone());
                if let Some((dialog, _, _, needs)) = &self.files.save {
                    let on: Vec<bool> = needs.iter().map(|n| used.contains(n)).collect();
                    dialog.set_needs(&mut self.ui, &on);
                }
            }
            SaveAnswer::Picture => {
                self.take_picture();
                let image = self.stored_picture();
                if let Some((dialog, ..)) = &mut self.files.save {
                    dialog.image = image;
                }
            }
        }
    }

    fn set_needs(&mut self, change: impl FnOnce(&mut Vec<String>)) {
        let root = self.session.document().header().to_element();
        let mut all = SubInfo::from_root(Path::new(""), &root).required_packages;
        change(&mut all);
        self.session
            .header_mut()
            .set_attr("requiredcontentpackages", all.join(", "));
    }

    /// The packages whose prefabs the submarine uses.
    fn used_packages(&self) -> Vec<String> {
        let prefabs = self.session.prefabs();
        let mut all: Vec<String> = Vec::new();
        for entity in self.session.document().entities() {
            let identifier = entity.element.attr("identifier").unwrap_or_default().trim();
            let package = match entity.kind {
                abyssal_editor::document::EntityType::Item => {
                    prefabs.item(identifier).map(|i| &prefabs.items[i].package)
                }
                abyssal_editor::document::EntityType::Structure => prefabs
                    .structure(identifier)
                    .map(|i| &prefabs.structures[i].package),
                _ => None,
            };
            if let Some(package) = package.filter(|p| !p.is_empty() && !all.contains(p)) {
                all.push(package.clone());
            }
        }
        all
    }

    /// Draws the submarine for its file.
    fn take_picture(&mut self) {
        let mut world = self.session.shapes().world.clone();
        world.submarines.truncate(1);
        let resolve = |raw: &str| self.resolver.resolve(&self.root.join(raw)).map(|r| r.path);
        let drawn = picture::draw(&world, self.session.prefabs(), &resolve);
        if let Some(png) = drawn.as_ref().and_then(picture::png) {
            self.session
                .header_mut()
                .set_attr("previewimage", picture::base64(&png));
        }
    }

    /// Checks what can refuse a save, then saves (`05` §7, `06` §2.2).
    pub(super) fn begin_save(&mut self, name: &str, target: Option<usize>, sure: bool) {
        let name = match package::checked_name(name) {
            Ok(name) => name,
            Err(e) => {
                if let Some((dialog, ..)) = &self.files.save {
                    dialog.refuse_name(&mut self.ui);
                }
                let text = match e {
                    SaveError::BadName(c) => self
                        .texts
                        .game("SubNameIllegalCharsWarning")
                        .replace("[illegalchar]", &c.to_string()),
                    _ => self.texts.game("SubNameMissingWarning"),
                };
                return self.notice(&text, false);
            }
        };
        let lights = self.session.shapes().lights();
        for (i, key) in [
            "subeditor.lightcounterror",
            "subeditor.shadowcastinglightcounterror",
        ]
        .iter()
        .enumerate()
        {
            if lights[i] > check::LIGHTS[i] {
                let body = self
                    .texts
                    .game(key)
                    .replace("[max]", &check::LIGHTS[i].to_string());
                return self.tell(&body);
            }
        }
        let info = SubInfo::from_root(
            Path::new(""),
            &self.session.document().header().to_element(),
        );
        if info.kind == SubType::Player
            && !info.shuttle
            && info.class == SubClass::Undefined
            && !sure
        {
            let body = self.texts.game("undefinedsubmarineclasswarning");
            let header = self.texts.game("warning");
            return self.ask(
                Question::Classless(name, target),
                &header,
                &body,
                &["Yes", "No"],
            );
        }
        self.close_dialogs();
        match self.save_as(&name, target) {
            Ok(path) => {
                let text = self
                    .texts
                    .game("SubSavedNotification")
                    .replace("[filepath]", &path.display().to_string());
                self.notice(&text, true);
                self.report();
            }
            Err(SaveError::Exists(name)) => {
                let body = self
                    .texts
                    .game("subeditor.packagealreadyexists")
                    .replace("[name]", &name);
                self.tell(&body);
            }
            Err(e) => {
                tracing::error!("{e}");
                self.tell(&e.to_string());
            }
        }
    }

    /// The document as a file has it.
    fn finished(&self, name: &str) -> RawElement {
        let session = &self.session;
        let check = i32::from_ne_bytes(fastrand::u32(..).to_ne_bytes());
        let facts = Measured::of(session.document(), session.prefabs(), name, check);
        session
            .document()
            .root(write(session.document().header(), &facts))
    }

    fn save_as(&mut self, name: &str, target: Option<usize>) -> Result<PathBuf, SaveError> {
        let kind = self.sub_type();
        let mods = self.files.mods.clone().ok_or_else(|| SaveError::Io {
            path: PathBuf::from("LocalMods"),
            source: std::io::ErrorKind::NotFound.into(),
        })?;
        let file = format!("{name}.sub");
        let root = self.finished(name);
        let (manifest, path) = match target.and_then(|i| self.files.packages.get(i)) {
            None => package::new_package(&mods, name, kind)?,
            Some(package) => {
                let old = self
                    .files
                    .path
                    .clone()
                    .filter(|p| p.starts_with(&package.dir));
                let same = old.filter(|p| p.file_name().is_some_and(|n| n == file.as_str()));
                let path = same.unwrap_or_else(|| package.dir.join(&file));
                let manifest = package.manifest.clone();
                package::add_to_package(&manifest, &path, kind)?;
                (manifest, path)
            }
        };
        package::write_submarine(&path, root)?;
        self.session.header_mut().set_attr("name", name);
        self.files.path = Some(path.clone());
        self.files.changed.push(manifest);
        self.files.rescan();
        Ok(path)
    }

    /// Ctrl+Shift+S: saves at once when it is known where (§2.1).
    pub(super) fn quick_save(&mut self) {
        let name = self
            .session
            .document()
            .header()
            .attr("name")
            .unwrap_or_default()
            .to_owned();
        let own = self
            .files
            .path
            .as_deref()
            .and_then(|p| self.files.own_package(p));
        if name.trim().is_empty() || own.is_none() {
            return self.save_dialog();
        }
        self.begin_save(&name, own, true);
    }

    /// Tells what is likely wrong with the submarine (`06` §3).
    fn report(&mut self) {
        let header = self.session.document().header().to_element();
        let info = SubInfo::from_root(Path::new(""), &header);
        let flags = header.attr("flags").unwrap_or_default().split(',');
        let flags: Vec<String> = flags
            .map(|f| f.trim().to_owned())
            .filter(|f| !f.is_empty())
            .collect();
        let borders = Measured::of(self.session.document(), self.session.prefabs(), "", 0).size;
        let shapes = self.session.shapes();
        let found = check::report(&Subject {
            world: &shapes.world,
            prefabs: self.session.prefabs(),
            tags: &self.files.tags,
            kind: info.kind,
            size: borders,
            flags: &flags,
            lights: shapes.lights(),
        });
        let found: Vec<_> = found
            .into_iter()
            .filter(|w| !self.files.suppressed.contains(&w.key))
            .collect();
        if found.is_empty() {
            return;
        }
        if found.iter().any(|w| w.key == "WaterInHullsWarning") {
            self.session.shown.hulls = true;
        }
        let t = &self.texts;
        let texts: Vec<String> = { found.iter() }
            .map(|w| {
                let mut text = t.game(w.key);
                for (name, value) in &w.args {
                    let value = match *name {
                        "tags" => self.tag_lines(value),
                        // Rooms are named by keys of texts, or by what the player wrote.
                        "roomname" => t.game_opt(value).unwrap_or_else(|| value.clone()),
                        _ => value.clone(),
                    };
                    text = text.replace(&format!("[{name}]"), &value);
                }
                text
            })
            .collect();
        let kinds = found.iter().map(|w| w.key).collect();
        self.warn(texts, kinds);
    }

    /// The first tags by their names, one in a line.
    fn tag_lines(&self, tags: &str) -> String {
        let t = &self.texts;
        let all: Vec<&str> = tags.lines().collect();
        let name = |tag: &&str| {
            t.game_opt(&format!("tagname.{tag}"))
                .unwrap_or_else(|| (*tag).to_owned())
        };
        let mut lines: Vec<String> = all
            .iter()
            .take(3)
            .map(|tag| format!("- {}", name(tag)))
            .collect();
        if all.len() > 3 {
            let more = t.game("upgradeuitooltip.moreindicator");
            lines.push(more.replace("[amount]", &(all.len() - 3).to_string()));
        }
        lines.join("\n")
    }

    /// Adds a submarine to this one (`04-hulls-gaps-waypoints.md` §9.2).
    pub(super) fn add_submarine(&mut self, number: usize, center: [f32; 2]) {
        let path = self.files.player_subs().nth(number).map(|s| s.path.clone());
        let Some(path) = path else { return };
        match abyssal_formats::sub_file::read_submarine_raw(&path) {
            Ok(raw) => {
                let text = path.display().to_string().replace('\\', "/");
                self.session.shown.links = true;
                if let Some(new) = self.session.add_submarine(&raw.root, &text, center) {
                    self.session.choose(&[new], false);
                }
            }
            Err(e) => tracing::error!("{}: {e}", path.display()),
        }
    }

    /// Writes the selection as an item assembly into a package of its own (`03-properties.md` §9.7).
    pub(super) fn save_assembly(&mut self, name: &str, about: &str, over: bool) {
        let name = match package::checked_name(name) {
            Ok(name) => name,
            Err(SaveError::BadName(c)) => {
                let text = self.texts.game("ItemAssemblyNameIllegalCharsWarning");
                return self.notice(&text.replace("[illegalchar]", &c.to_string()), false);
            }
            Err(_) => {
                let text = self.texts.game("ItemAssemblyNameMissingWarning");
                return self.notice(&text, false);
            }
        };
        let Some(mods) = self.files.mods.clone() else {
            return;
        };
        let Some(root) = self.session.as_assembly(&name, about) else {
            return;
        };
        match package::write_assembly(&mods, &name, root, over) {
            Ok(manifest) => {
                self.files.changed.push(manifest);
                let path = mods.join(&name).join(format!("{name}.xml"));
                let text = self.texts.game("SubSavedNotification");
                self.notice(
                    &text.replace("[filepath]", &path.display().to_string()),
                    true,
                );
            }
            Err(SaveError::Exists(_)) if mods.join(&name).join(format!("{name}.xml")).is_file() => {
                let header = self.texts.game("Warning");
                let body = self.texts.game("ItemAssemblyFileExistsWarning");
                let what = Question::Replace(name, about.to_owned());
                self.ask(what, &header, &body, &["Yes", "No"]);
            }
            Err(e) => {
                tracing::error!("{e}");
                self.tell(&e.to_string());
            }
        }
    }

    /// Writes an autosave when it is time, or now.
    pub(super) fn autosave(&mut self, dt: f32, now: bool) {
        self.files.next -= dt;
        if !(now || self.files.next <= 0.0) {
            return;
        }
        self.files.next = AUTOSAVE;
        // Nothing was changed: the last autosave has it all.
        if self.session.document().entities().is_empty() || self.saved == self.session.revision() {
            return;
        }
        let Some(folder) = self.files.autosaves.clone() else {
            return;
        };
        self.saved = self.session.revision();
        let name = self
            .session
            .document()
            .header()
            .attr("name")
            .unwrap_or_default()
            .to_owned();
        let root = self.finished(&name);
        // Packing takes a moment, which nobody has to wait for.
        std::thread::spawn(move || {
            if let Err(e) = package::autosave(&folder, root, &name, milliseconds(), AUTOSAVES) {
                tracing::error!("autosave: {e}");
            }
        });
        self.autosaved = 1.5;
    }

    /// What keeps the submarine from being tried out (`01-screen.md` §18.1).
    pub(super) fn untestable(&self) -> Vec<String> {
        let shapes = &self.session.shapes().all;
        let mut out = Vec::new();
        if !shapes
            .iter()
            .any(|s| s.sort == abyssal_editor::shapes::Sort::Hull)
        {
            out.push(self.texts.game("NoHullsWarning"));
        }
        let entities = self.session.document().entities().iter();
        let mut points =
            entities.filter(|e| e.kind == abyssal_editor::document::EntityType::WayPoint);
        let human = |s: &str| s.trim().eq_ignore_ascii_case("human");
        if !points.any(|e| e.element.attr("spawn").is_some_and(human)) {
            out.push(self.texts.game("NoHumanSpawnpointWarning"));
        }
        out
    }

    /// Writes the submarine where a test round reads it.
    pub(super) fn snapshot(&self) -> Result<PathBuf, SaveError> {
        let folder = std::env::temp_dir().join(format!("abyssal-{}", std::process::id()));
        let header = self.session.document().header();
        let name = header.attr("name").unwrap_or_default();
        let name = package::checked_name(name).unwrap_or_else(|_| "Submarine".to_owned());
        let path = folder.join(format!("{name}.sub"));
        let mut root = self.finished(&name);
        // A layer that is not shown here is not there in the round.
        let layers = self.session.layers.all().iter().filter(|l| !l.visible);
        let hidden: Vec<&str> = layers.map(|l| l.name.as_str()).collect();
        root.set_attr("layerhiddenbydefault", hidden.join(", "));
        package::write_submarine(&path, root)?;
        Ok(path)
    }
}

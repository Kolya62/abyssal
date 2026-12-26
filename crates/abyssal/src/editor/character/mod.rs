// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The character editor in the client: it brings the files of a species
//! (`abyssal_editor::character`), a living character in the test room
//! (`abyssal_world::round::studio`) and the screen
//! (`abyssal_ui::screens::character_editor`) together (ADR 0039).
//! Rules: `docs/specs/character-editor/`.

mod overlay;
mod panel;
mod sheet;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use abyssal_config::Settings;
use abyssal_content::characters::appearance::RagdollAppearance;
use abyssal_content::characters::{AnimationType, CharacterPrefabs, RagdollParams};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::{ContentPackage, PackageOrigin};
use abyssal_editor::character::{Doc, File, Files, View};
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_render::world::{Camera, WorldFrame, WorldScene};
use abyssal_sim::EntityId;
use abyssal_sim::sim::characters::CharacterSnapshot;
use abyssal_sim::sim::characters::anim::MovementInput;
use abyssal_ui::screens::character_editor::{Action, CharacterEditorUi, Facts};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::message_box::MessageBox;
use abyssal_ui::{
    Alignment, InputEvent, Key, Layout, NodeId, StyleRef, Ui, UiDrawList, UiEvent, UiResources,
};
use abyssal_world::round::studio::{Studio, build_studio};
use abyssal_xml::{Document, Element};

use super::stage::{self, End, Stage};
use super::{Controls, Exit, Shout, TICK};
use crate::play::Content;
use crate::play::client::Texts;
use crate::play::flow::Screens;
use crate::view::characters::{CharacterViews, FrameInputs, ViewRect};
use crate::view::scene::SceneBuilder;

/// The background: red, green, blue.
const BACKGROUND: [f32; 4] = [0.2, 0.2, 0.2, 1.0];
/// How far the camera can be from the character.
const ZOOM: [f32; 2] = [0.1, 5.0];
/// After a change the body is made anew once nothing has been changed for so long.
const PAUSE: f32 = 0.35;

/// The modes, as the screen numbers them.
const LIMBS: usize = 2;
const JOINTS: usize = 3;
const ANIMATION: usize = 4;

/// The switches of the Show panel, as the screen numbers them.
const PARAMETERS: usize = 0;
const SHEET: usize = 1;
const COLLIDERS: usize = 2;
const TARGETS: usize = 3;
const SKELETON: usize = 4;
const LIGHTS: usize = 5;
const ARMOUR: usize = 6;

/// The options, as the screen numbers them.
const FREEZE: usize = 0;
const AUTO_FREEZE: usize = 1;
const PAIRS: usize = 2;
const AUTO_MOVE: usize = 3;
const FOLLOW: usize = 4;

/// The switches of the sheet, as the screen numbers them.
const LOCK_ORIGIN: usize = 0;
const LOCK_PLACE: usize = 1;
const LOCK_SIZE: usize = 2;
const ADJUST: usize = 3;
const ONLY_CHOSEN: usize = 4;

/// What a message box asks.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Question {
    /// The name of a copy.
    Copy,
    /// Whether to forget what is not saved of this species.
    Reset,
}

/// The editor.
pub struct CharacterEditor {
    ui: Ui,
    texts: Texts,
    screen: CharacterEditorUi,
    facts: Facts,
    size: (u32, u32),
    root: PathBuf,
    packages: Vec<ContentPackage>,
    items: Arc<MapPrefabs>,
    /// The species of the content, with the values of the files that are being edited.
    characters: Arc<CharacterPrefabs>,
    species: Vec<String>,
    /// The files of the species shown before, for they may have changes.
    kept: HashMap<String, Files>,
    files: Option<Files>,
    room: Studio,
    scene: Arc<WorldScene>,
    views: CharacterViews,
    me: Option<EntityId>,
    kinds: Vec<AnimationType>,
    kind: AnimationType,
    zoom: f32,
    pan: [f32; 2],
    ticks: f32,
    /// How far right of the middle of the window the character is, in pixels: in the middle of what is free.
    aside: f32,
    /// Ticks since the last picture.
    passed: u32,
    controls: Controls,
    bindings: [String; 6],
    /// The selected limbs or joints: their places in the ragdoll file.
    chosen: Vec<usize>,
    /// The ragdoll with the values of the file, and the looks of its limbs.
    body: RagdollParams,
    looks: RagdollAppearance,
    sheet: sheet::Sheet,
    grab: Option<overlay::Grab>,
    panel: Option<panel::Shown>,
    /// The panel shows old values.
    stale: bool,
    /// The time until the body is made anew.
    due: Option<f32>,
    question: Option<(MessageBox, Question, Option<NodeId>)>,
    shout: Option<Shout>,
    /// The folder of the player's own packages.
    mods: Option<PathBuf>,
    /// The manifests of packages that are new or different.
    changed: Vec<PathBuf>,
    /// The species to come back to once the content is read again.
    again: Option<String>,
}

impl std::fmt::Debug for CharacterEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CharacterEditor")
            .field("species", &self.facts.current)
            .field("mode", &self.facts.mode)
            .finish_non_exhaustive()
    }
}

/// A turned point: `p` in the frame of something that is turned by `angle`.
fn turned(p: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    { letters.next() }.map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
}

impl CharacterEditor {
    /// The editor with a species; `None`: people.
    pub fn new(
        content: &Content,
        settings: &Settings,
        size: (u32, u32),
        species: Option<&str>,
    ) -> anyhow::Result<Self> {
        let texts = Texts::new(content, settings);
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language: texts.language().to_owned(),
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let mut ui = Ui::new(resources, size)?;
        if let Some(c) = crate::play::client::system_clipboard() {
            ui.set_clipboard(c);
        }
        let root = content.install_root.clone();
        let resolver = CaseInsensitiveResolver::new();
        let place = resolver
            .resolve(&root.join("Content/AnimEditor.sub"))
            .ok_or_else(|| anyhow::anyhow!("the room of the character editor is missing"))?;
        let room = build_studio(&content.prefabs, &place.path)?;
        let resolve = |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
        let mut builder = SceneBuilder::new(&content.prefabs, &resolve);
        builder.add_world(&room.records);
        let mut scene = builder.finish(1);
        scene.background = BACKGROUND;

        let characters = Arc::clone(&content.characters);
        let mut species_list: Vec<String> = { characters.species.iter() }
            .filter(|s| characters.files_of(&s.identifier).is_some())
            .map(|s| s.identifier.clone())
            .collect();
        species_list.sort_by_key(|s| s.to_lowercase());
        let find = |name: &str| { species_list.iter() }.position(|s| s.eq_ignore_ascii_case(name));
        let first = species
            .and_then(find)
            .or_else(|| find("human"))
            .unwrap_or(0);
        let facts = Facts {
            options: [false, false, false, false, true],
            sheet: [true, false, false, false, false],
            species: species_list.iter().map(|s| capital(s)).collect(),
            current: Some(first),
            zoom: 1.0,
            ..Facts::default()
        };
        let screen = CharacterEditorUi::new(&mut ui, &texts, &facts);
        let controls = &settings.controls;
        let mut editor = Self {
            views: Self::new_views(&root),
            ui,
            texts,
            screen,
            facts,
            size,
            root,
            packages: content.mods.packages.clone(),
            items: Arc::clone(&content.prefabs),
            characters,
            species: species_list,
            kept: HashMap::new(),
            files: None,
            room,
            scene: Arc::new(scene),
            me: None,
            kinds: Vec::new(),
            kind: AnimationType::Walk,
            zoom: 1.0,
            pan: [0.0; 2],
            ticks: 0.0,
            aside: 0.0,
            passed: 0,
            controls: Controls::default(),
            bindings: ["Up", "Down", "Left", "Right", "Run", "Ragdoll"]
                .map(|b| controls.binding(b)),
            chosen: Vec::new(),
            body: RagdollParams::read(&Element::default(), &mut Vec::new()),
            looks: RagdollAppearance::default(),
            sheet: sheet::Sheet::default(),
            grab: None,
            panel: None,
            stale: true,
            due: None,
            question: None,
            shout: None,
            mods: abyssal_config::own_mods_dir(),
            changed: Vec::new(),
            again: None,
        };
        editor.show_species(first);
        anyhow::ensure!(editor.me.is_some(), "no character can be shown");
        Ok(editor)
    }

    fn new_views(root: &std::path::Path) -> CharacterViews {
        let (root, resolver) = (root.to_owned(), CaseInsensitiveResolver::new());
        CharacterViews::new(Box::new(move |raw: &str| {
            resolver.resolve(&root.join(raw)).map(|r| r.path)
        }))
    }

    /// The name of the species that is shown.
    fn name(&self) -> &str {
        let i = self.facts.current.unwrap_or(0);
        self.species.get(i).map_or("", String::as_str)
    }

    /// Reads the files of a species.
    fn read(&self, name: &str) -> anyhow::Result<Files> {
        let species = self.characters.get(name);
        let species = species.ok_or_else(|| anyhow::anyhow!("no species \"{name}\""))?;
        let of = self.characters.files_of(name);
        let of = of.ok_or_else(|| anyhow::anyhow!("the files of \"{name}\" cannot be read"))?;
        let mut animations = Vec::new();
        for (kind, path) in of.animations {
            animations.push((kind.name().to_owned(), Doc::read(&path)?));
        }
        let order = ["Walk", "Run", "SwimSlow", "SwimFast", "Crouch"];
        animations.sort_by_key(|(k, _)| order.iter().position(|o| o == k));
        Ok(Files::new(
            &species.identifier,
            species.params.humanoid,
            Doc::read(&of.character)?,
            Doc::read(&of.ragdoll)?,
            animations,
        ))
    }

    /// The content of a file as the game reads it.
    fn element(&self, doc: &Doc) -> Option<Element> {
        let mut root = Document::parse_bytes(&doc.to_bytes()).ok()?.root;
        if root.is("override") {
            root = root.children.into_iter().next()?;
        }
        let of = |p: &&ContentPackage| p.dir.is_absolute() && doc.path.starts_with(&p.dir);
        let owner = self.packages.iter().find(of);
        if let Some(owner) = owner.filter(|p| p.origin != PackageOrigin::Vanilla) {
            abyssal_content::expand_folders(&mut root, owner, &self.root, &self.packages);
        }
        Some(root)
    }

    /// Shows another species (`01-screen.md` §5.2).
    fn show_species(&mut self, i: usize) {
        let Some(name) = self.species.get(i).cloned() else {
            return;
        };
        let files = match self.kept.remove(&name) {
            Some(files) => Ok(files),
            None => self.read(&name),
        };
        let files = match files {
            Ok(files) => files,
            Err(e) => {
                tracing::error!("{e:#}");
                let text = format!("{}: {}", self.texts.game("Error"), capital(&name));
                return self.notice(&text, false);
            }
        };
        let old = self.name().to_owned();
        if let Some(files) = self.files.replace(files) {
            self.kept.insert(old, files);
        }
        self.facts.current = Some(i);
        self.pan = [0.0; 2];
        self.look_at_files();
        let walks = self.body.can_walk;
        self.kind = if walks {
            AnimationType::Walk
        } else {
            AnimationType::SwimSlow
        };
        self.begin();
        self.zoom = self.fitting_zoom();
    }

    /// After other files or a file with other parts: lists, selection, the character itself.
    fn begin(&mut self) {
        let files = self.files.as_ref();
        self.kinds = { files.iter().flat_map(|f| &f.animations) }
            .filter_map(|(k, _)| AnimationType::parse_name(k))
            .filter(|k| self.body.can_walk || k.is_swimming())
            .collect();
        if !self.kinds.contains(&self.kind) {
            self.kind = self
                .kinds
                .first()
                .copied()
                .unwrap_or(AnimationType::SwimSlow);
        }
        self.facts.pairs = files.is_some_and(|f| f.humanoid);
        self.facts.options[PAIRS] &= self.facts.pairs;
        self.chosen.clear();
        self.grab = None;
        self.stale = true;
        self.rebuild(true);
        self.rebuild_screen();
    }

    /// The list of animations is another one, so the screen is built again.
    fn rebuild_screen(&mut self) {
        self.facts.animations = self.kinds.iter().map(|k| k.name().to_owned()).collect();
        self.facts.animation = self.kinds.iter().position(|k| *k == self.kind);
        if let Some(old) = self.panel.take() {
            old.close(&mut self.ui);
        }
        let new = CharacterEditorUi::new(&mut self.ui, &self.texts, &self.facts);
        std::mem::replace(&mut self.screen, new).close(&mut self.ui);
    }

    /// Takes the values of all files over into the content, and what is drawn of them.
    fn look_at_files(&mut self) {
        let Some(files) = &self.files else { return };
        let name = files.species.clone();
        let character = self.element(files.doc(File::Character));
        let ragdoll = self.element(files.doc(File::Ragdoll));
        let animations: Vec<(AnimationType, Element)> = { files.animations.iter() }
            .filter_map(|(k, doc)| Some((AnimationType::parse_name(k)?, self.element(doc)?)))
            .collect();
        let all = Arc::make_mut(&mut self.characters);
        let mut errors = Vec::new();
        if let Some(root) = &character {
            errors.extend(all.replace_character(&name, root));
        }
        if let Some(root) = &ragdoll {
            errors.extend(all.replace_ragdoll(&name, root));
        }
        for (kind, root) in &animations {
            errors.extend(all.replace_animation(&name, *kind, root));
        }
        for e in errors {
            tracing::warn!("{name}: {e}");
        }
        let Some(species) = self.characters.get(&name) else {
            return;
        };
        if let Some(body) = self.characters.scaled_ragdoll(&name) {
            let texture = species.variant.as_ref().and_then(|v| v.texture.as_deref());
            self.looks = RagdollAppearance::read(&species.element, &body, texture);
            self.body = body;
        }
        self.sheet = sheet::Sheet::default();
        self.views = Self::new_views(&self.root);
    }

    /// Makes the character anew from the values of its files (`05-files.md` §6.2). `start`: where characters begin.
    fn rebuild(&mut self, start: bool) {
        self.due = None;
        let name = self.name().to_owned();
        let old = self.snapshot().map(|c| c.collider.position);
        if let Some(id) = self.me.take() {
            self.room.sim.remove_character(id);
        }
        let swims = self.kind.is_swimming();
        let begin = if swims {
            self.room.water()
        } else {
            self.room.start
        };
        let place = match old.filter(|_| !start) {
            Some(old) if swims => old,
            Some(old) => [old[0], begin[1]],
            None => begin,
        };
        let sim = &mut self.room.sim;
        sim.forget_ragdolls();
        match sim.spawn_creature(&self.characters, &name, place, "editor") {
            Ok(id) => {
                sim.study_character(id);
                sim.set_controlled(Some(id));
                sim.show_movement(id, self.kind);
                self.me = Some(id);
            }
            Err(e) => {
                tracing::error!("{name}: {e}");
                let text = format!("{}: {}", self.texts.game("Error"), capital(&name));
                self.notice(&text, false);
            }
        }
    }

    /// The character as it is now.
    fn snapshot(&self) -> Option<CharacterSnapshot> {
        let id = self.me?;
        let all = self.room.sim.snapshot().characters;
        all.into_iter().find(|c| c.id == id)
    }

    /// A zoom that shows the whole body.
    fn fitting_zoom(&self) -> f32 {
        let Some(c) = self.snapshot() else { return 1.0 };
        let reach = { c.limbs.iter() }
            .map(|l| {
                let p = l.body.position;
                let q = c.collider.position;
                (p[0] - q[0]).hypot(p[1] - q[1])
            })
            .fold(60.0_f32, f32::max);
        (self.size.1 as f32 * 0.22 / reach).clamp(0.15, 1.6)
    }

    /// What is drawn between two ticks: the part of the way from the last one.
    fn alpha(&self) -> f32 {
        if self.frozen() {
            1.0
        } else {
            self.ticks / TICK
        }
    }

    /// Nothing moves: the player wants it so, or drags something.
    fn frozen(&self) -> bool {
        let o = &self.facts.options;
        o[FREEZE] || (self.grab.is_some() && (o[AUTO_FREEZE] || self.due.is_some()))
    }

    fn camera(&self, c: Option<&CharacterSnapshot>) -> Camera {
        let place = c.map_or(self.room.start, |c| {
            overlay::drawn(&c.collider, self.alpha()).0
        });
        Camera {
            position: [
                place[0] + self.pan[0] - self.aside / self.zoom,
                place[1] + self.pan[1],
            ],
            zoom: self.zoom,
            rotation: 0.0,
        }
    }

    /// The width of the parameters at the right.
    fn panel_width(&self) -> i32 {
        ((self.size.0 as f32 * 0.25) as i32).max(400)
    }

    /// What the panel is about.
    fn view(&self) -> Option<View> {
        Some(match self.facts.mode? {
            0 => View::Character,
            1 => View::Ragdoll,
            LIMBS => View::Limbs,
            JOINTS => View::Joints,
            _ => {
                let files = self.files.as_ref()?;
                let name = self.kind.name();
                View::Animation(files.animations.iter().position(|(k, _)| k == name)?)
            }
        })
    }

    /// Another mode (`01-screen.md` §7).
    fn set_mode(&mut self, mode: Option<usize>) {
        self.facts.mode = mode;
        self.chosen.clear();
        self.grab = None;
        self.stale = true;
        let show = &mut self.facts.show;
        show[PARAMETERS] = mode.is_some();
        match mode {
            Some(LIMBS) => show[SHEET] = true,
            Some(JOINTS) => {
                show[TARGETS] = false;
                show[SHEET] = true;
            }
            Some(ANIMATION) => show[SHEET] = false,
            _ => {}
        }
    }

    /// Another animation (`03-animation-editing.md` §1.1).
    fn set_kind(&mut self, kind: AnimationType) {
        if kind == self.kind || !self.kinds.contains(&kind) {
            return;
        }
        let was = self.kind.is_swimming();
        self.kind = kind;
        self.facts.animation = self.kinds.iter().position(|k| *k == kind);
        self.stale = true;
        let Some(id) = self.me else { return };
        self.room.sim.show_movement(id, kind);
        if was != kind.is_swimming() {
            // Swimmers are above the floor, for they would lie on it.
            let to = if was {
                self.room.start
            } else {
                self.room.water()
            };
            self.room.sim.teleport_character(id, to);
        }
    }

    /// The values of a file are other ones now: the animation has them at once, the body in a moment.
    fn edited(&mut self, file: File) {
        self.stale = true;
        self.look_at_files();
        if let File::Animation(i) = file {
            let kind = { self.files.as_ref() }
                .and_then(|f| AnimationType::parse_name(&f.animations.get(i)?.0));
            let params = kind.and_then(|k| self.characters.animation(self.name(), k).cloned());
            if let (Some(id), Some(params)) = (self.me, params) {
                self.room.sim.set_animation(id, params);
            }
        } else {
            self.due = Some(PAUSE);
        }
    }

    /// Shows a text for a while; `good`: it is no complaint.
    fn notice(&mut self, text: &str, good: bool) {
        self.ui.push_sound(abyssal_ui::UiSound::UiMessage);
        let left = (text.chars().count() as f32 / 5.0).clamp(3.0, 10.0);
        self.shout = Some(Shout {
            text: text.to_owned(),
            good,
            left,
        });
    }

    fn ask(&mut self, what: Question, header: &str, body: &str, field: Option<&str>) {
        if let Some((old, ..)) = self.question.take() {
            old.close(&mut self.ui);
        }
        let buttons = [self.texts.game("Ok"), self.texts.game("Cancel")];
        let Some(value) = field else {
            let mb = MessageBox::build(&mut self.ui, header, body, &buttons, None);
            self.question = Some((mb, what, None));
            return;
        };
        let s = self.ui.scale().scale;
        let least = [(460.0 * s).max(360.0) as i32, (230.0 * s).max(200.0) as i32];
        let (mb, content) =
            MessageBox::build_custom(&mut self.ui, header, &buttons, [0.25, 0.2], least);
        let line = self.ui.style_height("GUITextBox").unwrap_or(30);
        let at = Layout::abs(self.ui.rect(content).w, line);
        let side = Alignment::CENTER_LEFT;
        let label = self
            .ui
            .text(Some(content), at, body, side, StyleRef::Default);
        self.ui.set_auto_scale(label, true, false);
        let id = self
            .ui
            .text_box(Some(content), at, value, side, StyleRef::Default);
        self.ui.set_text_box_max_len(id, Some(40));
        self.ui.focus_text_box(id);
        self.question = Some((mb, what, Some(id)));
    }

    fn answer(&mut self, events: &[UiEvent]) {
        let clicked = { self.question.as_ref() }.and_then(|(mb, ..)| mb.clicked(events));
        let Some(button) = clicked else { return };
        let Some((mb, what, field)) = self.question.take() else {
            return;
        };
        let text = field
            .map(|id| self.ui.text_box_text(id))
            .unwrap_or_default();
        mb.close(&mut self.ui);
        match what {
            _ if button != 0 => {}
            Question::Copy => self.copy(text.trim()),
            Question::Reset => self.reset(),
        }
    }

    /// Reads the files again (`05-files.md` §6.1).
    fn reset(&mut self) {
        let name = self.name().to_owned();
        match self.read(&name) {
            Ok(files) => {
                self.files = Some(files);
                self.look_at_files();
                self.begin();
            }
            Err(e) => {
                tracing::error!("{e:#}");
                self.notice(&format!("{}: {name}", self.texts.game("Error")), false);
            }
        }
    }

    /// Whether the files may be written: only those in the player's own folder.
    fn is_own(&self) -> bool {
        let files = self.files.as_ref();
        let Some((own, files)) = self.mods.as_ref().zip(files) else {
            return false;
        };
        let animations = files.animations.iter().map(|(_, d)| d);
        [&files.character, &files.ragdoll]
            .into_iter()
            .chain(animations)
            .all(|d| d.path.starts_with(own) || !d.changed)
            && files.character.path.starts_with(own)
    }

    /// Writes everything (`05-files.md` §3).
    fn save(&mut self) {
        if !self.is_own() {
            // What belongs to the game or to somebody else stays as it is; a copy can be changed.
            let text = self
                .texts
                .game("charactereditor.cannoteditvanillacharacters");
            return self.notice(&text, false);
        }
        let Some(files) = &mut self.files else { return };
        match files.save() {
            Ok(_) => {
                let path = files.character.path.display().to_string();
                // `<package>/Characters/<name>/<name>.xml`
                let manifest = files.character.path.ancestors().nth(3);
                let manifest = manifest.map(|p| p.join("filelist.xml"));
                let changed = manifest.filter(|m| !self.changed.contains(m));
                self.changed.extend(changed);
                let text = self.texts.game("charactereditor.charactersavedto");
                self.notice(&text.replace("[path]", &path), true);
            }
            Err(e) => {
                tracing::error!("{e}");
                self.notice(&e.to_string(), false);
            }
        }
    }

    /// Copies the character into a package of its own and comes back to it (`06-wizard.md`).
    fn copy(&mut self, name: &str) {
        let (Some(mods), Some(files)) = (self.mods.clone(), &mut self.files) else {
            return;
        };
        let wanted = capital(&name.replace(char::is_whitespace, ""));
        let taken = |s: &String| s.eq_ignore_ascii_case(&wanted);
        if wanted.is_empty() || self.species.iter().any(taken) {
            let text = self.texts.game("charactereditor.contentpackagenameinuse");
            return self.notice(&text, false);
        }
        let owner = { self.packages.iter() }
            .filter(|p| p.origin != PackageOrigin::Vanilla && p.dir.is_absolute())
            .find(|p| files.character.path.starts_with(&p.dir))
            .map(|p| p.name.clone());
        match files.copy_to(&mods, &wanted, owner.as_deref()) {
            Ok(manifest) => {
                self.changed.push(manifest);
                self.again = Some(wanted);
            }
            Err(e) => {
                tracing::error!("{e}");
                self.notice(&e.to_string(), false);
            }
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Show(PARAMETERS, on) if on && self.facts.mode.is_none() => {
                self.set_mode(Some(0));
            }
            Action::Show(i, on) => {
                self.facts.show[i] = on;
                self.stale = true;
            }
            Action::Mode(mode) => self.set_mode(mode),
            Action::Option(i, on) => self.facts.options[i] = on,
            Action::Sheet(i, on) => {
                self.facts.sheet[i] = on;
                if i == ADJUST {
                    self.facts.show[COLLIDERS] = on;
                }
            }
            Action::Zoom(zoom) => self.facts.zoom = zoom,
            Action::Species(i) => self.show_species(i),
            Action::Step(by) => {
                let count = self.species.len() as i32;
                let now = self.facts.current.map_or(-1, |i| i as i32);
                self.show_species((now + by).rem_euclid(count.max(1)) as usize);
            }
            Action::Animation(i) => {
                if let Some(&kind) = self.kinds.get(i) {
                    self.set_kind(kind);
                }
            }
            Action::ReloadTextures => {
                self.look_at_files();
                self.rebuild(false);
            }
            Action::Recreate => self.rebuild(true),
            Action::SaveAll => self.save(),
            Action::Reset => {
                let changed = self.files.as_ref().is_some_and(Files::is_changed);
                if changed {
                    let header = self.texts.game("charactereditor.resetbutton");
                    let body = capital(self.name());
                    self.ask(Question::Reset, &header, &body, None);
                } else {
                    self.reset();
                }
            }
            Action::Copy => {
                let header = self.texts.game("charactereditor.copycharacter");
                let label = self.texts.game("Name");
                let name = format!("{}Copy", capital(self.name()));
                self.ask(Question::Copy, &header, &label, Some(&name));
            }
            Action::Delete => self.delete(),
            Action::Duplicate => self.duplicate(),
        }
    }

    /// Deletes the selected limbs or joints (`02-ragdoll-editing.md` §9.3).
    fn delete(&mut self) {
        let Some(files) = &mut self.files else { return };
        if self.facts.mode == Some(LIMBS) && files.humanoid {
            let text = self
                .texts
                .game("charactereditor.humanoidlimbdeletiondisabled");
            return self.notice(&text, false);
        }
        let mut chosen = std::mem::take(&mut self.chosen);
        // The last first: the places before it stay as they are.
        chosen.sort_unstable();
        let mut some = false;
        for place in chosen.into_iter().rev() {
            some |= files.delete(place);
        }
        if some {
            self.look_at_files();
            self.rebuild(false);
        }
        self.stale = true;
    }

    fn duplicate(&mut self) {
        let first = self.chosen.first().copied();
        let Some((files, place)) = self.files.as_mut().zip(first) else {
            return;
        };
        if self.facts.mode == Some(LIMBS)
            && let Some(new) = files.duplicate(place)
        {
            self.chosen = vec![new];
            self.look_at_files();
            self.rebuild(false);
            self.stale = true;
        }
    }

    /// Takes a change back or does it again.
    fn step_back(&mut self, back: bool) {
        let Some(files) = &mut self.files else { return };
        let done = if back { files.undo() } else { files.redo() };
        if done {
            let kinds = ["limb", "joint"].map(|k| files.places(k));
            self.chosen.retain(|p| kinds.iter().any(|k| k.contains(p)));
            self.look_at_files();
            self.rebuild(false);
            self.stale = true;
        }
    }

    /// The keys (`01-screen.md` §10).
    fn keys(&mut self) {
        let c = &self.controls;
        for (i, key) in ["F1", "F5"].into_iter().enumerate() {
            if c.hit(&Key::Other(key.to_owned())) {
                let on = !self.facts.show[PARAMETERS];
                return match i {
                    0 => self.act(Action::Show(PARAMETERS, on)),
                    _ => self.rebuild(true),
                };
            }
        }
        if self.ui.keyboard_focus().is_some() {
            return;
        }
        let ctrl = c.modifiers.ctrl;
        if ctrl {
            let (undo, redo) = (
                c.letter("Z") && !c.modifiers.shift,
                c.letter("R") || c.letter("Y"),
            );
            if undo || redo || (c.letter("Z") && c.modifiers.shift) {
                self.step_back(undo);
            } else if c.letter("S") {
                self.save();
            }
            return self.nudge(true);
        }
        let mode = (0..5).find(|i| c.letter(&(i + 1).to_string()));
        if let Some(mode) = mode {
            return self.set_mode(Some(mode).filter(|m| self.facts.mode != Some(*m)));
        }
        let shows = [
            ("T", SHEET),
            ("C", COLLIDERS),
            ("I", TARGETS),
            ("N", SKELETON),
            ("L", LIGHTS),
            ("M", ARMOUR),
        ];
        if let Some((_, i)) = shows.into_iter().find(|(k, _)| c.letter(k)) {
            let on = !self.facts.show[i];
            return self.act(Action::Show(i, on));
        }
        let (run, medium) = (
            c.letter(&self.bindings[4]) || self.run_pressed(),
            c.letter("E"),
        );
        if run || medium {
            use AnimationType as A;
            let kind = match (self.kind, medium) {
                (A::SwimSlow | A::SwimFast, true) => A::Walk,
                (_, true) => A::SwimSlow,
                (A::SwimSlow, _) => A::SwimFast,
                (A::SwimFast, _) => A::SwimSlow,
                (A::Run, _) => A::Walk,
                _ => A::Run,
            };
            return self.set_kind(kind);
        }
        if c.hit(&Key::Delete) && !self.chosen.is_empty() {
            return self.delete();
        }
        self.nudge(false);
    }

    /// The key for running is one that writes nothing: it went down in this frame.
    fn run_pressed(&self) -> bool {
        let c = &self.controls;
        let written =
            |k: &Key| matches!(k, Key::Other(k) if k == "Shift" || *k == self.bindings[4]);
        c.holds(&self.bindings[4]) && c.keys.iter().any(written)
    }

    /// The arrow keys move or stretch the part of the texture that the selected limbs show (`02` §4.5).
    fn nudge(&mut self, stretch: bool) {
        let c = &self.controls;
        let is = |key: Key| f32::from(u8::from(c.hit(&key)));
        let by = [is(Key::Right) - is(Key::Left), is(Key::Down) - is(Key::Up)];
        if by == [0.0; 2] || self.facts.mode != Some(LIMBS) {
            return;
        }
        let locked = self.facts.sheet[if stretch { LOCK_SIZE } else { LOCK_PLACE }];
        if locked {
            return;
        }
        for (n, place) in self.chosen.clone().into_iter().enumerate() {
            let Some(mut r) = self.source_of(place) else {
                continue;
            };
            let i = if stretch { 2 } else { 0 };
            r[i] += by[0];
            r[i + 1] += by[1];
            self.set_source(place, r, n == 0);
        }
        self.edited(File::Ragdoll);
    }

    /// Lets the character live.
    fn tick(&mut self, dt: f32) {
        let input = &self.controls;
        let free = self.ui.keyboard_focus().is_none() && !input.modifiers.ctrl;
        let is = |i: usize| free && input.holds(&self.bindings[i]);
        let frozen = self.frozen();
        if frozen {
            let by = 300.0 * dt / self.zoom * if input.modifiers.shift { 4.0 } else { 1.0 };
            let way = |a: usize, b: usize| f32::from(u8::from(is(a))) - f32::from(u8::from(is(b)));
            self.pan[0] += way(3, 2) * by;
            self.pan[1] += way(0, 1) * by;
            return;
        }
        let auto = self.facts.options[AUTO_MOVE];
        let movement = MovementInput {
            up: !auto && is(0),
            down: !auto && is(1),
            left: !auto && is(2),
            right: auto || is(3),
            ragdoll: is(5),
            ..MovementInput::default()
        };
        let cursor = { input.cursor }
            .filter(|_| self.facts.options[FOLLOW])
            .map(|p| {
                self.camera(self.snapshot().as_ref())
                    .screen_to_world(p, self.size)
            });
        let Some(id) = self.me else { return };
        self.ticks += dt.min(0.1);
        while self.ticks >= TICK {
            self.ticks -= TICK;
            self.passed += 1;
            let sim = &mut self.room.sim;
            sim.set_character_input(id, Some(movement));
            sim.set_character_cursor(id, cursor);
            sim.tick();
            sim.take_character_events();
            if self.kind.is_grounded()
                && let Some(at) = sim.character_brief(id).map(|b| b.position)
            {
                let by = self.room.way_back(at[0]);
                if by != 0.0 {
                    self.room.sim.shift_character(id, [by, 0.0]);
                }
            }
        }
    }

    /// The wheel and the middle button (`01-screen.md` §4).
    fn move_camera(&mut self) {
        let c = &self.controls;
        if c.wheel != 0.0 && self.ui.mouse_on().is_none() {
            self.zoom = (self.zoom * 1.12_f32.powf(c.wheel)).clamp(ZOOM[0], ZOOM[1]);
        }
        self.pan = [
            self.pan[0] - c.pan[0] / self.zoom,
            self.pan[1] + c.pan[1] / self.zoom,
        ];
        let far = [0.3 * self.size.0 as f32, 0.38 * self.size.1 as f32].map(|v| v / self.zoom);
        for (p, f) in self.pan.iter_mut().zip(far) {
            *p = p.clamp(-f, f);
        }
    }

    fn update_all(&mut self, dt: f32, blocked: bool) {
        let events = self.ui.update(dt);
        self.answer(&events);
        let busy = blocked || self.question.is_some();
        if !busy {
            for action in self.screen.update(&mut self.ui, &events, dt) {
                self.act(action);
            }
            self.keys();
            self.mouse();
            self.move_camera();
            self.tick(dt);
            if let Some(due) = self.due.filter(|_| self.grab.is_none()) {
                self.due = Some(due - dt);
                if due <= dt {
                    self.rebuild(false);
                }
            }
        }
        if let Some(shout) = self.shout.as_mut().filter(|_| self.question.is_none()) {
            shout.left -= dt;
        }
        self.shout = self.shout.take().filter(|s| s.left > 0.0);
        let left = self.sheet_view().map_or(0.0, |v| v.right());
        let open = self.facts.show[PARAMETERS];
        let covered = if open { self.panel_width() as f32 } else { 0.0 };
        let aside = (left - covered) / 2.0;
        self.aside += (aside - self.aside) * (10.0 * dt).min(1.0);
        self.update_panel(if busy { &[] } else { &events }, dt);
        self.controls.next();
        self.facts.mass = self.body.total_mass();
        let limbs = self.facts.mode == Some(LIMBS);
        let some = !self.chosen.is_empty();
        self.facts.selected = [some && limbs, some && !limbs];
        self.screen
            .set_facts(&mut self.ui, &self.texts, &self.facts);
    }
}

impl Stage for CharacterEditor {
    fn event(&mut self, ev: &InputEvent) {
        self.ui.input(ev);
        self.controls.event(ev);
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
            && self.size != (*w, *h)
        {
            self.size = (*w, *h);
            self.stale = true;
            self.rebuild_screen();
        }
    }

    fn escape(&mut self) -> bool {
        if let Some((mb, ..)) = self.question.take() {
            mb.close(&mut self.ui);
        } else if self.ui.keyboard_focus().is_some() {
            self.ui.release_focus();
        } else if !self.chosen.is_empty() {
            self.chosen.clear();
            self.stale = true;
        } else {
            return false;
        }
        true
    }

    fn update(&mut self, dt: f32, blocked: bool) {
        self.update_all(dt, blocked);
    }

    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }

    fn end(&mut self) -> bool {
        self.again.is_some()
    }

    fn draw(&mut self, list: &mut UiDrawList) {
        self.draw_overlay(list);
        self.ui.draw_layers(list, &mut |_, _, _| {});
        self.ui.draw_tooltip_layer(list);
        let mut words = Vec::new();
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        if let Some(shout) = self.shout.as_ref().filter(|_| self.question.is_none()) {
            let color = if shout.good {
                [0.604, 0.835, 0.639]
            } else {
                [0.957, 0.337, 0.337]
            };
            words.push((
                "LargeFont",
                shout.text.clone(),
                [w / 2.0, h * 0.3],
                color,
                shout.left,
            ));
        } else if self.facts.options[FREEZE] {
            let text = self.texts.game("charactereditor.frozen");
            words.push(("LargeFont", text, [w / 2.0, h * 0.2], [0.6, 0.8, 1.0], 1.0));
        }
        stage::draw_words(&mut self.ui, list, self.size, words);
    }

    fn world(&mut self, aberration: bool) -> WorldFrame {
        let shown: Vec<CharacterSnapshot> = self.snapshot().into_iter().collect();
        let camera = self.camera(shown.first());
        let characters = self.views.frame(
            &self.characters,
            &FrameInputs {
                characters: &shown,
                alpha: self.alpha(),
                skin: &|_| None,
                invisible: &|_| false,
                ticks: std::mem::take(&mut self.passed),
                dt: TICK,
                view: ViewRect::of(&camera, self.size),
                zoom: camera.zoom,
                hull_ambient: &|_| None,
                items: &self.items.items,
                focused: None,
                lights: None,
                holds: &|_, _, _, _| false,
            },
        );
        let mut frame = WorldFrame {
            lighting: self.facts.show[LIGHTS],
            chromatic_aberration: aberration,
            ..WorldFrame::plain(Arc::clone(&self.scene), camera)
        };
        frame.characters = characters;
        frame.characters.textures = self.views.textures().to_vec();
        frame
    }
}

/// Runs the editor until the player leaves it. `species`: the one to begin with.
pub fn run(screens: &mut Screens, species: Option<&str>, closing: &AtomicBool) -> Exit {
    let editor = CharacterEditor::new(&screens.content, &screens.settings, screens.size, species);
    let mut editor = match editor {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("the character editor: {e:#}");
            return Exit::Menu(Vec::new());
        }
    };
    let end = stage::run(screens, &mut editor, closing);
    let changed = std::mem::take(&mut editor.changed);
    match (end, editor.again.take()) {
        (End::Closed, _) => Exit::Closed,
        (End::Left, Some(species)) => Exit::Species(changed, species),
        _ => Exit::Menu(changed),
    }
}

#[cfg(test)]
mod tests;

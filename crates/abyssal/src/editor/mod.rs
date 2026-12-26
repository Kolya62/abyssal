// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine editor in the client: it brings the document
//! (`abyssal_editor`), the screen (`abyssal_ui::screens::sub_editor`) and the
//! picture of the submarine together (ADR 0038).
//! Rules: `docs/specs/sub-editor/01-screen.md`.

pub mod character;
mod entries;
mod files;
mod header;
mod menus;
mod overlay;
mod picture;
mod properties;
mod stage;
mod turning;
mod wiring;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use abyssal_config::Settings;
use abyssal_editor::document::{Document, EntityType, Handle};
use abyssal_editor::history::Label;
use abyssal_editor::session::{Names, Session, Shown};
use abyssal_editor::shapes::Sort;
use abyssal_editor::tool::{Input, Placing, Tool};
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_render::world::{WorldFrame, WorldScene};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::message_box::MessageBox;
use abyssal_ui::screens::sub_editor::form::TextArea;
use abyssal_ui::screens::sub_editor::{Action, Facts, SubEditorUi};
use abyssal_ui::{
    Alignment, InputEvent, Key, Layout, Modifiers, MouseButton, StyleRef, Ui, UiDrawList, UiEvent,
    UiResources,
};

use crate::play::Content;
use crate::play::client::Texts;
use crate::play::flow::Screens;
use crate::view::camera::{CameraInput, GameCamera};
use crate::view::scene::SceneBuilder;
use files::Files;
use menus::Menu;
use stage::{End, Stage};

/// The background the editor has without a picture: red, green, blue.
const BACKGROUND: [u8; 3] = [13, 37, 69];
/// The camera moves in steps of this length.
const TICK: f32 = 1.0 / 60.0;
/// The original lets the editor come this near.
const MAX_ZOOM: f32 = 10.0;
/// How many commands can be undone when the settings say nothing.
const UNDO: usize = 50;
/// The colours of what the mouse is on, and of what it is about to select.
const HOVERED: [u8; 3] = [255, 165, 0];
const INCLUDED: [u8; 3] = [0, 128, 255];

/// How a visit to the editor ends.
#[derive(Debug)]
pub enum Exit {
    /// Back to the main menu; packages with these manifests are new or different.
    Menu(Vec<PathBuf>),
    /// The window closed or the player quit.
    Closed,
    /// A round with the submarine of this file; then back to the editor as it is.
    Test(Box<Editor>, PathBuf),
    /// Packages with these manifests are new or different; then back to this species in the character editor.
    Species(Vec<PathBuf>, String),
}

/// What a message box asks.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Question {
    /// Whether to leave.
    Leave,
    /// Whether to open a submarine that is not the player's.
    Load(PathBuf),
    /// Whether to delete a file.
    Delete(PathBuf),
    /// Whether to save a submarine without a class, under this name and into this package.
    Classless(String, Option<usize>),
    /// Whether to make the points of paths anew.
    Waypoints,
    /// Another name for a layer.
    Rename(String),
    /// The name and the description of an item assembly.
    Assembly,
    /// Whether to write over an item assembly of this name; its new description.
    Replace(String, String),
    /// Nothing: it only tells something. Warnings of these kinds may not be wanted any more.
    Notice(Vec<&'static str>),
}

/// A text over everything for a while.
#[derive(Debug, Clone)]
struct Shout {
    text: String,
    good: bool,
    left: f32,
}

/// The keys and buttons between two frames.
#[derive(Debug, Clone, Default)]
struct Controls {
    held: Vec<String>,
    modifiers: Modifiers,
    primary: bool,
    secondary: bool,
    middle: bool,
    pressed: bool,
    clicked: bool,
    secondary_clicked: bool,
    cursor: Option<[f32; 2]>,
    /// The keys of characters and others pressed since the last frame.
    keys: Vec<Key>,
    wheel: f32,
    pan: [f32; 2],
}

impl Controls {
    fn event(&mut self, ev: &InputEvent) {
        match ev {
            InputEvent::PointerMoved(p) => {
                if let Some(old) = self.cursor.filter(|_| self.middle) {
                    self.pan = [self.pan[0] + p[0] - old[0], self.pan[1] + p[1] - old[1]];
                }
                self.cursor = Some(*p);
            }
            InputEvent::PointerLeft => self.cursor = None,
            InputEvent::Button { button, pressed } => match button {
                MouseButton::Left => {
                    self.pressed |= *pressed;
                    self.clicked |= !*pressed && self.primary;
                    self.primary = *pressed;
                }
                MouseButton::Right => {
                    self.secondary_clicked |= !*pressed && self.secondary;
                    self.secondary = *pressed;
                }
                MouseButton::Middle => self.middle = *pressed,
                _ => {}
            },
            InputEvent::Wheel(lines) => self.wheel += lines,
            InputEvent::Key {
                key,
                pressed,
                repeat,
                code,
            } => {
                if let Some(code) = code {
                    self.held.retain(|k| k != code);
                    if *pressed {
                        self.held.push(code.clone());
                    }
                }
                if *pressed && !*repeat {
                    self.keys.push(key.clone());
                }
            }
            InputEvent::Modifiers(m) => self.modifiers = *m,
            InputEvent::Focused(false) => {
                *self = Self {
                    cursor: self.cursor,
                    ..Self::default()
                };
            }
            _ => {}
        }
    }

    fn holds(&self, code: &str) -> bool {
        self.held.iter().any(|k| k.eq_ignore_ascii_case(code))
    }

    /// Whether a key was pressed, by what it is on the keyboard.
    fn hit(&self, key: &Key) -> bool {
        self.keys.contains(key)
    }

    /// Whether the key of a letter was pressed, whatever the layout writes with it.
    fn letter(&self, code: &str) -> bool {
        let written = |k: &Key| matches!(k, Key::Character(c) if c.eq_ignore_ascii_case(code));
        self.keys.iter().any(written)
            || (!self.keys.is_empty() && self.holds(code) && self.other(code))
    }

    /// Another layout: the last key held is this one, and a character that is no Latin letter was written.
    fn other(&self, code: &str) -> bool {
        self.held
            .last()
            .is_some_and(|k| k.eq_ignore_ascii_case(code))
            && { self.keys.iter() }.any(|k| matches!(k, Key::Character(c) if !c.is_ascii()))
    }

    /// The marks of this frame are used up.
    fn next(&mut self) {
        self.pressed = false;
        self.clicked = false;
        self.secondary_clicked = false;
        self.keys.clear();
        self.wheel = 0.0;
        self.pan = [0.0; 2];
    }
}

/// What the picture was made of.
#[derive(Debug, Clone, PartialEq)]
struct Drawn {
    revision: u64,
    shown: Shown,
    layers: Vec<(String, bool, bool)>,
    hovered: Option<Handle>,
    included: Vec<Handle>,
}

/// The editor.
pub struct Editor {
    ui: Ui,
    texts: Texts,
    screen: SubEditorUi,
    /// What each entry of the entity menu places.
    placing: Vec<Placing>,
    subcategories: Vec<(String, String)>,
    /// The document and what is selected in it.
    pub session: Session,
    tool: Tool,
    camera: GameCamera,
    ticks: f32,
    controls: Controls,
    bindings: [String; 5],
    background: [f32; 4],
    scene: Arc<WorldScene>,
    drawn: Option<Drawn>,
    generation: u64,
    root: PathBuf,
    resolver: CaseInsensitiveResolver,
    signs: Option<Arc<Path>>,
    size: (u32, u32),
    grid: bool,
    /// Where the camera glides to.
    glide: Option<[f32; 2]>,
    question: Option<(MessageBox, Question)>,
    /// The box or the text box in the message box.
    extra: Vec<abyssal_ui::NodeId>,
    shout: Option<Shout>,
    files: Files,
    panel: Option<properties::Shown>,
    turning: turning::Turning,
    /// Wires are being laid.
    wiring: Option<wiring::Wiring>,
    /// The jobs of the content.
    jobs: Vec<String>,
    /// The state of the document that the last autosave has.
    saved: u64,
    /// How long the sign of an autosave is shown yet.
    autosaved: f32,
    /// Where the submarine lies for a test round.
    test: Option<PathBuf>,
    menu: Option<Menu>,
    leave: bool,
    was_blocked: bool,
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Editor")
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl Editor {
    /// The editor with a document; `None`: an empty one.
    pub fn new(
        content: &Content,
        settings: &Settings,
        size: (u32, u32),
        document: Option<Document>,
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
        let prefabs = Arc::clone(&content.prefabs);
        let lookup = |key: &str| texts.game_opt(key);
        let assemblies = entries::assemblies(content);
        let (entries, placing) = entries::entries(&prefabs, &assemblies, &lookup);
        let subcategories = entries::subcategories(&prefabs, &lookup);
        let shown: Vec<_> = { subcategories.iter() }
            .map(|(raw, name)| (raw.clone(), name.clone(), true))
            .collect();
        let files = Files::new(content);
        let addable = files.addable();
        let controls = &settings.controls;
        let key = controls.binding("ToggleInventory");
        let screen = SubEditorUi::new(&mut ui, &texts, entries, &shown, &addable, &key);
        let names: Names = {
            let store = content.texts.store(texts.language());
            let prefabs = Arc::clone(&prefabs);
            Arc::new(move |kind, id| {
                let lookup = |key: &str| store.get(key).map(abyssal_l10n::unescape);
                entries::name_of(kind, id, &prefabs, &lookup)
            })
        };
        let document = document.unwrap_or_else(|| Document::new(""));
        let mut session = Session::new(document, prefabs, names, UNDO);
        session.assemblies = Arc::new(assemblies);
        let mut camera = GameCamera::new([0.0; 2], size);
        camera.max_zoom = MAX_ZOOM;
        let resolver = CaseInsensitiveResolver::new();
        let root = content.install_root.clone();
        let signs = resolver.resolve(&root.join("Content/UI/MainIconsAtlas.png"));
        let mut editor = Self {
            ui,
            texts,
            screen,
            placing,
            subcategories,
            session,
            tool: Tool::default(),
            camera,
            ticks: 0.0,
            controls: Controls::default(),
            bindings: ["Up", "Down", "Left", "Right", "ToggleInventory"]
                .map(|b| controls.binding(b)),
            background: {
                let [r, g, b] = BACKGROUND.map(|c| f32::from(c) / 255.0);
                [r, g, b, 1.0]
            },
            scene: Arc::default(),
            drawn: None,
            generation: 0,
            root,
            resolver,
            signs: signs.map(|s| Arc::from(s.path)),
            size,
            grid: false,
            glide: None,
            question: None,
            extra: Vec::new(),
            shout: None,
            files,
            panel: None,
            turning: turning::Turning::default(),
            wiring: None,
            jobs: { content.crew.jobs.jobs.iter() }
                .map(|j| j.identifier.clone())
                .collect(),
            saved: 0,
            autosaved: 0.0,
            test: None,
            menu: None,
            leave: false,
            was_blocked: false,
        };
        editor.saved = editor.session.revision();
        editor.look_at_all();
        Ok(editor)
    }

    /// Puts the middle of the submarine into the middle of the view, all of it visible.
    fn look_at_all(&mut self) {
        let all = &self.session.shapes().all;
        let ends = |axis: usize| {
            let one = |s: &abyssal_editor::shapes::Shape| {
                let half = [s.rect.w, s.rect.h][axis] as f32 / 2.0;
                [s.position()[axis] - half, s.position()[axis] + half]
            };
            let of = || {
                all.iter()
                    .filter(|s| matches!(s.sort, Sort::Wall | Sort::Hull))
                    .flat_map(one)
            };
            let least = of().fold(f32::INFINITY, f32::min);
            (least, of().fold(f32::NEG_INFINITY, f32::max))
        };
        let ((left, right), (bottom, top)) = (ends(0), ends(1));
        if left >= right || bottom >= top {
            return;
        }
        let fits = (self.size.0 as f32 / (right - left)).min(self.size.1 as f32 / (top - bottom));
        let zoom = (fits * 0.8).min(self.camera.zoom);
        self.camera
            .place([(left + right) / 2.0, (bottom + top) / 2.0], zoom);
    }

    /// The window has another size.
    pub fn resize(&mut self, size: (u32, u32)) {
        self.size = size;
        self.camera.resize(size);
    }

    /// One event of the window.
    pub fn event(&mut self, ev: &InputEvent) {
        if let InputEvent::FileDropped(path) = ev {
            return self.dropped(path);
        }
        self.ui.input(ev);
        self.controls.event(ev);
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
        {
            self.resize((*w, *h));
        }
    }

    /// Escape: closes what is open. Whether there was something.
    pub fn escape(&mut self) -> bool {
        if let Some((mb, _)) = self.question.take() {
            mb.close(&mut self.ui);
        } else if self.wiring.as_mut().is_some_and(wiring::Wiring::drop_wire) {
            // The wire that was being laid is gone, the mode stays.
        } else if self.files.is_open() && self.ui.keyboard_focus().is_none() {
            self.close_dialogs();
        } else if self.ui.context_menu_open() {
            self.ui.close_context_menu();
        } else if self.ui.keyboard_focus().is_some() {
            self.ui.release_focus();
        } else if self.tool.placing().is_some() {
            self.tool.place(None);
            self.screen.menu.set_chosen(None);
        } else {
            return false;
        }
        true
    }

    fn input(&self) -> Input {
        let c = &self.controls;
        let arrows = |held: bool| {
            let is =
                |key: &Key, code: &str| i32::from(if held { c.holds(code) } else { c.hit(key) });
            [
                is(&Key::Right, "Right") - is(&Key::Left, "Left"),
                is(&Key::Up, "Up") - is(&Key::Down, "Down"),
            ]
        };
        let cursor = c.cursor.unwrap_or_default();
        Input {
            at: self.camera.camera.screen_to_world(cursor, self.size),
            held: c.primary,
            pressed: c.pressed,
            clicked: c.clicked,
            secondary: c.secondary_clicked,
            on_gui: self.ui.mouse_on().is_some() || c.cursor.is_none(),
            ctrl: c.modifiers.ctrl,
            shift: c.modifiers.shift,
            alt: c.modifiers.alt,
            space: c.holds("Space"),
            typing: self.ui.keyboard_focus().is_some(),
            delete: c.hit(&Key::Delete),
            copy: ["C", "X", "V"].map(|k| c.letter(k)),
            arrows: arrows(false),
            arrows_held: arrows(true),
            unit: 1.0 / self.camera.camera.zoom.max(0.001),
            gui: self.ui.scale().scale,
        }
    }

    /// One frame. `blocked`: something else has the mouse and the keys.
    pub fn update(&mut self, dt: f32, blocked: bool) {
        let events = self.ui.update(dt);
        self.answer(&events);
        let actions = self.screen.update(&mut self.ui, &events, &self.texts, dt);
        for action in actions {
            self.act(action);
        }
        self.choose(&events);
        self.wiring_events(&events);
        if self.question.is_none() {
            self.update_dialogs(&events, dt);
        }
        // A message waits until the box that would cover it is closed.
        if let Some(shout) = self.shout.as_mut().filter(|_| self.question.is_none()) {
            shout.left -= dt;
        }
        self.shout = self.shout.take().filter(|s| s.left > 0.0);
        self.autosaved -= dt;
        // The pause menu saves too, for who opens it is likely to leave.
        self.autosave(dt, blocked && !self.was_blocked);
        self.was_blocked = blocked;
        if !blocked && self.question.is_none() && !self.files.is_open() {
            let input = self.input();
            self.keys(&input);
            if !self.ui.context_menu_open() {
                self.link(&input);
                if self.wiring.is_some() {
                    self.lay_wires(&input);
                    self.after_input(dt, blocked, &events);
                    return;
                }
                if self.turning.update(&mut self.session, &input) {
                    self.tool.cancel();
                    self.after_input(dt, blocked, &events);
                    return;
                }
                let placed = self.tool.placing();
                self.tool.update(&mut self.session, &input, dt);
                if placed.is_some() && self.tool.placing().is_none() {
                    self.screen.menu.set_chosen(None);
                } else if input.secondary && placed.is_none() && !input.on_gui {
                    self.open_menu(&input);
                }
            }
        }
        self.after_input(dt, blocked, &events);
    }

    /// What follows whatever the mouse did: the panel, the camera, the lists, the picture.
    fn after_input(&mut self, dt: f32, blocked: bool, events: &[UiEvent]) {
        let no_events = self.question.is_some() || self.files.is_open();
        self.update_panel(if no_events { &[] } else { events }, dt);
        self.move_camera(dt, blocked);
        self.controls.next();
        let facts = self.facts();
        self.screen.set_facts(&mut self.ui, &self.texts, &facts);
        self.draw_scene();
    }

    /// The keys that are not the mouse tool's (`01-screen.md`, "Keyboard and mouse").
    fn keys(&mut self, input: &Input) {
        if input.typing {
            return;
        }
        let c = &self.controls;
        for (key, on) in [("1", false), ("2", true)] {
            if input.ctrl && c.letter(key) && self.wiring.is_some() != on {
                return self.set_wiring(on);
            }
        }
        let undo = input.ctrl && !input.shift && c.letter("Z");
        let redo = input.ctrl && (c.letter("Y") || (input.shift && c.letter("Z")));
        let (all, find) = (input.ctrl && c.letter("A"), !input.ctrl && c.letter("F"));
        let save = input.ctrl && c.letter("S") && !self.tool.dragging();
        let (tab, menu) = (c.hit(&Key::Tab), !input.ctrl && c.letter(&self.bindings[4]));
        if undo {
            self.session.undo();
        } else if redo {
            self.session.redo();
        }
        if all && !self.tool.dragging() {
            if self.session.selection.is_empty() {
                self.session.select_all();
            } else {
                self.session.selection.clear();
            }
        }
        if save && input.shift {
            self.quick_save();
        } else if save {
            self.save_dialog();
        }
        if find {
            self.glide = self.middle();
        }
        if tab {
            let filter = self.screen.menu.filter_box();
            self.ui.focus_text_box(filter);
        }
        if menu {
            let open = !self.screen.menu.is_open();
            self.screen.menu.set_open(&mut self.ui, open);
        }
    }

    /// The middle of the selection.
    fn middle(&self) -> Option<[f32; 2]> {
        let shapes = self
            .session
            .selection
            .iter()
            .filter_map(|h| self.session.shapes().get(h));
        let (mut least, mut most) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for s in shapes {
            let (at, half) = (s.position(), [s.rect.w as f32 / 2.0, s.rect.h as f32 / 2.0]);
            for i in 0..2 {
                least[i] = least[i].min(at[i] - half[i]);
                most[i] = most[i].max(at[i] + half[i]);
            }
        }
        (least[0] <= most[0]).then(|| [0, 1].map(|i| (least[i] + most[i]) / 2.0))
    }

    /// The camera follows the keys and the wheel (§11).
    fn move_camera(&mut self, dt: f32, blocked: bool) {
        let c = &self.controls;
        let is = |i: usize| f32::from(u8::from(c.holds(&self.bindings[i])));
        let direction = [is(3) - is(2), is(0) - is(1)];
        let ctrl = c.modifiers.ctrl;
        let may = !blocked && self.ui.keyboard_focus().is_none() && (!ctrl || self.tool.dragging());
        if may && direction != [0.0; 2] || c.pan != [0.0; 2] {
            self.glide = None;
        }
        let mut input = CameraInput {
            direction: if may { direction } else { [0.0; 2] },
            fast: c.modifiers.shift,
            slow: ctrl,
            wheel: c.wheel,
            cursor: c
                .cursor
                .unwrap_or([self.size.0 as f32 / 2.0, self.size.1 as f32 / 2.0]),
            allow_zoom: !blocked && self.ui.mouse_on().is_none(),
            ..CameraInput::default()
        };
        // The point under the mouse stays under it while the middle button is held.
        let pan = if blocked {
            [0.0; 2]
        } else {
            c.pan.map(|v| v / self.camera.zoom)
        };
        self.ticks += dt.min(0.25);
        while self.ticks >= TICK {
            self.ticks -= TICK;
            self.camera.update(&input, TICK);
            input.wheel = 0.0;
            if let Some(to) = self.glide {
                // The middle of what the entity menu leaves free.
                let covered = self.screen.menu.height(&self.ui) as f32 / self.camera.zoom;
                let to = [to[0], to[1] - covered / 2.0];
                let away = [0, 1].map(|i| to[i] - self.camera.position[i]);
                if away.iter().all(|a| a.abs() < 1.0) {
                    self.glide = None;
                } else {
                    for (p, a) in self.camera.position.iter_mut().zip(away) {
                        *p += a / 8.0;
                    }
                }
            }
        }
        if c.wheel != 0.0 && input.wheel != 0.0 {
            // No step has fallen into this frame: the next one gets the wheel.
            self.camera.target_zoom += input.wheel * 0.12 * self.camera.zoom;
        }
        if pan != [0.0; 2] {
            let p = self.camera.position;
            let to = [p[0] - pan[0], p[1] + pan[1]];
            let zoom = self.camera.zoom;
            let wanted = self.camera.target_zoom;
            self.camera.place(to, zoom);
            self.camera.target_zoom = wanted;
        }
        self.camera.frame(self.ticks / TICK);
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

    /// A message box that only tells something.
    pub fn tell(&mut self, body: &str) {
        let header = self.texts.game("Error");
        self.ask(Question::Notice(Vec::new()), &header, body, &["OK"]);
    }

    /// The report of a save, with a way not to see it again (`06-saving.md` §3.1).
    fn warn(&mut self, texts: Vec<String>, kinds: Vec<&'static str>) {
        if let Some((old, _)) = self.question.take() {
            old.close(&mut self.ui);
        }
        let s = self.ui.scale().scale;
        let least = [(650.0 * s) as i32, (560.0 * s) as i32];
        let header = self.texts.game("Warning");
        let buttons = [self.texts.game("OK")];
        let (mb, content) =
            MessageBox::build_custom(&mut self.ui, &header, &buttons, [0.25, 0.0], least);
        let ui = &mut self.ui;
        let r = ui.rect(content);
        let line = ui.style_height("GUITickBox").unwrap_or(30);
        // The list has what the title and the tick box leave.
        let title: i32 = ui
            .children(content)
            .into_iter()
            .map(|c| ui.rect(c).h + 5)
            .sum();
        let at = Layout::abs(r.w, (r.h - title - line - 10).max(line * 3));
        let list = ui.list_box(Some(content), at, StyleRef::Default);
        ui.set_list_selectable(list, false);
        ui.set_list_scroll_always(list, true);
        ui.recompute();
        let inner = ui.list_content(list);
        let wide = ui.rect(inner).w - 8;
        for text in &texts {
            let id = ui.text(
                Some(inner),
                Layout::abs(wide, 0),
                text,
                Alignment::TOP_LEFT,
                StyleRef::Default,
            );
            ui.set_text_options(id, None, true, None);
            let high = ui.fit_text_height(id);
            ui.set_abs_size(id, [wide, high + line / 2]);
        }
        let label = self.texts.game("editor.suppresswarnings");
        let tick = ui.tick_box(
            Some(content),
            Layout::abs(r.w, line),
            &label,
            StyleRef::Default,
        );
        if let Some(label) = ui.tick_box_label(tick) {
            ui.set_auto_scale(label, true, false);
        }
        self.extra = vec![tick];
        self.question = Some((mb, Question::Notice(kinds)));
    }

    /// Asks for the name of an item assembly (`03-properties.md` §9.7).
    fn ask_assembly(&mut self) {
        if let Some((old, _)) = self.question.take() {
            old.close(&mut self.ui);
        }
        let header = self.texts.game("SaveItemAssemblyDialogHeader");
        let buttons = [self.texts.game("SaveSubButton"), self.texts.game("Cancel")];
        let s = self.ui.scale().scale;
        let least = [(480.0 * s).max(400.0) as i32, (420.0 * s).max(360.0) as i32];
        let (mb, content) =
            MessageBox::build_custom(&mut self.ui, &header, &buttons, [0.25, 0.35], least);
        let line = self.ui.style_height("GUITextBox").unwrap_or(30);
        let wide = self.ui.rect(content).w;
        let label = self.texts.game("SaveItemAssemblyDialogName");
        let ui = &mut self.ui;
        let at = Layout::abs(wide, line);
        let id = ui.text(
            Some(content),
            at,
            &label,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_auto_scale(id, true, false);
        let name = ui.text_box(
            Some(content),
            at,
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        // The description has what the title and the name leave.
        let used: i32 = ui
            .children(content)
            .into_iter()
            .map(|c| ui.rect(c).h + 5)
            .sum();
        let left = (ui.rect(content).h - used).max(line * 2);
        let about = TextArea::new(ui, content, Layout::abs(wide, left), "", 500);
        ui.focus_text_box(name);
        self.extra = vec![name, about.field];
        self.question = Some((mb, Question::Assembly));
    }

    /// Asks for another name of a layer (`01-screen.md` §7.3).
    fn rename(&mut self, name: String) {
        if let Some((old, _)) = self.question.take() {
            old.close(&mut self.ui);
        }
        let header = self.texts.game("editor.layer.renamelayer");
        let buttons = [self.texts.game("Ok"), self.texts.game("Cancel")];
        let (mb, content) =
            MessageBox::build_custom(&mut self.ui, &header, &buttons, [0.2, 0.175], [300, 175]);
        let line = self.ui.style_height("GUITextBox").unwrap_or(30);
        let wide = self.ui.rect(content).w;
        let at = Layout::abs(wide, line);
        let id = self.ui.text_box(
            Some(content),
            at,
            &name,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        self.ui.focus_text_box(id);
        self.extra = vec![id];
        self.question = Some((mb, Question::Rename(name)));
    }

    fn ask(&mut self, what: Question, header: &str, body: &str, buttons: &[&str]) {
        let buttons: Vec<String> = buttons.iter().map(|b| self.texts.game(b)).collect();
        if let Some((old, _)) = self.question.take() {
            old.close(&mut self.ui);
        }
        let mb = MessageBox::build(&mut self.ui, header, body, &buttons, None);
        self.question = Some((mb, what));
    }

    /// The answer to a message box.
    fn answer(&mut self, events: &[UiEvent]) {
        let Some(button) = self
            .question
            .as_ref()
            .and_then(|(mb, _)| mb.clicked(events))
        else {
            return;
        };
        let Some((mb, what)) = self.question.take() else {
            return;
        };
        let extra = std::mem::take(&mut self.extra);
        let ticked = extra.first().is_some_and(|id| self.ui.ticked(*id));
        let texts: Vec<String> = extra.iter().map(|id| self.ui.text_box_text(*id)).collect();
        let text = texts.first().cloned().unwrap_or_default();
        mb.close(&mut self.ui);
        match what {
            Question::Notice(kinds) if ticked => self.files.suppressed.extend(kinds),
            _ if button != 0 => {}
            Question::Leave => self.leave = true,
            Question::Waypoints => self.make_waypoints(),
            Question::Load(path) => self.load(&path),
            Question::Delete(path) => self.delete_file(&path),
            Question::Classless(name, target) => self.begin_save(&name, target, true),
            Question::Rename(old) => self.rename_layer(&old, text.trim()),
            Question::Assembly => {
                let about = texts.get(1).cloned().unwrap_or_default();
                self.save_assembly(text.trim(), &about, false);
            }
            Question::Replace(name, about) => self.save_assembly(&name, &about, true),
            Question::Notice(_) => {}
        }
    }

    /// Makes the points of paths (`04-hulls-gaps-waypoints.md` §8.1).
    fn make_waypoints(&mut self) {
        self.session.shown.waypoints = true;
        match self.session.generate_waypoints() {
            Ok(count) => {
                tracing::info!("{count} waypoints");
                let text = self.texts.game("waypointsgeneratedsuccesfully");
                self.notice(&text, true);
            }
            Err(e) => {
                tracing::error!("{e}");
                let text = self.texts.game("NoHullsWarning");
                self.notice(&text, false);
            }
        }
    }

    /// Gives a layer another name; without one it is gone (`01-screen.md` §7.3).
    fn rename_layer(&mut self, old: &str, new: &str) {
        let all = self.session.of_layer(old);
        let kept = self.session.layers.get(old).cloned();
        self.session.set_layer(&all, new);
        self.session.layers.remove(old);
        if let Some(kept) = kept.filter(|_| !new.is_empty()) {
            self.session.layers.add(new, kept.visible, kept.grouped);
        }
        self.session.active_layer = None;
    }

    /// Does what the player chose on the screen.
    fn act(&mut self, action: Action) {
        match action {
            Action::Leave => {
                let body = self.texts.game("PauseMenuQuitVerificationEditor");
                self.ask(Question::Leave, "", &body, &["Yes", "Cancel"]);
            }
            Action::Place(entry) => {
                let Some(what) = self.placing.get(entry).copied() else {
                    return;
                };
                self.screen.note_used(&mut self.ui, entry);
                self.screen.menu.set_chosen(Some(entry));
                let shown = &mut self.session.shown;
                match what {
                    Placing::Hull => shown.hulls = true,
                    Placing::Gap => shown.gaps = true,
                    Placing::WayPoint => shown.waypoints = true,
                    Placing::SpawnPoint => shown.spawnpoints = true,
                    _ => {}
                }
                self.tool.place(Some(what));
                if self.ui.keyboard_focus().is_some() {
                    self.ui.release_focus();
                }
            }
            Action::Show(i, on) => {
                let s = &mut self.session.shown;
                let switches = [
                    &mut s.lighting,
                    &mut s.walls,
                    &mut s.structures,
                    &mut s.items,
                    &mut s.wires,
                    &mut s.waypoints,
                    &mut s.spawnpoints,
                    &mut s.links,
                    &mut s.hulls,
                    &mut s.gaps,
                ];
                if let Some(switch) = switches.into_iter().nth(i) {
                    *switch = on;
                }
            }
            Action::ShowSubcategory(name, on) => {
                if on {
                    self.session.shown.hidden.remove(&name);
                } else {
                    self.session.shown.hidden.insert(name);
                }
            }
            Action::Open => self.open_dialog(),
            Action::Save => self.save_dialog(),
            Action::Test => {
                let wrong = self.untestable();
                if !wrong.is_empty() {
                    return self.tell(&wrong.join("\n\n"));
                }
                match self.snapshot() {
                    Ok(path) => self.test = Some(path),
                    Err(e) => self.tell(&e.to_string()),
                }
            }
            Action::RenameLayer(name) => self.rename(name),
            Action::SaveAssembly => self.ask_assembly(),
            Action::AddSubmarine(i) => {
                let center = self.camera.position;
                self.add_submarine(i, center);
            }
            Action::Tools { rotate, scale } => self.turning.set(rotate, scale),
            Action::Wiring(on) => self.set_wiring(on),
            Action::Waypoints => {
                let some = self
                    .session
                    .shapes()
                    .all
                    .iter()
                    .any(|s| s.kind == EntityType::WayPoint);
                if some {
                    let body = self.texts.game("generatewaypointsverification");
                    self.ask(Question::Waypoints, "", &body, &["Ok", "Cancel"]);
                } else {
                    self.make_waypoints();
                }
            }
            Action::Jump(commands) => self.session.jump(commands),
            Action::Snap => self.session.snap(),
            Action::NewLayer => self.new_layer(&[]),
            Action::DeleteLayer(name) => {
                let all = self.session.of_layer(&name);
                self.session.set_layer(&all, "");
                self.session.layers.remove(&name);
                self.session.active_layer = None;
            }
            Action::SelectLayer(name) => {
                for handle in self.session.of_layer(&name) {
                    self.session.selection.add(handle);
                }
            }
            Action::UseLayer(name) => self.session.active_layer = name,
            Action::ShowLayer(name, on) => {
                if let Some(layer) = self.session.layers.get_mut(&name) {
                    layer.visible = on;
                }
                if !on && self.session.active_layer.as_ref() == Some(&name) {
                    self.session.active_layer = None;
                }
            }
            Action::GroupLayer(name, on) => {
                if let Some(layer) = self.session.layers.get_mut(&name) {
                    layer.grouped = on;
                }
            }
        }
    }

    fn new_layer(&mut self, some: &[Handle]) {
        let name = self
            .session
            .layers
            .free_name(&self.texts.game("editor.layer.newlayer"));
        self.session.set_layer(some, &name);
    }

    /// The words of a command (`02-entity-editing.md` §11.2).
    fn label(&self, label: &Label) -> String {
        let mut text = self.texts.game(label.key);
        for (name, value) in &label.args {
            text = text.replace(&format!("[{name}]"), value);
        }
        text
    }

    /// What the panels show.
    fn facts(&self) -> Facts {
        let session = &self.session;
        let shapes = &session.shapes().all;
        let count = |sorts: &[Sort]| shapes.iter().filter(|s| sorts.contains(&s.sort)).count();
        let walls = count(&[Sort::Wall]);
        let volume = |s: &&abyssal_editor::shapes::Shape| s.rect.w as f32 * s.rect.h as f32;
        let hulls = || shapes.iter().filter(|s| s.sort == Sort::Hull);
        let chosen = || hulls().filter(|s| session.selection.contains(s.handle));
        let (steps, done) = session.history().steps();
        let s = &session.shown;
        let [lights, shadows] = session.shapes().lights();
        Facts {
            name: session
                .document()
                .header()
                .attr("name")
                .unwrap_or_default()
                .to_owned(),
            counts: [
                count(&[Sort::Item, Sort::Wire]),
                walls + count(&[Sort::Structure, Sort::LinkedSubmarine]),
                walls,
                lights,
                shadows,
            ],
            shown: [
                s.lighting,
                s.walls,
                s.structures,
                s.items,
                s.wires,
                s.waypoints,
                s.spawnpoints,
                s.links,
                s.hulls,
                s.gaps,
            ],
            subcategories: { self.subcategories.iter() }
                .map(|(raw, name)| (raw.clone(), name.clone(), !s.hidden.contains(raw)))
                .collect(),
            layers: self.layers(),
            layer: session.active_layer.clone(),
            history: (steps.iter().map(|s| self.label(&s.label)).collect(), done),
            selected: !session.selection.is_empty(),
            volumes: { chosen().next() }.map(|_| {
                [
                    hulls().map(|s| volume(&s)).sum(),
                    chosen().map(|s| volume(&s)).sum(),
                ]
            }),
            wiring: self.wiring.is_some(),
        }
    }

    fn layers(&self) -> Vec<(String, bool, bool)> {
        let all = self.session.layers.all().iter();
        all.map(|l| (l.name.clone(), l.visible, l.grouped))
            .collect()
    }

    /// Makes the picture of the submarine anew when something in it is different.
    fn draw_scene(&mut self) {
        let now = Drawn {
            revision: self.session.revision(),
            shown: self.session.shown.clone(),
            layers: self.layers(),
            hovered: self
                .tool
                .hovered()
                .filter(|h| !self.session.selection.contains(*h)),
            included: self.tool.included().to_vec(),
        };
        if self.drawn.as_ref() == Some(&now) {
            return;
        }
        let started = Instant::now();
        let world = self.session.picture(&|h| {
            if now.included.contains(&h) {
                Some(INCLUDED)
            } else {
                (now.hovered == Some(h)).then_some(HOVERED)
            }
        });
        self.generation += 1;
        let resolve = |raw: &str| self.resolver.resolve(&self.root.join(raw)).map(|r| r.path);
        let prefabs = Arc::clone(self.session.prefabs());
        let mut builder = SceneBuilder::new(&prefabs, &resolve);
        builder.add_world(&world);
        let mut scene = builder.finish(self.generation);
        scene.background = self.background;
        // The rooms are drawn as rooms, not as air and water.
        tracing::debug!(
            "the picture took {:.1} ms",
            started.elapsed().as_secs_f32() * 1e3
        );
        self.scene = Arc::new(scene);
        self.drawn = Some(now);
    }

    /// Draws the world's part.
    pub fn world(&self, aberration: bool) -> WorldFrame {
        WorldFrame {
            lighting: self.session.shown.lighting,
            chromatic_aberration: aberration,
            ..WorldFrame::plain(Arc::clone(&self.scene), self.camera.camera)
        }
    }

    /// Draws everything over the picture of the submarine.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        let input = self.input();
        let mut paint = overlay::Paint {
            list,
            camera: self.camera.camera,
            size: self.size,
            signs: self.signs.clone(),
        };
        overlay::draw(&mut paint, &self.session, &self.tool, &input, self.grid);
        self.turning.draw(&mut paint, &self.session, &input);
        if let Some(wiring) = &self.wiring {
            wiring.draw(&mut paint, &self.session, &input);
        }
        let screen = &self.screen;
        let (files, wiring, session) = (&self.files, &self.wiring, &self.session);
        self.ui.draw_layers(list, &mut |ui, id, list| {
            let done = files.draw_part(ui, id, list)
                || wiring
                    .as_ref()
                    .is_some_and(|w| w.draw_part(ui, session, id, list));
            if !done {
                screen.draw_part(ui, id, list);
            }
        });
        self.ui.draw_tooltip_layer(list);
        if !self.files.is_open() && self.question.is_none() {
            screen.menu.draw_tip(&mut self.ui, list);
        }
        self.draw_shouts(list);
    }

    /// What is told over everything: a message, and that there is an autosave.
    fn draw_shouts(&mut self, list: &mut UiDrawList) {
        let (green, red) = ([0.604, 0.835, 0.639], [0.957, 0.337, 0.337]);
        let mut words = Vec::new();
        if let Some(shout) = self.shout.as_ref().filter(|_| self.question.is_none()) {
            let color = if shout.good { green } else { red };
            let place = [self.size.0 as f32 / 2.0, self.size.1 as f32 * 0.3];
            words.push(("LargeFont", shout.text.clone(), place, color, shout.left));
        }
        if self.autosaved > 0.0 {
            let menu = self.ui.rect(self.screen.menu.frame());
            let place = [self.size.0 as f32 * 0.93, menu.y as f32 - 24.0];
            words.push((
                "SubHeadingFont",
                self.texts.game("AutoSaved"),
                place,
                green,
                self.autosaved * 2.0,
            ));
        }
        if let Some(now) = self.turning.now() {
            let number = |key: &str, value: f32| {
                let text = self.texts.game(key);
                text.replace("[value]", &format!("{value:.3}"))
            };
            let turned = now
                .angle
                .map(|a| number("SubEditor.TransformWidget.Rotation", a.to_degrees()));
            let scaled = now
                .scale
                .map(|k| number("SubEditor.TransformWidget.Scale", k));
            let text: Vec<String> = turned.into_iter().chain(scaled).collect();
            let [x, y] = self.controls.cursor.unwrap_or_default();
            words.push(("Font", text.join("   "), [x, y - 28.0], [1.0; 3], 1.0));
        }
        stage::draw_words(&mut self.ui, list, self.size, words);
    }

    /// Back from a test round: as after entering, with the same submarine (`01-screen.md` §18.3).
    fn come_back(&mut self, size: (u32, u32)) {
        self.test = None;
        self.session.forget();
        self.session.selection.clear();
        self.tool.place(None);
        self.controls = Controls::default();
        self.drawn = None;
        if size != self.size {
            self.event(&InputEvent::Resized(size.0, size.1));
        }
    }

    /// Whether the player wants to go back to the main menu.
    pub fn leaves(&self) -> bool {
        self.leave
    }
}

impl Stage for Editor {
    fn event(&mut self, ev: &InputEvent) {
        Self::event(self, ev);
    }

    fn escape(&mut self) -> bool {
        Self::escape(self)
    }

    fn update(&mut self, dt: f32, blocked: bool) {
        Self::update(self, dt, blocked);
    }

    fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }

    fn end(&mut self) -> bool {
        self.leaves() || self.test.is_some()
    }

    fn draw(&mut self, list: &mut UiDrawList) {
        Self::draw(self, list);
    }

    fn world(&mut self, aberration: bool) -> WorldFrame {
        Self::world(self, aberration)
    }
}

/// Runs the editor until the player leaves it. `kept`: it comes back from a test round.
pub fn run(screens: &mut Screens, kept: Option<Box<Editor>>, closing: &AtomicBool) -> Exit {
    let editor = match kept {
        Some(mut editor) => {
            editor.come_back(screens.size);
            Ok(editor)
        }
        None => Editor::new(&screens.content, &screens.settings, screens.size, None).map(Box::new),
    };
    let mut editor = match editor {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("the submarine editor: {e:#}");
            return Exit::Menu(Vec::new());
        }
    };
    match stage::run(screens, &mut *editor, closing) {
        End::Closed => Exit::Closed,
        End::Left => match editor.test.take() {
            Some(path) => Exit::Test(editor, path),
            None => Exit::Menu(std::mem::take(&mut editor.files.changed)),
        },
        End::Quit => Exit::Menu(std::mem::take(&mut editor.files.changed)),
    }
}

#[cfg(test)]
mod tests;

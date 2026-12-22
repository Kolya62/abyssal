// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reads a submarine for its full-screen preview, on a thread of its own.
//!
//! Rules: `docs/specs/tab-menu.md` §5.1a.

use abyssal_core::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use abyssal_content::prefabs::MapPrefabs;
use abyssal_formats::sub_info::SubInfo;
use abyssal_platform::CaseInsensitiveResolver;
use abyssal_render::world::{SceneSprite, WHITE_TEXTURE};
use abyssal_sim::{EntityId, EntityKind, World};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::sub_preview::{
    PreviewKeys, PreviewPicture, PreviewRoom, PreviewSprite, SubPreviewUi,
};
use abyssal_ui::{InputEvent, Key, UiDrawList, UiResources};

use super::scene::SceneBuilder;

/// The open preview.
#[derive(Debug)]
pub struct SubPreview {
    ui: SubPreviewUi,
    coming: Option<Receiver<PreviewPicture>>,
}

/// What a preview is made from.
#[derive(Clone)]
pub struct PreviewSource {
    /// Items and structures.
    pub prefabs: Arc<MapPrefabs>,
    /// The game's folder.
    pub root: Arc<Path>,
}

impl SubPreview {
    /// Opens the preview of `sub` and begins to read its file.
    pub fn open(
        source: &PreviewSource,
        res: UiResources,
        size: (u32, u32),
        t: &dyn MenuTexts,
        sub: &SubInfo,
        vanilla: bool,
    ) -> Result<Self, abyssal_font::FontError> {
        let ui = SubPreviewUi::open(res, size, t, sub, vanilla)?;
        let (send, coming) = channel();
        let (source, path) = (source.clone(), sub.path.clone());
        let started = std::thread::Builder::new()
            .name("sub-preview".to_owned())
            .spawn(move || match picture(&source, &path) {
                // Nobody waits for it any more when the preview was closed.
                Ok(p) => drop(send.send(p)),
                Err(e) => tracing::error!("preview of {}: {e}", path.display()),
            });
        if let Err(e) = started {
            tracing::error!("submarine preview: {e}");
        }
        Ok(Self {
            ui,
            coming: Some(coming),
        })
    }

    /// Input.
    pub fn event(&mut self, ev: &InputEvent) {
        self.ui.event(ev);
    }

    /// One frame; `true` = it was closed.
    pub fn update(&mut self, t: &dyn MenuTexts, dt: f32, keys: PreviewKeys, escape: bool) -> bool {
        if let Some(coming) = &self.coming {
            match coming.try_recv() {
                Ok(mut p) => {
                    for room in &mut p.rooms {
                        room.name = t.game_opt(&room.name).unwrap_or(room.name.clone());
                    }
                    self.ui.set_picture(p);
                    self.coming = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.coming = None,
            }
        }
        self.ui.update(dt, keys, escape)
    }

    /// The picture is still being made.
    #[cfg(test)]
    pub fn is_waiting(&self) -> bool {
        self.coming.is_some()
    }

    /// The window (tests).
    #[cfg(test)]
    pub fn window(&mut self) -> &mut SubPreviewUi {
        &mut self.ui
    }

    /// The sounds of the last update.
    pub fn take_sounds(&mut self) -> Vec<abyssal_ui::UiSound> {
        self.ui.take_sounds()
    }

    /// Draws it; `cursor`: nothing above it draws one.
    pub fn draw(&mut self, list: &mut UiDrawList, cursor: bool) {
        self.ui.draw(list, cursor);
    }
}

/// The preview over a screen that has no keyboard state of its own (the
/// main menu): everything typed and clicked goes to it while it is open.
#[derive(Debug)]
pub struct ScreenPreview {
    preview: SubPreview,
    /// Codes of the keys held down, lower case.
    held: HashSet<String>,
    /// The names of the movement keys: left, right, up, down.
    movement: [String; 4],
    escape: bool,
    pointer: Option<[f32; 2]>,
}

impl ScreenPreview {
    /// Puts an opened preview over a screen.
    pub fn new(preview: SubPreview, controls: &abyssal_config::ControlSettings) -> Self {
        let movement = ["Left", "Right", "Up", "Down"];
        Self {
            preview,
            held: HashSet::default(),
            movement: movement.map(|k| controls.binding(k).to_lowercase()),
            escape: false,
            pointer: None,
        }
    }

    /// Input; the screen below gets none of it.
    pub fn event(&mut self, ev: &InputEvent) {
        match ev {
            InputEvent::PointerMoved(p) => self.pointer = Some(*p),
            InputEvent::Key {
                key, pressed, code, ..
            } => {
                self.escape |= *pressed && *key == Key::Escape;
                if let Some(c) = code {
                    let c = c.to_lowercase();
                    if *pressed {
                        self.held.insert(c);
                    } else {
                        self.held.remove(&c);
                    }
                }
            }
            InputEvent::Focused(false) => self.held.clear(),
            _ => {}
        }
        self.preview.event(ev);
    }

    /// One frame and its sounds; `true` = it was closed.
    pub fn update(&mut self, t: &dyn MenuTexts, dt: f32) -> (bool, Vec<abyssal_ui::UiSound>) {
        let on = |key: &str| f32::from(u8::from(self.held.contains(key)));
        let [left, right, up, down] = [0, 1, 2, 3].map(|k| on(&self.movement[k]));
        let keys = PreviewKeys {
            direction: [right - left, down - up],
            fast: self.held.contains("leftshift"),
            slow: self.held.contains("leftcontrol"),
        };
        let escape = std::mem::take(&mut self.escape);
        let closed = self.preview.update(t, dt, keys, escape);
        (closed, self.preview.take_sounds())
    }

    /// Where the pointer is, for the screen below once it is closed.
    pub fn pointer(&self) -> Option<[f32; 2]> {
        self.pointer
    }

    /// Draws it with its cursor.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.preview.draw(list, true);
    }

    /// The preview itself (tests).
    #[cfg(test)]
    pub fn inner(&mut self) -> &mut SubPreview {
        &mut self.preview
    }
}

/// The whole picture; room names are still text keys.
fn picture(source: &PreviewSource, path: &Path) -> Result<PreviewPicture, String> {
    let doc = abyssal_formats::sub_file::read_submarine_file(path).map_err(|e| e.to_string())?;
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &source.prefabs, [0.0; 2])
        .map_err(|e| e.to_string())?;
    // The preview shows every layer; docked submarines are not in it.
    world.submarines.truncate(1);
    let Some(sub) = world.submarines.first_mut() else {
        return Err("no submarine in the file".to_owned());
    };
    for e in &mut sub.entities {
        e.disabled = false;
    }
    let resolver = CaseInsensitiveResolver::new();
    let resolve = |raw: &str| resolver.resolve(&source.root.join(raw)).map(|r| r.path);
    let mut builder = SceneBuilder::new(&source.prefabs, &resolve);
    builder.add_world(&world);
    let rooms = rooms(&world);
    let scene = builder.finish(1);
    let doors = scene.casters.door_shadows.iter();
    let doors = doors.map(|d| flat(d.rect)).collect();
    let texture = |s: &SceneSprite| {
        let file = scene.textures.get(s.texture as usize);
        (s.texture == WHITE_TEXTURE || file.is_some()).then(|| file.map(Arc::clone))
    };
    let l = &scene.lists;
    let mut out = PreviewPicture {
        rooms,
        doors,
        bounds: [[f32::MAX; 2], [f32::MIN; 2]],
        ..PreviewPicture::default()
    };
    for s in [&l.back_structures, &l.back, &l.walls, &l.front]
        .into_iter()
        .flatten()
    {
        let q = &s.sprite;
        let Some(texture) = texture(s).filter(|_| q.light == 0.0 && q.color[3] > 0.0) else {
            continue;
        };
        let pivot = [q.pivot[0], -q.pivot[1]];
        let (sin, cos) = q.rotation.sin_cos();
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let p = [q.offset[0] + x * q.size[0], q.offset[1] + y * q.size[1]];
            let turned = [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos];
            for i in 0..2 {
                let v = pivot[i] + turned[i];
                out.bounds[0][i] = out.bounds[0][i].min(v);
                out.bounds[1][i] = out.bounds[1][i].max(v);
            }
        }
        out.sprites.push(PreviewSprite {
            texture,
            pivot,
            offset: q.offset,
            size: q.size,
            rotation: q.rotation,
            src: q.src,
            color: q.color,
        });
    }
    if out.sprites.is_empty() {
        out.bounds = [[0.0; 2]; 2];
    }
    Ok(out)
}

/// A rectangle given by its top left corner, Y up, in the picture's axes.
fn flat([x, top, w, h]: [f32; 4]) -> [f32; 4] {
    [x, -top, w, h]
}

/// The named hulls, those that are linked together.
fn rooms(world: &World) -> Vec<PreviewRoom> {
    let Some(sub) = world.submarines.first() else {
        return Vec::new();
    };
    let mut rooms: Vec<PreviewRoom> = Vec::new();
    // Hull → room; joining moves every hull of the later room.
    let mut of: HashMap<EntityId, usize> = HashMap::default();
    let mut hulls = Vec::new();
    for e in &sub.entities {
        if let EntityKind::Hull(h) = &e.kind
            && !e.hidden_in_game
            && !h.room_name.is_empty()
        {
            let r = &e.rect;
            let p = sub.position;
            let rect = [p[0] + r.x as f32, p[1] + r.y as f32, r.w as f32, r.h as f32];
            of.insert(e.id, hulls.len());
            hulls.push((e, h.room_name.clone(), flat(rect)));
        }
    }
    for (e, ..) in &hulls {
        for other in &e.links {
            if let (Some(&a), Some(&b)) = (of.get(&e.id), of.get(other)) {
                let (keep, gone) = (a.min(b), a.max(b));
                for room in of.values_mut().filter(|r| **r == gone) {
                    *room = keep;
                }
            }
        }
    }
    let mut place: HashMap<usize, usize> = HashMap::default();
    for (e, name, rect) in hulls {
        let Some(&room) = of.get(&e.id) else { continue };
        let at = *place.entry(room).or_insert_with(|| {
            rooms.push(PreviewRoom {
                name,
                hulls: Vec::new(),
            });
            rooms.len() - 1
        });
        rooms[at].hulls.push(rect);
    }
    rooms
}

#[cfg(test)]
#[path = "sub_preview_tests.rs"]
mod tests;

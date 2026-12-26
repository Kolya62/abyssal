// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What C# mods show on the game screen: the windows of their components, what their controls draw
//! themselves, and what they draw in the world. Rules: `docs/specs/plugins.md` §7.5.

use std::path::Path;
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_content::round_sound::RoundSound;
use abyssal_core::collections::HashMap;
use abyssal_font::LineAlign;
use abyssal_modding::csharp;
use abyssal_modding::csharp::drawing::{self, Content, Picture, Stroke};
use abyssal_render::world::Camera;
use abyssal_sim::sim::Simulation;
use abyssal_ui::{
    DrawCmd, InputEvent, Layout, MouseButton, NodeId, StyleRef, TextureKey, Ui, UiDrawList,
    UiImage, UiResources, UiSound,
};

use super::mod_windows::{ModWindows, Plugins};

/// So many images are drawn into each other at most: one could hold itself.
const DEPTH: u8 = 4;

/// An image of a mod, ready to be drawn.
#[derive(Debug, Clone)]
enum Shown {
    Texture(TextureKey, [f32; 2]),
    /// Drawn anew from what was drawn into it.
    Strokes(Arc<[Stroke]>, [f32; 2]),
}

/// What the player has done with the mouse since somebody has looked: whether the left and the right button have
/// gone down and up, and how far the wheel has turned.
#[derive(Debug, Clone, Copy, Default)]
struct Since {
    buttons: [[bool; 2]; 2],
    wheel: i32,
}

/// The part of the screen that belongs to C# mods.
pub struct ModHud {
    ui: Ui,
    root: NodeId,
    windows: ModWindows<Plugins>,
    picture: Picture,
    images: HashMap<u32, Shown>,
    /// The images made here get numbers of their own.
    last_image: u64,
    screen: csharp::Screen,
    /// What has happened since the last tick, and since the last picture.
    since_tick: Since,
    since_picture: Since,
    /// There is something to show at all.
    alive: bool,
}

/// Numbers of images made here, apart from those of the rest of the interface.
const IMAGES: u64 = 0x4D4F_4400_0000_0000;

/// The number Windows gives a key, by its name in the original.
fn key_number(name: &str) -> Option<u32> {
    let mut letters = name.chars();
    if let (Some(c @ 'A'..='Z'), None) = (letters.next(), letters.next()) {
        return Some(u32::from(c));
    }
    let numbered = |prefix: &str, first: u32, most: u32| {
        let n: u32 = name.strip_prefix(prefix)?.parse().ok()?;
        (n <= most).then_some(first + n)
    };
    { numbered("D", 48, 9) }
        .or_else(|| numbered("NumPad", 96, 9))
        .or_else(|| numbered("F", 111, 12))
        .or_else(|| {
            Some(match name {
                "Back" => 8,
                "Tab" => 9,
                "Enter" => 13,
                "Escape" => 27,
                "Space" => 32,
                "PageUp" => 33,
                "PageDown" => 34,
                "End" => 35,
                "Home" => 36,
                "Left" => 37,
                "Up" => 38,
                "Right" => 39,
                "Down" => 40,
                "Insert" => 45,
                "Delete" => 46,
                "LeftShift" => 160,
                "RightShift" => 161,
                "LeftControl" => 162,
                "RightControl" => 163,
                "LeftAlt" => 164,
                "RightAlt" => 165,
                _ => return None,
            })
        })
}

/// A colour multiplied with its alpha as the interface wants it.
fn plain([r, g, b, a]: [u8; 4]) -> [f32; 4] {
    if a == 0 {
        return [0.0; 4];
    }
    let part = |c: u8| (f32::from(c) / f32::from(a)).min(1.0);
    [part(r), part(g), part(b), f32::from(a) / 255.0]
}

impl ModHud {
    /// Nothing is shown yet.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref())
            .original
            .to_owned();
        let g = &settings.graphics;
        let mut ui = Ui::new(
            UiResources {
                styles: Arc::clone(&content.styles),
                fonts: Arc::clone(&content.fonts),
                install_root: Arc::from(content.install_root.as_path()),
                language,
                hud_scale: g.hud_scale,
                inventory_scale: g.inventory_scale,
                text_scale: g.text_scale,
            },
            size,
        )?;
        let root = ui.frame(None, Layout::rel(1.0, 1.0), StyleRef::None);
        ui.set_focusable(root, false);
        Ok(Self {
            ui,
            root,
            windows: ModWindows::default(),
            picture: Picture::default(),
            images: HashMap::default(),
            last_image: 0,
            screen: csharp::Screen::default(),
            since_tick: Since::default(),
            since_picture: Since::default(),
            alive: false,
        })
    }

    /// The pointer is over a window of a mod.
    #[must_use]
    pub fn mouse_on(&self) -> bool {
        self.alive && self.ui.mouse_on().is_some()
    }

    /// A window of a mod is shown.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.alive && !self.picture.shown.is_empty()
    }

    /// A window event. Returns whether it belongs to a window of a mod alone.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        match ev {
            InputEvent::Resized(w, h) if *w > 0 && *h > 0 => self.ui.resize((*w, *h)),
            InputEvent::PointerMoved(p) => self.screen.mouse = *p,
            InputEvent::Wheel(lines) => {
                for since in [&mut self.since_tick, &mut self.since_picture] {
                    since.wheel += (lines * 120.0) as i32;
                }
            }
            InputEvent::Button { button, pressed } => {
                let which = match button {
                    MouseButton::Left => Some(0),
                    MouseButton::Right => Some(1),
                    _ => None,
                };
                if let Some(i) = which {
                    self.screen.buttons[i][1] = *pressed;
                    for since in [&mut self.since_tick, &mut self.since_picture] {
                        since.buttons[i][usize::from(!*pressed)] = true;
                    }
                }
            }
            InputEvent::Key { code, pressed, .. } => {
                if let Some(key) = code.as_deref().and_then(key_number) {
                    self.screen.keys.retain(|k| *k != key);
                    if *pressed {
                        self.screen.keys.push(key);
                    }
                }
            }
            InputEvent::Focused(false) => self.screen.keys.clear(),
            _ => {}
        }
        if !self.alive {
            return false;
        }
        self.ui.input(ev);
        match ev {
            // The right button also lets go of the item the window belongs to.
            InputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
            }
            | InputEvent::Wheel(_) => self.mouse_on(),
            InputEvent::Key { pressed: true, .. } | InputEvent::Text(_) => {
                self.ui.keyboard_focus().is_some()
            }
            _ => false,
        }
    }

    fn tell(&mut self, sim: &mut Simulation, since: Since) {
        for (button, since) in self.screen.buttons.iter_mut().zip(since.buttons) {
            [button[0], button[2]] = since;
        }
        self.screen.wheel = since.wheel;
        csharp::tell_screen(sim.world_mut(), self.screen.clone());
    }

    /// A tick is about to begin: what the player does counts for one.
    pub fn before_tick(&mut self, sim: &mut Simulation, camera: &Camera, size: (u32, u32)) {
        self.screen.camera = (camera.position, camera.zoom);
        self.screen.size = [size.0 as f32, size.1 as f32];
        let since = std::mem::take(&mut self.since_tick);
        self.tell(sim, since);
    }

    /// Lets the mods draw the next picture. Not while the game is paused: the last one stays.
    pub fn frame(&mut self, sim: &mut Simulation, seconds: f32) -> Vec<UiSound> {
        let since = std::mem::take(&mut self.since_picture);
        self.tell(sim, since);
        let Some(mut picture) = drawing::frame(sim.world_mut(), seconds) else {
            self.alive = false;
            return Vec::new();
        };
        self.alive = true;
        self.take_images(std::mem::take(&mut picture.images));
        let events = self.ui.update(seconds);
        self.windows
            .show_apart(sim, &mut self.ui, self.root, &events);
        for (widget, node) in self.windows.outer(sim) {
            self.ui.set_visible(node, picture.shown.contains(&widget));
        }
        self.picture = picture;
        self.ui.take_sounds()
    }

    fn take_images(&mut self, images: Vec<drawing::Image>) {
        for image in images {
            let size = image.size.map(|n| n as f32);
            let shown = match image.content {
                Content::Pixels(mut pixels) => {
                    for p in pixels.as_chunks_mut::<4>().0 {
                        *p = plain(*p).map(|c| (c * 255.0).round() as u8);
                    }
                    self.last_image += 1;
                    let made = UiImage {
                        id: IMAGES + self.last_image,
                        size: image.size,
                        rgba: pixels,
                    };
                    Shown::Texture(TextureKey::Image(Arc::new(made)), size)
                }
                Content::File(path) => {
                    Shown::Texture(TextureKey::File(Arc::from(path.as_path() as &Path)), size)
                }
                Content::Strokes(strokes) => Shown::Strokes(strokes.into(), size),
            };
            self.images.insert(image.number, shown);
        }
    }

    /// Draws what mods show in the world. It lies above the world and below the interface.
    pub fn draw_world(&mut self, list: &mut UiDrawList, camera: &Camera, size: (u32, u32)) {
        if self.picture.world.is_empty() {
            return;
        }
        let [x, y] = camera.position;
        let zoom = camera.zoom;
        // Down is positive where they draw.
        let by = Placing {
            shift: [
                size.0 as f32 / 2.0 - x * zoom,
                size.1 as f32 / 2.0 + y * zoom,
            ],
            scale: [zoom; 2],
        };
        let mut world = std::mem::take(&mut self.picture.world);
        // Matches original behaviour: what lies farther back is drawn first.
        world.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        paint_all(list, &mut self.ui, &self.images, &world, by, DEPTH);
        self.picture.world = world;
    }

    /// Draws the windows, and what components draw above them.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        if !self.alive {
            return;
        }
        let (images, windows) = (&self.images, &self.windows);
        let own: HashMap<NodeId, &[Stroke]> = { self.picture.own.iter() }
            .filter_map(|(widget, strokes)| Some((windows.node(*widget)?, &strokes[..])))
            .collect();
        self.ui.draw_layers(list, &mut |ui, node, list| {
            let strokes = own.get(&node).copied().unwrap_or_default();
            paint_all(list, ui, images, strokes, Placing::default(), DEPTH);
        });
        list.clip(None);
        let over = &self.picture.over;
        paint_all(list, &mut self.ui, images, over, Placing::default(), DEPTH);
    }
}

/// The sounds mods play, as the world's audio takes them.
pub fn sounds(wishes: csharp::Wishes) -> impl Iterator<Item = (RoundSound, [f32; 2])> {
    wishes.sounds.into_iter().map(|s| {
        let sound = RoundSound {
            file: s.file.to_string_lossy().into_owned(),
            path: s.file,
            stream: false,
            range: s.range,
            volume: s.volume,
            dont_muffle: false,
            mute_background_music: false,
            volume_property: None,
            target_item_component: None,
            pitch: [s.speed; 2],
        };
        (sound, s.at)
    })
}

/// Where something that is drawn comes to lie.
#[derive(Debug, Clone, Copy)]
struct Placing {
    shift: [f32; 2],
    scale: [f32; 2],
}

impl Default for Placing {
    fn default() -> Self {
        Self {
            shift: [0.0; 2],
            scale: [1.0; 2],
        }
    }
}

const FONTS: [&str; 5] = [
    "Font",
    "SmallFont",
    "LargeFont",
    "SubHeadingFont",
    "HotkeyFont",
];

/// A colour that gives more light than it covers: it is added to what lies behind.
fn glows([r, g, b, a]: [u8; 4]) -> bool {
    r.max(g).max(b) > a
}

/// Draws strokes in their order.
// Matches original behaviour: colours are multiplied with their alpha before, so what a colour covers and what light
// it adds are two things. The interface's colours are not; so what glows is drawn as a shadow and an added light.
fn paint_all(
    list: &mut UiDrawList,
    ui: &mut Ui,
    images: &HashMap<u32, Shown>,
    strokes: &[Stroke],
    by: Placing,
    depth: u8,
) {
    let mut light: Vec<DrawCmd> = Vec::new();
    let shine = |list: &mut UiDrawList, light: &mut Vec<DrawCmd>| {
        if !light.is_empty() {
            list.additive(true);
            list.cmds.append(light);
            list.additive(false);
        }
    };
    for stroke in strokes {
        if stroke.text.is_none() && glows(stroke.color) {
            let [r, g, b, a] = stroke.color.map(|c| f32::from(c) / 255.0);
            if let Some(shadow) = quad(images, stroke, by, [0.0, 0.0, 0.0, a]) {
                if a > 0.0 {
                    list.cmds.push(shadow);
                }
                light.extend(quad(images, stroke, by, [r, g, b, 1.0]));
                continue;
            }
        }
        shine(list, &mut light);
        paint(list, ui, images, stroke, by, depth);
    }
    shine(list, &mut light);
}

/// A stroke that is one image or one filled shape.
fn quad(
    images: &HashMap<u32, Shown>,
    stroke: &Stroke,
    by: Placing,
    color: [f32; 4],
) -> Option<DrawCmd> {
    let (texture, whole) = match stroke.image {
        None => (TextureKey::White, [1.0; 2]),
        Some(number) => match images.get(&number)? {
            Shown::Texture(texture, size) => (texture.clone(), *size),
            Shown::Strokes(..) => return None,
        },
    };
    let at = [0, 1].map(|i| stroke.at[i] * by.scale[i] + by.shift[i]);
    let scale = [0, 1].map(|i| stroke.scale[i] * by.scale[i]);
    let part = stroke.source.map_or(whole, |s| [s[2], s[3]]);
    let dst = [
        at[0] - stroke.origin[0] * scale[0],
        at[1] - stroke.origin[1] * scale[1],
        part[0] * scale[0],
        part[1] * scale[1],
    ];
    // Mirrored: the part is read from its other end.
    let mut src = stroke.source;
    if stroke.flip != [false; 2] {
        let mut s = src.unwrap_or([0.0, 0.0, whole[0], whole[1]]);
        for i in [0, 1] {
            if stroke.flip[i] {
                s[i] += s[i + 2];
                s[i + 2] = -s[i + 2];
            }
        }
        src = Some(s);
    }
    Some(if stroke.rotation == 0.0 {
        DrawCmd::Quad {
            texture,
            dst,
            src,
            color,
        }
    } else {
        DrawCmd::Rotated {
            texture,
            dst,
            src,
            color,
            rotation: stroke.rotation,
            pivot: at,
        }
    })
}

/// Draws one stroke of any kind.
fn paint(
    list: &mut UiDrawList,
    ui: &mut Ui,
    images: &HashMap<u32, Shown>,
    stroke: &Stroke,
    by: Placing,
    depth: u8,
) {
    let color = plain(stroke.color);
    if color[3] <= 0.0 {
        return;
    }
    if let Some(quad) = { stroke.text.is_none() }
        .then(|| quad(images, stroke, by, color))
        .flatten()
    {
        list.cmds.push(quad);
        return;
    }
    let at = [0, 1].map(|i| stroke.at[i] * by.scale[i] + by.shift[i]);
    let scale = [0, 1].map(|i| stroke.scale[i] * by.scale[i]);
    let corner = [0, 1].map(|i| at[i] - stroke.origin[i] * scale[i]);
    if let Some((font, text)) = &stroke.text {
        let slot = { FONTS.into_iter() }.find(|f| f == font).unwrap_or("Font");
        if let Some(font) = ui.font(slot) {
            list.cmds.push(DrawCmd::Text {
                font,
                text: text.clone(),
                origin: corner,
                color,
                scale: scale[0],
                align: LineAlign::Left,
                colors: None,
            });
        }
        return;
    }
    let image = stroke.image.and_then(|n| images.get(&n));
    let Some(Shown::Strokes(strokes, size)) = image.filter(|_| depth > 0) else {
        return;
    };
    let from = stroke.source.unwrap_or([0.0, 0.0, size[0], size[1]]);
    let inside = Placing {
        shift: [0, 1].map(|i| corner[i] - from[i] * scale[i]),
        scale,
    };
    let area = [corner[0], corner[1], from[2] * scale[0], from[3] * scale[1]];
    let outer = list.clip_inside(area);
    paint_all(list, ui, images, strokes, inside, depth - 1);
    list.clip(outer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_numbers_of_windows() {
        for (name, number) in [
            ("A", 65),
            ("Z", 90),
            ("D0", 48),
            ("D9", 57),
            ("D", 68),
            ("F1", 112),
            ("F12", 123),
            ("F", 70),
            ("NumPad3", 99),
            ("LeftShift", 160),
        ] {
            assert_eq!(key_number(name), Some(number), "{name}");
        }
        assert_eq!(key_number("Nothing"), None);
    }

    #[test]
    fn colours_lose_their_alpha_once() {
        assert_eq!(
            plain([128, 0, 64, 128]),
            [1.0, 0.0, 64.0 / 128.0, 128.0 / 255.0]
        );
        assert_eq!(plain([0; 4]), [0.0; 4]);
    }

    #[test]
    fn a_glow_covers_as_little_as_it_says() {
        let stroke = |color| Stroke {
            color,
            scale: [4.0, 2.0],
            at: [10.0, 20.0],
            ..Stroke::default()
        };
        let by = Placing {
            shift: [1.0, 0.0],
            scale: [2.0; 2],
        };
        let one = |color| quad(&HashMap::default(), &stroke([255; 4]), by, color);
        let Some(DrawCmd::Quad { dst, .. }) = one([1.0; 4]) else {
            panic!("a filled shape is one quad");
        };
        assert_eq!(dst, [21.0, 40.0, 8.0, 4.0]);
        assert!(glows([190, 70, 203, 39]) && !glows([128, 0, 64, 128]));
    }
}

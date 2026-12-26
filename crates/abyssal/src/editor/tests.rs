// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The editor with the install's content. Run with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal
//! --bin abyssal editor:: -- --ignored`; `ABYSSAL_SHOTS=<folder>` writes pictures of the interface.

use abyssal_platform::GameInstall;

use super::*;
use crate::view::pause::PauseView;

pub(super) fn content() -> Content {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    crate::play::load_content(&install, &Settings::default()).expect("content")
}

/// A submarine of the game by the name of its file.
fn submarine(content: &Content, name: &str) -> Document {
    let path = content.install_root.join("Content/Submarines").join(name);
    let raw = abyssal_formats::sub_file::read_submarine_raw(&path).expect("a submarine");
    Document::from_root(raw.root, &content.prefabs).expect("a document")
}

struct Hand<'a>(&'a mut Editor);

impl Hand<'_> {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.0.update(1.0 / 60.0, false);
        }
    }

    fn go(&mut self, at: [f32; 2]) {
        self.0.event(&InputEvent::PointerMoved(at));
        self.frames(1);
    }

    fn button(&mut self, button: MouseButton, pressed: bool) {
        self.0.event(&InputEvent::Button { button, pressed });
        self.frames(1);
    }

    fn click(&mut self, at: [f32; 2]) {
        self.go(at);
        self.button(MouseButton::Left, true);
        self.button(MouseButton::Left, false);
        self.frames(1);
    }

    /// Clicks the text shown last with these words.
    fn click_text(&mut self, words: &str) {
        let found = self
            .0
            .ui
            .text_places()
            .into_iter()
            .rev()
            .find(|t| t.0 == words);
        let (_, r) = found.unwrap_or_else(|| panic!("{words:?} is not shown"));
        self.click(r.center().map(|v| v as f32));
    }

    fn key(&mut self, key: Key, code: &str) {
        for pressed in [true, false] {
            self.0.event(&InputEvent::Key {
                key: key.clone(),
                pressed,
                repeat: false,
                code: Some(code.to_owned()),
            });
            self.frames(1);
        }
    }
}

/// Writes a picture of a state, and expects that everything fits in it.
fn look_at(e: &mut Editor, name: &str) {
    e.update(1.0 / 60.0, false);
    let mut list = UiDrawList::new(e.size);
    e.draw(&mut list);
    if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
        p.save(&list, &format!("editor-{name}"));
    }
    let free = e.screen.free_parts();
    let problems = [e.ui.text_problems(), e.ui.frame_problems(&free)].concat();
    assert!(problems.is_empty(), "{name}: {problems:#?}");
}

/// Panels of the screen that cover each other.
fn lying_on_each_other(e: &Editor) -> Vec<String> {
    let mut all = e.screen.panels();
    all.extend(e.panel_frame());
    let shown: Vec<_> = { all.into_iter() }
        .filter(|id| e.ui.is_visible(*id))
        .map(|id| e.ui.rect(id))
        .collect();
    let mut out = Vec::new();
    for (i, a) in shown.iter().enumerate() {
        for b in &shown[..i] {
            let both = a.intersect(*b);
            if both.w > 2 && both.h > 2 {
                out.push(format!("a panel at {a:?} covers one at {b:?}"));
            }
        }
    }
    out
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_screen_fits_in_every_language() {
    let content = content();
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    let document = submarine(&content, "Humpback.sub");
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        let settings = Settings {
            language: Some(language.to_owned()),
            ..Settings::default()
        };
        for size in [(1920, 1080), (1280, 720)] {
            let mut e =
                Editor::new(&content, &settings, size, Some(document.clone())).expect("editor");
            let mut hand = Hand(&mut e);
            hand.go([size.0 as f32 / 2.0, size.1 as f32 / 3.0]);
            let mut look = |e: &mut Editor, name: &str| {
                e.update(1.0 / 60.0, false);
                let name = format!("editor-{name}-{language}-{}", size.0);
                problems.extend(
                    e.ui.text_problems()
                        .into_iter()
                        .map(|p| format!("{name}: {p}")),
                );
                let free = e.screen.free_parts();
                problems.extend(
                    e.ui.frame_problems(&free)
                        .into_iter()
                        .map(|p| format!("{name}: {p}")),
                );
                problems.extend(
                    lying_on_each_other(e)
                        .into_iter()
                        .map(|p| format!("{name}: {p}")),
                );
                let mut list = UiDrawList::new(size);
                e.draw(&mut list);
                if let Some(p) = &mut painter {
                    p.save(&list, &name);
                }
            };
            look(hand.0, "start");
            // Everything selected: the count of what a click does grows by the button of the grid.
            hand.0.session.select_all();
            hand.0.session.shown.hulls = true;
            hand.0.new_layer(&[]);
            hand.0.session.move_by([16, 0]);
            hand.0.session.active_layer = Some(hand.0.session.layers.all()[0].name.clone());
            hand.frames(2);
            for (i, name) in ["visibility", "layers", "recent", "history"]
                .iter()
                .enumerate()
            {
                let button = hand.0.screen.panel_button(i);
                let at = hand.0.ui.rect(button).center().map(|v| v as f32);
                hand.click(at);
                look(hand.0, name);
            }
            hand.0.act(Action::Leave);
            look(hand.0, "leave");
            hand.0.escape();
            // The panel of a machine, of a wall, of a room and of a spawn point.
            let kinds = [
                (Sort::Item, "Reactor", "reactor"),
                (Sort::Wall, "", "wall"),
                (Sort::Hull, "", "room"),
                (Sort::SpawnPoint, "", "spawn"),
            ];
            for (sort, part, name) in kinds {
                let shapes = &hand.0.session.shapes().all;
                let has = |h: Handle| {
                    let entity = hand.0.session.document().get(h);
                    part.is_empty() || entity.is_some_and(|e| e.element.child(part).is_some())
                };
                let one = shapes.iter().find(|s| s.sort == sort && has(s.handle));
                let one = one.expect("one of the kind").handle;
                hand.0.session.choose(&[one], false);
                hand.frames(2);
                look(hand.0, name);
            }
            hand.0.session.selection.clear();
            hand.0.set_wiring(true);
            hand.frames(2);
            look(hand.0, "wiring");
            hand.0.set_wiring(false);
            hand.0.session.select_all();
            hand.0.ask_assembly();
            look(hand.0, "assembly");
            hand.0.escape();
            hand.0.rename("A layer with a long name".to_owned());
            look(hand.0, "rename");
            hand.0.escape();
            hand.0.escape();
            hand.0.act(Action::Open);
            look(hand.0, "open");
            hand.0.act(Action::Save);
            hand.frames(2);
            look(hand.0, "save");
            for kind in ["OutpostModule", "BeaconStation", "AIControlled", "Outpost"] {
                hand.0.session.header_mut().set_attr("type", kind);
                hand.0.close_dialogs();
                hand.0.act(Action::Save);
                hand.frames(2);
                look(hand.0, &format!("save-{kind}"));
            }
            hand.0.session.header_mut().set_attr("type", "Player");
            hand.0.close_dialogs();
        }
    }
    problems.sort();
    problems.dedup();
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_lamp_is_found_placed_moved_and_taken_back() {
    let content = content();
    let settings = Settings {
        language: Some("English".to_owned()),
        ..Settings::default()
    };
    let document = submarine(&content, "Humpback.sub");
    let mut e = Editor::new(&content, &settings, (1920, 1080), Some(document)).expect("editor");
    let before = e.session.document().entities().len();
    let sprites = |e: &Editor| {
        let l = &e.scene.lists;
        l.back_structures.len() + l.back.len() + l.walls.len() + l.front.len()
    };
    let mut hand = Hand(&mut e);
    hand.frames(2);
    let drawn = sprites(hand.0);
    assert!(drawn > 1000, "{drawn} sprites");
    // A lamp that the menu has: its name is written into the filter, and the first tile clicked.
    hand.key(Key::Tab, "Tab");
    let is_lamp = |what: &Placing| match what {
        Placing::Item(i) => {
            let p = &content.prefabs.items[*i];
            !p.lights.is_empty() && p.resize == [false; 2]
        }
        _ => false,
    };
    let entry = hand.0.placing.iter().position(is_lamp).expect("a lamp");
    let name = hand
        .0
        .screen
        .menu
        .entry(entry)
        .expect("its entry")
        .name
        .clone();
    hand.0.event(&InputEvent::Text(name));
    hand.frames(2);
    let list = hand.0.ui.rect(hand.0.screen.menu.frame());
    hand.click([list.x as f32 + 90.0, list.y as f32 + 120.0]);
    assert!(matches!(hand.0.tool.placing(), Some(Placing::Item(_))));
    hand.click([960.0, 200.0]);
    hand.click([1060.0, 200.0]);
    assert_eq!(hand.0.session.document().entities().len(), before + 2);
    assert!(sprites(hand.0) > drawn);
    // The other button ends it, and opens no menu.
    hand.button(MouseButton::Right, true);
    hand.button(MouseButton::Right, false);
    assert!(hand.0.tool.placing().is_none() && !hand.0.ui.context_menu_open());
    hand.button(MouseButton::Right, true);
    hand.button(MouseButton::Right, false);
    assert!(hand.0.ui.context_menu_open());
    // Its words are there with the next frame.
    hand.frames(1);
    hand.click_text("Delete");
    assert_eq!(hand.0.session.document().entities().len(), before + 1);
    hand.0.event(&InputEvent::Modifiers(Modifiers {
        ctrl: true,
        ..Modifiers::default()
    }));
    for _ in 0..3 {
        hand.key(Key::Character("z".to_owned()), "Z");
    }
    assert_eq!(hand.0.session.document().entities().len(), before);
    assert_eq!(sprites(hand.0), drawn);
}

/// A folder of its own for a test, gone afterwards.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_submarine_is_saved_opened_and_deleted() {
    let content = content();
    let settings = Settings {
        language: Some("English".to_owned()),
        ..Settings::default()
    };
    let document = submarine(&content, "Humpback.sub");
    let mut e = Editor::new(&content, &settings, (1920, 1080), Some(document)).expect("editor");
    let folder = Folder(std::env::temp_dir().join(format!("abyssal-saves-{}", std::process::id())));
    let mods = folder.0.join("LocalMods");
    e.files.mods = Some(mods.clone());
    let count = e.session.document().entities().len();
    let mut hand = Hand(&mut e);
    hand.0.act(Action::Save);
    hand.frames(2);
    hand.click_text("Create");
    let image = hand.0.session.document().header().attr("previewimage");
    let image = image
        .and_then(abyssal_formats::sub_info::decode_base64)
        .expect("a picture");
    let image = image::load_from_memory(&image)
        .expect("a PNG file")
        .to_rgba8();
    assert_eq!(image.dimensions(), picture::SIZE);
    // The submarine is in it, and nothing where it is not.
    let back = image.pixels().filter(|p| p.0 == [8, 13, 19, 255]).count();
    let all = image.pixels().len();
    assert!(back > all / 10 && back < all * 9 / 10, "{back} of {all}");
    if let Some(shots) = std::env::var_os("ABYSSAL_SHOTS") {
        image
            .save(Path::new(&shots).join("editor-picture.png"))
            .expect("a file");
    }
    hand.0.begin_save("My Tub", None, false);
    let file = mods.join("My Tub/My Tub.sub");
    assert!(file.is_file() && hand.0.files.path.as_ref() == Some(&file));
    // The docking port gets 384 of the 700 oxygen a person needs; nothing else is wrong.
    let told = hand.0.question.as_ref().map(|(_, q)| q.clone());
    assert_eq!(told, Some(Question::Notice(vec!["LowOxygenOutputWarning"])));
    look_at(hand.0, "warnings");
    let words: Vec<String> = hand
        .0
        .ui
        .text_places()
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(!words.iter().any(|w| w.contains("roomname.")), "{words:?}");
    hand.0.escape();
    // A file that is dropped on the window is opened after a question.
    let other = content.install_root.join("Content/Submarines/Dugong.sub");
    hand.0.event(&InputEvent::FileDropped(other));
    assert!(matches!(&hand.0.question, Some((_, Question::Load(_)))));
    look_at(hand.0, "dropped");
    hand.0.escape();
    // Once more: into the package it is in, without asking.
    hand.0.session.select_all();
    hand.0.session.move_by([16, 0]);
    hand.0.quick_save();
    assert_eq!(std::fs::read_dir(&mods).expect("the folder").count(), 1);
    let manifest = std::fs::read_to_string(mods.join("My Tub/filelist.xml")).expect("a manifest");
    assert!(manifest.contains("1.0.1"), "{manifest}");
    // A name that is taken is refused.
    hand.0.begin_save("My Tub", None, true);
    assert!(hand.0.question.take().is_some());
    hand.0.act(Action::Open);
    hand.frames(2);
    hand.0.load(&file);
    assert!(!hand.0.files.is_open());
    assert_eq!(hand.0.session.document().entities().len(), count);
    assert_eq!(
        hand.0.session.document().header().attr("name"),
        Some("My Tub")
    );
    hand.0.delete_file(&file);
    assert!(!mods.join("My Tub").exists());
    assert_eq!(hand.0.files.path, None);
}

/// The pictures an interface draws, from the first to the last.
fn pictures(list: &UiDrawList) -> Vec<([f32; 4], Option<[f32; 4]>)> {
    let quad = |c: &abyssal_ui::DrawCmd| match c {
        abyssal_ui::DrawCmd::Quad { dst, src, .. } => Some((*dst, *src)),
        _ => None,
    };
    list.cmds.iter().filter_map(quad).collect()
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_mouse_can_be_seen_in_both_editors() {
    let content = content();
    let (settings, size) = (Settings::default(), (1920, 1080));
    let system = crate::play::client::System::default();
    let pause = PauseView::for_editor(&content, &settings, None, system, size);
    let mut pause = pause.expect("the pause menu");
    let mut submarines = Editor::new(&content, &settings, size, None).expect("the editor");
    let characters = character::CharacterEditor::new(&content, &settings, size, None);
    let mut characters = characters.expect("the other editor");
    let stages: [&mut dyn Stage; 2] = [&mut submarines, &mut characters];
    for stage in stages {
        // Over the ship, over the buttons above, and with the pause menu open.
        for (at, menu) in [
            ([900.0, 500.0], false),
            ([40.0, 20.0], false),
            ([700.0, 300.0], true),
        ] {
            let moved = InputEvent::PointerMoved(at);
            stage.event(&moved);
            pause.event(&moved);
            if menu {
                pause.toggle();
            }
            stage.update(1.0 / 60.0, menu);
            let list = stage::picture(stage, &mut pause, size);
            let ([x, y, w, h], _) = *pictures(&list).last().expect("something is drawn");
            // The arrow's tip is at the mouse, or the hand's finger.
            let on = (x - 2.0..=x + w).contains(&at[0]) && (y - 2.0..=y + h).contains(&at[1]);
            assert!(
                on && w < 90.0 && h < 90.0,
                "{at:?}: the last thing is at {x} {y}, {w} x {h}"
            );
            if menu {
                pause.toggle();
            }
        }
        // It has left the window.
        stage.event(&InputEvent::PointerLeft);
        stage.update(1.0 / 60.0, false);
        let last = |list: &UiDrawList| pictures(list).last().copied();
        let mut without = UiDrawList::new(size);
        stage.draw(&mut without);
        assert_eq!(
            last(&stage::picture(stage, &mut pause, size)),
            last(&without)
        );
    }
}

/// Draws the submarine and the interface over it with the real renderer, without a window.
pub(super) fn whole_picture(e: &mut dyn Stage, size: (u32, u32)) -> image::RgbaImage {
    use abyssal_render::wgpu;
    let (width, height) = size;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let gpu = abyssal_render::GpuContext::headless().expect("Vulkan");
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("the editor"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut world = abyssal_render::world::WorldRenderer::new(&gpu, format);
    let mut ui = abyssal_ui::UiRenderer::new(&gpu, format).expect("the interface");
    let mut list = UiDrawList::new(size);
    e.draw(&mut list);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    world.render(&gpu, &mut encoder, &e.world(false), &view, size);
    ui.prepare(&gpu, &list);
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        ui.draw(&gpu, &mut pass, list.screen);
    }
    gpu.queue.submit([encoder.finish()]);
    let rgba = abyssal_render::read_rgba(&gpu, &target).expect("the picture");
    image::RgbaImage::from_raw(width, height, rgba).expect("its size")
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR) and Vulkan"]
fn the_submarine_is_drawn_behind_the_interface() {
    let content = content();
    let settings = Settings {
        language: Some("Russian".to_owned()),
        ..Settings::default()
    };
    let document = submarine(&content, "Humpback.sub");
    for size in [(1920, 1080), (1280, 720)] {
        let mut e = Editor::new(&content, &settings, size, Some(document.clone())).expect("editor");
        let mut hand = Hand(&mut e);
        hand.frames(3);
        let reactor = |s: &&abyssal_editor::shapes::Shape| {
            let entity = hand.0.session.document().get(s.handle);
            entity.is_some_and(|e| e.element.child("Reactor").is_some())
        };
        let reactor = hand
            .0
            .session
            .shapes()
            .all
            .iter()
            .find(reactor)
            .expect("a reactor")
            .handle;
        hand.0.session.choose(&[reactor], false);
        hand.0.act(Action::Show(9, true));
        let layers = hand.0.screen.panel_button(1);
        let at = hand.0.ui.rect(layers).center().map(|v| v as f32);
        hand.click(at);
        hand.frames(2);
        let picture = whole_picture(hand.0, size);
        // Between the panels at the top and the menu at the bottom is the submarine, not only the background.
        let back = *picture.get_pixel(size.0 / 2, size.1 / 8);
        let (x, y, w, h) = (size.0 / 4, size.1 * 45 / 100, size.0 / 3, size.1 / 8);
        let all = (x..x + w).flat_map(|x| (y..y + h).map(move |y| (x, y)));
        let drawn = all
            .filter(|(x, y)| *picture.get_pixel(*x, *y) != back)
            .count();
        assert!(drawn as u32 > w * h / 2, "{drawn} of {} at {size:?}", w * h);
        if let Some(shots) = std::env::var_os("ABYSSAL_SHOTS") {
            let path = Path::new(&shots).join(format!("editor-whole-{}.png", size.0));
            picture.save(path).expect("a file");
        }
    }
}

/// The mouse goes over many things, and the picture is drawn each time.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR) and Vulkan"]
fn lighting_up_what_is_under_the_mouse_is_quick() {
    use abyssal_render::wgpu;
    let content = content();
    let size = (1280, 720);
    let document = submarine(&content, "Humpback.sub");
    let mut e = Editor::new(&content, &Settings::default(), size, Some(document)).expect("editor");
    let mut hand = Hand(&mut e);
    hand.frames(3);
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let gpu = abyssal_render::GpuContext::headless().expect("Vulkan");
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("the editor"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut world = abyssal_render::world::WorldRenderer::new(&gpu, format);
    let mut draw = |e: &Editor| {
        let started = Instant::now();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        world.render(&gpu, &mut encoder, &e.world(false), &view, size);
        gpu.queue.submit([encoder.finish()]);
        started.elapsed().as_secs_f32() * 1e3
    };
    let first = draw(hand.0);
    let mut lit = std::collections::HashSet::new();
    let (mut updates, mut draws) = (Vec::new(), Vec::new());
    for i in 0..60 {
        let at = [100.0 + 18.0 * i as f32, 200.0 + 25.0 * (i % 7) as f32];
        let started = Instant::now();
        hand.go(at);
        updates.push(started.elapsed().as_secs_f32() * 1e3);
        draws.push(draw(hand.0));
        lit.extend(hand.0.tool.hovered());
    }
    let mean = |all: &[f32]| all.iter().sum::<f32>() / all.len() as f32;
    println!(
        "first {first:.1} ms; {} things, an update {:.2} ms, a picture {:.2} ms",
        lit.len(),
        mean(&updates),
        mean(&draws)
    );
    assert!(lit.len() > 5, "the mouse was over {} things", lit.len());
    // The first picture reads the textures from the disk. The others have to do without that.
    assert!(mean(&draws) < first / 4.0);
}

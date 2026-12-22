// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fitting and removing prostheses with the mouse in the health window, on
//! the install (`prosthetics.md` §5, §6, §8; `character-hud.md` §7.3).
//! `ABYSSAL_SHOTS=<folder>` keeps pictures. Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin abyssal
//! prosthesis_tests -- --ignored --nocapture`.

use std::path::Path;

use abyssal_config::Settings;
use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::inventory::slot;
use abyssal_font::TextRenderer;
use abyssal_l10n::TextStore;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::prosthetics::ProstheticEvent;
use abyssal_sim::sim::inventory::PutOptions;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::hud::inventory::{HudOutput, InvKey, SlotRef};
use abyssal_ui::{DrawCmd, InputEvent, MouseButton, Rect, UiDrawList, UiSound};
use abyssal_world::flow::JobContext;
use abyssal_world::round::test_round::build_test_round;
use abyssal_world::round::{BuiltRound, TestSetup};

use super::characters::{CharacterViews, FrameInputs, ViewRect};
use super::cpu_paint::Painter;
use super::hud::HudView;
use super::inventory::InventoryView;

type Content = crate::play::Content;

pub(super) fn load() -> Content {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    crate::play::load_content(&install, &Settings::default()).expect("content")
}

pub(super) fn round(content: &Content) -> BuiltRound {
    let sub = super::viewer::find_sub(&content.install_root, Path::new("Humpback"));
    let setup = TestSetup {
        sub: sub.expect("a submarine"),
        reactor_on: false,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: 3,
        outpost: None,
        level: None,
    };
    let rc = crate::play::flow::round_content(content, &Settings::default());
    build_test_round(&rc, setup, &JobContext::detached()).expect("a round")
}

/// The part of the game's interface under test.
struct Screen<'a> {
    content: &'a Content,
    hud: HudView,
    inventory: InventoryView,
    size: (u32, u32),
    me: EntityId,
}

impl<'a> Screen<'a> {
    fn new(content: &'a Content, language: &str, size: (u32, u32), me: EntityId) -> Self {
        let settings = Settings {
            language: Some(language.to_owned()),
            ..Settings::default()
        };
        Self {
            content,
            hud: HudView::new(content, &settings, size).expect("hud"),
            inventory: InventoryView::new(content, &settings, size).expect("inventory"),
            size,
            me,
        }
    }

    /// One frame, in the order of the game view.
    fn frame(&mut self, sim: &mut Simulation, events: &[InputEvent]) -> HudOutput {
        for e in events {
            self.hud.event(e);
            self.inventory.event(e);
        }
        let me = Some(self.me);
        self.inventory.set_treat_target(self.hud.treat_target());
        self.inventory.set_health_panel(self.hud.health_panel());
        let prefabs = &self.content.prefabs;
        let out = self.inventory.update(sim, me, prefabs, 1.0 / 60.0);
        if out.open_prosthetics {
            assert!(self.hud.open_prosthetics(sim, me));
        }
        let open = self.hud.window_open();
        self.inventory.set_health_window_open(open);
        self.hud.set_inventory_top(self.inventory.inventory_top());
        let camera = abyssal_render::world::Camera {
            position: [0.0; 2],
            zoom: 1.0,
            rotation: 0.0,
        };
        self.hud.update(
            sim,
            me,
            prefabs,
            &self.content.characters,
            &camera,
            self.size,
            [0.0; 2],
            (
                out.mouse_on_inventory,
                self.inventory.dragging(),
                self.inventory.slot_selected(),
            ),
            &|_| None,
            1.0 / 60.0,
        );
        self.hud.apply(sim, me);
        let _ = self.draw();
        out
    }

    fn draw(&mut self) -> UiDrawList {
        let mut list = UiDrawList::new(self.size);
        self.inventory.draw_characters(&mut list);
        self.hud.draw_health(&mut list);
        self.inventory.draw_health_panel(&mut list);
        self.inventory.draw_front_layer(&mut list);
        self.hud.draw_front(&mut list, false);
        let kind = self.inventory.cursor_kind();
        self.hud.draw_cursor(&mut list, kind, false);
        list
    }

    fn slot(&mut self, s: SlotRef) -> Rect {
        self.inventory.hud_mut().slot_rect(s).expect("a slot")
    }

    /// Drags from one point to another; the answer of the release.
    fn drag(&mut self, sim: &mut Simulation, from: [f32; 2], to: [f32; 2]) -> HudOutput {
        self.frame(sim, &[InputEvent::PointerMoved(from)]);
        self.frame(sim, &[button(true)]);
        self.frame(sim, &[InputEvent::PointerMoved(to)]);
        self.frame(sim, &[button(false)])
    }
}

fn button(pressed: bool) -> InputEvent {
    InputEvent::Button {
        button: MouseButton::Left,
        pressed,
    }
}

fn centre(r: Rect) -> [f32; 2] {
    r.center().map(|v| v as f32)
}

/// The slots of a type and what is in them.
fn slot_of(sim: &Simulation, id: EntityId, t: u32) -> (SlotRef, Option<EntityId>) {
    let store = sim.inventories().expect("inventories");
    let inv = store.character_inventory(id).expect("an inventory");
    let i = store.get(inv).expect("it");
    let k = (0..i.slots.len()).find(|&k| i.slot_type(k) == Some(t));
    let k = k.expect("a slot of the type");
    let s = SlotRef {
        inv: InvKey(inv.0),
        slot: k,
    };
    (s, i.slots[k].first().copied())
}

fn place_of(sim: &Simulation, item: EntityId) -> SlotRef {
    let store = sim.inventories().expect("inventories");
    let inv = store.parent(item).expect("carried");
    let slot = store.get(inv).expect("it").find_all(item)[0];
    SlotRef {
        inv: InvKey(inv.0),
        slot,
    }
}

fn limb(sim: &Simulation, id: EntityId, t: LimbType) -> (usize, bool) {
    let c = sim.snapshot().characters;
    let c = c.iter().find(|c| c.id == id).expect("the character");
    let l = c.limbs.iter().find(|l| l.limb_type == t).expect("the limb");
    (l.index, l.severed)
}

fn cut_off(sim: &mut Simulation, id: EntityId, t: LimbType) {
    let (l, _) = limb(sim, id, t);
    assert!(sim.try_sever_limb(id, l, 1.0, -1.0, false, false));
    sim.tick();
    assert!(limb(sim, id, t).1, "{t:?} is still there");
}

/// Every text of the window lies in it.
fn texts_fit(list: &UiDrawList, frame: Rect, text: &mut TextRenderer, about: &str) {
    for c in &list.cmds {
        let DrawCmd::Text {
            font,
            text: t,
            origin,
            scale,
            ..
        } = c
        else {
            continue;
        };
        if !frame.contains(*origin) {
            continue;
        }
        let (w, _) = text.measure(font, t).expect("a size");
        assert!(
            origin[0] + w * scale <= frame.right() as f32,
            "{about}: {t:?} sticks out of the window"
        );
    }
}

/// A lost forearm, an arm put on by dragging, in three languages and two
/// sizes; then taken off again.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
#[allow(clippy::print_stderr)]
fn an_arm_is_put_on_and_taken_off_with_the_mouse() {
    let content = load();
    let mut painter = Painter::from_env();
    let mut text = TextRenderer::new().expect("text");
    let mut round = round(&content);
    let me = round.info.crew[0];
    let sim = &mut round.sim;
    sim.set_controlled(Some(me));
    sim.set_character_input(me, Some(Default::default()));
    for _ in 0..60 {
        sim.tick();
    }
    let arm = sim
        .spawn_item_in_inventory(me, "prostheticbasicarm")
        .expect("an arm");
    let wrench = sim.spawn_item_in_inventory(me, "wrench").expect("a wrench");
    let hand = slot::RIGHT_HAND_PROSTHETIC;
    let (target, _) = slot_of(sim, me, hand);
    for language in ["English", "Russian", "German"] {
        let texts = TextStore::build(&content.text_files, language);
        let line = |k: &str| abyssal_l10n::unescape(texts.get(k).expect(k));
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let about = format!("{language}-{}", size.1);
            let mut s = Screen::new(&content, language, size, me);
            s.frame(sim, &[InputEvent::PointerMoved([5.0, 5.0])]);
            // Its equip button opens the window with the panel.
            let from = place_of(sim, arm);
            let b = s.inventory.hud_mut().equip_rect(from).expect("a button");
            s.frame(sim, &[InputEvent::PointerMoved(centre(b)), button(true)]);
            let out = s.frame(sim, &[button(false)]);
            assert!(out.open_prosthetics && s.hud.window_open());
            for _ in 0..3 {
                s.frame(sim, &[]);
            }
            let frame = s.hud.hud().window_frame().expect("the window");
            for t in [
                slot::HEALTH_INTERFACE,
                hand,
                slot::LEFT_HAND_PROSTHETIC,
                slot::RIGHT_LEG_PROSTHETIC,
                slot::LEFT_LEG_PROSTHETIC,
            ] {
                let r = s.slot(slot_of(sim, me, t).0);
                let inside = frame.contains([r.x as f32, r.y as f32])
                    && frame.contains([r.right() as f32, r.bottom() as f32]);
                assert!(inside, "{about}: {r:?} outside {frame:?}");
            }
            // The limb is still there: the slot says so and refuses.
            if limb(sim, me, LimbType::RightHand).1 {
                assert_eq!(sim.intact_prosthetic_slots(me) & hand, 0);
            } else {
                let to = centre(s.slot(target));
                s.frame(sim, &[InputEvent::PointerMoved(to)]);
                let list = s.draw();
                let shown = list.cmds.iter().any(|c| {
                    let wanted = line("slottype.prosthetic.limbintact");
                    let start: String = wanted.chars().take(12).collect();
                    matches!(c, DrawCmd::Text { text, .. } if text.contains(&start))
                });
                assert!(shown, "{about}: no tooltip");
                if let Some(p) = &mut painter {
                    p.save(&list, &format!("panel-intact-{about}"));
                }
                let from = centre(s.slot(from));
                let out = s.drag(sim, from, to);
                assert_eq!(out.sounds, [UiSound::PickItemFail], "{about}");
                assert_eq!(slot_of(sim, me, hand).1, None);
                cut_off(sim, me, LimbType::RightForearm);
                s.frame(sim, &[]);
            }
            // Put on: no sound of the inventory, the install sound instead.
            let from = centre(s.slot(from));
            let to = centre(s.slot(target));
            s.frame(sim, &[InputEvent::PointerMoved(to)]);
            let list = s.draw();
            texts_fit(&list, frame, &mut text, &about);
            let empty = line("slottype.prosthetic.tooltip");
            eprintln!("{about}: {empty}");
            if let Some(p) = &mut painter {
                p.save(&list, &format!("panel-empty-{about}"));
            }
            let out = s.drag(sim, from, to);
            assert!(out.sounds.is_empty(), "{about}: {:?}", out.sounds);
            assert_eq!(slot_of(sim, me, hand).1, Some(arm));
            sim.tick();
            let fitted = sim.prosthetic_events();
            assert!(
                matches!(fitted, [ProstheticEvent::Fitted { item, .. }] if *item == arm),
                "{fitted:?}"
            );
            let (l, severed) = limb(sim, me, LimbType::RightHand);
            assert!(!severed && sim.limb_replaced(me, l));
            assert_eq!(sim.intact_prosthetic_slots(me) & hand, 0);
            // The new hand holds things.
            assert!(sim.equip_item(me, wrench));
            for _ in 0..3 {
                s.frame(sim, &[InputEvent::PointerMoved([5.0, 5.0])]);
            }
            if let Some(p) = &mut painter {
                p.save(&s.draw(), &format!("panel-worn-{about}"));
            }
            // And off again, into a free pocket.
            let store = sim.inventories().expect("inventories");
            let inv = store.character_inventory(me).expect("mine");
            let i = store.get(inv).expect("it");
            let free = (0..i.slots.len())
                .find(|&k| i.slot_type(k) == Some(slot::ANY) && i.slots[k].is_empty())
                .expect("a free pocket");
            let pocket = SlotRef {
                inv: InvKey(inv.0),
                slot: free,
            };
            let (from, to) = (centre(s.slot(target)), centre(s.slot(pocket)));
            let out = s.drag(sim, from, to);
            assert_eq!(out.sounds, [UiSound::PickItem], "{about}");
            sim.tick();
            assert!(limb(sim, me, LimbType::RightHand).1, "the hand is gone");
            assert_eq!(slot_of(sim, me, hand).1, None);
        }
    }
    assert!(sim.character_alive(me));
}

/// A picture of a character alone through the real renderer.
pub(super) fn photograph(
    characters: abyssal_render::world::CharacterFrame,
    camera: abyssal_render::world::Camera,
    name: &str,
) {
    use abyssal_render::world::{TextureOptions, WorldFrame, render_offscreen};
    const SIZE: (u32, u32) = (800, 900);
    let gpu = std::env::var_os("ABYSSAL_SHOTS_GPU").is_some();
    let Some(folder) = std::env::var_os("ABYSSAL_SHOTS").filter(|_| gpu) else {
        return;
    };
    let frame = WorldFrame {
        scene: Default::default(),
        camera,
        lighting: false,
        chromatic_aberration: false,
        brightness: Vec::new(),
        light_power: Vec::new(),
        los: None,
        bodies: Vec::new(),
        hull_water: Vec::new(),
        door_open: Vec::new(),
        wall_damage: Vec::new(),
        particles: Default::default(),
        characters,
        dynamic_lights: Vec::new(),
        screen: Default::default(),
        gap_glows: Vec::new(),
        halos: Vec::new(),
        debug_lines: Vec::new(),
        sub_offsets: Vec::new(),
        sub_shades: Vec::new(),
        electrical_arcs: Vec::new(),
        level: None,
        water: Default::default(),
        light: Default::default(),
    };
    let gpu = abyssal_render::GpuContext::headless().expect("Vulkan GPU");
    let format = abyssal_render::wgpu::TextureFormat::Rgba8Unorm;
    let rgba = render_offscreen(&gpu, format, TextureOptions::default(), &frame, SIZE);
    let path = Path::new(&folder).join(format!("{name}.png"));
    let color = image::ExtendedColorType::Rgba8;
    image::save_buffer(path, &rgba.expect("picture"), SIZE.0, SIZE.1, color).expect("png");
}

/// Each prosthesis is drawn on its own side only, hides the limbs it stands
/// for, and its numbers count once.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
#[allow(clippy::print_stderr)]
fn a_prosthesis_is_on_one_side() {
    let content = load();
    let mut round = round(&content);
    let me = round.info.crew[0];
    let sim = &mut round.sim;
    for _ in 0..30 {
        sim.tick();
    }
    let root = content.install_root.clone();
    let resolver = CaseInsensitiveResolver::new();
    let mut views = CharacterViews::new(Box::new(move |raw| {
        resolver.resolve(&root.join(raw)).map(|r| r.path)
    }));
    let mut sprites = |sim: &Simulation, picture: Option<&str>| {
        let mut characters = sim.snapshot().characters;
        characters.retain(|c| c.id == me);
        let camera = abyssal_render::world::Camera {
            position: characters[0].collider.position,
            zoom: 4.0,
            rotation: 0.0,
        };
        let mut frame = views.frame(
            &content.characters,
            &FrameInputs {
                characters: &characters,
                alpha: 1.0,
                skin: &|_| None,
                invisible: &|_| false,
                ticks: 1,
                dt: 1.0 / 60.0,
                view: ViewRect::of(&camera, (1920, 1080)),
                zoom: camera.zoom,
                hull_ambient: &|_| None,
                items: &content.prefabs.items,
                focused: None,
                lights: None,
                holds: &|_, _, _, _| false,
            },
        );
        frame.textures = views.textures().to_vec();
        let n = frame.sorted.len() + frame.deferred_sprites.len() + frame.deferred_meshes.len();
        if let Some(name) = picture {
            photograph(frame, camera, name);
        }
        n
    };
    let whole = sprites(sim, Some("whole"));
    cut_off(sim, me, LimbType::RightForearm);
    cut_off(sim, me, LimbType::LeftLeg);
    // Until they have faded they are still drawn; the worn ones say enough.
    let stat = |sim: &Simulation, name: &str| {
        let world = sim.world();
        let e = world.resource::<abyssal_sim::sim::EntityIndex>().get(me);
        abyssal_sim::sim::info::skills::stat_value(world, e.expect("me"), name)
    };
    let before = [stat(sim, "aimwobble"), stat(sim, "walkingspeed")];
    for (kind, t) in [
        ("hook", slot::RIGHT_HAND_PROSTHETIC),
        ("woodenleg", slot::LEFT_LEG_PROSTHETIC),
    ] {
        let item = sim.spawn_item_in_inventory(me, kind).expect(kind);
        let (to, _) = slot_of(sim, me, t);
        let inv = abyssal_sim::sim::inventory::InvId(to.inv.0);
        assert!(sim.put_item_at(inv, to.slot, item, PutOptions::plain(Some(me))));
        sim.tick();
    }
    for _ in 0..30 {
        sim.tick();
    }
    let after = [stat(sim, "aimwobble"), stat(sim, "walkingspeed")];
    assert!(
        (after[0] - before[0] - 0.5).abs() < 1e-4,
        "{before:?} {after:?}"
    );
    assert!(
        (after[1] - before[1] + 0.2).abs() < 1e-4,
        "{before:?} {after:?}"
    );
    let worn = sim.snapshot().characters;
    let worn = &worn.iter().find(|c| c.id == me).expect("me").worn;
    for w in worn {
        let p = &content.prefabs.items[w.prefab];
        if p.identifier == "hook" || p.identifier == "woodenleg" {
            assert_eq!(p.wearables.len(), 2);
            let on: Vec<_> = p.worn_parts(w.slots).flat_map(|d| &d.sprites).collect();
            assert_eq!(on.len(), 2, "one side of the {}", p.identifier);
            let side = if p.identifier == "hook" {
                "Right"
            } else {
                "Left"
            };
            assert!(
                on.iter()
                    .all(|s| { s.limb.is_some_and(|l| format!("{l:?}").starts_with(side)) })
            );
        }
    }
    let fitted = sprites(sim, Some("hook-and-wooden-leg"));
    eprintln!("{whole} sprites whole, {fitted} with hook and wooden leg");
    assert!(fitted > 0);
}

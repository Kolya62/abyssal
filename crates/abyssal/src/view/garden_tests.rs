// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A room with plants and a research station on the install: the vines are
//! drawn, and the interfaces show what the simulation holds
//! (`growables.md` §14–§16, `genetics.md` §6, §7). Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin abyssal garden_tests
//! -- --ignored`; `ABYSSAL_SHOTS=<folder>` writes the interfaces,
//! `ABYSSAL_SHOTS_GPU=1` the room.

use abyssal_l10n::TextStore;
use abyssal_platform::GameInstall;
use abyssal_render::world::characters::FRAME_TEXTURE_BASE;
use abyssal_render::world::{AntiAliasing, ImageQuality, TextureOptions, render_offscreen_as};
use abyssal_sim::sim::inventory::PutOptions;
use abyssal_ui::Rect;
use abyssal_ui::hud::machines::PanelKind;

use super::super::cpu_paint::Painter;
use super::super::inventory::InventoryView;
use super::super::machines::MachineView;
use super::install_tests::{build, setup};
use super::*;

/// Size of the pictures of a room.
const SIZE: (u32, u32) = (1600, 800);

/// Planter, seed and the vines it is grown to (0: all).
const BEDS: [(&str, &str, usize); 5] = [
    ("smallplanter", "creepingorangevineseed", 0),
    ("smallplanter", "tobaccovineseed", 0),
    ("largeplanter", "raptorbaneseed", 0),
    ("largeplanter", "saltvineseed", 9),
    ("largeplanter", "banana", 0),
];

/// A submarine of one room with the beds, lamps and a research station.
fn room(content: &Content, folder: &Path) -> PathBuf {
    let wall = content
        .prefabs
        .structures
        .iter()
        .find(|s| s.body && s.identifier.contains("wall"))
        .expect("a wall");
    let mut items = String::new();
    for (k, (planter, _, _)) in BEDS.iter().enumerate() {
        let x = 100 + k * 260;
        items += &format!(
            r#"<Item ID="{}" name="" identifier="{planter}" rect="{x},-136,64,64"><Holdable attached="true"/></Item>
               <Item ID="{}" name="" identifier="growlight" rect="{x},180,100,24"><Holdable attached="true"/></Item>"#,
            10 + k,
            20 + k,
        );
    }
    let xml = format!(
        r#"<Submarine name="Garden" gameversion="1.15.40.0" type="Player">
          <Hull ID="1" rect="0,200,1700,400"/>
          <Structure ID="2" name="" identifier="{0}" rect="-16,-200,1732,32"/>
          <Structure ID="3" name="" identifier="{0}" rect="-16,232,1732,32"/>
          <WayPoint ID="4" x="60" y="-142" spawn="Human"/>
          <Item ID="30" name="" identifier="op_researchterminal" rect="1430,-52,247,148"/>
          {items}
        </Submarine>"#,
        wall.identifier
    );
    let path = folder.join("Garden.sub");
    let packed = abyssal_formats::save::write::gzip(xml.as_bytes());
    std::fs::write(&path, packed).expect("sub");
    path
}

/// Items with a component, from left to right.
fn items_with(sim: &Simulation, is: &dyn Fn(EntityId) -> bool) -> Vec<EntityId> {
    let mut found: Vec<(i32, EntityId)> = sim
        .item_draw_states()
        .iter()
        .filter(|s| is(s.id))
        .map(|s| (s.rect.x, s.id))
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, id)| id).collect()
}

fn grow(sim: &mut Simulation) -> Vec<(EntityId, EntityId)> {
    let pots = items_with(sim, &|i| sim.planter(i).is_some());
    let beds: Vec<(EntityId, EntityId)> = BEDS
        .iter()
        .zip(pots)
        .map(|((_, seed, _), pot)| {
            let seed = sim.spawn_item_in_container(pot, 0, seed).expect("a seed");
            (pot, seed)
        })
        .collect();
    // Nobody dies of the lamps, which have no power here.
    for &(_, seed) in &beds {
        sim.edit_plant(seed, |p| p.props.not_enough_light_damage = 0.0);
    }
    sim.garden_mut().speed = 100.0;
    for _ in 0..400 {
        for (&(pot, seed), (_, _, vines)) in beds.iter().zip(&BEDS) {
            let p = sim.plant(seed).expect("a plant");
            let level = [
                (p.props.too_dry + p.props.overwater) * 50.0,
                (p.props.underfertilized + p.props.overfertilized) * 50.0,
            ];
            if *vines == 0 || p.vines.len() < *vines {
                sim.edit_planter(pot, |x| {
                    x.set_water(level[0]);
                    x.set_fertilizer(level[1]);
                });
            } else {
                // Nobody cared for this one.
                sim.edit_planter(pot, |x| x.set_water(0.0));
                sim.edit_plant(seed, |p| p.set_health(0.0));
            }
        }
        (0..30).for_each(|_| sim.tick());
        if beds.iter().all(|&(_, s)| {
            sim.plant(s).is_some_and(|p| {
                let full = p.vines.iter().all(|v| v.step >= 2.0 || p.decayed);
                full && (p.grown || p.decayed)
            })
        }) {
            break;
        }
    }
    sim.garden_mut().speed = 1.0;
    beds
}

pub(super) fn language(name: &str) -> Settings {
    Settings {
        language: Some(name.to_owned()),
        ..Settings::default()
    }
}

/// The interface of the item the character has selected.
pub(super) fn picture(
    content: &Content,
    sim: &mut Simulation,
    me: EntityId,
    (lang, size): (&str, (u32, u32)),
    painter: &mut Option<Painter>,
    name: &str,
) -> (PanelKind, UiDrawList) {
    let settings = language(lang);
    let mut machines = MachineView::new(content, &settings, size).expect("machines");
    let mut inventory = InventoryView::new(content, &settings, size).expect("inventory");
    let area = Rect::new(0, 61, size.0 as i32, size.1 as i32 - 172);
    for _ in 0..4 {
        machines.update(sim, Some(me), &content.prefabs, area, 2.0);
        inventory.set_machine_context(machines.embedded(), machines.frames());
        inventory.update(sim, Some(me), &content.prefabs, 0.02);
    }
    let mut list = UiDrawList::new(size);
    inventory.draw_characters(&mut list);
    machines.draw(&mut list);
    inventory.draw_windows(&mut list);
    machines.draw_overlays(&mut list, &mut inventory);
    if let Some(p) = painter {
        p.save(&list, name);
    }
    let kind = machines.shown().expect("an interface");
    (kind, list)
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn plants_and_genes_are_shown() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let folder = std::env::temp_dir().join(format!("abyssal-garden-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch");
    let mut run = setup(false, false);
    run.setup.sub = room(&content, &folder);
    let mut loaded = build(&content, &run);
    let _ = std::fs::remove_dir_all(&folder);
    let beds = grow(&mut loaded.sim);
    for (&(_, seed), (_, name, vines)) in beds.iter().zip(&BEDS) {
        let p = loaded.sim.plant(seed).expect("a plant");
        eprintln!("{name}: {} vines, dead: {}", p.vines.len(), p.decayed);
        assert!(if *vines == 0 { p.grown } else { p.decayed });
    }
    vines(&content, &mut loaded);

    // The interfaces.
    let mut painter = Painter::from_env();
    let sim = &mut loaded.sim;
    let me = loaded.crew[0];
    let give = |sim: &mut Simulation, kind: &str, condition: f32| {
        let i = sim.spawn_item_in_inventory(me, kind).expect("an item");
        sim.set_item_condition(i, condition);
        i
    };
    let genes = [
        give(sim, "geneticmaterialcrawler", 40.0),
        give(sim, "geneticmaterialcrawler", 80.0),
    ];
    let lab = items_with(sim, &|i| sim.deconstructor(i).is_some())[0];
    let input = sim.inventories().expect("inventories").owned_by(lab)[0];
    for (slot, g) in genes.into_iter().enumerate() {
        assert!(sim.put_item_at(input, slot, g, PutOptions::plain(None)));
    }
    for lang in ["Russian", "English", "German"] {
        let texts = content.texts.store(lang);
        let text = |k: &str| abyssal_l10n::unescape(texts.get(k).expect("a text"));
        for size in [(1920, 1080), (1280, 720)] {
            let at = (lang, size);
            sim.select_item(me, Some(lab));
            let name = format!("research_{lang}_{}", size.1);
            let (kind, _) = picture(&content, sim, me, at, &mut painter, &name);
            let PanelKind::Deconstructor(m) = kind else {
                panic!("{kind:?}");
            };
            assert_eq!(m.button_text, text("researchstation.refine"));
            assert!(
                m.button_enabled && !m.info_text.contains('['),
                "{}",
                m.info_text
            );
            // A grown plant and a dead one.
            for (bed, seen) in [(0, "grown"), (3, "dead")] {
                sim.select_item(me, Some(beds[bed].0));
                let name = format!("planter_{seen}_{lang}_{}", size.1);
                let (kind, _) = picture(&content, sim, me, at, &mut painter, &name);
                let PanelKind::Planter(m) = kind else {
                    panic!("{kind:?}");
                };
                let plant = m.plant.expect("a plant");
                assert_eq!((plant.grown, plant.decayed), (bed == 0, bed == 3));
                assert!(!plant.name.is_empty() && plant.icon.is_some());
            }
            goggles(&content, sim, beds[0].0, at, &mut painter);
        }
    }
}

/// What the goggles tell.
fn goggles(
    content: &Content,
    sim: &mut Simulation,
    pot: EntityId,
    (lang, size): (&str, (u32, u32)),
    painter: &mut Option<Painter>,
) {
    use abyssal_ui::hud::character::plant_info;
    use abyssal_ui::hud::inventory::HudTexts;
    struct Texts(TextStore);
    impl HudTexts for Texts {
        fn text(&self, tag: &str) -> Option<String> {
            self.0.get(tag).map(abyssal_l10n::unescape)
        }
    }
    let texts = Texts(content.texts.store(lang));
    let info = super::super::plant_info::read(sim, pot, &content.prefabs, &texts).expect("info");
    let plant = info.plant.as_ref().expect("a plant");
    assert!(plant.grown && plant.rate > 0.0 && plant.products.len() == 2);
    let resources = abyssal_ui::UiResources {
        styles: Arc::clone(&content.styles),
        fonts: Arc::clone(&content.fonts),
        install_root: Arc::from(content.install_root.as_path()),
        language: lang.to_owned(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    let mut ui = abyssal_ui::Ui::new(resources, size).expect("ui");
    let mut list = UiDrawList::new(size);
    plant_info::draw(&mut ui, &mut list, &info, &texts);
    if let Some(p) = painter {
        p.save(&list, &format!("goggles_{lang}_{}", size.1));
    }
}

/// The room with its plants, through the real renderer.
fn vines(content: &Content, loaded: &mut Loaded) {
    let sim = &loaded.sim;
    let root = content.install_root.clone();
    let resolver = CaseInsensitiveResolver::new();
    let mut views = CharacterViews::new(Box::new(move |raw| {
        resolver.resolve(&root.join(raw)).map(|r| r.path)
    }));
    let origin = loaded.sub_positions[0];
    let camera = abyssal_render::world::Camera {
        position: origin,
        zoom: 0.9,
        rotation: 0.0,
    };
    let items = loaded.items.frame(
        sim,
        &content.prefabs,
        &super::super::items::FrameInputs {
            bodies: &[],
            doors: &[],
            controlled: None,
            interaction: None,
            time: 0.0,
            held: &[],
            turrets: &Default::default(),
            projectiles: &Default::default(),
            debug_wiring: false,
            fresh: true,
            view_centre: camera.position,
            focus: &[],
            pull: None,
        },
        &mut |p| views.register_texture(p),
    );
    let textures = views.textures().to_vec();
    let of_plants = |name: &str| {
        items
            .back
            .iter()
            .filter(|s| {
                s.texture
                    .checked_sub(FRAME_TEXTURE_BASE)
                    .and_then(|i| textures.get(i as usize))
                    .is_some_and(|t| t.display().to_string().ends_with(name))
            })
            .count()
    };
    let grown: usize = sim.plants().iter().map(|p| p.plant.vines.len()).sum();
    assert_eq!(of_plants("branches.png"), grown);
    assert_eq!(of_plants("branches_overlay.png"), grown);
    room_picture(&loaded.scene, items, textures, camera, "garden");
}

/// With `ABYSSAL_SHOTS_GPU` and `ABYSSAL_SHOTS`: a picture of the scene with
/// these items, unlit.
pub(super) fn room_picture(
    scene: &Arc<abyssal_render::world::WorldScene>,
    items: super::super::items::ItemFrame,
    textures: Vec<Arc<Path>>,
    camera: abyssal_render::world::Camera,
    name: &str,
) {
    let gpu = std::env::var_os("ABYSSAL_SHOTS_GPU").is_some();
    let Some(folder) = std::env::var_os("ABYSSAL_SHOTS").filter(|_| gpu) else {
        return;
    };
    let mut characters = abyssal_render::world::CharacterFrame {
        textures,
        ..Default::default()
    };
    items.merge_into(&mut characters);
    let frame = WorldFrame {
        scene: Arc::clone(scene),
        camera,
        lighting: false,
        chromatic_aberration: false,
        brightness: vec![1.0; scene.lights.len()],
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
    let quality = |anti_aliasing| ImageQuality {
        anti_aliasing,
        ..ImageQuality::default()
    };
    let folder = PathBuf::from(folder);
    let color = image::ExtendedColorType::Rgba8;
    for (kind, end) in [(AntiAliasing::Off, ""), (AntiAliasing::Smaa, "_smaa")] {
        let options = TextureOptions::default();
        let images = render_offscreen_as(&gpu, format, options, quality(kind), &[&frame], SIZE);
        let image = images.expect("pictures").pop().expect("a picture");
        let path = folder.join(format!("{name}{end}.png"));
        image::save_buffer(path, &image, SIZE.0, SIZE.1, color).expect("png");
    }
}

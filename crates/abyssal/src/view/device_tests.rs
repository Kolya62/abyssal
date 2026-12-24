// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The devices of Home & Harbor on the install: the control panel of
//! turrets works a real turret, the rocket's button launches
//! (`docs/specs/home-harbor/08-devices.md` §5, §6). Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin abyssal
//! device_tests -- --ignored`; `ABYSSAL_SHOTS=<folder>` writes pictures.

use abyssal_platform::GameInstall;
use abyssal_ui::hud::machines::PanelKind;

use super::super::cpu_paint::Painter;
use super::garden_tests::{language, picture, room_picture};
use super::install_tests::{build, setup};
use super::*;

/// A raft with a turret, its battery and loader, the panel that turns it,
/// and the computer that launches the rocket.
fn raft(content: &Content, folder: &Path) -> PathBuf {
    let mut walls = content.prefabs.structures.iter();
    let wall = walls.find(|s| s.body && s.identifier.contains("wall"));
    let wall = &wall.expect("a wall").identifier;
    let xml = format!(
        r#"<Submarine name="Raft" gameversion="1.15.40.0" type="Player">
          <Hull ID="1" rect="0,200,1700,400"/>
          <Structure ID="2" name="" identifier="{wall}" rect="-16,-200,1732,32"/>
          <Structure ID="3" name="" identifier="{wall}" rect="-16,232,1732,32"/>
          <WayPoint ID="4" x="260" y="-142" spawn="Human"/>
          <Item ID="10" name="" identifier="coilgun" rect="600,360,144,136" linked="11">
            <Turret rotationlimits="180,360"/>
            <ConnectionPanel><input name="power_in"><link w="20" i="0"/></input>
              <input name="position_in"><link w="21" i="0"/></input>
              <input name="trigger_in"><link w="22" i="0"/></input></ConnectionPanel></Item>
          <Item ID="11" name="" identifier="coilgunloader" rect="700,0,93,177" linked="10"/>
          <Item ID="12" name="" identifier="supercapacitor" rect="900,0,64,96">
            <PowerContainer charge="20"/>
            <ConnectionPanel><output name="power_out"><link w="20" i="1"/></output></ConnectionPanel></Item>
          <Item ID="13" name="" identifier="turretcontrolpanel" rect="200,-60,20,12">
            <Holdable attached="true"/>
            <ConnectionPanel><output name="rotation_out"><link w="21" i="1"/></output>
              <output name="trigger_out"><link w="22" i="1"/></output></ConnectionPanel></Item>
          <Item ID="14" name="" identifier="launchcontrolcomputer" rect="300,-30,64,135"/>
          <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
          <Item ID="21" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
          <Item ID="22" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
        </Submarine>"#
    );
    let path = folder.join("Raft.sub");
    let packed = abyssal_formats::save::write::gzip(xml.as_bytes());
    std::fs::write(&path, packed).expect("sub");
    path
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_panel_works_a_turret_and_the_rocket_launches() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let folder = std::env::temp_dir().join(format!("abyssal-raft-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch");
    let mut run = setup(false, false);
    run.setup.sub = raft(&content, &folder);
    let mut loaded = build(&content, &run);
    let _ = std::fs::remove_dir_all(&folder);
    let (sim, me) = (&mut loaded.sim, loaded.crew[0]);
    let named = |sim: &Simulation, name: &str| {
        let prefab = sim.prefab_index(name).expect("a prefab");
        let states = sim.item_draw_states();
        states.iter().find(|s| s.prefab == prefab).expect(name).id
    };
    let [turret, loader, panel, computer] = [
        "coilgun",
        "coilgunloader",
        "turretcontrolpanel",
        "launchcontrolcomputer",
    ]
    .map(|n| named(sim, n));
    assert!(
        sim.spawn_item_in_container(loader, 0, "coilgunammobox")
            .is_some()
    );
    let part = |name: &str, item: &str| {
        let p = content
            .prefabs
            .item(item)
            .map(|i| &content.prefabs.items[i]);
        let mut all = p.expect("a prefab").components.iter();
        all.position(|c| c.name.eq_ignore_ascii_case(name))
            .expect(name)
    };
    let k = part("turretcontrolpanel", "turretcontrolpanel");
    assert!(sim.select_item(me, Some(panel)), "the panel is in reach");
    // The knob is turned to the upper right: the turret follows.
    sim.turn_gun_panel(panel, k, 45.0, me);
    for _ in 0..240 {
        sim.work_gun_panel(panel, k, false, me);
        sim.tick();
    }
    let t = sim.turret_state(turret).expect("a turret");
    let off = (t.rotation.to_degrees() - 315.0).rem_euclid(360.0);
    assert!(!(2.0..358.0).contains(&off), "{}°", t.rotation.to_degrees());
    sim.take_weapon_events();
    let full = sim.gun_panel(panel, k).expect("a view");
    let mut shots = 0;
    for _ in 0..120 {
        sim.work_gun_panel(panel, k, true, me);
        sim.tick();
        use abyssal_sim::sim::weapons::WeaponEvent as E;
        let is = |e: &E| matches!(e, E::Fired { item, .. } if *item == turret);
        shots += sim.take_weapon_events().iter().filter(|e| is(e)).count();
    }
    let v = sim.gun_panel(panel, k).expect("a view");
    eprintln!("{shots} shots, {full:?} {v:?}");
    assert!(shots > 3);
    assert!(full.ready && full.charge.is_some_and(|(rate, any)| rate > 0.9 && any));
    // The shots have taken something from the battery.
    let rate = |v: &abyssal_sim::sim::misc_items::gun_panel::GunPanelView| v.charge.map(|c| c.0);
    assert!(rate(&v) < rate(&full));
    // Without a finger on the button it stops.
    for _ in 0..30 {
        sim.tick();
    }
    sim.take_weapon_events();
    for _ in 0..60 {
        sim.tick();
    }
    let after = sim.take_weapon_events();
    use abyssal_sim::sim::weapons::WeaponEvent as E;
    assert!(
        !after.iter().any(|e| matches!(e, E::Fired { .. })),
        "{after:?}"
    );

    // Every line of a turret has its pictures and sounds, too.
    let files = |name: &str| {
        let p = content
            .prefabs
            .item(name)
            .map(|i| &content.prefabs.items[i]);
        let mut all = p.expect("a prefab").components.iter();
        let line = all.find(|c| c.name.eq_ignore_ascii_case("linedrawer"));
        let children = &line.expect("a line").element.children;
        let mut files = Vec::new();
        for c in children {
            files.extend(c.attr("texture").or(c.attr("file")).map(PathBuf::from));
        }
        files
    };
    for (name, count) in [("cuttinglaserturret", 1), ("torpedolauncher", 4)] {
        let files = files(name);
        assert_eq!(files.len(), count, "{name}: {files:?}");
        assert!(files.iter().all(|f| f.is_file()), "{name}: {files:?}");
    }
    let mut painter = Painter::from_env();
    let launch = part("launchbutton", "launchcontrolcomputer");
    for lang in ["Russian", "English", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            for (item, name) in [(panel, "gunpanel"), (computer, "rocket")] {
                assert!(sim.select_item(me, Some(item)), "{name} is in reach");
                let name = format!("{name}_{lang}_{}", size.1);
                let at = (lang, size);
                let (kind, _) = picture(&content, sim, me, at, &mut painter, &name);
                match kind {
                    PanelKind::GunPanel(m) => {
                        assert!(m.knob.iter().all(Option::is_some) && m.charge.is_some());
                        assert!(!m.label.is_empty() && !m.button.contains('.'), "{m:?}");
                    }
                    PanelKind::Launch(m) => assert!(!m.launched && !m.tooltip.is_empty()),
                    other => panic!("{other:?}"),
                }
            }
        }
    }
    assert!(sim.select_item(me, Some(computer)));
    assert!(sim.launch(computer, launch, me) && sim.launched(computer, launch));
    let left = sim.interaction(me).expect("a character").selected;
    assert_eq!(left, None, "it lets go of the computer");
}

/// A room with a fabricator, a cabinet beside it and more of them.
fn workshop(content: &Content, folder: &Path) -> PathBuf {
    let mut walls = content.prefabs.structures.iter();
    let wall = walls.find(|s| s.body && s.identifier.contains("wall"));
    let wall = &wall.expect("a wall").identifier;
    let cabinets: String = (0..4)
        .map(|n| {
            // At different heights: their links can be told apart.
            let (x, y) = (700 + n * 130, 170 - (n * 73) % 200);
            format!(
                r#"<Item ID="{}" name="" identifier="mediumsteelcabinet" rect="{x},{y},96,144"/>"#,
                20 + n
            )
        })
        .collect();
    let xml = format!(
        r#"<Submarine name="Shop" gameversion="1.15.40.0" type="Player">
          <Hull ID="1" rect="0,200,2700,400"/>
          <Structure ID="2" name="" identifier="{wall}" rect="-16,-200,2732,32"/>
          <Structure ID="3" name="" identifier="{wall}" rect="-16,232,2732,32"/>
          <WayPoint ID="4" x="260" y="-142" spawn="Human"/>
          <Item ID="10" name="" identifier="fabricator" rect="400,0,192,176"/>
          <Item ID="11" name="" identifier="medcabinet" rect="200,0,64,64"/>
          <Item ID="12" name="" identifier="mediumsteelcabinet" rect="2500,0,96,144"/>
          {cabinets}
        </Submarine>"#
    );
    let path = folder.join("Shop.sub");
    let packed = abyssal_formats::save::write::gzip(xml.as_bytes());
    std::fs::write(&path, packed).expect("sub");
    path
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_link_tool_joins_cabinets_and_machines() {
    use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
    use abyssal_sim::sim::misc_items::link_tool::LinkRefusal;
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let folder = std::env::temp_dir().join(format!("abyssal-shop-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch");
    let mut run = setup(false, false);
    run.setup.sub = workshop(&content, &folder);
    let mut loaded = build(&content, &run);
    let _ = std::fs::remove_dir_all(&folder);
    let (sim, me) = (&mut loaded.sim, loaded.crew[0]);
    sim.set_controlled(Some(me));
    sim.set_character_input(me, Some(Default::default()));
    assert_eq!(sim.linkable_items(me), None, "no tool yet");
    let tools = content.prefabs.items.iter();
    let tool = { tools }
        .find(|p| {
            let mut all = p.components.iter();
            all.any(|c| c.name.eq_ignore_ascii_case("linktoolcomponent"))
        })
        .expect("the tool is in the content");
    let tool = sim
        .spawn_item_in_inventory(me, &tool.identifier)
        .expect("a tool");
    assert!(sim.equip_item(me, tool));
    sim.tick();
    let of = |sim: &Simulation, name: &str| {
        let prefab = sim.prefab_index(name).expect("a prefab");
        let all = sim.linkable_items(me).expect("the tool is in hand");
        let mut found: Vec<_> = all
            .into_iter()
            .filter(|t| crate::view::machines::prefab_index(sim, t.item) == Some(prefab))
            .collect();
        found.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]));
        found
    };
    let [maker, medical] = ["fabricator", "medcabinet"].map(|n| of(sim, n)[0].clone());
    let cabinets = of(sim, "mediumsteelcabinet");
    assert_eq!(cabinets.len(), 5);
    let far = cabinets[4].item;
    let link = |sim: &mut Simulation, a, b| sim.link_items(me, a, b);
    assert_eq!(link(sim, medical.item, maker.item), Err(LinkRefusal::Unfit));
    assert_eq!(link(sim, maker.item, far), Err(LinkRefusal::TooFar));
    for c in &cabinets[1..3] {
        assert_eq!(link(sim, c.item, maker.item), Ok(true));
    }

    // With the mouse: the machine, then the first cabinet.
    let view = |lang: &str, size| {
        crate::view::hud::HudView::new(&content, &language(lang), size).expect("a view")
    };
    let mut hud = view("English", (1920, 1080));
    let mut painter = Painter::from_env();
    let mut press = |sim: &mut Simulation, at: Option<[f32; 2]>| {
        let key = KeyState {
            hit: at.is_some(),
            held: at.is_some(),
        };
        let input = InteractionInput {
            aim: key,
            shoot: key,
            ..InteractionInput::default()
        };
        sim.set_interaction_input(me, input);
        if at.is_some() {
            sim.set_character_cursor(me, at);
        }
        hud.update_link_tool(sim, Some(me), &content.prefabs, false, 0.3)
    };
    assert_eq!(press(sim, None), None);
    assert_eq!(
        press(sim, Some(maker.at)),
        Some(abyssal_ui::UiSound::Select)
    );
    assert_eq!(press(sim, None), None);
    let first = cabinets[0].clone();
    assert_eq!(
        press(sim, Some(first.at)),
        Some(abyssal_ui::UiSound::Increase)
    );
    let (links, together) = sim.changed_links(maker.item).expect("changed");
    assert!(links.contains(&first.item) && links.len() == 3 && together);
    let (back, together) = sim.changed_links(first.item).expect("changed");
    assert!(back == [maker.item] && together);
    // Three are the most; one less, and it goes again.
    let full = Err(LinkRefusal::Full(maker.item, 3));
    assert_eq!(link(sim, cabinets[3].item, maker.item), full);
    assert_eq!(link(sim, first.item, maker.item), Ok(false));
    assert_eq!(sim.changed_links(first.item).expect("changed").0, []);
    assert_eq!(link(sim, cabinets[3].item, maker.item), Ok(true));

    // The links in the room, near and far, with a cabinet under the mouse.
    let scene = Arc::clone(&loaded.scene);
    let resolver = CaseInsensitiveResolver::new();
    let root = content.install_root.clone();
    let resolve = move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
    let mut views = CharacterViews::new(Box::new(resolve));
    sim.set_character_cursor(me, Some(first.at));
    sim.set_interaction_input(me, InteractionInput::default());
    hud.update_link_tool(sim, Some(me), &content.prefabs, false, 0.3);
    for zoom in [0.8, 2.0] {
        let camera = abyssal_render::world::Camera {
            position: [maker.at[0] + 200.0, maker.at[1]],
            zoom,
            rotation: 0.0,
        };
        let inputs = crate::view::items::FrameInputs {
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
        };
        let items = &mut loaded.items;
        let mut frame = items.frame(sim, &content.prefabs, &inputs, &mut |p| {
            views.register_texture(p)
        });
        let before = [frame.back.len(), frame.front.len()];
        hud.add_links(items, &content.prefabs, &|p| p, &mut frame, &mut |p| {
            views.register_texture(p)
        });
        let new = &frame.front[before[1]..];
        let white = |s: &&abyssal_render::world::characters::CharacterSprite| {
            s.texture == abyssal_render::world::WHITE_TEXTURE
        };
        // Three links, named by both ends: a line and two marks each time.
        assert_eq!(new.iter().filter(white).count(), 18);
        let tinted = frame.back.len() - before[0] + new.len() - 18;
        assert!(tinted > 0, "the cabinet under the mouse is tinted");
        let name = format!("link_world_{}", (zoom * 10.0) as i32);
        room_picture(&scene, frame, views.textures().to_vec(), camera, &name);
    }

    // The hints, the longest ones too.
    for lang in ["Russian", "English", "German"] {
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let mut hud = view(lang, size);
            let zoom = size.1 as f32 / 900.0;
            let camera = abyssal_ui::hud::character::model::HudCamera {
                position: [maker.at[0] + 200.0, maker.at[1]],
                zoom,
                rotation: 0.0,
                screen: [size.0 as f32, size.1 as f32],
            };
            for (name, chosen) in [("tip", false), ("linking", true)] {
                let free = InteractionInput::default();
                let key = KeyState {
                    hit: true,
                    held: true,
                };
                let input = InteractionInput {
                    aim: key,
                    shoot: key,
                    ..free
                };
                sim.set_character_cursor(me, Some(maker.at));
                sim.set_interaction_input(me, if chosen { input } else { free });
                hud.update_link_tool(sim, Some(me), &content.prefabs, false, 0.3);
                sim.set_character_cursor(me, Some(first.at));
                sim.set_interaction_input(me, InteractionInput::default());
                hud.update_link_tool(sim, Some(me), &content.prefabs, false, 0.3);
                let mouse = camera.to_screen(first.at);
                let mut list = UiDrawList::new(size);
                let hint = hud.draw_link_tool(&mut list, &camera, mouse);
                let hint = hint.expect("the tool is in hand");
                assert!(
                    !hint.is_empty() && !hint.contains("[[") && !hint.contains("[item"),
                    "{hint}"
                );
                if let Some(p) = &mut painter {
                    p.save(&list, &format!("link_{name}_{lang}_{}", size.1));
                }
            }
        }
    }
}

/// A blueprint is aimed: the thing is seen where it would go, with what is
/// in its way; it is put up and taken back.
#[test]
#[ignore = "needs the game install with the DLC (ABYSSAL_GAME_DIR)"]
fn a_blueprint_is_aimed_and_put_up() {
    use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let folder = std::env::temp_dir().join(format!("abyssal-plan-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch");
    let mut run = setup(false, false);
    run.setup.sub = workshop(&content, &folder);
    let mut loaded = build(&content, &run);
    let _ = std::fs::remove_dir_all(&folder);
    let scene = Arc::clone(&loaded.scene);
    let (sim, me) = (&mut loaded.sim, loaded.crew[0]);
    sim.set_controlled(Some(me));
    sim.set_character_input(me, Some(Default::default()));
    let book = sim.spawn_item_in_inventory(me, "devicecatalog");
    let book = book.expect("a catalog");
    let c = sim.catalog(book).expect("a catalog");
    let wanted = |o: &abyssal_content::home_harbor::catalogs::Offer| !o.rules.on_floor;
    let offer = c.offers.iter().position(wanted).expect("for a wall");
    let plan = sim.give_blueprint(me, book, offer).expect("a blueprint");
    assert!(sim.hold_item(me, plan));
    let at = sim.npc_position(me).expect("somebody");
    let input = |shoot: bool| InteractionInput {
        aim: KeyState {
            hit: false,
            held: true,
        },
        shoot: KeyState {
            hit: shoot,
            held: shoot,
        },
        ..InteractionInput::default()
    };
    // Where it fits, and where something is in its way.
    let (mut free, mut blocked) = (None, None);
    for step in 0..80 {
        let by = [
            (step % 10) as f32 * 30.0 - 135.0,
            (step / 10) as f32 * 24.0 - 60.0,
        ];
        let cursor = [at[0] + by[0], at[1] + by[1]];
        sim.set_character_cursor(me, Some(cursor));
        sim.set_interaction_input(me, input(false));
        let v = sim.placement(me).expect("it is aimed");
        if v.fits {
            free.get_or_insert(cursor);
        } else if !v.in_the_way.is_empty() {
            blocked.get_or_insert(cursor);
        }
    }
    let resolver = CaseInsensitiveResolver::new();
    let root = content.install_root.clone();
    let resolve = move |raw: &str| resolver.resolve(&root.join(raw)).map(|r| r.path);
    let mut views = CharacterViews::new(Box::new(resolve));
    let mut painter = Painter::from_env();
    let free = free.expect("a free place");
    for (name, cursor) in [("free", Some(free)), ("blocked", blocked)] {
        let Some(cursor) = cursor else { continue };
        sim.set_character_cursor(me, Some(cursor));
        let size = (1920, 1080);
        let mut hud = crate::view::hud::HudView::new(&content, &language("Russian"), size);
        let hud = hud.as_mut().expect("a view");
        hud.update_placing(sim, Some(me));
        let camera = abyssal_render::world::Camera {
            position: at,
            zoom: 1.6,
            rotation: 0.0,
        };
        let inputs = crate::view::items::FrameInputs {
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
        };
        let items = &mut loaded.items;
        let mut frame = items.frame(sim, &content.prefabs, &inputs, &mut |p| {
            views.register_texture(p)
        });
        let before = frame.back.len();
        hud.add_placing(items, &content.prefabs, &|p| p, &mut frame, &mut |p| {
            views.register_texture(p)
        });
        // The lines of the grid, and the thing behind the player.
        let new = frame.back.len() - before;
        assert!(new > 26, "{name}: {new}");
        let picture = format!("plan_{name}");
        room_picture(&scene, frame, views.textures().to_vec(), camera, &picture);
    }
    // The keys below it, in every language.
    sim.set_character_cursor(me, Some(free));
    for lang in ["Russian", "English", "German"] {
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let mut hud = crate::view::hud::HudView::new(&content, &language(lang), size);
            let hud = hud.as_mut().expect("a view");
            hud.update_placing(sim, Some(me));
            let camera = abyssal_ui::hud::character::model::HudCamera {
                position: at,
                zoom: size.1 as f32 / 900.0,
                rotation: 0.0,
                screen: [size.0 as f32, size.1 as f32],
            };
            let mut list = UiDrawList::new(size);
            hud.draw_placing(&mut list, &camera);
            let words = list.cmds.iter().find_map(|c| match c {
                abyssal_ui::DrawCmd::Text { text, .. } => Some(text.clone()),
                _ => None,
            });
            let words = words.expect("a hint");
            assert!(
                words.lines().count() >= 2 && !words.contains("[[") && !words.contains("[S"),
                "{words}"
            );
            if let Some(p) = &mut painter {
                p.save(&list, &format!("plan_keys_{lang}_{}", size.1));
            }
        }
    }
    // Further back, then it is put up.
    let depth = sim.placement(me).expect("aimed").depth;
    let mut placing = crate::view::placing::Placing::default();
    let none = (false, false);
    placing.update(sim, me, [(true, true), none, none], 1.0 / 60.0);
    let deeper = sim.placement(me).expect("aimed").depth;
    assert!((deeper - depth - 0.01).abs() < 1e-4, "{depth} -> {deeper}");
    for shoot in [true, false] {
        sim.set_interaction_input(me, input(shoot));
        sim.tick();
    }
    assert_eq!(sim.blueprint_of(plan), None, "it is put up");
    assert!(sim.hold_item(me, book));
    assert_eq!(sim.things_to_take_back(me).len(), 1);
}

/// The singularity reactor with its stabilizers in a pool, and something
/// that takes power.
fn pool(content: &Content, folder: &Path) -> PathBuf {
    let mut walls = content.prefabs.structures.iter();
    let wall = walls.find(|s| s.body && s.identifier.contains("wall"));
    let wall = &wall.expect("a wall").identifier;
    let xml = format!(
        r#"<Submarine name="Pool" gameversion="1.15.40.0" type="Player">
          <Hull ID="1" rect="0,200,1700,400"/>
          <Hull ID="5" rect="0,-232,1700,300" water="510000"/>
          <Structure ID="2" name="" identifier="{wall}" rect="-16,-200,1732,32"/>
          <Structure ID="3" name="" identifier="{wall}" rect="-16,232,1732,32"/>
          <Structure ID="6" name="" identifier="{wall}" rect="-16,-532,1732,32"/>
          <WayPoint ID="4" x="260" y="-142" spawn="Human"/>
          <Item ID="10" name="" identifier="singularityreactor" rect="300,0,264,168" linked="11,12">
            <SingularityReactor PowerOn="true" AutoTemp="true"/>
            <ConnectionPanel><output name="power_out"><link w="20" i="0"/></output></ConnectionPanel></Item>
          <Item ID="11" name="" identifier="singularityreactorstabilizer1" rect="300,-350,80,88">
            <ConnectionPanel><input name="power_in"><link w="21" i="1"/></input></ConnectionPanel></Item>
          <Item ID="12" name="" identifier="singularityreactorstabilizer1" rect="500,-350,80,88">
            <ConnectionPanel><input name="power_in"><link w="22" i="1"/></input></ConnectionPanel></Item>
          <Item ID="13" name="" identifier="oxygenerator" rect="900,0,200,150">
            <ConnectionPanel><input name="power_in"><link w="23" i="1"/></input></ConnectionPanel></Item>
          <Item ID="15" name="" identifier="reactor1" rect="60,0,200,168"/>
          <Item ID="14" name="" identifier="junctionbox" rect="700,0,64,64">
            <Holdable attached="true"/>
            <ConnectionPanel><input name="power"><link w="20" i="1"/><link w="21" i="0"/><link w="22" i="0"/><link w="23" i="0"/></input></ConnectionPanel></Item>
          <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
          <Item ID="21" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
          <Item ID="22" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
          <Item ID="23" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
        </Submarine>"#
    );
    let path = folder.join("Pool.sub");
    let packed = abyssal_formats::save::write::gzip(xml.as_bytes());
    std::fs::write(&path, packed).expect("sub");
    path
}

/// The room of [`pool`] with the reactor filled, after `seconds`.
fn at_the_pool(name: &str, seconds: usize) -> (Content, Loaded, EntityId, EntityId) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let folder = std::env::temp_dir().join(format!("abyssal-pool-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("scratch");
    let mut run = setup(false, false);
    run.setup.sub = pool(&content, &folder);
    let mut loaded = build(&content, &run);
    let _ = std::fs::remove_dir_all(&folder);
    let (sim, me) = (&mut loaded.sim, loaded.crew[0]);
    let prefab = sim.prefab_index("singularityreactor").expect("a prefab");
    let states = sim.item_draw_states();
    let reactor = states.iter().find(|s| s.prefab == prefab).expect("one").id;
    for _ in 0..3 {
        assert!(sim.spawn_item_in_container(reactor, 0, "fuelrod").is_some());
    }
    for _ in 0..60 * seconds {
        sim.tick();
    }
    (content, loaded, reactor, me)
}

/// The window of the reactor, worked by hand, in all its states.
fn show_the_reactor(lang: &str) {
    let (content, mut loaded, reactor, me) = at_the_pool(lang, 20);
    let sim = &mut loaded.sim;
    // By hand, with the field as it comes.
    sim.set_controlled(Some(me));
    sim.reactor_mut(reactor).expect("one").auto_temp = false;
    for _ in 0..60 * 8 {
        sim.tick();
    }
    // The ordinary one has the same switches.
    let mut painter = Painter::from_env();
    let plain = sim.prefab_index("reactor1").expect("a prefab");
    let states = sim.item_draw_states();
    let plain = states.iter().find(|s| s.prefab == plain).expect("one").id;
    assert!(sim.select_item(me, Some(plain)), "it is in reach");
    for size in [(1920, 1080), (1280, 720)] {
        let name = format!("reactor_{lang}_{}", size.1);
        picture(&content, sim, me, (lang, size), &mut painter, &name);
    }
    assert!(sim.select_item(me, Some(reactor)), "it is in reach");
    for size in [(1920, 1080), (1280, 720)] {
        for press in ["", "dummies", "help"] {
            let mut machines =
                crate::view::machines::MachineView::new(&content, &language(lang), size)
                    .expect("machines");
            let area = abyssal_ui::Rect::new(0, 61, size.0 as i32, size.1 as i32 - 172);
            let mut frame = |machines: &mut crate::view::machines::MachineView| {
                machines.update(sim, Some(me), &content.prefabs, area, 0.3);
            };
            frame(&mut machines);
            if !press.is_empty() {
                let buttons = machines.window().guide_buttons().expect("a reactor");
                let r = buttons[usize::from(press == "help")];
                machines.click([(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32]);
                frame(&mut machines);
                machines.release();
            }
            for _ in 0..3 {
                frame(&mut machines);
            }
            let problems = machines.window().ui().text_problems();
            assert!(problems.is_empty(), "{lang} {size:?} {press}: {problems:?}");
            let mut list = UiDrawList::new(size);
            machines.draw(&mut list);
            if let Some(p) = &mut painter {
                p.save(&list, &format!("singularity_{press}_{lang}_{}", size.1));
            }
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_window_of_a_singularity_in_russian() {
    show_the_reactor("Russian");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_window_of_a_singularity_in_english() {
    show_the_reactor("English");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_window_of_a_singularity_in_german() {
    show_the_reactor("German");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_singularity_feeds_the_grid_and_gets_away() {
    let (content, mut loaded, reactor, _) = at_the_pool("life", 40);
    let sim = &mut loaded.sim;
    let prefab = sim.prefab_index("singularityreactor").expect("a prefab");
    let all = sim.singularities();
    if all.is_empty() {
        let r = sim.reactor(reactor).expect("a reactor");
        let snapshots = sim.reactor_snapshots();
        eprintln!(
            "feeding {} to {} fuel {}: {snapshots:?}",
            r.fission_rate(),
            r.target_fission_rate,
            r.previous_fuel,
        );
    }
    assert_eq!(all.len(), 1);
    let r = sim.reactor(reactor).expect("a reactor");
    let own = r.singular.as_deref().expect("one");
    eprintln!(
        "feeding {} containment {} strength {:?} instability {} power {:?}",
        r.fission_rate(),
        r.containment(),
        own.strength,
        own.instability,
        r.generated()
    );
    assert!(all[0].held && own.strength.expect("one") > 5.0 && !own.is_escaping());
    assert_eq!(sim.stabilizers(reactor), [(true, true); 2]);
    // Its loops sound as loud as its rates.
    let k = r.component;
    let heard = |n: &str| sim.component_property(reactor, k, n).expect(n);
    assert!(heard("FeedingRateSound") > 0.01 && heard("ContainmentRateSound") > 0.1);
    let sounds = &content.prefabs.items[prefab].sounds.components;
    assert_eq!(sounds.iter().filter(|c| c.component == k).count(), 3);

    sim.reactor_mut(reactor).expect("one").auto_temp = false;
    // Nothing holds it any more: it gets away.
    let mut r = sim.reactor_mut(reactor).expect("one");
    r.set_target_containment(0.0);
    r.target_fission_rate = 100.0;
    let mut seconds = 0;
    while sim.singularities().iter().all(|s| s.held) {
        for _ in 0..60 {
            sim.tick();
        }
        seconds += 1;
        assert!(seconds < 240, "{:?}", sim.reactor(reactor));
    }
    eprintln!("away after {seconds} s: {:?}", sim.singularities());
    let pull = sim.distortions();
    assert!(pull.len() == 1 && pull[0].radius > 10.0, "{pull:?}");
    for _ in 0..60 * 95 {
        sim.tick();
    }
    assert!(sim.singularities().is_empty(), "it has faded away");
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! From an outpost manager's conversation to the message box of the game
//! view and the tab menu, headless on the install (`missions.md` §9.3, §9.5).
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal
//! --bin abyssal notice_tests -- --ignored --nocapture`.

use std::path::Path;

use abyssal_platform::GameInstall;
use abyssal_ui::{DrawCmd, TextureKey};
use abyssal_world::campaign::round_state::BoxIcon;
use abyssal_world::flow::JobContext;
use abyssal_world::round::{BuiltRound, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

use super::*;
use crate::view::campaign::{CampaignHud, Notices};
use crate::view::hud::HudView;
use crate::view::tab_menu::TabMenuView;

const INVENTORY_TOP: i32 = 600;

fn settings(language: &str) -> Settings {
    Settings {
        language: Some(language.to_owned()),
        ..Settings::default()
    }
}

/// A New Game round; its save goes to `dir`.
fn round(content: &crate::play::Content, language: &str, dir: &Path) -> BuiltRound {
    let sub = crate::view::viewer::find_sub(&content.install_root, Path::new("Humpback"))
        .expect("Humpback");
    let setup = NewCampaignSetup {
        sub,
        save_path: dir.join("New campaign.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let rc = crate::play::flow::round_content(content, &settings(language));
    let session = GameSession::new_campaign(setup, &rc, 1).expect("session");
    let mut round = start_campaign_round(&rc, session, &JobContext::detached()).expect("round");
    round.campaign.content = Some(rc);
    round
}

/// Ticks the round as the game screen does and answers the conversations.
fn run(round: &mut BuiltRound, hud: &mut CampaignHud, ticks: usize) -> Notices {
    let mut all = Notices::default();
    for _ in 0..ticks {
        round.sim.tick();
        CampaignHud::tick(&mut round.view(), 1.0 / 60.0);
        let n = hud.notices(&mut round.view());
        all.messages.extend(n.messages);
        all.boxes.extend(n.boxes);
        for u in round.sim.take_event_ui() {
            if let EventUi::Conversation { id, .. } = u {
                round.sim.event_conversation_response(id, 0);
                round.sim.event_conversation_closed();
            }
        }
    }
    all
}

/// Lets the shown box slide in and draws it.
fn drawn(view: &mut EventView) -> UiDrawList {
    for _ in 0..60 {
        view.hud.update(
            &mut view.ui,
            &EventInput {
                dt: 1.0 / 60.0,
                mouse: [-1.0; 2],
                clicked: false,
                close_key: false,
                input_held: &|_| false,
                condition: &|_, _| false,
                inventory_top: INVENTORY_TOP,
            },
        );
    }
    let mut list = UiDrawList::new(view.ui.screen());
    view.draw(&mut list, INVENTORY_TOP);
    list
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_managers_mission_shows_its_box_and_its_entry() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let dir = std::env::temp_dir().join(format!("abyssal-notice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch");
    for language in ["English", "Russian", "German"] {
        let mut round = round(&content, language, &dir);
        let size = (1280, 720);
        let mut hud = CampaignHud::new(&content, &settings(language), size).expect("hud");
        run(&mut round, &mut hud, 120);
        round.sim.start_event("missionevent_cargo1").expect("event");
        run(&mut round, &mut hud, 60);
        let npcs = round.info.npcs.clone();
        let manager = npcs
            .iter()
            .find(|(_, p)| p.starts_with("outpostmanager"))
            .map(|(id, _)| *id)
            .expect("a manager");
        let me = round.info.controlled.expect("controlled");
        let at = round.sim.npc_position(manager).expect("position");
        round.sim.teleport_character(me, [at[0] + 60.0, at[1]]);
        assert!(round.sim.event_interact(manager, me));
        let notices = run(&mut round, &mut hud, 600);
        assert_eq!(notices.boxes.len(), 1, "{notices:?}");
        let notice = &notices.boxes[0];
        let BoxIcon::Mission(id) = &notice.icon else {
            panic!("{notice:?}");
        };
        eprintln!("{language}: {}", notice.text);
        // The view's box: the mission's icon in its colour, the text, all of
        // it inside the frame on screen.
        for size in [(1920, 1080), (1280, 720)] {
            let mut view = EventView::new(&content, &settings(language), size).expect("view");
            view.notify(notice, &content.map.missions);
            let list = drawn(&mut view);
            let prefab = content.map.missions.get(id).expect("prefab");
            let c = prefab.icon_color();
            let sprite = prefab.presentation.icon.as_ref().expect("an icon");
            let file = sprite.element.attr("texture");
            let icon = list.cmds.iter().find_map(|c| match c {
                DrawCmd::Quad {
                    texture: TextureKey::File(f),
                    dst,
                    color,
                    ..
                } if f.to_str() == file => Some((*dst, *color)),
                _ => None,
            });
            let (icon, color) = icon.expect("the mission icon is drawn");
            assert_eq!(color, Color::rgba(c[0], c[1], c[2], c[3]).to_f32());
            let (text, origin) = list
                .cmds
                .iter()
                .find_map(|c| match c {
                    DrawCmd::Text { text, origin, .. } => Some((text.clone(), *origin)),
                    _ => None,
                })
                .expect("the text is drawn");
            assert_eq!(
                text.split_whitespace().collect::<String>(),
                notice.text.split_whitespace().collect::<String>()
            );
            let w = ((size.0 as f32 * 0.3) as i32).max(512) as f32;
            let h = ((size.1 as f32 * 0.15) as i32).max(128) as f32;
            let left = (size.0 as f32 - w) / 2.0;
            let g = view.ui.scale().scale;
            let top = INVENTORY_TOP as f32 - h - (20.0 * g).trunc();
            let block = wrap_text_size(&mut view, &text);
            for r in [icon, [origin[0], origin[1], block[0], block[1]]] {
                assert!(
                    r[0] >= left
                        && r[0] + r[2] <= left + w
                        && r[1] >= top
                        && r[1] + r[3] <= top + h,
                    "{language} {size:?}: {r:?} outside {:?}",
                    [left, top, w, h]
                );
            }
        }
        // The Mission tab: empty while the mission is only on offer, its
        // entry once it belongs to the round.
        let mut tab = TabMenuView::new(&content, &settings(language), size, Path::new("Humpback"))
            .expect("tab menu");
        tab.update_campaign(&round.view(), true);
        let entries = |t: &TabMenuView| {
            let m = t.campaign_model().mission.clone().expect("mission tab");
            m.missions.expect("a list")
        };
        assert!(entries(&tab).is_empty());
        assert!(tab.campaign_model().campaign.is_some());
        let session = round.session.as_mut().expect("session");
        let here = session.map.current_location.expect("location");
        let mut to = None;
        for m in session.map.locations[here].missions.available_mut() {
            m.selected = true;
            to = Some(m.locations[1]);
        }
        session.map.selected_location = to;
        let list = abyssal_world::map::round_list::build(&mut session.map, false, None);
        let rc = Arc::clone(round.campaign.content.as_ref().expect("content"));
        abyssal_world::missions::start(&mut round.view(), &rc, list, None);
        tab.update_campaign(&round.view(), true);
        let list = entries(&tab);
        eprintln!("  {:?} {:?}", list[0].header, list[0].texts);
        assert_eq!(list.len(), 1);
        assert!(notice.text.contains(&list[0].header) && list[0].icon.is_some());
        assert!(list[0].texts.iter().all(|t| !t.contains("[location")));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The size of a wrapped text in the box's font.
fn wrap_text_size(view: &mut EventView, text: &str) -> [f32; 2] {
    abyssal_ui::hud::character::paint::measure(&mut view.ui, "Font", text)
}

/// A boss somebody of the crew hits gets its bar at the top
/// (`character-hud.md` §15), whatever the boss is called; other creatures
/// and blows of others get none.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn bosses_have_their_bar() {
    use abyssal_sim::sim::characters::health::{AttackAffliction, DamageTarget};
    use abyssal_ui::hud::character::mission_bars::BossHealth;
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let dir = std::env::temp_dir().join(format!("abyssal-bosses-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch");
    let mut round = round(&content, "Russian", &dir);
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    let all = &content.characters.species;
    let bosses: Vec<&str> = all
        .iter()
        .filter(|p| p.params.boss_health_bar)
        .map(|p| p.identifier.as_str())
        .collect();
    eprintln!("bosses: {bosses:?}");
    assert!(bosses.len() > 5);

    let sim = &mut round.sim;
    let me = round.info.controlled.expect("controlled");
    sim.set_controlled(Some(me));
    sim.tick();
    let at = sim.character_brief(me).expect("me").position;
    let spawn = |sim: &mut Simulation, species: &str| {
        let at = [at[0], at[1] - 9000.0];
        sim.spawn_creature(&content.characters, species, at, "boss")
            .expect("spawns")
    };
    let boss = spawn(sim, bosses[0]);
    let crawler = spawn(sim, "Crawler");
    let mut view = EventView::new(&content, &settings("Russian"), (1920, 1080)).expect("view");
    let hit = |sim: &mut Simulation, id, by| {
        let burn = sim.affliction_prefabs().and_then(|r| r.index("burn"));
        let burn = burn.expect("burn");
        let blow = [AttackAffliction::new(burn, 20.0)];
        sim.damage_character(id, DamageTarget::Limb(0), &blow, 0.0, 1.0, by);
        sim.report_ai_attack(id, by, 20.0);
        sim.tick();
    };
    hit(sim, crawler, Some(me));
    view.note_hits(sim, &content.characters);
    hit(sim, boss, Some(crawler));
    view.note_hits(sim, &content.characters);
    assert!(view.boss_hits.is_empty(), "{:?}", view.boss_hits);
    hit(sim, boss, Some(me));
    view.note_hits(sim, &content.characters);
    assert_eq!(view.boss_hits, [boss]);
    let shown = view.boss_health(sim, &content.characters);
    view.mission_bars.update_bosses(&shown, false, 0.1);
    assert_eq!(view.mission_bars.bosses(), [boss.0]);
    assert!(shown[0].hit && shown[0].ratio < 1.0 && !shown[0].name.is_empty());

    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let mut view = EventView::new(&content, &settings(language), size).expect("view");
            for five in bosses.chunks(5) {
                let list: Vec<BossHealth> = five
                    .iter()
                    .enumerate()
                    .map(|(i, s)| BossHealth {
                        id: i as u16,
                        name: content
                            .characters
                            .get(s)
                            .expect("prefab")
                            .shown_name(&|t| view.texts.text(t)),
                        ratio: 0.9 - 0.15 * i as f32,
                        poisoned: i == 1,
                        dead: false,
                        hit: true,
                    })
                    .collect();
                let names: Vec<&str> = list.iter().map(|b| b.name.as_str()).collect();
                eprintln!("{language}: {names:?}");
                assert!(names.iter().all(|n| !n.contains('_')), "{names:?}");
                view.mission_bars = Default::default();
                view.mission_bars.update_bosses(&list, false, 0.1);
                let mut drawn = UiDrawList::new(size);
                let screen = [size.0 as i32, size.1 as i32];
                view.mission_bars.draw(&mut view.ui, &mut drawn, screen, 60);
                let mut names = 0;
                for c in &drawn.cmds {
                    let DrawCmd::Text { text, origin, .. } = c else {
                        continue;
                    };
                    names += 1;
                    assert!(!text.contains('…'), "{language} {size:?}: {text}");
                    assert!(origin[0] >= 0.0 && origin[0] < size.0 as f32, "{text}");
                }
                assert_eq!(names, five.len());
                if let Some(p) = &mut painter {
                    p.save(&drawn, &format!("bosses-{language}-{}-{}", size.0, five[0]));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A round says at the top where it is (`round-flow.md` §6.1), once, inside
/// the message area.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_round_says_where_it_is() {
    use abyssal_ui::hud::character::{paint, world::Messages};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let dir = std::env::temp_dir().join(format!("abyssal-where-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch");
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    let mut round = round(&content, "Russian", &dir);
    let session = round.session.as_ref().expect("session");
    let here = session.map.current_location.expect("location");
    let name = session.map.locations[here].display_name.clone();
    for language in ["English", "Russian", "German"] {
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let settings = settings(language);
            let mut hud = CampaignHud::new(&content, &settings, size).expect("controls");
            let lines = hud.notices(&mut round.view()).lines;
            assert_eq!(lines.len(), 2, "{lines:?}");
            assert!(lines[0].text.is_empty() && lines[1].text.ends_with(&format!(": {name}")));
            assert!(!lines[1].text.starts_with("Location:") || language == "English");
            assert!(hud.notices(&mut round.view()).lines.is_empty(), "once");
            let mut view = HudView::new(&content, &settings, size).expect("view");
            let area = view.layout().messages;
            let mut messages = Messages::default();
            for l in &lines {
                messages.add(&l.text, l.color, l.lifetime);
            }
            let mut rested = false;
            for frame in 0..(6 * 60) {
                let mut m = |s: &str| paint::measure(view.ui(), "LargeFont", s)[0];
                messages.update(area.w as f32, 1.0 / 60.0, &mut m);
                let mut list = UiDrawList::new(size);
                messages.draw(view.ui(), &mut list, area);
                let texts = list.cmds.iter().filter_map(|c| match c {
                    DrawCmd::Text { text, origin, .. } => Some((text.clone(), *origin)),
                    _ => None,
                });
                for (text, origin) in texts.filter(|(t, _)| !t.is_empty()) {
                    assert!(frame >= 170, "the empty line comes first");
                    let w = paint::measure(view.ui(), "LargeFont", &text)[0];
                    rested |= origin[0] >= area.x as f32 && origin[0] + w <= area.right() as f32;
                }
                if frame == 300
                    && let Some(p) = &mut painter
                {
                    p.save(&list, &format!("where-{language}-{}", size.0));
                }
            }
            assert!(rested, "{language} {size:?}: {}", lines[1].text);
            eprintln!("{language} {size:?}: {}", lines[1].text);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The questions before leaving a place, on the install: each shows when it
//! should and not otherwise, and both answers work (`round-flow.md` §7.6,
//! `machine-interfaces.md` §6.5). Run with `ABYSSAL_GAME_DIR=<install> cargo
//! test -p abyssal --bin abyssal prompts -- --ignored`;
//! `ABYSSAL_SHOTS=<folder>` writes pictures.

use abyssal_sim::EntityId;

use super::*;

/// The leave button.
const BUTTON: [f32; 2] = [960.0, 30.0];

/// Header and text of the open box.
fn asked(g: &mut Game) -> Option<(String, String)> {
    let (map, _) = g.hud.map_parts();
    map.question_text()
        .map(|(h, t)| (h.to_owned(), t.to_owned()))
}

/// Clicks an answer. A question is laid out in the frame after it was
/// asked.
fn answer(g: &mut Game, index: usize) -> Option<ViewAction> {
    g.frames(1);
    let at = g.hud.map_parts().0.answer_button(index).expect("a button");
    g.click(at.map(|v| v as f32))
}

/// A picture of an open question.
fn picture(g: &mut Game, name: &str) {
    g.frames(1);
    g.picture(name);
}

/// A cursor is drawn by the map's screen or left to the HUD, never by
/// nobody: the question gives the mouse back when it is gone.
fn check_cursor(g: &mut Game) {
    let count = |g: &mut Game| {
        let mut list = UiDrawList::new(g.size);
        g.hud.draw_cursor(&mut list);
        list.cmds.len()
    };
    let drawn = count(g) > 0;
    assert_eq!(drawn, g.hud.blocks_input(), "who draws the cursor?");
}

/// The player is in the submarine and the mouse on the screen.
fn inside(g: &mut Game) {
    g.hud.event(&InputEvent::PointerMoved([300.0, 300.0]));
    let sub = g.round.info.main_sub;
    let hull = g.round.records.submarines[sub]
        .entities
        .iter()
        .find(|e| matches!(e.kind, abyssal_sim::EntityKind::Hull(_)))
        .expect("a hull");
    let origin = g.round.sim.physics().submarine_world_position(sub);
    let origin = origin.expect("position");
    let at = [
        origin[0] + hull.rect.x as f32 + hull.rect.w as f32 / 2.0,
        origin[1] + hull.rect.y as f32 - hull.rect.h as f32 / 2.0,
    ];
    let me = g.round.info.controlled.expect("controlled");
    g.round.sim.teleport_character(me, at);
    g.frames(60);
}

fn refuel(g: &mut Game) {
    let me = g.round.info.controlled.expect("controlled");
    for _ in 0..4 {
        let _ = g.round.sim.spawn_item_in_inventory(me, "fuelrod");
    }
    g.frames(2);
}

/// The terminal that undocks the outpost, else any.
fn terminal(g: &Game, sub: usize) -> EntityId {
    let sim = &g.round.sim;
    let mut all = sim.items_with_tag("navterminal");
    all.retain(|&t| sim.submarine_of_item(t) == Some(sub));
    let outpost = g.round.level.start_outpost;
    let docks = |t: &&EntityId| {
        let docked = sim.docked_at_terminal(**t);
        docked.iter().any(|&d| Some(d) == outpost)
    };
    let found = all.iter().find(docks).or(all.first());
    *found.expect("a navigation terminal")
}

/// Undocks the shuttle and moves it away from everything.
fn lose_shuttle(g: &mut Game) -> usize {
    let main = g.round.info.main_sub;
    let sim = &mut g.round.sim;
    let port = sim
        .docking_ports()
        .into_iter()
        .find(|p| {
            p.docked
                && p.sub.is_some_and(|s| {
                    s != main
                        && g.round.records.submarines[s]
                            .sub_type
                            .eq_ignore_ascii_case("player")
                })
        })
        .expect("the shuttle's port");
    assert!(sim.deliver_signal(port.id, "toggle", "1"));
    let shuttle = port.sub.expect("the shuttle");
    sim.move_submarine(shuttle, [0.0, -9000.0]);
    g.frames(20);
    shuttle
}

fn texts(content: &crate::play::Content, language: &str) -> TextStore {
    TextStore::build(&content.text_files, language)
}

fn say(t: &TextStore, key: &str) -> String {
    text(t, key).unwrap_or_else(|| panic!("no text {key}"))
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn fuel_danger_and_missions_are_asked_about() {
    let content = load();
    let dir = Folder::new("prompts-leave");
    let t = texts(&content, "Russian");
    let (round, to) = round(&content, "Russian", &dir.0);
    let mut g = Game::new(&content, round, "Russian", (1920, 1080));
    inside(&mut g);
    // Without fuel. "Cancel" stays, "OK" goes on.
    for rod in g.round.sim.items_with_tag("reactorfuel") {
        g.round.sim.set_item_condition(rod, 0.0);
    }
    g.frames(2);
    g.click(BUTTON);
    let fuel = (say(&t, "lowfuelheader"), say(&t, "lowfuelwarning"));
    assert_eq!(asked(&mut g), Some(fuel.clone()));
    picture(&mut g, "prompt-fuel-Russian");
    check_cursor(&mut g);
    answer(&mut g, 1);
    assert!(asked(&mut g).is_none() && !g.hud.map_open());
    check_cursor(&mut g);
    g.click(BUTTON);
    answer(&mut g, 0);
    assert!(g.hud.map_open(), "the map opens anyway");
    g.hud.map_parts().0.close();
    refuel(&mut g);
    g.click(BUTTON);
    assert!(asked(&mut g).is_none() && g.hud.map_open(), "enough fuel");
    // To the destination, with a mission: nothing to ask.
    g.frames(120);
    let at = g.location(to);
    g.click(at);
    g.frames(2);
    let start = g.start();
    assert_eq!(g.click(start), None);
    assert_eq!(
        asked(&mut g),
        Some((String::new(), say(&t, "nomissionprompt")))
    );
    picture(&mut g, "prompt-mission-Russian");
    answer(&mut g, 1);
    assert!(g.hud.map_open() && asked(&mut g).is_none(), "no: stay");
    let ticks = g.ticks();
    g.click(ticks[0].1);
    g.frames(2);
    // Something crawls through the submarine.
    let me = g.round.info.controlled.expect("controlled");
    let here = g.round.sim.character_brief(me).expect("me").position;
    let characters = &content.characters;
    let monster = g
        .round
        .sim
        .spawn_creature(characters, "crawler", here, "seed")
        .expect("a crawler");
    g.round.sim.tick();
    let start = g.start();
    assert_eq!(g.click(start), None);
    let monsters = [
        say(&t, "leaveoutpostwarning.monsters"),
        String::new(),
        say(&t, "leaveoutpostwarning.confirm"),
    ];
    let warning = Some((say(&t, "warning"), monsters.join("\n")));
    assert_eq!(asked(&mut g), warning);
    picture(&mut g, "prompt-danger-Russian");
    answer(&mut g, 1);
    assert!(g.hud.map_open(), "no: stay");
    let start = g.start();
    g.click(start);
    let leave = Some(ViewAction::EndRound(TransitionKind::Leave));
    assert_eq!(answer(&mut g, 0), leave, "yes: go");
    check_cursor(&mut g);
    // Dead things are no danger; an empty mission list asks nothing.
    g.round.sim.kill_character(monster);
    g.round.sim.tick();
    g.click(BUTTON);
    g.frames(60);
    let start = g.start();
    assert_eq!(g.click(start), leave, "nothing to ask");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn somebody_would_stay_behind() {
    let content = load();
    let dir = Folder::new("prompts-behind");
    let t = texts(&content, "Russian");
    let (round, to) = round_with(&content, "Russian", &dir.0, "Kastrull", &|_| {});
    let mut g = Game::new(&content, round, "Russian", (1920, 1080));
    inside(&mut g);
    refuel(&mut g);
    let depart = |g: &mut Game| {
        g.click(BUTTON);
        assert!(g.hud.map_open());
        g.frames(120);
        let at = g.location(to);
        g.click(at);
        g.frames(2);
        let ticks = g.ticks();
        let session = g.round.session.as_ref().expect("session");
        if selection::selected_count(&session.map, to, true) == 0 {
            g.click(ticks[0].1);
        }
        g.frames(2);
        let start = g.start();
        g.click(start)
    };
    let leave = Some(ViewAction::EndRound(TransitionKind::Leave));
    lose_shuttle(&mut g);
    assert_eq!(depart(&mut g), None);
    let behind = (say(&t, "Warning"), say(&t, "LeaveSubBehind"));
    assert_eq!(asked(&mut g), Some(behind));
    picture(&mut g, "prompt-behind-Russian");
    answer(&mut g, 1);
    assert!(g.hud.map_open() && asked(&mut g).is_none());
    let start = g.start();
    g.click(start);
    assert_eq!(answer(&mut g, 0), leave);
    // The terminal asks about it, too, before it asks where to go.
    let nav = terminal(&g, g.round.info.main_sub);
    g.hud.dock(&mut g.round.view(), nav, true);
    g.frames(2);
    let (header, body) = asked(&mut g).expect("a question");
    let here = g.round.campaign.level.start.expect("a place");
    let here = &g.round.session.as_ref().expect("session").map.locations[here];
    assert!(header.contains(&here.display_name));
    assert_eq!(body, say(&t, "LeaveSubBehind"));
    answer(&mut g, 0);
    let (_, body) = asked(&mut g).expect("the next question");
    assert_eq!(body, say(&t, "campaignundockprompt"));
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_terminal_asks_before_it_undocks() {
    let content = load();
    let dir = Folder::new("prompts-undock");
    let t = texts(&content, "Russian");
    let (round, _) = round(&content, "Russian", &dir.0);
    let mut g = Game::new(&content, round, "Russian", (1920, 1080));
    inside(&mut g);
    let main = g.round.info.main_sub;
    let nav = terminal(&g, main);
    assert!(!g.round.sim.docked_at_terminal(nav).is_empty(), "docked");
    let undock = Some((String::new(), say(&t, "campaignundockprompt")));
    // Lessons are left: skip them?
    g.hud.dock(&mut g.round.view(), nav, false);
    g.frames(2);
    let (_, body) = asked(&mut g).expect("a question");
    assert_ne!(body, say(&t, "campaignundockprompt"));
    assert!(!body.contains("[locationname]"), "{body}");
    picture(&mut g, "prompt-lessons-Russian");
    answer(&mut g, 1);
    assert!(asked(&mut g).is_none());
    g.hud.dock(&mut g.round.view(), nav, false);
    g.frames(2);
    answer(&mut g, 0);
    assert_eq!(asked(&mut g), undock);
    // Leaving opens the map and keeps the submarine docked.
    picture(&mut g, "prompt-undock-Russian");
    check_cursor(&mut g);
    answer(&mut g, 0);
    assert!(g.hud.map_open() && !g.round.sim.docked_at_terminal(nav).is_empty());
    g.hud.map_parts().0.close();
    check_cursor(&mut g);
    // Somebody else undocks: the question goes away.
    g.hud.dock(&mut g.round.view(), nav, true);
    g.frames(2);
    assert_eq!(asked(&mut g), undock);
    answer(&mut g, 1);
    g.frames(10);
    assert!(g.round.sim.docked_at_terminal(nav).is_empty(), "undocked");
    assert!(asked(&mut g).is_none() && !g.hud.map_open());
    check_cursor(&mut g);
    // Undocked, the button only sends its signal.
    g.hud.dock(&mut g.round.view(), nav, true);
    g.frames(2);
    assert!(asked(&mut g).is_none());
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_mission_can_keep_the_crew_here() {
    let content = load();
    let dir = Folder::new("prompts-keep");
    let (round, _) = round(&content, "Russian", &dir.0);
    let mut g = Game::new(&content, round, "Russian", (1920, 1080));
    inside(&mut g);
    assert!(g.round.campaign.button.is_some());
    // The first mission of the round forbids leaving.
    let list = &mut g.round.campaign.missions.list;
    if list.is_empty() {
        let session = g.round.session.as_ref().expect("session");
        let any = session.map.locations.iter().find_map(|l| {
            let m = l.missions.available().next()?.clone();
            Some(m)
        });
        list.push(abyssal_world::missions::RoundMission::new(
            any.expect("a mission"),
        ));
    }
    let m = &mut list[0].mission;
    let mut prefab = (*m.prefab).clone();
    prefab.level.disallow_leaving_location = true;
    m.prefab = Arc::new(prefab);
    m.completed = false;
    g.frames(30);
    assert!(g.round.campaign.button.is_none(), "no button");
    let nav = terminal(&g, g.round.info.main_sub);
    g.hud.dock(&mut g.round.view(), nav, true);
    g.frames(2);
    answer(&mut g, 0);
    assert!(asked(&mut g).is_some(), "leaving is greyed out");
    assert!(!g.hud.map_open());
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_hostile_outpost_lets_nobody_dock() {
    let content = load();
    let dir = Folder::new("prompts-hostile");
    let t = texts(&content, "Russian");
    let start = |reputation: f32| {
        let (round, _) = round_with(&content, "Russian", &dir.0, "Humpback", &|s| {
            // A place of a faction, not the first outpost.
            let map = &s.map;
            let l = (0..map.locations.len())
                .find(|&l| {
                    let l = &map.locations[l];
                    l.location_type.eq_ignore_ascii_case("city") && l.faction.is_some()
                })
                .expect("a city");
            s.map.current_location = Some(l);
            s.map.selected_location = None;
            s.map.selected_connection = None;
            let id = s.map.locations[l].faction.clone().expect("a faction");
            let rc = crate::play::flow::round_content(&content, &settings("Russian"));
            let f = rc.map.faction(&id).expect("faction");
            let value = f.min_reputation + (f.max_reputation - f.min_reputation) * reputation;
            let c = s.campaign_mut().expect("campaign");
            reputation::set(c, f, value);
        });
        Game::new(&content, round, "Russian", (1920, 1080))
    };
    let refused = say(&t, "campaignenteroutpostprompt.cantdockwithhostile");
    let mut g = start(0.05);
    g.hud.event(&InputEvent::PointerMoved([300.0, 300.0]));
    let main = g.round.info.main_sub;
    g.hud.notices(&mut g.round.view());
    g.frames(2);
    assert_eq!(asked(&mut g), Some((String::new(), refused)));
    picture(&mut g, "prompt-hostile-Russian");
    assert!(g.round.sim.docked_to(main).is_empty(), "not docked");
    assert!(!g.round.info.friendly_outpost);
    check_cursor(&mut g);
    answer(&mut g, 0);
    assert!(asked(&mut g).is_none());
    check_cursor(&mut g);
    // Friends dock by themselves.
    let mut g = start(0.6);
    let main = g.round.info.main_sub;
    g.hud.notices(&mut g.round.view());
    g.frames(2);
    assert!(asked(&mut g).is_none());
    assert!(!g.round.sim.docked_to(main).is_empty(), "docked");
}

/// The map must be used when a level ends where nothing is chosen.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_map_is_forced_without_a_destination() {
    let content = load();
    let dir = Folder::new("prompts-forced");
    let (round, to) = round(&content, "Russian", &dir.0);
    let mut g = Game::new(&content, round, "Russian", (1920, 1080));
    inside(&mut g);
    refuel(&mut g);
    // The start button without a destination does not exist; the leaving
    // itself forces the map.
    let rc = g.round.campaign.content.clone().expect("content");
    let gone = leave::choose_destination(&mut g.round.view(), &rc, Some(to));
    assert!(gone);
    g.click(BUTTON);
    assert!(g.hud.map_open() && !g.hud.map_parts().0.is_forced());
    g.hud.event(&InputEvent::Key {
        key: abyssal_ui::Key::Escape,
        pressed: true,
        repeat: false,
        code: None,
    });
    g.frames(2);
    assert!(!g.hud.map_open(), "a free map closes");
    g.hud.map_parts().0.open(true);
    g.frames(2);
    g.hud.event(&InputEvent::Key {
        key: abyssal_ui::Key::Escape,
        pressed: true,
        repeat: false,
        code: None,
    });
    g.frames(2);
    assert!(g.hud.map_open(), "a forced one does not");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn questions_fit_in_every_language() {
    let content = load();
    let dir = Folder::new("prompts-layout");
    let long = "Donaudampfschifffahrtsgesellschaftskapitän Nowosibirsk-Предпринимательство";
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let (mut round, _) = round(&content, language, &dir.0);
            let here = round.campaign.level.start.expect("a place");
            let session = round.session.as_mut().expect("session");
            session.map.locations[here].display_name = long.to_owned();
            let mut g = Game::new(&content, round, language, size);
            inside(&mut g);
            let what = format!("{language} {size:?}");
            let nav = terminal(&g, g.round.info.main_sub);
            for taught in [false, true] {
                g.hud.dock(&mut g.round.view(), nav, taught);
                g.frames(2);
                g.check(&what);
            }
            picture(&mut g, &format!("prompt-undock-{language}-{}", size.0));
            for key in [
                "campaignenteroutpostprompt.cantdockwithhostile",
                "campaignenteroutpostprompt.cantdockgeneric",
                "campaignenteroutpostprompt.cantdockoutpostunderattack",
                "leavesubbehind.cantleavemainsub",
            ] {
                let body = say(&texts(&content, language), key);
                g.hud.map_parts().0.tell(long, &body, "OK".to_owned());
                g.frames(2);
                g.check(&format!("{what} {key}"));
            }
            picture(&mut g, &format!("prompt-tell-{language}-{}", size.0));
        }
    }
}

/// The chat over the open map (`campaign-ui/01-campaign-map.md` §2.1, §2.3):
/// it closes with the map, its button stays above it and works, what is
/// typed goes into it, and it is as before when the map closes.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_chat_works_over_the_map() {
    let content = load();
    let dir = Folder::new("prompts-chat");
    for size in [(1920, 1080), (1280, 720)] {
        let (round, _) = round(&content, "Russian", &dir.0);
        let mut g = Game::new(&content, round, "Russian", size);
        inside(&mut g);
        let me = g.round.info.controlled;
        g.round.sim.set_controlled(me);
        let s = settings("Russian");
        let mut crew = crate::view::crew::CrewView::new(&content, &s, size, &mut g.round.sim, None)
            .expect("crew");
        let frame = |g: &mut Game, crew: &mut crate::view::crew::CrewView| {
            g.frame();
            crew.set_under_map(g.hud.map_open());
            let fires = g.round.sim.fires();
            crew.update(
                &mut g.round.sim,
                &content.prefabs,
                false,
                true,
                &fires,
                &|_| None,
                DT,
            )
        };
        frame(&mut g, &mut crew);
        let before = crew.chat_open();
        g.hud.open_map();
        for _ in 0..60 {
            frame(&mut g, &mut crew);
        }
        assert!(g.hud.map_open() && !crew.chat_open());
        let [toggle, _] = crew.chat_parts();
        let screen = abyssal_ui::Rect::new(0, 0, size.0 as i32, size.1 as i32);
        assert!(
            screen.contains([toggle.x as f32, toggle.y as f32]),
            "{toggle:?}"
        );
        let middle =
            |r: abyssal_ui::Rect| [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
        let click = |g: &mut Game, crew: &mut crate::view::crew::CrewView, at| {
            crew.event(&InputEvent::PointerMoved(at));
            let over = frame(g, crew).mouse_on_ui;
            for pressed in [true, false] {
                crew.event(&InputEvent::Button {
                    button: MouseButton::Left,
                    pressed,
                });
                frame(g, crew);
            }
            over
        };
        // Clicks on the map are the map's.
        assert!(!click(
            &mut g,
            &mut crew,
            [size.0 as f32 / 2.0, size.1 as f32 / 2.0]
        ));
        assert!(!crew.chat_open());
        assert!(
            click(&mut g, &mut crew, middle(toggle)),
            "the button takes the mouse"
        );
        assert!(crew.chat_open());
        for _ in 0..60 {
            click(
                &mut g,
                &mut crew,
                [size.0 as f32 / 2.0, size.1 as f32 / 2.0],
            );
        }
        let [_, input] = crew.chat_parts();
        click(&mut g, &mut crew, middle(input));
        assert!(crew.has_text_focus(), "one can type");
        crew.event(&InputEvent::Text("Проверка".into()));
        g.hud.event(&InputEvent::PointerMoved(middle(input)));
        frame(&mut g, &mut crew);
        if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
            let mut list = UiDrawList::new(size);
            g.hud.draw(&mut list);
            crew.draw(&mut list);
            crew.draw_front(&mut list);
            g.hud.draw_cursor(&mut list);
            p.save(&list, &format!("chat-over-map-{}", size.0));
        }
        check_cursor(&mut g);
        g.hud.map_parts().0.close();
        crew.set_under_map(g.hud.map_open());
        assert_eq!(crew.chat_open(), before, "as it was");
        assert!(!crew.has_text_focus());
    }
}

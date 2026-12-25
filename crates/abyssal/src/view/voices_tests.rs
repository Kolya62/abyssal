// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Players who talk, on the install's Humpback: what the crew list and the bubbles show, the menu
//! that mutes, and what walls do to a voice (`docs/specs/net-voice.md` §5, §6.2, §7.3, §7.4).
//! Without any sound device. `ABYSSAL_SHOTS=<folder>` keeps pictures. Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin abyssal voices -- --ignored`.

use abyssal_config::Settings;
use abyssal_net::client_list::ClientListEntry;
use abyssal_render::world::Camera;
use abyssal_ui::{InputEvent, MouseButton, UiDrawList};

use super::super::cpu_paint::Painter;
use super::super::prosthesis_tests::{load, round};
use super::*;

const DT: f32 = 1.0 / 60.0;

fn settings(language: &str) -> Settings {
    Settings {
        language: Some(language.to_owned()),
        ..Settings::default()
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_crew_list_shows_and_mutes_players() {
    let content = load();
    let mut painter = Painter::from_env();
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let mut built = round(&content);
            let crew = built.info.crew.clone();
            let (me, ann, ben) = (crew[0], crew[1], crew[2]);
            let sim = &mut built.sim;
            sim.set_controlled(Some(me));
            let mut view =
                CrewView::new(&content, &settings(language), size, sim, None).expect("crew view");
            let frame = |view: &mut CrewView, sim: &mut Simulation| {
                view.sim_events(sim);
                view.set_players([me, ann, ben].into_iter().map(|c| Player {
                    character: c,
                    me: c == me,
                    muted_here: false,
                    muted_by_server: c == ben,
                    accused: None,
                }));
                sim.tick();
                view.tick(sim, DT);
                view.update(sim, &content.prefabs, false, true, &[], &|_| None, DT)
            };
            for _ in 0..40 {
                frame(&mut view, sim);
            }
            let color = ChatKind::Radio.color();
            for c in [me, ann, ben] {
                view.speaks(c);
                view.wordless_bubble(sim, c, color, BUBBLE);
            }
            frame(&mut view, sim);
            let camera = Camera {
                position: snapshot_one(sim.world(), ann)
                    .expect("Ann")
                    .collider
                    .position,
                zoom: 1.0,
                rotation: 0.0,
            };
            let mut picture = |view: &mut CrewView, what: &str| {
                let mut list = UiDrawList::new(size);
                view.draw_bubbles(&mut list, &camera, size, [0.0; 2], 1.0);
                view.draw(&mut list);
                view.draw_front(&mut list);
                if let Some(p) = &mut painter {
                    p.save(&list, &format!("voices-{what}-{language}-{}", size.0));
                }
                list.cmds.len()
            };
            let speaking = picture(&mut view, "speaking");

            // The menu of Ann, by a right click on her row.
            let at = view.row_point(ann).expect("Ann is listed");
            view.event(&InputEvent::PointerMoved(at));
            let press = |view: &mut CrewView, button, pressed| {
                view.event(&InputEvent::Button { button, pressed });
            };
            press(&mut view, MouseButton::Right, true);
            frame(&mut view, sim);
            press(&mut view, MouseButton::Right, false);
            assert!(frame(&mut view, sim).mouse_on_ui);
            frame(&mut view, sim);
            assert!(picture(&mut view, "menu") > speaking, "the menu is drawn");
            let entry = view.menu_entry().expect("an open menu");
            view.event(&InputEvent::PointerMoved(entry));
            frame(&mut view, sim);
            press(&mut view, MouseButton::Left, true);
            frame(&mut view, sim);
            press(&mut view, MouseButton::Left, false);
            for _ in 0..3 {
                frame(&mut view, sim);
            }
            assert_eq!(view.take_mute(), Some((ann, true)), "{language} {size:?}");
            assert_eq!(view.take_mute(), None);
        }
    }
}

fn client(session_id: u8, character: EntityId) -> ClientListEntry {
    ClientListEntry {
        name: format!("{session_id}"),
        preferred_job: String::new(),
        team_id: Default::default(),
        preferred_team: Default::default(),
        name_id: 0,
        account_id: None,
        other_matching_ids: Vec::new(),
        session_id,
        character_id: character.0,
        karma: 100.0,
        muted: false,
        in_game: true,
        has_permissions: false,
        is_owner: false,
        is_downloading: false,
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn walls_take_from_a_voice() {
    let content = load();
    let mut built = round(&content);
    let crew = built.info.crew.clone();
    let sim = &mut built.sim;
    let (me, other) = (crew[0], crew[1]);
    sim.set_controlled(Some(me));
    for _ in 0..30 {
        sim.tick();
    }
    let mut audio = WorldAudio::new(
        Vec::new(),
        sim,
        &content.prefabs,
        Box::new(|_, _| None),
        content.sounds.decoded.clone(),
    );
    let clients = [client(1, me), client(2, other)];
    let from = snapshot_one(sim.world(), me).expect("me").collider.position;
    // Along the whole submarine: beside the player, then farther and farther.
    let (mut muffled, mut clear, mut lost_by_walls) = (0, 0, 0);
    for step in 0..24 {
        let x = from[0] - 1200.0 + 100.0 * step as f32;
        assert!(sim.teleport_character(other, [x, from[1]]));
        let round = Round {
            sim,
            audio: &mut audio,
            engine: None,
            controlled: Some(me),
            listener: Listener::new(from, 1.0),
            clients: &clients,
            ears: OnceCell::new(),
        };
        let body = round.body(2).expect("alive");
        assert!((body.position[0] - x).abs() < 1.0);
        assert_eq!(round.body(3), None);
        let straight = (x - from[0]).abs() / 1000.0;
        let lost = round.lost(2);
        assert!(
            lost >= straight.min(1.0) - 1e-3,
            "{x}: {lost} of {straight}"
        );
        lost_by_walls += usize::from(lost > straight + 0.05);
        if round.muffled(2) {
            muffled += 1;
        } else {
            clear += 1;
        }
        // The server's rule is the same one.
        let reaches = sim.voice_reaches(
            other,
            abyssal_sim::sim::crew::voice::Listener::Character(me),
            true,
        );
        assert_eq!(reaches.map(|h| h.distance), (lost < 1.0).then_some(lost));
    }
    assert!(clear > 0 && muffled > 0, "{clear} clear, {muffled} muffled");
    assert!(lost_by_walls > 0);
}

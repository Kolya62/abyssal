// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign map in the game view, headless on the install: a New Game
//! map, choosing a destination and a mission, starting and finding both in
//! the save, and the layout with long texts in English, Russian and German
//! at 1920×1080 and 1280×720.
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal
//! --bin abyssal campaign_map -- --ignored --nocapture`. Saves go to a
//! temporary folder.

use abyssal_config::Settings;
use abyssal_core::random::MtRandom;
use abyssal_platform::GameInstall;
use abyssal_ui::{InputEvent, MouseButton, UiDrawList, UiSound};
use abyssal_world::campaign::TransitionKind;
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::map::missions;
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, start_campaign_round};
use abyssal_world::session::NewCampaignSetup;

use super::*;
use crate::play::flow::ViewAction;
use crate::view::campaign::CampaignHud;

#[path = "campaign_prompts_tests.rs"]
mod prompts;

const DT: f32 = 1.0 / 60.0;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("abyssal-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch");
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settings(language: &str) -> Settings {
    Settings {
        language: Some(language.to_owned()),
        ..Settings::default()
    }
}

fn load() -> crate::play::Content {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    crate::play::load_content(&install, &Settings::default()).expect("content")
}

/// A New Game round at the start outpost with missions towards the first
/// neighbour.
fn round(content: &crate::play::Content, language: &str, dir: &Path) -> (BuiltRound, usize) {
    round_with(content, language, dir, "Humpback", &|_| {})
}

/// The same with another submarine and a changed campaign.
fn round_with(
    content: &crate::play::Content,
    language: &str,
    dir: &Path,
    sub: &str,
    change: &dyn Fn(&mut GameSession),
) -> (BuiltRound, usize) {
    let sub = crate::view::viewer::find_sub(&content.install_root, Path::new(sub)).expect(sub);
    let setup = NewCampaignSetup {
        sub,
        save_path: dir.join("New campaign.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let rc = crate::play::flow::round_content(content, &settings(language));
    let mut session = GameSession::new_campaign(setup, &rc, 1).expect("session");
    change(&mut session);
    let mut round = start_campaign_round(&rc, session, &JobContext::detached()).expect("round");
    round.campaign.content = Some(Arc::clone(&rc));
    let session = round.session.as_mut().expect("session");
    let here = session.map.current_location.expect("location");
    let open = session.map.locations[here]
        .connections
        .iter()
        .copied()
        .find(|c| !session.map.connections[*c].locked)
        .expect("a way out");
    let mut rng = MtRandom::from_u32(3);
    for id in ["cargo_explosives1", "killmudraptor1", "salvageartifact1"] {
        if rc.map.missions.get(id).is_some() {
            missions::unlock_by_identifier(
                &mut session.map,
                &rc.map,
                here,
                id,
                Some(open),
                &mut rng,
            );
        }
    }
    let mut n = 0;
    // Whatever the missions are called: three that fit this connection.
    for p in &rc.map.missions.prefabs {
        let to = session.map.connections[open].other(here);
        let fits = p.show_in_menus
            && !p.side_objective
            && p.class.is_some()
            && !p.replace_others
            && p.allow_other_missions
            && missions::allowed(&session.map, &rc.map, p, here, to);
        if n < 3
            && fits
            && missions::unlock_by_identifier(
                &mut session.map,
                &rc.map,
                here,
                &p.identifier,
                Some(open),
                &mut rng,
            )
            .is_some()
        {
            n += 1;
        }
    }
    let to = session.map.connections[open].other(here);
    (round, to)
}

struct Game {
    round: BuiltRound,
    hud: CampaignHud,
    sounds: Vec<UiSound>,
    size: (u32, u32),
}

impl Game {
    fn new(
        content: &crate::play::Content,
        round: BuiltRound,
        language: &str,
        size: (u32, u32),
    ) -> Self {
        let hud = CampaignHud::new(content, &settings(language), size).expect("hud");
        Self {
            round,
            hud,
            sounds: Vec::new(),
            size,
        }
    }

    /// One frame of the game screen: the world only runs unpaused.
    fn frame(&mut self) -> Option<ViewAction> {
        if !self.hud.pauses_game(false) {
            self.round.sim.tick();
            CampaignHud::tick(&mut self.round.view(), DT);
        }
        let (sounds, action) = self
            .hud
            .frame(&mut self.round.view(), DT, true, false, true);
        self.sounds.extend(sounds);
        let mut list = UiDrawList::new(self.size);
        self.hud.draw(&mut list);
        self.hud.draw_cursor(&mut list);
        if self.hud.map_open() {
            assert!(!list.cmds.is_empty());
        }
        action
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            assert_eq!(self.frame(), None);
        }
    }

    fn click(&mut self, at: [f32; 2]) -> Option<ViewAction> {
        self.hud.event(&InputEvent::PointerMoved(at));
        let mut out = self.frame();
        for pressed in [true, false] {
            self.hud.event(&InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            });
            out = out.or(self.frame());
        }
        out
    }

    /// Where a location is on screen, panned into view.
    fn location(&mut self, i: usize) -> [f32; 2] {
        let (map, model) = self.hud.map_parts();
        map.location_on_screen(model, i).expect("on the map")
    }

    fn start(&mut self) -> [f32; 2] {
        let at = self.hud.map_parts().0.start_button().expect("the panel");
        at.map(|v| v as f32)
    }

    fn ticks(&mut self) -> Vec<((usize, usize), [f32; 2])> {
        let ticks = self.hud.map_parts().0.tick_boxes();
        ticks
            .into_iter()
            .map(|(id, p)| (id, p.map(|v| v as f32)))
            .collect()
    }

    /// A picture of the screen (`cpu_paint.rs`).
    fn picture(&mut self, name: &str) {
        if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
            let mut list = UiDrawList::new(self.size);
            self.hud.draw(&mut list);
            self.hud.draw_cursor(&mut list);
            p.save(&list, name);
        }
    }

    fn check(&mut self, what: &str) {
        let problems = self.hud.map_parts().0.layout_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_destination_and_a_mission_are_chosen_and_saved() {
    let content = load();
    let dir = Folder::new("map-start");
    let (round, to) = round(&content, "English", &dir.0);
    let builder = RoundBuilderImpl::new(round.campaign.content.clone().expect("content"));
    let mut g = Game::new(&content, round, "English", (1920, 1080));
    // The button is there for someone inside the submarine.
    let sub = g.round.info.main_sub;
    let hull = g.round.records.submarines[sub]
        .entities
        .iter()
        .find(|e| matches!(e.kind, abyssal_sim::EntityKind::Hull(_)))
        .expect("a hull");
    let origin = g
        .round
        .sim
        .physics()
        .submarine_world_position(sub)
        .expect("position");
    let at = [
        origin[0] + hull.rect.x as f32 + hull.rect.w as f32 / 2.0,
        origin[1] + hull.rect.y as f32 - hull.rect.h as f32 / 2.0,
    ];
    let me = g.round.info.controlled.expect("controlled");
    g.round.sim.teleport_character(me, at);
    g.frames(60);
    assert!(g.round.campaign.button.is_some(), "the leave button");
    // The leave button opens the map, which pauses the game.
    let button = [960.0, 30.0];
    assert_eq!(g.click(button), None);
    let answer = g.hud.map_parts().0.first_answer();
    if let Some(yes) = answer {
        eprintln!("the submarine is low on fuel");
        g.click(yes.map(|v| v as f32));
    }
    assert!(g.hud.map_open() && g.hud.pauses_game(false));
    assert!(g.hud.blocks_input() && g.hud.mouse_on_ui());
    let ticks = g.round.sim.ticks();
    // The first opening zooms out.
    g.frames(120);
    assert_eq!(g.round.sim.ticks(), ticks, "paused");
    let at = g.location(to);
    assert_eq!(g.click(at), None);
    g.frames(2);
    let (start, ticks) = (g.start(), g.ticks());
    let session = g.round.session.as_ref().expect("session");
    assert_eq!(session.map.selected_location, Some(to));
    let list: Vec<String> = ticks
        .iter()
        .map(|((l, i), _)| {
            let r = selection::MissionRef {
                location: *l,
                index: *i,
            };
            let m = selection::mission(&session.map, r).expect("mission");
            m.prefab.identifier.clone()
        })
        .collect();
    eprintln!("to {}: {list:?}", session.map.locations[to].display_name);
    assert!(ticks.len() >= 2, "missions to choose from");
    // Starting without one asks first; "no" would stay on the map.
    assert_eq!(g.click(start), None);
    assert!(g.hud.map_parts().0.asking());
    g.hud.event(&InputEvent::Key {
        key: abyssal_ui::Key::Escape,
        pressed: true,
        repeat: false,
        code: None,
    });
    g.frames(2);
    assert!(g.hud.map_open() && !g.hud.map_parts().0.asking());
    // The list may scroll: the first box is visible.
    g.sounds.clear();
    g.click(ticks[0].1);
    assert_eq!(g.sounds, [UiSound::TickBox]);
    g.frames(2);
    let session = g.round.session.as_ref().expect("session");
    assert_eq!(selection::selected_count(&session.map, to, true), 1);
    let start = g.start();
    let action = g.click(start);
    assert_eq!(action, Some(ViewAction::EndRound(TransitionKind::Leave)));
    assert!(!g.hud.blocks_input(), "the map is closed");
    // The round ends as the flow does it; the save has both choices.
    let end = builder
        .end_round(&mut g.round, TransitionKind::Leave, false)
        .expect("the round ends");
    let save = end.save.expect("a save");
    let path = save.path.clone();
    save.payload.write(&path, false).expect("written");
    let loaded = GameSession::load(&path, &path, builder.content(), 5).expect("loads");
    assert_eq!(loaded.map.selected_location, Some(to));
    let here = loaded.map.current_location.expect("location");
    let selected: Vec<&str> = loaded.map.locations[here]
        .missions
        .selected()
        .filter(|m| m.locations.contains(&to) && !m.prefab.selected_automatically())
        .map(|m| m.prefab.identifier.as_str())
        .collect();
    assert_eq!(selected, [list[0].as_str()]);
    // The next round runs there with the mission in its list.
    let next = builder
        .start_round(loaded, &JobContext::detached())
        .expect("the next round");
    let map = &next.session.as_ref().expect("session").map;
    assert!(
        map.locations[here]
            .missions
            .available()
            .any(|m| m.in_round && m.prefab.identifier == list[0])
    );
    assert_eq!(next.campaign.level.end, Some(to));
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn no_text_leaves_its_place() {
    let content = load();
    let dir = Folder::new("map-layout");
    let long = "Donaudampfschifffahrtsgesellschaftskapitän Nowosibirsk-Предпринимательство";
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let (mut round, to) = round(&content, language, &dir.0);
            {
                let session = round.session.as_mut().expect("session");
                let here = session.map.current_location.expect("location");
                for m in session.map.locations[here].missions.available_mut() {
                    let p = Arc::make_mut(&mut m.prefab);
                    p.reward = 1_234_567_890;
                    p.difficulty = Some(4);
                }
                for c in &mut session.map.connections {
                    if let Some(l) = &mut c.level {
                        l.has_beacon_station = true;
                        l.has_hunting_grounds = true;
                    }
                }
                let l = &mut session.map.locations[to];
                l.initial_population = 10;
                l.base_population = 0;
            }
            let what = format!("{language} {size:?}");
            let mut g = Game::new(&content, round, language, size);
            g.hud.open_map();
            g.frames(120);
            g.check(&what);
            for long_name in [false, true] {
                if long_name {
                    let session = g.round.session.as_mut().expect("session");
                    session.map.locations[to].display_name = long.to_owned();
                }
                let at = g.location(to);
                g.click(at);
                g.frames(2);
                assert!(!g.ticks().is_empty(), "{what}: missions");
                let name = format!("map-{language}-{}-{long_name}", size.0);
                g.frames(60);
                g.picture(&name);
                g.check(&what);
                // Its information, then that of every neighbour in view.
                let at = g.location(to);
                g.hud.event(&InputEvent::PointerMoved(at));
                g.frames(45);
                assert_eq!(g.hud.map_parts().0.information(), Some(to), "{what}");
                g.picture(&format!("{name}-box"));
                g.check(&what);
                g.hud.event(&InputEvent::PointerMoved([2.0, 2.0]));
                g.frames(3);
                let session = g.round.session.as_mut().expect("session");
                session.map.selected_location = None;
                session.map.selected_connection = None;
                g.hud.open_map();
                g.frames(2);
            }
            eprintln!("{what}: fits");
        }
    }
}

/// Pictures of the map of every save in `ABYSSAL_SAVE_DIR` (copies), to lay
/// beside screenshots of the original with the same save.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
#[allow(clippy::print_stderr)]
fn saved_maps_are_drawn() {
    let Some(saves) = std::env::var_os("ABYSSAL_SAVE_DIR").map(PathBuf::from) else {
        eprintln!("ABYSSAL_SAVE_DIR not set; skipped");
        return;
    };
    let content = load();
    let rc = crate::play::flow::round_content(&content, &settings("English"));
    let dir = Folder::new("map-saves");
    let files = std::fs::read_dir(&saves).expect("save folder").flatten();
    for file in files.map(|f| f.path()) {
        if file.extension().is_none_or(|e| e != "save") {
            continue;
        }
        let name = file
            .file_stem()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        // Written, if at all, to the scratch folder only.
        let copy = dir.0.join(format!("{name}.save"));
        let session = GameSession::load(&file, &copy, &rc, 1).expect("the save");
        let mut round =
            start_campaign_round(&rc, session, &JobContext::detached()).expect("the round");
        round.campaign.content = Some(Arc::clone(&rc));
        let mut g = Game::new(&content, round, "English", (1920, 1080));
        g.hud.open_map();
        g.frames(120);
        let owned = g.hud.map_parts().1.locations.iter();
        assert!(
            owned
                .filter_map(|l| l.faction.as_ref())
                .all(|f| f.icon.is_some() || f.small_icon.is_some()),
            "{name}: every faction has its icon"
        );
        g.hud.event(&InputEvent::PointerMoved([288.0, 955.0]));
        g.frames(3);
        g.picture(&format!("saved-{name}"));
        g.check(&name);
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The service windows in the game view, headless on the install: opened
//! from their NPC, used with the mouse, saved, loaded and seen in the next
//! round; and their layout with long texts in English, Russian and German
//! at 1920×1080 and 1280×720.
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin abyssal
//! services -- --ignored --nocapture`; `ABYSSAL_SHOTS=<dir>` (and
//! `ABYSSAL_SHOTS_GPU=1`) writes pictures. Saves go to a temporary folder.

mod after_death;
mod clinic;
mod crew_money;
mod crew_people;
mod harbor;
mod hiring;
mod old_save;
mod shipyard;
mod store;
mod teleport;
mod upgrades;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_platform::GameInstall;
use abyssal_sim::EntityId;
use abyssal_ui::{InputEvent, MouseButton, Rect};
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

use super::*;
use crate::view::npcs::{ServiceWindow, use_service};

const DT: f32 = 1.0 / 60.0;
/// A name and a word long enough for any row.
const LONG: &str = "Donaudampfschifffahrtsgesellschaftskapitän Предпринимательство";
const SIZES: [(u32, u32); 2] = [(1920, 1080), (1280, 720)];
const LANGUAGES: [&str; 3] = ["English", "Russian", "German"];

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

fn submarine(content: &crate::play::Content, name: &str) -> PathBuf {
    crate::view::viewer::find_sub(&content.install_root, Path::new(name)).expect("a submarine")
}

/// The game screen as far as the services need it.
struct Game {
    content: Arc<RoundContent>,
    round: BuiltRound,
    services: Services,
    size: (u32, u32),
    sounds: Vec<UiSound>,
}

impl Game {
    /// A new campaign in a city, where every service is, with this much
    /// money.
    fn new(
        content: &crate::play::Content,
        dir: &Folder,
        language: &str,
        size: (u32, u32),
        money: i32,
    ) -> Self {
        let sub = submarine(content, "Humpback");
        Self::with_sub(content, dir, language, size, money, sub)
    }

    /// The same with another submarine.
    fn with_sub(
        content: &crate::play::Content,
        dir: &Folder,
        language: &str,
        size: (u32, u32),
        money: i32,
        sub: PathBuf,
    ) -> Self {
        let setup = NewCampaignSetup {
            sub,
            save_path: dir.0.join("Services.save"),
            seed: "abyssal".to_owned(),
            settings: abyssal_config::CampaignSettings::default(),
            appearance: Vec::new(),
            crew: [("captain", "Ann"), ("mechanic", "Bo"), ("engineer", "Cid")]
                .map(|(j, n)| (j.to_owned(), n.to_owned()))
                .to_vec(),
        };
        let rc = crate::play::flow::round_content(content, &settings(language));
        let mut session = GameSession::new_campaign(setup, &rc, 1).expect("session");
        let c = session.campaign_mut().expect("campaign");
        c.wallet.set_balance(money);
        let map = &mut session.map;
        let city = map
            .locations
            .iter()
            .position(|l| l.location_type.eq_ignore_ascii_case("city"))
            .expect("a city");
        map.current_location = Some(city);
        map.selected_location = None;
        map.selected_connection = None;
        map.discover(city);
        Self::start(content, rc, session, language, size)
    }

    fn start(
        content: &crate::play::Content,
        rc: Arc<RoundContent>,
        session: GameSession,
        language: &str,
        size: (u32, u32),
    ) -> Self {
        let mut round = start_campaign_round(&rc, session, &JobContext::detached()).expect("round");
        round.campaign.content = Some(Arc::clone(&rc));
        Self {
            content: rc,
            round,
            services: Services::new(content, &settings(language), size).expect("windows"),
            size,
            sounds: Vec::new(),
        }
    }

    /// Saves and quits as the pause menu does, then loads that save.
    fn reload(mut self, content: &crate::play::Content, language: &str) -> Self {
        let builder = RoundBuilderImpl::new(Arc::clone(&self.content));
        let save = builder
            .capture_save(&mut self.round)
            .expect("captured")
            .expect("a save");
        let path = save.path.clone();
        save.payload.write(&path, false).expect("written");
        let session = GameSession::load(&path, &path, &self.content, 5).expect("loads");
        Self::start(content, self.content, session, language, self.size)
    }

    fn me(&self) -> EntityId {
        self.round.sim.controlled().expect("somebody is controlled")
    }

    /// Walks up to the NPC of a service and uses it.
    fn visit(&mut self, kind: InteractionType) {
        let npc = self
            .round
            .sim
            .npc_views()
            .into_iter()
            .find(|v| v.kind == kind)
            .unwrap_or_else(|| panic!("no {} NPC in this outpost", kind.name()));
        let at = self
            .round
            .sim
            .character_brief(npc.id)
            .expect("the NPC")
            .position;
        let me = self.me();
        self.round.sim.teleport_character(me, at);
        for _ in 0..30 {
            self.round.sim.tick();
        }
        let asked = use_service(&mut self.round.sim, npc.id, me).expect("a service");
        assert_eq!(asked, ServiceWindow::Service(kind));
        assert!(self.services.open(kind, &mut self.round.view()));
        self.frames(3);
        assert!(self.services.is_open());
    }

    /// One frame: the round goes on behind the window.
    fn frame(&mut self) {
        self.round.sim.tick();
        let mut view = self.round.view();
        self.sounds.extend(self.services.frame(&mut view, DT));
        let mut list = UiDrawList::new(self.size);
        self.services.draw(&mut list);
        assert_eq!(list.cmds.is_empty(), !self.services.is_open());
    }

    /// The window alone.
    fn frame_without_tick(&mut self) {
        let mut view = self.round.view();
        self.sounds.extend(self.services.frame(&mut view, DT));
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    fn point(&mut self, at: Rect) {
        let [x, y] = at.center();
        self.services
            .event(&InputEvent::PointerMoved([x as f32, y as f32]));
        self.frames(2);
    }

    fn click(&mut self, at: Rect) {
        self.point(at);
        for pressed in [true, false] {
            self.services.event(&InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            });
            self.frame();
        }
        // No double clicks.
        self.services.frame(&mut self.round.view(), 0.5);
    }

    fn write(&mut self, text: &str) {
        self.services.event(&InputEvent::Text(text.to_owned()));
        self.frame();
    }

    fn balance(&mut self) -> i32 {
        abyssal_world::services::balance(&self.round.view())
    }

    /// A picture of the screen (`cpu_paint.rs`).
    fn picture(&mut self, name: &str) {
        if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
            let mut list = UiDrawList::new(self.size);
            self.services.draw(&mut list);
            p.save(&list, name);
        }
    }
}

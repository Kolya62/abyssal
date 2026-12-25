// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A server's and a client's simulation of the same hand-written submarine side by side, with what
//! lies between them in a real round: the watch, the bodies as bytes, the client's carrying out.

// Every test file takes what it needs.
#![allow(dead_code)]

pub mod creatures;

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_l10n::TextStore;
use abyssal_net::bridge::events::Applier;
use abyssal_net::bridge::spawns::SubIds;
use abyssal_net::server_watch::{Key, Watch};
use abyssal_net::{BitReader, EntityEventBody, Layouts};
use abyssal_sim::sim::net::NetRole;
use abyssal_sim::{Simulation, World};
use abyssal_world::round::{RoundContent, RoundTexts};

/// Content of nothing but these.
pub fn content(prefabs: &Arc<MapPrefabs>, characters: CharacterPrefabs) -> Arc<RoundContent> {
    Arc::new(RoundContent {
        game_version: abyssal_core::TARGET_GAME_VERSION,
        prefabs: Arc::clone(prefabs),
        characters: Arc::new(characters),
        crew: Arc::default(),
        outposts: Arc::default(),
        map: Arc::default(),
        item_sets: Arc::default(),
        presets: Arc::default(),
        texts: Arc::new(RoundTexts {
            english: TextStore::default(),
            current: TextStore::default(),
        }),
        content_packages: Vec::new(),
        level_objects: None,
        events: None,
    })
}

/// A client: its simulation and what stands between that and the server.
pub struct Listener {
    pub sim: Simulation,
    pub layouts: Layouts,
    applier: Applier,
    /// The events that have come, newest last.
    pub heard: Vec<(u16, EntityEventBody)>,
}

impl Listener {
    fn hear(&mut self, content: &RoundContent, id: u16, body: &[u8]) {
        let mut r = BitReader::new(body);
        let event = self.layouts.read(id, &mut r).expect("reads");
        if let EntityEventBody::Spawner(e) = &event {
            self.layouts.follow(e);
        }
        self.applier.apply(&mut self.sim, content, id, &event);
        self.heard.push((id, event));
        // Nothing is lost here, so everything an inventory waits for has come.
        let held = |_: u16, _: usize| false;
        self.applier.fill_inventories(&mut self.sim, 1, &held);
    }
}

pub struct Stage {
    pub server: Simulation,
    pub client: Listener,
    /// More clients that hear everything from now on.
    pub others: Vec<Listener>,
    pub watch: Watch,
    content: Arc<RoundContent>,
    /// Every different event there has been, for those who come late.
    unique: Vec<Key>,
    now: f64,
}

/// Seconds between two looks for news, as in a round.
const PASS: f64 = 0.1;
const TICKS_PER_PASS: usize = 6;

impl Stage {
    /// `make` builds the simulation the round starts with; `more` adds what the submarines do not
    /// have to the layouts.
    pub fn new(
        content: Arc<RoundContent>,
        world: &World,
        make: &dyn Fn() -> Simulation,
        more: &dyn Fn(&mut Layouts),
    ) -> Self {
        let mut watch = Watch::new(Arc::clone(&content));
        for sub in &world.submarines {
            watch.layouts.add_submarine(sub);
        }
        more(&mut watch.layouts);
        let mut server = make();
        server.set_net_role(NetRole::Server);
        watch.know(&server);
        let client = Self::listener(world, make, &watch.layouts);
        Self {
            server,
            client,
            others: Vec::new(),
            watch,
            content,
            unique: Vec::new(),
            now: 0.0,
        }
    }

    fn listener(world: &World, make: &dyn Fn() -> Simulation, layouts: &Layouts) -> Listener {
        let mut sim = make();
        sim.set_net_role(NetRole::Client);
        Listener {
            sim,
            layouts: layouts.clone(),
            applier: Applier::new(SubIds(world.submarines.iter().map(|s| s.id.0).collect())),
            heard: Vec::new(),
        }
    }

    /// The server looks for news and the client hears them. Returns how many there were.
    pub fn pass(&mut self) -> usize {
        self.now += PASS;
        let news = self.news();
        for key in &news {
            if let Some(event) = self.watch.body(&self.server, key, (1, false), 1) {
                let everybody = std::iter::once(&mut self.client).chain(&mut self.others);
                for listener in everybody {
                    listener.hear(&self.content, event.entity_id, &event.body);
                }
            }
        }
        news.len()
    }

    fn news(&mut self) -> Vec<Key> {
        let mut news = Vec::new();
        self.watch.news(&mut self.server, self.now, &mut news);
        for key in &news {
            if !self.unique.contains(key) {
                self.unique.push(key.clone());
            }
        }
        news
    }

    /// Both run for so many seconds.
    pub fn play(&mut self, seconds: f64) {
        for _ in 0..(seconds / PASS).round() as usize {
            for _ in 0..TICKS_PER_PASS {
                self.server.tick();
                self.client.sim.tick();
            }
            self.pass();
        }
    }

    /// Somebody who joins now: they start with the round's beginning and are told all that has
    /// happened, as it is by now. Then the server says to everybody what makes no sense before.
    pub fn latecomer(
        &mut self,
        world: &World,
        make: &dyn Fn() -> Simulation,
        start: &Layouts,
    ) -> Listener {
        let mut late = Self::listener(world, make, start);
        for key in &self.unique {
            if let Some(event) = self.watch.body(&self.server, key, (2, true), 1) {
                late.hear(&self.content, event.entity_id, &event.body);
            }
        }
        self.watch.caught_up();
        for key in &self.news() {
            if let Some(event) = self.watch.body(&self.server, key, (2, false), 1) {
                late.hear(&self.content, event.entity_id, &event.body);
                self.client
                    .hear(&self.content, event.entity_id, &event.body);
            }
        }
        late
    }
}

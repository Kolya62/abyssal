// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Buying a submarine in the shipyard and changing to it.

use std::collections::BTreeMap;

use abyssal_world::services::shipyard;

use super::*;

impl Game {
    fn yard(&self) -> &ShipyardScreen {
        &self.services.shipyard.screen
    }

    fn whole(&self, what: &str) {
        let problems = self.yard().layout_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }

    /// Presses one of the shipyard's buttons and says yes.
    fn agree(&mut self, button: usize) {
        let at = self.yard().buttons_at()[button].expect("a button");
        self.click(at);
        let yes = self.yard().first_answer().expect("a question");
        self.click(yes);
    }

    /// How many of every item are in the main submarine, crates and
    /// cabinets included, but not what the crew carries.
    fn things(&self) -> BTreeMap<String, usize> {
        let main = self.round.info.main_sub;
        let mut out = BTreeMap::new();
        for t in self.round.sim.trade_items() {
            if t.sub == Some(main) && t.character.is_none() {
                *out.entry(t.prefab.to_lowercase()).or_insert(0) += 1;
            }
        }
        out
    }
}

/// How many of every item a submarine of the save has.
fn things_in(g: &Game, name: &str) -> BTreeMap<String, usize> {
    let s = g.round.session.as_ref().expect("session");
    let entry = s
        .archive
        .subs
        .iter()
        .find(|e| e.name == name)
        .expect("kept");
    let path = Path::new(&entry.entry_name);
    let doc = abyssal_formats::sub_file::parse_submarine_bytes(path, &entry.data, true)
        .expect("readable");
    let mut out = BTreeMap::new();
    for e in doc.root.children.iter().filter(|c| c.is("Item")) {
        let id = e.attr("identifier").unwrap_or("").to_lowercase();
        *out.entry(id).or_insert(0) += 1;
    }
    out
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn the_crew_moves_to_a_new_submarine() {
    let content = load();
    let dir = Folder::new("shipyard");
    let mut g = Game::new(&content, &dir, "English", (1920, 1080), 1_000_000);
    let old = shipyard::current(&g.round.view());
    g.visit(InteractionType::PurchaseSub);
    for s in &g.services.shipyard.model.ships {
        eprintln!("{} tier {} {} mk", s.label.name, s.info.tier, s.price);
    }
    g.picture("shipyard-start");
    g.whole("start");
    let ship = g.services.shipyard.model.ships[0].clone();
    let name = ship.info.name.clone();
    let money = g.balance();
    g.agree(0);
    assert_eq!(g.balance(), money - ship.price);
    assert!(shipyard::is_owned(&g.round.view(), &name));
    assert!(!g.services.shipyard.model.ships.contains(&ship), "sold");
    assert_eq!(shipyard::pending_switch(&g.round.view()), None);
    g.whole("bought");
    // It is still there after loading, and the crew has not moved.
    let mut g = g.reload(&content, "English");
    assert_eq!(shipyard::current(&g.round.view()), old);
    assert!(shipyard::is_owned(&g.round.view(), &name));
    // At the terminal: change to it, the things come along.
    let terminal = g
        .round
        .records
        .submarines
        .iter()
        .flat_map(|s| &s.entities)
        .find(|e| match &e.kind {
            abyssal_sim::EntityKind::Item(i) => {
                g.content.prefabs.items[i.prefab].identifier == "outpostterminal"
            }
            _ => false,
        })
        .expect("a terminal")
        .id;
    let me = g.me();
    let at = g.round.sim.item_world_position(terminal).expect("a place");
    g.round.sim.teleport_character(me, at);
    for _ in 0..30 {
        g.round.sim.tick();
    }
    assert!(g.round.sim.select_item(me, Some(terminal)));
    let mut view = g.round.view();
    g.services
        .shipyard
        .follow_terminal(&mut view, &g.services.shared);
    assert!(g.services.is_open());
    g.frame_without_tick();
    g.picture("shipyard-terminal");
    g.whole("terminal");
    let index = g
        .services
        .shipyard
        .model
        .ships
        .iter()
        .position(|s| s.info.name == name)
        .expect("the new one");
    let at = g.yard().display_of(index).expect("a display");
    g.click(at);
    let c = Arc::clone(&g.content);
    let mut moving: BTreeMap<String, usize> = BTreeMap::new();
    let ids = shipyard::movable(&g.round.view(), &c);
    for t in g.round.sim.trade_items() {
        if ids.contains(&t.id) {
            *moving.entry(t.prefab.to_lowercase()).or_insert(0) += 1;
        }
    }
    let before = g.things();
    eprintln!(
        "moving {} of {} things",
        ids.len(),
        before.values().sum::<usize>()
    );
    let stay: Vec<_> = before
        .iter()
        .filter(|(id, n)| moving.get(*id) != Some(n))
        .map(|(id, n)| (id, n - moving.get(id).copied().unwrap_or(0)))
        .collect();
    eprintln!("staying: {stay:?}");
    let own = things_in(&g, &name);
    // Weapons, tools and medicines are carried in the hand too.
    for id in ["fuelrod", "weldingtool", "crowbar", "antibiotics"] {
        let n = before.get(id).copied().unwrap_or(0);
        assert_eq!(moving.get(id).copied().unwrap_or(0), n, "{id}");
        assert!(n > 0, "no {id} to try it with");
    }
    // Extinguishers belong to their submarine (`donttransferbetweensubs`).
    assert!(before.contains_key("extinguisher") && !moving.contains_key("extinguisher"));
    g.agree(1);
    assert!(shipyard::pending_switch(&g.round.view()).is_some_and(|p| p.transfer));
    g.picture("shipyard-chosen");
    // The other windows know: nothing more is done to the old one.
    assert!(!abyssal_world::services::refit::can_refit(&g.round.view()));
    let g2 = g.reload(&content, "English");
    let mut g = g2;
    assert_eq!(shipyard::current(&g.round.view()), name);
    assert!(shipyard::is_owned(&g.round.view(), &old));
    let after = g.things();
    let missing: Vec<_> = moving
        .iter()
        .filter(|(id, n)| after.get(*id).copied().unwrap_or(0) < **n)
        .map(|(id, n)| (id, n, after.get(id)))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    // Nothing comes out of nowhere, but for the crates things came in.
    for (id, n) in &after {
        let known = [&own, &moving].map(|m| m.get(id).copied().unwrap_or(0));
        assert!(
            *n <= known[0] + known[1] || id.contains("crate"),
            "{id}: {n}, {known:?}"
        );
    }
    // Nothing is in both: what stayed is what did not go.
    let left = things_in(&g, &old);
    for (id, n) in &moving {
        let stay = before[id] - n;
        assert_eq!(left.get(id).copied().unwrap_or(0), stay, "{id}");
    }
    // And the old one is empty.
    let s = g.round.session.as_ref().expect("session");
    let left = s.archive.subs.iter().find(|e| e.name == old).expect("kept");
    let info = shipyard::header(left).expect("readable");
    assert!(info.no_items);
    // Another save and load changes nothing.
    let g = g.reload(&content, "English");
    assert_eq!(g.things(), after);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn no_text_leaves_its_place() {
    let content = load();
    let dir = Folder::new("shipyard-layout");
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let mut g = Game::new(&content, &dir, language, size, 1_999_999_999);
            {
                let s = g.round.session.as_mut().expect("session");
                s.archive.session.campaign.as_mut().expect("campaign");
                let here = s.map.current_location.expect("location");
                s.map.locations[here].display_name = LONG.to_owned();
            }
            g.visit(InteractionType::PurchaseSub);
            let n = g.services.shipyard.model.ships.len();
            let mut problems = Vec::new();
            for i in 0..n {
                if i > 0 && i % 4 == 0 {
                    let next = g.yard().page_button(1).expect("a page");
                    g.click(next);
                }
                let at = g.yard().display_of(i).expect("a display");
                g.click(at);
                problems.extend(g.yard().layout_problems());
                if i == 0 {
                    g.picture(&format!("shipyard-{language}-{}", size.0));
                }
            }
            assert!(problems.is_empty(), "{what}: {problems:#?}");
            eprintln!("{what}: {n} submarines fit");
        }
    }
}

// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Upgrades, exchanged turrets and repairs bought in a city.

use abyssal_sim::EntityKind;
use abyssal_sim::upgrades::UpgradeEntry;
use abyssal_ui::screens::upgrade_store::{Module, RefitAction, Repair, SlotState, Tab};

use super::*;

impl Game {
    fn tab(&mut self, tab: Tab) {
        let at = self.services.upgrades.screen.tab_button(tab);
        self.click(at.expect("a tab"));
        self.frames(3);
    }

    /// Brings an entry of the list on the left to its top, with the
    /// wheel: those far down cannot be clicked.
    fn entry_at(&mut self, index: usize) {
        while self.services.upgrades.screen.chosen() < index {
            self.turn();
        }
        self.frames(60);
    }

    /// Orders something and answers the question.
    fn order(&mut self, action: &RefitAction) {
        let at = self.services.upgrades.screen.button_of(action);
        self.click(at.unwrap_or_else(|| panic!("no button for {action:?}")));
        let yes = self.services.upgrades.screen.first_answer();
        self.click(yes.unwrap_or_else(|| panic!("no question for {action:?}")));
    }

    fn upgrades_fit(&self, what: &str) {
        let problems = self.services.upgrades.screen.layout_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }

    fn category(&self, name: &str) -> usize {
        let all = &self.services.upgrades.model.categories;
        all.iter()
            .position(|c| c.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    /// The first thing on offer in a category that needs no materials.
    fn cheap(&self, category: usize) -> Module {
        let c = &self.services.upgrades.model.categories[category];
        c.modules
            .iter()
            .find(|m| m.can_buy && m.materials.is_empty())
            .unwrap_or_else(|| panic!("nothing in {}", c.name))
            .clone()
    }

    /// Prefabs of the turrets of the main submarine.
    fn turrets(&self) -> Vec<String> {
        self.tagged("turret")
    }

    /// Prefabs of the items with a tag.
    fn tagged(&self, tag: &str) -> Vec<String> {
        let sub = &self.round.records.submarines[self.round.info.main_sub];
        sub.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Item(i) => self.content.prefabs.items.get(i.prefab),
                _ => None,
            })
            .filter(|p| p.tags.iter().any(|t| t == tag))
            .map(|p| p.identifier.clone())
            .collect()
    }

    /// How many entities of the main submarine have a module, and its
    /// level.
    fn fitted(&self, module: usize) -> (usize, i32) {
        let sub = &self.round.records.submarines[self.round.info.main_sub];
        let levels: Vec<i32> = sub
            .entities
            .iter()
            .flat_map(|e| match &e.kind {
                EntityKind::Item(i) => &i.upgrades[..],
                EntityKind::Structure(s) => &s.upgrades[..],
                _ => &[],
            })
            .filter_map(|u| match u {
                UpgradeEntry::Known(u) if u.module == module => Some(u.level),
                _ => None,
            })
            .collect();
        (levels.len(), levels.into_iter().max().unwrap_or(0))
    }

    /// Goes on to a level between two locations, as the next journey does.
    fn depart(self, content: &crate::play::Content, language: &str) -> Self {
        let rc = Arc::clone(&self.content);
        let size = self.size;
        let mut round = self.round;
        abyssal_world::campaign::round_end::capture_round(&rc, &mut round);
        let mut session = round.session.take().expect("a session");
        let map = &mut session.map;
        let here = map.current_location.expect("a location");
        let way = map
            .connections
            .iter()
            .position(|c| c.locations.contains(&here) && !c.locked && c.level.is_some())
            .expect("a way");
        let other = map.connections[way].locations;
        let to = if other[0] == here { other[1] } else { other[0] };
        map.selected_connection = Some(way);
        map.selected_location = Some(to);
        session.next_round = Some(abyssal_world::session::NextRound {
            data: session.map.connections[way].level.clone().expect("a level"),
            mirror: false,
        });
        Self::start(content, rc, session, language, size)
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn what_was_ordered_is_there_after_departure() {
    let content = load();
    let dir = Folder::new("upgrades");
    let mut g = Game::new(&content, &dir, "English", (1920, 1080), 1_000_000);
    let before = g.turrets();
    let loaders = g.tagged("turretammosource");
    eprintln!("turrets {before:?}");
    g.visit(InteractionType::Upgrade);
    g.picture("upgrades-start");
    g.upgrades_fit("start");
    for c in &g.services.upgrades.model.categories {
        eprintln!("{} {}", c.name, c.enabled);
        for m in &c.modules {
            eprintln!("   {} {}/{} {} mk", m.name, m.level, m.max, m.price);
        }
    }
    // A level of something for the pumps.
    let pumps = g.category("Pumps");
    g.entry_at(pumps);
    let m = g.cheap(pumps);
    let money = g.balance();
    g.order(&RefitAction::Buy(m.id));
    assert_eq!(g.balance(), money - m.price);
    assert!(g.sounds.contains(&UiSound::ConfirmTransaction));
    let now = g.services.upgrades.model.categories[pumps].clone();
    let now = now.modules.iter().find(|o| o.id == m.id).expect("module");
    assert_eq!(now.level, m.level + 1);
    g.picture("upgrades-pumps");
    // Another turret.
    g.tab(Tab::Customize);
    g.upgrades_fit("exchanges");
    let model = g.services.upgrades.model.clone();
    // A turret with something to load it.
    let is_gun = |id: i64| {
        let view = g.round.session.as_ref().expect("session");
        let slot = &view.services.refit.slots[&id];
        g.content.prefabs.items[slot.prefab].identifier == "coilgun"
    };
    let (index, slot) = model
        .slots
        .iter()
        .enumerate()
        .find(|(_, s)| s.leads && is_gun(s.id) && s.choices.iter().any(|c| c.price > 0))
        .expect("a turret to exchange");
    g.entry_at(index);
    let choice = slot.choices.iter().find(|c| c.price > 0).expect("one");
    eprintln!(
        "{}: {} → {} for {}",
        slot.label, slot.name, choice.name, choice.price
    );
    g.picture("upgrades-exchange");
    let money = g.balance();
    let swap = RefitAction::Swap(slot.id, choice.item);
    g.order(&swap);
    assert_eq!(g.balance(), money - choice.price);
    let state = |g: &Game| g.services.upgrades.model.slots[index].state;
    assert_eq!(state(&g), SlotState::Pending);
    g.picture("upgrades-exchanged");
    // Repairs, once something is broken.
    let sub = g.round.info.main_sub;
    let wall = g.round.records.submarines[sub]
        .entities
        .iter()
        .find(|e| {
            matches!(&e.kind, EntityKind::Structure(s)
                if g.content.prefabs.structures.get(s.prefab).is_some_and(|p| p.body)
                    && !s.indestructible)
        })
        .expect("a wall")
        .id;
    let quiet = abyssal_sim::sim::walls::DamageFlags {
        create_network_event: false,
        create_explosion_effect: false,
        ..Default::default()
    };
    g.round.sim.set_wall_damage(wall, 0, 300.0, None, quiet);
    let damage = g.round.sim.wall_damage_of(&[sub]);
    eprintln!("wall damage {damage}");
    assert!(damage >= 20.0);
    g.tab(Tab::Maintenance);
    g.frames(40);
    g.picture("upgrades-repairs");
    g.upgrades_fit("repairs");
    let price = g.services.upgrades.model.repairs[0].price;
    let money = g.balance();
    g.order(&RefitAction::Repair(Repair::Hull));
    assert_eq!(g.balance(), money - price);
    assert!(!g.services.upgrades.model.repairs[0].needed, "paid");
    // The same outpost after loading: everything still waits, the walls
    // are whole.
    let module = m.id % g.content.prefabs.upgrades.modules.len();
    let fitted = g.fitted(module);
    let mut g = g.reload(&content, "English");
    assert_eq!(g.turrets(), before);
    assert_eq!(g.fitted(module), fitted);
    assert_eq!(g.round.sim.wall_damage_of(&[sub]), 0.0);
    g.visit(InteractionType::Upgrade);
    g.tab(Tab::Customize);
    assert_eq!(state(&g), SlotState::Pending);
    // On the way everything is there.
    let mut g = g.depart(&content, "English");
    let after = g.turrets();
    eprintln!("turrets {after:?}");
    assert_eq!(after.len(), before.len());
    let new = &g.content.prefabs.items[choice.item].identifier;
    let count = |list: &[String]| list.iter().filter(|t| *t == new).count();
    assert!(count(&after) > count(&before), "{new}");
    eprintln!("loaders {loaders:?} → {:?}", g.tagged("turretammosource"));
    assert_ne!(g.tagged("turretammosource"), loaders);
    let (n, level) = g.fitted(module);
    eprintln!("the upgrade is on {n} items, level {level}");
    assert!(n > 0);
    assert_eq!(level, m.level + 1);
    for _ in 0..30 {
        g.round.sim.tick();
    }
    let g = g.reload(&content, "English");
    assert_eq!(g.turrets(), after, "saved");
    assert_eq!(g.fitted(module), (n, level));
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn no_text_leaves_its_place() {
    let content = load();
    let dir = Folder::new("upgrades-layout");
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let mut g = Game::new(&content, &dir, language, size, 1_999_999_999);
            {
                let s = g.round.session.as_mut().expect("session");
                let here = s.map.current_location.expect("location");
                s.map.locations[here].mechanical_price_multiplier = 10.0;
            }
            g.visit(InteractionType::Upgrade);
            let mut problems = Vec::new();
            let n = g.services.upgrades.model.categories.len();
            for i in 0..n {
                if g.services.upgrades.model.categories[i].enabled {
                    // Over the wheel: entries far down cannot be clicked.
                    while g.services.upgrades.screen.chosen() < i {
                        g.turn();
                    }
                    let p = g.services.upgrades.screen.layout_problems();
                    problems.extend(p.into_iter().map(|p| format!("{i}: {p}")));
                }
            }
            g.picture(&format!("upgrades-{language}-{}", size.0));
            g.tab(Tab::Customize);
            problems.extend(g.services.upgrades.screen.layout_problems());
            g.picture(&format!("upgrades-exchange-{language}-{}", size.0));
            g.tab(Tab::Maintenance);
            problems.extend(g.services.upgrades.screen.layout_problems());
            g.picture(&format!("upgrades-repairs-{language}-{}", size.0));
            assert!(problems.is_empty(), "{what}: {problems:#?}");
            eprintln!("{what}: fits");
        }
    }
}

impl Game {
    /// One notch down over the list on the left.
    fn turn(&mut self) {
        let at = self.services.upgrades.screen.wheel_area();
        self.point(at);
        self.services.event(&InputEvent::Wheel(-1.0));
        self.frames(2);
    }
}

impl Game {
    /// A built-in terminal or monitor of the main submarine shows
    /// minerals. (Handheld sonars, which come with the supplies, have a
    /// scanner of their own.)
    fn finds_minerals(&self) -> bool {
        const BUILT_IN: [&str; 3] = ["sonarmonitor", "statusmonitor", "navterminal"];
        let sub = &self.round.records.submarines[self.round.info.main_sub];
        let mut sonars = 0;
        let mut found = false;
        for e in &sub.entities {
            let EntityKind::Item(i) = &e.kind else {
                continue;
            };
            let p = &self.content.prefabs.items[i.prefab];
            if !p.tags.iter().any(|t| BUILT_IN.contains(&t.as_str())) {
                continue;
            }
            if let Some(s) = self.round.sim.sonar(e.id) {
                sonars += 1;
                found |= s.has_mineral_scanner;
            }
        }
        assert!(sonars > 0, "a submarine has a sonar");
        found
    }
}

/// The mineral scanner is sold for scouts and transports, and refused for
/// attack submarines and those without a class.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn mineral_scanners_are_for_scouts_and_transports() {
    use abyssal_world::services::refit::{self, Offer};

    let content = load();
    let dir = Folder::new("scanner");
    // No game submarine is without a class: a copy of one.
    let bytes = std::fs::read(submarine(&content, "Humpback")).expect("readable");
    let xml = abyssal_formats::save::inflate(&bytes).expect("packed");
    let mut doc = abyssal_xml::RawDocument::parse_bytes(&xml).expect("a submarine");
    assert!(doc.root.remove_attr("class"));
    let classless = dir.0.join("Classless.sub");
    let packed = abyssal_formats::save::write::gzip(&doc.to_bytes());
    std::fs::write(&classless, packed).expect("written");
    for (sub, class, allowed) in [
        (submarine(&content, "Dugong"), "Scout", true),
        (submarine(&content, "Mule"), "Transport", true),
        (submarine(&content, "Humpback"), "Attack", false),
        (classless, "Undefined", false),
    ] {
        let header = abyssal_formats::sub_info::SubInfo::read(&sub).expect("a header");
        assert_eq!(header.class.key(), class);
        let mut g = Game::with_sub(&content, &dir, "English", (1920, 1080), 1_000_000, sub);
        let u = &g.content.prefabs.upgrades;
        let module = u.module_index("enablemineralscanner").expect("the scanner");
        let category = u
            .categories
            .iter()
            .position(|c| c.identifier == "monitors")
            .expect("monitors");
        let offer = Offer { category, module };
        let modules = u.modules.len();
        assert!(!g.finds_minerals());
        g.visit(InteractionType::Upgrade);
        let monitors = g.category("Monitors");
        let shown = g.services.upgrades.model.categories[monitors].clone();
        let m = shown
            .modules
            .iter()
            .find(|m| m.id % modules == module)
            .expect("listed")
            .clone();
        eprintln!(
            "{class}: most {}, on sale {}, {} mk",
            m.max, m.can_buy, m.price
        );
        assert_eq!(
            (shown.enabled, m.can_buy, m.max > 0),
            (allowed, allowed, allowed)
        );
        g.entry_at(monitors);
        let money = g.balance();
        let buy = RefitAction::Buy(m.id);
        if allowed {
            g.order(&buy);
            assert_eq!(g.balance(), money - m.price);
        } else {
            assert!(g.services.upgrades.screen.button_of(&buy).is_none());
        }
        // One is the most, and the rule does not depend on the window.
        let c = Arc::clone(&g.content);
        let money = g.balance();
        assert!(!refit::buy(&mut g.round.view(), &c, offer));
        assert_eq!(g.balance(), money);
        let g = g.depart(&content, "English");
        assert_eq!(g.finds_minerals(), allowed, "{class} on the way");
        let g = g.reload(&content, "English");
        assert_eq!(g.finds_minerals(), allowed, "{class} after loading");
    }
}

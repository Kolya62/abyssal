// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A campaign round in a submarine with a drone, with the install's
//! content: what happens in either of them comes back from a save, with the
//! crew's orders and what is in its pockets
//! (`docs/specs/submarine-format.md` §4.9, §4.10;
//! `docs/specs/save-format.md` §12.12). Saves go to a temporary folder;
//! with `ABYSSAL_KEEP_SAVE=<file>` a copy of the last one goes there.
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! shuttle_save_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::session::OwnedSub;
use abyssal_formats::save::write::gzip;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::crew::{Order, OrderTarget};
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::round_state::update;
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::services::shipyard;
use abyssal_world::session::{GameSession, NewCampaignSetup};
use abyssal_xml::{Document, Element};

mod install;
use install::{Scratch, content};

fn submarine(name: &str) -> std::path::PathBuf {
    let root = GameInstall::discover(None).unwrap().root;
    let path = root.join(format!("Content/Submarines/{name}.sub"));
    CaseInsensitiveResolver::new().resolve(&path).unwrap().path
}

fn session(content: &RoundContent, scratch: &Scratch) -> GameSession {
    let crew = ["captain", "mechanic", "engineer"];
    let setup = NewCampaignSetup {
        sub: submarine("Remora"),
        save_path: scratch.0.join("Drone.save"),
        seed: "drone".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: crew.map(|j| (j.to_owned(), format!("The {j}"))).to_vec(),
    };
    GameSession::new_campaign(setup, content, 1).unwrap()
}

fn start(content: &RoundContent, s: GameSession) -> BuiltRound {
    let mut r = start_campaign_round(content, s, &JobContext::detached()).unwrap();
    // As the game's view does it (`view/crew.rs`).
    let root = GameInstall::discover(None).unwrap().root;
    let text = std::fs::read(root.join("Content/Orders.xml")).unwrap();
    let mut orders = abyssal_content::orders::OrderPrefabs::default();
    orders.add_file(&Document::parse_bytes(&text).unwrap().root);
    r.sim.set_order_prefabs(Arc::new(orders));
    r
}

fn run(round: &mut BuiltRound, content: &RoundContent, ticks: usize) {
    for _ in 0..ticks {
        round.sim.tick();
        update(&mut round.view(), content, 1.0 / 60.0);
    }
}

/// Saves the running round and loads it again.
fn save_and_load(
    content: &RoundContent,
    builder: &RoundBuilderImpl,
    round: &mut BuiltRound,
) -> GameSession {
    let request = builder.capture_save(round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    if let Some(keep) = std::env::var_os("ABYSSAL_KEEP_SAVE") {
        std::fs::copy(&path, Path::new(&keep)).unwrap();
    }
    GameSession::load(&path, &path, content, 1).unwrap()
}

fn drone(round: &BuiltRound) -> usize {
    let main = round.info.main_sub;
    let mut subs = round.records.submarines.iter();
    subs.position(|s| s.parent == Some(main)).unwrap()
}

fn hulls(round: &BuiltRound, sub: usize) -> Vec<(EntityId, i32)> {
    let all = round.records.submarines[sub].entities.iter();
    all.filter(|e| round.sim.hull_center(e.id).is_some() && round.sim.live_hull(e.id).is_some())
        .map(|e| (e.id, e.rect.w))
        .collect()
}

fn widest_hull(round: &BuiltRound, sub: usize) -> EntityId {
    let all = hulls(round, sub).into_iter();
    all.max_by_key(|h| h.1).unwrap().0
}

/// Water and oxygen of every room.
fn waters(round: &BuiltRound, sub: usize) -> Vec<[f32; 2]> {
    let all = hulls(round, sub).into_iter();
    all.filter_map(|(id, _)| round.sim.live_hull(id))
        .map(|h| [h.water, h.oxygen])
        .collect()
}

/// The first item of a kind in submarine `sub`, not in anybody's pocket.
fn item(sim: &Simulation, sub: usize, kind: &str) -> EntityId {
    let all = sim.item_saves();
    let found = all.iter().find(|i| {
        i.sub == sub
            && i.identifier.eq_ignore_ascii_case(kind)
            && !matches!(i.place, ItemPlace::Character { .. })
    });
    found.unwrap_or_else(|| panic!("no {kind} in {sub}")).id
}

/// What a crew member carries of a kind, containers included.
fn carried(sim: &Simulation, who: EntityId, kind: &str) -> Vec<EntityId> {
    let store = sim.inventories().unwrap();
    let mut open = store
        .get(store.character_inventory(who).unwrap())
        .unwrap()
        .all_items();
    let mut all = Vec::new();
    while let Some(id) = open.pop() {
        all.push(id);
        for inv in store.owned_by(id) {
            open.extend(store.get(*inv).unwrap().all_items());
        }
    }
    let saves = sim.item_saves();
    let of_kind = |id: &EntityId| {
        let mut s = saves.iter();
        s.any(|s| s.id == *id && s.identifier.eq_ignore_ascii_case(kind))
    };
    all.retain(of_kind);
    all.sort_unstable_by_key(|i| i.0);
    all.dedup();
    all
}

fn attr(sim: &Simulation, id: EntityId, component: &str, name: &str) -> String {
    let all = sim.live_components(id);
    let mut of = all
        .iter()
        .filter(|c| c.name.eq_ignore_ascii_case(component));
    let a = of.find_map(|c| {
        c.attributes
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
    });
    a.unwrap_or_else(|| panic!("no {component} {name}"))
        .value
        .clone()
}

/// How many of each kind lie in a submarine, by the kind of what holds them.
fn census(sim: &Simulation, sub: usize) -> HashMap<(String, String), usize> {
    let all = sim.item_saves();
    let mut out = HashMap::default();
    for i in all.iter().filter(|i| i.sub == sub) {
        let holder = match i.place {
            ItemPlace::Free => String::new(),
            ItemPlace::Character { .. } => continue,
            ItemPlace::Container { container, .. } => {
                let mut holders = all.iter();
                let h = holders.find(|h| h.id == container);
                h.map_or_else(String::new, |h| h.identifier.clone())
            }
        };
        *out.entry((i.identifier.clone(), holder)).or_default() += 1;
    }
    out
}

fn document(session: &GameSession, name: &str) -> Element {
    let entry = session
        .archive
        .subs
        .iter()
        .find(|s| s.name == name)
        .unwrap();
    let xml = abyssal_formats::save::inflate(&entry.data).unwrap();
    Document::parse(std::str::from_utf8(&xml).unwrap())
        .unwrap()
        .root
}

fn differences(a: &Element, b: &Element, path: &str, out: &mut Vec<String>) {
    let mut names: Vec<&String> = a
        .attributes
        .iter()
        .chain(&b.attributes)
        .map(|(k, _)| k)
        .collect();
    names.sort_unstable();
    names.dedup();
    for k in names {
        if a.attr(k) != b.attr(k) {
            out.push(format!("{path} {k}: {:?} -> {:?}", a.attr(k), b.attr(k)));
        }
    }
    if a.children.len() != b.children.len() {
        let (n, m) = (a.children.len(), b.children.len());
        let new: Vec<&str> = b.children.iter().skip(n).map(|c| &*c.name).collect();
        let new = &new[..new.len().min(5)];
        out.push(format!("{path}: {n} -> {m} children, new {new:?}"));
        return;
    }
    for (x, y) in a.children.iter().zip(&b.children) {
        let id = y.attr("ID").or_else(|| y.attr("identifier")).unwrap_or("");
        differences(x, y, &format!("{path}/{}{id}", y.name), out);
    }
}

/// Elements and attributes of `a` that `b` has not.
fn missing(a: &Element, b: &Element, path: &str, out: &mut Vec<String>) {
    let here = format!("{path}/{}", a.name);
    for (k, v) in &a.attributes {
        if b.attr(k).is_none() {
            out.push(format!("{here} {k}={v}"));
        }
    }
    let mut taken = vec![false; b.children.len()];
    for x in &a.children {
        // The one that looks most like it: the same name and identity.
        let who = |e: &Element| {
            let of = |k: &str| e.attr(k).map(str::to_owned);
            [of("identifier"), of("name"), of("i"), of("ID")]
        };
        let mut all = b.children.iter().enumerate();
        let same = |e: &Element| e.name == x.name && who(e) == who(x);
        let found = all.position(|(k, e)| !taken[k] && same(e));
        let mut all = b.children.iter().enumerate();
        let found = found.or_else(|| all.position(|(k, e)| !taken[k] && e.name == x.name));
        match found {
            Some(k) => {
                taken[k] = true;
                missing(x, &b.children[k], &here, out);
            }
            None => out.push(format!("{here}/{} {:?}", x.name, x.attributes)),
        }
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn what_happened_in_a_submarine_and_its_drone_comes_back() {
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("drone-save");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 60);
    let (main, small) = (round.info.main_sub, drone(&round));
    let [captain, mechanic, engineer] = round.info.crew[..] else {
        panic!("crew {:?}", round.info.crew)
    };
    let (ship_hull, drone_hull) = (widest_hull(&round, main), widest_hull(&round, small));
    let sim = &mut round.sim;

    // Things move: from the ship to the drone, new ones into both, one
    // loose on the floor of the drone, one out of a pocket.
    let holder = |sim: &Simulation, sub: usize| {
        let saves = sim.item_saves();
        let with_room = saves
            .iter()
            .filter(|i| i.sub == sub && i.place == ItemPlace::Free);
        let mut with_room = with_room.filter(|i| {
            i.containers
                .first()
                .is_some_and(|c| c.len() >= 4 && c.iter().filter(|s| s.is_empty()).count() >= 3)
        });
        with_room
            .find(|i| i.identifier.contains("cabinet") || i.identifier.contains("locker"))
            .unwrap_or_else(|| panic!("no cabinet in {sub}"))
            .id
    };
    let (ship_box, drone_box) = (holder(sim, main), holder(sim, small));
    let radio = carried(sim, mechanic, "headset")[0];
    assert!(sim.set_radio_channel(radio, 1234));
    assert!(sim.put_in_container(drone_box, 0, radio, None));
    let own_radio = carried(sim, engineer, "headset")[0];
    assert!(sim.set_radio_channel(own_radio, 77));
    let blade = sim
        .spawn_item_in_container(ship_box, 0, "divingknife")
        .unwrap();
    let suit = sim.spawn_item_in_container(drone_box, 0, "wrench").unwrap();
    sim.set_item_condition(suit, 41.0);
    // The knife changes the submarine.
    assert!(sim.put_in_container(drone_box, 0, blade, None));
    // Doors, water, walls, marks.
    assert!(sim.set_all_doors(true) > 5);
    for h in [ship_hull, drone_hull] {
        assert!(sim.edit_water(sim.hull_center(h).unwrap(), 20_000.0));
    }
    let wall = |sim: &Simulation, sub: usize| {
        let mut all = round.records.submarines[sub].entities.iter().map(|e| e.id);
        all.find(|id| sim.wall(*id).is_some_and(|w| w.has_body && !w.platform))
            .unwrap()
    };
    let (ship_wall, drone_wall) = (wall(sim, main), wall(sim, small));
    // Not enough to let water in.
    assert!(sim.damage_wall_section(ship_wall, 0, 4.0, None));
    assert!(sim.damage_wall_section(drone_wall, 0, 5.0, None));
    let prefab = |sim: &Simulation, id: &str| {
        let order = sim.order_prefabs();
        order
            .get(id)
            .unwrap_or_else(|| panic!("no order {id}"))
            .clone()
    };
    let mut ignore = Order::new(prefab(sim, "ignorethis"));
    ignore.target = OrderTarget::Entity(ship_box);
    assert!(sim.issue_order(None, ignore, "", true));
    let mut scrap = Order::new(prefab(sim, "deconstructthis"));
    scrap.target = OrderTarget::Entity(suit);
    assert!(sim.issue_order(None, scrap, "", true));
    // Orders: a machine, a place, something in the drone, nothing.
    let reactor = item(sim, main, "reactor1");
    let mut operate = Order::new(prefab(sim, "operatereactor"));
    operate.option = "powerup".to_owned();
    operate.target = OrderTarget::Entity(reactor);
    operate.giver = Some(captain);
    assert!(sim.set_character_order(engineer, operate, true));
    let place = sim.hull_center(drone_hull).unwrap();
    let mut wait = Order::new(prefab(sim, "wait"));
    wait.target = OrderTarget::Position {
        pos: [place[0] + 10.0, place[1]],
        hull: Some(drone_hull),
    };
    assert!(sim.set_character_order(mechanic, wait, true));
    let repair = Order::new(prefab(sim, "repairsystems"));
    let mut repair = repair;
    repair.manual_priority = 2;
    assert!(sim.set_character_order(mechanic, repair, true));
    // A wrench is half-made.
    let fabricator = item(sim, main, "fabricator");
    let table = sim.fabricator_view(fabricator).unwrap().table;
    let wrench_recipe = table.iter().find_map(|(prefab, recipe, hash)| {
        let p = &content.prefabs.items[*prefab];
        (p.identifier == "wrench").then(|| (p.recipes[*recipe].clone(), *hash))
    });
    let (recipe, hash) = wrench_recipe.unwrap();
    for r in &recipe.items {
        for _ in 0..r.amount {
            let id = r.identifier.as_deref().unwrap();
            assert!(sim.spawn_item_in_container(fabricator, 0, id).is_some());
        }
    }
    assert!(sim.start_fabrication(fabricator, hash, Some(engineer), 1));
    // Some time passes.
    run(&mut round, &content, 30);
    let sim = &round.sim;
    let orders = |sim: &Simulation, who: EntityId| {
        let all = sim.character_orders(who).into_iter();
        all.map(|o| {
            (
                o.identifier().to_owned(),
                o.option.clone(),
                o.manual_priority,
            )
        })
        .collect::<Vec<_>>()
    };
    let before = (
        census(sim, main),
        census(sim, small),
        waters(&round, small),
        waters(&round, main),
        orders(sim, mechanic),
        orders(sim, engineer),
    );
    assert_eq!(before.4.len(), 2, "{:?}", before.4);
    let making = sim.fabricator_view(fabricator).unwrap();
    assert!(making.remaining > 0.0 && making.remaining < making.required);
    let battery = {
        let all = sim.item_saves();
        let mut of_drone = all.iter().filter(|i| i.sub == small);
        of_drone.find(|i| i.identifier == "battery").map(|i| i.id)
    };
    let charge = battery.map(|b| attr(sim, b, "PowerContainer", "Charge"));

    let loaded = save_and_load(&content, &builder, &mut round);
    let first = document(&loaded, "Remora");
    let mut second = start(&content, loaded);
    let (main, small) = (second.info.main_sub, drone(&second));
    let sim = &second.sim;
    // Everything is where it was, in both.
    let diff = |a: &HashMap<(String, String), usize>, b: &HashMap<_, usize>| {
        let mut out = Vec::new();
        for k in a.keys().chain(b.keys()) {
            if a.get(k) != b.get(k) {
                out.push(format!("{k:?}: {:?} -> {:?}", a.get(k), b.get(k)));
            }
        }
        out
    };
    let lost = diff(&before.0, &census(sim, main));
    assert!(lost.is_empty(), "ship: {lost:#?}");
    let lost = diff(&before.1, &census(sim, small));
    assert!(lost.is_empty(), "drone: {lost:#?}");
    // The settings of what moved.
    let radio = item(sim, small, "headset");
    assert_eq!(attr(sim, radio, "WifiComponent", "Channel"), "1234");
    let saves = sim.item_saves();
    let wrench = item(sim, small, "wrench");
    let condition = saves.iter().find(|i| i.id == wrench).unwrap().condition.0;
    assert!((condition - 41.0).abs() < 0.01, "{condition}");
    assert_eq!(sim.item_marks(wrench), (false, true));
    let [_, mechanic, engineer] = second.info.crew[..] else {
        panic!("crew")
    };
    let own = carried(sim, engineer, "headset")[0];
    assert_eq!(attr(sim, own, "WifiComponent", "Channel"), "77");
    // Hulls and walls: the order of a document stays.
    let hull = |sub: usize| widest_hull(&second, sub);
    for (was, now) in [
        (&before.2, waters(&second, small)),
        (&before.3, waters(&second, main)),
    ] {
        let sum = |w: &[[f32; 2]]| w.iter().map(|h| h[0]).sum::<f32>();
        eprintln!("water {} -> {}", sum(was), sum(&now));
        assert!(sum(was) > 1000.0);
        assert_eq!(was.len(), now.len());
        for (a, b) in was.iter().zip(&now) {
            let near = |k: usize| (a[k] - b[k]).abs() < 1.5;
            assert!(near(0) && near(1), "{a:?} -> {b:?}");
        }
    }
    let damaged = |sub: usize| {
        let all = second.records.submarines[sub].entities.iter();
        all.filter_map(|e| sim.live_wall(e.id))
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
    };
    assert_eq!(damaged(small), [[(0, 5.0, false)]]);
    assert_eq!(damaged(main), [[(0, 4.0, false)]]);
    if let (Some(b), Some(c)) = (battery, charge) {
        assert_eq!(attr(sim, b, "PowerContainer", "Charge"), c);
    }
    // The fabricator goes on where it was.
    let fabricator = item(sim, main, "fabricator");
    let goes_on = sim.fabricator_view(fabricator).unwrap();
    eprintln!("{} of {} s left", goes_on.remaining, goes_on.required);
    assert_eq!(goes_on.recipe, Some(hash));
    assert!((goes_on.remaining - making.remaining).abs() < 0.01);
    assert!((goes_on.required - making.required).abs() < 0.01);
    // Orders, with what they point at.
    assert_eq!(orders(sim, mechanic), before.4);
    assert_eq!(orders(sim, engineer), before.5);
    let of = sim.character_orders(engineer);
    assert_eq!(
        of[0].target,
        OrderTarget::Entity(item(sim, main, "reactor1"))
    );
    assert_eq!(of[0].giver, Some(second.info.crew[0]));
    let targets: Vec<_> = sim
        .character_orders(mechanic)
        .into_iter()
        .map(|o| o.target)
        .collect();
    let place = sim.hull_center(hull(small)).unwrap();
    let same = |t: &OrderTarget| match t {
        OrderTarget::Position { pos, hull: h } => {
            *h == Some(hull(small))
                && (pos[0] - place[0] - 10.0).abs() < 0.1
                && (pos[1] - place[1]).abs() < 0.1
        }
        _ => false,
    };
    assert!(targets.iter().any(same), "{targets:?}");
    let ignored = sim.active_orders();
    assert_eq!(ignored.len(), 1, "{ignored:?}");

    // Saved again without playing: the same file.
    let again = save_and_load(&content, &builder, &mut second);
    let twice = document(&again, "Remora");
    let mut out = Vec::new();
    differences(&first, &twice, "", &mut out);
    // What a start changes by itself, in the original too: the cargo of the
    // drone is counted once it was saved with one, the outpost's power-up
    // charges what is docked to it, and docking puts the drone back to a
    // hundredth of a unit. The light of a sonar looks at its sonar only from
    // the first tick on.
    out.retain(|d| {
        let known = d.starts_with(" cargocapacity")
            || d.contains("/PowerContainer Charge")
            || d.contains(" posrelativetomainsub");
        !known
    });
    out.retain(|d| !d.ends_with("children, new [\"LightComponent\"]"));
    eprintln!("{} differences without playing", out.len());
    assert!(out.is_empty(), "{:#?}", &out[..out.len().min(30)]);
}

/// The crew moves to another submarine: what it takes along leaves the
/// drone too, and arrives as it was.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn things_of_the_drone_move_to_the_next_submarine() {
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("drone-switch");
    let mut s = session(&content, &scratch);
    let bytes = std::fs::read(submarine("Dugong")).unwrap();
    let packed = bytes.starts_with(&[0x1f, 0x8b]);
    s.archive.subs.push(SubEntry {
        name: "Dugong".to_owned(),
        entry_name: "Dugong.sub".to_owned(),
        data: if packed { bytes } else { gzip(&bytes) },
    });
    for name in ["Remora", "Dugong"] {
        s.archive.session.owned_submarines.push(OwnedSub {
            name: name.to_owned(),
            ..OwnedSub::default()
        });
    }
    let mut round = start(&content, s);
    run(&mut round, &content, 30);
    let small = drone(&round);
    let at = {
        let center = round.records.submarines[small].entities.iter();
        let mut hulls = center.filter_map(|e| round.sim.hull_center(e.id));
        hulls.next().unwrap()
    };
    let radio = round.sim.spawn_item_at("headset", at, Some(small)).unwrap();
    assert!(round.sim.set_radio_channel(radio, 4321));
    let goes = shipyard::movable(&round.view(), &content);
    eprintln!("{} things go", goes.len());
    assert!(goes.contains(&radio), "{:?}", {
        let mut all = round.sim.trade_items().into_iter();
        all.find(|t| t.id == radio)
    });
    assert!(shipyard::switch(
        &mut round.view(),
        &content,
        "Dugong",
        true
    ));
    let next = save_and_load(&content, &builder, &mut round);
    assert_eq!(next.archive.session.submarine, "Dugong");
    let old = document(&next, "Remora");
    let left = old.child("LinkedSubmarine").unwrap();
    let there = |e: &Element| {
        e.children.iter().any(|c| {
            c.child("WifiComponent")
                .is_some_and(|w| w.attr("channel") == Some("4321"))
        })
    };
    assert!(!there(left) && !there(&old), "it left the old one");
    assert!(there(&document(&next, "Dugong")), "and is in the new one");
    let second = start(&content, next);
    let mut all = second.sim.item_saves().into_iter();
    let radio = all.find(|i| {
        i.identifier == "headset" && attr(&second.sim, i.id, "WifiComponent", "Channel") == "4321"
    });
    assert_eq!(radio.map(|r| r.sub), Some(second.info.main_sub));
}

/// The save of the original (a copy in `ABYSSAL_SAVE_DIR`) goes through a
/// round and back: nothing is lost.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
fn a_save_of_the_original_comes_through() {
    let Some(dir) = std::env::var_os("ABYSSAL_SAVE_DIR") else {
        eprintln!("no ABYSSAL_SAVE_DIR");
        return;
    };
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("original-save");
    let files = std::fs::read_dir(dir).unwrap().filter_map(Result::ok);
    let saves = files.filter(|f| f.path().extension().is_some_and(|e| e == "save"));
    let mut seen = 0;
    for file in saves {
        let path = scratch.0.join(file.file_name());
        std::fs::copy(file.path(), &path).unwrap();
        let session = GameSession::load(&path, &path, &content, 1).unwrap();
        let name = session.archive.session.submarine.clone();
        let before = (
            document(&session, &name),
            session.campaign().unwrap().clone(),
        );
        let mut round = start(&content, session);
        let after = save_and_load(&content, &builder, &mut round);
        // Every entity is still there; only what a start does is new.
        let now = document(&after, &name);
        let mut out = Vec::new();
        for old in &before.0.children {
            let id = old.attr("ID");
            let new = now
                .children
                .iter()
                .find(|c| c.attr("ID") == id && c.name == old.name);
            match new {
                Some(new) => differences(old, new, &format!("{} {id:?}", old.name), &mut out),
                None => out.push(format!("{} {id:?} is gone", old.name)),
            }
        }
        // The supplies of a first start, the power-up of the outpost, the wire
        // through the docking port, and values that 1.15.12 changed.
        out.retain(|d| {
            let filled = d.split_once("ItemContainer contained: Some(\"");
            let empty = filled.and_then(|(_, v)| v.split_once('"'));
            let known = empty.is_some_and(|(old, _)| old.chars().all(|c| c == ','))
                || d.contains("/PowerContainer Charge")
                || d.contains("/LightComponent AllowInGameEditing")
                // Components that the DLC adds, in a save made without it.
                || d.contains("ResourceGeneratorComponent GeneratorId: None")
                || d.ends_with("children, new [\"link\"]");
            !known
        });
        eprintln!(
            "{name}: {} differences in {} entities",
            out.len(),
            before.0.children.len()
        );
        assert!(out.is_empty(), "{:#?}", &out[..out.len().min(60)]);
        for (k, v) in &before.0.attributes {
            let started = ["gameversion", "lowfuel", "initialsuppliesspawned"];
            if !started.contains(&&**k) {
                assert_eq!(now.attr(k), Some(&**v), "{k}");
            }
        }
        // The session document: no element or attribute is lost.
        let old = abyssal_formats::save::read_session_root(&file.path()).unwrap();
        let new = abyssal_formats::save::read_session_root(&path).unwrap();
        let mut lost = Vec::new();
        missing(&old, &new, "", &mut lost);
        eprintln!("{} lost in the session: {lost:#?}", lost.len());
        assert!(lost.is_empty());
        let (a, b) = (
            &before.1.crew.characters,
            &after.campaign().unwrap().crew.characters,
        );
        assert_eq!(a.len(), b.len());
        for (a, b) in a.iter().zip(b) {
            assert_eq!(
                (&a.name, a.experience_points),
                (&b.name, b.experience_points)
            );
            assert_eq!(a.talents.talents.len(), b.talents.talents.len());
            assert_eq!(a.crew_list_index, b.crew_list_index);
            let kinds = |c: &abyssal_formats::save::session::CharacterInfo| {
                let items = c.inventory.iter().flat_map(|i| &i.items);
                let mut all: Vec<String> = items.map(|i| i.identifier().to_owned()).collect();
                all.sort_unstable();
                all
            };
            if a.inventory.is_some() {
                assert_eq!(kinds(a), kinds(b), "{}", a.name);
            }
            let mut out = Vec::new();
            for (x, y) in a
                .inventory
                .iter()
                .flat_map(|i| &i.items)
                .zip(b.inventory.iter().flat_map(|i| &i.items))
            {
                if let (Some(x), Some(y)) = (x.element(), y.element()) {
                    differences(
                        &x.to_element(),
                        &y.to_element(),
                        x.attr("identifier").unwrap_or(""),
                        &mut out,
                    );
                }
            }
            eprintln!("{}: {} differences in the pockets", a.name, out.len());
            for d in out.iter().take(12) {
                eprintln!("  {d}");
            }
        }
        seen += 1;
    }
    assert!(seen > 0, "no saves there");
}

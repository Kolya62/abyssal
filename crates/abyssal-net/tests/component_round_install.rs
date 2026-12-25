// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Every component of every item of a real round, told from one simulation to another that was
//! built alike (`docs/specs/net-client-simulation.md`, "Item components").
//!
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-net --test component_round_install
//! -- --ignored --nocapture`.

use std::collections::BTreeMap;
use std::time::Instant;

use abyssal_net::bridge::components::*;
use abyssal_net::codec::{Int, Quant};
use abyssal_net::item_events::{
    ComponentKind, ComponentState, InterfaceValue, ItemEvent, ItemLayout, SonarState, SteeringMode,
};
use abyssal_net::{BitReader, BitWriter};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::ItemRef;
use abyssal_sim::sim::net::NetRole;
use abyssal_sim::{EntityId, EntityKind, Simulation};
use abyssal_world::flow::JobContext;
use abyssal_world::round::{
    BuiltRound, MultiplayerSetup, RoundContent, Side, build_multiplayer_round, load_round_content,
};

fn build(content: &RoundContent, root: &std::path::Path, side: Side) -> BuiltRound {
    build_in(content, root, side, "9SJ809Yx")
}

fn build_in(
    content: &RoundContent,
    root: &std::path::Path,
    side: Side,
    level_seed: &str,
) -> BuiltRound {
    let sub = |name: &str| {
        CaseInsensitiveResolver::new()
            .resolve(&root.join(format!("Content/Submarines/{name}.sub")))
            .expect("the submarine")
            .path
    };
    let setup = MultiplayerSetup {
        duel: None,
        perks: Default::default(),
        exchanges: None,
        sub: sub("Azimuth"),
        shuttle: Some(sub("Hemulen")),
        game_mode: "sandbox".to_owned(),
        seed: 88,
        level_seed: level_seed.to_owned(),
        difficulty: 0.0,
        biome: String::new(),
        unsynced_seed: 1,
        side,
        players: 1,
        missions: Vec::new(),
        mission_ids: None,
    };
    let built = build_multiplayer_round(content, &setup, &JobContext::detached(), &mut |_| {});
    built.expect("the round").round
}

/// Every item with its layout.
fn items(content: &RoundContent, round: &BuiltRound) -> Vec<(EntityId, usize, ItemLayout)> {
    let mut out = Vec::new();
    for sub in &round.records.submarines {
        for e in &sub.entities {
            if let EntityKind::Item(i) = &e.kind {
                let layout = ItemLayout::from_prefab(&content.prefabs.items[i.prefab]);
                out.push((e.id, i.prefab, layout));
            }
        }
    }
    out
}

/// The name of a kind without its data.
fn name(kind: &ComponentKind) -> String {
    let text = format!("{kind:?}");
    text.split([' ', '(', '{']).next().unwrap_or("?").to_owned()
}

fn sent(layout: &ItemLayout, index: usize, state: &ComponentState) -> ComponentState {
    let event = ItemEvent::Component {
        index: index as i32,
        state: state.clone(),
    };
    let mut w = BitWriter::new();
    event.write(layout, &mut w).expect("writes");
    let bits = w.len_bits();
    let bytes = w.finish();
    let mut r = BitReader::new(&bytes);
    let ItemEvent::Component { state, .. } = ItemEvent::read(layout, &mut r).expect("reads") else {
        panic!("a component state");
    };
    assert_eq!(r.bit_position(), bits, "{state:?}");
    state
}

/// Parts of one state in both simulations: how many there were and which do not agree.
fn compare(
    server: &Simulation,
    client: &Simulation,
    all: &[(EntityId, usize, ItemLayout)],
    content: &RoundContent,
) -> (BTreeMap<String, usize>, Vec<String>) {
    let (mut counts, mut wrong) = (BTreeMap::new(), Vec::new());
    for (id, prefab, layout) in all {
        for (index, kind) in layout.components.iter().enumerate() {
            for part in 0..component_parts(server, *id, kind) {
                let a = component_state_part(server, *id, index, kind, part);
                let b = component_state_part(client, *id, index, kind, part);
                if a.is_some() {
                    *counts.entry(name(kind)).or_insert(0) += 1;
                }
                let same = match (&a, &b) {
                    (Some(a), Some(b)) => !differs(kind, a, b),
                    (a, b) => a.is_none() && b.is_none(),
                };
                if !same {
                    let prefab = &content.prefabs.items[*prefab].identifier;
                    wrong.push(format!("{prefab} {} {index}: {a:?} / {b:?}", id.0));
                }
            }
        }
    }
    (counts, wrong)
}

/// Something else than what the round starts with, through the same way a server's word takes.
fn change(sim: &mut Simulation, item: EntityId, index: usize, kind: &ComponentKind) {
    let Some(mut state) = component_state(sim, item, index, kind) else {
        return;
    };
    match &mut state {
        ComponentState::LightComponent(on) | ComponentState::RelayComponent(on) => *on = !*on,
        ComponentState::Controller(c) => c.state = !c.state,
        ComponentState::Engine(e) => e.target_force = Int(-3),
        ComponentState::Pump(p) => (p.flow, p.active) = (Int(6), !p.active),
        ComponentState::ItemLabel(t) | ComponentState::MemoryComponent(t) => t.push('7'),
        ComponentState::PowerContainer(b) => (b.recharge, b.charge) = (Int(4), Quant(0.5)),
        ComponentState::Repairable(r) => r.deterioration_timer += 40.0,
        ComponentState::Reactor(r) => {
            (r.auto_temp, r.power_on) = (false, true);
            (r.fission, r.turbine) = (Quant(71.0), Quant(29.0));
        }
        ComponentState::Sonar(s) => {
            *s = Some(SonarState {
                zoom: Quant(3.0),
                ping_direction: Some(Quant(0.3)),
                mineral_scanner: true,
            });
        }
        ComponentState::Steering(s) => s.mode = SteeringMode::Maintain([500.0, -900.0]),
        ComponentState::Turret(t) => t.rotation = Quant(0.9),
        ComponentState::WifiComponent(w) => w.channel = Int(99),
        ComponentState::InfestableVent(v) => (v.infested, v.progress) = (true, 0.25),
        ComponentState::CustomInterface(values) => {
            for v in values {
                if let InterfaceValue::TickBox(on) = v {
                    *on = !*on;
                }
            }
        }
        _ => return,
    }
    apply_component_state(sim, item, index, &state);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_component_of_a_round_reaches_the_client() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = load_round_content(&install).expect("round content");
    let mut server = build(&content, &install.root, Side::Server);
    let mut client = build(&content, &install.root, Side::Client);
    server.sim.set_net_role(NetRole::Server);
    client.sim.set_net_role(NetRole::Client);
    let all = items(&content, &server);
    assert!(all.len() > 1000, "{}", all.len());
    for (id, prefab, _) in &all {
        let e = client.sim.net_entity(*id).expect("the same items");
        let there = client.sim.world().get::<ItemRef>(e).map(|r| r.prefab);
        assert_eq!(there, Some(*prefab));
    }

    // The server runs for a while, and things are changed there; the client stands still.
    for _ in 0..600 {
        server.sim.tick();
    }
    server.sim.set_all_doors(true);
    for (id, _, layout) in &all {
        for (index, kind) in layout.components.iter().enumerate() {
            change(&mut server.sim, *id, index, kind);
        }
    }
    let actions = server.sim.take_net_actions();
    for a in &actions {
        let _ = action_state(&server.sim, a);
    }

    let (_, before) = compare(&server.sim, &client.sim, &all, &content);
    assert!(before.len() > 500, "only {} states differ", before.len());

    let mut told = 0;
    for (id, _, layout) in &all {
        for (index, kind) in layout.components.iter().enumerate() {
            for part in 0..component_parts(&server.sim, *id, kind) {
                if let Some(s) = component_state_part(&server.sim, *id, index, kind, part) {
                    let s = sent(layout, index, &s);
                    apply_component_state(&mut client.sim, *id, index, &s);
                    told += 1;
                }
            }
        }
    }
    let (counts, wrong) = compare(&server.sim, &client.sim, &all, &content);
    println!("{} items, {told} states: {counts:?}", all.len());
    println!("{} of them had been different", before.len());
    for w in wrong.iter().take(40) {
        println!("differs: {w}");
    }
    assert!(wrong.is_empty(), "{} states do not agree", wrong.len());

    let strict = all.iter().flat_map(|(id, _, l)| {
        l.components.iter().enumerate().filter_map(|(i, k)| {
            let a = component_state(&server.sim, *id, i, k)?;
            let b = component_state(&client.sim, *id, i, k)?;
            (a != b).then(|| format!("{} {i}: {a:?} / {b:?}", id.0))
        })
    });
    let strict: Vec<String> = strict.collect();
    println!(
        "{} agree only within a step or in what counts",
        strict.len()
    );
    let mut shown = BTreeMap::new();
    for line in &strict {
        let kind = line.split(['(', '{']).next().unwrap_or("").to_owned();
        let kind = kind.split(": ").nth(1).unwrap_or("").to_owned();
        let n = shown.entry(kind).or_insert(0);
        *n += 1;
        if *n <= 2 {
            println!("near: {line}");
        }
    }

    // Whoever starts from the same state hears nothing, and quickly.
    let mut books: Vec<_> = all
        .iter()
        .flat_map(|(id, _, l)| {
            let kinds = l.components.iter().enumerate();
            kinds
                .filter(|(_, k)| **k != ComponentKind::Silent)
                .map(|(i, k)| (*id, i, k.clone()))
        })
        .map(|(id, i, k)| (Told::known(&server.sim, id, i, &k), id, i, k))
        .collect();
    let start = Instant::now();
    let mut news = 0;
    for (book, id, i, k) in &mut books {
        news += book.news(&server.sim, *id, *i, k, 1.0).len();
    }
    println!(
        "{} components compared in {:?}",
        books.len(),
        start.elapsed()
    );
    assert_eq!(news, 0);

    // The client goes on with it.
    for _ in 0..120 {
        client.sim.tick();
    }
}

/// The ice chunks of a real level: a client that has fallen behind has them where the server does.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_moving_walls_of_a_level_reach_the_client() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = load_round_content(&install).expect("round content");
    for n in 0..12 {
        let seed = format!("ice{n}");
        let mut server = build_in(&content, &install.root, Side::Server, &seed);
        let count = server.sim.net_moving_walls().len();
        if count == 0 {
            continue;
        }
        let mut client = build_in(&content, &install.root, Side::Client, &seed);
        server.sim.set_net_role(NetRole::Server);
        client.sim.set_net_role(NetRole::Client);
        assert_eq!(client.sim.net_moving_walls().len(), count);
        for _ in 0..3600 {
            server.sim.tick();
        }
        let off = |server: &Simulation, client: &Simulation| {
            let pairs = server.net_moving_walls().into_iter();
            let pairs = pairs.zip(client.net_moving_walls());
            pairs.fold((0.0f32, 0.0f32), |(place, phase), (a, b)| {
                let [x, y] = [0, 1].map(|i| a.position[i] - b.position[i]);
                (
                    place.max(x * x + y * y),
                    phase.max((a.phase - b.phase).abs()),
                )
            })
        };
        let before = off(&server.sim, &client.sim);
        client
            .sim
            .net_place_moving_walls(&server.sim.net_moving_walls());
        let after = off(&server.sim, &client.sim);
        println!("{seed}: {count} walls, {before:?} apart, then {after:?}");
        assert!(before.1 > 0.0, "they move");
        // Up to half a square metre nothing is moved, so that nothing jumps.
        assert!(after.0 <= 0.5 && after.1 < 1e-3, "{after:?}");
        client.sim.tick();
        return;
    }
    panic!("no level with walls that move");
}

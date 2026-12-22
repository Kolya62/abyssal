// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Plants and genes in a real campaign on the install: a bot of the crew
//! tends a planter, a half-grown plant and a gene come back from a save,
//! genes are researched, refined, combined and worn, and the two talents
//! about them act (`docs/specs/growables.md`, `docs/specs/genetics.md`).
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! gardening_genetics_install -- --ignored --nocapture`.

#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::talents::stats::StatType;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::crew::Order;
use abyssal_sim::sim::genetics::Mixing;
use abyssal_sim::sim::inventory::{InvId, PutOptions};

use abyssal_sim::{EntityId, Simulation};
use abyssal_world::campaign::round_state::update;
use abyssal_world::flow::{JobContext, RoundBuilder};
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};
use abyssal_xml::Document;

#[path = "install/mod.rs"]
mod install;

use install::{Scratch, content};

/// Humpback with a planter, a grow light and a research station in the room
/// where the crew's cabinets are.
fn submarine(scratch: &Scratch) -> PathBuf {
    let root = GameInstall::discover(None).unwrap().root;
    let path = CaseInsensitiveResolver::new()
        .resolve(&root.join("Content/Submarines/Humpback.sub"))
        .unwrap()
        .path;
    let text = abyssal_formats::save::inflate(&std::fs::read(path).unwrap()).unwrap();
    let text = String::from_utf8(text).unwrap();
    let doc = Document::parse(&text).unwrap();
    let rect = |e: &abyssal_xml::Element| -> Option<[f32; 4]> {
        let v: Vec<f32> = e
            .attr("rect")?
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        v.try_into().ok()
    };
    // The widest room with a cabinet.
    let cabinets: Vec<[f32; 4]> = doc
        .root
        .children
        .iter()
        .filter(|e| e.attr("identifier") == Some("steelcabinet"))
        .filter_map(rect)
        .collect();
    let room = doc
        .root
        .children
        .iter()
        .filter(|e| e.name == "Hull")
        .filter_map(rect)
        .filter(|h| {
            cabinets
                .iter()
                .any(|c| c[0] >= h[0] && c[0] <= h[0] + h[2] && c[1] <= h[1] && c[1] >= h[1] - h[3])
        })
        .max_by(|a, b| a[2].total_cmp(&b[2]))
        .expect("a room with a cabinet");
    eprintln!("room {room:?}");
    let floor = room[1] - room[3];
    let (x, y) = (room[0] + room[2] / 2.0, floor + 64.0);
    let extra = format!(
        r#"<Item ID="60001" name="" identifier="smallplanter" rect="{x},{y},64,64"><Holdable attached="true"/></Item>
           <Item ID="60002" name="" identifier="growlight" rect="{x},{},100,24"/>
           <Item ID="60003" name="" identifier="op_researchterminal" rect="{},{},247,148"/></Submarine>"#,
        room[1] - 20.0,
        x - 200.0,
        floor + 150.0,
    );
    let end = text.rfind("</Submarine>").unwrap();
    let made = format!("{}{extra}", &text[..end]);
    let path = scratch.0.join("Humpback Garden.sub");
    std::fs::write(&path, abyssal_formats::save::write::gzip(made.as_bytes())).unwrap();
    path
}

fn session(content: &RoundContent, scratch: &Scratch) -> GameSession {
    let crew = ["mechanic", "medicaldoctor"].map(|j| (j.to_owned(), format!("The {j}")));
    let setup = NewCampaignSetup {
        sub: submarine(scratch),
        save_path: scratch.0.join("Garden.save"),
        seed: "garden".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: crew.to_vec(),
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

/// The item of a kind in the player's submarine.
fn find(round: &BuiltRound, kind: &str) -> EntityId {
    let sim = &round.sim;
    let prefab = sim.prefab_index(kind).expect("prefab");
    sim.item_draw_states()
        .iter()
        .find(|i| i.prefab == prefab && sim.submarine_of_item(i.id) == Some(round.info.main_sub))
        .unwrap_or_else(|| panic!("no {kind}"))
        .id
}

fn with_job(sim: &Simulation, crew: &[EntityId], job: &str) -> EntityId {
    *crew
        .iter()
        .find(|&&c| {
            let info = sim.character_info(c).unwrap();
            info.job.as_ref().is_some_and(|j| j.identifier() == job)
        })
        .unwrap()
}

/// An item with this condition in the character's hands or pockets.
fn give(sim: &mut Simulation, who: EntityId, kind: &str, condition: f32) -> EntityId {
    let i = sim.spawn_item_in_inventory(who, kind).expect("room for it");
    sim.set_item_condition(i, condition);
    i
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    sim.item_draw_state(id).map_or(0.0, |s| s.condition.0)
}

/// The station works on two items; what comes out is given to the user.
fn station(
    round: &mut BuiltRound,
    content: &RoundContent,
    user: EntityId,
    [a, b]: [EntityId; 2],
) -> Vec<EntityId> {
    let lab = find(round, "op_researchterminal");
    for k in 0..12 {
        if let Some(d) = round.sim.power_mut().device_of_mut(lab, k) {
            d.power_consumption = 0.0;
        }
    }
    let own: Vec<InvId> = round.sim.inventories().unwrap().owned_by(lab).to_vec();
    for (slot, i) in [a, b].into_iter().enumerate() {
        let plain = PutOptions::plain(None);
        assert!(round.sim.put_item_at(own[0], slot, i, plain));
    }
    round.sim.set_deconstructor_active(lab, true, Some(user));
    let left = |r: &BuiltRound| {
        let store = r.sim.inventories().unwrap();
        store.get(own[0]).unwrap().all_items()
    };
    for _ in 0..60 {
        run(round, content, 60);
        if left(round).is_empty() {
            break;
        }
    }
    assert_eq!(left(round), []);
    let store = round.sim.inventories().unwrap();
    let out = store.get(own[1]).unwrap().all_items();
    for &o in &out {
        round.sim.drop_item(o, None);
        assert!(round.sim.put_in_character(user, o, None, None));
    }
    out
}

fn strengths(sim: &Simulation, who: EntityId) -> Vec<(String, f32)> {
    let reg = sim.affliction_prefabs().unwrap();
    sim.character_health(who)
        .unwrap()
        .afflictions()
        .filter(|(a, _)| a.strength > 0.0)
        .map(|(a, _)| (reg.prefabs[a.prefab].identifier.clone(), a.strength))
        .collect()
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_bot_gardens_and_a_half_grown_plant_survives_a_save() {
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("garden");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 120);
    let pot = find(&round, "smallplanter");
    let crew = round.info.crew.clone();
    // The player plants a seed.
    let me = round.info.controlled.unwrap();
    let at = round.sim.item_world_position(pot).unwrap();
    round
        .sim
        .teleport_character(me, [at[0] + 30.0, at[1] + 30.0]);
    run(&mut round, &content, 60);
    let seed = give(&mut round.sim, me, "creepingorangevineseed", 100.0);
    assert_eq!(round.sim.plant_seed(me, pot, seed), Ok(true));
    run(&mut round, &content, 60 * 6);
    assert_eq!(round.sim.planted_in(pot), [Some(seed)]);
    // The other one of the crew waters and fertilizes it.
    let gardener = *crew.iter().find(|&&c| c != me).unwrap();
    // Bots garden in their own submarine only; the round starts outside it.
    round
        .sim
        .teleport_character(gardener, [at[0] - 150.0, at[1] + 30.0]);
    for tool in ["wateringcan", "fertilizer"] {
        give(&mut round.sim, gardener, tool, 100.0);
    }
    let prefab = round.sim.order_prefabs().get("gardening").cloned().unwrap();
    assert!(
        round
            .sim
            .set_character_order(gardener, Order::new(prefab), true)
    );
    let mut done = None;
    for second in 0..180 {
        run(&mut round, &content, 60);
        let l = round.sim.planter(pot).unwrap().levels();
        if l[0] > 0.45 && l[1] > 0.45 {
            done = Some((second, l));
            break;
        }
    }
    eprintln!("tended: {done:?}; {}", round.sim.ai_debug(gardener));
    assert!(done.is_some(), "{:?}", round.sim.planter(pot));
    // Half-grown.
    round.sim.garden_mut().speed = 50.0;
    for _ in 0..600 {
        round.sim.edit_planter(pot, |p| {
            p.set_water(50.0);
            p.set_fertilizer(50.0);
        });
        run(&mut round, &content, 30);
        if round.sim.plant(seed).unwrap().vines.len() >= 12 {
            break;
        }
    }
    round.sim.garden_mut().speed = 1.0;
    round.sim.edit_plant(seed, |p| p.set_health(77.0));
    round.sim.edit_planter(pot, |p| p.set_salinity(0.5));
    let was = round.sim.plant(seed).unwrap().clone();
    let soil = round.sim.planter_soil(pot).unwrap();
    assert!(!was.grown && was.vines.len() >= 12, "{}", was.vines.len());
    // Through the writer of the game's saves and back.
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    let loaded = GameSession::load(&path, &path, &content, 1).unwrap();
    let mut second = start(&content, loaded);
    run(&mut second, &content, 2);
    let pot = find(&second, "smallplanter");
    let seed = second.sim.planted_in(pot)[0].expect("it is still there");
    let now = second.sim.plant(seed).unwrap();
    assert_eq!(now.vines.len(), was.vines.len());
    for (a, b) in now.vines.iter().zip(&was.vines) {
        assert_eq!((a.position, a.tile, a.sides), (b.position, b.tile, b.sides));
        assert_eq!((a.flower, a.leaf), (b.flower, b.leaf));
    }
    assert!((now.health() - 77.0).abs() < 0.1);
    let after = second.sim.planter_soil(pot).unwrap();
    assert!((after.water - soil.water).abs() < 0.01 && (after.salinity - 0.5).abs() < 0.01);
    // It goes on growing where it stopped.
    second.sim.garden_mut().speed = 50.0;
    for _ in 0..600 {
        second.sim.edit_planter(pot, |p| {
            p.set_water(50.0);
            p.set_fertilizer(50.0);
            p.set_salinity(0.0);
        });
        run(&mut second, &content, 30);
        if second.sim.plant(seed).unwrap().grown {
            break;
        }
    }
    assert!(second.sim.plant(seed).unwrap().grown);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn genes_from_the_station_to_the_body_and_the_talents() {
    let content = Arc::new(content());
    let builder = RoundBuilderImpl::new(Arc::clone(&content));
    let scratch = Scratch::new("genes");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 60);
    let crew = round.info.crew.clone();
    let doctor = with_job(&round.sim, &crew, "medicaldoctor");
    // Research.
    let raw = give(
        &mut round.sim,
        doctor,
        "geneticmaterial_unresearched",
        100.0,
    );
    let reagent = give(&mut round.sim, doctor, "stabilozine", 100.0);
    let out = station(&mut round, &content, doctor, [raw, reagent]);
    assert_eq!(out.len(), 1);
    let found = round.sim.genes(out[0]);
    let q = condition(&round.sim, out[0]);
    eprintln!("researched: {found:?}, {q}");
    assert!(found.len() == 1 && (10.0..=60.0).contains(&q));
    round.sim.remove_item(out[0]);
    // Refining, before and after "genesplicer" (+10).
    let refine = |round: &mut BuiltRound| {
        let a = give(&mut round.sim, doctor, "geneticmaterialcrawler", 40.0);
        let b = give(&mut round.sim, doctor, "geneticmaterialcrawler", 40.0);
        let (mixing, risk) = round.sim.gene_mixing(a, b, Some(doctor)).unwrap();
        assert_eq!(mixing, Mixing::Refined);
        let out = station(round, &content, doctor, [a, b]);
        assert_eq!(out.len(), 1);
        let quality = condition(&round.sim, out[0]);
        round.sim.remove_item(out[0]);
        (quality, risk)
    };
    let (plain, risk) = refine(&mut round);
    assert!(round.sim.give_talent(doctor, "genesplicer"));
    run(&mut round, &content, 2);
    assert_eq!(
        round.sim.stat(doctor, StatType::GeneticMaterialRefineBonus),
        10.0
    );
    let (better, _) = refine(&mut round);
    eprintln!("refined: 40 -> {plain}, with the talent {better}; risk {risk}");
    assert!((better - plain - 10.0).abs() < 0.01 && plain > 40.0);
    assert!(risk > 0.0 && risk < 0.6);
    // Combining always taints, but not with "geneticgenious" (-99 %).
    let a = give(&mut round.sim, doctor, "geneticmaterialcrawler", 60.0);
    let b = give(&mut round.sim, doctor, "geneticmaterialmudraptor", 60.0);
    let all = round.sim.gene_mixing(a, b, Some(doctor));
    assert_eq!(all, Some((Mixing::Combined, 1.0)));
    assert!(round.sim.give_talent(doctor, "geneticgenious"));
    run(&mut round, &content, 2);
    let (_, less) = round.sim.gene_mixing(a, b, Some(doctor)).unwrap();
    assert!((less - 0.01).abs() < 1e-4, "{less}");
    let out = station(&mut round, &content, doctor, [a, b]);
    assert_eq!(out.len(), 1);
    let gene = out[0];
    let species = |sim: &Simulation| -> Vec<String> {
        sim.genes(gene)
            .iter()
            .map(|g| g.species_name.clone())
            .collect()
    };
    let names = species(&round.sim);
    assert_eq!(names.len(), 2, "{names:?}");
    round.sim.set_gene_tainted(gene, false);
    // Worn.
    let before = strengths(&round.sim, doctor);
    let splicer = give(&mut round.sim, doctor, "genesplicer", 100.0);
    assert!(round.sim.equip_item(doctor, splicer));
    let inside = round.sim.inventories().unwrap().owned_by(splicer)[0];
    let plain = PutOptions::plain(None);
    assert!(round.sim.put_item_at(inside, 0, gene, plain));
    run(&mut round, &content, 120);
    let worn = strengths(&round.sim, doctor);
    // Tearing a gene out hurts.
    let hurt = ["organdamage", "stun"];
    let new = |now: &[(String, f32)]| -> Vec<(String, f32)> {
        now.iter()
            .filter(|(n, _)| !before.iter().any(|(b, _)| b == n) && !hurt.contains(&n.as_str()))
            .cloned()
            .collect()
    };
    eprintln!("worn {names:?}: {:?}", new(&worn));
    assert_eq!(new(&worn).len(), 2, "one effect of each gene");
    // Tainted: a drawback on top, once it is put in again.
    round.sim.drop_item(gene, None);
    run(&mut round, &content, 30);
    let torn = strengths(&round.sim, doctor);
    assert_eq!(new(&torn), []);
    let organs = |l: &[(String, f32)]| l.iter().find(|a| a.0 == "organdamage").map(|a| a.1);
    assert!(organs(&torn) > organs(&before), "{torn:?}");
    round.sim.set_gene_tainted(gene, true);
    assert!(round.sim.put_item_at(inside, 0, gene, plain));
    run(&mut round, &content, 120);
    let tainted = strengths(&round.sim, doctor);
    eprintln!("tainted: {:?}", new(&tainted));
    assert!(new(&tainted).len() > 2);
    let drawbacks: Vec<Option<String>> = round
        .sim
        .genes(gene)
        .into_iter()
        .map(|g| g.drawback)
        .collect();
    assert!(drawbacks.iter().any(Option::is_some));
    // Through a save.
    let request = builder.capture_save(&mut round).unwrap().unwrap();
    let path = request.path.clone();
    request.payload.write(&path, false).unwrap();
    let loaded = GameSession::load(&path, &path, &content, 1).unwrap();
    let mut second = start(&content, loaded);
    run(&mut second, &content, 180);
    let crew = second.info.crew.clone();
    let doctor = with_job(&second.sim, &crew, "medicaldoctor");
    let kept: Vec<EntityId> = second
        .sim
        .item_draw_states()
        .iter()
        .map(|i| i.id)
        .filter(|&i| second.sim.genes(i).len() == 2)
        .collect();
    assert_eq!(kept.len(), 1, "the combined gene came back");
    let views = second.sim.genes(kept[0]);
    assert!(views[0].tainted && views.iter().map(|g| &g.species_name).eq(&names));
    let same: Vec<Option<String>> = views.iter().map(|g| g.drawback.clone()).collect();
    assert_eq!(same, drawbacks);
    let again = strengths(&second.sim, doctor);
    eprintln!("after loading: {:?}", new(&again));
    let ids = |l: &[(String, f32)]| -> Vec<String> {
        let mut v: Vec<String> = new(l).into_iter().map(|(n, _)| n).collect();
        v.sort();
        v
    };
    assert_eq!(ids(&again), ids(&tainted));
}

/// Every gene of the install does something to its wearer, and more so when
/// it is tainted.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_gene_changes_its_wearer() {
    let content = Arc::new(content());
    let scratch = Scratch::new("all-genes");
    let mut round = start(&content, session(&content, &scratch));
    run(&mut round, &content, 60);
    let crew = round.info.crew.clone();
    let doctor = with_job(&round.sim, &crew, "medicaldoctor");
    let splicer = give(&mut round.sim, doctor, "genesplicer", 100.0);
    assert!(round.sim.equip_item(doctor, splicer));
    let inside = round.sim.inventories().unwrap().owned_by(splicer)[0];
    let genes: Vec<&str> = content
        .prefabs
        .items
        .iter()
        .filter(|p| p.gene.is_some())
        .map(|p| p.identifier.as_str())
        .collect();
    assert!(genes.len() >= 10, "{genes:?}");
    let mut idle = Vec::new();
    for id in genes {
        round.sim.revive_character(doctor, true);
        run(&mut round, &content, 30);
        let before = strengths(&round.sim, doctor);
        let new = |sim: &Simulation| -> Vec<(String, f32)> {
            strengths(sim, doctor)
                .into_iter()
                .filter(|(n, _)| !before.iter().any(|(b, _)| b == n))
                .collect()
        };
        let mut wear = |tainted: bool| {
            let gene = give(&mut round.sim, doctor, id, 90.0);
            round.sim.set_gene_tainted(gene, tainted);
            let plain = PutOptions::plain(None);
            assert!(round.sim.put_item_at(inside, 0, gene, plain), "{id}");
            run(&mut round, &content, 90);
            let found = new(&round.sim);
            round.sim.remove_item(gene);
            run(&mut round, &content, 30);
            found
        };
        let (good, bad) = (wear(false), wear(true));
        eprintln!("{id}: {good:?}, tainted {bad:?}");
        if good.is_empty() || bad.len() <= good.len() {
            idle.push(id);
        }
    }
    assert!(idle.is_empty(), "{idle:?}");
}

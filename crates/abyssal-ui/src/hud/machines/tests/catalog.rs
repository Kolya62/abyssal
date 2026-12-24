// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The window of a catalog (`docs/specs/home-harbor/11-catalogs.md` §5).

use std::sync::Arc;

use super::super::catalog::{CatalogModel, Material, Shelf, Ware, WareState};
use super::*;

const CATALOG_FRAME: &str =
    r#"<GuiFrame relativesize="0.3,0.7" anchor="TopRight" style="GUIFrame" hidedragicons="true"/>"#;

fn window(m: &CatalogModel, size: (i32, i32)) -> MachineModel {
    let kind = PanelKind::Catalog(Box::new(m.clone()));
    let mut m = model(kind, CATALOG_FRAME, HudProps::default());
    m.hud_area = Rect::new(0, 40, size.0, size.1 - 120);
    m
}

/// Three things in two categories: a known one, an unknown one, and one of
/// a category where nothing is known.
fn small() -> CatalogModel {
    let ware = |shelf, name: &str, technology: &str| Ware {
        shelf,
        name: name.to_owned(),
        about: "What it is.".to_owned(),
        price: "100 mk".to_owned(),
        materials: vec![Material {
            items: vec![(None, Color::WHITE, "Iron".to_owned())],
            needed: 2,
        }],
        technology: technology.to_owned(),
        ..Ware::default()
    };
    let state = |known| WareState {
        known,
        affordable: true,
        has: vec![2],
        limits: String::new(),
    };
    let shelf = |id: &str| Shelf {
        id: id.to_owned(),
        name: id.to_owned(),
    };
    CatalogModel {
        title: "Catalog".to_owned(),
        shelves: Arc::new(vec![shelf("storage"), shelf("husk")]),
        wares: Arc::new(vec![
            ware(0, "Shelf", "Boxes"),
            ware(0, "Cabinet", ""),
            ware(1, "Altar", "Faith"),
        ]),
        states: Arc::new(vec![state(false), state(true), state(false)]),
    }
}

/// The offers that can be seen, from the top.
fn seen(h: &MachineHud) -> Vec<usize> {
    let mut out: Vec<(i32, usize)> = Vec::new();
    for (name, id) in h.catalog_parts() {
        if let Some(k) = name.strip_prefix("ware")
            && h.ui().is_visible(id)
        {
            out.push((h.ui().rect(id).y, k.parse().expect("a number")));
        }
    }
    out.sort_unstable();
    out.into_iter().map(|(_, k)| k).collect()
}

#[test]
fn a_catalog_shows_what_is_asked_for() {
    let mut h = hud();
    let texts = NoTexts;
    let mut c = small();
    let step = |h: &mut MachineHud, c: &CatalogModel| {
        let m = window(c, (1920, 1080));
        h.update(&MachineInput::default(), Some(&m), &texts);
        h.update(&MachineInput::default(), Some(&m), &texts);
    };
    step(&mut h, &c);
    // Only what is known, and that comes first.
    assert_eq!(seen(&h), [1]);
    let press = |h: &mut MachineHud, c: &CatalogModel, name: &str| {
        let m = window(c, (1920, 1080));
        let mut r = rects(h)[name];
        if name.ends_with("only") {
            // The box, not its label.
            r.w = r.h;
        }
        let done = click(h, &m, r);
        h.update(&MachineInput::default(), Some(&m), &texts);
        done
    };
    press(&mut h, &c, "known_only");
    assert_eq!(seen(&h), [1, 0], "the other category is folded");
    press(&mut h, &c, "heading1");
    assert_eq!(seen(&h), [1, 0, 2]);
    press(&mut h, &c, "shelf2");
    assert_eq!(seen(&h), [2]);
    press(&mut h, &c, "shelf0");
    // Not enough materials.
    let mut states = (*c.states).clone();
    states[1].has = vec![1];
    c.states = Arc::new(states);
    step(&mut h, &c);
    press(&mut h, &c, "ready_only");
    assert_eq!(seen(&h), [0, 2]);
    press(&mut h, &c, "ready_only");
    // It cannot be bought then, nor what nobody knows.
    assert!(press(&mut h, &c, "buy1").is_empty());
    assert!(!rects(&h).contains_key("answer0"));
}

#[test]
fn a_purchase_is_asked_about() {
    let mut h = hud();
    let texts = NoTexts;
    let c = small();
    let m = window(&c, (1920, 1080));
    h.update(&MachineInput::default(), Some(&m), &texts);
    for answer in ["answer1", "answer0"] {
        let r = rects(&h)["buy1"];
        let bought = click(&mut h, &m, r);
        assert!(bought.is_empty(), "first comes a question");
        h.update(&MachineInput::default(), Some(&m), &texts);
        let r = rects(&h)[answer];
        let mut done = click(&mut h, &m, r);
        done.extend(h.update(&MachineInput::default(), Some(&m), &texts).actions);
        let wanted = MachineAction::Furnish(7, 0, 1);
        assert_eq!(done.contains(&wanted), answer == "answer0");
        assert!(!rects(&h).contains_key("answer0"), "it is closed");
    }
}

/// What the real catalogs offer, with everything that is shown about it.
fn real(install: &Install, texts: &dyn HudTexts, item: &str, known: bool) -> CatalogModel {
    let file = install
        .root
        .join(DLC)
        .join("Content/Items/Tools/catalogs.xml");
    let bytes = std::fs::read(file).expect("catalogs");
    let doc = abyssal_xml::Document::parse_bytes(&bytes).expect("catalogs");
    let t = |k: String| texts.text(&k).unwrap_or(k);
    let of = |e: &&abyssal_xml::Element| e.attr("identifier") == Some(item);
    let el = doc.root.children.iter().find(of).expect("the catalog");
    let el = el
        .children
        .iter()
        .find(|c| c.is("ItemCatalog"))
        .expect("it");
    let (mut shelves, mut wares) = (Vec::new(), Vec::new());
    for (s, c) in el.children.iter().filter(|c| c.is("Category")).enumerate() {
        let id = c.attr("identifier").expect("an id").to_owned();
        shelves.push(Shelf {
            name: t(format!("catalog.{id}")),
            id,
        });
        for i in c.children.iter().filter(|c| c.is("CatalogItem")) {
            let id = i.attr("identifier").unwrap_or_default();
            let costs = i.children.iter().filter(|c| c.is("ResourceCost"));
            wares.push(Ware {
                shelf: s,
                name: t(format!("entityname.{id}")),
                about: texts
                    .text(&format!("entitydescription.{id}"))
                    .unwrap_or_default(),
                price: t("currencyformat".to_owned())
                    .replace("[credits]", i.attr("cost").unwrap_or("0")),
                materials: costs
                    .map(|c| Material {
                        items: vec![(None, Color::WHITE, String::new())],
                        needed: c.attr("amount").and_then(|a| a.parse().ok()).unwrap_or(1),
                    })
                    .collect(),
                technology: "Fortschrittliche Energieerzeugung".to_owned(),
                ..Ware::default()
            });
        }
    }
    let line = |k: &str| {
        let s = t(format!("catalog.{k}"));
        s.replace("[current]", "12").replace("[max]", "20")
    };
    let limits = [line("outpostlimit"), line("modulelimit"), line("hulllimit")].join("\n");
    let states = wares.iter().map(|w| WareState {
        known,
        affordable: true,
        has: vec![128; w.materials.len()],
        limits: limits.clone(),
    });
    CatalogModel {
        title: t(format!("entityname.{item}")),
        states: Arc::new(states.collect()),
        shelves: Arc::new(shelves),
        wares: Arc::new(wares),
    }
}

/// The parts of an offer stand beside each other and inside it.
fn overlaps(h: &MachineHud) -> Vec<String> {
    let ui = h.ui();
    let mut out = Vec::new();
    for (name, id) in h.catalog_parts() {
        if !name.starts_with("ware") || !ui.is_visible(id) {
            continue;
        }
        let whole = ui.rect(id);
        // The cover of what nobody knows lies over all of it.
        let parts: Vec<Rect> = { ui.children(id).into_iter() }
            .map(|c| ui.rect(c))
            .filter(|r| *r != whole)
            .collect();
        for (k, a) in parts.iter().enumerate() {
            if a.intersect(whole) != *a {
                out.push(format!("{name}: {a:?} in {whole:?}"));
            }
            for b in &parts[..k] {
                if !a.intersect(*b).is_empty() {
                    out.push(format!("{name}: {a:?} and {b:?}"));
                }
            }
        }
    }
    out
}

/// Texts stay in their places, nothing lies over anything else, and it all
/// is in the window.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_catalog_fits_in_every_language() {
    let install = Install::load();
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        let texts = install.texts(language);
        for size in [(1920, 1080), (1280, 720)] {
            for (item, known) in [("devicecatalog", true), ("decorationcatalog", false)] {
                let c = real(&install, &texts, item, known);
                let m = window(&c, (size.0 as i32, size.1 as i32));
                let mut h = MachineHud::new(install.resources(language), size).expect("hud");
                for _ in 0..3 {
                    h.update(&MachineInput::default(), Some(&m), &texts);
                }
                let at = format!("{language} {size:?} {item}");
                problems.extend(h.ui().text_problems().iter().map(|p| format!("{at}: {p}")));
                let r = rects(&h);
                let frame = r["frame"];
                let inside = |n: &str| r[n].intersect(frame) == r[n];
                for n in r.keys().filter(|n| {
                    ["shelf", "filter", "known", "ready"]
                        .iter()
                        .any(|p| n.starts_with(p))
                }) {
                    if !inside(n) {
                        problems.push(format!("{at}: {n} {:?} in {frame:?}", r[n]));
                    }
                }
                for (name, place, text) in h.debug_texts() {
                    // Wrapped lines end with a space nobody sees.
                    if text[0] > place.w as f32 + 4.0 || text[1] > place.h as f32 + 1.0 {
                        let words = h.debug_words(&name).unwrap_or_default();
                        problems.push(format!("{at}: {name} {text:?} in {place:?} {words}"));
                    }
                }
                problems.extend(overlaps(&h).iter().map(|p| format!("{at}: {p}")));
            }
        }
    }
    problems.truncate(40);
    assert!(problems.is_empty(), "{problems:#?}");
}

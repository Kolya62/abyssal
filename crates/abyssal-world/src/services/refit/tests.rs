// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Refit rules with hand-written fixtures: prices, upgrade levels in a
//! document, exchanged turrets.

use std::collections::BTreeMap;
use std::path::PathBuf;

use abyssal_content::prefabs::upgrades::{UpgradeFile, UpgradePrefabs, UpgradePrice};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_xml::{Document, RawDocument, RawElement};

use super::document::{Level, Marks, Supplies, Supply, set_levels, swap_items, write_marks};
use super::*;

const ITEMS: &str = r#"<Items>
  <Item name="Small Gun" identifier="gun" tags="turret,smallturret" scale="0.5" category="Weapon">
    <Sprite texture="g.png" sourcerect="0,0,100,60"/>
    <SwappableItem price="5000" replacementonuninstall="mount" origin="50,60" swapidentifier="small">
      <SwapConnectedItem tag="scope" swapto="scope"/>
      <SwapConnectedItem tag="turretammosource" swapto="gunloader"/>
    </SwappableItem>
    <LightComponent range="100"/>
    <Turret reload="2" baserotation="0"/>
    <ConnectionPanel><input name="position_in"/></ConnectionPanel>
  </Item>
  <Item name="Big Gun" identifier="biggun" tags="turret,smallturret" scale="0.5" category="Weapon">
    <Sprite texture="b.png" sourcerect="0,0,200,80"/>
    <SwappableItem price="6000" replacementonuninstall="mount" origin="100,80" swapidentifier="small">
      <SwapConnectedItem tag="scope" swapto="scope"/>
      <SwapConnectedItem tag="turretammosource" swapto="bigloader"/>
    </SwappableItem>
    <LightComponent range="100"/>
    <Turret reload="5" baserotation="0"/>
    <ConnectionPanel><input name="position_in"/></ConnectionPanel>
  </Item>
  <Item name="Mount" identifier="mount" tags="turret,hardpoint" scale="0.5">
    <Sprite texture="m.png" sourcerect="0,0,100,60"/>
    <SwappableItem price="0" origin="50,60" swapidentifier="small"/>
  </Item>
  <Item name="Gun Loader" identifier="gunloader" tags="turretammosource" scale="0.5">
    <Sprite texture="l.png" sourcerect="0,0,40,80"/>
    <SwappableItem canbebought="false" origin="20,80" spawnwithid="box"/>
    <ItemContainer capacity="2"/>
  </Item>
  <Item name="Big Loader" identifier="bigloader" tags="turretammosource" scale="0.5">
    <Sprite texture="l.png" sourcerect="0,0,40,80"/>
    <SwappableItem canbebought="false" origin="20,80" spawnwithid="box"/>
    <ItemContainer capacity="2"/>
  </Item>
  <Item name="Scope" identifier="scope" tags="scope" scale="0.5">
    <Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <SwappableItem canbebought="false"/>
    <ConnectionPanel><output name="position_out"/></ConnectionPanel>
  </Item>
  <Item name="Box" identifier="box" scale="0.5"><Sprite texture="x.png" sourcerect="0,0,10,10"/><Pickable/></Item>
  <Item name="Console" identifier="console" tags="console" scale="0.5"><Sprite texture="c.png" sourcerect="0,0,10,10"/><Sonar/></Item>
  <Item name="Pump" identifier="pump" tags="pump" scale="0.5"><Sprite texture="q.png" sourcerect="0,0,10,10"/><Pump maxflow="200"/></Item>
</Items>"#;

const WALLS: &str = r#"<prefabs>
  <wall name="Wall" identifier="wall" body="true"><sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
  <paint name="Paint" identifier="paint" body="false"><sprite texture="w.png" sourcerect="0,0,16,16"/></paint>
</prefabs>"#;

const UPGRADES: &str = r#"<UpgradeModules>
  <UpgradeCategory identifier="walls" wallupgrade="true"/>
  <UpgradeCategory identifier="pumps" items="pump"/>
  <UpgradeCategory identifier="consoles" items="console"/>
  <UpgradeModule identifier="stronger" name="Stronger" maxlevel="6" categories="walls">
    <Price baseprice="2000" increaselow="0" increasehigh="400"/>
    <MaxLevel tier="1" level="2"/>
    <ResourceCost item="steel" amount="5" levels="1-2"/>
    <Structure maxhealth="*1.2"/>
  </UpgradeModule>
  <UpgradeModule identifier="faster" name="Faster" maxlevel="3" categories="pumps">
    <Price baseprice="1000" increaselow="10" increasehigh="50"/>
    <Pump maxflow="+10%"/>
  </UpgradeModule>
  <UpgradeModule identifier="scanner" name="Scanner" maxlevel="0" categories="consoles">
    <MaxLevel class="scout" level="+1"/>
    <MaxLevel class="transport" level="+1"/>
    <Price baseprice="2000" increaselow="0" increasehigh="200"/>
    <Sonar hasmineralscanner="True"/>
  </UpgradeModule>
</UpgradeModules>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let docs = [ITEMS, WALLS, UPGRADES].map(|t| Document::parse(t).expect("fixture"));
    let file = |i: usize, kind| PrefabFile {
        kind,
        root: &docs[i].root,
        folder: String::new(),
        priority: 0,
        package: "Test",
        resolve: &none,
    };
    let mut out = MapPrefabs::build(&[file(0, PrefabKind::Item), file(1, PrefabKind::Structure)]);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    out.upgrades = UpgradePrefabs::build(&[UpgradeFile {
        root: &docs[2].root,
        priority: 0,
        resolve: &none,
    }]);
    out
}

fn doc(xml: &str) -> RawDocument {
    RawDocument::parse(xml).expect("fixture")
}

fn item<'a>(root: &'a RawElement, id: &str) -> &'a RawElement {
    root.elements()
        .map(|(_, e)| e)
        .find(|e| e.attr("ID") == Some(id))
        .unwrap_or_else(|| panic!("no item {id}"))
}

fn level_of(e: &RawElement, module: &str) -> Option<String> {
    e.elements()
        .map(|(_, c)| c)
        .find(|c| c.is("Upgrade") && c.attr("identifier") == Some(module))
        .and_then(|c| c.attr("level"))
        .map(str::to_owned)
}

const SUB: &str = r#"<Submarine name="Test" type="Player" tier="1" class="Scout">
  <Structure identifier="wall" ID="1" rect="0,0,16,160"/>
  <Structure identifier="paint" ID="2" rect="0,0,16,160"/>
  <Item name="" identifier="pump" ID="3" rect="10,20,5,5" conditionpercentage="80"><Pump MaxFlow="250"/></Item>
  <Item name="" identifier="gun" ID="4" rect="100,200,50,30" linked="5" rotation="0" AllowSwapping="True" conditionpercentage="50" Tags="turret,smallturret,mine">
    <LightComponent LightColor="1,2,3,4"/>
    <Turret BaseRotation="90" Reload="1.5"><requireditem items="x"/></Turret>
    <ConnectionPanel><input name="position_in"><link w="7" i="1"/></input></ConnectionPanel>
    <Upgrade identifier="old" level="2"><Turret><reload value="2.2"/></Turret></Upgrade>
  </Item>
  <Item name="" identifier="gunloader" ID="5" rect="100,100,20,40"><ItemContainer contained="8,"/></Item>
  <Item name="" identifier="scope" ID="6" rect="50,50,10,10"><ConnectionPanel><output name="position_out"><link w="7" i="0"/></output></ConnectionPanel></Item>
  <Item name="" identifier="box" ID="8" rect="0,0,5,5"/>
  <LinkedSubmarine location="here" type="Player" tier="1"><Structure identifier="wall" ID="1" rect="0,0,16,160"/></LinkedSubmarine>
</Submarine>"#;

#[test]
fn prices_grow_with_the_level() {
    let p = prefabs();
    let m = p.upgrades.module("stronger").expect("module");
    assert_eq!(raw_price(m, 0), 2000);
    assert_eq!(raw_price(m, 2), 4666);
    assert_eq!(adjusted(4666, 0.25, 1.0), 3500);
    assert_eq!(adjusted(4666, -0.5, 1.0), 6999);
    // Without a highest level the level itself counts.
    let mut open = m.clone();
    open.max_level = 0;
    open.price = Some(UpgradePrice {
        base_price: 100,
        increase_low: 0,
        increase_high: 50,
    });
    assert_eq!(raw_price(&open, 1), 150);
    open.price = None;
    assert_eq!(raw_price(&open, 1), 0);
}

#[test]
fn materials_belong_to_the_level_that_is_bought() {
    let p = prefabs();
    let m = p.upgrades.module("stronger").expect("module");
    assert_eq!(costs(m, 1).count(), 1);
    assert_eq!(costs(m, 2).next().map(|c| c.amount), Some(5));
    assert_eq!(costs(m, 3).count(), 0);
}

#[test]
fn repairs_have_a_highest_price() {
    assert_eq!(hull_cost(2500.0), 250);
    assert_eq!(hull_cost(90_000.0), 600);
    assert_eq!(item_cost(15.9), 15);
    assert_eq!(item_cost(3000.0), 2000);
}

#[test]
fn levels_go_on_what_they_apply_to() {
    let p = prefabs();
    let at = |c: &str, m: &str, level| {
        let u = &p.upgrades;
        let c = u.categories.iter().position(|x| x.identifier == c);
        Level {
            category: c.expect("category"),
            module: u.module_index(m).expect("module"),
            level,
            tiers: (0, 0),
        }
    };
    let levels = [at("walls", "stronger", 5), at("pumps", "faster", 2)];
    let mut d = doc(SUB);
    assert_eq!(set_levels(&mut d.root, &levels, &p), 3);
    // Tier 1 allows two levels.
    assert_eq!(
        level_of(item(&d.root, "1"), "stronger").as_deref(),
        Some("2")
    );
    assert_eq!(level_of(item(&d.root, "2"), "stronger"), None, "no wall");
    assert_eq!(level_of(item(&d.root, "3"), "faster").as_deref(), Some("2"));
    assert_eq!(level_of(item(&d.root, "4"), "faster"), None);
    let linked = d.root.child("LinkedSubmarine").expect("linked");
    assert_eq!(
        level_of(item(linked, "1"), "stronger").as_deref(),
        Some("2")
    );
    // The second time nothing changes, and a higher level replaces it.
    assert_eq!(set_levels(&mut d.root, &levels, &p), 0);
    assert_eq!(set_levels(&mut d.root, &[at("pumps", "faster", 3)], &p), 1);
    assert_eq!(level_of(item(&d.root, "3"), "faster").as_deref(), Some("3"));
}

fn ordered(p: &MapPrefabs, to: &str) -> RawDocument {
    let mut d = doc(SUB);
    let marks = BTreeMap::from([(
        4,
        Marks {
            pending: Some(to.to_owned()),
            available: vec!["gun".to_owned(), to.to_owned()],
            bought: true,
        },
    )]);
    write_marks(&mut d.root, &marks, p);
    d
}

#[test]
fn an_order_covers_what_belongs_to_the_turret() {
    let p = prefabs();
    let d = ordered(&p, "biggun");
    let pending = |id| item(&d.root, id).attr("pendingswap").map(str::to_owned);
    assert_eq!(pending("4").as_deref(), Some("biggun"));
    assert_eq!(pending("5").as_deref(), Some("bigloader"), "linked");
    assert_eq!(pending("6"), None, "found by its wire, already right");
    assert_eq!(
        item(&d.root, "4").attr("availableswaps"),
        Some("gun,biggun")
    );
    // The state without what the upgrade did.
    let state = item(&d.root, "4")
        .child("PreviousSwapState")
        .expect("state");
    assert_eq!(state.attr("identifier"), Some("gun"));
    assert_eq!(
        state.child("Turret").and_then(|t| t.attr("Reload")),
        Some("2.2")
    );
    // Calling it off clears everything again.
    let mut d = d;
    write_marks(&mut d.root, &BTreeMap::from([(4, Marks::default())]), &p);
    assert_eq!(item(&d.root, "4").attr("pendingswap"), None);
    assert!(item(&d.root, "4").child("PreviousSwapState").is_none());
}

#[test]
fn an_exchanged_turret_keeps_its_place_and_wires() {
    let p = prefabs();
    let mut d = ordered(&p, "biggun");
    let mut issues = Vec::new();
    assert_eq!(
        swap_items(&mut d.root, &p, Supplies::InDocument, &mut issues).count,
        2
    );
    assert!(issues.is_empty(), "{issues:?}");
    let gun = item(&d.root, "4");
    assert_eq!(gun.attr("identifier"), Some("biggun"));
    assert_eq!(gun.attr("linked"), Some("5"));
    assert_eq!(gun.attr("conditionpercentage"), Some("50"));
    assert_eq!(gun.attr("Tags"), None, "its own tags");
    assert_eq!(gun.attr("pendingswap"), None);
    // The foot stays: 125 | 170, the new one is 100 × 40.
    assert_eq!(gun.attr("rect"), Some("75,210,100,40"));
    let turret = gun.child("Turret").expect("turret");
    assert_eq!(turret.attr("BaseRotation"), Some("90"));
    assert_eq!(turret.attr("Reload"), None, "the new one's");
    assert!(turret.child("requireditem").is_none());
    let light = gun.child("LightComponent").expect("light");
    assert_eq!(light.attr("LightColor"), Some("1,2,3,4"));
    let panel = gun.child("ConnectionPanel").expect("panel");
    let link = panel.child("input").and_then(|i| i.child("link"));
    assert_eq!(link.and_then(|l| l.attr("w")), Some("7"));
    let upgrade = gun.child("Upgrade").expect("upgrade");
    assert_eq!(upgrade.elements().count(), 0, "new originals");
    // The loader has the old box and the new one.
    let held = item(&d.root, "5")
        .child("ItemContainer")
        .and_then(|c| c.attr("contained"))
        .expect("contents")
        .to_owned();
    assert_eq!(held, "8,9");
    assert_eq!(item(&d.root, "9").attr("identifier"), Some("box"));
}

#[test]
fn a_server_makes_what_a_new_loader_comes_with_later() {
    let p = prefabs();
    let mut d = ordered(&p, "biggun");
    let highest = |root: &RawElement| {
        let ids = root.elements().filter_map(|(_, e)| e.attr("ID"));
        ids.filter_map(|v| v.parse::<i64>().ok()).max()
    };
    let before = (highest(&d.root), d.root.elements().count());
    let mut issues = Vec::new();
    let done = swap_items(&mut d.root, &p, Supplies::Later, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(done.count, 2);
    let expected = Supply {
        into: 5,
        items: vec!["box".to_owned()],
    };
    assert_eq!(done.later, [expected]);
    let after = (highest(&d.root), d.root.elements().count());
    assert_eq!(after, before, "no id has moved");
    let held = item(&d.root, "5").child("ItemContainer");
    let held = held.and_then(|c| c.attr("contained")).unwrap_or("");
    assert_eq!(held.trim_end_matches(','), "8", "only what was in it");
}

#[test]
fn what_was_set_before_comes_back() {
    let p = prefabs();
    let mut d = ordered(&p, "biggun");
    let mut issues = Vec::new();
    swap_items(&mut d.root, &p, Supplies::InDocument, &mut issues);
    let marks = Marks {
        pending: Some("gun".to_owned()),
        ..Marks::default()
    };
    write_marks(&mut d.root, &BTreeMap::from([(4, marks)]), &p);
    swap_items(&mut d.root, &p, Supplies::InDocument, &mut issues);
    let gun = item(&d.root, "4");
    assert_eq!(gun.attr("identifier"), Some("gun"));
    assert_eq!(gun.attr("rect"), Some("100,200,50,30"), "where it was");
    let turret = gun.child("Turret").expect("turret");
    assert_eq!(turret.attr("Reload"), Some("2.2"));
    // The other one's state waits in turn.
    let states: Vec<_> = gun
        .elements()
        .filter(|(_, c)| c.is("PreviousSwapState"))
        .filter_map(|(_, c)| c.attr("identifier"))
        .collect();
    assert_eq!(states, ["biggun"]);
}

#[test]
fn the_empty_mount_takes_everything_off() {
    let p = prefabs();
    let mut d = ordered(&p, "mount");
    let mut issues = Vec::new();
    swap_items(&mut d.root, &p, Supplies::InDocument, &mut issues);
    let mount = item(&d.root, "4");
    assert_eq!(mount.attr("identifier"), Some("mount"));
    assert!(mount.child("Turret").is_none());
    let mut d = ordered(&p, "nothing like it");
    assert_eq!(
        swap_items(&mut d.root, &p, Supplies::InDocument, &mut issues).count,
        0
    );
    assert_eq!(issues.len(), 1);
}

/// Like the game's mineral scanner: for scouts and transports only.
#[test]
fn some_upgrades_are_for_certain_classes() {
    let p = prefabs();
    let u = &p.upgrades;
    let c = u.categories.iter().position(|c| c.identifier == "consoles");
    let levels = [Level {
        category: c.expect("category"),
        module: u.module_index("scanner").expect("module"),
        level: 1,
        tiers: (0, 0),
    }];
    for (class, allowed) in [
        (r#"class="Scout""#, true),
        (r#"class="Transport""#, true),
        (r#"class="Attack""#, false),
        (r#"class="Undefined""#, false),
        ("", false),
    ] {
        for tier in 1..=3 {
            let mut d = doc(&format!(
                r#"<Submarine type="Player" tier="{tier}" {class}><Item identifier="console" ID="1"/></Submarine>"#
            ));
            let changed = set_levels(&mut d.root, &levels, &p);
            assert_eq!(changed == 1, allowed, "{class} tier {tier}");
            let level = level_of(item(&d.root, "1"), "scanner");
            assert_eq!(level.as_deref(), allowed.then_some("1"), "{class}");
        }
    }
}

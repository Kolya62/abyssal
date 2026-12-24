// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use abyssal_xml::Document;

use super::modules::ModulePlan;
use super::research::{ResearchFacts, is_secret};
use super::*;

fn doc(xml: &str) -> Document {
    Document::parse(xml).expect("xml")
}

fn at(d: &Document, priority: usize) -> PrefabSource<'_> {
    PrefabSource {
        root: &d.root,
        priority,
    }
}

const TECHNOLOGIES: &str = r#"<Technologies>
    <Technology identifier="base" tier="one" category="c" unlockedbydefault="true"/>
    <Technology identifier="farm" tier="one" category="c" cost="5">
      <Prerequisite identifiers="base"/><Unlock tag="x"/></Technology>
    <Technology identifier="mine" tier="two" category="c" cost="3">
      <Prerequisite comparison="Or" identifiers="farm, star"/></Technology>
    <Technology identifier="star" tier="one" category="c" cost="2" metadatarequirement="saw.star"
      hiddenuntilmetadatarequirementmet="true"/>
    <Technology identifier="ship" tier="one" category="c" cost="4">
      <Prerequisite identifiers="star,base"/></Technology>
  </Technologies>"#;

const RECIPES: &str = r#"<TechnologyRecipeUnlocks>
    <Any overrideidentifier="r1" technologyprefab="base" unlockitemidentifiers="hoe"/>
    <Any overrideidentifier="r2" technologyprefab="Farm" unlockitemidentifiers="seed, pot"/>
    <Any overrideidentifier="r3" technologyprefab="star" unlockitemidentifiers="pot,lens"/>
    <Any overrideidentifier="r4" technologyprefab="ship" unlockitemidentifiers="hull"/>
  </TechnologyRecipeUnlocks>"#;

fn research_data() -> HomeHarbor {
    let (t, r) = (doc(TECHNOLOGIES), doc(RECIPES));
    let out = HomeHarbor::build(&Files {
        technologies: vec![at(&t, 0)],
        recipes: vec![at(&r, 0)],
        ..Files::default()
    });
    assert_eq!(out.errors, []);
    out
}

/// Tier "two" is open, and the metadata as told.
struct Facts {
    two: bool,
    star: bool,
}

impl ResearchFacts for Facts {
    fn tier_unlocked(&self, tier: &str) -> bool {
        tier == "one" || self.two
    }
    fn metadata(&self, key: &str) -> bool {
        key == "saw.star" && self.star
    }
}

#[test]
fn resources_have_their_kind_and_defaults() {
    let d = doc(r#"<Resources>
        <SimpleResource identifier="food" amounttexts="none,10:some,5:few,x:bad,later"
           locationtype="city" faction="coalition" menuorder="2" softmaxvalueintooltip="stock"/>
        <ItemResource identifier="stock" showinresourcesuias="food" softmaxvalueintooltip="12.5"
           locationtypes="outpost" locationtype="city" consistsofsubresources="false"/>
        <Broken/>
      </Resources>"#);
    let h = HomeHarbor::build(&Files {
        resources: vec![at(&d, 3)],
        ..Files::default()
    });
    assert_eq!(h.errors.len(), 1, "no identifier: {:?}", h.errors);
    let food = h.resource("FOOD").unwrap();
    assert_eq!((food.kind.as_str(), food.menu_order), ("SimpleResource", 2));
    assert_eq!(food.default_amount_text.as_deref(), Some("none"));
    let texts = [(10.0, "some".to_owned()), (5.0, "few".to_owned())];
    assert_eq!(food.amount_texts, texts);
    assert_eq!(food.soft_max, Some(SoftMax::Resource("stock".into())));
    assert!(!food.shown && food.consists_of_parts && food.package == 3);
    assert!(food.applies_to("City", Some("Coalition")));
    assert!(!food.applies_to("city", None), "a faction is asked for");
    assert!(!food.applies_to("outpost", Some("coalition")));
    let stock = h.resource("stock").unwrap();
    assert!(stock.shown, "shown as another one");
    assert!(!stock.consists_of_parts);
    assert_eq!(stock.soft_max, Some(SoftMax::Amount(12.5)));
    assert_eq!(stock.location_types, ["outpost"], "the newer name counts");
}

#[test]
fn entries_can_be_overridden() {
    let base = doc(TECHNOLOGIES);
    let changed = doc(r#"<Override><Technologies>
        <Technology identifier="FARM" tier="t" category="c" cost="9"/></Technologies></Override>"#);
    let h = HomeHarbor::build(&Files {
        technologies: vec![at(&base, 1), at(&changed, 0)],
        ..Files::default()
    });
    assert_eq!(h.errors, []);
    assert_eq!(h.technologies.len(), 5);
    assert_eq!(h.technology("farm").unwrap().cost, 9);
}

#[test]
fn outpost_settings_come_from_the_override() {
    let base = doc(r#"<OutpostSettings hulldirtinessmultiplier="0.5"/>"#);
    let other = doc(r#"<Override><OutpostSettings oildecalchancemultiplier="-1"/></Override>"#);
    let empty = doc("<Override/>");
    let of = |files: Vec<PrefabSource<'_>>| {
        let h = HomeHarbor::build(&Files {
            outposts: files,
            ..Files::default()
        });
        (
            h.outposts.hull_dirtiness,
            h.outposts.oil_decal_chance,
            h.errors.len(),
        )
    };
    assert_eq!(of(vec![]), (1.0, 1.0, 0));
    assert_eq!(of(vec![at(&base, 1)]), (0.5, 1.0, 0));
    assert_eq!(of(vec![at(&base, 1), at(&other, 0)]), (1.0, 0.0, 0));
    assert_eq!(of(vec![at(&base, 1), at(&base, 2)]), (0.5, 1.0, 1));
    assert_eq!(of(vec![at(&empty, 0)]), (1.0, 1.0, 1));
}

#[test]
fn a_tree_has_rows_groups_and_lines() {
    let d = doc(r#"<TechnologyTree identifier="main">
        <Category identifier="c" color="255,0,0"><Portrait texture="a.png"/></Category>
        <Tier identifier="one" unlocktext="t"><Row prefabs="base,farm"/><Row prefabs="star"/></Tier>
        <Group prefabs="base,farm"/>
        <FineTune identifier="base-&gt;farm" offset="3,-4" preferright="true"/>
        <Tier/><Odd identifier="x"/>
      </TechnologyTree>"#);
    let mut h = research_data();
    h.trees = HomeHarbor::build(&Files {
        trees: vec![at(&d, 0)],
        ..Files::default()
    })
    .trees;
    let t = &h.trees[0];
    assert_eq!(t.categories[0].color, [255, 0, 0, 255]);
    assert!(t.categories[0].portrait.is_some());
    assert_eq!(t.tiers.len(), 1, "the one without a name is left out");
    assert_eq!(t.tiers[0].rows, [vec!["base", "farm"], vec!["star"]]);
    assert_eq!(t.groups, [["base", "farm"]]);
    assert_eq!(
        (t.lines[0].offset, t.lines[0].prefer_right),
        ([3.0, -4.0], true)
    );
    assert!(t.shows(h.technology("star").unwrap()));
    assert!(!t.shows(h.technology("mine").unwrap()));
}

#[test]
fn points_finish_a_technology_and_the_rest_is_lost() {
    let data = research_data();
    let facts = Facts {
        two: false,
        star: false,
    };
    let (mut s, first) = ResearchState::new(&data);
    assert_eq!(first, ["hoe"]);
    assert!(
        s.add_points(&data, 9, &facts).is_empty(),
        "nothing is active"
    );
    let [farm, mine] = ["farm", "mine"].map(|t| data.technology(t).unwrap());
    assert!(s.is_open(farm, &facts) && !s.is_open(mine, &facts));
    s.select(farm);
    assert!(s.add_points(&data, 4, &facts).is_empty());
    assert_eq!(s.list[1].progress, 4);
    assert_eq!(s.add_points(&data, 4, &facts), ["seed", "pot"]);
    assert_eq!((s.list[1].progress, &s.active), (5, &None));
    // Its tier is closed again: deselected, the points are lost.
    let open = Facts {
        two: true,
        star: false,
    };
    assert!(s.is_open(mine, &open), "one of two is enough");
    s.select(mine);
    assert!(s.add_points(&data, 1, &facts).is_empty());
    assert_eq!((s.list[2].progress, &s.active), (0, &None));
}

#[test]
fn research_is_saved_and_a_finished_one_stays_finished() {
    let data = research_data();
    let (mut s, _) = ResearchState::new(&data);
    s.select(data.technology("farm").unwrap());
    let facts = Facts {
        two: false,
        star: false,
    };
    s.add_points(&data, 2, &facts);
    let mut errors = Vec::new();
    let (back, recipes) = ResearchState::load(&data, &s.save(), &mut errors);
    assert_eq!((&back, recipes.len(), errors.len()), (&s, 0, 0));
    let old = doc(r#"<ResearchManager activeresearch="gone">
        <Research prefab="farm" progress="1" isfinished="True"/>
        <Research prefab="mine" progress="99" isfinished="false"/>
        <Research prefab="gone" progress="1"/></ResearchManager>"#);
    let (s, recipes) = ResearchState::load(&data, &old.root, &mut errors);
    assert_eq!(errors.len(), 1);
    assert!(s.is_finished("farm") && s.is_finished("mine"));
    assert_eq!(recipes, ["hoe"], "known from the start since then");
    assert_eq!(s.active, None);
}

#[test]
fn the_end_of_a_campaign_takes_back_what_needed_metadata() {
    let data = research_data();
    let (mut s, _) = ResearchState::new(&data);
    for t in ["farm", "star", "ship", "mine"] {
        s.unlock(&data, data.technology(t).unwrap());
    }
    let lost = s.reset_metadata(&data);
    // The farm unlocks the pot as well; the mine still has the farm.
    assert_eq!(lost, ["lens", "hull"]);
    let left: Vec<&str> = s.list.iter().map(|r| r.technology.as_str()).collect();
    assert_eq!(left, ["base", "farm", "mine"]);
}

#[test]
fn what_builds_on_a_secret_is_secret() {
    let mut data = research_data();
    let secret = |data: &HomeHarbor, t: &str, star: bool| {
        is_secret(
            data,
            data.technology(t).unwrap(),
            &Facts { two: true, star },
        )
    };
    assert!(secret(&data, "star", false) && secret(&data, "ship", false));
    assert!(secret(&data, "mine", false), "one of its alternatives is");
    assert!(!secret(&data, "farm", false) && !secret(&data, "ship", true));
    // In a circle nobody is secret.
    let circle = doc(r#"<Technologies>
        <Technology identifier="a" tier="t" category="c"><Prerequisite identifiers="b"/></Technology>
        <Technology identifier="b" tier="t" category="c"><Prerequisite identifiers="a"/></Technology>
      </Technologies>"#);
    data = HomeHarbor::build(&Files {
        technologies: vec![at(&circle, 0)],
        ..Files::default()
    });
    assert!(!secret(&data, "a", false));
}

#[test]
fn modules_catalogs_and_exchangeable_items() {
    let m = doc(r#"<PurchasableOutpostModules>
        <PurchasableOutpostModule identifier="bay" modulefile="a.sub" price="10" category="big">
          <ResourceCost item="steel" amount="3"/><RequiredResearch identifier="farm"/></PurchasableOutpostModule>
        <PurchasableOutpostModule identifier="none"/>
      </PurchasableOutpostModules>"#);
    let c = doc(
        r#"<OutpostCatalogs><OutpostCatalog identifier="x" displayname="n"
        catalogitemidentifier="book" buttonstyle="b"/></OutpostCatalogs>"#,
    );
    let s = doc(r#"<OutpostSwappableInfos>
        <OutpostSwappableInfo swappableitem="gun" requiredtechnology="farm"/></OutpostSwappableInfos>"#);
    let h = HomeHarbor::build(&Files {
        modules: vec![at(&m, 0)],
        catalogs: vec![at(&c, 0)],
        swappables: vec![at(&s, 0)],
        ..Files::default()
    });
    assert_eq!(h.errors.len(), 1, "a module without a file: {:?}", h.errors);
    let bay = &h.modules[0];
    assert_eq!((bay.steps_to_build, bay.sold), (4, true));
    assert_eq!(bay.max_per_category, i32::MAX);
    assert_eq!((bay.costs[0].amount, bay.technology.as_str()), (3, "farm"));
    assert_eq!(h.catalogs[0].styles, ["b", ""]);
    assert_eq!(h.swappables[0].item, "gun");
}

#[test]
fn a_module_opens_where_only_one_side_has_a_hull() {
    // Two rooms side by side from x = 0 to 400, y = 300 down to 100.
    let d = doc(r#"<Submarine>
        <Structure rect="-16,316,432,232"/>
        <Hull rect="0,300,200,200"/><Hull rect="200,300,200,200"/>
        <Gap id="1" rect="190,250,20,100"/>
        <Gap id="2" rect="390,250,20,100"/>
        <Gap id="3" rect="-10,250,20,100"/>
        <Gap id="4" rect="50,310,100,20"/>
        <Gap id="5" rect="50,110,100,20"/>
        <Item identifier="door" linked="5,77" noninteractable="true"><Door usebetweenoutpostmodules="false"/></Item>
        <Item identifier="desk"/><Item identifier="ghost" hiddeningame="true"/>
      </Submarine>"#);
    let p = ModulePlan::read(&d.root).unwrap();
    assert_eq!(p.bounds, [-16, 84, 432, 232]);
    assert_eq!(p.hull_bounds, [0, 100, 400, 200]);
    // The centre 200,200 goes down to the grid: 192,192.
    let got: Vec<(u16, Side, [i32; 4])> =
        p.openings.iter().map(|o| (o.gap, o.side, o.rect)).collect();
    assert_eq!(
        got,
        [
            (2, Side::Right, [198, 58, 20, 100]),
            (3, Side::Left, [-202, 58, 20, 100]),
            (4, Side::Top, [-142, 118, 100, 20]),
        ]
    );
    assert_eq!(p.items, ["desk"]);
    assert!(ModulePlan::read(&doc("<Submarine/>").root).is_none());
}

#[test]
fn exchanged_items_are_stored_and_come_back_free() {
    let mut s = modules::SwapStorage::default();
    s.store("gun", 100);
    s.store("GUN", 100);
    s.store("lamp", 0);
    assert_eq!((s.count("gun"), s.count("lamp")), (2, 0));
    let mut errors = Vec::new();
    let back = modules::SwapStorage::load(&s.save(), &|_| true, &mut errors);
    assert_eq!(back, s);
    assert!(s.take("gun") && s.take("gun") && !s.take("gun"));
    assert!(s.save().children.is_empty());
    let d = doc(
        r#"<ItemSwapStorage><Item identifier="gun"/><Item identifier="old" count="3"/>
        <Item identifier="lamp" count="0"/><Item count="2"/></ItemSwapStorage>"#,
    );
    let s = modules::SwapStorage::load(&d.root, &|i| i != "old", &mut errors);
    assert_eq!((s.count("gun"), s.count("lamp"), errors.len()), (1, 0, 1));
}
